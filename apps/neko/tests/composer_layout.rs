//! The composer's layout: no two of its controls overlap, in any state, at any width the window can have
//! (docs/knowledge/composer.md, "Layout"). The audit of 2026-11-30 saw the key hints and the Steer mode drawn over the chips; the hints are now the mode's tooltip.

mod support;
use neko_app::state::App;
use rune::Runtime;
use support::*;

fn scene(name: &str) -> fn(&mut App) {
    scenes().iter().find(|s| s.0 == name).unwrap_or_else(|| panic!("no scene {name}")).1
}

/// How far the pill covers the drawer's bottom edge, by design (the drawer is tucked behind it).
const DRAWER_UNDER: f32 = 24.0;

/// Every control of the composer that is on screen: the `+`, the text, the model chip, the context ring, the send mode, Send/Stop, the
/// tray's place and chips, and the drawer (the part the pill does not cover) and the bar above the box.
fn controls(rt: &Runtime<App>) -> Vec<(String, [f32; 4])> {
    let keys = ["reply-attach", "reply-input", "chip-model", "chip-effort", "chip-recipe", "chip-access", "composer-place", "ctx", "send-mode", "reply-submit", "composer-drawer", "activity-bar"];
    rt.elements()
        .into_iter()
        .filter(|e| e.opacity > 0.0 && e.rect[2] > 0.0 && e.rect[3] > 0.0)
        .filter_map(|e| {
            let k = e.key.filter(|k| keys.contains(&k.as_str()))?;
            let mut r = e.rect;
            if k == "composer-drawer" {
                r[3] -= DRAWER_UNDER;
            }
            Some((k, r))
        })
        .collect()
}

fn rect_of(rt: &Runtime<App>, key: &str) -> Option<[f32; 4]> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).map(|e| e.rect)
}

fn overlaps(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0] + 0.5 < b[0] + b[2] && b[0] + 0.5 < a[0] + a[2] && a[1] + 0.5 < b[1] + b[3] && b[1] + 0.5 < a[1] + a[3]
}

fn none_overlap(what: &str, found: &[(String, [f32; 4])]) {
    for (i, (ka, a)) in found.iter().enumerate() {
        for (kb, b) in &found[i + 1..] {
            assert!(!overlaps(*a, *b), "{what}: {ka} {a:?} overlaps {kb} {b:?}");
        }
    }
}

#[test]
fn no_two_composer_controls_overlap_idle_typing_working_or_waiting_at_any_width() {
    let states = ["composer-idle", "composer-typing", "composer-working", "task-needs-you", "task-needs-you-typing", "chips-chosen", "composer-queued"];
    for name in states {
        for size in [(1280.0, 800.0), (1100.0, 700.0), (760.0, 560.0)] {
            let rt = runtime(size, false, scene(name));
            let found = controls(&rt);
            assert!(found.iter().any(|(k, _)| k == "chip-model" || k == "reply-input"), "{name} at {size:?}: the composer is on screen: {found:?}");
            none_overlap(&format!("{name} at {size:?}"), &found);
        }
    }
}

#[test]
fn the_widest_labels_with_words_typed_fit_in_the_smallest_window() {
    for size in [(760.0, 560.0), (1280.0, 800.0)] {
        let mut rt = runtime(size, false, |s: &mut App| {
            (scene("composer-typing"))(s);
            s.runtimes = Some(neko_app::scenes::agents(true, neko_protocol::PermissionMode::Follow));
            let id = s.open.clone().unwrap();
            if let Some(t) = s.tasks.iter_mut().find(|t| t.id == id) {
                t.choices.model = Some("sonnet".into());
                t.choices.effort = Some(neko_protocol::Effort::Medium);
                t.choices.access = Some(neko_protocol::PermissionMode::Ask);
            }
        });
        settle(&mut rt);
        let found = controls(&rt);
        for k in ["reply-attach", "chip-model", "send-mode", "reply-submit"] {
            assert!(found.iter().any(|(n, _)| n == k), "{k} is shown at {size:?}: {found:?}");
        }
        none_overlap(&format!("everything chosen, words typed, at {size:?}"), &found);
    }
}

#[test]
fn nothing_overlaps_in_the_frames_after_words_are_sent() {
    let mut rt = runtime((1280.0, 800.0), false, |s: &mut App| {
        (scene("composer-typing"))(s);
        s.runtimes = Some(neko_app::scenes::agents(true, neko_protocol::PermissionMode::Ask));
    });
    settle(&mut rt);
    rt.update(|s, _| {
        let id = s.open.clone().unwrap();
        s.replies.insert(id, rune::TextEdit::new(""));
    });
    for n in 0..12 {
        rt.frame(0.03);
        let found = controls(&rt);
        none_overlap(&format!("frame {n} after the words were sent"), &found);
    }
}

/// A thread before its first run with everything chosen as wide as they get, words typed, the pane open or closed.
fn widest_closed(s: &mut App) {
    widest(s, false);
}

fn widest_open(s: &mut App) {
    widest(s, true);
}

fn widest(s: &mut App, pane: bool) {
    {
        (scene("composer-typing"))(s);
        s.runtimes = Some(neko_app::scenes::agents(true, neko_protocol::PermissionMode::Follow));
        let id = s.open.clone().unwrap();
        if let Some(t) = s.tasks.iter_mut().find(|t| t.id == id) {
            t.choices.model = Some("sonnet".into());
            t.choices.effort = Some(neko_protocol::Effort::Medium);
            t.choices.access = Some(neko_protocol::PermissionMode::Ask);
            t.choices.recipe = Some(neko_protocol::recipes::Recipe::PlanBuildReview);
        }
        if pane {
            if let Some(root) = s.pane_root() {
                s.pane.choice = Some(true);
                s.pane.tab.insert(root, neko_app::pane::Tab::Overview);
            }
        }
    }
}

#[test]
fn no_control_is_ever_cut_off_with_everything_chosen_the_pane_open_or_closed_at_760_1024_and_1280() {
    for pane in [false, true] {
        for size in [(760.0, 560.0), (1024.0, 700.0), (1280.0, 800.0)] {
            let rt = runtime(size, false, if pane { widest_open } else { widest_closed });
            let found = controls(&rt);
            let what = format!("everything chosen, pane {}, at {size:?}", if pane { "open" } else { "closed" });
            for k in ["reply-attach", "chip-model", "chip-recipe", "chip-access", "reply-submit"] {
                assert!(found.iter().any(|(n, _)| n == k), "{k} is shown ({what}): {found:?}");
            }
            none_overlap(&what, &found);
            // Every chip in the pill ends before Send begins, and inside the window: none is cut off at an edge.
            let send = found.iter().find(|(n, _)| n == "reply-submit").unwrap().1;
            for (k, r) in found.iter().filter(|(k, _)| k == "chip-model" || k == "chip-effort") {
                assert!(r[0] + r[2] <= send[0] + 0.5, "{k} {r:?} runs under Send {send:?} ({what})");
                assert!(r[0] + r[2] <= size.0, "{k} {r:?} runs past the window ({what})");
            }
            // The tray's chips are inside the tray, which is inside the window, and below the pill.
            let tray = rect_of(&rt, "composer-tray").expect("the tray");
            let pill = rect_of(&rt, "reply").expect("the pill");
            assert!(tray[0] + tray[2] <= size.0 && tray[1] + tray[3] <= size.1, "the tray is inside the window ({what}): {tray:?}");
            for (k, r) in found.iter().filter(|(k, _)| k == "chip-recipe" || k == "chip-access" || k == "composer-place") {
                assert!(r[0] >= tray[0] - 0.5 && r[0] + r[2] <= tray[0] + tray[2] + 0.5, "{k} {r:?} is cut off at the tray's edge {tray:?} ({what})");
                assert!(r[1] >= pill[1] + pill[3] - 0.5, "{k} {r:?} is not below the pill {pill:?} ({what})");
            }
            // The full name stays in the accessible name whatever the chip shows.
            let label = |key: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.label).unwrap_or_default();
            assert_eq!(label("chip-model"), "Model: Sonnet, effort Medium", "the effort is said by the model chip ({what})");
            assert!(!found.iter().any(|(n, _)| n == "chip-effort"), "no chip of its own for the effort ({what})");
            assert_eq!(label("chip-recipe"), "Workflow: Plan, build, review", "{what}");
            assert!(label("chip-access").starts_with("Access: "), "{what}");
        }
    }
}
