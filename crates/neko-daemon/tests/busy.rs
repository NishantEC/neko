//! A busy provider (docs/knowledge/transcript.md, "When the provider is busy"; protocol 42), in the real daemon with the fake CLI as
//! `claude`: the retries are shown while they happen, the run ends with a busy failure (not a crash) that waits in Needs you, Try again
//! resumes the thread, and a rate limit and a Stop stay what they were.

mod support;
use std::time::{Duration, Instant};

use neko_protocol::client::Client;
use neko_protocol::*;
use support::*;

const T: Duration = Duration::from_secs(30);

fn create(c: &mut Client, words: &str) -> Task {
    match c.request(Request::CreateTask { crew: None, words: words.into(), workspace: None, in_folder: false, from_branch: None, choices: Default::default() }).unwrap() {
        Reply::Task { task } => task,
        r => panic!("create: {r:?}"),
    }
}

fn task(c: &mut Client, id: &TaskId) -> Task {
    match c.request(Request::GetTask { task: id.clone() }).unwrap() {
        Reply::Task { task } => task,
        r => panic!("{r:?}"),
    }
}

fn transcript(c: &mut Client, id: &TaskId) -> Transcript {
    match c.request(Request::GetTranscript { task: id.clone() }).unwrap() {
        Reply::Transcript { transcript } => transcript,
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

fn needs(c: &mut Client) -> Vec<NeedsItem> {
    match c.request(Request::ListNeeds).unwrap() {
        Reply::Needs { items } => items,
        r => panic!("{r:?}"),
    }
}

fn notice_of(t: &Transcript) -> Option<(Option<FailureKind>, Option<BusyInfo>, String)> {
    t.parts.iter().rev().find_map(|p| match &p.body {
        PartBody::Notice { tone: Tone::Error, failure, busy, text, .. } => Some((*failure, busy.clone(), text.clone())),
        _ => None,
    })
}

#[test]
fn retries_show_while_they_happen_and_the_run_ends_busy_in_needs_you() {
    let d = Daemon::start("busy-run");
    let mut c = d.client();
    assert!(matches!(c.request(Request::Subscribe).unwrap(), Reply::Subscribed { .. }));
    let t = create(&mut c, "Summarise the notes [fake:busy:3:400]");
    // Retries go to the screens that watch the thread (opening it is watching it).
    assert_eq!(c.request(Request::WatchTask { task: Some(t.id.clone()) }).unwrap(), Reply::Ok);
    // Polling on another connection: a request on this one would take the pushed events with its reply.
    let mut poll = d.client();
    let mut seen: Vec<u32> = Vec::new();
    let mut cleared = false;
    let end = Instant::now() + T;
    while !(cleared && task(&mut poll, &t.id).status == TaskStatus::Failed) {
        assert!(Instant::now() < end, "timed out; seen {seen:?}");
        let ev = c.next_event(Duration::from_millis(100)).unwrap();
        if let Some(ServerMessage::Event { change: Change::Retrying { retry, .. }, .. }) = ev {
            match retry {
                Some(n) => {
                    assert_eq!(n.max, 10);
                    seen.push(n.attempt)
                }
                None => cleared = true,
            }
        }
    }
    assert_eq!(seen, [1, 2, 3], "each retry is said once");
    let tr = transcript(&mut c, &t.id);
    let (failure, busy, text) = notice_of(&tr).expect("a notice");
    assert_eq!(failure, Some(FailureKind::Busy), "{text}");
    let info = busy.expect("what it cost");
    assert_eq!(info.tries, 3);
    assert!(info.secs.is_some());
    assert_eq!(tr.runs.last().unwrap().status, RunStatus::Failed);
    assert!(!tr.parts.iter().any(|p| matches!(&p.body, PartBody::Agent { text, .. } if text.contains("API Error"))), "Claude Code's own error line is not an answer");
    // It waits in Needs you as a failure to act on, and the thread is Failed.
    let items = needs(&mut c);
    assert!(items.iter().any(|i| i.task == t.id && matches!(&i.need, Need::Failure { failure: FailureKind::Busy, .. })), "{items:?}");
}

#[test]
fn try_again_resumes_the_thread_and_clears_the_item() {
    let d = Daemon::start("busy-again");
    let mut c = d.client();
    let t = create(&mut c, "Summarise the notes [fake:busy:1:20]");
    until("the busy end", || task(&mut c, &t.id).status == TaskStatus::Failed);
    assert!(matches!(c.request(Request::FollowUp { task: t.id.clone(), words: "Try again.".into(), answering: None, mode: None }).unwrap(), Reply::Sent { .. }));
    until("the second run to finish", || task(&mut c, &t.id).status == TaskStatus::Done);
    let tr = transcript(&mut c, &t.id);
    assert_eq!(tr.runs.len(), 2);
    assert!(tr.runs[1].session.is_some() && tr.runs[0].session == tr.runs[1].session, "the same conversation, resumed");
    assert!(needs(&mut c).iter().all(|i| i.task != t.id), "nothing waits any more");
}

#[test]
fn the_other_model_goes_through_the_models_choice() {
    let d = Daemon::start("busy-model");
    let mut c = d.client();
    let t = create(&mut c, "Summarise the notes [fake:busy:1:20]");
    until("the busy end", || task(&mut c, &t.id).status == TaskStatus::Failed);
    let Reply::Task { task: after } = c.request(Request::SetChoices { task: t.id.clone(), model: Some("sonnet".into()), effort: None, access: None, recipe: None }).unwrap() else { panic!("set_choices") };
    assert_eq!(after.choices.model.as_deref(), Some("sonnet"));
    assert!(matches!(c.request(Request::FollowUp { task: t.id.clone(), words: "Try again.".into(), answering: None, mode: None }).unwrap(), Reply::Sent { .. }));
    until("the second run to finish", || task(&mut c, &t.id).status == TaskStatus::Done);
    assert_eq!(transcript(&mut c, &t.id).runs[1].model.as_deref(), Some("claude-sonnet-5-5"));
}

#[test]
fn a_rate_limit_and_a_stop_are_not_busy() {
    let d = Daemon::start("busy-not");
    let mut c = d.client();
    let limited = create(&mut c, "Hi [fake:limit]");
    until("the limit", || task(&mut c, &limited.id).status == TaskStatus::Failed);
    let (failure, busy, _) = notice_of(&transcript(&mut c, &limited.id)).expect("a notice");
    assert_eq!((failure, busy), (Some(FailureKind::UsageLimit), None));
    let slow = create(&mut c, "Hi [fake:slow]");
    until("it to work", || task(&mut c, &slow.id).status == TaskStatus::Working);
    assert!(matches!(c.request(Request::StopTask { task: slow.id.clone() }).unwrap(), Reply::Ok | Reply::Task { .. }));
    until("the stop", || task(&mut c, &slow.id).status == TaskStatus::Stopped);
    assert!(notice_of(&transcript(&mut c, &slow.id)).is_none_or(|(f, ..)| f != Some(FailureKind::Busy)));
}
