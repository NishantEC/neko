//! Settings ▸ General: what Return does while the agent works, how the sidebar lists threads, and while Neko works (the Mac kept awake,
//! threads a restart cut off carrying on: docs/knowledge/run-guard.md).

use rune::El;

use super::look::{self, Group, Row, footnote, page_row_link};
use super::Found;
use crate::state::App;
use crate::threads::Grouping;
use crate::ui::base::{Size, Theme};
use crate::ui::icons;
use crate::ui::segmented_control::SegmentedControl;

pub fn page(s: &App, t: &Theme, f: &Found) -> El {
    // What Return, ⌥Return and ⌘Return do while Claude works is given out with the other keys.
    let sending = Group::new("settings-sending", "While Claude works").row(
        Row::new("settings-sending-row", &icons::KEY_RETURN, "Return, \u{2325}Return and \u{2318}Return")
            .desc("What they do with words typed while Claude works is chosen with the other keys.")
            .aside(page_row_link(t, "settings-sending-link", "Shortcuts", super::Page::Shortcuts))
            .build(t),
    );
    let mut groups = vec![f.lit(t, "settings-sending", sending.build(t)), threads(s, t, f)];
    if let Some((_, settings)) = &s.runtimes {
        groups.push(while_working(t, f, settings));
    }
    look::groups(t, groups)
}

/// "While Neko works": the Mac stays awake while runs work, and threads a restart cut off may carry on by themselves.
fn while_working(t: &Theme, f: &Found, settings: &neko_protocol::Settings) -> El {
    let awake = !settings.mac_may_sleep;
    let resume = settings.resume_after_restart;
    let keep_help = "While a thread works, or a schedule is due within five minutes, the Mac does not go to sleep on its own. The display may still sleep.";
    let keep = look::switch(t, "settings-keep-awake", "Keep the Mac awake while Neko works", Some(keep_help), awake, false, move |s: &mut App| s.change_settings(|x| x.mac_may_sleep = awake));
    let carry_help = "A thread whose work a restart cut off carries on by itself, told \u{201c}Neko restarted; continue.\u{201d}";
    let carry = look::switch(t, "settings-resume-after-restart", "After Neko restarts, continue interrupted threads", Some(carry_help), resume, false, move |s: &mut App| s.change_settings(|x| x.resume_after_restart = !resume));
    Group::new("settings-while-working", "While Neko works")
        .row(f.lit_row(t, "settings-keep-awake", Row::new("settings-keep-awake-row", &crate::icons::SUN, "Keep the Mac awake while Neko works").desc(keep_help).control(keep).build(t)))
        .row(f.lit_row(t, "settings-resume-after-restart", Row::new("settings-resume-after-restart-row", &icons::RETRY, "After Neko restarts, continue interrupted threads").desc(carry_help).control(carry).build(t)))
        .build(t)
}

impl App {
    /// One change to the settings, sent whole (the daemon answers with them, and every screen hears).
    pub fn change_settings(&mut self, change: impl FnOnce(&mut neko_protocol::Settings)) {
        if let Some((_, s)) = &self.runtimes {
            let mut settings = s.clone();
            change(&mut settings);
            self.send(neko_protocol::Request::SetSettings { settings });
        }
    }
}

/// "Threads in the sidebar": the View menu's choices, kept here too, and the week after which a quiet thread settles.
fn threads(s: &App, t: &Theme, f: &Found) -> El {
    let chosen = match s.grouping {
        Grouping::Project => 0,
        Grouping::None => 1,
    };
    let group_help = "By project: one group for each project, No project last. One list: every thread together, the newest activity first.";
    let group = SegmentedControl::<App>::new("settings-grouping", "Group threads", &["By project", "One list"], chosen)
        .size(Size::Sm)
        .on_change(|s: &mut App, i| s.set_grouping(if i == 1 { Grouping::None } else { Grouping::Project }))
        .build(t)
        .description(group_help);
    let settled = s.show_settled;
    let archived = s.show_archived;
    let settled_help = "Open each group's Put away line. Folded, it still says how many.";
    let settle = look::switch(t, "settings-show-settled", "Show put away threads", Some(settled_help), settled, false, move |s: &mut App| s.set_show_settled(!settled));
    let archived_help = "Archived threads sleep out of every list until you restore one.";
    let archive = look::switch(t, "settings-show-archived", "Show archived threads", Some(archived_help), archived, false, move |s: &mut App| s.set_show_archived(!archived));
    let days = AUTO_SETTLE_DAYS;
    let after_done = s.runtimes.as_ref().is_some_and(|(_, x)| x.settle_after_done);
    let day_help = "A thread that finished a day ago, when nothing waits in it: no request or question, nothing unread, no timer or watch, no copy of its own with changes that have not landed.";
    let day = look::switch(t, "settings-settle-after-done", "Put away threads a day after they're done", Some(day_help), after_done, false, move |s: &mut App| s.change_settings(|x| x.settle_after_done = !after_done));
    let foot = footnote(
        t,
        "settings-auto-settle",
        format!("Putting away only moves a thread to the Put away line. A thread with nothing new for {days} days is put away by itself, unless it is pinned, working or waiting for you. New activity brings it back."),
    );
    Group::new("settings-threads", "Threads in the sidebar")
        .row(f.lit_row(t, "settings-grouping", Row::new("settings-grouping-row", &crate::icons::LIST, "Group threads").desc(group_help).control(group).build(t)))
        .row(f.lit_row(t, "settings-show-settled", Row::new("settings-show-settled-row", &crate::icons::ARCHIVE_BOX, "Show put away threads").desc(settled_help).control(settle).build(t)))
        .row(f.lit_row(t, "settings-show-archived", Row::new("settings-show-archived-row", &icons::INBOX, "Show archived threads").desc(archived_help).control(archive).build(t)))
        .row(f.lit_row(t, "settings-settle-after-done", Row::new("settings-settle-after-done-row", &crate::icons::MOON, "Put away threads a day after they're done").desc(day_help).control(day).build(t)))
        .foot(f.lit(t, "settings-auto-settle", foot))
        .build(t)
}

/// The daemon's auto-settle week, in days (`neko_core::shelf::AUTO_SETTLE_AFTER_MS`: the app does not link the core, so the test
/// below reads it there).
pub const AUTO_SETTLE_DAYS: i64 = 7;

#[cfg(test)]
mod tests {
    #[test]
    fn the_week_is_the_daemons() {
        let core = include_str!("../../../../crates/neko-core/src/shelf.rs");
        assert!(core.contains(&format!("AUTO_SETTLE_AFTER_MS: i64 = {} * 24 * 3_600_000;", super::AUTO_SETTLE_DAYS)));
    }
}
