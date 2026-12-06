//! Editing a message you sent through the real daemon with the fake CLI (docs/knowledge/composer.md, "Editing a message you sent"): only the
//! person's last message once its run ended; Save undoes that run's files (and is refused in words when Undo cannot) and starts a new run in a
//! fork of the session before it (a fresh session for a thread's first message); the old message and run stay as an earlier version;
//! attachments are kept. Real temporary git repositories; every wait has a deadline.


mod support;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use neko_protocol::client::Client;
use neko_protocol::*;
use serde_json::Value;
use support::*;

const T: Duration = Duration::from_secs(60);

fn watcher(d: &Daemon) -> Client {
    let mut c = d.client();
    assert!(matches!(c.request(Request::Subscribe).unwrap(), Reply::Subscribed { .. }));
    c
}

fn wait_status(c: &mut Client, task: &TaskId, want: &[TaskStatus]) {
    let end = Instant::now() + T;
    loop {
        assert!(Instant::now() < end, "timed out waiting for {task:?} to be {want:?}");
        if let Some(ServerMessage::Event { change: Change::TaskUpdated { task: t }, .. }) = c.next_event(Duration::from_millis(200)).unwrap()
            && &t.id == task
            && want.contains(&t.status)
        {
            return;
        }
        if let Ok(Reply::Task { task: t }) = c.request(Request::GetTask { task: task.clone() })
            && want.contains(&t.status)
        {
            return;
        }
    }
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git").arg("-C").arg(dir).args(args).env("GIT_TERMINAL_PROMPT", "0").env("GIT_OPTIONAL_LOCKS", "0").output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

fn repo(dir: &Path) -> PathBuf {
    let r = dir.join("acme-api");
    std::fs::create_dir_all(&r).unwrap();
    git(&r, &["init", "-q", "-b", "main"]);
    std::fs::write(r.join("README.md"), "# Acme\nA small project.\n").unwrap();
    git(&r, &["add", "."]);
    git(&r, &["-c", "user.name=Asha", "-c", "user.email=asha@example.com", "-c", "commit.gpgsign=false", "commit", "-q", "-m", "first"]);
    r.canonicalize().unwrap()
}

struct Rig {
    d: Daemon,
    record: PathBuf,
    repo: PathBuf,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.repo.parent().unwrap());
    }
}

fn rig(name: &str, extra: &[(&str, &str)]) -> Rig {
    let dir = temp_dir(name).canonicalize().unwrap();
    let record = dir.join("record.jsonl");
    let r = record.to_string_lossy().into_owned();
    let mut env: Vec<(&str, &str)> = vec![("NEKO_FAKE_RECORD", &r)];
    env.extend_from_slice(extra);
    let outside = temp_dir(&format!("{name}-outside")).canonicalize().unwrap();
    let repo = repo(&outside);
    Rig { d: Daemon::start_with(dir, &env), record, repo }
}

impl Rig {
    fn client(&self) -> Client {
        let mut c = watcher(&self.d);
        let s = Settings { runtime: "claude".into(), permission_mode: PermissionMode::Full, own_mcp: false, queue_first: false, ask_first_subagent: false, cattains_by_hand: false, mac_may_sleep: false, resume_after_restart: false, settle_after_done: false };
        assert_eq!(c.request(Request::SetSettings { settings: s.clone() }).unwrap(), Reply::Settings { settings: s });
        c
    }

    /// What the CLI was started with, each start's arguments.
    fn argvs(&self) -> Vec<Vec<String>> {
        std::fs::read_to_string(&self.record).unwrap_or_default().lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).filter_map(|v| v["argv"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect())).collect()
    }

    fn messages(&self) -> Vec<String> {
        std::fs::read_to_string(&self.record)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .filter_map(|v| v["stdin"].as_object().filter(|m| m.get("type").and_then(Value::as_str) == Some("user")).map(|m| m["message"]["content"].as_array().map(|a| a.iter().filter_map(|p| p["text"].as_str()).collect::<String>()).unwrap_or_default()))
            .collect()
    }
}

fn add(c: &mut Client, folder: &Path) -> Workspace {
    match c.request(Request::AddWorkspace { folder: folder.to_string_lossy().into_owned() }).unwrap() {
        Reply::Workspace { workspace, .. } => workspace,
        r => panic!("add: {r:?}"),
    }
}

fn run_task(c: &mut Client, words: &str, w: &Workspace) -> Task {
    let task = match c.request(Request::CreateTask { crew: None, words: words.into(), workspace: Some(w.id.clone()), in_folder: false, from_branch: None, choices: Default::default() }).unwrap() {
        Reply::Task { task } => task,
        r => panic!("create: {r:?}"),
    };
    wait_status(c, &task.id, &[TaskStatus::Done, TaskStatus::Failed]);
    task
}

fn follow_up(c: &mut Client, task: &TaskId, words: &str) {
    let r = c.request(Request::FollowUp { task: task.clone(), words: words.into(), answering: None, mode: None }).unwrap();
    let run = match r {
        Reply::Sent { fate: SendFate::Started { run } } => run,
        r => panic!("follow_up: {r:?}"),
    };
    ended_run(c, task, &run);
}

fn transcript(c: &mut Client, task: &TaskId) -> Transcript {
    match c.request(Request::GetTranscript { task: task.clone() }).unwrap() {
        Reply::Transcript { transcript } => transcript,
        r => panic!("transcript: {r:?}"),
    }
}

fn watch(c: &mut Client, task: &TaskId) {
    assert_eq!(c.request(Request::WatchTask { task: Some(task.clone()) }).unwrap(), Reply::Ok);
}

/// One try, now.
fn edit_now(c: &mut Client, task: &TaskId, run: &RunId, words: &str) -> Reply {
    c.request(Request::EditMessage { task: task.clone(), run: run.clone(), words: words.into(), attachments: Vec::new() }).unwrap()
}

/// The edit, tried again for a few seconds while the thread lets go of the run that just ended (its status says done a moment first).
fn edit_request(c: &mut Client, task: &TaskId, run: &RunId, words: &str) -> Reply {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        let r = edit_now(c, task, run, words);
        if !matches!(r, Reply::Error { code: ErrorCode::Busy, .. }) || Instant::now() > end {
            return r;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Waits for `run` to exist and to have ended (the thread's status says done a moment before it lets go of the run, and before a new run
/// has begun), then for the thread to let go.
fn ended(c: &mut Client, task: &TaskId, run: &RunId) {
    ended_run(c, task, run)
}

fn ended_run(c: &mut Client, task: &TaskId, run: &RunId) {
    let end = Instant::now() + T;
    loop {
        assert!(Instant::now() < end, "timed out waiting for {run:?} to end");
        if transcript(c, task).runs.iter().any(|r| &r.id == run && r.status != RunStatus::Running) {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    std::thread::sleep(Duration::from_millis(400));
}

/// An edit that is saved: the new run, once it has ended.
fn edit_ok(c: &mut Client, task: &TaskId, run: &RunId, words: &str) -> RunId {
    let new = started(&edit_request(c, task, run, words));
    ended(c, task, &new);
    new
}

fn refusal(r: &Reply) -> String {
    match r {
        Reply::Error { code: ErrorCode::Refused, message } => message.clone(),
        r => panic!("expected a refusal, got {r:?}"),
    }
}

fn started(r: &Reply) -> RunId {
    match r {
        Reply::Sent { fate: SendFate::Started { run } } => run.clone(),
        r => panic!("expected a started run, got {r:?}"),
    }
}

/// A thread with two finished runs: the first plain, the second one that edits files in the thread's own worktree.
fn two_runs(r: &Rig, c: &mut Client) -> (Task, Workspace, PathBuf) {
    let w = add(c, &r.repo);
    let task = run_task(c, "Say hello [fake:plain]", &w);
    follow_up(c, &task.id, "Tidy the project [fake:edit]");
    let tree = PathBuf::from(&transcript(c, &task.id).runs[1].workdir);
    (task, w, tree)
}

fn follow_up_started(c: &mut Client, task: &TaskId, words: &str) {
    let r = c.request(Request::FollowUp { task: task.clone(), words: words.into(), answering: None, mode: None }).unwrap();
    assert!(matches!(r, Reply::Sent { .. }), "{r:?}");
    let end = Instant::now() + T;
    while !matches!(c.request(Request::GetTask { task: task.clone() }).unwrap(), Reply::Task { task: t } if t.status == TaskStatus::Working) {
        assert!(Instant::now() < end, "the thread works");
        std::thread::sleep(Duration::from_millis(30));
    }
}

#[test]
fn only_the_last_message_once_its_run_has_ended_can_be_edited() {
    let r = rig("edit-which", &[]);
    let mut c = r.client();
    let (task, _, _) = two_runs(&r, &mut c);
    let t = transcript(&mut c, &task.id);
    let (first, second) = (t.runs[0].id.clone(), t.runs[1].id.clone());
    // The earlier message: refused, and nothing changed.
    let before = (t.parts.len(), t.runs.len());
    assert!(refusal(&edit_request(&mut c, &task.id, &first, "Say goodbye [fake:plain]")).contains("Only your last message can be edited"));
    let after = transcript(&mut c, &task.id);
    assert_eq!((after.parts.len(), after.runs.len()), before, "a refused edit changes nothing");
    // The last one, while its run works: refused (the thread is busy), then allowed once it has ended.
    follow_up_started(&mut c, &task.id, "Wait a bit [fake:work:4]");
    let t = transcript(&mut c, &task.id);
    let third = t.runs[2].id.clone();
    assert!(matches!(edit_now(&mut c, &task.id, &third, "Never mind [fake:plain]"), Reply::Error { code: ErrorCode::Busy, .. }), "its run is working");
    wait_status(&mut c, &task.id, &[TaskStatus::Done, TaskStatus::Failed]);
    let done = edit_ok(&mut c, &task.id, &third, "Never mind [fake:plain]");
    assert_ne!(done, third);
    // A message that is no longer the last (a newer run came) cannot be edited any more, and neither can an older version.
    assert!(refusal(&edit_request(&mut c, &task.id, &second, "x [fake:plain]")).contains("Only your last message"));
    assert!(refusal(&edit_request(&mut c, &task.id, &third, "x [fake:plain]")).contains("Only your last message"), "the replaced version");
}

#[test]
fn saving_puts_the_runs_files_back_to_its_start_and_the_new_run_makes_its_own() {
    let r = rig("edit-files", &[]);
    let mut c = r.client();
    let (task, _, tree) = two_runs(&r, &mut c);
    assert!(tree.join("src/retry/mod.rs").exists() && std::fs::read_to_string(tree.join("README.md")).unwrap().contains("tidy"), "the second run edited files");
    let run = transcript(&mut c, &task.id).runs[1].id.clone();
    // The new message works for a few seconds and changes nothing: while it does, the files are exactly the run's start checkpoint.
    let new = started(&edit_request(&mut c, &task.id, &run, "Just look [fake:work:4]"));
    let end = Instant::now() + T;
    while !transcript(&mut c, &task.id).runs.iter().any(|r| r.id == new) {
        assert!(Instant::now() < end, "the new run began");
        std::thread::sleep(Duration::from_millis(30));
    }
    assert!(!tree.join("src/retry").exists(), "the retry module is gone");
    assert_eq!(std::fs::read_to_string(tree.join("README.md")).unwrap(), "# Acme\nA small project.\n", "the README is as the run found it");
    assert_eq!(git(&tree, &["status", "--porcelain"]), "", "nothing else is left over");
    ended(&mut c, &task.id, &new);
    let t = transcript(&mut c, &task.id);
    assert_eq!(t.runs.len(), 3);
    assert_eq!(t.runs[2].id, new);
    assert!(matches!(t.runs[1].undo.as_ref().map(|u| u.state), Some(UndoState::Dropped | UndoState::Undone | UndoState::Removed)), "{:?}", t.runs[1].undo);
    // An edit that makes files again: the fake's `tools` script edits the README and adds NOTES.md.
    let run = t.runs[2].id.clone();
    edit_ok(&mut c, &task.id, &run, "Tidy it again [fake:tools]");
    assert!(tree.join("NOTES.md").exists() && std::fs::read_to_string(tree.join("README.md")).unwrap().contains("tiny"));
}

#[test]
fn saving_is_refused_in_words_when_the_run_cannot_be_undone_and_changes_nothing() {
    let r = rig("edit-refused", &[]);
    let mut c = r.client();
    let (task, _, tree) = two_runs(&r, &mut c);
    let run = transcript(&mut c, &task.id).runs[1].id.clone();
    let snap = |c: &mut Client| {
        let t = transcript(c, &task.id);
        (t.parts.len(), t.runs.len(), std::fs::read_to_string(tree.join("README.md")).unwrap())
    };
    let before = snap(&mut c);
    // A file changed since the run: Neko does not write over it.
    std::fs::write(tree.join("README.md"), "# Acme\nMy own words.\n").unwrap();
    let again = snap(&mut c);
    let said = refusal(&edit_request(&mut c, &task.id, &run, "Just look [fake:plain]"));
    assert!(said.contains("README.md") && said.contains("not edited"), "{said}");
    assert_eq!(snap(&mut c), again, "nothing was undone or started");
    std::fs::write(tree.join("README.md"), before.2.clone()).unwrap();
    // A commit made after the run: the branch moved, so Undo (and the edit) is refused.
    git(&tree, &["-c", "user.name=Asha", "-c", "user.email=asha@example.com", "-c", "commit.gpgsign=false", "commit", "-q", "--allow-empty", "-m", "later"]);
    let said = refusal(&edit_request(&mut c, &task.id, &run, "Just look [fake:plain]"));
    assert!(said.contains("new commits") && said.contains("not edited"), "{said}");
    assert_eq!(snap(&mut c), before);
    assert!(tree.join("src/retry/mod.rs").exists(), "the run's files are still there");
    assert_eq!(r.argvs().len(), 2, "no run was started");
}

#[test]
fn a_run_that_committed_asks_for_its_own_undo_first() {
    let r = rig("edit-committed", &[]);
    let mut c = r.client();
    let w = add(&mut c, &r.repo);
    let task = run_task(&mut c, "Say hello [fake:plain]", &w);
    follow_up(&mut c, &task.id, "Commit it [fake:commit]");
    let run = transcript(&mut c, &task.id).runs[1].id.clone();
    let said = refusal(&edit_request(&mut c, &task.id, &run, "Just look [fake:plain]"));
    assert!(said.contains("committed") && said.contains("Undo it from its card"), "{said}");
    // After the person's own Undo (which asks first), the edit goes ahead: the files are already as they were.
    assert_eq!(c.request(Request::UndoRun { task: task.id.clone(), run: run.clone(), anyway: false, confirmed: true }).unwrap(), Reply::Ok);
    edit_ok(&mut c, &task.id, &run, "Just look [fake:plain]");
}

#[test]
fn the_new_run_forks_the_session_before_the_edited_run_and_a_first_message_starts_fresh() {
    let r = rig("edit-fork", &[]);
    let mut c = r.client();
    let (task, _, _) = two_runs(&r, &mut c);
    let t = transcript(&mut c, &task.id);
    let (s1, run2) = (t.runs[0].session.clone().expect("the first run's session"), t.runs[1].id.clone());
    edit_ok(&mut c, &task.id, &run2, "Other words [fake:plain]");
    let starts = r.argvs();
    let edited = starts.last().unwrap();
    assert!(edited.windows(2).any(|w| w[0] == "--resume" && w[1] == s1) && edited.iter().any(|a| a == "--fork-session"), "the session before the edited run, forked: {edited:?}");
    // The new run's own session is the fork's, and a follow-up continues it: the replaced run's session is never resumed again.
    let t = transcript(&mut c, &task.id);
    let fork = t.runs[2].session.clone().expect("the fork's session");
    assert!(fork.starts_with("fake-fork-") && fork != s1 && Some(&fork) != t.runs[1].session.as_ref(), "{fork}");
    follow_up(&mut c, &task.id, "And then? [fake:plain]");
    let next = r.argvs().pop().unwrap();
    assert!(next.windows(2).any(|w| w[0] == "--resume" && w[1] == fork) && !next.iter().any(|a| a == "--fork-session"), "a follow-up continues the fork: {next:?}");
    // The thread's first message: nothing before it, so a fresh conversation (no --resume at all).
    let r2 = rig("edit-first", &[]);
    let mut c2 = r2.client();
    let w2 = add(&mut c2, &r2.repo);
    let t2 = run_task(&mut c2, "Say hello [fake:plain]", &w2);
    let run1 = transcript(&mut c2, &t2.id).runs[0].id.clone();
    edit_ok(&mut c2, &t2.id, &run1, "Say it differently [fake:plain]");
    let starts = r2.argvs();
    let fresh = starts.last().unwrap();
    assert!(!fresh.iter().any(|a| a == "--resume" || a == "--fork-session"), "a first message starts a fresh session: {fresh:?}");
    assert_eq!(starts.len(), 2);
}

#[test]
fn the_old_message_and_its_run_stay_as_an_earlier_version_and_the_agent_never_hears_of_the_undo() {
    let r = rig("edit-versions", &[]);
    let mut c = r.client();
    let (task, _, _) = two_runs(&r, &mut c);
    let t = transcript(&mut c, &task.id);
    let (run2, old_words) = (t.runs[1].id.clone(), "Tidy the project [fake:edit]".to_owned());
    let new = edit_ok(&mut c, &task.id, &run2, "Tidy only the README [fake:plain]");
    let t = transcript(&mut c, &task.id);
    // Both messages and both runs are in the transcript, and the link joins them.
    let people: Vec<(&str, Option<&RunId>)> = t.parts.iter().filter_map(|p| if let PartBody::Person { text } = &p.body { Some((text.as_str(), p.run.as_ref())) } else { None }).collect();
    assert!(people.contains(&(old_words.as_str(), Some(&run2))) && people.contains(&("Tidy only the README [fake:plain]", Some(&new))), "{people:?}");
    assert_eq!(neko_protocol::edits::chains(&t.parts), vec![vec![run2.clone(), new.clone()]]);
    assert!(t.runs.iter().any(|x| x.id == run2) && t.runs.iter().any(|x| x.id == new));
    // The agent was not told the person undid anything: it never saw the edited run.
    let said = r.messages();
    assert!(said.last().is_some_and(|m| m.starts_with("Tidy only the README") && !m.contains("the person undid")), "{said:?}");
    // A second edit makes a chain of three, oldest first.
    edit_ok(&mut c, &task.id, &new, "Tidy nothing [fake:plain]");
    let t = transcript(&mut c, &task.id);
    assert_eq!(neko_protocol::edits::chains(&t.parts).first().map(|c| c.len()), Some(3));
    // The earlier version's files cannot be changed from here.
    assert!(matches!(c.request(Request::UndoRun { task: task.id.clone(), run: run2, anyway: false, confirmed: true }).unwrap(), Reply::Error { .. }));
}

#[test]
fn attachments_survive_an_edit_and_new_ones_can_be_added() {
    let r = rig("edit-attach", &[]);
    let mut c = r.client();
    let w = add(&mut c, &r.repo);
    // (A run that changes nothing leaves no folder behind, and takes `.neko/attachments` with it: this one changes a file.)
    let task = run_task(&mut c, "Say hello [fake:tools]", &w);
    let brief = r.d.dir.join("brief.txt");
    std::fs::write(&brief, "The brief\n").unwrap();
    let sent = c.request(Request::FollowUpAttached { task: task.id.clone(), words: "Read the brief [fake:see]".into(), mode: None, attachments: vec![neko_protocol::attach::AttachmentIn { name: "brief.txt".into(), path: Some(brief.to_string_lossy().into_owned()), data: None }] }).unwrap();
    let attached_run = started(&sent);
    ended(&mut c, &task.id, &attached_run);
    let t = transcript(&mut c, &task.id);
    let last = t.parts.iter().rev().find_map(|p| if let PartBody::Person { text } = &p.body { Some(text.clone()) } else { None }).unwrap();
    let (words, attached) = neko_protocol::attach::split(&last);
    assert_eq!(attached.len(), 1, "the message ended with its attachment");
    let run = t.runs[1].id.clone();
    // Edit the words, keep the attachment (its line goes back with the words), add a second one.
    let again = neko_protocol::edits::words_with(&format!("{words} again"), &attached);
    let more = neko_protocol::attach::AttachmentIn { name: "notes.txt".into(), path: None, data: Some(neko_protocol::attach::encode(b"More notes\n")) };
    let reply = c.request(Request::EditMessage { task: task.id.clone(), run, words: again, attachments: vec![more] }).unwrap();
    let edited = started(&reply);
    ended(&mut c, &task.id, &edited);
    let t = transcript(&mut c, &task.id);
    let last = t.parts.iter().rev().find_map(|p| if let PartBody::Person { text } = &p.body { Some(text.clone()) } else { None }).unwrap();
    let (clean, now) = neko_protocol::attach::split(&last);
    assert!(clean.contains("again"), "{clean}");
    assert_eq!(now.len(), 2, "the attachment it had and the new one: {last}");
    assert_eq!(now[0].path, attached[0].path, "the same file");
    assert!(std::path::Path::new(&now[0].path).is_file(), "the first file is kept: {}", now[0].path);
    assert!(std::path::Path::new(&now[1].path).is_file(), "the new file is kept: {}", now[1].path);
    assert!(r.messages().last().is_some_and(|m| m.contains("brief.txt") && m.contains("notes.txt")), "the agent was told both: {:?}", r.messages().last());
}

#[test]
fn nothing_is_edited_that_is_not_there_or_has_no_words() {
    let r = rig("edit-none", &[]);
    let mut c = r.client();
    let w = add(&mut c, &r.repo);
    let task = run_task(&mut c, "Say hello [fake:plain]", &w);
    let run = transcript(&mut c, &task.id).runs[0].id.clone();
    assert!(matches!(edit_request(&mut c, &task.id, &RunId("run_missing".into()), "x"), Reply::Error { code: ErrorCode::NotFound, .. }));
    assert!(matches!(c.request(Request::EditMessage { task: task.id.clone(), run, words: "  ".into(), attachments: Vec::new() }).unwrap(), Reply::Error { code: ErrorCode::InvalidWords, .. }), "empty words");
}

#[test]
fn an_attachment_that_is_no_longer_in_the_folder_is_said_before_anything_is_changed() {
    let r = rig("edit-gone", &[]);
    let mut c = r.client();
    let w = add(&mut c, &r.repo);
    let task = run_task(&mut c, "Say hello [fake:plain]", &w);
    let brief = r.d.dir.join("brief.txt");
    std::fs::write(&brief, "The brief\n").unwrap();
    let sent = c.request(Request::FollowUpAttached { task: task.id.clone(), words: "Read the brief [fake:see]".into(), mode: None, attachments: vec![neko_protocol::attach::AttachmentIn { name: "brief.txt".into(), path: Some(brief.to_string_lossy().into_owned()), data: None }] }).unwrap();
    let run = started(&sent);
    ended(&mut c, &task.id, &run);
    let t = transcript(&mut c, &task.id);
    let last = t.parts.iter().rev().find_map(|p| if let PartBody::Person { text } = &p.body { Some(text.clone()) } else { None }).unwrap();
    let (_, attached) = neko_protocol::attach::split(&last);
    // The run changed nothing, so its folder was tidied away, and the attachment with it.
    if std::path::Path::new(&attached[0].path).is_file() {
        return;
    }
    let before = (t.parts.len(), t.runs.len());
    let said = refusal(&edit_request(&mut c, &task.id, &run, &last));
    assert!(said.contains("brief.txt") && said.contains("no longer in the thread's folder"), "{said}");
    let t = transcript(&mut c, &task.id);
    assert_eq!((t.parts.len(), t.runs.len()), before, "nothing was started");
    // Without it the message can be sent.
    let (words, _) = neko_protocol::attach::split(&last);
    edit_ok(&mut c, &task.id, &run, &words);
}
