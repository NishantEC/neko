//! A pull request is said once where the Overview is open beside the thread: one "Open on GitHub" and one "Stop watching" (the
//! Overview's); the thread's card keeps them only while the Overview is not on screen (docs/knowledge/pull-requests.md).

mod support;
use neko_app::state::App;
use rune::Runtime;
use support::*;

fn scene(name: &str) -> fn(&mut App) {
    scenes().iter().find(|s| s.0 == name).unwrap().1
}

fn count(rt: &Runtime<App>, words: &str) -> usize {
    rt.elements().into_iter().filter(|e| e.opacity > 0.0 && e.text.as_deref() == Some(words)).count()
}

fn card_has(rt: &Runtime<App>, suffix: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref().is_some_and(|k| k.starts_with("pr-card-") && k.ends_with(suffix)))
}

#[test]
fn with_the_overview_open_open_on_github_and_stop_watching_are_each_there_once() {
    for scene_name in ["pr-open", "pr-failing"] {
        for dark in [false, true] {
            let rt = runtime((1200.0, 800.0), dark, scene(scene_name));
            assert!(rt.state.pane_visible(), "the Overview is open");
            assert_eq!(count(&rt, "Open on GitHub"), 1, "{scene_name} dark {dark}: Open on GitHub");
            assert_eq!(count(&rt, "Stop watching"), 1, "{scene_name} dark {dark}: Stop watching");
            assert!(!card_has(&rt, "-open") && !card_has(&rt, "-watch"), "the thread's card leaves both to the Overview");
        }
    }
}

#[test]
fn with_the_overview_shut_the_thread_card_keeps_both() {
    let rt = runtime((1200.0, 800.0), false, |s| {
        scene("pr-open")(s);
        s.pane.choice = Some(false);
    });
    assert!(!rt.state.pane_visible());
    assert!(card_has(&rt, "-open"), "the card's Open on GitHub");
    assert!(card_has(&rt, "-watch"), "the card's Stop watching");
}
