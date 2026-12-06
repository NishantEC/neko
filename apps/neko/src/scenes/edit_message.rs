//! The scenes of editing a message you sent (docs/knowledge/composer.md, "Editing a message you sent"): the editor on the last message
//! with an attachment, the daemon's refusal under it, an edited message ("‹ 2 of 2 ›"), and its earlier version read-only. Placeholder data
//! only.

use neko_protocol::{Changes, PartBody, RunId, RunStatus, TaskStatus};

use super::{Script, done_script, open_with, run, sample_tasks, start};
use crate::edit::Editing;
use crate::state::App;

const FILE: &str = "/Users/example/Library/Application Support/neko/worktrees/x7k2m9qa/.neko/attachments/3f9a1c20/brief.pdf";

/// A thread with a first message and a second one that started a run which changed files: the second is the last.
fn two(s: &mut App, words: &str) {
    let task = &sample_tasks()[1];
    let first = done_script(s, task);
    let at = start(s) + 20 * 60_000;
    let mut second = Script::new(task, "run_2", at);
    second.seq = first.seq;
    second.person(words);
    second.tool("Grep", "Settings docs/", "{\n  \"pattern\": \"Settings\",\n  \"path\": \"docs/\"\n}", "docs/help.md:31", neko_protocol::ToolState::Done, 1);
    second.tool("Edit", "docs/help.md", "{\n  \"file_path\": \"docs/help.md\"\n}", "The file was edited.", neko_protocol::ToolState::Done, 1);
    second.say("The help page now says **Preferences** too. That was the last place.", true);
    let mut r2 = run("run_2", task, RunStatus::Done, at, 31);
    r2.changes = Some(Changes { files: 1, added: 3, removed: 3, generated: 0 });
    r2.session = Some("9d41b7".into());
    let r1 = run("run_1", task, RunStatus::Done, start(s), 134);
    open_with(s, TaskStatus::Done, vec![r1, r2], vec![first, second]);
}

/// Two messages, neither being edited.
pub fn closed(s: &mut App) {
    two(s, "Also rename it in the help pages.");
}

/// The editor open on the last message: its words, an attachment, Save and Cancel.
pub fn editor(s: &mut App) {
    two(s, &format!("Also rename it in the help pages.\n\n[File: {FILE}]"));
    open_editor(s, "run_2", None);
}

/// The daemon refused the save, in words, and the editor stays.
pub fn refused(s: &mut App) {
    two(s, "Also rename it in the help pages.");
    open_editor(s, "run_2", Some("Neko did not undo this run: The thread's branch has new commits since this run, so Neko did not touch it. Revert the commits instead. Nothing was changed. The message was not edited."));
}

fn open_editor(s: &mut App, run: &str, error: Option<&str>) {
    let (Some(task), Some(book)) = (s.open.clone(), s.book()) else { return };
    let words = book.parts.iter().find_map(|p| if p.run.as_ref().is_some_and(|r| r.0 == run) { if let PartBody::Person { text } = &p.body { Some(text.clone()) } else { None } } else { None }).unwrap_or_default();
    let (clean, kept) = neko_protocol::attach::split(&words);
    let mut input = rune::TextEdit::new(clean);
    input.focused = true;
    s.edit.open = Some(Editing { task, run: RunId(run.into()), input, kept, error: error.map(str::to_owned), saving: false });
}

/// The last message after an edit: the new version in use, with "‹ 2 of 2 ›" under it; the older one is folded away.
pub fn versions(s: &mut App) {
    edited(s);
}

/// The same thread with the person on version 1: the earlier message and its run, read-only, with its note.
pub fn versions_old(s: &mut App) {
    edited(s);
    if let (Some(task), Some(book)) = (s.open.clone(), s.book()) {
        let chain = neko_protocol::edits::chains(&book.parts).remove(0);
        s.version_step(&task, &chain, -1);
    }
}

fn edited(s: &mut App) {
    two(s, "Also rename it in the help pages.");
    let task = sample_tasks()[1].clone();
    let at = start(s) + 40 * 60_000;
    let seq = s.book().map_or(0, |b| b.parts.iter().map(|p| p.seq).max().unwrap_or(0));
    let mut third = Script::new(&task, "run_3", at);
    third.seq = seq;
    third.person("Also rename it in the help pages, but leave the changelog alone.");
    third.part(PartBody::Edited { from_run: RunId("run_2".into()), to_run: RunId("run_3".into()) }, 0, true);
    third.tool("Edit", "docs/help.md", "{\n  \"file_path\": \"docs/help.md\"\n}", "The file was edited.", neko_protocol::ToolState::Done, 1);
    third.say("Done: the help page says **Preferences**, and **CHANGELOG.md** is as it was.", true);
    let mut r3 = run("run_3", &task, RunStatus::Done, at, 24);
    r3.changes = Some(Changes { files: 1, added: 3, removed: 3, generated: 0 });
    r3.session = Some("c7e215".into());
    if let Some(b) = s.books.get_mut(&task.id) {
        b.runs.push(r3);
        b.parts.extend(third.parts);
        if let Some(r2) = b.runs.iter_mut().find(|r| r.id.0 == "run_2") {
            r2.undo = Some(neko_protocol::RunUndo { state: neko_protocol::UndoState::Removed, why: None, changes: r2.changes, committed: false, commits: 0, head: None });
        }
    }
}
