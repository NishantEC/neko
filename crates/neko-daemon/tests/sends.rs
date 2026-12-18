//! Run end, delivery and sends (docs/knowledge/composer.md, runtimes.md "When a run ends" and "A lost session", subagents.md), in the
//! real daemon with the fake CLI as `claude`: every send has a fate (a run, a queued message, a steer), even in the moment a run ends;
//! a run's end writes one final status before it lets go (Waiting, never Done and then Waiting); reports are settled only when the
//! model reads them; a steer the agent never read comes back; a conversation Claude Code lost starts again fresh. Every wait has a
//! deadline.

mod support;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use neko_protocol::client::Client;
use neko_protocol::*;
use serde_json::Value;
use support::*;

const T: Duration = Duration::from_secs(60);

fn until(what: &str, mut ok: impl FnMut() -> bool) {
    let end = Instant::now() + T;
    while !ok() {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(30));
    }
}

fn rig(name: &str, env: &[(&str, &str)]) -> (Daemon, PathBuf) {
    let dir = temp_dir(name);
    let record = dir.join("record.jsonl");
    let r = record.to_string_lossy().into_owned();
    let mut all = vec![("NEKO_FAKE_RECORD", r.as_str()), ("NEKO_WAKE_BATCH_MS", "400")];
    all.extend_from_slice(env);
    (Daemon::start_with(dir, &all), record)
}

fn client(d: &Daemon) -> Client {
    let mut c = d.client();
    assert!(matches!(c.request(Request::Subscribe).unwrap(), Reply::Subscribed { .. }));
    c
}

fn create(c: &mut Client, words: &str) -> Task {
    match c.request(Request::CreateTask { crew: None, words: words.into(), workspace: None, in_folder: false, from_branch: None, choices: Default::default() }).unwrap() {
        Reply::Task { task } => task,
        r => panic!("create: {r:?}"),
    }
}

fn transcript(c: &mut Client, id: &TaskId) -> Transcript {
    match c.request(Request::GetTranscript { task: id.clone() }).unwrap() {
        Reply::Transcript { transcript } => transcript,
        r => panic!("transcript: {r:?}"),
    }
}

fn follow_up(c: &mut Client, id: &TaskId, words: &str, mode: Option<SendMode>) -> Reply {
    c.request(Request::FollowUp { task: id.clone(), words: words.into(), answering: None, mode }).unwrap()
}

fn recorded(record: &Path) -> Vec<Value> {
    std::fs::read_to_string(record).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
}

/// The words of every `user` line the fake CLIs read, in order.
fn user_lines(record: &Path) -> Vec<String> {
    recorded(record).iter().filter(|v| v["stdin"]["type"] == "user").filter_map(|v| v["stdin"]["message"]["content"][0]["text"].as_str().map(str::to_owned)).collect()
}

fn argvs(record: &Path) -> Vec<Vec<String>> {
    recorded(record).iter().filter_map(|v| v["argv"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect())).collect()
}

fn resumed(argv: &[String]) -> Option<&str> {
    argv.iter().position(|a| a == "--resume").and_then(|i| argv.get(i + 1)).map(String::as_str)
}

fn agent_words(t: &Transcript) -> String {
    t.parts.iter().filter_map(|p| if let PartBody::Agent { text, .. } = &p.body { Some(text.as_str()) } else { None }).collect::<Vec<_>>().join("\n")
}

fn settled(t: &Transcript, runs: usize) -> bool {
    t.runs.len() == runs && t.runs.iter().all(|r| r.status != RunStatus::Running) && !t.task.status.is_active()
}

/// Item 1 of roast batch 3: a follow-up sent the moment a run finishes, again and again, always has a fate that leads to a run. Before,
/// a run let go of its slot before it wrote its end, so words sent then could start a run whose Working the old run's Done then wrote
/// over; and words sent while the CLI exited were refused. Each round here also checks the newer run keeps Working until it ends.
#[test]
fn a_follow_up_sent_as_a_run_finishes_always_starts_a_run_and_keeps_it_working() {
    let (d, record) = rig("sends-at-the-end", &[]);
    // Two hundred rounds in all, in ten threads of the one daemon at once, each with a connection of its own: a round is a run's whole
    // life (a checkpoint at each end, the CLI), so one after the other they were two minutes of the same race. A thread's rounds still
    // go one after the other, and the offsets after the end differ from thread to thread.
    let (workers, rounds) = (10, 20);
    let (started, queued) = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers).map(|w| { let d = &d; let record = &record; scope.spawn(move || follow_ups_at_the_end(d, record, w, rounds)) }).collect();
        handles.into_iter().map(|h| h.join().unwrap()).fold((0, 0), |(a, b), (s, q)| (a + s, b + q))
    });
    eprintln!("{started} started, {queued} queued");
    assert_eq!(started + queued, workers * rounds);
    assert_eq!(user_lines(&record).len(), workers * (rounds + 1), "each follow-up reached a CLI once");
}

/// One thread's rounds of the test above: a follow-up sent within 50 ms of each run's end, and a run that starts with it.
fn follow_ups_at_the_end(d: &Daemon, record: &Path, worker: usize, rounds: usize) -> (usize, usize) {
    let mut c = client(d);
    let t = create(&mut c, &format!("First {worker} [fake:plain]"));
    let mut started = 0;
    let mut queued = 0;
    for i in 0..rounds {
        // The run `i` finishes: its RunChanged to done is the moment.
        let end = Instant::now() + T;
        loop {
            assert!(Instant::now() < end, "thread {worker}, schedule {i}: run {i} did not finish");
            if let Some(ServerMessage::Event { change: Change::RunChanged { run }, .. }) = c.next_event(Duration::from_millis(50)).unwrap()
                && run.task == t.id
                && run.status == RunStatus::Done
            {
                break;
            }
        }
        // Within 50 ms of it.
        std::thread::sleep(Duration::from_millis(((i + worker * 5) * 7 % 50) as u64));
        let words = format!("Again {worker} {i} [fake:plain]");
        match follow_up(&mut c, &t.id, &words, Some(SendMode::Steer)) {
            Reply::Sent { fate: SendFate::Started { .. } } => started += 1,
            Reply::Sent { fate: SendFate::Queued { .. } } => queued += 1,
            other => panic!("thread {worker}, schedule {i}: the words had no fate that leads to a run: {other:?}"),
        }
        // A run starts with them, and the thread says Working until that run ends: an older run's end never writes over it.
        let mut running = false;
        let end = Instant::now() + T;
        loop {
            assert!(Instant::now() < end, "thread {worker}, schedule {i}: no run started with the words");
            match c.next_event(Duration::from_millis(50)).unwrap() {
                Some(ServerMessage::Event { change: Change::RunChanged { run }, .. }) if run.task == t.id && run.status == RunStatus::Running => running = true,
                Some(ServerMessage::Event { change: Change::TaskUpdated { task }, .. }) if task.id == t.id && running => {
                    assert!(task.status == TaskStatus::Working || task.status == TaskStatus::Done, "thread {worker}, schedule {i}: {:?}", task.status);
                    if task.status == TaskStatus::Working {
                        break;
                    }
                    panic!("thread {worker}, schedule {i}: the thread said Done while the run its words started was going");
                }
                Some(ServerMessage::Event { change: Change::PartChanged { part }, .. }) if part.task == t.id && running && matches!(&part.body, PartBody::Person { text } if *text == words) => break,
                _ => {}
            }
        }
    }
    let mut c2 = client(d);
    until("the last run to end", || settled(&transcript(&mut c2, &t.id), rounds + 1));
    let tr = transcript(&mut c2, &t.id);
    assert_eq!(tr.task.status, TaskStatus::Done);
    assert!(tr.queued.is_empty());
    let mine = user_lines(record).iter().filter(|l| l.starts_with(&format!("First {worker} ")) || l.starts_with(&format!("Again {worker} "))).count();
    assert_eq!(mine, rounds + 1, "thread {worker}: each follow-up reached a CLI once");
    (started, queued)
}

/// Item 4: a thread that starts two kittens and ends its turn says Waiting once and never Done meanwhile (a Done posted "Done: Both
/// subagents are running…" before), so no "Done" notification can come of it.
#[test]
fn a_thread_that_starts_two_kittens_and_ends_its_turn_is_waiting_once_and_never_done() {
    let (d, _record) = rig("sends-waiting-once", &[]);
    let mut c = client(&d);
    let words = "Split it [fake:delegate] mcp neko start_subagent {\"title\":\"A\",\"prompt\":\"look [fake:long:3]\"} ; mcp neko start_subagent {\"title\":\"B\",\"prompt\":\"look [fake:long:3]\"}";
    let t = create(&mut c, words);
    let mut seen: Vec<TaskStatus> = Vec::new();
    let end = Instant::now() + T;
    // Until the kittens' reports wake it (it works again after Waiting).
    loop {
        assert!(Instant::now() < end, "the thread did not rest and wake: {seen:?}");
        if let Some(ServerMessage::Event { change: Change::TaskUpdated { task }, .. }) = c.next_event(Duration::from_millis(50)).unwrap()
            && task.id == t.id
            && seen.last() != Some(&task.status)
        {
            seen.push(task.status);
            if seen.contains(&TaskStatus::Waiting) && task.status == TaskStatus::Working {
                break;
            }
        }
    }
    let before_wake = &seen[..seen.len() - 1];
    assert_eq!(before_wake.iter().filter(|s| **s == TaskStatus::Waiting).count(), 1, "{seen:?}");
    assert!(!before_wake.contains(&TaskStatus::Done), "never Done while its kittens work: {seen:?}");
    let mut c2 = client(&d);
    until("the wake run to end", || transcript(&mut c2, &t.id).task.status == TaskStatus::Done);
}

/// Item 3: reports are settled when the model reads them. A wake run that ends on the usage limit before any model call leaves both
/// reports waiting (no note in the transcript), and the person's next follow-up carries them in its first message.
#[test]
fn a_wake_that_hits_the_usage_limit_keeps_its_reports_and_the_next_follow_up_carries_both() {
    let (d, record) = rig("sends-wake-limit", &[("NEKO_FAKE_ON_WAKE", "usage-limit")]);
    let mut c = client(&d);
    let words = "Split it [fake:delegate] mcp neko start_subagent {\"title\":\"A\",\"prompt\":\"look [fake:long:2]\"} ; mcp neko start_subagent {\"title\":\"B\",\"prompt\":\"look [fake:long:2]\"}";
    let t = create(&mut c, words);
    until("the wake run to fail on the limit", || {
        let tr = transcript(&mut c, &t.id);
        tr.runs.len() == 2 && tr.task.status == TaskStatus::Failed
    });
    let wake_line = user_lines(&record).into_iter().find(|w| w.starts_with("<neko-wake")).expect("a wake run was told the reports");
    assert!(wake_line.contains("id=\"1\"") && wake_line.contains("id=\"2\""), "one wake for both: {wake_line}");
    let tr = transcript(&mut c, &t.id);
    assert!(!tr.parts.iter().any(|p| matches!(p.body, PartBody::Wake { .. })), "not read, so no note says they were");
    // Nothing wakes it into the same failure again.
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(transcript(&mut c, &t.id).runs.len(), 2);
    assert!(matches!(follow_up(&mut c, &t.id, "Carry on [fake:plain]", None), Reply::Sent { fate: SendFate::Started { .. } }));
    until("the follow-up's run to end", || settled(&transcript(&mut c, &t.id), 3));
    let first = user_lines(&record).into_iter().find(|w| w.starts_with("Carry on")).expect("the follow-up reached the CLI");
    assert!(first.contains("<neko-wake kind=\"kitten\" id=\"1\"") && first.contains("<neko-wake kind=\"kitten\" id=\"2\""), "its first message carries both reports: {first}");
    let tr = transcript(&mut c, &t.id);
    let notes: Vec<&Part> = tr.parts.iter().filter(|p| matches!(p.body, PartBody::Wake { .. })).collect();
    assert_eq!(notes.len(), 2, "read now, each has its note");
    assert!(notes.iter().all(|p| p.run.as_ref() == Some(&tr.runs[2].id)), "in the run that read them");
    assert_eq!(tr.task.status, TaskStatus::Done);
}

/// Item 5: a steer the agent never read comes back. After a run that ended well it is queued and starts the next run; after a stop it
/// is held as "Not read" (Send sends it).
#[test]
fn a_steer_the_agent_never_read_comes_back_queued_after_done_and_held_after_a_stop() {
    let (d, record) = rig("sends-unread", &[]);
    let mut c = client(&d);
    let t = create(&mut c, "Work [fake:work:3:step=200:once]");
    until("the first step", || agent_words(&transcript(&mut c, &t.id)).contains("Step 1"));
    assert!(matches!(follow_up(&mut c, &t.id, "First steer", Some(SendMode::Steer)), Reply::Sent { fate: SendFate::Steered { .. } }));
    until("the first steer to be read", || agent_words(&transcript(&mut c, &t.id)).contains("Reading your message: First steer"));
    assert!(matches!(follow_up(&mut c, &t.id, "Second steer [fake:plain]", Some(SendMode::Steer)), Reply::Sent { fate: SendFate::Steered { .. } }));
    let mut came_back = false;
    let end = Instant::now() + T;
    while !came_back {
        assert!(Instant::now() < end, "the unread steer did not come back");
        if let Some(ServerMessage::Event { change: Change::QueueChanged { task, queued }, .. }) = c.next_event(Duration::from_millis(50)).unwrap()
            && task == t.id
        {
            came_back = queued.iter().any(|q| q.words == "Second steer [fake:plain]" && q.kind == QueuedKind::Queued);
        }
    }
    until("the next run to take it and end", || settled(&transcript(&mut c, &t.id), 2));
    let tr = transcript(&mut c, &t.id);
    assert_eq!((tr.runs[0].status, tr.runs[1].status, tr.task.status), (RunStatus::Done, RunStatus::Done, TaskStatus::Done));
    assert!(tr.queued.is_empty());
    assert!(tr.parts.iter().any(|p| p.run.as_ref() == Some(&tr.runs[1].id) && matches!(&p.body, PartBody::Person { text } if text == "Second steer [fake:plain]")), "it opens the next run");
    assert_eq!(tr.parts.iter().filter(|p| matches!(&p.body, PartBody::Person { text } if text.starts_with("Second steer"))).count(), 1, "and stands once");
    assert_eq!(argvs(&record).len(), 2);
    assert_eq!(user_lines(&record).iter().filter(|w| *w == "Second steer [fake:plain]").count(), 2, "written to the first CLI (unread), then the next run's");

    // After a stop it is held, not sent.
    let s = create(&mut c, "Work [fake:work:30:step=200:once]");
    until("the first step", || agent_words(&transcript(&mut c, &s.id)).contains("Step 1"));
    assert!(matches!(follow_up(&mut c, &s.id, "Read me", Some(SendMode::Steer)), Reply::Sent { fate: SendFate::Steered { .. } }));
    until("it to be read", || agent_words(&transcript(&mut c, &s.id)).contains("Reading your message: Read me"));
    assert!(matches!(follow_up(&mut c, &s.id, "Never read", Some(SendMode::Steer)), Reply::Sent { fate: SendFate::Steered { .. } }));
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(c.request(Request::StopTask { task: s.id.clone() }).unwrap(), Reply::Ok);
    until("the stop", || settled(&transcript(&mut c, &s.id), 1));
    std::thread::sleep(Duration::from_millis(500));
    let tr = transcript(&mut c, &s.id);
    assert_eq!(tr.task.status, TaskStatus::Stopped);
    assert_eq!(tr.queued.iter().map(|q| (q.words.as_str(), q.kind)).collect::<Vec<_>>(), [("Never read", QueuedKind::Unread)], "held as Not read");
    assert_eq!(tr.runs.len(), 1, "nothing was sent that the person did not ask for");
    // Send sends it.
    let id = tr.queued[0].id.clone();
    assert_eq!(c.request(Request::SendQueuedNow { task: s.id.clone(), queued: id }).unwrap(), Reply::Ok);
    until("it to start a run and end", || settled(&transcript(&mut c, &s.id), 2));
}

/// Item 6: a conversation Claude Code no longer has. The resume fails before the CLI's start; a new session starts at once, told in
/// short what was said, with a quiet line in the transcript; the run after resumes the new session, never the lost one.
#[test]
fn a_lost_session_starts_fresh_with_a_summary_and_the_next_run_resumes_the_new_one() {
    let (d, record) = rig("sends-lost-session", &[]);
    let mut c = client(&d);
    let t = create(&mut c, "Name the cats miso and tofu [fake:plain]");
    until("the first run", || settled(&transcript(&mut c, &t.id), 1));
    let lost = transcript(&mut c, &t.id).runs[0].session.clone().expect("the first run's CLI said its session");
    assert!(matches!(follow_up(&mut c, &t.id, "And again [fake:no-session]", None), Reply::Sent { fate: SendFate::Started { .. } }));
    until("the second run", || settled(&transcript(&mut c, &t.id), 2));
    let tr = transcript(&mut c, &t.id);
    assert_eq!((tr.runs[1].status, tr.task.status), (RunStatus::Done, TaskStatus::Done), "the run went on in a new session");
    let fresh = tr.runs[1].session.clone().expect("the new session, as its CLI said it");
    assert_ne!(fresh, lost);
    assert!(tr.parts.iter().any(|p| matches!(&p.body, PartBody::Notice { tone: Tone::Info, text, .. } if text == "Started a new Claude Code session")), "one quiet line says so");
    let a = argvs(&record);
    assert_eq!(a.len(), 3, "the first run, the resume that failed, the new session");
    assert_eq!((resumed(&a[1]), resumed(&a[2])), (Some(lost.as_str()), None));
    let told = user_lines(&record);
    let seeded = &told[2];
    assert!(seeded.contains("<neko-earlier>") && seeded.contains("Name the cats miso and tofu") && seeded.ends_with("And again [fake:no-session]"), "the new session is told what was said: {seeded}");
    // The next run resumes the new session.
    assert!(matches!(follow_up(&mut c, &t.id, "Third [fake:plain]", None), Reply::Sent { fate: SendFate::Started { .. } }));
    until("the third run", || settled(&transcript(&mut c, &t.id), 3));
    let a = argvs(&record);
    assert_eq!(resumed(&a[3]), Some(fresh.as_str()), "the new session, not the lost one");
}
