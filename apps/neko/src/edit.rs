//! Editing a message you sent (docs/knowledge/composer.md, "Editing a message you sent"): what the window keeps of it. The rules (which
//! message, when) are `neko_protocol::edits`, the same the daemon refuses by. Saving sends `edit_message`; the daemon undoes the run's files
//! and starts a new run in a fork of the session before it. The older versions stay, folded behind "‹ 2 of 3 ›".

use std::collections::HashMap;

use neko_protocol::attach::Attached;
use neko_protocol::edits::{self, Edit};
use neko_protocol::{PartBody, Reply, Request, RunId, Task, TaskId};
use rune::TextEdit;

use crate::state::{App, Asked, Book};

/// The editor open on one message.
#[derive(Clone, Debug)]
pub struct Editing {
    pub task: TaskId,
    /// The run the message started: what the daemon calls the message.
    pub run: RunId,
    pub input: TextEdit,
    /// The attachments the message has and keeps (each has a ✕ in the editor).
    pub kept: Vec<Attached>,
    /// Why the daemon refused the save, in its own words.
    pub error: Option<String>,
    pub saving: bool,
}

#[derive(Default)]
pub struct EditState {
    pub open: Option<Editing>,
    /// The version a person stepped to, by the message's first run: (index, how many versions there were). A version added since shows the
    /// newest again.
    pub pinned: HashMap<(TaskId, RunId), (usize, usize)>,
    /// What the editor's box edits when none is open (never drawn then).
    scratch: TextEdit,
}

/// The run that started the thread's first message, which the thread holds as its words (no part of its own).
pub fn head_run(book: &Book) -> Option<&RunId> {
    let first = book.runs.first()?;
    (!book.parts.iter().any(|p| matches!(p.body, PartBody::Person { .. }) && p.run.as_ref() == Some(&first.id))).then_some(&first.id)
}

/// The words of the message `run` started.
pub fn message_words<'a>(task: &'a Task, book: &'a Book, run: &RunId) -> Option<&'a str> {
    match book.parts.iter().filter(|p| matches!(p.body, PartBody::Person { .. }) && p.run.as_ref() == Some(run)).min_by_key(|p| p.seq) {
        Some(p) => Some(p.body.text()),
        None => (head_run(book) == Some(run)).then_some(task.words.as_str()),
    }
}

impl App {
    /// What Edit says for the message `run` started in `task`, or None for a thread whose messages are not the person's to edit (a kitten's).
    pub fn edit_rule(&self, task: &Task, book: &Book, run: &RunId) -> Edit {
        edits::can_edit(&book.parts, &book.runs, run, task.subagent.is_some())
    }

    /// The editor of the open thread, when it is open on it.
    pub fn editing(&self) -> Option<&Editing> {
        self.edit.open.as_ref().filter(|e| Some(&e.task) == self.open.as_ref())
    }

    /// The editor's box.
    pub fn edit_input_mut(&mut self) -> &mut TextEdit {
        match self.edit.open.as_mut() {
            Some(e) => &mut e.input,
            None => &mut self.edit.scratch,
        }
    }

    /// Edit on the message `run` started: the bubble turns into the editor, with the words and the attachments it has.
    pub fn edit_begin(&mut self, run: RunId) {
        let Some(task) = self.open_task().cloned() else { return };
        let Some(book) = self.book() else { return };
        if !self.edit_rule(&task, book, &run).is_yes() {
            return;
        }
        let Some(words) = message_words(&task, book, &run) else { return };
        let (clean, kept) = neko_protocol::attach::split(words);
        let mut input = TextEdit::new(clean);
        input.focused = true;
        let end = input.text.len();
        input.set_selection(end, end);
        self.edit.open = Some(Editing { task: task.id, run, input, kept, error: None, saving: false });
    }

    /// Cancel, and Escape: the message is as it was.
    pub fn edit_cancel(&mut self) {
        self.edit.open = None;
    }

    /// Escape closes the editor first.
    pub fn edit_escape(&mut self) -> bool {
        self.edit.open.take().is_some()
    }

    /// The ✕ on one of the editor's attachments.
    pub fn edit_drop_attachment(&mut self, at: usize) {
        if let Some(e) = self.edit.open.as_mut().filter(|e| at < e.kept.len()) {
            e.kept.remove(at);
            e.error = None;
        }
    }

    /// Whether Save can be pressed: words or an attachment, and nothing being saved.
    pub fn edit_can_save(&self) -> bool {
        self.edit.open.as_ref().is_some_and(|e| !e.saving && (!e.input.text.trim().is_empty() || !e.kept.is_empty()))
    }

    /// Save: the daemon undoes the run's files and starts the new run; a refusal comes back in words, under the editor.
    pub fn edit_save(&mut self) {
        if !self.edit_can_save() {
            return;
        }
        let Some(e) = self.edit.open.as_mut() else { return };
        let words = edits::words_with(&e.input.text, &e.kept);
        e.error = None;
        e.saving = true;
        let request = Request::EditMessage { task: e.task.clone(), run: e.run.clone(), words, attachments: Vec::new() };
        match self.send(request) {
            Some(id) => {
                self.asked.insert(id, Asked::EditMessage);
            }
            None => {
                if let Some(e) = self.edit.open.as_mut() {
                    e.saving = false;
                    e.error = Some("Neko is not connected. Try again in a moment.".to_owned());
                }
            }
        }
    }

    /// The daemon's answer to a save: the editor closes when the new run started, and says why not otherwise.
    pub fn edit_reply(&mut self, asked: &Option<Asked>, reply: &Reply) -> bool {
        if !matches!(asked, Some(Asked::EditMessage)) {
            return false;
        }
        match reply {
            Reply::Error { message, .. } => {
                if let Some(e) = self.edit.open.as_mut() {
                    e.saving = false;
                    e.error = Some(message.clone());
                }
            }
            _ => {
                self.edit.open = None;
                // The newest version is the one in view.
                if let Some(task) = self.open.clone() {
                    self.edit.pinned.retain(|(t, _), _| t != &task);
                }
            }
        }
        true
    }

    /// Which version of an edited message is in view: the person's pick, or the newest.
    pub fn version_shown(&self, task: &TaskId, chain: &[RunId]) -> usize {
        let newest = chain.len().saturating_sub(1);
        match chain.first().and_then(|first| self.edit.pinned.get(&(task.clone(), first.clone()))) {
            Some(&(at, len)) if len == chain.len() && at < len => at,
            _ => newest,
        }
    }

    /// ‹ and ›: one version back or on. Nothing changes but what is read.
    pub fn version_step(&mut self, task: &TaskId, chain: &[RunId], by: isize) {
        let now = self.version_shown(task, chain) as isize;
        let to = (now + by).clamp(0, chain.len() as isize - 1) as usize;
        if let Some(first) = chain.first() {
            self.edit.pinned.insert((task.clone(), first.clone()), (to, chain.len()));
        }
        // An editor open on a message that is going out of view closes.
        self.edit.open = None;
    }
}
