//! The terminal and dev-server tabs in the app (docs/knowledge/terminal.md): drawn from fixture screens in every size and theme, the
//! tabs a thread keeps when another is looked at, "Send output to Claude" filling the message box without sending, and the dev
//! server's second Start asking first. No daemon: what is pressed is the window's own state.

mod support;
use neko_app::pane::Tab;
use neko_app::state::App;
use neko_protocol::TerminalId;
use rune::Runtime;
use support::*;

fn scene(name: &str) -> fn(&mut App) {
    scenes().iter().find(|s| s.0 == name).unwrap().1
}

fn texts(rt: &Runtime<App>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|e| e.text.clone()).collect()
}

fn keyed(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key))
}

#[test]
fn a_shell_is_drawn_row_by_row_in_every_size_and_theme() {
    for (size, dark) in [((1200.0, 800.0), false), ((1200.0, 800.0), true), ((760.0, 560.0), false)] {
        let mut rt = runtime(size, dark, scene("terminal-shell"));
        // A narrow window shows the pane as a sheet, which opens when the person presses its button.
        rt.update(|s, _| s.pane.sheet = true);
        settle(&mut rt);
        for k in ["term-new", "term-send", "term-open-app"] {
            assert!(keyed(&rt, k), "{k} at {size:?} dark {dark}");
        }
        assert!(keyed(&rt, "term-grid-term_1"), "the grid has a key a focus request can name");
    }
}

#[test]
fn a_dev_server_shows_its_address_as_a_link_and_stop_and_restart() {
    for dark in [false, true] {
        let rt = runtime((1200.0, 800.0), dark, scene("terminal-dev-running"));
        assert!(keyed(&rt, "dev-open") && keyed(&rt, "dev-restart") && keyed(&rt, "dev-stop"));
        assert!(!keyed(&rt, "dev-start"));
        assert!(texts(&rt).iter().any(|x| x == "npm run dev"));
        let rt = runtime((1200.0, 800.0), dark, scene("terminal-dev-stopped"));
        assert!(keyed(&rt, "dev-start") && !keyed(&rt, "dev-stop"), "a stopped one offers Start");
        assert!(texts(&rt).iter().any(|x| x.contains("Its output stays here")), "{:?}", texts(&rt));
    }
}

#[test]
fn a_second_start_asks_before_it_stops_the_first() {
    let mut rt = runtime((1200.0, 800.0), false, scene("terminal-dev-replace"));
    assert!(keyed(&rt, "dev-replace-yes") && keyed(&rt, "dev-replace-no"));
    click(&mut rt, "dev-replace-no");
    for _ in 0..40 {
        rt.frame(0.05);
    }
    rt.update(|s, _| assert!(s.term.confirm_replace.is_none(), "the press reached the button"));
    assert!(!keyed(&rt, "dev-replace-yes"), "Keep it closes the question");
}

#[test]
fn overview_offers_the_terminal_and_what_start_would_run() {
    let rt = runtime((1200.0, 800.0), false, scene("terminal-overview"));
    assert!(keyed(&rt, "pane-terminal-open") && keyed(&rt, "pane-dev-start"));
    assert!(texts(&rt).iter().any(|x| x == "Dev server: pnpm run dev"), "{:?}", texts(&rt));
}

#[test]
fn terminals_stay_when_another_thread_is_looked_at() {
    let mut rt = runtime((1200.0, 800.0), false, scene("terminal-shell"));
    rt.update(|s, _| {
        let root = s.pane_root().unwrap();
        let other = s.tasks.iter().find(|t| t.id != root && t.subagent.is_none()).unwrap().id.clone();
        let term = TerminalId("term_1".into());
        s.open_task_id(&other);
        assert!(s.tabs_of(&other).iter().all(|t| !matches!(t, Tab::Terminal(_))), "another thread has none of them");
        s.open_task_id(&root);
        assert!(s.tabs_of(&root).contains(&Tab::Terminal(term.clone())), "the shell is still its tab");
        assert!(s.term.screens.contains_key(&term), "and its screen");
        assert_eq!(s.tab_of(&root), Tab::Terminal(term), "and it is the tab chosen");
    });
}

#[test]
fn send_output_to_claude_fills_the_message_box_and_sends_nothing() {
    let mut rt = runtime((1200.0, 800.0), false, scene("terminal-shell"));
    rt.update(|s, _| {
        let root = s.pane_root().unwrap();
        let id = TerminalId("term_1".into());
        let tasks_before = s.tasks.len();
        s.term.selection = Some("AssertionError: expected 12.5 to be 12.55".into());
        s.send_output_to_claude(&root, &id);
        let text = s.replies.get(&root).unwrap().text.clone();
        assert_eq!(text, "Output from the terminal (selected):\n```\nAssertionError: expected 12.5 to be 12.55\n```\n");
        assert_eq!(s.tasks.len(), tasks_before, "nothing was sent or started");
        // Words already typed stay, and the block comes after a blank line.
        s.replies.insert(root.clone(), rune::TextEdit::new("Why does this fail?"));
        s.send_output_to_claude(&root, &id);
        assert!(s.replies.get(&root).unwrap().text.starts_with("Why does this fail?\n\nOutput from the terminal"));
    });
}

#[test]
fn the_project_page_link_reads_as_one_sentence_with_the_full_stop_right_after_it() {
    for (size, dark) in [((1200.0, 800.0), false), ((1200.0, 800.0), true), ((760.0, 560.0), false)] {
        let mut rt = runtime(size, dark, scene("terminal-overview-no-dev"));
        rt.update(|s, _| s.pane.sheet = true);
        settle(&mut rt);
        let els = rt.elements();
        let lead = els.iter().find(|e| e.text.as_deref() == Some("No dev server found. Set one on the ")).expect("the sentence's start");
        let link = els.iter().find(|e| e.text.as_deref() == Some("Project page")).expect("the link's words");
        let stop = els.iter().find(|e| e.text.as_deref() == Some(".") && e.rect[1] >= link.rect[1] - 4.0 && e.rect[1] <= link.rect[1] + link.rect[3]).expect("the full stop");
        let before = link.rect[0] - (lead.rect[0] + lead.rect[2]);
        let after = stop.rect[0] - (link.rect[0] + link.rect[2]);
        assert!(before.abs() <= 1.0, "the link follows the words at once, not {before} points on ({size:?}, dark {dark})");
        assert!(after.abs() <= 1.0, "the full stop follows the link at once, not {after} points on ({size:?}, dark {dark})");
    }
}
