//! Bringing in Claude Code sessions (docs/knowledge/import.md): what the sheet lists and what an import answers.
//!
//! Nothing here is read until the person opens the sheet. A listing is of one project's folder (or the one folder the person picked);
//! an import is of the sessions the person ticked, each by its folder and id.

use serde::{Deserialize, Serialize};

use crate::TaskId;

/// Whether a session can be brought in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum SessionState {
    /// Not in Neko yet.
    New,
    /// Already a thread in Neko: made by an earlier import, or by a run Neko made itself. `task` is that thread.
    Imported { task: TaskId },
}

/// One session file, as the sheet shows a row: read from the file, never changed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClaudeSession {
    /// Claude Code's session id (the file's name).
    pub id: String,
    /// The folder whose sessions these are (the one the file is kept for).
    pub folder: String,
    /// The first message, in a line.
    pub first: String,
    /// When it began and when its last line was written (milliseconds since the epoch). The file's own times when a line has none.
    pub started_ms: i64,
    pub ended_ms: i64,
    /// The person's messages in it.
    pub turns: u32,
    /// The git branch it ended on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// The folder the session worked in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    /// The file's size in bytes.
    pub bytes: u64,
    /// Lines that could not be read (not JSON, or not a record).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub unreadable: u32,
    #[serde(flatten)]
    pub state: SessionState,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// What the sheet lists for a project.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClaudeSessions {
    pub workspace: String,
    /// The folders read: the project's own, its Neko copies when they have sessions, or the one folder the person picked.
    pub folders: Vec<String>,
    /// Newest first.
    pub sessions: Vec<ClaudeSession>,
}

/// One session the person ticked: the folder it was listed under and its id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportPick {
    pub folder: String,
    pub session: String,
}

/// How one session went.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportedOne {
    pub session: String,
    /// The thread: made now, or the one that was already there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<TaskId>,
    /// It was in Neko already, so nothing was made ("Already imported").
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub already: bool,
    /// The person's messages brought in.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub turns: u32,
    /// Lines that could not be read ("3 lines could not be read").
    #[serde(default, skip_serializing_if = "is_zero")]
    pub unreadable: u32,
    /// Why it was not brought in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// What an import answers: one line for each pick, in the order asked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportResult {
    pub workspace: String,
    pub results: Vec<ImportedOne>,
}

impl ImportResult {
    /// The words the sheet says when it is done: "Brought in 2 sessions. 1 was already imported. 3 lines could not be read."
    pub fn words(&self) -> String {
        let made = self.results.iter().filter(|r| r.task.is_some() && !r.already).count();
        let already = self.results.iter().filter(|r| r.already).count();
        let failed = self.results.iter().filter(|r| r.error.is_some()).count();
        let unreadable: u32 = self.results.iter().map(|r| r.unreadable).sum();
        let plural = |n: usize, one: &str, many: &str| if n == 1 { format!("1 {one}") } else { format!("{n} {many}") };
        let mut out = vec![if made == 0 { "Nothing new was brought in.".to_owned() } else { format!("Brought in {}.", plural(made, "session", "sessions")) }];
        if already > 0 {
            out.push(if already == 1 { "1 was already imported.".to_owned() } else { format!("{already} were already imported.") });
        }
        if failed > 0 {
            out.push(format!("{} could not be read at all.", plural(failed, "session", "sessions")));
        }
        if unreadable > 0 {
            out.push(if unreadable == 1 { "1 line could not be read and was left out; the rest came in.".to_owned() } else { format!("{unreadable} lines could not be read and were left out; the rest came in.") });
        }
        out.join(" ")
    }
}
