//! Usage in the app (docs/knowledge/usage.md): the words and the window's side of the Usage page, the limit bars' sentences, the
//! small meter, and a thread's Overview line. The daemon keeps and adds up what Claude Code reported; nothing here is estimated, and
//! a figure that was not reported is not drawn.

use neko_protocol::schedule::Zone;
use neko_protocol::usage::{Forecast, Pace, meter_window, pace};
use neko_protocol::{LimitWindow, Request, ThreadTotals, UsageSum};

use crate::state::App;
use crate::ui::agent::tokens;

/// How far back the page looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Range {
    Today,
    #[default]
    Week,
    Month,
}

impl Range {
    pub const ALL: [Range; 3] = [Range::Today, Range::Week, Range::Month];
    pub const LABELS: [&'static str; 3] = ["Today", "7 days", "30 days"];

    pub fn index(self) -> usize {
        Range::ALL.iter().position(|r| *r == self).unwrap_or(1)
    }

    pub fn at(i: usize) -> Range {
        Range::ALL.get(i).copied().unwrap_or_default()
    }

    /// Where the range begins: today from the local midnight, the others that many days back from now.
    pub fn from_ms(self, now_ms: i64, utc_offset_s: i64) -> i64 {
        match self {
            Range::Today => crate::state::midnight(now_ms, utc_offset_s),
            Range::Week => now_ms - 7 * 86_400_000,
            Range::Month => now_ms - 30 * 86_400_000,
        }
    }

    /// "today", "the last 7 days", for a sentence.
    pub fn phrase(self) -> &'static str {
        match self {
            Range::Today => "today",
            Range::Week => "in the last 7 days",
            Range::Month => "in the last 30 days",
        }
    }
}

/// "1 h 20 m", "45 m", "1 d 8 h", "under a minute": how long, from seconds, in the two largest units that matter.
pub fn duration(secs: i64) -> String {
    let secs = secs.max(0);
    let (d, h, m) = (secs / 86_400, secs % 86_400 / 3600, secs % 3600 / 60);
    if d > 0 {
        if h > 0 { format!("{d} d {h} h") } else { format!("{d} d") }
    } else if h > 0 {
        if m > 0 { format!("{h} h {m} m") } else { format!("{h} h") }
    } else if m > 0 {
        format!("{m} m")
    } else {
        "under a minute".to_owned()
    }
}

/// The limit as a noun in a sentence: "five-hour limit", "weekly limit for Opus".
pub fn noun(w: &LimitWindow) -> String {
    match w.kind.as_str() {
        "five_hour" => "five-hour limit".to_owned(),
        "seven_day" => "weekly limit".to_owned(),
        "seven_day_opus" => "weekly limit for Opus".to_owned(),
        "seven_day_sonnet" => "weekly limit for Sonnet".to_owned(),
        "seven_day_overage_included" => "weekly limit for one model".to_owned(),
        "overage" => "extra usage".to_owned(),
        _ => w.label().to_lowercase(),
    }
}

/// When it resets, after "resets": "at 17:00" today, else "tomorrow at 09:00", "Friday at 09:00", "30 Nov at 09:00".
pub fn at_phrase(ms: i64, now_ms: i64, zone: &dyn Zone) -> String {
    let w = crate::rounds::when_at(ms, now_ms, zone);
    w.strip_prefix("today ").map_or(w.clone(), str::to_owned)
}

/// The same after "until": "17:00" today, else as `at_phrase`.
pub fn until_phrase(ms: i64, now_ms: i64, zone: &dyn Zone) -> String {
    let w = at_phrase(ms, now_ms, zone);
    w.strip_prefix("at ").map_or(w.clone(), str::to_owned)
}

/// How hot a limit is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heat {
    Quiet,
    Warm,
    Hot,
}

/// One limit as the page draws it.
#[derive(Clone, Debug, PartialEq)]
pub struct LimitLine {
    pub kind: String,
    pub label: String,
    /// "62%", only when Claude Code reported a share.
    pub share_text: Option<String>,
    /// How full the bar is: the share, or full for a limit that was reached with no share given. None: no fill is drawn.
    pub fill: Option<f32>,
    /// Where steady use would be by now.
    pub tick: Option<f32>,
    /// "resets at 17:00", on the label's line.
    pub resets: Option<String>,
    /// The one plain sentence.
    pub sentence: String,
    pub heat: Heat,
}

/// A window as the page says it at `now_ms`.
pub fn limit_line(w: &LimitWindow, now_ms: i64, zone: &dyn Zone) -> LimitLine {
    let p: Pace = pace(w, now_ms);
    let name = noun(w);
    let resets = w.resets_at_ms.map(|at| format!("resets {}", at_phrase(at, now_ms, zone)));
    let share_text = p.used.map(|u| format!("{}%", (u * 100.0).round() as u32));
    let (sentence, heat) = match (&p.forecast, p.used) {
        (Forecast::Limited { resets_at_ms: Some(at) }, _) => (format!("Limited until {}.", until_phrase(*at, now_ms, zone)), Heat::Hot),
        (Forecast::Limited { resets_at_ms: None }, _) => ("Limited. Claude Code did not say until when.".to_owned(), Heat::Hot),
        (Forecast::RunsOut { in_secs }, _) => (format!("At this pace the {name} runs out in {}.", duration(*in_secs)), Heat::Warm),
        (Forecast::OnPace { resets_at_ms }, _) => (format!("On pace, resets {}.", at_phrase(*resets_at_ms, now_ms, zone)), Heat::Quiet),
        (Forecast::Unknown, Some(_)) => match w.resets_at_ms {
            Some(at) => (format!("Too early to forecast. Resets {}.", at_phrase(at, now_ms, zone)), Heat::Quiet),
            None => ("Claude Code did not say when it resets.".to_owned(), Heat::Quiet),
        },
        (Forecast::Unknown, None) if w.warned() => match w.resets_at_ms {
            Some(at) => (format!("Close to the {name}. Resets {}.", at_phrase(at, now_ms, zone)), Heat::Warm),
            None => (format!("Close to the {name}."), Heat::Warm),
        },
        (Forecast::Unknown, None) => match w.resets_at_ms {
            Some(at) => (format!("No share reported. Resets {}.", at_phrase(at, now_ms, zone)), Heat::Quiet),
            None => ("No share reported.".to_owned(), Heat::Quiet),
        },
    };
    let heat = match (heat, p.used) {
        (_, Some(u)) if u >= 0.95 => Heat::Hot,
        (Heat::Quiet, Some(u)) if u >= 0.8 => Heat::Warm,
        (h, _) => h,
    };
    let fill = if matches!(p.forecast, Forecast::Limited { .. }) { Some(1.0) } else { p.used.map(|u| u as f32) };
    LimitLine { kind: w.kind.clone(), label: w.label(), share_text, fill, tick: p.tick.map(|t| t as f32), resets, sentence, heat }
}

/// The windows the page draws now: those that have not reset since Claude Code said them, the short window first.
pub fn live(windows: &[LimitWindow], now_ms: i64) -> Vec<&LimitWindow> {
    windows.iter().filter(|w| !w.over(now_ms)).collect()
}

/// The small meter: shown only when a limit is past half used or reported as close, and never for what is not known.
#[derive(Clone, Debug, PartialEq)]
pub struct Meter {
    /// "Five-hour 62%", "Weekly: close", "Five-hour: limited".
    pub text: String,
    /// The share for its thin bar, when one was reported (full when limited).
    pub fill: Option<f32>,
    pub heat: Heat,
    /// For assistive technology: the whole thing in words.
    pub name: String,
}

pub fn meter(windows: &[LimitWindow], now_ms: i64, zone: &dyn Zone) -> Option<Meter> {
    let w = meter_window(windows, now_ms)?;
    let line = limit_line(w, now_ms, zone);
    let short = match w.kind.as_str() {
        "five_hour" => "Five-hour",
        "seven_day" => "Weekly",
        "seven_day_opus" => "Weekly Opus",
        "seven_day_sonnet" => "Weekly Sonnet",
        _ => "Limit",
    };
    let text = match (&line.share_text, w.rejected(), w.warned()) {
        (_, true, _) => format!("{short}: limited"),
        (Some(share), _, _) => format!("{short} {share}"),
        (None, _, true) => format!("{short}: close"),
        _ => short.to_owned(),
    };
    Some(Meter { name: format!("{}. {} Open Usage.", w.label(), line.sentence), text, fill: line.fill, heat: line.heat })
}

/// Tokens, with the cache-hit rate: "33M tokens". A sum with nothing in it says so.
pub fn tokens_words(s: &UsageSum) -> String {
    format!("{} {}", tokens(s.total_tokens()), if s.total_tokens() == 1 { "token" } else { "tokens" })
}

/// "91% cache hit", or nothing when nothing went in.
pub fn hit_words(s: &UsageSum) -> Option<String> {
    s.cache_hit().map(|h| format!("{}% cache hit", (h * 100.0).round() as u32))
}

/// The cost as Claude Code reported it ("$0.31"), with what kind of price it is when that matters. None when no run reported one.
pub fn cost_words(s: &UsageSum) -> Option<String> {
    s.cost_usd.map(|c| crate::briefing::dollars(c))
}

/// A model key from the daemon (`sonnet`, or a name as Claude Code reported it) in words: "Sonnet"; a run that named none is "Unnamed".
pub fn model_name(key: &str) -> String {
    if key.is_empty() { "Unnamed".to_owned() } else { crate::chips::model_words(key) }
}

/// The note that goes with a cost on a subscription.
pub const API_EQUIVALENT: &str = "API-equivalent, as Claude Code reports it. Not charged on a subscription.";

/// A thread's Overview line: "1.2M tokens · 91% cache hit · $0.42", and its kittens' share when it has them. None before any run
/// reported usage.
pub fn thread_line(t: &ThreadTotals) -> Option<String> {
    if t.sum.is_empty() {
        return None;
    }
    let mut parts = vec![tokens_words(&t.sum)];
    parts.extend(hit_words(&t.sum));
    parts.extend(cost_words(&t.sum));
    let mut said = parts.join(" \u{b7} ");
    if !t.kittens.is_empty() {
        said = format!("{said} \u{b7} kittens {}", tokens(t.kittens.total_tokens()));
    }
    if !t.side.is_empty() {
        said = format!("{said} \u{b7} side questions {}", tokens(t.side.total_tokens()));
    }
    Some(said)
}

impl App {
    /// The Usage page (⌘5, the meter, the menu, ⌘K).
    pub fn open_usage(&mut self) {
        if !self.usage_open {
            self.usage_back = self.open.clone().filter(|_| !self.settings_open && !self.needs_open && !self.rounds_open && !self.briefing_open);
        }
        self.go_new_thread();
        self.usage_open = true;
        self.ask_usage();
        self.send(Request::GetLimits);
    }

    /// Escape: back to the thread the person came from, else Home.
    pub fn leave_usage(&mut self) {
        match self.usage_back.take().filter(|t| self.tasks.iter().any(|x| &x.id == t)) {
            Some(t) => self.open_task_id(&t),
            None => self.go_new_thread(),
        }
    }

    /// The report for the chosen range, asked again.
    pub fn ask_usage(&mut self) {
        let from_ms = self.usage_range.from_ms(self.now_ms, self.utc_offset_s);
        self.send(Request::GetUsage { from_ms });
    }

    pub fn set_usage_range(&mut self, r: Range) {
        if self.usage_range != r {
            self.usage_range = r;
            self.usage = None;
            self.ask_usage();
        }
    }

    /// The meter in the sidebar's foot now.
    pub fn usage_meter(&self) -> Option<Meter> {
        meter(&self.limits, self.now_ms, &*self.zone())
    }

    /// A thread's use with its kittens', asked when its Overview is showing and asked again after a run ended.
    pub fn ask_thread_usage(&mut self, root: &neko_protocol::TaskId) {
        let stale = self.usage_stale.contains(root);
        if (self.thread_usage.contains_key(root) && !stale) || self.usage_asked.contains(root) {
            return;
        }
        if self.send(Request::GetThreadUsage { task: root.clone() }).is_some() {
            self.usage_stale.remove(root);
            self.usage_asked.insert(root.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use neko_protocol::schedule::Fixed;

    const NOW: i64 = 1_800_000_000_000; // a Friday-ish instant; the zone is fixed so only differences matter
    const UTC: Fixed = Fixed(0);

    fn win(kind: &str, used: Option<f64>, left_s: i64, status: &str) -> LimitWindow {
        LimitWindow { account: "default".into(), kind: kind.into(), utilization: used, status: status.into(), resets_at_ms: Some(NOW + left_s * 1000), seen_ms: NOW }
    }

    fn hhmm(ms: i64) -> String {
        let s = ms / 1000 % 86_400;
        format!("{:02}:{:02}", s / 3600, s % 3600 / 60)
    }

    #[test]
    fn durations_use_the_two_units_that_matter() {
        assert_eq!(duration(4800), "1 h 20 m");
        assert_eq!(duration(2700), "45 m");
        assert_eq!(duration(3600), "1 h");
        assert_eq!(duration(86_400 + 8 * 3600 + 120), "1 d 8 h");
        assert_eq!(duration(2 * 86_400), "2 d");
        assert_eq!(duration(20), "under a minute");
        assert_eq!(duration(-5), "under a minute");
    }

    #[test]
    fn spending_too_fast_says_when_it_runs_out() {
        let l = limit_line(&win("five_hour", Some(0.6), 3 * 3600, "allowed"), NOW, &UTC);
        assert_eq!(l.sentence, "At this pace the five-hour limit runs out in 1 h 20 m.");
        assert_eq!((l.share_text.as_deref(), l.heat), (Some("60%"), Heat::Warm));
        assert!((l.tick.unwrap() - 0.4).abs() < 1e-6);
        assert!((l.fill.unwrap() - 0.6).abs() < 1e-6);
        let weekly = limit_line(&win("seven_day", Some(0.9), 3 * 86_400, "allowed_warning"), NOW, &UTC);
        assert!(weekly.sentence.starts_with("At this pace the weekly limit runs out in "), "{}", weekly.sentence);
        assert_eq!(weekly.heat, Heat::Warm, "90 % at this pace is warm");
        assert_eq!(limit_line(&win("five_hour", Some(0.97), 3600, "allowed_warning"), NOW, &UTC).heat, Heat::Hot, "past 95 % reads as hot");
    }

    #[test]
    fn staying_on_pace_says_when_it_resets() {
        let w = win("five_hour", Some(0.2), 3 * 3600, "allowed");
        let l = limit_line(&w, NOW, &UTC);
        assert_eq!(l.sentence, format!("On pace, resets at {}.", hhmm(w.resets_at_ms.unwrap())));
        assert_eq!(l.heat, Heat::Quiet);
        assert_eq!(l.resets.as_deref(), Some(format!("resets at {}", hhmm(w.resets_at_ms.unwrap())).as_str()));
    }

    #[test]
    fn a_limit_that_only_gave_a_status_is_honest_about_it() {
        let reached = limit_line(&win("five_hour", None, 2 * 3600, "rejected"), NOW, &UTC);
        assert!(reached.sentence.starts_with("Limited until "), "{}", reached.sentence);
        assert_eq!((reached.share_text, reached.fill, reached.heat), (None, Some(1.0), Heat::Hot), "no percentage is made up for a limit that was reached");
        let close = limit_line(&win("five_hour", None, 3600, "allowed_warning"), NOW, &UTC);
        assert!(close.sentence.starts_with("Close to the five-hour limit. Resets at "), "{}", close.sentence);
        assert_eq!((close.share_text, close.fill, close.heat), (None, None, Heat::Warm), "close, with no fill and no number");
        let none = LimitWindow { resets_at_ms: None, ..win("five_hour", None, 0, "allowed_warning") };
        assert_eq!(limit_line(&none, NOW, &UTC).sentence, "Close to the five-hour limit.");
    }

    #[test]
    fn early_in_a_window_nothing_is_forecast() {
        let l = limit_line(&win("five_hour", Some(0.3), 5 * 3600 - 30, "allowed"), NOW, &UTC);
        assert!(l.sentence.starts_with("Too early to forecast. Resets at "), "{}", l.sentence);
    }

    #[test]
    fn the_meter_shows_only_past_half_or_close_and_never_for_nothing() {
        assert_eq!(meter(&[], NOW, &UTC), None, "nothing known: no meter");
        assert_eq!(meter(&[win("five_hour", Some(0.3), 3600, "allowed")], NOW, &UTC), None, "under half: none");
        let m = meter(&[win("five_hour", Some(0.62), 3600, "allowed")], NOW, &UTC).unwrap();
        assert_eq!((m.text.as_str(), m.heat), ("Five-hour 62%", Heat::Quiet));
        assert!(m.name.starts_with("Five-hour limit. ") && m.name.ends_with("Open Usage."), "{}", m.name);
        let close = meter(&[win("seven_day", None, 3600, "allowed_warning")], NOW, &UTC).unwrap();
        assert_eq!((close.text.as_str(), close.fill), ("Weekly: close", None));
        let limited = meter(&[win("five_hour", None, 3600, "rejected")], NOW, &UTC).unwrap();
        assert_eq!((limited.text.as_str(), limited.heat), ("Five-hour: limited", Heat::Hot));
        // The window reset after Claude Code said it: the meter goes.
        assert_eq!(meter(&[win("five_hour", Some(0.9), 3600, "allowed_warning")], NOW + 2 * 3600 * 1000, &UTC), None);
        // Two windows: the one that is further along.
        let both = [win("five_hour", Some(0.55), 3600, "allowed"), win("seven_day", Some(0.8), 86_400, "allowed_warning")];
        assert_eq!(meter(&both, NOW, &UTC).unwrap().text, "Weekly 80%");
    }

    #[test]
    fn ranges_begin_where_a_person_expects() {
        let offset = 3600; // an hour east of UTC
        let now = NOW; // an instant; today begins at that day's local midnight
        let midnight = Range::Today.from_ms(now, offset);
        assert!(midnight <= now && now - midnight < 86_400_000);
        assert_eq!((midnight / 1000 + offset) % 86_400, 0, "a local midnight");
        assert_eq!(Range::Week.from_ms(now, offset), now - 7 * 86_400_000);
        assert_eq!(Range::Month.from_ms(now, offset), now - 30 * 86_400_000);
        assert_eq!(Range::at(Range::Month.index()), Range::Month);
        assert_eq!(Range::at(9), Range::Week, "an index out of range falls back to the default");
    }

    #[test]
    fn a_threads_line_says_tokens_cache_and_cost() {
        let sum = UsageSum { runs: 3, input_tokens: 100_000, output_tokens: 20_000, cache_read_tokens: 1_000_000, cache_write_tokens: 80_000, cost_usd: Some(0.42), api_equivalent: true };
        let kittens = UsageSum { runs: 1, output_tokens: 5_000, ..Default::default() };
        let t = ThreadTotals { task: neko_protocol::TaskId("task_a".into()), sum: sum.clone(), kittens, side: UsageSum::default() };
        assert_eq!(thread_line(&t).unwrap(), "1.2M tokens \u{b7} 85% cache hit \u{b7} $0.42 \u{b7} kittens 5k");
        let no_cost = ThreadTotals { task: neko_protocol::TaskId("task_a".into()), sum: UsageSum { cost_usd: None, ..sum }, kittens: UsageSum::default(), side: UsageSum::default() };
        assert!(!thread_line(&no_cost).unwrap().contains('$'), "no cost reported: none shown");
        let empty = ThreadTotals { task: neko_protocol::TaskId("task_a".into()), sum: UsageSum::default(), kittens: UsageSum::default(), side: UsageSum::default() };
        assert_eq!(thread_line(&empty), None);
    }
}
