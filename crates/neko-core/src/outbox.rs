//! The Outbox, in the kernel (docs/knowledge/outbox.md, ADR 0003 "The Outbox rule"): which tools of a run send, post, message or pay for
//! the person, the order drafts are shown in (one at a time per cat), when an old draft from a run Neko started by itself expires, and
//! the words of the ledger.
//!
//! The rule it keeps, in every permission mode: a step a plugin declares as sending never goes ahead on a model's say-so, a policy's,
//! or a mode's. It waits for the person's own tap on Send in Neko's own window.

use std::collections::HashMap;

use neko_protocol::plugins::SendMode;
use neko_protocol::{Permission, Plugin, Task, TaskId};

use crate::{Store, StoreError};

/// How long an old draft from a run Neko started by itself waits for the person before it is skipped (12 hours).
/// `NEKO_OUTBOX_EXPIRE_MS` shortens it in tests.
pub const AUTO_EXPIRE_MS: u64 = 12 * 60 * 60 * 1000;

/// When a draft made now expires: `auto` is a run no person started just now (a round, a wake, a kitten). A run the person started
/// keeps its draft until the run ends.
pub fn expires_ms(now: i64, auto: bool) -> Option<i64> {
    auto.then(|| now.saturating_add(crate::dev::number("NEKO_OUTBOX_EXPIRE_MS", AUTO_EXPIRE_MS) as i64))
}

/// A plugin whose steps are held: its server name, and the tools that send (empty: every tool of it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    pub server: String,
    pub tools: Vec<String>,
}

impl Rule {
    /// Whether this rule holds `server`'s `tool`.
    pub fn holds(&self, server: &str, tool: &str) -> bool {
        self.server == server && (self.tools.is_empty() || self.tools.iter().any(|t| t == tool))
    }
}

/// The rule a plugin makes, if it declares sending as `outbox`. A plugin that said nothing (format 1) has no grants, so no rule: it is
/// held like any tool (docs/knowledge/outbox.md, "Not yet").
pub fn rule_of(p: &Plugin) -> Option<Rule> {
    let g = p.manifest.grants.as_ref()?;
    (g.effects.send == SendMode::Outbox).then(|| Rule { server: p.name.clone(), tools: g.send_tools.clone() })
}

/// Whether any rule holds `server`'s `tool`.
pub fn holds(rules: &[Rule], server: &str, tool: &str) -> bool {
    rules.iter().any(|r| r.holds(server, tool))
}

/// What the hook's `matcher` is for a run in a mode that does not send every tool to the hook: the held tools only, apart by `|`
/// (Claude Code reads a matcher as a regular expression). A rule for every tool of a server is `mcp__<server>__.*`.
pub fn matcher(rules: &[Rule]) -> String {
    let mut parts = Vec::new();
    for r in rules {
        if r.tools.is_empty() {
            parts.push(format!("mcp__{}__.*", r.server));
        } else {
            parts.extend(r.tools.iter().map(|t| format!("mcp__{}__{}", r.server, t)));
        }
    }
    parts.join("|")
}

/// Splits `mcp__<server>__<tool>`.
pub fn split(name: &str) -> Option<(&str, &str)> {
    let rest = name.strip_prefix("mcp__")?;
    let (server, tool) = rest.split_once("__")?;
    (!server.is_empty() && !tool.is_empty()).then_some((server, tool))
}

/// The queue a thread's drafts stand in: its cat's, or (a thread with no cat) its own. A kitten stands in its thread's.
pub fn queue_of(tasks: &HashMap<TaskId, Task>, task: &TaskId) -> String {
    let Some(t) = tasks.get(task) else { return task.0.clone() };
    let root = t.subagent.as_ref().and_then(|s| tasks.get(&s.root)).unwrap_or(t);
    root.cat.clone().filter(|c| !c.is_empty()).unwrap_or_else(|| root.id.0.clone())
}

/// The drafts waiting for the person, oldest first, each with the queue it stands in.
pub fn waiting(store: &Store) -> Result<Vec<(String, Permission)>, StoreError> {
    let drafts: Vec<Permission> = store.pending_permissions()?.into_iter().filter(|p| p.draft.is_some()).collect();
    if drafts.is_empty() {
        return Ok(Vec::new());
    }
    let tasks: HashMap<TaskId, Task> = store.all_tasks()?.into_iter().map(|t| (t.id.clone(), t)).collect();
    let mut out: Vec<(String, Permission)> = drafts.into_iter().map(|p| (queue_of(&tasks, &p.task), p)).collect();
    out.sort_by(|a, b| (a.1.asked_ms, &a.1.id).cmp(&(b.1.asked_ms, &b.1.id)));
    Ok(out)
}

/// Whether `draft` is the one its queue shows now: no older draft of the same cat waits.
pub fn is_head(store: &Store, draft: &Permission) -> Result<bool, StoreError> {
    let all = waiting(store)?;
    let Some((queue, _)) = all.iter().find(|(_, p)| p.id == draft.id) else { return Ok(false) };
    Ok(all.iter().find(|(q, _)| q == queue).is_some_and(|(_, first)| first.id == draft.id))
}

/// Words for when a card expires, for the person: "Expires at 18:30" is the screen's to word (it knows the local clock); this is the
/// plain count of hours a card made by Neko itself waits.
pub fn expire_hours() -> u64 {
    crate::dev::number("NEKO_OUTBOX_EXPIRE_MS", AUTO_EXPIRE_MS) / 3_600_000
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rule_holds_the_named_tools_or_every_tool() {
        let some = Rule { server: "acme".into(), tools: vec!["send_message".into()] };
        assert!(some.holds("acme", "send_message"));
        assert!(!some.holds("acme", "search"));
        assert!(!some.holds("other", "send_message"), "another server's tool of the same name is not held");
        let all = Rule { server: "acme".into(), tools: vec![] };
        assert!(all.holds("acme", "anything"));
        assert!(holds(&[some, all], "acme", "search"));
    }

    #[test]
    fn the_matcher_names_only_the_held_tools() {
        let rules = vec![Rule { server: "a".into(), tools: vec!["post".into(), "dm".into()] }, Rule { server: "b-c".into(), tools: vec![] }];
        assert_eq!(matcher(&rules), "mcp__a__post|mcp__a__dm|mcp__b-c__.*");
        assert_eq!(split("mcp__a__post"), Some(("a", "post")));
        assert_eq!(split("Bash"), None);
    }

    #[test]
    fn only_a_run_neko_started_itself_expires() {
        assert_eq!(expires_ms(1_000, false), None);
        assert_eq!(expires_ms(1_000, true), Some(1_000 + AUTO_EXPIRE_MS as i64));
    }
}
