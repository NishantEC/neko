//! Side questions, forks and comments on scenes (docs/knowledge/side-and-fork.md): the selection's bar and its Comment, the side panel
//! (a named region, Add to thread, closing with and without an answer), the fork menu (and what a kitten's says), the quiet lines, and
//! the keys. What the daemon does with them is in `crates/neko-daemon/tests/side_fork.rs`.

mod support;
use neko_app::state::App;
use rune::{Key, Mods, Runtime};
use support::*;

fn scene(name: &str) -> fn(&mut App) {
    scenes().iter().find(|s| s.0 == name).unwrap_or_else(|| panic!("no scene {name}")).1
}

fn has_key(rt: &Runtime<App>, key: &str) -> bool {
    nodes(&rt.accessibility_json()).iter().any(|(_, n)| str_of(n, "key") == key) || rt.elements().iter().any(|e| e.key.as_deref() == Some(key) && e.label.is_some())
}

fn node(rt: &Runtime<App>, key: &str) -> serde_json::Value {
    nodes(&rt.accessibility_json()).into_iter().map(|(_, n)| n).find(|n| str_of(n, "key") == key).unwrap_or_else(|| panic!("{key} is not in the tree"))
}

/// Frames with time passing: what leaves the window does so after its exit has played.
fn later(rt: &mut Runtime<App>) {
    for i in 1..20 {
        rt.frame(i as f64 * 0.1);
    }
}

fn alt_cmd() -> Mods {
    Mods { alt: true, cmd: true, ..Mods::default() }
}

fn reply(rt: &Runtime<App>) -> String {
    rt.state.reply_box().map(|r| r.text.clone()).unwrap_or_default()
}

#[test]
fn comment_puts_the_selection_in_the_composer_as_a_quote_with_the_caret_after_it() {
    let mut rt = runtime((1200.0, 800.0), false, scene("selection-bar"));
    for k in ["selection-comment", "selection-side", "selection-fork"] {
        assert!(has_key(&rt, k), "{k} is in the bar");
    }
    assert_eq!(str_of(&node(&rt, "selection-bar"), "role"), "toolbar");
    click(&mut rt, "selection-comment");
    later(&mut rt);
    assert_eq!(reply(&rt), "> kept ⌘, as the shortcut\n\n");
    let e = rt.state.reply_box().unwrap();
    assert_eq!((e.range().0, e.range().1), (e.text.len(), e.text.len()), "the caret is after the quote");
    assert!(rt.state.side.selection.is_none(), "the selection is cleared");
    assert!(!has_key(&rt, "selection-bar"), "the bar is gone");
}

#[test]
fn the_selection_actions_have_keys_in_the_table_and_work() {
    let mut rt = runtime((1200.0, 800.0), false, scene("selection-bar"));
    press(&mut rt, Key::Command('c'), alt_cmd());
    later(&mut rt);
    assert_eq!(reply(&rt), "> kept ⌘, as the shortcut\n\n", "⌥⌘C comments");
    // ⌥⌘S opens the side panel on a thread the agent has begun; ⌥⌘F opens the fork menu.
    let mut rt = runtime((1200.0, 800.0), false, scene("selection-bar"));
    press(&mut rt, Key::Command('s'), alt_cmd());
    later(&mut rt);
    assert!(has_key(&rt, "side-panel"), "⌥⌘S opens the panel");
    assert_eq!(rt.state.side_panel().and_then(|p| p.context.clone()).as_deref(), Some("kept ⌘, as the shortcut"), "about the selected words");
    let mut rt = runtime((1200.0, 800.0), false, scene("selection-bar"));
    press(&mut rt, Key::Command('f'), alt_cmd());
    later(&mut rt);
    assert!(has_key(&rt, "fork-menu") && has_key(&rt, "fork-full") && has_key(&rt, "fork-summary"), "⌥⌘F opens the fork menu");
    press(&mut rt, Key::Escape, Mods::default());
    later(&mut rt);
    assert!(!has_key(&rt, "fork-menu"), "Escape closes it");
    for id in ["neko-side", "neko-fork", "neko-comment"] {
        assert!(neko_app::keymap::commands().iter().any(|c| c.id == id && c.default.is_some()), "{id} is in the key table");
    }
}

#[test]
fn the_side_panel_is_a_named_region_and_add_to_thread_quotes_without_sending() {
    let mut rt = runtime((1200.0, 800.0), false, scene("side-answered"));
    let panel = node(&rt, "side-panel");
    assert_eq!((str_of(&panel, "role"), str_of(&panel, "name")), ("region", "Side question"));
    click(&mut rt, "side-add");
    later(&mut rt);
    assert_eq!(reply(&rt), "> Side question: Which files did the rename touch?\n>\n> Three files:\n>\n> - `src/toolbar.rs`, where the button is drawn\n> - `src/menu.rs`, the menu item\n> - `tests/labels.rs`, which checks the label\n>\n> Nothing else mentions the old name.\n\n");
    assert!(!has_key(&rt, "side-panel"), "the panel is gone");
    let rt = runtime((1200.0, 800.0), false, scene("side-thinking"));
    assert!(has_key(&rt, "side-stop") && !has_key(&rt, "side-ask"), "while it thinks: Stop");
}

#[test]
fn closing_a_panel_with_an_answer_asks_once_and_one_without_asks_nothing() {
    let mut rt = runtime((1200.0, 800.0), false, scene("side-answered"));
    click(&mut rt, "side-close");
    later(&mut rt);
    assert!(has_key(&rt, "side-confirm") && has_key(&rt, "side-panel"), "one line asks first");
    click(&mut rt, "side-keep");
    later(&mut rt);
    assert!(!has_key(&rt, "side-confirm") && has_key(&rt, "side-panel"), "Keep leaves it");
    click(&mut rt, "side-close");
    later(&mut rt);
    click(&mut rt, "side-discard");
    later(&mut rt);
    assert!(!has_key(&rt, "side-panel"), "Discard closes it");
    let mut rt = runtime((1200.0, 800.0), false, scene("side-thinking"));
    click(&mut rt, "side-close");
    later(&mut rt);
    assert!(!has_key(&rt, "side-panel"), "no answer, no question");
    // Escape does the same as the X.
    let mut rt = runtime((1200.0, 800.0), false, scene("side-answered"));
    press(&mut rt, Key::Escape, Mods::default());
    later(&mut rt);
    assert!(has_key(&rt, "side-confirm"));
}

#[test]
fn a_refusal_is_said_in_the_panel() {
    let rt = runtime((1200.0, 800.0), false, scene("side-refused"));
    assert!(has_key(&rt, "side-answer-empty"));
    assert!(node(&rt, "side-answer-empty").to_string().contains("as many agents"));
}

#[test]
fn slash_side_asks_in_the_panel_and_sends_nothing_to_the_thread() {
    let mut rt = runtime((1200.0, 800.0), false, scene("task-done"));
    let id = rt.state.open.clone().unwrap();
    *rt.state.reply_mut() = rune::TextEdit::new("/side Which files changed?");
    rt.state.send_words(None);
    let p = rt.state.side.panels.get(&id).expect("the panel opened");
    assert_eq!(p.asked.as_deref(), Some("Which files changed?"));
    assert_eq!(reply(&rt), "", "the box is empty again");
    assert!(rt.state.composer.sends.is_empty(), "nothing was sent to the thread");
}

#[test]
fn the_fork_menu_offers_both_forks_and_a_kitten_says_it_cannot() {
    let rt = runtime((1200.0, 800.0), false, scene("fork-menu"));
    assert!(has_key(&rt, "fork-full") && has_key(&rt, "fork-summary"));
    assert_eq!(str_of(&node(&rt, "fork-menu"), "name"), "Fork from here");
    let rt = runtime((1200.0, 800.0), false, scene("fork-menu-kitten"));
    assert!(has_key(&rt, "fork-kitten") && !has_key(&rt, "fork-full"));
}

#[test]
fn a_fork_has_a_quiet_line_on_both_threads() {
    for (name, said) in [("fork-from", "Forked from Rename the Settings"), ("fork-into", "Forked into Fork of Rename"), ("fork-from-summary", "from a summary")] {
        let rt = runtime((1200.0, 800.0), false, scene(name));
        let found = nodes(&rt.accessibility_json()).into_iter().map(|(_, n)| n).find(|n| str_of(n, "key").starts_with("forked-"));
        let n = found.unwrap_or_else(|| panic!("{name}: no forked line"));
        assert!(str_of(&n, "name").contains(said), "{name}: {n}");
        assert!(rt.elements().iter().any(|e| e.key.as_deref().is_some_and(|k| k.starts_with("forked-") && k.ends_with("-open"))), "{name}: a link to the other thread");
    }
}

#[test]
fn every_finished_answer_and_message_has_a_fork_button_and_the_panel_fits_a_narrow_window() {
    let rt = runtime((760.0, 560.0), false, scene("side-answered"));
    assert!(rt.elements().iter().any(|e| e.key.as_deref().is_some_and(|k| k.starts_with("fork-part-"))), "a Fork button on a message");
    assert!(has_key(&rt, "side-panel"));
}

#[test]
fn a_fork_shows_what_it_carries_and_no_made_up_person_bubble() {
    let rt = runtime((1200.0, 800.0), false, scene("fork-from-open"));
    assert!(!has_key(&rt, "task-message"), "the title is not a message");
    assert!(rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|t| t.contains("I renamed the button"))), "the source's answer is drawn, open");
    // The carried turns are Markdown like any answer: no `**`, backticks or "- " bullets drawn as they were typed.
    let raw: Vec<String> = rt.elements().iter().filter_map(|e| e.text.clone()).filter(|t| t.contains("**") || t.contains('`') || t.starts_with("- ")).collect();
    assert!(raw.is_empty(), "raw Markdown in the carried card: {raw:?}");
    let rt = runtime((1200.0, 800.0), false, scene("fork-from-summary-open"));
    assert!(rt.elements().iter().any(|e| e.key.as_deref().is_some_and(|k| k.starts_with("carried-summary"))), "a summary fork shows the summary it sent");
    let raw: Vec<String> = rt.elements().iter().filter_map(|e| e.text.clone()).filter(|t| t.starts_with("- ") || t.contains("\n- ")).collect();
    assert!(raw.is_empty(), "raw Markdown bullets in the summary: {raw:?}");
}
