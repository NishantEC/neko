//! What waits for the person, one truth (docs/knowledge/needs-you.md), in the real daemon with the fake CLI as `claude`: a question put
//! with `ask_person` carries its options; Claude Code's own `ExitPlanMode` waits on a plan card (Approve goes on, Keep planning sends the
//! note as the deny message) and its `AskUserQuestion` on a question card whose answers reach the CLI in `updatedInput.answers`. Every
//! wait has a deadline.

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
    Rig { d: Daemon::start_with(dir, &[("NEKO_FAKE_RECORD", &r)]), record }
}

impl Rig {
    fn client(&self) -> Client {
        let mut c = self.d.client();
        assert!(matches!(c.request(Request::Subscribe).unwrap(), Reply::Subscribed { .. }));
        c
    }

    fn answers(&self) -> Vec<Value> {
        std::fs::read_to_string(&self.record).unwrap_or_default().lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).filter_map(|v| v.get("person_answer").cloned()).collect()
    }
}

fn create(c: &mut Client, words: &str) -> Task {
    match c.request(Request::CreateTask { crew: None, words: words.into(), workspace: None, in_folder: false, from_branch: None, choices: Default::default() }).unwrap() {
        Reply::Task { task } => task,
        r => panic!("create: {r:?}"),
    }
}

fn task(c: &mut Client, id: &TaskId) -> Task {
    match c.request(Request::GetTask { task: id.clone() }).unwrap() {
        Reply::Task { task } => task,
        r => panic!("task: {r:?}"),
    }
}

fn needs(c: &mut Client) -> Vec<NeedsItem> {
    match c.request(Request::ListNeeds).unwrap() {
        Reply::Needs { items } => items,
        r => panic!("needs: {r:?}"),
    }
}

fn last_words(c: &mut Client, id: &TaskId) -> String {
    let Reply::Transcript { transcript } = c.request(Request::GetTranscript { task: id.clone() }).unwrap() else { panic!("transcript") };
    transcript.parts.iter().rev().find_map(|p| match &p.body {
        PartBody::Agent { text, .. } => Some(text.clone()),
        _ => None,
    }).unwrap_or_default()
}

/// The request waiting in `t`, once there is one.
fn waiting(c: &mut Client, t: &TaskId) -> Permission {
    let mut found = None;
    until("the request", || {
        found = needs(c).into_iter().find_map(|i| match i.need {
            Need::Permission { permission } if &i.task == t => Some(permission),
            _ => None,
        });
        found.is_some()
    });
    found.unwrap()
}

#[test]
fn a_plan_waits_on_its_card_approve_goes_on_and_keep_planning_sends_the_note() {
    let r = rig("person-plan");
    let mut c = r.client();
    let t = create(&mut c, "Plan the rename [fake:plan]");
    let p = waiting(&mut c, &t.id);
    let Some(PersonAsk::Plan { plan }) = &p.person else { panic!("a plan card: {p:?}") };
    assert!(plan.starts_with("1. Rename the Settings button"), "{plan}");
    assert!(p.always.is_empty(), "a plan is never approved always: {p:?}");
    let item = needs(&mut c).into_iter().find(|i| i.task == t.id).unwrap();
    assert_eq!(status::need_leader(&item), "Has a plan for you to approve");
    // Approve: the run goes on with the plan.
    assert_eq!(c.request(Request::AnswerPermission { permission: p.id.clone(), decision: Decision::AllowOnce, answers: vec![], note: None }).unwrap(), Reply::Ok);
    until("done", || task(&mut c, &t.id).status == TaskStatus::Done);
    assert!(last_words(&mut c, &t.id).starts_with("The plan is approved"));
    assert_eq!(r.answers()[0]["response"]["behavior"], "allow");

    // Keep planning: denied, and the note is what the agent reads.
    let t = create(&mut c, "Plan it again [fake:plan]");
    let p = waiting(&mut c, &t.id);
    assert_eq!(c.request(Request::AnswerPermission { permission: p.id.clone(), decision: Decision::Deny, answers: vec![], note: Some("Keep the old name in the docs.".into()) }).unwrap(), Reply::Ok);
    until("done", || task(&mut c, &t.id).status != TaskStatus::NeedsYou && !task(&mut c, &t.id).status.is_active());
    let sent = &r.answers()[1]["response"];
    assert_eq!(sent["behavior"], "deny");
    assert!(sent["message"].as_str().unwrap().contains("\"Keep the old name in the docs.\""), "{sent}");
    assert!(last_words(&mut c, &t.id).contains("Keep the old name in the docs."));
}

#[test]
fn a_question_of_claude_codes_own_is_a_card_and_its_answers_reach_the_cli() {
    let r = rig("person-askq");
    let mut c = r.client();
    let t = create(&mut c, "Pick a branch [fake:askq]");
    let p = waiting(&mut c, &t.id);
    let Some(PersonAsk::Questions { questions }) = &p.person else { panic!("a question card: {p:?}") };
    assert_eq!(questions.len(), 1);
    assert_eq!((questions[0].question.as_str(), questions[0].header.as_str()), ("Which branch should it go on?", "Branch"));
    assert_eq!(questions[0].options.iter().map(|o| o.label.as_str()).collect::<Vec<_>>(), ["main", "release"]);
    let answers = vec![QuestionAnswer { question: "Which branch should it go on?".into(), answer: "release".into() }];
    assert_eq!(c.request(Request::AnswerPermission { permission: p.id.clone(), decision: Decision::AllowOnce, answers, note: None }).unwrap(), Reply::Ok);
    until("done", || task(&mut c, &t.id).status == TaskStatus::Done);
    let sent = &r.answers()[0]["response"];
    assert_eq!(sent["behavior"], "allow");
    assert_eq!(sent["updatedInput"]["answers"], json!({"Which branch should it go on?": "release"}), "{sent}");
    assert_eq!(sent["updatedInput"]["questions"][0]["header"], "Branch", "its own input, with the answers filled in");
    assert!(last_words(&mut c, &t.id).starts_with("You picked release."));
    // A second answer is refused, as for any request.
    assert!(matches!(c.request(Request::AnswerPermission { permission: p.id, decision: Decision::AllowOnce, answers: vec![], note: None }).unwrap(), Reply::Error { code: ErrorCode::AlreadyAnswered, .. }));
}

#[test]
fn ask_person_with_options_is_the_question_whatever_the_last_words_say() {
    let r = rig("person-options");
    let mut c = r.client();
    // The agent asks with Neko's tool, then says something that does not end in a question: it is the person's turn all the same.
    let ask = json!({"question": "Shall I merge the branch?", "options": ["Merge now", "Wait for review", "Close it"]});
    let t = create(&mut c, &format!("Merge? [fake:mcp]\nmcp neko ask_person {ask}"));
    until("asked", || task(&mut c, &t.id).status == TaskStatus::Asked);
    let item = needs(&mut c).into_iter().find(|i| i.task == t.id).expect("the question");
    let Need::Question { question, options, .. } = &item.need else { panic!("{item:?}") };
    assert_eq!(question, "Shall I merge the branch?");
    assert_eq!(options, &["Merge now", "Wait for review", "Close it"]);
    // Too many options are refused in words the agent reads.
    let many = json!({"question": "Which?", "options": ["a", "b", "c", "d", "e"]});
    let t2 = create(&mut c, &format!("Pick [fake:mcp]\nmcp neko ask_person {many}"));
    until("ended", || !task(&mut c, &t2.id).status.is_active());
    assert_ne!(task(&mut c, &t2.id).status, TaskStatus::Asked, "nothing was asked");
}
