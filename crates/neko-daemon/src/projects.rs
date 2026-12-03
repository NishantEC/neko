//! Project servers in the daemon (docs/knowledge/plugins.md, "From your projects"): a project's `.mcp.json` is read when the project
//! is added, while a screen watches, and when a run in it starts. Files are read with no lock held.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use neko_core::projects::{self, Changed, ProjectRead};
use neko_core::mcp::Target;
use neko_protocol::plugins::Plugin;
use neko_protocol::{Change, ErrorCode, Reply, Request, ServerMessage};

use crate::server::{Shared, lock};

fn send(shared: &Shared, changes: Vec<Changed>) {
    for c in changes {
        let (revision, change) = match c {
            Changed::Added(plugin, revision) => (revision, Change::PluginAdded { plugin }),
            Changed::Updated(plugin, revision) => (revision, Change::PluginUpdated { plugin }),
            Changed::Removed(plugin, revision) => (revision, Change::PluginRemoved { plugin }),
        };
        shared.broadcast(&ServerMessage::Event { revision, change });
    }
}

/// The folders of the projects on the list.
fn folders(shared: &Shared) -> Vec<(String, String)> {
    lock(&shared.core).workspaces().unwrap_or_default().into_iter().filter(|w| w.is_active()).filter_map(|w| w.folder.map(|f| (w.id, f))).collect()
}

/// Looks at one project's folder and takes what it finds. Returns what was read.
pub fn sync_one(shared: &Shared, ws: &str, folder: &str) -> ProjectRead {
    let read = projects::read(folder);
    let mut core = lock(&shared.core);
    if let Ok(changes) = core.sync_project_plugins(ws, folder, &read) {
        send(shared, changes);
    }
    read
}

/// Looks at every project's folder again. Returns how many projects have a `.mcp.json` servers record or file to watch.
pub fn sync_all(shared: &Shared) -> usize {
    let mut watched = 0;
    for (ws, folder) in folders(shared) {
        if shared.stopping.load(Ordering::SeqCst) {
            break;
        }
        let read = sync_one(shared, &ws, &folder);
        if !read.servers.is_empty() || read.problem.is_some() {
            watched += 1;
        }
    }
    watched
}

/// A project was added or brought back.
pub fn added(shared: &Shared, ws: &str) {
    if let Some((_, f)) = folders(shared).into_iter().find(|(w, _)| w == ws) {
        sync_one(shared, ws, &f);
        crate::plugins::poke();
    }
}

/// The project was removed from the list: so are its servers. Called with the core locked.
pub fn forget(shared: &Shared, core: &mut neko_core::Core, ws: &str) {
    if let Ok(gone) = core.remove_project_plugins(ws) {
        send(shared, gone.into_iter().map(|(id, rev)| Changed::Removed(id, rev)).collect());
    }
}

/// The servers a run of `cat` in project `ws` gets: read again now, then those approved exactly as they are. The `neko` name and a
/// name a plugin of the person's already gives the run are left out, said in words.
pub fn for_run(shared: &Arc<Shared>, cat: &str, ws: &str, taken: &[String]) -> (Vec<(String, Target)>, Vec<String>) {
    let mut out = Vec::new();
    let mut left = Vec::new();
    let Some((_, folder)) = folders(shared).into_iter().find(|(w, _)| w == ws) else { return (out, left) };
    let read = sync_one(shared, ws, &folder);
    let plugins: Vec<Plugin> = lock(&shared.core).project_plugins_for(cat, ws).unwrap_or_default();
    let live: BTreeMap<String, &projects::ProjectServer> = read.servers.iter().map(|s| (s.manifest.name.to_lowercase(), s)).collect();
    for p in plugins {
        let Some(s) = live.get(&p.name.to_lowercase()) else { continue };
        // What runs is what the file says now, and only when that is what was approved.
        if s.manifest.digest(Some(&folder)) != p.digest {
            continue;
        }
        if taken.iter().any(|t| t.eq_ignore_ascii_case(&p.name)) {
            left.push(format!("{} from this project's .mcp.json was left out of this run: a plugin of yours has that name.", p.name));
            continue;
        }
        out.push((p.name.clone(), projects::target(&p, &s.live)));
    }
    (out, left)
}

/// The requests of the project servers and the Project page. None: not one of them.
pub fn quick(shared: &Arc<Shared>, request: &Request) -> Option<Reply> {
    Some(match request {
        Request::ApproveProjectPlugins { workspace, plugins } => {
            let mut core = lock(&shared.core);
            match core.approve_project_plugins(workspace, plugins) {
                Ok(done) => reply(shared, done),
                Err(e) => crate::plugins::error(e),
            }
        }
        Request::DeclineProjectPlugins { workspace } => {
            let mut core = lock(&shared.core);
            match core.decline_project_plugins(workspace) {
                Ok(done) => reply(shared, done),
                Err(e) => crate::plugins::error(e),
            }
        }
        Request::GetProjectBrings { workspace } => {
            let Some((_, folder)) = folders(shared).into_iter().find(|(w, _)| w == workspace) else {
                return Some(Reply::error(ErrorCode::NotFound, "There is no such project."));
            };
            let read = sync_one(shared, workspace, &folder);
            match lock(&shared.core).project_brings(workspace, &read) {
                Ok(brings) => Reply::ProjectBrings { brings },
                Err(e) => Reply::error(ErrorCode::Internal, e.to_string()),
            }
        }
        _ => return None,
    })
}

fn reply(shared: &Shared, done: Vec<(Plugin, u64)>) -> Reply {
    let mut plugins = Vec::new();
    for (p, rev) in done {
        shared.broadcast(&ServerMessage::Event { revision: rev, change: Change::PluginUpdated { plugin: p.clone() } });
        plugins.push(p);
    }
    Reply::Plugins { plugins }
}
