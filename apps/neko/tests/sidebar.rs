//! The sidebar (`sidebar::draw`, option E of the lab, the owner's pick): the real app's data drawn as Home and Cats; each press opens
//! the right thing; the rail lights the page that is open, and only Home, Threads and Cats show the panel (Needs you, Rounds,
//! Briefing, Usage and Settings hide it, the main area taking its width); ⌘2, ⌘5 and ⌘K still work. And the drawing itself, on the
//! lab's fake data: every place draws light and dark, wide and narrow; Home's top six are in order; every icon and header starts at
//! one x and every title at another (Filipiuk); a row carries one mark at most; the lab's presses never reach the daemon.

mod support;
use std::collections::HashMap;

use neko_app::sidebar::draw::{self, CARD_ROWS, CELLS, ICON_X, RAIL, ROW_CAT, TEXT_X};
use neko_app::sidebar::model::{Data, Place, ThreadState, more_key, project_key};
use neko_app::sidebar::real;
use neko_app::sidebar_lab::Lab;
use neko_app::state::App;
use rune::{Key, Mods, Runtime};
use support::{nodes, scenes, str_of};

thread_local!(static NOW: std::cell::Cell<f64> = const { std::cell::Cell::new(1.0) });

fn settle(rt: &mut Runtime<App>) {
    for _ in 0..6 {
        let t = NOW.with(|n| {
            n.set(n.get() + 0.25);
            n.get()
        });
        rt.frame(t);
    }
}

fn runtime(size: (f32, f32), dark: bool, scene: impl FnOnce(&mut App) + 'static) -> Runtime<App> {
    let mut rt = neko_app::test_app().headless_runtime(size, rune::Env::new(dark, 2.0));
    rt.update(move |s, _| scene(s));
    settle(&mut rt);
    rt
}

fn click(rt: &mut Runtime<App>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn press(rt: &mut Runtime<App>, key: Key, mods: Mods) {
    rt.key(rune::KeyEvent { key, mods });
    settle(rt);
}

fn cmd() -> Mods {
    Mods { cmd: true, ..Mods::default() }
}

fn scene(name: &str) -> fn(&mut App) {
    scenes().iter().find(|s| s.0 == name).unwrap_or_else(|| panic!("no scene {name}")).1
}

fn rects(rt: &Runtime<App>) -> HashMap<String, [f32; 4]> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.key.map(|k| (k, e.rect))).collect()
}

fn has_key(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn text_of(rt: &Runtime<App>, key: &str) -> String {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).and_then(|e| e.text).unwrap_or_default()
}

fn lab(rt: &Runtime<App>) -> &Lab {
    rt.state.lab.as_deref().expect("the lab is open")
}

/// What the real sidebar draws from: the daemon's records, as they were.
fn records(s: &App) -> String {
    format!("{:?}|{:?}|{:?}|{:?}|{:?}", s.tasks, s.workspaces, s.cats, s.open, s.folded)
}

const RAIL_TILES: [&str; 8] = ["home", "needs-you", "cats", "rounds", "briefing", "usage", "help", "settings"];

// -------------------------------------------------------------------------------------------------------------------------------
// The real app.

#[test]
fn home_draws_the_real_cats_threads_and_projects() {
    let rt = runtime((1280.0, 2400.0), false, scene("sidebar-cattains"));
    let s = &rt.state;
    assert!(rt.state.lab.is_none());
    for tile in RAIL_TILES {
        assert!(has_key(&rt, &format!("rail-{tile}")), "the rail's {tile}");
    }
    assert_eq!(text_of(&rt, "side-title"), "Home", "Home is where the sidebar starts");
    // Cats: one row of faces, as many of the top six as fit, the one with a request first, with its amber dot; six are more than
    // fit, so the row ends in "+ New cat" and "All ›".
    let cats = s.active_cats();
    assert_eq!(cats.len(), 6);
    let data = real::data(s);
    let (shown, more) = draw::row_cats(&side(s, &data));
    assert!(more && shown.len() == CELLS - 2, "{} cats, New cat and All: {shown:?}", shown.len());
    let r = rects(&rt);
    for &c in &shown {
        let k = format!("cat-{}", data.cats[c].id);
        assert!(has_key(&rt, &k), "{k} has a face");
        assert!((r[&k][1] - r["cat-cat_yuzu"][1]).abs() < 0.5, "{k}: one row, every face on one line");
    }
    assert!(cats.iter().all(|c| r.get(&format!("cat-{}", c.id)).is_none_or(|x| x[0] >= r["cat-cat_yuzu"][0])), "the cat that is waiting for you leads");
    assert!(has_key(&rt, "cat-cat_yuzu-dot"), "its amber dot");
    assert!(has_key(&rt, "cat-cat_miso-face-arc"), "a working cat's turning ring");
    assert!(r["new-cat"][0] > r[&format!("cat-{}", data.cats[*shown.last().unwrap()].id)][0], "+ New cat after the faces");
    assert!(r["side-cats-all"][0] > r["new-cat"][0], "All › ends the row");
    assert_eq!(text_of(&rt, "cat-cat_yuzu-name"), "yuzu", "a face has its name under it");
    assert!(r["cat-cat_yuzu-name"][1] > r["cat-cat_yuzu-face"][1] + 20.0, "under it");
    // Threads: the top six, the one that needs you first.
    let side_needs: Vec<&str> = data.threads.iter().filter(|t| t.state == ThreadState::NeedsYou && Data::active(t)).map(|t| t.id.as_str()).collect();
    assert!(!side_needs.is_empty(), "the scene has a thread that is waiting for you");
    let tops: Vec<(f32, String)> = {
        let mut v: Vec<(f32, String)> = rects(&rt).into_iter().filter(|(k, _)| k.starts_with("top-task_") && !k["top-".len()..].contains('-')).map(|(k, r)| (r[1], k["top-".len()..].to_owned())).collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        v
    };
    assert_eq!(tops.len(), 6.min(data.threads.iter().filter(|t| Data::active(t)).count()));
    assert_eq!(tops[0].1, side_needs[0], "what is waiting for you leads Threads");
    // Projects: a card for each project with its threads, its name opening its page.
    for p in data.projects.iter() {
        assert!(has_key(&rt, &format!("ws-{}-card", p.id)), "a card for {}", p.name);
        assert_eq!(has_key(&rt, &format!("ws-{}-open", p.id)), p.page, "{}: its name opens its page when it has one", p.name);
    }
    // No kitten and no cat's own thread is a row (the cat's row stands for it).
    assert!(s.tasks.iter().filter(|t| !t.listed()).all(|t| !has_key(&rt, &format!("thread-{}", t.id.0)) && !has_key(&rt, &format!("top-{}", t.id.0))));
}

#[test]
fn the_cats_place_lists_every_cat_with_its_clowder_napping_last() {
    let mut rt = runtime((1280.0, 2400.0), false, scene("sidebar-cattains"));
    click(&mut rt, "rail-cats");
    assert_eq!(rt.state.side_place, Place::Cats);
    assert_eq!(text_of(&rt, "side-title"), "Cats");
    assert!(has_key(&rt, "cats-new"), "New cat in the header");
    let r = rects(&rt);
    let data = real::data(&rt.state);
    let ys: Vec<(f32, ThreadState)> = data.cats.iter().map(|c| (r[&format!("cats-row-{}", c.id)][1], c.state)).collect();
    let last_busy = ys.iter().filter(|x| x.1 != ThreadState::Idle).map(|x| x.0).fold(f32::MIN, f32::max);
    let first_nap = ys.iter().filter(|x| x.1 == ThreadState::Idle).map(|x| x.0).fold(f32::MAX, f32::min);
    assert!(last_busy < first_nap, "napping cats last");
    // A busy cat's clowder is open under it; its threads are rows that open them.
    let miso_threads: Vec<String> = data.threads.iter().filter(|t| t.cat.is_some_and(|c| data.cats[c].id == "cat_miso") && Data::active(t)).map(|t| t.id.clone()).collect();
    assert!(!miso_threads.is_empty());
    click(&mut rt, &format!("clowder-{}", miso_threads[0]));
    assert_eq!(rt.state.open.as_ref().map(|t| t.0.clone()), Some(miso_threads[0].clone()), "a clowder row opens its thread");
    // "+ New cat" opens the naming panel (only the person makes cats).
    click(&mut rt, "cats-new");
    assert!(rt.state.naming.as_ref().is_some_and(|n| n.0.is_none()), "the new-cat flow");
}

#[test]
fn with_no_cats_the_cats_place_offers_the_first() {
    let mut rt = runtime((1280.0, 800.0), false, |s| {
        scene("sparse-empty")(s);
        s.cats.clear();
    });
    assert!(has_key(&rt, "new-cat"), "Home: the quiet New cat row");
    let r = rects(&rt);
    assert!((r["new-cat"][3] - ROW_CAT).abs() < 0.5 && !has_key(&rt, "side-cats-list") && !has_key(&rt, "new-cat-hint"), "one compact line, just + New cat, not a block");
    assert!(!has_key(&rt, "side-cats-all"), "nothing to see all of");
    click(&mut rt, "rail-cats");
    assert!(has_key(&rt, "new-cat"), "the Cats place: the same row");
    assert_eq!(text_of(&rt, "new-cat-hint"), "an assistant that keeps an area going");
    click(&mut rt, "new-cat");
    assert!(rt.state.naming.is_some(), "it opens the naming panel");
}

#[test]
fn the_empty_state_says_how_to_start() {
    let rt = runtime((1280.0, 800.0), false, |s| {
        scene("sparse-empty")(s);
        s.cats.clear();
        s.workspaces.retain(|w| w.is_general());
    });
    for k in ["new-cat", "side-no-threads", "add-project"] {
        assert!(has_key(&rt, k), "Home with nothing: {k}");
    }
    assert!(!has_key(&rt, "needs-you-badge"), "no count when nothing waits");
}

#[test]
fn needs_you_opens_its_page_and_hides_the_panel() {
    let mut rt = runtime((1280.0, 2400.0), false, scene("needs-you"));
    rt.update(|s, _| s.go_new_thread());
    settle(&mut rt);
    let waiting = rt.state.visible_needs().iter().filter(|i| !i.is_low()).count();
    assert!(waiting > 0);
    assert_eq!(text_of(&rt, "needs-you-count"), waiting.min(99).to_string(), "the rail's amber count, as the Dock's");
    click(&mut rt, "rail-needs-you");
    assert!(rt.state.needs_open, "the tile opens ⌘2's page");
    assert_eq!(real::lit(&rt.state), Place::NeedsYou, "and lights its tile");
    assert_eq!(rt.state.side_place, Place::Home, "the panel's place is kept for when it comes back");
    assert!(!has_key(&rt, "sidebar-card") && !has_key(&rt, "side-title"), "no panel");
    assert!(has_key(&rt, "rail"), "the rail stays");
    let r = rects(&rt);
    assert!((r["content"][0] - neko_app::sidebar::outer_width(false)).abs() < 0.5, "the main area starts after the rail and the card's inset: {}", r["content"][0]);
    for i in rt.state.visible_needs() {
        assert!(has_key(&rt, &neko_app::state::need_key(&i.id)), "{} is on the page", i.id);
    }
    // Home gives the panel back.
    click(&mut rt, "rail-home");
    assert!(!rt.state.needs_open && has_key(&rt, "sidebar-card") && text_of(&rt, "side-title") == "Home");
}

#[test]
fn a_press_opens_the_right_thing() {
    let mut rt = runtime((1280.0, 2400.0), false, scene("sidebar-cattains"));
    let data = real::data(&rt.state);
    // A thread on Home.
    let id = draw::top_threads(&side(&rt.state, &data))[0].id.clone();
    click(&mut rt, &format!("top-{id}"));
    assert_eq!(rt.state.open.as_ref().map(|t| t.0.clone()), Some(id.clone()));
    assert!(rects(&rt).contains_key(&format!("top-{id}")), "it stays where it was, selected");
    // A project's name: its page. Its chevron folds its card, remembered.
    let p = data.projects.iter().find(|p| p.page).expect("a project").id.clone();
    click(&mut rt, &format!("ws-{p}-open"));
    assert_eq!(rt.state.project_open.as_deref(), Some(p.as_str()), "the Project page");
    click(&mut rt, &format!("ws-{p}-fold"));
    assert!(rt.state.folded.contains(&p) && !has_key(&rt, &format!("ws-{p}-list")), "folded");
    click(&mut rt, &format!("ws-{p}-fold"));
    assert!(!rt.state.folded.contains(&p));
    // A cat: its page (its own thread, asked of the daemon the first time).
    let sent = rt.state.sends_tried.get();
    click(&mut rt, "cat-cat_miso");
    assert!(rt.state.cattains.opening.as_ref().is_some_and(|o| o.0 == "cat_miso") || rt.state.open_cattain_cat().is_some_and(|c| c.id == "cat_miso") || rt.state.sends_tried.get() > sent, "the cat's page");
    // + is New thread, the magnifier is Search.
    click(&mut rt, "threads-new");
    assert!(rt.state.open.is_none() && rt.state.draft.focused, "New thread: Home, typing");
    click(&mut rt, "search-open");
    assert!(rt.state.palette.open, "Search");
}

/// The sidebar's view model for the real app, as `real::sidebar` makes it (for the orders).
fn side<'a>(s: &App, data: &'a Data) -> neko_app::sidebar::model::Side<'a> {
    static NONE: std::sync::LazyLock<std::collections::HashSet<String>> = std::sync::LazyLock::new(Default::default);
    neko_app::sidebar::model::Side {
        src: neko_app::sidebar::model::Source::Real,
        place: s.side_place,
        lit: real::lit(s),
        data,
        selected: None,
        menu_thread: None,
        fold_all: None,
        flipped: &NONE,
        waiting: 0,
        loading: false,
        foot: None,
        meter: None,
        menus: None,
        menu_placed: std::cell::Cell::new(false),
        layer: std::cell::RefCell::new(Vec::new()),
    }
}

#[test]
fn pages_light_their_tile_and_hide_the_panel() {
    let mut rt = runtime((1280.0, 800.0), false, scene("sidebar-cattains"));
    click(&mut rt, "rail-cats");
    assert!(has_key(&rt, "cats-row-cat_miso"), "the Cats list");
    let pages: [(&str, Place, fn(&App) -> bool); 4] = [("rounds", Place::Rounds, |s| s.rounds_open), ("briefing", Place::Briefing, |s| s.briefing_open), ("usage", Place::Usage, |s| s.usage_open), ("settings", Place::Settings, |s| s.settings_open)];
    for (tile, place, open) in pages {
        click(&mut rt, &format!("rail-{tile}"));
        assert!(open(&rt.state), "{tile} opens its page");
        assert_eq!(real::lit(&rt.state), place, "the rail lights {tile}");
        assert!(!place.has_panel() && !rt.state.sidebar_panel_shown(), "{tile} has no panel");
        assert!(!has_key(&rt, "sidebar-card") && !has_key(&rt, "cats-row-cat_miso"), "{tile}: the Cats list is not left open beside it");
        let r = rects(&rt);
        assert!((r["content"][0] - neko_app::sidebar::outer_width(false)).abs() < 0.5, "{tile}: the main area takes the panel's width ({})", r["content"][0]);
        assert_eq!(rt.state.side_place, Place::Cats, "the panel's place is kept");
    }
    // Cats brings its panel back, and Home gives the main area back to Home.
    click(&mut rt, "rail-usage");
    click(&mut rt, "rail-cats");
    assert!(!rt.state.usage_open && text_of(&rt, "side-title") == "Cats", "Cats shows its list again");
    click(&mut rt, "rail-settings");
    click(&mut rt, "rail-home");
    assert!(!rt.state.settings_open && real::lit(&rt.state) == Place::Home && text_of(&rt, "side-title") == "Home");
    let r = rects(&rt);
    assert!((r["content"][0] - neko_app::sidebar::outer_width(true)).abs() < 0.5);
}

/// A hidden panel is out of the keys' way and out of the accessibility tree: nothing of it is reached by Tab or read by VoiceOver.
#[test]
fn a_hidden_panel_is_neither_focused_nor_read() {
    let mut rt = runtime((1280.0, 800.0), false, scene("sidebar-cattains"));
    click(&mut rt, "rail-usage");
    let tree = nodes(&rt.accessibility_json());
    for (_, n) in &tree {
        let k = str_of(n, "key");
        assert!(k != "sidebar" && k != "sidebar-card" && !k.starts_with("side-") && !k.starts_with("cat-") && !k.starts_with("top-") && !k.starts_with("ws-"), "the hidden panel is read: {k}");
    }
    assert!(tree.iter().any(|(_, n)| str_of(n, "key") == "rail"), "the rail is still the navigation");
    let mut seen = Vec::new();
    for _ in 0..40 {
        rt.key(rune::KeyEvent { key: Key::Tab, mods: Mods::default() });
        settle(&mut rt);
        if let Some(k) = rt.presented_focus_key().map(str::to_owned) {
            if seen.first() == Some(&k) {
                break;
            }
            seen.push(k);
        }
    }
    assert!(!seen.is_empty());
    assert!(seen.iter().all(|k| !k.starts_with("side-") && !k.starts_with("cat-") && !k.starts_with("top-") && !k.starts_with("ws-") && k != "search-open" && k != "threads-new"), "Tab reaches nothing of the hidden panel: {seen:?}");
}

#[test]
fn the_keys_still_work() {
    let mut rt = runtime((1280.0, 800.0), false, scene("sidebar-cattains"));
    press(&mut rt, Key::Command('2'), cmd());
    assert!(rt.state.needs_open, "⌘2: the Inbox page");
    assert_eq!(real::lit(&rt.state), Place::NeedsYou, "and the rail says so");
    press(&mut rt, Key::Command('5'), cmd());
    assert!(rt.state.usage_open && real::lit(&rt.state) == Place::Usage, "⌘5: Usage");
    press(&mut rt, Key::Command('3'), cmd());
    assert!(rt.state.rounds_open, "⌘3: Schedules");
    press(&mut rt, Key::Command('4'), cmd());
    assert!(rt.state.briefing_open, "⌘4: Catch up");
    press(&mut rt, Key::Command('1'), cmd());
    assert!(!rt.state.briefing_open && real::lit(&rt.state) == Place::Home, "⌘1: Home");
    press(&mut rt, Key::Command('k'), cmd());
    assert!(rt.state.palette.open, "⌘K: Search");
    press(&mut rt, Key::Escape, Mods::default());
    press(&mut rt, Key::Command('s'), Mods { cmd: true, ctrl: true, ..Mods::default() });
    assert!(!rt.state.sidebar_shown() && !has_key(&rt, "rail"), "⌃⌘S hides the sidebar");
    press(&mut rt, Key::Command('s'), Mods { cmd: true, ctrl: true, ..Mods::default() });
    assert!(has_key(&rt, "rail"), "and shows it");
}

#[test]
fn a_narrow_window_folds_the_sidebar() {
    let rt = runtime((760.0, 560.0), false, scene("sidebar-cattains"));
    assert!(!has_key(&rt, "rail") && has_key(&rt, "sidebar-show"), "760: folded, Show sidebar in the band");
    let rt = runtime((1280.0, 800.0), false, scene("sidebar-cattains"));
    let r = rects(&rt);
    assert_eq!(r["rail"][2], RAIL, "the rail is 56 points");
    assert!((r["content"][0] - neko_app::sidebar::outer_width(true)).abs() < 0.5, "the content starts after the rail, the card's inset, the panel and the hairline: {}", r["content"][0]);
    assert_eq!(r["sidebar-card"][0], RAIL + neko_app::sidebar::INSET, "the panel starts at the card's inset from the rail, no line between");
}

#[test]
fn a_right_click_on_a_row_opens_its_menu_once() {
    let mut rt = runtime((1280.0, 2400.0), false, scene("sidebar-cattains"));
    let data = real::data(&rt.state);
    let id = draw::top_threads(&side(&rt.state, &data))[0].id.clone();
    let (x, y) = rt.find(&format!("top-{id}")).expect("its row");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(&mut rt);
    assert_eq!(rt.state.menu_open.as_deref(), Some(format!("thread-menu-{id}").as_str()));
    let anchors = rt.elements().into_iter().filter(|e| e.key.as_deref() == Some(&format!("thread-menu-{id}-trigger"))).count();
    assert_eq!(anchors, 1, "anchored once, though the thread is on Home twice");
    let items: Vec<String> = rt.elements().into_iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with(&format!("thread-menu-{id}-item")))).filter_map(|e| e.label).collect();
    assert!(items.iter().any(|l| l == "Pin to top") && items.iter().any(|l| l == "Remove thread…"), "{items:?}");
}

#[test]
fn no_button_sits_inside_a_list_option() {
    for name in ["sidebar-cattains", "sidebar-lab-states", "sidebar-lab-cats"] {
        let mut rt = runtime((1280.0, 2400.0), false, scene(name));
        if name == "sidebar-cattains" {
            click(&mut rt, "rail-cats");
        }
        let tree = nodes(&rt.accessibility_json());
        for (i, (_, n)) in tree.iter().enumerate() {
            if str_of(n, "role") != "button" {
                continue;
            }
            let mut up = tree[i].0;
            while let Some(p) = up {
                assert!(str_of(&tree[p].1, "role") != "option" && str_of(&tree[p].1, "role") != "button", "{name}: {} inside a {}", str_of(n, "name"), str_of(&tree[p].1, "role"));
                up = tree[p].0;
            }
        }
    }
}

// -------------------------------------------------------------------------------------------------------------------------------
// The drawing, on the lab's fake data.

/// Each lab scene and the place its panel shows (None: Needs you, which has no panel).
const LAB_SCENES: [(&str, Option<&str>); 10] = [
    ("sidebar-lab-home", Some("Home")),
    ("sidebar-lab-cats", Some("Cats")),
    ("sidebar-lab-threads", Some("Threads")),
    ("sidebar-lab-needs", None),
    ("sidebar-lab-states", Some("Home")),
    ("sidebar-lab-empty", Some("Home")),
    ("sidebar-lab-empty-cats", Some("Cats")),
    ("sidebar-lab-new", Some("Home")),
    ("sidebar-lab-extreme", Some("Home")),
    ("sidebar-lab-extreme-cats", Some("Cats")),
];

#[test]
fn every_place_draws_light_and_dark_wide_and_narrow() {
    for (name, title) in LAB_SCENES {
        for dark in [false, true] {
            for size in [(1280.0, 800.0), (760.0, 560.0)] {
                let rt = runtime(size, dark, scene(name));
                for tile in RAIL_TILES {
                    assert!(has_key(&rt, &format!("rail-{tile}")), "{name} {size:?} dark {dark}: the rail's {tile}");
                }
                assert_eq!(has_key(&rt, "sidebar-card"), title.is_some(), "{name} {size:?}: the panel only where the place has one");
                assert_eq!(text_of(&rt, "side-title"), title.unwrap_or_default(), "{name}: the header names the place");
                let r = rects(&rt);
                assert_eq!(r["rail"][2], RAIL, "the rail is 56 points wide");
                assert_eq!(r["sidebar-root"][2], neko_app::sidebar::outer_width(title.is_some()), "{name}: the rail, the card's inset, the panel and its hairline where it shows");
                assert!(!r.keys().any(|k| k.starts_with("rail-cat-") || k.starts_with("rail-project")), "places only");
            }
        }
    }
}

#[test]
fn the_rail_switches_places_and_all_jumps_in_the_lab() {
    let mut rt = runtime((1280.0, 800.0), false, scene("sidebar-lab-home"));
    let before = records(&rt.state);
    for (tile, title) in [("cats", "Cats"), ("home", "Home")] {
        click(&mut rt, &format!("rail-{tile}"));
        assert_eq!(text_of(&rt, "side-title"), title);
    }
    // A page's tile is lit and the panel is hidden; the place is kept for when one with a panel is chosen.
    click(&mut rt, "rail-cats");
    for (tile, page) in [("rounds", Place::Rounds), ("needs-you", Place::NeedsYou), ("usage", Place::Usage)] {
        click(&mut rt, &format!("rail-{tile}"));
        assert_eq!((lab(&rt).place(), lab(&rt).page), (Place::Cats, Some(page)));
        assert!(!has_key(&rt, "sidebar-card") && !has_key(&rt, "cats-row-cat_miso"), "{tile}: no panel");
    }
    click(&mut rt, "rail-home");
    click(&mut rt, "side-cats-all");
    assert_eq!(lab(&rt).place(), Place::Cats);
    for c in &lab(&rt).data.cats {
        assert!(has_key(&rt, &format!("cats-row-{}", c.id)), "every cat in the Cats place: {}", c.name);
    }
    click(&mut rt, "rail-home");
    click(&mut rt, "side-threads-all");
    assert_eq!(lab(&rt).place(), Place::Threads);
    assert_eq!(text_of(&rt, "side-title"), "Threads");
    let active = lab(&rt).view_data().threads.iter().filter(|x| Data::active(x)).count();
    let shown = rects(&rt).keys().filter(|k| k.starts_with("all-t-") && !k["all-t-".len()..].contains('-')).count();
    assert_eq!(shown, active.min(30), "every open thread, thirty at first");
    click(&mut rt, "side-back");
    assert_eq!(text_of(&rt, "side-title"), "Home");
    assert_eq!(records(&rt.state), before, "the real data is untouched");
}

#[test]
fn homes_top_six_are_in_order() {
    for preset in ["sidebar-lab-home", "sidebar-lab-extreme"] {
        let rt = runtime((1280.0, 2400.0), false, scene(preset));
        let l = lab(&rt);
        let d = l.view_data();
        let v = l.side(&d);
        let r = rects(&rt);
        let top = draw::top_threads(&v);
        assert_eq!(top.len(), 6.min(d.threads.iter().filter(|x| Data::active(x)).count()));
        let rank = |s: ThreadState| match s {
            ThreadState::NeedsYou => 0,
            ThreadState::Working => 1,
            _ => 2,
        };
        assert!(top.windows(2).all(|w| (rank(w[0].state), w[0].idle_s) <= (rank(w[1].state), w[1].idle_s)), "{preset}: ordered");
        let needs = d.threads.iter().filter(|x| Data::active(x) && x.state == ThreadState::NeedsYou).count();
        assert!(top.iter().take(needs.min(6)).all(|x| x.state == ThreadState::NeedsYou), "{preset}: what is waiting for you leads");
        let mut drawn: Vec<(f32, String)> = r.iter().filter(|(k, _)| k.starts_with("top-t-") && !k["top-t-".len()..].contains('-')).map(|(k, v)| (v[1], k["top-".len()..].to_owned())).collect();
        drawn.sort_by(|a, b| a.0.total_cmp(&b.0));
        let drawn: Vec<String> = drawn.into_iter().map(|x| x.1).collect();
        assert_eq!(drawn, top.iter().map(|x| x.id.clone()).collect::<Vec<_>>(), "{preset}: drawn in that order");
        let cats = draw::top_cats(&v);
        assert_eq!(cats.len(), d.cats.len().min(6));
        let crank = |c: usize| match d.cats[c].state {
            ThreadState::NeedsYou => 0,
            ThreadState::Working => 1,
            ThreadState::Failed => 2,
            _ => 3,
        };
        assert!(cats.windows(2).all(|w| (crank(w[0]), d.cats[w[0]].idle_s) <= (crank(w[1]), d.cats[w[1]].idle_s)), "{preset}: cats ordered");
        // Home's row: the first of the top six that fit, left to right in that order.
        let (row, more) = draw::row_cats(&v);
        assert_eq!(more, d.cats.len() + 1 > CELLS, "{preset}: All › only where more cats are than fit");
        assert!(row.len() <= 6 && cats.starts_with(&row), "{preset}: the row is the top six's first");
        let mut drawn: Vec<(f32, String)> = d.cats.iter().filter_map(|c| r.get(&format!("cat-{}", c.id)).map(|v| (v[0], c.id.clone()))).collect();
        drawn.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!(drawn.into_iter().map(|x| x.1).collect::<Vec<_>>(), row.iter().map(|&c| d.cats[c].id.clone()).collect::<Vec<_>>(), "{preset}: cats drawn in order");
    }
    let rt = runtime((1280.0, 2400.0), false, scene("sidebar-lab-extreme-cats"));
    let l = lab(&rt);
    let d = l.view_data();
    let r = rects(&rt);
    assert_eq!(d.cats.len(), 8);
    let order = draw::cats_in_order(&l.side(&d));
    let ys: Vec<f32> = order.iter().map(|&c| r[&format!("cats-row-{}", d.cats[c].id)][1]).collect();
    assert!(ys.windows(2).all(|w| w[0] < w[1]), "the Cats place keeps the order");
    let first_nap = order.iter().position(|&c| d.cats[c].state == ThreadState::Idle).unwrap_or(order.len());
    assert!(order[first_nap..].iter().all(|&c| d.cats[c].state == ThreadState::Idle), "napping cats last");
}

#[test]
fn icons_and_headers_share_one_x_and_titles_another() {
    for dark in [false, true] {
        let rt = runtime((1280.0, 2400.0), dark, scene("sidebar-lab-home"));
        let r = rects(&rt);
        let card = r["sidebar-card"][0];
        let x = card + ICON_X;
        let tx = card + TEXT_X;
        let near = |k: &str, want: f32| assert!((r[k][0] - want).abs() < 0.5, "{k} at {} (want {want})", r[k][0]);
        for k in ["side-title", "side-sec-cats-label", "side-sec-threads-label", "side-sec-projects-label", "side-rest-icon"] {
            near(k, x);
        }
        let l = lab(&rt);
        let d = l.view_data();
        let v = l.side(&d);
        // Home's cats: the first face starts at the one x; each name is centred under its face.
        let (row, _) = draw::row_cats(&v);
        near(&format!("cat-{}-face", d.cats[row[0]].id), x);
        for c in row {
            let id = &d.cats[c].id;
            let (f, n) = (r[&format!("cat-{id}-face")], r[&format!("cat-{id}-name")]);
            assert!(((f[0] + f[2] / 2.0) - (n[0] + n[2] / 2.0)).abs() < 0.5, "{id}: its name is centred under its face");
        }
        // A thread's row is T3 Code's: its project's badge, its title and its third line all start at the one x.
        for th in draw::top_threads(&v) {
            near(&format!("top-{}-badge", th.id), x);
            near(&format!("top-{}-title", th.id), x);
            near(&format!("top-{}-line3", th.id), x);
        }
        for p in &l.data.projects {
            near(&format!("ws-{}-icon", p.id), x);
            near(&format!("ws-{}-name", p.id), tx);
        }
        for th in d.threads.iter().filter(|x| r.contains_key(&format!("thread-{}-title", x.id))) {
            near(&format!("thread-{}-title", th.id), x);
            near(&format!("thread-{}-line3", th.id), x);
        }
        // The provider's mark ends at the same mirrored x as the status.
        let right = r["sidebar"][0] + r["sidebar"][2];
        for th in draw::top_threads(&v) {
            let m = r[&format!("top-{}-provider", th.id)];
            assert!(((right - (m[0] + m[2])) - ICON_X).abs() < 0.5, "a provider's mark ends {} from the card's right", right - (m[0] + m[2]));
        }
        for th in draw::top_threads(&v) {
            let a = r[&format!("top-{}-status", th.id)];
            assert!(((right - (a[0] + a[2])) - ICON_X).abs() < 0.5, "a status ends {} from the card's right", right - (a[0] + a[2]));
        }
    }
}

#[test]
fn a_row_carries_one_mark_and_every_state_shows() {
    let rt = runtime((1280.0, 3200.0), false, |s| {
        neko_app::sidebar_lab::scene(s, "states");
        let l = s.lab.as_mut().unwrap();
        let ids: Vec<String> = l.data.projects.iter().map(|p| more_key(&p.id)).collect();
        l.flipped.extend(ids);
        let k = project_key(&l.data.projects[1].id.clone());
        l.toggle_fold(&k);
    });
    let r = rects(&rt);
    let l = lab(&rt);
    let d = l.view_data();
    let rows: Vec<&String> = r.keys().filter(|k| k.ends_with("-status") && (k.starts_with("top-") || k.starts_with("thread-"))).collect();
    assert!(!rows.is_empty());
    for lead in rows {
        let base = lead.trim_end_matches("-status");
        assert!(!(r.contains_key(&format!("{base}-mark")) && r.contains_key(&format!("{base}-unread"))), "{base}: one mark a row");
    }
    for st in [ThreadState::Working, ThreadState::NeedsYou, ThreadState::Failed] {
        let th = d.threads.iter().find(|x| x.state == st && Data::active(x)).unwrap();
        assert!(r.contains_key(&format!("thread-{}-mark", th.id)), "a {st:?} row draws its mark");
    }
    assert!(r.keys().any(|k| k.ends_with("-unread")), "an unread dot");
    assert!(r.keys().any(|k| k.ends_with("-pr")), "a PR");
    assert!(r.keys().any(|k| k.ends_with("-kittens")), "kittens");
    assert!(r.keys().any(|k| k.starts_with("rest-t-")), "the snoozed and put away list is open");
    assert!(r.keys().any(|k| k.starts_with("cat-") && k.ends_with("-dot")), "a cat that is waiting for you has its dot");
    assert!(r.keys().any(|k| k.starts_with("cat-") && k.ends_with("-arc")), "a working cat's ring");
    assert_eq!(text_of(&rt, "needs-you-count"), d.threads.iter().filter(|x| x.state == ThreadState::NeedsYou).count().to_string(), "the rail's amber count");
    let words = text_of(&rt, "side-rest-words");
    assert!(words.contains("snoozed") && words.contains("put away"), "the quiet line: {words}");
}

#[test]
fn cards_fold_and_show_more_and_a_row_selects_in_the_lab_only() {
    // Tall enough that the whole panel is on screen: T3's 77-point rows put the quiet line near y 2560.
    let mut rt = runtime((1280.0, 2800.0), false, scene("sidebar-lab-home"));
    let before = records(&rt.state);
    let p = lab(&rt).data.projects[0].id.clone();
    let shown = |rt: &Runtime<App>| rects(rt).keys().filter(|k| k.starts_with("thread-t-") && k.ends_with("-title")).count();
    let n = shown(&rt);
    assert_eq!(n, 8 * CARD_ROWS, "three threads a card");
    click(&mut rt, &format!("ws-{p}-more"));
    assert!(shown(&rt) > n, "and N more opens the card");
    click(&mut rt, &format!("ws-{p}-fold"));
    assert!(!has_key(&rt, &format!("ws-{p}-list")), "the chevron folds it");
    let id = {
        let l = lab(&rt);
        let d = l.view_data();
        draw::top_threads(&l.side(&d))[0].id.clone()
    };
    click(&mut rt, &format!("top-{id}"));
    assert_eq!(lab(&rt).selected.as_deref(), Some(id.as_str()));
    click(&mut rt, "side-rest");
    assert!(has_key(&rt, "side-rest-list"), "the quiet line lists what is snoozed and put away");
    assert!(rt.state.open.is_none(), "no real thread opened");
    assert_eq!(records(&rt.state), before, "the daemon's records are untouched");
    assert_eq!(rt.state.sends_tried.get(), 0, "nothing was sent");
    assert!(rt.state.asked.is_empty() && rt.state.effects.is_empty(), "no request waits, no effect is queued");
}

#[test]
fn empty_lab_gives_helpful_empty_states() {
    let mut rt = runtime((1280.0, 800.0), false, scene("sidebar-lab-empty"));
    for k in ["new-cat", "side-no-threads", "add-project"] {
        assert!(has_key(&rt, k), "Home with nothing: {k}");
    }
    assert!(!has_key(&rt, "needs-you-badge"), "no count when nothing waits");
    click(&mut rt, "rail-needs-you");
    assert!(!has_key(&rt, "sidebar-card"), "Inbox has no panel");
    click(&mut rt, "rail-cats");
    click(&mut rt, "new-cat");
    assert_eq!(lab(&rt).selected.as_deref(), Some("new-cat"));
    assert!(rt.state.naming.is_none(), "the lab opened no real panel");
}

#[test]
fn a_projects_badge_is_t3s_monogram() {
    for (name, want) in [("postplan", "PN"), ("t3code", "T3"), ("harbor-api", "HA"), ("acme web", "AW"), ("fieldnotes", "FS"), ("x", "XX"), ("", "PR"), ("--", "PR")] {
        assert_eq!(draw::monogram(name), want, "{name:?}");
    }
}
