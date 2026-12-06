//! The scenes of the cards that ask the person (docs/knowledge/needs-you.md, "The cards"): a question with answers to pick, Claude Code's
//! plan and its questions in the thread where they wait, and Needs you with a thread that stopped unexpectedly, kittens ready to
//! start, and the account (Claude Code not signed in, at its usage limit). Placeholder data only.

use std::collections::BTreeSet;

use neko_protocol::{AskOption, AskQuestion, FailureKind, Need, NeedsItem, Permission, PermissionId, PermissionState, PersonAsk, RunId, RunStatus, SubagentOf, Task, TaskStatus};
use rune::TextEdit;

use super::{Script, ago, cat_name, open_with, permission_item, run, start, steps, task, with_workspaces};
use crate::state::App;

const PLAN: &str = "## Rename the Settings button\n\n1. Rename `SettingsButton` to `PreferencesButton` in `src/toolbar.rs`.\n2. Change the menu item in `src/menu.rs` to read **Preferences…** and keep **⌘,** as its shortcut.\n3. Add a test in `tests/labels.rs` that the old label appears nowhere.\n\nNothing is merged or pushed: the work stays on its own branch.";

fn find(s: &App, start: &str) -> Task {
    s.tasks.iter().find(|t| t.title.starts_with(start)).cloned().expect("the sample thread")
}

fn item(s: &App, t: &Task, id: String, minutes: i64, need: Need) -> NeedsItem {
    NeedsItem { id, task: t.id.clone(), workspace: t.workspace.clone(), title: t.title.clone(), cat: t.cat.clone().unwrap_or_default(), cat_name: cat_name(s, &t.cat), since_ms: ago(s, minutes), need, subagent: None }
}

/// A question the agent asked with three answers to pick, and one it asked with none.
pub fn needs_you_question_options(s: &mut App) {
    with_workspaces(s);
    let notes = find(s, "Draft the release notes");
    let retry = find(s, "Answer the question about the retry limit");
    let q = Need::Question {
        run: RunId("run_notes".into()),
        question: "The notes cover the sidebar and the composer. Should I also mention the new keyboard shortcuts?".into(),
        kitten: None,
        via: Vec::new(),
        unanswered: false,
        options: vec!["Yes, add them".into(), "Keep them for 0.3".into(), "Mention only the top two".into()],
    };
    let plain = Need::Question { run: RunId("run_retry".into()), question: "What should the retry limit be for the nightly build?".into(), kitten: None, via: Vec::new(), unanswered: false, options: Vec::new() };
    s.needs = vec![item(s, &notes, "question:run_notes".into(), 12, q), item(s, &retry, "question:run_retry".into(), 4, plain)];
    for t in &mut s.tasks {
        if t.id == notes.id || t.id == retry.id {
            t.status = TaskStatus::Asked;
        }
    }
    s.open_needs();
}

fn person_permission(task: &Task, run_id: &str, title: &str, ask: PersonAsk, tool: &str, at: i64) -> Permission {
    Permission {
        id: PermissionId(format!("perm_{}_{}", run_id, tool)),
        task: task.id.clone(),
        run: RunId(run_id.into()),
        tool: tool.into(),
        title: title.into(),
        why: String::new(),
        detail: String::new(),
        destructive: false,
        always: String::new(),
        never: String::new(),
        removed: false,
        state: PermissionState::Pending,
        asked_ms: at,
        answered_ms: None,
        person: Some(ask), draft: None,
    }
}

/// The thread, open, at a permission that is Claude Code's own question or plan.
fn open_asking(s: &mut App, title: &str, ask: PersonAsk, tool: &str) -> Permission {
    let task = super::sample_tasks()[1].clone();
    let mut sc = Script::new(&task, "run_1", start(s));
    steps(&mut sc);
    let p = person_permission(&task, "run_1", title, ask, tool, start(s) + 60_000);
    sc.perms.insert(p.id.clone(), p.clone());
    sc.part(neko_protocol::PartBody::Permission { permission: p.id.clone() }, 6, true);
    let r = run("run_1", &task, RunStatus::Running, start(s), 0);
    open_with(s, TaskStatus::NeedsYou, vec![r], vec![sc]);
    p
}

/// The plan, in the thread, as Markdown, with Approve and Keep planning….
pub fn task_plan_card(s: &mut App) {
    open_asking(s, "Finish planning and start the work", PersonAsk::Plan { plan: PLAN.into() }, "ExitPlanMode");
}

fn branch_questions() -> Vec<AskQuestion> {
    let opt = |label: &str, description: &str| AskOption { label: label.into(), description: description.into() };
    vec![
        AskQuestion {
            question: "Which branch should the rename go on?".into(),
            header: "Branch".into(),
            options: vec![opt("main", "The change ships with the next release."), opt("release-0.2", "Only if it must go out before 0.2."), opt("A new branch", "Keeps it apart until it has been read.")],
            multi: false,
        },
        AskQuestion {
            question: "Which checks should run before it is done?".into(),
            header: "Checks".into(),
            options: vec![opt("Unit tests", ""), opt("Lint", ""), opt("The label audit", "Finds the old label anywhere in the app.")],
            multi: true,
        },
    ]
}

/// Claude Code's two questions, in the thread: one answer picked, the other still open with the person's own words started.
pub fn task_askq_card(s: &mut App) {
    let p = open_asking(s, "Ask you a question", PersonAsk::Questions { questions: branch_questions() }, "AskUserQuestion");
    let ui = s.ask_ui.entry(crate::ask_card::perm_item(&p.id)).or_default();
    ui.picks.insert(0, BTreeSet::from([2]));
    ui.picks.insert(1, BTreeSet::from([0, 2]));
    ui.other_open.insert(1);
    ui.others.insert(1, TextEdit::new("Also the snapshot test"));
}

/// The thread, open, with every ask in `asks` waiting at once (the card above the composer pages through them), on page `page`.
fn open_waiting(s: &mut App, asks: Vec<Permission>, page: usize) {
    let task = super::sample_tasks()[1].clone();
    let mut sc = Script::new(&task, "run_1", start(s));
    steps(&mut sc);
    for p in asks {
        sc.perms.insert(p.id.clone(), p.clone());
        sc.part(neko_protocol::PartBody::Permission { permission: p.id.clone() }, 6, true);
    }
    let r = run("run_1", &task, RunStatus::Running, start(s), 0);
    open_with(s, TaskStatus::NeedsYou, vec![r], vec![sc]);
    if page > 0
        && let Some(open) = s.open.clone()
    {
        s.wait_go_quiet(&open, page);
    }
}

fn request_permission(task: &Task, at: i64) -> Permission {
    Permission {
        id: PermissionId("perm_run_1_bash".into()),
        task: task.id.clone(),
        run: RunId("run_1".into()),
        tool: "Bash".into(),
        title: "Run a command".into(),
        why: "Commands can change anything on this Mac.".into(),
        detail: "cargo test --package acme-app labels".into(),
        destructive: false,
        always: "cargo test commands".into(),
        never: String::new(),
        removed: false,
        state: PermissionState::Pending,
        asked_ms: at,
        answered_ms: None,
        person: None,
        draft: None,
    }
}

fn database_question() -> Vec<AskQuestion> {
    let opt = |label: &str, description: &str| AskOption { label: label.into(), description: description.into() };
    vec![AskQuestion {
        question: "Which database should the migration target?".into(),
        header: "Database".into(),
        options: vec![opt("SQLite (Recommended)", "Nothing to install, and the project already uses it in tests."), opt("Postgres", "Matches production, needs a running server.")],
        multi: false,
    }]
}

/// Three asks in one card, on its first page: a request, Claude Code's two questions, then its plan.
pub fn task_pager(s: &mut App) {
    let task = super::sample_tasks()[1].clone();
    let at = start(s) + 60_000;
    let questions = person_permission(&task, "run_1", "Ask you a question", PersonAsk::Questions { questions: branch_questions() }, "AskUserQuestion", at + 1_000);
    let plan = person_permission(&task, "run_1", "Finish planning and start the work", PersonAsk::Plan { plan: PLAN.into() }, "ExitPlanMode", at + 2_000);
    open_waiting(s, vec![request_permission(&task, at), questions, plan], 0);
}

/// The same card on its second page: Claude Code's two questions, numbered, one picked.
pub fn task_pager_questions(s: &mut App) {
    let task = super::sample_tasks()[1].clone();
    let at = start(s) + 60_000;
    let questions = person_permission(&task, "run_1", "Ask you a question", PersonAsk::Questions { questions: branch_questions() }, "AskUserQuestion", at + 1_000);
    let plan = person_permission(&task, "run_1", "Finish planning and start the work", PersonAsk::Plan { plan: PLAN.into() }, "ExitPlanMode", at + 2_000);
    let item = crate::ask_card::perm_item(&questions.id);
    open_waiting(s, vec![request_permission(&task, at), questions, plan], 1);
    let ui = s.ask_ui.entry(item).or_default();
    ui.picks.insert(0, BTreeSet::from([0]));
}

/// Two questions waiting at once: their answers are kept, and one Submit sends both. The first is answered, the second is not.
pub fn task_pager_together(s: &mut App) {
    let task = super::sample_tasks()[1].clone();
    let at = start(s) + 60_000;
    let first = person_permission(&task, "run_1", "Ask you a question", PersonAsk::Questions { questions: database_question() }, "AskUserQuestion", at);
    let mut second = person_permission(&task, "run_1", "Ask you a question", PersonAsk::Questions { questions: branch_questions() }, "AskUserQuestion", at + 1_000);
    second.id = PermissionId("perm_run_1_AskUserQuestion_2".into());
    let (a, b) = (crate::ask_card::perm_item(&first.id), crate::ask_card::perm_item(&second.id));
    open_waiting(s, vec![first, second], 1);
    s.ask_ui.entry(a).or_default().picks.insert(0, BTreeSet::from([0]));
    s.ask_ui.entry(b).or_default().picks.insert(0, BTreeSet::from([2]));
}

/// Two threads whose run stopped unexpectedly: Retry, and Open thread.
pub fn needs_you_stopped(s: &mut App) {
    with_workspaces(s);
    let nightly = find(s, "Find out why the nightly build");
    let retry = find(s, "Answer the question about the retry limit");
    let crashed = Need::Failure { failure: FailureKind::Crashed, text: "Claude Code stopped without finishing.".into(), next: Some("Try again, or open the thread to see where it stopped.".into()), command: None };
    let stalled = Need::Failure { failure: FailureKind::Stalled, text: "Claude Code said nothing for 10 minutes, so Neko stopped it.".into(), next: Some("Try again, or open the thread to see where it stopped.".into()), command: None };
    s.needs = vec![item(s, &nightly, "failure:part_a".into(), 55, crashed), item(s, &retry, "failure:part_b".into(), 9, stalled)];
    for t in &mut s.tasks {
        if t.id == nightly.id || t.id == retry.id {
            t.status = TaskStatus::Failed;
        }
    }
    s.open_needs();
}

/// A thread with two kittens saved as drafts: "2 kittens ready to start", and Start.
pub fn needs_you_drafts(s: &mut App) {
    with_workspaces(s);
    let thread = find(s, "Draft the release notes");
    let draft = |n: u32, number: &str, title: &str| {
        let mut t = task(60 + n, title, 20);
        t.title = title.into();
        t.workspace = thread.workspace.clone();
        t.folder = thread.folder.clone();
        t.cat = thread.cat.clone();
        t.status = TaskStatus::New;
        let mut of = SubagentOf::new(thread.id.clone(), number, thread.id.clone());
        of.draft = true;
        t.subagent = Some(of);
        t
    };
    s.tasks.push(draft(1, "1", "Write the changelog entry"));
    s.tasks.push(draft(2, "2", "Check the links in the notes"));
    s.needs = vec![item(s, &thread, format!("drafts:{}", thread.id.0), 6, Need::Drafts { count: 2 })];
    s.open_needs();
}

/// Neko's own card: Claude Code not signed in (the command to copy, Open Terminal) and at its usage limit (when it resets).
pub fn needs_you_account(s: &mut App) {
    with_workspaces(s);
    let account = |id: &str, failure, text: &str, next: Option<&str>, command: Option<&str>, resets: Option<&str>, minutes: i64| NeedsItem {
        id: id.into(),
        task: neko_protocol::TaskId(String::new()),
        workspace: String::new(),
        title: "Claude Code".into(),
        cat: String::new(),
        cat_name: String::new(),
        since_ms: ago(s, minutes),
        need: Need::Account { failure, text: text.into(), next: next.map(str::to_owned), command: command.map(str::to_owned), resets: resets.map(str::to_owned) },
        subagent: None,
    };
    s.needs = vec![
        account("account:signed_out", FailureKind::NotSignedIn, "Claude Code is not signed in. Threads wait until it is.", Some("Run `claude auth login` in Terminal, then send again."), Some("claude auth login"), None, 25),
        account("account:usage_limit", FailureKind::UsageLimit, "Claude Code has reached its usage limit.", None, None, Some("at 17:00"), 8),
    ];
    let hero = find(s, "Make the hero image load faster");
    s.needs.push(permission_item(s, &hero, "Run a command", "cargo test --package acme-api retry", false, 2));
    s.open_needs();
}
