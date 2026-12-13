//! Option D of the Sidebar lab, inbox by state (`sidebar_lab::option_d`): every state draws, the filter and the folds work, a press
//! selects in the lab only, Filipiuk's alignment holds, 500 threads stay a bounded tree, and nothing reaches the daemon.

mod support;
use neko_app::sidebar_lab::option_d::{self, Sec};
use neko_app::sidebar_lab::{Lab, Preset};
use neko_app::state::App;
use rune::Runtime;
use support::{SIZES, runtime, scenes};

thread_local!(static NOW: std::cell::Cell<f64> = const { std::cell::Cell::new(1.0) });

/// A press, then frames with the clock moving, so folds and transitions finish.
fn click(rt: &mut Runtime<App>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..6 {
        let t = NOW.with(|n| {
            n.set(n.get() + 0.25);
            n.get()
        });
        rt.frame(t);
    }
}

fn scene(name: &str) -> fn(&mut App) {
    scenes().iter().find(|s| s.0 == name).unwrap_or_else(|| panic!("no scene {name}")).1
}

fn has(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key))
}

fn rect(rt: &Runtime<App>, key: &str) -> [f32; 4] {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no element keyed {key}")).rect
}

/// The thread rows drawn, by thread id.
fn rows(rt: &Runtime<App>) -> Vec<String> {
    let lab = rt.state.lab.as_ref().unwrap();
    let ids: std::collections::HashSet<String> = lab.data.threads.iter().map(|t| format!("lab-{}", t.id)).collect();
    rt.elements().into_iter().filter_map(|e| e.key.filter(|k| ids.contains(k))).map(|k| k.trim_start_matches("lab-").to_owned()).collect()
}

fn lab(rt: &Runtime<App>) -> &Lab {
    rt.state.lab.as_deref().unwrap()
}

const SCENES: [&str; 8] = ["sidebar-lab-d-power", "sidebar-lab-d-empty", "sidebar-lab-d-new", "sidebar-lab-d-extreme", "sidebar-lab-d-project", "sidebar-lab-d-cats", "sidebar-lab-d-open", "sidebar-lab-d-focus"];

#[test]
fn every_state_draws_in_light_and_dark_at_both_sizes() {
    for name in SCENES {
        for size in [SIZES[0], (1280.0, 800.0), SIZES[1]] {
            for dark in [false, true] {
                let rt = runtime(size, dark, scene(name));
                for key in ["lab-sidebar", "lab-band", "lab-d-new", "lab-d-usage", "lab-d-usage-resets", "lab-d-settings"] {
                    assert!(has(&rt, key), "{name} {size:?} dark {dark}: {key} is drawn");
                }
                assert_eq!(rt.state.sends_tried.get(), 0, "{name}: nothing was sent");
            }
        }
    }
    // The empty preset is the calm line, no sections and no filter.
    let rt = runtime((1280.0, 800.0), false, scene("sidebar-lab-d-empty"));
    assert!(has(&rt, "lab-d-calm") && !has(&rt, "lab-d-chips") && !has(&rt, &Sec::Needs.key()));
    // A new user's one project: no filter (it could not narrow anything), Working shows, Failed does not.
    let rt = runtime((1280.0, 800.0), false, scene("sidebar-lab-d-new"));
    assert!(!has(&rt, "lab-d-chips") && has(&rt, &Sec::Working.key()) && !has(&rt, &Sec::Failed.key()));
    assert!(has(&rt, "lab-d-needs-none"), "nothing needs a new user: Needs you says so");
    // The power user: every section, Failed in it, Snoozed and Settled folded at the bottom.
    let rt = runtime((1280.0, 2600.0), false, scene("sidebar-lab-d-power"));
    for sec in Sec::ALL {
        assert!(has(&rt, &sec.key()), "{sec:?} is there");
    }
    let order: Vec<f32> = Sec::ALL.iter().map(|s| rect(&rt, &s.key())[1]).collect();
    assert!(order.windows(2).all(|w| w[0] < w[1]), "the sections in their order: {order:?}");
}

#[test]
fn needs_you_rows_say_what_is_needed_and_failed_rows_why() {
    assert_eq!(option_d::need_words("Run npm test"), "Allow npm test");
    assert_eq!(option_d::need_words("Edit 3 files in src/auth"), "Allow 3 edits");
    assert_eq!(option_d::need_words("Answer: which region?"), "Answer 1 question");
    assert_eq!(option_d::fail_words("The tests failed 3 times."), "Tests failed 3×");
    let rt = runtime((1280.0, 800.0), false, scene("sidebar-lab-d-power"));
    let texts: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
    let l = lab(&rt);
    for th in l.data.threads.iter().filter(|t| option_d::section_of(t) == Sec::Needs) {
        let w = option_d::need_words(&th.line);
        assert!(texts.contains(&w), "the row says {w:?}");
    }
}

#[test]
fn sections_hold_every_thread_once_newest_first() {
    for p in Preset::ALL {
        let l = Lab::new(p);
        let secs = option_d::sections(&l);
        assert_eq!(secs.iter().map(|(_, v)| v.len()).sum::<usize>(), l.data.threads.len(), "{p:?}");
        for (s, v) in &secs {
            assert!(v.windows(2).all(|w| w[0].age_min <= w[1].age_min), "{p:?} {s:?} newest first");
            assert!(v.iter().all(|t| option_d::section_of(t) == *s));
        }
    }
}

#[test]
fn filipiuk_header_words_start_at_the_icons_x_and_the_pill_runs_left_past_them() {
    for dark in [false, true] {
        let rt = runtime((1280.0, 800.0), dark, scene("sidebar-lab-d-power"));
        let l = lab(&rt);
        let first = option_d::sections(l).into_iter().find(|(s, _)| *s == Sec::Needs).unwrap().1[0].id.clone();
        let words = rect(&rt, &format!("{}-words", Sec::Needs.key()))[0];
        let working = rect(&rt, &format!("{}-words", Sec::Working.key()))[0];
        let lead = rect(&rt, &format!("lab-{first}-lead"))[0];
        let pill = rect(&rt, &format!("lab-{first}"))[0];
        let new = rect(&rt, "lab-d-new")[0];
        let usage = rect(&rt, "lab-d-usage")[0];
        let all = rect(&rt, "lab-d-chip-all")[0];
        assert!((words - lead).abs() < 0.5, "the header's words ({words}) start at the row's lead ({lead})");
        assert!((words - working).abs() < 0.5, "every header starts at one x");
        assert!(pill < words - 4.0, "the row's pill ({pill}) runs left past the header ({words})");
        assert!((pill - new).abs() < 0.5 && (pill - usage).abs() < 0.5 && (pill - all).abs() < 0.5, "pills, chips and the card share one left edge");
        // The counts end where the ages do.
        let count = rect(&rt, &format!("{}-count", Sec::Working.key()));
        let age = rect(&rt, &format!("lab-{first}-age"));
        assert!((count[0] + count[2] - (age[0] + age[2])).abs() < 0.5, "counts and ages end on one edge");
    }
}

#[test]
fn the_filter_chips_narrow_the_sections() {
    let mut rt = runtime((1280.0, 2600.0), false, scene("sidebar-lab-d-power"));
    let total = rows(&rt).len();
    let p = lab(&rt).data.projects[1].clone();
    click(&mut rt, &format!("lab-d-chip-{}", p.id));
    assert_eq!(lab(&rt).filter, format!("project:{}", p.id));
    let shown = rows(&rt);
    assert!(!shown.is_empty() && shown.len() < total);
    let l = lab(&rt);
    let pi = l.data.projects.iter().position(|x| x.id == p.id).unwrap();
    assert!(shown.iter().all(|id| l.data.threads.iter().find(|t| &t.id == id).unwrap().project == pi), "only that project's threads");
    click(&mut rt, "lab-d-chip-cats");
    let l = lab(&rt);
    let shown = rows(&rt);
    assert!(!shown.is_empty() && shown.iter().all(|id| l.data.threads.iter().find(|t| &t.id == id).unwrap().cat.is_some()), "only clowder threads");
    click(&mut rt, "lab-d-chip-all");
    assert_eq!(lab(&rt).filter, "all");
    assert_eq!(rows(&rt).len(), total);
    assert_eq!(rt.state.sends_tried.get(), 0);
}

#[test]
fn folds_open_and_shut_and_long_sections_show_more() {
    let mut rt = runtime((1280.0, 2600.0), false, scene("sidebar-lab-d-power"));
    let needs: Vec<String> = option_d::sections(lab(&rt)).into_iter().find(|(s, _)| *s == Sec::Needs).unwrap().1.iter().map(|t| t.id.clone()).collect();
    assert!(has(&rt, &format!("lab-{}", needs[0])), "Needs you is open at rest");
    click(&mut rt, &Sec::Needs.key());
    assert!(!has(&rt, &format!("lab-{}", needs[0])), "pressing its header folds it");
    click(&mut rt, &Sec::Needs.key());
    assert!(has(&rt, &format!("lab-{}", needs[0])));
    // Snoozed is folded at rest; opened, each row says when it wakes.
    let snoozed = option_d::sections(lab(&rt)).into_iter().find(|(s, _)| *s == Sec::Snoozed).unwrap().1.iter().map(|t| (t.id.clone(), t.snoozed.clone().unwrap())).collect::<Vec<_>>();
    assert!(!has(&rt, &format!("lab-{}", snoozed[0].0)));
    click(&mut rt, &Sec::Snoozed.key());
    assert!(has(&rt, &format!("lab-{}", snoozed[0].0)));
    let texts: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
    assert!(snoozed.iter().all(|(_, w)| texts.contains(w)), "each snoozed row shows its wake time");
    // Done today keeps to ten, then "Show N more".
    let today = option_d::sections(lab(&rt)).into_iter().find(|(s, _)| *s == Sec::Today).unwrap().1.len();
    assert!(today > option_d::TODAY_CAP + 1);
    let more = "lab-d-today-more";
    assert!(has(&rt, more));
    let before = rows(&rt).len();
    click(&mut rt, more);
    assert_eq!(rows(&rt).len(), before + today - option_d::TODAY_CAP);
    assert_eq!(rt.state.sends_tried.get(), 0);
}

#[test]
fn extreme_stays_a_bounded_tree_and_earlier_is_folded_and_capped() {
    let mut rt = runtime((1280.0, 4000.0), false, scene("sidebar-lab-d-extreme"));
    let secs = option_d::sections(lab(&rt));
    let earlier = secs.iter().find(|(s, _)| *s == Sec::Earlier).unwrap().1.len();
    assert!(earlier > option_d::CAP, "extreme has a long Earlier: {earlier}");
    let drawn = rows(&rt).len();
    let cap: usize = secs.iter().filter(|(s, _)| matches!(s, Sec::Needs | Sec::Working | Sec::Failed | Sec::Today)).map(|(s, v)| v.len().min(s.cap() + 1)).sum();
    assert!(drawn <= cap, "only the open sections' first rows are drawn: {drawn} of {}", lab(&rt).data.threads.len());
    click(&mut rt, &Sec::Earlier.key());
    let key = "lab-d-earlier-more";
    let words = rt.elements().into_iter().find_map(|e| e.text.filter(|t| t.starts_with("Show ") && t.ends_with(" more") && t.contains(&(earlier - option_d::CAP).to_string())));
    assert!(has(&rt, key) && words.is_some(), "Earlier opens to {} rows and \"Show {} more\"", option_d::CAP, earlier - option_d::CAP);
    let t0 = std::time::Instant::now();
    for _ in 0..10 {
        rt.update(|s, _| {
            if let Some(l) = s.lab.as_mut() {
                l.seed = l.seed.wrapping_add(0);
            }
        });
        rt.frame(0.0);
    }
    let per = t0.elapsed().as_secs_f64() * 100.0;
    assert!(per < 250.0, "a frame of 500 threads takes {per:.1} ms (debug build)");
}

#[test]
fn a_press_selects_in_the_lab_only() {
    let mut rt = runtime((1280.0, 2600.0), false, scene("sidebar-lab-d-power"));
    let id = option_d::sections(lab(&rt)).into_iter().find(|(s, _)| *s == Sec::Working).unwrap().1[0].id.clone();
    click(&mut rt, &format!("lab-{id}"));
    assert_eq!(lab(&rt).selected.as_deref(), Some(id.as_str()));
    click(&mut rt, "lab-d-settings");
    assert_eq!(lab(&rt).selected.as_deref(), Some("settings"));
    click(&mut rt, "lab-d-new");
    assert_eq!(lab(&rt).selected.as_deref(), Some("new-thread"));
    assert!(rt.state.open.is_none() && !rt.state.settings_open, "no real thread or page opened");
    assert_eq!(rt.state.sends_tried.get(), 0, "nothing was sent");
    assert!(rt.state.asked.is_empty() && rt.state.effects.is_empty());
}

#[test]
fn rows_and_headers_are_keyboard_stops_with_names() {
    let rt = runtime((1280.0, 800.0), false, scene("sidebar-lab-d-focus"));
    let nodes = support::nodes(&rt.accessibility_json());
    let named = |role: &str, name: &str| nodes.iter().any(|(_, n)| support::str_of(n, "role").contains(role) && support::str_of(n, "name") == name);
    assert!(named("button", "Needs you") && named("button", "Working"), "headers are buttons named by their section");
    let l = lab(&rt);
    let th = option_d::sections(l).into_iter().find(|(s, _)| *s == Sec::Working).unwrap().1[0];
    assert!(named("option", &th.title), "a row is an option named by its title");
    assert!(named("radio", "All"), "the filter chips are radios");
}
