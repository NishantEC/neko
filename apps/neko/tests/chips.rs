//! The composer's chips (docs/knowledge/composer.md, "The chips"), on scenes: three quiet chips with the thread's choices, menus that
//! open from the chips and from ⌘⇧M, ⌘⇧E and ⌘⇧A, the faint wider rows of a thread in a cat's clowder, and no Effort chip where the
//! installed Claude Code has no effort flag. What reaches the CLI is checked against a real daemon in `crates/neko-daemon/tests/choices.rs`.

mod support;
use neko_app::state::App;
use rune::{Key, Mods, Runtime};
use support::*;

fn scene(name: &str) -> fn(&mut App) {
    scenes().iter().find(|s| s.0 == name).unwrap_or_else(|| panic!("no scene {name}")).1
}

fn has_key(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key))
}

fn label_of(rt: &Runtime<App>, key: &str) -> String {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.label).unwrap_or_default()
}

#[test]
fn a_thread_shows_its_three_chips_with_defaults_and_with_its_choices() {
    let rt = runtime((1200.0, 800.0), false, scene("composer-idle"));
    assert_eq!(label_of(&rt, "chip-model"), "Model: Default model");
    assert_eq!(label_of(&rt, "chip-effort"), "Effort: Default effort");
    assert_eq!(label_of(&rt, "chip-access"), "Access: Claude Code's rules");
    let rt = runtime((1200.0, 800.0), false, scene("chips-chosen"));
    assert_eq!(label_of(&rt, "chip-model"), "Model: Sonnet");
    assert_eq!(label_of(&rt, "chip-effort"), "Effort: High");
    assert_eq!(label_of(&rt, "chip-access"), "Access: Ask before risky steps");
}

#[test]
fn each_menu_lists_its_choices_and_the_current_one_is_checked() {
    let mut rt = runtime((1200.0, 800.0), false, scene("chips-chosen"));
    click(&mut rt, "chip-model");
    settle(&mut rt);
    let rows: Vec<String> = rt.elements().into_iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("chip-model-") && k != "chip-model-menu-trigger" && !k.starts_with("chip-model-menu"))).filter_map(|e| e.label).collect();
    assert_eq!(rows.len(), 5, "Default, Opus, Sonnet, Haiku and Compare in Usage: {rows:?}");
    let mut rt = runtime((1200.0, 800.0), false, scene("chips-access-open"));
    settle(&mut rt);
    let rows: Vec<String> = rt.elements().into_iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("chip-access-") && !k.starts_with("chip-access-menu"))).filter_map(|e| e.label).collect();
    assert_eq!(rows.len(), 4, "As in Settings and the three modes: {rows:?}");
}

#[test]
fn the_keys_open_the_chips_and_a_second_press_closes_them() {
    let mut rt = runtime((1200.0, 800.0), false, scene("composer-idle"));
    let cmd_shift = Mods { cmd: true, shift: true, ..Mods::default() };
    for (c, menu) in [('m', "chip-model-default"), ('e', "chip-effort-default"), ('a', "chip-access-as-settings")] {
        press(&mut rt, Key::Command(c), cmd_shift);
        settle(&mut rt);
        assert!(has_key(&rt, menu), "⌘⇧{} opens its menu", c.to_ascii_uppercase());
        press(&mut rt, Key::Command(c), cmd_shift);
        settle(&mut rt);
        assert!(!has_key(&rt, menu), "and again closes it");
    }
}

#[test]
fn a_thread_in_a_cats_clowder_cannot_be_given_more_access_than_its_cat() {
    let mut rt = runtime((1200.0, 800.0), false, scene("chips-access-capped"));
    settle(&mut rt);
    let rows: Vec<(String, bool)> = rt.elements().into_iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("chip-access-") && !k.starts_with("chip-access-menu"))).map(|e| (e.label.unwrap_or_default(), !e.focusable)).collect();
    let faint: Vec<&str> = rows.iter().filter(|r| r.1).map(|r| r.0.as_str()).collect();
    assert!(faint.iter().any(|l| l.contains("Full access")) && faint.iter().any(|l| l.contains("Follow Claude Code")), "{rows:?}");
    assert!(rows.iter().any(|r| !r.1 && r.0.contains("Ask before risky steps")), "{rows:?}");
}

fn texts(rt: &Runtime<App>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|e| e.text).collect()
}

#[test]
fn the_access_chip_the_ticked_row_and_what_as_in_settings_says_agree_capped_and_uncapped() {
    // Uncapped: Settings' mode applies to a thread that chose none.
    let mut rt = runtime((1200.0, 800.0), false, scene("composer-idle"));
    assert_eq!(label_of(&rt, "chip-access"), "Access: Claude Code's rules");
    click(&mut rt, "chip-access");
    settle(&mut rt);
    assert!(texts(&rt).iter().any(|t| t == "Follow Claude Code's own rules"), "As in Settings says what applies: {:?}", texts(&rt));
    // Capped: the cat has less than Settings, so the chip, the row and the run all say the cat's mode, and name the limit.
    let rt = runtime((1200.0, 800.0), false, scene("chips-access-capped"));
    assert_eq!(label_of(&rt, "chip-access"), "Access: Ask before risky steps");
    let said = texts(&rt);
    assert!(said.iter().any(|t| t.starts_with("Ask before risky steps (") && t.ends_with("limit)")), "As in Settings says the cat's limit: {said:?}");
}
