//! A project's MCP servers in the app (docs/knowledge/plugins.md, "From your projects"): the one Needs you card per project with
//! Allow all, Review each and Deny, and the same two answers in Settings ▸ Plugins. The words are the daemon's own (`ProjectAsk`).

use neko_protocol::plugins::{Approval, Plugin, PluginAsk, ProjectDigest};
use neko_protocol::{Need, Request};

use crate::plugins::Did;
use crate::state::{App, Asked};

/// The servers of a project that wait for the person (new, changed or declined and changed since), as the daemon has them now.
pub fn waiting<'a>(plugins: &'a [Plugin], ws: &str) -> Vec<&'a Plugin> {
    plugins.iter().filter(|p| p.project.as_ref().is_some_and(|x| x.workspace == ws) && matches!(p.approval, Approval::Waiting | Approval::Changed)).collect()
}

/// The projects that have servers, in the order their first server was added: (workspace id, name).
pub fn projects(plugins: &[Plugin]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for p in plugins {
        if let Some(x) = &p.project
            && !out.iter().any(|(w, _)| w == &x.workspace)
        {
            out.push((x.workspace.clone(), x.name.clone()));
        }
    }
    out
}

/// "Allow all": what a project's card says in one line for assistive technology and the briefing.
pub fn ask_sentence(a: &PluginAsk) -> String {
    let Some(p) = &a.project else { return String::new() };
    let servers: Vec<String> = p.servers.iter().map(|s| format!("{} runs {}", s.name, s.runs)).collect();
    format!("{}. {}", p.title(), servers.join("; "))
}

impl App {
    fn project_ask(&self, item: &str) -> Option<PluginAsk> {
        self.needs.iter().find(|i| i.id == item).and_then(|i| if let Need::Plugin { ask } = &i.need { Some(ask.clone()) } else { None }).filter(|a| a.project.is_some())
    }

    fn send_project(&mut self, request: Request, item: Option<String>, did: Did) -> bool {
        match self.send(request) {
            Some(id) => {
                self.asked.insert(id, Asked::ProjectPlugins { item, did });
                true
            }
            None => false,
        }
    }

    /// Allow all, on the card: each server with the digest the card showed.
    pub fn approve_project_need(&mut self, item: &str) {
        let Some(p) = self.project_ask(item).and_then(|a| a.project) else { return };
        let plugins = p.servers.iter().map(|s| ProjectDigest { plugin: s.plugin.clone(), digest: s.digest.clone() }).collect();
        if self.send_project(Request::ApproveProjectPlugins { workspace: p.workspace, plugins }, Some(item.to_owned()), Did::Approve) {
            self.answered(item);
        }
    }

    /// Deny, on the card.
    pub fn decline_project_need(&mut self, item: &str) {
        let Some(p) = self.project_ask(item).and_then(|a| a.project) else { return };
        if self.send_project(Request::DeclineProjectPlugins { workspace: p.workspace }, Some(item.to_owned()), Did::Decline) {
            self.answered(item);
        }
    }

    /// Review each: Settings ▸ Plugins, at the project's first server.
    pub fn review_project_need(&mut self, item: &str) {
        let Some(p) = self.project_ask(item).and_then(|a| a.project) else { return };
        self.open_plugins(None);
        self.focus_next = p.servers.first().map(|s| format!("project-server-{}-approve", s.plugin));
    }

    /// Allow all of a project's waiting servers, from Settings: the digests of what the list shows.
    pub fn approve_project_servers(&mut self, ws: &str) {
        let plugins: Vec<ProjectDigest> = waiting(&self.plugins, ws).iter().map(|p| ProjectDigest { plugin: p.id.clone(), digest: p.digest.clone() }).collect();
        if !plugins.is_empty() {
            self.send_project(Request::ApproveProjectPlugins { workspace: ws.to_owned(), plugins }, None, Did::Approve);
        }
    }

    pub fn decline_project_servers(&mut self, ws: &str) {
        self.send_project(Request::DeclineProjectPlugins { workspace: ws.to_owned() }, None, Did::Decline);
    }

    // ---- The Project page ----------------------------------------------------------------------------------------------------

    /// Opens a project's page (the sidebar's name, Search, the project's menu): its threads, cats and rounds are what the app holds;
    /// what the folder brings is asked for now.
    pub fn open_project(&mut self, ws: &str) {
        let Some(w) = self.workspace_of(ws).filter(|w| !w.is_general()) else { return };
        let id = w.id.clone();
        self.menu_open = None;
        self.go_new_thread();
        self.project_open = Some(id.clone());
        self.ask_brings(&id);
        self.ask_checks(&id);
        self.ask_project_recipe(&id);
        self.ask_pr_settings(&id);
        self.ask_dev_command(&id);
    }

    /// Asks what a project brings (skills, CLAUDE.md, MCP servers), read from its folder.
    pub fn ask_brings(&mut self, ws: &str) {
        if let Some(id) = self.send(Request::GetProjectBrings { workspace: ws.to_owned() }) {
            self.asked.insert(id, Asked::ProjectBrings);
        }
    }

    /// A project's server changed: the open page reads its folder again.
    pub(crate) fn project_servers_changed(&mut self, p: &Plugin) {
        let Some(x) = &p.project else { return };
        if self.project_open.as_deref() == Some(x.workspace.as_str()) {
            let ws = x.workspace.clone();
            self.ask_brings(&ws);
        }
    }
}
