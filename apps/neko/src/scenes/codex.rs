//! The scenes of Codex as a second runtime (docs/knowledge/codex.md): the Model chip listing Codex's models, the Provider and account
//! chip with both runtimes, the quiet "Continued on Codex" line after a thread moved, Settings ▸ Providers with Codex found, and
//! Settings ▸ Accounts with Codex's own account and one the person added. Placeholder data only.

use neko_protocol::accounts::Account;
use neko_protocol::{PartBody, PermissionMode, RunStatus, Tone};

use super::{Script, agents_with, new_thread_folder, run, start, task_done};
use crate::settings_view::Page;
use crate::state::App;

pub(super) fn claude_default(threads: u32) -> Account {
    Account { id: "default".into(), name: "Default".into(), runtime: "claude".into(), folder: None, signed_in: Some(true), login: Some("asha@example.com".into()), threads, out_until_ms: None, created_ms: 0, projects: vec![], cats: vec![] }
}

pub(super) fn codex_default(threads: u32) -> Account {
    Account { id: "codex-default".into(), name: "Codex".into(), runtime: "codex".into(), folder: None, signed_in: Some(true), login: Some("ChatGPT".into()), threads, out_until_ms: None, created_ms: 0, projects: vec![], cats: vec![] }
}

fn codex_work() -> Account {
    Account { id: "acct_codex_work".into(), name: "Work".into(), runtime: "codex".into(), folder: Some("/Users/example/.codex-work".into()), signed_in: Some(false), login: None, threads: 0, out_until_ms: None, created_ms: 0, projects: vec![], cats: vec![] }
}

pub(super) fn both(s: &mut App) {
    s.runtimes = Some(agents_with(true, PermissionMode::Follow, true));
    s.accounts.list = vec![claude_default(6), codex_default(2)];
    s.accounts.loaded = true;
}

/// A thread that moved from Claude to Codex: the quiet line where it switched, then a run on Codex.
fn moved(s: &mut App) {
    moved_to(s, both, &Moved { account: "codex-default", runtime: "codex", reported_by: "Codex", model: "gpt-5-codex", window: 272_000 });
}

/// What a thread that moved to another provider is moved to (placeholder data).
pub(super) struct Moved {
    pub account: &'static str,
    pub runtime: &'static str,
    pub reported_by: &'static str,
    pub model: &'static str,
    pub window: u64,
}

/// A started thread that moved to another provider: the quiet line where it switched, then a run on the new runtime, with the usage that run
/// itself reported (its own model and context window, never the first run's: the Usage line reads the newest).
pub(super) fn moved_to(s: &mut App, setup: fn(&mut App), to: &Moved) {
    task_done(s);
    setup(s);
    let id = s.open.clone().expect("a thread is open");
    let task = {
        let t = s.tasks.iter_mut().find(|t| t.id == id).expect("its row");
        t.choices.account = Some(to.account.into());
        t.clone()
    };
    let at = start(s) + 20 * 60_000;
    let book = s.books.get_mut(&id).expect("its book");
    let mut sc = Script::new(&task, "run_2", at);
    sc.seq = book.parts.iter().map(|p| p.seq).max().unwrap_or(0);
    sc.part(PartBody::Notice { tone: Tone::Info, text: format!("Continued on {}", neko_protocol::accounts::runtime_words(to.runtime)), next: None, failure: None, busy: None }, 0, true);
    sc.person("Also rename it in the help pages.");
    sc.say("The help page now says **Preferences** too. That was the last place.", true);
    let mut second = run("run_2", &task, RunStatus::Done, at, 31);
    second.runtime = to.runtime.into();
    second.model = Some(to.model.into());
    second.changes = None;
    if let Some(u) = second.usage.as_mut() {
        u.model = Some(to.model.into());
        u.reported_by = to.reported_by.into();
        u.pricing = neko_protocol::Pricing::Unknown;
        u.cost_usd = None;
        u.context_tokens = Some(31_000);
        u.context_window = Some(to.window);
    }
    book.runs.push(second);
    book.parts.extend(sc.parts);
}

/// The Model chip of a thread on Codex, its menu open: Codex's own models, no Claude names and no costs.
pub fn model_chip(s: &mut App) {
    moved(s);
    s.composer.chip_open = Some(crate::chips::Chip::Model);
}

/// A started thread's provider chip, its menu open: Claude and Codex, and the line about the next message.
pub fn provider_chip(s: &mut App) {
    task_done(s);
    both(s);
    s.composer.chip_open = Some(crate::chips::Chip::Account);
}

/// A new thread's provider chip with both runtimes (nothing has started: no line about a summary).
pub fn provider_chip_new(s: &mut App) {
    new_thread_folder(s);
    both(s);
    s.composer.chip_open = Some(crate::chips::Chip::Account);
}

/// The thread after it moved: "Continued on Codex" where it switched.
pub fn continued(s: &mut App) {
    moved(s);
}

fn settings(s: &mut App, page: Page) {
    s.tasks = super::sample_tasks();
    s.settings_open = true;
    both(s);
    s.settings_page = page;
}

/// Settings ▸ Providers with Codex found, its version and signed in.
pub fn providers(s: &mut App) {
    settings(s, Page::Agents);
}

/// Settings ▸ Accounts: Claude's Default, Codex's own, and a Codex account of the person's not yet signed in.
pub fn accounts(s: &mut App) {
    settings(s, Page::Accounts);
    s.accounts.list = vec![claude_default(6), codex_default(2), codex_work()];
}

/// Add account… with Codex chosen: the folder it proposes is a `.codex-` one.
pub fn accounts_add(s: &mut App) {
    accounts(s);
    let mut f = crate::accounts::Form::default();
    f.name = rune::TextEdit::new("Work");
    f.runtime = "codex".into();
    s.accounts.form = Some(f);
}
