//! The live states of the mock (docs/knowledge/mocking.md): working, waiting on the person, failed, unread, snoozed, settled, made by
//! the **normal requests the real app sends** to a real daemon whose `claude` is the fake CLI. Nothing here is a mock request: a
//! thread that needs the person is a real thread whose words carry a fake-CLI script (`[fake:permission]`), and "Needs you: 5" means
//! real threads are started until five real requests wait.
//!
//! Shared by the Neko Mock window and by the daemon's tests (`crates/neko-daemon/tests/mock.rs` includes this file).
#![allow(dead_code)]

use std::time::{Duration, Instant};

use neko_protocol::client::Client;
use neko_protocol::snooze::SnoozeUntil;
use neko_protocol::{Choices, Reply, Request, Task, TaskId, TaskStatus};

/// How many threads are in each live state. Counted over the threads the person sees: not kittens, not a cat's own thread, not
/// archived. `unread`, `snoozed` and `settled` count threads at rest (a working thread is unread by itself, all the time).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Live {
    pub needs: u32,
    pub working: u32,
    pub failed: u32,
    pub unread: u32,
    pub snoozed: u32,
    pub settled: u32,
}

/// What a thread needing the person says: a request to run a command, a question, a plan to approve (the fake CLI's scripts).
const ASKS: [&str; 3] = ["Run the checks for the release [fake:permission]", "Which branch should this go on? [fake:askq]", "Plan the migration [fake:plan]"];
/// A thread that works for an hour, a step every three seconds.
const WORK: &str = "Keep refactoring the billing module [fake:work:3600:step=3000]";
/// A thread whose agent falls over at once.
const FAIL: &str = "Fix the flaky checkout test [fake:crash]";

fn threads(c: &mut Client) -> Result<Vec<Task>, String> {
    match c.request(Request::ListTasks).map_err(|e| e.to_string())? {
        Reply::Tasks { tasks } => Ok(tasks.into_iter().filter(|t| t.listed() && !t.archived).collect()),
        r => Err(format!("list_tasks: {r:?}")),
    }
}

fn at_rest(t: &Task) -> bool {
    !matches!(t.status, TaskStatus::Working | TaskStatus::NeedsYou | TaskStatus::Failed)
}

fn count(ts: &[Task]) -> Live {
    Live {
        needs: ts.iter().filter(|t| t.status == TaskStatus::NeedsYou && !t.snoozed()).count() as u32,
        working: ts.iter().filter(|t| t.status == TaskStatus::Working).count() as u32,
        failed: ts.iter().filter(|t| t.status == TaskStatus::Failed).count() as u32,
        unread: ts.iter().filter(|t| at_rest(t) && t.unread()).count() as u32,
        snoozed: ts.iter().filter(|t| t.snoozed()).count() as u32,
        settled: ts.iter().filter(|t| t.settled).count() as u32,
    }
}

/// What the daemon has now.
pub fn read(c: &mut Client) -> Result<Live, String> {
    Ok(count(&threads(c)?))
}

fn ok(r: Reply, what: &str) -> Result<(), String> {
    match r {
        Reply::Error { message, .. } => Err(format!("{what}: {message}")),
        _ => Ok(()),
    }
}

fn send(c: &mut Client, r: Request, what: &str) -> Result<(), String> {
    ok(c.request(r).map_err(|e| e.to_string())?, what)
}

/// Starts a thread with `words` in the next project (round and round), working in the project's folder.
fn start(c: &mut Client, words: &str, turn: usize) -> Result<(), String> {
    let spaces = match c.request(Request::ListWorkspaces).map_err(|e| e.to_string())? {
        Reply::Workspaces { workspaces } => workspaces.into_iter().filter(|w| w.is_active() && w.folder.is_some()).collect::<Vec<_>>(),
        r => return Err(format!("list_workspaces: {r:?}")),
    };
    let workspace = (!spaces.is_empty()).then(|| spaces[turn % spaces.len()].id.clone());
    send(c, Request::CreateTask { words: words.to_owned(), workspace, in_folder: true, from_branch: None, crew: None, choices: Choices::default() }, "create_task")
}

/// Waits (up to `secs`) until `done` holds of what the daemon has.
fn wait(c: &mut Client, secs: u64, what: &str, done: impl Fn(&Live) -> bool) -> Result<Live, String> {
    let end = Instant::now() + Duration::from_secs(secs);
    loop {
        let now = read(c)?;
        if done(&now) {
            return Ok(now);
        }
        if Instant::now() > end {
            return Err(format!("{what}: after {secs} s the daemon has {now:?}"));
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn ids(ts: &[Task], pred: impl Fn(&Task) -> bool, n: usize) -> Vec<TaskId> {
    ts.iter().filter(|t| pred(t)).take(n).map(|t| t.id.clone()).collect()
}

/// Moves the daemon to `want` with real requests, one state after the other: it starts threads, stops them, removes failed ones,
/// settles, snoozes and marks read. A state that cannot be reached (a thread cannot be snoozed twice) is an error in words.
pub fn apply(c: &mut Client, want: Live) -> Result<Live, String> {
    let mut turn = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as usize);
    // Needs you.
    let ts = threads(c)?;
    let have = count(&ts);
    for _ in have.needs..want.needs {
        start(c, ASKS[turn % ASKS.len()], turn)?;
        turn += 1;
    }
    for id in ids(&ts, |t| t.status == TaskStatus::NeedsYou && !t.snoozed(), have.needs.saturating_sub(want.needs) as usize) {
        send(c, Request::StopTask { task: id }, "stop_task")?;
    }
    // Working.
    for _ in have.working..want.working {
        start(c, WORK, turn)?;
        turn += 1;
    }
    for id in ids(&ts, |t| t.status == TaskStatus::Working, have.working.saturating_sub(want.working) as usize) {
        send(c, Request::StopTask { task: id }, "stop_task")?;
    }
    // Failed: a thread whose agent fell over; fewer means removing failed threads.
    for _ in have.failed..want.failed {
        start(c, FAIL, turn)?;
        turn += 1;
    }
    for id in ids(&ts, |t| t.status == TaskStatus::Failed, have.failed.saturating_sub(want.failed) as usize) {
        send(c, Request::RemoveTask { task: id }, "remove_task")?;
    }
    wait(c, 45, "starting and stopping threads", |n| n.needs == want.needs && n.working == want.working && n.failed == want.failed)?;
    // Snoozed and settled: threads at rest.
    let ts = threads(c)?;
    let have = count(&ts);
    let free = |t: &Task| at_rest(t) && !t.snoozed() && !t.settled && !t.pinned;
    let more = want.snoozed.saturating_sub(have.snoozed) as usize;
    let ids_more = ids(&ts, free, more);
    if ids_more.len() < more {
        return Err(format!("only {} threads at rest can be snoozed, {more} were asked for", ids_more.len()));
    }
    for id in ids_more {
        send(c, Request::SnoozeTask { task: id, until: Some(SnoozeUntil::LaterToday) }, "snooze_task")?;
    }
    for id in ids(&ts, |t| t.snoozed(), have.snoozed.saturating_sub(want.snoozed) as usize) {
        send(c, Request::SnoozeTask { task: id, until: None }, "snooze_task")?;
    }
    let ts = threads(c)?;
    let more = want.settled.saturating_sub(have.settled) as usize;
    let ids_more = ids(&ts, free, more);
    if ids_more.len() < more {
        return Err(format!("only {} threads at rest can be put away, {more} were asked for", ids_more.len()));
    }
    for id in ids_more {
        send(c, Request::SettleTask { task: id, settled: true }, "settle_task")?;
    }
    for id in ids(&ts, |t| t.settled, have.settled.saturating_sub(want.settled) as usize) {
        send(c, Request::SettleTask { task: id, settled: false }, "settle_task")?;
    }
    // Unread, last: whatever was done above made threads unread.
    let ts = threads(c)?;
    let have = count(&ts);
    for id in ids(&ts, |t| at_rest(t) && !t.unread() && !t.snoozed(), want.unread.saturating_sub(have.unread) as usize) {
        send(c, Request::MarkUnread { task: id }, "mark_unread")?;
    }
    for id in ids(&ts, |t| at_rest(t) && t.unread(), have.unread.saturating_sub(want.unread) as usize) {
        send(c, Request::MarkRead { task: id }, "mark_read")?;
    }
    wait(c, 20, "the rest", |n| *n == want).or_else(|_| read(c))
}
