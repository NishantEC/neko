//! A thread's own model, effort and access (docs/knowledge/composer.md, "The chips"; protocol 30), in the real daemon with the fake CLI as
//! `claude`: a choice reaches the thread's next run as `--model`, `--effort` and the permission route and sticks to the thread; a new
//! thread starts from Settings; `/plan <message>` runs one message in plan mode; and a kitten or a clowder thread never gets more access
//! than the thread or cat that started it (`escalation_denied`). Every wait has a deadline.

mod support;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use neko_protocol::client::Client;
use neko_protocol::*;
use serde_json::{Value, json};
use support::*;

const T: Duration = Duration::from_secs(60);

fn until(what: &str, mut ok: impl FnMut() -> bool) {
    let end = Instant::now() + T;
    while !ok() {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(40));
    }
}

struct Rig {
    d: Daemon,
    record: PathBuf,
}

fn rig(name: &str) -> Rig {
    let dir = temp_dir(name);
    let record = dir.join("record.jsonl");
    let r = record.to_string_lossy().into_owned();
    Rig { d: Daemon::start_with(dir, &[("NEKO_FAKE_RECORD", &r), ("NEKO_WAKE_BATCH_MS", "300")]), record }
}

impl Rig {
    fn client(&self) -> Client {
        let mut c = self.d.client();
        assert!(matches!(c.request(Request::Subscribe).unwrap(), Reply::Subscribed { .. }));
        c
    }

    fn recorded(&self) -> Vec<Value> {
        std::fs::read_to_string(&self.record).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
    }

    fn mcp_calls(&self, tool: &str) -> Vec<Value> {
        self.recorded().iter().filter_map(|v| v.get("mcp_call").cloned()).filter(|m| m["tool"] == tool).collect()
    }

    /// Each run's start, in order: its arguments.
    fn starts(&self) -> Vec<Vec<String>> {
        self.recorded().iter().filter_map(|v| v["argv"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect::<Vec<_>>())).filter(|a| a.iter().any(|x| x == "-p")).collect()
    }

    /// Every line the CLI was given on stdin.
    fn said(&self) -> String {
        self.recorded().iter().filter_map(|v| v.get("stdin").map(Value::to_string)).collect::<Vec<_>>().join("\n")
    }
}

fn task(c: &mut Client, id: &TaskId) -> Task {
    match c.request(Request::GetTask { task: id.clone() }).unwrap() {
        Reply::Task { task } => task,
        r => panic!("task: {r:?}"),
    }
}

fn tasks(c: &mut Client) -> Vec<Task> {
    match c.request(Request::ListTasks).unwrap() {
        Reply::Tasks { tasks } => tasks,
        r => panic!("tasks: {r:?}"),
    }
}

fn transcript(c: &mut Client, id: &TaskId) -> Transcript {
    match c.request(Request::GetTranscript { task: id.clone() }).unwrap() {
        Reply::Transcript { transcript } => transcript,
        r => panic!("transcript: {r:?}"),
    }
}

fn create(c: &mut Client, words: &str) -> Task {
    match c.request(Request::CreateTask { crew: None, words: words.into(), workspace: None, in_folder: false, from_branch: None, choices: Default::default() }).unwrap() {
        Reply::Task { task } => task,
        r => panic!("create: {r:?}"),
    }
}

fn follow_up(c: &mut Client, t: &TaskId, words: &str) {
    assert!(matches!(c.request(Request::FollowUp { task: t.clone(), words: words.into(), answering: None, mode: None }).unwrap(), Reply::Sent { .. }));
}

fn set(c: &mut Client, t: &TaskId, model: Option<&str>, effort: Option<Effort>, access: Option<PermissionMode>) -> Reply {
    c.request(Request::SetChoices { task: t.clone(), model: model.map(str::to_owned), effort, access, recipe: None }).unwrap()
}

fn flag<'a>(argv: &'a [String], name: &str) -> Option<&'a str> {
    argv.iter().position(|a| a == name).and_then(|i| argv.get(i + 1)).map(String::as_str)
}

fn done_runs(c: &mut Client, t: &TaskId, n: usize) {
    until("the run to end", || transcript(c, t).runs.len() >= n && task(c, t).status == TaskStatus::Done);
}

#[test]
fn a_threads_choices_reach_its_next_run_stick_to_it_and_a_new_thread_starts_from_settings() {
    let r = rig("choices-argv");
    let mut c = r.client();
    let a = create(&mut c, "Hello [fake:plain]");
    done_runs(&mut c, &a.id, 1);
    assert!(Choices { account: None, ..task(&mut c, &a.id).choices }.is_empty(), "no choice made: none stored (but the account its first run pinned)");
    let first = r.starts().remove(0);
    assert!(flag(&first, "--model").is_none() && flag(&first, "--effort").is_none() && flag(&first, "--permission-mode").is_none(), "a thread with no choice passes none: {first:?}");

    let Reply::Task { task: t } = set(&mut c, &a.id, Some("sonnet"), Some(Effort::High), Some(PermissionMode::Ask)) else { panic!("set_choices") };
    assert_eq!(t.choices, Choices { model: Some("sonnet".into()), effort: Some(Effort::High), access: Some(PermissionMode::Ask), recipe: None, account: Some("default".into()) });
    follow_up(&mut c, &a.id, "Again [fake:plain]");
    done_runs(&mut c, &a.id, 2);
    let second = r.starts().remove(1);
    assert_eq!(flag(&second, "--model"), Some("sonnet"));
    assert_eq!(flag(&second, "--effort"), Some("high"));
    assert_eq!(flag(&second, "--permission-mode"), Some("default"), "Ask before risky steps: Neko's own gate");
    assert!(second.iter().any(|x| x == "--settings"), "with its hook");
    assert_eq!(transcript(&mut c, &a.id).runs[1].model.as_deref(), Some("claude-sonnet-5-5"), "the run reports the model it was given, as the full id");

    // The choice is the thread's: after a restart of the screen it is still there, and another thread starts from Settings.
    assert_eq!(task(&mut c, &a.id).choices.model.as_deref(), Some("sonnet"));
    let b = create(&mut c, "Other [fake:plain]");
    done_runs(&mut c, &b.id, 1);
    let other = r.starts().remove(2);
    assert!(flag(&other, "--model").is_none() && flag(&other, "--effort").is_none() && flag(&other, "--permission-mode").is_none(), "a new thread: {other:?}");
    assert!(Choices { account: None, ..task(&mut c, &b.id).choices }.is_empty());

    // Back to the defaults: nothing is passed again.
    set(&mut c, &a.id, None, None, None);
    follow_up(&mut c, &a.id, "Third [fake:plain]");
    done_runs(&mut c, &a.id, 3);
    let third = r.starts().remove(3);
    assert!(flag(&third, "--model").is_none() && flag(&third, "--effort").is_none() && flag(&third, "--permission-mode").is_none(), "{third:?}");
    // A model name that is not one word is not a model.
    assert!(matches!(set(&mut c, &a.id, Some("two words"), None, None), Reply::Error { code: ErrorCode::InvalidName, .. }));
}

#[test]
fn plan_runs_one_message_in_plan_mode_and_the_next_goes_back_to_the_threads_access() {
    let r = rig("choices-plan");
    let mut c = r.client();
    let a = create(&mut c, "Hello [fake:plain]");
    done_runs(&mut c, &a.id, 1);
    set(&mut c, &a.id, None, None, Some(PermissionMode::Ask));
    follow_up(&mut c, &a.id, "/plan outline the change [fake:plain]");
    done_runs(&mut c, &a.id, 2);
    follow_up(&mut c, &a.id, "Now do it [fake:plain]");
    done_runs(&mut c, &a.id, 3);
    let starts = r.starts();
    assert_eq!(flag(&starts[1], "--permission-mode"), Some("plan"), "the /plan message");
    assert!(starts[1].iter().any(|x| x == "--settings"), "the hook of Ask stays in plan mode");
    assert_eq!(flag(&starts[2], "--permission-mode"), Some("default"), "the next message is back to the thread's access: {:?}", starts[2]);
    assert_eq!(starts[1].iter().filter(|x| *x == "--permission-mode").count(), 1);
    let said = r.said();
    assert!(said.contains("outline the change") && !said.contains("/plan"), "the CLI got the message without the command: {said}");
    let words: Vec<String> = transcript(&mut c, &a.id).parts.iter().filter_map(|p| if let PartBody::Person { text } = &p.body { Some(text.clone()) } else { None }).collect();
    assert!(words.iter().any(|w| w.starts_with("/plan outline")), "the transcript keeps what was typed: {words:?}");

    // Under Settings' own rules the flag is added for that one message and gone after it.
    let b = create(&mut c, "Hi [fake:plain]");
    done_runs(&mut c, &b.id, 1);
    follow_up(&mut c, &b.id, "/plan sketch it [fake:plain]");
    done_runs(&mut c, &b.id, 2);
    assert_eq!(flag(&r.starts()[4], "--permission-mode"), Some("plan"));

    // Any other /command, and /plan with nothing after it, reaches the CLI as typed.
    follow_up(&mut c, &b.id, "/compact the notes [fake:plain]");
    done_runs(&mut c, &b.id, 3);
    assert!(flag(&r.starts()[5], "--permission-mode").is_none());
    assert!(r.said().contains("/compact the notes"), "passed through as typed");
}

#[test]
fn a_kitten_or_a_clowder_thread_never_has_more_access_than_who_started_it() {
    let r = rig("choices-narrow");
    let mut c = r.client();
    let t = create(&mut c, "Hello [fake:plain]");
    done_runs(&mut c, &t.id, 1);
    set(&mut c, &t.id, None, None, Some(PermissionMode::Ask));
    // A thread in Ask asks for a kitten at Full access: refused, in plain words, and no kitten is made.
    let wide = json!({"title": "Wide", "prompt": "Look [fake:plain]", "placement": "shared", "access": "full"});
    follow_up(&mut c, &t.id, &format!("Split it [fake:delegate]\nmcp neko start_subagent {wide}"));
    until("the refusal", || r.mcp_calls("start_subagent").len() == 1);
    let refused = &r.mcp_calls("start_subagent")[0];
    let words = refused["text"].as_str().unwrap();
    assert!(refused["error"] == true && words.starts_with("escalation_denied:") && words.contains("Ask before risky steps") && words.contains("Full access"), "{refused}");
    until("the thread to rest", || task(&mut c, &t.id).status == TaskStatus::Done);
    assert!(tasks(&mut c).iter().all(|k| k.subagent.is_none()), "no kitten was made");
    let notice = transcript(&mut c, &t.id).parts.into_iter().find_map(|p| if let PartBody::Notice { text, tone: Tone::Warning, .. } = p.body { Some((text, p.run)) } else { None });
    // It belongs to the run that asked (a note between a run's parts would split the run's block and repeat its key on screen).
    assert!(notice.as_ref().is_some_and(|(n, run)| n.contains("cannot have") && run.is_some()), "the thread says so in plain words, inside the run: {notice:?}");
    // At the thread's own access it is made, and says so.
    let fine = json!({"title": "Fine", "prompt": "Look [fake:plain]", "placement": "shared", "access": "ask"});
    follow_up(&mut c, &t.id, &format!("Split it [fake:delegate]\nmcp neko start_subagent {fine}"));
    until("a kitten", || tasks(&mut c).iter().any(|k| k.subagent.is_some()));
    let kitten = tasks(&mut c).into_iter().find(|k| k.subagent.is_some()).unwrap();
    assert_eq!(kitten.choices.access, Some(PermissionMode::Ask));
    // A kitten's own access is never raised afterwards either.
    match set(&mut c, &kitten.id, None, None, Some(PermissionMode::Full)) {
        Reply::Error { code: ErrorCode::EscalationDenied, message } => assert!(message.contains("thread it works for"), "{message}"),
        r => panic!("a kitten raised past its thread: {r:?}"),
    }

    // A thread in a cat's clowder never has more than its cat, Settings' mode when the cat names none.
    let Reply::Cat { .. } = c.request(Request::SetCatAccess { cat: "cat_miso".into(), access: Some(PermissionMode::Ask) }).unwrap() else { panic!("set_cat_access") };
    let before = r.starts().len();
    let Reply::Task { task: crew } = c.request(Request::CreateTask { crew: Some("cat_miso".into()), words: "Crew work [fake:plain]".into(), workspace: None, in_folder: false, from_branch: None, choices: Default::default() }).unwrap() else { panic!("crew thread") };
    // What the chip says is what the run gets: Settings follow Claude Code's rules, the cat has Ask, so the crew thread's run asks.
    until("the crew thread's run to start", || r.starts().len() > before);
    let run_args = r.starts().remove(before);
    assert!(flag(&run_args, "--permission-mode") == Some("default") && run_args.iter().any(|x| x == "--settings"), "the clowder thread runs as its cat does: {run_args:?}");
    assert!(matches!(set(&mut c, &crew.id, None, None, Some(PermissionMode::Full)), Reply::Error { code: ErrorCode::EscalationDenied, .. }));
    assert!(matches!(set(&mut c, &crew.id, Some("haiku"), Some(Effort::Low), Some(PermissionMode::Ask)), Reply::Task { .. }));
    // The person's own thread has no limit.
    assert!(matches!(set(&mut c, &t.id, None, None, Some(PermissionMode::Full)), Reply::Task { .. }));
}

#[test]
fn a_new_threads_choices_reach_its_first_run_and_a_clowder_thread_is_not_made_wider_than_its_cat() {
    let r = rig("choices-create");
    let mut c = r.client();
    let want = Choices { model: Some("opus".into()), effort: Some(Effort::Low), access: Some(PermissionMode::Ask), recipe: None, account: None };
    let Reply::Task { task: t } = c.request(Request::CreateTask { crew: None, words: "Hello [fake:plain]".into(), workspace: None, in_folder: false, from_branch: None, choices: want.clone() }).unwrap() else { panic!("create") };
    done_runs(&mut c, &t.id, 1);
    assert_eq!(task(&mut c, &t.id).choices, Choices { account: Some("default".into()), ..want.clone() }, "stored with the thread, and the account its first run pinned");
    let first = r.starts().remove(0);
    assert_eq!(flag(&first, "--model"), Some("opus"));
    assert_eq!(flag(&first, "--effort"), Some("low"));
    assert_eq!(flag(&first, "--permission-mode"), Some("default"), "{first:?}");
    // A clowder thread asked for more than its cat has is refused, and no thread is made.
    let Reply::Cat { .. } = c.request(Request::SetCatAccess { cat: "cat_miso".into(), access: Some(PermissionMode::Ask) }).unwrap() else { panic!("set_cat_access") };
    let before = tasks(&mut c).len();
    let wide = Choices { access: Some(PermissionMode::Full), ..Choices::default() };
    match c.request(Request::CreateTask { crew: Some("cat_miso".into()), words: "Crew [fake:plain]".into(), workspace: None, in_folder: false, from_branch: None, choices: wide }).unwrap() {
        Reply::Error { code: ErrorCode::EscalationDenied, message } => assert!(message.contains("miso"), "{message}"),
        r => panic!("a wider access was allowed: {r:?}"),
    }
    assert_eq!(tasks(&mut c).len(), before, "no thread was made");
}
