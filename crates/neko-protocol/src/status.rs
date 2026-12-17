//! A thread's state in words, the same on every surface (docs/knowledge/threads.md, "The status"): the sidebar row, the band, Needs
//! you, the Briefing and the notifications all call [`describe`] and the leaders below, so one failure never goes by six names.
//!
//! Three failure words, defined once: **Failed** (an error, always with its cause), **Stopped** (the person stopped it) and
//! **Interrupted** (Neko closed while it ran). What waits for the person leads with a verb phrase in sentence case: "Wants to run
//! cargo test", "Has a question", "Stopped unexpectedly".

use crate::{FailureKind, Need, NeedsItem, PersonAsk, Task, TaskStatus, ThreadStatus};

/// Which state a thread's mark is drawn for (the app draws it: `status_mark.rs`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    NeedsYou,
    Working,
    /// At rest on its kittens, its clowder, a timer or a watch.
    Waiting,
    Failed,
    Stopped,
    Interrupted,
    Done,
    New,
}

/// A thread's state: its mark, its word ("Failed") and why, when there is a why ("Claude Code is not signed in.").
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Described {
    pub state: State,
    pub word: &'static str,
    pub reason: String,
}

impl Described {
    /// The word and the reason in one line: "Failed · Claude Code is not signed in." (the word alone when there is no reason).
    pub fn line(&self) -> String {
        if self.reason.is_empty() { self.word.to_owned() } else { format!("{} · {}", self.word, self.reason) }
    }
}

/// The words for a run that failed and left no cause behind.
pub const NO_CAUSE: &str = "Claude Code stopped before it finished.";
/// Why an interrupted thread rests.
pub const INTERRUPTED: &str = "Neko closed while this was running. Its work so far is kept.";

/// What `task` is doing, in words. `need` is its item in Needs you, when it has one (its oldest); `waiting` is what it rests on, in
/// the app's words ("Napping until 18:00", "Waiting on Kitten 1"), when it rests.
pub fn describe(task: &Task, need: Option<&NeedsItem>, waiting: Option<&str>) -> Described {
    let d = |state, word, reason: String| Described { state, word, reason };
    if task.needs_you || need.is_some() {
        return d(State::NeedsYou, "Waiting for you", need.map(need_reason).unwrap_or_default());
    }
    match task.thread_status {
        ThreadStatus::Working => return d(State::Working, "Working", String::new()),
        ThreadStatus::Failed => return d(State::Failed, "Failed", cause(task)),
        ThreadStatus::Waiting => return d(State::Waiting, "Waiting", waiting.unwrap_or("").to_owned()),
        ThreadStatus::Idle => {}
    }
    match task.status {
        TaskStatus::Working | TaskStatus::NeedsYou => d(State::Working, "Working", String::new()),
        TaskStatus::Failed => d(State::Failed, "Failed", cause(task)),
        TaskStatus::Stopped => d(State::Stopped, "Stopped", "You stopped it.".to_owned()),
        TaskStatus::Interrupted => d(State::Interrupted, "Interrupted", INTERRUPTED.to_owned()),
        TaskStatus::Waiting => d(State::Waiting, "Waiting", waiting.unwrap_or("").to_owned()),
        TaskStatus::New => d(State::New, "Not started", String::new()),
        TaskStatus::Done | TaskStatus::Asked => d(State::Done, "Done", String::new()),
    }
}

fn cause(task: &Task) -> String {
    if task.failure_line.is_empty() { NO_CAUSE.to_owned() } else { task.failure_line.clone() }
}

/// A request's title as a verb phrase after "Wants to": "Run a command" with a short command is "run cargo test".
fn wants(title: &str, detail: &str) -> String {
    let short = !detail.is_empty() && detail.chars().count() <= 48 && !detail.contains('\n');
    let phrase = if title == "Run a command" && short { format!("Run {detail}") } else { title.to_owned() };
    let mut c = phrase.chars();
    match c.next() {
        Some(f) => f.to_lowercase().chain(c).collect(),
        None => phrase,
    }
}

fn first_upper(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

/// The first words of a question, for a row: at most six words, with "…" when there are more.
fn first_words(q: &str) -> String {
    let words: Vec<&str> = q.split_whitespace().collect();
    if words.len() <= 6 { words.join(" ") } else { format!("{}…", words[..6].join(" ")) }
}

/// What an item wants, as the lead of its card and its notification: a verb phrase in sentence case ("Wants to run cargo test",
/// "Has a question", "Stopped unexpectedly", "2 kittens ready to start"). A kitten's own request says whose it is ("Kitten 1 wants to
/// …").
pub fn need_leader(item: &NeedsItem) -> String {
    let kitten = item.subagent.as_deref().map(|n| format!("Kitten {n}"));
    let with = |verb: &str, rest: String| match &kitten {
        Some(k) => format!("{k} {verb} {rest}"),
        None => first_upper(&format!("{verb} {rest}")),
    };
    match &item.need {
        Need::Permission { permission } => match &permission.person {
            Some(PersonAsk::Plan { .. }) => with("has", "a plan for you to approve".to_owned()),
            Some(PersonAsk::Questions { .. }) => with("has", "a question".to_owned()),
            None if permission.draft.is_some() => match &kitten {
                Some(k) => format!("{k} wants to send this"),
                None if item.cat_name.is_empty() => "Claude wants to send this".to_owned(),
                None => format!("{} wants to send this", item.cat_name),
            },
            None => with("wants to", wants(&permission.title, &permission.detail)),
        },
        Need::Question { kitten: Some(k), .. } => format!("Kitten {k} has a question"),
        Need::Question { .. } => "Has a question".to_owned(),
        Need::Failure { failure, .. } => failure_leader(*failure).to_owned(),
        Need::Plugin { ask } if ask.project.is_some() && ask.changed => "A project's servers changed: wants approval again".to_owned(),
        Need::Plugin { ask } if ask.project.is_some() => "A project's servers want approval".to_owned(),
        Need::Plugin { ask } if ask.changed => "Plugin changed: wants approval again".to_owned(),
        Need::Plugin { .. } => "Plugin wants approval".to_owned(),
        Need::Proposal { proposal } if proposal.file == crate::cats::RULES => "Wants to change its rules".to_owned(),
        Need::Proposal { .. } => "Wants to change its clowder's words".to_owned(),
        Need::Drafts { count } => format!("{} ready to start", crate::words::plural(*count as usize, "kitten", "kittens")),
        Need::MergeConflict { kitten, files, .. } => format!("Kitten {kitten} conflicts with this thread in {}", crate::words::plural(files.len(), "file", "files")),
        Need::Account { failure, .. } => account_leader(*failure).to_owned(),
        Need::CatSuggestion { name, .. } => format!("Claude suggests a cat: {name}"),
        Need::Limit { account_name, .. } => format!("{account_name} is out of its usage limit"),
    }
}

/// The lead for a failure in Needs you.
pub fn failure_leader(f: FailureKind) -> &'static str {
    match f {
        FailureKind::NotInstalled | FailureKind::NotSignedIn | FailureKind::UsageLimit => account_leader(f),
        FailureKind::FolderMissing => "Cannot find its folder",
        FailureKind::Crashed | FailureKind::Stalled | FailureKind::TimedOut => "Stopped unexpectedly",
        FailureKind::Busy => "Anthropic is busy right now",
        FailureKind::ChecksFailing => "Checks still failing after 3 tries",
    }
}

/// The lead for an account problem.
pub fn account_leader(f: FailureKind) -> &'static str {
    match f {
        FailureKind::NotInstalled => "Claude Code is not installed",
        FailureKind::UsageLimit => "Claude Code reached its usage limit",
        _ => "Claude Code is not signed in",
    }
}

/// What an item wants in a few words, for a row's line after "Needs you · ": "Run cargo test", "Which branch should it…", "Stopped
/// unexpectedly".
pub fn need_reason(item: &NeedsItem) -> String {
    let kitten = item.subagent.as_deref().map(|n| format!(" · Kitten {n}")).unwrap_or_default();
    match &item.need {
        Need::Permission { permission } => match &permission.person {
            Some(PersonAsk::Plan { .. }) => format!("A plan to approve{kitten}"),
            Some(PersonAsk::Questions { questions }) => format!("{}{kitten}", first_words(questions.first().map_or("A question", |q| q.question.as_str()))),
            None => format!("{}{kitten}", first_upper(&wants(&permission.title, &permission.detail))),
        },
        Need::Question { question, kitten: Some(k), .. } => format!("{} · Kitten {k}", first_words(question)),
        Need::Question { question, .. } => first_words(question),
        _ => need_leader(item),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Permission, PermissionId, PermissionState, RunId, TaskId};

    fn task(status: TaskStatus, thread: ThreadStatus) -> Task {
        let mut t = Task::blank(TaskId("task_1".into()), "default", "Fix it", "Fix login", 0, None);
        t.status = status;
        t.thread_status = thread;
        t
    }

    fn item(need: Need) -> NeedsItem {
        NeedsItem { id: "x".into(), task: TaskId("task_1".into()), workspace: String::new(), title: "Fix login".into(), cat: String::new(), cat_name: String::new(), since_ms: 0, need, subagent: None }
    }

    fn perm(title: &str, detail: &str) -> Need {
        Need::Permission {
            permission: Permission {
                id: PermissionId("perm_1".into()),
                task: TaskId("task_1".into()),
                run: RunId("run_1".into()),
                tool: "Bash".into(),
                title: title.into(),
                why: String::new(),
                detail: detail.into(),
                destructive: false,
                person: None, draft: None,
                always: String::new(),
                never: String::new(),
                removed: false,
                state: PermissionState::Pending,
                asked_ms: 0,
                answered_ms: None,
            },
        }
    }

    #[test]
    fn three_failure_words_each_with_what_it_means() {
        let mut t = task(TaskStatus::Failed, ThreadStatus::Failed);
        t.failure_line = "Claude Code is not signed in.".into();
        assert_eq!(describe(&t, None, None).line(), "Failed · Claude Code is not signed in.");
        t.failure_line.clear();
        assert_eq!(describe(&t, None, None).reason, NO_CAUSE, "a failure always has a cause");
        assert_eq!(describe(&task(TaskStatus::Stopped, ThreadStatus::Idle), None, None).line(), "Stopped · You stopped it.");
        assert_eq!(describe(&task(TaskStatus::Interrupted, ThreadStatus::Idle), None, None).word, "Interrupted");
        assert_eq!(describe(&task(TaskStatus::Waiting, ThreadStatus::Waiting), None, Some("Napping until 18:00")).line(), "Waiting · Napping until 18:00");
    }

    #[test]
    fn what_waits_leads_with_a_verb_phrase_and_the_row_says_it_short() {
        let run = item(perm("Run a command", "cargo test"));
        assert_eq!(need_leader(&run), "Wants to run cargo test");
        assert_eq!(need_reason(&run), "Run cargo test");
        let mut t = task(TaskStatus::NeedsYou, ThreadStatus::Working);
        t.needs_you = true;
        assert_eq!(describe(&t, Some(&run), None).line(), "Waiting for you · Run cargo test");
        let long = item(perm("Run a command", &"x".repeat(80)));
        assert_eq!(need_leader(&long), "Wants to run a command");
        let mut k = item(perm("Edit a file", "/w/a.rs"));
        k.subagent = Some("1".into());
        assert_eq!(need_leader(&k), "Kitten 1 wants to edit a file");
        let q = item(Need::Question { run: RunId("r".into()), question: "Which branch should it go on, main or the release one?".into(), kitten: None, via: vec![], unanswered: false, options: vec![] });
        assert_eq!((need_leader(&q).as_str(), need_reason(&q).as_str()), ("Has a question", "Which branch should it go on,…"));
        assert_eq!(need_leader(&item(Need::Drafts { count: 2 })), "2 kittens ready to start");
        assert_eq!(need_leader(&item(Need::Failure { failure: FailureKind::Stalled, text: String::new(), next: None, command: None })), "Stopped unexpectedly");
    }
}
