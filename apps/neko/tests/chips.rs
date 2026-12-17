//! The composer's chip and `+` (docs/knowledge/composer.md, "The chips"), on scenes: one model chip with the thread's values, whose
//! popover holds Model and Effort, a `+` menu with the Access, menus that open from the chip and from ⌘⇧M, ⌘⇧E and ⌘⇧A, the faint wider
//! rows of a thread in a cat's clowder, and no Effort section where the installed Claude Code has no effort flag. What reaches the CLI is checked against a real daemon in `crates/neko-daemon/tests/choices.rs`.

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

/// Whether a menu row, found by the words it says, is ticked.
fn ticked(rt: &Runtime<App>, words: &str) -> bool {
    nodes(&rt.accessibility_json()).iter().any(|(_, n)| str_of(n, "role") == "menu-item-check-box" && str_of(n, "name").contains(words) && has(n, "states", "checked"))
}

#[test]
fn a_thread_shows_one_chip_with_its_values_and_its_access_is_in_the_plus_menu() {
    let rt = runtime((1200.0, 800.0), false, scene("composer-idle"));
    assert_eq!(label_of(&rt, "chip-model"), "Model and effort: Auto");
    assert!(!has_key(&rt, "chip-effort") && !has_key(&rt, "chip-access"), "no chip row: Effort is in the model popover, Access in the +");
    assert!(label_of(&rt, "reply-attach").starts_with("Attach files"), "the + holds attach, the place and the access");
    let rt = runtime((1200.0, 800.0), false, scene("chips-chosen"));
    assert_eq!(label_of(&rt, "chip-model"), "Model and effort: Sonnet \u{b7} High");
    // Its access is ticked in the + menu (⌘⇧A opens it).
    let mut rt = runtime((1200.0, 800.0), false, scene("chips-chosen"));
    press(&mut rt, Key::Command('a'), Mods { cmd: true, shift: true, ..Mods::default() });
    settle(&mut rt);
    assert!(ticked(&rt, "Ask before risky steps"), "the chosen access is ticked");
    assert!(!ticked(&rt, "As in Settings"));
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
fn the_ticked_access_row_and_what_as_in_settings_says_agree_capped_and_uncapped() {
    // Uncapped: Settings' mode applies to a thread that chose none.
    let mut rt = runtime((1200.0, 800.0), false, scene("composer-idle"));
    press(&mut rt, Key::Command('a'), Mods { cmd: true, shift: true, ..Mods::default() });
    settle(&mut rt);
    assert!(ticked(&rt, "As in Settings"), "nothing chosen: As in Settings is ticked");
    assert!(texts(&rt).iter().any(|t| t == "Follow Claude Code's own rules"), "As in Settings says what applies: {:?}", texts(&rt));
    // Capped: the cat has less than Settings, so the row and the run both say the cat's mode, and name the limit.
    let rt = runtime((1200.0, 800.0), false, scene("chips-access-capped"));
    assert!(ticked(&rt, "As in Settings"), "nothing chosen: As in Settings is ticked, and says the cat has less");
    let said = texts(&rt);
    assert!(said.iter().any(|t| t.starts_with("Ask before risky steps (") && t.ends_with("limit)")), "As in Settings says the cat's limit: {said:?}");
}
