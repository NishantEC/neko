//! Snooze, settle and the next unread thread in the window (docs/knowledge/threads.md): snoozed threads out of the lists and under
//! Home's quiet line, "Back from snooze" on a row, the row menu's snooze rows and letters, the Pick a time panel, the quiet line as a
//! real disclosure, the keys (⌥⌘Z, ⌥⇧⌘↓ and ⌥⇧⌘↑) and the setting. The window here has no daemon, so what is checked is what the window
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

/// Every row a thread has in the sidebar (Home's Threads `top-`, a project card's `thread-`, the quiet line's `rest-`), not fading out.
fn rows_of(rt: &rune::Runtime<App>, id: &neko_protocol::TaskId) -> Vec<String> {
    let mine = [format!("top-{}", id.0), format!("thread-{}", id.0), format!("rest-{}", id.0)];
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.key).filter(|k| mine.contains(k)).collect()
}

fn alt_cmd() -> Mods {
    Mods { cmd: true, alt: true, ..Mods::default() }
}

fn alt_shift_cmd() -> Mods {
    Mods { cmd: true, alt: true, shift: true, ..Mods::default() }
}

#[test]
fn snoozed_threads_are_out_of_the_lists_and_wait_in_homes_quiet_line_that_says_when_they_come_back() {
    for dark in [false, true] {
        let mut rt = runtime((1200.0, 2400.0), dark, scene("threads-snoozed"));
        let (a, b) = (id_of(&rt, "Move the blog to the new layout"), id_of(&rt, "Tidy the footer links"));
        assert!(rows_of(&rt, &a).is_empty() && rows_of(&rt, &b).is_empty(), "out of the lists while the line is shut");
        let words = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("side-rest-words")).and_then(|e| e.text).unwrap_or_default();
        assert_eq!(words, "2 snoozed", "the quiet line counts them");
        click(&mut rt, "side-rest");
        assert_eq!(rows_of(&rt, &a), [format!("rest-{}", a.0)], "one row, under the quiet line");
        assert_eq!(rows_of(&rt, &b), [format!("rest-{}", b.0)]);
        let top = |key: &str| rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap().rect[1];
        let last_card = rt.elements().into_iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("ws-") && k.ends_with("-card"))).map(|e| e.rect[1]).fold(f32::MIN, f32::max);
        assert!(top("side-rest") > last_card, "the line is after the projects");
        assert!(top(&format!("rest-{}", a.0)) < top(&format!("rest-{}", b.0)), "the soonest to come back is first");
        let said = texts(&rt);
        assert!(said.iter().any(|t| t.starts_with("Snoozed until today")), "{said:?}");
        assert!(said.iter().any(|t| t.starts_with("Snoozed until tomorrow")), "{said:?}");
        let row = nodes(&rt.accessibility_json()).into_iter().find(|(_, n)| str_of(n, "name").starts_with("Move the blog")).map(|(_, n)| str_of(&n, "description").to_owned()).unwrap();
        assert!(row.contains("Snoozed until today"), "announced as snoozed, with when: {row}");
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
    // Nothing snoozed or settled, no quiet line.
    let rt = runtime((1200.0, 2400.0), false, scene("threads-pinned"));
    assert!(!keys(&rt).contains(&"side-rest".to_owned()) && !keys(&rt).contains(&"snoozed-fold".to_owned()));
}

#[test]
fn a_thread_back_from_a_snooze_says_so_quietly_and_is_announced_unread() {
    // Its card shows every thread (it came back behind newer ones, past "and N more").
    let rt = runtime((1200.0, 2400.0), false, |s| {
        scene("threads-back-from-snooze")(s);
        s.side_open.insert(neko_app::sidebar::model::more_key("ws_web"));
    });
    assert!(texts(&rt).iter().any(|t| t.starts_with("Back from snooze")), "the mark is on its second line: {:?}", texts(&rt));
    let row = nodes(&rt.accessibility_json()).into_iter().find(|(_, n)| str_of(n, "name").starts_with("Add the spring launch banner")).map(|(_, n)| str_of(&n, "description").to_owned()).unwrap();
    assert!(row.contains("Back from snooze") && row.contains("Unread"), "{row}");
}

#[test]
fn the_row_menu_has_the_snooze_rows_and_every_row_shows_its_letter() {
    for dark in [false, true] {
        // The menu opens from the thread's row: its card is opened past "and N more", so the row is drawn.
        let rt = runtime((1200.0, 2400.0), dark, |s| {
            scene("threads-snooze-menu")(s);
            s.side_open.insert(neko_app::sidebar::model::more_key("ws_web"));
        });
        let said = texts(&rt);
        for words in ["Pin to top", "Put away", "Mark as unread", "Archive", "Snooze…", "Remove thread…"] {
            assert!(said.iter().any(|t| t == words), "the menu has {words}: {said:?}");
        }
        for letter in ["P", "S", "U", "A", "Z"] {
            assert!(said.iter().any(|t| t == letter), "the letter {letter} is shown");
        }
    }
}

#[test]
fn a_snoozed_threads_menu_offers_unsnooze() {
    let mut rt = runtime((1200.0, 2400.0), false, scene("threads-snoozed"));
    let id = id_of(&rt, "Move the blog to the new layout");
    // Its row is under the quiet line; a right-click on it opens its menu.
    click(&mut rt, "side-rest");
    // Past the rows' fade in, so the pointer meets them.
    for _ in 0..3 {
        rt.frame(0.3);
    }
    let (x, y) = rt.find(&format!("rest-{}", id.0)).expect("its row");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(&mut rt);
    assert_eq!(rt.state.menu_open.as_deref(), Some(format!("thread-menu-{}", id.0).as_str()));
    let said = texts(&rt);
    assert!(said.iter().any(|t| t == "Unsnooze") && !said.iter().any(|t| t == "Snooze…"), "{said:?}");
}

#[test]
fn letters_act_while_a_row_menu_is_open_and_do_nothing_otherwise() {
    let mut rt = runtime((1200.0, 800.0), false, scene("threads-snooze-menu"));
    // Z is Snooze…: the panel opens.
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
    assert_eq!(rt.state.toasts.items().map(|(_, s)| s.title.clone()).collect::<Vec<_>>(), ["It is working. Put it away when it stops."]);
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
fn the_quiet_line_is_a_real_disclosure() {
    let mut rt = runtime((1200.0, 2400.0), false, scene("threads-settled"));
    let line = |rt: &rune::Runtime<App>| nodes(&rt.accessibility_json()).into_iter().map(|(_, n)| n).find(|n| str_of(n, "key") == "side-rest").unwrap();
    let shut = line(&rt);
    assert_eq!(str_of(&shut, "role"), "button", "{shut}");
    assert!(has(&shut, "states", "collapsed") && has(&shut, "actions", "expand"), "it says it is shut, and can expand: {shut}");
    assert_eq!(str_of(&shut, "name"), "5 put away", "and how many are inside: {shut}");
    click(&mut rt, "side-rest");
    assert!(has(&line(&rt), "states", "expanded"), "pressed, it says it is open");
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
    let model = neko_app::menu::model(&neko_app::keymap::Keymap::default(), true, false, false, false);
    let line = |title: &str| model.iter().find(|i| i.title == title).map(|i| i.key.clone().unwrap_or_else(|| "-".to_owned())).unwrap_or_else(|| panic!("no menu item {title}"));
    assert_eq!(line("Snooze…"), "alt+cmd+z");
    assert_eq!(line("Next Unread Thread"), "alt+shift+cmd+down");
    assert_eq!(line("Previous Unread Thread"), "alt+shift+cmd+up");
}
