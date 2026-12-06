//! Import from Claude Code, the window's side (docs/knowledge/import.md): the sheet, its quiet offer, and the daemon's two answers.
//!
//! Nothing is asked of the daemon until the sheet opens, and the daemon reads nothing until it is asked: no scan runs in the
//! background. The sheet lists one project's folder (File ▸ Import from Claude Code…, ⌘K, or the offer), preselects the last seven days,
//! and Import sends the ticked sessions. The person's own folder pick ("Show sessions from another folder…") is the only other place
//! sessions are looked for, and only in the folder they pick.

use std::collections::BTreeSet;

use neko_protocol::{ClaudeSession, ClaudeSessions, ImportPick, ImportResult, Reply, Request, SessionState, Workspace};

use crate::state::{App, Asked, Pick};
use crate::ui::toast::ToastSpec;

/// The sessions touched in the last seven days are ticked when a list arrives.
pub const RECENT_MS: i64 = 7 * 24 * 3_600_000;

/// Where the sheet stands.
#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    /// No project with a folder is added yet: the sheet says so and offers to add one.
    NoProject,
    /// Asked the daemon for the list.
    Loading,
    Listed(ClaudeSessions),
    /// The ticked sessions were sent.
    Importing,
    /// The daemon said why it could not list or import.
    Problem(String),
}

/// The import sheet's state.
#[derive(Clone, Debug, PartialEq)]
pub struct ImportSheet {
    /// The project the sessions come into.
    pub workspace: Option<String>,
    /// The one folder the person picked to list instead of the project's own.
    pub folder: Option<String>,
    pub phase: Phase,
    /// The ids of the sessions ticked.
    pub ticked: BTreeSet<String>,
    /// The project list is open.
    pub projects_open: bool,
}

impl ImportSheet {
    pub fn sessions(&self) -> &[ClaudeSession] {
        match &self.phase {
            Phase::Listed(l) => &l.sessions,
            _ => &[],
        }
    }

    /// The sessions that can still be brought in.
    pub fn importable(&self) -> impl Iterator<Item = &ClaudeSession> {
        self.sessions().iter().filter(|s| s.state == SessionState::New)
    }
}

impl App {
    /// Whether the daemon can be asked (a picture or a test has none and shows the screens as they are).
    fn can_import(&self) -> bool {
        matches!(self.daemon, crate::state::Daemon::Connected | crate::state::Daemon::Absent)
    }

    /// The projects a session can be brought into: added, not removed, with a folder.
    pub fn import_projects(&self) -> Vec<&Workspace> {
        self.workspaces.iter().filter(|w| w.is_active() && w.folder.is_some() && !w.missing).collect()
    }

    /// The project the sheet starts on: the one the open thread belongs to, else the one the new-thread screen is on, else the first.
    fn import_default_project(&self) -> Option<String> {
        let projects = self.import_projects();
        let from_thread = self.open_task().map(|t| t.workspace.clone());
        let from_page = self.project_open.clone();
        [from_page, from_thread, Some(self.workspace.clone())].into_iter().flatten().find(|id| projects.iter().any(|w| &w.id == id)).or_else(|| projects.first().map(|w| w.id.clone()))
    }

    /// File ▸ Import from Claude Code…, the ⌘K action and the offer's button: opens the sheet and asks for the list of one project's folder.
    pub fn open_import(&mut self) {
        self.menu_open = None;
        self.close_palette();
        let workspace = self.import_default_project();
        self.import = Some(ImportSheet { workspace: workspace.clone(), folder: None, phase: if workspace.is_some() { Phase::Loading } else { Phase::NoProject }, ticked: BTreeSet::new(), projects_open: false });
        self.import_ask();
    }

    /// Opens the sheet on a project (the Project page's offer).
    pub fn open_import_for(&mut self, workspace: &str) {
        self.open_import();
        if self.import.as_ref().and_then(|i| i.workspace.as_deref()) != Some(workspace) {
            self.import_choose_project(workspace);
        }
    }

    pub fn close_import(&mut self) {
        self.import = None;
    }

    fn import_ask(&mut self) {
        let Some(sheet) = &self.import else { return };
        let Some(ws) = sheet.workspace.clone() else { return };
        let folder = sheet.folder.clone();
        if let Some(id) = self.send(Request::ListClaudeSessions { workspace: ws, folder }) {
            self.asked.insert(id, Asked::ImportList);
        } else if let Some(sheet) = &mut self.import {
            sheet.phase = Phase::Problem("Neko cannot reach its daemon right now.".into());
        }
    }

    /// Another project in the project list: its own folder is listed.
    pub fn import_choose_project(&mut self, id: &str) {
        let Some(sheet) = &mut self.import else { return };
        sheet.workspace = Some(id.to_owned());
        sheet.folder = None;
        sheet.ticked.clear();
        sheet.projects_open = false;
        sheet.phase = Phase::Loading;
        self.import_ask();
    }

    /// A project chosen by its name in the list.
    pub fn import_choose_project_named(&mut self, name: &str) {
        if let Some(id) = self.import_projects().iter().find(|w| w.name == name).map(|w| w.id.clone()) {
            self.import_choose_project(&id);
        }
    }

    /// The person picked a folder with "Show sessions from another folder…": that folder is listed, not the project's.
    pub fn import_pick_folder(&mut self, folder: String) {
        let Some(sheet) = &mut self.import else { return };
        sheet.folder = Some(folder);
        sheet.ticked.clear();
        sheet.phase = Phase::Loading;
        self.import_ask();
    }

    /// Back to the project's own folder.
    pub fn import_own_folder(&mut self) {
        let Some(sheet) = &mut self.import else { return };
        sheet.folder = None;
        sheet.ticked.clear();
        sheet.phase = Phase::Loading;
        self.import_ask();
    }

    pub fn import_toggle(&mut self, id: &str) {
        let Some(sheet) = &mut self.import else { return };
        if !sheet.importable().any(|s| s.id == id) {
            return;
        }
        if !sheet.ticked.remove(id) {
            sheet.ticked.insert(id.to_owned());
        }
    }

    pub fn import_select_all(&mut self) {
        if let Some(sheet) = &mut self.import {
            sheet.ticked = sheet.importable().map(|s| s.id.clone()).collect();
        }
    }

    pub fn import_select_none(&mut self) {
        if let Some(sheet) = &mut self.import {
            sheet.ticked.clear();
        }
    }

    /// Import: the ticked sessions, in the order the sheet lists them.
    pub fn import_go(&mut self) {
        let Some(sheet) = &mut self.import else { return };
        let (Some(ws), Phase::Listed(list)) = (sheet.workspace.clone(), &sheet.phase) else { return };
        let picks: Vec<ImportPick> = list.sessions.iter().filter(|s| sheet.ticked.contains(&s.id) && s.state == SessionState::New).map(|s| ImportPick { folder: s.folder.clone(), session: s.id.clone() }).collect();
        if picks.is_empty() {
            return;
        }
        sheet.phase = Phase::Importing;
        if let Some(id) = self.send(Request::ImportClaudeSessions { workspace: ws, sessions: picks }) {
            self.asked.insert(id, Asked::Import);
        }
    }

    /// The offer is dismissed for good.
    pub fn dismiss_import_offer(&mut self) {
        self.import_offer_dismissed = true;
        if self.persist {
            let _ = std::thread::Builder::new().name("neko-prefs".into()).spawn(|| {
                let _ = rune::prefs::Prefs::open(crate::PREFS_ID).set(crate::IMPORT_OFFER_KEY, &true);
            });
        }
    }

    /// Whether the quiet offer shows on the new-thread screen: nothing yet in the project the next thread goes to (or in all of Neko, when
    /// no project is added), and it was not dismissed.
    pub fn import_offer_here(&self) -> bool {
        if self.import_offer_dismissed || self.import.is_some() || !self.can_import() {
            return false;
        }
        match self.chosen().filter(|w| w.folder.is_some()) {
            Some(w) => self.tasks_in(&w.id).is_empty(),
            None => self.tasks.iter().all(|t| !t.listed()),
        }
    }

    /// Whether the offer shows on a project's page: it has no threads.
    pub fn import_offer_in(&self, workspace: &str) -> bool {
        !self.import_offer_dismissed && self.import.is_none() && self.can_import() && self.tasks_in(workspace).is_empty()
    }

    /// The offer's words: for this project when one is chosen.
    pub fn import_offer_words(&self, project: bool) -> &'static str {
        if project { "Bring in your Claude Code sessions for this project" } else { "Bring in your Claude Code sessions" }
    }

    /// A session's date as the sheet writes it: "3 Dec".
    pub fn import_date(&self, ms: i64) -> String {
        const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
        let l = neko_protocol::schedule::local_parts(&*self.zone(), ms);
        let today = neko_protocol::schedule::local_parts(&*self.zone(), self.now_ms);
        if l.day_number == today.day_number {
            "Today".to_owned()
        } else if l.day_number == today.day_number - 1 {
            "Yesterday".to_owned()
        } else if l.year == today.year {
            format!("{} {}", l.day, MONTHS[(l.month as usize).clamp(1, 12) - 1])
        } else {
            format!("{} {} {}", l.day, MONTHS[(l.month as usize).clamp(1, 12) - 1], l.year)
        }
    }

    /// The daemon's answers about import. True when it was one.
    pub(crate) fn import_reply(&mut self, asked: &Option<Asked>, reply: &Reply) -> bool {
        match (asked, reply) {
            (Some(Asked::ImportList), Reply::ClaudeSessions { sessions }) => {
                self.take_import_list(sessions.clone());
                true
            }
            (Some(Asked::ImportList), Reply::Error { message, .. }) => {
                if let Some(sheet) = &mut self.import {
                    sheet.phase = Phase::Problem(message.clone());
                }
                true
            }
            (Some(Asked::Import), Reply::ClaudeImported { result }) => {
                self.import_done(result.clone());
                true
            }
            (Some(Asked::Import), Reply::Error { message, .. }) => {
                if let Some(sheet) = &mut self.import {
                    sheet.phase = Phase::Problem(message.clone());
                }
                true
            }
            _ => false,
        }
    }

    /// A list came: ticked are the new sessions touched in the last seven days.
    fn take_import_list(&mut self, list: ClaudeSessions) {
        let now = self.now_ms;
        let Some(sheet) = &mut self.import else { return };
        // An answer for a project or folder the sheet has left is not this sheet's.
        let wanted = sheet.folder.as_ref().map(|f| vec![f.clone()]);
        if sheet.workspace.as_deref() != Some(list.workspace.as_str()) || wanted.is_some_and(|w| w != list.folders) {
            return;
        }
        sheet.ticked = list.sessions.iter().filter(|s| s.state == SessionState::New && now - s.ended_ms <= RECENT_MS).map(|s| s.id.clone()).collect();
        sheet.phase = Phase::Listed(list);
    }

    /// The import is done: the sheet closes, a toast says what came in and what did not, and one new thread opens.
    fn import_done(&mut self, result: ImportResult) {
        self.import = None;
        let words = result.words();
        let made: Vec<_> = result.results.iter().filter(|r| !r.already).filter_map(|r| r.task.clone()).collect();
        let first = made.first().cloned().or_else(|| result.results.iter().find_map(|r| r.task.clone()));
        self.say(words.clone(), false);
        self.toasts.push(ToastSpec::new(if made.is_empty() { "Nothing new to import" } else { "Imported from Claude Code" }).description(words));
        if made.len() == 1
            && let Some(id) = first
        {
            self.open_task_id(&id);
        }
    }

    /// "Show sessions from another folder…": the Mac's folder panel.
    pub fn import_other_folder(&mut self) {
        self.effects.push(crate::state::Effect::PickFolder(Pick::ImportFolder));
    }
}
