//! Fork a thread (docs/knowledge/side-and-fork.md): a new thread in the same project that starts from a finished run of another.
//!
//! * **Its conversation** is the source's session forked (`--resume <session> --fork-session`) when its first run starts, or, with a
//!   summary, a fresh session whose first message holds a summary Neko wrote with no model (`neko_core::forks::summary`). Nothing runs
//!   until the person writes in the new thread.
//! * **Its files** are its own copy: a worktree on a branch of its own, started from the *end checkpoint* of that run
//!   (`undo.md`), so the code is what the conversation had then. A thread that does not work in a git worktree of its own has no
//!   such checkpoint in a repository, and is refused with words.
//! * **The CLI is not asked to cut its history** at the run (`--resume-session-at` is hidden from `claude --help` and unproven): a fork
//!   from the newest run is exact; from an earlier run it carries the whole conversation and says so to the agent (`earlier_note`), and
//!   the thread's line says it too.

use std::sync::Arc;

use neko_core::conductor::Out;
use neko_core::forks::{self, Fork};
use neko_core::workplace;
use neko_protocol::{Change, ErrorCode, Part, PartBody, PartId, Reply, RunId, RunStatus, ServerMessage, Task, TaskId};

use crate::server::{Shared, lock};

fn refused(words: impl Into<String>) -> Reply {
    Reply::error(ErrorCode::Refused, words)
}

fn part(shared: &Shared, task: &Task, body: PartBody) {
    let outs = {
        let mut core = lock(&shared.core);
        let now = core.now();
        let p = Part { id: PartId(core.new_id("part")), task: task.id.clone(), run: None, seq: core.store.next_part_seq(&task.id).unwrap_or(1), at_ms: now, ended_ms: Some(now), body };
        core.store.insert_part(&p, now).map(|rev| vec![Out::Change(rev, Change::PartChanged { part: p })]).unwrap_or_default()
    };
    crate::runs::push(shared, &task.id, outs, None);
}

/// Forks `task_id` at the end of `run` (None: its newest run that has ended).
pub fn fork(shared: &Arc<Shared>, task_id: &TaskId, run: Option<RunId>, summary: bool) -> Reply {
    let Some(source) = lock(&shared.core).store.get_task(task_id).ok().flatten() else {
        return Reply::error(ErrorCode::NotFound, "There is no such thread.");
    };
    if source.subagent.is_some() {
        return refused("A kitten cannot be forked: it is one part of its thread's work. Fork the thread.");
    }
    if source.cat.is_some() || source.cattain {
        return refused("A cat's threads cannot be forked yet.");
    }
    if let Some(held) = crate::account::hold(shared) {
        return held;
    }
    let (runs, parts, checkpoints, place) = {
        let core = lock(&shared.core);
        (core.store.runs_of(task_id).unwrap_or_default(), core.store.parts_of(task_id).unwrap_or_default(), core.store.checkpoints_of(task_id).unwrap_or_default(), core.store.place(task_id).ok().flatten())
    };
    let ended = |r: &neko_protocol::Run| !matches!(r.status, RunStatus::Running);
    let at = match &run {
        Some(id) => runs.iter().position(|r| &r.id == id),
        None => runs.iter().rposition(ended),
    };
    let Some(at) = at else { return refused("There is no finished run to fork from yet.") };
    let chosen = &runs[at];
    if !ended(chosen) {
        return refused("That run is still working. Fork from a run that has finished.");
    }
    // Its files: the end checkpoint of that run, in the repository (a worktree of the thread's own).
    let Some(end) = checkpoints.iter().rev().find(|c| c.run == chosen.id && c.kind == neko_core::history::END && c.state == "kept") else {
        return refused("Neko has no snapshot of the files at the end of that run, so a fork would not have its code.");
    };
    if !matches!((&place, end.place), (Some(p), neko_core::checkpoint::Kind::Repo) if p.repo.is_some() && !p.plain) {
        return refused("Forking needs a thread that works in a git project, so the new thread can have a copy of its files.");
    }
    let Some(folder) = source.folder.clone() else { return refused("Forking needs a project folder.") };
    // The conversation at that run: its own session, or the one it continued (a resumed run keeps its session's id).
    let old = neko_protocol::edits::superseded(&parts);
    let session = if summary { None } else { neko_protocol::edits::newest_session(&runs[..=at], &old) };
    if !summary && session.is_none() {
        return refused("That run has no conversation to fork. Fork with a summary instead.");
    }
    // The newest run is the one a whole-conversation fork is exact for.
    let exact = at + 1 == runs.len() || summary;
    let context = if summary {
        let mut files: Vec<String> = Vec::new();
        for r in runs.iter().take(at + 1) {
            if let Ok(s) = crate::undo::summary(shared, task_id, Some(r.id.clone()), neko_protocol::DiffSource::Run) {
                for f in s.files {
                    if !files.contains(&f.path) {
                        files.push(f.path);
                    }
                }
            }
        }
        Some(forks::summary(&source, &parts, &runs, &chosen.id, &files))
    } else if !exact {
        Some(forks::earlier_note(&format!("the end of the thread's run {} of {}", at + 1, runs.len())))
    } else {
        None
    };
    let note = (!exact).then(|| "Carries the whole conversation: it goes on past that run. The files are as that run left them.".to_owned());
    // The new thread: in the same project, no cat, its own worktree started from that checkpoint.
    let words = format!("Fork of {}", source.title);
    let made = {
        let mut core = lock(&shared.core);
        let made = core.create_task_placed(&words, Some(source.workspace.as_str()), None, &workplace::Placement::default());
        if let Ok((task, revision)) = &made {
            shared.broadcast(&ServerMessage::Event { revision: *revision, change: Change::TaskCreated { task: task.clone() } });
        }
        made
    };
    let task = match made {
        Ok((task, _)) => task,
        Err(e) => return refused(e.to_string()),
    };
    let place = match workplace::prepare_from_commit(&shared.runs.data_dir, &task.id, &folder, &end.commit) {
        Ok(p) => p,
        Err(e) => {
            let _ = crate::runs::remove_task(shared, &task.id);
            return refused(match e {
                workplace::PlaceError::Gone(f) => format!("The folder {f} is gone."),
                workplace::PlaceError::Other(w) => w,
            });
        }
    };
    let carried = context.clone().filter(|_| summary);
    {
        let mut core = lock(&shared.core);
        let now = core.now();
        let _ = core.store.set_place(&task.id, &place, now);
        let fork = Fork { task: task.id.clone(), source: source.id.clone(), run: Some(chosen.id.clone()), session, context, summary, made_ms: now };
        if let Err(e) = core.store.insert_fork(&fork) {
            drop(core);
            let _ = crate::runs::remove_task(shared, &task.id);
            return Reply::error(ErrorCode::Internal, e.to_string());
        }
    }
    let at_ms = chosen.ended_ms.unwrap_or(chosen.started_ms);
    part(shared, &task, PartBody::Forked { into: false, thread: source.id.clone(), title: source.title.clone(), run: Some(chosen.id.clone()), at_ms, summary, note: note.clone(), carried });
    part(shared, &source, PartBody::Forked { into: true, thread: task.id.clone(), title: task.title.clone(), run: Some(chosen.id.clone()), at_ms, summary, note, carried: None });
    match lock(&shared.core).store.get_task(&task.id) {
        Ok(Some(t)) => Reply::Task { task: t },
        _ => Reply::Task { task },
    }
}
