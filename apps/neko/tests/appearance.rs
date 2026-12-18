//! Settings ▸ Appearance (docs/knowledge/app-shell.md, "Appearance"): each choice is kept and applied, the page is found by search, and
//! a box of rows draws no hairline above its first row.

mod support;
use neko_app::appearance::{Mode, TextSize, Width};
use neko_app::settings_view::Page;
use neko_app::themes::Family;
use neko_app::state::App;
use rune::Runtime;
use support::*;

fn scene(name: &str) -> fn(&mut App) {
    scenes().iter().find(|s| s.0 == name).unwrap_or_else(|| panic!("no scene {name}")).1
}

fn has_key(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key))
}

fn el(rt: &Runtime<App>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key} is not on screen"))
}

/// A new text size is laid out over a few frames that have time in them (sixty of a sixtieth of a second), not in the first two.
fn slow_settle(rt: &mut Runtime<App>) {
    for _ in 0..60 {
        rt.frame(0.016);
    }
}

fn appearance(dark: bool) -> Runtime<App> {
    runtime((1200.0, 800.0), dark, scene("settings-appearance"))
}

/// The page with every group on screen: the Theme gallery pushes Text below the fold of an 800 point window.
fn tall_appearance(dark: bool) -> Runtime<App> {
    runtime((1200.0, 1500.0), dark, scene("settings-appearance"))
}

#[test]
fn appearance_is_the_second_page_and_the_scene_opens_on_it() {
    let rt = appearance(false);
    assert_eq!(Page::ALL[1], Page::Appearance);
    assert_eq!(rt.state.settings_page, Page::Appearance);
    assert_eq!(el(&rt, "settings-page-title").text.as_deref(), Some("Appearance"));
    // The defaults: System, Default, Comfortable.
    assert_eq!((rt.state.mode, rt.state.text_size, rt.state.conversation_width), (Mode::System, TextSize::Default, Width::Comfortable));
}

#[test]
fn light_and_dark_force_the_window_and_system_follows_the_mac_again() {
    // The Mac is light: Dark forces the theme dark and asks the window to follow (menus, the chrome; the window is asked in `poll`, which drains the effect).
    let mut rt = appearance(false);
    click(&mut rt, "settings-mode-dark");
    assert_eq!(rt.state.mode, Mode::Dark);
    assert!(neko_app::view::LOOK.with(|l| l.get().0), "the theme is dark under a light Mac");
    // The Mac is dark: Light forces it light.
    let mut rt = appearance(true);
    assert!(neko_app::view::LOOK.with(|l| l.get().0));
    click(&mut rt, "settings-mode-light");
    assert_eq!(rt.state.mode, Mode::Light);
    assert!(!neko_app::view::LOOK.with(|l| l.get().0), "the theme is light under a dark Mac");
    // System gives it back to the Mac.
    click(&mut rt, "settings-mode-system");
    assert_eq!(rt.state.mode, Mode::System);
    assert!(neko_app::view::LOOK.with(|l| l.get().0), "the dark Mac decides again");
    // The chosen tile says so to assistive technology.
    let tree = rt.accessibility_json();
    let checked: Vec<String> = nodes(&tree).into_iter().filter(|(_, n)| str_of(n, "role") == "radio-button" && has(n, "states", "checked")).map(|(_, n)| str_of(&n, "name").to_owned()).collect();
    assert!(checked.contains(&"System".to_owned()), "{checked:?}");
}

#[test]
fn choosing_a_mode_asks_the_window_to_follow() {
    // `poll` drains the effect on its way to the window, so it is read here before any frame.
    let mut s = App::default();
    s.set_mode(Mode::Dark);
    assert!(s.lab_fx.iter().any(|f| matches!(f, neko_app::sidebar_lab::LabFx::Scheme(Some(true)))), "{:?}", s.lab_fx);
    s.set_mode(Mode::Light);
    assert!(matches!(s.lab_fx.last(), Some(neko_app::sidebar_lab::LabFx::Scheme(Some(false)))));
    s.set_mode(Mode::System);
    assert!(matches!(s.lab_fx.last(), Some(neko_app::sidebar_lab::LabFx::Scheme(None))));
}

#[test]
fn every_text_style_scales_by_the_factor_and_controls_keep_their_heights() {
    let base = neko_app::view::theme(false, false);
    for (size, pct) in [(TextSize::Small, 90.0), (TextSize::Default, 100.0), (TextSize::Large, 115.0), (TextSize::Larger, 130.0)] {
        let t = neko_app::view::theme_scaled(false, false, size);
        let k = pct / 100.0;
        for (name, a, b) in [("xs", base.ty.xs, t.ty.xs), ("sm", base.ty.sm, t.ty.sm), ("base", base.ty.base, t.ty.base), ("md", base.ty.md, t.ty.md), ("lg", base.ty.lg, t.ty.lg), ("xl", base.ty.xl, t.ty.xl), ("xxl", base.ty.xxl, t.ty.xxl)] {
            assert!((b.size - a.size * k).abs() <= 0.26, "{name} at {pct}: {} for {}", b.size, a.size * k);
            assert!((b.line_height - a.line_height * k).abs() <= 0.51, "{name} line height at {pct}");
            assert_eq!(b.weight, a.weight, "{name} keeps its weight");
        }
        assert_eq!((t.control.sm, t.control.md, t.control.lg), (base.control.sm, base.control.md, base.control.lg), "controls keep their heights at {pct}");
    }
}

#[test]
fn the_text_size_choice_is_applied_to_what_is_drawn_and_the_sample_grows() {
    let mut rt = tall_appearance(false);
    let before = el(&rt, "settings-text-sample").rect;
    click(&mut rt, "settings-text-size-3");
    slow_settle(&mut rt);
    assert_eq!(rt.state.text_size, TextSize::Larger);
    assert_eq!(neko_app::appearance::text_now(), TextSize::Larger);
    let after = el(&rt, "settings-text-sample").rect;
    assert!(after[3] > before[3] || after[2] > before[2], "the sample line grew: {before:?} -> {after:?}");
    // The segmented control keeps its height: the control is not words.
    let seg = el(&rt, "settings-text-size").rect;
    click(&mut rt, "settings-text-size-0");
    slow_settle(&mut rt);
    assert_eq!(rt.state.text_size, TextSize::Small);
    assert_eq!(el(&rt, "settings-text-size").rect[3], seg[3]);
    assert!(el(&rt, "settings-text-sample").rect[3] < before[3] + 0.5, "Small is no larger than Default");
}

#[test]
fn the_conversation_width_changes_the_thread_columns() {
    let at = |w: Width| {
        let mut rt = runtime((2400.0, 1000.0), false, scene("task-talked"));
        rt.update(move |s, _| s.conversation_width = w);
        settle(&mut rt);
        (neko_app::appearance::column(), neko_app::appearance::measure(), rt)
    };
    let (c, m, rt) = at(Width::Comfortable);
    assert_eq!((c, m), (neko_app::view::COLUMN, neko_app::view::MEASURE));
    let reply = el(&rt, "reply-area").rect[2];
    let (cw, mw, rt_wide) = at(Width::Wide);
    assert_eq!((cw, mw), ((neko_app::view::COLUMN * 1.3).round(), (neko_app::view::MEASURE * 1.3).round()));
    assert!(el(&rt_wide, "reply-area").rect[2] > reply, "the composer's column is wider too");
    let (cf, _, rt_full) = at(Width::Full);
    assert!(cf > 5000.0, "Full has no end of its own");
    let full = el(&rt_full, "reply-area").rect[2];
    let transcript = el(&rt_full, "transcript").rect[2];
    assert!(full > el(&rt_wide, "reply-area").rect[2] && full <= transcript, "Full is the pane's width less its padding: {full} in {transcript}");
}

#[test]
fn width_and_text_choices_are_pressed_and_kept_in_state() {
    let mut rt = tall_appearance(false);
    click(&mut rt, "settings-conversation-width-1");
    assert_eq!(rt.state.conversation_width, Width::Wide);
    click(&mut rt, "settings-conversation-width-2");
    assert_eq!(rt.state.conversation_width, Width::Full);
    click(&mut rt, "settings-text-size-2");
    assert_eq!(rt.state.text_size, TextSize::Large);
}

#[test]
fn the_choices_are_kept_in_the_apps_prefs_and_read_back() {
    let dir = std::env::temp_dir().join(format!("neko-appearance-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut prefs = rune::prefs::Prefs::at(dir.join("prefs.json"));
    assert_eq!(neko_app::appearance::load(&prefs), (Mode::System, TextSize::Default, Width::Comfortable, Family::House), "nothing kept: the defaults");
    for (m, t, w, f) in [(Mode::Dark, TextSize::Larger, Width::Full, Family::Nord), (Mode::Light, TextSize::Small, Width::Wide, Family::RosePine), (Mode::System, TextSize::Large, Width::Comfortable, Family::House)] {
        neko_app::appearance::store(&mut prefs, m, t, w, f).unwrap();
        // A fresh read, as the next launch does.
        let again = rune::prefs::Prefs::at(dir.join("prefs.json"));
        assert_eq!(neko_app::appearance::load(&again), (m, t, w, f));
    }
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn from_macos_says_what_the_mac_says_and_changes_nothing() {
    let rt = appearance(false);
    assert_eq!(el(&rt, "settings-reduce-motion-value").text.as_deref(), Some("Off"));
    assert_eq!(el(&rt, "settings-increase-contrast-value").text.as_deref(), Some("Off"));
    assert!(has_key(&rt, "settings-from-macos-words"));
    let words = el(&rt, "settings-from-macos-words").text.unwrap();
    assert!(words.contains("System Settings") && words.contains("Accessibility") && words.contains("Display"), "{words}");
}

#[test]
fn search_finds_the_appearance_rows() {
    let rt = runtime((1200.0, 800.0), false, scene("settings"));
    let entries = neko_app::settings_view::entries(&rt.state);
    for (query, key) in [("dark", "settings-mode"), ("text size", "settings-text-size"), ("wide", "settings-conversation-width"), ("contrast", "settings-increase-contrast"), ("reduce motion", "settings-reduce-motion"), ("accessibility", "settings-from-macos")] {
        let found = neko_app::settings_view::find_in(query, &entries);
        assert!(found.shows(Page::Appearance), "{query} finds the page");
        assert!(found.is_lit(key), "{query} marks {key}");
    }
    // Typed into the field, the option is marked on the page in view.
    let mut rt = runtime((1200.0, 800.0), false, scene("settings"));
    click(&mut rt, "settings-search");
    rt.key(rune::KeyEvent { key: rune::Key::Text("larger".into()), mods: rune::Mods::default() });
    settle(&mut rt);
    assert_eq!(rt.state.settings_page, Page::Appearance);
    assert!(has_key(&rt, "settings-text-size-found"));
}

/// The hairline between a box's rows is never drawn above its first row (and there is one fewer than there are rows).
#[test]
fn no_hairline_is_drawn_above_a_boxs_first_row() {
    let rt = runtime((1200.0, 800.0), false, scene("settings"));
    // General's "Threads in the sidebar": four rows, three hairlines, the first one under the first row.
    let lines: Vec<String> = rt.elements().into_iter().filter_map(|e| e.key).filter(|k| k.starts_with("settings-threads-line-") && !k.ends_with("-rule")).collect();
    assert_eq!(lines, ["settings-threads-line-1", "settings-threads-line-2", "settings-threads-line-3"]);
    assert!(!has_key(&rt, "settings-threads-line-0"));
    let first = el(&rt, "settings-grouping-row").rect;
    let line = el(&rt, "settings-threads-line-1-rule").rect;
    let boxed = el(&rt, "settings-threads-box").rect;
    assert!(line[1] >= first[1] + first[3] - 0.5, "the first hairline is under the first row: {line:?} vs {first:?}");
    assert!(first[1] - boxed[1] < 1.0, "the first row starts at the box's top edge");
    // It starts at the text (46 in) and ends 12 from the right.
    assert!((line[0] - boxed[0] - 46.0).abs() < 1.0 && ((boxed[0] + boxed[2]) - (line[0] + line[2]) - 12.0).abs() < 1.0, "{line:?} in {boxed:?}");
    // A one-row box has none at all.
    assert!(!rt.elements().iter().any(|e| e.key.as_deref().is_some_and(|k| k.starts_with("settings-sending-line-"))));
}

#[test]
fn every_group_is_a_labelled_box_and_every_switch_carries_its_rows_name() {
    let rt = runtime((1200.0, 800.0), false, scene("settings"));
    let tree = rt.accessibility_json();
    let all = nodes(&tree);
    let group = all.iter().find(|(_, n)| str_of(n, "name") == "Threads in the sidebar" && str_of(n, "role") == "group").expect("the box is a group named by its section");
    let _ = group;
    let sw = all.iter().find(|(_, n)| str_of(&n, "role") == "switch" && str_of(n, "name") == "Show put away threads").expect("the switch has the row's name").1.clone();
    assert!(str_of(&sw, "description").contains("Put away line"), "and its description: {sw}");
}
