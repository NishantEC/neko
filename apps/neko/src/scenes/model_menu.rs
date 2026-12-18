//! The Model menu's scenes (docs/knowledge/composer.md, "The Model menu"): the thread's own provider with three Claude accounts and
//! their limits, the same on an account near its limit (amber and red rings), the Codex tab, a tab whose CLI is not installed, and the
//! effort slider in focus. Placeholder data only: accounts named Default, Work and Side.

use neko_protocol::LimitWindow;
use neko_protocol::accounts::Account;

use super::{HOUR, agents_with_providers};
use crate::chips::Chip;
use crate::state::App;

const DAY: i64 = 24 * HOUR;

fn account(id: &str, name: &str, runtime: &str, signed_in: bool) -> Account {
    Account { id: id.into(), name: name.into(), runtime: runtime.into(), folder: (id != "default" && !id.ends_with("-default")).then(|| format!("/Users/example/.{id}")), signed_in: Some(signed_in), login: None, threads: 0, out_until_ms: None, created_ms: 0, projects: vec![], cats: vec![] }
}

fn window(s: &App, account: &str, kind: &str, used: f64, resets_in_ms: i64) -> LimitWindow {
    LimitWindow { account: account.into(), kind: kind.into(), utilization: Some(used), status: "allowed".into(), resets_at_ms: Some(s.now_ms + resets_in_ms), seen_ms: s.now_ms - 2 * 60_000 }
}

/// A thread with a model, an effort and an access chosen, Claude Code and Codex installed (Gemini not), three Claude accounts.
fn base(s: &mut App) {
    super::composer::chips_chosen(s);
    s.runtimes = Some(agents_with_providers(true, neko_protocol::PermissionMode::Follow, true, false));
    s.accounts.list = vec![account("default", "Default", "claude", true), account("acct_work", "Work", "claude", true), account("acct_side", "Side", "claude", false), account("codex-default", "Codex", "codex", true)];
    s.accounts.loaded = true;
    s.model_costs = vec![
        neko_protocol::ModelUsage { model: "opus".into(), sum: neko_protocol::UsageSum { runs: 9, cost_usd: Some(16.56), api_equivalent: true, ..Default::default() }, costed_runs: 9 },
        neko_protocol::ModelUsage { model: "sonnet".into(), sum: neko_protocol::UsageSum { runs: 23, cost_usd: Some(9.66), api_equivalent: true, ..Default::default() }, costed_runs: 23 },
        neko_protocol::ModelUsage { model: "haiku".into(), sum: neko_protocol::UsageSum { runs: 30, cost_usd: Some(1.8), api_equivalent: true, ..Default::default() }, costed_runs: 30 },
    ];
    s.limits = vec![
        window(s, "default", "five_hour", 0.12, 3 * HOUR),
        window(s, "default", "seven_day", 0.34, 4 * DAY),
        window(s, "acct_work", "five_hour", 0.88, 2 * HOUR),
        window(s, "acct_work", "seven_day", 0.71, 3 * DAY),
    ];
}

/// The menu on a thread that has started (its note about a summary), on the Default account: teal rings, Work's under its letter.
pub fn open(s: &mut App) {
    base(s);
    s.composer.chip_open = Some(Chip::Model);
}

/// The thread is on Work, near both limits (amber), and Side's week is nearly gone (red).
pub fn near_limit(s: &mut App) {
    base(s);
    s.limits = vec![
        window(s, "default", "five_hour", 0.12, 3 * HOUR),
        window(s, "default", "seven_day", 0.34, 4 * DAY),
        window(s, "acct_work", "five_hour", 0.88, 2 * HOUR),
        window(s, "acct_work", "seven_day", 0.86, 3 * DAY),
        window(s, "acct_side", "seven_day", 0.97, 2 * DAY),
    ];
    s.accounts.list[2].signed_in = Some(true);
    if let Some(t) = s.open.clone().and_then(|id| s.tasks.iter_mut().find(|t| t.id == id)) {
        t.choices.account = Some("acct_work".into());
    }
    s.composer.chip_open = Some(Chip::Model);
}

/// Looking at the Codex tab: its account, its models, no costs.
pub fn codex(s: &mut App) {
    base(s);
    s.composer.chip_open = Some(Chip::Model);
    s.composer.model_tab = Some("codex".into());
}

/// Looking at the Gemini tab, whose CLI is not installed.
pub fn gemini_missing(s: &mut App) {
    base(s);
    s.composer.chip_open = Some(Chip::Model);
    s.composer.model_tab = Some("gemini".into());
}

/// ⌘⇧E: the same menu with the effort slider in focus, Medium chosen.
pub fn effort(s: &mut App) {
    base(s);
    if let Some(t) = s.open.clone().and_then(|id| s.tasks.iter_mut().find(|t| t.id == id)) {
        t.choices.effort = Some(neko_protocol::Effort::Medium);
    }
    s.composer.chip_open = Some(Chip::Effort);
}
