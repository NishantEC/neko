//! Settings ▸ Agents & models: each agent CLI Neko knows, as found on this Mac, which one new threads use, and the model. Neko asks
//! for no API key: it uses the CLIs already installed and signed in.

use neko_protocol::RuntimeInfo;
use rune::{El, text};

use super::look::{self, Group, Row, footnote};
use super::Found;
use crate::state::App;
use crate::task_view::command_line;
use crate::ui::badge::Badge;
use crate::ui::base::{Size, Theme, Tone};
use crate::ui::segmented_control::SegmentedControl;

fn state_of(r: &RuntimeInfo) -> (&'static str, Tone) {
    match (r.found, r.supported, r.signed_in) {
        (false, _, _) => ("Not installed", Tone::Neutral),
        (true, false, _) => ("Not supported yet", Tone::Neutral),
        (true, true, Some(false)) => ("Not signed in", Tone::Warning),
        (true, true, _) => ("Ready", Tone::Success),
    }
}

/// One agent CLI as a row: its mark, its name and what is known of it, its state at the right, and under the text how to install it
/// or sign in.
fn agent_row(t: &Theme, r: &RuntimeInfo) -> El {
    let (word, tone) = state_of(r);
    let key = format!("agent-{}", r.id);
    let mut facts: Vec<String> = Vec::new();
    if let Some(v) = &r.version {
        facts.push(format!("Version {v}"));
    }
    match (r.signed_in, &r.login) {
        (Some(true), Some(l)) => facts.push(format!("Signed in with {l}")),
        (Some(true), None) => facts.push("Signed in".into()),
        (Some(false), _) => facts.push("Not signed in".into()),
        (None, _) if r.found && r.supported => facts.push("Could not tell whether it is signed in".into()),
        _ => {}
    }
    if r.found && !r.supported {
        facts.push(format!("This Neko cannot run {} yet", r.name));
    }
    // The provider's mark leads its name, as T3 Code's Providers list (docs/knowledge/design.md, "Provider marks").
    let mark = if crate::provider_mark::known(&r.id) { crate::provider_mark::mark(t, &r.id, t.control.icon).key(format!("{key}-mark")) } else { rune::el().size(t.control.icon, t.control.icon).a11y_hidden() };
    let mut row = Row::led(key.clone(), mark, r.name.clone()).aside(Badge::new(format!("{key}-state"), word).tone(tone).dot().build(t));
    if !facts.is_empty() {
        row = row.line(text(facts.join(" \u{b7} ")).key(format!("{key}-facts")).font(t.ty.xs).color(t.ink_faint()).wrap().min_w(0.0));
    }
    if !r.found {
        row = row.below(text("Install it in Terminal:").font(t.ty.xs).color(t.ink_faint())).below(command_line(t, &format!("{key}-install"), &r.install));
    } else if r.signed_in == Some(false) {
        row = row.below(text("Sign in in Terminal:").font(t.ty.xs).color(t.ink_faint())).below(command_line(t, &format!("{key}-sign-in"), &r.sign_in));
    }
    row.build(t).role("group").label(format!("{}: {word}", r.name))
}

pub fn page(s: &App, t: &Theme, f: &Found) -> El {
    let foot = footnote(t, "settings-agents-words", "Neko uses the agent CLIs already installed and signed in on this Mac. It asks for no API key and never stores one.");
    let mut agents = Group::new("settings-agents", "Agent CLIs").foot(foot);
    let Some((list, settings)) = &s.runtimes else {
        return look::groups(t, vec![agents.row(Row::new("settings-looking", &crate::ui::icons::SPARKLE, "Looking for agent CLIs\u{2026}").build(t).role("status")).build(t)]);
    };
    for r in list {
        let key = format!("agent-{}", r.id);
        agents = agents.row(f.lit_row(t, &key, agent_row(t, r)));
    }
    let usable: Vec<&RuntimeInfo> = list.iter().filter(|r| r.supported).collect();
    let names: Vec<String> = usable.iter().map(|r| r.name.clone()).collect();
    let items: Vec<&str> = names.iter().map(String::as_str).collect();
    let chosen = usable.iter().position(|r| r.id == settings.runtime).unwrap_or(0);
    let ids: Vec<String> = usable.iter().map(|r| r.id.clone()).collect();
    let runtime = SegmentedControl::<App>::new("settings-runtime", "New threads use", &items, chosen)
        .size(Size::Sm)
        .on_change(move |s: &mut App, i| {
            if let Some(id) = ids.get(i) {
                s.set_runtime(id);
            }
        })
        .build(t);
    let uses = Group::new("settings-uses", "New threads use").row(f.lit_row(t, "settings-runtime", Row::new("settings-runtime-row", &crate::ui::icons::TERMINAL, "Agent for new threads").control(runtime).build(t)));
    let name = list.iter().find(|r| r.id == settings.runtime).map_or("Claude", |r| r.name.as_str());
    let model = Group::new("settings-model", "Model").row(
        Row::new("settings-model-row", &crate::ui::icons::SPARKLE, "Model")
            .desc(format!("New threads use the model {name} is set to. Change it there and every new run follows. A thread\u{2019}s own Model and Effort chips, under its composer, choose for that thread alone."))
            .build(t),
    );
    look::groups(t, vec![agents.build(t), uses.build(t), f.lit(t, "settings-model", model.build(t)), f.lit(t, "settings-house-rules", crate::recipes_view::house_rules(s, t))])
}
