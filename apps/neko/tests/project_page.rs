//! The Project page (docs/knowledge/projects.md): its sections, its plain empty states, and that it moves with the app's own events,
//! a run starting and ending, with nothing polled. Opened from the sidebar's name (the chevron still folds), from the project's menu
//! and from ⌘K.

mod support;
use neko_app::state::App;
use neko_protocol::{Change, Task, TaskStatus, ThreadStatus};
use support::*;

fn scene(name: &str) -> fn(&mut App) {
    scenes().iter().find(|s| s.0 == name).unwrap_or_else(|| panic!("no scene {name}")).1
}

fn texts(rt: &rune::Runtime<App>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|e| e.text).collect()
}

fn has_text(rt: &rune::Runtime<App>, words: &str) -> bool {
    texts(rt).iter().any(|t| t == words)
}

fn text_of(rt: &rune::Runtime<App>, key: &str) -> String {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.text).unwrap_or_else(|| panic!("no text keyed {key}"))
}

fn exists(rt: &rune::Runtime<App>, key: &str) -> bool {
    rt.find(key).is_some()
}

fn working(rt: &rune::Runtime<App>) -> Task {
    rt.state.tasks.iter().find(|t| t.title.starts_with("Make the retry limit")).cloned().unwrap()
}

#[test]
fn the_page_has_its_five_sections_in_order_and_says_what_the_folder_brings() {
    for size in SIZES {
        for dark in [false, true] {
            let rt = runtime(size, dark, scene("project-page"));
            for words in ["Running now", "Cats here", "Threads", "Rounds here", "What it brings"] {
                assert!(has_text(&rt, words), "{words} at {size:?}");
            }
            let y = |k: &str| rt.find(k).unwrap_or_else(|| panic!("no {k}")).1;
            let order = ["project-running", "project-cats", "project-threads", "project-rounds", "project-brings"].map(y);
            assert!(order.windows(2).all(|w| w[0] < w[1]), "sections out of order: {order:?}");
            assert_eq!(text_of(&rt, "project-brings-skills-value"), "17 (from .claude/skills)");
            assert_eq!(text_of(&rt, "project-brings-claude-md-value"), "yes");
            assert_eq!(text_of(&rt, "project-brings-mcp-value"), "7 (3 approved, 4 waiting)");
            assert_eq!(text_of(&rt, "project-brings-settings-value"), "yes (.claude/settings.json)");
            assert!(exists(&rt, "project-brings-review"), "a way to approve");
            assert!(text_of(&rt, "project-brings-note").contains("need no approval"));
            assert!(exists(&rt, "project-new-thread"));
        }
    }
}

#[test]
fn running_now_lists_the_working_thread_with_its_line_and_the_cats_with_their_state() {
    let rt = runtime((1200.0, 800.0), false, scene("project-page"));
    assert_eq!(text_of(&rt, &format!("project-running-{}-line", working(&rt).id.0)), "Running the tests for retry.rs.");
    assert_eq!(text_of(&rt, "project-running-cat-cat_tofu-words"), "working");
    assert!(!exists(&rt, "project-running-cat-cat_mochi-words"), "a napping cat is under Cats here only");
    assert!(!exists(&rt, "project-running-empty"));
}

#[test]
fn a_project_with_nothing_in_it_says_so_in_plain_words() {
    let rt = runtime((1200.0, 800.0), false, scene("project-page-empty"));
    assert_eq!(text_of(&rt, "project-running-empty"), "Nothing is running here. A thread you start in this project shows here while it works.");
    assert_eq!(text_of(&rt, "project-cats-empty"), "No cat has worked here yet. A cat that works in this project is listed here.");
    assert_eq!(text_of(&rt, "project-threads-empty"), "No threads in this project yet. Start one from New thread.");
    assert!(text_of(&rt, "project-rounds-empty").starts_with("No rounds here."));
    assert_eq!(text_of(&rt, "project-brings-mcp-value"), "none (no .mcp.json servers)");
    assert!(!exists(&rt, "project-brings-review"), "nothing to review");
}

#[test]
fn the_page_moves_when_a_run_starts_and_ends_with_no_request_of_its_own() {
    let mut rt = runtime((1200.0, 800.0), false, scene("project-page"));
    let id = working(&rt).id;
    // The run ends: the thread leaves Running now, stays under Threads, and its cat naps.
    let mut done = working(&rt);
    done.status = TaskStatus::Done;
    done.thread_status = ThreadStatus::Idle;
    rt.update(move |s, _| s.change(Change::TaskUpdated { task: done.clone() }));
    settle(&mut rt);
    assert!(!exists(&rt, &format!("project-running-{}", id.0)), "a finished thread is not running");
    assert!(exists(&rt, &format!("project-thread-{}", id.0)), "it is still in Threads");
    assert!(!exists(&rt, "project-running-cat-cat_tofu-words"), "a cat with nothing on here and no round here is not running");
    assert_eq!(text_of(&rt, "project-cat-cat_tofu-words"), "napping", "but it is still one of the cats here");
    // A run starts again: it is back at once.
    let mut again = working(&rt);
    again.status = TaskStatus::Working;
    again.thread_status = ThreadStatus::Working;
    rt.update(move |s, _| s.change(Change::TaskUpdated { task: again.clone() }));
    settle(&mut rt);
    assert!(exists(&rt, &format!("project-running-{}", id.0)));
    assert_eq!(text_of(&rt, "project-running-cat-cat_tofu-words"), "working");
    // A thread in another project does not show here.
    let mut other = working(&rt);
    other.id = neko_protocol::TaskId("task_00000000000000000000000099".into());
    other.title = "Unrelated work".into();
    other.workspace = "ws_web".into();
    let other_id = other.id.0.clone();
    rt.update(move |s, _| s.change(Change::TaskCreated { task: other.clone() }));
    settle(&mut rt);
    // (The sidebar lists it under its own project; this page does not.)
    assert!(!exists(&rt, &format!("project-thread-{other_id}")) && !exists(&rt, &format!("project-running-{other_id}")));
}

#[test]
fn the_sidebar_name_opens_the_page_and_the_chevron_only_folds() {
    let mut rt = runtime((1200.0, 800.0), false, |s| {
        scene("project-page")(s);
        s.project_open = None;
    });
    assert!(rt.state.project_open.is_none());
    click(&mut rt, "ws-ws_acme-fold");
    assert!(rt.state.project_open.is_none(), "the chevron folds, it does not open");
    assert!(rt.state.folded.contains("ws_acme"));
    click(&mut rt, "ws-ws_acme-fold");
    assert!(!rt.state.folded.contains("ws_acme"));
    click(&mut rt, "ws-ws_acme-open");
    assert_eq!(rt.state.project_open.as_deref(), Some("ws_acme"));
    assert_eq!(rt.state.window_title(), "acme-api — project");
    assert!(has_text(&rt, "Running now"));
}

#[test]
fn opening_anything_else_leaves_the_page_and_a_removed_project_has_no_page() {
    let mut rt = runtime((1200.0, 800.0), false, scene("project-page"));
    rt.update(|s, _| s.open_rounds());
    settle(&mut rt);
    assert!(rt.state.project_open.is_none());
    rt.update(|s, _| s.open_project("ws_acme"));
    settle(&mut rt);
    assert_eq!(rt.state.project_open.as_deref(), Some("ws_acme"));
    // The project leaves the list: the page goes with it.
    let mut gone = rt.state.workspace_of("ws_acme").cloned().unwrap();
    gone.removed_ms = Some(rt.state.now_ms);
    rt.update(move |s, _| s.change(Change::WorkspaceUpdated { workspace: gone.clone() }));
    settle(&mut rt);
    assert!(rt.state.project_open.is_none());
    // General has no page.
    rt.update(|s, _| s.open_project(neko_protocol::GENERAL));
    assert!(rt.state.project_open.is_none());
}

#[test]
fn command_k_lists_the_project_as_open_project_and_return_opens_its_page() {
    let mut rt = runtime((1200.0, 800.0), false, |s| {
        scene("project-page")(s);
        s.project_open = None;
    });
    rt.update(|s, _| s.palette_choose("project:ws_acme", false));
    settle(&mut rt);
    assert_eq!(rt.state.project_open.as_deref(), Some("ws_acme"));
    assert!(has_text(&rt, "Running now"));
}

#[test]
fn a_napping_cat_is_listed_under_cats_here_and_never_under_running_now() {
    let rt = runtime((1200.0, 800.0), false, scene("project-page"));
    assert!(!exists(&rt, "project-running-cat-cat_mochi"), "mochi naps until 18:00: not running");
    assert_eq!(text_of(&rt, "project-cat-cat_mochi-words"), "napping until 18:00");
    assert!(exists(&rt, "project-running-cat-cat_tofu"), "tofu's thread is working");
}

#[test]
fn a_project_card_with_eight_servers_shows_its_answers_without_scrolling_and_folds_the_list() {
    for size in SIZES {
        let mut rt = runtime(size, false, scene("needs-you-project-mcp-many"));
        let key = "need-project-mcp:ws_acme";
        for button in ["approve", "review", "decline"] {
            let k = format!("{key}-{button}");
            let (_, y) = rt.find(&k).unwrap_or_else(|| panic!("no {k} at {size:?}"));
            assert!(y > 0.0 && y < size.1 - 24.0, "{k} is at y={y}, below the fold of {size:?}");
        }
        let shown = (0..8).filter(|i| exists(&rt, &format!("{key}-server-{i}-runs"))).count();
        assert_eq!(shown, 3, "three servers, then the rest behind a button, at {size:?}");
        assert!(has_text(&rt, "and 5 more"));
        // The button is a press at the wide size; in the small window it is below the fold with the servers (the page scrolls), so
        // its action is taken directly.
        if size.0 > 1000.0 {
            click(&mut rt, &format!("{key}-more"));
        } else {
            rt.update(|s, _| s.flip("need-project-mcp:ws_acme-servers-all"));
            settle(&mut rt);
        }
        assert!((0..8).all(|i| exists(&rt, &format!("{key}-server-{i}-runs"))), "all eight once opened");
        assert!(has_text(&rt, "Show fewer"));
    }
}

#[test]
fn arriving_on_a_project_card_shows_no_focus_ring() {
    let rt = runtime((1200.0, 800.0), false, scene("needs-you-project-mcp"));
    assert!(rt.state.focus_quiet || rt.state.focus_next.is_none(), "a card answered only by a press has no arrival ring");
}
