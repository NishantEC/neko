//! Bringing in Claude Code sessions (docs/knowledge/import.md): the two requests, `list_claude_sessions` and `import_claude_sessions`.
//!
//! Nothing here runs by itself: no thread, no timer, no watch on the config folder. A request names one project, and the folders read
//! are that project's (its own and Neko's own copies of it) or the one the person picked. Files are read with no lock held, one line
//! at a time, and never changed.

use std::path::Path;
use std::sync::Arc;

use neko_core::import;
use neko_protocol::{Change, ClaudeSessions, ErrorCode, ImportPick, ImportResult, ImportedOne, Reply, ServerMessage, SessionState, Workspace};

use crate::server::{Shared, lock};

/// The project's record, when it is one the person can bring sessions into: it is there, not removed, and has a folder.
fn project(shared: &Shared, id: &str) -> Result<(Workspace, String), Reply> {
    let w = match lock(&shared.core).store.get_workspace(id) {
        Ok(Some(w)) => w,
        Ok(None) => return Err(Reply::error(ErrorCode::NotFound, "There is no such project.")),
        Err(e) => return Err(Reply::error(ErrorCode::Internal, e.to_string())),
    };
    if !w.is_active() {
        return Err(Reply::error(ErrorCode::Refused, format!("{} was removed from Neko. Add the folder again first.", w.name)));
    }
    match w.folder.clone() {
        Some(f) => Ok((w, f)),
        None => Err(Reply::error(ErrorCode::Refused, "No project is chosen: sessions are brought into a project with a folder.")),
    }
}

fn config() -> Result<std::path::PathBuf, Reply> {
    import::config_home().ok_or_else(|| Reply::error(ErrorCode::Refused, "Neko could not tell where Claude Code keeps its sessions."))
}

/// A folder the person picked must be a real, absolute path.
fn picked(folder: &str) -> Result<String, Reply> {
    let p = Path::new(folder);
    if !p.is_absolute() || !p.is_dir() {
        return Err(Reply::error(ErrorCode::InvalidWords, "That is not a folder."));
    }
    Ok(p.canonicalize().unwrap_or_else(|_| p.to_path_buf()).to_string_lossy().into_owned())
}

/// The sessions of a project's folder (and Neko's copies of it), or of the one folder the person picked, with what is already in Neko.
pub fn list(shared: &Arc<Shared>, workspace: &str, folder: Option<&str>) -> Reply {
    let (_w, project_folder) = match project(shared, workspace) {
        Ok(p) => p,
        Err(r) => return r,
    };
    let config = match config() {
        Ok(c) => c,
        Err(r) => return r,
    };
    let folders = match folder.filter(|f| !f.is_empty()) {
        Some(f) => match picked(f) {
            Ok(f) => vec![f],
            Err(r) => return r,
        },
        None => import::project_folders(&project_folder, &shared.runs.data_dir),
    };
    // The files are read here, with no lock held.
    let mut sessions: Vec<neko_protocol::ClaudeSession> = folders.iter().flat_map(|f| import::list_folder(&config, f)).collect();
    sessions.sort_by(|a, b| b.started_ms.cmp(&a.started_ms).then_with(|| a.id.cmp(&b.id)));
    let core = lock(&shared.core);
    for s in &mut sessions {
        if let Ok(Some(task)) = core.store.session_task(&s.id) {
            s.state = SessionState::Imported { task };
        }
    }
    Reply::ClaudeSessions { sessions: ClaudeSessions { workspace: workspace.to_owned(), folders, sessions } }
}

/// One thread for each session the person ticked. A session already in Neko is answered with its thread and not made again.
pub fn import(shared: &Arc<Shared>, workspace: &str, picks: &[ImportPick]) -> Reply {
    let (w, project_folder) = match project(shared, workspace) {
        Ok(p) => p,
        Err(r) => return r,
    };
    let config = match config() {
        Ok(c) => c,
        Err(r) => return r,
    };
    let allowed = import::project_folders(&project_folder, &shared.runs.data_dir);
    let mut results = Vec::new();
    for pick in picks {
        let one = |error: Option<&str>| ImportedOne { session: pick.session.clone(), task: None, already: false, turns: 0, unreadable: 0, error: error.map(str::to_owned) };
        if !import::valid_id(&pick.session) {
            results.push(one(Some("That is not a session.")));
            continue;
        }
        if let Ok(Some(task)) = lock(&shared.core).store.session_task(&pick.session) {
            results.push(ImportedOne { task: Some(task), already: true, ..one(None) });
            continue;
        }
        // Only the folders the sheet could have listed: the project's, its copies, or one the person picked (a real folder).
        let folder = if allowed.contains(&pick.folder) { pick.folder.clone() } else { match picked(&pick.folder) { Ok(f) => f, Err(_) => { results.push(one(Some("That folder is not there."))); continue; } } };
        let Some(session) = import::read_one(&config, &folder, &pick.session) else {
            results.push(one(Some("Claude Code's file for this session is not there any more.")));
            continue;
        };
        if session.messages == 0 {
            results.push(one(Some("This session has no messages to bring in.")));
            continue;
        }
        let made = {
            let mut core = lock(&shared.core);
            let mark = import::mark_words(session.started_ms.unwrap_or_else(|| core.now()), core.now(), &neko_protocol::schedule::SystemZone);
            core.import_session(&w, &folder, &session, &mark)
        };
        match made {
            Ok(b) => {
                shared.broadcast(&ServerMessage::Event { revision: b.revision, change: Change::TaskCreated { task: b.task.clone() } });
                results.push(ImportedOne { task: Some(b.task.id), turns: b.turns, unreadable: session.unreadable, ..one(None) });
            }
            Err(e) => results.push(one(Some(&e.to_string()))),
        }
    }
    Reply::ClaudeImported { result: ImportResult { workspace: workspace.to_owned(), results } }
}
