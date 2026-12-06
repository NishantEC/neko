//! Pull requests in the app (docs/knowledge/pull-requests.md): what the daemon last said opening one would do, the sheet (a title Neko
//! wrote, Ready for review or Draft, the base), and the presses: Open, Push, Stop watching, a project's settings. Neko pushes and the
//! person's own `gh` opens it; this only asks, and only on the person's press.

use std::collections::{HashMap, HashSet};

use neko_protocol::pr::{PrSettings, PullRequest};
use neko_protocol::{PartBody, PrPlan, Reply, Request, TaskId};
use rune::TextEdit;

use crate::state::{App, Asked, Refusal};

/// What the screen knows about pull requests.
#[derive(Default)]
pub struct PrUi {
    /// What opening one would do, per thread (None: nothing is offered), as the daemon last said.
    pub plans: HashMap<TaskId, Option<PrPlan>>,
    asked: HashSet<TaskId>,
    stale: HashSet<TaskId>,
    /// The sheet, when it is open.
    pub sheet: Option<PrSheet>,
    /// A project's settings, as the daemon last said.
    pub settings: HashMap<String, PrSettings>,
}

/// The Open sheet: the title being edited, Ready or Draft, and the base.
pub struct PrSheet {
    pub task: TaskId,
    pub plan: PrPlan,
    pub title: TextEdit,
    /// The description, as Neko wrote it and the person edits it.
    pub body: TextEdit,
    pub draft: bool,
    pub base: String,
    /// What the daemon (or git, or gh) said when it did not open one, plainly.
    pub error: Option<String>,
    /// Sent, and not yet answered.
    pub busy: bool,
}

impl App {
    /// Each frame: the plan of the open thread, asked once and again after anything that changes it.
    pub fn pr_sync(&mut self, root: &TaskId, working: bool, has_runs: bool) {
        let ui = &self.ship.pr;
        let want = has_runs && !working && (!ui.plans.contains_key(root) || ui.stale.contains(root)) && !ui.asked.contains(root);
        if want && let Some(id) = self.send(Request::GetPrPlan { task: root.clone() }) {
            self.ship.pr.stale.remove(root);
            self.ship.pr.asked.insert(root.clone());
            self.asked.insert(id, Asked::PrPlan(root.clone()));
        }
    }

    /// A run, a line or a pull request of the thread changed: what Open can do is asked again.
    pub fn pr_changed(&mut self, task: &TaskId) {
        self.ship.pr.stale.insert(task.clone());
        self.ship.pr.asked.remove(task);
    }

    /// The plan Open… opens: only when something is offered. A plan with a reason (gh is not signed in) is shown, off.
    pub fn pr_offer(&self, task: &TaskId) -> Option<&PrPlan> {
        self.ship.pr.plans.get(task)?.as_ref()
    }

    /// Whether Open… can be pressed now: offered, no reason against it, the thread at rest.
    pub fn pr_can_open(&self, task: &TaskId) -> bool {
        self.pr_offer(task).is_some_and(|p| p.why.is_none()) && self.busy_words(task).is_none()
    }

    /// The thread's newest pull request, as its card says.
    pub fn newest_pr(&self, task: &TaskId) -> Option<&PullRequest> {
        self.books.get(task)?.parts.iter().rev().find_map(|p| if let PartBody::PullRequest { pr } = &p.body { Some(pr) } else { None })
    }

    /// Open pull request… (the Overview, next to Land): the sheet opens on what Neko wrote.
    pub fn press_open_pr(&mut self, task: &TaskId) {
        if !self.pr_can_open(task) {
            return;
        }
        let Some(plan) = self.pr_offer(task).cloned() else { return };
        let (title, body, draft, base) = (TextEdit::new(&plan.title), TextEdit::new(&plan.body), plan.draft, plan.base.clone());
        self.ship.pr.sheet = Some(PrSheet { task: task.clone(), plan, title, body, draft, base, error: None, busy: false });
    }

    pub fn close_pr_sheet(&mut self) {
        self.ship.pr.sheet = None;
    }

    pub fn set_pr_sheet_draft(&mut self, draft: bool) {
        if let Some(s) = &mut self.ship.pr.sheet {
            s.draft = draft;
        }
    }

    pub fn set_pr_sheet_base(&mut self, base: &str) {
        if let Some(s) = &mut self.ship.pr.sheet {
            s.base = base.to_owned();
        }
    }

    /// The sheet's Open: the title as edited, the body Neko wrote, the base and Ready or Draft as chosen.
    pub fn send_open_pr(&mut self) {
        let Some(sheet) = &self.ship.pr.sheet else { return };
        let title = sheet.title.text.trim().to_owned();
        if title.is_empty() || sheet.busy {
            return;
        }
        let (task, body, base, draft) = (sheet.task.clone(), sheet.body.text.trim().to_owned(), sheet.base.clone(), sheet.draft);
        if let Some(id) = self.send(Request::OpenPr { task: task.clone(), title, body, base, draft }) {
            self.asked.insert(id, Asked::OpenPr(task));
            if let Some(s) = &mut self.ship.pr.sheet {
                s.busy = true;
                s.error = None;
            }
        }
    }

    /// Push on the pull request row: the thread's new commits go to GitHub.
    pub fn press_push_pr(&mut self, task: &TaskId, pr: &str) {
        if let Some(id) = self.send(Request::PushPr { task: task.clone(), pr: pr.to_owned() }) {
            self.asked.insert(id, Asked::PushPr(task.clone()));
        }
    }

    /// Stop watching, or Watch again.
    pub fn press_watch_pr(&mut self, task: &TaskId, pr: &str, on: bool) {
        if let Some(id) = self.send(Request::WatchPr { task: task.clone(), pr: pr.to_owned(), on }) {
            self.asked.insert(id, Asked::WatchPr);
        }
    }

    /// A project's pull request settings (its page opened).
    pub fn ask_pr_settings(&mut self, ws: &str) {
        if let Some(id) = self.send(Request::GetPrSettings { workspace: ws.to_owned() }) {
            self.asked.insert(id, Asked::PrSettings);
        }
    }

    /// A change to a project's settings: `edit` is applied to what the daemon last said.
    pub fn change_pr_settings(&mut self, ws: &str, edit: impl FnOnce(&mut PrSettings)) {
        let mut settings = self.ship.pr.settings.get(ws).cloned().unwrap_or_default();
        edit(&mut settings);
        if let Some(id) = self.send(Request::SetPrSettings { workspace: ws.to_owned(), settings: settings.clone() }) {
            self.ship.pr.settings.insert(ws.to_owned(), settings);
            self.asked.insert(id, Asked::PrSettings);
        }
    }

    /// The daemon's answers about pull requests; true when it was one.
    pub(crate) fn pr_reply(&mut self, asked: &Option<Asked>, reply: &Reply) -> bool {
        match (asked, reply) {
            (Some(Asked::PrPlan(task)), Reply::PrPlan { plan }) => {
                self.ship.pr.asked.remove(task);
                self.ship.pr.plans.insert(task.clone(), plan.clone());
                true
            }
            (Some(Asked::PrPlan(task)), Reply::Error { .. }) => {
                // Nothing to read here (no folder, not a repository): nothing is offered.
                self.ship.pr.asked.remove(task);
                self.ship.pr.plans.insert(task.clone(), None);
                true
            }
            (Some(Asked::OpenPr(task)), Reply::Ok) => {
                self.ship.pr.sheet = None;
                self.pr_changed(task);
                self.say("Opened the pull request.", false);
                true
            }
            (Some(Asked::OpenPr(task)), Reply::Error { message, .. }) => {
                // The sheet stays open with what was said, plainly.
                if let Some(s) = &mut self.ship.pr.sheet
                    && &s.task == task
                {
                    s.busy = false;
                    s.error = Some(message.clone());
                }
                self.pr_changed(task);
                true
            }
            (Some(Asked::PushPr(task)), Reply::Ok) => {
                self.pr_changed(task);
                self.say("Pushed.", false);
                true
            }
            (Some(Asked::PushPr(_)), Reply::Error { message, .. }) => {
                self.refusal = Some(Refusal { title: "Neko did not push".into(), words: message.clone(), reveal: None });
                true
            }
            (Some(Asked::WatchPr), Reply::Ok) => true,
            (Some(Asked::WatchPr), Reply::Error { message, .. }) => {
                self.refusal = Some(Refusal { title: "Neko did not change the watch".into(), words: message.clone(), reveal: None });
                true
            }
            (_, Reply::PrSettings { workspace, settings }) => {
                self.ship.pr.settings.insert(workspace.clone(), settings.clone());
                true
            }
            (Some(Asked::PrSettings), Reply::Error { .. }) => true,
            _ => false,
        }
    }
}
