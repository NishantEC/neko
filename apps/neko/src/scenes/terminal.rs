//! The terminal and dev-server scenes (docs/knowledge/terminal.md): a shell tab with coloured output and its cursor, a dev server running
//! with its address as a link, one that stopped, and Overview's Terminal section. Placeholder data only (asha, acme-api).

use neko_protocol::{DevServer, DevSource, DevState, TermColor, TermRun, TerminalId, TerminalInfo, TerminalKind, TerminalScreen};

use crate::pane::Tab;
use crate::state::App;

fn run(text: &str) -> TermRun {
    TermRun::plain(text)
}

fn color(text: &str, idx: u8) -> TermRun {
    TermRun { fg: TermColor::Idx(idx), ..TermRun::plain(text) }
}

fn bold(text: &str) -> TermRun {
    TermRun { bold: true, ..TermRun::plain(text) }
}

fn screen(id: &TerminalId, rows: u16, lines: Vec<Vec<TermRun>>, cursor: Option<(u16, u16)>) -> TerminalScreen {
    let mut lines = lines;
    lines.resize(usize::from(rows), Vec::new());
    TerminalScreen { id: id.clone(), rev: 7, cols: 60, rows, lines, cursor, history: 120, offset: 0, full_screen: false, bracketed_paste: true, app_cursor: false, title: String::new() }
}

fn info(root: &neko_protocol::TaskId, id: &str, kind: TerminalKind, title: &str, command: Option<&str>, alive: bool, exit: Option<i32>, url: Option<&str>) -> TerminalInfo {
    TerminalInfo { id: TerminalId(id.to_owned()), task: root.clone(), kind, title: title.to_owned(), folder: "/Users/example/projects/acme-api".to_owned(), command: command.map(str::to_owned), alive, exit, url: url.map(str::to_owned) }
}

/// The done thread, its pane open.
fn base(s: &mut App) -> neko_protocol::TaskId {
    super::task_undo(s);
    s.pane.choice = Some(true);
    s.pane.sheet = true;
    s.pane_root().expect("a thread is open")
}

fn prompt(cmd: &str) -> Vec<TermRun> {
    vec![color("asha@laptop ", 2), color("acme-api ", 4), run("% "), run(cmd)]
}

/// A shell after `npm test`: the prompt, green and red marks, and the cursor on the next prompt.
pub fn shell(s: &mut App) {
    let root = base(s);
    let id = TerminalId("term_1".into());
    s.term.lists.insert(root.clone(), vec![info(&root, "term_1", TerminalKind::Shell, "Terminal 1", None, true, None, None)]);
    let lines = vec![
        prompt("ls"),
        vec![bold("README.md  "), color("src  ", 4), run("package.json")],
        prompt("npm test"),
        vec![run("")],
        vec![run("> acme-api@1.2.0 test")],
        vec![run("> vitest run")],
        vec![],
        vec![color(" \u{2713} ", 2), run("src/cart.test.ts (4 tests)")],
        vec![color(" \u{2717} ", 1), run("src/price.test.ts (2 tests | 1 failed)")],
        vec![color("   AssertionError: ", 1), run("expected 12.5 to be 12.55")],
        vec![],
        vec![bold(" Tests "), color(" 1 failed", 1), run(" | "), color("5 passed", 2), run(" (6)")],
        vec![],
        prompt(""),
    ];
    s.term.screens.insert(id.clone(), screen(&id, 22, lines, Some((13, 22))));
    s.term.focused = true;
    s.pane.tab.insert(root, Tab::Terminal(id));
}

/// The dev server running, with the address it printed.
pub fn dev_running(s: &mut App) {
    let root = base(s);
    let id = TerminalId("term_2".into());
    s.term.lists.insert(
        root.clone(),
        vec![info(&root, "term_1", TerminalKind::Shell, "Terminal 1", None, true, None, None), info(&root, "term_2", TerminalKind::Dev, "Dev server", Some("npm run dev"), true, None, Some("http://localhost:5173"))],
    );
    s.term.dev.insert(root.clone(), DevServer { task: root.clone(), state: DevState::Running, command: Some("npm run dev".into()), source: Some(DevSource::Dev), custom: None, terminal: Some(id.clone()), url: Some("http://localhost:5173".into()) });
    let lines = vec![
        vec![],
        vec![run("  "), bold("VITE v5.4.2"), run("  ready in 312 ms")],
        vec![],
        vec![run("  "), color("\u{279c}", 2), run("  "), bold("Local:   "), color("http://localhost:", 6), bold("5173"), color("/", 6)],
        vec![run("  "), color("\u{279c}", 8), run("  Network: use --host to expose")],
        vec![run("  "), color("\u{279c}", 8), run("  press h + enter to show help")],
        vec![color("12:04:11 ", 8), color("[vite] ", 6), run("hmr update /src/App.tsx")],
    ];
    s.term.screens.insert(id.clone(), screen(&id, 22, lines, None));
    s.pane.tab.insert(root, Tab::Terminal(id));
}

/// The dev server after Stop: its output stays, and Start offers itself again.
pub fn dev_stopped(s: &mut App) {
    dev_running(s);
    let root = s.pane_root().expect("a thread is open");
    if let Some(list) = s.term.lists.get_mut(&root) {
        for i in list.iter_mut().filter(|i| i.kind == TerminalKind::Dev) {
            i.alive = false;
            i.exit = Some(-15);
        }
    }
    if let Some(d) = s.term.dev.get_mut(&root) {
        d.state = DevState::Exited;
    }
}

/// Start was pressed while a dev server runs: the tab asks before it stops that one.
pub fn dev_replace(s: &mut App) {
    dev_running(s);
    let root = s.pane_root().expect("a thread is open");
    s.term.confirm_replace = Some(root);
}

/// Overview with a shell open and a dev server found in the project (not started).
pub fn overview(s: &mut App) {
    let root = base(s);
    s.term.lists.insert(root.clone(), vec![info(&root, "term_1", TerminalKind::Shell, "Terminal 1", None, true, None, None)]);
    s.term.dev.insert(root.clone(), DevServer { task: root.clone(), state: DevState::Off, command: Some("pnpm run dev".into()), source: Some(DevSource::Dev), custom: None, terminal: None, url: None });
    s.pane.tab.insert(root, Tab::Overview);
}

/// Overview with a shell open and no dev server found in the project: the line says where to set one.
pub fn overview_no_dev(s: &mut App) {
    let root = base(s);
    s.term.lists.insert(root.clone(), vec![info(&root, "term_1", TerminalKind::Shell, "Terminal 1", None, true, None, None)]);
    s.term.dev.insert(root.clone(), DevServer { task: root.clone(), state: DevState::Off, command: None, source: None, custom: None, terminal: None, url: None });
    s.pane.tab.insert(root, Tab::Overview);
}
