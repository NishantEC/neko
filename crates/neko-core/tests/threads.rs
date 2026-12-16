//! Threads in the core (docs/knowledge/threads.md): when a thread was last opened, what it last said, and what it is doing, derived
//! in one place. Time is handed in; nothing waits.

#[path = "../../../tests/support/scratch.rs"]
mod scratch;

use neko_core::conductor::{Out, RunBook, Who};
use neko_core::runtime::{Failure, Outcome};
use neko_core::store::SCHEMA_VERSION;
use neko_core::{Core, FixedClock, Place, SequentialIds, Store};
use neko_protocol::{Change, Pricing, TaskId, TaskStatus, ThreadStatus};

struct Gone(std::path::PathBuf);
impl Drop for Gone {
    fn drop(&mut self) {
        scratch::remove(&self.0);
    }
}

fn dir() -> Gone {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let d = std::env::temp_dir().join(format!("neko-threads-test-{}-{n}", std::process::id()));
    std::fs::create_dir_all(d.join("w")).unwrap();
    Gone(d)
}

fn open(d: &Gone) -> Core {
    { let path = d.0.join("neko.sqlite3"); neko_core::Store::open(&path).unwrap().seed_starter_cats(1_764_000_000_000).unwrap(); Core::open(&path, Box::new(FixedClock::new(1_764_000_000_000, 1000)), Box::new(SequentialIds::default())).unwrap() }
}

fn who() -> Who {
    Who { id: "claude".into(), name: "Claude Code".into(), sign_in: "claude auth login".into(), install: "install".into(), pricing: Pricing::ApiEquivalent }
}

fn begin(core: &mut Core, d: &Gone, task: &TaskId) -> RunBook {
    let place = Place { workdir: d.0.join("w").to_string_lossy().into_owned(), branch: None, base_commit: None, repo: None, plain: false };
    RunBook::begin(core, task, who(), place, neko_protocol::PermissionMode::Follow, None, None, None).unwrap().0
}

fn say(core: &mut Core, b: &mut RunBook, words: &str) -> Vec<Out> {
    use neko_core::runtime::AgentEvent;
    let now = core.now();
    let mut out = b.on(core, AgentEvent::TextDelta(words.into()), now).unwrap();
    let now = core.now();
    out.extend(b.on(core, AgentEvent::TextDone, now).unwrap());
    out
}

fn finish(core: &mut Core, b: &mut RunBook, o: Outcome) {
    let now = core.now();
    b.finish(core, o, None, now, false).unwrap();
}

fn task(core: &Core, id: &TaskId) -> neko_protocol::Task {
    core.store.get_task(id).unwrap().unwrap()
}

#[test]
fn a_task_the_person_made_is_read_at_birth() {
    let d = dir();
    let mut core = open(&d);
    let (t, _) = core.create_task("Rename the label").unwrap();
    assert!(!task(&core, &t.id).unread());
    assert_eq!(task(&core, &t.id).thread_status, ThreadStatus::Idle);
    assert!(!task(&core, &t.id).needs_you);
}

#[test]
fn the_agents_words_make_a_thread_unread_and_its_last_line_what_the_row_says() {
    let d = dir();
    let mut core = open(&d);
    let (t, _) = core.create_task("Fix the build").unwrap();
    let mut b = begin(&mut core, &d, &t.id);
    assert_eq!(task(&core, &t.id).thread_status, ThreadStatus::Working);
    assert!(!task(&core, &t.id).unread(), "starting a run is the person's own doing");
    let out = say(&mut core, &mut b, "Looking at it.\n\nRenamed the label in **three** places.");
    let t1 = task(&core, &t.id);
    assert_eq!(t1.latest_line, "Renamed the label in three places.");
    assert!(t1.unread());
    assert!(out.iter().any(|o| matches!(o, Out::Change(_, Change::TaskLine { line, .. }) if line == "Renamed the label in three places.")), "screens hear the new line");
    assert!(!out.iter().any(|o| matches!(o, Out::Change(_, Change::TaskUpdated { .. }))), "a line is a light change");
    finish(&mut core, &mut b, Outcome::Done);
    let t2 = task(&core, &t.id);
    assert_eq!((t2.status, t2.thread_status), (TaskStatus::Done, ThreadStatus::Idle));
    assert!(t2.unread(), "it finished while the person was elsewhere");
}

#[test]
fn opening_a_thread_reads_it_and_it_can_be_made_unread_again() {
    let d = dir();
    let mut core = open(&d);
    let (t, _) = core.create_task("Fix the build").unwrap();
    let mut b = begin(&mut core, &d, &t.id);
    say(&mut core, &mut b, "Done.");
    finish(&mut core, &mut b, Outcome::Done);
    assert!(task(&core, &t.id).unread());
    let now = core.now();
    let (read, _) = core.store.set_read(&t.id, true, now).unwrap();
    assert!(!read.unread());
    let (again, _) = core.store.set_read(&t.id, false, now).unwrap();
    assert!(again.unread());
    assert!(again.last_read_ms < again.activity_ms);
}

#[test]
fn a_failed_run_shows_failed_until_the_thread_is_opened_and_says_why() {
    let d = dir();
    let mut core = open(&d);
    let (t, _) = core.create_task("Fix the build").unwrap();
    let mut b = begin(&mut core, &d, &t.id);
    finish(&mut core, &mut b, Outcome::Failed(Failure::Crashed { code: Some(3), words: "fatal".into() }));
    let f = task(&core, &t.id);
    assert_eq!((f.status, f.thread_status), (TaskStatus::Failed, ThreadStatus::Failed));
    assert!(f.needs_you, "it stopped unexpectedly: Needs you offers Retry");
    assert!(f.failure_line.contains("stopped unexpectedly"), "{}", f.failure_line);
    let now = core.now();
    let (read, _) = core.store.set_read(&t.id, true, now).unwrap();
    assert_eq!(read.thread_status, ThreadStatus::Idle);
}

#[test]
fn a_failure_the_person_can_act_on_raises_the_needs_you_flag_the_list_agrees() {
    let d = dir();
    let mut core = open(&d);
    let (t, _) = core.create_task("Fix the build").unwrap();
    let mut b = begin(&mut core, &d, &t.id);
    finish(&mut core, &mut b, Outcome::Failed(Failure::FolderGone));
    let f = task(&core, &t.id);
    assert!(f.needs_you);
    let items = neko_core::needs::derive(&core.store).unwrap();
    assert!(items.iter().any(|i| i.task == t.id), "{items:?}");
    // Signing in is the account's, not the thread's: the thread says Failed, and Needs you has one item for Neko.
    let (s, _) = core.create_task("Sign in first").unwrap();
    let mut b = begin(&mut core, &d, &s.id);
    finish(&mut core, &mut b, Outcome::Failed(Failure::NotSignedIn));
    let f = task(&core, &s.id);
    assert!(!f.needs_you && f.thread_status == ThreadStatus::Failed, "{f:?}");
    let items = neko_core::needs::derive(&core.store).unwrap();
    assert!(items.iter().any(|i| i.id == "account:signed_out" && i.task.0.is_empty()), "{items:?}");
}

#[test]
fn a_run_that_ends_with_a_question_needs_the_person_and_a_stop_does_not_make_it_unread() {
    let d = dir();
    let mut core = open(&d);
    let (t, _) = core.create_task("Rename it").unwrap();
    let mut b = begin(&mut core, &d, &t.id);
    say(&mut core, &mut b, "Which label should I rename?");
    finish(&mut core, &mut b, Outcome::Done);
    let q = task(&core, &t.id);
    assert_eq!((q.status, q.needs_you, q.thread_status), (TaskStatus::Asked, true, ThreadStatus::Idle));
    let (u, _) = core.create_task("Other").unwrap();
    let mut b = begin(&mut core, &d, &u.id);
    finish(&mut core, &mut b, Outcome::Stopped);
    assert!(!task(&core, &u.id).unread(), "the person stopped it themselves");
}

#[test]
fn a_store_from_before_threads_opens_with_every_task_read_and_its_last_line_kept() {
    let d = dir();
    let path = d.0.join("neko.sqlite3");
    {
        let mut core = open(&d);
        let (t, _) = core.create_task("Fix the build").unwrap();
        let mut b = begin(&mut core, &d, &t.id);
        say(&mut core, &mut b, "All fixed.");
        finish(&mut core, &mut b, Outcome::Done);
    }
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch("DROP TABLE accounts; ALTER TABLE tasks DROP COLUMN account; ALTER TABLE runs DROP COLUMN account; DROP INDEX parts_by_run; DROP INDEX parts_by_kind; ALTER TABLE tasks DROP COLUMN recipe; DROP TABLE side_usage; DROP TABLE forks; ALTER TABLE usage DROP COLUMN cache_write_tokens; DROP TABLE limits; ALTER TABLE tasks DROP COLUMN snooze_back; ALTER TABLE tasks DROP COLUMN snoozed_until_ms; DROP TABLE bundled_plugins; ALTER TABLE plugins DROP COLUMN project; DROP TABLE email_settings; DROP TABLE channel_messages; DROP TABLE channels; DROP TABLE sent; ALTER TABLE permissions DROP COLUMN rule_removed_ms; ALTER TABLE permissions DROP COLUMN never; ALTER TABLE permissions DROP COLUMN always_words; ALTER TABLE permissions DROP COLUMN draft; ALTER TABLE permissions DROP COLUMN person; ALTER TABLE tasks DROP COLUMN access; ALTER TABLE tasks DROP COLUMN effort; ALTER TABLE tasks DROP COLUMN model; ALTER TABLE tasks DROP COLUMN neko_acted; ALTER TABLE runs DROP COLUMN undo_extra; ALTER TABLE runs DROP COLUMN undo_commits; DROP INDEX cattain_file_history_by_file; DROP TABLE cattain_file_history; DROP TABLE cattain_proposals; ALTER TABLE cats DROP COLUMN may_start_in; ALTER TABLE cats DROP COLUMN away; DROP TABLE waits; ALTER TABLE wakes DROP COLUMN title; ALTER TABLE wakes DROP COLUMN at_ms; ALTER TABLE rounds DROP COLUMN standing; ALTER TABLE tasks DROP COLUMN started_by; ALTER TABLE wakes DROP COLUMN kind; ALTER TABLE wakes DROP COLUMN about; ALTER TABLE cats DROP COLUMN made_in; DELETE FROM tasks WHERE cattain = 1; DROP TABLE cattain_files; ALTER TABLE cats DROP COLUMN thread_id; ALTER TABLE cats DROP COLUMN model; ALTER TABLE cats DROP COLUMN access; ALTER TABLE tasks DROP COLUMN cattain; ALTER TABLE runs DROP COLUMN ask; ALTER TABLE wakes DROP COLUMN run_id; ALTER TABLE wakes DROP COLUMN question; ALTER TABLE wakes DROP COLUMN question_chain; DROP INDEX tasks_by_activity; DROP TRIGGER find_titles_insert; DROP TRIGGER find_titles_update; DROP TRIGGER find_titles_delete; DROP TRIGGER find_words_insert; DROP TRIGGER find_words_update; DROP TRIGGER find_words_delete; DROP TABLE find_titles; DROP TABLE find_words; ALTER TABLE tasks DROP COLUMN sub_placement; ALTER TABLE tasks DROP COLUMN sub_after; ALTER TABLE tasks DROP COLUMN sub_draft; ALTER TABLE tasks DROP COLUMN sub_branch; ALTER TABLE tasks DROP COLUMN pinned_ms; ALTER TABLE tasks DROP COLUMN settled_ms; ALTER TABLE tasks DROP COLUMN archived_ms; ALTER TABLE tasks DROP COLUMN in_folder; ALTER TABLE tasks DROP COLUMN from_branch; DROP TABLE queued; DROP TABLE wakes; DROP INDEX tasks_by_parent; DROP INDEX tasks_by_root; ALTER TABLE tasks DROP COLUMN parent_id; ALTER TABLE tasks DROP COLUMN sub_number; ALTER TABLE tasks DROP COLUMN root_id; ALTER TABLE tasks DROP COLUMN last_read_ms; ALTER TABLE tasks DROP COLUMN activity_ms; ALTER TABLE tasks DROP COLUMN latest_line; PRAGMA user_version = 8;").unwrap();
    }
    assert_eq!(Store::open_at(&path, 8).unwrap().version().unwrap(), 8);
    let core = open(&d);
    assert_eq!(core.store.version().unwrap(), SCHEMA_VERSION);
    let all = core.store.all_tasks().unwrap();
    assert_eq!(all.len(), 1);
    assert!(!all[0].unread());
    assert_eq!(all[0].latest_line, "All fixed.");
    assert!(all[0].activity_ms >= all[0].created_ms);
}

#[test]
fn a_store_from_before_new_thread_keeps_every_cat_as_history_and_chooses_nothing_new() {
    let d = dir();
    let path = d.0.join("neko.sqlite3");
    {
        let mut core = open(&d);
        // A task a cat had been given before version 14, and one the person made now.
        core.create_task_for("Tidy the docs", None, Some("cat_tofu")).unwrap();
        core.create_task("Fix the build").unwrap();
    }
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch("DROP TABLE accounts; ALTER TABLE tasks DROP COLUMN account; ALTER TABLE runs DROP COLUMN account; DROP INDEX parts_by_run; DROP INDEX parts_by_kind; ALTER TABLE tasks DROP COLUMN recipe; DROP TABLE side_usage; DROP TABLE forks; ALTER TABLE usage DROP COLUMN cache_write_tokens; DROP TABLE limits; ALTER TABLE tasks DROP COLUMN snooze_back; ALTER TABLE tasks DROP COLUMN snoozed_until_ms; DROP TABLE bundled_plugins; ALTER TABLE plugins DROP COLUMN project; DROP TABLE email_settings; DROP TABLE channel_messages; DROP TABLE channels; DROP TABLE sent; ALTER TABLE permissions DROP COLUMN rule_removed_ms; ALTER TABLE permissions DROP COLUMN never; ALTER TABLE permissions DROP COLUMN always_words; ALTER TABLE permissions DROP COLUMN draft; ALTER TABLE permissions DROP COLUMN person; ALTER TABLE tasks DROP COLUMN access; ALTER TABLE tasks DROP COLUMN effort; ALTER TABLE tasks DROP COLUMN model; ALTER TABLE tasks DROP COLUMN neko_acted; ALTER TABLE runs DROP COLUMN undo_extra; ALTER TABLE runs DROP COLUMN undo_commits; DROP INDEX cattain_file_history_by_file; DROP TABLE cattain_file_history; DROP TABLE cattain_proposals; ALTER TABLE cats DROP COLUMN may_start_in; ALTER TABLE cats DROP COLUMN away; DROP TABLE waits; ALTER TABLE wakes DROP COLUMN title; ALTER TABLE wakes DROP COLUMN at_ms; ALTER TABLE rounds DROP COLUMN standing; ALTER TABLE tasks DROP COLUMN started_by; ALTER TABLE wakes DROP COLUMN kind; ALTER TABLE wakes DROP COLUMN about; ALTER TABLE cats DROP COLUMN made_in; DELETE FROM tasks WHERE cattain = 1; DROP TABLE cattain_files; ALTER TABLE cats DROP COLUMN thread_id; ALTER TABLE cats DROP COLUMN model; ALTER TABLE cats DROP COLUMN access; ALTER TABLE tasks DROP COLUMN cattain; ALTER TABLE runs DROP COLUMN ask; ALTER TABLE wakes DROP COLUMN run_id; ALTER TABLE wakes DROP COLUMN question; ALTER TABLE wakes DROP COLUMN question_chain; DROP TABLE queued; DROP INDEX tasks_by_activity; DROP TRIGGER find_titles_insert; DROP TRIGGER find_titles_update; DROP TRIGGER find_titles_delete; DROP TRIGGER find_words_insert; DROP TRIGGER find_words_update; DROP TRIGGER find_words_delete; DROP TABLE find_titles; DROP TABLE find_words; ALTER TABLE tasks DROP COLUMN sub_placement; ALTER TABLE tasks DROP COLUMN sub_after; ALTER TABLE tasks DROP COLUMN sub_draft; ALTER TABLE tasks DROP COLUMN sub_branch; ALTER TABLE tasks DROP COLUMN pinned_ms; ALTER TABLE tasks DROP COLUMN settled_ms; ALTER TABLE tasks DROP COLUMN archived_ms; ALTER TABLE tasks DROP COLUMN in_folder; ALTER TABLE tasks DROP COLUMN from_branch; PRAGMA user_version = 10;").unwrap();
    }
    let core = open(&d);
    assert_eq!(core.store.version().unwrap(), neko_core::store::SCHEMA_VERSION);
    let all = core.store.all_tasks().unwrap();
    let by = |w: &str| all.iter().find(|t| t.words == w).unwrap();
    assert_eq!(by("Tidy the docs").cat.as_deref(), Some("cat_tofu"), "it keeps its cat, as history");
    assert_eq!(by("Fix the build").cat, None);
    assert!(all.iter().all(|t| !t.in_folder && t.from_branch.is_none()), "no old task chose a place");
}
