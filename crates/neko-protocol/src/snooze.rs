//! Snooze: when a snoozed thread comes back (docs/knowledge/threads.md, "Snooze").
//!
//! The choices the person is offered are kept as words, not as instants, and are turned into an instant here with the daemon's
//! clock and zone, so a test moves the clock and a change of clocks (daylight saving) is dealt with the way rounds deal with it
//! (`schedule::local_to_utc`): a morning that does not exist is shifted forward by the gap, one that happens twice is the first.

use serde::{Deserialize, Serialize};

use crate::schedule::{local_parts, local_to_utc, parse_at, Zone};

/// "Later today" is three hours of real time, whatever the clocks do.
pub const LATER_TODAY_MS: i64 = 3 * 3_600_000;
/// "Tomorrow morning" and "Next week" are this local time.
pub const MORNING_MINUTES: u32 = 9 * 60;

/// When a snoozed thread comes back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SnoozeUntil {
    /// Three hours from now.
    LaterToday,
    /// 9:00 local time on the next calendar day.
    TomorrowMorning,
    /// 9:00 local time on the next Monday (a week from now when today is Monday).
    NextWeek,
    /// Pick a time: `days_ahead` calendar days from today (0 is today), at `at` ("HH:MM", local, 24-hour).
    On { days_ahead: u32, at: String },
}

impl SnoozeUntil {
    /// The instant (milliseconds since 1970) this means, from `now_ms`, in `zone`. Err, in words, for a time that is not a time or
    /// has passed.
    pub fn resolve(&self, now_ms: i64, zone: &dyn Zone) -> Result<i64, String> {
        let here = local_parts(zone, now_ms);
        let morning = |days: i64, minutes: u32| local_to_utc(zone, (here.day_number + days) * 86_400 + i64::from(minutes) * 60) * 1000;
        let at = match self {
            SnoozeUntil::LaterToday => now_ms + LATER_TODAY_MS,
            SnoozeUntil::TomorrowMorning => morning(1, MORNING_MINUTES),
            SnoozeUntil::NextWeek => morning(7 - here.weekday.index() as i64, MORNING_MINUTES),
            SnoozeUntil::On { days_ahead, at } => {
                let minutes = parse_at(at).ok_or_else(|| format!("\"{at}\" is not a time. Write it as 09:30."))?;
                morning(i64::from((*days_ahead).min(366)), minutes)
            }
        };
        if at <= now_ms {
            return Err("That time has passed.".to_owned());
        }
        Ok(at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schedule::{days_from_civil, Fixed, Rules};

    fn ms(zone: &dyn Zone, y: i64, m: u32, d: u32, h: u32, min: u32) -> i64 {
        local_to_utc(zone, days_from_civil(y, m, d) * 86_400 + i64::from(h * 3600 + min * 60)) * 1000
    }

    #[test]
    fn the_four_choices_in_a_fixed_zone() {
        let z = Fixed(0);
        // Wednesday 2026-12-02 14:20.
        let now = ms(&z, 2026, 12, 2, 14, 20);
        assert_eq!(SnoozeUntil::LaterToday.resolve(now, &z), Ok(ms(&z, 2026, 12, 2, 17, 20)));
        assert_eq!(SnoozeUntil::TomorrowMorning.resolve(now, &z), Ok(ms(&z, 2026, 12, 3, 9, 0)));
        assert_eq!(SnoozeUntil::NextWeek.resolve(now, &z), Ok(ms(&z, 2026, 12, 7, 9, 0)));
        assert_eq!(SnoozeUntil::On { days_ahead: 0, at: "18:05".into() }.resolve(now, &z), Ok(ms(&z, 2026, 12, 2, 18, 5)));
    }

    #[test]
    fn next_week_on_a_monday_is_a_week_away_and_on_a_sunday_is_tomorrow() {
        let z = Fixed(3600);
        assert_eq!(SnoozeUntil::NextWeek.resolve(ms(&z, 2026, 12, 7, 8, 0), &z), Ok(ms(&z, 2026, 12, 14, 9, 0)));
        assert_eq!(SnoozeUntil::NextWeek.resolve(ms(&z, 2026, 12, 6, 23, 0), &z), Ok(ms(&z, 2026, 12, 7, 9, 0)));
    }

    #[test]
    fn a_time_that_has_passed_or_is_not_a_time_is_refused_in_words() {
        let z = Fixed(0);
        let now = ms(&z, 2026, 12, 2, 14, 20);
        assert_eq!(SnoozeUntil::On { days_ahead: 0, at: "09:00".into() }.resolve(now, &z), Err("That time has passed.".into()));
        assert!(SnoozeUntil::On { days_ahead: 1, at: "soon".into() }.resolve(now, &z).unwrap_err().contains("not a time"));
    }

    #[test]
    fn tomorrow_morning_is_nine_by_the_clocks_of_that_day_across_daylight_saving() {
        let ny = Rules::us(-18_000);
        // Saturday 2026-03-07 evening in New York; the clocks go forward on Sunday the 8th at 02:00.
        let now = ms(&ny, 2026, 3, 7, 20, 0);
        let at = SnoozeUntil::TomorrowMorning.resolve(now, &ny).unwrap();
        assert_eq!(at, ms(&ny, 2026, 3, 8, 9, 0));
        // 09:00 EDT is 13:00 UTC; with the old offset it would have been 14:00 UTC.
        assert_eq!(at.div_euclid(1000).rem_euclid(86_400), 13 * 3600);
        // The fall: Saturday 2026-10-31 evening; the clocks go back on Sunday 11-01 (the first Sunday of November).
        let now = ms(&ny, 2026, 10, 31, 20, 0);
        let at = SnoozeUntil::TomorrowMorning.resolve(now, &ny).unwrap();
        assert_eq!(local_parts(&ny, at).hour, 9);
        assert_eq!(at.div_euclid(1000).rem_euclid(86_400), 14 * 3600, "09:00 EST is 14:00 UTC");
        // Next week across the fall change: Friday 2026-10-30 to Monday 11-02, 09:00 EST (14:00 UTC).
        let now = ms(&ny, 2026, 10, 30, 10, 0);
        let at = SnoozeUntil::NextWeek.resolve(now, &ny).unwrap();
        assert_eq!((local_parts(&ny, at).day, local_parts(&ny, at).hour), (2, 9));
    }

    #[test]
    fn later_today_is_three_real_hours_even_over_a_change_of_clocks() {
        let ny = Rules::us(-18_000);
        // 00:30 on the night the clocks go forward: three real hours later the wall clock reads 04:30.
        let now = ms(&ny, 2026, 3, 8, 0, 30);
        let at = SnoozeUntil::LaterToday.resolve(now, &ny).unwrap();
        assert_eq!(at - now, 3 * 3_600_000);
        let l = local_parts(&ny, at);
        assert_eq!((l.hour, l.minute), (4, 30));
    }

    #[test]
    fn a_picked_time_in_the_skipped_hour_is_shifted_forward_by_the_gap() {
        let ny = Rules::us(-18_000);
        let now = ms(&ny, 2026, 3, 7, 12, 0);
        let at = SnoozeUntil::On { days_ahead: 1, at: "02:30".into() }.resolve(now, &ny).unwrap();
        let l = local_parts(&ny, at);
        assert_eq!((l.day, l.hour, l.minute), (8, 3, 30));
    }

    #[test]
    fn the_choices_round_trip_as_json() {
        let j = serde_json::to_string(&SnoozeUntil::On { days_ahead: 2, at: "07:30".into() }).unwrap();
        assert_eq!(j, r#"{"kind":"on","days_ahead":2,"at":"07:30"}"#);
        assert_eq!(serde_json::from_str::<SnoozeUntil>(r#"{"kind":"tomorrow_morning"}"#).unwrap(), SnoozeUntil::TomorrowMorning);
    }
}
