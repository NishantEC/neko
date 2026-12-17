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
    for look in [Look::Pill, Look::Tab, Look::Drawer, Look::Glass] {
        set_look(Some(look));
        // Empty new thread, idle in a thread, the agent working.
        for (name, value) in [("new-thread-chips", "Sonnet"), ("task-done-open", "Opus"), ("task-working-live", "Opus")] {
            let rt = runtime((1200.0, 800.0), false, scene(name));
            let chip = label_of(&rt, "chip-model").unwrap_or_else(|| panic!("{look:?} {name}: no model chip"));
            assert!(chip.contains(value), "{look:?} {name}: {chip}");
            assert!(!chip.contains("Default model"), "{look:?} {name}: {chip}");
            assert!(look == Look::Pill || has_key(&rt, "composer-strip"), "{look:?} {name}: the line under the box");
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
