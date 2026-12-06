//! Side questions, forks and comments on selected text (docs/knowledge/side-and-fork.md): what the window keeps of them. The side
//! question's panel (`side_view.rs`) is a draft: closing it discards it, and its answer is never in the thread. A fork is a request
//! for a new thread, which opens when it comes. A comment puts the selected words in the composer as a quote.

use std::collections::HashMap;

use neko_protocol::{Reply, Request, RunId, SideState, TaskId};
use rune::TextEdit;

use crate::state::{App, Asked};

/// One thread's side question panel.
#[derive(Clone, Debug)]
pub struct Panel {
    /// The id this question goes by in the daemon (a new one for each ask).
    pub side: String,
    /// The question being typed.
    pub input: TextEdit,
    /// The words that were asked (what the answer is to).
    pub asked: Option<String>,
    /// Selected words the question is about, shown above the box.
    pub context: Option<String>,
    pub answer: String,
    pub state: Option<SideState>,
    pub note: Option<String>,
    /// "Discard this answer?" is on show.
    pub confirm: bool,
}

/// The words selected in the open thread's conversation, and where they came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection {
    pub task: TaskId,
    pub text: String,
    /// The run the selected words belong to, when they could be placed.
    pub run: Option<RunId>,
}

/// The fork menu, open on one message or run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForkMenu {
    pub task: TaskId,
    /// The run to fork at; None for a kitten's, which says it cannot be forked.
    pub run: Option<RunId>,
    /// The key of the button it opened from: the menu hangs under it.
    pub anchor: String,
}

#[derive(Default)]
pub struct Side {
    pub panels: HashMap<TaskId, Panel>,
    pub selection: Option<Selection>,
    pub fork_menu: Option<ForkMenu>,
    /// What the panel's box edits when there is no panel (it is never drawn then).
    scratch: TextEdit,
    counter: u32,
}

/// A quote block: each line behind `> `.
pub fn quote(words: &str) -> String {
    words.trim().lines().map(|l| if l.trim().is_empty() { ">".to_owned() } else { format!("> {l}") }).collect::<Vec<_>>().join("\n")
}

/// What "Add to thread" puts in the composer: the question and its answer as one quote.
pub fn qa_quote(question: &str, answer: &str) -> String {
    format!("{}\n>\n{}", quote(&format!("Side question: {}", question.trim())), quote(answer))
}

/// The words a question about a selection is sent with.
pub fn about_selection(context: &str, question: &str) -> String {
    format!("About this part of our conversation:\n{}\n\n{}", quote(context), question.trim())
}

impl App {
    /// The panel of the thread in view.
    pub fn side_panel(&self) -> Option<&Panel> {
        self.open.as_ref().and_then(|t| self.side.panels.get(t))
    }

    /// The box of the open thread's panel.
    pub fn side_input_mut(&mut self) -> &mut TextEdit {
        match self.open.clone().filter(|t| self.side.panels.contains_key(t)) {
            Some(t) => &mut self.side.panels.get_mut(&t).expect("a panel").input,
            None => &mut self.side.scratch,
        }
    }

    /// Whether a side question can be asked of the thread in view: a thread (not a kitten) the agent has begun.
    pub fn side_ready(&self) -> bool {
        self.thread_in_view().is_some() && self.books.get(self.open.as_ref().unwrap_or(&TaskId(String::new()))).is_some_and(|b| b.runs.iter().any(|r| r.session.is_some()))
    }

    /// ⌥⌘S and `/side`: the panel opens (on the selected words when there are some), its box focused.
    pub fn side_open(&mut self, question: Option<String>) -> bool {
        let Some(task) = self.thread_in_view() else { return false };
        let context = self.side.selection.take().filter(|s| s.task == task).map(|s| s.text);
        let panel = self.side.panels.entry(task).or_insert_with(|| Panel { side: String::new(), input: TextEdit::default(), asked: None, context: None, answer: String::new(), state: None, note: None, confirm: false });
        if context.is_some() {
            panel.context = context;
        }
        panel.confirm = false;
        let asks_now = question.as_deref().is_some_and(|q| !q.trim().is_empty());
        if let Some(q) = question.filter(|q| !q.trim().is_empty()) {
            panel.input = TextEdit::new(q);
        }
        panel.input.focused = true;
        // `/side words` asks at once.
        if asks_now {
            self.side_ask();
        }
        true
    }

    /// Sends the question in the panel's box.
    pub fn side_ask(&mut self) {
        let Some(task) = self.open.clone() else { return };
        self.side.counter += 1;
        let side = format!("side_{}_{}", self.now_ms, self.side.counter);
        let Some(panel) = self.side.panels.get_mut(&task) else { return };
        let question = panel.input.text.trim().to_owned();
        if question.is_empty() || panel.state == Some(SideState::Working) {
            return;
        }
        let words = match &panel.context {
            Some(c) => about_selection(c, &question),
            None => question.clone(),
        };
        panel.side = side.clone();
        panel.asked = Some(question);
        panel.answer.clear();
        panel.note = None;
        panel.state = Some(SideState::Working);
        panel.confirm = false;
        panel.input = TextEdit::default();
        if let Some(id) = self.send(Request::AskSide { task, side, question: words }) {
            self.asked.insert(id, Asked::Side);
        }
    }

    /// The daemon's reply to a side question or a fork: a refusal is said in the panel, or as a notice under the composer.
    pub fn side_reply(&mut self, asked: &Option<Asked>, reply: &Reply) -> bool {
        match (asked, reply) {
            (Some(Asked::Side), Reply::Error { message, .. }) => {
                if let Some(p) = self.open.as_ref().and_then(|t| self.side.panels.get_mut(t)) {
                    p.state = Some(SideState::Failed);
                    p.note = Some(message.clone());
                }
                true
            }
            (Some(Asked::Side), _) => true,
            (Some(Asked::Fork), Reply::Task { task }) => {
                let id = task.id.clone();
                self.upsert(task.clone());
                self.open_task_id(&id);
                self.replies.entry(id).or_default().focused = true;
                true
            }
            (Some(Asked::Fork), Reply::Error { message, .. }) => {
                self.shelf_refused(message.clone());
                true
            }
            _ => false,
        }
    }

    /// An answer so far: it is the panel's while the panel still asks that question.
    pub fn side_answer(&mut self, task: &TaskId, side: &str, text: String, state: SideState, note: Option<String>) {
        if let Some(p) = self.side.panels.get_mut(task).filter(|p| p.side == side) {
            p.answer = text;
            p.state = Some(state);
            p.note = note;
            // A finished question has been counted in the thread's usage.
            if state != SideState::Working {
                self.usage_stale.insert(task.clone());
                if self.usage_open {
                    self.ask_usage();
                }
            }
        }
    }

    /// The X, Escape and ⌘W-less close: an answer is asked about first, in one line; nothing else is.
    pub fn side_close(&mut self, force: bool) {
        let Some(task) = self.open.clone() else { return };
        let Some(p) = self.side.panels.get_mut(&task) else { return };
        if !force && !p.answer.trim().is_empty() && p.state != Some(SideState::Working) {
            p.confirm = true;
            return;
        }
        let side = p.side.clone();
        self.side.panels.remove(&task);
        if !side.is_empty() {
            self.send(Request::CloseSide { task, side });
        }
    }

    /// "Add to thread": the question and its answer go into the composer as a quote (not sent), and the panel is gone.
    pub fn side_add_to_thread(&mut self) {
        let Some(task) = self.open.clone() else { return };
        let Some(p) = self.side.panels.get(&task) else { return };
        let (Some(q), a) = (p.asked.clone(), p.answer.clone()) else { return };
        if a.trim().is_empty() {
            return;
        }
        self.quote_into_composer(&qa_quote(&q, &a));
        self.side_close(true);
    }

    /// Puts a quote at the end of the composer's words, then a blank line, the caret after it, the keyboard in the box.
    pub fn quote_into_composer(&mut self, block: &str) {
        let e = self.reply_mut();
        let end = e.text.len();
        e.set_selection(end, end);
        if !e.text.is_empty() && !e.text.ends_with("\n\n") {
            e.insert(if e.text.ends_with('\n') { "\n" } else { "\n\n" });
        }
        e.insert(block);
        e.insert("\n\n");
        e.focused = true;
    }

    /// A forked thread's transcript has arrived: its source's is asked for when this window has not got it (the carried turns), and the
    /// pane's overview is read again (its own copy and branch exist from the moment of the fork).
    pub fn ask_fork_source(&mut self, task: &TaskId) {
        let from = self.books.get(task).and_then(|b| b.parts.iter().find_map(|p| if let neko_protocol::PartBody::Forked { into: false, thread, summary: false, .. } = &p.body { Some(thread.clone()) } else { None }));
        if let Some(src) = from.filter(|s| !self.books.contains_key(s)) {
            self.send(Request::GetTranscript { task: src });
        }
        self.pane.overview.remove(task);
    }

    /// The window's selection in the open thread's conversation changed.
    pub fn selection_changed(&mut self, text: Option<String>, run: Option<RunId>) {
        let Some(task) = self.open.clone() else { return };
        self.side.selection = text.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty()).map(|text| Selection { task, text, run });
    }

    /// ⌥⌘C and Comment: the selected words go into the composer as a quote, the caret after it.
    pub fn comment_selection(&mut self) -> bool {
        let Some(sel) = self.side.selection.take().filter(|s| Some(&s.task) == self.open.as_ref()) else { return false };
        self.quote_into_composer(&quote(&sel.text));
        true
    }

    /// The run a fork from "here" is made at: the selection's, else the newest run that has ended.
    pub fn fork_run(&self) -> Option<RunId> {
        let sel = self.side.selection.as_ref().and_then(|s| s.run.clone());
        sel.or_else(|| self.book().and_then(|b| b.runs.iter().rev().find(|r| r.status != neko_protocol::RunStatus::Running).map(|r| r.id.clone())))
    }

    /// Fork the open thread at `run` (the whole conversation, or from a summary): a new thread, which opens when it is made.
    pub fn fork_at(&mut self, run: Option<RunId>, summary: bool) {
        let Some(task) = self.thread_in_view().or_else(|| self.open.clone()) else { return };
        self.side.fork_menu = None;
        self.side.selection = None;
        if let Some(id) = self.send(Request::ForkThread { task, run, summary }) {
            self.asked.insert(id, Asked::Fork);
        }
    }

    /// ⌥⌘F: the fork menu on the newest run, or the selection's.
    pub fn fork_menu_here(&mut self) -> bool {
        let Some(task) = self.thread_in_view() else { return false };
        let Some(run) = self.fork_run() else { return false };
        self.side.fork_menu = Some(ForkMenu { task, run: Some(run), anchor: "reply".to_owned() });
        true
    }

    /// Escape: the fork menu, then the selection's bar, then the side panel (a confirm first).
    pub fn side_escape(&mut self) -> bool {
        if self.side.fork_menu.take().is_some() {
            return true;
        }
        if self.side_panel().is_some() {
            if self.side_panel().is_some_and(|p| p.confirm) {
                if let Some(p) = self.open.clone().and_then(|t| self.side.panels.get_mut(&t)) {
                    p.confirm = false;
                }
            } else {
                self.side_close(false);
            }
            return true;
        }
        self.side.selection.take().is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quote_puts_every_line_behind_a_mark_and_the_question_leads_its_answer() {
        assert_eq!(quote("one\n\ntwo"), "> one\n>\n> two");
        assert_eq!(qa_quote("Why?", "Because.\nReally."), "> Side question: Why?\n>\n> Because.\n> Really.");
        assert_eq!(about_selection("a b", " Why? "), "About this part of our conversation:\n> a b\n\nWhy?");
    }
}
