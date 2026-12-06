//! Editing a message you sent (docs/knowledge/composer.md, "Editing a message you sent"; protocol 55).
//!
//! The person's most recent message, once the run it started has ended, can be replaced. Saving:
//!
//! 1. refuses in words unless the message is the last one and its run the thread's newest and ended (`neko_protocol::edits::can_edit`);
//! 2. undoes that run's files with the one Undo there is (`undo.md`), back to the run's start checkpoint, and is refused when Undo cannot
//!    (a commit the run made, a landing, a newer commit, files changed since): nothing is changed then;
//! 3. starts a new run whose conversation is a fork of the session *before* the edited run (`--resume <that session> --fork-session`), or a
//!    fresh session when the edited message was the thread's first, and sends the edited words as its turn;
//! 4. stores `PartBody::Edited { from_run, to_run }`, which keeps the old message and its run as an earlier version, read-only.
//!
//! Claude Code cannot be asked to rewind a session to just before a message (`--resume-session-at` is hidden and Neko keeps no message ids), so
//! the edit forks from the end of the run before: exactly what the agent saw before this message.

use std::sync::Arc;

use neko_core::conductor::Out;
use neko_protocol::attach::AttachmentIn;
use neko_protocol::edits::{self, Edit};
use neko_protocol::undo::{self, Action};
use neko_protocol::{Change, ErrorCode, Part, PartBody, PartId, Reply, RunId, SendFate, TaskId, UndoState};

use crate::server::{Shared, lock};

/// What the next run of a thread started from an edit: the run it replaces, and the conversation before it (None: a fresh one).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditBase {
    pub from: RunId,
    pub session: Option<String>,
}

fn refused(words: impl Into<String>) -> Reply {
    Reply::error(ErrorCode::Refused, words)
}

/// What undoing the edited run takes.
enum Needs {
    /// Its files are already as they were before it (it changed nothing, was undone, or was reverted).
    Nothing,
    Undo,
}

/// `Request::EditMessage`.
pub fn edit(shared: &Arc<Shared>, task_id: TaskId, run: RunId, words: String, items: Vec<AttachmentIn>) -> Reply {
    if words.len() > neko_protocol::MAX_WORDS_BYTES {
        return Reply::error(ErrorCode::InvalidWords, "That is too long to send. Put the long part in a file.");
    }
    if words.trim().is_empty() && items.is_empty() {
        return Reply::error(ErrorCode::InvalidWords, "Type something first.");
    }
    let Some(task) = lock(&shared.core).store.get_task(&task_id).ok().flatten() else {
        return Reply::error(ErrorCode::NotFound, "There is no such thread.");
    };
    if task.subagent.is_some() {
        return refused("A kitten's messages are its thread's, so they cannot be edited here. Say it in the thread.");
    }
    if let Some(held) = crate::account::hold(shared) {
        return held;
    }
    if lock(&shared.runs.active).contains_key(&task_id) {
        return Reply::error(ErrorCode::Busy, "Neko is working on this thread. Edit the message when the run ends, or stop it first.");
    }
    let (runs, parts) = {
        let core = lock(&shared.core);
        (core.store.runs_of(&task_id).unwrap_or_default(), core.store.parts_of(&task_id).unwrap_or_default())
    };
    let Some(at) = runs.iter().position(|r| r.id == run) else { return Reply::error(ErrorCode::NotFound, "There is no such run.") };
    match edits::can_edit(&parts, &runs, &run, false) {
        Edit::Yes => {}
        Edit::Wait(why) | Edit::No(why) => return refused(format!("{why}.")),
    }
    // A thread's first message is the thread's own words (no part of its own); a round or a cat that started the thread wrote them, not the person.
    let head = !parts.iter().any(|p| edits::started(p) == Some(&run));
    if head && (task.round.is_some() || task.started_by.is_some() || task.cattain) {
        return refused("This thread was started by something else, not by a message of yours, so there is nothing to edit.");
    }
    // The attachments the words keep must still be there (a thread's folder is tidied away after a run that changed nothing, and takes `.neko/` with it).
    let gone: Vec<String> = neko_protocol::attach::split(&words).1.into_iter().filter(|a| !std::path::Path::new(&a.path).is_file()).map(|a| a.name()).collect();
    if !gone.is_empty() {
        return refused(format!("{} {} no longer in the thread's folder, so the message cannot keep {}. Take {} off the message, or add {} again, then save.", gone.join(", "), if gone.len() == 1 { "is" } else { "are" }, if gone.len() == 1 { "it" } else { "them" }, if gone.len() == 1 { "it" } else { "them" }, if gone.len() == 1 { "it" } else { "them" }));
    }
    // What undoing the run takes, from the same offers its card shows.
    let landed = undo::landed_ms(&parts);
    let offer = undo::offers_after(&runs, &landed).remove(at);
    let state = runs[at].undo.as_ref().map(|u| u.state);
    let needs = match (offer.action, state) {
        (None, Some(UndoState::Reverted)) => Needs::Nothing,
        (None, _) if offer.line.is_none() => Needs::Nothing,
        (Some((Action::Redo, _)), _) => Needs::Nothing,
        (Some((Action::Undo, true)), _) if runs[at].undo.as_ref().is_some_and(|u| u.committed) => {
            return refused("That run committed its work. Undo it from its card first (it asks before moving the branch back), then edit the message.");
        }
        (Some((Action::Undo, true)), _) => Needs::Undo,
        (Some((Action::Revert, _)), _) => return refused("That run committed on a branch that is not Neko's own, so its files cannot be put back by Neko. Revert the commits first, then edit the message."),
        _ => return refused(format!("The run's files cannot be put back now, so the message cannot be edited. {}", offer.line.unwrap_or_default()).trim().to_owned()),
    };
    // The attachments are kept (copied into the thread's folder) before anything is changed, so a refused one leaves everything as it was.
    let words = match crate::attach::prepare(shared, &task_id, words, items) {
        Ok(w) => w,
        Err(r) => return r,
    };
    let base = edits::base_session(&runs, &edits::superseded(&parts), &run);
    let mut undone = false;
    if matches!(needs, Needs::Undo) {
        match crate::undo::undo_run(shared, &task_id, &run, false, false, false) {
            Reply::Ok => undone = true,
            Reply::ChangedSince { files } => {
                let shown: Vec<String> = files.iter().take(5).cloned().collect();
                let more = if files.len() > shown.len() { format!(" and {} more", files.len() - shown.len()) } else { String::new() };
                return refused(format!("These files changed since that run: {}{more}. Neko does not write over them, so the message was not edited. Undo the run from its card (it asks first), then edit.", shown.join(", ")));
            }
            Reply::Error { code, message } => return Reply::Error { code, message: format!("{message} The message was not edited.") },
            other => return other,
        }
    }
    lock(&shared.runs.editing).insert(task_id.clone(), EditBase { from: run.clone(), session: base });
    let fresh = lock(&shared.core).store.get_task(&task_id).ok().flatten().unwrap_or(task);
    let sent = crate::queue::send(shared, fresh, words, neko_protocol::SendMode::default());
    let Reply::Sent { fate: SendFate::Started { run: new } } = &sent else {
        lock(&shared.runs.editing).remove(&task_id);
        return match sent {
            Reply::Error { code, message } if undone => Reply::Error { code, message: format!("{message} The run's files were put back; Redo on its card brings them back.") },
            other => other,
        };
    };
    let outs = {
        let mut core = lock(&shared.core);
        let now = core.now();
        let p = Part { id: PartId(core.new_id("part")), task: task_id.clone(), run: Some(new.clone()), seq: core.store.next_part_seq(&task_id).unwrap_or(1), at_ms: now, ended_ms: Some(now), body: PartBody::Edited { from_run: run, to_run: new.clone() } };
        core.store.insert_part(&p, now).map(|rev| vec![Out::Change(rev, Change::PartChanged { part: p })]).unwrap_or_default()
    };
    crate::runs::push(shared, &task_id, outs, None);
    sent
}
