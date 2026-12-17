//! Checks after a run (docs/knowledge/checks.md; protocol 45), through the real daemon with the fake CLI as `claude` and real shell
//! commands as the project's checks: off by default with one quiet offer; a check that fails, goes back to the agent and passes; the
//! third failure waiting in Needs you (Try again, Leave it); the time limit; Stop killing the check; no card when nothing ran; what a
//! formatter wrote belonging to the run's end checkpoint.

mod support;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use neko_protocol::checks::{CheckState, ProofState};
use neko_protocol::client::Client;
use neko_protocol::*;
use support::*;

const T: Duration = Duration::from_secs(60);

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git").arg("-C").arg(dir).args(args).env("GIT_TERMINAL_PROMPT", "0").output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

/// A placeholder project: a repository holding `app.txt` and a package.json whose scripts only Neko's detection reads.
fn repo(name: &str) -> PathBuf {
    let r = temp_dir(name).join("acme-api");
    std::fs::create_dir_all(&r).unwrap();
    git(&r, &["init", "-q", "-b", "main"]);
    std::fs::write(r.join("app.txt"), "initial\n").unwrap();
    std::fs::write(r.join("package.json"), r#"{"scripts":{"lint":"eslint .","test":"vitest"}}"#).unwrap();
    git(&r, &["add", "."]);
    git(&r, &["-c", "user.name=Asha", "-c", "user.email=asha@example.com", "-c", "commit.gpgsign=false", "commit", "-q", "-m", "first"]);
    r.canonicalize().unwrap()
}

fn data_of(r: &Path) -> PathBuf {
    r.parent().unwrap().join("data")
}

fn add(c: &mut Client, folder: &Path) -> Workspace {
    match c.request(Request::AddWorkspace { folder: folder.to_string_lossy().into_owned() }).unwrap() {
        Reply::Workspace { workspace, .. } => workspace,
        r => panic!("add: {r:?}"),
    }
}

fn checks_reply(r: Reply) -> neko_protocol::checks::ProjectChecks {
    match r {
        Reply::Checks { checks } => checks,
        r => panic!("checks: {r:?}"),
    }
}

/// Turns the project's checks on with one command of the person's own (the list becomes theirs, and only that command is switched on).
fn own_check(c: &mut Client, ws: &Workspace, command: &str) {
    checks_reply(c.request(Request::SaveCheck { workspace: ws.id.clone(), check: None, name: "test".into(), command: command.into() }).unwrap());
    let list = checks_reply(c.request(Request::GetChecks { workspace: ws.id.clone() }).unwrap());
    for k in list.checks.iter().filter(|k| k.source != neko_protocol::checks::CheckSource::Person) {
        checks_reply(c.request(Request::SetCheckEnabled { workspace: ws.id.clone(), check: k.id.clone(), enabled: false }).unwrap());
    }
    assert!(checks_reply(c.request(Request::SetChecksOn { workspace: ws.id.clone(), on: true }).unwrap()).on);
}

fn create(c: &mut Client, words: &str, ws: &Workspace) -> Task {
    match c.request(Request::CreateTask { crew: None, words: words.into(), workspace: Some(ws.id.clone()), in_folder: false, from_branch: None, choices: Default::default() }).unwrap() {
        Reply::Task { task } => task,
        r => panic!("create: {r:?}"),
    }
}

fn transcript(c: &mut Client, id: &TaskId) -> Transcript {
    match c.request(Request::GetTranscript { task: id.clone() }).unwrap() {
        Reply::Transcript { transcript } => transcript,
        r => panic!("{r:?}"),
    }
}

fn task(c: &mut Client, id: &TaskId) -> Task {
    match c.request(Request::GetTask { task: id.clone() }).unwrap() {
        Reply::Task { task } => task,
        r => panic!("{r:?}"),
    }
}

fn until(what: &str, mut ok: impl FnMut() -> bool) {
    let end = Instant::now() + T;
    while !ok() {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Waits until the thread is in one of `want` and nothing more starts (a follow-up of the checks begins a moment after a run ends).
fn rests(c: &mut Client, id: &TaskId, want: &[TaskStatus]) {
    until(&format!("{id:?} at rest in {want:?}"), || want.contains(&task(c, id).status));
    std::thread::sleep(Duration::from_millis(500));
    until("the thread to settle", || want.contains(&task(c, id).status));
}

fn proofs(t: &Transcript) -> Vec<neko_protocol::checks::Proof> {
    t.parts.iter().filter_map(|p| if let PartBody::Checks { proof } = &p.body { Some(proof.clone()) } else { None }).collect()
}

fn needs(c: &mut Client) -> Vec<NeedsItem> {
    match c.request(Request::ListNeeds).unwrap() {
        Reply::Needs { items } => items,
        r => panic!("{r:?}"),
    }
}

fn until_need(c: &mut Client) -> Vec<NeedsItem> {
    let end = Instant::now() + T;
    loop {
        let items = needs(c);
        if !items.is_empty() {
            return items;
        }
        assert!(Instant::now() < end, "timed out waiting for Inbox");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn pid_alive(pid: i32) -> bool {
    // SAFETY: signal 0 only asks whether the process exists.
    unsafe { libc::kill(pid, 0) == 0 }
}

fn read_pid(file: &Path) -> i32 {
    let mut pid = None;
    until("the check's pid", || {
        pid = std::fs::read_to_string(file).ok().and_then(|s| s.trim().parse::<i32>().ok());
        pid.is_some()
    });
    pid.unwrap()
}

// The check: passes only once the agent wrote "fixed" in app.txt.
const WANTS_FIXED: &str = "echo checking app.txt; cat app.txt; grep -q fixed app.txt";

#[test]
fn checks_are_off_by_default_with_one_quiet_offer() {
    let r = repo("checks-off");
    let d = Daemon::start_in(data_of(&r));
    let mut c = d.client();
    let ws = add(&mut c, &r);
    let list = checks_reply(c.request(Request::GetChecks { workspace: ws.id.clone() }).unwrap());
    assert!(!list.on && !list.offered && !list.custom);
    assert_eq!(list.checks.iter().map(|k| k.command.as_str()).collect::<Vec<_>>(), ["npm run lint", "npm run test"], "read from package.json, never run");
    // A run that changes files: nothing runs, one offer is made.
    let t = create(&mut c, "Change it [fake:checks-break]", &ws);
    rests(&mut c, &t.id, &[TaskStatus::Done]);
    let p = proofs(&transcript(&mut c, &t.id));
    assert_eq!(p.len(), 1, "{p:?}");
    assert_eq!(p[0].state, ProofState::Offer);
    assert!(p[0].results.iter().all(|r| r.state == CheckState::Waiting), "the offer only names them");
    // Once only, for the project.
    let t2 = create(&mut c, "Change it again [fake:checks-break]", &ws);
    rests(&mut c, &t2.id, &[TaskStatus::Done]);
    assert!(proofs(&transcript(&mut c, &t2.id)).is_empty(), "the offer is made once per project");
    let list = checks_reply(c.request(Request::GetChecks { workspace: ws.id.clone() }).unwrap());
    assert!(!list.on && list.offered);
}

#[test]
fn a_failing_check_goes_back_to_the_agent_and_the_second_round_passes() {
    let r = repo("checks-fix");
    let record = r.parent().unwrap().join("record.jsonl");
    let d = Daemon::start_with(data_of(&r), &[("NEKO_FAKE_RECORD", record.to_str().unwrap())]);
    let mut c = d.client();
    let ws = add(&mut c, &r);
    own_check(&mut c, &ws, WANTS_FIXED);
    let t = create(&mut c, "Change it [fake:checks-break]", &ws);
    rests(&mut c, &t.id, &[TaskStatus::Done]);
    let tr = transcript(&mut c, &t.id);
    let p = proofs(&tr);
    assert_eq!(p.len(), 2, "{p:?}");
    assert_eq!((p[0].round, p[0].headline().as_str()), (1, "1 of 1 failed"));
    assert_eq!((p[1].round, p[1].headline().as_str()), (2, "Check passed"));
    assert!(p[0].results[0].output.contains("broken") && p[0].results[0].output.contains("checking app.txt"), "{:?}", p[0].results[0]);
    assert_eq!(p[0].results[0].exit, Some(1));
    assert!(p[1].passed());
    assert_eq!(tr.runs.len(), 2, "the follow-up is a new run in the same thread");
    assert_eq!(task(&mut c, &t.id).status, TaskStatus::Done);
    // The agent was told the command, the exit code and the output, in Neko's words, not as the person's.
    let said = std::fs::read_to_string(&record).unwrap();
    assert!(said.contains("Neko ran this project's checks") && said.contains("exit code 1") && said.contains("grep -q fixed app.txt"), "{said}");
    assert!(!tr.parts.iter().any(|x| matches!(&x.body, PartBody::Person { text } if text.contains("Neko ran this project's checks"))));
    assert_eq!(std::fs::read_to_string(r.join("app.txt")).unwrap(), "initial\n", "the thread works in its own copy");
    assert!(needs(&mut c).is_empty());
}

#[test]
fn the_third_failure_waits_in_needs_you_and_try_again_gives_three_more() {
    let r = repo("checks-three");
    let d = Daemon::start_with(data_of(&r), &[("NEKO_FAKE_CHECKS_NEVER", "1")]);
    let mut c = d.client();
    let ws = add(&mut c, &r);
    own_check(&mut c, &ws, WANTS_FIXED);
    let t = create(&mut c, "Change it [fake:checks-break]", &ws);
    rests(&mut c, &t.id, &[TaskStatus::Failed]);
    let tr = transcript(&mut c, &t.id);
    assert_eq!(proofs(&tr).iter().map(|p| p.round).collect::<Vec<_>>(), [1, 2, 3], "three schedules, then it stops");
    assert_eq!(tr.runs.len(), 3);
    let items = until_need(&mut c);
    let Need::Failure { failure, text, next, .. } = &items[0].need else { panic!("{items:?}") };
    assert_eq!(*failure, FailureKind::ChecksFailing);
    assert_eq!(text, "Checks still failing after 3 tries");
    assert!(next.as_deref().unwrap().contains("Still failing: test") && next.as_deref().unwrap().contains("broken"), "{next:?}");
    // Try again: the agent gets three more tries, counted from one.
    assert!(matches!(c.request(Request::AnswerChecks { task: t.id.clone(), answer: neko_protocol::checks::ChecksAnswer::TryAgain }).unwrap(), Reply::Sent { .. }));
    until("three more schedules", || proofs(&transcript(&mut c, &t.id)).len() >= 6);
    rests(&mut c, &t.id, &[TaskStatus::Failed]);
    assert_eq!(proofs(&transcript(&mut c, &t.id)).iter().map(|p| p.round).collect::<Vec<_>>(), [1, 2, 3, 1, 2, 3]);
    until_need(&mut c);
    // Leave it: the thread goes back to Done and Needs you is empty; nothing more runs.
    assert_eq!(c.request(Request::AnswerChecks { task: t.id.clone(), answer: neko_protocol::checks::ChecksAnswer::Leave }).unwrap(), Reply::Ok);
    assert_eq!(task(&mut c, &t.id).status, TaskStatus::Done);
    until("Inbox to empty", || needs(&mut c).is_empty());
    assert_eq!(transcript(&mut c, &t.id).runs.len(), 6);
    // Answering again is refused: nothing waits.
    assert!(matches!(c.request(Request::AnswerChecks { task: t.id.clone(), answer: neko_protocol::checks::ChecksAnswer::Leave }).unwrap(), Reply::Error { .. }));
}

#[test]
fn a_check_past_its_limit_is_ended_and_says_so() {
    let r = repo("checks-time");
    let pidfile = r.parent().unwrap().join("slow.pid");
    let d = Daemon::start_with(data_of(&r), &[("NEKO_CHECK_TIMEOUT_MS", "700")]);
    let mut c = d.client();
    let ws = add(&mut c, &r);
    own_check(&mut c, &ws, &format!("sleep 60 & echo $! > '{}'; wait", pidfile.display()));
    let t = create(&mut c, "Change it [fake:checks-break]", &ws);
    rests(&mut c, &t.id, &[TaskStatus::Failed]);
    let p = proofs(&transcript(&mut c, &t.id));
    assert_eq!(p[0].results[0].state, CheckState::TimedOut);
    assert_eq!(p[0].headline(), "1 of 1 failed");
    assert!(p[0].results[0].ms >= 700 && p[0].results[0].ms < 20_000, "{}", p[0].results[0].ms);
    let pid = read_pid(&pidfile);
    until("the slow command to be gone", || !pid_alive(pid));
}

#[test]
fn stop_ends_the_check_and_the_agent_hears_nothing() {
    let r = repo("checks-stop");
    let pidfile = r.parent().unwrap().join("stop.pid");
    let d = Daemon::start_in(data_of(&r));
    let mut c = d.client();
    let ws = add(&mut c, &r);
    own_check(&mut c, &ws, &format!("sleep 60 & echo $! > '{}'; wait", pidfile.display()));
    let t = create(&mut c, "Change it [fake:checks-break]", &ws);
    let pid = read_pid(&pidfile);
    assert!(pid_alive(pid));
    until("the card to say it runs", || proofs(&transcript(&mut c, &t.id)).last().is_some_and(|p| p.state == ProofState::Running));
    let running = proofs(&transcript(&mut c, &t.id)).pop().unwrap();
    assert_eq!(running.headline(), "Running checks · test (1 of 1)");
    assert_eq!(c.request(Request::StopTask { task: t.id.clone() }).unwrap(), Reply::Ok);
    rests(&mut c, &t.id, &[TaskStatus::Stopped]);
    until("the check to be gone", || !pid_alive(pid));
    let tr = transcript(&mut c, &t.id);
    let p = proofs(&tr);
    assert_eq!(p.len(), 1, "no follow-up after a stop");
    assert_eq!(p[0].results[0].state, CheckState::Stopped);
    assert_eq!(p[0].headline(), "Checks stopped · 0 of 1 ran");
    assert_eq!(tr.runs.len(), 1);
}

#[test]
fn no_card_when_nothing_changed_or_the_run_did_not_end_well() {
    let r = repo("checks-none");
    let d = Daemon::start_in(data_of(&r));
    let mut c = d.client();
    let ws = add(&mut c, &r);
    own_check(&mut c, &ws, "false");
    // A run that changed nothing is not checked, and does not say it passed.
    let t = create(&mut c, "Just talk [fake:plain]", &ws);
    rests(&mut c, &t.id, &[TaskStatus::Done]);
    assert!(proofs(&transcript(&mut c, &t.id)).is_empty());
    // A run that failed is not checked.
    let t = create(&mut c, "Change it [fake:crash]", &ws);
    rests(&mut c, &t.id, &[TaskStatus::Failed]);
    assert!(proofs(&transcript(&mut c, &t.id)).is_empty());
    // A project whose checks the person switched off: still none.
    checks_reply(c.request(Request::SetChecksOn { workspace: ws.id.clone(), on: false }).unwrap());
    let t = create(&mut c, "Change it [fake:checks-break]", &ws);
    rests(&mut c, &t.id, &[TaskStatus::Done]);
    assert!(proofs(&transcript(&mut c, &t.id)).is_empty());
}

#[test]
fn what_a_formatter_writes_belongs_to_the_runs_end_checkpoint() {
    let r = repo("checks-fmt");
    let d = Daemon::start_in(data_of(&r));
    let mut c = d.client();
    let ws = add(&mut c, &r);
    // The check passes, and writes two files as a formatter would.
    own_check(&mut c, &ws, "echo formatted > fmt-a.txt; echo formatted > fmt-b.txt");
    let t = create(&mut c, "Change it [fake:checks-break]", &ws);
    rests(&mut c, &t.id, &[TaskStatus::Done]);
    let tr = transcript(&mut c, &t.id);
    let p = proofs(&tr);
    assert_eq!(p.len(), 1);
    assert_eq!(p[0].results[0].state, CheckState::Passed);
    assert_eq!(p[0].results[0].changed, 2);
    assert_eq!(p[0].results[0].changed_words().as_deref(), Some("test changed 2 files"));
    // The run's own changes include them: Review shows them, and Undo takes them away with the agent's.
    let run = tr.runs.last().unwrap().clone();
    let Reply::Diff { diff } = c.request(Request::GetDiff { task: t.id.clone(), run: Some(run.id.clone()), source: DiffSource::Run }).unwrap() else { panic!("no diff") };
    let paths: Vec<&str> = diff.files.iter().map(|f| f.path.as_str()).collect();
    assert!(paths.contains(&"fmt-a.txt") && paths.contains(&"fmt-b.txt") && paths.contains(&"app.txt"), "{paths:?}");
    assert_eq!(run.undo.as_ref().and_then(|u| u.changes.as_ref()).map(|c| c.files), Some(3));
    let place = run.workdir.clone();
    assert!(Path::new(&place).join("fmt-a.txt").exists());
    let reply = c.request(Request::UndoRun { task: t.id.clone(), run: run.id.clone(), anyway: false, confirmed: false }).unwrap();
    assert!(!matches!(reply, Reply::Error { .. }), "{reply:?}");
    assert!(!Path::new(&place).join("fmt-a.txt").exists() && !Path::new(&place).join("fmt-b.txt").exists());
}

#[test]
fn the_count_of_three_survives_a_restart() {
    let r = repo("checks-restart");
    let data = data_of(&r);
    let mut d = Daemon::start_with(data.clone(), &[("NEKO_FAKE_CHECKS_NEVER", "1")]);
    let mut c = d.client();
    let ws = add(&mut c, &r);
    // Round 1 fails at once; later rounds hang (the marker file is written by the first).
    own_check(&mut c, &ws, "if [ -f seen ]; then sleep 60; else touch seen; exit 1; fi");
    let t = create(&mut c, "Change it [fake:checks-break]", &ws);
    until("schedule 2's checks to be running", || proofs(&transcript(&mut c, &t.id)).iter().any(|p| p.round == 2 && p.state == ProofState::Running));
    assert_eq!(proofs(&transcript(&mut c, &t.id))[0].round, 1);
    // The daemon dies in the middle of round 2.
    d.keep_dir = true;
    d.signal(libc::SIGKILL);
    let _ = d.child.wait();
    drop(c);
    drop(d);
    let d = Daemon::start_with(data, &[("NEKO_FAKE_CHECKS_NEVER", "1"), ("NEKO_CHECK_TIMEOUT_MS", "700")]);
    let mut c = d.client();
    until("the cut-off thread to be at rest", || task(&mut c, &t.id).status == TaskStatus::Interrupted);
    // The person writes again: this is rounds 2 and 3 of the same chain, not rounds 1 to 3 of a new one.
    assert!(matches!(c.request(Request::FollowUp { task: t.id.clone(), words: "Carry on [fake:checks-break]".into(), answering: None, mode: None }).unwrap(), Reply::Sent { .. }));
    rests(&mut c, &t.id, &[TaskStatus::Failed]);
    let done: Vec<u32> = proofs(&transcript(&mut c, &t.id)).iter().filter(|p| p.state == ProofState::Done).map(|p| p.round).collect();
    assert_eq!(done, [1, 2, 3], "the count went on: {done:?}");
    assert!(matches!(until_need(&mut c)[0].need, Need::Failure { failure: FailureKind::ChecksFailing, .. }));
}

#[test]
fn a_projects_list_is_kept_and_edited() {
    let r = repo("checks-edit");
    let d = Daemon::start_in(data_of(&r));
    let mut c = d.client();
    let ws = add(&mut c, &r);
    let w = ws.id.clone();
    let list = checks_reply(c.request(Request::SetCheckEnabled { workspace: w.clone(), check: "pkg:test".into(), enabled: false }).unwrap());
    assert!(!list.checks[1].enabled && list.checks[0].enabled && !list.custom);
    let list = checks_reply(c.request(Request::SaveCheck { workspace: w.clone(), check: None, name: "fmt".into(), command: "cargo fmt --check".into() }).unwrap());
    assert!(list.custom && list.checks.len() == 3 && list.checks[2].id == "own:1" && !list.checks[1].enabled);
    let list = checks_reply(c.request(Request::SaveCheck { workspace: w.clone(), check: Some("own:1".into()), name: "format".into(), command: "cargo fmt --check -q".into() }).unwrap());
    assert_eq!(list.checks[2].name, "format");
    let list = checks_reply(c.request(Request::RemoveCheck { workspace: w.clone(), check: "pkg:lint".into() }).unwrap());
    assert_eq!(list.checks.len(), 2);
    assert!(matches!(c.request(Request::SaveCheck { workspace: w.clone(), check: None, name: "".into(), command: "x".into() }).unwrap(), Reply::Error { .. }));
    assert!(matches!(c.request(Request::SetChecksTimeout { workspace: w.clone(), secs: 1 }).unwrap(), Reply::Error { .. }));
    assert_eq!(checks_reply(c.request(Request::SetChecksTimeout { workspace: w.clone(), secs: 90 }).unwrap()).timeout_secs, 90);
    let list = checks_reply(c.request(Request::ResetChecks { workspace: w.clone() }).unwrap());
    assert!(!list.custom && list.checks.len() == 2 && list.checks.iter().all(|k| k.enabled));
    assert!(matches!(c.request(Request::GetChecks { workspace: "ws_nope".into() }).unwrap(), Reply::Error { .. }));
}
