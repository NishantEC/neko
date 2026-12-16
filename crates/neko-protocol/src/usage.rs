//! Usage you can read at a glance (docs/knowledge/usage.md): tokens by kind, the cache-hit rate, the limits Claude Code reports and
//! the pace maths on them. Pure data and arithmetic, so the daemon, the app and the tests share one definition.
//!
//! Nothing here is estimated. A figure Claude Code did not report is absent (`None`) or zero, and no price table exists: a cost is
//! the sum of what was reported.
//!
//! The pace maths (a tick for steady use, a forecast from the current rate) is written fresh for Neko. Synara (MIT) and Pogon show
//! the same idea; no code was taken.

use serde::{Deserialize, Serialize};

use crate::{TaskId, UsageTotal};

/// Seconds in the five-hour window Claude Code reports (its own constant, `windowSeconds: 18000`).
pub const FIVE_HOUR_SECS: i64 = 5 * 3600;
/// Seconds in the weekly windows (`windowSeconds: 604800`).
pub const SEVEN_DAY_SECS: i64 = 7 * 86_400;

/// A limit window as Claude Code last reported it, kept so a window outlives the run that reported it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LimitWindow {
    /// The account whose limit it is (version 57): an id from `list_accounts`; `default` for what was kept before there were accounts.
    #[serde(default = "default_account", skip_serializing_if = "is_default_account")]
    pub account: String,
    /// `five_hour`, `seven_day`, `seven_day_opus`, `seven_day_sonnet`, `seven_day_overage_included` or `overage`.
    pub kind: String,
    /// The share used, 0 to 1 (above 1 when use ran past the window's cap). None when only a status was reported.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub utilization: Option<f64>,
    /// `allowed`, `allowed_warning` or `rejected`; empty when a window was reported with no status.
    pub status: String,
    /// When the window resets, as epoch milliseconds. None when none was reported.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_at_ms: Option<i64>,
    /// When Claude Code last said this, epoch milliseconds.
    pub seen_ms: i64,
}

fn default_account() -> String {
    crate::accounts::DEFAULT.to_owned()
}

fn is_default_account(a: &String) -> bool {
    a == crate::accounts::DEFAULT
}

impl LimitWindow {
    /// How long the whole window lasts, when it is a window Neko knows the length of.
    pub fn window_secs(&self) -> Option<i64> {
        match self.kind.as_str() {
            "five_hour" => Some(FIVE_HOUR_SECS),
            "seven_day" | "seven_day_opus" | "seven_day_sonnet" | "seven_day_overage_included" => Some(SEVEN_DAY_SECS),
            _ => None,
        }
    }

    /// The name the person reads.
    pub fn label(&self) -> String {
        match self.kind.as_str() {
            "five_hour" => "Five-hour limit".to_owned(),
            "seven_day" => "Weekly limit".to_owned(),
            "seven_day_opus" => "Weekly limit, Opus".to_owned(),
            "seven_day_sonnet" => "Weekly limit, Sonnet".to_owned(),
            "seven_day_overage_included" => "Weekly limit, one model".to_owned(),
            "overage" => "Extra usage".to_owned(),
            other => other.replace('_', " "),
        }
    }

    /// The window has reset since Claude Code last said anything: what it said is no longer true.
    pub fn over(&self, now_ms: i64) -> bool {
        self.resets_at_ms.is_some_and(|at| at <= now_ms)
    }

    pub fn warned(&self) -> bool {
        self.status == "allowed_warning"
    }

    pub fn rejected(&self) -> bool {
        self.status == "rejected"
    }
}

/// What the current pace comes to.
#[derive(Clone, Debug, PartialEq)]
pub enum Forecast {
    /// Not enough is known: no share, no reset time, or too little of the window has passed to say.
    Unknown,
    /// The limit is reached; it comes back at `resets_at_ms` (None: no time reported).
    Limited { resets_at_ms: Option<i64> },
    /// At this pace the window runs out `in_secs` from now, before it resets.
    RunsOut { in_secs: i64 },
    /// At this pace the window lasts until it resets.
    OnPace { resets_at_ms: i64 },
}

/// Where a window stands against steady use.
#[derive(Clone, Debug, PartialEq)]
pub struct Pace {
    /// The share used, 0 to 1 (clamped for drawing), when reported.
    pub used: Option<f64>,
    /// The share of the window that has passed, 0 to 1: where steady use would be by now. None when the length or the reset time is
    /// not known.
    pub tick: Option<f64>,
    pub forecast: Forecast,
}

/// Too little of a window has passed for a rate to mean anything: under this share of it, no forecast is made.
const TOO_EARLY: f64 = 0.02;

/// A window's pace at `now_ms`. A window that has reset is never passed in: callers drop it (`LimitWindow::over`).
pub fn pace(w: &LimitWindow, now_ms: i64) -> Pace {
    let used = w.utilization.map(|u| u.max(0.0));
    let tick = match (w.window_secs(), w.resets_at_ms) {
        (Some(len), Some(at)) => {
            let left = ((at - now_ms) as f64 / 1000.0).clamp(0.0, len as f64);
            Some(1.0 - left / len as f64)
        }
        _ => None,
    };
    if w.rejected() || used.is_some_and(|u| u >= 1.0) {
        return Pace { used: used.map(|u| u.min(1.0)), tick, forecast: Forecast::Limited { resets_at_ms: w.resets_at_ms } };
    }
    let forecast = match (used, tick, w.resets_at_ms) {
        (Some(u), Some(t), Some(at)) if t >= TOO_EARLY => {
            if u <= 0.0 {
                Forecast::OnPace { resets_at_ms: at }
            } else {
                // Used `u` of the window in `t` of its length: the rest, `1 - u`, lasts `(1 - u) / u * t` of the length.
                let len = w.window_secs().unwrap_or(0) as f64;
                let in_secs = ((1.0 - u) / u * t * len).round() as i64;
                if now_ms / 1000 + in_secs < at / 1000 { Forecast::RunsOut { in_secs } } else { Forecast::OnPace { resets_at_ms: at } }
            }
        }
        _ => Forecast::Unknown,
    };
    Pace { used: used.map(|u| u.min(1.0)), tick, forecast }
}

/// Whether a small meter should show for this window: past half used, or reported as close or reached. A window that is over, or
/// that nothing is known about, never shows.
pub fn meter_worthy(w: &LimitWindow, now_ms: i64) -> bool {
    !w.over(now_ms) && (w.warned() || w.rejected() || w.utilization.is_some_and(|u| u >= 0.5))
}

/// The most used of the windows worth a meter now, if any.
pub fn meter_window(windows: &[LimitWindow], now_ms: i64) -> Option<&LimitWindow> {
    windows.iter().filter(|w| meter_worthy(w, now_ms)).max_by(|a, b| {
        let rank = |w: &LimitWindow| (w.rejected(), w.utilization.unwrap_or(if w.warned() { 0.75 } else { 0.0 }));
        rank(a).partial_cmp(&rank(b)).unwrap_or(std::cmp::Ordering::Equal)
    })
}

/// Tokens by kind and what they cost, for some set of runs, as reported.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct UsageSum {
    pub runs: u32,
    /// Fresh input: not read from the cache and not written to it.
    pub input_tokens: u64,
    pub output_tokens: u64,
    /// Input read from the prompt cache.
    pub cache_read_tokens: u64,
    /// Input written to the prompt cache. Runs recorded before Neko kept this count it in `input_tokens`.
    pub cache_write_tokens: u64,
    /// The sum of the costs reported; None when no run reported one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
    /// Some of the cost is an API-equivalent price, not money charged.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub api_equivalent: bool,
}

impl UsageSum {
    /// Every token counted: input, output, cache read and cache write.
    pub fn total_tokens(&self) -> u64 {
        self.input_tokens + self.output_tokens + self.cache_read_tokens + self.cache_write_tokens
    }

    /// The share of what went in that came from the cache: read over (input + cache write + cache read). None when nothing went in.
    pub fn cache_hit(&self) -> Option<f64> {
        let went_in = self.input_tokens + self.cache_write_tokens + self.cache_read_tokens;
        (went_in > 0).then(|| self.cache_read_tokens as f64 / went_in as f64)
    }

    pub fn add(&mut self, other: &UsageSum) {
        self.runs += other.runs;
        self.input_tokens += other.input_tokens;
        self.output_tokens += other.output_tokens;
        self.cache_read_tokens += other.cache_read_tokens;
        self.cache_write_tokens += other.cache_write_tokens;
        if let Some(c) = other.cost_usd {
            self.cost_usd = Some(self.cost_usd.unwrap_or(0.0) + c);
        }
        self.api_equivalent |= other.api_equivalent;
    }

    pub fn is_empty(&self) -> bool {
        self.runs == 0
    }
}

/// One kitten's own use, under the thread it belongs to.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KittenUsage {
    pub task: TaskId,
    pub title: String,
    /// Its number under the thread ("2", "1.1"), when it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<String>,
    pub sum: UsageSum,
}

/// One thread's use: its own runs, and its kittens' apart.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThreadUsage {
    pub task: TaskId,
    pub title: String,
    /// The thread's own runs.
    pub own: UsageSum,
    /// Its kittens' runs, one line each (the ones that ran in the range).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kittens: Vec<KittenUsage>,
    /// What side questions asked in this thread used (`side-and-fork.md`), apart.
    #[serde(default, skip_serializing_if = "UsageSum::is_empty")]
    pub side: UsageSum,
}

impl ThreadUsage {
    pub fn kittens_sum(&self) -> UsageSum {
        let mut s = UsageSum::default();
        for k in &self.kittens {
            s.add(&k.sum);
        }
        s
    }

    /// The thread and its kittens together.
    pub fn whole(&self) -> UsageSum {
        let mut s = self.own.clone();
        s.add(&self.kittens_sum());
        s.add(&self.side);
        s
    }
}

/// One project's use. General and a removed project's threads appear under their own names.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProjectUsage {
    pub workspace: String,
    pub name: String,
    /// Busiest thread first.
    pub threads: Vec<ThreadUsage>,
}

impl ProjectUsage {
    pub fn whole(&self) -> UsageSum {
        let mut s = UsageSum::default();
        for t in &self.threads {
            s.add(&t.whole());
        }
        s
    }
}

/// What the Usage view shows for one range.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct UsageReport {
    /// The range began here (runs that started at or after it count).
    pub from_ms: i64,
    /// Everything in the range.
    pub total: UsageSum,
    /// Of which kittens' runs.
    pub kittens: UsageSum,
    /// Of which side questions.
    #[serde(default, skip_serializing_if = "UsageSum::is_empty")]
    pub side: UsageSum,
    /// Biggest project first.
    pub projects: Vec<ProjectUsage>,
    /// The limits Claude Code last reported (whatever their age: a window that has reset is dropped by the screen).
    pub limits: Vec<LimitWindow>,
    /// What each model's runs used, biggest first (version 53). Side questions are not in it: they have no model of their own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub by_model: Vec<ModelUsage>,
}

/// One model's runs in a range (version 53). `model` is the family key (`opus`, `sonnet`, `haiku`) when the name Claude Code reported
/// has one, else the name as reported; a run that named no model is under an empty key.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct ModelUsage {
    pub model: String,
    pub sum: UsageSum,
    /// How many of the runs reported a cost: the average is over these, never over runs that said nothing.
    pub costed_runs: u32,
}

impl ModelUsage {
    /// The average reported cost of a run, from at least `MIN_RUNS` runs that reported one.
    pub fn average_cost(&self) -> Option<f64> {
        let cost = self.sum.cost_usd?;
        (self.costed_runs >= MIN_RUNS_FOR_AVERAGE && self.sum.runs >= MIN_RUNS_FOR_AVERAGE).then(|| cost / f64::from(self.costed_runs))
    }
}

/// Fewer runs than this say nothing about what a model costs.
pub const MIN_RUNS_FOR_AVERAGE: u32 = 3;

/// The key runs are grouped under: the family in a model's name, else the name as reported.
pub fn model_key(reported: &str) -> String {
    let l = reported.to_ascii_lowercase();
    for family in ["opus", "sonnet", "haiku"] {
        if l.contains(family) {
            return family.to_owned();
        }
    }
    reported.trim().to_owned()
}

/// A thread's use for its Overview line, kittens included.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThreadTotals {
    pub task: TaskId,
    /// The thread and its kittens, whatever their age.
    pub sum: UsageSum,
    /// Of which kittens.
    pub kittens: UsageSum,
    /// Of which side questions.
    #[serde(default, skip_serializing_if = "UsageSum::is_empty")]
    pub side: UsageSum,
}

impl From<&UsageSum> for UsageTotal {
    fn from(s: &UsageSum) -> Self {
        UsageTotal { runs: s.runs, input_tokens: s.input_tokens + s.cache_write_tokens, output_tokens: s.output_tokens, cost_usd: s.cost_usd, api_equivalent: s.api_equivalent }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_800_000_000_000;

    fn five_hour(used: Option<f64>, left_s: i64, status: &str) -> LimitWindow {
        LimitWindow { account: "default".into(), kind: "five_hour".into(), utilization: used, status: status.into(), resets_at_ms: Some(NOW + left_s * 1000), seen_ms: NOW }
    }

    #[test]
    fn the_tick_is_how_much_of_the_window_has_passed() {
        // Three hours left of five: two hours, 40 %, have passed.
        let p = pace(&five_hour(Some(0.1), 3 * 3600, "allowed"), NOW);
        assert!((p.tick.unwrap() - 0.4).abs() < 1e-9);
        // At the start and at the end.
        assert!((pace(&five_hour(Some(0.0), 5 * 3600, "allowed"), NOW).tick.unwrap()).abs() < 1e-9);
        assert!((pace(&five_hour(Some(0.9), 0, "allowed"), NOW).tick.unwrap() - 1.0).abs() < 1e-9);
        // A reset time further off than the window is long (a stale or odd report) clamps to the start.
        assert_eq!(pace(&five_hour(Some(0.1), 9 * 3600, "allowed"), NOW).tick, Some(0.0));
    }

    #[test]
    fn spending_faster_than_the_window_runs_out_before_the_reset() {
        // 60 % used after 2 of 5 hours (40 %): 40 % is left, at 0.6/2h = 0.3 per hour it lasts 4/3 h = 1 h 20 m.
        let p = pace(&five_hour(Some(0.6), 3 * 3600, "allowed"), NOW);
        assert_eq!(p.forecast, Forecast::RunsOut { in_secs: 4800 });
    }

    #[test]
    fn spending_slower_than_the_window_lasts_until_the_reset() {
        // 20 % used after 2 of 5 hours: 80 % left at 0.1 per hour is 8 hours, more than the 3 left.
        let at = NOW + 3 * 3600 * 1000;
        assert_eq!(pace(&five_hour(Some(0.2), 3 * 3600, "allowed"), NOW).forecast, Forecast::OnPace { resets_at_ms: at });
        // Nothing used yet, well into the window.
        assert_eq!(pace(&five_hour(Some(0.0), 3 * 3600, "allowed"), NOW).forecast, Forecast::OnPace { resets_at_ms: at });
    }

    #[test]
    fn running_out_exactly_at_the_reset_counts_as_on_pace() {
        // 50 % used after half the window: it lasts exactly to the reset.
        let half = five_hour(Some(0.5), 9000, "allowed");
        assert_eq!(pace(&half, NOW).forecast, Forecast::OnPace { resets_at_ms: half.resets_at_ms.unwrap() });
    }

    #[test]
    fn a_reached_limit_says_when_it_comes_back() {
        let p = pace(&five_hour(None, 2 * 3600, "rejected"), NOW);
        assert_eq!(p.forecast, Forecast::Limited { resets_at_ms: Some(NOW + 2 * 3600 * 1000) });
        assert_eq!(p.used, None, "no share was reported, so none is drawn");
        let full = pace(&five_hour(Some(1.2), 3600, "allowed"), NOW);
        assert!(matches!(full.forecast, Forecast::Limited { .. }));
        assert_eq!(full.used, Some(1.0), "past the cap draws as a full bar");
    }

    #[test]
    fn too_little_known_is_not_forecast() {
        // Only a status: no share.
        assert_eq!(pace(&five_hour(None, 3600, "allowed_warning"), NOW).forecast, Forecast::Unknown);
        // A moment after the window opened a rate means nothing.
        assert_eq!(pace(&five_hour(Some(0.3), 5 * 3600 - 60, "allowed"), NOW).forecast, Forecast::Unknown);
        // A window of unknown length has no tick.
        let w = LimitWindow { account: "default".into(), kind: "overage".into(), ..five_hour(Some(0.3), 3600, "allowed") };
        let p = pace(&w, NOW);
        assert_eq!((p.tick, p.forecast), (None, Forecast::Unknown));
    }

    #[test]
    fn a_reset_passing_makes_the_old_report_stale() {
        let w = five_hour(Some(0.9), 600, "allowed_warning");
        assert!(!w.over(NOW));
        assert!(meter_worthy(&w, NOW));
        let later = NOW + 601_000;
        assert!(w.over(later), "the reset time has passed");
        assert!(!meter_worthy(&w, later), "a reset window shows no meter");
        assert_eq!(meter_window(&[w], later), None);
    }

    #[test]
    fn the_meter_shows_past_half_or_when_close_and_never_for_nothing() {
        assert!(!meter_worthy(&five_hour(Some(0.49), 3600, "allowed"), NOW));
        assert!(meter_worthy(&five_hour(Some(0.5), 3600, "allowed"), NOW));
        assert!(meter_worthy(&five_hour(None, 3600, "allowed_warning"), NOW), "close, with no share");
        assert!(meter_worthy(&five_hour(None, 3600, "rejected"), NOW));
        assert!(!meter_worthy(&five_hour(None, 3600, "allowed"), NOW), "allowed and nothing more says nothing");
        assert_eq!(meter_window(&[], NOW), None);
        // The reached limit beats a fuller bar; else the fuller bar wins.
        let weekly = LimitWindow { account: "default".into(), kind: "seven_day".into(), ..five_hour(Some(0.8), 86_400, "allowed_warning") };
        let five = five_hour(Some(0.6), 3600, "allowed");
        assert_eq!(meter_window(&[five.clone(), weekly.clone()], NOW).unwrap().kind, "seven_day");
        let reached = five_hour(None, 3600, "rejected");
        assert_eq!(meter_window(&[reached, weekly], NOW).unwrap().kind, "five_hour");
    }

    #[test]
    fn the_cache_hit_rate_is_read_over_everything_that_went_in() {
        let s = UsageSum { input_tokens: 100, output_tokens: 50, cache_read_tokens: 900, cache_write_tokens: 100, ..Default::default() };
        assert_eq!(s.cache_hit(), Some(900.0 / 1100.0));
        assert_eq!(s.total_tokens(), 1150);
        assert_eq!(UsageSum::default().cache_hit(), None, "nothing went in: no rate, not 0 %");
        let none = UsageSum { input_tokens: 10, ..Default::default() };
        assert_eq!(none.cache_hit(), Some(0.0));
    }

    #[test]
    fn sums_add_and_keep_costs_honest() {
        let mut a = UsageSum { runs: 1, input_tokens: 1, ..Default::default() };
        a.add(&UsageSum { runs: 1, output_tokens: 2, cost_usd: Some(0.5), api_equivalent: true, ..Default::default() });
        a.add(&UsageSum { runs: 1, cache_read_tokens: 3, ..Default::default() });
        assert_eq!((a.runs, a.input_tokens, a.output_tokens, a.cache_read_tokens), (3, 1, 2, 3));
        assert_eq!(a.cost_usd, Some(0.5));
        assert!(a.api_equivalent);
        let mut b = UsageSum::default();
        b.add(&UsageSum { runs: 1, ..Default::default() });
        assert_eq!(b.cost_usd, None, "no run reported a cost: none is shown");
    }
}
