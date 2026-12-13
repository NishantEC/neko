//! The Sidebar lab's option E, V1 (`sidebar_lab::option_e`): every place draws light and dark, wide and narrow, and with every
//! preset; the rail switches places; "All ›" jumps; Home's top six cats and threads are in the right order; every icon and header
//! starts at one x and every title at another (Filipiuk); a row carries one mark at most; nothing reaches the daemon.

mod support;
use std::collections::HashMap;

use neko_app::sidebar_lab::option_e::{self, Place};
use neko_app::sidebar_lab::{Lab, ThreadState};
use neko_app::state::App;
use rune::Runtime;
use support::scenes;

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
fn real(s: &App) -> String {
    format!("{:?}|{:?}|{:?}|{:?}|{:?}", s.tasks, s.workspaces, s.cats, s.open, s.folded)
}

const SCENES: [(&str, &str); 13] = [
    ("sidebar-lab-e-home", "Home"),
    ("sidebar-lab-e-cats", "Cats"),
    ("sidebar-lab-e-threads", "Threads"),
    ("sidebar-lab-e-needs", "Needs you"),
    ("sidebar-lab-e-rounds", "Rounds"),
    ("sidebar-lab-e-briefing", "Briefing"),
    ("sidebar-lab-e-usage", "Usage"),
    ("sidebar-lab-e-states", "Home"),
    ("sidebar-lab-e-empty", "Home"),
    ("sidebar-lab-e-empty-cats", "Cats"),
    ("sidebar-lab-e-new", "Home"),
    ("sidebar-lab-e-extreme", "Home"),
    ("sidebar-lab-e-extreme-cats", "Cats"),
];

const RAIL: [&str; 8] = ["home", "needs-you", "cats", "rounds", "briefing", "usage", "help", "settings"];

#[test]
fn every_place_draws_light_and_dark_wide_and_narrow() {
    for (name, title) in SCENES {
        for dark in [false, true] {
            for size in [(1280.0, 800.0), (760.0, 560.0)] {
                let rt = runtime(size, dark, scene(name));
                for tile in RAIL {
                    assert!(has_key(&rt, &format!("lab-e-rail-{tile}")), "{name} {size:?} dark {dark}: the rail's {tile}");
                }
                assert!(has_key(&rt, "lab-e-card"), "{name} {size:?}: the card");
                assert_eq!(text_of(&rt, "lab-e-title"), title, "{name}: the header names the place");
                let r = rects(&rt);
                assert_eq!(r["lab-e-rail"][2], option_e::RAIL, "the rail is 56 points wide");
                // Nothing in the rail but places: no faces, no project tiles.
                assert!(!r.keys().any(|k| k.starts_with("lab-e-rail-cat") && k != "lab-e-rail-cats" || k.starts_with("lab-e-rail-project")), "places only");
            }
        }
    }
}

#[test]
fn the_rail_switches_places_and_all_jumps() {
    let mut rt = runtime((1280.0, 800.0), false, scene("sidebar-lab-e-home"));
    let before = real(&rt.state);
    for (tile, title) in [("needs-you", "Needs you"), ("cats", "Cats"), ("rounds", "Rounds"), ("briefing", "Briefing"), ("usage", "Usage"), ("help", "Help"), ("settings", "Settings"), ("home", "Home")] {
        click(&mut rt, &format!("lab-e-rail-{tile}"));
        assert_eq!(lab(&rt).rail, tile);
        assert_eq!(text_of(&rt, "lab-e-title"), title);
    }
    // Needs you lists what waits and what could not go on; Rounds says it is empty.
    click(&mut rt, "lab-e-rail-needs-you");
    assert!(has_key(&rt, "lab-e-needs-list") && has_key(&rt, "lab-e-failed-list"));
    click(&mut rt, "lab-e-rail-rounds");
    assert!(has_key(&rt, "lab-e-empty-rounds"));
    // Home's "All ›": the Cats place, and every thread (a page of Home: the Home tile stays lit, a chevron goes back).
    click(&mut rt, "lab-e-rail-home");
    click(&mut rt, "lab-e-cats-all");
    assert_eq!(option_e::place(lab(&rt)), Place::Cats);
    assert_eq!(text_of(&rt, "lab-e-title"), "Cats");
    for c in &lab(&rt).data.cats {
        assert!(has_key(&rt, &format!("lab-e-cats-row-{}", c.id)), "every cat in the Cats place: {}", c.name);
    }
    click(&mut rt, "lab-e-rail-home");
    click(&mut rt, "lab-e-threads-all");
    assert_eq!(option_e::place(lab(&rt)), Place::Threads);
    assert_eq!(text_of(&rt, "lab-e-title"), "Threads");
    let active = lab(&rt).data.threads.iter().filter(|x| Lab::active(x)).count();
    let shown = rects(&rt).keys().filter(|k| k.starts_with("lab-t-") && !k[6..].contains('-')).count();
    assert_eq!(shown, active.min(30), "every open thread, thirty at first");
    click(&mut rt, "lab-e-back");
    assert_eq!(text_of(&rt, "lab-e-title"), "Home");
    assert_eq!(real(&rt.state), before, "the real data is untouched");
}

#[test]
fn homes_top_six_are_in_order() {
    for preset in ["sidebar-lab-e-home", "sidebar-lab-e-extreme"] {
        let rt = runtime((1280.0, 2400.0), false, scene(preset));
        let l = lab(&rt);
        let r = rects(&rt);
        // Threads: needs you first, then working, then the rest; each newest first; never snoozed or settled.
        let top = option_e::top_threads(l);
        assert_eq!(top.len(), 6.min(l.data.threads.iter().filter(|x| Lab::active(x)).count()));
        let rank = |s: ThreadState| match s {
            ThreadState::NeedsYou => 0,
            ThreadState::Working => 1,
            _ => 2,
        };
        assert!(top.windows(2).all(|w| (rank(w[0].state), w[0].age_min) <= (rank(w[1].state), w[1].age_min)), "{preset}: ordered");
        let needs = l.data.threads.iter().filter(|x| Lab::active(x) && x.state == ThreadState::NeedsYou).count();
        assert!(top.iter().take(needs.min(6)).all(|x| x.state == ThreadState::NeedsYou), "{preset}: what needs you leads");
        let mut drawn: Vec<(f32, String)> = r.iter().filter(|(k, _)| k.starts_with("lab-e-top-t-") && !k["lab-e-top-t-".len()..].contains('-')).map(|(k, v)| (v[1], k["lab-e-top-".len()..].to_owned())).collect();
        drawn.sort_by(|a, b| a.0.total_cmp(&b.0));
        let drawn: Vec<String> = drawn.into_iter().map(|x| x.1).collect();
        assert_eq!(drawn, top.iter().map(|x| x.id.clone()).collect::<Vec<_>>(), "{preset}: drawn in that order");
        // Cats: the busy ones first (needs you, working, could not go on), then the most recent; six at most.
        let cats = option_e::top_cats(l);
        assert_eq!(cats.len(), l.data.cats.len().min(6));
        let crank = |c: usize| match l.cat_state(c) {
            ThreadState::NeedsYou => 0,
            ThreadState::Working => 1,
            ThreadState::Failed => 2,
            _ => 3,
        };
        let newest = |c: usize| l.clowder(c).map(|x| x.age_min).min().unwrap_or(u32::MAX);
        assert!(cats.windows(2).all(|w| (crank(w[0]), newest(w[0])) <= (crank(w[1]), newest(w[1]))), "{preset}: cats ordered");
        let mut drawn: Vec<(f32, String)> = l.data.cats.iter().filter_map(|c| r.get(&format!("lab-e-cat-{}", c.id)).map(|v| (v[1], c.id.clone()))).collect();
        drawn.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!(drawn.into_iter().map(|x| x.1).collect::<Vec<_>>(), cats.iter().map(|&c| l.data.cats[c].id.clone()).collect::<Vec<_>>(), "{preset}: cats drawn in order");
    }
    // Extreme has eight cats: six on Home, all eight in the Cats place, napping ones last.
    let rt = runtime((1280.0, 2400.0), false, scene("sidebar-lab-e-extreme-cats"));
    let l = lab(&rt);
    let r = rects(&rt);
    assert_eq!(l.data.cats.len(), 8);
    let order = option_e::cats_in_order(l);
    let ys: Vec<f32> = order.iter().map(|&c| r[&format!("lab-e-cats-row-{}", l.data.cats[c].id)][1]).collect();
    assert!(ys.windows(2).all(|w| w[0] < w[1]), "the Cats place keeps the order");
    let first_nap = order.iter().position(|&c| l.cat_state(c) == ThreadState::Idle).unwrap_or(order.len());
    assert!(order[first_nap..].iter().all(|&c| l.cat_state(c) == ThreadState::Idle), "napping cats last");
}

#[test]
fn icons_and_headers_share_one_x_and_titles_another() {
    for dark in [false, true] {
        let rt = runtime((1280.0, 2400.0), dark, scene("sidebar-lab-e-home"));
        let r = rects(&rt);
        let card = r["lab-e-card"][0] + neko_app::sidebar::INSET;
        let x = card + option_e::ICON_X;
        let tx = card + option_e::TEXT_X;
        let near = |k: &str, want: f32| assert!((r[k][0] - want).abs() < 0.5, "{k} at {} (want {want})", r[k][0]);
        for k in ["lab-e-title", "lab-e-sec-cats-label", "lab-e-sec-threads-label", "lab-e-sec-projects-label", "lab-e-rest-icon"] {
            near(k, x);
        }
        let l = lab(&rt);
        for c in option_e::top_cats(l) {
            let id = &l.data.cats[c].id;
            near(&format!("lab-e-cat-{id}-face"), x);
            near(&format!("lab-e-cat-{id}-name"), tx);
        }
        for th in option_e::top_threads(l) {
            near(&format!("lab-e-top-{}-lead", th.id), x);
            near(&format!("lab-e-top-{}-title", th.id), tx);
        }
        for p in &l.data.projects {
            near(&format!("lab-e-project-{}-icon", p.id), x);
            near(&format!("lab-e-project-{}-name", p.id), tx);
        }
        for th in l.data.threads.iter().filter(|x| r.contains_key(&format!("lab-e-p-{}-title", x.id))) {
            near(&format!("lab-e-p-{}-lead", th.id), x);
            near(&format!("lab-e-p-{}-title", th.id), tx);
        }
        // The card's inner padding is the same both sides: the ages end where the names begin, mirrored.
        let right = r["lab-e-card"][0] + r["lab-e-card"][2] - neko_app::sidebar::INSET;
        for th in option_e::top_threads(l) {
            let a = r[&format!("lab-e-top-{}-age", th.id)];
            assert!(((right - (a[0] + a[2])) - option_e::ICON_X).abs() < 0.5, "an age ends {} from the card's right", right - (a[0] + a[2]));
        }
    }
}

#[test]
fn a_row_carries_one_mark_and_every_state_shows() {
    let rt = runtime((1280.0, 3200.0), false, |s| {
        option_e::scene(s, "states");
        let l = s.lab.as_mut().unwrap();
        let ids: Vec<String> = l.data.projects.iter().map(|p| option_e::more_key(&p.id)).collect();
        l.flipped.extend(ids);
        // The second project was folded by the scene; open it again.
        let k = option_e::project_key(&l.data.projects[1].id.clone());
        l.toggle_fold(&k);
    });
    let r = rects(&rt);
    let l = lab(&rt);
    let rows: Vec<&String> = r.keys().filter(|k| k.ends_with("-lead") && (k.starts_with("lab-e-top-") || k.starts_with("lab-e-p-"))).collect();
    assert!(!rows.is_empty());
    for lead in rows {
        let base = lead.trim_end_matches("-lead");
        assert!(!(r.contains_key(&format!("{base}-mark")) && r.contains_key(&format!("{base}-unread"))), "{base}: one mark a row");
    }
    for st in [ThreadState::Working, ThreadState::NeedsYou, ThreadState::Failed] {
        let th = l.data.threads.iter().find(|x| x.state == st && Lab::active(x)).unwrap();
        assert!(r.contains_key(&format!("lab-e-p-{}-mark", th.id)), "a {st:?} row draws its mark");
    }
    assert!(r.keys().any(|k| k.ends_with("-unread")), "an unread dot");
    assert!(r.keys().any(|k| k.ends_with("-pr")), "a PR");
    assert!(r.keys().any(|k| k.ends_with("-kittens")), "kittens");
    assert!(r.keys().any(|k| k.starts_with("lab-e-rest-t-")), "the snoozed and settled list is open");
    assert!(r.keys().any(|k| k.starts_with("lab-e-cat-") && k.ends_with("-dot")), "a cat that needs you has its dot");
    assert!(r.keys().any(|k| k.starts_with("lab-e-cat-") && k.ends_with("-arc")), "a working cat's ring");
    assert_eq!(text_of(&rt, "lab-e-needs-count"), l.count(ThreadState::NeedsYou).to_string(), "the rail's amber count");
    let words = text_of(&rt, "lab-e-rest-words");
    assert!(words.contains("snoozed") && words.contains("settled"), "the quiet line: {words}");
}

#[test]
fn cards_fold_and_show_more_and_a_row_selects_in_the_lab_only() {
    let mut rt = runtime((1280.0, 2400.0), false, scene("sidebar-lab-e-home"));
    let before = real(&rt.state);
    let p = lab(&rt).data.projects[0].id.clone();
    let shown = |rt: &Runtime<App>| rects(rt).keys().filter(|k| k.starts_with("lab-e-p-t-") && k.ends_with("-title")).count();
    let n = shown(&rt);
    assert_eq!(n, 8 * option_e::CARD_ROWS, "three threads a card");
    click(&mut rt, &format!("lab-e-more-{p}"));
    assert!(shown(&rt) > n, "and N more opens the card");
    click(&mut rt, &format!("lab-e-project-{p}"));
    assert!(!has_key(&rt, &format!("lab-e-project-{p}-list")), "the chevron folds it");
    let id = option_e::top_threads(lab(&rt))[0].id.clone();
    click(&mut rt, &format!("lab-e-top-{id}"));
    assert_eq!(lab(&rt).selected.as_deref(), Some(id.as_str()));
    click(&mut rt, "lab-e-rest");
    assert!(has_key(&rt, "lab-e-rest-list"), "the quiet line lists what is snoozed and settled");
    assert!(rt.state.open.is_none(), "no real thread opened");
    assert_eq!(real(&rt.state), before, "the daemon's records are untouched");
    assert_eq!(rt.state.sends_tried.get(), 0, "nothing was sent");
    assert!(rt.state.asked.is_empty() && rt.state.effects.is_empty(), "no request waits, no effect is queued");
}

#[test]
fn empty_gives_helpful_empty_states() {
    let mut rt = runtime((1280.0, 800.0), false, scene("sidebar-lab-e-empty"));
    for k in ["lab-e-new-cat-row", "lab-e-no-threads", "lab-e-add-project"] {
        assert!(has_key(&rt, k), "Home with nothing: {k}");
    }
    assert!(!has_key(&rt, "lab-e-needs-badge"), "no count when nothing waits");
    for (tile, empty) in [("cats", "lab-e-empty-cats"), ("needs-you", "lab-e-empty-needs"), ("rounds", "lab-e-empty-rounds"), ("briefing", "lab-e-empty-briefing"), ("usage", "lab-e-empty-usage")] {
        click(&mut rt, &format!("lab-e-rail-{tile}"));
        assert!(has_key(&rt, empty), "{tile} says what goes there");
    }
    click(&mut rt, "lab-e-rail-cats");
    click(&mut rt, "lab-e-empty-new-cat");
    assert_eq!(lab(&rt).selected.as_deref(), Some("new-cat"));
}

#[test]
fn option_e_has_no_way_to_the_daemon() {
    let src = include_str!("../src/sidebar_lab/option_e.rs");
    for banned in ["Request", ".send(", ".conn", "Effect::", "neko_protocol::"] {
        assert!(!src.contains(banned), "option_e.rs must not reach the daemon or the store ({banned})");
    }
}
