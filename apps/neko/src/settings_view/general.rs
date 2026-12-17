//! Settings ▸ General: what Return does while the agent works, how the sidebar lists threads, and while Neko works (the Mac kept awake,
//! threads a restart cut off carrying on: docs/knowledge/run-guard.md).

use rune::{El, col};

use super::{Found, note, section};
use crate::state::App;
use crate::threads::Grouping;
use crate::ui::base::Theme;
use crate::ui::radio_group::RadioGroup;
use crate::ui::switch::Switch;

pub fn page(s: &App, t: &Theme, f: &Found) -> El {
    let mut p = col().w_full().gap(t.space.at(8.0));
    // What Return, ⌥Return and ⌘Return do while Claude works is given out with the other keys.
    let sending = section(t, "settings-sending", "While Claude works", Some("What Return, \u{2325}Return and \u{2318}Return do with words typed while Claude works is chosen with the other keys.")).child(super::page_link(t, "settings-sending-link", super::Page::Shortcuts));
    p = p.child(f.lit(t, "settings-sending", sending));
    p = p.child(threads(s, t, f));
    if let Some((_, settings)) = &s.runtimes {
        p = p.child(while_working(t, f, settings));
    }
    p
}

/// "While Neko works": the Mac stays awake while runs work, and threads a restart cut off may carry on by themselves.
fn while_working(t: &Theme, f: &Found, settings: &neko_protocol::Settings) -> El {
    let awake = !settings.mac_may_sleep;
    let resume = settings.resume_after_restart;
    let keep = Switch::<App>::new("settings-keep-awake", "Keep the Mac awake while Neko works", awake)
        .help("While a thread works, or a schedule is due within five minutes, the Mac does not go to sleep on its own. The display may still sleep.")
        .on_toggle(move |s: &mut App| s.change_settings(|x| x.mac_may_sleep = awake))
        .build(t);
    let carry = Switch::<App>::new("settings-resume-after-restart", "After Neko restarts, continue interrupted threads", resume)
        .help("A thread whose work a restart cut off carries on by itself, told \u{201c}Neko restarted; continue.\u{201d}")
        .on_toggle(move |s: &mut App| s.change_settings(|x| x.resume_after_restart = !resume))
        .build(t);
    section(t, "settings-while-working", "While Neko works", None)
        .child(col().w_full().gap(t.space.at(1.0)).child(f.lit(t, "settings-keep-awake", keep)).child(f.lit(t, "settings-resume-after-restart", carry)))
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
    let options = [("By project", Some("One group per project, No project last.")), ("One list", Some("Every thread together, the newest activity first."))];
    let chosen = match s.grouping {
        Grouping::Project => 0,
        Grouping::None => 1,
    };
    let group = RadioGroup::<App>::new("settings-grouping", "Group threads", &options, Some(chosen))
        .on_change(|s: &mut App, i| s.set_grouping(if i == 1 { Grouping::None } else { Grouping::Project }))
        .build(t);
    let settled = s.show_settled;
    let archived = s.show_archived;
    let settle = Switch::<App>::new("settings-show-settled", "Show put away threads", settled).help("Open each group's Put away line. Folded, it still says how many.").on_toggle(move |s: &mut App| s.set_show_settled(!settled)).build(t);
    let archive = Switch::<App>::new("settings-show-archived", "Show archived threads", archived).help("Archived threads sleep out of every list until you restore one.").on_toggle(move |s: &mut App| s.set_show_archived(!archived)).build(t);
    let days = AUTO_SETTLE_DAYS;
    let after_done = s.runtimes.as_ref().is_some_and(|(_, x)| x.settle_after_done);
    let day = Switch::<App>::new("settings-settle-after-done", "Put away threads a day after they're done", after_done)
        .help("A thread that finished a day ago is put away when nothing waits in it: no request or question, nothing unread, no timer or watch, and no copy of its own with changes that have not landed. Settling only moves it to the Put away line.")
        .on_toggle(move |s: &mut App| s.change_settings(|x| x.settle_after_done = !after_done))
        .build(t);
    section(t, "settings-threads", "Threads in the sidebar", None)
        .child(super::h4(t, "Group threads"))
        .child(f.lit(t, "settings-grouping", group))
        .child(col().w_full().gap(t.space.at(1.0)).pt(t.space.at(2.0)).child(f.lit(t, "settings-show-settled", settle)).child(f.lit(t, "settings-show-archived", archive)).child(f.lit(t, "settings-settle-after-done", day)))
        .child(f.lit(
            t,
            "settings-auto-settle",
            note(t, "settings-auto-settle", format!("A thread with nothing new for {days} days is put away by itself, unless it is pinned, working or waiting for you. New activity brings it back.")),
        ))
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
