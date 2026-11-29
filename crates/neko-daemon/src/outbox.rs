//! The Outbox's two requests (docs/knowledge/outbox.md): the person's answer to a draft card, and the sent ledger.
//!
//! A draft is answered here and nowhere else, and only by a request that arrived on the person's own connection: the app's WebSocket,
//! which needs the install token. A cat, a kitten, a round, a plugin and Neko's own tool server never hold that token: a run's hook
//! secret can only put a step to the person (`hook.rs`), and a run's tool-server secret reaches only the tools `mcp_server.rs`
//! serves, none of which answers a draft.

use neko_core::conductor::AnswerError;
use neko_protocol::{ErrorCode, PermissionId, Reply};
use serde_json::Value;

use crate::runs::{self, Active};
use crate::server::{Shared, lock};

/// The most the ledger lists at once.
const MOST: usize = 500;

/// Send (the input as the person left it, or as drafted) or Skip on a draft card.
pub fn answer(shared: &Shared, perm: &PermissionId, send: bool, input: Option<Value>) -> Reply {
    let Ok(Some(p)) = lock(&shared.core).store.get_permission(perm) else { return Reply::error(ErrorCode::NotFound, "There is no such draft.") };
    if p.draft.is_none() {
        return Reply::error(ErrorCode::NotFound, "There is no such draft.");
    }
    let (book, control) = match lock(&shared.runs.active).get(&p.task) {
        Some(Active { book: Some(b), control, .. }) => (b.clone(), control.clone()),
        _ => return Reply::error(ErrorCode::AlreadyAnswered, "This draft has expired: its run has ended. Nothing was sent."),
    };
    let mut b = lock(&book);
    let mut core = lock(&shared.core);
    let now = core.now();
    match b.answer_draft(&mut core, perm, send, input, now) {
        Ok(outs) => {
            runs::push(shared, &p.task, outs, control.as_ref());
            Reply::Ok
        }
        Err(AnswerError::NotFound | AnswerError::IsDraft) => Reply::error(ErrorCode::NotFound, "There is no such draft."),
        Err(AnswerError::Settled) => Reply::error(ErrorCode::AlreadyAnswered, "This draft was already answered, or it expired. Nothing more was sent."),
        Err(AnswerError::Behind) => Reply::error(ErrorCode::Refused, "Answer the draft before this one first: drafts of one cat go one at a time."),
        Err(AnswerError::TooLong) => Reply::error(ErrorCode::InvalidWords, "That is too long to send. Shorten it."),
        Err(AnswerError::Store(e)) => Reply::error(ErrorCode::Internal, e.to_string()),
    }
}

/// What Neko sent for the person, newest first.
pub fn ledger(shared: &Shared, limit: Option<u32>) -> Reply {
    let n = limit.map_or(50, |l| l as usize).clamp(1, MOST);
    match lock(&shared.core).store.ledger(n) {
        Ok(entries) => Reply::Ledger { entries },
        Err(e) => Reply::error(ErrorCode::Internal, e.to_string()),
    }
}
