//! The four composer directions (`NEKO_COMPOSER`, docs/knowledge/composer.md, "Composer options"): each draws the three states without
//! panicking, and its model chip shows values ("Opus", "High"), never a field name or "Default model".

mod support;
use neko_app::chips::options::{Look, set_look};
use neko_app::state::App;
use support::*;

fn scene(name: &str) -> fn(&mut App) {
    scenes().iter().find(|s| s.0 == name).unwrap_or_else(|| panic!("no scene {name}")).1
}

fn label_of(rt: &rune::Runtime<App>, key: &str) -> Option<String> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.label)
}

fn has_key(rt: &rune::Runtime<App>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key))
}

#[test]
fn each_direction_draws_the_three_states_and_its_chip_says_values() {
    for look in [Look::Pill, Look::Tab, Look::Drawer, Look::Glass, Look::PillDrawer] {
        set_look(Some(look));
        // Empty new thread, idle in a thread, the agent working.
        for (name, value) in [("new-thread-chips", "Sonnet"), ("task-done-open", "Opus"), ("task-working-live", "Opus")] {
            let rt = runtime((1200.0, 800.0), false, scene(name));
            let chip = label_of(&rt, "chip-model").unwrap_or_else(|| panic!("{look:?} {name}: no model chip"));
            assert!(chip.contains(value), "{look:?} {name}: {chip}");
            assert!(!chip.contains("Default model"), "{look:?} {name}: {chip}");
            assert!(look == Look::Pill || (look == Look::PillDrawer && name != "new-thread-chips") || has_key(&rt, "composer-strip"), "{look:?} {name}: the line under the box");
        }
    }
    set_look(None);
}

#[test]
fn unset_the_composer_is_todays() {
    set_look(None);
    let rt = runtime((1200.0, 800.0), false, scene("task-done-open"));
    assert!(label_of(&rt, "chip-access").is_some_and(|l| l.starts_with("Access:")), "today's Access chip");
    assert!(!has_key(&rt, "composer-strip"));
}

#[test]
fn the_pill_and_drawer_grows_with_a_long_prompt_and_keeps_its_controls() {
    set_look(Some(Look::PillDrawer));
    for (name, input) in [("long-prompt-3-new", "composer-input"), ("long-prompt-20-new", "composer-input"), ("long-prompt-20-working", "reply-input"), ("long-prompt-3-working", "reply-input")] {
        let rt = runtime((1200.0, 800.0), false, scene(name));
        let found = rt.elements();
        let rect = |key: &str| found.iter().find(|e| e.key.as_deref() == Some(key)).map(|e| e.rect).unwrap_or_else(|| panic!("{name}: no {key}"));
        let boxed = rect(input.trim_end_matches("-input"));
        let send = rect(if input == "composer-input" { "composer-submit" } else { "reply-submit" });
        assert!(send[1] + send[3] <= boxed[1] + boxed[3] + 1.0 && send[1] >= boxed[1] + boxed[3] - 70.0, "{name}: the send sits in a footer row at the bottom of the box: {boxed:?} {send:?}");
        assert!(boxed[3] <= 800.0 * 0.45, "{name}: the box stops growing at about 40% of the window: {boxed:?}");
        assert!(label_of(&rt, "chip-model").is_some_and(|l| l.contains("Opus") || l.contains("Sonnet")), "{name}: the model chip");
    }
    // The drawer stays on top of the box while it grows.
    let rt = runtime((1200.0, 800.0), false, scene("long-prompt-20-working"));
    assert!(has_key(&rt, "composer-drawer"));
    set_look(None);
}
