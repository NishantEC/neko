//! A busy provider in the app (docs/knowledge/transcript.md, "When the provider is busy"): the live line while Claude Code tries again,
//! the card with its two buttons, Needs you's Try again, and, against a real daemon with the fake CLI, both buttons pressed.
//!
//! The daemon test needs `NEKO_DAEMON_BIN` (scripts/check.sh builds it and sets it) and is the one test here that starts a daemon.

mod support;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use neko_app::state::{App, Daemon};
use neko_protocol::{FailureKind, Need, NeedsItem, PartBody, RunStatus, TaskStatus};
use rune::Runtime;
use support::*;

fn scene(name: &str) -> fn(&mut App) {
    scenes().iter().find(|s| s.0 == name).unwrap().1
}

fn texts(rt: &Runtime<App>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|e| e.text.clone()).collect()
}

fn has_key(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key))
}

fn named(rt: &Runtime<App>, suffix: &str) -> Option<rune::ElementInfo> {
    rt.elements().into_iter().find(|e| e.key.as_deref().is_some_and(|k| k.starts_with("busy-card-") && k.ends_with(suffix)))
}

#[test]
fn the_live_line_says_the_provider_is_busy_and_which_try() {
    let rt = runtime((1200.0, 800.0), false, scene("task-busy-retrying"));
    let live = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("run-run_1-working")).expect("the live line");
    assert_eq!(live.label.as_deref(), Some("Anthropic is busy, trying again, try 3"));
    assert!(texts(&rt).iter().any(|t| t == "Anthropic is busy \u{b7} trying again (3rd try)"), "{:?}", texts(&rt));
    // Once the retries are over the line is the ordinary one again.
    let mut rt = rt;
    rt.update(|s, _| s.books.get_mut(&s.open.clone().unwrap()).unwrap().retry = None);
    settle(&mut rt);
    assert!(!texts(&rt).iter().any(|t| t.contains("Anthropic is busy")));
}

#[test]
fn a_busy_end_is_a_quiet_card_with_two_ways_on_not_a_failed_run() {
    for (size, dark) in [((1200.0, 800.0), false), ((1200.0, 800.0), true), ((760.0, 560.0), false)] {
        let rt = runtime(size, dark, scene("task-busy"));
        let t = texts(&rt);
        assert!(t.iter().any(|x| x == "Anthropic is busy right now"), "{t:?}");
        assert!(t.iter().any(|x| x == "Tried 6 times over 41 s."), "{t:?}");
        assert_eq!(named(&rt, "-again").and_then(|e| e.label.clone()).as_deref(), Some("Try again"));
        assert_eq!(named(&rt, "-other").and_then(|e| e.label.clone()).as_deref(), Some("Try again with Sonnet"), "the run was Opus");
        assert!(!t.iter().any(|x| x.contains("could not finish") || x.contains("stopped unexpectedly")), "no generic failure: {t:?}");
        // The card says it: the run's own closing "Failed" line is not repeated under it, and the header and the row say the same, as
        // the daemon derives them (a failure to act on is the thread's Needs you item).
        assert!(!has_key(&rt, "run-run_1"), "no closing line under the card");
        assert!(!t.iter().any(|x| x == "Failed \u{b7} Anthropic is busy right now."), "{t:?}");
        let state = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("band-state")).expect("the header's state");
        assert_eq!(state.label.as_deref(), Some("Needs you \u{b7} Anthropic is busy right now"));
    }
}

#[test]
fn the_other_model_is_opus_unless_the_run_was_opus() {
    let mut rt = runtime((1200.0, 800.0), false, scene("task-busy"));
    rt.update(|s, _| {
        let id = s.open.clone().unwrap();
        for p in &mut s.books.get_mut(&id).unwrap().parts {
            if let PartBody::Notice { busy: Some(b), .. } = &mut p.body {
                b.model = Some("claude-sonnet-5-5".into());
            }
        }
    });
    settle(&mut rt);
    assert_eq!(named(&rt, "-other").and_then(|e| e.label.clone()).as_deref(), Some("Try again with Opus"));
}

#[test]
fn an_older_card_has_no_buttons_once_the_thread_has_moved_on() {
    let mut rt = runtime((1200.0, 800.0), false, scene("task-busy"));
    rt.update(|s, _| {
        let id = s.open.clone().unwrap();
        s.tasks.iter_mut().find(|t| t.id == id).unwrap().status = TaskStatus::Done;
    });
    settle(&mut rt);
    assert!(texts(&rt).iter().any(|x| x == "Anthropic was busy"));
    assert!(named(&rt, "-again").is_none() && named(&rt, "-other").is_none());
}

#[test]
fn needs_you_offers_try_again_for_a_busy_failure() {
    let mut rt = runtime((1200.0, 800.0), false, scene("needs-you"));
    rt.update(|s, _| {
        let base = s.needs.iter().find(|i| matches!(i.need, Need::Failure { .. })).cloned().expect("a failure in the scene");
        let item = NeedsItem { id: "failure:busy".into(), need: Need::Failure { failure: FailureKind::Busy, text: "Anthropic is busy right now.".into(), next: Some("Try again in a moment, or with another model.".into()), command: None }, ..base };
        s.needs.push(item);
        s.open = None;
        s.needs_open = true;
    });
    settle(&mut rt);
    let key = format!("{}-retry", neko_app::state::need_key("failure:busy"));
    let b = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key.as_str())).expect("its button");
    assert_eq!(b.label.as_deref(), Some("Try again"));
}

struct Folder {
    dir: PathBuf,
    pids: Vec<i32>,
}

fn alive(pid: i32) -> bool {
    // SAFETY: signal 0 only asks whether the process exists.
    unsafe { libc::kill(pid, 0) == 0 }
}

impl Drop for Folder {
    fn drop(&mut self) {
        for &pid in &self.pids {
            if alive(pid) {
                // SAFETY: a daemon this test started, by the PID it wrote.
                unsafe { libc::kill(pid, libc::SIGKILL) };
            }
        }
        support::scratch::remove(&self.dir);
    }
}

fn until(rt: &mut Runtime<App>, what: &str, ok: impl Fn(&Runtime<App>) -> bool) {
    let end = Instant::now() + Duration::from_secs(30);
    while !ok(rt) {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
        rt.frame(0.0);
    }
    rt.frame(0.0);
}

#[test]
fn both_buttons_resume_the_thread_against_a_real_daemon() {
    let bin = PathBuf::from(std::env::var("NEKO_DAEMON_BIN").expect("set NEKO_DAEMON_BIN to a built neko-daemon (scripts/check.sh does)"));
    let fake = bin.with_file_name("neko-fake-claude");
    assert!(fake.is_file(), "build the fake CLI first ({} is missing)", fake.display());
    // SAFETY: set before any thread of this test reads the environment; this is the one test in this binary that starts a daemon.
    unsafe { std::env::set_var("NEKO_CLAUDE_BIN", &fake) };
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let mut folder = Folder { dir: std::env::temp_dir().join(format!("neko-busy-e2e-{}-{nanos}", std::process::id())), pids: Vec::new() };
    let dir: &Path = &folder.dir.clone();
    let home = dir.join("home");
    std::fs::create_dir_all(home.join(".claude")).unwrap();
    // SAFETY: as above.
    unsafe { std::env::set_var("HOME", &home) };

    let mut rt = runtime((1200.0, 800.0), false, |_| {});
    let conn = neko_app::link::Conn::start(dir.to_path_buf(), Some(bin), || {});
    rt.update(move |s, _| {
        s.front = false;
        s.daemon = Daemon::Starting;
        s.conn = Some(conn);
    });
    until(&mut rt, "the app to connect", |rt| rt.state.daemon == Daemon::Connected && rt.state.needs_loaded);
    folder.pids.extend(neko_protocol::client::find(dir).ok().map(|(i, _)| i.pid as i32));

    // A thread whose provider is busy: it ends in the card, and waits in Needs you as a busy failure.
    let words = "Summarise the notes [fake:busy:2:50]";
    rt.update(move |s, _| {
        s.go_new_thread();
        s.draft = rune::TextEdit::new(words);
        s.submit();
    });
    until(&mut rt, "the thread to be made", |rt| rt.state.creating.is_none() && rt.state.tasks.iter().any(|t| t.words == words));
    let task = rt.state.tasks.iter().find(|t| t.words == words).unwrap().id.clone();
    let t2 = task.clone();
    rt.update(move |s, _| s.open_task_id(&t2));
    until(&mut rt, "the busy end", |rt| rt.state.tasks.iter().any(|t| t.id == task && t.status == TaskStatus::Failed) && named(rt, "-again").is_some());
    // The list is derived a moment after the card arrives (at most a second later).
    until(&mut rt, "its Needs you item", |rt| rt.state.needs.iter().any(|i| i.task == task && matches!(i.need, Need::Failure { failure: FailureKind::Busy, .. })));

    // Try again: the same thread, a second run, done; nothing waits.
    let key = named(&rt, "-again").unwrap().key.clone().unwrap();
    click(&mut rt, &key);
    until(&mut rt, "the second run", |rt| rt.state.tasks.iter().any(|t| t.id == task && t.status == TaskStatus::Done) && rt.state.books[&task].runs.len() == 2);
    until(&mut rt, "its Needs you item to go", |rt| rt.state.needs.iter().all(|i| i.task != task));
    assert!(rt.state.books[&task].runs.iter().all(|r| r.status != RunStatus::Running));

    // The other model: busy again (the fake runs as no Opus, so the other one is Opus), then Try again with Opus sets the thread's model chip and runs on it.
    let words2 = "Summarise the notes again [fake:busy:1:20]";
    let t3 = task.clone();
    rt.update(move |s, _| {
        s.replies.insert(t3.clone(), rune::TextEdit::new(words2));
        s.send_words(None);
    });
    until(&mut rt, "the second busy end", |rt| rt.state.tasks.iter().any(|t| t.id == task && t.status == TaskStatus::Failed) && rt.state.books[&task].runs.len() == 3);
    until(&mut rt, "the new card", |rt| named(rt, "-other").is_some());
    let key = named(&rt, "-other").unwrap().key.clone().unwrap();
    click(&mut rt, &key);
    until(&mut rt, "the run on Opus", |rt| rt.state.tasks.iter().any(|t| t.id == task && t.status == TaskStatus::Done) && rt.state.books[&task].runs.len() == 4);
    let t = rt.state.tasks.iter().find(|t| t.id == task).unwrap();
    assert_eq!(t.choices.model.as_deref(), Some("opus"), "the chip is the thread's now");
    assert_eq!(rt.state.books[&task].runs[3].model.as_deref(), Some("claude-opus-5-5"));

    rt.update(|s, _| s.conn = None);
    for &pid in &folder.pids {
        // SAFETY: the daemon this test started, by its PID.
        unsafe { libc::kill(pid, libc::SIGTERM) };
        let end = Instant::now() + Duration::from_secs(10);
        while alive(pid) && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!alive(pid), "the daemon stopped cleanly");
    }
}

/// A failed run whose notice already says why (a usage limit, not signed in) does not say it again in a red closing line.
#[test]
fn a_failure_with_its_own_card_is_not_said_again_under_it() {
    for dark in [false, true] {
        let rt = runtime((1200.0, 800.0), dark, scene("task-failed"));
        let t = texts(&rt);
        assert!(t.iter().any(|x| x == "Claude Code has reached its usage limit."), "the card says it: {t:?}");
        let said = t.iter().filter(|x| x.contains("usage limit")).count();
        assert_eq!(said, 1, "the reason is drawn once in the thread: {t:?}");
    }
}
