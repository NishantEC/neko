//! Committing and landing in the app (docs/knowledge/commit.md): what the daemon last said a commit would hold and what each landing
//! line can do, asked again when a run or a line of the thread changes; the commit sheet's state; the presses. Neko runs git; this only
//! asks, after the sheet or a question that names the branch.

use std::collections::{HashMap, HashSet};

use neko_protocol::land::LandUndoKind;
use neko_protocol::{CommitPlan, LandedNow, PartBody, PartId, Reply, Request, TaskId};
use rune::TextEdit;

use crate::state::{App, Asked, Confirm, Refusal};

/// What the screen knows about committing and landing, per thread.
#[derive(Default)]
pub struct Ship {
    /// What a commit would hold (None: nothing to commit), as the daemon last said.
    pub plans: HashMap<TaskId, Option<CommitPlan>>,
    /// What each landing line can do, as the daemon last said.
    pub landed: HashMap<TaskId, Vec<LandedNow>>,
    /// Asked and not yet answered.
    asked_plan: HashSet<TaskId>,
    asked_landed: HashSet<TaskId>,
    /// To be asked again.
    stale_plan: HashSet<TaskId>,
    stale_landed: HashSet<TaskId>,
    /// A landings answer that failed: asked again after a second, not every frame, and never taken for "nothing can be done".
    landed_retry: std::collections::HashMap<TaskId, std::time::Instant>,
    /// The commit sheet, when it is open.
    pub sheet: Option<Sheet>,
    /// Pull requests (`pull-requests.md`).
    pub pr: crate::pr::PrUi,
}

/// The commit sheet: the message being edited and the files that go in.
pub struct Sheet {
    pub task: TaskId,
    pub plan: CommitPlan,
    pub edit: TextEdit,
    /// What the daemon (or git, or a hook) said when it did not commit, plainly.
    pub error: Option<String>,
    /// Sent, and not yet answered.
    pub busy: bool,
}

impl App {
    /// The thread whose commit and landings the open conversation shows: a thread, never a kitten or a Cattain's own thread.
    fn ship_root(&self) -> Option<TaskId> {
        let t = self.open_task()?;
        (t.subagent.is_none() && !t.cattain).then(|| t.id.clone())
    }

    /// Each frame: what the open thread needs asked, once.
    pub fn ship_sync(&mut self) {
        let Some(root) = self.ship_root() else { return };
        let Some(book) = self.books.get(&root) else { return };
        let working = book.running().is_some();
        let has_runs = !book.runs.is_empty();
        let has_landing = book.parts.iter().any(|p| matches!(&p.body, PartBody::Landed { state: neko_protocol::LandedState::Landed, .. }));
        let ship = &self.ship;
        let want_plan = has_runs && !working && (!ship.plans.contains_key(&root) || ship.stale_plan.contains(&root)) && !ship.asked_plan.contains(&root);
        let waiting = ship.landed_retry.get(&root).is_some_and(|at| std::time::Instant::now() < *at);
        let want_landed = has_landing && (!ship.landed.contains_key(&root) || ship.stale_landed.contains(&root)) && !ship.asked_landed.contains(&root) && !waiting;
        if want_plan && let Some(id) = self.send(Request::GetCommit { task: root.clone() }) {
            self.ship.stale_plan.remove(&root);
            self.ship.asked_plan.insert(root.clone());
            self.asked.insert(id, Asked::CommitPlan(root.clone()));
        }
        self.pr_sync(&root, working, has_runs);
        if want_landed && let Some(id) = self.send(Request::GetLanded { task: root.clone() }) {
            self.ship.stale_landed.remove(&root);
            self.ship.asked_landed.insert(root.clone());
            self.asked.insert(id, Asked::Landed(root.clone()));
        }
    }

    /// A run, a landing line or a commit of the thread changed: what Commit and Undo can do is asked again.
    pub fn ship_changed(&mut self, task: &TaskId) {
        self.ship.stale_plan.insert(task.clone());
        self.ship.stale_landed.insert(task.clone());
        self.ship.asked_plan.remove(task);
        self.ship.asked_landed.remove(task);
        self.pr_changed(task);
    }

    /// The plan Commit… opens: only when there is something to commit and the thread is at rest.
    pub fn commit_offer(&self, task: &TaskId) -> Option<&CommitPlan> {
        let plan = self.ship.plans.get(task)?.as_ref()?;
        (plan.why.is_none() && self.busy_words(task).is_none() && !plan.files.is_empty()).then_some(plan)
    }

    /// What a landing line can do now.
    pub fn landed_now(&self, task: &TaskId, part: &PartId) -> Option<&LandedNow> {
        self.ship.landed.get(task)?.iter().find(|n| &n.part == part)
    }

    /// A standing landing line whose undo offer has not arrived (just landed, just undone, or asked again): its Undo shows off, saying
    /// "Checking\u{2026}", never a silent grey button.
    pub fn landed_pending(&self, task: &TaskId, part: &PartId) -> bool {
        self.landed_now(task, part).is_none()
            && (!self.ship.landed.contains_key(task) || self.ship.stale_landed.contains(task) || self.ship.asked_landed.contains(task) || self.ship.landed_retry.contains_key(task))
    }

    /// The newest landing line that still stands, with what it can do now: the Overview's Undo is this one while it is the newest action.
    pub fn newest_landing(&self, task: &TaskId) -> Option<(PartId, Option<LandUndoKind>, String)> {
        let part = self.books.get(task)?.parts.iter().rev().find(|p| matches!(&p.body, PartBody::Landed { state: neko_protocol::LandedState::Landed, .. }))?;
        let PartBody::Landed { base, .. } = &part.body else { return None };
        Some((part.id.clone(), self.landed_now(task, &part.id).and_then(|n| n.kind), base.clone()))
    }

    /// Commit… (the run card, the Overview): the sheet opens on the suggested message and the files that go in.
    pub fn press_commit(&mut self, task: &TaskId) {
        let Some(plan) = self.commit_offer(task).cloned() else { return };
        let edit = TextEdit::new(&plan.message);
        self.ship.sheet = Some(Sheet { task: task.clone(), plan, edit, error: None, busy: false });
    }

    pub fn close_commit(&mut self) {
        self.ship.sheet = None;
    }

    /// The sheet's Commit: exactly the files it lists, with the message as edited; on a branch that is not Neko's own, naming it.
    pub fn send_commit(&mut self) {
        let Some(sheet) = &self.ship.sheet else { return };
        let message = sheet.edit.text.trim().to_owned();
        if message.is_empty() || sheet.busy {
            return;
        }
        let task = sheet.task.clone();
        let files = sheet.plan.files.iter().map(|f| f.path.clone()).collect();
        let branch = (!sheet.plan.own).then(|| sheet.plan.branch.clone());
        if let Some(id) = self.send(Request::Commit { task: task.clone(), message, files, branch }) {
            self.asked.insert(id, Asked::Commit(task));
            if let Some(s) = &mut self.ship.sheet {
                s.busy = true;
                s.error = None;
            }
        }
    }

    /// Undo or Revert on a landing line: asks first, naming the base.
    pub fn press_undo_land(&mut self, task: &TaskId, part: &PartId, kind: LandUndoKind) {
        let Some(PartBody::Landed { branch, base, before, .. }) = self.books.get(task).and_then(|b| b.parts.iter().find(|p| &p.id == part)).map(|p| p.body.clone()) else { return };
        self.confirm = Some(Confirm::UndoLand { task: task.clone(), part: part.clone(), kind, branch, base, before });
    }

    pub fn send_undo_land(&mut self, task: TaskId, part: PartId, kind: LandUndoKind) {
        if let Some(id) = self.send(Request::UndoLand { task: task.clone(), part, kind, confirmed: true }) {
            self.asked.insert(id, Asked::UndoLand(task));
        }
    }

    /// The daemon's answers about committing and landing; true when it was one.
    pub fn ship_reply(&mut self, asked: &Option<Asked>, reply: &Reply) -> bool {
        match (asked, reply) {
            (Some(Asked::CommitPlan(task)), Reply::CommitPlan { plan }) => {
                self.ship.asked_plan.remove(task);
                self.ship.plans.insert(task.clone(), plan.clone());
                true
            }
            (Some(Asked::CommitPlan(task)), Reply::Error { .. }) => {
                // Nothing to read here (no folder, not a repository): there is no Commit.
                self.ship.asked_plan.remove(task);
                self.ship.plans.insert(task.clone(), None);
                true
            }
            (Some(Asked::Landed(task)), Reply::Landings { items }) => {
                self.ship.asked_landed.remove(task);
                self.ship.landed_retry.remove(task);
                self.ship.landed.insert(task.clone(), items.clone());
                true
            }
            (Some(Asked::Landed(task)), Reply::Error { .. }) => {
                // Not "nothing can be done": the line would lose its Undo with no reason. Ask again in a second.
                self.ship.asked_landed.remove(task);
                self.ship.landed.remove(task);
                self.ship.landed_retry.insert(task.clone(), std::time::Instant::now() + std::time::Duration::from_secs(1));
                true
            }
            (Some(Asked::Commit(task)), Reply::Ok) => {
                self.ship.sheet = None;
                self.ship_changed(task);
                let root = self.root_of(task);
                self.pane.stale.insert(root.clone());
                self.pane.asked.remove(&root);
                self.say("Committed.", false);
                true
            }
            (Some(Asked::Commit(task)), Reply::Error { message, .. }) => {
                // The sheet stays open with what was said, plainly: a hook's own words, or why nothing was committed.
                if let Some(s) = &mut self.ship.sheet
                    && &s.task == task
                {
                    s.busy = false;
                    s.error = Some(message.clone());
                }
                self.ship_changed(task);
                true
            }
            (Some(Asked::UndoLand(task)), Reply::Ok) => {
                self.ship_changed(task);
                let root = self.root_of(task);
                self.pane.stale.insert(root.clone());
                self.pane.asked.remove(&root);
                self.say("Undone. Nothing else on the branch changed.", false);
                true
            }
            (Some(Asked::UndoLand(task)), Reply::Error { message, .. }) => {
                self.ship_changed(task);
                self.refusal = Some(Refusal { title: "Neko did not undo the landing".into(), words: message.clone(), reveal: None });
                true
            }
            _ => self.pr_reply(asked, reply),
        }
    }
}
