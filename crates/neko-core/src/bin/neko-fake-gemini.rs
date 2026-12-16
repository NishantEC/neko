//! `neko-fake-gemini`: a stand-in for the `gemini` CLI, for tests and scenes only. It never calls a model.
//!
//! It speaks what `gemini --acp` speaks on stdio (the Agent Client Protocol: JSON-RPC 2.0, one object a line; docs/knowledge/gemini.md) and plays a
//! script picked by a token in the person's words, `[fake:NAME]` or `[fake:NAME:ARG]` (else `NEKO_FAKE_SCRIPT`, else `plain`). The same names
//! the fake Claude and the fake Codex have, for the ones Gemini can play:
//!
//! | Script | What it does |
//! | --- | --- |
//! | `plain` | A short answer, streamed, with a thought first and token usage. Resumed, it says it remembers and repeats the words. |
//! | `permission` | A shell step (`cargo test`) and its permission request; allowed, it runs ("The tests pass."); refused, "Okay, I did not run the tests." Under `--approval-mode yolo` it asks nothing and runs. |
//! | `edit` | A file edit step (`README.md`) and its permission request; allowed, it really appends a line to `README.md`. |
//! | `slow` | A word every 200 ms for ten minutes (to be cancelled). |
//! | `work:SECS` | SECS seconds (default 6) of steps, 250 ms apart. A second prompt is not read (Gemini has no steer): it is answered after the turn. |
//! | `limit` | Out of quota: the prompt fails with code 429 and "Your quota will reset after 1h.", no model call. |
//! | `usage:KEY=N,...` | A short answer reporting usage `in`, `out`, `read` (cached) and `think`. |
//! | `signin` | Not signed in: the prompt fails "Authentication required." |
//! | `no-session` | Only as `NEKO_FAKE_SCRIPT=no-session` in its environment: `session/load` fails, as a conversation Gemini no longer has. |
//! | `crash` | Says something on stderr and exits with code 3 when the prompt arrives. |
//! | `stall` | Takes the prompt, then says nothing. |
//!
//! A `<neko-handoff>`, `<neko-fork-summary>` or `<neko-instructions>` block in the words is context, never a script.
//!
//! `NEKO_FAKE_RECORD` names a file it appends one JSON line each to: `{"argv","cwd","gemini_cli_home","force_file_storage","no_browser","home"}` when
//! it starts, then `{"rpc": {"method","params"}}` for every request or notification it reads (`session/new` and `session/load` carry the folder and the
//! MCP servers; `session/prompt` the words) and `{"answer": ...}` for each answer to its own requests. With no arguments it is the interactive
//! sign-in the person finishes in a terminal: it writes `oauth_creds.json` in the account's `.gemini` and ends. A login exists when that file does.
//! `session/load` also streams an old conversation back, as the real one does.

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
    out(json!({"jsonrpc": "2.0", "method": method, "params": params}));
}

fn reply(id: &Value, result: Value) {
    out(json!({"jsonrpc": "2.0", "id": id, "result": result}));
}

fn fail(id: &Value, code: i64, message: &str) {
    out(json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}));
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
    for tag in ["neko-fork-summary", "neko-handoff", "neko-instructions"] {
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

/// The text of the content blocks of a prompt.
fn prompt_text(prompt: &Value) -> String {
    prompt.as_array().map(|a| a.iter().filter_map(|i| i["text"].as_str()).collect::<Vec<_>>().join("\n")).unwrap_or_default()
}

struct Fake {
    rx: Receiver<Value>,
    session: String,
    resumed: bool,
    cwd: String,
    model: String,
    yolo: bool,
    calls: u32,
    cancelled: bool,
    closed: bool,
    words: String,
    /// The id of the prompt being played, to answer when it ends.
    prompt: Value,
}

impl Fake {
    fn call_id(&mut self) -> String {
        self.calls += 1;
        format!("call-{}", self.calls)
    }

    fn update(&self, u: Value) {
        notify("session/update", json!({"sessionId": self.session, "update": u}));
    }

    fn handle(&mut self, v: &Value) -> Option<Value> {
        if let Some(m) = v["method"].as_str() {
            keep(&json!({"rpc": {"method": m, "params": v["params"]}}));
            match m {
                "session/cancel" => self.cancelled = true,
                "session/set_mode" => reply(&v["id"], json!({})),
                _ => {}
            }
            return None;
        }
        keep(&json!({"answer": v}));
        Some(v.clone())
    }

    /// Reads what arrives for `d`; a cancel ends the wait early.
    fn nap(&mut self, d: Duration) {
        let end = Instant::now() + d;
        while !self.cancelled && !self.closed {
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

    /// Asks the client something and waits for its answer (None: cancelled or closed).
    fn ask(&mut self, id: i64, params: Value) -> Option<Value> {
        out(json!({"jsonrpc": "2.0", "id": id, "method": "session/request_permission", "params": params}));
        while !self.cancelled && !self.closed {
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

    /// Agent words, streamed in pieces.
    fn say(&mut self, text: &str, pieces: usize, gap: Duration) {
        let chars: Vec<char> = text.chars().collect();
        let size = chars.len().div_ceil(pieces.max(1)).max(1);
        for part in chars.chunks(size) {
            if self.cancelled {
                break;
            }
            self.update(json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": part.iter().collect::<String>()}}));
            self.nap(gap);
        }
    }

    fn usage_update(&self, used: u64) {
        self.update(json!({"sessionUpdate": "usage_update", "used": used, "size": 1_000_000}));
    }

    /// Ends the prompt: its answer, with usage.
    fn end(&mut self, stop: &str, usage: Option<(u64, u64, u64, u64)>) {
        let stop = if self.cancelled { "cancelled" } else { stop };
        let mut r = json!({"stopReason": stop});
        if let Some((i, o, c, t)) = usage {
            r["usage"] = json!({"inputTokens": i, "outputTokens": o, "cachedReadTokens": c, "thoughtTokens": t, "totalTokens": i + o});
            r["_meta"] = json!({"quota": {"token_count": {"input_tokens": i, "output_tokens": o}, "model_usage": [{"model": self.model, "token_count": {"input_tokens": i, "output_tokens": o}}]}});
        }
        reply(&self.prompt, r);
    }

    fn play(&mut self) {
        let words = self.words.clone();
        let (script, arg) = pick(&words);
        match script.as_str() {
            "crash" => {
                eprintln!("the fake Gemini crashed");
                std::process::exit(3);
            }
            "stall" => {
                while !self.cancelled && !self.closed {
                    self.nap(Duration::from_millis(100));
                }
                self.end("cancelled", None);
            }
            "signin" => fail(&self.prompt, -32000, "Authentication required."),
            "limit" | "usage-limit" => fail(&self.prompt, 429, "You have exhausted your daily quota on this model. Your quota will reset after 1h."),
            "slow" => {
                let end = Instant::now() + fake_minute() * 10;
                let mut i = 0;
                while !self.cancelled && !self.closed && Instant::now() < end {
                    self.update(json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": format!("slow{i} ")}}));
                    i += 1;
                    self.nap(Duration::from_millis(200));
                }
                self.end("end_turn", None);
            }
            "work" => {
                let secs: f64 = arg.split(':').next().and_then(|s| s.parse().ok()).unwrap_or(6.0);
                let end = Instant::now() + Duration::from_secs_f64(secs);
                let mut n = 1;
                while !self.cancelled && !self.closed && Instant::now() < end {
                    self.say(&format!("step {n} "), 1, Duration::from_millis(1));
                    n += 1;
                    self.nap(Duration::from_millis(250));
                }
                self.usage_update(2_000);
                self.end("end_turn", Some((100, 20, 0, 0)));
            }
            "permission" => {
                let id = self.call_id();
                let content = json!([]);
                self.update(json!({"sessionUpdate": "tool_call", "toolCallId": id, "status": if self.yolo { "in_progress" } else { "pending" }, "title": "cargo test", "content": content, "kind": "execute"}));
                let allowed = if self.yolo {
                    true
                } else {
                    let a = self.ask(0, json!({"sessionId": self.session, "options": [{"optionId": "proceed_always", "name": "Allow for this session", "kind": "allow_always"}, {"optionId": "proceed_once", "name": "Allow", "kind": "allow_once"}, {"optionId": "cancel", "name": "Reject", "kind": "reject_once"}], "toolCall": {"toolCallId": id, "status": "pending", "title": "cargo test", "content": [], "kind": "execute"}}));
                    let Some(a) = a else { return self.end("cancelled", None) };
                    a["result"]["outcome"]["optionId"] == "proceed_once"
                };
                if allowed {
                    self.update(json!({"sessionUpdate": "tool_call_update", "toolCallId": id, "status": "completed", "content": [{"type": "content", "content": {"type": "text", "text": "test result: ok. 3 passed"}}], "kind": "execute"}));
                } else {
                    self.update(json!({"sessionUpdate": "tool_call_update", "toolCallId": id, "status": "failed", "content": [{"type": "content", "content": {"type": "text", "text": "Tool \"run_shell_command\" was canceled by the user."}}], "kind": "execute"}));
                }
                self.say(if allowed { "The tests pass." } else { "Okay, I did not run the tests." }, 3, Duration::from_millis(15));
                self.end("end_turn", Some((900, 30, 0, 0)));
            }
            "edit" => {
                let id = self.call_id();
                let path = format!("{}/README.md", self.cwd);
                let diff = json!({"type": "diff", "path": path, "oldText": "old", "newText": "new", "_meta": {"kind": "modify"}});
                self.update(json!({"sessionUpdate": "tool_call", "toolCallId": id, "status": "pending", "title": "Editing README.md", "content": [diff.clone()], "locations": [{"path": path}], "kind": "edit"}));
                let allowed = if self.yolo {
                    true
                } else {
                    let a = self.ask(1, json!({"sessionId": self.session, "options": [{"optionId": "proceed_once", "name": "Allow", "kind": "allow_once"}, {"optionId": "cancel", "name": "Reject", "kind": "reject_once"}], "toolCall": {"toolCallId": id, "status": "pending", "title": "Editing README.md", "content": [diff], "locations": [{"path": path}], "kind": "edit"}}));
                    let Some(a) = a else { return self.end("cancelled", None) };
                    a["result"]["outcome"]["optionId"] == "proceed_once"
                };
                if allowed && let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
                    let _ = writeln!(f, "Edited by the fake Gemini.");
                }
                self.update(json!({"sessionUpdate": "tool_call_update", "toolCallId": id, "status": if allowed { "completed" } else { "failed" }, "kind": "edit"}));
                self.say(if allowed { "Edited README.md." } else { "Okay, I left README.md alone." }, 2, Duration::from_millis(15));
                self.end("end_turn", Some((900, 30, 0, 0)));
            }
            "usage" => {
                let mut kv = std::collections::HashMap::new();
                for pair in arg.split(',') {
                    if let Some((k, v)) = pair.split_once('=') {
                        kv.insert(k.to_owned(), v.parse::<u64>().unwrap_or(0));
                    }
                }
                let g = |k: &str| kv.get(k).copied().unwrap_or(0);
                self.say("Done.", 1, Duration::from_millis(1));
                self.usage_update(g("in"));
                self.end("end_turn", Some((g("in"), g("out"), g("read"), g("think"))));
            }
            _ => {
                let text = if self.resumed {
                    format!("I remember our conversation {}. You said: {}", self.session, words.trim())
                } else {
                    "Hello from the fake **Gemini**. Nothing was changed.".to_owned()
                };
                self.update(json!({"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": "**Reading the question**\nIt is a greeting."}}));
                self.say(&text, 5, Duration::from_millis(15));
                self.usage_update(1_200);
                self.end("end_turn", Some((1200, 40, 800, 0)));
            }
        }
    }
}

fn main() {
    neko_core::guard::run_if_requested();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dir = std::env::var("GEMINI_CLI_HOME").ok().filter(|d| !d.is_empty());
    let home = std::env::var("HOME").ok();
    if args.iter().any(|a| a == "--version" || a == "-v") {
        println!("9.9.9");
        return;
    }
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("Usage: gemini [options] [command]\n\nOptions:\n  -m, --model   Model\n  --approval-mode   default, auto_edit, yolo, plan\n  --acp   Starts the agent in ACP mode\n  --experimental-acp   deprecated");
        return;
    }
    if !args.iter().any(|a| a == "--acp" || a == "--experimental-acp") {
        // The interactive sign-in: the person picks how and finishes in the browser; here the login is a file in the account's `.gemini`.
        keep(&json!({"sign_in": {"GEMINI_CLI_HOME": dir, "force_file_storage": std::env::var("GEMINI_FORCE_FILE_STORAGE").ok()}}));
        let base = dir.clone().or(home).unwrap_or_default();
        let g = std::path::Path::new(&base).join(".gemini");
        let _ = std::fs::create_dir_all(&g);
        let _ = std::fs::write(g.join("oauth_creds.json"), "{}");
        println!("Signed in (the fake does not open a browser).");
        return;
    }
    let cwd = std::env::current_dir().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
    keep(&json!({"argv": args, "cwd": cwd, "gemini_cli_home": dir, "force_file_storage": std::env::var("GEMINI_FORCE_FILE_STORAGE").ok(), "no_browser": std::env::var("NO_BROWSER").ok(), "home": home}));
    let flag = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    let model = flag("--model").or_else(|| flag("-m")).unwrap_or_else(|| "gemini-2.5-pro".to_owned());
    let yolo = flag("--approval-mode").as_deref() == Some("yolo");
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
    let mut f = Fake { rx, session: String::new(), resumed: false, cwd: cwd.clone(), model, yolo, calls: 0, cancelled: false, closed: false, words: String::new(), prompt: Value::Null };
    while let Ok(v) = f.rx.recv() {
        let Some(method) = v["method"].as_str() else { continue };
        keep(&json!({"rpc": {"method": method, "params": v["params"]}}));
        match method {
            "initialize" => reply(&v["id"], json!({"protocolVersion": 1, "authMethods": [], "agentInfo": {"name": "gemini-cli", "title": "Gemini CLI", "version": "9.9.9"}, "agentCapabilities": {"loadSession": true}})),
            "session/new" | "session/load" => {
                let given = v["params"]["sessionId"].as_str().map(str::to_owned);
                if method == "session/load" && std::env::var("NEKO_FAKE_SCRIPT").as_deref() == Ok("no-session") {
                    fail(&v["id"], -32603, &format!("Could not find session {}", given.clone().unwrap_or_default()));
                    continue;
                }
                f.resumed = given.is_some();
                f.session = given.unwrap_or_else(|| format!("sess-fake-{}-{}", std::process::id(), now_s()));
                let mode = if yolo { "yolo" } else { "default" };
                let mut result = json!({"modes": {"availableModes": [], "currentModeId": mode}, "models": {"availableModels": [], "currentModelId": f.model}});
                if method == "session/new" {
                    result["sessionId"] = json!(f.session);
                }
                reply(&v["id"], result);
                if f.resumed {
                    // The real CLI streams the old conversation back, after its answer.
                    f.update(json!({"sessionUpdate": "user_message_chunk", "content": {"type": "text", "text": "an earlier message"}}));
                    f.update(json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "an earlier answer"}}));
                }
            }
            "session/set_mode" => reply(&v["id"], json!({})),
            "session/prompt" => {
                f.prompt = v["id"].clone();
                f.words = prompt_text(&v["params"]["prompt"]);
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
