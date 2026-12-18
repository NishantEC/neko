//! New thread's chips (docs/knowledge/composer.md, "On New thread"): the same Model, Effort and Access as a thread's composer, the same
//! keys, the same "never more than its cat" rule for a clowder, and a quiet line under the composer that says where the thread will work.
//! What reaches the first run is checked against a real daemon (`tests/new_thread.rs`, `crates/neko-daemon/tests/choices.rs`).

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

fn texts(rt: &Runtime<App>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|e| e.text).collect()
}

#[test]
fn new_thread_has_the_same_chips_and_plus_with_the_same_keys_and_says_where_it_will_work() {
    let mut rt = runtime((1200.0, 800.0), false, scene("new-thread-chips"));
    assert_eq!(label_of(&rt, "chip-model"), "Model: Sonnet, effort High");
    assert!(!has_key(&rt, "chip-effort"), "the effort is in the Model menu, not a chip");
    assert_eq!(label_of(&rt, "place-picker"), "Where it works: Its own copy");
    assert!(!has_key(&rt, "new-thread-where"), "the context line says it: no second line");
    let cmd_shift = Mods { cmd: true, shift: true, ..Mods::default() };
    for (c, menu) in [('m', "chip-model-default"), ('e', "chip-effort-slider"), ('a', "chip-access-as-settings")] {
        press(&mut rt, Key::Command(c), cmd_shift);
        settle(&mut rt);
        assert!(has_key(&rt, menu), "the key opens the menu on New thread: {c}");
        press(&mut rt, Key::Command(c), cmd_shift);
        settle(&mut rt);
    }
    // The access chosen in the scene is ticked in the Access menu.
    press(&mut rt, Key::Command('a'), cmd_shift);
    settle(&mut rt);
    assert!(nodes(&rt.accessibility_json()).iter().any(|(_, n)| str_of(n, "name") == "Ask before risky steps" && has(n, "states", "checked")), "the chosen access is ticked");
    press(&mut rt, Key::Command('a'), cmd_shift);
    settle(&mut rt);
    // A choice made in a menu is New thread's own: it is kept for the first message.
    click(&mut rt, "chip-model");
    settle(&mut rt);
    assert!(has_key(&rt, "chip-model-haiku"), "the menu lists the models");
    rt.update(|s, _| s.choose(|c| c.model = Some("haiku".into())));
    settle(&mut rt);
    assert_eq!(rt.state.new_thread.choices.model.as_deref(), Some("haiku"));
    assert_eq!(label_of(&rt, "chip-model"), "Model: Haiku, effort High");
}

#[test]
fn the_place_chip_says_where_and_a_line_only_where_there_is_no_chip() {
    let rt = runtime((1200.0, 800.0), false, scene("new-thread-in-folder"));
    assert_eq!(label_of(&rt, "place-picker"), "Where it works: Your folder");
    assert!(!has_key(&rt, "new-thread-where"), "the chips say it: no second line");
    let rt = runtime((1200.0, 800.0), false, scene("new-thread"));
    assert!(label_of(&rt, "new-thread-where").starts_with("No project \u{b7} "));
}

#[test]
fn a_new_thread_in_a_clowder_cannot_be_given_more_access_than_its_cat() {
    let mut rt = runtime((1200.0, 800.0), false, scene("new-thread-crew-capped"));
    settle(&mut rt);
    let rows: Vec<(String, bool)> = rt.elements().into_iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("chip-access-") && !k.starts_with("chip-access-menu"))).map(|e| (e.label.unwrap_or_default(), !e.focusable)).collect();
    assert!(rows.iter().any(|r| r.1 && r.0.contains("Full access")), "{rows:?}");
    assert!(rows.iter().any(|r| !r.1 && r.0.contains("Ask before risky steps")), "{rows:?}");
}
