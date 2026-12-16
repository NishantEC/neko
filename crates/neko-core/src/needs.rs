//! "Needs you" (docs/knowledge/needs-you.md): what waits for the person, derived from what the store holds. Nothing here is stored
//! of its own, so the list is the same after a restart and every screen sees the same one.
//!
//! These count, and nothing else (a plugin waiting for approval and an account problem belong to no task: docs/knowledge/plugins.md,
//! needs-you.md; a cat's proposed RULES.md or CLOWDER.md is its own thread's: docs/knowledge/cats.md):
//!
//! - a permission request still pending (Claude Code's own `AskUserQuestion` and `ExitPlanMode` are requests too, with a card of
//!   their own);
//! - a run that ended with a question (the task is `asked`), with the answers the agent offered;
//! - a thread's last run that failed for a reason the person can act on: the folder missing, or it stopped unexpectedly (a crash, a
//!   stall, the time limit: Retry). Not signed in, not installed and the usage limit are one account item for Neko, not each thread's;
//! - kittens written down as drafts that wait for the person's Start, one item per thread.
//!
//! The list is oldest first, grouped by workspace: the workspace whose item has waited longest comes first, and inside it the
//! items wait in order.

use std::collections::HashMap;

use neko_protocol::{Approval, FailureKind, Need, NeedsItem, PartBody, RunStatus, Task, TaskId, TaskStatus, Tone};

use crate::{Store, StoreError};

/// The longest a question shown in the list (and a notification) is, in characters.
pub const QUESTION_CHARS: usize = 200;

/// Everything waiting for the person now, oldest first, grouped by workspace.
pub fn derive(store: &Store) -> Result<Vec<NeedsItem>, StoreError> {
    let tasks: HashMap<_, Task> = store.all_tasks()?.into_iter().map(|t| (t.id.clone(), t)).collect();
    let names: HashMap<String, String> = store.list_cats()?.into_iter().map(|c| (c.id, c.name)).collect();
    // A thread with no cat has neither an id nor a name here (version 14).
    let cat_name = |t: &Task| t.cat.as_ref().map(|c| names.get(c).cloned().unwrap_or_else(|| "Neko".to_owned())).unwrap_or_default();
    let cat_id = |t: &Task| t.cat.clone().unwrap_or_default();
    // A subagent's request is shown under its thread's title and says which subagent asks.
    let shown = |t: &Task| t.subagent.as_ref().and_then(|s| tasks.get(&s.root)).map_or_else(|| t.title.clone(), |r| r.title.clone());
    let who = |t: &Task| t.subagent.as_ref().map(|s| s.number.clone());
    let mut items = Vec::new();
    // Account problems, one of each kind, since the first thread each stopped.
    let mut account: Vec<(FailureKind, i64, String, Option<String>)> = Vec::new();
    // Drafts of the Outbox: one at a time per cat. Only the oldest draft of each cat is an item, and it says how many wait behind it.
    let mut queues: HashMap<String, Vec<String>> = HashMap::new();
    let mut queue_of: HashMap<String, String> = HashMap::new();
    for (queue, d) in crate::outbox::waiting(store)? {
        queue_of.insert(d.id.0.clone(), queue.clone());
        queues.entry(queue).or_default().push(d.id.0);
    }
    for mut p in store.pending_permissions()? {
        let Some(t) = tasks.get(&p.task) else { continue };
        // A snoozed thread (or a kitten of one) is put away: its request waits for its wake.
        if t.snoozed() || t.subagent.as_ref().and_then(|s| tasks.get(&s.root)).is_some_and(Task::snoozed) {
            continue;
        }
        if let Some(d) = p.draft.as_mut() {
            let Some(line) = queue_of.get(&p.id.0).and_then(|q| queues.get(q)) else { continue };
            if line.first() != Some(&p.id.0) {
                continue;
            }
            d.behind = (line.len() - 1) as u32;
        }
        items.push(NeedsItem { id: format!("perm:{}", p.id.0), task: t.id.clone(), workspace: t.workspace.clone(), title: shown(t), cat: cat_id(t), cat_name: cat_name(t), since_ms: p.asked_ms, need: Need::Permission { permission: p }, subagent: who(t) });
    }
    // A subagent's question or failure is its thread's to read (its report wakes it): only its requests wait for the person.
    // An archived or snoozed thread is put away: what it was waiting on is not the person's to answer until it wakes.
    for t in tasks.values().filter(|t| t.subagent.is_none() && !t.archived && !t.snoozed()) {
        match t.status {
            TaskStatus::Asked => {
                let Some(run) = store.runs_of(&t.id)?.pop().filter(|r| r.status == RunStatus::Done) else { continue };
                // A question the agent put with `ask_person` (its own, or a kitten's it passed up): the words it asked, and whose.
                if let Some(a) = run.ask.clone().filter(|a| a.to == neko_protocol::AskTo::Person) {
                    let since = run.ended_ms.unwrap_or(run.started_ms);
                    let (kitten, via) = match a.chain.split_first() {
                        Some((first, rest)) => (Some(first.clone()), rest.to_vec()),
                        None => (None, Vec::new()),
                    };
                    let question = Need::Question { run: run.id.clone(), question: cut_question(&a.text), kitten, via, unanswered: a.unanswered, options: a.options.clone() };
                    items.push(NeedsItem { id: format!("question:{}", run.id.0), task: t.id.clone(), workspace: t.workspace.clone(), title: t.title.clone(), cat: cat_id(t), cat_name: cat_name(t), since_ms: since, need: question, subagent: None });
                    continue;
                }
                let parts = store.parts_of(&t.id)?;
                let Some(words) = parts.iter().rev().find_map(|p| match &p.body {
                    PartBody::Agent { text, .. } if p.run.as_ref() == Some(&run.id) && !text.trim().is_empty() => Some(text.as_str()),
                    _ => None,
                }) else {
                    continue;
                };
                let since = run.ended_ms.unwrap_or(run.started_ms);
                items.push(NeedsItem { id: format!("question:{}", run.id.0), task: t.id.clone(), workspace: t.workspace.clone(), title: t.title.clone(), cat: cat_id(t), cat_name: cat_name(t), since_ms: since, need: Need::Question { run: run.id, question: question_of(words), kitten: None, via: Vec::new(), unanswered: false, options: Vec::new() }, subagent: None });
            }
            TaskStatus::Failed => {
                // The newest error notice says why the last attempt failed.
                let Some(part) = store.newest_error_notice(&t.id)? else { continue };
                let Some(kind) = failure_of(&part) else { continue };
                let PartBody::Notice { text, next, .. } = &part.body else { continue };
                if kind == FailureKind::UsageLimit {
                    // The thread's own account ran out (protocol 57): a card in this thread, with the other accounts to go on with (the
                    // daemon adds them: it alone knows who is signed in). Waiting needs no answer: it is the thread's usual failure.
                    let account_id = t.choices.account.clone().unwrap_or_else(|| neko_protocol::accounts::DEFAULT.to_owned());
                    let account_name = store.account(&account_id)?.map_or_else(|| neko_protocol::accounts::DEFAULT_NAME.to_owned(), |a| a.name);
                    let resets = next.as_deref().and_then(|n| n.strip_prefix("It resets ")).and_then(|r| r.split(". ").next()).map(|r| r.trim_end_matches('.').to_owned());
                    let resets_ms = store.limits()?.into_iter().filter(|w| w.account == account_id && w.status == "rejected").filter_map(|w| w.resets_at_ms).max();
                    items.push(NeedsItem {
                        id: format!("limit:{}", part.id.0),
                        task: t.id.clone(),
                        workspace: t.workspace.clone(),
                        title: t.title.clone(),
                        cat: cat_id(t),
                        cat_name: cat_name(t),
                        since_ms: part.at_ms,
                        need: Need::Limit { account: account_id, account_name, resets, resets_ms, options: Vec::new() },
                        subagent: None,
                    });
                    continue;
                }
                if kind.is_account() {
                    // One item for Neko, whichever threads it stopped.
                    match account.iter_mut().find(|a| a.0 == kind) {
                        Some(a) if part.at_ms < a.1 => *a = (kind, part.at_ms, text.clone(), next.clone()),
                        Some(_) => {}
                        None => account.push((kind, part.at_ms, text.clone(), next.clone())),
                    }
                    continue;
                }
                items.push(NeedsItem {
                    id: format!("failure:{}", part.id.0),
                    task: t.id.clone(),
                    workspace: t.workspace.clone(),
                    title: t.title.clone(),
                    cat: cat_id(t),
                    cat_name: cat_name(t),
                    since_ms: part.at_ms,
                    need: Need::Failure { failure: kind, text: text.clone(), next: next.clone(), command: next.as_deref().and_then(command_of) },
                    subagent: None,
                });
            }
            _ => {}
        }
        // Kittens waiting for the person's Start: one item for the thread.
        let drafts = store.drafts_waiting(&t.id)?;
        if drafts > 0 {
            let since = store.children_of(&t.id)?.iter().filter(|c| c.subagent.as_ref().is_some_and(|s| s.draft)).map(|c| c.created_ms).min().unwrap_or(t.created_ms);
            items.push(NeedsItem { id: format!("drafts:{}", t.id.0), task: t.id.clone(), workspace: t.workspace.clone(), title: t.title.clone(), cat: cat_id(t), cat_name: cat_name(t), since_ms: since, need: Need::Drafts { count: drafts }, subagent: None });
        }
    }
    // Not signed in, not installed, the usage limit: once each, for Neko (the daemon puts what it detects now in place of the first
    // two: `with`).
    for (kind, since_ms, text, next) in account {
        let resets = next.as_deref().and_then(|n| n.strip_prefix("It resets ")).and_then(|r| r.split(". ").next()).map(|r| r.trim_end_matches('.').to_owned());
        items.push(account_item(kind, text, next, None, resets, since_ms));
    }
    // Neko tried to merge a kitten's branch into the thread's and it conflicts: the thread's branch was left as it was (protocol 29).
    for part in store.merge_cards()? {
        let PartBody::KittenMerge { kittens, state: neko_protocol::MergeState::Conflict { number, files } } = &part.body else { continue };
        let Some(t) = tasks.get(&part.task).filter(|t| !t.archived && !t.snoozed()) else { continue };
        let branch = kittens.iter().find(|k| &k.number == number).map(|k| k.branch.clone()).unwrap_or_default();
        items.push(NeedsItem {
            id: neko_protocol::land::need_id(&part.id),
            task: t.id.clone(),
            workspace: t.workspace.clone(),
            title: t.title.clone(),
            cat: cat_id(t),
            cat_name: cat_name(t),
            since_ms: part.ended_ms.unwrap_or(part.at_ms),
            need: Need::MergeConflict { part: part.id.clone(), kitten: number.clone(), branch, files: files.clone() },
            subagent: None,
        });
    }
    // A cat an agent suggested waits for Make cat or Not now: a suggestion, the lowest priority (protocol 56).
    for part in store.cat_suggestions()? {
        let PartBody::CatSuggestion { name, purpose, state: neko_protocol::cats::SuggestState::Waiting, .. } = &part.body else { continue };
        let Some(t) = tasks.get(&part.task).filter(|t| !t.archived && !t.snoozed()) else { continue };
        items.push(NeedsItem {
            id: neko_protocol::cats::suggestion_need_id(&part.id),
            task: t.id.clone(),
            workspace: t.workspace.clone(),
            title: t.title.clone(),
            cat: cat_id(t),
            cat_name: cat_name(t),
            since_ms: part.at_ms,
            need: Need::CatSuggestion { part: part.id.clone(), name: name.clone(), purpose: purpose.clone() },
            subagent: None,
        });
    }
    // A plugin waiting to be approved (or approved again) belongs to no task or workspace: its group is the empty one.
    for p in store.plugins()? {
        if !matches!(p.approval, Approval::Waiting | Approval::Changed) || p.project.is_some() {
            continue;
        }
        let since_ms = store.plugin_row(&p.id)?.map_or(p.created_ms, |r| r.manifest_ms);
        items.push(NeedsItem { id: format!("plugin:{}", p.id), task: TaskId(String::new()), workspace: String::new(), title: p.name.clone(), cat: String::new(), cat_name: String::new(), since_ms, need: Need::Plugin { ask: crate::plugins::ask_of(&p) }, subagent: None });
    }
    // A project's `.mcp.json` servers wait together: one card per project (docs/knowledge/plugins.md, "From your projects").
    for (since_ms, ask) in crate::projects::project_asks(store)? {
        let ws = ask.project.as_ref().map(|p| p.workspace.clone()).unwrap_or_default();
        items.push(NeedsItem { id: format!("project-mcp:{ws}"), task: TaskId(String::new()), workspace: String::new(), title: ask.project.as_ref().map(|p| p.title()).unwrap_or_default(), cat: String::new(), cat_name: String::new(), since_ms, need: Need::Plugin { ask }, subagent: None });
    }
    // A Cattain's edit of its RULES.md or CREW.md waits for the person, in its own thread's project.
    let cats: HashMap<String, neko_protocol::cats::Cat> = store.list_cats()?.into_iter().map(|c| (c.id.clone(), c)).collect();
    for (cat, file, proposed, since_ms) in store.proposals()? {
        let Some(c) = cats.get(&cat) else { continue };
        let current = store.cattain_text(&cat, &file)?;
        let thread = c.thread.clone().and_then(|t| tasks.get(&t).cloned());
        let workspace = thread.as_ref().map_or_else(|| c.workspace.clone().unwrap_or_else(|| crate::DEFAULT_WORKSPACE.to_owned()), |t| t.workspace.clone());
        let lines = neko_protocol::cats::line_diff(&current, &proposed);
        items.push(NeedsItem {
            id: format!("proposal:{cat}:{file}"),
            task: thread.map_or_else(|| TaskId(String::new()), |t| t.id),
            workspace,
            title: format!("{}'s {file}", c.name),
            cat: cat.clone(),
            cat_name: c.name.clone(),
            since_ms,
            need: Need::Proposal { proposal: neko_protocol::cats::Proposal { cat, file, current, proposed, lines, since_ms } },
            subagent: None,
        });
    }
    Ok(order(items))
}

/// The list with the account as the runtime's detection finds it (which the store does not hold): a problem it detects (`account`)
/// takes the place of what failed threads said of signing in and installing; once detection saw the account recover (`fine_since`, ms:
/// in trouble, then fixed) what threads said before then is dropped. A thread that failed after that still counts: the CLI's own check
/// can say signed in while its sign-in no longer works. The usage limit stays as the
/// threads said it. The list stays in order.
pub fn with(mut items: Vec<NeedsItem>, account: Vec<NeedsItem>, fine_since: Option<i64>) -> Vec<NeedsItem> {
    let stale = |i: &NeedsItem| matches!(i.need, Need::Account { failure, .. } if failure != FailureKind::UsageLimit) && (!account.is_empty() || fine_since.is_some_and(|f| i.since_ms < f));
    if !items.iter().any(stale) && account.is_empty() {
        return items;
    }
    items.retain(|i| !stale(i));
    items.extend(account);
    order(items)
}

/// Neko's one item for an account problem (no task, no workspace): `account:<kind>`.
pub fn account_item(failure: FailureKind, text: String, next: Option<String>, command: Option<String>, resets: Option<String>, since_ms: i64) -> NeedsItem {
    let command = command.or_else(|| next.as_deref().and_then(command_of));
    let kind = match failure {
        FailureKind::NotInstalled => "not_installed",
        FailureKind::NotSignedIn => "signed_out",
        _ => "usage_limit",
    };
    NeedsItem {
        id: format!("account:{kind}"),
        task: TaskId(String::new()),
        workspace: String::new(),
        title: "Claude Code".to_owned(),
        cat: String::new(),
        cat_name: String::new(),
        since_ms,
        need: Need::Account { failure, text, next, command, resets },
        subagent: None,
    }
}

/// What kind of failure an error notice reports, when it is one the person can act on (not signed in, the usage limit, the CLI or
/// the folder missing). `None` for any other; used by [`derive`] and by a task's `needs_you` flag, so the two agree.
pub fn failure_of(part: &neko_protocol::Part) -> Option<FailureKind> {
    match &part.body {
        PartBody::Notice { tone: Tone::Error, text, failure, .. } => failure.or_else(|| written_before_6(text)),
        _ => None,
    }
}

/// Oldest first, grouped by workspace: groups in the order of their oldest item, items in the order they began to wait. Suggestions
/// (a cat an agent suggested) come after everything else, in the same order, so they never push a request down.
pub fn order(mut items: Vec<NeedsItem>) -> Vec<NeedsItem> {
    let mut first: HashMap<String, i64> = HashMap::new();
    // A suggestion never pulls its project's group forward: groups are ordered by their requests; a group of suggestions only is
    // ordered by those.
    for low in [false, true] {
        for i in items.iter().filter(|i| i.is_low() == low) {
            if low && first.contains_key(&i.workspace) {
                continue;
            }
            let e = first.entry(i.workspace.clone()).or_insert(i.since_ms);
            *e = (*e).min(i.since_ms);
        }
    }
    items.sort_by(|a, b| (a.is_low(), first[&a.workspace], &a.workspace, a.since_ms, &a.id).cmp(&(b.is_low(), first[&b.workspace], &b.workspace, b.since_ms, &b.id)));
    items
}

/// What a run's last words ask, in a line or two: their last paragraph, without Markdown's marks, cut to the sentences at its end
/// that fit [`QUESTION_CHARS`].
pub fn question_of(words: &str) -> String {
    let para = words.split("\n\n").map(str::trim).filter(|p| !p.is_empty()).last().unwrap_or("");
    let plain: String = para.replace("**", "").replace("__", "").replace('`', "");
    let line = plain.lines().map(|l| l.trim().trim_start_matches(['#', '>', '-', '*']).trim()).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ");
    let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
    let chars: Vec<char> = line.chars().collect();
    if chars.len() <= QUESTION_CHARS {
        return line;
    }
    // The sentences at the end that fit.
    let mut start = None;
    for (i, w) in chars.windows(2).enumerate() {
        if matches!(w[0], '.' | '?' | '!' | ':') && w[1] == ' ' && chars.len() - (i + 2) <= QUESTION_CHARS {
            start = Some(i + 2);
            break;
        }
    }
    match start {
        Some(s) => chars[s..].iter().collect(),
        None => format!("…{}", chars[chars.len() - (QUESTION_CHARS - 1)..].iter().collect::<String>()),
    }
}

/// A question the agent put in words of its own, in one line, cut at [`QUESTION_CHARS`] like [`question_of`].
fn cut_question(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ").replace("**", "").replace('`', "");
    if line.chars().count() <= QUESTION_CHARS {
        return line;
    }
    format!("{}…", line.chars().take(QUESTION_CHARS - 1).collect::<String>().trim_end())
}

/// The one line to copy in what to do next: its first `code` span ("Run `claude auth login` in Terminal").
pub fn command_of(next: &str) -> Option<String> {
    let (_, rest) = next.split_once('`')?;
    let (code, _) = rest.split_once('`')?;
    Some(code.trim().to_owned()).filter(|c| !c.is_empty())
}

/// A notice Neko wrote before version 6 carries no kind: its own words say which it was.
fn written_before_6(text: &str) -> Option<FailureKind> {
    if text.ends_with(" is not signed in.") {
        Some(FailureKind::NotSignedIn)
    } else if text.ends_with(" has reached its usage limit.") {
        Some(FailureKind::UsageLimit)
    } else if text.ends_with(" is not installed on this Mac.") {
        Some(FailureKind::NotInstalled)
    } else if text.starts_with("The folder ") && text.ends_with(" is gone.") {
        Some(FailureKind::FolderMissing)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_is_its_last_paragraph_in_a_line_or_two() {
        assert_eq!(question_of("I looked.\n\nShould I rename **all four**, or keep `Settings`?"), "Should I rename all four, or keep Settings?");
        assert_eq!(question_of("- Which branch\n  should it go on?"), "Which branch should it go on?");
        let long = format!("{} Which one should I keep?", "This is a long sentence about the many things I found in the folder.".repeat(4));
        let q = question_of(&long);
        assert!(q.chars().count() <= QUESTION_CHARS && q.ends_with("Which one should I keep?"), "{q}");
        let one = format!("{}?", "word ".repeat(80));
        let q = question_of(&one);
        assert!(q.starts_with('…') && q.chars().count() == QUESTION_CHARS, "{q}");
    }

    #[test]
    fn the_line_to_copy_is_the_first_code_span() {
        assert_eq!(command_of("Run `claude auth login` in Terminal, then send a follow-up.").as_deref(), Some("claude auth login"));
        assert_eq!(command_of("Send a follow-up once the limit has reset to carry on."), None);
    }

    #[test]
    fn notices_from_before_version_6_still_say_their_kind() {
        assert_eq!(written_before_6("Claude Code is not signed in."), Some(FailureKind::NotSignedIn));
        assert_eq!(written_before_6("Claude Code has reached its usage limit."), Some(FailureKind::UsageLimit));
        assert_eq!(written_before_6("Claude Code is not installed on this Mac."), Some(FailureKind::NotInstalled));
        assert_eq!(written_before_6("The folder /Users/example/notes is gone."), Some(FailureKind::FolderMissing));
        assert_eq!(written_before_6("Claude Code stopped unexpectedly (exit code 3)."), None);
    }
}
