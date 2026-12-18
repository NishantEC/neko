//! The keyboard, with real key events through the real app: Tab once round every control in reading order, the arrows in the
//! sidebar's lists and the rail, Return to open, Return to send and Shift+Return for a new line, Escape to give focus back, ⌘N and ⌃⌘S; and its
//! safety: Escape never answers a request or stops a run from a composer with words, a request never takes the keyboard from them,
//! ⌘↩ and ⌘⌫ answer it, ⌘. stops (asking first when kittens would stop too), ⌃1 … ⌃9 switch threads without typing.

mod support;
use rune::{Key, Mods};
use support::*;

fn scene(name: &str) -> fn(&mut neko_app::state::App) {
    scenes().iter().find(|s| s.0 == name).unwrap().1
}

fn focus(rt: &rune::Runtime<neko_app::state::App>) -> Option<String> {
    rt.presented_focus_key().map(str::to_owned)
}

#[test]
fn tab_reaches_every_control_once_in_reading_order() {
    let mut rt = runtime((1200.0, 800.0), false, scene("tasks-home"));
    let mut seen = Vec::new();
    for _ in 0..24 {
        tab(&mut rt, false);
        let Some(k) = focus(&rt) else { continue };
        if seen.first() == Some(&k) {
            break;
        }
        seen.push(k);
    }
    assert_eq!(
        seen,
        [
            "rail-home",
            "rail-help",
            "search-open",
            "threads-new",
            "cat-cat_miso",
            "new-cat",
            "top-task_00000000000000000000000004",
            "ws-default-fold",
            "thread-task_00000000000000000000000004",
            "add-project",
            "reply-attach",
            "composer-input",
            "chip-model",
            "workspace-picker",
            "chip-recipe",
            "chip-access",
            "new-thread-ask-cat_miso",
            "new-thread-ask-cat_mochi",
            "new-thread-ask-cat_tofu"
        ],
        "the rail's places (one stop, on the lit Home), Help and Settings (one stop); the panel's Search and New thread; Home's lists: the cats' faces (one stop), + New cat at the row's end (one cat fits, so no All ›), the threads (one stop), No project's chevron (it has no page), its threads (one stop), Add project… (no project of the person's yet); then the pill left to right (the + that attaches, the words, the model; this scene's Claude Code has no effort flag, so no Effort chip), then its tray left to right (the project, the workflow and the access), then the cats' Ask chips"
    );
    // Round once, the focus is back on the first control; Shift+Tab walks back the same way, wrapping.
    assert_eq!(focus(&rt).as_deref(), Some("rail-home"));
    tab(&mut rt, true);
    assert_eq!(focus(&rt).as_deref(), Some("new-thread-ask-cat_tofu"));
    tab(&mut rt, true);
    assert_eq!(focus(&rt).as_deref(), Some("new-thread-ask-cat_mochi"));
}

#[test]
fn the_arrows_move_in_the_list_and_return_opens() {
    let mut rt = runtime((1200.0, 800.0), false, scene("tasks-home"));
    for _ in 0..7 {
        tab(&mut rt, false);
    }
    assert_eq!(focus(&rt).as_deref(), Some("top-task_00000000000000000000000004"), "with no thread open, Threads' stop is its first row");
    press(&mut rt, Key::Down, Mods::default());
    let second = focus(&rt).expect("a row");
    assert!(second.starts_with("top-task_") && second != "top-task_00000000000000000000000004", "Down moves to the next row: {second}");
    assert_eq!(rt.state.open, None, "moving does not open");
    press(&mut rt, Key::Enter, Mods::default());
    assert_eq!(rt.state.open.as_ref().map(|t| format!("top-{}", t.0)), Some(second), "Return opens the row");
    press(&mut rt, Key::Escape, Mods::default());
    assert_eq!(focus(&rt), None, "Escape gives the focus back");
    // The rail: one stop; the arrows move between the places and Return shows one.
    let mut rt = runtime((1200.0, 800.0), false, scene("tasks-home"));
    tab(&mut rt, false);
    assert_eq!(focus(&rt).as_deref(), Some("rail-home"));
    press(&mut rt, Key::Down, Mods::default());
    assert_eq!(focus(&rt).as_deref(), Some("rail-needs-you"));
    press(&mut rt, Key::Down, Mods::default());
    assert_eq!(focus(&rt).as_deref(), Some("rail-cats"));
    press(&mut rt, Key::Enter, Mods::default());
    assert_eq!(rt.state.side_place, neko_app::sidebar::model::Place::Cats, "Return shows the place");
}

#[test]
fn left_and_right_move_along_homes_cats_and_return_opens_one() {
    let mut rt = runtime((1200.0, 800.0), false, scene("sidebar-cattains"));
    for _ in 0..12 {
        if focus(&rt).is_some_and(|k| k.starts_with("cat-cat_")) {
            break;
        }
        tab(&mut rt, false);
    }
    let first = focus(&rt).expect("a cat");
    assert_eq!(first, "cat-cat_yuzu", "the cats are one stop, on the first face");
    press(&mut rt, Key::Right, Mods::default());
    let second = focus(&rt).expect("a cat");
    assert!(second.starts_with("cat-cat_") && second != first, "Right moves to the next face: {second}");
    press(&mut rt, Key::Left, Mods::default());
    assert_eq!(focus(&rt).as_deref(), Some(first.as_str()), "Left moves back");
    press(&mut rt, Key::Left, Mods::default());
    assert_eq!(focus(&rt).as_deref(), Some(first.as_str()), "and stops at the first");
    press(&mut rt, Key::Down, Mods::default());
    assert_eq!(focus(&rt).as_deref(), Some(second.as_str()), "Down moves along the row too");
    // The row's end: + New cat, then All ›, each a stop of its own.
    tab(&mut rt, false);
    assert_eq!(focus(&rt).as_deref(), Some("new-cat"));
    tab(&mut rt, false);
    assert_eq!(focus(&rt).as_deref(), Some("side-cats-all"));
    press(&mut rt, Key::Enter, Mods::default());
    assert_eq!(rt.state.side_place, neko_app::sidebar::model::Place::Cats, "All › opens the Cats place");
}

#[test]
fn the_keys_fold_a_card_and_move_a_project() {
    let mut rt = runtime((1200.0, 2400.0), false, scene("workspaces"));
    // A card's name is a stop of its own; Left folds the card, Right opens it, Return opens the Project page.
    for _ in 0..40 {
        if focus(&rt).as_deref() == Some("ws-ws_acme-open") {
            break;
        }
        tab(&mut rt, false);
    }
    assert_eq!(focus(&rt).as_deref(), Some("ws-ws_acme-open"), "Tab reaches the first project's name");
    press(&mut rt, Key::Left, Mods::default());
    assert!(rt.state.folded.contains("ws_acme"), "Left folds a card");
    press(&mut rt, Key::Right, Mods::default());
    assert!(!rt.state.folded.contains("ws_acme"), "Right opens it again");
    // The cards are one list for the keys: Down goes from the name to its chevron; Return there folds.
    press(&mut rt, Key::Down, Mods::default());
    assert_eq!(focus(&rt).as_deref(), Some("ws-ws_acme-fold"));
    press(&mut rt, Key::Enter, Mods::default());
    assert!(rt.state.folded.contains("ws_acme"), "Return on the chevron folds it");
    press(&mut rt, Key::Enter, Mods::default());
    assert!(!rt.state.folded.contains("ws_acme"));
    press(&mut rt, Key::Down, Mods::default());
    assert_eq!(focus(&rt).as_deref(), Some("ws-ws_web-open"), "Down goes on to the next card's name");
    press(&mut rt, Key::Up, Mods::default());
    press(&mut rt, Key::Up, Mods::default());
    assert_eq!(focus(&rt).as_deref(), Some("ws-ws_acme-open"));
    press(&mut rt, Key::Enter, Mods::default());
    assert_eq!(rt.state.project_open.as_deref(), Some("ws_acme"), "Return on the name opens the Project page");
    assert!(rt.state.can_move("ws_web", -1) && !rt.state.can_move("ws_acme", -1), "Move up is there for all but the first");
}

#[test]
fn new_thread_follows_the_thread_in_view() {
    let mut rt = runtime((1200.0, 800.0), false, scene("workspace-task"));
    assert_eq!(rt.state.window_title(), "Rename the Settings button to Preferences across the app — acme-api");
    rt.update(|s, _| s.choose_workspace(neko_protocol::GENERAL));
    press(&mut rt, Key::Command('n'), Mods { cmd: true, ..Mods::default() });
    assert_eq!((rt.state.open.as_ref(), rt.state.workspace.as_str()), (None, "ws_acme"), "⌘N: a new thread in the project of the thread in view");
    assert_eq!(focus(&rt).as_deref(), Some("composer-input"));
    // Open a thread of acme-web, then the card's New thread (+): the new thread is in acme-web.
    let web = rt.state.tasks.iter().find(|t| t.listed() && t.workspace == "ws_web" && !t.settled && !t.archived && !t.snoozed()).expect("a thread of ws_web").id.clone();
    rt.update(move |s, _| s.open_task_id(&web));
    settle(&mut rt);
    click(&mut rt, "threads-new");
    assert_eq!((rt.state.open.as_ref(), rt.state.workspace.as_str()), (None, "ws_web"), "the + follows the thread in view");
    // A frame past the page's fade, so New thread's picker can be pressed.
    rt.frame(0.3);
    settle(&mut rt);
    click(&mut rt, "workspace-picker");
    assert!(rt.state.picker_open);
    settle(&mut rt);
    let rows: Vec<String> = rt.elements().into_iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("workspace-menu-item"))).filter_map(|e| e.label).collect();
    assert!(rows.iter().any(|r| r == "No project") && rows.iter().any(|r| r == "Add folder…") && !rows.iter().any(|r| r.contains("old-scripts")), "{rows:?}");
}

#[test]
fn return_sends_and_shift_return_makes_a_new_line() {
    let mut rt = runtime((1200.0, 800.0), false, |_| {});
    click(&mut rt, "composer-input");
    press(&mut rt, Key::Text("Fix the build".into()), Mods::default());
    press(&mut rt, Key::Enter, Mods { shift: true, ..Mods::default() });
    press(&mut rt, Key::Text("then tell Lee".into()), Mods::default());
    assert_eq!(rt.state.draft.text, "Fix the build\nthen tell Lee");
    press(&mut rt, Key::Enter, Mods::default());
    // No daemon in this test: the words stay, and a quiet line says why.
    assert_eq!(rt.state.draft.text, "Fix the build\nthen tell Lee");
    assert!(rt.state.notice.is_some(), "Return tried to send");
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("notice")));
}

#[test]
fn command_n_and_control_command_s() {
    let mut rt = runtime((1200.0, 800.0), false, scene("task-open"));
    assert!(rt.state.open.is_some());
    press(&mut rt, Key::Command('n'), Mods { cmd: true, ..Mods::default() });
    assert_eq!(rt.state.open, None, "⌘N goes Home");
    assert_eq!(focus(&rt).as_deref(), Some("composer-input"), "with the keyboard in the composer");
    press(&mut rt, Key::Escape, Mods::default());
    press(&mut rt, Key::Command('s'), Mods { cmd: true, ctrl: true, ..Mods::default() });
    assert!(!rt.state.sidebar_shown(), "⌃⌘S hides the sidebar");
    settle(&mut rt);
    assert!(rt.elements().iter().all(|e| e.key.as_deref() != Some("sidebar")));
    press(&mut rt, Key::Command('s'), Mods { cmd: true, ctrl: true, ..Mods::default() });
    assert!(rt.state.sidebar_shown(), "and shows it again");
}

/// Every Tab stop of a scene, once round.
fn stops(rt: &mut rune::Runtime<neko_app::state::App>) -> Vec<String> {
    let mut seen = Vec::new();
    for _ in 0..60 {
        tab(rt, false);
        let Some(k) = focus(rt) else { continue };
        if seen.first() == Some(&k) {
            break;
        }
        assert!(!seen.contains(&k), "{k} reached twice: {seen:?}");
        seen.push(k);
    }
    seen
}

#[test]
fn the_task_view_is_reached_in_reading_order() {
    let mut rt = runtime((1200.0, 800.0), false, scene("task-done"));
    let s = stops(&mut rt);
    let at = |k: &str| s.iter().position(|x| x == k).unwrap_or_else(|| panic!("{k} is not reached: {s:?}"));
    assert!(at("copy-task-message") < at("worked-run_1-trigger"), "the person's words, then the fold: {s:?}");
    assert!(at("worked-run_1-trigger") < at("reply-input"), "{s:?}");
    assert!(s.iter().any(|k| k.starts_with("copy-part-")), "the answer has its copy button: {s:?}");
    // Return opens the fold where it has focus; its steps are then reached too.
    while focus(&rt).as_deref() != Some("worked-run_1-trigger") {
        tab(&mut rt, false);
    }
    press(&mut rt, Key::Enter, Mods::default());
    assert!(rt.state.is_open("worked-run_1"));
    settle(&mut rt);
    let s = stops(&mut rt);
    assert!(s.iter().any(|k| k == "part-2-trigger"), "a tool line inside the fold: {s:?}");
}

#[test]
fn a_request_is_answered_from_the_keyboard_and_escape_denies() {
    let mut rt = runtime((1200.0, 800.0), false, scene("task-needs-you"));
    let s = stops(&mut rt);
    let allow = s.iter().position(|k| k.ends_with("-allow")).expect("Allow once is reached");
    assert!(s[allow + 1].ends_with("-always") && s[allow + 2].ends_with("-deny"), "the default answer first: {s:?}");
    let mut rt = runtime((1200.0, 800.0), false, scene("task-needs-you-destructive"));
    let s = stops(&mut rt);
    assert!(!s.iter().any(|k| k.ends_with("-always")), "no Always for a destructive step: {s:?}");
    assert!(s.iter().any(|k| k.ends_with("-allow")) && s.iter().any(|k| k.ends_with("-deny")));
}

#[test]
fn the_composer_shows_stop_while_it_works_and_escape_with_nothing_focused_stops_nothing() {
    let mut rt = runtime((1200.0, 800.0), false, scene("task-working"));
    assert!(rt.state.open_is_working());
    let stop = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("reply-submit")).expect("the composer's button");
    assert_eq!(stop.label.as_deref(), Some("Stop"), "Send becomes Stop while it works");
    press(&mut rt, Key::Escape, Mods::default());
    assert!(rt.state.stops.is_empty(), "a stray Escape stops nothing");
}

fn cmd() -> Mods {
    Mods { cmd: true, ..Mods::default() }
}

fn typed(rt: &rune::Runtime<neko_app::state::App>) -> String {
    rt.state.reply_box().map(|r| r.text.clone()).unwrap_or_default()
}

#[test]
fn escape_never_answers_a_request_or_loses_a_draft() {
    let mut rt = runtime((1200.0, 800.0), false, scene("task-needs-you"));
    let pending = rt.state.pending_request().expect("a request waits");
    click(&mut rt, "reply-input");
    press(&mut rt, Key::Text("abc".into()), Mods::default());
    press(&mut rt, Key::Escape, Mods::default());
    assert_eq!(rt.state.pending_request(), Some(pending), "the request still waits");
    assert!(rt.state.answers.is_empty(), "Escape answered nothing: {:?}", rt.state.answers);
    assert_eq!(typed(&rt), "abc", "the draft is intact");
}

#[test]
fn a_request_arriving_while_words_are_typed_leaves_the_keyboard_and_the_draft_and_command_keys_answer_it() {
    let mut rt = runtime((1200.0, 800.0), false, scene("task-needs-you"));
    let pending = rt.state.pending_request().expect("a request waits");
    click(&mut rt, "reply-input");
    press(&mut rt, Key::Text("abc".into()), Mods::default());
    // The request arrives now (the window last saw none).
    rt.update(|s, _| s.request_seen = None);
    settle(&mut rt);
    assert_eq!(focus(&rt).as_deref(), Some("reply-input"), "the keyboard stays where the words are");
    press(&mut rt, Key::Text("d".into()), Mods::default());
    assert_eq!(typed(&rt), "abcd", "typing goes on into the draft");
    assert_eq!(rt.state.pending_request().as_ref(), Some(&pending), "and the request still waits");
    assert!(rt.state.answers.is_empty());
    // Its card's answers are named by what they act on, and show their keys.
    let all = nodes(&rt.accessibility_json());
    let named = |n: &str| all.iter().any(|(_, x)| str_of(x, "role") == "button" && str_of(x, "name") == n);
    assert!(named("Allow cargo test --package acme-app labels once") && named("Deny cargo test --package acme-app labels"), "the answers say what they act on");
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some(&format!("perm-{}-allow-keys", pending.0))), "Allow once shows ⌘↩");
    // ⌘↩ allows once from the composer; ⌘⌫ denies (no daemon here: what is checked is the answer the window gave).
    press(&mut rt, Key::Enter, cmd());
    assert_eq!(rt.state.answers.last(), Some(&(pending.clone(), neko_protocol::Decision::AllowOnce)));
    press(&mut rt, Key::Backspace, cmd());
    assert_eq!(rt.state.answers.last(), Some(&(pending, neko_protocol::Decision::Deny)));
    assert_eq!(typed(&rt), "abcd", "neither key edited the draft");
}

#[test]
fn a_request_arriving_with_an_empty_composer_takes_the_keyboard_to_its_card_where_return_presses_nothing() {
    let mut rt = runtime((1200.0, 800.0), false, |s| { scene("task-needs-you")(s); s.pane.choice = Some(false); });
    let pending = rt.state.pending_request().expect("a request waits");
    let card = format!("perm-{}", pending.0);
    assert_eq!(focus(&rt).as_deref(), Some(card.as_str()), "the card has the keyboard");
    assert!(!rt.elements().iter().any(|e| e.focus_visible), "a card that arrives by itself shows no ring, on it or anywhere");
    press(&mut rt, Key::Enter, Mods::default());
    assert!(rt.state.answers.is_empty(), "Return on the card answers nothing");
    // Escape on the card itself denies (the one place it does).
    press(&mut rt, Key::Escape, Mods::default());
    assert_eq!(rt.state.answers.last(), Some(&(pending, neko_protocol::Decision::Deny)));
}

#[test]
fn a_request_arriving_with_the_pane_open_takes_the_keyboard_to_its_card_too() {
    // The window's width arrives after the first build and the pane opens with it, rebuilding the thread around the card: the
    // keyboard the card held used to fall to the sidebar. The pane stays open here, and the card keeps the keyboard.
    let mut rt = neko_app::test_app().headless_runtime((1200.0, 800.0), rune::Env::new(false, 2.0));
    rt.update(move |s, _| scene("task-needs-you")(s));
    for _ in 0..6 {
        rt.frame(0.0);
    }
    assert!(rt.state.pane_visible(), "the pane is open");
    let pending = rt.state.pending_request().expect("a request waits");
    let card = format!("perm-{}", pending.0);
    assert_eq!(focus(&rt).as_deref(), Some(card.as_str()), "the card has the keyboard with the pane open");
}

#[test]
fn a_ring_shows_on_a_requests_card_only_once_the_keyboard_has_moved_to_it() {
    for dark in [false, true] {
        let mut rt = runtime((1200.0, 800.0), dark, scene("task-needs-you"));
        assert!(!rt.elements().iter().any(|e| e.focus_visible), "arriving by itself: no ring (dark {dark})");
        tab(&mut rt, false);
        settle(&mut rt);
        let ringed: Vec<String> = rt.elements().into_iter().filter(|e| e.focus_visible).filter_map(|e| e.key).collect();
        assert_eq!(ringed.len(), 1, "Tab: one ring, on the control the keyboard reached: {ringed:?}");
    }
}

#[test]
fn escape_stops_only_from_an_empty_composer_and_command_period_from_anywhere() {
    // A working run and words typed: Escape does not stop.
    let mut rt = runtime((1200.0, 800.0), false, scene("composer-typing"));
    assert!(rt.state.open_is_working());
    click(&mut rt, "reply-input");
    assert!(!typed(&rt).is_empty());
    press(&mut rt, Key::Escape, Mods::default());
    assert!(rt.state.stops.is_empty(), "words typed: Escape stops nothing");
    assert!(!typed(&rt).is_empty(), "and the words stay");
    // The composer focused and empty: Escape stops (as in Claude Code).
    let mut rt = runtime((1200.0, 800.0), false, scene("task-working"));
    click(&mut rt, "reply-input");
    assert!(typed(&rt).is_empty());
    press(&mut rt, Key::Escape, Mods::default());
    assert_eq!(rt.state.stops.len(), 1, "an empty composer's Escape stops");
    // ⌘. stops from any focus: the words, a sidebar row, nothing.
    let mut rt = runtime((1200.0, 800.0), false, scene("composer-typing"));
    click(&mut rt, "reply-input");
    press(&mut rt, Key::Command('.'), cmd());
    assert_eq!(rt.state.stops.len(), 1, "⌘. from the composer with words");
    rt.update(|s, tx| {
        s.reply_mut().focused = false;
        tx.blur();
    });
    settle(&mut rt);
    press(&mut rt, Key::Command('.'), cmd());
    assert_eq!(rt.state.stops.len(), 2, "⌘. with nothing focused");
    for _ in 0..60 {
        tab(&mut rt, false);
        if focus(&rt).is_some_and(|k| k.starts_with("ws-") || k.starts_with("thread-") || k.starts_with("top-")) {
            break;
        }
    }
    assert!(focus(&rt).is_some_and(|k| k.starts_with("ws-") || k.starts_with("thread-") || k.starts_with("top-")), "{:?}", focus(&rt));
    press(&mut rt, Key::Command('.'), cmd());
    assert_eq!(rt.state.stops.len(), 3, "⌘. from the sidebar");
}

#[test]
fn a_stop_that_would_end_kittens_asks_first() {
    // Any scene whose thread works with kittens at work under it.
    let (name, sc) = scenes()
        .iter()
        .copied()
        .find(|(_, sc)| {
            let rt = runtime((1200.0, 800.0), false, *sc);
            rt.state.confirm.is_none() && rt.state.open.as_ref().is_some_and(|id| rt.state.open_is_working() && rt.state.open_subagent().is_none() && rt.state.live_kittens_under(id) > 0)
        })
        .expect("a scene with kittens at work");
    let mut rt = runtime((1200.0, 800.0), false, sc);
    let n = rt.state.live_kittens_under(rt.state.open.as_ref().unwrap());
    press(&mut rt, Key::Command('.'), cmd());
    assert!(rt.state.stops.is_empty(), "{name}: nothing stops before the answer");
    settle(&mut rt);
    let all = nodes(&rt.accessibility_json());
    let words = if n == 1 { "Stop the agent and 1 kitten?".to_owned() } else { format!("Stop the agent and {n} kittens?") };
    assert!(all.iter().any(|(_, x)| str_of(x, "name") == words), "{name}: the question says what stops: {words}");
    // ⌘. again is Cancel, as in any Mac dialog; asked again, Stop stops.
    press(&mut rt, Key::Command('.'), cmd());
    assert!(rt.state.confirm.is_none() && rt.state.stops.is_empty());
    press(&mut rt, Key::Command('.'), cmd());
    rt.update(|s, _| s.confirmed());
    assert_eq!(rt.state.stops.as_slice(), [rt.state.open.clone().unwrap()]);
}

#[test]
fn control_digits_switch_threads_without_typing_into_the_composer() {
    let mut rt = runtime((1200.0, 800.0), false, scene("tasks-home"));
    click(&mut rt, "composer-input");
    press(&mut rt, Key::Text("Fix".into()), Mods::default());
    let second = rt.state.thread_order()[1].clone();
    press(&mut rt, Key::Text("2".into()), Mods { ctrl: true, ..Mods::default() });
    assert_eq!(rt.state.open.as_ref(), Some(&second), "⌃2 opens thread 2");
    assert_eq!(rt.state.draft.text, "Fix", "and the draft is unchanged (no 2 typed)");
}

#[test]
fn a_right_click_on_a_thread_row_opens_its_menu_and_nothing_else() {
    let mut rt = runtime((1200.0, 800.0), false, scene("tasks-home"));
    let id = rt.state.thread_order()[0].clone();
    let (x, y) = rt.find(&format!("thread-{}", id.0)).or_else(|| rt.find(&format!("top-{}", id.0))).expect("its row");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(&mut rt);
    assert_eq!(rt.state.menu_open.as_deref(), Some(format!("thread-menu-{}", id.0).as_str()), "its menu");
    assert_eq!(rt.state.open, None, "the thread did not open");
    let items: Vec<String> = rt.elements().into_iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with(&format!("thread-menu-{}-item", id.0)))).filter_map(|e| e.label).collect();
    assert!(items.iter().any(|i| i == "Pin to top") && items.iter().any(|i| i == "Archive"), "{items:?}");
}

#[test]
fn command_comma_opens_settings() {
    let mut rt = runtime((1200.0, 800.0), false, scene("tasks-home"));
    press(&mut rt, Key::Command(','), Mods { cmd: true, ..Mods::default() });
    assert!(rt.state.settings_open);
    assert_eq!(rt.state.window_title(), "Settings");
    settle(&mut rt);
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("settings-title")));
}

/// A request that cannot be undone puts Allow and Deny at one weight (both are plain rows, one fill, neither a default key), the red in
/// the head that says so ("Cannot be undone"), and Return on either, or on the card, answers nothing. Allow's row has a second line
/// ("Neko asks every time for this"), so the rows are alike in the least they need, not in their height.
#[test]
fn a_destructive_request_has_two_equal_buttons_and_no_default() {
    for dark in [false, true] {
        let mut rt = runtime((1200.0, 800.0), dark, scene("task-needs-you-destructive"));
        let find = |rt: &rune::Runtime<neko_app::state::App>, end: &str| rt.elements().into_iter().find(|e| e.key.as_deref().is_some_and(|k| k.starts_with("perm-") && k.ends_with(end))).unwrap_or_else(|| panic!("no {end}"));
        let (allow, deny) = (find(&rt, "-allow"), find(&rt, "-deny"));
        assert_eq!(allow.fill, deny.fill, "dark {dark}: one fill");
        assert!(allow.rect[3] >= 36.0 && deny.rect[3] >= 36.0, "dark {dark}: both are rows at least 36 high: {:?} {:?}", allow.rect, deny.rect);
        let t = neko_app::view::theme(dark, false);
        let words = |rt: &rune::Runtime<neko_app::state::App>, w: &str| rt.elements().into_iter().find(|e| e.text.as_deref() == Some(w)).and_then(|e| e.text_color);
        assert_eq!(words(&rt, "Cannot be undone"), Some(t.c.danger.fg), "dark {dark}: the red is in the head");
        assert_ne!(words(&rt, "Allow once"), Some(t.c.danger.fg), "dark {dark}: Allow's words are plain");
        assert_ne!(words(&rt, "Deny"), Some(t.c.danger.fg));
        for end in ["-allow", "-deny"] {
            let key = find(&rt, end).key.expect("key");
            while focus(&rt).as_deref() != Some(key.as_str()) {
                tab(&mut rt, false);
            }
            press(&mut rt, Key::Enter, Mods::default());
            let pending = rt.state.pending_request().is_some();
            assert!(pending && rt.elements().iter().any(|e| e.key.as_deref() == Some(key.as_str())), "dark {dark}: Return on {end} answered the request");
        }
    }
}
