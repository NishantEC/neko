//! Side questions and forks through the real daemon with the fake CLI (docs/knowledge/side-and-fork.md): a question asked in a fork of the
//! thread's session (`--resume ID --fork-session`, read-only, never in the thread), and a new thread forked from a finished run (its own
//! copy of the files from that run's end checkpoint, its conversation forked or started from a summary, links both ways). Real temporary
//! git repositories; every wait has a deadline.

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
        let s = Settings { runtime: "claude".into(), permission_mode: PermissionMode::Full, own_mcp: false, queue_first: false, ask_first_subagent: false, mac_may_sleep: false, resume_after_restart: false, settle_after_done: false };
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
    assert!(matches!(r, Reply::Sent { .. }), "follow_up: {r:?}");
    // Its run starts and ends.
    std::thread::sleep(Duration::from_millis(150));
    wait_status(c, task, &[TaskStatus::Done, TaskStatus::Failed]);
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

/// The side question's answer when it ends: its text, state and note.
fn side_answer(c: &mut Client, side: &str) -> (String, SideState, Option<String>) {
    let end = Instant::now() + T;
    loop {
        assert!(Instant::now() < end, "timed out waiting for the side answer");
        if let Some(ServerMessage::Event { change: Change::SideAnswer { side: s, text, state, note, .. }, .. }) = c.next_event(Duration::from_millis(200)).unwrap()
            && s == side
            && state != SideState::Working
        {
            return (text, state, note);
        }
    }
}

fn ask(c: &mut Client, task: &TaskId, side: &str, question: &str) -> Reply {
    c.request(Request::AskSide { task: task.clone(), side: side.into(), question: question.into() }).unwrap()
}

fn refusal(r: &Reply) -> String {
    match r {
        Reply::Error { code: ErrorCode::Refused, message } => message.clone(),
        r => panic!("expected a refusal, got {r:?}"),
    }
}

fn snapshot(c: &mut Client, task: &TaskId) -> (usize, Vec<Option<String>>, usize) {
    let t = transcript(c, task);
    (t.parts.len(), t.runs.iter().map(|r| r.session.clone()).collect(), t.runs.len())
}

#[test]
fn a_side_question_is_answered_in_a_fork_and_never_enters_the_thread() {
    let r = rig("side-basic", &[]);
    let mut c = r.client();
    let w = add(&mut c, &r.repo);
    let task = run_task(&mut c, "Tidy the project [fake:tools]", &w);
    let before = snapshot(&mut c, &task.id);
    let session = transcript(&mut c, &task.id).runs[0].session.clone().expect("the run has a session");
    let task_before = match c.request(Request::GetTask { task: task.id.clone() }).unwrap() {
        Reply::Task { task } => task,
        r => panic!("{r:?}"),
    };
    watch(&mut c, &task.id);
    assert_eq!(ask(&mut c, &task.id, "s1", "Which file did you change?"), Reply::Ok);
    let (text, state, note) = side_answer(&mut c, "s1");
    assert_eq!((state, note), (SideState::Done, None));
    // It ran in a fork of the thread's conversation: the fake says it remembers the session and is a fork.
    assert!(text.contains(&format!("I remember our conversation {session}, as a fork")) && text.contains("Which file did you change?"), "{text}");
    let starts = r.argvs();
    let side = starts.last().unwrap();
    let pair = |k: &str, v: &str| side.windows(2).any(|w| w[0] == k && w[1] == v);
    assert!(pair("--resume", &session) && side.iter().any(|a| a == "--fork-session"), "{side:?}");
    // Read-only, three ways: plan mode, no edit tool or shell, no MCP server at all.
    assert!(pair("--permission-mode", "plan"), "{side:?}");
    let blocked = side.windows(2).find(|w| w[0] == "--disallowedTools").map(|w| w[1].clone()).unwrap_or_default();
    for t in ["Edit", "Write", "MultiEdit", "NotebookEdit", "Bash"] {
        assert!(blocked.split(',').any(|b| b == t), "{t} is blocked: {blocked}");
    }
    assert!(!side.iter().any(|a| a == "--mcp-config") && side.iter().any(|a| a == "--strict-mcp-config"), "no tools beyond the CLI's own: {side:?}");
    // The thread has not moved: no new part, run, session or status; it was asked nothing.
    assert_eq!(snapshot(&mut c, &task.id), before);
    let after = match c.request(Request::GetTask { task: task.id.clone() }).unwrap() {
        Reply::Task { task } => task,
        r => panic!("{r:?}"),
    };
    assert_eq!((after.status, after.latest_line, after.activity_ms), (task_before.status, task_before.latest_line, task_before.activity_ms));
    assert!(!r.messages().iter().skip(1).any(|m| m.contains("Which file")) || r.messages().iter().filter(|m| m.contains("Which file")).count() == 1, "asked once, in the fork");
    // The question was put to the fork alone: the thread's own session has had one message.
    assert_eq!(r.argvs().len(), 2, "the thread's run and the side question");
}

#[test]
fn a_side_question_that_tries_to_edit_changes_nothing() {
    let r = rig("side-readonly", &[]);
    let mut c = r.client();
    let w = add(&mut c, &r.repo);
    let task = run_task(&mut c, "Tidy the project [fake:tools]", &w);
    let tree = PathBuf::from(&transcript(&mut c, &task.id).runs[0].workdir);
    let readme = std::fs::read(tree.join("README.md")).unwrap();
    std::fs::write(tree.join("NOTES.md"), "mine\n").unwrap();
    watch(&mut c, &task.id);
    // The fake's `tools` script edits README.md and writes NOTES.md once its edit is allowed: the side run's edit is told no.
    assert_eq!(ask(&mut c, &task.id, "s1", "Fix the README [fake:tools]"), Reply::Ok);
    let (_, state, _) = side_answer(&mut c, "s1");
    assert_eq!(state, SideState::Done);
    assert_eq!(std::fs::read(tree.join("README.md")).unwrap(), readme, "the README is as it was");
    assert_eq!(std::fs::read_to_string(tree.join("NOTES.md")).unwrap(), "mine\n", "no file was written");
}

#[test]
fn a_side_question_runs_beside_the_threads_own_run_and_counts_as_a_run() {
    // One agent at a time: the side question is refused while the thread works (it counts), and heat counts too.
    let r = rig("side-count", &[("NEKO_MAX_RUNS", "1")]);
    let mut c = r.client();
    let w = add(&mut c, &r.repo);
    let task = run_task(&mut c, "Say hello", &w);
    follow_up(&mut c, &task.id, "Go on [fake:work:3]");
    assert_eq!(c.request(Request::FollowUp { task: task.id.clone(), words: "More [fake:work:5]".into(), answering: None, mode: None }).map(|r| matches!(r, Reply::Sent { .. })).unwrap_or(false), true);
    let end = Instant::now() + T;
    while !matches!(c.request(Request::GetTask { task: task.id.clone() }).unwrap(), Reply::Task { task: t } if t.status == TaskStatus::Working) {
        assert!(Instant::now() < end, "the thread works");
        std::thread::sleep(Duration::from_millis(30));
    }
    assert!(refusal(&ask(&mut c, &task.id, "s1", "How is it going?")).contains("as many agents"), "counted as a run");
    wait_status(&mut c, &task.id, &[TaskStatus::Done]);

    // With room for two it runs beside the thread's own run, which holds the folder for writing.
    let r2 = rig("side-beside", &[("NEKO_MAX_RUNS", "4")]);
    let mut c2 = r2.client();
    let w2 = add(&mut c2, &r2.repo);
    let t2 = run_task(&mut c2, "Say hello", &w2);
    watch(&mut c2, &t2.id);
    assert!(matches!(c2.request(Request::FollowUp { task: t2.id.clone(), words: "Work [fake:work:6]".into(), answering: None, mode: None }).unwrap(), Reply::Sent { .. }));
    let end = Instant::now() + T;
    while !matches!(c2.request(Request::GetTask { task: t2.id.clone() }).unwrap(), Reply::Task { task: t } if t.status == TaskStatus::Working) {
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(30));
    }
    assert_eq!(ask(&mut c2, &t2.id, "s2", "Quick one"), Reply::Ok);
    let (text, state, _) = side_answer(&mut c2, "s2");
    assert_eq!(state, SideState::Done, "{text}");
    let working = matches!(c2.request(Request::GetTask { task: t2.id.clone() }).unwrap(), Reply::Task { task: t } if t.status == TaskStatus::Working);
    assert!(working, "the thread's run was still going when the answer came");
}

#[test]
fn heat_and_a_thread_with_no_conversation_refuse_a_side_question() {
    let hot = rig("side-hot", &[("NEKO_HEAT", "wait")]);
    let mut c = hot.client();
    let w = add(&mut c, &hot.repo);
    let task = run_task(&mut c, "Say hello", &w);
    assert!(refusal(&ask(&mut c, &task.id, "s1", "Quick one")).contains("too warm"));
    // A thread no agent has worked on has no conversation to fork.
    let r = rig("side-none", &[]);
    let mut c = r.client();
    let w = add(&mut c, &r.repo);
    let slow = match c.request(Request::CreateTask { crew: None, words: "Wait [fake:stall]".into(), workspace: Some(w.id.clone()), in_folder: false, from_branch: None, choices: Default::default() }).unwrap() {
        Reply::Task { task } => task,
        r => panic!("{r:?}"),
    };
    // (the stalled run said nothing, so there is no session yet)
    let said = refusal(&ask(&mut c, &slow.id, "s1", "Quick one"));
    assert!(said.contains("no conversation"), "{said}");
    assert_eq!(c.request(Request::StopTask { task: slow.id.clone() }).map(|_| ()).is_ok(), true);
}

#[test]
fn closing_a_side_question_stops_it_and_it_says_nothing_after() {
    let r = rig("side-close", &[]);
    let mut c = r.client();
    let w = add(&mut c, &r.repo);
    let task = run_task(&mut c, "Say hello", &w);
    watch(&mut c, &task.id);
    assert_eq!(ask(&mut c, &task.id, "s1", "Slow one [fake:long:30]"), Reply::Ok);
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(c.request(Request::CloseSide { task: task.id.clone(), side: "s1".into() }).unwrap(), Reply::Ok);
    // Nothing runs after it: a new side question is accepted at once under a limit of one. (The CLI hears the interrupt at once; its
    // stop is polite for 2 s at most, so an answer that was coming would be here well inside three.)
    let end = Instant::now() + Duration::from_secs(3);
    let mut finals = 0;
    while Instant::now() < end {
        if let Some(ServerMessage::Event { change: Change::SideAnswer { state, .. }, .. }) = c.next_event(Duration::from_millis(200)).unwrap()
            && state != SideState::Working
        {
            finals += 1;
        }
    }
    assert_eq!(finals, 0, "a closed question says no more");
}

#[test]
fn fork_the_whole_conversation_with_its_own_copy_from_the_runs_end_checkpoint() {
    let r = rig("fork-full", &[]);
    let mut c = r.client();
    let w = add(&mut c, &r.repo);
    let source = run_task(&mut c, "Tidy the project [fake:tools]", &w);
    let t = transcript(&mut c, &source.id);
    let (run1, session) = (t.runs[0].clone(), t.runs[0].session.clone().unwrap());
    let tree = PathBuf::from(&run1.workdir);
    // The thread goes on: a second run, and a file only it has.
    std::fs::write(tree.join("LATER.md"), "later\n").unwrap();
    follow_up(&mut c, &source.id, "Now something else");
    let runs = transcript(&mut c, &source.id).runs;
    assert_eq!(runs.len(), 2);
    let source_before = snapshot(&mut c, &source.id);

    // Fork from the first run.
    let forked = match c.request(Request::ForkThread { task: source.id.clone(), run: Some(run1.id.clone()), summary: false }).unwrap() {
        Reply::Task { task } => task,
        r => panic!("fork: {r:?}"),
    };
    assert_eq!(forked.workspace, source.workspace);
    assert_ne!(forked.id, source.id);
    // Its files are those of the first run's end, in a copy of its own: the README the run changed, NOTES.md, and not LATER.md.
    let place = match c.request(Request::GetOverview { task: forked.id.clone() }).unwrap() {
        Reply::Overview { overview } => overview,
        r => panic!("overview: {r:?}"),
    };
    let copy = PathBuf::from(place.folder.expect("its own folder"));
    assert_ne!(copy, tree, "a copy of its own");
    assert!(std::fs::read_to_string(copy.join("README.md")).unwrap().contains("A tiny project."), "the README as run 1 left it");
    assert!(copy.join("NOTES.md").exists() && !copy.join("LATER.md").exists(), "the files of that run's end, not of the thread now");
    assert!(tree.join("LATER.md").exists(), "the source is as it was");
    assert_eq!(git(&copy, &["status", "--porcelain"]), "");
    // The links, both ways.
    let ft = transcript(&mut c, &forked.id);
    let from = ft.parts.iter().find_map(|p| if let PartBody::Forked { into: false, thread, run, note, summary, .. } = &p.body { Some((thread.clone(), run.clone(), note.clone(), *summary)) } else { None }).expect("Forked from");
    assert_eq!((from.0, from.1, from.3), (source.id.clone(), Some(run1.id.clone()), false));
    assert!(from.2.is_some(), "a fork from an earlier run says it carries the whole conversation");
    let st = transcript(&mut c, &source.id);
    assert!(st.parts.iter().any(|p| matches!(&p.body, PartBody::Forked { into: true, thread, .. } if *thread == forked.id)), "Forked into");
    assert_eq!(st.runs.len(), source_before.2, "the source has no new run");

    // Nothing ran for the fork yet. Its first message forks the conversation of the run it was made from.
    assert_eq!(r.argvs().len(), 2, "no run for the fork until the person writes");
    follow_up(&mut c, &forked.id, "Carry on here");
    let argv = r.argvs().pop().unwrap();
    assert!(argv.windows(2).any(|w| w[0] == "--resume" && w[1] == session) && argv.iter().any(|a| a == "--fork-session"), "{argv:?}");
    let fruns = transcript(&mut c, &forked.id).runs;
    let fsession = fruns[0].session.clone().unwrap();
    assert!(fsession.starts_with("fake-fork-") && fsession != session, "a new session of its own: {fsession}");
    let words = r.messages().pop().unwrap();
    assert!(words.contains("<neko-fork-note>") && words.ends_with("Carry on here"), "the agent is told it is an earlier point: {words}");
    // The source's own conversation is untouched by the fork's run.
    let spoken = |t: &Transcript| t.parts.iter().filter(|p| !matches!(p.body, PartBody::Forked { .. })).count();
    let now = transcript(&mut c, &source.id);
    assert_eq!((spoken(&now), now.runs.len()), (spoken(&st), 2), "the fork spoke nowhere in the source");
    // And a second message in the fork resumes the fork's session, not the source's, and forks nothing again.
    let n = r.argvs().len();
    follow_up(&mut c, &forked.id, "And again");
    let end = Instant::now() + T;
    while r.argvs().len() == n {
        assert!(Instant::now() < end, "the second run started");
        std::thread::sleep(Duration::from_millis(50));
    }
    let argv = r.argvs().pop().unwrap();
    assert!(argv.windows(2).any(|w| w[0] == "--resume" && w[1] == fsession) && !argv.iter().any(|a| a == "--fork-session"), "{argv:?}");
}

#[test]
fn a_fork_from_the_newest_run_is_exact_and_says_no_note() {
    let r = rig("fork-exact", &[]);
    let mut c = r.client();
    let w = add(&mut c, &r.repo);
    let source = run_task(&mut c, "Tidy the project [fake:tools]", &w);
    let forked = match c.request(Request::ForkThread { task: source.id.clone(), run: None, summary: false }).unwrap() {
        Reply::Task { task } => task,
        r => panic!("fork: {r:?}"),
    };
    let ft = transcript(&mut c, &forked.id);
    assert!(ft.parts.iter().any(|p| matches!(&p.body, PartBody::Forked { into: false, note: None, .. })), "{:?}", ft.parts);
    follow_up(&mut c, &forked.id, "Carry on");
    assert_eq!(r.messages().pop().unwrap(), "Carry on", "nothing is put before the words");
}

#[test]
fn fork_with_a_summary_starts_a_fresh_session_from_a_summary_written_with_no_model() {
    let r = rig("fork-summary", &[]);
    let mut c = r.client();
    let w = add(&mut c, &r.repo);
    let source = run_task(&mut c, "Tidy the project [fake:tools]", &w);
    let forked = match c.request(Request::ForkThread { task: source.id.clone(), run: None, summary: true }).unwrap() {
        Reply::Task { task } => task,
        r => panic!("fork: {r:?}"),
    };
    let ft = transcript(&mut c, &forked.id);
    assert!(ft.parts.iter().any(|p| matches!(&p.body, PartBody::Forked { into: false, summary: true, .. })));
    let place = match c.request(Request::GetOverview { task: forked.id.clone() }).unwrap() {
        Reply::Overview { overview } => overview,
        r => panic!("{r:?}"),
    };
    assert!(std::fs::read_to_string(Path::new(&place.folder.unwrap()).join("README.md")).unwrap().contains("tiny"), "the files are the source's at that run's end");
    follow_up(&mut c, &forked.id, "Carry on");
    let argv = r.argvs().pop().unwrap();
    assert!(!argv.iter().any(|a| a == "--resume" || a == "--fork-session"), "a fresh conversation: {argv:?}");
    let first = r.messages().pop().unwrap();
    assert!(first.starts_with("<neko-fork-summary>") && first.contains(&source.title) && first.contains("Tidy the project") && first.contains("README.md") && first.contains("NOTES.md") && first.ends_with("Carry on"), "{first}");
    assert!(first.contains("I read the README, changed one word"), "the last answer is in it: {first}");
}

#[test]
fn what_cannot_be_forked_is_refused_in_words() {
    let r = rig("fork-refused", &[]);
    let mut c = r.client();
    let w = add(&mut c, &r.repo);
    // No finished run yet.
    let fresh = match c.request(Request::CreateTask { crew: None, words: "Wait [fake:stall]".into(), workspace: Some(w.id.clone()), in_folder: false, from_branch: None, choices: Default::default() }).unwrap() {
        Reply::Task { task } => task,
        r => panic!("{r:?}"),
    };
    assert!(refusal(&c.request(Request::ForkThread { task: fresh.id.clone(), run: None, summary: false }).unwrap()).contains("no finished run"));
    c.request(Request::StopTask { task: fresh.id.clone() }).unwrap();
    // A thread in the person's own folder (no worktree of its own) has no checkpoint to copy from.
    let plain = match c.request(Request::CreateTask { crew: None, words: "Say hello".into(), workspace: Some(w.id.clone()), in_folder: true, from_branch: None, choices: Default::default() }).unwrap() {
        Reply::Task { task } => task,
        r => panic!("{r:?}"),
    };
    wait_status(&mut c, &plain.id, &[TaskStatus::Done]);
    assert!(refusal(&c.request(Request::ForkThread { task: plain.id.clone(), run: None, summary: false }).unwrap()).contains("git project"));
    // General has no folder at all.
    let general = match c.request(Request::CreateTask { crew: None, words: "Say hello".into(), workspace: None, in_folder: false, from_branch: None, choices: Default::default() }).unwrap() {
        Reply::Task { task } => task,
        r => panic!("{r:?}"),
    };
    wait_status(&mut c, &general.id, &[TaskStatus::Done]);
    let said = refusal(&c.request(Request::ForkThread { task: general.id.clone(), run: None, summary: false }).unwrap());
    assert!(said.contains("git project") || said.contains("project folder"), "{said}");
    // Nothing was left behind by the refusals.
    let n = match c.request(Request::ListTasks).unwrap() {
        Reply::Tasks { tasks } => tasks.len(),
        r => panic!("{r:?}"),
    };
    assert_eq!(n, 3);
}

#[test]
fn a_kitten_cannot_be_forked_or_asked() {
    let r = rig("fork-kitten", &[]);
    let mut c = r.client();
    let w = add(&mut c, &r.repo);
    let thread = run_task(&mut c, "Split this up [fake:delegate]\nmcp neko start_subagent {\"title\":\"A\",\"prompt\":\"look [fake:plain]\"}", &w);
    let end = Instant::now() + T;
    let kitten = loop {
        assert!(Instant::now() < end, "a kitten");
        if let Reply::Tasks { tasks } = c.request(Request::ListTasks).unwrap()
            && let Some(k) = tasks.into_iter().find(|t| t.subagent.as_ref().is_some_and(|s| s.root == thread.id))
        {
            break k;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    assert!(refusal(&c.request(Request::ForkThread { task: kitten.id.clone(), run: None, summary: false }).unwrap()).contains("kitten"));
    assert!(refusal(&ask(&mut c, &kitten.id, "s1", "Hello?")).contains("kitten"));
}

fn overview(c: &mut Client, task: &TaskId) -> Overview {
    match c.request(Request::GetOverview { task: task.clone() }).unwrap() {
        Reply::Overview { overview } => overview,
        r => panic!("overview: {r:?}"),
    }
}

#[test]
fn a_fork_with_no_new_edits_shows_no_changes_and_nothing_to_land_and_counts_only_its_own_work() {
    let r = rig("fork-base", &[]);
    let mut c = r.client();
    let w = add(&mut c, &r.repo);
    let source = run_task(&mut c, "Tidy the project [fake:tools]", &w);
    let forked = match c.request(Request::ForkThread { task: source.id.clone(), run: None, summary: false }).unwrap() {
        Reply::Task { task } => task,
        r => panic!("fork: {r:?}"),
    };
    // The source's own change is the source's: nothing at the fork point is the fork's to land.
    let o = overview(&mut c, &forked.id);
    assert!(o.changes.is_none() && o.committed.is_none() && o.land.is_none() && o.uncommitted.as_ref().is_none_or(|u| u.files == 0), "no changes at the fork point: {o:?}");
    // The fork runs and changes nothing: still none.
    follow_up(&mut c, &forked.id, "Carry on [fake:plain]");
    let o = overview(&mut c, &forked.id);
    assert!(o.committed.is_none() && o.land.is_none(), "{o:?}");
    // The fork commits one file: only that file is its work, counted from the fork point.
    follow_up(&mut c, &forked.id, "Write it down [fake:commit]");
    let end = Instant::now() + T;
    let o = loop {
        let o = overview(&mut c, &forked.id);
        if o.committed.is_some() || Instant::now() > end {
            break o;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    assert_eq!(o.committed.as_ref().map(|c| c.changes.files), Some(1), "just CHANGELOG.md, not the source's files: {o:?}");
    assert_eq!(o.land.as_ref().map(|l| l.ahead), Some(1), "one commit of its own to land: {o:?}");
}

#[test]
fn a_side_questions_usage_counts_under_its_thread_and_keeps_the_totals_true() {
    let r = rig("side-usage", &[]);
    let mut c = r.client();
    let w = add(&mut c, &r.repo);
    let task = run_task(&mut c, "Tidy the project [fake:tools]", &w);
    let Reply::ThreadUsage { totals: before } = c.request(Request::GetThreadUsage { task: task.id.clone() }).unwrap() else { panic!("usage") };
    assert!(before.side.is_empty());
    watch(&mut c, &task.id);
    assert_eq!(ask(&mut c, &task.id, "s1", "Quick [fake:usage:in=1000,out=200,read=5000,write=100,cost=0.5]"), Reply::Ok);
    let (_, state, _) = side_answer(&mut c, "s1");
    assert_eq!(state, SideState::Done);
    let end = Instant::now() + T;
    let totals = loop {
        let Reply::ThreadUsage { totals } = c.request(Request::GetThreadUsage { task: task.id.clone() }).unwrap() else { panic!("usage") };
        if !totals.side.is_empty() {
            break totals;
        }
        assert!(Instant::now() < end, "the side question's usage was kept");
        std::thread::sleep(Duration::from_millis(50));
    };
    assert_eq!((totals.side.runs, totals.side.output_tokens, totals.side.cost_usd), (1, 200, Some(0.5)), "{totals:?}");
    assert_eq!(totals.sum.runs, before.sum.runs + 1, "the thread's total includes it, so totals stay true");
    let Reply::Usage { report } = c.request(Request::GetUsage { from_ms: 0 }).unwrap() else { panic!("report") };
    assert_eq!(report.side.runs, 1);
    assert_eq!(report.total.runs, before.sum.runs + 1);
    let thread = report.projects.iter().flat_map(|p| p.threads.iter()).find(|t| t.task == task.id).expect("the thread");
    assert_eq!(thread.side.runs, 1, "under its thread, as of which side questions");
}
