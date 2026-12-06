//! The composer's layout: no two of its controls overlap, in any state, at any width the window can have
//! (docs/knowledge/composer.md, "Layout"). The audit of 2026-11-30 saw the key hints and the Steer mode drawn over the chips; the hints are now the mode's tooltip.

mod support;
use neko_app::state::App;
use rune::Runtime;
use support::*;

fn scene(name: &str) -> fn(&mut App) {
    scenes().iter().find(|s| s.0 == name).unwrap_or_else(|| panic!("no scene {name}")).1
}

/// Every control of the composer that is on screen: the text, the three chips, the context ring, the send mode, Send/Stop, and the
/// rows above the box.
fn controls(rt: &Runtime<App>) -> Vec<(String, [f32; 4])> {
    let keys = ["reply-input", "chip-recipe", "chip-model", "chip-effort", "chip-access", "ctx", "send-mode", "reply-submit", "waiting", "activity-bar"];
    rt.elements().into_iter().filter(|e| e.opacity > 0.0 && e.rect[2] > 0.0 && e.rect[3] > 0.0).filter_map(|e| e.key.filter(|k| keys.contains(&k.as_str())).map(|k| (k, e.rect))).collect()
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
        for k in ["chip-model", "chip-effort", "chip-access", "send-mode", "reply-submit"] {
            assert!(found.iter().any(|(n, _)| n == k), "{k} is shown at {size:?}: {found:?}");
        }
        none_overlap(&format!("every chip chosen, words typed, at {size:?}"), &found);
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
