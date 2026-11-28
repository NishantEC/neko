//! Carrying on after a restart (docs/knowledge/run-guard.md, "A restart"). A restart (an install, a crash, a quit) interrupts every
//! run that was working; with "After Neko restarts, continue interrupted threads" on (`Settings.resume_after_restart`, off by
//! default) the new daemon starts each such thread again, resuming its conversation with [`WORDS`].
//!
//! Which threads: those the last daemon's clean stop interrupted (it writes their ids to [`FILE`] in the data folder as it stops) and
//! those this daemon found cut off at start (the last one died). Only threads, never a kitten: a kitten cut off leaves its report and
//! its thread is woken by it (docs/knowledge/subagents.md). Only one that is still interrupted, and whose run had a conversation to
//! resume.

use std::path::Path;
use std::sync::Arc;

use neko_protocol::{TaskId, TaskStatus};

use crate::runs;
use crate::server::{Shared, lock};

/// The words the resumed run starts with.
pub const WORDS: &str = "Neko restarted; continue.";
/// The file in the data folder that lists the threads a clean stop interrupted, one id a line; read and removed at the next start.
pub const FILE: &str = "interrupted-at-quit";

/// At a clean stop: the threads it interrupted, for the next start.
pub fn remember(dir: &Path, tasks: &[TaskId]) {
    let path = dir.join(FILE);
    if tasks.is_empty() {
        let _ = std::fs::remove_file(&path);
        return;
    }
    let text: String = tasks.iter().map(|t| format!("{}\n", t.0)).collect();
    if let Err(e) = std::fs::write(&path, text) {
        eprintln!("neko-daemon: could not keep which threads were interrupted: {e}");
    }
}

/// At start: the threads the last clean stop interrupted (the file goes).
pub fn take(dir: &Path) -> Vec<TaskId> {
    let path = dir.join(FILE);
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let _ = std::fs::remove_file(&path);
    text.lines().map(str::trim).filter(|l| !l.is_empty()).map(|l| TaskId(l.to_owned())).collect()
}

/// At start, once everything runs: with the setting on, each interrupted thread in `tasks` gets a run that resumes it with [`WORDS`].
pub fn resume(shared: &Arc<Shared>, tasks: Vec<TaskId>) {
    let on = lock(&shared.core).store.settings().is_ok_and(|s| s.resume_after_restart);
    if !on || tasks.is_empty() {
        return;
    }
    let mut seen = std::collections::HashSet::new();
    for id in tasks {
        if !seen.insert(id.clone()) {
            continue;
        }
        let (task, session) = {
            let core = lock(&shared.core);
            let task = core.store.get_task(&id).ok().flatten();
            let session = core.store.runs_of(&id).ok().and_then(|r| r.iter().rev().find_map(|r| r.session.clone()));
            (task, session)
        };
        let Some(task) = task.filter(|t| t.status == TaskStatus::Interrupted && t.subagent.is_none()) else { continue };
        if session.is_none() {
            continue;
        }
        match runs::start(shared, task, Some(WORDS.to_owned())) {
            Ok(()) => eprintln!("neko-daemon: continuing {} after the restart", id.0),
            Err(r) => eprintln!("neko-daemon: could not continue {} after the restart: {r:?}", id.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_threads_a_clean_stop_interrupted_are_read_once() {
        let dir = std::env::temp_dir().join(format!("neko-restart-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        remember(&dir, &[TaskId("task_a".into()), TaskId("task_b".into())]);
        assert_eq!(take(&dir), [TaskId("task_a".into()), TaskId("task_b".into())]);
        assert!(take(&dir).is_empty(), "read once");
        remember(&dir, &[]);
        assert!(!dir.join(FILE).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
