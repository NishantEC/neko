//! Forks (docs/knowledge/side-and-fork.md): what a forked thread keeps until its first run, and the summary a "Fork with a summary"
//! starts from. Written by Neko with no model: the thread's title, the person's asks, the files changed and the last answer.

use neko_protocol::{Part, PartBody, Run, RunId, Task, TaskId};
use rusqlite::{OptionalExtension, params};

use crate::store::{Store, StoreError};

/// What a forked thread waits to hand its first run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fork {
    /// The forked thread.
    pub task: TaskId,
    /// The thread it was made from, and the run it was made at.
    pub source: TaskId,
    pub run: Option<RunId>,
    /// The source's conversation (Claude Code's session id) the first run forks (`--resume ID --fork-session`). None for a summary.
    pub session: Option<String>,
    /// A summary, or the note that a fork from an earlier run carries the whole conversation: put before the person's first words, for
    /// the agent only.
    pub context: Option<String>,
    pub summary: bool,
    pub made_ms: i64,
}

impl Store {
    pub fn insert_fork(&mut self, f: &Fork) -> Result<(), StoreError> {
        self.conn.execute(
            "INSERT OR REPLACE INTO forks (task_id, source_id, run_id, session, context, summary, made_ms) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![f.task.0, f.source.0, f.run.as_ref().map(|r| r.0.clone()), f.session, f.context, f.summary as i64, f.made_ms],
        )?;
        Ok(())
    }

    pub fn fork_of(&self, task: &TaskId) -> Result<Option<Fork>, StoreError> {
        Ok(self
            .conn
            .query_row("SELECT task_id, source_id, run_id, session, context, summary, made_ms FROM forks WHERE task_id = ?1", [&task.0], |r| {
                Ok(Fork { task: TaskId(r.get(0)?), source: TaskId(r.get(1)?), run: r.get::<_, Option<String>>(2)?.map(RunId), session: r.get(3)?, context: r.get(4)?, summary: r.get::<_, i64>(5)? != 0, made_ms: r.get(6)? })
            })
            .optional()?)
    }
}

/// The most the summary says of the person's asks, and of the last answer, in characters.
const ASKS_CHARS: usize = 2_400;
const ANSWER_CHARS: usize = 1_600;
const ASK_CHARS: usize = 300;

fn cut(s: &str, max: usize) -> String {
    let s = s.trim();
    if s.chars().count() <= max {
        return s.to_owned();
    }
    let mut t: String = s.chars().take(max.saturating_sub(1)).collect();
    t.push('\u{2026}');
    t
}

/// The summary a fork starts a fresh conversation from: the thread's title, what the person asked (each ask cut short, the newest
/// kept when there are too many), the files the runs up to `upto` changed, and the last answer. Plain text for the agent, in a block.
/// `parts` are the thread's parts in order, `runs` its runs; only what belongs to runs up to and including `upto` is told.
pub fn summary(task: &Task, parts: &[Part], runs: &[Run], upto: &RunId, files: &[String]) -> String {
    let intro = format!("This conversation starts from a summary of an earlier thread, \u{201c}{}\u{201d}. Its files are in this folder as that thread left them.", task.title);
    compose("neko-fork-summary", &intro, task, parts, runs, upto, files)
}

/// What a thread tells its agent when its next run is on another account (docs/knowledge/accounts.md): the same summary a fork carries, in
/// the same thread. The conversation itself stays in the first account's folder, so the new account's agent starts a session of its own
/// from this and the files as the runs left them.
pub fn handoff(task: &Task, parts: &[Part], runs: &[Run], upto: &RunId, files: &[String], from: &str, to: &str) -> String {
    let intro = format!("This thread went on from {from} to {to}, and this is a new session: it starts from a summary of what was done so far. The files are in this folder as the earlier runs left them.");
    compose("neko-handoff", &intro, task, parts, runs, upto, files)
}

fn compose(tag: &str, intro: &str, task: &Task, parts: &[Part], runs: &[Run], upto: &RunId, files: &[String]) -> String {
    let included: Vec<&RunId> = runs.iter().take_while(|r| &r.id != upto).map(|r| &r.id).chain(std::iter::once(upto)).collect();
    let mine = |p: &&Part| p.run.as_ref().is_none_or(|r| included.contains(&r));
    let mut asks: Vec<String> = parts
        .iter()
        .filter(mine)
        .filter_map(|p| match &p.body {
            PartBody::Person { text } if !text.trim().is_empty() => Some(cut(text, ASK_CHARS)),
            _ => None,
        })
        .collect();
    if asks.is_empty() {
        asks.push(cut(&task.words, ASK_CHARS));
    }
    // The newest asks are kept when there are too many for the room.
    let mut room = ASKS_CHARS;
    let mut kept: Vec<&String> = Vec::new();
    for a in asks.iter().rev() {
        let n = a.chars().count() + 4;
        if n > room && !kept.is_empty() {
            break;
        }
        room = room.saturating_sub(n);
        kept.push(a);
    }
    kept.reverse();
    let last = parts.iter().filter(mine).rev().find_map(|p| match &p.body {
        PartBody::Agent { text, .. } if !text.trim().is_empty() => Some(cut(text, ANSWER_CHARS)),
        _ => None,
    });
    let mut out = format!("<{tag}>\n{intro}\n");
    out.push_str(&format!("\nWhat the person asked{}:\n", if kept.len() < asks.len() { " (the earlier asks are left out)" } else { "" }));
    for a in &kept {
        out.push_str(&format!("- {}\n", a.replace('\n', " ")));
    }
    if files.is_empty() {
        out.push_str("\nFiles changed: none.\n");
    } else {
        out.push_str("\nFiles changed:\n");
        for f in files.iter().take(40) {
            out.push_str(&format!("- {f}\n"));
        }
        if files.len() > 40 {
            out.push_str(&format!("- and {} more\n", files.len() - 40));
        }
    }
    if let Some(l) = last {
        out.push_str(&format!("\nThe last answer:\n{l}\n"));
    }
    out.push_str(&format!("</{tag}>"));
    out
}

/// What a fork from an earlier run than the newest tells its agent: the conversation it carries is the whole one, but the files are those
/// of the chosen run. Said so, because the CLI is not asked to cut its history there (docs/knowledge/side-and-fork.md).
pub fn earlier_note(at: &str) -> String {
    format!("<neko-fork-note>\nThis thread was forked from an earlier point, {at}. The conversation above may go on past it: treat what came after as not having happened here. The files in this folder are as they were at that point.\n</neko-fork-note>")
}

/// The words of a first run of a fork: the context for the agent, then what the person wrote.
pub fn first_words(context: Option<&str>, words: &str) -> String {
    match context.filter(|c| !c.is_empty()) {
        Some(c) => format!("{c}\n\n{words}"),
        None => words.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use neko_protocol::PartId;

    fn task() -> Task {
        serde_json::from_value(serde_json::json!({"id":"t1","workspace":"ws","words":"Add a login page","title":"Add a login page","created_ms":0,"status":"done"})).expect("a task")
    }

    fn run(id: &str) -> Run {
        serde_json::from_value(serde_json::json!({"id":id,"task":"t1","runtime":"claude","status":"done","started_ms":0,"workdir":"/w"})).expect("a run")
    }

    fn part(seq: u64, run: Option<&str>, body: PartBody) -> Part {
        Part { id: PartId(format!("p{seq}")), task: TaskId("t1".into()), run: run.map(|r| RunId(r.into())), seq, at_ms: 0, ended_ms: Some(0), body }
    }

    #[test]
    fn the_summary_holds_the_title_the_asks_the_files_and_the_last_answer_up_to_the_run() {
        let parts = vec![
            part(1, Some("r1"), PartBody::Person { text: "Add a login page".into() }),
            part(2, Some("r1"), PartBody::Agent { text: "Added login.html.".into(), done: true }),
            part(3, Some("r2"), PartBody::Person { text: "Now the logout".into() }),
            part(4, Some("r2"), PartBody::Agent { text: "Added logout.".into(), done: true }),
        ];
        let runs = vec![run("r1"), run("r2")];
        let s = summary(&task(), &parts, &runs, &RunId("r1".into()), &["login.html".to_owned()]);
        assert!(s.contains("Add a login page") && s.contains("- login.html") && s.contains("Added login.html."), "{s}");
        assert!(!s.contains("Now the logout") && !s.contains("Added logout."), "nothing after the run: {s}");
        let s2 = summary(&task(), &parts, &runs, &RunId("r2".into()), &[]);
        assert!(s2.contains("Now the logout") && s2.contains("Added logout.") && s2.contains("Files changed: none."), "{s2}");
    }

    #[test]
    fn a_long_thread_keeps_its_newest_asks_and_says_so() {
        let mut parts = Vec::new();
        for i in 0..40u64 {
            parts.push(part(i + 1, Some("r1"), PartBody::Person { text: format!("ask number {i} {}", "x".repeat(250)) }));
        }
        let s = summary(&task(), &parts, &[run("r1")], &RunId("r1".into()), &[]);
        assert!(s.contains("the earlier asks are left out") && s.contains("ask number 39") && !s.contains("ask number 0 "), "{s}");
    }

    #[test]
    fn first_words_put_the_context_before_the_persons_own() {
        assert_eq!(first_words(Some("C"), "hello"), "C\n\nhello");
        assert_eq!(first_words(None, "hello"), "hello");
        assert_eq!(first_words(Some(""), "hello"), "hello");
    }
}
