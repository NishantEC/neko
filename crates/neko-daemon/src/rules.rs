//! The "always" rules of a thread, listed and taken away (docs/knowledge/permissions.md, "Rules in this thread").
//!
//! A rule is what an "Always allow" answer stored: the programs, folder, host or tool it covers, for the thread and its kittens. The
//! person's own connection lists them (`get_rules`) and removes one (`remove_rule`); nothing a run holds can. A removed rule is read
//! at the very next request (`Store::always_rules` skips it), so the same step asks again.

use neko_protocol::{Change, ErrorCode, PermissionId, Reply, Rule, ServerMessage, TaskId};

use crate::server::{Shared, lock};

/// The rules a thread (and its kittens) still have, oldest first.
pub fn get(shared: &Shared, task: &TaskId) -> Reply {
    match lock(&shared.core).store.rules_of(task) {
        Ok(rows) => Reply::Rules { task: task.clone(), rules: rows.into_iter().map(|p| Rule { permission: p.id, task: p.task, words: p.always, at_ms: p.answered_ms.unwrap_or(p.asked_ms) }).collect() },
        Err(e) => Reply::error(ErrorCode::Internal, e.to_string()),
    }
}

/// Takes the rule an answer made away. Every screen hears the answer again, now with `removed`.
pub fn remove(shared: &Shared, permission: &PermissionId) -> Reply {
    let mut core = lock(&shared.core);
    let now = core.now();
    match core.store.remove_rule(permission, now) {
        Ok(gone) if !gone.is_empty() => {
            for (p, revision) in gone {
                shared.broadcast(&ServerMessage::Event { revision, change: Change::PermissionChanged { permission: p } });
            }
            Reply::Ok
        }
        Ok(_) => Reply::error(ErrorCode::NotFound, "There is no such rule: it was removed already."),
        Err(e) => Reply::error(ErrorCode::Internal, e.to_string()),
    }
}
