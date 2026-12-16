//! `neko-fake-codex`: a stand-in for the `codex` CLI, for tests and scenes only. It never calls a model.
//!
//! It speaks what `codex app-server` speaks on stdio (JSON-RPC, one object a line, no `"jsonrpc"` field; docs/knowledge/codex.md) and plays a
//! script picked by a token in the person's words, `[fake:NAME]` or `[fake:NAME:ARG]` (else `NEKO_FAKE_SCRIPT`, else `plain`). The same names
//! the fake Claude has, for the ones Codex can play:
//!
//! | Script | What it does |
//! | --- | --- |
//! | `plain` | A short answer, streamed, with token usage and an `allowed` limit snapshot. Resumed, it says it remembers and repeats the words. |
//! | `permission` | A command item (`cargo test`) and its approval request; allowed, it runs ("The tests pass."); declined, "Okay, I did not run the tests." |
//! | `edit` | A file change item (`README.md`) and its approval request; allowed, it really appends a line to `README.md`. |
//! | `askq` | Calls the agent's own `request_user_input` with one question (main or release) and says the answer it got. |
//! | `slow` | A word every 200 ms for ten minutes (to be interrupted). |
//! | `work:SECS` | SECS seconds (default 6) of steps, 250 ms apart; a steer that arrives meanwhile is read inside the running turn (a `userMessage` item). |
//! | `limit` | The account's limit is reached: a `rejected` snapshot and a failed turn (`usageLimitExceeded`), no model call. |
//! | `usage:KEY=N,...` | A short answer reporting usage `in`, `out`, `read` (cached) and `write`; `five=P` and `week=P` (percent used) send a limit snapshot. |
//! | `busy` | Three `error` notifications that will retry, then a failed turn (`serverOverloaded`). |
//! | `signin` | Not signed in: the turn fails `unauthorized`. |
//! | `no-session` | Only as `NEKO_FAKE_SCRIPT=no-session` in its environment: `thread/resume` fails "no rollout found", as a conversation Codex no longer has. |
//! | `crash` | Says something on stderr and exits with code 3 when the turn starts. |
//! | `stall` | Starts the turn, then says nothing. |
//!
//! A `<neko-handoff>` or `<neko-fork-summary>` block in the words is context, never a script.
//!
//! `NEKO_FAKE_RECORD` names a file it appends one JSON line each to: `{"argv","cwd","codex_home","home"}` when the server starts, then
//! `{"rpc": {"method","params"}}` for every request or notification it reads (`thread/start` and `thread/resume` carry the folder, the approval
//! policy, the sandbox, the model, the instructions and the MCP servers; `turn/start` and `turn/steer` the words) and `{"answer": ...}` for
//! each answer to its own requests. `NEKO_FAKE_AUTH=out` makes `login status` say it is not logged in; an account's folder (`CODEX_HOME`) is
//! signed in when `fake-login.json` is in it, which the fake's own `login` writes. `debug models` prints a small catalogue.

use std::io::{BufRead, Write};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

fn out(v: Value) {
    let mut o = std::io::stdout().lock();
    let _ = writeln!(o, "{v}");
    let _ = o.flush();
}

fn notify(method: &str, params: Value) {
    out(json!({"method": method, "params": params}));
}

/// Appends `v` to the file `NEKO_FAKE_RECORD` names, if any (one write per line, so several fakes never interleave).
fn keep(v: &Value) {
    if let Some(r) = std::env::var_os("NEKO_FAKE_RECORD").filter(|r| !r.is_empty())
        && let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(r)
    {
        let _ = f.write_all(format!("{v}\n").as_bytes());
    }
}

fn now_s() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

fn fake_minute() -> Duration {
    Duration::from_millis(std::env::var("NEKO_FAKE_MINUTE_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(60_000))
}

/// The script named in the words, ignoring blocks that are context.
fn pick(words: &str) -> (String, String) {
    let mut stripped = words.to_owned();
    for tag in ["neko-fork-summary", "neko-handoff"] {
        let (open, close) = (format!("<{tag}>"), format!("</{tag}>"));
        if let (Some(a), Some(b)) = (stripped.find(&open), stripped.find(&close))
            && a < b
        {
            stripped = format!("{}{}", &stripped[..a], &stripped[b + close.len()..]);
        }
    }
    let w = stripped.as_str();
    let tag = w.find("[fake:").and_then(|i| w[i + 6..].find(']').map(|j| w[i + 6..i + 6 + j].to_owned())).or_else(|| std::env::var("NEKO_FAKE_SCRIPT").ok()).unwrap_or_else(|| "plain".to_owned());
    match tag.split_once(':') {
        Some((a, b)) => (a.to_owned(), b.to_owned()),
        None => (tag, String::new()),
    }
}

/// The text of the `input` items of a turn.
fn input_text(input: &Value) -> String {
    input.as_array().map(|a| a.iter().filter_map(|i| i["text"].as_str()).collect::<Vec<_>>().join("\n")).unwrap_or_default()
}

struct Fake {
    rx: Receiver<Value>,
    thread: String,
    turn: String,
    resumed: bool,
    cwd: String,
    items: u32,
    interrupted: bool,
    closed: bool,
    words: String,
}

impl Fake {
    fn item(&mut self) -> String {
        self.items += 1;
        format!("item_{}", self.items)
    }

    fn handle(&mut self, v: &Value) -> Option<Value> {
        if let Some(m) = v["method"].as_str() {
            keep(&json!({"rpc": {"method": m, "params": v["params"]}}));
            match m {
                "turn/interrupt" => {
                    self.interrupted = true;
                    out(json!({"id": v["id"], "result": {}}));
                }
                "turn/steer" => {
                    let text = input_text(&v["params"]["input"]);
                    out(json!({"id": v["id"], "result": {"turnId": self.turn}}));
                    let id = self.item();
                    let item = json!({"id": id, "type": "userMessage", "content": [{"type": "text", "text": text}]});
                    notify("item/started", json!({"threadId": self.thread, "turnId": self.turn, "startedAtMs": 0, "item": item}));
                    notify("item/completed", json!({"threadId": self.thread, "turnId": self.turn, "completedAtMs": 0, "item": item}));
                }
                _ => {}
            }
            return None;
        }
        keep(&json!({"answer": v}));
        Some(v.clone())
    }

    /// Reads what arrives for `d`; an interrupt ends the wait early.
    fn nap(&mut self, d: Duration) {
        let end = Instant::now() + d;
        while !self.interrupted && !self.closed {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return;
            }
            match self.rx.recv_timeout(left.min(Duration::from_millis(20))) {
                Ok(v) => {
                    self.handle(&v);
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => self.closed = true,
            }
        }
    }

    /// Asks the client something and waits for its answer (None: interrupted or closed).
    fn ask(&mut self, id: &str, method: &str, params: Value) -> Option<Value> {
        out(json!({"id": id, "method": method, "params": params}));
        while !self.interrupted && !self.closed {
            match self.rx.recv_timeout(Duration::from_millis(20)) {
                Ok(v) => {
                    if let Some(a) = self.handle(&v)
                        && a["id"] == json!(id)
                    {
                        return Some(a);
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => self.closed = true,
            }
        }
        None
    }

    fn started(&self, item: Value) {
        notify("item/started", json!({"threadId": self.thread, "turnId": self.turn, "startedAtMs": 0, "item": item}));
    }

    fn completed(&self, item: Value) {
        notify("item/completed", json!({"threadId": self.thread, "turnId": self.turn, "completedAtMs": 0, "item": item}));
    }

    /// An agent message, streamed in pieces.
    fn say(&mut self, text: &str, pieces: usize, gap: Duration) {
        let id = self.item();
        self.started(json!({"id": id, "type": "agentMessage", "text": ""}));
        let chars: Vec<char> = text.chars().collect();
        let size = chars.len().div_ceil(pieces.max(1)).max(1);
        for part in chars.chunks(size) {
            if self.interrupted {
                break;
            }
            notify("item/agentMessage/delta", json!({"threadId": self.thread, "turnId": self.turn, "itemId": id, "delta": part.iter().collect::<String>()}));
            self.nap(gap);
        }
        self.completed(json!({"id": id, "type": "agentMessage", "text": text}));
    }

    fn limits(&self, five: f64, week: f64) {
        let reached = five >= 100.0 || week >= 100.0;
        let mut snap = json!({
            "primary": {"usedPercent": five, "windowDurationMins": 300, "resetsAt": now_s() + 3600},
            "secondary": {"usedPercent": week, "windowDurationMins": 10080, "resetsAt": now_s() + 86_400},
        });
        if reached {
            snap["rateLimitReachedType"] = json!("rate_limit_reached");
        }
        notify("account/rateLimits/updated", json!({"rateLimits": snap}));
    }

    fn usage(&self, input: u64, cached: u64, write: u64, output: u64) {
        let b = |i, c, w, o| json!({"inputTokens": i, "cachedInputTokens": c, "cacheWriteInputTokens": w, "outputTokens": o, "reasoningOutputTokens": 0, "totalTokens": i + o});
        // The thread already held 5000 input and 500 output before this turn: a run's own usage is the difference.
        notify("thread/tokenUsage/updated", json!({"threadId": self.thread, "turnId": self.turn, "tokenUsage": {"total": b(5000 + input, 4000 + cached, write, 500 + output), "last": b(input, cached, write, output), "modelContextWindow": 272_000}}));
    }

    fn end(&mut self, status: &str, error: Option<Value>) {
        let status = if self.interrupted { "interrupted" } else { status };
        let mut turn = json!({"id": self.turn, "status": status, "items": []});
        if let Some(e) = error.filter(|_| status == "failed") {
            turn["error"] = e;
        }
        notify("turn/completed", json!({"threadId": self.thread, "turn": turn}));
    }

    fn play(&mut self) {
        let words = self.words.clone();
        let (script, arg) = pick(&words);
        let started = json!({"id": self.turn, "status": "inProgress", "items": []});
        notify("turn/started", json!({"threadId": self.thread, "turn": started}));
        match script.as_str() {
            "crash" => {
                eprintln!("the fake Codex crashed");
                std::process::exit(3);
            }
            "stall" => {
                while !self.interrupted && !self.closed {
                    self.nap(Duration::from_millis(100));
                }
                self.end("interrupted", None);
            }
            "signin" => {
                notify("error", json!({"threadId": self.thread, "turnId": self.turn, "willRetry": false, "error": {"message": "Not logged in. Run `codex login`.", "codexErrorInfo": "unauthorized"}}));
                self.end("failed", Some(json!({"message": "Not logged in. Run `codex login`.", "codexErrorInfo": "unauthorized"})));
            }
            "limit" | "usage-limit" => {
                self.limits(100.0, 40.0);
                let e = json!({"message": "You've hit your usage limit.", "codexErrorInfo": "usageLimitExceeded"});
                notify("error", json!({"threadId": self.thread, "turnId": self.turn, "willRetry": false, "error": e}));
                self.end("failed", Some(e));
            }
            "busy" => {
                for _ in 0..3 {
                    notify("error", json!({"threadId": self.thread, "turnId": self.turn, "willRetry": true, "error": {"message": "Reconnecting...", "codexErrorInfo": {"responseStreamDisconnected": {"httpStatusCode": 529}}}}));
                    self.nap(Duration::from_millis(100));
                }
                let e = json!({"message": "The server is overloaded.", "codexErrorInfo": "serverOverloaded"});
                self.end("failed", Some(e));
            }
            "slow" => {
                let id = self.item();
                self.started(json!({"id": id, "type": "agentMessage", "text": ""}));
                let end = Instant::now() + fake_minute() * 10;
                let mut i = 0;
                while !self.interrupted && !self.closed && Instant::now() < end {
                    notify("item/agentMessage/delta", json!({"threadId": self.thread, "turnId": self.turn, "itemId": id, "delta": format!("slow{i} ")}));
                    i += 1;
                    self.nap(Duration::from_millis(200));
                }
                self.end("completed", None);
            }
            "work" => {
                let secs: f64 = arg.split(':').next().and_then(|s| s.parse().ok()).unwrap_or(6.0);
                let end = Instant::now() + Duration::from_secs_f64(secs);
                let mut n = 1;
                while !self.interrupted && !self.closed && Instant::now() < end {
                    self.say(&format!("step {n} "), 1, Duration::from_millis(1));
                    n += 1;
                    self.nap(Duration::from_millis(250));
                }
                self.usage(100, 0, 0, 20);
                self.end("completed", None);
            }
            "permission" => {
                let id = self.item();
                let cmd = json!({"id": id, "type": "commandExecution", "command": "cargo test", "cwd": self.cwd, "commandActions": [], "status": "inProgress"});
                self.started(cmd.clone());
                let a = self.ask("ap1", "item/commandExecution/requestApproval", json!({"threadId": self.thread, "turnId": self.turn, "itemId": id, "command": "cargo test", "cwd": self.cwd, "startedAtMs": 0}));
                let allowed = a.as_ref().is_some_and(|a| a["result"]["decision"] == "accept");
                let mut done = cmd;
                done["status"] = json!(if allowed { "completed" } else { "declined" });
                if allowed {
                    done["exitCode"] = json!(0);
                    done["aggregatedOutput"] = json!("test result: ok. 3 passed");
                }
                self.completed(done);
                if a.is_some() {
                    self.say(if allowed { "The tests pass." } else { "Okay, I did not run the tests." }, 3, Duration::from_millis(15));
                }
                self.end("completed", None);
            }
            "edit" => {
                let id = self.item();
                let path = format!("{}/README.md", self.cwd);
                let change = json!({"path": path, "kind": {"type": "update", "move_path": null}, "diff": "+ edited by the fake Codex"});
                let item = json!({"id": id, "type": "fileChange", "changes": [change], "status": "inProgress"});
                self.started(item.clone());
                let a = self.ask("ap2", "item/fileChange/requestApproval", json!({"threadId": self.thread, "turnId": self.turn, "itemId": id, "startedAtMs": 0}));
                let allowed = a.as_ref().is_some_and(|a| a["result"]["decision"] == "accept");
                if allowed && let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
                    let _ = writeln!(f, "Edited by the fake Codex.");
                }
                let mut done = item;
                done["status"] = json!(if allowed { "completed" } else { "declined" });
                self.completed(done);
                if a.is_some() {
                    self.say(if allowed { "Edited README.md." } else { "Okay, I left README.md alone." }, 2, Duration::from_millis(15));
                }
                self.end("completed", None);
            }
            "askq" => {
                let q = json!({"id": "q1", "header": "Branch", "question": "Which branch should it go on?", "options": [{"label": "main", "description": "The default."}, {"label": "release", "description": "The release branch."}]});
                let a = self.ask("aq1", "item/tool/requestUserInput", json!({"threadId": self.thread, "turnId": self.turn, "itemId": "askq", "isBlocking": true, "questions": [q]}));
                if let Some(a) = a {
                    let picked = a["result"]["answers"]["q1"]["answers"][0].as_str().unwrap_or("nothing").to_owned();
                    self.say(&format!("You picked {picked}."), 2, Duration::from_millis(15));
                }
                self.end("completed", None);
            }
            "usage" => {
                let mut kv = std::collections::HashMap::new();
                for pair in arg.split(',') {
                    if let Some((k, v)) = pair.split_once('=') {
                        kv.insert(k.to_owned(), v.parse::<f64>().unwrap_or(0.0));
                    }
                }
                let g = |k: &str| kv.get(k).copied().unwrap_or(0.0);
                self.say("Done.", 1, Duration::from_millis(1));
                self.usage(g("in") as u64, g("read") as u64, g("write") as u64, g("out") as u64);
                if kv.contains_key("five") || kv.contains_key("week") {
                    self.limits(g("five"), g("week"));
                }
                self.end("completed", None);
            }
            _ => {
                let text = if self.resumed {
                    format!("I remember our conversation {}. You said: {}", self.thread, words.trim())
                } else {
                    "Hello from the fake **Codex**. Nothing was changed.".to_owned()
                };
                let id = self.item();
                self.started(json!({"id": id, "type": "reasoning", "summary": [], "content": []}));
                self.completed(json!({"id": id, "type": "reasoning", "summary": [], "content": []}));
                self.say(&text, 5, Duration::from_millis(15));
                self.usage(1200, 800, 0, 40);
                self.limits(12.0, 3.0);
                self.end("completed", None);
            }
        }
    }
}

fn main() {
    neko_core::guard::run_if_requested();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dir = std::env::var("CODEX_HOME").ok().filter(|d| !d.is_empty());
    match args.first().map(String::as_str) {
        Some("--version") => {
            println!("codex-cli 9.9.9");
            return;
        }
        Some("login") => {
            if args.get(1).map(String::as_str) == Some("status") {
                let signed_in = match &dir {
                    Some(d) => std::path::Path::new(d).join("fake-login.json").exists(),
                    None => std::env::var("NEKO_FAKE_AUTH").as_deref() != Ok("out"),
                };
                if signed_in {
                    println!("Logged in using ChatGPT");
                    return;
                }
                println!("Not logged in");
                std::process::exit(1);
            }
            keep(&json!({"login": {"CODEX_HOME": dir}}));
            if let Some(d) = &dir {
                let _ = std::fs::create_dir_all(d);
                let _ = std::fs::write(std::path::Path::new(d).join("fake-login.json"), "{}");
            }
            println!("Opening the browser to sign in (the fake does not). Successfully logged in.");
            return;
        }
        Some("debug") if args.get(1).map(String::as_str) == Some("models") => {
            println!(
                "{}",
                json!({"models": [
                    {"slug": "gpt-fake-2", "display_name": "GPT-Fake-2", "description": "The most capable fake.", "visibility": "list", "priority": 1},
                    {"slug": "gpt-fake-1", "display_name": "GPT-Fake-1", "description": "The quick fake.", "visibility": "list", "priority": 2},
                    {"slug": "gpt-fake-hidden", "display_name": "Hidden", "visibility": "hide", "priority": 3}
                ]})
            );
            return;
        }
        Some("app-server") => {}
        _ => {
            eprintln!("the fake Codex runs only `app-server`, `login`, `login status`, `debug models` and `--version`");
            std::process::exit(2);
        }
    }
    let cwd = std::env::current_dir().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
    keep(&json!({"argv": args, "cwd": cwd, "codex_home": dir, "home": std::env::var("HOME").ok()}));
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if let Ok(v) = serde_json::from_str::<Value>(&line)
                && tx.send(v).is_err()
            {
                break;
            }
        }
    });
    let mut f = Fake { rx, thread: String::new(), turn: String::new(), resumed: false, cwd: cwd.clone(), items: 0, interrupted: false, closed: false, words: String::new() };
    let mut turns = 0u32;
    while let Ok(v) = f.rx.recv() {
        let Some(method) = v["method"].as_str() else { continue };
        keep(&json!({"rpc": {"method": method, "params": v["params"]}}));
        match method {
            "initialize" => out(json!({"id": v["id"], "result": {"userAgent": "neko-fake-codex/9.9.9"}})),
            "thread/start" | "thread/resume" => {
                let given = v["params"]["threadId"].as_str().map(str::to_owned);
                if method == "thread/resume" && std::env::var("NEKO_FAKE_SCRIPT").as_deref() == Ok("no-session") {
                    out(json!({"id": v["id"], "error": {"code": -32600, "message": format!("no rollout found for thread id {}", given.clone().unwrap_or_default())}}));
                    continue;
                }
                f.resumed = given.is_some();
                f.thread = given.unwrap_or_else(|| format!("thr_fake_{}_{}", std::process::id(), now_s()));
                let model = v["params"]["model"].as_str().unwrap_or("gpt-fake-1").to_owned();
                out(json!({"id": v["id"], "result": {"thread": {"id": f.thread}, "model": model, "modelProvider": "openai", "cwd": cwd, "approvalPolicy": v["params"]["approvalPolicy"].clone(), "sandbox": {"type": "workspaceWrite"}}}));
            }
            "turn/start" => {
                turns += 1;
                f.turn = format!("turn_{turns}");
                f.words = input_text(&v["params"]["input"]);
                // `no-session` is decided by the words of the run that resumes: a resume whose first words name it fails like a lost conversation.
                out(json!({"id": v["id"], "result": {"turn": {"id": f.turn, "status": "inProgress", "items": []}}}));
                let id = f.item();
                let item = json!({"id": id, "type": "userMessage", "content": [{"type": "text", "text": f.words}]});
                f.started(item.clone());
                f.completed(item);
                f.play();
                // The server stays up until its client closes stdin, as the real one does.
                while !f.closed {
                    match f.rx.recv() {
                        Ok(m) => {
                            f.handle(&m);
                        }
                        Err(_) => f.closed = true,
                    }
                }
                if let Some(ms) = std::env::var("NEKO_FAKE_LINGER_MS").ok().and_then(|v| v.parse::<u64>().ok()) {
                    std::thread::sleep(Duration::from_millis(ms));
                }
                return;
            }
            _ => {}
        }
    }
}
