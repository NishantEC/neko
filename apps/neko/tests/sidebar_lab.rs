//! The Sidebar lab (docs/knowledge/sidebar-lab.md): ⌥⌘⇧L and Help ▸ Sidebar Lab… open it; it shows the real sidebar's drawing (option
//! E, the only one left) on fake data; its controls and the sidebar's own presses change only the lab, never the daemon or the store;
//! closing it brings back the real sidebar with the real data, untouched.

mod support;
use neko_app::sidebar_lab::Preset;
use neko_app::state::App;
use neko_app::ui::segmented_control::SegmentedControl;
use rune::{Key, KeyEvent, Mods, Runtime};
use support::{runtime, scenes};

thread_local!(static NOW: std::cell::Cell<f64> = const { std::cell::Cell::new(1.0) });

fn settle(rt: &mut Runtime<App>) {
    for _ in 0..5 {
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

fn has_key(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key))
}

fn scene(name: &str) -> fn(&mut App) {
    scenes().iter().find(|s| s.0 == name).unwrap().1
}

fn lab_key() -> Mods {
    Mods { cmd: true, alt: true, shift: true, ..Mods::default() }
}

/// What the real sidebar draws from: the daemon's records, as they were.
fn real(s: &App) -> String {
    format!("{:?}|{:?}|{:?}|{:?}|{:?}", s.tasks, s.workspaces, s.cats, s.open, s.folded)
}

#[test]
fn the_key_opens_and_closes_the_lab_and_the_real_sidebar_comes_back_untouched() {
    let mut rt = runtime((1280.0, 800.0), false, scene("threads-pinned"));
    settle(&mut rt);
    assert!(has_key(&rt, "sidebar-root") && !has_key(&rt, "lab-sidebar"), "the real sidebar at rest");
    let before = real(&rt.state);
    press(&mut rt, Key::Command('l'), lab_key());
    assert!(rt.state.lab.is_some(), "⌥⌘⇧L opens the lab");
    assert!(has_key(&rt, "lab-sidebar") && has_key(&rt, "lab-overlay"), "the lab's sidebar and its overlay show");
    assert!(!has_key(&rt, "lab-option"), "one design: no option to switch");
    // The lab draws the real sidebar's drawing: its rail and its panel, on the lab's data.
    assert!(has_key(&rt, "rail-home") && has_key(&rt, "sidebar-card"), "the sidebar's own drawing");
    let lab_cats: Vec<String> = rt.state.lab.as_ref().unwrap().data.cats.iter().map(|c| format!("cat-{}", c.id)).collect();
    let drawn: Vec<String> = rt.elements().into_iter().filter_map(|e| e.key).filter(|k| k.starts_with("cat-") && k.matches('-').count() == 1).collect();
    assert!(!drawn.is_empty() && drawn.iter().all(|k| lab_cats.contains(k)), "the lab's cats, not the real ones: {drawn:?}");
    // Selecting, folding and every kind of control: only the lab changes.
    click(&mut rt, "lab-shuffle");
    click(&mut rt, "lab-fold-all");
    press(&mut rt, Key::Command('l'), lab_key());
    assert!(rt.state.lab.is_none(), "the same key closes it");
    assert!(has_key(&rt, "sidebar-root") && !has_key(&rt, "lab-sidebar") && !has_key(&rt, "lab-overlay"), "the real sidebar is back");
    assert_eq!(real(&rt.state), before, "the real data is untouched");
    assert_eq!(rt.state.sends_tried.get(), 0, "nothing was sent");
}

#[test]
fn the_lab_never_sends_a_request_or_touches_the_records() {
    let mut rt = runtime((1280.0, 800.0), false, scene("threads-pinned"));
    settle(&mut rt);
    let before = real(&rt.state);
    let sent = rt.state.sends_tried.get();
    rt.update(|s, tx| neko_app::menu::action("neko-sidebar-lab")(s, tx));
    settle(&mut rt);
    assert!(rt.state.lab.is_some(), "Help ▸ Sidebar Lab… opens it");
    for i in 0..4 {
        click(&mut rt, &SegmentedControl::<App>::segment_key("lab-preset", i));
        assert_eq!(rt.state.lab.as_ref().unwrap().preset, Preset::ALL[i]);
    }
    click(&mut rt, &SegmentedControl::<App>::segment_key("lab-preset", 2));
    for key in ["lab-projects-more", "lab-threads-less", "lab-cats-less", "lab-count-needs-you-more", "lab-count-working-less", "lab-count-snoozed-more", "lab-long", "lab-open-all", "lab-shuffle"] {
        click(&mut rt, key);
    }
    // Every press of the sidebar itself: each place, each row, each fold and button. They change the lab only.
    for tile in ["needs-you", "cats", "rounds", "briefing", "usage", "help", "settings", "home"] {
        click(&mut rt, &format!("rail-{tile}"));
    }
    let keys: Vec<String> = rt
        .elements()
        .into_iter()
        .filter_map(|e| e.key)
        .filter(|k| (k.starts_with("top-t-") || k.starts_with("thread-t-") || k.starts_with("cat-")) && !k[4..].contains("-face") && k.matches('-').count() <= 2)
        .collect();
    for k in keys.iter().take(12) {
        if has_key(&rt, k) {
            click(&mut rt, k);
        }
    }
    for k in ["search-open", "threads-new", "side-rest", "side-threads-all", "side-back", "side-cats-all", "cats-new", "rail-needs-you"] {
        if has_key(&rt, k) {
            click(&mut rt, k);
        }
    }
    let first = rt.state.lab.as_ref().unwrap().data.projects[0].id.clone();
    click(&mut rt, "rail-home");
    for k in [format!("ws-{first}-open"), format!("ws-{first}-more"), format!("ws-{first}-fold")] {
        click(&mut rt, &k);
    }
    let lab = rt.state.lab.as_ref().unwrap();
    assert_eq!((lab.projects, lab.threads_per, lab.cats), (9, 14, 5), "the steppers changed the lab's shape");
    assert_eq!(lab.data.threads.len(), 9 * 14);
    assert_eq!(real(&rt.state), before, "the daemon's records are untouched");
    assert_eq!(rt.state.sends_tried.get(), sent, "the lab sent nothing to the daemon");
    assert!(rt.state.asked.is_empty() && rt.state.effects.is_empty(), "no request waits for a reply, no effect is queued");
    assert!(rt.state.open.is_none() && rt.state.project_open.is_none() && !rt.state.rounds_open && !rt.state.settings_open, "a lab press opened no real thread or page");
    assert!(!rt.state.palette.open && rt.state.naming.is_none(), "nor Search, nor the new-cat panel");
}

#[test]
fn escape_in_the_overlay_closes_the_lab() {
    let mut rt = runtime((1280.0, 800.0), false, scene("sidebar-lab-home"));
    settle(&mut rt);
    click(&mut rt, &SegmentedControl::<App>::segment_key("lab-preset", 2));
    press(&mut rt, Key::Escape, Mods::default());
    assert!(rt.state.lab.is_none(), "Escape in the overlay closes the lab");
    assert!(has_key(&rt, "sidebar-root") && !has_key(&rt, "lab-sidebar"), "the real sidebar is back");
}

#[test]
fn the_lab_folds_its_overlay_to_a_pill_and_back() {
    let mut rt = runtime((1280.0, 800.0), false, scene("sidebar-lab-home"));
    settle(&mut rt);
    click(&mut rt, "lab-collapse");
    assert!(has_key(&rt, "lab-pill") && !has_key(&rt, "lab-overlay"));
    click(&mut rt, "lab-pill");
    assert!(has_key(&rt, "lab-overlay"));
}

#[test]
fn the_lab_has_its_key_in_the_table_and_its_item_in_help() {
    let cmd = neko_app::keymap::find("neko-sidebar-lab").expect("the key table lists the lab");
    assert_eq!(cmd.default, Some("alt+shift+cmd+l"));
    let items = neko_app::menu::model(&neko_app::keymap::Keymap::default(), true, false, false, false);
    let item = items.iter().find(|i| i.id == "neko-sidebar-lab").expect("a menu item");
    assert_eq!((item.title, item.menu), ("Sidebar Lab…", Some("Help")));
    assert_eq!(item.key.as_deref(), Some("alt+shift+cmd+l"));
}

#[test]
fn the_lab_s_code_has_no_way_to_the_daemon() {
    for (name, src) in [
        ("mod.rs", include_str!("../src/sidebar_lab/mod.rs")),
        ("overlay.rs", include_str!("../src/sidebar_lab/overlay.rs")),
        // The drawing it shares with the real sidebar: a press only names what it asks for; the source does it.
        ("sidebar/draw.rs", include_str!("../src/sidebar/draw.rs")),
        ("sidebar/model.rs", include_str!("../src/sidebar/model.rs")),
    ] {
        for banned in ["Request", ".send(", ".conn", "Effect::", "neko_protocol::"] {
            assert!(!src.contains(banned), "{name} must not reach the daemon or the store ({banned})");
        }
    }
}

#[test]
fn the_lab_shows_one_design_and_every_place_and_preset_draws() {
    for name in ["sidebar-lab-home", "sidebar-lab-cats", "sidebar-lab-threads", "sidebar-lab-needs", "sidebar-lab-states", "sidebar-lab-empty", "sidebar-lab-new", "sidebar-lab-extreme"] {
        let rt = runtime((1280.0, 800.0), false, scene(name));
        assert!(has_key(&rt, "lab-sidebar") && has_key(&rt, "rail"), "{name}: the sidebar's drawing");
        assert_eq!(has_key(&rt, "sidebar-card"), name != "sidebar-lab-needs", "{name}: the panel, except on Needs you");
        assert!(!has_key(&rt, "lab-option"), "{name}: no option switch");
    }
    let names: Vec<&str> = scenes().iter().map(|s| s.0).filter(|n| n.starts_with("sidebar-lab-")).collect();
    for gone in ["sidebar-lab-a", "sidebar-lab-b", "sidebar-lab-c", "sidebar-lab-d", "sidebar-lab-f-home", "sidebar-lab-e-home"] {
        assert!(!names.contains(&gone), "{gone} is gone");
    }
}
