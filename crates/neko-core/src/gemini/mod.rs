//! The Gemini runtime (docs/knowledge/gemini.md): Google's `gemini` CLI, already installed and signed in on this Mac, run as `gemini --acp` under
//! the run guard. Neko never passes, reads or stores a credential: the CLI uses its own login (`~/.gemini`, or the account's `GEMINI_CLI_HOME`).
//!
//! Why ACP (the Agent Client Protocol) and not `gemini -p --output-format stream-json`: `-p` streams events but cannot ask. It either runs what its
//! approval mode allows or refuses what it would have asked about, so Neko's Ask mode, its policy and its permission cards would not work.
//! `gemini --acp` (JSON-RPC, one object a line, on stdio) streams the same things and sends each approval as a request that waits for Neko's
//! answer (`session/request_permission`), loads a session by id (`session/load`), cancels a turn (`session/cancel`) and takes MCP servers
//! for the session (`session/new`). It is the interface editors use to drive Gemini CLI. What it lacks is a steer (a second prompt aborts the
//! first), a limit snapshot and a cost, so the run says so ([`crate::runtime::Control::takes_words`] is false: words sent while it works are queued).
//! The shapes are in [`stream`].
//!
//! The command line is `gemini --acp`, then the person's choices that only a flag can carry: `--approval-mode` and `--model`. Nothing else.
//!
//! Permission modes (docs/knowledge/permissions.md) become Gemini's approval mode in [`approval_mode`]: "Ask before risky steps" is `default`
//! (Gemini asks before every edit, command and tool of an MCP server, and Neko's policy answers or asks the person), "Full access" is `yolo`,
//! and "Follow the CLI's own rules" sends no flag, so `~/.gemini/settings.json` decides as it does in the terminal. A `/plan` message and a
//! kitten that may only look run in `default` and every request that would change something is refused by Neko at once. Nothing here ever
//! sends a wider setting than the person chose.

pub mod stream;

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use serde_json::{Value, json};

use crate::find;
use crate::guard::{self, Stopper};
use crate::runtime::{AgentEvent, Answer, Control, ControlError, Detection, Failure, Login, Runtime, StartSpec, Started};
use neko_protocol::PermissionMode;
use stream::{Ask, Mapper, Plan, Said};

/// How often, at most, a stream of lines that says nothing else is told as [`AgentEvent::Alive`].
const ALIVE_EVERY: Duration = Duration::from_millis(250);
/// How long `--version` and `--help` may take.
const PROBE_LIMIT: Duration = Duration::from_secs(10);

/// The variable that names the folder whose `.gemini` holds an account's login, settings and conversations (the CLI's own "home").
pub const HOME_ENV: &str = "GEMINI_CLI_HOME";
/// With this set, the CLI keeps its OAuth login in a file inside that `.gemini` instead of the Mac's shared keychain item, which is the only
/// thing that makes two Google logins on one Mac possible.
pub const FILE_STORAGE_ENV: &str = "GEMINI_FORCE_FILE_STORAGE";

/// Names the model a run asks Gemini for when the thread chose none (the QA rig and a tester can pin one). Unset or empty: Gemini's own default.
pub const MODEL_ENV: &str = "NEKO_GEMINI_MODEL";

/// The macOS keychain item Gemini CLI keeps its OAuth login in (service name). Only asked whether it exists; never read.
const KEYCHAIN_SERVICE: &str = "gemini-cli-oauth";

/// Gemini CLI, found on this Mac.
pub struct GeminiRuntime {
    /// Use this binary instead of looking for `gemini` (tests point it at a fake).
    pub binary: Option<PathBuf>,
    /// The binary that acts as the run guard (the daemon's own).
    pub guard: PathBuf,
    /// More environment for the CLI (tests give the fake a HOME of its own).
    pub env: Vec<(String, String)>,
    pub end_grace: Duration,
    pub stop_grace: Duration,
}

impl GeminiRuntime {
    pub fn new(binary: Option<PathBuf>, guard: PathBuf) -> GeminiRuntime {
        GeminiRuntime { binary, guard, env: Vec::new(), end_grace: crate::claude::end_grace_from_env(), stop_grace: Duration::from_millis(crate::dev::number(crate::claude::STOP_GRACE_ENV, 2_000)) }
    }

    pub fn with_env(mut self, key: &str, value: &str) -> GeminiRuntime {
        self.env.push((key.to_owned(), value.to_owned()));
        self
    }

    fn path(&self) -> Option<PathBuf> {
        find::find("gemini", self.binary.as_deref())
    }

    /// The Mac's own state is read only for the real CLI: a test's fake is signed in by what is in its own HOME, never by this machine's keys.
    fn real(&self) -> bool {
        self.binary.is_none()
    }

    /// The HOME the CLI will see (its `~/.gemini` is the default account's).
    fn home(&self) -> Option<PathBuf> {
        self.env.iter().rev().find(|(k, _)| k == "HOME").map(|(_, v)| PathBuf::from(v)).or_else(|| std::env::var_os("HOME").map(PathBuf::from))
    }

    /// What says this account is signed in, from files and the environment only: `folder` is the account's `GEMINI_CLI_HOME`, none for the
    /// default account (the Mac's HOME, and the shared keychain item).
    fn evidence(&self, folder: Option<&Path>) -> Evidence {
        let base = folder.map(Path::to_path_buf).or_else(|| self.home());
        let dir = base.as_deref().map(|b| b.join(".gemini"));
        let has = |name: &str| dir.as_ref().is_some_and(|d| d.join(name).is_file());
        let env = |name: &str| self.real() && (std::env::var_os(name).is_some_and(|v| !v.is_empty()) || self.env.iter().any(|(k, v)| k == name && !v.is_empty()));
        Evidence {
            api_key: env("GEMINI_API_KEY") || env("GOOGLE_API_KEY") || dir.as_ref().is_some_and(|d| env_file_names(&d.join(".env"), &["GEMINI_API_KEY", "GOOGLE_API_KEY"])),
            vertex: std::env::var("GOOGLE_GENAI_USE_VERTEXAI").is_ok_and(|v| v == "true") && self.real(),
            file_login: has("oauth_creds.json") || has("gemini-credentials.json"),
            keychain: folder.is_none() && self.real() && keychain_has_login(),
        }
    }

    fn probe(&self, path: &Path, args: &[&str]) -> Option<std::process::Output> {
        let mut c = Command::new(path);
        c.args(args).stdin(Stdio::null()).env("PATH", find::child_path(path));
        for (k, v) in &self.env {
            c.env(k, v);
        }
        find::run_for(c, PROBE_LIMIT)
    }
}

/// What was found that says a login exists. The CLI has no free "who am I" command, so Neko looks for the things a login leaves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Evidence {
    pub api_key: bool,
    pub vertex: bool,
    pub file_login: bool,
    pub keychain: bool,
}

/// Signed in or not, and how, from the evidence. Not signed in is said (the run would otherwise wait for a browser); never "unknown".
pub fn read_login(e: Evidence) -> (Option<bool>, Option<Login>) {
    if e.vertex {
        return (Some(true), Some(Login::Cloud("Google Cloud (Vertex AI)".to_owned())));
    }
    if e.api_key {
        return (Some(true), Some(Login::ApiKey));
    }
    if e.file_login || e.keychain {
        return (Some(true), Some(Login::Subscription(None)));
    }
    (Some(false), None)
}

/// Whether a `.env` file names one of `names` (a line `NAME=` or `export NAME=`), never keeping what it is set to.
fn env_file_names(file: &Path, names: &[&str]) -> bool {
    let Ok(f) = std::fs::File::open(file) else { return false };
    BufReader::new(f).lines().map_while(Result::ok).any(|l| {
        let l = l.trim_start();
        let l = l.strip_prefix("export ").unwrap_or(l).trim_start();
        names.iter().any(|n| l.strip_prefix(n).is_some_and(|rest| rest.trim_start().starts_with('=') && rest.trim_start().len() > 1))
    })
}

/// Whether the shared keychain item exists (attributes only: `security` is not asked for the secret, so it never prompts and nothing is read).
fn keychain_has_login() -> bool {
    let mut c = Command::new("/usr/bin/security");
    c.args(["find-generic-password", "-s", KEYCHAIN_SERVICE]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    find::run_for(c, Duration::from_secs(5)).is_some_and(|o| o.status.success())
}

/// Gemini's own names for a model, as `--model` takes them: the CLI resolves the alias to the model it is currently on. Not read from the CLI
/// (it has no catalogue that is free to ask), so a short list of the aliases it documents.
pub fn models() -> Vec<neko_protocol::ModelChoice> {
    let m = |id: &str, name: &str, line: &str| neko_protocol::ModelChoice { id: id.to_owned(), name: name.to_owned(), line: line.to_owned() };
    vec![m("pro", "Gemini Pro", "The most capable, for hard problems."), m("flash", "Gemini Flash", "Fast and balanced."), m("flash-lite", "Gemini Flash-Lite", "The quickest and cheapest.")]
}

/// The approval mode a permission mode sends (None: send nothing, so Gemini's own configuration decides). `read_only` is a `/plan` run or a kitten
/// that may only look: `default`, so everything that changes something asks, and Neko refuses it.
pub fn approval_mode(mode: PermissionMode, read_only: bool) -> Option<&'static str> {
    match (mode, read_only) {
        (_, true) | (PermissionMode::Ask, _) => Some("default"),
        (PermissionMode::Full, false) => Some("yolo"),
        (PermissionMode::Follow, false) => None,
    }
}

/// Neko's own MCP server, from the run's `--mcp-config` file, as `session/new` takes it. Only Neko's own server goes: it holds the kitten tools.
/// A plugin's servers (browser, email, the Outbox's sending tools) are not given to Gemini; the daemon says so in the thread.
pub fn mcp_servers(config: &Path) -> Vec<Value> {
    let (servers, _) = crate::codex::mcp_servers(config);
    servers
        .as_object()
        .into_iter()
        .flatten()
        .map(|(name, e)| {
            let env: Vec<Value> = e["env"].as_object().into_iter().flatten().map(|(k, v)| json!({"name": k, "value": v})).collect();
            json!({"name": name, "command": e["command"], "args": e["args"].clone(), "env": env})
        })
        .collect()
}

/// The flag that starts the agent protocol: `--acp`, or the older `--experimental-acp` on a CLI whose help does not know the new name. Asked of
/// the CLI's help once for each binary.
fn acp_flag(rt: &GeminiRuntime, path: &Path) -> &'static str {
    static SEEN: OnceLock<Mutex<HashMap<PathBuf, &'static str>>> = OnceLock::new();
    let seen = SEEN.get_or_init(Default::default);
    if let Some(f) = lock(seen).get(path) {
        return f;
    }
    let help = rt.probe(path, &["--help"]).map(|o| format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)));
    let flag = match help {
        Some(h) if !h.contains("--acp") && h.contains("--experimental-acp") => "--experimental-acp",
        _ => "--acp",
    };
    lock(seen).insert(path.to_path_buf(), flag);
    flag
}

impl Runtime for GeminiRuntime {
    fn id(&self) -> &'static str {
        "gemini"
    }

    fn name(&self) -> &'static str {
        "Gemini"
    }

    fn sign_in_line(&self) -> &'static str {
        "gemini"
    }

    fn install_line(&self) -> &'static str {
        "npm install -g @google/gemini-cli"
    }

    fn detect(&self) -> Detection {
        let Some(path) = self.path() else { return Detection::default() };
        let version = self.probe(&path, &["--version"]).and_then(|o| String::from_utf8_lossy(&o.stdout).lines().next().map(|l| l.trim().to_owned())).filter(|v| !v.is_empty());
        let (signed_in, login) = read_login(self.evidence(None));
        Detection { found: true, path: Some(path), version, signed_in, login, effort: false, models: models() }
    }

    fn account_status(&self, config_dir: &Path) -> (Option<bool>, Option<Login>) {
        if self.path().is_none() {
            return (None, None);
        }
        read_login(self.evidence(Some(config_dir)))
    }

    /// The CLI itself, with the account's folder as its home: it asks how to sign in (a Google account in the browser, or a key) and the person
    /// leaves it with Ctrl+C when it says they are in. There is no `login` subcommand.
    fn sign_in_command(&self, config_dir: &Path) -> Option<crate::runtime::SignInCommand> {
        let path = self.path()?;
        let mut env = vec![("PATH".to_owned(), find::child_path(&path)), (HOME_ENV.to_owned(), config_dir.to_string_lossy().into_owned()), (FILE_STORAGE_ENV.to_owned(), "true".to_owned())];
        env.extend(self.env.iter().filter(|(k, _)| k != HOME_ENV && k != FILE_STORAGE_ENV).cloned());
        Some(crate::runtime::SignInCommand { program: path, args: Vec::new(), env })
    }

    fn start(&self, spec: StartSpec) -> Result<Started, Failure> {
        let path = self.path().ok_or(Failure::NotInstalled)?;
        if !spec.workdir.is_dir() {
            return Err(Failure::FolderGone);
        }
        let mut env = vec![("PATH".to_owned(), find::child_path(&path))];
        env.extend(self.env.iter().cloned());
        // Never a browser from a run: a login that needs one would ask on the very channel Neko speaks on.
        env.push(("NO_BROWSER".to_owned(), "true".to_owned()));
        if let Some(dir) = &spec.config_dir {
            env.retain(|(k, _)| k != HOME_ENV && k != FILE_STORAGE_ENV);
            env.push((HOME_ENV.to_owned(), dir.to_string_lossy().into_owned()));
            env.push((FILE_STORAGE_ENV.to_owned(), "true".to_owned()));
        }
        let read_only = spec.plan || spec.disallowed.iter().any(|t| t == "Edit" || t == "Write");
        let mode = approval_mode(spec.mode, read_only);
        let model = spec.model.clone().or_else(|| std::env::var(MODEL_ENV).ok()).map(|m| m.trim().to_owned()).filter(|m| !m.is_empty());
        let mut args = vec![acp_flag(self, &path).to_owned()];
        if let Some(m) = mode {
            args.push("--approval-mode".to_owned());
            args.push(m.to_owned());
        }
        if let Some(m) = &model {
            args.push("--model".to_owned());
            args.push(m.clone());
        }
        let servers = spec.mcp_config.as_deref().map(mcp_servers).unwrap_or_default();
        // Standing instructions have no place of their own in the protocol (no system prompt, and Neko writes no GEMINI.md into a project), so they
        // lead the first message of a session of its own; a resumed session already holds them.
        let mut lead = String::new();
        if spec.resume.is_none()
            && let Some(i) = spec.instructions.as_deref().map(str::trim).filter(|i| !i.is_empty())
        {
            lead.push_str(&format!("<neko-instructions>\n{i}\n</neko-instructions>\n\n"));
        }
        if spec.plan {
            lead.push_str("This message is a plan only: do not change any file or run anything that changes the Mac. Say what you would do, step by step.\n\n");
        }
        let words = format!("{lead}{}", spec.words);
        let plan = Plan { session_params: json!({"cwd": spec.workdir, "mcpServers": servers}), resume: spec.resume.clone(), prompt: vec![json!({"type": "text", "text": words})], words: spec.words.clone(), workdir: spec.workdir.to_string_lossy().into_owned(), read_only, mode: mode.map(str::to_owned) };
        let guarded = guard::spawn(&self.guard, &path, &args, &spec.workdir, &env, |c| {
            c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        })
        .map_err(|e| Failure::Crashed { code: None, words: format!("Neko could not start Gemini: {e}") })?;
        let guard::Guarded { mut child, stopper } = guarded;
        let (Some(stdin), Some(stdout), Some(stderr)) = (child.stdin.take(), child.stdout.take(), child.stderr.take()) else {
            stopper.stop();
            let _ = child.wait();
            return Err(Failure::Crashed { code: None, words: "Gemini started without its pipes.".into() });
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
            session: Mutex::new(None),
            asks: Mutex::new(Default::default()),
        });
        let (tx, rx) = mpsc::channel();
        for line in Mapper::hello() {
            let _ = session.write(&line);
        }
        let tail = Arc::new(Mutex::new(Vec::<u8>::new()));
        let tail_w = tail.clone();
        let _ = std::thread::Builder::new().name("neko-gemini-stderr".into()).spawn(move || {
            let mut r = BufReader::new(stderr);
            let mut buf = [0u8; 4096];
            while let Ok(n) = r.read(&mut buf) {
                if n == 0 {
                    break;
                }
                let mut t = lock(&tail_w);
                t.extend_from_slice(&buf[..n]);
                let len = t.len();
                if len > 8192 {
                    t.drain(..len - 8192);
                }
            }
        });
        let s = session.clone();
        let grace = self.end_grace;
        let _ = std::thread::Builder::new().name("neko-gemini-stdout".into()).spawn(move || {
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
                    let _ = std::thread::Builder::new().name("neko-gemini-end".into()).spawn(move || {
                        if seen.recv_timeout(grace) == Err(mpsc::RecvTimeoutError::Timeout) {
                            eprintln!("neko-daemon: Gemini was still running {} ms after the turn that ended its run; Neko ended it through the run guard", grace.as_millis());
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
            let tail = String::from_utf8_lossy(&lock(&tail)).into_owned();
            let reaped = s.reaped.load(Ordering::SeqCst) && !s.stopped.load(Ordering::SeqCst);
            let outcome = stream::outcome(&mapper, s.stopped.load(Ordering::SeqCst), status.and_then(|st| st.code()), reaped || status.is_some_and(|st| st.success()), &tail);
            let _ = tx.send(AgentEvent::Finished(outcome));
        });
        let control: Arc<dyn Control> = session;
        Ok(Started { control, events: rx })
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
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
    session: Mutex<Option<String>>,
    /// Requests waiting for an answer, by key.
    asks: Mutex<HashMap<String, Ask>>,
}

impl Session {
    fn write(&self, v: &Value) -> Result<(), ControlError> {
        let mut g = lock(&self.stdin);
        let Some(w) = g.as_mut() else { return Err(ControlError("Gemini has finished this turn.".into())) };
        let mut line = v.to_string();
        line.push('\n');
        w.write_all(line.as_bytes()).and_then(|()| w.flush()).map_err(|e| ControlError(format!("Gemini is not listening: {e}")))
    }

    fn close_stdin(&self) {
        lock(&self.stdin).take();
    }

    fn said(&self, said: Said, mapper: &Mapper, tx: &Sender<AgentEvent>) {
        *lock(&self.session) = mapper.session.clone();
        match said {
            Said::Event(e) => {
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
}

impl Control for Session {
    /// Gemini has no steer: a second `session/prompt` aborts the first. So nothing is written; the daemon holds the words as a queued message
    /// and sends them when the run ends (`takes_words` is false).
    fn steer(&self, _words: &str) -> Result<(), ControlError> {
        Err(ControlError("Gemini cannot take more words while it works: they wait for its turn to end.".into()))
    }

    fn answer(&self, id: &str, answer: Answer) -> Result<(), ControlError> {
        let Some(ask) = lock(&self.asks).remove(id) else { return Err(ControlError("Gemini is no longer waiting for that answer.".into())) };
        let option = if answer == Answer::Allow { &ask.allow } else { &ask.deny };
        self.write(&stream::result(&ask.rpc_id, json!({"outcome": {"outcome": "selected", "optionId": option}})))
    }

    /// `session/cancel`: the prompt ends as cancelled and the conversation stays loadable. A request still waiting for the person is answered as
    /// cancelled first, or the agent would wait for it forever. A CLI that does not end within the grace is ended through the run guard: SIGTERM,
    /// then SIGKILL (docs/knowledge/run-guard.md).
    fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        if self.stopping.swap(true, Ordering::SeqCst) {
            return;
        }
        let waiting: Vec<Ask> = lock(&self.asks).drain().map(|(_, a)| a).collect();
        for a in waiting {
            let _ = self.write(&stream::result(&a.rpc_id, json!({"outcome": {"outcome": "cancelled"}})));
        }
        let asked = match lock(&self.session).clone() {
            Some(session) => self.write(&stream::notification("session/cancel", json!({"sessionId": session}))).is_ok(),
            None => false,
        };
        if !asked {
            self.stopper.terminate();
            return;
        }
        let (stopper, exited, grace) = (self.stopper.clone(), self.exited.clone(), self.stop_grace);
        let spawned = std::thread::Builder::new().name("neko-gemini-stop".into()).spawn(move || {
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
        false
    }
}

/// Where the fake CLI for tests is, when a test asks: beside the running test binary's own target folder.
pub fn fake_cli_beside(exe: &Path) -> Option<PathBuf> {
    let mut dir = exe.parent()?;
    for _ in 0..3 {
        let p = dir.join("neko-fake-gemini");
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
    fn a_mode_becomes_an_approval_mode_and_never_a_wider_one() {
        assert_eq!(approval_mode(PermissionMode::Follow, false), None, "Gemini's own configuration decides");
        assert_eq!(approval_mode(PermissionMode::Ask, false), Some("default"));
        assert_eq!(approval_mode(PermissionMode::Full, false), Some("yolo"));
        for m in [PermissionMode::Follow, PermissionMode::Ask, PermissionMode::Full] {
            assert_eq!(approval_mode(m, true), Some("default"), "a plan or a kitten that only looks asks for everything, in every mode");
        }
    }

    #[test]
    fn a_login_is_what_it_leaves_behind_and_nothing_is_guessed() {
        assert_eq!(read_login(Evidence::default()), (Some(false), None));
        assert_eq!(read_login(Evidence { file_login: true, ..Evidence::default() }), (Some(true), Some(Login::Subscription(None))));
        assert_eq!(read_login(Evidence { keychain: true, ..Evidence::default() }).0, Some(true));
        assert_eq!(read_login(Evidence { api_key: true, ..Evidence::default() }), (Some(true), Some(Login::ApiKey)));
        assert!(matches!(read_login(Evidence { vertex: true, api_key: true, ..Evidence::default() }).1, Some(Login::Cloud(_))));
    }

    #[test]
    fn a_dotenv_is_asked_for_its_names_never_its_values() {
        let dir = std::env::temp_dir().join(format!("neko-gemini-env-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join(".env");
        std::fs::write(&f, "# a comment\nOTHER=1\nexport GEMINI_API_KEY=abc\n").unwrap();
        assert!(env_file_names(&f, &["GEMINI_API_KEY"]));
        std::fs::write(&f, "GEMINI_API_KEY=\nGOOGLE=1\n").unwrap();
        assert!(!env_file_names(&f, &["GEMINI_API_KEY", "GOOGLE_API_KEY"]), "an empty value is no key");
        assert!(!env_file_names(&dir.join("none"), &["GEMINI_API_KEY"]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_neko_own_mcp_server_goes_to_gemini_as_a_list_with_its_environment() {
        let dir = std::env::temp_dir().join(format!("neko-gemini-mcp-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("mcp.json");
        std::fs::write(&file, r#"{"mcpServers":{"neko":{"type":"stdio","command":"/bin/neko-daemon","args":["--mcp"],"env":{"NEKO_MCP_PORT":"1"}},"acme-outbox":{"type":"http","url":"https://example.com/mcp"}}}"#).unwrap();
        let servers = mcp_servers(&file);
        assert_eq!(servers.len(), 1);
        assert_eq!(servers[0], json!({"name": "neko", "command": "/bin/neko-daemon", "args": ["--mcp"], "env": [{"name": "NEKO_MCP_PORT", "value": "1"}]}));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_models_are_the_cli_own_aliases() {
        let ids: Vec<String> = models().into_iter().map(|m| m.id).collect();
        assert_eq!(ids, ["pro", "flash", "flash-lite"]);
    }
}
