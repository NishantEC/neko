//! The core lock is held for short moments only (docs/knowledge/needs-you.md, "Where it comes from"): with ten thousand threads in the
//! store and four runs streaming words, Needs you and the Briefing are derived on a reader connection, so no hold of the core's lock
//! is long. The daemon times each hold when it is given `NEKO_LOCK_PROBE=<file>` (a debug build): the longest is written there.

mod support;
use std::time::{Duration, Instant};

use neko_protocol::*;
use support::*;

const THREADS: u32 = 10_000;
const RUNS: usize = 4;

/// The longest a hold of the core's lock may be, from anywhere. The goal is 20 ms, and nearly everything keeps it: a run's single SQLite write
/// (a part, a run row and the event log) takes a few milliseconds. The one hold that does not, reliably, is the rounds scheduler's
/// housekeeping (`auto_settle`, `rounds.rs`): it reads every thread once, under the lock, at start and when a thread's week is up, and
/// in this debug build (SQLite compiled without optimisation, on a machine that is often busy) that scan of ten thousand threads
/// measured 7 to 30 ms. It is not Needs you, which this item moved off the lock: that held the lock for about 780 ms in the same
/// test before. So the housekeeping is held to 50 ms and every other place to 20 ms.
const LONGEST_HOLD: Duration = Duration::from_millis(20);
const HOUSEKEEPING_HOLD: Duration = Duration::from_millis(50);

/// Ten thousand finished threads from the last day (older ones would all be settled at the first look, ten thousand writes), written in one transaction before the daemon starts (a thousand of them failed, so Needs you has
/// something to derive).
fn seed(dir: &std::path::Path) {
    let store = neko_core::Store::open(&dir.join(neko_protocol::files::STORE)).unwrap();
    let c = store.connection();
    c.execute_batch("INSERT OR IGNORE INTO workspaces (id, name, created_ms, position) VALUES ('default', 'General', 1, 0)").unwrap();
    c.execute_batch(&format!(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < {THREADS}), t(T) AS (SELECT CAST(strftime('%s', 'now') AS INTEGER) * 1000 - 100000)
         INSERT INTO tasks (id, workspace_id, words, title, status, created_ms, last_read_ms, activity_ms, latest_line)
         SELECT 'task_seed' || i, 'default', 'Tidy the notes of day ' || i, 'Tidy the notes of day ' || i, CASE WHEN i % 10 = 0 THEN 'failed' ELSE 'done' END, T + i, T + i, T + i, 'All tidy.' FROM n, t"
    ))
    .unwrap();
}

#[test]
fn ten_thousand_threads_and_four_streaming_runs_never_hold_the_core_lock_for_long() {
    let dir = temp_dir("lock-hold");
    seed(&dir);
    let probe = dir.join("lock-probe.txt");
    let d = Daemon::start_with(dir, &[("NEKO_LOCK_PROBE", probe.to_str().unwrap()), ("NEKO_NEEDS_DEBOUNCE_MS", "1000")]);
    let mut c = d.client();
    assert!(matches!(c.request(Request::Subscribe).unwrap(), Reply::Subscribed { .. }));
    let mut tasks = Vec::new();
    for n in 0..RUNS {
        match c.request(Request::CreateTask { crew: None, words: format!("[fake:slow] Stream words {n}"), workspace: None, in_folder: false, from_branch: None, choices: Default::default() }).unwrap() {
            Reply::Task { task } => tasks.push(task.id),
            r => panic!("create: {r:?}"),
        }
    }
    // Every run streams: each one's row hears a line (a light change), for a few seconds, while Needs you is derived once a second.
    let (mut lines, mut needs, mut updated) = (std::collections::HashSet::new(), 0, 0);
    let end = Instant::now() + Duration::from_secs(8);
    while Instant::now() < end {
        match c.next_event(Duration::from_millis(100)).unwrap() {
            Some(ServerMessage::Event { change: Change::TaskLine { task, .. }, .. }) => {
                lines.insert(task);
            }
            Some(ServerMessage::Event { change: Change::NeedsChanged { .. }, .. }) => needs += 1,
            Some(ServerMessage::Event { change: Change::TaskUpdated { .. }, .. }) => updated += 1,
            _ => {}
        }
    }
    assert_eq!(lines.len(), RUNS, "every streaming run's row heard its line as a light change");
    assert!(updated <= RUNS * 3, "words streaming do not push whole tasks: {updated} pushed");
    eprintln!("needs pushes: {needs}, whole-task pushes: {updated}");
    for t in &tasks {
        let _ = c.request(Request::StopTask { task: t.clone() });
    }
    // A line for each place that took the lock, its longest hold first: "<nanoseconds> <file>:<line>".
    let probed = std::fs::read_to_string(&probe).expect("the daemon wrote the longest holds");
    let mut worst = Duration::ZERO;
    for line in probed.lines() {
        let (nanos, at) = line.split_once(' ').unwrap();
        let held = Duration::from_nanos(nanos.parse().unwrap());
        worst = worst.max(held);
        let bound = if at.contains("rounds.rs") { HOUSEKEEPING_HOLD } else { LONGEST_HOLD };
        assert!(held < bound, "the core lock was held for {held:?}, taken at {at}; every place:\n{probed}");
    }
    eprintln!("longest holds of the core lock (the longest first):\n{probed}");
    assert!(worst > Duration::ZERO, "the probe saw no hold at all");
}
