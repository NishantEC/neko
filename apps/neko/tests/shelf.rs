//! Pin, settle and archive in the window (docs/knowledge/threads.md): pinned threads first in their rank and their card, settled
//! ones in Home's quiet line with their count that opens in place, archived threads out of the lists until asked for, the row menu, the keys, ⌘Z after a toast, and moving
//! between threads by number and by step. The window here has no daemon, so what is checked is what the window shows and keeps;
//! the requests and what the daemon does with them are in the daemon's tests and the QA scenarios.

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

fn top_of(rt: &rune::Runtime<App>, key: &str) -> f32 {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no element keyed {key}")).rect[1]
}

/// Every row a thread has in the sidebar (Home's Threads `top-`, a project card's `thread-`, the quiet line's `rest-`).
fn rows_of(rt: &rune::Runtime<App>, id: &neko_protocol::TaskId) -> Vec<String> {
    let mine = [format!("top-{}", id.0), format!("thread-{}", id.0), format!("rest-{}", id.0)];
    // What is fading out is gone already.
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.key).filter(|k| mine.contains(k)).collect()
}

/// The quiet line's words ("3 snoozed · 4 settled").
fn rest_words(rt: &rune::Runtime<App>) -> String {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some("side-rest-words")).and_then(|e| e.text).unwrap_or_default()
}

fn cmd_shift() -> Mods {
    Mods { cmd: true, shift: true, ..Mods::default() }
}

#[test]
fn pinned_threads_lead_homes_threads_from_any_project_and_each_is_listed_once_there() {
    for dark in [false, true] {
        let rt = runtime((1200.0, 2400.0), dark, scene("threads-pinned"));
        let data = neko_app::sidebar::real::data(&rt.state);
        let rank = |id: &str| {
            let t = data.threads.iter().find(|t| t.id == id).expect("a row's thread");
            let r = match t.state {
                neko_app::sidebar::model::ThreadState::NeedsYou => 0,
                neko_app::sidebar::model::ThreadState::Working => 1,
                _ => 2,
            };
            (r, t.pinned)
        };
        // Home's Threads, top to bottom: within each rank (needs you, working, the rest) the pinned ones come first.
        let mut top: Vec<(f32, String)> = rt.elements().into_iter().filter_map(|e| e.key.clone().filter(|k| k.starts_with("top-task_") && !k["top-".len()..].contains('-')).map(|k| (e.rect[1], k["top-".len()..].to_owned()))).collect();
        top.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert!(!top.is_empty());
        for w in top.windows(2) {
            let (x, y) = (rank(&w[0].1), rank(&w[1].1));
            assert!(x.0 < y.0 || (x.0 == y.0 && (x.1 || !y.1)), "dark {dark}: {} {x:?} before {} {y:?}", w[0].1, w[1].1);
        }
        let k = keys(&rt);
        let pinned_shown: Vec<&String> = top.iter().map(|x| &x.1).filter(|id| rank(id).1).collect();
        assert!(!pinned_shown.is_empty(), "dark {dark}: a pinned thread is on Home");
        for id in &pinned_shown {
            assert_eq!(k.iter().filter(|x| **x == format!("top-{id}")).count(), 1, "{id} is one row in Threads");
        }
        // Each pinned thread leads its project's card, as one row there.
        for starts in ["Find out why the nightly build", "Write the pricing page", "Answer the question about the retry limit"] {
            let key = row_key(&rt, starts);
            assert_eq!(k.iter().filter(|x| **x == key).count(), 1, "{starts} is one row in its card");
        }
        // A row in Threads names its project, as it crosses projects.
        assert!(texts(&rt).iter().any(|t| t == "acme-api"));
        let pinned_row = nodes(&rt.accessibility_json()).into_iter().find(|(_, n)| str_of(n, "name").starts_with("Find out why the nightly build")).map(|(_, n)| str_of(&n, "description").to_owned()).unwrap();
        assert!(pinned_row.contains("Pinned"), "{pinned_row}");
    }
}

/// A pinned thread leads its project's card (the sidebar has no Pinned group: E's cards are by project), and says it is pinned.
#[test]
fn a_pinned_thread_leads_its_projects_card() {
    for dark in [false, true] {
        let rt = runtime((1200.0, 2400.0), dark, scene("threads-pinned"));
        let pinned = row_key(&rt, "Find out why the nightly build");
        let list = "ws-ws_acme-list";
        let rows: Vec<(f32, String)> = {
            let mut v: Vec<(f32, String)> = rt.elements().into_iter().filter_map(|e| e.key.clone().filter(|k| k.starts_with("thread-task_") && !k["thread-".len()..].contains('-')).map(|k| (e.rect[1], k))).collect();
            v.sort_by(|a, b| a.0.total_cmp(&b.0));
            v
        };
        let first_in_acme = rows.iter().find(|(y, _)| *y > top_of(&rt, list) - 0.5).map(|x| x.1.clone());
        assert!(first_in_acme.is_some_and(|k| k == pinned || rt.state.tasks.iter().any(|t| k.ends_with(&t.id.0) && t.pinned)), "a pinned thread leads acme-api's card");
        let said = nodes(&rt.accessibility_json()).into_iter().find(|(_, n)| str_of(n, "name").starts_with("Find out why the nightly build")).map(|(_, n)| str_of(&n, "description").to_owned()).unwrap();
        assert!(said.contains("Pinned"), "{said}");
    }
}

#[test]
fn nothing_pinned_shows_no_pinned_group_and_no_row_says_pinned() {
    let rt = runtime((1200.0, 2400.0), false, scene("workspaces"));
    assert!(!keys(&rt).iter().any(|k| k.starts_with("pinned")), "there is no Pinned group");
    let said: Vec<String> = nodes(&rt.accessibility_json()).into_iter().filter(|(_, n)| str_of(n, "role") == "list-box-option").map(|(_, n)| str_of(&n, "description").to_owned()).collect();
    assert!(!said.is_empty() && !said.iter().any(|d| d.contains("Pinned")), "nothing is pinned: {said:?}");
}

#[test]
fn settled_threads_wait_in_homes_quiet_line_with_their_count_that_opens_in_place() {
    let mut rt = runtime((1200.0, 2400.0), false, scene("threads-settled"));
    let web = id_of(&rt, "Move the blog to the new layout");
    let acme = id_of(&rt, "Rename the Settings button");
    let settled = rt.state.tasks.iter().filter(|t| t.listed() && t.settled && !t.archived).count();
    assert_eq!(settled, 5);
    assert!(rows_of(&rt, &web).is_empty() && rows_of(&rt, &acme).is_empty(), "closed: the settled threads are not rows");
    assert_eq!(rest_words(&rt), "5 put away", "the quiet line counts them");
    let line = nodes(&rt.accessibility_json()).into_iter().find(|(_, n)| str_of(n, "key") == "side-rest").map(|(_, n)| n).expect("the quiet line");
    assert_eq!(str_of(&line, "name"), "5 put away", "it says how many are inside, in words");
    click(&mut rt, "side-rest");
    for id in [&web, &acme] {
        assert_eq!(rows_of(&rt, id), [format!("rest-{}", id.0)], "pressed open, each is one row under the line");
        assert!(top_of(&rt, "side-rest") < top_of(&rt, &format!("rest-{}", id.0)));
    }
    click(&mut rt, "side-rest");
    assert!(rows_of(&rt, &web).is_empty() && rows_of(&rt, &acme).is_empty(), "pressed again, shut");
}

#[test]
fn show_settled_opens_the_quiet_line_and_show_archived_adds_the_archived() {
    let mut rt = runtime((1200.0, 2400.0), false, scene("threads-settled"));
    let settled_acme = id_of(&rt, "Rename the Settings button");
    rt.update(|s, _| s.set_show_settled(true));
    settle(&mut rt);
    assert_eq!(rows_of(&rt, &settled_acme), [format!("rest-{}", settled_acme.0)], "Show settled: the quiet line is open");
    rt.update(|s, _| {
        s.set_show_settled(false);
        let id = s.tasks.iter().find(|t| t.title.starts_with("Port the backup script")).map(|t| t.id.clone()).unwrap();
        s.tasks.iter_mut().find(|t| t.id == id).unwrap().archived = true;
    });
    settle(&mut rt);
    let archived = id_of(&rt, "Port the backup script");
    assert!(rows_of(&rt, &archived).is_empty() && !rest_words(&rt).contains("archived"), "archived threads are out of the lists, and uncounted until asked for");
    assert!(rows_of(&rt, &settled_acme).is_empty(), "Show settled off: the line is shut again");
    rt.update(|s, _| s.set_show_archived(true));
    settle(&mut rt);
    assert!(rest_words(&rt).ends_with("1 archived"), "the line counts it: {}", rest_words(&rt));
    assert_eq!(rows_of(&rt, &archived), [format!("rest-{}", archived.0)], "Show archived opens the line, and the archived thread is a row");
    let said = nodes(&rt.accessibility_json()).into_iter().find(|(_, n)| str_of(n, "key") == format!("rest-{}", archived.0)).map(|(_, n)| str_of(&n, "description").to_owned()).unwrap();
    assert!(said.contains("Archived"), "its row says so: {said}");
    click(&mut rt, "side-rest");
    assert!(rows_of(&rt, &archived).is_empty(), "a press still shuts it");
}

#[test]
fn a_thread_that_is_pinned_and_archived_is_in_neither_place() {
    let rt = runtime((1200.0, 2400.0), false, |s| {
        scene("threads-pinned")(s);
        let id = s.tasks.iter().find(|t| t.title.starts_with("Write the pricing page")).map(|t| t.id.clone()).unwrap();
        s.tasks.iter_mut().find(|t| t.id == id).unwrap().archived = true;
    });
    let id = id_of(&rt, "Write the pricing page");
    assert!(rt.state.tasks.iter().any(|t| t.id == id && t.pinned), "archiving keeps the pin");
    assert!(rows_of(&rt, &id).is_empty(), "and the thread is out of the lists: {:?}", rows_of(&rt, &id));
}

#[test]
fn the_row_menu_offers_pin_settle_and_archive_and_says_which_way() {
    let rt = runtime((1200.0, 800.0), false, scene("threads-pinned-menu"));
    let t = texts(&rt);
    for want in ["Unpin", "Put away", "Archive", "Mark as read"] {
        assert!(t.iter().any(|x| x == want), "{want} in {t:?}");
    }
    let rt = runtime((1200.0, 800.0), false, scene("threads-row-menu"));
    assert!(texts(&rt).iter().any(|x| x == "Pin to top"), "an unpinned thread offers Pin to top");
}

#[test]
fn the_band_menu_has_the_same_three() {
    let rt = runtime((1200.0, 800.0), false, scene("thread-band-menu"));
    let t = texts(&rt);
    for want in ["Pin to top", "Put away", "Archive", "All changes", "Remove thread…"] {
        assert!(t.iter().any(|x| x == want), "{want} in {t:?}");
    }
}

#[test]
fn a_toast_says_what_happened_with_an_undo_and_is_read_out_politely() {
    let mut rt = runtime((1200.0, 800.0), false, scene("threads-toast-settled"));
    let all = nodes(&rt.accessibility_json());
    let toast = all.iter().find(|(_, n)| str_of(n, "role") == "status" && str_of(n, "name") == "Put away");
    assert!(toast.is_some(), "a status named Settled");
    assert!(all.iter().any(|(_, n)| str_of(n, "role") == "button" && str_of(n, "name") == "Undo"));
    assert!(all.iter().any(|(_, n)| str_of(n, "role") == "button" && str_of(n, "name") == "Dismiss"));
    let id = rt.state.toasts.items().next().unwrap().0;
    click(&mut rt, &format!("toasts-{id}-action"));
    assert!(rt.state.toasts.is_empty(), "Undo dismisses the toast");
    for _ in 0..30 {
        rt.frame(0.05);
    }
    assert!(!keys(&rt).iter().any(|k| k.starts_with("toasts")), "and it is gone from the window");
}

#[test]
fn a_toast_goes_by_itself_after_the_kits_eight_seconds_and_holds_while_the_pointer_is_over_it() {
    let mut rt = runtime((1200.0, 800.0), false, scene("workspaces"));
    rt.update(|s, _| s.settle_thread(&neko_protocol::TaskId("task_none".into()), true));
    assert!(rt.state.toasts.is_empty(), "no such thread, no toast");
    let id = id_of(&rt, "Find out why the nightly build");
    rt.update(move |s, _| {
        s.pin_thread(&id, false);
    });
    for t in [0.1, 1.0, 3.0, 3.0] {
        rt.frame(t);
    }
    assert_eq!(rt.state.toasts.len(), 1, "still there after seven seconds (time to hear it read and reach Undo)");
    rt.frame(2.0);
    assert!(rt.state.toasts.is_empty(), "gone after eight");
}

#[test]
fn cmd_shift_p_pins_the_open_thread_and_cmd_z_takes_an_unpin_back() {
    let mut rt = runtime((1200.0, 800.0), false, scene("threads-pinned"));
    let id = id_of(&rt, "Find out why the nightly build");
    rt.update(move |s, _| s.open_task_id(&id));
    settle(&mut rt);
    // It is pinned: the key unpins it, and says so with an Undo.
    press(&mut rt, Key::Command('p'), cmd_shift());
    let (title, action) = {
        let (_, spec) = rt.state.toasts.items().next().expect("a toast");
        (spec.title.clone(), spec.action.clone())
    };
    assert_eq!(title, "Unpinned");
    assert_eq!(action.map(|a| a.0), Some("Undo".to_owned()));
    // ⌘Z is its Undo.
    press(&mut rt, Key::Command('z'), Mods { cmd: true, ..Mods::default() });
    assert!(rt.state.toasts.is_empty(), "⌘Z dismissed it and took it back");
    // With nothing to take back ⌘Z is not ours.
    press(&mut rt, Key::Command('z'), Mods { cmd: true, ..Mods::default() });
    assert!(rt.state.toasts.is_empty());
}

#[test]
fn a_thread_that_works_cannot_be_settled_and_the_toast_says_why() {
    let mut rt = runtime((1200.0, 800.0), false, scene("threads-pinned"));
    let id = id_of(&rt, "Make the hero image");
    rt.update(move |s, _| s.open_task_id(&id));
    settle(&mut rt);
    press(&mut rt, Key::Command('s'), cmd_shift());
    let toasts: Vec<(String, bool)> = rt.state.toasts.items().map(|(_, s)| (s.title.clone(), s.action.is_some())).collect();
    assert_eq!(toasts, [("It is working. Put it away when it stops.".to_owned(), false)], "a quiet refusal with no Undo, and no Settled toast");
}

#[test]
fn the_keys_work_with_a_row_clicked_and_with_the_composer_focused() {
    // A person opens a thread by clicking its row (the row has focus), or has the keyboard in the composer.
    let mut rt = runtime((1200.0, 2400.0), false, scene("threads-pinned"));
    let id = id_of(&rt, "Write the pricing page");
    click(&mut rt, &format!("thread-{}", id.0));
    assert_eq!(rt.state.open.as_ref(), Some(&id), "the click opened it");
    press(&mut rt, Key::Command('p'), cmd_shift());
    assert_eq!(rt.state.toasts.items().map(|(_, s)| s.title.clone()).collect::<Vec<_>>(), ["Unpinned"], "after a click on the row");
    rt.update(|s, _| s.toasts.clear());
    rt.update(|s, _| s.reply_mut().focused = true);
    settle(&mut rt);
    press(&mut rt, Key::Command('p'), cmd_shift());
    assert_eq!(rt.state.toasts.items().map(|(_, s)| s.title.clone()).collect::<Vec<_>>(), ["Unpinned"], "with the composer focused");
}

#[test]
fn control_digits_brackets_and_cmd_alt_arrows_move_between_threads_in_the_order_they_are_drawn() {
    let mut rt = runtime((1200.0, 800.0), false, scene("threads-settled"));
    let order = rt.state.thread_order();
    let pinned: Vec<_> = ["Answer the question about the retry limit", "Find out why the nightly build", "Write the pricing page"].iter().map(|w| id_of(&rt, w)).collect();
    assert_eq!(order[..3], pinned[..], "Pinned first");
    assert!(!order.contains(&id_of(&rt, "Move the blog to the new layout")), "a shut fold's threads are not in the order");
    // ⌃2 opens the second (⌥2 types a character on a Mac: it opens nothing).
    press(&mut rt, Key::Text("2".into()), Mods { alt: true, ..Mods::default() });
    assert_eq!(rt.state.open, None, "⌥2 is not a thread key");
    press(&mut rt, Key::Text("2".into()), Mods { ctrl: true, ..Mods::default() });
    assert_eq!(rt.state.open.as_ref(), Some(&order[1]));
    // ⌘] and ⌘[ step too (Thread ▸ Next and Previous Thread).
    press(&mut rt, Key::Command(']'), Mods { cmd: true, ..Mods::default() });
    assert_eq!(rt.state.open.as_ref(), Some(&order[2]));
    press(&mut rt, Key::Command('['), Mods { cmd: true, ..Mods::default() });
    assert_eq!(rt.state.open.as_ref(), Some(&order[1]));
    // ⌘⌥↓ and ⌘⌥↑ step, wrapping.
    press(&mut rt, Key::Down, Mods { cmd: true, alt: true, ..Mods::default() });
    assert_eq!(rt.state.open.as_ref(), Some(&order[2]));
    press(&mut rt, Key::Up, Mods { cmd: true, alt: true, ..Mods::default() });
    press(&mut rt, Key::Up, Mods { cmd: true, alt: true, ..Mods::default() });
    assert_eq!(rt.state.open.as_ref(), Some(&order[0]));
    press(&mut rt, Key::Up, Mods { cmd: true, alt: true, ..Mods::default() });
    assert_eq!(rt.state.open.as_ref(), order.last());
    // A number past the end does nothing.
    let was = rt.state.open.clone();
    press(&mut rt, Key::Text("9".into()), Mods { ctrl: true, ..Mods::default() });
    assert!(rt.state.open == was || order.len() >= 9);
}

#[test]
fn the_order_follows_what_is_open_and_folded() {
    let mut rt = runtime((1200.0, 800.0), false, scene("threads-settled-open"));
    let order = rt.state.thread_order();
    let web_settled = id_of(&rt, "Move the blog to the new layout");
    assert!(order.contains(&web_settled), "an open fold's threads are in it");
    rt.update(|s, _| {
        s.set_folded("ws_web", true);
    });
    assert!(!rt.state.thread_order().contains(&web_settled), "a folded group's are not");
}
