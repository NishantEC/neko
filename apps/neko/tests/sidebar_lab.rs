//! The Sidebar lab (docs/knowledge/sidebar-lab.md): ⌥⌘⇧L and Help ▸ Sidebar Lab… open it; its controls change only the lab's fake
//! data, never the daemon or the store; closing it brings back the real sidebar with the real data, untouched.

mod support;
use neko_app::sidebar_lab::{Opt, Preset};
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
    assert!(has_key(&rt, "threads-section") && !has_key(&rt, "lab-sidebar"), "the real sidebar at rest");
    let before = real(&rt.state);
    press(&mut rt, Key::Command('l'), lab_key());
    assert!(rt.state.lab.is_some(), "⌥⌘⇧L opens the lab");
    assert!(has_key(&rt, "lab-sidebar") && has_key(&rt, "lab-overlay"), "the lab's sidebar and its overlay show");
    assert!(!has_key(&rt, "threads-section"), "the real sidebar is out while the lab is open");
    // Selecting, folding and every kind of control: only the lab changes.
    click(&mut rt, &SegmentedControl::<App>::segment_key("lab-option", 1));
    assert_eq!(rt.state.lab.as_ref().unwrap().option, Opt::B);
    click(&mut rt, "lab-shuffle");
    click(&mut rt, "lab-fold-all");
    press(&mut rt, Key::Command('l'), lab_key());
    assert!(rt.state.lab.is_none(), "the same key closes it");
    assert!(has_key(&rt, "threads-section") && !has_key(&rt, "lab-sidebar") && !has_key(&rt, "lab-overlay"), "the real sidebar is back");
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
    for i in 0..4 {
        click(&mut rt, &SegmentedControl::<App>::segment_key("lab-option", i));
        // A row of the lab's own data selects in the lab only.
        if let Some(id) = rt.state.lab.as_ref().and_then(|l| l.data.threads.iter().find(|t| Lab_active(t)).map(|t| format!("lab-{}", t.id))) {
            if has_key(&rt, &id) {
                click(&mut rt, &id);
            }
        }
    }
    let lab = rt.state.lab.as_ref().unwrap();
    assert_eq!((lab.projects, lab.threads_per, lab.cats), (9, 14, 5), "the steppers changed the lab's shape");
    assert_eq!(lab.data.threads.len(), 9 * 14);
    assert_eq!(real(&rt.state), before, "the daemon's records are untouched");
    assert_eq!(rt.state.sends_tried.get(), sent, "the lab sent nothing to the daemon");
    assert!(rt.state.asked.is_empty() && rt.state.effects.is_empty(), "no request waits for a reply, no effect is queued");
    assert!(rt.state.open.is_none(), "selecting a lab row opened no real thread");
}

#[allow(non_snake_case)]
fn Lab_active(t: &neko_app::sidebar_lab::LabThread) -> bool {
    neko_app::sidebar_lab::Lab::active(t)
}

#[test]
fn escape_in_the_overlay_closes_the_lab_and_digits_choose_the_option() {
    let mut rt = runtime((1280.0, 800.0), false, scene("sidebar-lab-a"));
    settle(&mut rt);
    click(&mut rt, &SegmentedControl::<App>::segment_key("lab-option", 0));
    press(&mut rt, Key::Text("3".into()), Mods::default());
    assert_eq!(rt.state.lab.as_ref().unwrap().option, Opt::C, "3 chooses C while the overlay has the keyboard");
    press(&mut rt, Key::Escape, Mods::default());
    assert!(rt.state.lab.is_none(), "Escape in the overlay closes the lab");
    assert!(has_key(&rt, "threads-section") || !has_key(&rt, "lab-sidebar"), "the real sidebar is back");
}

#[test]
fn the_lab_folds_its_overlay_to_a_pill_and_back() {
    let mut rt = runtime((1280.0, 800.0), false, scene("sidebar-lab-a"));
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
        ("placeholder.rs", include_str!("../src/sidebar_lab/placeholder.rs")),
        ("option_a.rs", include_str!("../src/sidebar_lab/option_a.rs")),
        ("option_b.rs", include_str!("../src/sidebar_lab/option_b.rs")),
        ("option_c.rs", include_str!("../src/sidebar_lab/option_c.rs")),
        ("option_d.rs", include_str!("../src/sidebar_lab/option_d.rs")),
    ] {
        for banned in ["Request", ".send(", ".conn", "Effect::", "neko_protocol::"] {
            assert!(!src.contains(banned), "{name} must not reach the daemon or the store ({banned})");
        }
    }
}
