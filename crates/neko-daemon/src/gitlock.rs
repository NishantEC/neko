//! A stale git lock after a stopped run (docs/knowledge/run-guard.md): a `git commit` the run guard ended mid-way leaves the folder's
//! `index.lock` behind, and git (and Undo) then refuse to work in that folder until someone removes it. Neko removes it, only when no
//! live process holds it open, and says so in the thread.

use std::path::{Path, PathBuf};
use std::time::Duration;

use neko_core::conductor;
use neko_protocol::{TaskId, Tone};

use crate::runs;
use crate::server::{Shared, lock};

/// What the thread says when Neko removed the lock.
pub const REMOVED: &str = "Neko removed a stale git lock (index.lock) that the stopped run left behind, so git works in this folder again.";

/// The folder's index lock, as git names it (a worktree's lives in the repository's own `.git`). None outside a repository.
fn index_lock(workdir: &Path) -> Option<PathBuf> {
    let mut c = std::process::Command::new("git");
    c.arg("-C").arg(workdir).args(["rev-parse", "--git-path", "index.lock"]).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    let out = neko_core::find::run_for(c, Duration::from_secs(5)).filter(|o| o.status.success())?;
    let path = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    (!path.is_empty()).then(|| workdir.join(path))
}

/// Whether a live process holds `path` open (`lsof`). Unsure (no `lsof`, or it could not say) counts as held: nothing is removed.
fn held(path: &Path) -> bool {
    let mut c = std::process::Command::new("/usr/sbin/lsof");
    c.arg("-t").arg("--").arg(path).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    match neko_core::find::run_for(c, Duration::from_secs(5)) {
        // lsof exits 1 and prints nothing when no process has the file open.
        Some(o) => o.status.success() || !o.stdout.is_empty() || o.status.code() != Some(1),
        None => true,
    }
}

/// After a run that was stopped or ended by a limit: the folder's index lock, when it is there and no live process holds it, is
/// removed, with one line in the thread. Returns whether it was.
pub fn clear_stale(shared: &Shared, task: &TaskId, workdir: &Path) -> bool {
    let Some(path) = index_lock(workdir) else { return false };
    if !path.exists() || held(&path) || std::fs::remove_file(&path).is_err() {
        return false;
    }
    eprintln!("neko-daemon: removed a stale {} after a stopped run", path.display());
    let mut core = lock(&shared.core);
    if let Ok(Some(t)) = core.store.get_task(task)
        && let Ok(outs) = conductor::standalone_notice(&mut core, &t, Tone::Info, REMOVED.into(), None, None)
    {
        runs::push(shared, task, outs, None);
    }
    true
}
