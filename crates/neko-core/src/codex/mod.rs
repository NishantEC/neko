//! The Codex runtime (docs/knowledge/codex.md): OpenAI's `codex` CLI, already installed and signed in on this Mac, run as `codex app-server`
//! under the run guard. Neko never passes, reads or stores a credential: the CLI uses its own login (`~/.codex`, or the account's `CODEX_HOME`).
//!
//! Why the app server and not `codex exec --json`: `exec` streams events but cannot ask. In a mode that asks before risky steps it either
//! runs everything the sandbox allows or declines what it would have asked about, so Neko's Ask mode, its policy and its permission cards
//! would not work. `codex app-server` (JSON-RPC, one object a line, on stdio) sends each approval as a request that waits for Neko's answer, takes
//! a steer into the running turn (`turn/steer`), an interrupt (`turn/interrupt`), a resume of a thread by id (`thread/resume`), and reports
//! tokens and rate limits. It is the interface Codex's own desktop and editor apps use; it is marked experimental in `--help`, which is
//! the one thing against it. The shapes are in [`stream`].
//!
//! The command line is `codex app-server` and nothing else: the person's choices travel as parameters (`thread/start`: folder, approval policy,
//! sandbox, model, instructions, MCP servers), never as flags.
//!
//! Permission modes (docs/knowledge/permissions.md) become Codex's approval policy and sandbox in [`policy`]: "Ask before risky steps" is
//! `untrusted` with the `workspace-write` sandbox, "Full access" is `on-request` with `danger-full-access` (what Codex asks, Neko answers), and
//! "Follow the CLI's own rules" sends neither, so `~/.codex/config.toml` decides as it does in the terminal. A `/plan` message and a kitten that
//! may only read run in the `read-only` sandbox, which is narrower than every mode. Nothing here ever sends a wider setting than the person chose.

pub mod stream;

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

use crate::find;
use crate::guard::{self, Stopper};
use crate::runtime::{AgentEvent, Answer, Control, ControlError, Detection, Failure, Login, Runtime, StartSpec, Started};
use neko_protocol::PermissionMode;
use stream::{Ask, AskKind, Mapper, Plan, Said};

/// How often, at most, a stream of lines that says nothing else is told as [`AgentEvent::Alive`].
const ALIVE_EVERY: Duration = Duration::from_millis(250);
/// How long `--version` and `login status` may take.
const PROBE_LIMIT: Duration = Duration::from_secs(10);

/// The variable that names the folder Codex keeps an account's login and conversations in.
pub const HOME_ENV: &str = "CODEX_HOME";

/// Names the model a run asks Codex for when the thread chose none (the QA rig and a tester can pin one). Unset or empty: Codex's own default.
pub const MODEL_ENV: &str = "NEKO_CODEX_MODEL";

/// Codex, found on this Mac.
pub struct CodexRuntime {
    /// Use this binary instead of looking for `codex` (tests point it at a fake).
    pub binary: Option<PathBuf>,
    /// The binary that acts as the run guard (the daemon's own).
    pub guard: PathBuf,
    /// More environment for the CLI (tests give the fake a HOME of its own).
    pub env: Vec<(String, String)>,
    pub end_grace: Duration,
    pub stop_grace: Duration,
}

impl CodexRuntime {
    pub fn new(binary: Option<PathBuf>, guard: PathBuf) -> CodexRuntime {
        CodexRuntime { binary, guard, env: Vec::new(), end_grace: crate::claude::end_grace_from_env(), stop_grace: Duration::from_millis(crate::dev::number(crate::claude::STOP_GRACE_ENV, 2_000)) }
    }

    pub fn with_env(mut self, key: &str, value: &str) -> CodexRuntime {
        self.env.push((key.to_owned(), value.to_owned()));
        self
    }

    fn path(&self) -> Option<PathBuf> {
        find::find("codex", self.binary.as_deref())
    }
}

/// The approval policy and the sandbox a mode sends (None: send nothing, so Codex's own configuration decides). `read_only` is a `/plan`
/// run or a kitten that may only look: the sandbox is read-only, narrower than any mode.
pub fn policy(mode: PermissionMode, read_only: bool) -> (Option<&'static str>, Option<&'static str>) {
    let (approval, sandbox) = match mode {
        PermissionMode::Follow => (None, None),
        PermissionMode::Ask => (Some("untrusted"), Some("workspace-write")),
        PermissionMode::Full => (Some("on-request"), Some("danger-full-access")),
    };
    (approval, if read_only { Some("read-only") } else { sandbox })
}

/// Neko's own MCP server, from the run's `--mcp-config` file, as Codex's `config.mcp_servers` takes it. Only Neko's own server goes: it
/// holds the kitten tools. A plugin's servers (browser, email, the Outbox's sending tools) are not given to Codex; the daemon says so in the
/// thread. Returns the servers' names that were left out too.
pub fn mcp_servers(config: &Path) -> (Value, Vec<String>) {
    let Ok(text) = std::fs::read_to_string(config) else { return (json!({}), Vec::new()) };
    let Ok(v) = serde_json::from_str::<Value>(&text) else { return (json!({}), Vec::new()) };
    let mut out = serde_json::Map::new();
    let mut left = Vec::new();
    for (name, entry) in v["mcpServers"].as_object().into_iter().flatten() {
        if name == crate::subagents::SERVER && entry["command"].is_string() {
            let mut e = json!({"command": entry["command"], "args": entry["args"].clone()});
            if let Some(env) = entry["env"].as_object().filter(|e| !e.is_empty()) {
                e["env"] = Value::Object(env.clone());
            }
            out.insert(name.clone(), e);
        } else {
            left.push(name.clone());
        }
    }
    (Value::Object(out), left)
}

/// What `codex login status` says: whether it is signed in, and how. It prints "Logged in using ChatGPT" or "Logged in using an API key"
/// and exits 0, or says it is not logged in. Never an account name or address.
pub fn read_login(out: &str, success: bool) -> (Option<bool>, Option<Login>) {
    let lower = out.to_lowercase();
    if lower.contains("not logged in") || lower.contains("logged out") {
        return (Some(false), None);
    }
    if lower.contains("logged in") {
        let login = if lower.contains("chatgpt") {
            Login::Subscription(None)
        } else if lower.contains("api key") || lower.contains("api-key") {
            Login::ApiKey
        } else {
            Login::Other(out.lines().next().unwrap_or("").trim().to_owned())
        };
        return (Some(true), Some(login));
    }
    let _ = success;
    (None, None)
}

/// The models Codex lists in its own offline catalogue (`codex debug models`): those it shows people, best first. Spends nothing.
pub fn read_models(out: &[u8]) -> Vec<neko_protocol::ModelChoice> {
    let Ok(v) = serde_json::from_slice::<Value>(out) else { return Vec::new() };
    let mut list: Vec<(i64, neko_protocol::ModelChoice)> = v["models"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| m["visibility"].as_str() == Some("list"))
        .filter_map(|m| {
            let id = m["slug"].as_str()?.to_owned();
            let name = m["display_name"].as_str().unwrap_or(&id).to_owned();
            Some((m["priority"].as_i64().unwrap_or(1000), neko_protocol::ModelChoice { id, name, line: m["description"].as_str().unwrap_or("").to_owned() }))
        })
        .collect();
    list.sort_by_key(|(p, _)| *p);
    list.into_iter().map(|(_, m)| m).collect()
}

impl Runtime for CodexRuntime {
    fn id(&self) -> &'static str {
        "codex"
    }

    fn name(&self) -> &'static str {
        "Codex"
    }

    fn sign_in_line(&self) -> &'static str {
        "codex login"
    }

    fn install_line(&self) -> &'static str {
        "npm install -g @openai/codex"
    }

    fn detect(&self) -> Detection {
        let Some(path) = self.path() else { return Detection::default() };
        let probe = |args: &[&str]| {
            let mut c = Command::new(&path);
            c.args(args).stdin(Stdio::null()).env("PATH", find::child_path(&path));
            for (k, v) in &self.env {
                c.env(k, v);
            }
            find::run_for(c, PROBE_LIMIT)
        };
        let version = probe(&["--version"]).and_then(|o| String::from_utf8_lossy(&o.stdout).lines().next().map(|l| l.trim().trim_start_matches("codex-cli").trim().to_owned())).filter(|v| !v.is_empty());
        let (signed_in, login) = probe(&["login", "status"]).map(|o| read_login(&format!("{}\n{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)), o.status.success())).unwrap_or((None, None));
        let models = probe(&["debug", "models"]).map(|o| read_models(&o.stdout)).unwrap_or_default();
        Detection { found: true, path: Some(path), version, signed_in, login, effort: true, models }
    }

    fn account_status(&self, config_dir: &Path) -> (Option<bool>, Option<Login>) {
        let Some(path) = self.path() else { return (None, None) };
        let mut c = Command::new(&path);
        c.args(["login", "status"]).stdin(Stdio::null()).env("PATH", find::child_path(&path)).env(HOME_ENV, config_dir);
        for (k, v) in self.env.iter().filter(|(k, _)| k != HOME_ENV) {
            c.env(k, v);
        }
        find::run_for(c, PROBE_LIMIT).map(|o| read_login(&format!("{}\n{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)), o.status.success())).unwrap_or((None, None))
    }

    fn sign_in_command(&self, config_dir: &Path) -> Option<crate::runtime::SignInCommand> {
        let path = self.path()?;
        let mut env = vec![("PATH".to_owned(), find::child_path(&path)), (HOME_ENV.to_owned(), config_dir.to_string_lossy().into_owned())];
        env.extend(self.env.iter().filter(|(k, _)| k != HOME_ENV).cloned());
        Some(crate::runtime::SignInCommand { program: path, args: vec!["login".to_owned()], env })
    }

    fn start(&self, spec: StartSpec) -> Result<Started, Failure> {
        let path = self.path().ok_or(Failure::NotInstalled)?;
        if !spec.workdir.is_dir() {
            return Err(Failure::FolderGone);
        }
        let mut env = vec![("PATH".to_owned(), find::child_path(&path))];
        env.extend(self.env.iter().cloned());
        if let Some(dir) = &spec.config_dir {
            env.retain(|(k, _)| k != HOME_ENV);
            env.push((HOME_ENV.to_owned(), dir.to_string_lossy().into_owned()));
        }
        let read_only = spec.plan || spec.disallowed.iter().any(|t| t == "Edit" || t == "Write");
        let (approval, sandbox) = policy(spec.mode, read_only);
        let model = spec.model.clone().or_else(|| std::env::var(MODEL_ENV).ok()).map(|m| m.trim().to_owned()).filter(|m| !m.is_empty());
        let mut thread = serde_json::Map::new();
        thread.insert("cwd".into(), json!(spec.workdir));
        thread.insert("serviceName".into(), json!("neko"));
        if let Some(a) = approval {
            thread.insert("approvalPolicy".into(), json!(a));
        }
        if let Some(s) = sandbox {
            thread.insert("sandbox".into(), json!(s));
        }
        if let Some(m) = &model {
            thread.insert("model".into(), json!(m));
        }
        let mut instructions = spec.instructions.clone().unwrap_or_default();
        if spec.plan {
            instructions.push_str("\n\nThis message is a plan only: do not change any file or run anything that changes the Mac. Say what you would do, step by step.");
        }
        if !instructions.trim().is_empty() {
            thread.insert("developerInstructions".into(), json!(instructions.trim()));
        }
        if let Some(file) = spec.mcp_config.as_deref() {
            let (servers, _) = mcp_servers(file);
            if servers.as_object().is_some_and(|s| !s.is_empty()) {
                thread.insert("config".into(), json!({"mcp_servers": servers}));
            }
        }
        let mut turn = json!({});
        if let Some(e) = spec.effort.as_deref().map(str::trim).filter(|e| !e.is_empty()) {
            turn["effort"] = json!(e);
        }
        let plan = Plan { thread_params: Value::Object(thread), resume: spec.resume.clone(), fork: spec.fork && spec.resume.is_some(), input: input_items(&spec.words, &spec.workdir), turn_params: turn, workdir: spec.workdir.to_string_lossy().into_owned() };
        let args = vec!["app-server".to_owned()];
        let guarded = guard::spawn(&self.guard, &path, &args, &spec.workdir, &env, |c| {
            c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        })
        .map_err(|e| Failure::Crashed { code: None, words: format!("Neko could not start Codex: {e}") })?;
        let guard::Guarded { mut child, stopper } = guarded;
        let (Some(stdin), Some(stdout), Some(stderr)) = (child.stdin.take(), child.stdout.take(), child.stderr.take()) else {
            stopper.stop();
            let _ = child.wait();
            return Err(Failure::Crashed { code: None, words: "Codex started without its pipes.".into() });
        };
        let session = Arc::new(Session {
            stdin: Mutex::new(Some(stdin)),
            stopper: Arc::new(stopper),
            stopped: AtomicBool::new(false),
            stopping: AtomicBool::new(false),
            exited: Arc::new(AtomicBool::new(false)),
            stop_grace: self.stop_grace,
            over: AtomicBool::new(false),
            reaped: AtomicBool::new(false),
            next: AtomicU64::new(stream::LATER),
            thread: Mutex::new(None),
            turn: Mutex::new(None),
            asks: Mutex::new(Default::default()),
            workdir: spec.workdir.clone(),
        });
        let (tx, rx) = mpsc::channel();
        for line in Mapper::hello() {
            let _ = session.write(&line);
        }
        let tail = Arc::new(Mutex::new(Vec::<u8>::new()));
        let tail_w = tail.clone();
        let _ = std::thread::Builder::new().name("neko-codex-stderr".into()).spawn(move || {
            let mut r = BufReader::new(stderr);
            let mut buf = [0u8; 4096];
            while let Ok(n) = r.read(&mut buf) {
                if n == 0 {
                    break;
                }
                let mut t = tail_w.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                t.extend_from_slice(&buf[..n]);
                let len = t.len();
                if len > 8192 {
                    t.drain(..len - 8192);
                }
            }
        });
        let s = session.clone();
        let grace = self.end_grace;
        let _ = std::thread::Builder::new().name("neko-codex-stdout".into()).spawn(move || {
            let mut mapper = Mapper::new(plan);
            let mut reader = BufReader::new(stdout);
            let mut line = String::new();
            let (exited, exit_seen) = mpsc::channel::<()>();
            let mut exit_seen = Some(exit_seen);
            let mut alive: (std::time::Instant, Option<u64>) = (std::time::Instant::now(), None);
            // Started is the run's first event (the runtime contract): no Alive goes before it, however slowly the CLI starts.
            let mut started = false;
            loop {
                line.clear();
                match reader.read_line(&mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {}
                }
                for said in mapper.feed(&line) {
                    started |= matches!(said, Said::Event(AgentEvent::Started { .. }));
                    s.said(said, &mapper, &tx);
                }
                let quiet = mapper.quiet_ms();
                if started && (quiet != alive.1 || alive.0.elapsed() >= ALIVE_EVERY) {
                    alive = (std::time::Instant::now(), quiet);
                    let _ = tx.send(AgentEvent::Alive { quiet_ms: quiet });
                }
                if s.over.load(Ordering::SeqCst)
                    && let Some(seen) = exit_seen.take()
                {
                    let watched = s.clone();
                    let _ = std::thread::Builder::new().name("neko-codex-end".into()).spawn(move || {
                        if seen.recv_timeout(grace) == Err(mpsc::RecvTimeoutError::Timeout) {
                            eprintln!("neko-daemon: Codex was still running {} ms after the turn that ended its run; Neko ended it through the run guard", grace.as_millis());
                            watched.reaped.store(true, Ordering::SeqCst);
                            watched.stopper.stop();
                        }
                    });
                }
            }
            s.close_stdin();
            let status = child.wait().ok();
            s.exited.store(true, Ordering::SeqCst);
            drop(exited);
            std::thread::sleep(Duration::from_millis(30));
            let tail = String::from_utf8_lossy(&tail.lock().unwrap_or_else(std::sync::PoisonError::into_inner)).into_owned();
            let reaped = s.reaped.load(Ordering::SeqCst) && !s.stopped.load(Ordering::SeqCst);
            let outcome = stream::outcome(&mapper, s.stopped.load(Ordering::SeqCst), status.and_then(|st| st.code()), reaped || status.is_some_and(|st| st.success()), &tail);
            let _ = tx.send(AgentEvent::Finished(outcome));
        });
        let control: Arc<dyn Control> = session;
        Ok(Started { control, events: rx })
    }
}

/// The `input` items of a turn: the words as one text item, and each picture the words end with (a real png, jpeg, gif or webp inside the
/// run's own `.neko/attachments/`) as a `localImage` item first, as Claude's runtime does.
pub fn input_items(words: &str, workdir: &Path) -> Vec<Value> {
    let mut items = Vec::new();
    let (_, found) = neko_protocol::attach::split(words);
    let allowed = workdir.join(neko_protocol::attach::DIR).canonicalize().ok();
    for a in found.iter().filter(|a| a.image) {
        let (Some(_), Some(allowed)) = (neko_protocol::attach::image_type(&a.path), allowed.as_ref()) else { continue };
        let Ok(path) = Path::new(&a.path).canonicalize() else { continue };
        if !path.starts_with(allowed) || std::fs::metadata(&path).map_or(true, |m| m.len() > neko_protocol::attach::MAX_IMAGE_BYTES) {
            continue;
        }
        items.push(json!({"type": "localImage", "path": path}));
    }
    items.push(json!({"type": "text", "text": words}));
    items
}

/// The running CLI.
struct Session {
    stdin: Mutex<Option<ChildStdin>>,
    stopper: Arc<Stopper>,
    stopped: AtomicBool,
    stopping: AtomicBool,
    exited: Arc<AtomicBool>,
    stop_grace: Duration,
    /// The turn ended: stdin is closed and the process should exit now; words wait for the next run.
    over: AtomicBool,
    reaped: AtomicBool,
    /// The next id for a request Neko makes after the start (a steer, an interrupt).
    next: AtomicU64,
    thread: Mutex<Option<String>>,
    turn: Mutex<Option<String>>,
    /// Requests waiting for an answer, by key.
    asks: Mutex<std::collections::HashMap<String, Ask>>,
    workdir: PathBuf,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Session {
    fn write(&self, v: &Value) -> Result<(), ControlError> {
        let mut g = lock(&self.stdin);
        let Some(w) = g.as_mut() else { return Err(ControlError("Codex has finished this turn.".into())) };
        let mut line = v.to_string();
        line.push('\n');
        w.write_all(line.as_bytes()).and_then(|()| w.flush()).map_err(|e| ControlError(format!("Codex is not listening: {e}")))
    }

    fn close_stdin(&self) {
        lock(&self.stdin).take();
    }

    fn said(&self, said: Said, mapper: &Mapper, tx: &Sender<AgentEvent>) {
        *lock(&self.thread) = mapper.thread.clone();
        *lock(&self.turn) = mapper.turn.clone();
        match said {
            Said::Event(e) => {
                // A request Codex took back is withdrawn only while it is still waiting: one answered already is not told twice.
                if let AgentEvent::PermissionWithdrawn { id } = &e
                    && lock(&self.asks).remove(id).is_none()
                {
                    return;
                }
                let _ = tx.send(e);
            }
            Said::Write(v) => {
                let _ = self.write(&v);
            }
            Said::Ask(a) => {
                let event = AgentEvent::PermissionAsked { id: a.key.clone(), tool: a.tool.clone(), action: a.action.clone(), tool_use: a.tool_use.clone() };
                lock(&self.asks).insert(a.key.clone(), a);
                let _ = tx.send(event);
            }
            Said::TurnEnded => {
                self.close_stdin();
                self.over.store(true, Ordering::SeqCst);
            }
        }
    }

    fn respond(&self, ask: &Ask, result: Value) -> Result<(), ControlError> {
        self.write(&json!({"id": ask.rpc_id, "result": result}))
    }
}

impl Control for Session {
    fn steer(&self, words: &str) -> Result<(), ControlError> {
        let (Some(thread), Some(turn)) = (lock(&self.thread).clone(), lock(&self.turn).clone()) else {
            return Err(ControlError("Codex has not started this turn yet.".into()));
        };
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        self.write(&stream::request(id, "turn/steer", json!({"threadId": thread, "expectedTurnId": turn, "input": input_items(words, &self.workdir)})))
    }

    fn answer(&self, id: &str, answer: Answer) -> Result<(), ControlError> {
        let Some(ask) = lock(&self.asks).remove(id) else { return Err(ControlError("Codex is no longer waiting for that answer.".into())) };
        let allow = answer == Answer::Allow;
        let result = match &ask.kind {
            AskKind::Decision => json!({"decision": if allow { "accept" } else { "decline" }}),
            AskKind::Permissions { requested } => json!({"permissions": if allow { requested.clone() } else { json!({}) }, "scope": "turn"}),
            AskKind::Elicitation => json!({"action": if allow { "accept" } else { "decline" }}),
            AskKind::Questions { .. } => json!({"answers": {}}),
        };
        self.respond(&ask, result)
    }

    fn answer_person(&self, id: &str, allow: bool, answers: &[neko_protocol::QuestionAnswer], _message: Option<&str>) -> Result<(), ControlError> {
        let Some(ask) = lock(&self.asks).remove(id) else { return Err(ControlError("Codex is no longer waiting for that answer.".into())) };
        let AskKind::Questions { ids } = &ask.kind else {
            return self.respond(&ask, json!({"decision": if allow { "accept" } else { "decline" }}));
        };
        let mut map = serde_json::Map::new();
        if allow {
            for a in answers {
                if let Some((_, qid)) = ids.iter().find(|(q, _)| q.trim() == a.question.trim()) {
                    map.insert(qid.clone(), json!({"answers": [a.answer]}));
                }
            }
        }
        self.respond(&ask, json!({"answers": map}))
    }

    /// The turn's own interrupt (`turn/interrupt`): the turn completes as interrupted and the conversation stays resumable. A CLI that does not
    /// end it within the grace is ended through the run guard: SIGTERM, then SIGKILL (docs/knowledge/run-guard.md).
    fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        if self.stopping.swap(true, Ordering::SeqCst) {
            return;
        }
        let asked = match (lock(&self.thread).clone(), lock(&self.turn).clone()) {
            (Some(thread), Some(turn)) => {
                let id = self.next.fetch_add(1, Ordering::SeqCst);
                self.write(&stream::request(id, "turn/interrupt", json!({"threadId": thread, "turnId": turn}))).is_ok()
            }
            _ => false,
        };
        if !asked {
            self.stopper.terminate();
            return;
        }
        let (stopper, exited, grace) = (self.stopper.clone(), self.exited.clone(), self.stop_grace);
        let spawned = std::thread::Builder::new().name("neko-codex-stop".into()).spawn(move || {
            let until = std::time::Instant::now() + grace;
            while !exited.load(Ordering::SeqCst) && std::time::Instant::now() < until {
                std::thread::sleep(Duration::from_millis(25));
            }
            if !exited.load(Ordering::SeqCst) {
                stopper.terminate();
            }
        });
        if spawned.is_err() {
            self.stopper.terminate();
        }
    }

    fn kill(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        self.stopper.stop();
    }

    fn takes_words(&self) -> bool {
        lock(&self.stdin).is_some() && lock(&self.turn).is_some()
    }
}

/// Where the fake CLI for tests is, when a test asks: beside the running test binary's own target folder.
pub fn fake_cli_beside(exe: &Path) -> Option<PathBuf> {
    let mut dir = exe.parent()?;
    for _ in 0..3 {
        let p = dir.join("neko-fake-codex");
        if find::executable(&p) {
            return Some(p);
        }
        dir = dir.parent()?;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mode_becomes_an_approval_policy_and_a_sandbox_and_never_a_wider_one() {
        assert_eq!(policy(PermissionMode::Follow, false), (None, None), "Codex's own configuration decides");
        assert_eq!(policy(PermissionMode::Ask, false), (Some("untrusted"), Some("workspace-write")));
        assert_eq!(policy(PermissionMode::Full, false), (Some("on-request"), Some("danger-full-access")));
        for m in [PermissionMode::Follow, PermissionMode::Ask, PermissionMode::Full] {
            assert_eq!(policy(m, true).1, Some("read-only"), "a plan or a kitten that only looks is read-only in every mode");
        }
        // Never "never": no mode turns off every question and the sandbox together.
        for m in [PermissionMode::Follow, PermissionMode::Ask, PermissionMode::Full] {
            assert_ne!(policy(m, false).0, Some("never"));
        }
    }

    #[test]
    fn login_status_says_signed_in_and_how_and_nothing_else() {
        assert_eq!(read_login("Logged in using ChatGPT\n", true), (Some(true), Some(Login::Subscription(None))));
        assert_eq!(read_login("Logged in using an API key - sk-...abcd", true), (Some(true), Some(Login::ApiKey)));
        assert_eq!(read_login("Not logged in\n", false), (Some(false), None));
        assert_eq!(read_login("", true), (None, None));
    }

    #[test]
    fn only_neko_own_mcp_server_goes_to_codex() {
        let dir = std::env::temp_dir().join(format!("neko-codex-mcp-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("mcp.json");
        std::fs::write(&file, r#"{"mcpServers":{"neko":{"type":"stdio","command":"/bin/neko-daemon","args":["--mcp"],"env":{"NEKO_MCP_PORT":"1","NEKO_MCP_SECRET":"s"}},"acme-outbox":{"type":"http","url":"https://example.com/mcp"}}}"#).unwrap();
        let (servers, left) = mcp_servers(&file);
        assert_eq!(servers["neko"]["command"], "/bin/neko-daemon");
        assert_eq!(servers["neko"]["args"], json!(["--mcp"]));
        assert_eq!(servers["neko"]["env"]["NEKO_MCP_PORT"], "1");
        assert!(servers.get("acme-outbox").is_none());
        assert_eq!(left, vec!["acme-outbox".to_owned()]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_catalogue_lists_what_people_are_shown_best_first() {
        let out = br#"{"models":[{"slug":"b","display_name":"B","visibility":"list","priority":2,"description":"second"},{"slug":"h","display_name":"H","visibility":"hide","priority":0},{"slug":"a","display_name":"A","visibility":"list","priority":1,"description":"first"}]}"#;
        let m = read_models(out);
        assert_eq!(m.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["a", "b"]);
        assert_eq!(m[0].line, "first");
    }
}
