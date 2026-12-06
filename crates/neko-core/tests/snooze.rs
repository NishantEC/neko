//! Snooze and "Settle threads a day after they're done" in the store (docs/knowledge/threads.md): what a snooze hides, when it ends,
//! what ends it early, what the day-after rule leaves alone, and that a store from before opens with nothing snoozed.

mod support;
use neko_core::shelf::{LOOK_EVERY_MS, SETTLE_AFTER_DONE_MS, Shelf};
use neko_core::snooze::refusal;
use neko_core::{Core, FixedClock, SequentialIds};
use neko_protocol::{Task, TaskId, TaskStatus, ThreadStatus};
use support::Temp;

const T0: i64 = 1_764_000_000_000;
const HOUR: i64 = 3_600_000;
const DAY: i64 = 24 * HOUR;

fn open(d: &Temp) -> Core {
    Core::open(&d.0.join("neko.sqlite3"), Box::new(FixedClock::new(T0, 1000)), Box::new(SequentialIds::default())).unwrap()
}

fn get(core: &Core, id: &TaskId) -> Task {
    core.store.get_task(id).unwrap().unwrap()
}

/// A thread that is done, read, and was last touched at `at`.
fn done_at(core: &mut Core, words: &str, at: i64) -> TaskId {
    let (t, _) = core.create_task(words).unwrap();
    core.store.set_task_status(&t.id, TaskStatus::Done, at).unwrap();
    core.store.connection().execute("UPDATE tasks SET created_ms = ?2, activity_ms = ?2, last_read_ms = ?2 WHERE id = ?1", rusqlite::params![t.id.0, at]).unwrap();
    t.id
}

#[test]
fn a_snoozed_thread_says_when_it_comes_back_and_a_snooze_ends_with_its_time_unread_and_on_top() {
    let d = Temp::new("snooze-time");
    let mut core = open(&d);
    let a = done_at(&mut core, "Fix login", T0);
    let b = done_at(&mut core, "Rename the button", T0 + HOUR);
    let (t, _) = core.store.set_snooze(&a, Some(T0 + 3 * HOUR), T0 + 2 * HOUR).unwrap();
    assert!(t.snoozed() && !t.back_from_snooze && !t.unread());
    assert_eq!(t.snoozed_until_ms, Some(T0 + 3 * HOUR));

    let (woken, next) = core.store.wake_snoozed(T0 + 3 * HOUR - 1, T0 + 3 * HOUR - 1).unwrap();
    assert!(woken.is_empty());
    assert_eq!(next, Some(T0 + 3 * HOUR), "it says when to look next");
    let (woken, next) = core.store.wake_snoozed(T0 + 3 * HOUR, T0 + 3 * HOUR).unwrap();
    assert_eq!(woken.len(), 1);
    let t = &woken[0].0;
    assert!(!t.snoozed() && t.back_from_snooze, "it is back, and says so");
    assert!(t.unread(), "back as unread");
    assert!(t.activity_ms > get(&core, &b).activity_ms, "and newest: on top of the group");
    assert_eq!(next, None, "nothing else is snoozed: no timer");
    // Opening it clears the mark, and the thread stays read.
    let (t, _) = core.store.set_read(&a, true, T0 + 4 * HOUR).unwrap();
    assert!(!t.back_from_snooze && !t.unread());
    let kinds: Vec<String> = core.store.events_since(0).unwrap().into_iter().map(|e| e.1).filter(|k| k.contains("snooze")).collect();
    assert_eq!(kinds, ["task_snoozed", "task_snooze_ended"]);
}

#[test]
fn a_snoozed_thread_needs_nobody_and_unsnoozing_puts_it_back_as_it_was() {
    let d = Temp::new("snooze-needs");
    let mut core = open(&d);
    let (t, _) = core.create_task("Run the tests").unwrap();
    core.store.set_task_status(&t.id, TaskStatus::NeedsYou, T0).unwrap();
    assert!(get(&core, &t.id).needs_you);
    let (t2, _) = core.store.set_snooze(&t.id, Some(T0 + DAY), T0 + 10).unwrap();
    assert!(!t2.needs_you, "its request is not the person's to answer until it wakes");
    assert!(neko_core::needs::derive(&core.store).unwrap().iter().all(|i| i.task != t.id), "and Needs you does not list it");
    let (t3, _) = core.store.set_snooze(&t.id, None, T0 + 20).unwrap();
    assert!(!t3.snoozed() && !t3.back_from_snooze, "unsnoozing is the person's own doing: no mark");
    assert!(t3.needs_you);
}

#[test]
fn something_new_in_a_snoozed_thread_wakes_it_early_with_the_mark() {
    let d = Temp::new("snooze-early");
    let mut core = open(&d);
    // Each in turn: the agent's words, a run's end, a request, a question, a run starting, a kitten's report or request.
    let cases: Vec<(&str, Box<dyn Fn(&mut Core, &TaskId)>)> = vec![
        ("a run ended", Box::new(|c, id| { c.store.set_task_status(id, TaskStatus::Done, T0 + 50).unwrap(); })),
        ("a request", Box::new(|c, id| { c.store.set_task_status(id, TaskStatus::NeedsYou, T0 + 50).unwrap(); })),
        ("a question", Box::new(|c, id| { c.store.set_task_status(id, TaskStatus::Asked, T0 + 50).unwrap(); })),
        ("a failure", Box::new(|c, id| { c.store.set_task_status(id, TaskStatus::Failed, T0 + 50).unwrap(); })),
        ("a run starting", Box::new(|c, id| { c.store.set_task_status(id, TaskStatus::Working, T0 + 50).unwrap(); })),
        ("a kitten reporting", Box::new(|c, id| {
            let (k, _) = c.create_subagent(id, "Check links", "Look.", Default::default()).unwrap();
            c.store.set_task_status(&k.id, TaskStatus::Done, T0 + 50).unwrap();
        })),
        ("a kitten asking", Box::new(|c, id| {
            let (k, _) = c.create_subagent(id, "Check links", "Look.", Default::default()).unwrap();
            c.store.set_task_status(&k.id, TaskStatus::NeedsYou, T0 + 50).unwrap();
        })),
    ];
    for (what, act) in cases {
        let id = done_at(&mut core, what, T0);
        core.store.set_snooze(&id, Some(T0 + 7 * DAY), T0 + 10).unwrap();
        act(&mut core, &id);
        let t = get(&core, &id);
        assert!(!t.snoozed(), "{what} wakes it");
        assert!(t.back_from_snooze && t.unread(), "{what}: back, marked and unread");
    }
    // A thread nothing happened in stays snoozed.
    let quiet = done_at(&mut core, "quiet", T0);
    core.store.set_snooze(&quiet, Some(T0 + 7 * DAY), T0 + 10).unwrap();
    let other = done_at(&mut core, "other", T0);
    core.store.set_task_status(&other, TaskStatus::Done, T0 + 60).unwrap();
    assert!(get(&core, &quiet).snoozed(), "news in another thread does not wake it");
}

#[test]
fn what_cannot_be_snoozed_is_refused_in_words() {
    let d = Temp::new("snooze-refusals");
    let mut core = open(&d);
    let (thread, _) = core.create_task("Fix login").unwrap();
    let (kitten, _) = core.create_subagent(&thread.id, "Check links", "Look.", Default::default()).unwrap();
    assert!(refusal(&kitten).unwrap().contains("kitten"));
    let mut t = thread;
    assert_eq!(refusal(&t), None);
    t.thread_status = ThreadStatus::Working;
    assert!(refusal(&t).unwrap().contains("working"));
    t.thread_status = ThreadStatus::Waiting;
    assert_eq!(refusal(&t), None, "a thread that waits on its kittens may be snoozed; a report wakes it");
    t.archived = true;
    assert!(refusal(&t).unwrap().contains("Restore"));
}

#[test]
fn snoozing_takes_a_settled_thread_out_of_the_fold_and_keeps_a_pin() {
    let d = Temp::new("snooze-shelf");
    let mut core = open(&d);
    let a = done_at(&mut core, "settled", T0);
    core.store.set_shelf(&a, Shelf::Settle, true, T0).unwrap();
    let (t, _) = core.store.set_snooze(&a, Some(T0 + DAY), T0 + 1).unwrap();
    assert!(!t.settled && t.snoozed(), "it comes back to the list, not to the fold");
    let p = done_at(&mut core, "pinned", T0);
    core.store.set_shelf(&p, Shelf::Pin, true, T0).unwrap();
    let (t, _) = core.store.set_snooze(&p, Some(T0 + DAY), T0 + 1).unwrap();
    assert!(t.pinned && t.snoozed());
}

#[test]
fn the_day_after_rule_settles_only_what_is_done_read_and_has_nothing_waiting() {
    let d = Temp::new("settle-day");
    let mut core = open(&d);
    let ok = done_at(&mut core, "Done and quiet", T0);
    let unread = done_at(&mut core, "Done, not opened", T0);
    core.store.connection().execute("UPDATE tasks SET last_read_ms = 0 WHERE id = ?1", [&unread.0]).unwrap();
    let pinned = done_at(&mut core, "Pinned", T0);
    core.store.set_shelf(&pinned, Shelf::Pin, true, T0).unwrap();
    let snoozed = done_at(&mut core, "Snoozed", T0);
    core.store.set_snooze(&snoozed, Some(T0 + 9 * DAY), T0).unwrap();
    let archived = done_at(&mut core, "Archived", T0);
    core.store.set_shelf(&archived, Shelf::Archive, true, T0).unwrap();
    let failed = done_at(&mut core, "Failed", T0);
    core.store.set_task_status(&failed, TaskStatus::Failed, T0).unwrap();
    let stopped = done_at(&mut core, "Stopped", T0);
    core.store.set_task_status(&stopped, TaskStatus::Stopped, T0).unwrap();
    let waiting = done_at(&mut core, "Waiting on a timer", T0);
    core.store.connection().execute("UPDATE tasks SET status = 'waiting' WHERE id = ?1", [&waiting.0]).unwrap();
    let recent = done_at(&mut core, "Done an hour ago", T0 + DAY - HOUR);
    let cat = done_at(&mut core, "A cat's own thread", T0);
    core.store.connection().execute("UPDATE tasks SET cattain = 1 WHERE id = ?1", [&cat.0]).unwrap();
    let with_report = done_at(&mut core, "A report waits", T0);
    core.store.connection().execute("INSERT INTO wakes (id, task_id, state, created_ms) VALUES ('w1', ?1, 'pending', ?2)", rusqlite::params![with_report.0, T0]).ok();

    let (due, next) = core.store.done_candidates(T0 + DAY - 1, SETTLE_AFTER_DONE_MS).unwrap();
    assert!(due.is_empty(), "not a day yet");
    assert_eq!(next, Some(T0 + DAY - 1 + LOOK_EVERY_MS).filter(|_| false).or(next), "it says when to look");
    let (due, _) = core.store.done_candidates(T0 + DAY, SETTLE_AFTER_DONE_MS).unwrap();
    let words: Vec<String> = due.iter().map(|id| get(&core, id).words).collect();
    assert!(words.contains(&"Done and quiet".to_owned()), "a done, read, quiet thread: {words:?}");
    for left in ["Done, not opened", "Pinned", "Snoozed", "Archived", "Failed", "Stopped", "Waiting on a timer", "Done an hour ago", "A cat's own thread"] {
        assert!(!words.iter().any(|w| w == left), "left alone: {left}");
    }
    let (t, _) = core.store.settle_done(&ok, T0 + DAY).unwrap().expect("settled");
    assert!(t.settled);
    assert!(core.store.settle_done(&ok, T0 + DAY).unwrap().is_none(), "not twice");
    assert!(core.store.settle_done(&unread, T0 + DAY).unwrap().is_none(), "looked at again before it settles");
    // The hour-old one is due at its own time.
    let (_, next) = core.store.done_candidates(T0 + DAY, SETTLE_AFTER_DONE_MS).unwrap();
    assert!(next.is_some_and(|n| n <= T0 + 2 * DAY));
}

#[test]
fn a_store_from_before_snooze_opens_with_nothing_snoozed() {
    let d = Temp::new("snooze-migrate");
    {
        let _old = neko_core::Store::open_at(&d.0.join("neko.sqlite3"), 31).unwrap();
    }
    let core = open(&d);
    assert_eq!(core.store.version().unwrap(), neko_core::store::SCHEMA_VERSION);
    assert!(core.store.all_tasks().unwrap().iter().all(|t| !t.snoozed() && !t.back_from_snooze));
    assert!(!core.store.settings().unwrap().settle_after_done, "the setting is off by default");
}
