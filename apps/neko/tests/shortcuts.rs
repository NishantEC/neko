//! Settings ▸ Shortcuts (docs/knowledge/app-shell.md, "Shortcuts"): the one key table lists every command with its key and when it
//! works; Edit takes the next chord, Escape cancels and Backspace clears; a key in use says so and offers Replace or Cancel; the
//! system's keys cannot be taken; a changed key shows in the menu bar and in Search at once and the new key works; Reset and Reset
//! all; the three send keys' jobs.

mod support;
use neko_app::keymap;
use neko_app::state::App;
use neko_protocol::SendMode;
use rune::{Key, KeyEvent, Mods, Runtime};
use support::{nodes, runtime, scenes, str_of};

// Rune moves a row's buttons when one appears (Reset beside Edit), so these tests let time pass between steps: a button is where
// the pointer will find it only when it has stopped.
thread_local!(static NOW: std::cell::Cell<f64> = const { std::cell::Cell::new(1.0) });

fn settle(rt: &mut Runtime<App>) {
    for _ in 0..12 {
        let t = NOW.with(|n| {
            n.set(n.get() + 0.25);
            n.get()
        });
        rt.frame(t);
    }
}

fn press(rt: &mut Runtime<App>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    settle(rt);
}

fn click(rt: &mut Runtime<App>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn scene(name: &str) -> fn(&mut App) {
    scenes().iter().find(|s| s.0 == name).unwrap().1
}

fn has_key(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements().into_iter().any(|e| e.key.as_deref() == Some(key))
}

fn texts(rt: &Runtime<App>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|e| e.text).collect()
}

fn text_of(rt: &Runtime<App>, key: &str) -> String {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.text).unwrap_or_else(|| panic!("no text keyed {key}"))
}

fn shortcuts() -> Runtime<App> {
    let mut rt = runtime((1200.0, 800.0), false, scene("settings-shortcuts"));
    settle(&mut rt);
    rt
}

fn cmd_ctrl() -> Mods {
    Mods { cmd: true, ctrl: true, ..Mods::default() }
}

fn cmd() -> Mods {
    Mods { cmd: true, ..Mods::default() }
}

/// Edit on a command, then the chord.
fn edit_to(rt: &mut Runtime<App>, id: &str, key: Key, mods: Mods) {
    if rt.find(&format!("shortcut-{id}-edit")).is_some_and(|(_, y)| y < 700.0) {
        click(rt, &format!("shortcut-{id}-edit"));
    } else {
        // Below the window's fold: the person scrolls to the row first, then presses Edit.
        let id = id.to_owned();
        rt.update(move |s, _| s.start_recording(&id));
    }
    assert_eq!(rt.state.keys_ui.recording.as_deref(), Some(id), "Edit waits for a key");
    press(rt, key, mods);
}

#[test]
fn the_page_lists_every_command_with_its_key_and_when_it_works() {
    for (width, dark) in [(1200.0, false), (1200.0, true), (760.0, false)] {
        let mut rt = runtime((width, 800.0), dark, scene("settings-shortcuts"));
        settle(&mut rt);
        // The list scrolls: every command is in the tree, drawn or not, only by its group. Check the table's own rows that show.
        let shown: Vec<&keymap::Command> = keymap::commands().iter().filter(|c| has_key(&rt, &format!("shortcut-{}", c.id))).collect();
        assert!(shown.len() >= 10, "rows are drawn at {width}: {}", shown.len());
        for g in keymap::GROUPS {
            assert!(has_key(&rt, &format!("shortcuts-{}", g.to_lowercase().replace(' ', "-"))) || keymap::commands().iter().filter(|c| c.group == g).all(|c| !has_key(&rt, &format!("shortcut-{}", c.id))), "{g} has its list");
        }
        let said: Vec<String> = nodes(&rt.accessibility_json()).into_iter().filter(|(_, n)| str_of(n, "role") == "list-item").map(|(_, n)| str_of(&n, "name").to_owned()).collect();
        assert!(said.iter().any(|n| n.starts_with("New thread: Command N. Anywhere")), "a row says its key and when: {said:?}");
        assert!(has_key(&rt, "shortcut-neko-new-task-edit") && has_key(&rt, "shortcuts-reset-all") && has_key(&rt, "shortcuts-filter"));
        assert!(!has_key(&rt, "shortcut-neko-new-task-reset"), "an unchanged row has no Reset");
    }
}

#[test]
fn edit_takes_the_next_chord_and_the_row_is_marked_changed_with_a_reset() {
    let mut rt = shortcuts();
    edit_to(&mut rt, "neko-pin", Key::Command('j'), cmd_ctrl());
    assert_eq!(rt.state.keymap.chord("neko-pin").as_deref(), Some("ctrl+cmd+j"));
    assert_eq!(rt.state.keys_ui.recording, None);
    settle(&mut rt);
    assert!(has_key(&rt, "shortcut-neko-pin-changed") && has_key(&rt, "shortcut-neko-pin-reset"), "a changed row is marked and can be reset");
    let said: Vec<String> = nodes(&rt.accessibility_json()).into_iter().map(|(_, n)| str_of(&n, "name").to_owned()).collect();
    assert!(said.iter().any(|n| n.starts_with("Pin or unpin the thread: Control Command J") && n.ends_with("Changed")), "{said:?}");
    // Reset puts it back.
    click(&mut rt, "shortcut-neko-pin-reset");
    assert_eq!(rt.state.keymap.chord("neko-pin").as_deref(), Some("shift+cmd+p"));
    assert!(!rt.state.keymap.changed("neko-pin"));
}

#[test]
fn the_new_key_works_at_once_and_the_old_one_does_not() {
    let mut rt = shortcuts();
    // Usage is ⌘5; give it ⌃⌘U.
    edit_to(&mut rt, "neko-usage", Key::Command('u'), cmd_ctrl());
    rt.update(|s, _| s.settings_open = false);
    settle(&mut rt);
    assert!(!rt.state.usage_open);
    press(&mut rt, Key::Command('5'), cmd());
    assert!(!rt.state.usage_open, "the old key does nothing");
    press(&mut rt, Key::Command('u'), cmd_ctrl());
    assert!(rt.state.usage_open, "the new key opens Usage");
    // And the Home key still works as it did.
    press(&mut rt, Key::Command('1'), cmd());
    assert!(!rt.state.usage_open);
}

#[test]
fn a_changed_key_shows_in_the_menu_bar_and_in_search() {
    let mut rt = shortcuts();
    edit_to(&mut rt, "neko-needs", Key::Command('j'), cmd_ctrl());
    let menu = neko_app::menu::model(&rt.state.keymap, true, false, false, false);
    assert_eq!(menu.iter().find(|i| i.id == "neko-needs").and_then(|i| i.key.as_deref()), Some("ctrl+cmd+j"), "the menu bar is built from the table");
    assert_eq!(neko_app::menu::key_of(&rt.state.keymap, "neko-needs").as_deref(), Some("⌃ ⌘ J"));
    // The bar is rebuilt: its revision moved.
    assert!(rt.state.keymap.rev > 0);
    // Search (⌘K) shows the action with the new key.
    rt.update(|s, _| {
        s.settings_open = false;
        s.open_palette();
    });
    settle(&mut rt);
    let words = texts(&rt);
    assert!(words.iter().any(|w| w == "J"), "Search's Needs you action shows ⌃⌘J: {words:?}");
    assert!(!words.iter().any(|w| w == "2"), "and no longer ⌘2");
}

#[test]
fn escape_cancels_and_backspace_clears_to_none() {
    let mut rt = shortcuts();
    click(&mut rt, "shortcut-neko-pin-edit");
    press(&mut rt, Key::Escape, Mods::default());
    assert_eq!(rt.state.keys_ui.recording, None);
    assert_eq!(rt.state.keymap.chord("neko-pin").as_deref(), Some("shift+cmd+p"), "Escape changes nothing");
    assert!(rt.state.settings_open, "and does not leave Settings");
    click(&mut rt, "shortcut-neko-pin-edit");
    press(&mut rt, Key::Backspace, Mods::default());
    assert_eq!(rt.state.keymap.chord("neko-pin"), None, "Backspace clears");
    settle(&mut rt);
    assert_eq!(text_of(&rt, "shortcut-neko-pin-keys"), "None");
    // A cleared key leaves the menu item with none, and ⇧⌘P pins nothing.
    let menu = neko_app::menu::model(&rt.state.keymap, true, false, false, false);
    assert_eq!(menu.iter().find(|i| i.id == "neko-pin").and_then(|i| i.key.as_deref()), None);
}

#[test]
fn a_key_in_use_says_so_and_replace_or_cancel_decides() {
    let mut rt = shortcuts();
    // ⌘] is Next thread; give it to Pin.
    edit_to(&mut rt, "neko-pin", Key::Command(']'), cmd());
    assert_eq!(rt.state.keymap.chord("neko-pin").as_deref(), Some("shift+cmd+p"), "nothing is taken before the person decides");
    settle(&mut rt);
    assert_eq!(text_of(&rt, "shortcut-neko-pin-clash"), "Also used by Next thread.");
    assert!(has_key(&rt, "shortcut-neko-pin-replace") && has_key(&rt, "shortcut-neko-pin-cancel"));
    click(&mut rt, "shortcut-neko-pin-cancel");
    assert_eq!(rt.state.keymap.chord("neko-pin").as_deref(), Some("shift+cmd+p"));
    assert_eq!(rt.state.keymap.chord("neko-next").as_deref(), Some("cmd+]"));
    assert!(!has_key(&rt, "shortcut-neko-pin-clash"));
    // Again, and Replace: Pin has it, and Next thread is left with none.
    edit_to(&mut rt, "neko-pin", Key::Command(']'), cmd());
    settle(&mut rt);
    click(&mut rt, "shortcut-neko-pin-replace");
    assert_eq!(rt.state.keymap.chord("neko-pin").as_deref(), Some("cmd+]"));
    assert_eq!(rt.state.keymap.chord("neko-next"), None);
    assert!(rt.state.keymap.changed("neko-next"), "the one that lost its key shows as changed too");
}

#[test]
fn the_system_s_keys_and_fixed_keys_cannot_be_taken() {
    let mut rt = shortcuts();
    click(&mut rt, "shortcut-neko-pin-edit");
    press(&mut rt, Key::Command('q'), cmd());
    assert_eq!(rt.state.keys_ui.recording.as_deref(), Some("neko-pin"), "it waits for another key");
    settle(&mut rt);
    assert!(text_of(&rt, "shortcut-neko-pin-note").contains("Quit Neko"), "{}", text_of(&rt, "shortcut-neko-pin-note"));
    assert_eq!(rt.state.keymap.chord("neko-pin").as_deref(), Some("shift+cmd+p"));
    // ⌘↩ answers a request: fixed.
    press(&mut rt, Key::Enter, cmd());
    settle(&mut rt);
    assert!(text_of(&rt, "shortcut-neko-pin-note").contains("cannot be changed"), "{}", text_of(&rt, "shortcut-neko-pin-note"));
    // A key with no ⌘ or ⌃ would be taken from typing.
    press(&mut rt, Key::Text("j".into()), Mods::default());
    settle(&mut rt);
    assert!(text_of(&rt, "shortcut-neko-pin-note").contains("⌘ or ⌃"), "{}", text_of(&rt, "shortcut-neko-pin-note"));
    assert_eq!(rt.state.keys_ui.recording.as_deref(), Some("neko-pin"));
    // A fixed row has no Edit.
    press(&mut rt, Key::Escape, Mods::default());
    assert!(!has_key(&rt, "shortcut-allow-request-edit"));
}

#[test]
fn reset_all_asks_first_and_puts_every_key_back() {
    let mut rt = shortcuts();
    assert!(!rt.state.keymap.any_changed());
    edit_to(&mut rt, "neko-pin", Key::Command('j'), cmd_ctrl());
    rt.update(|s, _| s.set_send_role(0, SendMode::Queue));
    settle(&mut rt);
    assert!(rt.state.keymap.any_changed());
    click(&mut rt, "shortcuts-reset-all");
    assert!(matches!(rt.state.confirm, Some(neko_app::state::Confirm::ResetKeys)));
    settle(&mut rt);
    assert!(has_key(&rt, "reset-keys-action"), "the question shows");
    assert!(rt.state.keymap.any_changed(), "nothing is reset until it is answered");
    click(&mut rt, "reset-keys-cancel");
    assert!(rt.state.keymap.any_changed() && rt.state.confirm.is_none());
    click(&mut rt, "shortcuts-reset-all");
    settle(&mut rt);
    click(&mut rt, "reset-keys-action");
    assert!(!rt.state.keymap.any_changed(), "every key and the send keys are back");
    assert_eq!(rt.state.send_keys(), keymap::SEND_DEFAULT);
}

#[test]
fn the_send_keys_can_be_given_out_in_any_order_and_say_so() {
    let mut rt = shortcuts();
    assert_eq!(text_of(&rt, "send-keys-preview"), "Return steers · ⌥Return queues · ⌘Return sends now · ⇧⌘Return interrupts");
    rt.update(|s, _| {
        s.set_send_role(0, SendMode::Queue);
        s.set_send_role(1, SendMode::Steer);
    });
    settle(&mut rt);
    assert_eq!(rt.state.return_mode(), SendMode::Queue, "Return queues when set so");
    assert_eq!(rt.state.option_return_mode(), SendMode::Steer);
    assert_eq!(text_of(&rt, "send-keys-preview"), "Return queues · ⌥Return steers · ⌘Return sends now · ⇧⌘Return interrupts");
    rt.update(|s, _| s.set_send_role(2, SendMode::Interrupt));
    settle(&mut rt);
    assert_eq!(text_of(&rt, "send-keys-preview"), "Return queues · ⌥Return steers · ⌘Return interrupts · ⇧⌘Return interrupts");
    assert!(has_key(&rt, "send-keys-reset"));
    click(&mut rt, "send-keys-reset");
    assert_eq!(rt.state.send_keys(), keymap::SEND_DEFAULT);
}

#[test]
fn a_terminal_with_the_keyboard_keeps_control_chords_for_its_shell_and_command_chords_stay_the_app_s() {
    let mut rt = runtime((1200.0, 800.0), false, scenes().iter().find(|s| s.0 == "threads-pinned").unwrap().1);
    settle(&mut rt);
    let before = rt.state.open.clone();
    rt.update(|s, _| s.term.focused = true);
    press(&mut rt, Key::Text("2".into()), Mods { ctrl: true, ..Mods::default() });
    assert_eq!(rt.state.open, before, "⌃2 goes to the shell, not to the second thread");
    rt.update(|s, _| s.term.focused = false);
    press(&mut rt, Key::Text("2".into()), Mods { ctrl: true, ..Mods::default() });
    assert_ne!(rt.state.open, before, "outside a terminal ⌃2 opens the second thread");
    // The terminal's own keys are commands of the table, all with ⌘, so they work inside a terminal.
    let t = keymap::find("neko-terminal").unwrap();
    assert_eq!((t.group, t.default), ("Terminal", Some("cmd+j")));
    for id in ["neko-dev-start", "neko-dev-output", "neko-dev-browser"] {
        assert_eq!(keymap::find(id).unwrap().group, "Terminal");
    }
}

#[test]
fn settings_search_and_search_find_shortcuts_and_commands_by_name() {
    let mut rt = shortcuts();
    let entries = neko_app::settings_view::entries(&rt.state);
    for name in ["Next unread thread", "Pin or unpin the thread", "Stop the thread", "Open thread 3 of the sidebar"] {
        assert!(entries.iter().any(|e| e.page == neko_app::settings_view::Page::Shortcuts && e.label == name), "{name} is found by name");
    }
    let found = neko_app::settings_view::find_in("next unread", &entries);
    assert!(found.shows(neko_app::settings_view::Page::Shortcuts) && found.is_lit("shortcut-neko-next-unread"));
    let found = neko_app::settings_view::find_in("shortcuts", &entries);
    assert_eq!(found.best(), Some(neko_app::settings_view::Page::Shortcuts));
    // The page's own filter narrows its rows.
    click(&mut rt, "shortcuts-filter");
    press(&mut rt, Key::Text("unread".into()), Mods::default());
    settle(&mut rt);
    assert!(has_key(&rt, "shortcut-neko-next-unread") && !has_key(&rt, "shortcut-neko-new-task"), "the filter keeps what matches");
}
