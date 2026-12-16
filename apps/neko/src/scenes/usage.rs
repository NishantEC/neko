//! The Usage page's scenes (docs/knowledge/usage.md): the full page, limits that gave only a status, nothing yet, the small meter at the
//! sidebar's foot, and a thread's Overview line. Placeholder data only.

use neko_protocol::{KittenUsage, LimitWindow, ModelUsage, ProjectUsage, TaskId, ThreadTotals, ThreadUsage, UsageReport, UsageSum};

use super::{HOUR, with_workspaces};
use crate::state::App;
use crate::usage::Range;

const DAY: i64 = 24 * HOUR;

fn id(n: u32) -> TaskId {
    TaskId(format!("task_{n:026}"))
}

fn window(s: &App, kind: &str, used: Option<f64>, status: &str, resets_in_ms: i64) -> LimitWindow {
    LimitWindow { account: "default".into(), kind: kind.into(), utilization: used, status: status.into(), resets_at_ms: Some(s.now_ms + resets_in_ms), seen_ms: s.now_ms - 2 * 60_000 }
}

/// A sum as Claude Code reported it: fresh input, output, cache read, cache write, cost.
fn sum(runs: u32, input: u64, output: u64, read: u64, write: u64, cost: Option<f64>) -> UsageSum {
    UsageSum { runs, input_tokens: input, output_tokens: output, cache_read_tokens: read, cache_write_tokens: write, cost_usd: cost, api_equivalent: cost.is_some() }
}

fn kitten(n: u32, number: &str, title: &str, s: UsageSum) -> KittenUsage {
    KittenUsage { task: id(n), title: title.into(), number: Some(number.into()), sum: s }
}

/// Three weeks of a sample machine: two projects, a thread with kittens, and a thread with none.
fn report(s: &App) -> UsageReport {
    let nightly = ThreadUsage {
        task: id(2),
        title: "Find out why the nightly build of acme-api is slow".into(),
        own: sum(6, 31_000, 62_000, 18_400_000, 1_240_000, Some(6.84)),
        kittens: vec![
            kitten(21, "1", "Profile the cargo build", sum(3, 9_000, 21_000, 6_900_000, 410_000, Some(2.31))),
            kitten(22, "2", "Compare the cache settings", sum(2, 4_000, 9_500, 2_100_000, 150_000, Some(0.74))),
        ],
        side: sum(1, 2_000, 3_500, 800_000, 40_000, Some(0.12)),
    };
    let rename = ThreadUsage { task: id(3), title: "Rename the Settings button to Preferences across the app".into(), own: sum(4, 12_000, 28_000, 5_200_000, 380_000, Some(1.92)), kittens: vec![], side: UsageSum::default() };
    let notes = ThreadUsage { task: id(4), title: "Draft the release notes for 0.2 and send them to Lee for a read".into(), own: sum(2, 3_000, 9_000, 410_000, 90_000, Some(0.28)), kittens: vec![], side: UsageSum::default() };
    let tidy = ThreadUsage { task: id(1), title: "Tidy the Downloads folder into Archive and Screenshots".into(), own: sum(1, 800, 2_100, 0, 21_000, Some(0.06)), kittens: vec![], side: UsageSum::default() };
    let acme = ProjectUsage { workspace: "ws_acme".into(), name: "acme-api".into(), threads: vec![nightly.clone(), rename.clone()] };
    let general = ProjectUsage { workspace: "default".into(), name: "No project".into(), threads: vec![notes.clone(), tidy.clone()] };
    let mut total = UsageSum::default();
    let mut kittens = UsageSum::default();
    let mut side = UsageSum::default();
    for p in [&acme, &general] {
        total.add(&p.whole());
        for t in &p.threads {
            kittens.add(&t.kittens_sum());
            side.add(&t.side);
        }
    }
    // The runs' split by model: Opus and Haiku as said, Sonnet whatever is left, so the rows add up to the total.
    let by_model = split_by_model(&total, &side);
    UsageReport {
        from_ms: s.now_ms - 7 * DAY,
        total,
        kittens,
        side,
        projects: vec![acme, general],
        limits: s.limits.clone(),
        by_model,
    }
}

/// Opus and Haiku with figures of their own, Sonnet the rest of the runs (side questions have no model, so they are not in it).
fn split_by_model(total: &UsageSum, side: &UsageSum) -> Vec<ModelUsage> {
    let opus = sum(3, 6_000, 14_000, 3_900_000, 260_000, Some(2.4));
    let haiku = sum(4, 2_000, 6_000, 900_000, 60_000, Some(0.09));
    let mut sonnet = total.clone();
    sonnet.runs = total.runs - side.runs - opus.runs - haiku.runs;
    for (a, b) in [(&mut sonnet.input_tokens, opus.input_tokens + haiku.input_tokens + side.input_tokens), (&mut sonnet.output_tokens, opus.output_tokens + haiku.output_tokens + side.output_tokens), (&mut sonnet.cache_read_tokens, opus.cache_read_tokens + haiku.cache_read_tokens + side.cache_read_tokens), (&mut sonnet.cache_write_tokens, opus.cache_write_tokens + haiku.cache_write_tokens + side.cache_write_tokens)] {
        *a -= b;
    }
    sonnet.cost_usd = total.cost_usd.map(|c| c - 2.4 - 0.09 - side.cost_usd.unwrap_or(0.0));
    let costed = |m: &UsageSum| m.runs;
    vec![
        ModelUsage { model: "sonnet".into(), costed_runs: costed(&sonnet), sum: sonnet },
        ModelUsage { model: "opus".into(), costed_runs: costed(&opus), sum: opus },
        ModelUsage { model: "haiku".into(), costed_runs: costed(&haiku), sum: haiku },
    ]
}

/// The Model chip's menu open on New thread, with a month of costs for two models and too few runs of the third.
pub fn model_menu(s: &mut App) {
    s.model_costs = vec![
        ModelUsage { model: "sonnet".into(), sum: sum(23, 40_000, 90_000, 9_000_000, 600_000, Some(0.92)), costed_runs: 23 },
        ModelUsage { model: "opus".into(), sum: sum(2, 6_000, 14_000, 900_000, 60_000, Some(0.8)), costed_runs: 2 },
    ];
    s.composer.chip_open = Some(crate::chips::Chip::Model);
}

fn open_page(s: &mut App) {
    with_workspaces(s);
    s.go_new_thread();
    s.usage_open = true;
    s.usage_range = Range::Week;
}

/// The page with all it can say: three limits (one running hot, one on pace, one that only said "close"), the tokens by kind with the
/// cache-hit rate and the cost as reported, and the split with kittens under their thread.
pub fn page(s: &mut App) {
    open_page(s);
    s.limits = vec![
        window(s, "five_hour", Some(0.62), "allowed", 3 * HOUR),
        window(s, "seven_day", Some(0.31), "allowed", 4 * DAY),
        window(s, "seven_day_sonnet", None, "allowed_warning", 2 * DAY),
    ];
    s.usage = Some(report(s));
}

/// A limit that was reached (and said nothing but that) and one close to its end: no percentages that were not reported.
pub fn limited(s: &mut App) {
    open_page(s);
    s.limits = vec![window(s, "five_hour", None, "rejected", 110 * 60_000), window(s, "seven_day", Some(0.82), "allowed_warning", 2 * DAY)];
    s.usage = Some(report(s));
}

/// Nothing is known: no limit reported, no run in the range.
pub fn empty(s: &mut App) {
    open_page(s);
    s.usage_range = Range::Today;
    s.usage = Some(UsageReport { from_ms: s.now_ms - 3 * HOUR, ..Default::default() });
}

/// Today only, one project, no kittens, the limits quiet.
pub fn today(s: &mut App) {
    open_page(s);
    s.usage_range = Range::Today;
    s.limits = vec![window(s, "five_hour", Some(0.12), "allowed", 4 * HOUR), window(s, "seven_day", Some(0.08), "allowed", 5 * DAY)];
    let notes = ThreadUsage { task: id(4), title: "Draft the release notes for 0.2 and send them to Lee for a read".into(), own: sum(2, 3_000, 9_000, 410_000, 90_000, Some(0.28)), kittens: vec![], side: UsageSum::default() };
    let p = ProjectUsage { workspace: "default".into(), name: "No project".into(), threads: vec![notes] };
    s.usage = Some(UsageReport { from_ms: s.now_ms - 3 * HOUR, total: p.whole(), kittens: UsageSum::default(), side: UsageSum::default(), projects: vec![p], limits: s.limits.clone(), by_model: vec![] });
}

/// The sidebar's foot with the meter: the five-hour limit is past half. The thread list behind it is the usual one.
pub fn meter(s: &mut App) {
    with_workspaces(s);
    s.limits = vec![window(s, "five_hour", Some(0.62), "allowed", 3 * HOUR), window(s, "seven_day", Some(0.2), "allowed", 4 * DAY)];
    s.go_new_thread();
}

/// The same, with a limit that was reached.
pub fn meter_limited(s: &mut App) {
    with_workspaces(s);
    s.limits = vec![window(s, "five_hour", None, "rejected", 110 * 60_000)];
    s.go_new_thread();
}

/// The thread whose Overview is open says what it used in all, its kittens included.
pub fn overview(s: &mut App) {
    super::task_undo(s);
    let root = s.open.clone().expect("a thread is open");
    s.thread_usage.insert(root.clone(), ThreadTotals { task: root, sum: sum(5, 21_000, 37_000, 9_800_000, 610_000, Some(3.4)), kittens: sum(2, 4_000, 9_500, 2_100_000, 150_000, Some(0.74)), side: UsageSum::default() });
    super::open_pane(s, crate::pane::Tab::Overview);
}
