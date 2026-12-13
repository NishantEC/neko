//! Abuse (stress, 2026-12-13): the CLI killed mid-stream, the daemon killed mid-run and then Undo and Redo, words sent while a
//! request waits, and the same answer pressed twice. Real daemon, the fake CLI, bounded deadlines; nothing may outlive its test.

mod support;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use neko_protocol::client::Client;
use neko_protocol::*;
use support::*;

const T: Duration = Duration::from_secs(40);

fn until(what: &str, mut ok: impl FnMut() -> bool) {
    let end = Instant::now() + T;
    while !ok() {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(40));
    }
}

fn client(d: &Daemon) -> Client {
    let mut c = d.client();
    assert!(matches!(c.request(Request::Subscribe).unwrap(), Reply::Subscribed { .. }));
    c
}

fn create_in(c: &mut Client, words: &str, workspace: Option<String>) -> Task {
    match c.request(Request::CreateTask { crew: None, words: words.into(), workspace, in_folder: true, from_branch: None, choices: Default::default() }).unwrap() {
        Reply::Task { task } => task,
        r => panic!("create: {r:?}"),
    }
}

fn transcript(c: &mut Client, task: &TaskId) -> Transcript {
    match c.request(Request::GetTranscript { task: task.clone() }).unwrap() {
        Reply::Transcript { transcript } => transcript,
        r => panic!("transcript: {r:?}"),
    }
}

fn task(c: &mut Client, id: &TaskId) -> Task {
    match c.request(Request::GetTask { task: id.clone() }).unwrap() {
        Reply::Task { task } => task,
        r => panic!("task: {r:?}"),
    }
}

/// Every process below `root`, with its command.
fn below(root: u32) -> Vec<(i32, String)> {
    let out = std::process::Command::new("ps").args(["-axo", "pid=,ppid=,comm="]).output().unwrap();
    let rows: Vec<(i32, i32, String)> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| {
            let mut w = l.split_whitespace();
            Some((w.next()?.parse().ok()?, w.next()?.parse().ok()?, w.collect::<Vec<_>>().join(" ")))
        })
        .collect();
    let mut found = Vec::new();
    let mut frontier = vec![root as i32];
    while let Some(p) = frontier.pop() {
        for (pid, ppid, comm) in &rows {
            if *ppid == p && !found.iter().any(|(f, _)| f == pid) {
                found.push((*pid, comm.clone()));
                frontier.push(*pid);
            }
        }
    }
    found
}

fn alive(pid: i32) -> bool {
    // SAFETY: signal 0 only asks whether the process exists.
    unsafe { libc::kill(pid, 0) == 0 }
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git").current_dir(dir).args(args).output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn repo(dir: &Path) -> PathBuf {
    let r = dir.join("acme");
    std::fs::create_dir_all(&r).unwrap();
    git(&r, &["init", "-q", "-b", "main"]);
    git(&r, &["config", "user.email", "asha@example.com"]);
    git(&r, &["config", "user.name", "Asha"]);
    std::fs::write(r.join("README.md"), "A small project.\n").unwrap();
    git(&r, &["add", "-A"]);
    git(&r, &["commit", "-q", "-m", "first"]);
    r
}

/// The CLI is killed while words stream: the run ends Failed with a cause in words (never left Working), nothing it started is left,
/// and a follow-up runs.
#[test]
fn the_cli_killed_mid_stream_fails_the_run_with_words_and_a_follow_up_runs() {
    let d = Daemon::start("abuse-kill-cli");
    let mut c = client(&d);
    let t = create_in(&mut c, "Count slowly [fake:slow]", None);
    until("words streaming", || transcript(&mut c, &t.id).parts.iter().any(|p| matches!(&p.body, PartBody::Agent { text, .. } if text.contains("slow3"))));
    let fakes: Vec<i32> = below(d.child.id()).into_iter().filter(|(_, c)| c.contains("neko-fake-claude")).map(|(p, _)| p).collect();
    assert!(!fakes.is_empty(), "the fake CLI runs under the daemon");
    for p in &fakes {
        // SAFETY: the fake CLI this test's daemon started, by its PID.
        unsafe { libc::kill(*p, libc::SIGKILL) };
    }
    until("the thread to stop working", || {
        let x = task(&mut c, &t.id);
        x.status != TaskStatus::Working && x.thread_status != ThreadStatus::Working
    });
    let tr = transcript(&mut c, &t.id);
    let run = tr.runs.last().unwrap();
    assert!(matches!(run.status, RunStatus::Failed | RunStatus::Interrupted | RunStatus::Stopped), "{:?}", run.status);
    assert!(run.reason.as_deref().is_some_and(|r| !r.trim().is_empty()), "a cause in words: {:?}", run.reason);
    until("nothing left of the killed run", || fakes.iter().all(|p| !alive(*p)) && below(d.child.id()).iter().all(|(_, c)| !c.contains("neko-fake-claude")));
    let Reply::Sent { .. } = c.request(Request::FollowUp { task: t.id.clone(), words: "Again [fake:plain]".into(), answering: None, mode: None }).unwrap() else { panic!("follow-up") };
    until("the follow-up to finish", || transcript(&mut c, &t.id).runs.last().is_some_and(|r| r.status == RunStatus::Done && r.id != run.id));
}

/// The daemon is killed (SIGKILL: no clean stop) while a run that wrote a file works. The next daemon marks the run interrupted, the
/// CLI it started is gone, and Undo takes the file back; Redo puts it back.
#[test]
fn the_daemon_killed_mid_run_then_undo_and_redo_take_back_and_restore_the_runs_file() {
    let dir = temp_dir("abuse-kill-daemon");
    let r = repo(&dir);
    let mut d = Daemon::start_in(dir.clone());
    d.keep_dir = true;
    let mut c = client(&d);
    let Reply::Workspace { workspace, .. } = c.request(Request::AddWorkspace { folder: r.to_string_lossy().into_owned() }).unwrap() else { panic!("add") };
    let t = create_in(&mut c, "Write a note [fake:steps]\nwrite NOTE.md A note from the run.\nstay 120", Some(workspace.id.clone()));
    until("the note to be written", || r.join("NOTE.md").exists() && transcript(&mut c, &t.id).parts.iter().any(|p| matches!(&p.body, PartBody::Agent { text, .. } if text.contains("working on my own part"))));
    let fakes: Vec<i32> = below(d.child.id()).into_iter().filter(|(_, c)| c.contains("neko-fake-claude")).map(|(p, _)| p).collect();
    d.signal(libc::SIGKILL);
    let _ = d.child.wait();
    drop(c);
    drop(d);
    // What a SIGKILLed daemon started is ended by the CLI itself when its input closes.
    until("the killed daemon's CLI to end", || fakes.iter().all(|p| !alive(*p)));
    let mut d = Daemon::start_in(dir.clone());
    d.keep_dir = true;
    let mut c = client(&d);
    until("the run marked interrupted", || transcript(&mut c, &t.id).runs.last().is_some_and(|r| r.status == RunStatus::Interrupted));
    let run = transcript(&mut c, &t.id).runs.last().unwrap().clone();
    assert!(r.join("NOTE.md").exists());
    let undone = c.request(Request::UndoRun { task: t.id.clone(), run: run.id.clone(), anyway: false, confirmed: true }).unwrap();
    assert_eq!(undone, Reply::Ok, "undo");
    until("the note taken back", || !r.join("NOTE.md").exists());
    let redone = c.request(Request::RedoRun { task: t.id.clone(), run: run.id.clone(), anyway: false }).unwrap();
    assert_eq!(redone, Reply::Ok, "redo");
    until("the note back", || std::fs::read_to_string(r.join("NOTE.md")).is_ok_and(|n| n.contains("A note from the run.")));
    d.keep_dir = false;
}

/// Words sent while a request waits for the person: they have a fate at once (steered or queued, never lost), and when the request is
/// answered the run goes on and the words are read.
#[test]
fn words_sent_while_a_request_waits_are_kept_and_read_after_the_answer() {
    let d = Daemon::start("abuse-send-while-asking");
    let mut c = client(&d);
    let Reply::Runtimes { mut settings, .. } = c.request(Request::ListRuntimes).unwrap() else { panic!("runtimes") };
    settings.permission_mode = PermissionMode::Ask;
    assert!(matches!(c.request(Request::SetSettings { settings }).unwrap(), Reply::Settings { .. }));
    let t = create_in(&mut c, "Edit a file [fake:permission]", None);
    let perm = {
        let mut found = None;
        until("the request", || {
            found = transcript(&mut c, &t.id).permissions.into_iter().find(|p| p.state == PermissionState::Pending);
            found.is_some()
        });
        found.unwrap()
    };
    for mode in [None, Some(SendMode::Queue), Some(SendMode::Steer)] {
        let r = c.request(Request::FollowUp { task: t.id.clone(), words: format!("Meanwhile {mode:?} [fake:plain]"), answering: None, mode }).unwrap();
        assert!(matches!(r, Reply::Sent { .. }), "{mode:?}: {r:?}");
    }
    let answered = c.request(Request::AnswerPermission { permission: perm.id.clone(), decision: Decision::AllowOnce, answers: Vec::new(), note: None }).unwrap();
    assert!(!matches!(answered, Reply::Error { .. }), "{answered:?}");
    // The same answer pressed twice: refused or a no-op, never a crash or a second effect.
    let again = c.request(Request::AnswerPermission { permission: perm.id.clone(), decision: Decision::AllowOnce, answers: Vec::new(), note: None }).unwrap();
    assert!(matches!(again, Reply::Ok | Reply::Error { .. }), "{again:?}");
    until("every word read and the thread at rest", || {
        let x = task(&mut c, &t.id);
        let tr = transcript(&mut c, &t.id);
        x.status == TaskStatus::Done && x.thread_status == ThreadStatus::Idle && tr.queued.is_empty()
    });
    let tr = transcript(&mut c, &t.id);
    let said: String = tr.parts.iter().filter_map(|p| if let PartBody::Person { text, .. } = &p.body { Some(text.clone()) } else { None }).collect::<Vec<_>>().join("\n");
    for w in ["Meanwhile None", "Meanwhile Some(Queue)", "Meanwhile Some(Steer)"] {
        assert!(said.contains(w), "{w} was read: {said}");
    }
}

/// A thread in a git project that changes nothing leaves no worktree and no neko/ branch when its run ends, and looking at it (its
/// Overview, its Land row: what the app asks when the run ends) never makes them again. The QA rig's `tidy` found eleven worktrees
/// after ten such threads (stress test, 2026-12-13).
#[test]
fn a_thread_that_changes_nothing_leaves_no_worktree_and_looking_at_it_makes_none() {
    let dir = temp_dir("abuse-tidy");
    let r = repo(&dir);
    let d = Daemon::start_in(dir.clone());
    let mut c = client(&d);
    let Reply::Workspace { workspace, .. } = c.request(Request::AddWorkspace { folder: r.to_string_lossy().into_owned() }).unwrap() else { panic!("add") };
    let Reply::Task { task: t } = c.request(Request::CreateTask { crew: None, words: "Quick look [fake:plain]".into(), workspace: Some(workspace.id.clone()), in_folder: false, from_branch: None, choices: Default::default() }).unwrap() else { panic!("create") };
    until("the run to end", || transcript(&mut c, &t.id).runs.last().is_some_and(|r| r.status == RunStatus::Done) && task(&mut c, &t.id).thread_status == ThreadStatus::Idle);
    let end = Instant::now() + Duration::from_secs(5);
    while git(&r, &["worktree", "list"]).lines().count() > 1 && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(git(&r, &["worktree", "list"]).lines().count(), 1, "{}", git(&r, &["worktree", "list"]));
    assert_eq!(git(&r, &["branch", "--list", "neko/*"]).trim(), "");
    for req in [Request::GetOverview { task: t.id.clone() }, Request::GetLand { task: t.id.clone() }, Request::GetLanded { task: t.id.clone() }] {
        let _ = c.request(req).unwrap();
    }
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(git(&r, &["worktree", "list"]).lines().count(), 1, "looking made a worktree: {}", git(&r, &["worktree", "list"]));
    assert_eq!(git(&r, &["branch", "--list", "neko/*"]).trim(), "", "looking made a branch");
}
