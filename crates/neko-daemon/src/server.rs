//! The daemon's life: claim the folder, open the store, listen on loopback, serve each screen on its own thread, push changes,
//! and shut down cleanly on a signal.

use std::collections::HashMap;
use std::fs::OpenOptions;
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use neko_core::runtime::Runtime;
use neko_core::{Core, NewTaskError, RandomIds, SystemClock};
use neko_protocol::pump::{self, Flow, Out, Wake};
use neko_core::shelf::Shelf;
use neko_protocol::{Change, ClientMessage, DaemonInfo, ErrorCode, NeedsItem, PROTOCOL_VERSION, Reply, Request, ServerMessage, TaskId, TaskStatus, files};
use tungstenite::WebSocket;
use tungstenite::protocol::Role;

use crate::runs::{self, Runs};
use crate::{files as dfiles, http};

pub enum StartError {
    /// Another daemon holds the folder's lock.
    InUse,
    Other(String),
}

impl<E: std::fmt::Display> From<E> for StartError {
    fn from(e: E) -> Self {
        StartError::Other(e.to_string())
    }
}

/// One connected screen.
struct Conn {
    tx: Sender<Out>,
    wake: Wake,
    subscribed: bool,
    /// The task whose words this screen wants as they stream.
    watching: Option<TaskId>,
}

/// What every connection's thread, and every run's, shares.
pub struct Shared {
    pub core: CoreMutex,
    conns: Mutex<HashMap<u64, Conn>>,
    token: String,
    pub port: u16,
    pub stopping: AtomicBool,
    pub runs: Runs,
    /// "Needs you": the list screens were last told, and whether a change may have altered it.
    needs: NeedsWatch,
    /// The rounds scheduler's clock and thread (docs/knowledge/rounds.md).
    pub rounds: crate::rounds::Hub,
    /// The briefing screens were last told (docs/knowledge/briefing.md).
    pub briefing_last: Mutex<Option<neko_protocol::Briefing>>,
    /// Plugins: where their secrets are kept and which are being checked (docs/knowledge/plugins.md).
    pub plugins: crate::plugins::Hub,
    /// Subagents: the limits, the queue and the wakes (docs/knowledge/subagents.md).
    pub subagents: crate::subagents::Hub,
    /// Keeping the Mac awake while runs work (docs/knowledge/run-guard.md, "Sleep").
    pub power: crate::power::Hub,
    /// Chat channels (Telegram): the pairing, the poll and the sending (docs/knowledge/channels.md).
    pub channels: crate::channels::Hub,
    /// Terminals and dev servers: the person's own shells, owned and ended by pid (docs/knowledge/terminal.md).
    pub terminals: crate::terminals::Hub,
}

/// Keeps "Needs you" (docs/knowledge/needs-you.md) pushed: a change to a task's state, a request or a task's removal marks it, and
/// its own thread derives the list again from the store and pushes it whole when it differs.
struct NeedsWatch {
    /// The account as detection last found it: its item, when it is in trouble, and whether it is installed and signed in.
    account: Mutex<(Vec<NeedsItem>, Option<i64>)>,
    dirty: Mutex<bool>,
    wake: Condvar,
    last: Mutex<Vec<NeedsItem>>,
    /// The threads that had a request of a subagent waiting when screens were last told: a thread's `needs_you` flag turns on and off
    /// with it, though nothing in the thread itself changed.
    asking: Mutex<std::collections::HashSet<TaskId>>,
}

/// What [`lock`] can lock: a plain mutex, or the core's ([`CoreMutex`]), which can time how long it is held.
pub trait Lock {
    type Guard<'a>
    where
        Self: 'a;
    fn take(&self) -> Self::Guard<'_>;
}

impl<T> Lock for Mutex<T> {
    type Guard<'a>
        = MutexGuard<'a, T>
    where
        T: 'a;
    fn take(&self) -> MutexGuard<'_, T> {
        self.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl<L: Lock> Lock for Arc<L> {
    type Guard<'a>
        = L::Guard<'a>
    where
        L: 'a;
    #[track_caller]
    fn take(&self) -> L::Guard<'_> {
        (**self).take()
    }
}

#[track_caller]
pub fn lock<L: Lock>(m: &L) -> L::Guard<'_> {
    m.take()
}

/// The core's mutex. In a debug build with `NEKO_LOCK_PROBE=<file>`, it times each hold and keeps the longest of each place that takes the
/// lock in that file (a line each, longest first: nanoseconds, then where): the lock-hold test reads it (docs/knowledge/needs-you.md). A release build reads no variable and times
/// nothing: the guard is the plain one.
pub struct CoreMutex(Mutex<Core>);

impl CoreMutex {
    pub fn new(core: Core) -> Self {
        CoreMutex(Mutex::new(core))
    }
}

impl Lock for CoreMutex {
    type Guard<'a> = CoreGuard<'a>;
    #[track_caller]
    fn take(&self) -> CoreGuard<'_> {
        let at = std::panic::Location::caller();
        let inner = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        // The hold starts once the lock is had: waiting for it is not holding it.
        let probe = probe_file().map(|_| (std::time::Instant::now(), at));
        CoreGuard { inner: std::mem::ManuallyDrop::new(inner), probe }
    }
}

pub struct CoreGuard<'a> {
    inner: std::mem::ManuallyDrop<MutexGuard<'a, Core>>,
    probe: Option<(std::time::Instant, &'static std::panic::Location<'static>)>,
}

impl std::ops::Deref for CoreGuard<'_> {
    type Target = Core;
    fn deref(&self) -> &Core {
        &self.inner
    }
}

impl std::ops::DerefMut for CoreGuard<'_> {
    fn deref_mut(&mut self) -> &mut Core {
        &mut self.inner
    }
}

impl Drop for CoreGuard<'_> {
    fn drop(&mut self) {
        // SAFETY: dropped exactly once, here; `inner` is not used after.
        unsafe { std::mem::ManuallyDrop::drop(&mut self.inner) };
        if let Some((from, at)) = self.probe {
            note_hold(from.elapsed(), at);
        }
    }
}

/// Where the longest hold is written: only in a debug build that was given `NEKO_LOCK_PROBE`.
fn probe_file() -> Option<&'static Path> {
    static FILE: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();
    if !cfg!(debug_assertions) {
        return None;
    }
    FILE.get_or_init(|| neko_core::dev::var_os("NEKO_LOCK_PROBE").map(std::path::PathBuf::from)).as_deref()
}

fn note_hold(held: Duration, at: &std::panic::Location<'_>) {
    static LONGEST: Mutex<Vec<(u64, String)>> = Mutex::new(Vec::new());
    let nanos = held.as_nanos().min(u128::from(u64::MAX)) as u64;
    let place = format!("{}:{}", at.file(), at.line());
    let mut longest = lock(&LONGEST);
    match longest.iter_mut().find(|(_, p)| *p == place) {
        Some((n, _)) if *n >= nanos => return,
        Some((n, _)) => *n = nanos,
        None => longest.push((nanos, place)),
    }
    // One line for each place the lock was taken, its longest hold first: the whole file is written again, which happens only when a
    // place has a new longest.
    if let Some(file) = probe_file() {
        let mut lines = longest.clone();
        lines.sort_by(|a, b| b.cmp(a));
        let _ = std::fs::write(file, lines.iter().map(|(n, p)| format!("{n} {p}\n")).collect::<String>());
    }
}

impl Shared {
    /// Sends `msg` to one connection.
    pub fn send_to(&self, id: u64, msg: &ServerMessage) {
        if let Some(c) = lock(&self.conns).get(&id) {
            let _ = c.tx.send(Out::Text(msg.to_json()));
            c.wake.wake();
        }
    }

    /// Whether any screen is subscribed (the folder watcher runs only then).
    pub fn screens(&self) -> bool {
        lock(&self.conns).values().any(|c| c.subscribed)
    }

    /// Pushes a change to every subscribed connection. Most callers hold the core locked, so events leave in revision order.
    pub fn broadcast(&self, msg: &ServerMessage) {
        if let ServerMessage::Event { change: Change::TaskUpdated { task }, .. } = msg
            && task.round.is_some()
        {
            // A round's task changed: the scheduler looks at how it ended (and at the three-failures brake).
            self.rounds.poke();
        }
        if let ServerMessage::Event {
            change:
                Change::TaskCreated { .. }
                | Change::TaskUpdated { .. }
                | Change::PermissionChanged { .. }
                | Change::TaskRemoved { .. }
                | Change::CatUpdated { .. }
                // The Briefing reads the digests and the Cattains made by asking (briefing.md).
                | Change::CatAdded { .. }
                | Change::CattainFileChanged { .. }
                | Change::RunChanged { .. }
                | Change::RoundUpdated { .. }
                | Change::RoundRemoved { .. }
                | Change::BriefingSettingsChanged { .. }
                | Change::PluginAdded { .. }
                | Change::PluginUpdated { .. }
                | Change::PluginRemoved { .. },
            ..
        } = msg
        {
            *lock(&self.needs.dirty) = true;
            self.needs.wake.notify_one();
        }
        let text = msg.to_json();
        for c in lock(&self.conns).values().filter(|c| c.subscribed) {
            let _ = c.tx.send(Out::Text(text.clone()));
            c.wake.wake();
        }
    }

    /// The "Needs you" list screens were last told (a chat channel sends from it: docs/knowledge/channels.md).
    pub fn needs_snapshot(&self) -> Vec<NeedsItem> {
        lock(&self.needs.last).clone()
    }

    /// "Needs you" is looked at again (a change that is not a broadcast one made it different).
    pub fn needs_changed(&self) {
        *lock(&self.needs.dirty) = true;
        self.needs.wake.notify_one();
    }

    /// Pushes streaming words to the subscribed connections watching `task`.
    pub fn stream(&self, task: &TaskId, msg: &ServerMessage) {
        let mut text = None;
        for c in lock(&self.conns).values().filter(|c| c.subscribed && c.watching.as_ref() == Some(task)) {
            let t = text.get_or_insert_with(|| msg.to_json());
            let _ = c.tx.send(Out::Text(t.clone()));
            c.wake.wake();
        }
    }
}

/// The most often "Needs you" and the Briefing are derived again: a second (`NEKO_NEEDS_DEBOUNCE_MS` shortens it in tests). A change
/// after a quiet second is looked at at once; changes within a second of a look are taken together.
fn needs_debounce() -> Duration {
    Duration::from_millis(neko_core::dev::number("NEKO_NEEDS_DEBOUNCE_MS", 1000))
}

/// The "Needs you" thread: after each marked change (a few at once are taken together, and at most once a second), the list again,
/// pushed when it changed. It reads from a connection of its own, so the core is not locked while the list and the Briefing are made
/// (with thousands of threads that is long): a run writing its words never waits for it.
fn watch_needs(shared: Arc<Shared>) {
    let path = lock(&shared.core).store.path();
    let mut reader: Option<neko_core::Store> = None;
    let mut last_look: Option<std::time::Instant> = None;
    loop {
        {
            // At least once a minute: the account's item follows Claude Code's sign-in even when nothing else changes.
            let dirty = lock(&shared.needs.dirty);
            let _ = shared.needs.wake.wait_timeout_while(dirty, Duration::from_secs(60), |d| !*d).unwrap_or_else(std::sync::PoisonError::into_inner);
        }
        if shared.stopping.load(Ordering::SeqCst) {
            return;
        }
        let rest = last_look.map_or(Duration::ZERO, |t| needs_debounce().saturating_sub(t.elapsed()));
        std::thread::sleep(rest.max(Duration::from_millis(20)));
        if shared.stopping.load(Ordering::SeqCst) {
            return;
        }
        last_look = Some(std::time::Instant::now());
        *lock(&shared.needs.dirty) = false;
        // The account's item is read before anything is locked: detection may run the CLI.
        let (account, fine) = crate::account::needs(&shared, std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64));
        *lock(&shared.needs.account) = (account.clone(), fine);
        if reader.is_none() {
            reader = path.as_deref().and_then(|p| neko_core::Store::open_reader(p).ok());
        }
        let Some(store) = reader.as_ref() else { continue };
        // The revision is read before the records: the push is stamped no later than what it shows.
        let Ok(revision) = store.revision() else {
            reader = None;
            continue;
        };
        if let Ok(items) = neko_core::needs::derive(store).map(|i| neko_core::needs::with(i, account, fine)).map(|mut i| {
            // A thread whose account ran out offers the other accounts that can take over (docs/knowledge/accounts.md): who is signed in is
            // what the CLI says, asked here with nothing locked.
            if i.iter().any(|x| matches!(x.need, neko_protocol::Need::Limit { .. })) {
                crate::accounts::finish_needs(&mut i, &crate::accounts::list(&shared, std::time::Duration::from_secs(60)));
            }
            i
        }) {
            let mut last = lock(&shared.needs.last);
            if *last != items {
                *last = items.clone();
                drop(last);
                shared.channels.poke();
                shared.broadcast(&ServerMessage::Event { revision, change: Change::NeedsChanged { items: items.clone() } });
            } else {
                drop(last);
            }
            // A thread whose subagent asks (or stopped asking) is told again: its flag and mark changed.
            let now: std::collections::HashSet<TaskId> = items.iter().filter(|i| i.subagent.is_some()).filter_map(|i| store.get_task(&i.task).ok().flatten().and_then(|t| t.subagent).map(|s| s.root)).collect();
            let mut asking = lock(&shared.needs.asking);
            if *asking != now {
                for root in asking.symmetric_difference(&now) {
                    if let Ok(Some(task)) = store.get_task(root) {
                        shared.broadcast(&ServerMessage::Event { revision, change: Change::TaskUpdated { task } });
                    }
                }
                *asking = now;
            }
        }
        // The briefing is made of the same records (and more), so it is looked at after the same changes.
        crate::briefing::push_if_changed(&shared, store, revision);
    }
}

/// Blocks SIGINT, SIGTERM and SIGHUP in this thread (and every thread it starts), and returns the set for `sigwait`.
fn block_signals() -> libc::sigset_t {
    // SAFETY: a zeroed sigset_t is filled by sigemptyset before use; pthread_sigmask only changes this thread's mask.
    unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        for s in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
            libc::sigaddset(&mut set, s);
        }
        libc::pthread_sigmask(libc::SIG_BLOCK, &set, std::ptr::null_mut());
        set
    }
}

/// The process whose end stops this daemon (`--exit-with-parent`, debug builds only: tests and the QA rig).
pub static EXIT_WITH_PARENT: std::sync::OnceLock<i32> = std::sync::OnceLock::new();

/// Watches `pid` and, once it is gone, sends this process SIGTERM (the clean stop); if that has not ended it in 15 s, exits.
/// Started after the signals are blocked, so the signal reaches the signal thread.
fn watch_parent(pid: i32) {
    let _ = std::thread::Builder::new().name("neko-parent-watch".into()).spawn(move || {
        loop {
            std::thread::sleep(Duration::from_secs(2));
            // SAFETY: signal 0 only asks whether the process exists.
            let gone = unsafe { libc::kill(pid, 0) } != 0 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH);
            if gone {
                eprintln!("neko-daemon: process {pid} (its owner) is gone; stopping");
                // SAFETY: asks this process to stop, as `kill` would.
                unsafe { libc::kill(std::process::id() as i32, libc::SIGTERM) };
                std::thread::sleep(Duration::from_secs(15));
                std::process::exit(0);
            }
        }
    });
}

/// Runs the daemon for `dir` until a signal asks it to stop.
pub fn run(dir: &Path, port: u16) -> Result<(), StartError> {
    let signals = block_signals();
    if let Some(&pid) = EXIT_WITH_PARENT.get() {
        watch_parent(pid);
    }
    dfiles::ensure_dir(dir)?;
    let lock_file = OpenOptions::new().read(true).write(true).create(true).truncate(false).mode(0o600).open(dir.join(files::LOCK))?;
    match lock_file.try_lock() {
        Ok(()) => {}
        Err(std::fs::TryLockError::WouldBlock) => return Err(StartError::InUse),
        Err(std::fs::TryLockError::Error(e)) => return Err(e.into()),
    }
    let token = dfiles::token(dir)?;
    // A run's plugin config a killed daemon left behind goes (this daemon holds the folder's lock).
    crate::plugins::sweep(dir);
    let mut core = Core::open(&dir.join(files::STORE), Box::new(SystemClock), Box::new(RandomIds))?;
    // Runs the last daemon left running were cut off: they are interrupted, and say so. With them, the threads its clean stop
    // interrupted: with "continue interrupted threads" on, they carry on below (docs/knowledge/run-guard.md, "A restart").
    let mut cut_off = crate::restart::take(dir);
    cut_off.extend(runs::recover(&mut core));
    // Subagents the last daemon cut off leave their reports, so their threads are woken (docs/knowledge/subagents.md).
    crate::subagents::recover(&mut core);
    let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, port)))?;
    let port = listener.local_addr()?.port();
    // The run guard is this binary (`--neko-run-guard`). `NEKO_CLAUDE_BIN` points at another `claude` in a debug build (tests use the fake).
    let guard = std::env::current_exe()?;
    let claude_bin = neko_core::dev::var_os("NEKO_CLAUDE_BIN").map(std::path::PathBuf::from);
    // `NEKO_CODEX_BIN` likewise points at another `codex` (tests use the fake): Codex is the second runtime (docs/knowledge/codex.md).
    // A debug build pointed at a fake `claude` and given no fake `codex` finds none, so a test never runs the real one (not even to ask its version).
    let codex_bin = neko_core::dev::var_os("NEKO_CODEX_BIN").or_else(|| neko_core::dev::var_os("NEKO_CLAUDE_BIN").map(|_| "/nonexistent/codex".into())).map(std::path::PathBuf::from);
    // `NEKO_GEMINI_BIN` the same for `gemini`, the third runtime (docs/knowledge/gemini.md).
    let gemini_bin = neko_core::dev::var_os("NEKO_GEMINI_BIN").or_else(|| neko_core::dev::var_os("NEKO_CLAUDE_BIN").map(|_| "/nonexistent/gemini".into())).map(std::path::PathBuf::from);
    let runtimes: Vec<Arc<dyn Runtime>> = vec![Arc::new(neko_core::claude::ClaudeRuntime::new(claude_bin, guard.clone())), Arc::new(neko_core::codex::CodexRuntime::new(codex_bin, guard.clone())), Arc::new(neko_core::gemini::GeminiRuntime::new(gemini_bin, guard))];
    let runs = Runs::new(runtimes, dir.to_path_buf());
    let first = neko_core::needs::derive(&core.store).unwrap_or_default();
    let needs = NeedsWatch { account: Mutex::new((Vec::new(), None)), dirty: Mutex::new(false), wake: Condvar::new(), last: Mutex::new(first), asking: Mutex::new(Default::default()) };
    let shared = Arc::new(Shared { core: CoreMutex::new(core), conns: Mutex::new(HashMap::new()), token, port, stopping: AtomicBool::new(false), runs, needs, rounds: crate::rounds::Hub::new(), briefing_last: Mutex::new(None), plugins: crate::plugins::Hub::new(), subagents: crate::subagents::Hub::new(), power: crate::power::Hub::new(), channels: crate::channels::Hub::new(), terminals: crate::terminals::Hub::new() });
    // A run the last daemon was killed in the middle of gets its end checkpoint, so Review and Undo work on it, before any run starts.
    crate::undo::finish_cut_off(&shared, &cut_off);
    let for_needs = shared.clone();
    std::thread::Builder::new().name("neko-needs".into()).spawn(move || watch_needs(for_needs))?;
    crate::folders::spawn(shared.clone())?;
    // A thread whose checks failed and whose follow-up was not sent before the last stop gets it now (docs/knowledge/checks.md).
    crate::checks::resume(&shared);
    crate::recipes::resume(&shared);
    crate::rounds::spawn(shared.clone())?;
    crate::plugins::spawn(shared.clone())?;
    crate::subagents::spawn(shared.clone())?;
    crate::power::spawn(shared.clone())?;
    crate::channels::spawn(shared.clone())?;
    // A removal the last daemon began and did not finish is finished now.
    crate::removal::resume(shared.clone());
    // Find the agent CLIs once now, off the main thread, so the first task and Settings do not wait for it.
    let warm = shared.clone();
    let _ = std::thread::Builder::new().name("neko-detect".into()).spawn(move || {
        warm.runs.detections(Duration::from_secs(0));
    });
    dfiles::write_info(dir, &DaemonInfo { pid: std::process::id(), port, protocol: PROTOCOL_VERSION, version: env!("CARGO_PKG_VERSION").to_owned() })?;
    eprintln!("neko-daemon {}: listening on 127.0.0.1:{port} for {}", env!("CARGO_PKG_VERSION"), dir.display());
    crate::restart::resume(&shared, cut_off);

    // The signal thread: the first signal stops the daemon.
    let for_signals = shared.clone();
    std::thread::Builder::new().name("neko-signals".into()).spawn(move || {
        let mut got = 0;
        // SAFETY: waits on the set blocked above; `got` receives the signal number.
        unsafe { libc::sigwait(&signals, &mut got) };
        stop(&for_signals);
    })?;

    let ids = AtomicU64::new(1);
    let mut workers = Vec::new();
    for stream in listener.incoming() {
        if shared.stopping.load(Ordering::SeqCst) {
            break;
        }
        let Ok(stream) = stream else { continue };
        let id = ids.fetch_add(1, Ordering::Relaxed);
        let shared = shared.clone();
        if let Ok(h) = std::thread::Builder::new().name(format!("neko-conn-{id}")).spawn(move || serve(stream, id, &shared)) {
            workers.push(h);
        }
        workers.retain(|h| !h.is_finished());
    }
    // Each connection ends when its socket closes, but one may be busy with something that never ends (a file read macOS holds
    // for its privacy prompt, for one): wait a moment for them, then go on; leaving `main` ends whatever is left.
    let until = std::time::Instant::now() + Duration::from_secs(1);
    while workers.iter().any(|h| !h.is_finished()) && std::time::Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
    for h in workers.into_iter().filter(|h| h.is_finished()) {
        let _ = h.join();
    }
    // A run that is finishing writes its last rows now: wait a moment for it (a long run goes on; a restart marks it interrupted).
    let until = std::time::Instant::now() + Duration::from_secs(2);
    while shared.runs.threads.load(Ordering::SeqCst) > 0 && std::time::Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
    // Runs still marked running were cut off by this stop: interrupted, with nothing lost.
    let interrupted = crate::runs::interrupted_at_quit(&mut lock(&shared.core));
    crate::restart::remember(dir, &interrupted);
    if let Err(e) = lock(&shared.core).store.checkpoint() {
        eprintln!("neko-daemon: checkpoint at shutdown failed: {e}");
    }
    dfiles::remove_info(dir);
    eprintln!("neko-daemon: stopped");
    drop(lock_file);
    Ok(())
}

/// Closes every connection and wakes the accept loop so it can end.
fn stop(shared: &Shared) {
    shared.stopping.store(true, Ordering::SeqCst);
    // Pending requests never hold the stop up: runs end through their guards and write their words (docs/knowledge/run-guard.md).
    crate::runs::stop_all(shared);
    crate::folders::stopping();
    crate::rounds::stopping(shared);
    crate::waits::stopping();
    crate::plugins::stopping();
    crate::browser::stopping(shared);
    crate::channels::stopping(shared);
    crate::subagents::stopping(shared);
    crate::terminals::stopping(shared);
    crate::power::stopping(shared);
    *lock(&shared.needs.dirty) = true;
    shared.needs.wake.notify_one();
    for c in lock(&shared.conns).values() {
        let _ = c.tx.send(Out::Close);
        c.wake.wake();
    }
    let _ = TcpStream::connect_timeout(&SocketAddr::from((Ipv4Addr::LOCALHOST, shared.port)), Duration::from_secs(1));
}

/// One connection: its request head, then the hello answer or a WebSocket session.
fn serve(mut stream: TcpStream, id: u64, shared: &Arc<Shared>) {
    if shared.stopping.load(Ordering::SeqCst) {
        return;
    }
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_nodelay(true);
    let Ok(head) = http::read_head(&mut stream) else { return };
    match http::check(&head, shared.port, &shared.token) {
        Err(why) => {
            let _ = http::refuse(&mut stream, &why);
        }
        Ok(http::Asked::Hello) => {
            let _ = http::hello(&mut stream);
        }
        Ok(http::Asked::Hook { secret, length }) => crate::hook::serve(shared, stream, &secret, length),
        Ok(http::Asked::Mcp { secret, length }) => serve_mcp(shared, stream, &secret, length),
        Ok(http::Asked::Upgrade(key)) => {
            if http::accept_upgrade(&mut stream, &key).is_ok() && stream.set_read_timeout(None).is_ok() && stream.set_nonblocking(true).is_ok() {
                session(stream, id, shared);
            }
        }
    }
}

/// One call from a run's own MCP server (`POST /v1/mcp`): the run is found by its secret, the tool answers at once.
fn serve_mcp(shared: &Arc<Shared>, mut stream: TcpStream, secret: &str, length: usize) {
    use std::io::Read;
    let mut body = vec![0u8; length];
    if stream.read_exact(&mut body).is_err() {
        return;
    }
    let Some(run) = runs::by_mcp_secret(shared, secret) else {
        let _ = http::refuse(&mut stream, &http::Refused::Unauthorized);
        return;
    };
    let reply = match serde_json::from_slice::<serde_json::Value>(&body) {
        Ok(v) => crate::subagents::handle(shared, &run, &v),
        Err(_) => serde_json::json!({"text": "Neko could not read that call.", "error": true}),
    };
    let _ = http::respond(&mut stream, "200 OK", "application/json", &reply.to_string());
}

fn session(stream: TcpStream, id: u64, shared: &Arc<Shared>) {
    let Ok((wake, wake_rx)) = pump::wake_pair() else { return };
    let (tx, rx) = mpsc::channel();
    lock(&shared.conns).insert(id, Conn { tx: tx.clone(), wake: wake.clone(), subscribed: false, watching: None });
    if shared.stopping.load(Ordering::SeqCst) {
        let _ = tx.send(Out::Close);
    }
    let fd = stream.as_raw_fd();
    let mut ws = WebSocket::from_raw_socket(stream, Role::Server, None);
    let mut said_hello = false;
    let _ = pump::run(&mut ws, fd, &wake_rx, &rx, |text| {
        // A transcript is sent from inside the run's lock, so no streamed word falls between it and the words after it.
        if said_hello
            && let Ok(ClientMessage { id: reply_id, request: Request::GetTranscript { task } }) = serde_json::from_str::<ClientMessage>(&text)
        {
            crate::runs::send_transcript(shared, id, reply_id, &task);
            return Flow::Continue;
        }
        // The branches of a project's folder come from git: answered on a thread of its own, so this connection never waits for it.
        if said_hello
            && let Ok(ClientMessage { id: reply_id, request: Request::ListBranches { workspace } }) = serde_json::from_str::<ClientMessage>(&text)
        {
            spawn_branches(shared, id, reply_id, workspace);
            return Flow::Continue;
        }
        // What git says about a thread (the Overview, the commit plan, the Land row, what a landing line can do) is read on a thread
        // of its own: asked together right after a run or a landing, these used to queue on this connection, and a landing line said
        // "Checking\u{2026}" for as long as the Overview took.
        if said_hello
            && let Ok(ClientMessage { id: reply_id, request }) = serde_json::from_str::<ClientMessage>(&text)
            && crate::land::is_git_read(&request)
        {
            crate::land::spawn_git_read(shared, id, reply_id, request);
            return Flow::Continue;
        }
        // A search reads the store on a connection of its own, on a thread of its own.
        if said_hello
            && let Ok(ClientMessage { id: reply_id, request: Request::Search { query, limit } }) = serde_json::from_str::<ClientMessage>(&text)
        {
            crate::search::spawn(shared, id, reply_id, query, limit);
            return Flow::Continue;
        }
        // Removing a plugin (the Browser, Telegram, one added): marked first, so a daemon killed in the middle finishes it at the next
        // start (docs/knowledge/plugins.md, "Remove"). On a thread of its own: it waits on the Keychain.
        if said_hello
            && let Ok(ClientMessage { id: reply_id, request }) = serde_json::from_str::<ClientMessage>(&text)
            && crate::removal::is_removal(&request)
        {
            crate::removal::spawn(shared, id, reply_id, request);
            return Flow::Continue;
        }
        // The browser's requests may wait on a browser starting or on a step: answered on a thread of their own too.
        if said_hello
            && let Ok(ClientMessage { id: reply_id, request }) = serde_json::from_str::<ClientMessage>(&text)
            && crate::browser::is_slow(&request)
        {
            crate::browser::spawn(shared, id, reply_id, request);
            return Flow::Continue;
        }
        // Email's requests wait on the Keychain and on mail servers: answered on a thread of their own too.
        if said_hello
            && let Ok(ClientMessage { id: reply_id, request }) = serde_json::from_str::<ClientMessage>(&text)
            && crate::email::is_slow(&request)
        {
            crate::email::spawn_request(shared, id, reply_id, request);
            return Flow::Continue;
        }
        // Ending a terminal's processes waits for them: answered on a thread of its own.
        if said_hello
            && let Ok(ClientMessage { id: reply_id, request }) = serde_json::from_str::<ClientMessage>(&text)
            && crate::terminals::is_slow(&request)
        {
            crate::terminals::spawn_request(shared, id, reply_id, request);
            return Flow::Continue;
        }
        // A channel's requests wait on the Keychain and on Telegram: answered on a thread of their own.
        if said_hello
            && let Ok(ClientMessage { id: reply_id, request }) = serde_json::from_str::<ClientMessage>(&text)
            && crate::channels::is_slow(&request)
        {
            crate::channels::spawn_request(shared, id, reply_id, request);
            return Flow::Continue;
        }
        // A plugin request that may wait on the Keychain, a folder or a server is answered on a thread of its own, so this connection (and
        // a stop) never waits for it.
        if said_hello
            && let Ok(ClientMessage { id: reply_id, request }) = serde_json::from_str::<ClientMessage>(&text)
            && crate::plugins::is_slow(&request)
        {
            crate::plugins::spawn_slow(shared, id, reply_id, request);
            return Flow::Continue;
        }
        let (reply_id, reply, flow) = answer(&text, id, &mut said_hello, shared);
        shared.send_to(id, &ServerMessage::Reply { id: reply_id, reply });
        flow
    });
    lock(&shared.conns).remove(&id);
    crate::plugins::connection_closed(shared, id);
    crate::terminals::connection_closed(shared, id);
}

/// Where a new thread in `workspace` can start from, said on a thread of its own: git is asked about the project's folder.
fn spawn_branches(shared: &Arc<Shared>, conn: u64, reply_id: u64, workspace: String) {
    let s = shared.clone();
    let spawned = std::thread::Builder::new().name("neko-branches".into()).spawn(move || {
        let folder = lock(&s.core).store.get_workspace(&workspace);
        let reply = match folder {
            Ok(Some(w)) => {
                let b = w.folder.as_deref().map(|f| neko_core::workplace::branches(std::path::Path::new(f))).unwrap_or_default();
                Reply::Branches { workspace, git: b.git, current: b.current, branches: b.names }
            }
            Ok(None) => Reply::error(ErrorCode::NotFound, "That project is not there any more."),
            Err(e) => Reply::error(ErrorCode::Internal, e.to_string()),
        };
        s.send_to(conn, &ServerMessage::Reply { id: reply_id, reply });
    });
    if spawned.is_err() {
        shared.send_to(conn, &ServerMessage::Reply { id: reply_id, reply: Reply::error(ErrorCode::Internal, "Neko could not start a thread for this.") });
    }
}

/// A refused change to a workspace, as a reply.
fn workspace_error(e: neko_core::WorkspaceError) -> Reply {
    use neko_core::WorkspaceError as W;
    let code = match &e {
        W::NotFound => ErrorCode::NotFound,
        W::Folder(_) => ErrorCode::InvalidFolder,
        W::Refused(_) => ErrorCode::Refused,
        W::Store(_) => ErrorCode::Internal,
    };
    Reply::error(code, e.to_string())
}

/// A workspace changed: every screen hears it, and the asker gets the row. Called with the core locked, so events leave in order.
fn one_workspace(shared: &Shared, done: Result<(neko_protocol::Workspace, u64), neko_core::WorkspaceError>) -> Reply {
    match done {
        Ok((workspace, revision)) => {
            shared.broadcast(&ServerMessage::Event { revision, change: Change::WorkspaceUpdated { workspace: workspace.clone() } });
            Reply::Workspace { workspace, existed: false }
        }
        Err(e) => workspace_error(e),
    }
}

/// A refused change to a cat, as a reply.
fn cat_error(e: neko_core::CatError) -> Reply {
    use neko_core::CatError as C;
    let code = match &e {
        C::NotFound => ErrorCode::NotFound,
        C::InvalidName(_) => ErrorCode::InvalidName,
        C::Refused(_) => ErrorCode::Refused,
        C::Store(_) => ErrorCode::Internal,
    };
    Reply::error(code, e.to_string())
}

/// A cat changed: every screen hears it whole (and "Needs you" again, since its items carry the cat's name), and the asker gets
/// it. The core stays locked while the event leaves, so events leave in order.
fn one_cat(shared: &Shared, change: impl FnOnce(&mut Core) -> Result<(neko_protocol::Cat, u64), neko_core::CatError>) -> Reply {
    let mut core = lock(&shared.core);
    match change(&mut core) {
        Ok((cat, revision)) => {
            shared.broadcast(&ServerMessage::Event { revision, change: Change::CatUpdated { cat: cat.clone() } });
            Reply::Cat { cat }
        }
        Err(e) => cat_error(e),
    }
}

/// The person opened a thread (`read`), or asked for it to be unread: the task, whole, to every screen, when that changed anything.
fn mark(shared: &Shared, task: &neko_protocol::TaskId, read: bool) -> Reply {
    let internal = |e: neko_core::StoreError| Reply::error(ErrorCode::Internal, e.to_string());
    let mut core = lock(&shared.core);
    match core.store.get_task(task) {
        Ok(Some(t)) if t.unread() != read => Reply::Task { task: t },
        Ok(Some(t)) => {
            let now = core.now();
            match core.store.set_read(&t.id, read, now) {
                Ok((task, revision)) => {
                    shared.broadcast(&ServerMessage::Event { revision, change: Change::TaskUpdated { task: task.clone() } });
                    Reply::Task { task }
                }
                Err(e) => internal(e),
            }
        }
        Ok(None) => Reply::error(ErrorCode::NotFound, "There is no such thread."),
        Err(e) => internal(e),
    }
}

/// The person pinned, settled or archived a thread, or took it back: the task, whole, to every screen. Refused with words when it
/// cannot be done now (`neko_core::shelf::refusal`); asking for what already is is not an error and changes nothing.
fn shelve(shared: &Arc<Shared>, task: &neko_protocol::TaskId, shelf: Shelf, on: bool) -> Reply {
    // A thread that rests only on its timers and watches may be archived: they stop with it (docs/knowledge/waits.md).
    if shelf == Shelf::Archive
        && on
        && let Ok(Some(t)) = lock(&shared.core).store.get_task(task)
        && t.status == neko_protocol::TaskStatus::Waiting
        && crate::waits::only_waits(shared, &t)
    {
        crate::waits::end_all(shared, task, "The person archived the thread.");
        crate::waits::settle(shared, task);
    }
    let mut core = lock(&shared.core);
    let t = match core.store.get_task(task) {
        Ok(Some(t)) => t,
        Ok(None) => return Reply::error(ErrorCode::NotFound, "There is no such thread."),
        Err(e) => return Reply::error(ErrorCode::Internal, e.to_string()),
    };
    let is = match shelf {
        Shelf::Pin => t.pinned,
        Shelf::Settle => t.settled,
        Shelf::Archive => t.archived,
    };
    if is == on {
        return Reply::Task { task: t };
    }
    if let Some(why) = neko_core::shelf::refusal(&t, shelf, on) {
        return Reply::error(ErrorCode::Refused, why);
    }
    let now = core.now();
    match core.store.set_shelf(task, shelf, on, now) {
        Ok((task, revision)) => {
            shared.broadcast(&ServerMessage::Event { revision, change: Change::TaskUpdated { task: task.clone() } });
            Reply::Task { task }
        }
        Err(e) => Reply::error(ErrorCode::Internal, e.to_string()),
    }
}

/// The person snoozed a thread until a time, or ended its snooze: the task, whole, to every screen. The time is worked out here, with
/// the scheduler's clock and the Mac's zone, so a test that moves the clock moves it (docs/knowledge/threads.md, "Snooze").
fn snooze(shared: &Arc<Shared>, task: &neko_protocol::TaskId, until: Option<&neko_protocol::snooze::SnoozeUntil>) -> Reply {
    let mut core = lock(&shared.core);
    let t = match core.store.get_task(task) {
        Ok(Some(t)) => t,
        Ok(None) => return Reply::error(ErrorCode::NotFound, "There is no such thread."),
        Err(e) => return Reply::error(ErrorCode::Internal, e.to_string()),
    };
    let env = crate::rounds::env(shared);
    let at = match until {
        None => None,
        Some(u) => {
            if let Some(why) = neko_core::snooze::refusal(&t) {
                return Reply::error(ErrorCode::Refused, why);
            }
            match u.resolve(env.now, env.zone) {
                Ok(at) => Some(at),
                Err(why) => return Reply::error(ErrorCode::InvalidWords, why),
            }
        }
    };
    if at.is_none() && !t.snoozed() {
        return Reply::Task { task: t };
    }
    match { let stamp = core.now(); core.store.set_snooze(task, at, stamp) } {
        Ok((task, revision)) => {
            shared.broadcast(&ServerMessage::Event { revision, change: Change::TaskUpdated { task: task.clone() } });
            drop(core);
            // The scheduler wakes at the thread's time.
            shared.rounds.poke();
            Reply::Task { task }
        }
        Err(e) => Reply::error(ErrorCode::Internal, e.to_string()),
    }
}

/// Runs one request as a screen that has said hello would. A chat's answer (an Allow, a pick, a reply) is the same request the app
/// sends, so it is the same record (docs/knowledge/channels.md).
/// `create_task`, and `create_task_attached` (pictures and files with the first words).
#[allow(clippy::too_many_arguments)]
fn create_task(shared: &Arc<Shared>, words: String, workspace: Option<String>, in_folder: bool, from_branch: Option<String>, crew: Option<String>, choices: neko_protocol::Choices, attachments: Vec<neko_protocol::attach::AttachmentIn>) -> Reply {
    let words = if words.trim().is_empty() && !attachments.is_empty() { "Look at the attached.".to_owned() } else { words };
    // Held while Claude Code is not installed or not signed in: no thread is made to fail.
    if let Some(held) = crate::account::hold(shared) {
        return held;
    }
    // The chips' choices (protocol 38): an access wider than the cat's refuses the whole start, so no thread is made.
    if let Some(refusal) = crate::choices::check_new(shared, crew.as_deref(), &choices) {
        return refusal;
    }
    let made = {
        let mut core = lock(&shared.core);
        // A thread in a Cattain's crew (docs/knowledge/cats.md): with no project chosen, it is made in the Cattain's.
        let crew = crew.filter(|c| !c.is_empty());
        let workspace = workspace.filter(|w| !w.is_empty()).or_else(|| crew.as_deref().and_then(|c| core.store.get_cat(c).ok().flatten()).and_then(|c| c.workspace));
        let made = core.create_task_placed(&words, workspace.as_deref(), crew.as_deref(), &neko_core::workplace::Placement { in_folder, from_branch });
        if let Ok((task, revision)) = &made {
            shared.broadcast(&ServerMessage::Event { revision: *revision, change: Change::TaskCreated { task: task.clone() } });
        }
        made
    };
    match made {
        Ok((task, _)) => {
            // Its choices are stored before the first run reads them.
            let mut choices = choices;
            if choices.recipe.is_none() {
                choices.recipe = crate::recipes::default_for_new(shared, &task.workspace);
            }
            let account = choices.account.take();
            let task = if choices.is_empty() {
                task
            } else {
                match crate::choices::set(shared, &task.id, choices.model, choices.effort, choices.access, choices.recipe) {
                    Reply::Task { task } => task,
                    _ => task,
                }
            };
            // The account chosen on New thread (version 57): a thread's account is fixed before its first run.
            let task = match account.filter(|a| task.choices.account.as_deref() != Some(a.as_str())) {
                Some(a) => match crate::accounts::set_for_thread(shared, &task.id, &a) {
                    Reply::Task { task } => task,
                    _ => task,
                },
                None => task,
            };
            // Pictures and files: the thread's folder is made now, they are copied in, and the first run is told the words with them.
    let first = if attachments.is_empty() {
        None
    } else {
        match crate::attach::first_words(shared, &task, &words, attachments) {
            Ok(w) => Some(w),
            Err(refusal) => {
                let _ = runs::remove_task(shared, &task.id);
                return refusal;
            }
        }
    };
    // The agent starts by itself; how it goes arrives as events.
            let started = match &first {
            Some(words) => runs::start(shared, task.clone(), Some(words.clone())),
            None => runs::start(shared, task.clone(), None),
        };
        let _ = started;
            Reply::Task { task }
        }
        Err(e @ (NewTaskError::Empty | NewTaskError::TooLong)) => Reply::error(ErrorCode::InvalidWords, e.to_string()),
        Err(e @ NewTaskError::NoWorkspace) => Reply::error(ErrorCode::NotFound, e.to_string()),
        Err(e @ (NewTaskError::Removed(_) | NewTaskError::FolderMissing(_) | NewTaskError::Branch(_))) => Reply::error(ErrorCode::Refused, e.to_string()),
        Err(NewTaskError::Cat(e)) => cat_error(e),
        Err(e) => Reply::error(ErrorCode::Internal, e.to_string()),
    }
}

pub fn call(shared: &Arc<Shared>, request: Request) -> Reply {
    let text = serde_json::to_string(&ClientMessage { id: 1, request }).unwrap_or_default();
    let mut said_hello = true;
    answer(&text, 0, &mut said_hello, shared).1
}

/// The reply to one message, the id it answers, and whether the connection goes on.
fn answer(text: &str, conn: u64, said_hello: &mut bool, shared: &Arc<Shared>) -> (u64, Reply, Flow) {
    let msg: ClientMessage = match serde_json::from_str(text) {
        Ok(m) => m,
        Err(e) => {
            let id = serde_json::from_str::<serde_json::Value>(text).ok().and_then(|v| v.get("id").and_then(serde_json::Value::as_u64)).unwrap_or(0);
            return (id, Reply::error(ErrorCode::BadRequest, format!("not a request this daemon knows: {e}")), Flow::Continue);
        }
    };
    let id = msg.id;
    let internal = |e: neko_core::StoreError| Reply::error(ErrorCode::Internal, e.to_string());
    let reply = match msg.request {
        Request::Hello { protocol, .. } if protocol != PROTOCOL_VERSION => {
            let words = format!("This screen speaks protocol {protocol}; the daemon speaks {PROTOCOL_VERSION}. Update Neko.");
            return (id, Reply::error(ErrorCode::ProtocolMismatch, words), Flow::Stop);
        }
        Request::Hello { .. } => {
            *said_hello = true;
            Reply::Hello { daemon: env!("CARGO_PKG_VERSION").to_owned(), protocol: PROTOCOL_VERSION, workspace: neko_core::DEFAULT_WORKSPACE.to_owned() }
        }
        _ if !*said_hello => Reply::error(ErrorCode::HelloFirst, "Say hello first."),
        Request::ListTasks => match lock(&shared.core).store.all_tasks() {
            Ok(tasks) => Reply::Tasks { tasks },
            Err(e) => internal(e),
        },
        Request::GetTask { task } => match lock(&shared.core).store.get_task(&task) {
            Ok(Some(task)) => Reply::Task { task },
            Ok(None) => Reply::error(ErrorCode::NotFound, "There is no such thread."),
            Err(e) => internal(e),
        },
        Request::CreateTask { words, workspace, in_folder, from_branch, crew, choices } => create_task(shared, words, workspace, in_folder, from_branch, crew, choices, Vec::new()),
        Request::CreateTaskAttached { words, workspace, in_folder, from_branch, crew, choices, attachments } => create_task(shared, words, workspace, in_folder, from_branch, crew, choices, attachments),
        Request::RemoveTask { task } => runs::remove_task(shared, &task),
        Request::AskSide { task, side, question } => crate::side::ask(shared, &task, &side, &question),
        Request::CloseSide { task, side } => crate::side::close(shared, &task, &side),
        Request::ForkThread { task, run, summary } => crate::fork::fork(shared, &task, run, summary),
        Request::EditMessage { task, run, words, attachments } => crate::edit::edit(shared, task, run, words, attachments),
        Request::ListCats => match lock(&shared.core).cats() {
            Ok(cats) => Reply::Cats { cats },
            Err(e) => internal(e),
        },
        Request::CreateCat { name, face, purpose, workspace } => {
            let mut core = lock(&shared.core);
            match core.create_cat(&name, face.as_deref(), purpose.as_deref(), workspace.as_deref()) {
                Ok((cat, revision)) => {
                    shared.broadcast(&ServerMessage::Event { revision, change: Change::CatAdded { cat: cat.clone() } });
                    Reply::Cat { cat }
                }
                Err(e) => cat_error(e),
            }
        }
        Request::RenameCat { cat, name } => {
            let reply = one_cat(shared, |c| c.rename_cat(&cat, &name));
            // Its own thread's title is its name.
            if let Reply::Cat { cat: c } = &reply
                && let Some(t) = &c.thread
            {
                let core = lock(&shared.core);
                if let (Ok(Some(task)), Ok(revision)) = (core.store.get_task(t), core.store.revision()) {
                    shared.broadcast(&ServerMessage::Event { revision, change: Change::TaskUpdated { task } });
                }
            }
            reply
        }
        Request::SetCatFace { cat, face } => one_cat(shared, |c| c.set_cat_face(&cat, &face)),
        Request::SetCatPurpose { cat, purpose } => one_cat(shared, |c| c.set_cat_purpose(&cat, &purpose)),
        Request::SetCatWorkspace { cat, workspace } => one_cat(shared, |c| c.set_cat_workspace(&cat, workspace.as_deref())),
        Request::SetCatModel { cat, model } => one_cat(shared, |c| c.set_cat_model(&cat, model.as_deref())),
        Request::SetCatAccess { cat, access } => one_cat(shared, |c| c.set_cat_access(&cat, access)),
        Request::SetCatAway { cat, away } => one_cat(shared, |c| c.set_cat_away(&cat, away)),
        Request::SetCatProjects { cat, projects } => one_cat(shared, |c| c.set_cat_projects(&cat, &projects)),
        Request::ApplyCattainProposal { cat, name } => crate::cattains::proposal(shared, &cat, &name, true),
        Request::DiscardCattainProposal { cat, name } => crate::cattains::proposal(shared, &cat, &name, false),
        Request::OpenCattain { cat } => crate::cattains::open(shared, &cat),
        Request::GetCattainFile { cat, name } => crate::cattains::get(shared, &cat, &name),
        Request::SaveCattainFile { cat, name, text } => crate::cattains::change(shared, &cat, &name, Some(&text)),
        Request::RestoreCattainFile { cat, name } => crate::cattains::change(shared, &cat, &name, None),
        Request::RetireCat { cat } => one_cat(shared, |c| c.retire_cat(&cat)),
        Request::BringBackCat { cat } => one_cat(shared, |c| c.bring_back_cat(&cat)),
        Request::UndoMakeCattain { cat } => crate::cattains::undo_make(shared, &cat),
        Request::AnswerCatSuggestion { task, part, make } => crate::cattains::answer_suggestion(shared, &task, &part, make),
        Request::ListRounds => crate::rounds::list(shared),
        Request::CreateRound { name, words, cat, standing, workspace, schedule, on } => crate::rounds::create(shared, &name, &words, cat.as_deref(), standing, workspace.as_deref(), &schedule, on),
        Request::UpdateRound { round, name, words, cat, standing, workspace, schedule } => crate::rounds::update(shared, &round, &name, &words, cat.as_deref(), standing, workspace.as_deref(), &schedule),
        Request::SetRoundOn { round, on } => crate::rounds::set_on(shared, &round, on),
        Request::RemoveRound { round } => crate::rounds::remove(shared, &round),
        Request::RunRoundNow { round } => crate::rounds::run_now(shared, &round),
        Request::SetRoundsPaused { paused } => crate::rounds::set_paused(shared, paused),
        Request::RoundHistory { round } => crate::rounds::history(shared, &round),
        Request::DebugClock { offset_ms } => crate::rounds::debug_clock(shared, offset_ms),
        Request::ListWorkspaces => match lock(&shared.core).workspaces() {
            Ok(workspaces) => Reply::Workspaces { workspaces },
            Err(e) => internal(e),
        },
        Request::AddWorkspace { folder } => {
            let mut core = lock(&shared.core);
            let mut new_project = None;
            let reply = match core.add_workspace(&folder) {
                Ok(added) => {
                    if let Some(revision) = added.revision {
                        let change = if added.restored { Change::WorkspaceUpdated { workspace: added.workspace.clone() } } else { Change::WorkspaceAdded { workspace: added.workspace.clone() } };
                        shared.broadcast(&ServerMessage::Event { revision, change });
                    }
                    if !added.existed {
                        new_project = Some(added.workspace.id.clone());
                    }
                    Reply::Workspace { workspace: added.workspace, existed: added.existed }
                }
                Err(e) => workspace_error(e),
            };
            drop(core);
            // The project's `.mcp.json` is read now, with no lock held; its servers wait for approval.
            if let Some(ws) = new_project {
                crate::projects::added(shared, &ws);
            }
            reply
        }
        Request::RenameWorkspace { workspace, name } => {
            let mut core = lock(&shared.core);
            let done = core.rename_workspace(&workspace, &name);
            one_workspace(shared, done)
        }
        Request::RemoveWorkspace { workspace } => {
            let mut core = lock(&shared.core);
            let done = core.remove_workspace(&workspace);
            if done.is_ok() {
                crate::projects::forget(shared, &mut core, &workspace);
            }
            one_workspace(shared, done)
        }
        Request::LocateWorkspace { workspace, folder } => {
            let mut core = lock(&shared.core);
            let done = core.locate_workspace(&workspace, &folder);
            if let Ok((w, _)) = &done
                && let Some(f) = &w.folder
            {
                // Worktrees of its tasks find the moved repository again.
                let trees: Vec<std::path::PathBuf> = core.store.list_tasks(&workspace).unwrap_or_default().iter().map(|t| neko_core::workplace::worktree_root(&shared.runs.data_dir, &t.id)).collect();
                neko_core::workplace::repair(std::path::Path::new(f), &trees);
            }
            if done.is_ok() {
                // Its tasks' folder followed it: screens get them again.
                if let Ok(tasks) = core.store.list_tasks(&workspace) {
                    let revision = core.store.revision().unwrap_or(0);
                    for task in tasks {
                        shared.broadcast(&ServerMessage::Event { revision, change: Change::TaskUpdated { task } });
                    }
                }
            }
            one_workspace(shared, done)
        }
        Request::MoveWorkspace { workspace, to } => {
            let mut core = lock(&shared.core);
            match core.move_workspace(&workspace, to as usize) {
                Ok((changed, revision)) => {
                    for workspace in changed {
                        shared.broadcast(&ServerMessage::Event { revision, change: Change::WorkspaceUpdated { workspace } });
                    }
                    Reply::Ok
                }
                Err(e) => workspace_error(e),
            }
        }
        Request::GetTranscript { task } => {
            let core = lock(&shared.core);
            let s = &core.store;
            match (s.get_task(&task), s.runs_of(&task), s.parts_of(&task), s.permissions_of(&task)) {
                (Ok(Some(task)), Ok(runs), Ok(parts), Ok(permissions)) => Reply::Transcript { transcript: neko_protocol::Transcript { queued: s.queued_of(&task.id).unwrap_or_default(), task, runs, parts, permissions } },
                (Ok(None), ..) => Reply::error(ErrorCode::NotFound, "There is no such thread."),
                (Err(e), ..) | (_, Err(e), ..) | (_, _, Err(e), _) | (.., Err(e)) => internal(e),
            }
        }
        Request::SendQueuedNow { task, queued } => {
            let found = lock(&shared.core).store.get_task(&task);
            match found {
                Ok(Some(t)) => crate::queue::send_now(shared, t, &queued),
                Ok(None) => Reply::error(ErrorCode::NotFound, "There is no such thread."),
                Err(e) => internal(e),
            }
        }
        Request::DiscardQueued { task, queued } => crate::queue::discard(shared, &task, &queued),
        Request::FollowUp { task, words, answering, mode } => {
            if words.len() > neko_protocol::MAX_WORDS_BYTES {
                return (id, Reply::error(ErrorCode::InvalidWords, "That is too long to send. Put the long part in a file."), Flow::Continue);
            }
            let found = lock(&shared.core).store.get_task(&task);
            match found {
                // A kitten takes no messages yet: it is read, not talked to (docs/knowledge/subagents.md).
                Ok(Some(t)) if t.subagent.is_some() => Reply::error(ErrorCode::Refused, "A kitten takes no messages yet. Say it in the thread."),
                Ok(Some(t)) if answering.is_some() => {
                    // An answer to a question: only while the task still waits on that run's question (another screen, or a
                    // notification, may have answered it).
                    let newest = lock(&shared.core).store.runs_of(&t.id).ok().and_then(|mut r| r.pop()).map(|r| r.id);
                    if t.status != TaskStatus::Asked || newest != answering {
                        Reply::error(ErrorCode::AlreadyAnswered, "That was already answered.")
                    } else if words.trim().is_empty() {
                        Reply::error(ErrorCode::InvalidWords, "Type an answer first.")
                    } else {
                        match runs::start(shared, t, Some(words)) {
                            Ok(run) => Reply::Sent { fate: neko_protocol::SendFate::Started { run } },
                            // Another answer started a run first.
                            Err(Reply::Error { code: ErrorCode::Busy, .. }) => Reply::error(ErrorCode::AlreadyAnswered, "That was already answered."),
                            Err(r) => r,
                        }
                    }
                }
                Ok(Some(t)) => match crate::account::hold(shared) {
                    Some(held) => held,
                    None => crate::queue::send(shared, t, words, mode.unwrap_or_default()),
                },
                Ok(None) => Reply::error(ErrorCode::NotFound, "There is no such thread."),
                Err(e) => internal(e),
            }
        }
        Request::FollowUpAttached { task, words, mode, attachments } => crate::attach::follow_up(shared, task, words, mode, attachments),
        Request::GetMentions { task, workspace, query } => crate::attach::mentions(shared, task.as_ref(), workspace.as_deref(), &query),
        Request::StopTask { task } => runs::stop(shared, &task),
        Request::MarkRead { task } => mark(shared, &task, true),
        Request::MarkUnread { task } => mark(shared, &task, false),
        Request::PinTask { task, pinned } => shelve(shared, &task, Shelf::Pin, pinned),
        Request::SettleTask { task, settled } => shelve(shared, &task, Shelf::Settle, settled),
        Request::ArchiveTask { task, archived } => shelve(shared, &task, Shelf::Archive, archived),
        Request::SnoozeTask { task, until } => snooze(shared, &task, until.as_ref()),
        Request::ListClaudeSessions { workspace, folder } => crate::import::list(shared, &workspace, folder.as_deref()),
        Request::ImportClaudeSessions { workspace, sessions } => crate::import::import(shared, &workspace, &sessions),
        Request::SetChoices { task, model, effort, access, recipe } => crate::choices::set(shared, &task, model, effort, access, recipe),
        r @ (Request::ListAccounts { .. }
        | Request::AddAccount { .. }
        | Request::RenameAccount { .. }
        | Request::RemoveAccount { .. }
        | Request::SetAccount { .. }
        | Request::SetAccountDefault { .. }
        | Request::SignInAccount { .. }
        | Request::ContinueOnAccount { .. }) => crate::accounts::handle(shared, conn, r),
        Request::StopWaiting { task, wait } => crate::waits::stop_request(shared, &task, &wait),
        r @ (Request::GetChannel { .. } | Request::SetChannelOn { .. } | Request::SetChannelToken { .. } | Request::NewPairingCode { .. } | Request::UnpairChannel { .. } | Request::RemoveChannel { .. }) => crate::channels::handle(shared, r),
        r @ (Request::GetEmail | Request::SetEmailOn { .. } | Request::SaveEmail { .. } | Request::CheckEmail | Request::SetEmailCats { .. } | Request::RemoveEmail) => crate::email::handle(shared, r),
        Request::SetSafeMode { on } => crate::plugins::set_safe(shared, conn, on),
        Request::GetSafeMode => Reply::SafeMode { on: crate::plugins::safe_mode(shared) },
        r @ (Request::OpenTerminal { .. } | Request::ListTerminals { .. } | Request::TerminalScreen { .. } | Request::TerminalInput { .. } | Request::ResizeTerminal { .. } | Request::CloseTerminal { .. } | Request::TerminalText { .. } | Request::GetDevServer { .. } | Request::StartDevServer { .. } | Request::StopDevServer { .. } | Request::RestartDevServer { .. } | Request::SetDevCommand { .. } | Request::GetDevCommand { .. }) => crate::terminals::handle(shared, conn, r),
        Request::GetBrowser => crate::browser::get(shared),
        Request::SetBrowserOn { on } => crate::browser::set_on(shared, on),
        Request::RemoveBrowser => crate::browser::remove(shared),
        Request::BrowserShot { task } => crate::browser::shot(shared, &task),
        Request::BrowserPick { task } => crate::browser::pick(shared, &task),
        Request::BrowserTakeOver { task } => crate::browser::take_over(shared, &task),
        Request::BrowserHandBack { task } => crate::browser::hand_back(shared, &task),
        Request::StartDraft { task } => crate::subagents::start_draft(shared, &task),
        Request::StartBrief { task } => crate::cattains::start_brief(shared, &task),
        Request::EditDraft { task, prompt } => crate::subagents::edit_draft(shared, &task, &prompt),
        Request::DiscardDraft { task } => crate::subagents::discard_draft(shared, &task),
        Request::AnswerPermission { permission, decision, answers, note } => runs::answer_with(shared, &permission, decision, &answers, note.as_deref()),
        Request::AnswerDraft { permission, send, input } => crate::outbox::answer(shared, &permission, send, input),
        Request::ListLedger { limit } => crate::outbox::ledger(shared, limit),
        Request::GetRules { task } => crate::rules::get(shared, &task),
        Request::RemoveRule { permission } => crate::rules::remove(shared, &permission),
        Request::WatchTask { task } => {
            if let Some(c) = lock(&shared.conns).get_mut(&conn) {
                c.watching = task;
            }
            Reply::Ok
        }
        Request::ListRuntimes => {
            crate::account::recheck(shared);
            // The newest task's chosen folder: its own Claude Code settings count in the line Settings shows.
            let folder = lock(&shared.core).store.all_tasks().ok().and_then(|t| t.into_iter().find_map(|t| t.folder));
            let runtimes = shared.runs.infos(Duration::from_secs(10), folder.as_deref().map(std::path::Path::new));
            match lock(&shared.core).store.settings() {
                Ok(settings) => Reply::Runtimes { runtimes, settings },
                Err(e) => internal(e),
            }
        }
        Request::SetSettings { settings } => {
            let known = shared.runs.runtimes.iter().any(|r| r.id() == settings.runtime);
            if !known {
                return (id, Reply::error(ErrorCode::BadRequest, format!("Neko cannot run {} yet.", settings.runtime)), Flow::Continue);
            }
            let mut core = lock(&shared.core);
            let now = core.now();
            match core.store.set_settings(&settings, now) {
                Ok(revision) => {
                    shared.broadcast(&ServerMessage::Event { revision, change: Change::SettingsChanged { settings: settings.clone() } });
                    drop(core);
                    // "Let the Mac sleep" takes effect at once.
                    crate::power::poke(shared);
                    // "Settle threads a day after they're done" looks at once.
                    shared.rounds.poke();
                    Reply::Settings { settings }
                }
                Err(e) => internal(e),
            }
        }
        Request::ListNeeds => match neko_core::needs::derive(&lock(&shared.core).store) {
            // The account as the Needs you thread last found it (detection may run the CLI; a request does not wait on it).
            Ok(items) => {
                let (account, fine) = lock(&shared.needs.account).clone();
                let mut items = neko_core::needs::with(items, account, fine);
                crate::accounts::finish_needs(&mut items, &crate::accounts::last());
                Reply::Needs { items }
            }
            Err(e) => internal(e),
        },
        r @ (Request::ListPlugins
        | Request::UpdatePluginManifest { .. }
        | Request::ApprovePlugin { .. }
        | Request::DeclinePlugin { .. }
        | Request::SetPluginEnabled { .. }
        | Request::SetPluginAccess { .. }) => crate::plugins::quick(shared, &r).unwrap_or_else(|| Reply::error(ErrorCode::BadRequest, "Not a plugin request.")),
        r @ (Request::GetProjectRecipe { .. } | Request::SetProjectRecipe { .. } | Request::GetHouseRules | Request::SetHouseRules { .. }) => crate::recipes::quick(shared, &r).unwrap_or_else(|| Reply::error(ErrorCode::BadRequest, "Not a workflows request.")),
        r @ (Request::GetChecks { .. } | Request::SetChecksOn { .. } | Request::SetCheckEnabled { .. } | Request::SaveCheck { .. } | Request::RemoveCheck { .. } | Request::ResetChecks { .. } | Request::SetChecksTimeout { .. } | Request::AnswerChecks { .. }) => crate::checks::quick(shared, &r).unwrap_or_else(|| Reply::error(ErrorCode::BadRequest, "Not a checks request.")),
        r @ (Request::ApproveProjectPlugins { .. } | Request::DeclineProjectPlugins { .. } | Request::GetProjectBrings { .. }) => crate::projects::quick(shared, &r).unwrap_or_else(|| Reply::error(ErrorCode::BadRequest, "Not a project request.")),
        // Answered on their own threads (`session`); never reached here.
        Request::ListBranches { .. } => Reply::error(ErrorCode::Internal, "A branch request reached the wrong place."),
        Request::Search { .. } => Reply::error(ErrorCode::Internal, "A search request reached the wrong place."),
        Request::AddMcpJson { .. } | Request::AddPluginFolder { .. } | Request::SetPluginSetting { .. } | Request::TestPlugin { .. } | Request::RemovePlugin { .. } | Request::GoBackPlugin { .. } => Reply::error(ErrorCode::Internal, "A plugin request reached the wrong place."),
        Request::GetBriefing { from_ms, to_ms } => crate::briefing::get(shared, from_ms, to_ms),
        Request::MarkBriefingRead => crate::briefing::mark_read(shared),
        Request::GetBriefingSettings => crate::briefing::settings(shared),
        Request::SetBriefingSettings { settings } => crate::briefing::set_settings(shared, settings),
        Request::GetDiff { task, run, source } => crate::undo::diff(shared, &task, run, source),
        Request::GetDiffFile { task, run, path, full, source } => crate::undo::diff_file(shared, &task, run, source, &path, full),
        Request::GetOverview { task } => crate::undo::overview(shared, &task),
        Request::MergeKittens { task, part, action } => crate::land::merge_kittens(shared, &task, &part, action),
        Request::GetLand { task } => crate::land::get(shared, &task),
        Request::Land { task, how, confirmed } => crate::land::land(shared, &task, how, confirmed),
        Request::GetCommit { task } => crate::commit::get(shared, &task),
        Request::Commit { task, message, files, branch } => crate::commit::commit(shared, &task, &message, &files, branch.as_deref()),
        Request::GetPrPlan { task } => crate::pr::get_plan(shared, &task),
        Request::OpenPr { task, title, body, base, draft } => crate::pr::open(shared, &task, &title, &body, &base, draft),
        Request::PushPr { task, pr } => crate::pr::push(shared, &task, &pr),
        Request::WatchPr { task, pr, on } => crate::pr::watch(shared, &task, &pr, on),
        Request::GetPrSettings { workspace } => crate::pr::get_settings(shared, &workspace),
        Request::SetPrSettings { workspace, settings } => crate::pr::set_settings(shared, &workspace, settings),
        Request::GetLanded { task } => crate::land::get_landed(shared, &task),
        Request::UndoLand { task, part, kind, confirmed } => crate::land::undo_land(shared, &task, &part, kind, confirmed),
        Request::UndoRun { task, run, anyway, confirmed } => crate::undo::undo_run(shared, &task, &run, anyway, false, confirmed),
        Request::RedoRun { task, run, anyway } => crate::undo::undo_run(shared, &task, &run, anyway, true, true),
        Request::RevertRun { task, run, confirmed } => crate::undo::revert_run(shared, &task, &run, confirmed),
        Request::UndoStorage => crate::undo::storage(shared),
        Request::ClearUndo => crate::undo::clear(shared),
        Request::DayUsage { from_ms } => match lock(&shared.core).store.day_usage(from_ms) {
            Ok(usage) => Reply::DayUsage { usage },
            Err(e) => internal(e),
        },
        Request::GetUsage { from_ms } => match lock(&shared.core).store.usage_report(from_ms) {
            Ok(report) => Reply::Usage { report },
            Err(e) => internal(e),
        },
        Request::GetModelCosts { from_ms } => match lock(&shared.core).store.model_costs(from_ms) {
            Ok(models) => Reply::ModelCosts { from_ms, models },
            Err(e) => internal(e),
        },
        Request::GetThreadUsage { task } => match lock(&shared.core).store.thread_totals(&task) {
            Ok(totals) => Reply::ThreadUsage { totals },
            Err(e) => internal(e),
        },
        Request::GetLimits => match lock(&shared.core).store.limits() {
            Ok(limits) => Reply::Limits { limits },
            Err(e) => internal(e),
        },
        Request::Subscribe => {
            // The core stays locked while the connection is marked, so no change falls between the revision and the first event.
            let core = lock(&shared.core);
            match core.store.revision() {
                Ok(revision) => {
                    if let Some(c) = lock(&shared.conns).get_mut(&conn) {
                        c.subscribed = true;
                    }
                    crate::folders::screen_subscribed();
                    // A morning notification that waited for a screen is due now.
                    shared.rounds.poke();
                    crate::plugins::poke();
                    Reply::Subscribed { revision }
                }
                Err(e) => internal(e),
            }
        }
    };
    (id, reply, Flow::Continue)
}
