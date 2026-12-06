//! The Usage page, the small meter and a thread's Overview line (docs/knowledge/usage.md), drawn from scenes: no daemon.

mod support;
use neko_app::state::App;
use neko_protocol::LimitWindow;
use rune::Runtime;
use support::*;

fn scene(name: &str) -> fn(&mut App) {
    scenes().iter().find(|s| s.0 == name).unwrap().1
}

fn texts(rt: &Runtime<App>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|e| e.text.clone()).collect()
}

fn has_key(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key))
}

fn label_of(rt: &Runtime<App>, key: &str) -> Option<String> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.label.clone())
}

#[test]
fn the_page_reads_at_a_glance_in_light_dark_and_narrow() {
    for (size, dark) in [((1200.0, 800.0), false), ((1200.0, 800.0), true), ((760.0, 560.0), false)] {
        let rt = runtime(size, dark, scene("usage"));
        let t = texts(&rt);
        assert!(t.iter().any(|x| x == "Usage"), "{t:?}");
        assert!(t.iter().any(|x| x.starts_with("At this pace the five-hour limit runs out in ")), "{t:?}");
        assert!(t.iter().any(|x| x.starts_with("On pace, resets ")), "{t:?}");
        assert!(t.iter().any(|x| x.starts_with("Close to the weekly limit for Sonnet")), "a status with no share says so: {t:?}");
        assert!(has_key(&rt, "usage-limit-five_hour-bar") && has_key(&rt, "usage-limit-seven_day-bar"));
        assert!(!has_key(&rt, "usage-limit-seven_day_sonnet-share"), "no percentage is made up for a window that gave none");
        assert!(label_of(&rt, "usage-limit-five_hour").unwrap().contains("62% used"));
    }
}

#[test]
fn tokens_cache_cost_and_the_split_show_kittens_under_their_thread() {
    let rt = runtime((1200.0, 1400.0), false, scene("usage"));
    let t = texts(&rt);
    assert!(t.iter().any(|x| x == "36.3M tokens"), "{t:?}");
    assert!(t.iter().any(|x| x == "93% cache hit"), "{t:?}");
    assert!(t.iter().any(|x| x == "$12.27"), "the cost as reported: {t:?}");
    assert!(t.iter().any(|x| x.starts_with("API-equivalent, as Claude Code reports it")), "{t:?}");
    assert!(t.iter().any(|x| x.starts_with("Of which kittens: ")), "{t:?}");
    assert!(t.iter().any(|x| x.starts_with("Of which side questions: ")), "side questions are in the total and shown apart: {t:?}");
    assert!(has_key(&rt, "usage-side"), "the page's line");
    assert!(rt.elements().iter().any(|e| e.key.as_deref().is_some_and(|k| k.starts_with("usage-side-task_"))), "and a row under its thread");
    for k in ["usage-kind-0", "usage-kind-1", "usage-kind-2", "usage-kind-3"] {
        assert!(has_key(&rt, k), "{k}");
    }
    assert!(label_of(&rt, "usage-kind-0").unwrap().starts_with("Cached: 33.8M tokens"));
    let kitten = rt.elements().into_iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("usage-kitten-"))).count();
    assert_eq!(kitten, 2, "both kittens, each under the thread that started them");
    assert!(rt.elements().iter().any(|e| e.label.as_deref().is_some_and(|l| l.starts_with("Kitten 1, Profile the cargo build"))));
    assert!(rt.elements().iter().any(|e| e.key.as_deref().is_some_and(|k| k.starts_with("usage-own-"))), "the thread's own runs apart");
}

#[test]
fn a_reached_limit_says_until_when_and_draws_no_percentage() {
    let rt = runtime((1200.0, 800.0), false, scene("usage-limited"));
    let t = texts(&rt);
    assert!(t.iter().any(|x| x.starts_with("Limited until ")), "{t:?}");
    assert!(!has_key(&rt, "usage-limit-five_hour-share"));
    assert!(has_key(&rt, "usage-limit-seven_day-share"), "the weekly one did report a share");
}

#[test]
fn nothing_known_says_so_and_has_no_meter() {
    let rt = runtime((1200.0, 800.0), false, scene("usage-empty"));
    let t = texts(&rt);
    assert!(t.iter().any(|x| x.starts_with("Claude Code has not reported a limit yet")), "{t:?}");
    assert!(t.iter().any(|x| x == "No runs today. Runs add up here once a thread has worked."), "{t:?}");
    assert!(!has_key(&rt, "usage-meter"));
}

#[test]
fn the_meter_shows_past_half_and_goes_when_the_window_resets() {
    let mut rt = runtime((1200.0, 800.0), false, scene("usage-meter"));
    assert!(has_key(&rt, "usage-meter"), "five-hour is at 62 %");
    assert!(texts(&rt).iter().any(|x| x == "Five-hour 62%"));
    assert!(label_of(&rt, "usage-meter").unwrap().ends_with("Open Usage."));
    // Under half: gone.
    rt.update(|s, _| s.limits[0].utilization = Some(0.3));
    settle(&mut rt);
    assert!(!has_key(&rt, "usage-meter"));
    // Close, with no share: back, with no number.
    rt.update(|s, _| s.limits[0] = LimitWindow { utilization: None, status: "allowed_warning".into(), ..s.limits[0].clone() });
    settle(&mut rt);
    assert!(texts(&rt).iter().any(|x| x == "Five-hour: close"));
    // The reset time passes: Claude Code's old word is stale, so nothing shows.
    rt.update(|s, _| s.clock = later);
    settle(&mut rt);
    assert!(!has_key(&rt, "usage-meter"));
    // And nothing known at all.
    let rt = runtime((1200.0, 800.0), false, scene("sparse-task"));
    assert!(!has_key(&rt, "usage-meter"));
}

/// Four hours after the scenes' fixed clock.
fn later() -> (i64, i64) {
    (neko_app::fixed_clock().0 + 4 * 3_600_000, 0)
}

#[test]
fn pressing_the_meter_opens_the_page() {
    let mut rt = runtime((1200.0, 800.0), false, scene("usage-meter"));
    rt.update(|s, _| s.open_usage());
    settle(&mut rt);
    let mut open = false;
    rt.update(|s, _| open = s.usage_open);
    assert!(open);
    assert!(texts(&rt).iter().any(|x| x == "Usage"));
    rt.update(|s, _| s.leave_usage());
    settle(&mut rt);
    rt.update(|s, _| open = s.usage_open);
    assert!(!open);
}

#[test]
fn a_threads_overview_says_what_it_used_with_its_kittens() {
    let rt = runtime((1200.0, 800.0), false, scene("pane-overview-usage"));
    let t = texts(&rt);
    assert!(t.iter().any(|x| x == "In all: 10.5M tokens \u{b7} 94% cache hit \u{b7} $3.40 \u{b7} kittens 2.3M"), "{t:?}");
}
