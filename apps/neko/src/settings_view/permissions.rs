//! Settings ▸ Permissions: how much a thread's agent may do without asking, what the person's own Claude Code rules allow, and
//! that kittens get no more than their thread (docs/knowledge/permissions.md).

use neko_protocol::PermissionMode;
use rune::El;

use super::look::{self, Group, Row, footnote};
use super::Found;
use crate::state::App;
use crate::ui::base::Theme;
use crate::ui::icons;
use crate::ui::radio_group::RadioGroup;

/// What Settings says about full access, plainly.
pub const FULL_ACCESS_WARNING: &str =
    "With full access Claude runs any command, changes any file and reaches the internet without asking you. Use it only for work you could lose.";

pub fn page(s: &App, t: &Theme, f: &Found) -> El {
    let Some((list, settings)) = &s.runtimes else {
        return look::groups(t, vec![Group::bare("settings-permissions-waiting", "Permissions").row(Row::new("settings-looking", &icons::SHIELD, "Waiting for Neko\u{2026}").build(t).role("status")).build(t)]);
    };
    let mode = settings.permission_mode;
    let modes = [
        (
            "Follow Claude Code's own rules",
            Some("Neko adds nothing. What your Claude Code settings allow runs without asking, as in Terminal. Anything Claude Code would ask about is asked in the thread. Runs Neko starts while you are away still ask before risky steps."),
        ),
        (
            "Ask before risky steps",
            Some("Neko asks before every command, any change outside the thread's folder and the internet, whatever your Claude Code settings allow. Reading, and editing in the thread's own folder, go ahead."),
        ),
        ("Full access", Some("Everything goes ahead without asking, including runs Neko starts while you are away.")),
    ];
    let chosen = match mode {
        PermissionMode::Follow => 0,
        PermissionMode::Ask => 1,
        PermissionMode::Full => 2,
    };
    // What this page sets: the default for new threads. A thread's own Access chip changes that thread alone.
    let mut perms = Group::new("settings-permissions", "How much Claude may do without asking").foot(footnote(
        t,
        "settings-mode-default-words",
        "This is the default for new threads. A thread\u{2019}s own Access chip, under its composer, changes that thread alone (\u{2318}\u{21e7}A).",
    ));
    // What the person's own Claude Code settings let it do, read from them (never written), when Neko follows them. It sits first, so
    // it is in sight without scrolling in the default window.
    let rules = list.iter().find(|r| r.id == settings.runtime).and_then(|r| r.rules.clone());
    if let (PermissionMode::Follow, Some(line)) = (mode, rules) {
        perms = perms.row(Row::new("settings-rules", &icons::INFO, line.clone()).wrap_name().build(t).role("status").label(line));
    }
    let radio = RadioGroup::<App>::new("settings-mode", "How much Claude may do without asking", &modes, Some(chosen))
        .on_change(|s: &mut App, i| {
            s.set_permission_mode(match i {
                1 => PermissionMode::Ask,
                2 => PermissionMode::Full,
                _ => PermissionMode::Follow,
            })
        })
        .build(t);
    perms = perms.row(Row::new("settings-mode-row", &icons::SHIELD, "Default access for new threads").below(radio).build(t));
    if mode == PermissionMode::Full {
        perms = perms.row(Row::new("settings-full-warning", &icons::WARNING, FULL_ACCESS_WARNING).wrap_name().build(t).role("status").label(FULL_ACCESS_WARNING));
    }
    let kittens = Group::new("settings-kitten-access", "Kittens").row(
        Row::new("settings-kitten-access-words", &crate::icons::PAW, "Kittens\u{2019} access")
            .desc("A kitten\u{2019}s run is one Neko starts by itself: it asks before risky steps unless you chose Full access or its cat\u{2019}s Profile says otherwise, and never has more than its thread. It shares its thread\u{2019}s \u{201c}Always allow\u{201d} answers; what it asks comes to Inbox.")
            .build(t),
    );
    look::groups(t, vec![f.lit(t, "settings-permissions", perms.build(t)), f.lit(t, "settings-kitten-access", kittens.build(t))])
}
