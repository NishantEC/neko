//! Snooze, settle and the next unread thread in the window (docs/knowledge/threads.md): snoozed threads out of the lists and in a Snoozed
//! fold, "Back from snooze" on a row, the row menu's snooze rows and letters, the Pick a time panel, the Settled fold as a real
//! disclosure, the keys (⌥⌘Z, ⌥⇧⌘↓ and ⌥⇧⌘↑) and the setting. The window here has no daemon, so what is checked is what the window
//! shows and keeps; wake times, early wakes and the settle rules are in the core's and the daemon's tests, and the whole journey in the
//! QA scenario `snooze-settle-unread`.

mod support;
use neko_app::state::App;
use rune::{Key, Mods};
use support::*;

fn scene(name: &str) -> fn(&mut App) {
    scenes().iter().find(|s| s.0 == name).unwrap().1
}

fn keys(rt: &rune::Runtime<App>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|e| e.key).collect()
}

fn texts(rt: &rune::Runtime<App>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|e| e.text).collect()
}

fn id_of(rt: &rune::Runtime<App>, starts: &str) -> neko_protocol::TaskId {
    rt.state.tasks.iter().find(|t| t.title.starts_with(starts)).map(|t| t.id.clone()).unwrap_or_else(|| panic!("no thread {starts}"))
}

fn row_key(rt: &rune::Runtime<App>, starts: &str) -> String {
    format!("thread-{}", id_of(rt, starts).0)
}

fn alt_cmd() -> Mods {
    Mods { cmd: true, alt: true, ..Mods::default() }
}

fn alt_shift_cmd() -> Mods {
    Mods { cmd: true, alt: true, shift: true, ..Mods::default() }
}

#[test]
fn snoozed_threads_are_out_of_the_lists_and_wait_in_a_snoozed_fold_that_says_when_they_come_back() {
    for dark in [false, true] {
        let rt = runtime((1200.0, 800.0), dark, scene("threads-snoozed"));
        let k = keys(&rt);
        let (a, b) = (row_key(&rt, "Move the blog to the new layout"), row_key(&rt, "Tidy the footer links"));
        assert_eq!(k.iter().filter(|x| **x == a).count(), 1, "one row, in the Snoozed fold");
        assert!(k.contains(&"snoozed-fold".to_owned()) && k.contains(&"snoozed-list".to_owned()));
        let top = |key: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap().rect[1];
        assert!(top("snoozed-fold") > top("ws-ws_web-section"), "the fold is after the projects");
        assert!(top(&a) < top(&b), "the soonest to come back is first");
        let said = texts(&rt);
        assert!(said.iter().any(|t| t.starts_with("Snoozed until today")), "{said:?}");
        assert!(said.iter().any(|t| t.starts_with("Snoozed until tomorrow")), "{said:?}");
        let row = nodes(&rt.accessibility_json()).into_iter().find(|(_, n)| str_of(n, "name").starts_with("Move the blog")).map(|(_, n)| str_of(&n, "description").to_owned()).unwrap();
        assert!(row.contains("snoozed"), "announced as snoozed: {row}");
    }
}

#[test]
fn a_snoozed_thread_is_in_no_list_and_not_in_the_order() {
    let mut rt = runtime((1200.0, 800.0), false, scene("threads-snoozed"));
    let a = id_of(&rt, "Move the blog to the new layout");
    assert!(rt.state.thread_order().contains(&a), "the Snoozed fold is open here, so its rows are in the order");
    rt.update(|s, _| {
        s.settled_open.remove("snoozed");
    });
    assert!(!rt.state.thread_order().contains(&a), "shut, they are not");
    assert!(!rt.state.thread_groups().iter().any(|g| g.threads.iter().chain(g.settled.iter()).any(|t| t.id == a)), "no project lists it");
    assert!(!rt.state.pinned_group().is_some_and(|p| p.threads.iter().any(|t| t.id == a)));
    // No snooze, no fold.
    let rt = runtime((1200.0, 800.0), false, scene("threads-pinned"));
    assert!(!keys(&rt).contains(&"snoozed-fold".to_owned()));
}

#[test]
fn a_thread_back_from_a_snooze_says_so_quietly_and_is_announced_unread() {
    let rt = runtime((1200.0, 800.0), false, scene("threads-back-from-snooze"));
    assert!(texts(&rt).iter().any(|t| t.starts_with("Back from snooze")), "the mark is on its second line");
    let row = nodes(&rt.accessibility_json()).into_iter().find(|(_, n)| str_of(n, "name").starts_with("Add the spring launch banner")).map(|(_, n)| str_of(&n, "description").to_owned()).unwrap();
    assert!(row.contains("back from snooze") && row.contains("unread"), "{row}");
}

#[test]
fn the_row_menu_has_the_snooze_rows_and_every_row_shows_its_letter() {
    for dark in [false, true] {
        let rt = runtime((1200.0, 800.0), dark, scene("threads-snooze-menu"));
        let said = texts(&rt);
        for words in ["Pin to top", "Settle", "Mark as unread", "Archive", "Later today", "Tomorrow morning", "Next week", "Pick a time…", "Remove thread…"] {
            assert!(said.iter().any(|t| t == words), "the menu has {words}: {said:?}");
        }
        for letter in ["P", "S", "U", "A", "L", "T", "W", "Z"] {
            assert!(said.iter().any(|t| t == letter), "the letter {letter} is shown");
        }
    }
}

#[test]
fn a_snoozed_threads_menu_offers_unsnooze() {
    let mut rt = runtime((1200.0, 800.0), false, scene("threads-snoozed"));
    let id = id_of(&rt, "Move the blog to the new layout");
    rt.update(move |s, _| s.menu_open = Some(format!("thread-menu-{}", id.0)));
    settle(&mut rt);
    let said = texts(&rt);
    assert!(said.iter().any(|t| t == "Unsnooze") && !said.iter().any(|t| t == "Later today"), "{said:?}");
}

#[test]
fn letters_act_while_a_row_menu_is_open_and_do_nothing_otherwise() {
    let mut rt = runtime((1200.0, 800.0), false, scene("threads-snooze-menu"));
    // Z is Pick a time…: the panel opens.
    press(&mut rt, Key::Text("z".into()), Mods::default());
    assert!(rt.state.snooze_dialog.is_some(), "Z opens the panel");
    assert!(rt.state.menu_open.is_none(), "and shuts the menu");
    assert!(texts(&rt).iter().any(|t| t == "Snooze until…"));
    // A letter with no menu open is not ours.
    let before = rt.state.toasts.len();
    rt.update(|s, _| s.snooze_dialog = None);
    press(&mut rt, Key::Text("s".into()), Mods::default());
    assert_eq!(rt.state.toasts.len(), before);
    // S on a thread that works says why, as the menu's Settle does.
    let mut rt = runtime((1200.0, 800.0), false, scene("threads-pinned"));
    let id = id_of(&rt, "Make the hero image");
    rt.update(move |s, _| s.menu_open = Some(format!("thread-menu-{}", id.0)));
    press(&mut rt, Key::Text("s".into()), Mods::default());
    assert_eq!(rt.state.toasts.items().map(|(_, s)| s.title.clone()).collect::<Vec<_>>(), ["It is working. Settle it when it stops."]);
    // An unknown letter is left to the menu's own typeahead.
    rt.update(|s, _| s.toasts.clear());
    let id = id_of(&rt, "Write the pricing page");
    rt.update(move |s, _| s.menu_open = Some(format!("thread-menu-{}", id.0)));
    assert!(!rt.state.thread_menu_key("q"));
}

#[test]
fn alt_cmd_z_opens_the_pick_a_time_panel_for_the_thread_in_view_and_escape_closes_it() {
    let mut rt = runtime((1200.0, 800.0), false, scene("threads-pinned"));
    // Nothing in view: nothing happens.
    press(&mut rt, Key::Command('z'), alt_cmd());
    assert!(rt.state.snooze_dialog.is_none());
    let id = id_of(&rt, "Write the pricing page");
    rt.update({
        let id = id.clone();
        move |s, _| s.open_task_id(&id)
    });
    settle(&mut rt);
    press(&mut rt, Key::Command('z'), alt_cmd());
    let d = rt.state.snooze_dialog.clone().expect("the panel is open");
    assert_eq!((d.task, d.day, d.time.text.as_str()), (id, 1, "09:00"), "tomorrow at 09:00 to begin with");
    settle(&mut rt);
    for k in ["snooze-later", "snooze-tomorrow", "snooze-week", "snooze-time", "snooze-go", "snooze-cancel"] {
        assert!(keys(&rt).contains(&k.to_owned()), "the panel has {k}");
    }
    press(&mut rt, Key::Escape, Mods::default());
    assert!(rt.state.snooze_dialog.is_none(), "Escape closes it and snoozes nothing");
}

#[test]
fn the_panel_will_not_snooze_until_a_time_is_a_time() {
    let mut rt = runtime((1200.0, 800.0), false, scene("threads-snooze-dialog"));
    assert!(rt.state.snooze_dialog.is_some());
    rt.update(|s, _| s.snooze_dialog.as_mut().unwrap().time.text = "soon".into());
    rt.update(|s, _| s.finish_snooze_dialog());
    assert_eq!(rt.state.toasts.items().map(|(_, s)| s.title.clone()).collect::<Vec<_>>(), ["\"soon\" is not a time. Write it as 09:30."]);
    assert!(rt.state.snooze_dialog.is_some(), "the panel stays for another try");
    assert_eq!(rt.state.snooze_days().len(), 5);
    assert_eq!(&rt.state.snooze_days()[..2], ["Today", "Tomorrow"]);
}

#[test]
fn the_next_unread_key_walks_the_list_in_order_and_wraps() {
    let mut rt = runtime((1200.0, 800.0), false, scene("threads-pinned"));
    // Three threads are unread: in list order.
    let (a, b, c) = (id_of(&rt, "Write the pricing page"), id_of(&rt, "Make the hero image"), id_of(&rt, "Find out why the nightly build"));
    rt.update({
        let ids = [a.clone(), b.clone(), c.clone()];
        move |s, _| {
            for t in s.tasks.iter_mut() {
                t.last_read_ms = t.activity_ms + 1;
            }
            for id in &ids {
                if let Some(t) = s.tasks.iter_mut().find(|t| &t.id == id) {
                    t.last_read_ms = 0;
                }
            }
        }
    });
    let order = rt.state.unread_order();
    assert_eq!(order.len(), 3, "{order:?}");
    // Nothing open: ⌥⇧⌘↓ opens the first unread; the thread is read as it opens, so the next press moves on.
    press(&mut rt, Key::Down, alt_shift_cmd());
    assert_eq!(rt.state.open.as_ref(), Some(&order[0]));
    press(&mut rt, Key::Down, alt_shift_cmd());
    assert_eq!(rt.state.open.as_ref(), Some(&order[1]));
    press(&mut rt, Key::Down, alt_shift_cmd());
    assert_eq!(rt.state.open.as_ref(), Some(&order[2]));
    // None left: a quiet message, and the thread stays where it is.
    press(&mut rt, Key::Down, alt_shift_cmd());
    assert_eq!(rt.state.open.as_ref(), Some(&order[2]));
    assert_eq!(rt.state.toasts.items().map(|(_, s)| s.title.clone()).collect::<Vec<_>>(), ["Nothing unread"]);
    // Wrapping, and going up: with two unread again, the key from the last goes back round to the first.
    rt.update({
        let (x, y) = (order[0].clone(), order[1].clone());
        move |s, _| {
            for id in [&x, &y] {
                if let Some(t) = s.tasks.iter_mut().find(|t| &t.id == id) {
                    t.last_read_ms = 0;
                }
            }
        }
    });
    press(&mut rt, Key::Down, alt_shift_cmd());
    let first = rt.state.open.clone().unwrap();
    assert!(first == order[0] || first == order[1], "wrapped to the start of the list");
    let (x, y) = (order[0].clone(), order[1].clone());
    rt.update(move |s, _| {
        for id in [&x, &y] {
            if let Some(t) = s.tasks.iter_mut().find(|t| &t.id == id) {
                t.last_read_ms = 0;
            }
        }
    });
    press(&mut rt, Key::Up, alt_shift_cmd());
    assert!(rt.state.open.as_ref() != Some(&order[2]), "up goes back, wrapping the other way");
}

#[test]
fn the_jump_opens_a_folded_project_and_skips_snoozed_and_settled_threads() {
    let mut rt = runtime((1200.0, 800.0), false, scene("threads-snoozed"));
    let snoozed = id_of(&rt, "Move the blog to the new layout");
    rt.update(move |s, _| {
        for t in s.tasks.iter_mut() {
            t.last_read_ms = t.activity_ms + 1;
        }
        if let Some(t) = s.tasks.iter_mut().find(|t| t.id == snoozed) {
            t.last_read_ms = 0;
        }
        s.set_folded("ws_acme", true);
        let id = s.tasks.iter().find(|t| t.title.starts_with("Fix the contact form")).map(|t| t.id.clone()).unwrap();
        if let Some(t) = s.tasks.iter_mut().find(|t| t.id == id) {
            t.last_read_ms = 0;
        }
    });
    assert_eq!(rt.state.unread_order().len(), 1, "the snoozed one is not counted");
    press(&mut rt, Key::Down, alt_shift_cmd());
    let open = rt.state.open.clone().unwrap();
    assert_ne!(open, id_of(&rt, "Move the blog to the new layout"));
    let w = rt.state.tasks.iter().find(|t| t.id == open).unwrap().workspace.clone();
    assert!(!rt.state.folded.contains(&w), "its project is opened to show it");
}

#[test]
fn the_settled_fold_is_a_real_disclosure() {
    let mut rt = runtime((1200.0, 800.0), false, scene("threads-settled"));
    let fold = |rt: &rune::Runtime<App>| nodes(&rt.accessibility_json()).into_iter().map(|(_, n)| n).find(|n| str_of(n, "name") == "Settled" && str_of(n, "role") != "group").unwrap();
    let shut = fold(&rt);
    assert_eq!(str_of(&shut, "role"), "button", "{shut}");
    assert!(has(&shut, "states", "collapsed") && has(&shut, "actions", "expand"), "it says it is shut, and can expand: {shut}");
    assert!(str_of(&shut, "description").contains("thread"), "and how many are inside: {shut}");
    click(&mut rt, "ws-ws_web-settled");
    let open = nodes(&rt.accessibility_json()).into_iter().map(|(_, n)| n).find(|n| str_of(n, "name") == "Settled" && has(n, "states", "expanded"));
    assert!(open.is_some(), "pressed, one says it is open");
}

#[test]
fn the_overview_has_settle_and_snooze_buttons_for_a_done_thread() {
    let mut rt = runtime((1200.0, 800.0), false, scene("threads-pinned"));
    let id = id_of(&rt, "Write the pricing page");
    rt.update({
        let id = id.clone();
        move |s, _| {
            s.open_task_id(&id);
            if let Some(t) = s.tasks.iter_mut().find(|t| t.id == id) {
                t.status = neko_protocol::TaskStatus::Done;
                t.thread_status = neko_protocol::ThreadStatus::Idle;
            }
            s.open_overview();
        }
    });
    settle(&mut rt);
    let k = keys(&rt);
    assert!(k.contains(&"overview-settle".to_owned()) && k.contains(&"overview-snooze".to_owned()), "{:?}", k.iter().filter(|x| x.starts_with("overview") || x.starts_with("pane")).collect::<Vec<_>>());
}

#[test]
fn the_menu_and_the_shortcuts_page_list_the_new_keys() {
    let model = neko_app::menu::model(true, false, false, false);
    let line = |title: &str| model.iter().find(|i| i.title == title).map(|i| i.key.unwrap_or("-")).unwrap_or_else(|| panic!("no menu item {title}"));
    assert_eq!(line("Snooze…"), "alt+cmd+z");
    assert_eq!(line("Next Unread Thread"), "alt+shift+cmd+down");
    assert_eq!(line("Previous Unread Thread"), "alt+shift+cmd+up");
}
