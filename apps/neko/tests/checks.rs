//! Checks in the app (docs/knowledge/checks.md): the Proof card's states drawn from fixture parts, the offer's two buttons, the Project
//! page's Checks section, and the Needs you card of checks that failed three times. No daemon: what is pressed is the window's own state.

mod support;
use neko_app::state::App;
use rune::Runtime;
use support::*;

fn scene(name: &str) -> fn(&mut App) {
    scenes().iter().find(|s| s.0 == name).unwrap().1
}

fn texts(rt: &Runtime<App>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|e| e.text.clone()).collect()
}

/// Frames with time passing, so what leaves has finished leaving.
fn wait(rt: &mut Runtime<App>) {
    for _ in 0..30 {
        rt.frame(0.05);
    }
}

fn keyed(rt: &Runtime<App>, suffix: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref().is_some_and(|k| k.ends_with(suffix)))
}

#[test]
fn the_proof_card_says_what_the_results_say_in_every_size_and_theme() {
    for (size, dark) in [((1200.0, 800.0), false), ((1200.0, 800.0), true), ((760.0, 560.0), false)] {
        let rt = runtime(size, dark, scene("proof-running"));
        let t = texts(&rt);
        assert!(t.iter().any(|x| x == "Running checks \u{b7} lint (2 of 3)"), "{t:?}");
        assert!(keyed(&rt, "-stop"), "a running card has Stop");

        let rt = runtime(size, dark, scene("proof-passed"));
        let t = texts(&rt);
        assert!(t.iter().any(|x| x == "Checks passed"), "{t:?}");
        assert!(t.iter().any(|x| x == "Try 2 of 3"), "a second try says so: {t:?}");
        assert!(t.iter().any(|x| x == "lint changed 3 files"), "a formatter's change is noted: {t:?}");
        assert!(!keyed(&rt, "-stop"));

        let rt = runtime(size, dark, scene("proof-failed"));
        let t = texts(&rt);
        assert!(t.iter().any(|x| x == "1 of 3 failed"), "{t:?}");
        assert!(t.iter().any(|x| x.contains("2 problems (2 errors")), "the open fold shows lint's output: {t:?}");
        assert!(!t.iter().any(|x| x == "Checks passed"), "a failed card never says passed");
    }
}

#[test]
fn the_proof_card_stands_under_the_work_it_checked_and_a_first_failed_try_says_try_1_of_3() {
    for dark in [false, true] {
        let rt = runtime((1200.0, 800.0), dark, scene("proof-failed"));
        let y = |words: &str| rt.elements().into_iter().find(|e| e.text.as_deref().is_some_and(|t| t.starts_with(words))).map(|e| e.rect[1]).unwrap_or_else(|| panic!("{words} is not drawn"));
        assert!(y("The retry limit now comes") < y("1 of 3 failed"), "the card is under the answer it checked (dark {dark})");
        let t = texts(&rt);
        assert!(t.iter().any(|x| x == "Try 1 of 3"), "a first try that failed says which try it was: {t:?}");
        let rt = runtime((1200.0, 800.0), dark, scene("proof-passed"));
        let y = |words: &str| rt.elements().into_iter().find(|e| e.text.as_deref().is_some_and(|t| t.starts_with(words))).map(|e| e.rect[1]).unwrap_or_else(|| panic!("{words} is not drawn"));
        assert!(y("The retry limit now comes") < y("Checks passed"));
    }
}

#[test]
fn the_offer_has_two_buttons_and_not_now_takes_them_away() {
    let mut rt = runtime((1200.0, 800.0), false, scene("proof-offer"));
    assert!(texts(&rt).iter().any(|x| x.starts_with("Neko can run this project's checks")), "{:?}", texts(&rt));
    assert!(keyed(&rt, "-on") && keyed(&rt, "-not-now"));
    let key = rt.elements().into_iter().filter_map(|e| e.key).find(|k| k.ends_with("-not-now")).unwrap();
    click(&mut rt, &key);
    wait(&mut rt);
    assert!(!keyed(&rt, "-on") && !keyed(&rt, "-not-now"), "answered: the words stay, the buttons go");
    assert!(texts(&rt).iter().any(|x| x.starts_with("They run commands from the project")));
}

#[test]
fn the_project_page_lists_what_was_read_each_with_a_switch() {
    let rt = runtime((1200.0, 1500.0), false, scene("project-checks"));
    let t = texts(&rt);
    assert!(t.iter().any(|x| x == "Run checks after a run"), "{t:?}");
    for name in ["typecheck", "lint", "test"] {
        assert!(keyed(&rt, &format!("project-check-pkg:{name}-on")), "a switch for {name}");
        assert!(keyed(&rt, &format!("project-check-pkg:{name}-edit")) && keyed(&rt, &format!("project-check-pkg:{name}-remove")));
    }
    assert!(t.iter().any(|x| x == "npm run lint"));
    assert!(t.iter().any(|x| x == "Each check may run 10 min"));
    assert!(!keyed(&rt, "project-checks-reset"), "the list is Neko's own reading: nothing to go back to");
}

#[test]
fn off_is_the_default_and_says_why_and_a_persons_list_can_be_reset() {
    let rt = runtime((1200.0, 1500.0), false, scene("project-checks-off"));
    let t = texts(&rt);
    assert!(t.iter().any(|x| x.starts_with("Off. These run commands from this project")), "{t:?}");
    assert!(keyed(&rt, "project-checks-reset"), "a person's own list can go back to what Neko reads");
}

#[test]
fn nothing_found_says_so_and_add_opens_the_form() {
    let mut rt = runtime((1200.0, 1500.0), false, scene("project-checks-empty"));
    assert!(texts(&rt).iter().any(|x| x == "No checks found. Add a command to use as one."));
    click(&mut rt, "project-checks-add");
    wait(&mut rt);
    assert!(keyed(&rt, "project-check-command") && keyed(&rt, "project-check-save"));
    // An empty command is refused on the spot, with words, and nothing is sent.
    click(&mut rt, "project-check-save");
    wait(&mut rt);
    assert!(texts(&rt).iter().any(|x| x == "Write the command to run."));
    click(&mut rt, "project-check-cancel");
    wait(&mut rt);
    assert!(!keyed(&rt, "project-check-save"));
}

#[test]
fn checks_that_kept_failing_offer_try_again_and_leave_it() {
    let rt = runtime((1200.0, 800.0), false, scene("proof-giving-up"));
    let t = texts(&rt);
    assert!(t.iter().any(|x| x.contains("Checks still failing after 3 tries")), "{t:?}");
    assert!(t.iter().any(|x| x.starts_with("Still failing: lint.")), "the output is shown");
    assert!(keyed(&rt, "-checks-again") && keyed(&rt, "-checks-leave"));
    assert!(!keyed(&rt, "-retry"), "not the crash Retry");
}
