//! Settings ▸ Rounds & wakes: the brake on work that starts by itself (rounds, timers and watches), the limits on timers and
//! watches, and the morning Briefing's notification and time (docs/knowledge/rounds.md, docs/knowledge/waits.md,
//! docs/knowledge/briefing.md).

use rune::{El, col, row, text};
use rune_ui_style::{ButtonVariant, Size};

use super::look::{self, Group, Row, footnote};
use super::Found;
use crate::state::App;
use crate::ui::base::{Theme, glyph};
use crate::ui::button::Button;
use crate::ui::icons;
use crate::ui::input::Input;

pub fn page(s: &App, t: &Theme, f: &Found) -> El {
    look::groups(
        t,
        vec![
            f.lit(t, "settings-rounds-pause", automatic(s, t)),
            f.lit(t, "settings-briefing", briefing(s, t)),
            // Facts, no control: last, so the morning time stays in sight in the default window.
            f.lit(t, "settings-waits", waits(t)),
        ],
    )
}

/// "Timers and watches": what a thread's agent may set, said plainly (the limits are the daemon's, `neko_protocol::waits`).
fn waits(t: &Theme) -> El {
    use neko_protocol::waits::{DAY_MS, TIMERS_PER_THREAD, WATCH_MAX_MS, WATCHES_IN_ALL, WATCHES_PER_THREAD};
    let words = format!(
        "A thread's agent can ask to be woken later: up to {TIMERS_PER_THREAD} timers, from a minute to a week ahead, and {WATCHES_PER_THREAD} watches, for files changing in its folder or a check that succeeds, with at most {WATCHES_IN_ALL} watches across Neko. A watch lasts at most {} days. Each shows on its thread, with Stop watching.",
        WATCH_MAX_MS / DAY_MS
    );
    Group::new("settings-waits", "Timers and watches").row(Row::new("settings-waits-words", &icons::CLOCK, "What a thread may ask for").desc(words).build(t)).build(t)
}

/// "Automatic work": Pause automatic work, the same brake as the Rounds page's button: rounds, timers and watches.
fn automatic(s: &App, t: &Theme) -> El {
    let paused = s.rounds_paused;
    let help = "While paused no schedule starts, no timer wakes a thread and no watch checks; what was due is not made up after. It lasts until you resume, across restarts.";
    let sw = look::switch(t, "settings-rounds-pause", "Pause automatic work", Some(help), paused, false, move |s: &mut App| s.set_rounds_paused(!paused));
    let words = match s.rounds.len() {
        0 => "No schedules yet. Make one on the Schedules page (⌘3).".to_owned(),
        1 => "1 schedule, on the Schedules page (⌘3).".to_owned(),
        n => format!("{n} schedules, on the Schedules page (⌘3)."),
    };
    let foot = col()
        .w_full()
        .gap(t.space.at(1.0))
        .child(footnote(t, "settings-rounds-about", "Schedules start work at set times; timers and watches wake a thread when it asked to be woken."))
        .child(footnote(t, "settings-rounds-count", words));
    Group::new("settings-rounds", "Automatic work").row(Row::new("settings-rounds-pause-row", &crate::icons::PAUSE, "Pause automatic work").desc(help).control(sw).build(t)).foot(foot).build(t)
}

/// The morning Briefing: what it shows, its switch and its time.
fn briefing(s: &App, t: &Theme) -> El {
    let foot = col()
        .w_full()
        .gap(t.space.at(1.0))
        .child(footnote(t, "settings-briefing-about", "What happened while you were away, made from what Neko already keeps. No model writes it, it asks for no key, and it costs nothing."))
        .child(footnote(
            t,
            "settings-briefing-rules",
            "Neko posts it when it is running and this Mac is awake. If the Mac slept through the time, it posts once when it wakes, if it is still that day. It posts nothing when nothing happened.",
        ));
    let mut part = Group::new("settings-briefing", "Morning catch up").foot(foot);
    let shows = ["What still waits for you, first", "What finished, with the first line of each answer", "What your schedules did", "What is still working", "The totals, with the cost as Claude Code reported it"];
    let mut list = col().key("settings-briefing-shows").role("list").label("What the catch up shows").w_full().gap(t.space.at(1.0));
    for line in shows {
        list = list.child(row().role("listitem").label(line).gap(t.space.at(2.5)).center_y().child(glyph(&icons::CHECK, t.control.icon_sm, t.ink_faint())).child(text(line).font(t.ty.xs).color(t.ink_muted()).wrap().min_w(0.0).shrink().a11y_hidden()));
    }
    part = part.row(Row::new("settings-briefing-shows-row", &crate::icons::BRIEFING, "What it shows").below(list).build(t));
    let Some(cfg) = &s.briefing_settings else {
        return part.row(Row::new("settings-briefing-waiting-row", &icons::CLOCK, "Waiting for Neko\u{2026}").build(t).role("status")).build(t);
    };
    let on = cfg.morning_on;
    let mhelp = "One quiet notification, only when something happened. Focus decides what shows.";
    let sw = look::switch(t, "briefing-morning-on", "Tell me when my catch up is ready", Some(mhelp), on, false, move |s: &mut App| s.save_briefing_settings(Some(!on)));
    part = part.row(Row::new("briefing-morning-on-row", &icons::BELL, "Tell me when my catch up is ready").desc(mhelp).control(sw).build(t));
    let typed = s.typed_morning();
    let changed = typed.as_deref().is_some_and(|a| a != cfg.morning_at);
    let invalid = typed.is_none();
    let input = Input::new("briefing-morning-time", &s.briefing_time, |s: &mut App| &mut s.briefing_time)
        .name("Morning time")
        .placeholder("08:00")
        .description("Hours and minutes, 24-hour, like 08:00")
        .width(88.0)
        .invalid(invalid && on)
        .on_submit(|s: &mut App| s.save_briefing_settings(None))
        .build(t);
    let save = Button::<App>::new("briefing-morning-save", "Save").variant(ButtonVariant::Secondary).size(Size::Sm).disabled(!on || !changed).on_press(|s: &mut App| s.save_briefing_settings(None)).build(t);
    let at = row().key("briefing-morning-row").gap(t.space.at(2.0)).center_y().child(input).child(save);
    let mut time = Row::new("briefing-morning-time-row", &icons::CLOCK, "At").aside(at);
    if invalid && on {
        time = time.line(text("Write the time as hours and minutes, like 08:00.").key("briefing-morning-invalid").role("status").font(t.ty.xs).color(t.c.danger.fg).wrap().min_w(0.0));
    }
    part.row(time.build(t)).build(t)
}
