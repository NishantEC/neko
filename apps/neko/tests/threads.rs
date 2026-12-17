//! The threads in the sidebar (docs/knowledge/threads.md, app-shell.md "The sidebar"): what each row says in words, the empty and
//! loading shapes, Home's Threads naming each project, opening a thread reading it, and the order that keeps a working row in its
//! place.

mod support;
use neko_protocol::{Change, Task, TaskId, ThreadStatus};
use support::*;

fn scene(name: &str) -> fn(&mut neko_app::state::App) {
    scenes().iter().find(|s| s.0 == name).unwrap().1
}

fn texts(rt: &rune::Runtime<neko_app::state::App>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|e| e.text).collect()
}

fn keys(rt: &rune::Runtime<neko_app::state::App>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|e| e.key).collect()
}

/// The accessibility description of the row of the thread whose title starts so.
fn described(rt: &rune::Runtime<neko_app::state::App>, title: &str) -> String {
    let all = nodes(&rt.accessibility_json());
    all.iter().find(|(_, n)| str_of(n, "role") == "list-box-option" && str_of(n, "name").starts_with(title)).map(|(_, n)| str_of(n, "description").to_owned()).unwrap_or_else(|| panic!("no row for {title}"))
}

#[test]
fn each_row_says_its_state_its_line_and_its_age_in_words() {
    let rt = runtime((1200.0, 800.0), false, scene("sparse-status"));
    let working = described(&rt, "Draft the release notes");
    assert!(working.starts_with("Working, 4m, in acme-api"), "its state, its age, its project: {working}");
    let failed = described(&rt, "Sync the changelog");
    assert!(failed.contains("Failed · Claude Code is not signed in."), "{failed}");
    let asks = described(&rt, "Find out why the nightly build");
    assert!(asks.contains("Waiting for you · Run cargo test"), "{asks}");
    let unread = described(&rt, "What changed this week");
    assert!(unread.starts_with("Unread"), "a finished thread nobody opened: {unread}");
    // The needs-you thread is first, then the rest by last activity.
    let t = texts(&rt);
    let from = t.iter().position(|x| x == "Threads").unwrap();
    let at = |s: &str| t.iter().skip(from).position(|x| x == s).unwrap_or_else(|| panic!("{s} in {t:?}"));
    assert!(at("Find out why the nightly build is slow") < at("Draft the release notes for 0.2") && at("Draft the release notes for 0.2") < at("Sync the changelog with the docs"), "{t:?}");
}

#[test]
fn no_row_is_led_by_a_cats_face() {
    let rt = runtime((1200.0, 800.0), false, scene("workspaces"));
    let k = keys(&rt);
    assert!(k.iter().any(|x| x.starts_with("thread-task_") && x.ends_with("-mark")), "a status mark leads each row");
    assert!(!k.iter().any(|x| x.starts_with("thread-task_") && x.ends_with("-face")), "no portrait on a thread row");
}

#[test]
fn with_no_thread_the_section_says_so_and_no_project_is_not_listed() {
    let rt = runtime((1200.0, 800.0), false, scene("sparse-empty"));
    assert!(keys(&rt).iter().any(|k| k == "side-no-threads") && texts(&rt).iter().any(|t| t == "No threads yet"), "Threads says there are none, and how to start one");
    assert!(!keys(&rt).iter().any(|k| k == "ws-default-card"), "an empty No project is not a card");
    assert!(keys(&rt).iter().any(|k| k == "ws-ws_acme-card"), "the project the person added is");
}

#[test]
fn the_start_up_sidebar_has_one_loading_line_then_one_empty_line_never_two_at_once() {
    let count = |rt: &rune::Runtime<neko_app::state::App>, what: &str| texts(rt).iter().filter(|t| t.as_str() == what).count();
    // The daemon's list is on its way: "Loading…" once, no card says there is nothing, no "No threads yet".
    let loading = runtime((1200.0, 800.0), false, |s: &mut neko_app::state::App| {
        (scene("sparse-empty"))(s);
        s.tasks_loaded = false;
        s.daemon = neko_app::state::Daemon::Starting;
    });
    assert_eq!(count(&loading, "Loading…"), 1, "{:?}", texts(&loading));
    assert_eq!(count(&loading, "No threads yet") + count(&loading, "Nothing open here"), 0, "{:?}", texts(&loading));
    // Loaded, with no thread anywhere: the one empty line; the project's card shows just its name.
    let empty = runtime((1200.0, 800.0), false, scene("sparse-empty"));
    assert_eq!(count(&empty, "No threads yet"), 1);
    assert_eq!(count(&empty, "Nothing open here"), 0, "{:?}", texts(&empty));
    assert_eq!(count(&empty, "Loading…"), 0, "{:?}", texts(&empty));
    assert!(keys(&empty).iter().any(|k| k == "ws-ws_acme-card"), "the project is still listed");
}

#[test]
fn homes_threads_cross_projects_and_name_each_and_a_card_does_not() {
    let rt = runtime((1200.0, 2400.0), false, scene("workspaces"));
    let k = keys(&rt);
    assert!(!k.iter().any(|x| x.starts_with("threads-view")), "the sidebar has no View menu: Home's Threads is one list by rank");
    let tops: Vec<&String> = k.iter().filter(|x| x.starts_with("top-task_") && !x["top-".len()..].contains('-')).collect();
    assert!(!tops.is_empty());
    for row in &tops {
        assert!(k.contains(&format!("{row}-project")), "{row} names its project");
    }
    let projects: std::collections::HashSet<String> = rt.elements().into_iter().filter(|e| e.key.as_deref().is_some_and(|x| x.starts_with("top-task_") && x.ends_with("-project"))).filter_map(|e| e.text).collect();
    assert!(projects.len() >= 2, "the list crosses projects: {projects:?}");
    assert!(projects.contains("acme-api"), "each row names its project: {projects:?}");
    // Under its project's card a row does not repeat the project.
    assert!(k.iter().any(|x| x.starts_with("thread-task_") && !x["thread-".len()..].contains('-')));
    assert!(!k.iter().any(|x| x.starts_with("thread-task_") && x.ends_with("-project")), "a card's rows leave the project out");
}

#[test]
fn the_ungrouped_choice_leaves_the_sidebar_as_it_is_and_orders_the_keys_as_one_list() {
    let rt = runtime((1200.0, 2400.0), true, scene("threads-ungrouped"));
    assert_eq!(rt.state.grouping, neko_app::threads::Grouping::None);
    let k = keys(&rt);
    assert!(k.iter().any(|x| x == "side-threads-list") && k.iter().any(|x| x == "ws-ws_acme-card"), "Home is the same: Threads, then the cards");
    // ⌃1 … ⌃9 walk the one list by last activity, what needs the person first.
    let order = rt.state.thread_order();
    let all = rt.state.ordered(rt.state.tasks.iter().filter(|t| t.listed() && !t.pinned && !t.archived && !t.snoozed() && !t.settled).collect());
    let all: Vec<_> = all.iter().map(|t| t.id.clone()).collect();
    assert!(order.len() >= 8 && all.starts_with(&order), "the one list's order (its first rows): {order:?} of {all:?}");
}

#[test]
fn opening_a_thread_reads_it_at_once() {
    let mut rt = runtime((1200.0, 2400.0), false, scene("workspaces"));
    let id = rt.state.tasks.iter().find(|t| t.title.starts_with("Find out why the nightly build")).map(|t| t.id.clone()).unwrap();
    assert!(rt.state.tasks.iter().find(|t| t.id == id).unwrap().unread());
    assert!(described(&rt, "Find out why the nightly build").contains("Unread"));
    click(&mut rt, &format!("thread-{}", id.0));
    assert!(!rt.state.tasks.iter().find(|t| t.id == id).unwrap().unread(), "opened, so read");
    assert!(!described(&rt, "Find out why the nightly build").contains("Unread"));
}

#[test]
fn a_working_thread_keeps_its_place_while_it_streams_and_moves_when_it_ends() {
    let mut a = neko_app::state::App::default();
    let mk = |id: &str, activity: i64| {
        let mut t = Task::blank(TaskId(id.into()), "default", "w", id, 1, None);
        t.activity_ms = activity;
        t.last_read_ms = activity;
        t
    };
    a.change(Change::TaskCreated { task: mk("older", 10) });
    a.change(Change::TaskCreated { task: mk("working", 20) });
    a.change(Change::TaskCreated { task: mk("newest", 30) });
    let order = |a: &neko_app::state::App| a.ordered(a.tasks.iter().collect()).iter().map(|t| t.id.0.clone()).collect::<Vec<_>>();
    assert_eq!(order(&a), ["newest", "working", "older"]);
    let mut w = mk("working", 20);
    w.thread_status = ThreadStatus::Working;
    w.status = neko_protocol::TaskStatus::Working;
    a.change(Change::TaskUpdated { task: w.clone() });
    // Another thread finishes after the working one began; the working one streams on past it.
    a.change(Change::TaskUpdated { task: mk("newest", 40) });
    w.activity_ms = 50;
    w.latest_line = "Reading the notes.".into();
    a.change(Change::TaskUpdated { task: w.clone() });
    assert_eq!(order(&a), ["newest", "working", "older"], "its words did not move its row");
    w.status = neko_protocol::TaskStatus::Done;
    w.thread_status = ThreadStatus::Idle;
    w.activity_ms = 60;
    a.change(Change::TaskUpdated { task: w });
    assert_eq!(order(&a), ["working", "newest", "older"], "the work ended: it takes the time it ended");
}

#[test]
fn what_arrives_in_the_open_thread_is_read_only_while_neko_is_in_front() {
    let mut a = neko_app::state::App::default();
    let mk = |activity: i64| {
        let mut t = Task::blank(TaskId("t".into()), "default", "w", "t", 1, None);
        t.last_read_ms = 5;
        t.activity_ms = activity;
        t
    };
    a.change(Change::TaskCreated { task: mk(5) });
    a.open_task_id(&TaskId("t".into()));
    a.front = false;
    a.change(Change::TaskUpdated { task: mk(9) });
    assert!(a.tasks[0].unread(), "Neko is behind another app: the person did not see it");
    a.front = true;
    a.change(Change::TaskUpdated { task: mk(12) });
    assert!(!a.tasks[0].unread(), "in front, with the thread in view: read as it arrives");
}
