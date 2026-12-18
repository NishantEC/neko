//! Settings ▸ Kittens: the one choice (ask before a thread's first kitten) and the limits, said plainly (docs/knowledge/subagents.md).
//! Subagents are kittens to the person.

use rune::El;

use super::look::{self, Group, Row};
use super::Found;
use crate::state::App;
use crate::ui::base::Theme;

pub fn page(s: &App, t: &Theme, f: &Found) -> El {
    let mut about = Group::new("settings-kittens", "Kittens").row(
        Row::new("settings-kittens-about", &crate::icons::PAW, "Helpers a thread starts")
            .desc("A thread can split its work into kittens: helpers it starts, numbered Kitten 1, Kitten 2, that report back to it when they are done. It rests while they work.")
            .build(t),
    );
    if let Some((_, settings)) = &s.runtimes {
        let on = settings.ask_first_subagent;
        let help = "The first kitten a thread starts waits as a draft until you press Start.";
        let sw = look::switch(t, "settings-ask-first-kitten", "Ask before a thread's first kitten", Some(help), on, false, move |s: &mut App| s.set_ask_first_subagent(!on));
        about = about.row(f.lit_row(t, "settings-ask-first-kitten", Row::new("settings-ask-first-kitten-row", &crate::ui::icons::CIRCLE_CHECK, "Ask before a thread's first kitten").desc(help).control(sw).build(t)));
    }
    let limits = format!(
        "Up to {} kittens of a thread work at once and {} across Neko; the rest wait their turn. Kittens can start kittens, {} levels deep. When this Mac is warm, new kittens wait until it cools. A kitten that writes works in a copy of the project of its own.",
        neko_protocol::SUBAGENTS_PER_THREAD,
        neko_protocol::RUNS_ACROSS_NEKO,
        neko_protocol::SUBAGENT_DEPTH
    );
    let limits = Group::new("settings-kitten-limits-group", "How many work at once").row(Row::new("settings-kitten-limits", &crate::icons::GAUGE, "Limits").desc(limits).build(t));
    look::groups(t, vec![about.build(t), f.lit(t, "settings-kitten-limits", limits.build(t))])
}
