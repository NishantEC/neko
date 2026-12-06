//! Terminals and the dev server (docs/knowledge/terminal.md; protocol 48), through the real daemon with real shells (`/bin/sh`) on real
//! pseudo-terminals: what a shell prints is seen, what it starts ends with it (closing, removing the thread, the window going away,
//! the daemon stopping), a dev server is found from the project, shows its address and is stopped by pid, and nothing typed in a terminal
//! reaches the agent.

mod support;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use neko_protocol::client::Client;
use neko_protocol::*;
use support::*;

const T: Duration = Duration::from_secs(30);

fn until(what: &str, mut ok: impl FnMut() -> bool) {
    let end = Instant::now() + T;
    while !ok() {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(30));
    }
}

fn pid_alive(pid: i32) -> bool {
    // SAFETY: signal 0 only asks whether the process exists.
    unsafe { libc::kill(pid, 0) == 0 }
}

/// A project folder of its own (no git needed: a terminal opens in the project's folder until the thread has its own).
fn project(name: &str) -> PathBuf {
    let d = temp_dir(name);
    let p = d.join("acme-api");
    std::fs::create_dir_all(&p).unwrap();
    std::fs::write(p.join("README.md"), "# Acme\n").unwrap();
    p.canonicalize().unwrap()
}

fn data_of(p: &Path) -> PathBuf {
    p.parent().unwrap().join("data")
}

fn start(p: &Path) -> Daemon {
    Daemon::start_with(data_of(p), &[("SHELL", "/bin/sh")])
}

fn workspace(c: &mut Client, folder: &Path) -> Workspace {
    match c.request(Request::AddWorkspace { folder: folder.to_string_lossy().into_owned() }).unwrap() {
        Reply::Workspace { workspace, .. } => workspace,
        r => panic!("add: {r:?}"),
    }
}

fn thread(c: &mut Client, ws: &Workspace) -> Task {
    match c.request(Request::CreateTask { crew: None, words: "Look around".into(), workspace: Some(ws.id.clone()), in_folder: true, from_branch: None, choices: Default::default() }).unwrap() {
        Reply::Task { task } => task,
        r => panic!("create: {r:?}"),
    }
}

fn rests(c: &mut Client, id: &TaskId) {
    until("the thread to rest", || match c.request(Request::GetTask { task: id.clone() }).unwrap() {
        Reply::Task { task } => task.status == TaskStatus::Done,
        r => panic!("{r:?}"),
    });
}

fn open(c: &mut Client, task: &TaskId) -> TerminalInfo {
    match c.request(Request::OpenTerminal { task: task.clone(), cols: Some(100), rows: Some(24) }).unwrap() {
        Reply::Terminal { terminal } => terminal,
        r => panic!("open: {r:?}"),
    }
}

fn type_in(c: &mut Client, id: &TerminalId, text: &str) {
    assert_eq!(c.request(Request::TerminalInput { terminal: id.clone(), text: text.into() }).unwrap(), Reply::Ok);
}

fn screen_text(c: &mut Client, id: &TerminalId) -> String {
    match c.request(Request::TerminalText { terminal: id.clone(), lines: 100 }).unwrap() {
        Reply::TerminalText { text, .. } => text,
        r => panic!("{r:?}"),
    }
}

fn until_text(c: &mut Client, id: &TerminalId, want: &str) {
    let end = Instant::now() + T;
    loop {
        let t = screen_text(c, id);
        if t.contains(want) {
            return;
        }
        assert!(Instant::now() < end, "timed out waiting for {want:?} on the screen, which said {t:?}");
        std::thread::sleep(Duration::from_millis(30));
    }
}

fn read_pid(file: &Path) -> i32 {
    let mut pid = None;
    until(&format!("{}", file.display()), || {
        pid = std::fs::read_to_string(file).ok().and_then(|s| s.trim().parse::<i32>().ok());
        pid.is_some()
    });
    pid.unwrap()
}

fn list(c: &mut Client, task: &TaskId) -> Vec<TerminalInfo> {
    match c.request(Request::ListTerminals { task: task.clone() }).unwrap() {
        Reply::Terminals { terminals, .. } => terminals,
        r => panic!("{r:?}"),
    }
}

/// Opens a terminal whose shell has a background job; returns the shell's pid and the job's.
fn with_job(c: &mut Client, task: &TaskId, dir: &Path) -> (TerminalInfo, i32, i32) {
    let t = open(c, task);
    let (shell, job) = (dir.join("shell.pid"), dir.join("job.pid"));
    type_in(c, &t.id, &format!("echo $$ > {}\n", shell.display()));
    type_in(c, &t.id, &format!("sleep 300 & echo $! > {}\n", job.display()));
    let (sp, jp) = (read_pid(&shell), read_pid(&job));
    assert!(pid_alive(sp) && pid_alive(jp));
    (t, sp, jp)
}

fn gone(what: &str, pids: &[i32]) {
    until(what, || pids.iter().all(|p| !pid_alive(*p)));
}

#[test]
fn a_terminal_opens_in_the_project_folder_and_shows_what_the_shell_prints() {
    let p = project("term-hello");
    let d = start(&p);
    let mut c = d.client();
    let ws = workspace(&mut c, &p);
    let t = thread(&mut c, &ws);
    rests(&mut c, &t.id);
    let term = open(&mut c, &t.id);
    assert_eq!((term.kind, term.alive, term.title.as_str()), (TerminalKind::Shell, true, "Terminal 1"));
    assert_eq!(Path::new(&term.folder).canonicalize().unwrap(), p);
    type_in(&mut c, &term.id, "echo hello; pwd; ls\n");
    until_text(&mut c, &term.id, "README.md");
    let text = screen_text(&mut c, &term.id);
    assert!(text.contains("hello") && text.contains(p.file_name().unwrap().to_str().unwrap()), "{text}");
    // The screen as runs, and "unchanged" when nothing moved since.
    let (rev, rows) = match c.request(Request::TerminalScreen { terminal: term.id.clone(), since: None, scroll: 0 }).unwrap() {
        Reply::TerminalScreen { screen: Some(s), info } => {
            assert!(info.alive);
            assert!(s.lines.iter().flatten().any(|r| r.text.contains("hello")));
            (s.rev, s.lines.len())
        }
        r => panic!("{r:?}"),
    };
    assert_eq!(rows, 24);
    std::thread::sleep(Duration::from_millis(300));
    match c.request(Request::TerminalScreen { terminal: term.id.clone(), since: Some(rev), scroll: 0 }).unwrap() {
        Reply::TerminalScreen { screen: None, .. } => {}
        r => panic!("a screen that did not change was sent again: {r:?}"),
    }
    // A second terminal is a second shell; the list keeps their order.
    let two = open(&mut c, &t.id);
    assert_eq!(two.title, "Terminal 2");
    assert_eq!(list(&mut c, &t.id).iter().map(|i| i.title.as_str()).collect::<Vec<_>>(), ["Terminal 1", "Terminal 2"]);
}

#[test]
fn closing_a_terminal_ends_the_shell_and_what_it_started_by_pid() {
    let p = project("term-close");
    let d = start(&p);
    let mut c = d.client();
    let ws = workspace(&mut c, &p);
    let t = thread(&mut c, &ws);
    rests(&mut c, &t.id);
    let (term, shell, job) = with_job(&mut c, &t.id, p.parent().unwrap());
    assert_eq!(c.request(Request::CloseTerminal { terminal: term.id.clone() }).unwrap(), Reply::Ok);
    gone("the shell and its job to end", &[shell, job]);
    assert!(list(&mut c, &t.id).is_empty());
    assert!(matches!(c.request(Request::TerminalScreen { terminal: term.id, since: None, scroll: 0 }).unwrap(), Reply::Error { code: ErrorCode::NotFound, .. }));
}

#[test]
fn a_shell_that_exits_takes_its_background_jobs_with_it() {
    let p = project("term-exit");
    let d = start(&p);
    let mut c = d.client();
    let ws = workspace(&mut c, &p);
    let t = thread(&mut c, &ws);
    rests(&mut c, &t.id);
    let (term, _, job) = with_job(&mut c, &t.id, p.parent().unwrap());
    type_in(&mut c, &term.id, "exit 3\n");
    until("the shell to end", || list(&mut c, &t.id).first().is_some_and(|i| !i.alive));
    assert_eq!(list(&mut c, &t.id)[0].exit, Some(3));
    gone("the job it left to end", &[job]);
}

#[test]
fn removing_the_thread_ends_its_terminals() {
    let p = project("term-remove");
    let d = start(&p);
    let mut c = d.client();
    let ws = workspace(&mut c, &p);
    let t = thread(&mut c, &ws);
    rests(&mut c, &t.id);
    let (_, shell, job) = with_job(&mut c, &t.id, p.parent().unwrap());
    assert_eq!(c.request(Request::RemoveTask { task: t.id.clone() }).unwrap(), Reply::Ok);
    gone("the shell and its job to end", &[shell, job]);
}

#[test]
fn the_window_going_away_ends_its_terminals_but_not_another_windows() {
    let p = project("term-conn");
    let d = start(&p);
    let mut c = d.client();
    let ws = workspace(&mut c, &p);
    let t = thread(&mut c, &ws);
    rests(&mut c, &t.id);
    let dir = p.parent().unwrap().to_path_buf();
    let (_, shell, job) = with_job(&mut c, &t.id, &dir);
    // Another window's terminal stays while this one goes.
    let mut other = d.client();
    let kept = open(&mut other, &t.id);
    type_in(&mut other, &kept.id, &format!("echo $$ > {}\n", dir.join("other.pid").display()));
    let other_pid = read_pid(&dir.join("other.pid"));
    drop(c);
    gone("the closed window's shell and job to end", &[shell, job]);
    assert!(pid_alive(other_pid), "the other window's shell was ended too");
    until("the closed window's terminal to be forgotten", || list(&mut other, &t.id).len() == 1);
    assert!(pid_alive(other_pid));
}

#[test]
fn stopping_the_daemon_ends_every_terminal() {
    let p = project("term-stop");
    let mut d = start(&p);
    let mut c = d.client();
    let ws = workspace(&mut c, &p);
    let t = thread(&mut c, &ws);
    rests(&mut c, &t.id);
    let (_, shell, job) = with_job(&mut c, &t.id, p.parent().unwrap());
    d.stop();
    gone("the shell and its job to end", &[shell, job]);
}

#[test]
fn nothing_typed_in_a_terminal_reaches_the_agent() {
    let p = project("term-agent");
    let d = start(&p);
    let mut c = d.client();
    let ws = workspace(&mut c, &p);
    let t = thread(&mut c, &ws);
    rests(&mut c, &t.id);
    let before = match c.request(Request::GetTranscript { task: t.id.clone() }).unwrap() {
        Reply::Transcript { transcript } => transcript.parts.len(),
        r => panic!("{r:?}"),
    };
    let term = open(&mut c, &t.id);
    type_in(&mut c, &term.id, "echo please-do-not-send-this\n");
    until_text(&mut c, &term.id, "please-do-not-send-this");
    std::thread::sleep(Duration::from_millis(300));
    match c.request(Request::GetTranscript { task: t.id.clone() }).unwrap() {
        Reply::Transcript { transcript } => {
            assert_eq!(transcript.parts.len(), before, "a terminal made a part in the thread");
            assert!(!format!("{:?}", transcript.parts).contains("please-do-not-send-this"));
        }
        r => panic!("{r:?}"),
    }
    assert_eq!(match c.request(Request::GetTask { task: t.id.clone() }).unwrap() {
        Reply::Task { task } => task.status,
        r => panic!("{r:?}"),
    }, TaskStatus::Done);
}

#[test]
fn terminals_stay_when_another_thread_is_looked_at_and_are_counted() {
    let p = project("term-two");
    let d = start(&p);
    let mut c = d.client();
    let ws = workspace(&mut c, &p);
    let a = thread(&mut c, &ws);
    rests(&mut c, &a.id);
    let b = thread(&mut c, &ws);
    rests(&mut c, &b.id);
    open(&mut c, &a.id);
    assert_eq!(list(&mut c, &b.id).len(), 0);
    assert_eq!(list(&mut c, &a.id).len(), 1);
    for _ in 1..neko_protocol::terminal::MAX_PER_THREAD {
        open(&mut c, &a.id);
    }
    match c.request(Request::OpenTerminal { task: a.id.clone(), cols: None, rows: None }).unwrap() {
        Reply::Error { code: ErrorCode::Refused, message } => assert!(message.contains("at most"), "{message}"),
        r => panic!("{r:?}"),
    }
}

// ---- The dev server -----------------------------------------------------------------------------------------------------------------

fn dev(r: Reply) -> DevServer {
    match r {
        Reply::DevServer { dev } => dev,
        r => panic!("dev: {r:?}"),
    }
}

#[test]
fn the_dev_server_is_read_from_the_project_and_never_run_to_find_out() {
    let p = project("dev-detect");
    std::fs::write(p.join("package.json"), r#"{"scripts":{"start":"node server.js","dev":"vite"}}"#).unwrap();
    std::fs::write(p.join("pnpm-lock.yaml"), "").unwrap();
    let d = start(&p);
    let mut c = d.client();
    let ws = workspace(&mut c, &p);
    let t = thread(&mut c, &ws);
    rests(&mut c, &t.id);
    let s = dev(c.request(Request::GetDevServer { task: t.id.clone() }).unwrap());
    assert_eq!((s.state, s.command.as_deref(), s.source), (DevState::Off, Some("pnpm run dev"), Some(DevSource::Dev)));
    assert!(list(&mut c, &t.id).is_empty(), "reading the project started something");
    match c.request(Request::GetDevCommand { workspace: ws.id.clone() }).unwrap() {
        Reply::DevCommand { custom, found, source, .. } => assert_eq!((custom, found.as_deref(), source), (None, Some("pnpm run dev"), Some(DevSource::Dev))),
        r => panic!("{r:?}"),
    }
    // The person's own command wins, and clearing it reads the project again.
    assert_eq!(c.request(Request::SetDevCommand { workspace: ws.id.clone(), command: Some("make serve".into()) }).unwrap(), Reply::Ok);
    let s = dev(c.request(Request::GetDevServer { task: t.id.clone() }).unwrap());
    assert_eq!((s.command.as_deref(), s.source, s.custom.as_deref()), (Some("make serve"), Some(DevSource::Person), Some("make serve")));
    assert_eq!(c.request(Request::SetDevCommand { workspace: ws.id.clone(), command: None }).unwrap(), Reply::Ok);
    assert_eq!(dev(c.request(Request::GetDevServer { task: t.id.clone() }).unwrap()).source, Some(DevSource::Dev));
}

#[test]
fn a_project_with_no_dev_server_says_so_in_words() {
    let p = project("dev-none");
    let d = start(&p);
    let mut c = d.client();
    let ws = workspace(&mut c, &p);
    let t = thread(&mut c, &ws);
    rests(&mut c, &t.id);
    match c.request(Request::StartDevServer { task: t.id.clone(), replace: false }).unwrap() {
        Reply::Error { code: ErrorCode::NotFound, message } => assert!(message.contains("Project page"), "{message}"),
        r => panic!("{r:?}"),
    }
}

/// A fake dev server: prints what Vite prints (with the port in bold), writes its pid, and sleeps.
fn fake_server(p: &Path) -> String {
    let dir = p.parent().unwrap();
    std::fs::write(
        p.join("dev.sh"),
        format!("echo $$ > {}\nprintf '\\n  VITE ready\\n\\n  Local:   http://localhost:\\033[1m5173\\033[22m/\\n'\nsleep 300 &\nwait\n", dir.join("dev.pid").display()),
    )
    .unwrap();
    "sh dev.sh".to_owned()
}

#[test]
fn a_dev_server_runs_shows_its_address_asks_before_a_second_and_stops_by_pid() {
    let p = project("dev-run");
    let command = fake_server(&p);
    let d = start(&p);
    let mut c = d.client();
    let ws = workspace(&mut c, &p);
    let t = thread(&mut c, &ws);
    rests(&mut c, &t.id);
    assert_eq!(c.request(Request::SetDevCommand { workspace: ws.id.clone(), command: Some(command) }).unwrap(), Reply::Ok);
    let s = dev(c.request(Request::StartDevServer { task: t.id.clone(), replace: false }).unwrap());
    assert_eq!(s.state, DevState::Running);
    let id = s.terminal.clone().unwrap();
    let pid = read_pid(&p.parent().unwrap().join("dev.pid"));
    // Its output is a terminal's, and the address it printed (the port in bold) is found.
    until_text(&mut c, &id, "VITE ready");
    until("the address", || dev(c.request(Request::GetDevServer { task: t.id.clone() }).unwrap()).url.as_deref() == Some("http://localhost:5173"));
    assert_eq!(list(&mut c, &t.id).iter().filter(|i| i.kind == TerminalKind::Dev).count(), 1);
    // A second start asks first: busy, and nothing changed.
    match c.request(Request::StartDevServer { task: t.id.clone(), replace: false }).unwrap() {
        Reply::Error { code: ErrorCode::Busy, .. } => {}
        r => panic!("{r:?}"),
    }
    assert!(pid_alive(pid));
    // Restart: the first ends, a new one runs.
    let again = dev(c.request(Request::RestartDevServer { task: t.id.clone() }).unwrap());
    assert_eq!(again.state, DevState::Running);
    assert_ne!(again.terminal, s.terminal);
    gone("the first server to end", &[pid]);
    let pid2 = {
        until("the second pid", || std::fs::read_to_string(p.parent().unwrap().join("dev.pid")).ok().and_then(|s| s.trim().parse::<i32>().ok()).is_some_and(|n| n != pid));
        read_pid(&p.parent().unwrap().join("dev.pid"))
    };
    assert!(pid_alive(pid2));
    // Stop keeps its output and leaves nothing running.
    let stopped = dev(c.request(Request::StopDevServer { task: t.id.clone() }).unwrap());
    assert_eq!(stopped.state, DevState::Exited);
    gone("the second server and its sleep to end", &[pid2]);
    let out = screen_text(&mut c, again.terminal.as_ref().unwrap());
    assert!(out.contains("VITE ready"), "{out}");
}

#[test]
fn removing_the_thread_stops_its_dev_server() {
    let p = project("dev-remove");
    let command = fake_server(&p);
    let d = start(&p);
    let mut c = d.client();
    let ws = workspace(&mut c, &p);
    let t = thread(&mut c, &ws);
    rests(&mut c, &t.id);
    c.request(Request::SetDevCommand { workspace: ws.id.clone(), command: Some(command) }).unwrap();
    dev(c.request(Request::StartDevServer { task: t.id.clone(), replace: false }).unwrap());
    let pid = read_pid(&p.parent().unwrap().join("dev.pid"));
    assert_eq!(c.request(Request::RemoveTask { task: t.id.clone() }).unwrap(), Reply::Ok);
    gone("the dev server to end", &[pid]);
}
