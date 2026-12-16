//! A thread's own model, effort and access (docs/knowledge/composer.md, "The chips"; protocol 30).
//!
//! The person chooses them with the composer's chips; a choice sticks to its thread and reaches its next run. A thread with no choice
//! has Settings' mode and the CLI's own model and effort. What may never happen is a widening: a kitten, or a thread in a cat's
//! clowder, never has more access than the thread or cat that started it, whoever asks (the person's chip, a cat's `start_crew_thread`,
//! an agent's `start_subagent`). That is refused with `escalation_denied`, in words that say who has what.

use std::sync::Arc;

use neko_protocol::{Choices, Effort, ErrorCode, PermissionMode, Reply, ServerMessage, Task, TaskId};

use crate::server::{Shared, lock};

/// "Ask before risky steps", as Settings and the chips word it.
pub fn words(m: PermissionMode) -> &'static str {
    match m {
        PermissionMode::Follow => "Follow Claude Code's own rules",
        PermissionMode::Ask => "Ask before risky steps",
        PermissionMode::Full => "Full access",
    }
}

/// The thread a task belongs to: itself, or for a kitten the thread at the root of its tree.
pub fn thread_of(shared: &Arc<Shared>, task: &Task) -> Task {
    match &task.subagent {
        Some(s) => lock(&shared.core).store.get_task(&s.root).ok().flatten().unwrap_or_else(|| task.clone()),
        None => task.clone(),
    }
}

/// The access a thread has for a run its person starts: its own choice, else (a cat's own thread) the cat's Profile, else Settings';
/// a thread in a cat's clowder never more than its cat. Kittens read their thread's.
pub fn thread_mode(shared: &Arc<Shared>, task: &Task, settings: PermissionMode) -> PermissionMode {
    let thread = thread_of(shared, task);
    let cat = thread.cat.as_deref().and_then(|c| lock(&shared.core).store.get_cat(c).ok().flatten());
    match cat {
        Some(c) if thread.cattain => thread.choices.access.or(c.access).unwrap_or(settings),
        Some(c) if thread.crew_of().is_some() => neko_core::crew::crew_mode(thread.choices.access.unwrap_or(settings), c.access),
        _ => thread.choices.access.unwrap_or(settings),
    }
}

/// The widest access `task` may be given, and who sets it: a kitten, its thread's; a thread in a cat's clowder, its cat's. None: no
/// limit (a thread the person started, a cat's own thread).
pub fn cap(shared: &Arc<Shared>, task: &Task, settings: PermissionMode) -> Option<(PermissionMode, String)> {
    if task.subagent.is_some() {
        let thread = thread_of(shared, task);
        if thread.id == task.id {
            return None;
        }
        return Some((thread_mode(shared, &thread, settings), "the thread it works for".to_owned()));
    }
    if task.crew_of().is_some() {
        let cat = task.cat.as_deref().and_then(|c| lock(&shared.core).store.get_cat(c).ok().flatten())?;
        return Some((cat.access.unwrap_or(settings), format!("{}, whose clowder it is in", cat.name)));
    }
    None
}

/// The refusal, in plain words, when `want` is wider than `task` may have; none when it is fine.
pub fn denial(shared: &Arc<Shared>, task: &Task, want: PermissionMode, settings: PermissionMode) -> Option<String> {
    let (limit, who) = cap(shared, task, settings)?;
    (want.rank() > limit.rank()).then(|| format!("It cannot have more access than {who}. That has \u{201c}{}\u{201d}; {} was asked for. Raise it there first.", words(limit), words(want)))
}

fn settings_mode(shared: &Arc<Shared>) -> PermissionMode {
    lock(&shared.core).store.settings().map(|s| s.permission_mode).unwrap_or_default()
}

/// The choices that come with a new thread (`create_task`, protocol 38), checked before the thread is made: a model name the CLI can
/// take, and for a thread in a cat's clowder an access no wider than its cat's. The refusal when one fails.
pub fn check_new(shared: &Arc<Shared>, crew: Option<&str>, c: &Choices) -> Option<Reply> {
    if c.model.as_deref().map(str::trim).is_some_and(|m| m.len() > 80 || m.chars().any(|ch| ch.is_control() || ch.is_whitespace())) {
        return Some(Reply::error(ErrorCode::InvalidName, "A model name is one word, as Claude Code takes it (sonnet, opus, haiku)."));
    }
    let want = c.access?;
    let cat = lock(&shared.core).store.get_cat(crew.filter(|c| !c.is_empty())?).ok().flatten()?;
    let limit = cat.access.unwrap_or_else(|| settings_mode(shared));
    (want.rank() > limit.rank()).then(|| Reply::error(ErrorCode::EscalationDenied, format!("It cannot have more access than {}, whose clowder it is in. That has \u{201c}{}\u{201d}; {} was asked for. Raise it there first.", cat.name, words(limit), words(want))))
}

/// `set_choices`: stores the three choices of a thread and tells every screen. Refuses a widening (`escalation_denied`).
pub fn set(shared: &Arc<Shared>, task: &TaskId, model: Option<String>, effort: Option<Effort>, access: Option<PermissionMode>, recipe: Option<neko_protocol::recipes::Recipe>) -> Reply {
    let t = match lock(&shared.core).store.get_task(task) {
        Ok(Some(t)) => t,
        Ok(None) => return Reply::error(ErrorCode::NotFound, "There is no such thread."),
        Err(e) => return Reply::error(ErrorCode::Internal, e.to_string()),
    };
    if let Some(a) = access
        && let Some(why) = denial(shared, &t, a, settings_mode(shared))
    {
        return Reply::error(ErrorCode::EscalationDenied, why);
    }
    let model = model.map(|m| m.trim().to_owned()).filter(|m| !m.is_empty());
    if model.as_deref().is_some_and(|m| m.len() > 80 || m.chars().any(|c| c.is_control() || c.is_whitespace())) {
        return Reply::error(ErrorCode::InvalidName, "A model name is one word, as Claude Code takes it (sonnet, opus, haiku).");
    }
    // A recipe is never cleared: none here leaves it as it was.
    // The account is never changed here: it is chosen with `set_account`, before the first run.
    let choices = Choices { model, effort, access, recipe: recipe.or(t.choices.recipe), account: t.choices.account.clone() };
    if t.choices == choices {
        return Reply::Task { task: t };
    }
    let mut core = lock(&shared.core);
    let now = core.now();
    match core.store.set_choices(task, &choices, now) {
        Ok((task, revision)) => {
            drop(core);
            shared.broadcast(&ServerMessage::Event { revision, change: neko_protocol::Change::TaskUpdated { task: task.clone() } });
            Reply::Task { task }
        }
        Err(e) => Reply::error(ErrorCode::Internal, e.to_string()),
    }
}

/// `/plan <message>` (protocol 30): the message with `/plan ` taken off, and that this one run is a plan. Anything else, and `/plan`
/// with nothing after it, is the words as typed (the CLI has its own `/plan`); so does every other `/command`.
pub fn split_plan(words: &str) -> (String, bool) {
    let trimmed = words.trim_start();
    if let Some(rest) = trimmed.strip_prefix("/plan")
        && rest.starts_with(char::is_whitespace)
        && !rest.trim().is_empty()
    {
        return (rest.trim_start().to_owned(), true);
    }
    (words.to_owned(), false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_takes_the_command_off_only_when_a_message_follows() {
        assert_eq!(split_plan("/plan fix the build"), ("fix the build".to_owned(), true));
        assert_eq!(split_plan("  /plan\nfix it\nand more"), ("fix it\nand more".to_owned(), true));
        assert_eq!(split_plan("/plan"), ("/plan".to_owned(), false));
        assert_eq!(split_plan("/plan   "), ("/plan   ".to_owned(), false));
        assert_eq!(split_plan("/planet earth"), ("/planet earth".to_owned(), false));
        assert_eq!(split_plan("/compact now"), ("/compact now".to_owned(), false));
        assert_eq!(split_plan("please /plan this"), ("please /plan this".to_owned(), false));
    }
}
