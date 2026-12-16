//! The scenes of Gemini as a third runtime (docs/knowledge/gemini.md): the Provider chip with three providers, the Model chip listing
//! Gemini's aliases, the quiet "Continued on Gemini" line, Settings ▸ Providers and Settings ▸ Accounts with Gemini. Placeholder data only.

use neko_protocol::PermissionMode;
use neko_protocol::accounts::Account;

use super::codex::{Moved, claude_default, codex_default, moved_to};
use super::{agents_with_providers, new_thread_folder, task_done};
use crate::settings_view::Page;
use crate::state::App;

fn gemini_default(threads: u32) -> Account {
    Account { id: "gemini-default".into(), name: "Gemini".into(), runtime: "gemini".into(), folder: None, signed_in: Some(true), login: Some("Google subscription".into()), threads, out_until_ms: None, created_ms: 0, projects: vec![], cats: vec![] }
}

fn gemini_work() -> Account {
    Account { id: "acct_gemini_work".into(), name: "Work".into(), runtime: "gemini".into(), folder: Some("/Users/example/.gemini-work".into()), signed_in: Some(false), login: None, threads: 0, out_until_ms: None, created_ms: 0, projects: vec![], cats: vec![] }
}

fn all(s: &mut App) {
    s.runtimes = Some(agents_with_providers(true, PermissionMode::Follow, true, true));
    s.accounts.list = vec![claude_default(6), codex_default(2), gemini_default(1)];
    s.accounts.loaded = true;
}

fn moved(s: &mut App) {
    moved_to(s, all, &Moved { account: "gemini-default", runtime: "gemini", reported_by: "Gemini", model: "gemini-2.5-pro", window: 1_000_000 });
}

/// The Model chip of a thread on Gemini, its menu open: Gemini's own aliases, no Claude names and no costs.
pub fn model_chip(s: &mut App) {
    moved(s);
    s.composer.chip_open = Some(crate::chips::Chip::Model);
}

/// A started thread's provider chip, its menu open: Claude, Codex and Gemini.
pub fn provider_chip(s: &mut App) {
    task_done(s);
    all(s);
    s.composer.chip_open = Some(crate::chips::Chip::Account);
}

/// A new thread's provider chip with three providers.
pub fn provider_chip_new(s: &mut App) {
    new_thread_folder(s);
    all(s);
    s.composer.chip_open = Some(crate::chips::Chip::Account);
}

/// The thread after it moved: "Continued on Gemini" where it switched, and the Usage line naming Gemini's own model.
pub fn continued(s: &mut App) {
    moved(s);
}

/// A thread on Gemini with a run going: the composer says "Queue for Gemini", since Gemini cannot be steered.
pub fn working(s: &mut App) {
    moved(s);
    s.draft = rune::TextEdit::new("Also check the README");
}

fn settings(s: &mut App, page: Page) {
    s.tasks = super::sample_tasks();
    s.settings_open = true;
    all(s);
    s.settings_page = page;
}

/// Settings ▸ Providers with Gemini found, its version and signed in.
pub fn providers(s: &mut App) {
    settings(s, Page::Agents);
}

/// Settings ▸ Accounts: one default for each provider, and a Gemini account of the person's not yet signed in.
pub fn accounts(s: &mut App) {
    settings(s, Page::Accounts);
    s.accounts.list = vec![claude_default(6), codex_default(2), gemini_default(1), gemini_work()];
}

/// Add account… with Gemini chosen: the folder it proposes is a `.gemini-` one.
pub fn accounts_add(s: &mut App) {
    accounts(s);
    let mut f = crate::accounts::Form::default();
    f.name = rune::TextEdit::new("Work");
    f.runtime = "gemini".into();
    s.accounts.form = Some(f);
}
