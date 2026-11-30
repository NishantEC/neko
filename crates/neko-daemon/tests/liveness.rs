//! Runs that live (docs/knowledge/run-guard.md), in the real daemon with the fake CLI as `claude`: the wall limit counts working
//! time, not time waiting for the person; a subagent's own lines and a silent shell command are alive, a plain silence is not; Stop
//! is polite first and a stale git lock it leaves goes; the Mac stays awake while a run works; a restart can carry interrupted
//! threads on; a script waits until no run works. Limits are shortened with `NEKO_RUN_LIMIT_MS` and `NEKO_RUN_STALL_MS`, the fake's
//! minutes with `NEKO_FAKE_MINUTE_MS`. Every wait has a deadline.

mod support;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use neko_protocol::client::Client;
use neko_protocol::*;
use support::*;

const T: Duration = Duration::from_secs(40);

fn watcher(d: &Daemon) -> Client {
    let mut c = d.client();
    assert!(matches!(c.request(Request::Subscribe).unwrap(), Reply::Subscribed { .. }));
    c
}

fn create(c: &mut Client, words: &str, workspace: Option<String>) -> Task {
    match c.request(Request::CreateTask { crew: None, words: words.into(), workspace, in_folder: false, from_branch: None, choices: Default::default() }).unwrap() {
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

fn notices(t: &Transcript) -> Vec<String> {
    t.parts.iter().filter_map(|p| if let PartBody::Notice { text, .. } = &p.body { Some(text.clone()) } else { None }).collect()
}

/// Waits until the task's status is one of `want`, reading the store (no event is missed that way).
fn wait_status(c: &mut Client, task: &TaskId, want: &[TaskStatus], limit: Duration) -> Transcript {
    let end = Instant::now() + limit;
    loop {
        let t = transcript(c, task);
        if want.contains(&t.task.status) {
            return t;
        }
        assert!(Instant::now() < end, "timed out waiting for {want:?}; the task is {:?}: {:#?}", t.task.status, notices(&t));
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn until(what: &str, limit: Duration, mut ok: impl FnMut() -> bool) {
    let end = Instant::now() + limit;
    while !ok() {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn set(c: &mut Client, change: impl FnOnce(&mut Settings)) {
    let Reply::Runtimes { mut settings, .. } = c.request(Request::ListRuntimes).unwrap() else { panic!("runtimes") };
    change(&mut settings);
    assert!(matches!(c.request(Request::SetSettings { settings }).unwrap(), Reply::Settings { .. }));
}

#[test]
fn waiting_for_the_person_is_not_work_so_a_long_wait_still_ends_done() {
    let d = Daemon::start_with(temp_dir("live-wait"), &[("NEKO_RUN_LIMIT_MS", "2000"), ("NEKO_RUN_STALL_MS", "1000")]);
    let mut c = watcher(&d);
    let task = create(&mut c, "Run the tests [fake:permission]", None);
    let t = wait_status(&mut c, &task.id, &[TaskStatus::NeedsYou], T);
    let asked = t.permissions.iter().find(|p| p.state == PermissionState::Pending).expect("a request").id.clone();
    // Twice the wall limit, and four times the silence limit, waiting for the person.
    std::thread::sleep(Duration::from_secs(4));
    assert_eq!(transcript(&mut c, &task.id).task.status, TaskStatus::NeedsYou, "the run still waits for the person");
    assert_eq!(c.request(Request::AnswerPermission { permission: asked, decision: Decision::AllowOnce, answers: vec![], note: None }).unwrap(), Reply::Ok);
    let t = wait_status(&mut c, &task.id, &[TaskStatus::Done, TaskStatus::Failed], T);
    assert_eq!(t.task.status, TaskStatus::Done, "{:?}", notices(&t));
    assert_eq!(t.runs[0].status, RunStatus::Done);
}

#[test]
fn a_run_busy_past_the_wall_limit_ends_timed_out() {
    let d = Daemon::start_with(temp_dir("live-wall"), &[("NEKO_RUN_LIMIT_MS", "2000"), ("NEKO_RUN_STALL_MS", "1000")]);
    let mut c = watcher(&d);
    let task = create(&mut c, "Go slowly [fake:slow]", None);
    let t = wait_status(&mut c, &task.id, &[TaskStatus::Failed, TaskStatus::Done], T);
    assert_eq!(t.task.status, TaskStatus::Failed);
    assert!(notices(&t).iter().any(|n| n.contains("worked for 4 hours")), "{:?}", notices(&t));
}

#[test]
fn a_subagents_own_lines_and_a_silent_shell_command_are_alive_and_a_plain_silence_is_not() {
    // A fake minute is half a second: six minutes are three seconds, three times the silence limit.
    let d = Daemon::start_with(temp_dir("live-quiet"), &[("NEKO_RUN_STALL_MS", "1000"), ("NEKO_FAKE_MINUTE_MS", "500")]);
    let mut c = watcher(&d);
    let nested = create(&mut c, "Look through the logs [fake:nested-task-6min]", None);
    let silent = create(&mut c, "Run the long tests [fake:silent-bash]", None);
    let stalled = create(&mut c, "Say nothing [fake:stall]", None);
    for task in [&nested, &silent] {
        let t = wait_status(&mut c, &task.id, &[TaskStatus::Done, TaskStatus::Failed], T);
        assert_eq!(t.task.status, TaskStatus::Done, "{}: {:?}", task.words, notices(&t));
    }
    let t = wait_status(&mut c, &stalled.id, &[TaskStatus::Done, TaskStatus::Failed], T);
    assert_eq!(t.task.status, TaskStatus::Failed);
    assert!(notices(&t).iter().any(|n| n.contains("said nothing for 5 minutes")), "{:?}", notices(&t));
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git").arg("-C").arg(dir).args(args).env("GIT_TERMINAL_PROMPT", "0").output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

fn repo(dir: &Path) -> PathBuf {
    let r = dir.join("acme-api");
    std::fs::create_dir_all(&r).unwrap();
    git(&r, &["init", "-q", "-b", "main"]);
    std::fs::write(r.join("README.md"), "# Acme\n").unwrap();
    git(&r, &["add", "."]);
    git(&r, &["-c", "user.name=Asha", "-c", "user.email=asha@example.com", "-c", "commit.gpgsign=false", "commit", "-q", "-m", "first"]);
    r.canonicalize().unwrap()
}

#[test]
fn stop_ends_a_hung_git_commit_politely_then_by_force_and_its_stale_lock_goes() {
    let d = Daemon::start("live-gitlock");
    let r = repo(&d.dir);
    let mut c = watcher(&d);
    let Reply::Workspace { workspace, .. } = c.request(Request::AddWorkspace { folder: r.to_string_lossy().into_owned() }).unwrap() else { panic!("workspace") };
    let task = create(&mut c, "Save the work [fake:git-stuck]", Some(workspace.id));
    let lock = {
        let mut found = None;
        until("the hung commit to hold the index lock", T, || {
            let t = transcript(&mut c, &task.id);
            found = t.runs.first().map(|run| PathBuf::from(&run.workdir)).and_then(|w| {
                let l = w.join(git(&w, &["rev-parse", "--git-path", "index.lock"]));
                l.exists().then_some(l)
            });
            found.is_some()
        });
        found.unwrap()
    };
    let asked = Instant::now();
    assert_eq!(c.request(Request::StopTask { task: task.id.clone() }).unwrap(), Reply::Ok);
    let t = wait_status(&mut c, &task.id, &[TaskStatus::Stopped], T);
    let took = asked.elapsed();
    // It hears neither the interrupt nor SIGTERM: the interrupt's two seconds, SIGTERM's two, then SIGKILL.
    assert!(took >= Duration::from_millis(3500) && took < Duration::from_secs(10), "Stop escalated in {took:?}");
    assert!(!lock.exists(), "the stale lock went");
    assert!(notices(&t).iter().any(|n| n.contains("removed a stale git lock")), "{:?}", notices(&t));
    // Undo works in the folder again.
    let run = t.runs[0].id.clone();
    assert_eq!(c.request(Request::UndoRun { task: task.id.clone(), run, anyway: false, confirmed: false }).unwrap(), Reply::Ok);
}

#[test]
fn a_lock_a_live_process_holds_is_left_alone() {
    let d = Daemon::start("live-gitlock-held");
    let r = repo(&d.dir);
    let mut c = watcher(&d);
    let Reply::Workspace { workspace, .. } = c.request(Request::AddWorkspace { folder: r.to_string_lossy().into_owned() }).unwrap() else { panic!("workspace") };
    // It changes a file, so its worktree stays when the run ends (an empty one is tidied away, lock and all), then works on.
    let task = create(&mut c, "Take notes [fake:mcp] write NOTES.md kept ; stay 30", Some(workspace.id));
    let mut workdir = None;
    until("the run's edit", T, || {
        let t = transcript(&mut c, &task.id);
        workdir = t.runs.first().map(|r| PathBuf::from(&r.workdir)).filter(|_| t.parts.iter().any(|p| matches!(&p.body, PartBody::Tool { name, .. } if name == "Write")));
        workdir.is_some()
    });
    let w = workdir.unwrap();
    let lock = w.join(git(&w, &["rev-parse", "--git-path", "index.lock"]));
    // Someone else's git, outside the run, holds the lock open while the run is stopped.
    let held = std::fs::OpenOptions::new().write(true).create_new(true).open(&lock).unwrap();
    assert_eq!(c.request(Request::StopTask { task: task.id.clone() }).unwrap(), Reply::Ok);
    let t = wait_status(&mut c, &task.id, &[TaskStatus::Stopped], T);
    assert!(lock.exists(), "a lock a live process holds is not Neko's to remove");
    assert!(!notices(&t).iter().any(|n| n.contains("stale git lock")));
    drop(held);
    let _ = std::fs::remove_file(&lock);
}

/// Whether `pmset -g assertions` lists the daemon's assertion that keeps the Mac awake.
fn awake_held(pid: u32) -> bool {
    let out = Command::new("/usr/bin/pmset").args(["-g", "assertions"]).output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    text.lines().any(|l| l.contains(&format!("pid {pid}(")) && l.contains("PreventUserIdleSystemSleep") && l.contains("Neko is working"))
}

#[test]
fn the_mac_stays_awake_while_a_run_works_and_not_after_or_when_it_may_sleep() {
    let d = Daemon::start("live-awake");
    let pid = d.child.id();
    let mut c = watcher(&d);
    assert!(!awake_held(pid), "nothing works yet");
    let task = create(&mut c, "Go slowly [fake:slow]", None);
    until("the assertion while the run works", Duration::from_secs(10), || awake_held(pid));
    assert_eq!(c.request(Request::StopTask { task: task.id.clone() }).unwrap(), Reply::Ok);
    wait_status(&mut c, &task.id, &[TaskStatus::Stopped], T);
    let ended = Instant::now();
    until("the assertion to go after the run ended", Duration::from_secs(5), || !awake_held(pid));
    assert!(ended.elapsed() < Duration::from_secs(5));
    // Turned off while a run works: gone at once.
    let task = create(&mut c, "Go slowly [fake:slow]", None);
    until("the assertion again", Duration::from_secs(10), || awake_held(pid));
    let off = Instant::now();
    set(&mut c, |s| s.mac_may_sleep = true);
    until("the assertion to go when the Mac may sleep", Duration::from_secs(2), || !awake_held(pid));
    assert!(off.elapsed() < Duration::from_secs(2));
    assert_eq!(c.request(Request::StopTask { task: task.id.clone() }).unwrap(), Reply::Ok);
    wait_status(&mut c, &task.id, &[TaskStatus::Stopped], T);
}

/// The record lines the fake wrote (`NEKO_FAKE_RECORD`).
fn record(path: &Path) -> Vec<serde_json::Value> {
    std::fs::read_to_string(path).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
}

fn user_texts(rec: &[serde_json::Value]) -> Vec<String> {
    rec.iter()
        .filter(|v| v["stdin"]["type"] == "user")
        .map(|v| v["stdin"]["message"]["content"].as_array().map(|a| a.iter().filter_map(|p| p["text"].as_str()).collect::<String>()).unwrap_or_default())
        .collect()
}

/// A daemon on `dir` that records what reached the fake, the record's path.
fn recorded(dir: &Path) -> (Daemon, PathBuf) {
    let rec = dir.with_extension("record.jsonl");
    let d = Daemon::start_with(dir.to_path_buf(), &[("NEKO_FAKE_RECORD", rec.to_str().unwrap())]);
    (d, rec)
}

#[test]
fn with_the_setting_on_a_restart_continues_an_interrupted_thread_in_its_own_conversation() {
    let dir = temp_dir("live-resume");
    let (mut d, rec) = recorded(&dir);
    d.keep_dir = true;
    let mut c = watcher(&d);
    set(&mut c, |s| s.resume_after_restart = true);
    let task = create(&mut c, "Keep going [fake:slow]", None);
    until("the run's conversation", T, || transcript(&mut c, &task.id).runs.first().is_some_and(|r| r.session.is_some()));
    let session = transcript(&mut c, &task.id).runs[0].session.clone().unwrap();
    // Killed: the next daemon finds the run cut off.
    d.signal(libc::SIGKILL);
    let _ = d.child.wait();
    drop(c);
    drop(d);
    let (mut d, _) = recorded(&dir);
    d.keep_dir = true;
    let mut c = watcher(&d);
    let t = wait_status(&mut c, &task.id, &[TaskStatus::Done, TaskStatus::Failed], T);
    assert_eq!(t.runs.len(), 2, "a new run: {:?}", t.runs);
    assert_eq!(t.runs[0].status, RunStatus::Interrupted);
    assert_eq!(t.runs[1].session.as_deref(), Some(session.as_str()), "it resumed the same conversation");
    assert_eq!(user_texts(&record(&rec)).last().map(String::as_str), Some("Neko restarted; continue."), "its first message");
    assert!(record(&rec).iter().any(|v| v["argv"].as_array().is_some_and(|a| a.windows(2).any(|w| w[0] == "--resume" && w[1] == session.as_str()))));
    // A clean stop too (an install): the next daemon continues what it interrupted.
    let again = create(&mut c, "Keep going [fake:slow]", None);
    until("the second run's conversation", T, || transcript(&mut c, &again.id).runs.first().is_some_and(|r| r.session.is_some()));
    drop(c);
    assert!(d.stop().success());
    drop(d);
    let (d, _) = recorded(&dir);
    let mut c = watcher(&d);
    let t = wait_status(&mut c, &again.id, &[TaskStatus::Done, TaskStatus::Failed], T);
    assert_eq!(t.runs.len(), 2, "{:?}", t.runs);
    assert_eq!(t.runs[1].session, t.runs[0].session);
    let _ = std::fs::remove_file(&rec);
}

#[test]
fn with_the_setting_off_a_restart_leaves_an_interrupted_thread_for_the_person() {
    let dir = temp_dir("live-no-resume");
    let mut d = Daemon::start_in(dir.clone());
    d.keep_dir = true;
    let mut c = watcher(&d);
    let task = create(&mut c, "Keep going [fake:slow]", None);
    until("the run's conversation", T, || transcript(&mut c, &task.id).runs.first().is_some_and(|r| r.session.is_some()));
    d.signal(libc::SIGKILL);
    let _ = d.child.wait();
    drop(c);
    drop(d);
    let d = Daemon::start_in(dir);
    let mut c = watcher(&d);
    std::thread::sleep(Duration::from_secs(2));
    let t = transcript(&mut c, &task.id);
    assert_eq!(t.task.status, TaskStatus::Interrupted);
    assert_eq!(t.runs.len(), 1, "no run started by itself");
}

#[test]
fn the_restart_scripts_wait_while_a_run_works_unless_told_now() {
    let d = Daemon::start("live-wait-idle");
    let mut c = watcher(&d);
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/wait-idle.sh");
    // Nothing works: it goes at once.
    let out = Command::new("/bin/bash").arg(&script).arg(&d.dir).output().unwrap();
    assert!(out.status.success());
    let task = create(&mut c, "Go slowly [fake:slow]", None);
    until("the daemon to say a run works", T, || std::fs::read_to_string(d.dir.join("runs-active")).is_ok_and(|n| n.trim() == "1"));
    let out_file = d.dir.join("wait-idle.out");
    let mut waiting = Command::new("/bin/bash").arg(&script).arg(&d.dir).stdout(std::fs::File::create(&out_file).unwrap()).spawn().unwrap();
    std::thread::sleep(Duration::from_millis(1500));
    assert!(waiting.try_wait().unwrap().is_none(), "it waits while the run works");
    assert!(std::fs::read_to_string(&out_file).unwrap().contains("1 run active; waiting"));
    // `--now` does not wait.
    let now = Command::new("/bin/bash").arg(&script).arg(&d.dir).arg("--now").output().unwrap();
    assert!(now.status.success());
    assert_eq!(c.request(Request::StopTask { task: task.id.clone() }).unwrap(), Reply::Ok);
    let end = Instant::now() + Duration::from_secs(15);
    let status = loop {
        if let Some(s) = waiting.try_wait().unwrap() {
            break s;
        }
        if Instant::now() > end {
            let _ = waiting.kill();
            panic!("it did not end once no run worked");
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    assert!(status.success());
}
