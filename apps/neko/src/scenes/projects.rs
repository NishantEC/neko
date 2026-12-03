//! The project scenes (docs/knowledge/plugins.md "From your projects", docs/knowledge/projects.md): the Needs you card for a project's
//! `.mcp.json`, the same after an entry changed, and Settings ▸ Plugins with the servers of two projects. Placeholder data only.

use neko_protocol::plugins::{Access, Approval, Manifest, Mcp, Plugin, PluginAsk, PluginKind, PluginProject, ProjectAsk, ProjectServerAsk};
use neko_protocol::{Need, NeedsItem};

use super::{ago, with_workspaces};
use crate::state::App;

fn mcp(command: &str, args: &[&str], env: &[&str]) -> Mcp {
    Mcp { command: Some(command.into()), args: args.iter().map(|a| (*a).to_owned()).collect(), env: env.iter().map(|k| ((*k).to_owned(), crate_marker())).collect(), ..Mcp::default() }
}

fn web(url: &str, headers: &[&str]) -> Mcp {
    Mcp { url: Some(url.into()), headers: headers.iter().map(|k| ((*k).to_owned(), crate_marker())).collect(), ..Mcp::default() }
}

fn crate_marker() -> String {
    "(set in .mcp.json)".into()
}

/// A project's server as the daemon keeps it: no value of its own, scoped to `ws`.
fn server(n: u32, ws: &str, project: &str, name: &str, m: Mcp, approval: Approval, enabled: bool) -> Plugin {
    let manifest = Manifest::mcp_v1(name, "0", None, m, Vec::new());
    let folder = format!("/Users/example/{project}");
    let digest = manifest.digest(Some(&folder));
    Plugin {
        id: format!("plugin_{n:026}"),
        name: name.into(),
        version: "0".into(),
        description: None,
        kind: PluginKind::Mcp,
        folder: None,
        approved_digest: (approval == Approval::Approved).then(|| digest.clone()),
        approved_ms: (approval == Approval::Approved).then_some(1),
        digest,
        manifest,
        approval,
        changes: Vec::new(),
        enabled,
        access: Access::default(),
        values: Vec::new(),
        missing: Vec::new(),
        last_check: None,
        problem: None,
        created_ms: i64::from(n),
        changed_ms: i64::from(n),
        project: Some(PluginProject { workspace: ws.into(), name: project.into() }),
        previous: None,
    }
}

fn acme_servers(approval: Approval) -> Vec<Plugin> {
    let a = |n, name: &str, m| server(n, "ws_acme", "acme-api", name, m, approval, true);
    vec![
        a(1, "github", mcp("npx", &["-y", "@acme/github-server"], &["GITHUB_TOKEN"])),
        a(2, "docs", mcp("node", &["tools/docs-server.js", "--space", "engineering"], &[])),
        a(3, "tracker", web("https://mcp.example.com/v1", &["Authorization"])),
        a(4, "database", mcp("docker", &["run", "--rm", "-i", "acme/db-mcp"], &["DATABASE_URL", "READ_ONLY"])),
        a(5, "notes", mcp("uvx", &["acme-notes-mcp"], &[])),
    ]
}

fn ask_of_project(plugins: &[Plugin], project: &str, ws: &str) -> PluginAsk {
    let servers: Vec<ProjectServerAsk> = plugins
        .iter()
        .map(|p| {
            let a = crate::plugins::ask_of(p);
            ProjectServerAsk { plugin: p.id.clone(), name: p.name.clone(), digest: p.digest.clone(), runs: a.runs, remote: a.remote, passes: a.passes, changed: a.changed, changes: a.changes }
        })
        .collect();
    PluginAsk {
        plugin: String::new(),
        name: project.into(),
        version: "0".into(),
        digest: String::new(),
        runs: String::new(),
        remote: false,
        passes: Vec::new(),
        changed: servers.iter().any(|s| s.changed),
        changes: Vec::new(),
        description: None,
        folder: None,
        card: Vec::new(),
        project: Some(ProjectAsk { workspace: ws.into(), project: project.into(), total: servers.len() as u32, servers }),
    }
}

fn item(s: &App, ask: PluginAsk, minutes: i64) -> NeedsItem {
    let p = ask.project.clone().expect("a project's ask");
    NeedsItem { id: format!("project-mcp:{}", p.workspace), task: neko_protocol::TaskId(String::new()), workspace: String::new(), title: p.title(), cat: String::new(), cat_name: String::new(), since_ms: ago(s, minutes), need: Need::Plugin { ask }, subagent: None }
}

/// The card: five servers wait, none seen before.
pub fn needs_you_project_mcp(s: &mut App) {
    with_workspaces(s);
    let list = acme_servers(Approval::Waiting);
    s.needs = vec![item(s, ask_of_project(&list, "acme-api", "ws_acme"), 3)];
    s.plugins = list;
    s.open_needs();
}

/// Eight servers wait: the card still shows its answers at the top and three servers, then "and 5 more".
pub fn needs_you_project_mcp_many(s: &mut App) {
    with_workspaces(s);
    let a = |n: u32, name: &str, m| server(n, "ws_acme", "acme-api", name, m, Approval::Waiting, true);
    let list = vec![
        a(1, "github", mcp("npx", &["-y", "@acme/github-server"], &["GITHUB_TOKEN"])),
        a(2, "docs", mcp("node", &["tools/docs-server.js", "--space", "engineering"], &[])),
        a(3, "database", mcp("docker", &["run", "--rm", "-i", "acme/db-mcp"], &["DATABASE_URL", "READ_ONLY"])),
        a(4, "notes", mcp("uvx", &["acme-notes-mcp"], &[])),
        a(5, "search", mcp("npx", &["-y", "@acme/search-server"], &["SEARCH_KEY"])),
        a(6, "logs", mcp("node", &["tools/logs-server.js"], &[])),
        a(7, "metrics", mcp("uvx", &["acme-metrics-mcp"], &["METRICS_URL"])),
        a(8, "deploys", mcp("npx", &["-y", "@acme/deploy-server"], &["DEPLOY_TOKEN"])),
    ];
    s.needs = vec![item(s, ask_of_project(&list, "acme-api", "ws_acme"), 3)];
    s.plugins = list;
    s.open_needs();
}

/// The same project after the file's entry for `docs` changed, and one new server.
pub fn needs_you_project_mcp_changed(s: &mut App) {
    with_workspaces(s);
    let mut list = acme_servers(Approval::Approved);
    list[1].approval = Approval::Changed;
    list[1].approved_digest = Some("sha256:before".into());
    list[1].changes = vec!["Runs: node tools/docs-server.js --space engineering to node tools/docs-server.js --space all".into()];
    list[4].approval = Approval::Waiting;
    list[4].approved_digest = None;
    list[4].approved_ms = None;
    let waiting: Vec<Plugin> = vec![list[1].clone(), list[4].clone()];
    let mut ask = ask_of_project(&waiting, "acme-api", "ws_acme");
    if let Some(p) = &mut ask.project {
        p.total = 5;
    }
    s.needs = vec![item(s, ask, 6)];
    s.plugins = list;
    s.open_needs();
}

/// Settings ▸ Plugins: two projects' servers under "From your projects", in every state.
pub fn plugins_from_projects(s: &mut App) {
    with_workspaces(s);
    let mut list = acme_servers(Approval::Approved);
    list[1].approval = Approval::Changed;
    list[1].approved_digest = Some("sha256:before".into());
    list[1].changes = vec!["Runs: node tools/docs-server.js to node tools/docs-server.js --space engineering".into()];
    list[2].approval = Approval::Waiting;
    list[2].approved_digest = None;
    list[3].enabled = false;
    list[4].approval = Approval::Declined;
    list[4].approved_digest = None;
    let web_site = server(6, "ws_web", "Acme marketing website redesign for the spring launch", "figma", mcp("npx", &["-y", "figma-developer-mcp", "--stdio"], &["FIGMA_API_KEY"]), Approval::Waiting, true);
    list.push(web_site);
    s.plugins = list;
    s.settings_open = true;
    s.settings_page = crate::plugins::SETTINGS_PAGE;
    s.tasks_loaded = true;
}

// ---- The Project page ---------------------------------------------------------------------------------------------------------------

fn brings(ws: &str, mcp_total: u32, mcp_approved: u32) -> neko_protocol::ProjectBrings {
    neko_protocol::ProjectBrings { workspace: ws.into(), skills: 17, claude_md: true, settings_file: true, mcp_total, mcp_approved, mcp_waiting: mcp_total - mcp_approved, mcp_off: 0, problem: None }
}

/// acme-api: a thread working (tofu's), one that needs the person, mochi napping until her round's next time, finished threads.
fn acme(s: &mut App) {
    use neko_protocol::schedule::Schedule;
    with_workspaces(s);
    s.cats = super::sample_cats();
    let mut work = super::task(61, "Make the retry limit configurable", 12);
    work.workspace = "ws_acme".into();
    work.folder = Some("/Users/example/acme-api".into());
    work.cat = Some("cat_tofu".into());
    work.status = neko_protocol::TaskStatus::Working;
    work.thread_status = neko_protocol::ThreadStatus::Working;
    work.latest_line = "Running the tests for retry.rs.".into();
    s.tasks.push(work);
    let docs = super::round(s, 71, "Docs check", "Check the docs for broken links.", "cat_mochi", "ws_acme", Schedule::Daily { at: "18:00".into() });
    s.rounds = vec![docs];
    s.rounds_loaded = true;
    s.project_open = Some("ws_acme".into());
}

pub fn project_page(s: &mut App) {
    acme(s);
    s.project_brings.insert("ws_acme".into(), brings("ws_acme", 7, 3));
}

/// A project that nothing has happened in.
pub fn project_page_empty(s: &mut App) {
    with_workspaces(s);
    let mut w = s.workspaces.iter().find(|w| w.id == "ws_acme").cloned().expect("a sample project");
    w.id = "ws_garden".into();
    w.name = "garden-notes".into();
    w.folder = Some("/Users/example/garden-notes".into());
    s.workspaces.push(w);
    s.project_brings.insert("ws_garden".into(), neko_protocol::ProjectBrings { workspace: "ws_garden".into(), ..Default::default() });
    s.project_open = Some("ws_garden".into());
}

/// While the folder is being read.
pub fn project_page_reading(s: &mut App) {
    acme(s);
}

/// Servers wait for approval.
pub fn project_page_waiting(s: &mut App) {
    acme(s);
    s.project_brings.insert("ws_acme".into(), brings("ws_acme", 4, 0));
}
