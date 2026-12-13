//! The Sidebar lab's option F, version 2 of the chosen direction (`sidebar_lab::option_f`): every place draws in every preset, light
//! and dark, wide and narrow; the rail switches places; Home's Now is the right six in the right order; a clowder's thread shows its
//! cat's face; headers, leads, folders and faces start at one x (Filipiuk); nothing runs out of the card; and nothing reaches the
//! daemon.

mod support;
use std::collections::HashMap;

use neko_app::sidebar_lab::option_f::{ICON_X, NOW_ROWS, now};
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
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.text).unwrap_or_default()
}

fn lab(rt: &Runtime<App>) -> &Lab {
    rt.state.lab.as_deref().expect("the lab is open")
}

/// What the real sidebar draws from: the daemon's records, as they were.
fn real(s: &App) -> String {
    format!("{:?}|{:?}|{:?}|{:?}|{:?}", s.tasks, s.workspaces, s.cats, s.open, s.folded)
}

/// A thread row's own key (`<prefix>t-12`), not one of its parts (`…-mark`, `…-title`).
fn row_id<'a>(k: &'a str, prefix: &str) -> Option<&'a str> {
    let id = k.strip_prefix(prefix)?;
    (id.starts_with("t-") && !id[2..].contains('-')).then_some(id)
}

const SCENES: [&str; 12] = [
    "sidebar-lab-f-home",
    "sidebar-lab-f-cats",
    "sidebar-lab-f-needs",
    "sidebar-lab-f-rounds",
    "sidebar-lab-f-briefing",
    "sidebar-lab-f-usage",
    "sidebar-lab-f-states",
    "sidebar-lab-f-empty",
    "sidebar-lab-f-empty-cats",
    "sidebar-lab-f-new",
    "sidebar-lab-f-extreme",
    "sidebar-lab-f-extreme-cats",
];

#[test]
fn every_place_draws_the_rail_and_the_card_light_and_dark_wide_and_narrow() {
    for name in SCENES {
        for dark in [false, true] {
            for size in [(1280.0, 800.0), (760.0, 560.0)] {
                let rt = runtime(size, dark, scene(name));
                for k in ["lab-f-rail", "lab-f-rail-home", "lab-f-rail-needs-you", "lab-f-rail-cats", "lab-f-rail-rounds", "lab-f-rail-briefing", "lab-f-rail-usage", "lab-f-rail-help", "lab-f-rail-settings", "lab-f-card", "lab-f-title"] {
                    assert!(has_key(&rt, k), "{name} {size:?} dark {dark}: {k}");
                }
                let r = rects(&rt);
                assert_eq!(r["lab-f-rail"][2], 56.0, "the rail is 56 points wide");
                assert!(!r.keys().any(|k| k.starts_with("lab-f-rail-") && (k.contains("cat:") || k.contains("project:"))), "the rail holds places only: no faces, no project tiles");
            }
        }
    }
}

#[test]
fn the_rail_switches_places() {
    let mut rt = runtime((1280.0, 800.0), false, scene("sidebar-lab-f-home"));
    assert_eq!(text_of(&rt, "lab-f-title"), "Home");
    assert!(has_key(&rt, "lab-f-now") && has_key(&rt, "lab-f-cards"));
    assert!(!rects(&rt).keys().any(|k| k.starts_with("lab-f-cat-")), "Home holds threads only, no cats");
    for (tile, title, shows) in [
        ("cats", "Cats", "lab-f-cats-working"),
        ("needs-you", "Needs you", "lab-f-waiting"),
        ("rounds", "Rounds", "lab-f-rounds"),
        ("briefing", "Briefing", "lab-f-briefing-line"),
        ("usage", "Usage", "lab-f-usage-five"),
        ("help", "Help", "lab-f-links-help-list"),
        ("settings", "Settings", "lab-f-links-settings-list"),
        ("home", "Home", "lab-f-now"),
    ] {
        click(&mut rt, &format!("lab-f-rail-{tile}"));
        assert_eq!(lab(&rt).rail, tile);
        assert_eq!(text_of(&rt, "lab-f-title"), title, "the card's header names the place");
        assert!(has_key(&rt, shows), "{title} draws {shows}");
    }
    // A place from another option (C's cat) is Home here.
    let rt = runtime((1280.0, 800.0), false, |s| {
        neko_app::sidebar_lab::option_f::scene(s, "home");
        s.lab.as_mut().unwrap().rail = "cat:miso".into();
    });
    assert_eq!(text_of(&rt, "lab-f-title"), "Home");
}

#[test]
fn now_is_the_top_six_working_and_waiting_first_then_the_newest() {
    for preset in ["home", "extreme"] {
        let rt = runtime((1280.0, 2400.0), false, scene(&format!("sidebar-lab-f-{preset}")));
        let l = lab(&rt);
        let want = now(l);
        assert_eq!(want.len(), NOW_ROWS);
        // The rule, from the data: every live thread (working or needs you) that is not shown is older than every live one shown,
        // and none at rest is shown while a live one is left out.
        let live = |t: &neko_app::sidebar_lab::LabThread| matches!(t.state, ThreadState::Working | ThreadState::NeedsYou);
        let all_live: Vec<_> = l.data.threads.iter().filter(|t| Lab::active(t) && live(t)).collect();
        let shown_live = want.iter().filter(|t| live(t)).count();
        assert_eq!(shown_live, all_live.len().min(NOW_ROWS), "{preset}: live threads fill Now first");
        let oldest_shown = want.iter().filter(|t| live(t)).map(|t| t.age_min).max().unwrap();
        assert!(all_live.iter().filter(|t| !want.iter().any(|w| w.id == t.id)).all(|t| t.age_min >= oldest_shown), "{preset}: the newest live ones");
        assert!(want.windows(2).all(|w| (!live(w[0]), w[0].age_min) <= (!live(w[1]), w[1].age_min)), "{preset}: in order");
        assert!(want.iter().all(|t| Lab::active(t)), "no snoozed or settled thread in Now");
        // Drawn top to bottom in that order.
        let r = rects(&rt);
        let mut drawn: Vec<(&str, f32)> = r.iter().filter_map(|(k, v)| row_id(k, "lab-f-now-").map(|id| (id, v[1]))).collect();
        drawn.sort_by(|a, b| a.1.total_cmp(&b.1));
        let ids: Vec<&str> = drawn.iter().map(|d| d.0).collect();
        let want_ids: Vec<&str> = want.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, want_ids, "{preset}: Now draws the six in order");
    }
    // With only threads at rest, Now is the most recent ones.
    let rt = runtime((1280.0, 800.0), false, |s| {
        neko_app::sidebar_lab::option_f::scene(s, "home");
        let l = s.lab.as_mut().unwrap();
        for th in &mut l.data.threads {
            if matches!(th.state, ThreadState::Working | ThreadState::NeedsYou) {
                th.state = ThreadState::Done;
            }
        }
    });
    let l = lab(&rt);
    let mut newest: Vec<_> = l.data.threads.iter().filter(|t| Lab::active(t)).map(|t| t.age_min).collect();
    newest.sort_unstable();
    assert_eq!(now(l).iter().map(|t| t.age_min).collect::<Vec<_>>(), newest[..NOW_ROWS].to_vec());
}

#[test]
fn a_clowder_thread_shows_its_cats_face_and_the_cats_place_shows_every_cat() {
    let rt = runtime((1280.0, 800.0), false, scene("sidebar-lab-f-home"));
    let l = lab(&rt);
    let r = rects(&rt);
    let rows = now(l);
    assert!(rows.iter().any(|t| t.cat.is_some()), "the power user's Now has a clowder thread");
    for th in rows {
        let face = format!("lab-f-now-{}-face", th.id);
        assert_eq!(r.contains_key(&face), th.cat.is_some(), "{}: a face exactly when it is in a clowder", th.id);
        if th.cat.is_some() {
            assert!((r[&face][2] - 14.0).abs() < 0.5, "the tiny face is 14 points");
            let word = r.get(&format!("lab-f-now-{}-project", th.id)).unwrap();
            assert!(r[&face][0] < word[0], "the face starts the line");
        }
    }
    let rt = runtime((1280.0, 1600.0), true, scene("sidebar-lab-f-cats"));
    let l = lab(&rt);
    let r = rects(&rt);
    for (ci, c) in l.data.cats.iter().enumerate() {
        let k = format!("lab-f-cat-{}-face-tile", c.id);
        assert!(r.contains_key(&k), "{}'s face", c.name);
        assert!((r[&k][2] - 24.0).abs() < 0.5, "a cat's face is 24 points");
        let live = matches!(l.cat_state(ci), ThreadState::NeedsYou | ThreadState::Failed | ThreadState::Working);
        let section = if live { "lab-f-cats-working-list" } else { "lab-f-cats-all-list" };
        let s = r[section];
        assert!(r[&format!("lab-f-cat-{}", c.id)][1] >= s[1] && r[&format!("lab-f-cat-{}", c.id)][1] < s[1] + s[3], "{} is under {section}", c.name);
        // A working cat's clowder is open at rest, without the face repeated on each row; a napping one's is folded.
        let nested: Vec<&String> = r.keys().filter(|k| row_id(k, &format!("lab-f-clowder-{}-", c.id)).is_some()).collect();
        assert_eq!(!nested.is_empty(), live && l.clowder(ci).any(Lab::active), "{}: its clowder open when it works", c.name);
        assert!(!r.keys().any(|k| k.starts_with(&format!("lab-f-clowder-{}-", c.id)) && k.ends_with("-face")), "no face repeated under its cat");
    }
    assert!(r.keys().any(|k| k.ends_with("-face-arc")), "a working cat's ring");
    assert!(r.keys().any(|k| k.ends_with("-face-dot")), "a waiting cat's dot");
    assert!(r.contains_key("lab-f-cat-miso-rounds"), "a cat's rounds as a quiet line");
    assert!(has_key(&rt, "lab-f-new-cat"), "New cat in the header");
    // A napping cat opens with a press, and its clowder shows.
    let napping = l.data.cats.iter().enumerate().find(|(ci, _)| l.cat_state(*ci) == ThreadState::Idle && l.clowder(*ci).any(Lab::active)).map(|(_, c)| c.id.clone()).unwrap();
    let mut rt = rt;
    click(&mut rt, &format!("lab-f-cat-{napping}"));
    assert!(rects(&rt).keys().any(|k| row_id(k, &format!("lab-f-clowder-{napping}-")).is_some()), "opened, its clowder shows");
}

#[test]
fn every_state_shows_and_a_row_has_one_accent_dot_at_most() {
    // Every card open past three, so each project's every active thread draws.
    let rt = runtime((1280.0, 6000.0), false, |s| {
        neko_app::sidebar_lab::option_f::scene(s, "home");
        let l = s.lab.as_mut().unwrap();
        for p in l.data.projects.iter().map(|p| p.id.clone()).collect::<Vec<_>>() {
            l.toggle_fold(&neko_app::sidebar_lab::option_f::more_key(&p));
        }
    });
    let r = rects(&rt);
    assert!(r.keys().any(|k| k.ends_with("-mark")), "status marks");
    assert!(r.keys().any(|k| k.ends_with("-unread")), "an unread dot");
    // An unread thread with nothing to say in its mark shows the blue dot; one that works or waits shows its mark alone.
    for th in lab(&rt).data.threads.iter().filter(|t| Lab::active(t) && t.unread) {
        let dot = r.contains_key(&format!("lab-{}-unread", th.id));
        let mark = r.contains_key(&format!("lab-{}-mark", th.id));
        assert!(dot != mark, "{}: exactly one accent ({:?})", th.id, th.state);
    }
    assert!(r.keys().any(|k| k.ends_with("-pr")), "a PR");
    assert!(r.keys().any(|k| k.ends_with("-kittens")), "kittens");
    assert!(r.contains_key("lab-f-snoozed") && r.contains_key("lab-f-settled"), "snoozed and settled counted in the quiet line");
    assert!(text_of(&rt, "lab-f-needs-count") == lab(&rt).count(ThreadState::NeedsYou).to_string(), "Needs you's amber count");
    assert!(r.contains_key("lab-f-cats-dot"), "the amber dot on Cats while a cat needs you");
    for k in r.keys().filter(|k| k.ends_with("-unread")) {
        let row = k.trim_end_matches("-unread");
        assert!(!r.contains_key(&format!("{row}-mark")), "{row}: one accent dot at most");
    }
    let l = lab(&rt);
    for st in [ThreadState::Working, ThreadState::NeedsYou] {
        assert!(now(l).iter().any(|t| t.state == st), "Now shows {st:?}");
    }
    let rt = runtime((1280.0, 1600.0), false, scene("sidebar-lab-f-needs"));
    let l = lab(&rt);
    let failed = l.data.threads.iter().find(|t| Lab::active(t) && t.state == ThreadState::Failed).unwrap();
    assert!(has_key(&rt, &format!("lab-f-failed-{}-mark", failed.id)), "a failed thread in Needs you");
    assert!(text_of(&rt, &format!("lab-f-failed-{}-word", failed.id)).len() > 6, "it says why");
}

#[test]
fn headers_leads_folders_and_faces_start_at_the_icons_x() {
    for dark in [false, true] {
        let rt = runtime((1280.0, 1600.0), dark, scene("sidebar-lab-f-home"));
        let r = rects(&rt);
        let x = r["lab-f-card"][0] + 8.0 + ICON_X;
        let near = |k: &str| (r[k][0] - x).abs() < 0.5;
        for k in ["lab-f-title", "lab-f-now-label", "lab-f-projects-label", "lab-f-project-acme-api-icon"] {
            assert!(near(k), "{k} starts at the icons' x ({} vs {x})", r[k][0]);
        }
        let leads: Vec<(&String, f32)> = r.iter().filter(|(k, _)| k.starts_with("lab-") && k.ends_with("-lead")).map(|(k, v)| (k, v[0])).collect();
        assert!(leads.len() > 6);
        assert!(leads.iter().all(|(_, l)| (l - x).abs() < 0.5), "every row's lead on that column: {leads:?}");
        // The pills reach further left than the icons, and the right edge mirrors the left.
        let row = r.iter().find(|(k, _)| row_id(k, "lab-f-now-").is_some()).map(|(_, v)| *v).unwrap();
        assert!((x - row[0] - 8.0).abs() < 0.5, "a row's pill starts 8 points left of its lead");
        let card = r["lab-f-card"];
        let inner_right = card[0] + card[2] - 8.0;
        let age = r.iter().find(|(k, _)| k.starts_with("lab-f-now-") && k.ends_with("-age")).map(|(_, v)| *v).unwrap();
        assert!((inner_right - (age[0] + age[2]) - ICON_X).abs() < 0.5, "the age ends as far from the right as the icons start from the left");
        let rt = runtime((1280.0, 1600.0), dark, scene("sidebar-lab-f-cats"));
        let r = rects(&rt);
        for k in ["lab-f-title", "lab-f-cats-working-label", "lab-f-cats-all-label", "lab-f-cat-miso-face-tile"] {
            assert!((r[k][0] - x).abs() < 0.5, "{k} starts at the icons' x ({} vs {x})", r[k][0]);
        }
        // A clowder's titles start at its cat's name.
        let name = r["lab-f-cat-miso-name"][0];
        let title = r.iter().find(|(k, _)| k.starts_with("lab-f-clowder-miso-") && k.ends_with("-title")).map(|(_, v)| v[0]).unwrap();
        assert!((name - title).abs() < 0.5, "clowder titles under the name ({title} vs {name})");
    }
}

#[test]
fn nothing_runs_out_of_the_card_and_extreme_stays_short() {
    for name in ["sidebar-lab-f-home", "sidebar-lab-f-cats", "sidebar-lab-f-needs", "sidebar-lab-f-briefing", "sidebar-lab-f-extreme", "sidebar-lab-f-extreme-cats", "sidebar-lab-f-rounds", "sidebar-lab-f-usage"] {
        let rt = runtime((760.0, 1600.0), false, scene(name));
        let r = rects(&rt);
        let card = r["lab-f-card"];
        let (left, right) = (card[0] + 8.0, card[0] + card[2] - 8.0);
        for e in rt.elements().into_iter().filter(|e| !e.exiting && e.text.is_some()) {
            let [x, _, w, _] = e.rect;
            if x >= left && x < right {
                assert!(x + w <= right + 0.5, "{name}: {:?} runs out of the card ({} > {right})", e.text, x + w);
            }
        }
    }
    let rt = runtime((1280.0, 1600.0), true, scene("sidebar-lab-f-extreme"));
    let l = lab(&rt);
    assert_eq!(l.data.threads.len(), 500);
    let rows = rects(&rt).into_keys().filter(|k| row_id(k, "lab-").is_some() || row_id(k, "lab-f-now-").is_some()).count();
    assert!(rows <= NOW_ROWS + 3 * l.data.projects.len(), "six in Now and three a card ({rows})");
}

#[test]
fn every_place_has_a_helpful_empty_state() {
    let mut rt = runtime((1280.0, 800.0), false, scene("sidebar-lab-f-empty"));
    for (tile, key) in [("home", "lab-f-empty-home"), ("cats", "lab-f-empty-cats"), ("needs-you", "lab-f-empty-needs"), ("rounds", "lab-f-empty-rounds"), ("briefing", "lab-f-empty-briefing"), ("usage", "lab-f-empty-usage")] {
        click(&mut rt, &format!("lab-f-rail-{tile}"));
        assert!(has_key(&rt, key), "{tile}: {key}");
    }
    click(&mut rt, "lab-f-rail-home");
    assert!(has_key(&rt, "lab-f-empty-new"), "Home's empty state offers New thread");
    assert!(!has_key(&rt, "lab-f-needs-badge") && !has_key(&rt, "lab-f-cats-dot"), "no badge when nothing waits");
    // A new person's one project: Now would repeat the card, so the card stands alone.
    let rt = runtime((1280.0, 800.0), false, scene("sidebar-lab-f-new"));
    assert!(!has_key(&rt, "lab-f-now") && has_key(&rt, "lab-f-project-acme-api"));
}

#[test]
fn rows_and_folds_change_only_the_lab_and_nothing_reaches_the_daemon() {
    let mut rt = runtime((1280.0, 1600.0), false, scene("sidebar-lab-f-home"));
    let before = real(&rt.state);
    let sent = rt.state.sends_tried.get();
    let id = now(lab(&rt))[0].id.clone();
    click(&mut rt, &format!("lab-f-now-{id}"));
    assert_eq!(lab(&rt).selected.as_deref(), Some(id.as_str()));
    assert!(rt.state.open.is_none(), "no real thread opened");
    click(&mut rt, "lab-f-more-acme-api");
    assert!(rects(&rt).into_keys().filter(|k| row_id(k, "lab-").is_some()).count() > 3 * lab(&rt).data.projects.len(), "and N more opens the card");
    click(&mut rt, "lab-f-project-acme-api-head");
    assert!(!has_key(&rt, "lab-f-project-acme-api-list"), "a card folds");
    for key in ["lab-f-search", "lab-f-new", "lab-f-snoozed", "lab-f-rail-cats", "lab-f-cat-miso", "lab-f-new-cat", "lab-f-rail-needs-you", "lab-f-rail-rounds", "lab-f-rail-briefing", "lab-f-rail-usage", "lab-f-rail-settings", "lab-f-link-settings:general", "lab-f-rail-help", "lab-f-rail-home"] {
        click(&mut rt, key);
    }
    assert_eq!(real(&rt.state), before, "the daemon's records are untouched");
    assert_eq!(rt.state.sends_tried.get(), sent, "nothing was sent");
    assert!(rt.state.asked.is_empty() && rt.state.effects.is_empty(), "no request waits, no effect is queued");
}

#[test]
fn option_fs_code_has_no_way_to_the_daemon() {
    let src = include_str!("../src/sidebar_lab/option_f.rs");
    for banned in ["Request", ".send(", ".conn", "Effect::", "neko_protocol::"] {
        assert!(!src.contains(banned), "option_f.rs must not reach the daemon or the store ({banned})");
    }
}
