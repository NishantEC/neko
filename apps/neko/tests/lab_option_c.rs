//! The Sidebar lab's option C, "Rail and panel" (`sidebar_lab::option_c`): every state draws, the rail picks the card's area, Hide
//! panel folds the card and a rail press brings it back (folded at first in a narrow window), a row selects in the lab only,
//! section headers start at the status marks' x (Filipiuk), the extreme preset stays short, and nothing reaches the daemon.

mod support;
use std::collections::HashMap;

use neko_app::sidebar_lab::{Lab, ThreadState};
use neko_app::state::App;
use rune::Runtime;
use support::scenes;

thread_local!(static NOW: std::cell::Cell<f64> = const { std::cell::Cell::new(1.0) });

/// Frames with the clock running, so the content's slide beside the card finishes (frames at one instant leave it where it began).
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
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.text).unwrap_or_default()
}

fn lab(rt: &Runtime<App>) -> &Lab {
    rt.state.lab.as_deref().expect("the lab is open")
}

/// What the real sidebar draws from: the daemon's records, as they were.
fn real(s: &App) -> String {
    format!("{:?}|{:?}|{:?}|{:?}|{:?}", s.tasks, s.workspaces, s.cats, s.open, s.folded)
}

const SCENES: [&str; 11] = ["sidebar-lab-c-home", "sidebar-lab-c-project", "sidebar-lab-c-cat", "sidebar-lab-c-needs", "sidebar-lab-c-briefing", "sidebar-lab-c-usage", "sidebar-lab-c-rest", "sidebar-lab-c-compact", "sidebar-lab-c-empty", "sidebar-lab-c-new", "sidebar-lab-c-extreme"];

#[test]
fn every_scene_draws_the_rail_light_and_dark_wide_and_narrow() {
    for name in SCENES {
        for dark in [false, true] {
            for size in [(1280.0, 800.0), (760.0, 560.0)] {
                let rt = runtime(size, dark, scene(name));
                assert!(has_key(&rt, "lab-c-rail") && has_key(&rt, "lab-c-rail-home") && has_key(&rt, "lab-c-rail-settings"), "{name} {size:?} dark {dark}: the rail");
                let wide = size.0 > 900.0;
                // Wide, the card shows unless compact; narrow it starts folded, and `compact` there means the person opened it.
                let card = wide != (name == "sidebar-lab-c-compact");
                assert_eq!(has_key(&rt, "lab-c-card"), card, "{name} {size:?}: the card shows when wide and not compact, and starts folded when narrow");
                let r = rects(&rt);
                assert_eq!(r["lab-c-rail"][2], 56.0, "the rail is 56 points wide");
            }
        }
    }
}

#[test]
fn the_power_user_shows_every_state() {
    let rt = runtime((1280.0, 800.0), false, scene("sidebar-lab-c-home"));
    let l = lab(&rt);
    let keys = rects(&rt);
    // Each state has a row with its mark at Home.
    for st in [ThreadState::Working, ThreadState::NeedsYou, ThreadState::Failed] {
        let th = l.data.threads.iter().find(|x| x.state == st && Lab::active(x)).unwrap();
        assert!(keys.contains_key(&format!("lab-{}-mark", th.id)), "a {st:?} row draws its mark");
    }
    for sec in ["working", "needs", "done", "rest"] {
        assert!(keys.contains_key(&format!("lab-c-sec-{sec}")), "the {sec} section");
    }
    assert!(keys.keys().any(|k| k.ends_with("-unread")), "an unread dot");
    assert!(keys.keys().any(|k| k.ends_with("-pr")), "a PR");
    assert!(keys.keys().any(|k| k.ends_with("-kittens")), "kittens");
    assert!(keys.keys().any(|k| k.starts_with("lab-t-") && k.ends_with("-project")), "Home names each row's project");
    assert_eq!(text_of(&rt, "lab-c-needs-count"), l.count(ThreadState::NeedsYou).to_string(), "Needs you's amber count");
    assert!(keys.contains_key("lab-c-usage-ring"), "the five-hour ring");
    for c in &l.data.cats {
        assert!(keys.contains_key(&format!("lab-c-rail-cat:{}", c.id)), "a face for {}", c.name);
    }
    // Snoozed · Settled starts folded; opened, its rows say so.
    assert!(!keys.keys().any(|k| k == "lab-c-list-rest"), "Snoozed · Settled is folded at rest");
    let rt = runtime((1280.0, 800.0), false, scene("sidebar-lab-c-rest"));
    assert!(has_key(&rt, "lab-c-list-rest"), "opened, it lists them");
}

#[test]
fn section_headers_start_at_the_marks_x() {
    for dark in [false, true] {
        let rt = runtime((1280.0, 800.0), dark, scene("sidebar-lab-c-project"));
        let r = rects(&rt);
        let marks: Vec<f32> = r.iter().filter(|(k, _)| k.starts_with("lab-t-") && k.ends_with("-mark")).map(|(_, v)| v[0]).collect();
        assert!(!marks.is_empty());
        let x = marks[0];
        assert!(marks.iter().all(|m| (m - x).abs() < 0.01), "every mark on one column: {marks:?}");
        for k in ["lab-c-sec-needs-label", "lab-c-sec-done-label", "lab-c-crumb-root"] {
            assert!((r[k][0] - x).abs() < 0.5, "{k} starts at the marks' x ({} vs {x})", r[k][0]);
        }
        let rt = runtime((1280.0, 800.0), dark, scene("sidebar-lab-c-cat"));
        let r = rects(&rt);
        assert!((r["lab-c-purpose-face"][0] - x).abs() < 0.5, "a cat's face starts there too");
    }
}

#[test]
fn the_rail_picks_the_cards_area() {
    let mut rt = runtime((1280.0, 800.0), false, scene("sidebar-lab-c-home"));
    assert_eq!(text_of(&rt, "lab-c-crumb-here"), "Home");
    click(&mut rt, "lab-c-rail-project:acme-api");
    assert_eq!(lab(&rt).rail, "project:acme-api");
    assert_eq!(text_of(&rt, "lab-c-crumb-here"), "acme-api");
    let l = lab(&rt);
    let mine: Vec<String> = l.threads_in(0).map(|x| format!("lab-{}", x.id)).collect();
    let shown: Vec<String> = rects(&rt).into_keys().filter(|k| k.starts_with("lab-t-") && !k[6..].contains('-')).collect();
    assert!(!shown.is_empty() && shown.iter().all(|k| mine.contains(k)), "only acme-api's threads");
    click(&mut rt, "lab-c-rail-cat:miso");
    assert_eq!(text_of(&rt, "lab-c-crumb-here"), "miso");
    assert!(text_of(&rt, "lab-c-purpose-words").contains("API"), "a cat's purpose line");
    click(&mut rt, "lab-c-rail-needs-you");
    assert_eq!(text_of(&rt, "lab-c-crumb-here"), "Needs you");
    assert!(has_key(&rt, "lab-c-sec-needs") && !has_key(&rt, "lab-c-sec-done"), "Needs you lists what waits, nothing else");
    for (tile, crumb) in [("briefing", "Briefing"), ("rounds", "Rounds"), ("usage", "Usage"), ("help", "Help"), ("settings", "Settings"), ("home", "Home")] {
        click(&mut rt, &format!("lab-c-rail-{tile}"));
        assert_eq!(text_of(&rt, "lab-c-crumb-here"), crumb);
    }
}

#[test]
fn hide_panel_folds_the_card_and_a_rail_press_opens_it() {
    let mut rt = runtime((1280.0, 800.0), false, scene("sidebar-lab-c-home"));
    click(&mut rt, "lab-c-fold");
    assert!(lab(&rt).compact && !has_key(&rt, "lab-c-card") && has_key(&rt, "lab-c-rail-home"), "the card folds away, the rail stays");
    click(&mut rt, "lab-c-rail-project:docs");
    assert!(has_key(&rt, "lab-c-card") && text_of(&rt, "lab-c-crumb-here") == "docs", "a rail press opens it on its area");
    click(&mut rt, "lab-c-rail-project:docs");
    assert!(!has_key(&rt, "lab-c-card"), "a press on the tile already shown folds it");
    // Narrow: folded at first; a rail press opens it, Hide panel folds it again.
    let mut rt = runtime((760.0, 560.0), false, scene("sidebar-lab-c-home"));
    assert!(!has_key(&rt, "lab-c-card"), "folded at 760");
    click(&mut rt, "lab-c-rail-needs-you");
    assert!(has_key(&rt, "lab-c-card"), "opened by the rail at 760");
    click(&mut rt, "lab-c-fold");
    assert!(!has_key(&rt, "lab-c-card"));
}

#[test]
fn a_row_selects_in_the_lab_only_and_long_sections_show_more() {
    let mut rt = runtime((1280.0, 800.0), false, scene("sidebar-lab-c-project"));
    let before = real(&rt.state);
    let id = lab(&rt).data.threads.iter().find(|x| x.project == 0 && x.state == ThreadState::NeedsYou).map(|x| x.id.clone()).unwrap();
    click(&mut rt, &format!("lab-{id}"));
    assert_eq!(lab(&rt).selected.as_deref(), Some(id.as_str()));
    assert!(rt.state.open.is_none(), "no real thread opened");
    click(&mut rt, "lab-c-sec-needs");
    assert!(!has_key(&rt, &format!("lab-{id}")), "a section folds");
    click(&mut rt, "lab-c-sec-needs");
    assert!(has_key(&rt, &format!("lab-{id}")), "and opens");
    assert_eq!(real(&rt.state), before);
    // Extreme at Home: each section shows twelve rows and "Show n more", so 500 threads stay quick to draw.
    let mut rt = runtime((1280.0, 1600.0), true, |s| {
        neko_app::sidebar_lab::option_c::scene(s, "extreme");
        s.lab.as_mut().unwrap().rail = "home".into();
    });
    let rows = |rt: &Runtime<App>| rects(rt).into_keys().filter(|k| k.starts_with("lab-t-") && !k[6..].contains('-')).count();
    let n = rows(&rt);
    assert!(n <= 3 * 12, "at most twelve rows a section at first ({n})");
    assert_eq!(lab(&rt).data.projects.len(), 20);
    assert!(rects(&rt).keys().filter(|k| k.starts_with("lab-c-rail-project:")).count() == 20, "twenty project tiles, the rail scrolls");
    click(&mut rt, "lab-c-sec-working");
    click(&mut rt, "lab-c-sec-needs");
    click(&mut rt, "lab-c-more-done");
    assert!(rows(&rt) > n, "Show more lists the rest");
}

#[test]
fn option_c_never_reaches_the_daemon() {
    let mut rt = runtime((1280.0, 800.0), false, scene("sidebar-lab-c-home"));
    let before = real(&rt.state);
    let sent = rt.state.sends_tried.get();
    for key in ["lab-c-rail-needs-you", "lab-c-rail-cat:mochi", "lab-c-rail-project:acme-api", "lab-c-sec-done", "lab-c-new", "lab-c-fold", "lab-c-rail-briefing", "lab-c-rail-usage", "lab-c-rail-settings", "lab-c-link-settings:general", "lab-c-rail-home"] {
        click(&mut rt, key);
    }
    assert_eq!(real(&rt.state), before, "the daemon's records are untouched");
    assert_eq!(rt.state.sends_tried.get(), sent, "nothing was sent");
    assert!(rt.state.asked.is_empty() && rt.state.effects.is_empty(), "no request waits, no effect is queued");
}
