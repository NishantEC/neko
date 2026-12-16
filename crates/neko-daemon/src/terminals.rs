//! Terminals and the dev server (docs/knowledge/terminal.md): a shell in a thread's own folder on a real pseudo-terminal, and one dev
//! server per thread in a terminal of its own.
//!
//! The daemon owns every process here, as it owns a run's: each is started by pid, watched, and ended by pid (the run guard's rule, "nothing
//! Neko starts outlives what started it", docs/knowledge/run-guard.md). A terminal ends when the person closes it, when its thread is
//! removed, when the window that opened it goes away (the app quit), and when the daemon stops. What it started is recorded every 200 ms
//! with the start time of each process (`neko_core::guard::Descendants`), so a job that left the shell's group is still found, and a pid
//! reused by someone else is never touched.
//!
//! What the shell prints is parsed here (`vt100`, MIT: the screen, the colours, the scrollback, the alternate screen of vim and top)
//! and said to the window as rows of styled runs. Keys come back as the bytes a terminal sends. Neither goes near the agent: a terminal
//! is the person's own, so it never asks for permission (permissions.md) and nothing typed in it is sent to a run.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use neko_core::guard::Descendants;
use neko_protocol::terminal::{DEFAULT_COLS, DEFAULT_ROWS, MAX_PER_THREAD, MAX_TEXT_LINES, MAX_TOTAL};
use neko_protocol::{DevServer, DevSource, DevState, ErrorCode, Reply, Request, ServerMessage, TaskId, TermColor, TermRun, TerminalId, TerminalInfo, TerminalKind, TerminalScreen};

use crate::server::{Shared, lock};

/// Lines kept above the screen.
const SCROLLBACK: usize = 2000;
/// How long a polite end may take before it is made sure.
const POLITE: Duration = Duration::from_millis(1200);
/// The most an end may take.
const END_BOUND: Duration = Duration::from_secs(4);

pub struct Hub {
    map: Mutex<HashMap<String, Arc<Term>>>,
    /// The order they were opened in (the tab strip's order, and "Terminal 3").
    opened: AtomicU64,
}

impl Hub {
    pub fn new() -> Hub {
        Hub { map: Mutex::new(HashMap::new()), opened: AtomicU64::new(0) }
    }

    fn get(&self, id: &TerminalId) -> Option<Arc<Term>> {
        lock(&self.map).get(&id.0).cloned()
    }

    /// Every terminal of a thread, in the order they were opened.
    fn of(&self, task: &TaskId) -> Vec<Arc<Term>> {
        let mut v: Vec<Arc<Term>> = lock(&self.map).values().filter(|t| &t.task == task).cloned().collect();
        v.sort_by_key(|t| t.order);
        v
    }
}

struct Inner {
    parser: vt100::Parser,
    rev: u64,
    url: Option<String>,
    exit: Option<i32>,
}

struct Term {
    id: TerminalId,
    task: TaskId,
    kind: TerminalKind,
    title: String,
    folder: String,
    command: Option<String>,
    /// The connection that opened it: the terminal ends with it.
    conn: u64,
    order: u64,
    pid: libc::pid_t,
    master: File,
    inner: Mutex<Inner>,
    /// The process was reaped.
    done: AtomicBool,
    /// An end was asked for: the reader and the watcher finish.
    closing: AtomicBool,
    seen: Mutex<Descendants>,
}

impl Term {
    fn info(&self) -> TerminalInfo {
        let g = lock(&self.inner);
        TerminalInfo { id: self.id.clone(), task: self.task.clone(), kind: self.kind, title: self.title.clone(), folder: self.folder.clone(), command: self.command.clone(), alive: g.exit.is_none(), exit: g.exit, url: g.url.clone() }
    }

    fn alive(&self) -> bool {
        lock(&self.inner).exit.is_none()
    }
}

// ---- The pty ------------------------------------------------------------------------------------------------------------------------

fn winsize(cols: u16, rows: u16) -> libc::winsize {
    libc::winsize { ws_row: rows, ws_col: cols, ws_xpixel: 0, ws_ypixel: 0 }
}

/// Starts `program args` on a new pseudo-terminal as the leader of a session of its own. Returns the child and the master side.
fn spawn_pty(program: &str, args: &[&str], cwd: &Path, cols: u16, rows: u16, env: &[(&str, &str)]) -> std::io::Result<(Child, File)> {
    let (mut master, mut slave) = (0 as libc::c_int, 0 as libc::c_int);
    let mut ws = winsize(cols, rows);
    // SAFETY: two out-pointers to ints, and a winsize that lives through the call; the name and termios are not wanted.
    let ok = unsafe { libc::openpty(&raw mut master, &raw mut slave, std::ptr::null_mut(), std::ptr::null_mut(), &raw mut ws) };
    if ok != 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: openpty just made both and nothing else owns them.
    let (master, slave) = unsafe { (OwnedFd::from_raw_fd(master), OwnedFd::from_raw_fd(slave)) };
    // SAFETY: fcntl on an fd we own.
    unsafe { libc::fcntl(master.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) };
    let mut c = Command::new(program);
    c.args(args).current_dir(cwd);
    c.env("TERM", "xterm-256color").env("COLORTERM", "truecolor").env("TERM_PROGRAM", "Neko").env_remove("NO_COLOR");
    for (k, v) in env {
        c.env(k, v);
    }
    c.stdin(Stdio::from(slave.try_clone()?)).stdout(Stdio::from(slave.try_clone()?)).stderr(Stdio::from(slave));
    // SAFETY: only async-signal-safe calls between fork and exec: a new session, and this pty as its controlling terminal (fd 0 is the slave).
    unsafe {
        c.pre_exec(|| {
            libc::setsid();
            libc::ioctl(0, libc::TIOCSCTTY as _, 0);
            Ok(())
        });
    }
    let child = c.spawn()?;
    drop(c);
    Ok((child, File::from(master)))
}

fn shell() -> String {
    std::env::var("SHELL").ok().filter(|s| !s.is_empty() && Path::new(s).exists()).unwrap_or_else(|| "/bin/zsh".to_owned())
}

/// Every process whose session is `sid`: what a terminal's shell started and did not move to a session of its own. A job the shell put in
/// a group of its own (every job, in a shell that has job control) is in the session still, and stays in it when the shell has gone.
fn session_members(sid: libc::pid_t) -> Vec<libc::pid_t> {
    // SAFETY: a size query with no buffer.
    let n = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
    if n <= 0 {
        return Vec::new();
    }
    let mut buf = vec![0 as libc::pid_t; n as usize + 64];
    let bytes = (buf.len() * std::mem::size_of::<libc::pid_t>()) as libc::c_int;
    // SAFETY: the buffer holds `bytes` bytes; the call says how many pids it wrote.
    let got = unsafe { libc::proc_listallpids(buf.as_mut_ptr().cast(), bytes) };
    buf.truncate(got.max(0) as usize);
    // SAFETY: getsid only reads.
    buf.into_iter().filter(|p| *p > 0 && unsafe { libc::getsid(*p) } == sid).collect()
}

/// Signals every member of the shell's session, and says whether any is left (before the signal).
fn sweep_session(sid: libc::pid_t, sig: libc::c_int) -> bool {
    let members = session_members(sid);
    for p in &members {
        // SAFETY: a process found in the session this terminal started (no other process has this session id while one is left in it).
        unsafe { libc::kill(*p, sig) };
    }
    !members.is_empty()
}

// ---- The screen ---------------------------------------------------------------------------------------------------------------------

fn color(c: vt100::Color) -> TermColor {
    match c {
        vt100::Color::Default => TermColor::Default,
        vt100::Color::Idx(i) => TermColor::Idx(i),
        vt100::Color::Rgb(r, g, b) => TermColor::Rgb(r, g, b),
    }
}

fn row_runs(screen: &vt100::Screen, row: u16, cols: u16) -> Vec<TermRun> {
    let mut runs: Vec<TermRun> = Vec::new();
    for col in 0..cols {
        let Some(cell) = screen.cell(row, col) else { break };
        if cell.is_wide_continuation() {
            continue;
        }
        let text = if cell.has_contents() { cell.contents().to_owned() } else { " ".to_owned() };
        let look = TermRun { text: String::new(), fg: color(cell.fgcolor()), bg: color(cell.bgcolor()), bold: cell.bold(), italic: cell.italic(), underline: cell.underline(), inverse: cell.inverse() };
        match runs.last_mut() {
            Some(last) if (last.fg, last.bg, last.bold, last.italic, last.underline, last.inverse) == (look.fg, look.bg, look.bold, look.italic, look.underline, look.inverse) => last.text.push_str(&text),
            _ => runs.push(TermRun { text, ..look }),
        }
    }
    // Plain blanks at the end say nothing.
    while runs.last().is_some_and(|r| r.bg.is_default() && !r.inverse && !r.underline && r.text.chars().all(|c| c == ' ')) {
        runs.pop();
    }
    if let Some(last) = runs.last_mut()
        && last.bg.is_default()
        && !last.inverse
        && !last.underline
    {
        let t = last.text.trim_end_matches(' ').len();
        last.text.truncate(t);
    }
    runs
}

/// The screen as the window draws it, `scroll` lines up from the live one.
fn snapshot(t: &Term, g: &mut Inner, scroll: u32) -> TerminalScreen {
    g.parser.screen_mut().set_scrollback(usize::MAX);
    let history = g.parser.screen().scrollback();
    g.parser.screen_mut().set_scrollback(scroll as usize);
    let offset = g.parser.screen().scrollback();
    let screen = g.parser.screen();
    let (rows, cols) = screen.size();
    let lines = (0..rows).map(|r| row_runs(screen, r, cols)).collect();
    let cursor = (offset == 0 && !screen.hide_cursor()).then(|| screen.cursor_position());
    let out = TerminalScreen {
        id: t.id.clone(),
        rev: g.rev,
        cols,
        rows,
        lines,
        cursor,
        history: history as u32,
        offset: offset as u32,
        full_screen: screen.alternate_screen(),
        bracketed_paste: screen.bracketed_paste(),
        app_cursor: screen.application_cursor(),
        title: String::new(),
    };
    g.parser.screen_mut().set_scrollback(0);
    out
}

/// The last `n` lines the terminal shows or kept, as plain text.
fn text_of(g: &mut Inner, n: usize) -> String {
    g.parser.screen_mut().set_scrollback(usize::MAX);
    let history = g.parser.screen().scrollback();
    let (rows, cols) = g.parser.screen().size();
    let rows_us = rows as usize;
    let window = |g: &mut Inner, offset: usize| -> Vec<String> {
        g.parser.screen_mut().set_scrollback(offset);
        g.parser.screen().rows(0, cols).collect()
    };
    // Newest first: the live screen, then each page above it, then the part of the top page that is left.
    let mut pieces: Vec<Vec<String>> = vec![window(g, 0)];
    let mut have = pieces[0].iter().filter(|l| !l.trim().is_empty()).count();
    let mut offset = rows_us;
    while offset <= history && have < n {
        let w = window(g, offset);
        have += w.len();
        pieces.push(w);
        offset += rows_us;
    }
    if have < n && offset - rows_us < history {
        let left = history - (offset - rows_us);
        let w = window(g, history);
        pieces.push(w.into_iter().take(left).collect());
    }
    g.parser.screen_mut().set_scrollback(0);
    let all: Vec<String> = pieces.into_iter().rev().flatten().collect();
    neko_core::terminal::last_lines(&all.join("\n"), n)
}

// ---- Opening ------------------------------------------------------------------------------------------------------------------------

fn error(code: ErrorCode, words: impl Into<String>) -> Reply {
    Reply::error(code, words)
}

/// The folder a thread's terminal starts in: where its runs work (its own copy), else the project's folder.
fn folder_of(shared: &Shared, task: &TaskId) -> Result<(String, String, TaskId), Reply> {
    let core = lock(&shared.core);
    let t = match core.store.get_task(task) {
        Ok(Some(t)) => t,
        Ok(None) => return Err(error(ErrorCode::NotFound, "There is no such thread.")),
        Err(e) => return Err(error(ErrorCode::Internal, e.to_string())),
    };
    let root = t.subagent.as_ref().map_or_else(|| t.id.clone(), |s| s.root.clone());
    let place = core.store.place(&root).ok().flatten().map(|p| p.workdir).filter(|w| !w.is_empty() && Path::new(w).is_dir());
    let folder = place.or_else(|| core.store.get_workspace(&t.workspace).ok().flatten().and_then(|w| w.folder).filter(|f| Path::new(f).is_dir()));
    match folder {
        Some(f) => Ok((f, t.workspace, root)),
        None => Err(error(ErrorCode::InvalidFolder, "This thread has no folder yet. Its folder is made when its first message is sent.")),
    }
}

fn open_term(shared: &Arc<Shared>, conn: u64, root: &TaskId, kind: TerminalKind, folder: &str, command: Option<String>, cols: u16, rows: u16) -> Result<Arc<Term>, Reply> {
    {
        let map = lock(&shared.terminals.map);
        if map.len() >= MAX_TOTAL {
            return Err(error(ErrorCode::Refused, format!("Neko keeps at most {MAX_TOTAL} terminals open. Close one first.")));
        }
        if map.values().filter(|t| &t.task == root).count() >= MAX_PER_THREAD {
            return Err(error(ErrorCode::Refused, format!("A thread keeps at most {MAX_PER_THREAD} terminals open. Close one first.")));
        }
    }
    let (cols, rows) = (cols.clamp(10, 400), rows.clamp(2, 200));
    let sh = shell();
    // A debug daemon (the tests, the rig, pictures) may be told a prompt: the shell then starts plain, not as a login shell, with
    // placeholder names, so a picture never shows this Mac's own user or host. A release daemon ignores it.
    let ps1 = neko_core::dev::var("NEKO_TERM_PS1").filter(|_| command.is_none());
    let (args, env): (Vec<&str>, Vec<(&str, &str)>) = match (&command, &ps1) {
        (_, Some(p)) => (vec![], vec![("PS1", p.as_str()), ("ENV", ""), ("USER", "asha"), ("LOGNAME", "asha"), ("HOSTNAME", "laptop")]),
        (Some(c), None) => (vec!["-l", "-c", c.as_str()], vec![]),
        (None, None) => (vec!["-l"], vec![]),
    };
    let (mut child, master) = spawn_pty(&sh, &args, Path::new(folder), cols, rows, &env).map_err(|e| error(ErrorCode::Internal, format!("Neko could not start a shell here: {e}")))?;
    let pid = child.id() as libc::pid_t;
    let reader = master.try_clone().map_err(|e| error(ErrorCode::Internal, e.to_string()))?;
    let order = shared.terminals.opened.fetch_add(1, Ordering::SeqCst) + 1;
    let id = TerminalId(lock(&shared.core).new_id("term"));
    let n = lock(&shared.terminals.map).values().filter(|t| &t.task == root && t.kind == TerminalKind::Shell).count() + 1;
    let title = if kind == TerminalKind::Dev { "Dev server".to_owned() } else { format!("Terminal {n}") };
    let term = Arc::new(Term {
        id,
        task: root.clone(),
        kind,
        title,
        folder: folder.to_owned(),
        command,
        conn,
        order,
        pid,
        master,
        inner: Mutex::new(Inner { parser: vt100::Parser::new(rows, cols, SCROLLBACK), rev: 1, url: None, exit: None }),
        done: AtomicBool::new(false),
        closing: AtomicBool::new(false),
        seen: Mutex::new(Descendants::default()),
    });
    lock(&shared.terminals.map).insert(term.id.0.clone(), term.clone());
    let t = term.clone();
    let _ = std::thread::Builder::new().name("neko-term-read".into()).spawn(move || read_loop(&t, reader));
    let t = term.clone();
    let _ = std::thread::Builder::new().name("neko-term-watch".into()).spawn(move || {
        watch(&t, &mut child);
    });
    Ok(term)
}

/// An account's sign-in (docs/knowledge/accounts.md): the runtime's own sign-in command, started on a pseudo-terminal that belongs to no
/// thread, so the person completes the browser sign-in themselves. Everything else about a terminal holds: the daemon owns the process and
/// ends it by pid, with the window that opened it or with the daemon. When it ends, the CLI is asked afresh whether the account is signed in.
pub fn open_sign_in(shared: &Arc<Shared>, conn: u64, account: &neko_protocol::accounts::Account, cmd: &neko_core::runtime::SignInCommand, cols: u16, rows: u16) -> Reply {
    let root = TaskId(String::new());
    {
        let map = lock(&shared.terminals.map);
        if map.len() >= MAX_TOTAL {
            return error(ErrorCode::Refused, format!("Neko keeps at most {MAX_TOTAL} terminals open. Close one first."));
        }
        // One sign-in at a time for an account: a second press shows the one that is open.
        if let Some(t) = map.values().find(|t| t.kind == TerminalKind::SignIn && t.title == format!("Sign in to {}", account.name) && t.alive()) {
            return Reply::Terminal { terminal: t.info() };
        }
    }
    let folder = account.folder.clone().unwrap_or_default();
    let (cols, rows) = (cols.clamp(10, 400), rows.clamp(2, 200));
    let program = cmd.program.to_string_lossy().into_owned();
    let args: Vec<&str> = cmd.args.iter().map(String::as_str).collect();
    let env: Vec<(&str, &str)> = cmd.env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    // Started in the person's home, as a shell opened there would be; the account's folder is only what `CLAUDE_CONFIG_DIR` names.
    let cwd = std::env::var_os("HOME").map(std::path::PathBuf::from).filter(|h| h.is_dir()).unwrap_or_else(|| std::path::PathBuf::from("/"));
    let (mut child, master) = match spawn_pty(&program, &args, &cwd, cols, rows, &env) {
        Ok(x) => x,
        Err(e) => return error(ErrorCode::Internal, format!("Neko could not start the sign-in: {e}")),
    };
    let pid = child.id() as libc::pid_t;
    let reader = match master.try_clone() {
        Ok(r) => r,
        Err(e) => return error(ErrorCode::Internal, e.to_string()),
    };
    let order = shared.terminals.opened.fetch_add(1, Ordering::SeqCst) + 1;
    let id = TerminalId(lock(&shared.core).new_id("term"));
    let term = Arc::new(Term {
        id,
        task: root,
        kind: TerminalKind::SignIn,
        title: format!("Sign in to {}", account.name),
        folder,
        command: Some(format!("claude auth login")),
        conn,
        order,
        pid,
        master,
        inner: Mutex::new(Inner { parser: vt100::Parser::new(rows, cols, SCROLLBACK), rev: 1, url: None, exit: None }),
        done: AtomicBool::new(false),
        closing: AtomicBool::new(false),
        seen: Mutex::new(Descendants::default()),
    });
    lock(&shared.terminals.map).insert(term.id.0.clone(), term.clone());
    let t = term.clone();
    let _ = std::thread::Builder::new().name("neko-term-read".into()).spawn(move || read_loop(&t, reader));
    let t = term.clone();
    let _ = std::thread::Builder::new().name("neko-term-watch".into()).spawn(move || {
        watch(&t, &mut child);
    });
    // When it ends, the CLI is asked afresh and every screen told.
    let (t, s) = (term.clone(), shared.clone());
    let _ = std::thread::Builder::new().name("neko-term-signed-in".into()).spawn(move || {
        while t.alive() && !s.stopping.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(100));
        }
        if !s.stopping.load(Ordering::SeqCst) {
            crate::accounts::refresh(&s);
        }
    });
    Reply::Terminal { terminal: term.info() }
}

/// What the process prints, parsed, until it closes its side or an end is asked for.
fn read_loop(t: &Term, mut f: File) {
    let mut buf = [0u8; 16 * 1024];
    loop {
        let mut p = libc::pollfd { fd: f.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        // SAFETY: one pollfd, for an fd this thread owns.
        let n = unsafe { libc::poll(&raw mut p, 1, 200) };
        if n < 0 {
            if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            break;
        }
        if n == 0 {
            if t.closing.load(Ordering::SeqCst) || t.done.load(Ordering::SeqCst) && lock(&t.inner).exit.is_some() && drained(&t.master) {
                break;
            }
            continue;
        }
        match f.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                let mut g = lock(&t.inner);
                g.parser.process(&buf[..n]);
                g.rev += 1;
                if t.kind == TerminalKind::Dev && g.url.is_none() {
                    g.url = neko_core::terminal::first_url(&g.parser.screen().contents());
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            // EIO: the last holder of the slave side is gone.
            Err(_) => break,
        }
    }
}

/// Nothing more to read right now.
fn drained(f: &File) -> bool {
    let mut p = libc::pollfd { fd: f.as_raw_fd(), events: libc::POLLIN, revents: 0 };
    // SAFETY: one pollfd, for an fd the caller keeps open.
    unsafe { libc::poll(&raw mut p, 1, 0) == 0 }
}

/// Records what the process started, notices its end and reaps it, then sweeps what it left behind: nothing a terminal starts outlives it.
fn watch(t: &Term, child: &mut Child) {
    let mut tick = 0u32;
    loop {
        if tick % 2 == 0 {
            lock(&t.seen).record(t.pid);
        }
        tick += 1;
        match child.try_wait() {
            Ok(Some(status)) => {
                let code = status.code().or_else(|| status.signal().map(|s| -s)).unwrap_or(-1);
                t.done.store(true, Ordering::SeqCst);
                // What it left running goes with it (a job in the background, a server a script started).
                // What it started that is still in its session goes, then what was recorded (a job that left the session, a server a
                // script started): hang up first, for sure after. The group is signalled by pid straight away, as the run guard does.
                let seen = lock(&t.seen);
                // SAFETY: the group the shell led, signalled within a few milliseconds of reaping it; a group with members keeps its id.
                unsafe { libc::kill(-t.pid, libc::SIGHUP) };
                seen.signal(t.pid, t.pid, libc::SIGHUP);
                let until = Instant::now() + Duration::from_millis(900);
                let mut first = true;
                loop {
                    let in_session = sweep_session(t.pid, if first { libc::SIGHUP } else { libc::SIGKILL });
                    first = false;
                    let recorded_left = !seen.kill(t.pid);
                    if (!in_session && !recorded_left) || Instant::now() >= until {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(40));
                }
                drop(seen);
                let mut g = lock(&t.inner);
                g.exit = Some(code);
                g.rev += 1;
                return;
            }
            Ok(None) => {}
            Err(_) => return,
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Ends the process and everything it started: polite first (a hang-up for a shell, a terminate for a server), then for sure, by pid.
/// Returns when none is left, or after a bound. The terminal stays in the list, showing what it printed.
fn end_process(t: &Term) {
    if !t.alive() {
        // The watcher already swept what it left.
        lock(&t.seen).kill(t.pid);
        return;
    }
    t.closing.store(true, Ordering::SeqCst);
    let sig = if t.kind == TerminalKind::Dev { libc::SIGTERM } else { libc::SIGHUP };
    {
        let mut seen = lock(&t.seen);
        seen.record(t.pid);
        seen.signal(t.pid, t.pid, sig);
    }
    let start = Instant::now();
    while t.alive() && start.elapsed() < POLITE {
        std::thread::sleep(Duration::from_millis(25));
    }
    // For sure: the shell's own group while it is still ours (it is reaped only by the watcher, which has not seen it end), and every
    // recorded process that is still the same one.
    while start.elapsed() < END_BOUND {
        if t.alive() {
            // SAFETY: the session leader this terminal started and has not yet reaped: its pid and group are still its own.
            unsafe {
                libc::kill(-t.pid, libc::SIGKILL);
                libc::kill(t.pid, libc::SIGKILL);
            }
        }
        let members_left = sweep_session(t.pid, libc::SIGKILL);
        let clear = lock(&t.seen).kill(t.pid);
        if clear && !members_left && !t.alive() {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

/// Ends it and forgets it.
fn close_term(shared: &Shared, t: &Arc<Term>) {
    end_process(t);
    lock(&shared.terminals.map).remove(&t.id.0);
}

// ---- What the daemon does with them -----------------------------------------------------------------------------------------------

/// Every terminal of a thread ends (the thread is removed: its folder goes next).
pub fn end_task(shared: &Shared, task: &TaskId) {
    end_many(shared, shared.terminals.of(task));
}

/// The window that opened these went away (the app quit): they end.
pub fn connection_closed(shared: &Arc<Shared>, conn: u64) {
    let mine: Vec<Arc<Term>> = lock(&shared.terminals.map).values().filter(|t| t.conn == conn).cloned().collect();
    if mine.is_empty() {
        return;
    }
    let s = shared.clone();
    let _ = std::thread::Builder::new().name("neko-term-end".into()).spawn(move || end_many(&s, mine));
}

/// The daemon is stopping: every terminal ends before it does.
pub fn stopping(shared: &Shared) {
    let all: Vec<Arc<Term>> = lock(&shared.terminals.map).values().cloned().collect();
    end_many(shared, all);
}

/// Ends several at once and waits for them all (each is bounded).
fn end_many(shared: &Shared, terms: Vec<Arc<Term>>) {
    let handles: Vec<_> = terms
        .iter()
        .cloned()
        .filter_map(|t| std::thread::Builder::new().name("neko-term-end".into()).spawn(move || end_process(&t)).ok())
        .collect();
    for h in handles {
        let _ = h.join();
    }
    let mut map = lock(&shared.terminals.map);
    for t in &terms {
        map.remove(&t.id.0);
    }
}

pub fn is_slow(r: &Request) -> bool {
    matches!(r, Request::CloseTerminal { .. } | Request::StartDevServer { .. } | Request::StopDevServer { .. } | Request::RestartDevServer { .. })
}

/// Answers a request that ends a process on a thread of its own, sending the reply to its connection.
pub fn spawn_request(shared: &Arc<Shared>, conn: u64, reply_id: u64, request: Request) {
    let s = shared.clone();
    let spawned = std::thread::Builder::new().name("neko-term-request".into()).spawn(move || {
        let reply = handle(&s, conn, request);
        s.send_to(conn, &ServerMessage::Reply { id: reply_id, reply });
    });
    if spawned.is_err() {
        shared.send_to(conn, &ServerMessage::Reply { id: reply_id, reply: error(ErrorCode::Internal, "Neko could not start to answer that.") });
    }
}

fn infos(shared: &Shared, task: &TaskId) -> Vec<TerminalInfo> {
    shared.terminals.of(task).iter().map(|t| t.info()).collect()
}

fn not_there() -> Reply {
    error(ErrorCode::NotFound, "That terminal is not open any more.")
}

/// One terminal or dev-server request.
pub fn handle(shared: &Arc<Shared>, conn: u64, request: Request) -> Reply {
    match request {
        Request::OpenTerminal { task, cols, rows } => {
            let (folder, _, root) = match folder_of(shared, &task) {
                Ok(f) => f,
                Err(r) => return r,
            };
            match open_term(shared, conn, &root, TerminalKind::Shell, &folder, None, cols.unwrap_or(DEFAULT_COLS), rows.unwrap_or(DEFAULT_ROWS)) {
                Ok(t) => Reply::Terminal { terminal: t.info() },
                Err(r) => r,
            }
        }
        Request::ListTerminals { task } => {
            let root = lock(&shared.core).store.get_task(&task).ok().flatten().map_or(task.clone(), |t| t.subagent.map_or(t.id, |s| s.root));
            Reply::Terminals { terminals: infos(shared, &root), task }
        }
        Request::TerminalScreen { terminal, since, scroll } => {
            let Some(t) = shared.terminals.get(&terminal) else { return not_there() };
            let info = t.info();
            let mut g = lock(&t.inner);
            if since == Some(g.rev) && scroll == 0 {
                return Reply::TerminalScreen { info, screen: None };
            }
            let screen = snapshot(&t, &mut g, scroll);
            Reply::TerminalScreen { info, screen: Some(screen) }
        }
        Request::TerminalInput { terminal, text } => {
            let Some(t) = shared.terminals.get(&terminal) else { return not_there() };
            if !t.alive() {
                return error(ErrorCode::Refused, "That terminal has ended.");
            }
            match (&t.master).write_all(text.as_bytes()) {
                Ok(()) => Reply::Ok,
                Err(e) => error(ErrorCode::Internal, format!("Neko could not type there: {e}")),
            }
        }
        Request::ResizeTerminal { terminal, cols, rows } => {
            let Some(t) = shared.terminals.get(&terminal) else { return not_there() };
            let (cols, rows) = (cols.clamp(10, 400), rows.clamp(2, 200));
            let mut g = lock(&t.inner);
            if g.parser.screen().size() != (rows, cols) {
                g.parser.screen_mut().set_size(rows, cols);
                g.rev += 1;
                let ws = winsize(cols, rows);
                // SAFETY: the master side of a pty this terminal owns, and a winsize that lives through the call.
                unsafe { libc::ioctl(t.master.as_raw_fd(), libc::TIOCSWINSZ as _, &raw const ws) };
            }
            Reply::Ok
        }
        Request::CloseTerminal { terminal } => {
            let Some(t) = shared.terminals.get(&terminal) else { return Reply::Ok };
            close_term(shared, &t);
            Reply::Ok
        }
        Request::TerminalText { terminal, lines } => {
            let Some(t) = shared.terminals.get(&terminal) else { return not_there() };
            let mut g = lock(&t.inner);
            Reply::TerminalText { id: terminal, text: text_of(&mut g, lines.clamp(1, MAX_TEXT_LINES) as usize) }
        }
        Request::GetDevServer { task } => dev_reply(shared, &task),
        Request::StartDevServer { task, replace } => start_dev(shared, conn, &task, replace),
        Request::StopDevServer { task } => {
            let root = root_of(shared, &task);
            if let Some(t) = dev_of(shared, &root) {
                end_process(&t);
            }
            dev_reply(shared, &task)
        }
        Request::RestartDevServer { task } => start_dev(shared, conn, &task, true),
        Request::GetDevCommand { workspace } => {
            let core = lock(&shared.core);
            let custom = core.store.dev_command(&workspace).ok().flatten();
            let folder = core.store.get_workspace(&workspace).ok().flatten().and_then(|w| w.folder);
            let found = folder.and_then(|f| neko_core::terminal::detect_dev(Path::new(&f)));
            Reply::DevCommand { workspace, custom, source: found.as_ref().map(|f| f.1), found: found.map(|f| f.0) }
        }
        Request::SetDevCommand { workspace, command } => {
            let done = lock(&shared.core).store.set_dev_command(&workspace, command.as_deref());
            match done {
                Ok(()) => Reply::Ok,
                Err(e) => error(ErrorCode::Internal, e.to_string()),
            }
        }
        _ => error(ErrorCode::BadRequest, "Not a terminal request."),
    }
}

fn root_of(shared: &Shared, task: &TaskId) -> TaskId {
    lock(&shared.core).store.get_task(task).ok().flatten().map_or_else(|| task.clone(), |t| t.subagent.map_or(t.id, |s| s.root))
}

fn dev_of(shared: &Shared, root: &TaskId) -> Option<Arc<Term>> {
    shared.terminals.of(root).into_iter().find(|t| t.kind == TerminalKind::Dev)
}

/// What Start would run for a thread: the person's command for its project, else what the folder names.
fn dev_plan(shared: &Shared, task: &TaskId) -> Result<(String, String, TaskId, Option<(String, DevSource)>, Option<String>), Reply> {
    let (folder, workspace, root) = folder_of(shared, task)?;
    let custom = lock(&shared.core).store.dev_command(&workspace).ok().flatten();
    let chosen = match &custom {
        Some(c) => Some((c.clone(), DevSource::Person)),
        None => neko_core::terminal::detect_dev(Path::new(&folder)),
    };
    Ok((folder, workspace, root, chosen, custom))
}

fn dev_reply(shared: &Shared, task: &TaskId) -> Reply {
    let root = root_of(shared, task);
    let (command, source, custom) = match dev_plan(shared, task) {
        Ok((_, _, _, chosen, custom)) => (chosen.as_ref().map(|c| c.0.clone()), chosen.map(|c| c.1), custom),
        // No folder yet: nothing to start, and the words say why when Start is pressed.
        Err(_) => (None, None, None),
    };
    let running = dev_of(shared, &root);
    let info = running.as_ref().map(|t| t.info());
    let state = match &info {
        Some(i) if i.alive => DevState::Running,
        Some(_) => DevState::Exited,
        None => DevState::Off,
    };
    Reply::DevServer { dev: DevServer { task: root, state, command: info.as_ref().and_then(|i| i.command.clone()).or(command), source, custom, terminal: info.as_ref().map(|i| i.id.clone()), url: info.and_then(|i| i.url) } }
}

fn start_dev(shared: &Arc<Shared>, conn: u64, task: &TaskId, replace: bool) -> Reply {
    let (folder, _, root, chosen, _) = match dev_plan(shared, task) {
        Ok(p) => p,
        Err(r) => return r,
    };
    let Some((command, _)) = chosen else {
        return error(ErrorCode::NotFound, "This project names no dev server. Set a command for it on its Project page, or add a \"dev\" script to package.json.");
    };
    if let Some(old) = dev_of(shared, &root) {
        if old.alive() && !replace {
            let what = old.command.clone().unwrap_or_default();
            return error(ErrorCode::Busy, format!("A dev server is running for this thread ({what}). Starting another stops it."));
        }
        close_term(shared, &old);
    }
    match open_term(shared, conn, &root, TerminalKind::Dev, &folder, Some(command), 100, 28) {
        Ok(_) => dev_reply(shared, task),
        Err(r) => r,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inner(rows: u16, cols: u16) -> Inner {
        Inner { parser: vt100::Parser::new(rows, cols, 100), rev: 1, url: None, exit: None }
    }

    #[test]
    fn colours_and_looks_become_runs_and_blanks_at_the_end_are_dropped() {
        let mut g = inner(3, 40);
        g.parser.process(b"plain \x1b[1;32mgreen bold\x1b[0m end   \r\n\x1b[41m red \x1b[0m");
        let s = g.parser.screen();
        let r0 = row_runs(s, 0, 40);
        assert_eq!(r0.iter().map(|r| r.text.as_str()).collect::<Vec<_>>(), ["plain ", "green bold", " end"]);
        assert_eq!(r0[1].fg, TermColor::Idx(2));
        assert!(r0[1].bold && !r0[0].bold);
        let r1 = row_runs(s, 1, 40);
        assert_eq!(r1, vec![TermRun { bg: TermColor::Idx(1), ..TermRun::plain(" red ") }]);
        assert!(row_runs(s, 2, 40).is_empty());
    }

    #[test]
    fn text_reads_back_what_scrolled_off_the_screen_too() {
        let mut g = inner(4, 20);
        for i in 1..=10 {
            g.parser.process(format!("line {i}\r\n").as_bytes());
        }
        assert_eq!(text_of(&mut g, 3), "line 8\nline 9\nline 10");
        let all = text_of(&mut g, 100);
        assert_eq!(all.lines().count(), 10, "{all}");
        assert!(all.starts_with("line 1\n"));
        // Reading it leaves the screen where it was.
        assert_eq!(g.parser.screen().scrollback(), 0);
    }
}
