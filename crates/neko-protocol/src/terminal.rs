//! Terminals and the dev server on the wire (docs/knowledge/terminal.md, protocol 47): a shell in a thread's own folder, kept by the
//! daemon, and one dev server per thread. The daemon parses the shell's output (a real PTY and a VT parser) and says what the screen
//! looks like, as rows of styled runs; the window draws them. The shapes only; the daemon's `terminals.rs` fills them.

use serde::{Deserialize, Serialize};

use crate::TaskId;

/// The most terminals (shells and the dev server) one thread may have open, and the most across Neko. They are the person's own and
/// never held back by heat, but they are counted so a runaway cannot pile them up.
pub const MAX_PER_THREAD: usize = 6;
pub const MAX_TOTAL: usize = 24;
/// The size a terminal is made at when the window has not measured it yet.
pub const DEFAULT_COLS: u16 = 80;
pub const DEFAULT_ROWS: u16 = 24;
/// The most lines `terminal_text` returns.
pub const MAX_TEXT_LINES: u32 = 400;

/// A terminal's id (`term_…`), made by the daemon.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TerminalId(pub String);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TerminalKind {
    /// The person's own shell (`$SHELL -l`).
    Shell,
    /// The thread's dev server: a command run in a terminal of its own, with its output.
    Dev,
    /// An account's sign-in (version 57): `claude auth login` with that account's `CLAUDE_CONFIG_DIR`, in a terminal that belongs to no thread
    /// (its `task` is empty and its `folder` is the account's).
    SignIn,
}

/// One terminal as the tab strip and the dev server's bar need it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalInfo {
    pub id: TerminalId,
    /// The thread it belongs to (the root thread: a kitten's tab shows its thread's terminals).
    pub task: TaskId,
    pub kind: TerminalKind,
    /// "Terminal 1", "Dev server": what its tab says.
    pub title: String,
    /// The folder it started in.
    pub folder: String,
    /// The command a dev server runs (a shell has none).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// Whether its process is still running.
    pub alive: bool,
    /// How it ended: the exit code, or the negative signal number. None while it lives.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit: Option<i32>,
    /// The address a dev server printed (localhost:NNNN), as a link, once it has.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// A colour a program asked for: one of the terminal's own 256, or a true colour. The window maps the 16 first to its theme so a
/// terminal reads in light and in dark.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TermColor {
    #[default]
    Default,
    Idx(u8),
    Rgb(u8, u8, u8),
}

impl TermColor {
    pub fn is_default(&self) -> bool {
        *self == TermColor::Default
    }
}

/// A stretch of cells with one look.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TermRun {
    pub text: String,
    #[serde(default, skip_serializing_if = "TermColor::is_default")]
    pub fg: TermColor,
    #[serde(default, skip_serializing_if = "TermColor::is_default")]
    pub bg: TermColor,
    #[serde(default, skip_serializing_if = "is_false")]
    pub bold: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub italic: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub underline: bool,
    /// Foreground and background swapped (the cursor of a full-screen program, a selection in vim).
    #[serde(default, skip_serializing_if = "is_false")]
    pub inverse: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
}

impl TermRun {
    pub fn plain(text: impl Into<String>) -> TermRun {
        TermRun { text: text.into(), fg: TermColor::Default, bg: TermColor::Default, bold: false, italic: false, underline: false, inverse: false }
    }
}

/// What a terminal shows now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalScreen {
    pub id: TerminalId,
    /// Changes whenever anything on the screen does; `terminal_screen` with this as `since` answers "unchanged".
    pub rev: u64,
    pub cols: u16,
    pub rows: u16,
    /// Each row's runs, top to bottom; a row with nothing is an empty list.
    pub lines: Vec<Vec<TermRun>>,
    /// The cursor's row and column, when it shows (a program may hide it) and the screen is not scrolled back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<(u16, u16)>,
    /// How many lines are kept above the screen, and how far up this picture is (0 is the live screen).
    pub history: u32,
    pub offset: u32,
    /// A full-screen program (vim, top) is showing: it has the keys, and the scroll wheel is its own.
    #[serde(default, skip_serializing_if = "is_false")]
    pub full_screen: bool,
    /// The program asked that pasted text be wrapped in brackets (`ESC[200~`), and that arrows send application codes.
    #[serde(default, skip_serializing_if = "is_false")]
    pub bracketed_paste: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub app_cursor: bool,
    /// The title the program set, when it set one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
}

/// Where a dev server stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DevState {
    /// None runs: the person may start one.
    Off,
    /// It runs.
    Running,
    /// It ended by itself (or crashed): its output stays until it is started again or closed.
    Exited,
}

/// Where its command came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DevSource {
    /// package.json's `dev` script.
    Dev,
    /// package.json's `start` script.
    Start,
    /// The person set it on the Project page.
    Person,
}

/// A thread's dev server: the command it would run (read from the project, no model), and the one that runs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DevServer {
    pub task: TaskId,
    pub state: DevState,
    /// What Start runs, and where it was read: None when the project names no dev server and the person set none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<DevSource>,
    /// The person's own command for this project (the Project page), whatever the project names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom: Option<String>,
    /// The terminal that holds its output, while there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal: Option<TerminalId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_run_is_small_on_the_wire() {
        assert_eq!(serde_json::to_string(&TermRun::plain("hello")).unwrap(), r#"{"text":"hello"}"#);
        let r = TermRun { fg: TermColor::Idx(2), bold: true, ..TermRun::plain("ok") };
        assert_eq!(serde_json::to_string(&r).unwrap(), r#"{"text":"ok","fg":{"idx":2},"bold":true}"#);
        assert_eq!(serde_json::from_str::<TermRun>(r#"{"text":"ok","fg":{"idx":2},"bold":true}"#).unwrap(), r);
        let c = TermRun { bg: TermColor::Rgb(1, 2, 3), ..TermRun::plain("x") };
        assert_eq!(serde_json::from_str::<TermRun>(&serde_json::to_string(&c).unwrap()).unwrap(), c);
    }
}
