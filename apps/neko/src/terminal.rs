//! A terminal and a dev server in the right pane (docs/knowledge/terminal.md): what the daemon last said about each, the keys sent to a
//! shell, scrolling, the dev server's start, stop and link, and "Send output to Claude". The drawing is `terminal_view.rs`.
//!
//! The daemon owns the processes and parses what they print (a real PTY and a VT parser). The window asks for the screen of the tab
//! shown about 25 times a second while it changes (`TerminalScreen` with the revision it holds: nothing comes back when nothing
//! moved), and about once a second for the list of the thread's terminals (a shell that ended, an address a dev server printed). Nothing
//! is asked while the pane is shut or another tab is shown. Keys go to the process as the bytes a terminal sends, never to the agent.

use std::collections::{HashMap, HashSet};

use neko_protocol::terminal::{DEFAULT_COLS, DEFAULT_ROWS};
use neko_protocol::{DevServer, DevState, ErrorCode, Reply, Request, TaskId, TerminalId, TerminalInfo, TerminalKind, TerminalScreen};
use rune::{Key, KeyEvent, Tx};

use crate::pane::Tab;
use crate::state::{App, Effect};
use crate::ui::toast::ToastSpec;

/// How often the shown terminal's screen is asked for while it changes, and how often when it has been still for a while.
pub const POLL_SECS: f64 = 0.04;
pub const IDLE_POLL_SECS: f64 = 0.15;
/// How often the thread's list of terminals is asked for.
pub const LIST_SECS: f64 = 1.0;
/// "Send output to Claude" without a selection takes this many lines.
pub const SEND_LINES: u32 = 40;
/// The room around the grid, in points.
pub const PAD: f32 = 10.0;

/// What a request of ours was for, by its id.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Pending {
    Open(TaskId),
    List(TaskId),
    Screen(TerminalId),
    Close(TaskId),
    Dev(TaskId),
    DevStart(TaskId),
    Text(TaskId),
    /// Keys, a resize, a setting: nothing to do with the answer.
    Quiet,
    DevCommand(String),
}

#[derive(Default)]
pub struct State {
    /// Each thread's terminals as the daemon last said, in the order they were opened. The dev server's is one of them.
    pub lists: HashMap<TaskId, Vec<TerminalInfo>>,
    /// The latest screen of each terminal that was shown.
    pub screens: HashMap<TerminalId, TerminalScreen>,
    /// Each thread's dev server as the daemon last said.
    pub dev: HashMap<TaskId, DevServer>,
    /// How far each terminal is scrolled back, in lines (0 is the live screen), and the wheel's fraction of a line not yet used.
    pub scroll: HashMap<TerminalId, u32>,
    wheel: f32,
    pending: HashMap<u64, Pending>,
    screen_asking: HashSet<TerminalId>,
    list_asked: HashMap<TaskId, f64>,
    screen_asked: f64,
    /// Screens in a row that were the same: the polling slows down while nothing moves.
    still: u32,
    /// The size each terminal was last told, in cells.
    sized: HashMap<TerminalId, (u16, u16)>,
    sized_at: f64,
    /// The mono face's cell, in points, and the grid's area, as the last layout measured them.
    pub cell: Option<(f32, f32)>,
    pub area: Option<(f32, f32)>,
    /// A refusal or a failure to say on the tab, in words.
    pub notice: HashMap<TaskId, String>,
    /// Start was pressed while another dev server runs: the tab asks before it stops that one.
    pub confirm_replace: Option<TaskId>,
    /// Start, Stop or Restart is on its way for this thread.
    pub busy: HashSet<TaskId>,
    /// The terminal that should have the keyboard once its tab is drawn.
    pub focus_wanted: Option<TerminalId>,
    /// Whether the grid has the keyboard (its cursor is a block then, a hollow one otherwise).
    pub focused: bool,
    /// What is selected in the grid now.
    pub selection: Option<String>,
    /// Each project's dev command as the daemon last said: the person's own, and what its folder names.
    pub commands: HashMap<String, DevCommand>,
    /// The field on the Project page, for each project being edited.
    pub command_edit: HashMap<String, rune::TextEdit>,
}

/// A project's dev command as the Project page shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DevCommand {
    pub custom: Option<String>,
    pub found: Option<String>,
    pub source: Option<neko_protocol::DevSource>,
}

/// "Terminal 1" tabs are Shell, "Dev server" is the one Dev.
pub fn is_dev(i: &TerminalInfo) -> bool {
    i.kind == TerminalKind::Dev
}

/// The key of the grid of a terminal, so a test or a focus request can name it.
pub fn grid_key(id: &TerminalId) -> String {
    format!("term-grid-{}", id.0)
}

/// What a key sends to a shell, or None when the key is not the terminal's (⌘ chords belong to the app; a key with no code).
pub fn encode_key(ev: &KeyEvent, app_cursor: bool) -> Option<String> {
    let m = ev.mods;
    if m.cmd || m.logo {
        return None;
    }
    // CSI's modifier parameter: 1 + shift (1) + alt (2) + ctrl (4).
    let param = 1 + u8::from(m.shift) + 2 * u8::from(m.alt) + 4 * u8::from(m.ctrl);
    let plain = param == 1;
    let arrow = |c: char| -> String {
        if plain {
            if app_cursor { format!("\x1bO{c}") } else { format!("\x1b[{c}") }
        } else {
            format!("\x1b[1;{param}{c}")
        }
    };
    let tilde = |n: u8| -> String { if plain { format!("\x1b[{n}~") } else { format!("\x1b[{n};{param}~") } };
    Some(match &ev.key {
        Key::Text(t) => {
            if m.ctrl {
                let mut chars = t.chars();
                let (Some(c), None) = (chars.next(), chars.next()) else { return None };
                let b = match c {
                    'a'..='z' => c as u8 - b'a' + 1,
                    'A'..='Z' => c as u8 - b'A' + 1,
                    '@' | ' ' | '2' => 0,
                    '[' | '3' => 27,
                    '\\' | '4' => 28,
                    ']' | '5' => 29,
                    '^' | '6' => 30,
                    '_' | '7' => 31,
                    '?' | '8' => 127,
                    _ => return None,
                };
                return Some(char::from(b).to_string());
            }
            t.clone()
        }
        Key::Enter => if m.alt { "\x1b\r".to_owned() } else { "\r".to_owned() },
        Key::Backspace => match (m.ctrl, m.alt) {
            (true, _) => "\x08".to_owned(),
            (_, true) => "\x1b\x7f".to_owned(),
            _ => "\x7f".to_owned(),
        },
        Key::Delete => tilde(3),
        Key::Tab => if m.shift { "\x1b[Z".to_owned() } else { "\t".to_owned() },
        Key::Escape => "\x1b".to_owned(),
        // Option with the arrows moves by a word, as Terminal.app's default profile does.
        Key::Left if m.alt && !m.ctrl && !m.shift => "\x1bb".to_owned(),
        Key::Right if m.alt && !m.ctrl && !m.shift => "\x1bf".to_owned(),
        Key::Up => arrow('A'),
        Key::Down => arrow('B'),
        Key::Right => arrow('C'),
        Key::Left => arrow('D'),
        Key::Home => arrow('H'),
        Key::End => arrow('F'),
        Key::PageUp => tilde(5),
        Key::PageDown => tilde(6),
        Key::Insert => tilde(2),
        Key::Function(n @ 1..=4) => if plain { format!("\x1bO{}", ['P', 'Q', 'R', 'S'][usize::from(*n) - 1]) } else { format!("\x1b[1;{param}{}", ['P', 'Q', 'R', 'S'][usize::from(*n) - 1]) },
        Key::Function(n @ 5..=12) => tilde([15, 17, 18, 19, 20, 21, 23, 24][usize::from(*n) - 5]),
        _ => return None,
    })
}

/// What pasting `text` sends: lines end in a return, and a program that asked for brackets gets them.
pub fn paste_bytes(text: &str, bracketed: bool) -> String {
    let body = text.replace("\r\n", "\r").replace('\n', "\r");
    if bracketed { format!("\x1b[200~{body}\x1b[201~") } else { body }
}

/// `text` as a fenced block for the composer: longer fences when the text holds one.
pub fn fenced(label: &str, text: &str) -> String {
    let mut fence = "```".to_owned();
    while text.contains(&fence) {
        fence.push('`');
    }
    format!("{label}\n{fence}\n{}\n{fence}\n", text.trim_end())
}

impl App {
    // ---- What the window knows ---------------------------------------------------------------------------------------------------

    /// The thread's terminals as the daemon last said.
    pub fn terminals_of(&self, root: &TaskId) -> &[TerminalInfo] {
        self.term.lists.get(root).map_or(&[], Vec::as_slice)
    }

    pub fn terminal_info(&self, id: &TerminalId) -> Option<&TerminalInfo> {
        self.term.lists.values().flatten().find(|i| &i.id == id)
    }

    /// The dev server's terminal of a thread, if there is one (running or ended).
    pub fn dev_terminal(&self, root: &TaskId) -> Option<&TerminalInfo> {
        self.terminals_of(root).iter().find(|i| is_dev(i))
    }

    pub fn dev_of(&self, root: &TaskId) -> Option<&DevServer> {
        self.term.dev.get(root)
    }

    /// The terminal the pane shows for the thread in view, if its tab is the one chosen.
    pub fn shown_terminal(&self) -> Option<(TaskId, TerminalId)> {
        let root = self.pane_root()?;
        match self.tab_of(&root) {
            Tab::Terminal(id) => Some((root, id)),
            _ => None,
        }
    }

    // ---- Opening, closing --------------------------------------------------------------------------------------------------------

    /// The grid's size in cells, from what the last layout measured (the daemon's default before that).
    pub fn grid_size(&self) -> (u16, u16) {
        match (self.term.cell, self.term.area) {
            (Some((cw, ch)), Some((w, h))) if cw > 1.0 && ch > 1.0 => (((w - 2.0 * PAD) / cw).floor().clamp(10.0, 400.0) as u16, ((h - 2.0 * PAD) / ch).floor().clamp(2.0, 200.0) as u16),
            _ => (DEFAULT_COLS, DEFAULT_ROWS),
        }
    }

    /// A new shell in the thread's folder, shown when it is there.
    pub fn open_terminal_tab(&mut self, root: &TaskId) {
        let (cols, rows) = self.grid_size();
        if let Some(id) = self.send(Request::OpenTerminal { task: root.clone(), cols: Some(cols), rows: Some(rows) }) {
            self.term.pending.insert(id, Pending::Open(root.clone()));
            self.term.notice.remove(root);
        }
    }

    /// ⌘J: a shell for the thread in view. The first press opens one (and the pane); a thread with shells shows the first one; with a
    /// terminal already shown it shuts the pane (the shells go on running).
    pub fn toggle_terminal(&mut self) {
        let Some(root) = self.pane_root() else { return };
        if self.pane_visible() && matches!(self.tab_of(&root), Tab::Terminal(_)) {
            self.toggle_pane();
            return;
        }
        self.show_pane();
        let shell = self.terminals_of(&root).iter().find(|i| !is_dev(i)).map(|i| i.id.clone());
        match shell {
            Some(id) => self.select_terminal(&root, id),
            None if self.term.lists.contains_key(&root) => self.open_terminal_tab(&root),
            // The daemon has not said what the thread has: ask, and open one when it has none.
            None => self.ask_terminals(&root, true),
        }
    }

    /// Overview's button: the thread's first shell, or a new one.
    pub fn select_or_open_terminal(&mut self, root: &TaskId) {
        match self.terminals_of(root).iter().find(|i| !is_dev(i)).map(|i| i.id.clone()) {
            Some(id) => self.select_terminal(root, id),
            None => self.open_terminal_tab(root),
        }
    }

    pub fn select_terminal(&mut self, root: &TaskId, id: TerminalId) {
        self.pane.tab.insert(root.clone(), Tab::Terminal(id.clone()));
        self.term.focus_wanted = Some(id);
        self.term.selection = None;
        self.term.still = 0;
        self.show_pane();
    }

    /// A tab's ×, or ⌘W on it: the process ends (by pid, in the daemon) and the tab goes.
    pub fn close_terminal(&mut self, id: &TerminalId) {
        let Some(info) = self.terminal_info(id).cloned() else { return };
        if let Some(rid) = self.send(Request::CloseTerminal { terminal: id.clone() }) {
            self.term.pending.insert(rid, Pending::Close(info.task.clone()));
        }
        if let Some(list) = self.term.lists.get_mut(&info.task) {
            list.retain(|i| &i.id != id);
        }
        self.term.screens.remove(id);
        self.term.scroll.remove(id);
        self.term.sized.remove(id);
        if self.pane.tab.get(&info.task) == Some(&Tab::Terminal(id.clone())) {
            self.pane.tab.insert(info.task.clone(), Tab::Overview);
        }
    }

    /// Asks for the thread's terminals; with `open_if_none`, a shell is opened when it has none.
    pub fn ask_terminals(&mut self, root: &TaskId, open_if_none: bool) {
        if let Some(id) = self.send(Request::ListTerminals { task: root.clone() }) {
            self.term.pending.insert(id, if open_if_none { Pending::Open(root.clone()) } else { Pending::List(root.clone()) });
            // `Open` on a list reply means "open one if there is none": told apart below by the reply's kind.
        }
    }

    /// Asks once for the thread's dev server (Overview shows what Start would run).
    pub fn ask_dev(&mut self, root: &TaskId) {
        if self.term.dev.contains_key(root) || self.term.busy.contains(root) {
            return;
        }
        if let Some(id) = self.send(Request::GetDevServer { task: root.clone() }) {
            self.term.pending.insert(id, Pending::Dev(root.clone()));
        }
    }

    // ---- A project's dev command (the Project page) ----------------------------------------------------------------------------

    pub fn ask_dev_command(&mut self, ws: &str) {
        if let Some(id) = self.send(Request::GetDevCommand { workspace: ws.to_owned() }) {
            self.term.pending.insert(id, Pending::DevCommand(ws.to_owned()));
        }
    }

    /// Save on the Project page: the person's command for this project, or (empty) read the folder again.
    pub fn save_dev_command(&mut self, ws: &str) {
        let words = self.term.command_edit.get(ws).map(|e| e.text.trim().to_owned()).unwrap_or_default();
        let command = (!words.is_empty()).then_some(words);
        if let Some(id) = self.send(Request::SetDevCommand { workspace: ws.to_owned(), command }) {
            self.term.pending.insert(id, Pending::Quiet);
        }
        // Whatever a thread of this project had read is read again.
        self.term.dev.clear();
        self.ask_dev_command(ws);
    }

    // ---- The dev server ----------------------------------------------------------------------------------------------------------

    /// Start (⌥⌘R): a dev server in a terminal of its own, its tab shown. One runs already: the tab asks first.
    pub fn start_dev(&mut self, root: &TaskId, replace: bool) {
        if self.term.busy.contains(root) {
            return;
        }
        self.show_pane();
        if let Some(id) = self.send(Request::StartDevServer { task: root.clone(), replace }) {
            self.term.pending.insert(id, Pending::DevStart(root.clone()));
            self.term.busy.insert(root.clone());
            self.term.notice.remove(root);
            self.term.confirm_replace = None;
        }
    }

    pub fn restart_dev(&mut self, root: &TaskId) {
        if self.term.busy.contains(root) {
            return;
        }
        if let Some(id) = self.send(Request::RestartDevServer { task: root.clone() }) {
            self.term.pending.insert(id, Pending::DevStart(root.clone()));
            self.term.busy.insert(root.clone());
            self.term.notice.remove(root);
        }
    }

    pub fn stop_dev(&mut self, root: &TaskId) {
        if self.term.busy.contains(root) {
            return;
        }
        if let Some(id) = self.send(Request::StopDevServer { task: root.clone() }) {
            self.term.pending.insert(id, Pending::Dev(root.clone()));
            self.term.busy.insert(root.clone());
        }
    }

    /// The dev server's output tab (⌥⇧⌘O), starting nothing.
    pub fn show_dev_output(&mut self) {
        let Some(root) = self.pane_root() else { return };
        self.show_pane();
        if let Some(id) = self.dev_terminal(&root).map(|i| i.id.clone()) {
            self.select_terminal(&root, id);
        } else {
            self.term.notice.insert(root.clone(), "No dev server runs for this thread. Start one with ⌥⌘R.".to_owned());
            self.pane.tab.insert(root, Tab::Overview);
        }
    }

    /// Opens the address the dev server printed in the person's own browser (⌥⇧⌘W).
    pub fn open_dev_in_browser(&mut self) {
        let Some(root) = self.pane_root() else { return };
        let url = self.dev_terminal(&root).and_then(|i| i.url.clone()).or_else(|| self.dev_of(&root).and_then(|d| d.url.clone()));
        match url {
            Some(u) => self.effects.push(Effect::OpenUrl(u)),
            None => {
                self.show_pane();
                self.term.notice.insert(root, "The dev server has not printed an address yet.".to_owned());
            }
        }
    }

    /// Open in Terminal.app, at the folder the terminal started in.
    pub fn open_in_terminal_app(&mut self, folder: &str) {
        self.effects.push(Effect::OpenTerminalAt(folder.to_owned()));
    }

    /// Start (⌥⌘R) from the menu or the keys: the thread in view.
    pub fn start_dev_in_view(&mut self) {
        if let Some(root) = self.pane_root() {
            self.start_dev(&root, false);
        }
    }

    // ---- Input -------------------------------------------------------------------------------------------------------------------

    fn type_into(&mut self, id: &TerminalId, text: String) {
        if text.is_empty() {
            return;
        }
        self.term.still = 0;
        if let Some(rid) = self.send(Request::TerminalInput { terminal: id.clone(), text }) {
            self.term.pending.insert(rid, Pending::Quiet);
        }
    }

    /// A key in the grid. True when the terminal took it.
    pub fn terminal_key(&mut self, id: &TerminalId, ev: &KeyEvent) -> bool {
        let screen = self.term.screens.get(id);
        let (full, app) = (screen.is_some_and(|s| s.full_screen), screen.is_some_and(|s| s.app_cursor));
        // Shift with Page Up, Page Down, Home and End moves through what scrolled off, as in Terminal.app: not for a full-screen program.
        if ev.mods.shift && !ev.mods.cmd && !ev.mods.alt && !ev.mods.ctrl && !full {
            let page = screen.map_or(10, |s| u32::from(s.rows).saturating_sub(1).max(1));
            match ev.key {
                Key::PageUp => return self.scroll_terminal(id, i64::from(page)),
                Key::PageDown => return self.scroll_terminal(id, -i64::from(page)),
                Key::Home => return self.scroll_terminal(id, i64::MAX / 2),
                Key::End => return self.scroll_terminal(id, i64::MIN / 2),
                _ => {}
            }
        }
        let Some(bytes) = encode_key(ev, app) else { return false };
        // Typing returns to the live screen.
        self.term.scroll.remove(id);
        self.type_into(id, bytes);
        true
    }

    pub fn terminal_paste(&mut self, id: &TerminalId, text: &str) {
        let bracketed = self.term.screens.get(id).is_some_and(|s| s.bracketed_paste);
        self.term.scroll.remove(id);
        self.type_into(id, paste_bytes(text, bracketed));
    }

    /// Scrolls `lines` up (negative: down) from where it is, within what is kept. True.
    pub fn scroll_terminal(&mut self, id: &TerminalId, lines: i64) -> bool {
        let history = self.term.screens.get(id).map_or(0, |s| i64::from(s.history));
        let now = i64::from(self.term.scroll.get(id).copied().unwrap_or(0));
        let next = (now.saturating_add(lines)).clamp(0, history);
        if next == 0 {
            self.term.scroll.remove(id);
        } else {
            self.term.scroll.insert(id.clone(), next as u32);
        }
        self.term.still = 0;
        true
    }

    /// The wheel over the grid, in points up (positive moves the content down, which shows older lines). A full-screen program gets the
    /// arrows instead, three lines a notch, as a terminal that has no scrollback does.
    pub fn terminal_wheel(&mut self, id: &TerminalId, dy: f32) {
        let line = self.term.cell.map_or(16.0, |c| c.1).max(1.0);
        self.term.wheel += dy / line;
        let whole = self.term.wheel.trunc();
        self.term.wheel -= whole;
        if whole == 0.0 {
            return;
        }
        if self.term.screens.get(id).is_some_and(|s| s.full_screen) {
            let arrow = if whole > 0.0 { "\x1b[A" } else { "\x1b[B" };
            let app = self.term.screens.get(id).is_some_and(|s| s.app_cursor);
            let arrow = if app { arrow.replace('[', "O") } else { arrow.to_owned() };
            self.type_into(id, arrow.repeat(whole.abs() as usize));
        } else {
            self.scroll_terminal(id, whole as i64);
        }
    }

    // ---- Send output to Claude ---------------------------------------------------------------------------------------------------

    /// "Send output to Claude": what is selected in the grid, else its last lines, goes into the thread's message box as a quoted
    /// block. Nothing is sent: the person reads it, adds words and presses Send.
    pub fn send_output_to_claude(&mut self, root: &TaskId, id: &TerminalId) {
        if let Some(sel) = self.term.selection.clone().filter(|s| !s.trim().is_empty()) {
            self.add_to_composer(root, &fenced("Output from the terminal (selected):", &sel));
            return;
        }
        if let Some(rid) = self.send(Request::TerminalText { terminal: id.clone(), lines: SEND_LINES }) {
            self.term.pending.insert(rid, Pending::Text(root.clone()));
        }
    }

    /// Puts a block at the end of the thread's message box, after a blank line when it holds words, and gives it the keyboard. Never sends.
    pub fn add_to_composer(&mut self, root: &TaskId, block: &str) {
        let r = self.replies.entry(root.clone()).or_default();
        let joined = if r.text.trim().is_empty() { block.to_owned() } else { format!("{}\n\n{block}", r.text.trim_end()) };
        *r = rune::TextEdit::new(&joined);
        r.focused = true;
        self.toasts.push(ToastSpec::new("Added to the message box").description("Nothing was sent."));
    }

    // ---- The clock ---------------------------------------------------------------------------------------------------------------

    /// Each frame: while a terminal of the thread in view is shown, its screen (and its size) are kept current; the thread's list and the
    /// keyboard follow. Nothing is asked with the pane shut or a quiet tab shown.
    pub fn term_tick(&mut self, t: f64, tx: &mut Tx) -> bool {
        if !self.pane_visible() || self.conn.is_none() {
            return false;
        }
        let Some(root) = self.pane_root() else { return false };
        let shown = match self.tab_of(&root) {
            Tab::Terminal(id) => Some(id),
            _ => None,
        };
        // The list: once for a thread never asked about, and every second while it has terminals (an exit, an address).
        let has = !self.terminals_of(&root).is_empty();
        let since = self.term.list_asked.get(&root).map_or(f64::INFINITY, |at| t - at);
        if (since.is_infinite() && (shown.is_some() || has || !self.term.lists.contains_key(&root))) || (has && since >= LIST_SECS) {
            self.term.list_asked.insert(root.clone(), t);
            if let Some(id) = self.send(Request::ListTerminals { task: root.clone() }) {
                self.term.pending.insert(id, Pending::List(root.clone()));
            }
        }
        if has {
            tx.wake_after(std::time::Duration::from_secs_f64(LIST_SECS));
        }
        let Some(id) = shown else { return false };
        // The keyboard goes to the grid when its tab was just chosen.
        if let Some(want) = self.term.focus_wanted.clone() {
            if want == id && !self.term.focused {
                tx.focus(grid_key(&id), false);
            } else if want != id {
                self.term.focus_wanted = None;
            }
        }
        self.drive_terminal(&id, t, tx);
        false
    }

    /// Keeps one shown terminal current: its size (told when the layout measured another, at most ten times a second) and its screen
    /// (asked while it changes). The thread's pane drives its tab this way, and so does Settings ▸ Accounts for a sign-in.
    pub(crate) fn drive_terminal(&mut self, id: &TerminalId, t: f64, tx: &mut Tx) {
        let id = id.clone();
        let (cols, rows) = self.grid_size();
        if self.term.cell.is_some() && self.term.area.is_some() && self.term.sized.get(&id) != Some(&(cols, rows)) && t - self.term.sized_at >= 0.1 {
            if self.term.sized.contains_key(&id) || self.terminal_info(&id).is_some_and(|i| i.alive) {
                if let Some(rid) = self.send(Request::ResizeTerminal { terminal: id.clone(), cols, rows }) {
                    self.term.pending.insert(rid, Pending::Quiet);
                }
            }
            self.term.sized.insert(id.clone(), (cols, rows));
            self.term.sized_at = t;
        }
        // Its screen.
        let every = if self.term.still > 12 { IDLE_POLL_SECS } else { POLL_SECS };
        if self.term.screen_asking.contains(&id) {
            tx.wake_after(std::time::Duration::from_millis(60));
            return;
        }
        if t - self.term.screen_asked >= every || !self.term.screens.contains_key(&id) {
            let scroll = self.term.scroll.get(&id).copied().unwrap_or(0);
            let since = self.term.screens.get(&id).filter(|s| scroll == 0 && s.offset == 0).map(|s| s.rev);
            if let Some(rid) = self.send(Request::TerminalScreen { terminal: id.clone(), since, scroll }) {
                self.term.pending.insert(rid, Pending::Screen(id.clone()));
                self.term.screen_asking.insert(id);
                self.term.screen_asked = t;
            }
        }
        tx.wake_after(std::time::Duration::from_secs_f64(every));
    }

    // ---- The daemon's answers ----------------------------------------------------------------------------------------------------

    /// A reply to one of our requests (and no other). Returns whether it was one.
    pub fn terminal_reply(&mut self, id: u64, reply: &Reply) -> bool {
        let Some(what) = self.term.pending.remove(&id) else { return false };
        match (what, reply) {
            (Pending::Open(root), Reply::Terminal { terminal }) => {
                let list = self.term.lists.entry(root.clone()).or_default();
                if !list.iter().any(|i| i.id == terminal.id) {
                    list.push(terminal.clone());
                }
                self.select_terminal(&root, terminal.id.clone());
            }
            // A list asked for by ⌘J: a shell is opened when the thread has none, else the first is shown.
            (Pending::Open(root), Reply::Terminals { terminals, .. }) => {
                self.term.lists.insert(root.clone(), terminals.clone());
                match terminals.iter().find(|i| !is_dev(i)) {
                    Some(i) => self.select_terminal(&root, i.id.clone()),
                    None => self.open_terminal_tab(&root),
                }
            }
            (Pending::List(root), Reply::Terminals { terminals, .. }) => {
                for gone in self.terminals_of(&root).iter().filter(|i| !terminals.iter().any(|n| n.id == i.id)).map(|i| i.id.clone()).collect::<Vec<_>>() {
                    self.term.screens.remove(&gone);
                    self.term.scroll.remove(&gone);
                    self.term.sized.remove(&gone);
                }
                self.term.lists.insert(root, terminals.clone());
            }
            (Pending::Screen(tid), Reply::TerminalScreen { info, screen }) => {
                self.term.screen_asking.remove(&tid);
                if let Some(list) = self.term.lists.get_mut(&info.task)
                    && let Some(slot) = list.iter_mut().find(|i| i.id == info.id)
                {
                    *slot = info.clone();
                }
                match screen {
                    Some(s) => {
                        self.term.still = 0;
                        self.term.screens.insert(tid, s.clone());
                    }
                    None => self.term.still = self.term.still.saturating_add(1),
                }
            }
            (Pending::Dev(root) | Pending::DevStart(root), Reply::DevServer { dev }) => {
                let started = self.term.busy.remove(&root);
                self.term.dev.insert(root.clone(), dev.clone());
                // The dev server's tab: it is in the list once the daemon has said so.
                if let Some(rid) = self.send(Request::ListTerminals { task: root.clone() }) {
                    self.term.pending.insert(rid, Pending::List(root.clone()));
                }
                if started && dev.state == DevState::Running && let Some(tid) = &dev.terminal {
                    let list = self.term.lists.entry(root.clone()).or_default();
                    if !list.iter().any(|i| &i.id == tid) {
                        list.push(TerminalInfo { id: tid.clone(), task: root.clone(), kind: TerminalKind::Dev, title: "Dev server".to_owned(), folder: String::new(), command: dev.command.clone(), alive: true, exit: None, url: dev.url.clone() });
                    }
                    self.select_terminal(&root, tid.clone());
                }
            }
            (Pending::DevCommand(_), Reply::DevCommand { workspace, custom, found, source }) => {
                if !self.term.command_edit.contains_key(workspace) || self.term.commands.get(workspace).is_none_or(|c| c.custom != *custom) {
                    self.term.command_edit.insert(workspace.clone(), rune::TextEdit::new(custom.as_deref().unwrap_or("")));
                }
                self.term.commands.insert(workspace.clone(), DevCommand { custom: custom.clone(), found: found.clone(), source: *source });
            }
            (Pending::Text(root), Reply::TerminalText { text, .. }) => {
                if text.trim().is_empty() {
                    self.toasts.push(ToastSpec::new("Nothing to send").description("The terminal shows no output yet."));
                } else {
                    self.add_to_composer(&root, &fenced("Output from the terminal (last lines):", text));
                }
            }
            (Pending::Close(root), Reply::Ok) => {
                if let Some(rid) = self.send(Request::ListTerminals { task: root.clone() }) {
                    self.term.pending.insert(rid, Pending::List(root));
                }
            }
            (what, Reply::Error { code, message }) => match what {
                Pending::Screen(tid) => {
                    self.term.screen_asking.remove(&tid);
                    // It is not there any more (closed from elsewhere, or the daemon restarted): the list says so.
                    if *code == ErrorCode::NotFound
                        && let Some(info) = self.terminal_info(&tid).cloned()
                    {
                        if let Some(rid) = self.send(Request::ListTerminals { task: info.task.clone() }) {
                            self.term.pending.insert(rid, Pending::List(info.task));
                        }
                    }
                }
                Pending::DevStart(root) => {
                    self.term.busy.remove(&root);
                    if *code == ErrorCode::Busy {
                        self.term.confirm_replace = Some(root);
                    } else {
                        self.term.notice.insert(root, message.clone());
                    }
                }
                Pending::Dev(root) => {
                    self.term.busy.remove(&root);
                    self.term.notice.insert(root, message.clone());
                }
                Pending::Open(root) | Pending::Text(root) | Pending::Close(root) | Pending::List(root) => {
                    self.term.notice.insert(root, message.clone());
                }
                Pending::Quiet | Pending::DevCommand(_) => {}
            },
            _ => {}
        }
        true
    }

    /// The link is gone: the daemon's terminals ended with it, and nothing asked will be answered.
    pub fn terminal_link_lost(&mut self) {
        self.term.pending.clear();
        self.term.screen_asking.clear();
        self.term.busy.clear();
        self.term.lists.clear();
        self.term.screens.clear();
        self.term.dev.clear();
        self.term.sized.clear();
        self.term.list_asked.clear();
        self.term.scroll.clear();
        self.term.commands.clear();
    }

    /// A thread is gone: what the window kept of its terminals goes.
    pub fn terminal_forget_task(&mut self, root: &TaskId) {
        if let Some(list) = self.term.lists.remove(root) {
            for i in list {
                self.term.screens.remove(&i.id);
                self.term.scroll.remove(&i.id);
                self.term.sized.remove(&i.id);
            }
        }
        self.term.dev.remove(root);
        self.term.notice.remove(root);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::Mods;

    fn ev(key: Key, mods: Mods) -> KeyEvent {
        KeyEvent { key, mods }
    }

    fn ctrl() -> Mods {
        Mods { ctrl: true, ..Mods::default() }
    }

    #[test]
    fn keys_become_the_bytes_a_terminal_sends() {
        let none = Mods::default();
        assert_eq!(encode_key(&ev(Key::Text("a".into()), none), false).as_deref(), Some("a"));
        assert_eq!(encode_key(&ev(Key::Text("c".into()), ctrl()), false).as_deref(), Some("\x03"));
        assert_eq!(encode_key(&ev(Key::Text("d".into()), ctrl()), false).as_deref(), Some("\x04"));
        assert_eq!(encode_key(&ev(Key::Enter, none), false).as_deref(), Some("\r"));
        assert_eq!(encode_key(&ev(Key::Backspace, none), false).as_deref(), Some("\x7f"));
        assert_eq!(encode_key(&ev(Key::Tab, none), false).as_deref(), Some("\t"));
        assert_eq!(encode_key(&ev(Key::Tab, Mods { shift: true, ..none }), false).as_deref(), Some("\x1b[Z"));
        assert_eq!(encode_key(&ev(Key::Escape, none), false).as_deref(), Some("\x1b"));
        assert_eq!(encode_key(&ev(Key::Up, none), false).as_deref(), Some("\x1b[A"));
        assert_eq!(encode_key(&ev(Key::Up, none), true).as_deref(), Some("\x1bOA"), "a full-screen program asked for application keys");
        assert_eq!(encode_key(&ev(Key::Right, ctrl()), false).as_deref(), Some("\x1b[1;5C"));
        assert_eq!(encode_key(&ev(Key::Left, Mods { alt: true, ..none }), false).as_deref(), Some("\x1bb"));
        assert_eq!(encode_key(&ev(Key::Delete, none), false).as_deref(), Some("\x1b[3~"));
        assert_eq!(encode_key(&ev(Key::PageUp, none), false).as_deref(), Some("\x1b[5~"));
        assert_eq!(encode_key(&ev(Key::Function(1), none), false).as_deref(), Some("\x1bOP"));
        assert_eq!(encode_key(&ev(Key::Function(5), none), false).as_deref(), Some("\x1b[15~"));
    }

    #[test]
    fn command_chords_are_the_app_s_and_never_reach_the_shell() {
        let cmd = Mods { cmd: true, logo: true, ..Mods::default() };
        assert_eq!(encode_key(&ev(Key::Command('j'), cmd), false), None);
        assert_eq!(encode_key(&ev(Key::Text("w".into()), cmd), false), None);
        assert_eq!(encode_key(&ev(Key::Enter, cmd), false), None);
    }

    #[test]
    fn a_paste_ends_its_lines_in_returns_and_keeps_brackets_when_asked() {
        assert_eq!(paste_bytes("a\nb\r\nc", false), "a\rb\rc");
        assert_eq!(paste_bytes("ls", true), "\x1b[200~ls\x1b[201~");
    }

    #[test]
    fn a_quoted_block_is_fenced_with_a_longer_fence_when_the_text_has_one() {
        assert_eq!(fenced("From the terminal:", "npm test\nfailed\n\n"), "From the terminal:\n```\nnpm test\nfailed\n```\n");
        assert!(fenced("x", "a ``` b").contains("````\na ``` b\n````"));
    }
}
