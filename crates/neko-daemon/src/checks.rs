//! Checks after a run (docs/knowledge/checks.md): the project's own commands, run by Neko when the agent has ended a run that changed
//! files, one after another, with a time limit each. A failure goes back to the agent as a follow-up (at most three tries in a row);
//! the third failure goes to the person (Needs you: Try again, Leave it). Every run that had checks ends with a Proof card.
//!
//! The checks run inside the run's own slot, after its agent ended and before its end checkpoint, so a formatter's files belong to the
//! run (undo.md), the run counts as one running thread, Stop reaches them, and the report of a kitten goes up after them. They run as
//! Neko's own processes under the run guard, never through the agent, so they never ask for permission (permissions.md).

use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use neko_core::Place;
use neko_core::checks::{self as core_checks, Job};
use neko_protocol::checks::{self, CheckResult, CheckState, ChecksAnswer, Proof, ProofState, ProjectChecks};
use neko_protocol::{Change, ErrorCode, FailureKind, Part, PartBody, PartId, Reply, Request, RunId, ServerMessage, Task, TaskId, TaskStatus, Tone};

use crate::server::{Shared, lock};

/// A thread's place in a chain of follow-ups is a settings row (`neko_core::checks::Chain`), so a restart does not begin the count
/// of three again.
fn chain(shared: &Shared, task: &TaskId) -> Option<core_checks::Chain> {
    lock(&shared.core).store.checks_chain(&task.0).ok().flatten()
}

fn set_chain(shared: &Shared, task: &TaskId, c: Option<&core_checks::Chain>) {
    let _ = lock(&shared.core).store.set_checks_chain(&task.0, c);
}

/// What the checks of one run came to.
pub struct Checked {
    /// Stop was pressed (or the daemon is quitting) while the checks ran.
    pub stopped: bool,
    /// The daemon is stopping.
    pub quitting: bool,
    /// The checks failed and the agent is to be told: the thread rests until the follow-up starts.
    pub rests: bool,
    /// The third round failed: the thread ends `Failed` and Needs you says so.
    pub gave_up: bool,
}

/// The tries a run's chain used before it: 0 for a run the person (or a round) started. Called when a run begins, so a message the
/// person sent ends a chain that was only owed its follow-up. A chain whose follow-up was sent stays (a run cut off by a restart is
/// still in it), and `chained` says the run is checked whatever it changed.
pub fn begin(shared: &Shared, task: &TaskId) -> (u32, bool) {
    match chain(shared, task) {
        Some(c) if c.sent => (c.round, true),
        Some(_) => {
            set_chain(shared, task, None);
            (0, false)
        }
        None => (0, false),
    }
}

/// How long one check may run: the project's limit, or a test's.
fn limit(cfg: &ProjectChecks) -> Duration {
    match neko_core::dev::var("NEKO_CHECK_TIMEOUT_MS").and_then(|v| v.parse::<u64>().ok()) {
        Some(ms) => Duration::from_millis(ms),
        None => Duration::from_secs(cfg.timeout_secs.clamp(checks::MIN_TIMEOUT_SECS, checks::MAX_TIMEOUT_SECS)),
    }
}

fn changed(shared: &Shared, part: Part) {
    let mut core = lock(&shared.core);
    let now = core.now();
    if let Ok(revision) = core.store.update_part(&part, now) {
        drop(core);
        shared.broadcast(&ServerMessage::Event { revision, change: Change::PartChanged { part } });
    }
}

fn add(shared: &Shared, task: &TaskId, run: Option<&RunId>, proof: Proof) -> Option<Part> {
    let mut core = lock(&shared.core);
    let now = core.now();
    let seq = core.store.next_part_seq(task).ok()?;
    let ended = (proof.state != ProofState::Running).then_some(now);
    let part = Part { id: PartId(core.new_id("part")), task: task.clone(), run: run.cloned(), seq, at_ms: now, ended_ms: ended, body: PartBody::Checks { proof } };
    let revision = core.store.insert_part(&part, now).ok()?;
    drop(core);
    shared.broadcast(&ServerMessage::Event { revision, change: Change::PartChanged { part: part.clone() } });
    Some(part)
}

fn notice(shared: &Shared, task: &Task, tone: Tone, text: String, next: Option<String>, failure: Option<FailureKind>) {
    let mut core = lock(&shared.core);
    if let Ok(outs) = neko_core::conductor::standalone_notice(&mut core, task, tone, text, next, failure) {
        crate::runs::push(shared, &task.id, outs, None);
    }
}

/// The folder's tree now, for comparing with another or with a checkpoint's; None when it cannot be taken.
fn tree_now(shared: &Shared, f: &neko_core::checkpoint::Folder) -> Option<String> {
    neko_core::checkpoint::tree_now(f, &neko_core::checkpoint::tmp_dir(&shared.runs.data_dir), &shared.runs.undo_limits).ok()
}

/// Whether the run changed files: its tree now differs from its start checkpoint's (with no start checkpoint, the branch's own changes decide).
pub fn run_changed(shared: &Shared, owner: &TaskId, place: &Place, run: &RunId) -> bool {
    let folder = neko_core::checkpoint::folder_for(&shared.runs.data_dir, owner, place).ok();
    let start = lock(&shared.core).store.checkpoint_of_run(run, neko_core::history::START).ok().flatten();
    match (folder.as_ref().and_then(|f| tree_now(shared, f)), &start) {
        (Some(now), Some(s)) => now != s.tree,
        _ => neko_core::workplace::changes(place).is_some_and(|c| c.files > 0),
    }
}

/// After a run's agent ended well: runs the project's checks when they are on and the run changed files, writes the Proof card, and
/// decides what comes next. `owner` is the task whose folder `place` is. Returns None when no check ran (no card, nothing said). When
/// the checks failed and the agent may try again, the follow-up waits in the hub (`take_followup`); `Some(.., rests: true)` says so.
#[allow(clippy::too_many_arguments)]
pub fn after_agent(shared: &Arc<Shared>, task: &Task, owner: &TaskId, place: &Place, run: &RunId, used: (u32, bool), cancelled: &std::sync::atomic::AtomicBool) -> Option<Checked> {
    let c = checked(shared, task, owner, place, run, used, cancelled);
    // The chain goes on only while a follow-up is owed: a pass, a give-up, a Stop or no check at all ends it.
    if !c.as_ref().is_some_and(|c| c.rests) {
        set_chain(shared, &task.id, None);
    }
    c
}

#[allow(clippy::too_many_arguments)]
fn checked(shared: &Arc<Shared>, task: &Task, owner: &TaskId, place: &Place, run: &RunId, (used, chained): (u32, bool), cancelled: &std::sync::atomic::AtomicBool) -> Option<Checked> {
    // A kitten that shares its thread's folder changes nothing there (it is read-only); a kitten with a copy of its own is checked
    // before its report goes up.
    if task.subagent.as_ref().is_some_and(|s| s.placement == neko_protocol::SubPlace::Shared) {
        return None;
    }
    let dir = Path::new(&place.workdir);
    if !dir.is_dir() {
        return None;
    }
    let (cfg, detected) = {
        let core = lock(&shared.core);
        (core.store.checks_config(&task.workspace).unwrap_or_default(), core_checks::detect(dir))
    };
    let resolved = cfg.resolve(&task.workspace, detected);
    // Only a run that changed files is checked; the run that follows a failed check is checked whatever it changed (a fix that changed
    // nothing must not leave the failed card as the last word).
    let folder = neko_core::checkpoint::folder_for(&shared.runs.data_dir, owner, place).ok();
    let start = lock(&shared.core).store.checkpoint_of_run(run, neko_core::history::START).ok().flatten();
    let now_tree = folder.as_ref().and_then(|f| tree_now(shared, f));
    let changed_files = match (&now_tree, &start) {
        (Some(now), Some(s)) => *now != s.tree,
        // No start checkpoint (undo was not available): the branch's own changes say whether files changed.
        _ => neko_core::workplace::changes(place).is_some_and(|c| c.files > 0),
    };
    if !changed_files && !chained {
        return None;
    }
    let mut before = now_tree.unwrap_or_default();
    if resolved.checks.is_empty() {
        return None;
    }
    if !cfg.on {
        // Off: the one quiet offer, once for the project, in a thread (a kitten's copy never offers).
        if !cfg.offered && task.subagent.is_none() && resolved.checks.iter().any(|c| c.enabled) {
            let results = resolved.checks.iter().map(|c| CheckResult { name: c.name.clone(), command: c.command.clone(), state: CheckState::Waiting, exit: None, ms: 0, output: String::new(), changed: 0 }).collect();
            if add(shared, &task.id, Some(run), Proof { state: ProofState::Offer, round: 1, current: 0, results, answered: false }).is_some() {
                let mut core = lock(&shared.core);
                let mut c = core.store.checks_config(&task.workspace).unwrap_or_default();
                c.offered = true;
                let _ = core.store.set_checks_config(&task.workspace, &c);
            }
        }
        return None;
    }
    let enabled: Vec<_> = resolved.checks.iter().filter(|c| c.enabled).cloned().collect();
    if enabled.is_empty() {
        return None;
    }
    let round = used + 1;
    let mut proof = Proof {
        state: ProofState::Running,
        round,
        current: 1,
        results: enabled.iter().map(|c| CheckResult { name: c.name.clone(), command: c.command.clone(), state: CheckState::Waiting, exit: None, ms: 0, output: String::new(), changed: 0 }).collect(),
        answered: false,
    };
    let mut part = add(shared, &task.id, Some(run), proof.clone())?;
    let guard = std::env::current_exe().unwrap_or_default();
    let timeout = limit(&resolved);
    let stop = || cancelled.load(Ordering::SeqCst) || shared.stopping.load(Ordering::SeqCst);
    for (i, check) in enabled.iter().enumerate() {
        if stop() {
            break;
        }
        proof.current = i as u32 + 1;
        proof.results[i].state = CheckState::Running;
        part.body = PartBody::Checks { proof: proof.clone() };
        changed(shared, part.clone());
        let job = Job { check, dir, timeout, guard: &guard };
        let mut last = 0u64;
        let mut tick = |ms: u64| {
            if ms >= last + 1000 {
                last = ms;
                proof.results[i].ms = ms;
                part.body = PartBody::Checks { proof: proof.clone() };
                changed(shared, part.clone());
            }
        };
        let mut result = core_checks::run(&job, &stop, &mut tick);
        // What the command wrote to the folder (a formatter) belongs to the run: its end checkpoint comes after.
        if let Some(f) = &folder
            && let Some(after) = tree_now(shared, f)
        {
            if !before.is_empty() && after != before {
                result.changed = neko_core::checkpoint::differing(f, &before, &after).map_or(0, |d| d.len() as u32);
            }
            before = after;
        }
        proof.results[i] = result;
    }
    // What never ran stays waiting; a stop says so.
    let quitting = shared.stopping.load(Ordering::SeqCst);
    let stopped = cancelled.load(Ordering::SeqCst) || quitting;
    if stopped {
        if let Some(r) = proof.results.iter_mut().find(|r| r.state == CheckState::Running) {
            r.state = CheckState::Stopped;
        }
        for r in proof.results.iter_mut().filter(|r| r.state == CheckState::Waiting) {
            r.state = CheckState::Stopped;
        }
    }
    proof.state = ProofState::Done;
    proof.current = 0;
    part.body = PartBody::Checks { proof: proof.clone() };
    part.ended_ms = Some(lock(&shared.core).now());
    changed(shared, part);
    // What next: the agent hears what failed, unless it tried three times, the person stopped it, or the daemon is going.
    let failed = proof.failures().next().is_some();
    let (mut rests, mut gave_up) = (false, false);
    if failed && !stopped {
        if round < checks::MAX_ROUNDS {
            set_chain(shared, &task.id, Some(&core_checks::Chain { round, words: checks::failure_message(&proof), sent: false }));
            rests = true;
        } else {
            give_up(shared, task, &proof);
            gave_up = true;
        }
    }
    Some(Checked { stopped, quitting, rests, gave_up })
}

/// The third failure: Needs you says so, with the output, and offers Try again and Leave it. The notice is the newest error of the
/// thread; the run's end writes the thread's status `Failed` right after.
fn give_up(shared: &Shared, task: &Task, proof: &Proof) {
    notice(shared, task, Tone::Error, "Checks still failing after 3 tries".to_owned(), Some(checks::giving_up_next(proof)), Some(FailureKind::ChecksFailing));
}

/// Whether the newest error notice of a thread says its checks gave up (the thread ends `Failed`, not `Done`).
pub fn gave_up(shared: &Shared, task: &TaskId) -> bool {
    let core = lock(&shared.core);
    core.store.newest_error_notice(task).ok().flatten().is_some_and(|p| matches!(&p.body, PartBody::Notice { failure: Some(FailureKind::ChecksFailing), .. }))
}

/// After a run was released and no queued message started one: sends the agent what failed. Returns whether a run started.
pub fn followup(shared: &Arc<Shared>, task: &TaskId) -> bool {
    if shared.stopping.load(Ordering::SeqCst) {
        return false;
    }
    let Some(p) = chain(shared, task).filter(|c| !c.sent) else { return false };
    let Some(t) = lock(&shared.core).store.get_task(task).ok().flatten() else { return false };
    notice(shared, &t, Tone::Info, format!("Checks failed. Sending what they said back to Claude (try {} of {}).", p.round + 1, checks::MAX_ROUNDS), None, None);
    set_chain(shared, task, Some(&core_checks::Chain { round: p.round, words: String::new(), sent: true }));
    match crate::runs::start_shown(shared, t.clone(), p.words) {
        Ok(_) => true,
        Err(_) => {
            // Nothing started (a run began meanwhile, or it could not): the thread does not wait for a follow-up that is not coming.
            set_chain(shared, task, None);
            let mut core = lock(&shared.core);
            let now = core.now();
            if lock(&shared.runs.active).contains_key(task) {
                return false;
            }
            if let Ok((t, rev)) = core.store.set_task_status(task, TaskStatus::Done, now) {
                drop(core);
                shared.broadcast(&ServerMessage::Event { revision: rev, change: Change::TaskUpdated { task: t } });
            }
            false
        }
    }
}

/// The newest Proof of a thread.
fn newest_proof(shared: &Shared, task: &TaskId) -> Option<Proof> {
    lock(&shared.core).store.parts_of(task).ok()?.into_iter().rev().find_map(|p| match p.body {
        PartBody::Checks { proof } if proof.state == ProofState::Done => Some(proof),
        _ => None,
    })
}

/// At the daemon's start: a thread that was owed its follow-up when the last daemon stopped gets it now.
pub fn resume(shared: &Arc<Shared>) {
    let owed = lock(&shared.core).store.checks_chains_owed().unwrap_or_default();
    for (task, _) in owed {
        let task = TaskId(task);
        // A thread that is not resting (Waiting) is not owed anything any more.
        if lock(&shared.core).store.get_task(&task).ok().flatten().is_some_and(|t| t.status == TaskStatus::Waiting) {
            followup(shared, &task);
        } else {
            set_chain(shared, &task, None);
        }
    }
}

/// A press in Needs you on a thread whose checks gave up.
pub fn answer(shared: &Arc<Shared>, task: &TaskId, answer: ChecksAnswer) -> Reply {
    let Some(t) = lock(&shared.core).store.get_task(task).ok().flatten() else { return Reply::error(ErrorCode::NotFound, "There is no such thread.") };
    if t.status != TaskStatus::Failed || !gave_up(shared, task) {
        return Reply::error(ErrorCode::Refused, "This thread's checks are not waiting for you.");
    }
    match answer {
        ChecksAnswer::TryAgain => {
            let Some(proof) = newest_proof(shared, task) else { return Reply::error(ErrorCode::Refused, "There is no failed check to send back.") };
            // A fresh chain: the agent gets three more tries.
            let words = checks::failure_message(&Proof { round: 0, ..proof });
            set_chain(shared, task, Some(&core_checks::Chain { round: 0, words: String::new(), sent: true }));
            match crate::runs::start_shown(shared, t, words) {
                Ok(run) => {
                    shared.needs_changed();
                    Reply::Sent { fate: neko_protocol::SendFate::Started { run } }
                }
                Err(r) => {
                    set_chain(shared, task, None);
                    r
                }
            }
        }
        ChecksAnswer::Leave => {
            let mut core = lock(&shared.core);
            let now = core.now();
            match core.store.set_task_status(task, TaskStatus::Done, now) {
                Ok((t, rev)) => {
                    drop(core);
                    shared.broadcast(&ServerMessage::Event { revision: rev, change: Change::TaskUpdated { task: t.clone() } });
                    notice(shared, &t, Tone::Info, "Left as it is. The checks were still failing.".to_owned(), None, None);
                    shared.needs_changed();
                    Reply::Ok
                }
                Err(e) => Reply::error(ErrorCode::Internal, e.to_string()),
            }
        }
    }
}

// ---- The Project page's requests -------------------------------------------------------------------------------------------------

fn folder_of(shared: &Shared, workspace: &str) -> Result<String, Reply> {
    match lock(&shared.core).store.get_workspace(workspace) {
        Ok(Some(w)) if w.is_active() => w.folder.ok_or_else(|| Reply::error(ErrorCode::NotFound, "This project has no folder.")),
        _ => Err(Reply::error(ErrorCode::NotFound, "There is no such project.")),
    }
}

fn view(shared: &Shared, workspace: &str, folder: &str) -> Reply {
    let core = lock(&shared.core);
    match core.store.checks_config(workspace) {
        Ok(cfg) => Reply::Checks { checks: cfg.resolve(workspace, core_checks::detect(Path::new(folder))) },
        Err(e) => Reply::error(ErrorCode::Internal, e.to_string()),
    }
}

/// The requests that read or change a project's checks. None: not one of them.
pub fn quick(shared: &Arc<Shared>, request: &Request) -> Option<Reply> {
    let (workspace, edit): (&str, Box<dyn Fn(&mut core_checks::Config, &ProjectChecks) -> Result<(), String>>) = match request {
        Request::GetChecks { workspace } => (workspace, Box::new(|_, _| Ok(()))),
        Request::SetChecksOn { workspace, on } => {
            let on = *on;
            (workspace, Box::new(move |c, _| {
                c.on = on;
                // Answering the offer either way ends it.
                c.offered = true;
                Ok(())
            }))
        }
        Request::SetCheckEnabled { workspace, check, enabled } => {
            let (id, enabled) = (check.clone(), *enabled);
            (workspace, Box::new(move |c, now| c.set_enabled(now, &id, enabled)))
        }
        Request::SaveCheck { workspace, check, name, command } => {
            let (id, name, command) = (check.clone(), name.clone(), command.clone());
            (workspace, Box::new(move |c, now| c.save(now, id.as_deref(), &name, &command).map(|_| ())))
        }
        Request::RemoveCheck { workspace, check } => {
            let id = check.clone();
            (workspace, Box::new(move |c, now| c.remove(now, &id)))
        }
        Request::ResetChecks { workspace } => (workspace, Box::new(|c, _| {
            c.reset();
            Ok(())
        })),
        Request::SetChecksTimeout { workspace, secs } => {
            let secs = *secs;
            (workspace, Box::new(move |c, _| {
                if !(checks::MIN_TIMEOUT_SECS..=checks::MAX_TIMEOUT_SECS).contains(&secs) {
                    return Err(format!("A check may run between {} seconds and {} hours.", checks::MIN_TIMEOUT_SECS, checks::MAX_TIMEOUT_SECS / 3600));
                }
                c.timeout_secs = Some(secs);
                Ok(())
            }))
        }
        Request::AnswerChecks { task, answer: a } => return Some(answer(shared, task, *a)),
        _ => return None,
    };
    let folder = match folder_of(shared, workspace) {
        Ok(f) => f,
        Err(r) => return Some(r),
    };
    let writes = !matches!(request, Request::GetChecks { .. });
    if writes {
        let mut core = lock(&shared.core);
        let cfg = core.store.checks_config(workspace).unwrap_or_default();
        let now = cfg.resolve(workspace, core_checks::detect(Path::new(&folder)));
        let mut next = cfg;
        if let Err(why) = edit(&mut next, &now) {
            return Some(Reply::error(ErrorCode::BadRequest, why));
        }
        if let Err(e) = core.store.set_checks_config(workspace, &next) {
            return Some(Reply::error(ErrorCode::Internal, e.to_string()));
        }
    }
    Some(view(shared, workspace, &folder))
}
