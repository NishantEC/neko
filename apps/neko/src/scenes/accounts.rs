//! The scenes of Claude accounts (docs/knowledge/accounts.md): Settings ▸ Accounts with one account and with two, the Account chip, the
//! out-of-limit card with one account and with two (in the thread and in Needs you), and Usage with two accounts. Placeholder data only.

use neko_protocol::accounts::{Account, AccountChoice};
use neko_protocol::{LimitWindow, Need, NeedsItem, TaskStatus};

use super::{HOUR, agents, ago, new_thread_folder, task_done, with_workspaces};
use crate::settings_view::Page;
use crate::state::App;

fn default_account(threads: u32) -> Account {
    Account { id: "default".into(), name: "Default".into(), runtime: "claude".into(), folder: None, signed_in: Some(true), login: Some("asha@example.com".into()), threads, out_until_ms: None, created_ms: 0, projects: vec![], cats: vec![] }
}

fn personal(signed_in: Option<bool>) -> Account {
    Account { id: "acct_personal".into(), name: "Personal".into(), runtime: "claude".into(), folder: Some("/Users/example/.claude-personal".into()), signed_in, login: signed_in.filter(|s| *s).map(|_| "lee@example.com".to_owned()), threads: 0, out_until_ms: None, created_ms: 1, projects: vec![], cats: vec![] }
}

fn one(s: &mut App) {
    s.accounts.list = vec![default_account(6)];
    s.accounts.loaded = true;
}

fn two(s: &mut App) {
    let mut p = personal(Some(true));
    p.threads = 2;
    s.accounts.list = vec![default_account(6), p];
    s.accounts.loaded = true;
}

fn settings(s: &mut App) {
    s.tasks = super::sample_tasks();
    s.settings_open = true;
    s.runtimes = Some(agents(true, neko_protocol::PermissionMode::Follow));
    s.settings_page = Page::Accounts;
}

/// Settings ▸ Accounts with only the Default account.
pub fn settings_one(s: &mut App) {
    settings(s);
    one(s);
}

/// Two accounts, the second not signed in yet, and which account each project uses.
pub fn settings_two(s: &mut App) {
    settings(s);
    with_workspaces(s);
    s.settings_open = true;
    s.settings_page = Page::Accounts;
    s.accounts.list = vec![default_account(6), personal(Some(false))];
    s.accounts.loaded = true;
    if let Some(a) = s.accounts.list.get_mut(1) {
        a.projects = vec!["ws_acme".into()];
    }
}

/// Add account…: the form, with the folder it proposes for the name typed.
pub fn settings_add(s: &mut App) {
    settings_one(s);
    let mut f = crate::accounts::Form::default();
    f.name = rune::TextEdit::new("Work");
    s.accounts.form = Some(f);
}

/// The sign-in's terminal while the person completes it in the browser.
pub fn settings_signing_in(s: &mut App) {
    settings_two(s);
    let tid = neko_protocol::TerminalId("term_signin".into());
    let info = neko_protocol::TerminalInfo { id: tid.clone(), task: neko_protocol::TaskId(String::new()), kind: neko_protocol::TerminalKind::SignIn, title: "Sign in to Personal".into(), folder: "/Users/example".into(), command: Some("claude auth login".into()), alive: true, exit: None, url: None };
    s.term.lists.insert(neko_protocol::TaskId(String::new()), vec![info]);
    s.accounts.signin = Some(crate::accounts::SignIn { account: "acct_personal".into(), terminal: Some(tid), ended: false });
}

/// New thread with two accounts: the Account chip, its menu open.
pub fn chip(s: &mut App) {
    new_thread_folder(s);
    s.runtimes = Some(agents(true, neko_protocol::PermissionMode::Follow));
    two(s);
    s.composer.chip_open = Some(crate::chips::Chip::Account);
}

/// The Account chip on a thread that has started: its menu says the next message goes on there from a summary.
pub fn chip_started(s: &mut App) {
    task_done(s);
    s.runtimes = Some(agents(true, neko_protocol::PermissionMode::Follow));
    two(s);
    s.composer.chip_open = Some(crate::chips::Chip::Account);
}

fn limit_item(s: &App, options: Vec<AccountChoice>) -> NeedsItem {
    let task = s.open_task().cloned().expect("a thread is open");
    NeedsItem {
        id: "limit:part_1".into(),
        task: task.id.clone(),
        workspace: task.workspace.clone(),
        title: task.title.clone(),
        cat: String::new(),
        cat_name: String::new(),
        since_ms: ago(s, 4),
        need: Need::Limit { account: "default".into(), account_name: "Default".into(), resets: Some("at 17:05".into()), resets_ms: Some(s.now_ms + 95 * 60_000), options },
        subagent: None,
    }
}

fn limited(s: &mut App, options: Vec<AccountChoice>) {
    task_done(s);
    if let Some(id) = s.open.clone()
        && let Some(t) = s.tasks.iter_mut().find(|t| t.id == id)
    {
        t.status = TaskStatus::Failed;
    }
    let item = limit_item(s, options);
    s.needs = vec![item];
}

/// The thread's card with one other account to go on with.
pub fn card_two(s: &mut App) {
    limited(s, vec![AccountChoice { id: "acct_personal".into(), name: "Personal".into() }]);
    two(s);
}

/// The thread's card with only one account: when it resets, and Add account….
pub fn card_one(s: &mut App) {
    limited(s, vec![]);
    one(s);
}

/// Needs you with the card of two accounts.
pub fn needs_two(s: &mut App) {
    card_two(s);
    s.open_needs();
}

/// Needs you with the card of one account.
pub fn needs_one(s: &mut App) {
    card_one(s);
    s.open_needs();
}

/// Usage with two accounts: each one's limit bars under its name.
pub fn usage(s: &mut App) {
    super::usage::page(s);
    two(s);
    let at = |kind: &str, used: f64, resets_in: i64, account: &str| LimitWindow { account: account.into(), kind: kind.into(), utilization: Some(used), status: "allowed".into(), resets_at_ms: Some(s.now_ms + resets_in), seen_ms: s.now_ms - 120_000 };
    s.limits = vec![at("five_hour", 0.62, 3 * HOUR, "default"), at("seven_day", 0.31, 4 * 24 * HOUR, "default"), at("five_hour", 0.08, 4 * HOUR, "acct_personal"), at("seven_day", 0.12, 5 * 24 * HOUR, "acct_personal")];
}
