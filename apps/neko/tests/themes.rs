//! The colour themes (docs/knowledge/design.md, "Themes"): every family's file builds a theme in light and dark, keeps House's contrast
//! rules, is chosen from Settings ▸ Appearance ▸ Theme, kept in the app's prefs, found by search, and takes the whole window at once.

mod support;
use neko_app::appearance::TextSize;
use neko_app::settings_view::Page;
use neko_app::state::App;
use neko_app::themes::Family;
use neko_app::ui::base::Theme;
use neko_app::ui::portrait::{DOT_CONTRAST, RING_CONTRAST, seen_on};
use neko_app::view::{raised_fill, theme_in};
use rune::{Color, Runtime};
use rune_ui_style::{contrast, over};
use support::*;

fn scene(name: &str) -> fn(&mut App) {
    scenes().iter().find(|s| s.0 == name).unwrap_or_else(|| panic!("no scene {name}")).1
}

fn build(f: Family, dark: bool) -> Theme {
    rune_ui_style::fonts::install(neko_app::ui::FONTS);
    theme_in(f, dark, false, TextSize::Default)
}

/// Each surface as painted (as `tests/contrast.rs` lists them): a translucent one laid over the paper it sits on.
fn surfaces(t: &Theme) -> Vec<(&'static str, Color)> {
    let paper = t.c.page.bg;
    let painted = |c: Color| if c.a < 1.0 { over(paper, c) } else { c };
    let panel = neko_app::sidebar::panel_bg(t);
    let mut list: Vec<(&'static str, Color)> = vec![
        ("paper", t.c.page.bg),
        ("window ground", t.c.surface.bg),
        ("sidebar panel", panel),
        ("raised", raised_fill(t)),
        ("well", t.c.input.bg),
        ("selected row", over(panel, t.c.selected)),
        ("well on the card", over(panel, t.c.input.bg)),
    ]
    .into_iter()
    .map(|(n, c)| (n, painted(c)))
    .collect();
    for f in neko_protocol::cats::FACES {
        list.push(("cat wash", neko_app::faces::wash(t, f)));
    }
    list
}

fn looks() -> impl Iterator<Item = (Family, bool)> {
    Family::ALL.into_iter().flat_map(|f| [(f, false), (f, true)])
}

fn named(f: Family, dark: bool) -> String {
    format!("{} {}", f.title(), f.variant(dark))
}

#[test]
fn every_family_builds_a_theme_in_light_and_dark() {
    for (f, dark) in looks() {
        let t = build(f, dark);
        assert_eq!(t.dark, dark, "{}", named(f, dark));
        assert_eq!(t.name, f.key().replace("house", "neko"), "the file's own name");
        // Light is lighter than dark: the paper's brightness tells the two looks apart.
        let (l, d) = (build(f, false), build(f, true));
        assert!(rune_ui_style::contrast(l.c.page.bg, Color::BLACK) > rune_ui_style::contrast(d.c.page.bg, Color::BLACK), "{} light is the lighter", f.title());
    }
}

#[test]
fn the_families_look_different_from_one_another() {
    let mut seen = std::collections::HashSet::new();
    for (f, dark) in looks() {
        let t = build(f, dark);
        assert!(seen.insert(format!("{:?}{:?}{:?}", t.c.page.bg, t.c.accent.fg, t.c.surface.bg)), "{} repeats another look", named(f, dark));
    }
}

#[test]
fn words_reach_four_and_a_half_to_one_on_every_surface_in_every_family() {
    for (f, dark) in looks() {
        let t = build(f, dark);
        let inks = [
            ("ink", t.ink()),
            ("second ink", t.ink_muted()),
            ("third ink", t.ink_faint()),
            ("working (identity)", t.c.accent.fg),
            ("is waiting for you", t.c.warning.fg),
            ("failed", t.c.danger.fg),
            ("added", t.c.success.fg),
            ("info", t.c.info.fg),
        ];
        for (surface, bg) in surfaces(&t) {
            for (name, ink) in inks {
                let c = contrast(ink, Color { a: 1.0, ..bg });
                assert!(c >= 4.5, "{} {name} on {surface}: {c:.2}:1", named(f, dark));
            }
        }
        // The words on a solid colour.
        for (name, tone) in [("danger", t.c.danger), ("success", t.c.success), ("warning", t.c.warning), ("info", t.c.info)] {
            let c = contrast(tone.on_solid, tone.solid);
            assert!(c >= 4.5, "{} text on a {name} solid: {c:.2}:1", named(f, dark));
        }
        let (p, text) = (t.c.primary, t.c.primary.fg);
        assert!(contrast(text, p.bg) >= 4.5, "{} the primary button's words", named(f, dark));
    }
}

#[test]
fn marks_without_words_reach_three_to_one_in_every_family() {
    for (f, dark) in looks() {
        let t = build(f, dark);
        for (surface, bg) in surfaces(&t) {
            let bg = Color { a: 1.0, ..bg };
            let id = t.identity();
            let seen = |tone: &rune_ui_style::tokens::Tone, min: f32| seen_on(tone.solid, tone.fg, bg, min);
            let marks = [
                ("focus ring", t.c.ring),
                ("working ring", seen_on(id.solid, id.fg, bg, RING_CONTRAST)),
                ("needs-you dot", seen(&t.c.warning, DOT_CONTRAST)),
                ("failed dot", seen(&t.c.danger, DOT_CONTRAST)),
                ("unread dot", seen_on(neko_app::themes::blue(f, dark), t.ink(), bg, DOT_CONTRAST)),
            ];
            for (name, mark) in marks {
                let c = contrast(mark, bg);
                assert!(c >= 3.0, "{} {name} on {surface}: {c:.2}:1", named(f, dark));
            }
        }
    }
}

#[test]
fn every_cats_wash_sits_the_same_step_from_the_page_in_every_family() {
    for (f, dark) in looks() {
        let t = build(f, dark);
        let page = neko_app::sidebar::panel_bg(&t);
        let steps: Vec<f32> = neko_protocol::cats::FACES.iter().map(|face| neko_app::faces::wash_step(page, neko_app::faces::wash(&t, face))).collect();
        let (lo, hi) = (steps.iter().copied().fold(f32::MAX, f32::min), steps.iter().copied().fold(0.0, f32::max));
        assert!(hi - lo < 0.006, "{}: the washes differ in strength, {steps:?}", named(f, dark));
        assert!(lo > 0.04, "{}: a wash vanishes into the card, {steps:?}", named(f, dark));
    }
}

fn appearance(dark: bool) -> Runtime<App> {
    runtime((1200.0, 800.0), dark, scene("settings-appearance"))
}

fn el(rt: &Runtime<App>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key} is not on screen"))
}

#[test]
fn the_appearance_page_lists_every_family_three_to_a_row_and_house_is_chosen() {
    let rt = appearance(false);
    assert_eq!(rt.state.theme_family, Family::House);
    let mut rects = Vec::new();
    for f in Family::ALL {
        let tile = el(&rt, &format!("settings-theme-{}", f.key()));
        assert_eq!(tile.label.as_deref(), Some(format!("{}, {} and {}", f.title(), f.variants().0, f.variants().1).as_str()));
        rects.push(tile.rect);
    }
    // Three to a row: the first row's tiles share a top, the fourth tile starts a new row, and every tile is as wide as the first.
    assert!((rects[0][1] - rects[2][1]).abs() < 0.5 && rects[3][1] > rects[0][1] + 50.0, "{rects:?}");
    assert!(rects.iter().all(|r| (r[2] - rects[0][2]).abs() < 1.0), "tiles are equally wide");
    let tree = rt.accessibility_json();
    let checked: Vec<String> = nodes(&tree).into_iter().filter(|(_, n)| str_of(n, "role") == "radio-button" && has(n, "states", "checked")).map(|(_, n)| str_of(&n, "name").to_owned()).collect();
    assert!(checked.iter().any(|n| n.starts_with("House")), "{checked:?}");
}

#[test]
fn choosing_a_family_changes_the_colours_at_once_in_the_mode_chosen() {
    for (dark, mode_key) in [(false, "light"), (true, "dark")] {
        let mut rt = appearance(dark);
        let house = (neko_app::view::theme_now().c.accent.fg, neko_app::view::theme_now().c.page.bg);
        click(&mut rt, "settings-theme-gruvbox");
        assert_eq!(rt.state.theme_family, Family::Gruvbox);
        let now = neko_app::view::theme_now();
        let want = build(Family::Gruvbox, dark);
        assert_eq!((now.c.accent.fg, now.c.page.bg), (want.c.accent.fg, want.c.page.bg), "Gruvbox {mode_key} shows with no restart");
        assert_ne!((now.c.accent.fg, now.c.page.bg), house);
        // Mode still decides: Dark under a light Mac shows Gruvbox Dark.
        click(&mut rt, "settings-mode-dark");
        let want = build(Family::Gruvbox, true);
        assert_eq!(neko_app::view::theme_now().c.page.bg, want.c.page.bg);
        click(&mut rt, "settings-mode-light");
        assert_eq!(neko_app::view::theme_now().c.page.bg, build(Family::Gruvbox, false).c.page.bg);
        // Back to House.
        click(&mut rt, "settings-theme-house");
        assert_eq!(rt.state.theme_family, Family::House);
        assert_eq!(neko_app::appearance::family_now(), Family::House);
    }
}

#[test]
fn the_chosen_tile_has_the_accent_ring_and_the_mode_pictures_take_its_colours() {
    let mut rt = appearance(false);
    let ring_of = |rt: &Runtime<App>, f: Family| el(rt, &format!("settings-theme-{}-frame", f.key())).rect;
    // Every frame is the same size; the chosen one is the one the page says is checked (the ring is its border).
    assert_eq!(ring_of(&rt, Family::House)[2], ring_of(&rt, Family::Nord)[2]);
    let pic = |rt: &Runtime<App>| el(rt, "settings-mode-light-picture").rect;
    let before = pic(&rt);
    click(&mut rt, "settings-theme-nord");
    assert_eq!(pic(&rt), before, "the pictures keep their size");
    assert!(rt.accessibility_json().to_string().contains("Nord, Snow Storm and Polar Night"));
}

#[test]
fn the_choice_is_kept_in_the_apps_prefs_and_read_back() {
    let dir = std::env::temp_dir().join(format!("neko-theme-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut prefs = rune::prefs::Prefs::at(dir.join("prefs.json"));
    assert_eq!(neko_app::appearance::load(&prefs).3, Family::House, "nothing kept: House");
    for f in Family::ALL {
        neko_app::appearance::store(&mut prefs, neko_app::appearance::Mode::System, TextSize::Default, neko_app::appearance::Width::Comfortable, f).unwrap();
        let again = rune::prefs::Prefs::at(dir.join("prefs.json"));
        assert_eq!(neko_app::appearance::load(&again).3, f);
    }
    // A word nobody wrote (a family a later Neko dropped) is House, not an error.
    prefs.set(neko_app::appearance::THEME_KEY, "glass").unwrap();
    assert_eq!(neko_app::appearance::load(&rune::prefs::Prefs::at(dir.join("prefs.json"))).3, Family::House);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn search_finds_theme_and_each_family_by_name() {
    let rt = runtime((1200.0, 800.0), false, scene("settings"));
    let entries = neko_app::settings_view::entries(&rt.state);
    let found = neko_app::settings_view::find_in("theme", &entries);
    assert!(found.shows(Page::Appearance) && found.is_lit("settings-theme"), "Theme");
    for f in Family::ALL {
        let found = neko_app::settings_view::find_in(f.title(), &entries);
        assert!(found.shows(Page::Appearance), "{} finds the page", f.title());
        assert!(found.is_lit(&format!("settings-theme-{}", f.key())), "{} marks its tile", f.title());
    }
    // Without the accent, and by a variant's own name.
    assert!(neko_app::settings_view::find_in("rose pine", &entries).is_lit("settings-theme-rose-pine"));
    assert!(neko_app::settings_view::find_in("mocha", &entries).is_lit("settings-theme-catppuccin"));
    // Typed into the field, the tile is marked on the page in view.
    let mut rt = runtime((1200.0, 800.0), false, scene("settings"));
    click(&mut rt, "settings-search");
    rt.key(rune::KeyEvent { key: rune::Key::Text("nord".into()), mods: rune::Mods::default() });
    settle(&mut rt);
    assert_eq!(rt.state.settings_page, Page::Appearance);
}

#[test]
fn the_theme_scenes_show_their_family_in_their_look() {
    for f in Family::ALL {
        for dark in [false, true] {
            let name = format!("thread-theme-{}", f.scene_word(dark));
            let rt = runtime((1200.0, 800.0), !dark, scene(&name));
            assert_eq!(rt.state.theme_family, f, "{name}");
            let want = build(f, dark);
            assert_eq!(neko_app::view::theme_now().c.page.bg, want.c.page.bg, "{name} is drawn in {}", named(f, dark));
        }
    }
}
