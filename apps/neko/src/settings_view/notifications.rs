//! Settings ▸ Notifications: the system's permission in words, three switches and a test (docs/knowledge/needs-you.md).

use rune::{El, text};
use rune_ui_style::{ButtonVariant, Size};

use super::look::{self, Group, Row, footnote};
use super::Found;
use crate::notify::Allowed;
use crate::state::App;
use crate::ui::base::Theme;
use crate::ui::button::Button;
use crate::ui::icons;

/// System Settings ▸ Notifications, at Neko's own entry.
pub const SYSTEM_NOTIFICATIONS: &str = "x-apple.systempreferences:com.apple.Notifications-Settings.extension?id=dev.neko.app";

/// What the page says about the system's permission, and the one step to fix it.
pub fn permission_words(a: Allowed) -> (&'static str, Option<&'static str>) {
    match a {
        Allowed::Granted => ("Notifications are on for Neko.", None),
        Allowed::NotAsked | Allowed::Unknown => ("Neko asks the Mac for permission the first time it has something to tell you.", None),
        Allowed::Denied => ("Notifications are off for Neko in System Settings.", Some("Open System Settings, choose Notifications, then Neko, and turn on Allow notifications.")),
        Allowed::Unavailable => ("This copy of Neko cannot send notifications: it is not running as an app.", Some("Open Neko from the Applications folder to get notifications.")),
    }
}

pub fn page(s: &App, t: &Theme, f: &Found) -> El {
    let sw = s.notifier.switches;
    let allowed = s.allowed();
    let (words, step) = permission_words(allowed);
    let icon = match allowed {
        Allowed::Denied | Allowed::Unavailable => &icons::WARNING,
        _ => &icons::INFO,
    };
    let label = match step {
        Some(st) => format!("{words} {st}"),
        None => words.to_owned(),
    };
    let mut permission = Row::new("settings-notify-permission", icon, words).wrap_name();
    if let Some(step) = step {
        permission = permission.line(text(step).key("settings-notify-step").font(t.ty.xs).color(t.ink()).wrap().min_w(0.0).a11y_hidden());
    }
    if allowed == Allowed::Denied {
        let open = Button::<App>::new("settings-notify-open", "Open Notification Settings").variant(ButtonVariant::Secondary).size(Size::Sm).build(t).on_press_tx(|_: &mut App, tx: &mut rune::Tx| {
            let _ = tx.open_url_then(SYSTEM_NOTIFICATIONS, |_: &mut App, _, _| {});
        });
        permission = permission.below(rune::row().child(open));
    }
    let permission = permission.build(t).role("status").label(label);
    let flip = |pick: fn(&mut crate::notify::Switches) -> &mut bool| {
        move |s: &mut App| {
            let mut w = s.notifier.switches;
            let b = pick(&mut w);
            *b = !*b;
            s.set_switches(w);
        }
    };
    let rows = [
        ("notify-needs", "When a thread is waiting for you", "A request to answer, a question, or a failure you can fix.", sw.needs, &icons::BELL, flip(|w| &mut w.needs)),
        ("notify-finished", "When a thread finishes", "\u{201c}Done\u{201d}, with the first line of the answer.", sw.finished, &icons::CIRCLE_CHECK, flip(|w| &mut w.finished)),
        ("notify-badge", "Show the count on the Dock icon", "How many things are in your inbox.", sw.badge, &icons::INBOX, flip(|w| &mut w.badge)),
    ];
    let mut switches = Group::new("settings-notify-switches", "Notify me").foot(footnote(
        t,
        "settings-notify-rules",
        "Neko tells you only when it is not in front, or you are in another thread. It never plays a sound of its own, and Focus decides what shows. The morning Catch up's notification is in Schedules & wakes.",
    ));
    for (key, name, help, on, icon, toggle) in rows {
        let control = look::switch(t, key, name, Some(help), on, false, toggle);
        switches = switches.row(f.lit_row(t, key, Row::new(format!("{key}-row"), icon, name).desc(help).control(control).build(t)));
    }
    let test = Button::new("settings-notify-test", "Send a test notification").variant(ButtonVariant::Secondary).size(Size::Sm).disabled(allowed == Allowed::Unavailable).on_press(|s: &mut App| s.send_test()).build(t);
    switches = switches.row(Row::new("settings-notify-test-row", &icons::BELL, "Try it").desc("Posts one notification shaped like a finished thread.").aside(f.lit_hug(t, "settings-notify-test", test)).build(t));
    look::groups(t, vec![Group::new("settings-notify-permission-group", "Permission in System Settings").row(f.lit_row(t, "settings-notify-permission", permission)).build(t), switches.build(t)])
}
