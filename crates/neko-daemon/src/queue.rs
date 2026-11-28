//! Words typed while the agent works (docs/knowledge/composer.md): steered into the running agent, queued for the next run, or sent
//! as an interrupt. The daemon keeps a list per thread (`neko_core::queue`, stored) that screens show above the composer, and decides
//! when each message goes: a queued one when the run ends well, an interrupting one when the turn it stopped is over. Every send has a
//! fate the screen hears in the reply: it started a run, it waits (queued or interrupting), or it was steered in; a refusal says why.
//!
//! Locks: the core is locked and released, then `runs.active`, never the other way round with the core held inside `active`.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use neko_core::Core;
use neko_core::queue::MAX_WAITING;
use neko_core::runtime::Control;
use neko_protocol::{Change, ErrorCode, Queued, QueuedId, QueuedKind, Reply, RunId, SendFate, SendMode, ServerMessage, Task, TaskId, TaskStatus};

use crate::runs::{self, Steer, Steered};
use crate::server::{Shared, lock};

/// How long a CLI has to end the turn after an interrupt before it is stopped. `NEKO_INTERRUPT_GRACE_MS` shortens it in tests.
fn grace() -> Duration {
    Duration::from_millis(neko_core::dev::number("NEKO_INTERRUPT_GRACE_MS", 5_000))
}

/// Pushes a thread's whole waiting list, as the store has it after the change that made `revision`.
fn changed(shared: &Shared, task: &TaskId, revision: u64) {
    let queued = lock(&shared.core).store.queued_of(task).unwrap_or_default();
    shared.broadcast(&ServerMessage::Event { revision, change: Change::QueueChanged { task: task.clone(), queued } });
}

/// Puts a message on a thread's list. None when the thread already holds [`MAX_WAITING`].
fn add(shared: &Shared, task: &TaskId, words: &str, kind: QueuedKind) -> Option<Queued> {
    let mut core = lock(&shared.core);
    if core.store.queued_of(task).map_or(0, |q| q.len()) >= MAX_WAITING {
        return None;
    }
    let now = core.now();
    let q = Queued { id: QueuedId(core.new_id("queued")), task: task.clone(), words: words.to_owned(), kind, at_ms: now };
    let revision = core.store.insert_queued(&q, now).ok()?;
    drop(core);
    changed(shared, task, revision);
    Some(q)
}

/// Takes a message off the list. Whether it was there.
fn remove(shared: &Shared, task: &TaskId, id: &QueuedId, why: &str) -> bool {
    let mut core = lock(&shared.core);
    let now = core.now();
    let Ok(Some(revision)) = core.store.delete_queued(id, why, now) else { return false };
    drop(core);
    changed(shared, task, revision);
    true
}

/// A message on the list becomes another kind.
fn set_kind(shared: &Shared, task: &TaskId, id: &QueuedId, kind: QueuedKind) {
    let mut core = lock(&shared.core);
    let now = core.now();
    if let Ok(Some(revision)) = core.store.set_queued_kind(id, kind, now) {
        drop(core);
        changed(shared, task, revision);
    }
}

fn person(shared: &Shared, task: &TaskId, words: &str) {
    let mut core = lock(&shared.core);
    if let Ok(outs) = neko_core::conductor::person_part(&mut core, task, words) {
        runs::push(shared, task, outs, None);
    }
}

const FULL: &str = "Too many messages are waiting. Send or discard some first.";

fn started(run: RunId) -> Reply {
    Reply::Sent { fate: SendFate::Started { run } }
}

/// Words in a thread's composer. At rest every mode starts a run that resumes the conversation; while it works: `Steer` writes them
/// into the running agent, `Queue` holds them for the next run, `Interrupt` stops the turn and starts a new one with them. Words sent
/// while a run starts, or while it ends, wait for the next run.
pub fn send(shared: &Arc<Shared>, task: Task, words: String, mode: SendMode) -> Reply {
    if words.trim().is_empty() {
        return Reply::error(ErrorCode::InvalidWords, "Type something first.");
    }
    let running = lock(&shared.runs.active).get(&task.id).map(|a| a.control.clone());
    match (running, mode) {
        (None, _) => match runs::start(shared, task.clone(), Some(words.clone())) {
            Ok(run) => started(run),
            // A run started meanwhile (another screen, or the end of one that queued words): these wait for the next.
            Err(Reply::Error { code: ErrorCode::Busy, .. }) if lock(&shared.runs.active).contains_key(&task.id) => for_next_run(shared, &task.id, &words),
            Err(r) => r,
        },
        (Some(_), SendMode::Queue) => for_next_run(shared, &task.id, &words),
        // Its agent is starting, or its turn is over and its input closed while the run ends. Nothing can reach it now, so the words
        // wait for the next run, which starts as soon as this one is released.
        (Some(None), _) => for_next_run(shared, &task.id, &words),
        (Some(Some(c)), _) if !c.takes_words() => for_next_run(shared, &task.id, &words),
        (Some(Some(c)), SendMode::Steer) => steer(shared, &task.id, &c, &words),
        (Some(Some(c)), SendMode::Interrupt) => interrupt(shared, &task.id, &c, &words),
    }
}

/// Writes the words into the running agent. The row above the composer says "Steered" until the CLI's echo says it consumed them
/// (`consumed`); then the words stand in the transcript where they were read. Words the agent never reads come back (`put_back`).
fn steer(shared: &Arc<Shared>, task: &TaskId, c: &Arc<dyn Control>, words: &str) -> Reply {
    let Some(q) = add(shared, task, words, QueuedKind::Steered) else { return Reply::error(ErrorCode::Refused, FULL) };
    // Known to the run before it is written, so its echo cannot come first.
    let known = {
        let mut active = lock(&shared.runs.active);
        match active.get_mut(task).filter(|a| runs::same_control(a, c)) {
            Some(a) => {
                a.steers.push(Steer::new(words, Steered::Person(q.id.clone())));
                true
            }
            None => false,
        }
    };
    let written = known && c.steer(words).is_ok();
    if written {
        return Reply::Sent { fate: SendFate::Steered { queued: q.id } };
    }
    if let Some(a) = lock(&shared.runs.active).get_mut(task) {
        a.steers.retain(|s| !matches!(&s.what, Steered::Person(id) if *id == q.id));
    }
    remove(shared, task, &q.id, "not written");
    // Its input closed between the look and the write (the turn's last `result` came), or the run ended: the words wait for the next.
    if !known || !c.takes_words() {
        return for_next_run(shared, task, words);
    }
    Reply::error(ErrorCode::Busy, "Claude Code is not taking words now. Send them again in a moment.")
}

/// Holds the words as a queued message for the next run (docs/knowledge/composer.md). When the run is released before it looked at
/// the list (`after_run` already found it empty), nothing else would start them, so they start a run now.
fn for_next_run(shared: &Arc<Shared>, task: &TaskId, words: &str) -> Reply {
    let Some(q) = add(shared, task, words, QueuedKind::Queued) else { return Reply::error(ErrorCode::Refused, FULL) };
    let queued = Reply::Sent { fate: SendFate::Queued { queued: q.id.clone() } };
    if lock(&shared.runs.active).contains_key(task) {
        return queued;
    }
    let Some(t) = lock(&shared.core).store.get_task(task).ok().flatten() else { return queued };
    // Refused only because a run started meanwhile (`after_run`, or another screen): it, or the next end, takes the message.
    match runs::start(shared, t, Some(q.words.clone())) {
        Ok(run) => {
            remove(shared, task, &q.id, "sent");
            started(run)
        }
        Err(_) => queued,
    }
}

/// Stops the turn and starts a new one with the words. The row says so until it starts. A second interrupt while one is going waits
/// its turn like a queued message.
fn interrupt(shared: &Arc<Shared>, task: &TaskId, c: &Arc<dyn Control>, words: &str) -> Reply {
    let first = {
        let mut active = lock(&shared.runs.active);
        match active.get_mut(task) {
            Some(a) if !a.interrupting => {
                a.interrupting = true;
                Some(a.cancelled.clone())
            }
            _ => None,
        }
    };
    let Some(mine) = first else {
        return match add(shared, task, words, QueuedKind::Queued) {
            Some(q) => Reply::Sent { fate: SendFate::Queued { queued: q.id } },
            None => Reply::error(ErrorCode::Refused, FULL),
        };
    };
    let Some(q) = add(shared, task, words, QueuedKind::Interrupting) else {
        if let Some(a) = lock(&shared.runs.active).get_mut(task) {
            a.interrupting = false;
        }
        return Reply::error(ErrorCode::Refused, FULL);
    };
    c.interrupt();
    // A CLI that does not end the turn in time is stopped; the words still start the next run.
    let (s, id, control) = (shared.clone(), task.clone(), c.clone());
    let _ = std::thread::Builder::new().name("neko-interrupt".into()).spawn(move || {
        let until = Instant::now() + grace();
        while Instant::now() < until {
            if !lock(&s.runs.active).get(&id).is_some_and(|a| Arc::ptr_eq(&a.cancelled, &mine)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        if lock(&s.runs.active).get(&id).is_some_and(|a| Arc::ptr_eq(&a.cancelled, &mine)) {
            control.stop();
        }
    });
    Reply::Sent { fate: SendFate::Queued { queued: q.id } }
}

/// Send now: the waiting message (queued, or a steer the agent did not read) goes into the running agent at once (steered), or starts a
/// run when none is going.
pub fn send_now(shared: &Arc<Shared>, task: Task, id: &QueuedId) -> Reply {
    let Some(q) = lock(&shared.core).store.get_queued(id).ok().flatten().filter(|q| q.task == task.id) else {
        return Reply::error(ErrorCode::NotFound, "That message was already sent.");
    };
    if !matches!(q.kind, QueuedKind::Queued | QueuedKind::Unread) {
        return Reply::error(ErrorCode::Refused, "That message is already on its way.");
    }
    let running = lock(&shared.runs.active).get(&task.id).map(|a| a.control.clone());
    match running {
        Some(None) => Reply::error(ErrorCode::Busy, "Neko is still starting this thread's agent."),
        Some(Some(c)) if c.takes_words() => {
            if !remove(shared, &task.id, id, "sent now") {
                return Reply::error(ErrorCode::NotFound, "That message was already sent.");
            }
            match steer(shared, &task.id, &c, &q.words) {
                Reply::Error { code, message } => {
                    // The agent would not take it: it goes back on the list.
                    let _ = add(shared, &task.id, &q.words, q.kind);
                    Reply::Error { code, message }
                }
                _ => Reply::Ok,
            }
        }
        Some(Some(_)) => {
            // The run is ending: this one goes next, as a queued message.
            set_kind(shared, &task.id, id, QueuedKind::Queued);
            Reply::Ok
        }
        None => match runs::start(shared, task.clone(), Some(q.words.clone())) {
            Ok(_) => {
                remove(shared, &task.id, id, "sent now");
                Reply::Ok
            }
            Err(r) => r,
        },
    }
}

/// Discard, and Edit (which puts the words back in the composer): the message leaves the list. A steered one is already in the agent.
pub fn discard(shared: &Shared, task: &TaskId, id: &QueuedId) -> Reply {
    let Some(q) = lock(&shared.core).store.get_queued(id).ok().flatten().filter(|q| &q.task == task) else {
        return Reply::error(ErrorCode::NotFound, "That message was already sent.");
    };
    if q.kind == QueuedKind::Steered {
        return Reply::error(ErrorCode::Refused, "The agent already has that message.");
    }
    if q.kind == QueuedKind::Interrupting {
        return Reply::error(ErrorCode::Refused, "That message is stopping the agent's turn and starts the next one.");
    }
    if remove(shared, task, id, "discarded") { Reply::Ok } else { Reply::error(ErrorCode::NotFound, "That message was already sent.") }
}

/// A model call began: the model reads what the run's first message carried, so its reports are settled now (each leaves its note in
/// the transcript). A run that ends before any call began (a usage limit, a CLI that could not start) leaves them waiting.
pub fn step_began(shared: &Arc<Shared>, task: &Task, run: &RunId) {
    let carried = match lock(&shared.runs.active).get(&task.id) {
        Some(a) if &a.run == run && !a.carried.is_empty() => a.carried.clone(),
        _ => return,
    };
    // Settled first, then let go: at every moment a report is either carried by this run or settled, never both or neither, so the
    // hub never delivers it twice (`subagents::deliver_wakes`).
    crate::subagents::delivered(shared, task, Some(run), &carried);
    if let Some(a) = lock(&shared.runs.active).get_mut(&task.id).filter(|a| &a.run == run) {
        a.carried.clear();
    }
}

/// The CLI consumed a message written to it (its echo, `text`): the first is the run's own words; each one after is the oldest steer not
/// consumed yet, and with it any later one the same echo holds (a CLI may join messages that waited). The person's steer leaves the
/// list and stands in the transcript now, where the agent read it, so what the agent says next follows it; steered reports are settled.
pub fn consumed(shared: &Arc<Shared>, task: &Task, run: &RunId, text: &str) {
    // Which steers this echo is: read under the lock, settled, and only then taken off (so a report is never neither carried nor
    // settled, `step_began`).
    let read: Vec<(u64, String, Option<QueuedId>, Vec<neko_core::subagents::WakeRow>)> = {
        let mut active = lock(&shared.runs.active);
        let Some(a) = active.get_mut(&task.id).filter(|a| &a.run == run) else { return };
        if !a.first_read {
            a.first_read = true;
            return;
        }
        let Some(first) = a.steers.first() else { return };
        let alone = text.trim() == first.words.trim();
        a.steers
            .iter()
            .enumerate()
            .filter(|(i, s)| *i == 0 || (!alone && !s.words.trim().is_empty() && text.contains(s.words.trim())))
            .map(|(_, s)| match &s.what {
                Steered::Person(id) => (s.id, s.words.clone(), Some(id.clone()), Vec::new()),
                Steered::Wake(w) => (s.id, s.words.clone(), None, w.clone()),
            })
            .collect()
    };
    for (_, words, queued, wakes) in &read {
        match queued {
            Some(id) => {
                remove(shared, &task.id, id, "read");
                person(shared, &task.id, words);
            }
            None => crate::subagents::delivered(shared, task, Some(run), wakes),
        }
    }
    if let Some(a) = lock(&shared.runs.active).get_mut(&task.id).filter(|a| &a.run == run) {
        a.steers.retain(|s| !read.iter().any(|r| r.0 == s.id));
    }
}

/// The steers a run that is ending never had consumed, and whether reports it carried were never read (its model never began):
/// taken from it before it lets go of its slot (only from this run).
pub fn take_unread(shared: &Shared, task: &TaskId, mine: &Arc<std::sync::atomic::AtomicBool>) -> (Vec<Steer>, bool) {
    let mut active = lock(&shared.runs.active);
    let Some(a) = active.get_mut(task).filter(|a| Arc::ptr_eq(&a.cancelled, mine)) else { return (Vec::new(), false) };
    let steers = std::mem::take(&mut a.steers);
    let reports = !std::mem::take(&mut a.carried).is_empty() || steers.iter().any(|s| matches!(s.what, Steered::Wake(_)));
    (steers, reports)
}

/// What the run did not read comes back. The person's words: queued after a run that ended well (they go next, as any queued
/// message), held as "Not read" after a stop or a failure (Send sends them). Reports stay waiting, so the thread is woken with them.
pub fn put_back(shared: &Shared, task: &TaskId, unread: &[Steer], well: bool) {
    for s in unread {
        if let Steered::Person(id) = &s.what {
            set_kind(shared, task, id, if well { QueuedKind::Queued } else { QueuedKind::Unread });
        }
    }
}

/// A run ended: the next waiting message starts a run when this one ended well (done, a question, resting on its kittens, or the
/// interrupt that makes room for the words). After a stop or a failure the list is held for the person: nothing is sent that they did
/// not ask for, and an interrupt that was stopped becomes a queued message. Returns whether a run was started.
pub fn after_run(shared: &Arc<Shared>, task: &TaskId) -> bool {
    if shared.stopping.load(Ordering::SeqCst) {
        return false;
    }
    let (status, waiting) = {
        let core = lock(&shared.core);
        let Some(t) = core.store.get_task(task).ok().flatten() else { return false };
        (t, core.store.queued_of(task).unwrap_or_default())
    };
    if waiting.is_empty() {
        return false;
    }
    let go = matches!(status.status, TaskStatus::Done | TaskStatus::Asked | TaskStatus::Interrupted | TaskStatus::Waiting);
    if !go {
        hold(shared, task, &waiting);
        return false;
    }
    // The interrupt's words first, then the oldest queued.
    let Some(next) = waiting.iter().find(|q| q.kind == QueuedKind::Interrupting).or_else(|| waiting.iter().find(|q| q.kind == QueuedKind::Queued)).cloned() else {
        hold(shared, task, &waiting);
        return false;
    };
    match runs::start(shared, status, Some(next.words.clone())) {
        Ok(_) => {
            remove(shared, task, &next.id, "sent");
            hold(shared, task, &waiting.into_iter().filter(|q| q.id != next.id).collect::<Vec<_>>());
            true
        }
        Err(_) => {
            // A run started meanwhile (the person sent words at rest): it takes the next turn.
            hold(shared, task, &waiting);
            false
        }
    }
}

/// Interrupts that will not go ahead are held as queued messages.
fn hold(shared: &Shared, task: &TaskId, waiting: &[Queued]) {
    for q in waiting.iter().filter(|q| q.kind == QueuedKind::Interrupting) {
        set_kind(shared, task, &q.id, QueuedKind::Queued);
    }
}

/// At a start and at a stop: what was being read or interrupted when the daemon went is not any more. A steer whose echo never came
/// may not have been read: it is held as "Not read" for the person; an interrupt that never went through is held as queued.
pub fn settle_at_stop(core: &mut Core) {
    let Ok(all) = core.store.queued_all() else { return };
    let now = core.now();
    for q in all {
        match q.kind {
            QueuedKind::Steered => {
                let _ = core.store.set_queued_kind(&q.id, QueuedKind::Unread, now);
            }
            QueuedKind::Interrupting => {
                let _ = core.store.set_queued_kind(&q.id, QueuedKind::Queued, now);
            }
            QueuedKind::Queued | QueuedKind::Unread => {}
        }
    }
}
