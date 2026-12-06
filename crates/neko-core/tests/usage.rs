//! Usage you can read at a glance (docs/knowledge/usage.md) in the core: the report by range, project, thread and kitten, the four
//! kinds of tokens and the cache-hit rate, a thread's own totals, and what is kept of the limit windows Claude Code reports. Every
//! test seeds the records it reads and says what time it is; none waits and none calls a model.

#[path = "../../../tests/support/scratch.rs"]
mod scratch;

use neko_core::conductor::{RunBook, Who};
use neko_core::runtime::{AgentEvent, LimitReport, Outcome, Reported};
use neko_core::{Core, FixedClock, Place, SequentialIds};
use neko_protocol::{Pricing, RunId, TaskId};

struct Gone(std::path::PathBuf);
impl Drop for Gone {
    fn drop(&mut self) {
        scratch::remove(&self.0);
    }
}

fn dir() -> Gone {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let d = std::env::temp_dir().join(format!("neko-usage-test-{}-{n}", std::process::id()));
    std::fs::create_dir_all(d.join("w")).unwrap();
    std::fs::create_dir_all(d.join("acme")).unwrap();
    Gone(d)
}

fn open(d: &Gone) -> Core {
    Core::open(&d.0.join("neko.sqlite3"), Box::new(FixedClock::new(1_764_000_000_000, 1000)), Box::new(SequentialIds::default())).unwrap()
}

const HOUR: i64 = 3_600_000;
const DAY: i64 = 24 * HOUR;
const NOW: i64 = 1_764_000_000_000;

fn who(pricing: Pricing) -> Who {
    Who { id: "claude".into(), name: "Claude Code".into(), sign_in: "claude auth login".into(), install: "install".into(), pricing }
}

/// What a run reported: fresh input, output, cache read, cache write (`input_tokens` counts the write, as the stream mapper stores it).
struct Run {
    input: u64,
    output: u64,
    read: u64,
    write: Option<u64>,
    cost: Option<f64>,
    pricing: Pricing,
    started: i64,
    model: Option<&'static str>,
}

impl Run {
    fn at(started: i64, input: u64, output: u64, read: u64, write: u64) -> Run {
        Run { input, output, read, write: Some(write), cost: None, pricing: Pricing::ApiEquivalent, started, model: None }
    }
    fn model(mut self, m: &'static str) -> Run {
        self.model = Some(m);
        self
    }
    fn cost(mut self, c: f64) -> Run {
        self.cost = Some(c);
        self
    }
}

fn run(core: &mut Core, d: &Gone, task: &TaskId, r: Run) -> RunId {
    let place = Place { workdir: d.0.join("w").to_string_lossy().into_owned(), branch: None, base_commit: None, repo: None, plain: false };
    let mut b = RunBook::begin(core, task, who(r.pricing), place, neko_protocol::PermissionMode::Follow, None, None, None).unwrap().0;
    let now = core.now();
    b.on(
        core,
        AgentEvent::Usage(Reported { input_tokens: r.input + r.write.unwrap_or(0), output_tokens: r.output, cached_tokens: r.read, cost_usd: r.cost, model: r.model.map(str::to_owned), context_tokens: None, context_window: None, cache_write_tokens: r.write }),
        now,
    )
    .unwrap();
    let now = core.now();
    b.finish(core, Outcome::Done, None, now, false).unwrap();
    core.store.connection().execute("UPDATE runs SET started_ms = ?2 WHERE id = ?1", rusqlite::params![b.run.id.0, r.started]).unwrap();
    b.run.id.clone()
}

fn acme(core: &mut Core, d: &Gone) -> String {
    core.add_workspace(&d.0.join("acme").to_string_lossy()).unwrap().workspace.id
}

#[test]
fn the_report_counts_only_runs_that_started_in_the_range_and_splits_the_four_kinds() {
    let d = dir();
    let mut core = open(&d);
    let (t, _) = core.create_task("Fix login").unwrap();
    run(&mut core, &d, &t.id, Run::at(NOW - 40 * DAY, 9_999, 9_999, 9_999, 9_999));
    run(&mut core, &d, &t.id, Run::at(NOW - 3 * DAY, 100, 50, 900, 100).cost(0.5));
    run(&mut core, &d, &t.id, Run::at(NOW - HOUR, 20, 10, 400, 0).cost(0.25));
    let month = core.store.usage_report(NOW - 30 * DAY).unwrap();
    let t_sum = &month.total;
    assert_eq!((t_sum.runs, t_sum.input_tokens, t_sum.output_tokens, t_sum.cache_read_tokens, t_sum.cache_write_tokens), (2, 120, 60, 1300, 100), "the 40-day-old run is out");
    assert_eq!(t_sum.cost_usd, Some(0.75));
    assert!(t_sum.api_equivalent, "a subscription's cost is an API-equivalent price");
    assert_eq!(t_sum.cache_hit(), Some(1300.0 / (120.0 + 100.0 + 1300.0)));
    let week = core.store.usage_report(NOW - 7 * DAY).unwrap();
    assert_eq!(week.total.runs, 2);
    let today = core.store.usage_report(NOW - 2 * HOUR).unwrap();
    assert_eq!((today.total.runs, today.total.cache_read_tokens), (1, 400), "only the run an hour ago");
    assert_eq!(core.store.usage_report(NOW - 30 * 60_000).unwrap().total.runs, 0, "nothing in the range: an empty report, not an error");
    assert!(core.store.usage_report(NOW + DAY).unwrap().projects.is_empty());
}

#[test]
fn a_run_recorded_before_the_write_was_kept_counts_it_all_as_input() {
    let d = dir();
    let mut core = open(&d);
    let (t, _) = core.create_task("Old").unwrap();
    run(&mut core, &d, &t.id, Run { write: None, ..Run::at(NOW - HOUR, 1_000, 10, 500, 0) });
    let s = core.store.usage_report(0).unwrap().total;
    assert_eq!((s.input_tokens, s.cache_write_tokens, s.cache_read_tokens), (1_000, 0, 500));
    assert_eq!(s.cache_hit(), Some(500.0 / 1_500.0), "the rate is read over everything that went in, whichever way it was recorded");
}

#[test]
fn a_cost_nobody_reported_is_not_made_up() {
    let d = dir();
    let mut core = open(&d);
    let (t, _) = core.create_task("No price").unwrap();
    run(&mut core, &d, &t.id, Run::at(NOW - HOUR, 10, 10, 10, 10));
    let s = core.store.usage_report(0).unwrap().total;
    assert_eq!((s.cost_usd, s.api_equivalent), (None, false));
    let (t2, _) = core.create_task("Charged").unwrap();
    run(&mut core, &d, &t2.id, Run { pricing: Pricing::Charged, ..Run::at(NOW - HOUR, 1, 1, 1, 1).cost(1.5) });
    let s = core.store.usage_report(0).unwrap().total;
    assert_eq!((s.cost_usd, s.api_equivalent), (Some(1.5), false), "money charged is not marked as an API-equivalent price");
}

#[test]
fn the_split_is_by_project_then_thread_with_kittens_under_their_parent() {
    let d = dir();
    let mut core = open(&d);
    let ws = acme(&mut core, &d);
    let (big, _) = core.create_task_in("Rework billing", Some(&ws)).unwrap();
    let (small, _) = core.create_task("A quick question").unwrap();
    let (k1, _) = core.create_subagent(&big.id, "Check invoices", "Look.", Default::default()).unwrap();
    let (k2, _) = core.create_subagent(&big.id, "Check refunds", "Look.", Default::default()).unwrap();
    let (grand, _) = core.create_subagent(&k1.id, "Read one file", "Read.", Default::default()).unwrap();
    run(&mut core, &d, &big.id, Run::at(NOW - HOUR, 100, 100, 1_000, 0));
    run(&mut core, &d, &k1.id, Run::at(NOW - HOUR, 50, 50, 500, 0));
    run(&mut core, &d, &k1.id, Run::at(NOW - HOUR, 50, 50, 500, 0));
    run(&mut core, &d, &k2.id, Run::at(NOW - HOUR, 10, 10, 10, 0));
    run(&mut core, &d, &grand.id, Run::at(NOW - HOUR, 5, 5, 5, 0));
    run(&mut core, &d, &small.id, Run::at(NOW - HOUR, 30, 30, 30, 0));
    let r = core.store.usage_report(NOW - DAY).unwrap();
    assert_eq!(r.total.runs, 6);
    assert_eq!(r.kittens.runs, 4, "of which kittens: both kittens and the grandkitten");
    assert_eq!(r.kittens.output_tokens, 50 + 50 + 10 + 5);
    assert_eq!(r.projects.len(), 2);
    assert_eq!(r.projects[0].name, "acme", "the project that used more comes first");
    assert_eq!(r.projects[1].name, "General");
    let threads = &r.projects[0].threads;
    assert_eq!(threads.len(), 1, "kittens are not threads of their own");
    let t = &threads[0];
    assert_eq!((t.task.clone(), t.title.as_str()), (big.id.clone(), "Rework billing"));
    assert_eq!((t.own.runs, t.own.output_tokens), (1, 100), "the thread's own runs, without its kittens'");
    let by: Vec<(&str, u32)> = t.kittens.iter().map(|k| (k.title.as_str(), k.sum.runs)).collect();
    assert_eq!(by, vec![("Check invoices", 2), ("Check refunds", 1), ("Read one file", 1)], "busiest kitten first; a grandkitten stays under the thread");
    assert_eq!(t.whole().runs, 5);
    assert_eq!(r.projects[0].whole().output_tokens, 100 + 100 + 10 + 5);
    assert_eq!(r.projects[1].threads[0].own.runs, 1);
}

#[test]
fn a_kitten_that_ran_alone_in_the_range_still_shows_under_its_thread() {
    let d = dir();
    let mut core = open(&d);
    let (thread, _) = core.create_task("Long thread").unwrap();
    let (k, _) = core.create_subagent(&thread.id, "Late helper", "Help.", Default::default()).unwrap();
    run(&mut core, &d, &thread.id, Run::at(NOW - 20 * DAY, 100, 100, 0, 0));
    run(&mut core, &d, &k.id, Run::at(NOW - HOUR, 7, 7, 7, 0));
    let r = core.store.usage_report(NOW - DAY).unwrap();
    let t = &r.projects[0].threads[0];
    assert_eq!((t.title.as_str(), t.own.runs, t.kittens.len()), ("Long thread", 0, 1), "the thread is named for its kitten's sake, with no runs of its own in the range");
    assert_eq!(r.projects[0].name, "General");
}

#[test]
fn a_threads_totals_include_its_kittens_whatever_their_age() {
    let d = dir();
    let mut core = open(&d);
    let (thread, _) = core.create_task("Rework billing").unwrap();
    let (other, _) = core.create_task("Something else").unwrap();
    let (k, _) = core.create_subagent(&thread.id, "Helper", "Help.", Default::default()).unwrap();
    run(&mut core, &d, &thread.id, Run::at(NOW - 90 * DAY, 100, 10, 900, 0).cost(0.5));
    run(&mut core, &d, &k.id, Run::at(NOW - HOUR, 100, 20, 100, 0).cost(0.25));
    run(&mut core, &d, &other.id, Run::at(NOW - HOUR, 999, 999, 999, 0));
    let t = core.store.thread_totals(&thread.id).unwrap();
    assert_eq!((t.sum.runs, t.sum.output_tokens, t.sum.cache_read_tokens, t.sum.cost_usd), (2, 30, 1000, Some(0.75)));
    assert_eq!((t.kittens.runs, t.kittens.output_tokens), (1, 20), "of which the kitten's");
    let none = core.store.thread_totals(&TaskId("task_nobody".into())).unwrap();
    assert!(none.sum.is_empty());
    assert_eq!(core.store.thread_totals(&k.id).unwrap().sum.runs, 1, "asking about a kitten gives its own");
}

fn report(kind: &str, utilization: Option<f64>, status: Option<&str>, resets_at: Option<i64>) -> LimitReport {
    LimitReport { kind: kind.into(), utilization, status: status.map(str::to_owned), resets_at }
}

#[test]
fn limit_windows_are_kept_and_a_repeat_changes_nothing() {
    let d = dir();
    let mut core = open(&d);
    assert!(core.store.limits().unwrap().is_empty(), "nothing is known until Claude Code says");
    let rev = core.store.record_limits(&[report("seven_day", Some(0.3), Some("allowed"), Some(1_764_400_000)), report("five_hour", Some(0.6), Some("allowed"), Some(1_764_010_000))], NOW).unwrap();
    assert!(rev.is_some());
    let l = core.store.limits().unwrap();
    assert_eq!(l.iter().map(|w| w.kind.as_str()).collect::<Vec<_>>(), ["five_hour", "seven_day"], "the short window first");
    assert_eq!((l[0].utilization, l[0].resets_at_ms, l[0].seen_ms), (Some(0.6), Some(1_764_010_000_000), NOW));
    let again = core.store.record_limits(&[report("five_hour", Some(0.6), Some("allowed"), Some(1_764_010_000))], NOW + 5_000).unwrap();
    assert_eq!(again, None, "the same again is not news");
    assert_eq!(core.store.limits().unwrap()[0].seen_ms, NOW + 5_000, "though it is seen again");
    let moved = core.store.record_limits(&[report("five_hour", Some(0.65), None, None)], NOW + 10_000).unwrap();
    assert!(moved.is_some());
    let w = &core.store.limits().unwrap()[0];
    assert_eq!((w.utilization, w.status.as_str(), w.resets_at_ms), (Some(0.65), "allowed", Some(1_764_010_000_000)), "what an event leaves out keeps its earlier value");
    // The report carries them too.
    assert_eq!(core.store.usage_report(0).unwrap().limits.len(), 2);
}

#[test]
fn a_new_window_forgets_the_old_share() {
    let d = dir();
    let mut core = open(&d);
    core.store.record_limits(&[report("five_hour", Some(0.9), Some("allowed_warning"), Some(1_764_010_000))], NOW).unwrap();
    // The window reset: a new reset time, and a status with no share yet. 0.9 is not this window's.
    core.store.record_limits(&[report("five_hour", None, Some("allowed"), Some(1_764_028_000))], NOW + 20_000_000).unwrap();
    let w = &core.store.limits().unwrap()[0];
    assert_eq!((w.utilization, w.status.as_str(), w.resets_at_ms), (None, "allowed", Some(1_764_028_000_000)));
}

#[test]
fn a_bare_allowed_for_a_window_nobody_knows_is_not_kept() {
    let d = dir();
    let mut core = open(&d);
    assert_eq!(core.store.record_limits(&[report("five_hour", None, Some("allowed"), None)], NOW).unwrap(), None);
    assert!(core.store.limits().unwrap().is_empty());
}

#[test]
fn a_status_with_no_share_is_kept_as_a_status() {
    let d = dir();
    let mut core = open(&d);
    core.store.record_limits(&[report("five_hour", None, Some("rejected"), Some(1_764_010_000))], NOW).unwrap();
    let w = &core.store.limits().unwrap()[0];
    assert_eq!((w.utilization, w.status.as_str()), (None, "rejected"), "no percentage is invented for a limit that only said it was reached");
}

#[test]
fn each_model_has_its_runs_and_reported_cost_over_the_last_thirty_days() {
    let d = dir();
    let mut core = open(&d);
    let (t, _) = core.create_task("Costs").unwrap();
    // Sonnet: three runs in range (one reported no cost) and one 40 days old that must not count.
    run(&mut core, &d, &t.id, Run::at(NOW - 40 * DAY, 1, 1, 1, 1).cost(9.0).model("claude-sonnet-4-5-20250929"));
    run(&mut core, &d, &t.id, Run::at(NOW - 20 * DAY, 100, 10, 0, 0).cost(0.02).model("claude-sonnet-4-5-20250929"));
    run(&mut core, &d, &t.id, Run::at(NOW - 2 * DAY, 100, 10, 0, 0).cost(0.06).model("sonnet"));
    run(&mut core, &d, &t.id, Run::at(NOW - DAY, 100, 10, 0, 0).cost(0.04).model("claude-sonnet-4-5-20250929"));
    run(&mut core, &d, &t.id, Run::at(NOW - HOUR, 100, 10, 0, 0).model("sonnet"));
    // Opus: two runs only. Another name stays under its own.
    run(&mut core, &d, &t.id, Run::at(NOW - DAY, 500, 50, 0, 0).cost(0.5).model("opus"));
    run(&mut core, &d, &t.id, Run::at(NOW - DAY, 500, 50, 0, 0).cost(0.3).model("claude-opus-4-1"));
    run(&mut core, &d, &t.id, Run::at(NOW - DAY, 5, 5, 0, 0).cost(0.01).model("mystery-model"));
    run(&mut core, &d, &t.id, Run::at(NOW - DAY, 5, 5, 0, 0));
    let models = core.store.model_costs(NOW - 30 * DAY).unwrap();
    let get = |k: &str| models.iter().find(|m| m.model == k).unwrap_or_else(|| panic!("no {k} in {models:?}"));
    let sonnet = get("sonnet");
    assert_eq!((sonnet.sum.runs, sonnet.costed_runs), (4, 3), "the 40-day-old run is out; a run with no cost counts as a run, not in the average");
    assert!((sonnet.sum.cost_usd.unwrap() - 0.12).abs() < 1e-9);
    assert!((sonnet.average_cost().unwrap() - 0.04).abs() < 1e-9, "the average is over the runs that reported a cost");
    let opus = get("opus");
    assert_eq!((opus.sum.runs, opus.average_cost()), (2, None), "under three runs says nothing");
    assert_eq!(get("mystery-model").sum.runs, 1);
    assert_eq!(get("").sum.runs, 1, "a run that named no model is under an empty key");
    // The split adds up to the total of the same range.
    let report = core.store.usage_report(NOW - 30 * DAY).unwrap();
    assert_eq!(report.by_model, models);
    let mut sum = neko_protocol::UsageSum::default();
    for m in &models {
        sum.add(&m.sum);
    }
    assert_eq!((sum.runs, sum.input_tokens, sum.output_tokens, sum.cost_usd.map(|c| (c * 1000.0).round())), (report.total.runs, report.total.input_tokens, report.total.output_tokens, report.total.cost_usd.map(|c| (c * 1000.0).round())));
}
