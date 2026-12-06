//! Snooze and "Settle threads a day after they're done" in the real daemon, with the fake CLI as `claude` (docs/knowledge/threads.md):
//! the four times, the debug clock bringing a thread back, an early wake, Needs you without the thread while it sleeps, and the
//! setting. The zone is fixed with `TZ=UTC`; daylight saving is held by `neko-protocol`'s `snooze` tests. Every wait has a deadline.

mod support;
use std::time::{Duration, Instant};

use neko_protocol::client::Client;
use neko_protocol::snooze::SnoozeUntil;
use neko_protocol::*;
use support::*;

const T: Duration = Duration::from_secs(30);
const HOUR_MS: i64 = 3_600_000;

fn daemon(name: &str) -> Daemon {
    Daemon::start_with(temp_dir(name), &[("NEKO_DEBUG_CLOCK", "1"), ("TZ", "UTC")])
}

fn screen(d: &Daemon) -> Client {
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

fn heard(c: &mut Client, id: &TaskId, what: &str, mut done: impl FnMut(&Task) -> bool) -> Task {
    let end = Instant::now() + T;
    loop {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        if let Some(ServerMessage::Event { change: Change::TaskUpdated { task }, .. }) = c.next_event(Duration::from_millis(200)).unwrap()
            && task.id == *id
            && done(&task)
        {
            return task;
        }
    }
}

fn finished(c: &mut Client, words: &str) -> Task {
    let t = create(c, words);
    heard(c, &t.id, "it to finish", |t| t.status == TaskStatus::Done)
}

fn put(c: &mut Client, r: Request) -> Task {
    match c.request(r).unwrap() {
        Reply::Task { task } => task,
        r => panic!("expected a task: {r:?}"),
    }
}

fn get(c: &mut Client, id: &TaskId) -> Task {
    put(c, Request::GetTask { task: id.clone() })
}

fn snooze(c: &mut Client, id: &TaskId, until: Option<SnoozeUntil>) -> Task {
    put(c, Request::SnoozeTask { task: id.clone(), until })
}

fn clock(c: &mut Client, ms: i64) {
    assert_eq!(c.request(Request::DebugClock { offset_ms: Some(ms) }).unwrap(), Reply::Ok);
}

fn code(r: Reply) -> Option<ErrorCode> {
    match r {
        Reply::Error { code, .. } => Some(code),
        _ => None,
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64
}

#[test]
fn the_four_times_are_worked_out_by_the_daemon_and_a_time_that_has_passed_is_refused() {
    let d = daemon("snooze-times");
    let mut c = screen(&d);
    let t = finished(&mut c, "Fix the build [fake:plain]");
    let before = now_ms();
    let at = snooze(&mut c, &t.id, Some(SnoozeUntil::LaterToday)).snoozed_until_ms.unwrap();
    assert!((before + 3 * HOUR_MS..=now_ms() + 3 * HOUR_MS).contains(&at), "three hours from now");
    for (until, hour_utc, within_days) in [(SnoozeUntil::TomorrowMorning, 9, 2), (SnoozeUntil::NextWeek, 9, 8), (SnoozeUntil::On { days_ahead: 2, at: "07:30".into() }, 7, 3)] {
        let at = snooze(&mut c, &t.id, Some(until.clone())).snoozed_until_ms.unwrap();
        assert_eq!(at.div_euclid(1000).rem_euclid(86_400) / 3600, hour_utc, "{until:?}");
        assert!(at > before && at < before + within_days * 24 * HOUR_MS + 24 * HOUR_MS, "{until:?}");
    }
    assert_eq!(code(c.request(Request::SnoozeTask { task: t.id.clone(), until: Some(SnoozeUntil::On { days_ahead: 0, at: "00:00".into() }) }).unwrap()), Some(ErrorCode::InvalidWords), "midnight has passed");
    assert_eq!(code(c.request(Request::SnoozeTask { task: t.id.clone(), until: Some(SnoozeUntil::On { days_ahead: 1, at: "soon".into() }) }).unwrap()), Some(ErrorCode::InvalidWords));
    assert_eq!(code(c.request(Request::SnoozeTask { task: TaskId("task_nope".into()), until: None }).unwrap()), Some(ErrorCode::NotFound));
    // Unsnoozing, and asking again for what already is, change nothing else.
    assert!(!snooze(&mut c, &t.id, None).snoozed());
    assert!(!snooze(&mut c, &t.id, None).snoozed());
}

#[test]
fn a_thread_that_works_is_not_snoozed() {
    let d = daemon("snooze-working");
    let mut c = screen(&d);
    let t = create(&mut c, "Take your time [fake:slow]");
    heard(&mut c, &t.id, "it to work", |t| t.thread_status == ThreadStatus::Working);
    assert_eq!(code(c.request(Request::SnoozeTask { task: t.id.clone(), until: Some(SnoozeUntil::LaterToday) }).unwrap()), Some(ErrorCode::Refused));
    assert_eq!(c.request(Request::StopTask { task: t.id.clone() }).unwrap(), Reply::Ok);
}

#[test]
fn the_clock_moving_brings_a_snoozed_thread_back_unread_and_every_screen_hears_it() {
    let d = daemon("snooze-clock");
    let mut c = screen(&d);
    let mut other = screen(&d);
    let t = finished(&mut c, "Fix the build [fake:plain]");
    put(&mut c, Request::MarkRead { task: t.id.clone() });
    let s = snooze(&mut c, &t.id, Some(SnoozeUntil::LaterToday));
    assert!(s.snoozed() && !s.unread());
    heard(&mut other, &t.id, "the snooze", |t| t.snoozed());
    clock(&mut c, 2 * HOUR_MS);
    std::thread::sleep(Duration::from_millis(600));
    assert!(get(&mut c, &t.id).snoozed(), "two hours is not three");
    clock(&mut c, 4 * HOUR_MS);
    let back = heard(&mut other, &t.id, "its time", |t| !t.snoozed());
    assert!(back.back_from_snooze && back.unread(), "back unread, with the mark");
    // Opening it clears the mark.
    let read = put(&mut c, Request::MarkRead { task: t.id.clone() });
    assert!(!read.back_from_snooze && !read.unread());
}

#[test]
fn a_message_wakes_a_snoozed_thread_early_and_a_snoozed_request_is_not_needs_you() {
    let d = daemon("snooze-early");
    let mut c = screen(&d);
    let ask = create(&mut c, "Run the tests [fake:permission]");
    heard(&mut c, &ask.id, "the request", |t| t.status == TaskStatus::NeedsYou);
    let items = |c: &mut Client| match c.request(Request::ListNeeds).unwrap() {
        Reply::Needs { items } => items,
        r => panic!("{r:?}"),
    };
    let until = |c: &mut Client, what: &str, n: usize| {
        let end = Instant::now() + T;
        while items(c).len() != n {
            assert!(Instant::now() < end, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    until(&mut c, "the request to be listed", 1);
    let s = snooze(&mut c, &ask.id, Some(SnoozeUntil::TomorrowMorning));
    assert!(s.snoozed() && !s.needs_you);
    until(&mut c, "the snoozed request to leave Needs you", 0);
    // Unsnoozing brings it back to Needs you.
    snooze(&mut c, &ask.id, None);
    until(&mut c, "the request to be the person's again", 1);

    let t = finished(&mut c, "Fix the build [fake:plain]");
    snooze(&mut c, &t.id, Some(SnoozeUntil::NextWeek));
    let Reply::Sent { .. } = c.request(Request::FollowUp { task: t.id.clone(), words: "And the tests [fake:plain]".into(), answering: None, mode: None }).unwrap() else { panic!("follow-up") };
    let woken = heard(&mut c, &t.id, "the message to wake it", |t| !t.snoozed());
    assert!(woken.back_from_snooze, "woken early, with the mark");
}

#[test]
fn settling_a_day_after_done_is_off_until_asked_and_leaves_what_waits() {
    let d = daemon("settle-day");
    let mut c = screen(&d);
    let ok = finished(&mut c, "Quiet [fake:plain]");
    let unread = finished(&mut c, "Not opened [fake:plain]");
    let pinned = finished(&mut c, "Pinned [fake:plain]");
    let asking = create(&mut c, "Run the tests [fake:permission]");
    heard(&mut c, &asking.id, "the request", |t| t.status == TaskStatus::NeedsYou);
    for id in [&ok.id, &pinned.id] {
        put(&mut c, Request::MarkRead { task: id.clone() });
    }
    put(&mut c, Request::PinTask { task: pinned.id.clone(), pinned: true });
    // Off by default: two days on, nothing is settled.
    clock(&mut c, 2 * 24 * HOUR_MS);
    std::thread::sleep(Duration::from_millis(600));
    assert!(!get(&mut c, &ok.id).settled, "off by default");
    let Reply::Runtimes { mut settings, .. } = c.request(Request::ListRuntimes).unwrap() else { panic!("runtimes") };
    assert!(!settings.settle_after_done);
    settings.settle_after_done = true;
    assert!(matches!(c.request(Request::SetSettings { settings }).unwrap(), Reply::Settings { .. }));
    heard(&mut c, &ok.id, "the day after rule to settle it", |t| t.settled);
    std::thread::sleep(Duration::from_millis(400));
    assert!(!get(&mut c, &unread.id).settled, "unread: the person has not seen it");
    assert!(!get(&mut c, &pinned.id).settled, "pinned");
    let a = get(&mut c, &asking.id);
    assert!(!a.settled && a.needs_you, "a request waits");
}

fn git(dir: &std::path::Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git").arg("-C").arg(dir).args(args).env("GIT_TERMINAL_PROMPT", "0").output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

/// A thread in the project that makes one commit on its own branch, finished.
fn committing_thread(c: &mut Client, workspace: &str, commits: usize) -> Task {
    let words = format!("Write a changelog [fake:commit:{commits}]");
    let t = match c.request(Request::CreateTask { crew: None, words, workspace: Some(workspace.to_owned()), in_folder: false, from_branch: None, choices: Default::default() }).unwrap() {
        Reply::Task { task } => task,
        r => panic!("create: {r:?}"),
    };
    heard(c, &t.id, "it to finish", |t| t.status == TaskStatus::Done)
}

#[test]
fn settling_a_day_after_done_never_settles_a_thread_whose_own_copy_has_unlanded_work() {
    let root = temp_dir("settle-unlanded").canonicalize().unwrap();
    let repo = root.join("acme-api");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("README.md"), "# Acme\n").unwrap();
    git(&repo, &["add", "-A"]);
    git(&repo, &["-c", "user.name=Asha", "-c", "user.email=asha@example.com", "-c", "commit.gpgsign=false", "commit", "-q", "-m", "first"]);
    let d = daemon("settle-unlanded");
    let mut c = screen(&d);
    let Reply::Workspace { workspace, .. } = c.request(Request::AddWorkspace { folder: repo.to_string_lossy().into_owned() }).unwrap() else { panic!("add") };
    let unlanded = committing_thread(&mut c, &workspace.id, 2);
    let landed = committing_thread(&mut c, &workspace.id, 1);
    // One is landed in main (a squash); the other's commit is still only on its own branch.
    assert_eq!(c.request(Request::Land { task: landed.id.clone(), how: LandHow::Squash, confirmed: true }).unwrap(), Reply::Ok);
    for id in [&unlanded.id, &landed.id] {
        put(&mut c, Request::MarkRead { task: id.clone() });
    }
    let Reply::Runtimes { mut settings, .. } = c.request(Request::ListRuntimes).unwrap() else { panic!("runtimes") };
    settings.settle_after_done = true;
    assert!(matches!(c.request(Request::SetSettings { settings }).unwrap(), Reply::Settings { .. }));
    clock(&mut c, 2 * 24 * HOUR_MS);
    heard(&mut c, &landed.id, "the landed thread to settle", |t| t.settled);
    std::thread::sleep(Duration::from_millis(800));
    assert!(!get(&mut c, &unlanded.id).settled, "work that has not landed keeps the thread where the person will see it");
    // Landing it lets the next look settle it.
    assert_eq!(c.request(Request::Land { task: unlanded.id.clone(), how: LandHow::Squash, confirmed: true }).unwrap(), Reply::Ok);
    put(&mut c, Request::MarkRead { task: unlanded.id.clone() });
    clock(&mut c, 3 * 24 * HOUR_MS);
    heard(&mut c, &unlanded.id, "the thread to settle once it landed", |t| t.settled);
    let _ = std::fs::remove_dir_all(root);
}
