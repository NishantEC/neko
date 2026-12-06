//! Checks, the app's side (docs/knowledge/checks.md): a project's list as the daemon holds it, the form that adds or edits a command,
//! and the answers on a thread whose checks kept failing. Nothing here runs a check; every press is a request.

use neko_protocol::checks::{ChecksAnswer, ProjectChecks};
use neko_protocol::{PartId, Reply, Request};
use rune::TextEdit;

use crate::state::{App, Asked};

/// The small form that adds a command or edits one.
pub struct CheckForm {
    pub workspace: String,
    /// The check being edited; None adds a new one.
    pub id: Option<String>,
    pub name: TextEdit,
    pub command: TextEdit,
    pub error: Option<String>,
}

impl App {
    /// Asks for a project's checks (its page opened).
    pub fn ask_checks(&mut self, ws: &str) {
        if let Some(id) = self.send(Request::GetChecks { workspace: ws.to_owned() }) {
            self.asked.insert(id, Asked::Checks);
        }
    }

    fn checks_request(&mut self, r: Request) {
        if let Some(id) = self.send(r) {
            self.asked.insert(id, Asked::Checks);
        }
    }

    pub fn set_checks_on(&mut self, ws: &str, on: bool) {
        self.checks_request(Request::SetChecksOn { workspace: ws.to_owned(), on });
    }

    pub fn set_check_enabled(&mut self, ws: &str, id: &str, enabled: bool) {
        self.checks_request(Request::SetCheckEnabled { workspace: ws.to_owned(), check: id.to_owned(), enabled });
    }

    pub fn remove_check(&mut self, ws: &str, id: &str) {
        self.checks_request(Request::RemoveCheck { workspace: ws.to_owned(), check: id.to_owned() });
    }

    pub fn reset_checks(&mut self, ws: &str) {
        self.checks_request(Request::ResetChecks { workspace: ws.to_owned() });
    }

    pub fn set_checks_timeout(&mut self, ws: &str, secs: u64) {
        self.checks_request(Request::SetChecksTimeout { workspace: ws.to_owned(), secs });
    }

    /// "Add command…" (no `id`) or Edit.
    pub fn open_check_form(&mut self, ws: &str, id: Option<&str>) {
        let existing = id.and_then(|i| self.project_checks.get(ws).and_then(|p| p.checks.iter().find(|c| c.id == i)).cloned());
        let (name, command) = existing.map(|c| (c.name, c.command)).unwrap_or_default();
        self.checks_form = Some(CheckForm { workspace: ws.to_owned(), id: id.map(str::to_owned), name: TextEdit::new(&name), command: TextEdit::new(&command), error: None });
    }

    pub fn close_check_form(&mut self) {
        self.checks_form = None;
    }

    /// The form's Save: the command is the person's own from now on (the list becomes theirs).
    pub fn save_check(&mut self) {
        let Some(f) = &mut self.checks_form else { return };
        let (name, command) = (f.name.text.trim().to_owned(), f.command.text.trim().to_owned());
        if command.is_empty() {
            f.error = Some("Write the command to run.".into());
            return;
        }
        let name = if name.is_empty() { command.split_whitespace().next().unwrap_or("check").to_owned() } else { name };
        let r = Request::SaveCheck { workspace: f.workspace.clone(), check: f.id.clone(), name, command };
        self.checks_request(r);
    }

    /// The offer card's "Turn on": checks on for the project, and the card is answered.
    pub fn turn_on_checks_from_offer(&mut self, ws: &str, card: &PartId) {
        self.checks_answered.insert(card.clone());
        self.set_checks_on(ws, true);
    }

    /// The offer card's "Not now": the card keeps its words and loses its buttons.
    pub fn dismiss_checks_offer(&mut self, card: &PartId) {
        self.checks_answered.insert(card.clone());
    }

    /// Try again or Leave it on a Needs you card of checks that failed three times.
    pub fn answer_checks(&mut self, item: &str, answer: ChecksAnswer) {
        let Some(task) = self.needs.iter().find(|i| i.id == item).map(|i| i.task.clone()) else { return };
        if let Some(id) = self.send(Request::AnswerChecks { task: task.clone(), answer }) {
            self.asked.insert(id, Asked::Answer { item: item.to_owned(), task, from_notification: false });
            self.answered(item);
        }
    }

    /// Replies about checks. True when it was one.
    pub(crate) fn checks_reply(&mut self, asked: &Option<Asked>, reply: &Reply) -> bool {
        match (asked, reply) {
            (_, Reply::Checks { checks }) => {
                self.take_checks(checks.clone());
                self.checks_form = None;
                true
            }
            (Some(Asked::Checks), Reply::Error { message, .. }) => {
                match &mut self.checks_form {
                    Some(f) => f.error = Some(message.clone()),
                    None => self.refusal = Some(crate::state::Refusal { title: "Neko did not change the checks".into(), words: message.clone(), reveal: None }),
                }
                true
            }
            _ => false,
        }
    }

    pub(crate) fn take_checks(&mut self, c: ProjectChecks) {
        self.project_checks.insert(c.workspace.clone(), c);
    }
}
