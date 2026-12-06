//! Neko commits itself (docs/knowledge/commit.md): after a run leaves changes that are not committed, the person presses Commit, edits the
//! suggested message and Neko runs `git add` of exactly the chosen files and `git commit` in the thread's folder. No model is asked.
//!
//! - The commit is a run of its own (runtime `neko`, no agent): it has its two checkpoints, so its card line reads "Committed a1cfcc7 ·
//!   Add multiply · Review · Undo", and Undo moves the thread's branch back through the same code a run Claude committed in is undone
//!   with. Which run is newest, for every Undo button, is therefore decided by `neko_protocol::undo::offers` as always.
//! - Never `--no-verify`: a hook that fails is shown with what it printed, and nothing is recorded.
//! - On a branch that is not Neko's own (a thread that works in the person's own folder), the request must name the branch.
//! - The author is the person's git identity from the project's config (Neko's own only when their git has none).

use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};

use neko_core::checkpoint;
use neko_core::history;
use neko_protocol::commit::{self, CommitPlan};
use neko_protocol::{ErrorCode, Reply, Run, RunId, RunStatus, TaskId};

use crate::land::Git;
use crate::server::{Shared, lock};

/// Longest a commit (and the hooks it runs) may take.
const LIMIT: Duration = Duration::from_secs(120);

/// The runtime id a commit's run has.
pub const RUNTIME: &str = "neko";

fn refused(words: impl Into<String>) -> Reply {
    Reply::error(ErrorCode::Refused, words)
}

/// What a commit would hold now, or None: a kitten or a Cattain's own thread, a folder that is not a repository, a detached HEAD, or
/// nothing that is not committed.
pub fn plan(shared: &Shared, task: &TaskId) -> Option<CommitPlan> {
    let (title, skip) = {
        let core = lock(&shared.core);
        let t = core.store.get_task(task).ok().flatten()?;
        (t.title.clone(), t.subagent.is_some() || t.cattain)
    };
    if skip {
        return None;
    }
    let (folder, files) = crate::undo::uncommitted(shared, task).ok()?;
    let generated = files.iter().filter(|f| f.generated).count() as u32;
    let files: Vec<_> = files.into_iter().filter(|f| !f.generated).collect();
    if files.is_empty() {
        return None;
    }
    let branch = checkpoint::branch_now(&folder, Instant::now() + Duration::from_secs(10)).ok().flatten()?;
    let why = lock(&shared.runs.active).contains_key(task).then(|| "Neko is working on this thread.".to_owned());
    Some(CommitPlan { task: task.clone(), own: neko_protocol::undo::own_branch(Some(&branch)), message: commit::suggest_message(&title, &files), branch, files, generated, why })
}

/// `get_commit`.
pub fn get(shared: &Arc<Shared>, task: &TaskId) -> Reply {
    Reply::CommitPlan { plan: plan(shared, task) }
}

/// `commit`: one at a time per thread, never while it works.
pub fn commit(shared: &Arc<Shared>, task: &TaskId, message: &str, files: &[String], branch: Option<&str>) -> Reply {
    let reply = crate::undo::guarded(shared, task, "Commit", || commit_inner(shared, task, message, files, branch));
    if matches!(reply, Reply::Ok) {
        // A pull request counts what it does not have yet (docs/knowledge/pull-requests.md).
        crate::pr::after_run(shared, task);
    }
    reply
}

/// What git printed, as a person can read it: both streams, cut.
fn plainly(text: &str) -> String {
    let t = text.trim();
    let mut out: String = t.chars().take(1_500).collect();
    if t.chars().count() > 1_500 {
        out.push('\u{2026}');
    }
    out
}

/// Runs a command with its output (both streams) kept, within [`LIMIT`].
fn capture(mut c: std::process::Command) -> Option<(bool, String)> {
    let file = tempfile_in_memory()?;
    c.stdout(Stdio::from(file.try_clone().ok()?)).stderr(Stdio::from(file.try_clone().ok()?)).stdin(Stdio::null());
    let mut child = c.spawn().ok()?;
    let until = Instant::now() + LIMIT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if Instant::now() < until => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    };
    let mut text = String::new();
    let mut f = file;
    std::io::Seek::seek(&mut f, std::io::SeekFrom::Start(0)).ok()?;
    std::io::Read::read_to_string(&mut f, &mut text).ok();
    Some((status.success(), text))
}

/// An unnamed temporary file (removed at once, so nothing is left behind).
fn tempfile_in_memory() -> Option<std::fs::File> {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("neko-commit-{}-{n}", std::process::id()));
    let f = std::fs::OpenOptions::new().read(true).write(true).create_new(true).open(&path).ok()?;
    let _ = std::fs::remove_file(&path);
    Some(f)
}

fn commit_inner(shared: &Shared, task: &TaskId, message: &str, files: &[String], branch: Option<&str>) -> Reply {
    let message = message.trim();
    if message.is_empty() {
        return refused("Write a message for the commit first. Nothing was committed.");
    }
    let Some(plan) = plan(shared, task) else { return refused("There is nothing to commit here. Nothing was committed.") };
    if !plan.own && branch != Some(plan.branch.as_str()) {
        return refused(format!("{} This is your own branch, so Neko commits on it only after you say yes. Nothing was committed.", commit::branch_question(&plan.branch)));
    }
    if files.is_empty() {
        return refused("Choose at least one file to commit. Nothing was committed.");
    }
    if let Some(path) = files.iter().find(|p| !plan.files.iter().any(|f| &f.path == *p)) {
        return refused(format!("{path} is not one of the files waiting to be committed. Look again and press Commit again. Nothing was committed."));
    }
    let (folder, _) = match crate::undo::uncommitted(shared, task) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let until = Instant::now() + Duration::from_secs(30);
    match (checkpoint::midway(&folder, until), checkpoint::index_locked(&folder, until)) {
        (Ok(Some(what)), _) => return refused(format!("The folder is in the middle of a {what}. Finish or abort it first. Nothing was committed.")),
        (_, Ok(true)) => return refused("git is busy in this folder (its index is locked). Nothing was committed."),
        _ => {}
    }
    let place = lock(&shared.core).store.place(task).ok().flatten();
    let Some(place) = place else { return refused("There is no folder for this thread yet. Nothing was committed.") };
    let run = RunId(lock(&shared.core).new_id("run"));
    // The checkpoint before the commit; when it cannot be taken the commit goes ahead and its line says why Undo is not there.
    let start = crate::undo::snapshot(shared, &folder, &run, history::START, crate::undo::refname(task, &run, history::START));
    let before = checkpoint::head(&folder, until).ok().flatten();

    let g = Git(folder.work.clone());
    // Exactly these files, named literally (a path with `*` in it is a path, not a pattern).
    let mut add = g.signed_command(&["add", "--"]);
    add.args(files).env("GIT_LITERAL_PATHSPECS", "1");
    match capture(add) {
        Some((true, _)) => {}
        Some((false, said)) => return refused(format!("git could not add the files.\n\n{}\n\nNothing was committed.", plainly(&said))),
        None => return refused("git could not add the files. Nothing was committed."),
    }
    // `-- <files>` commits only these, whatever else is staged. No `--no-verify`: the project's hooks run.
    let mut commit_it = g.signed_command(&["commit", "--quiet", "-m", message, "--"]);
    commit_it.args(files).env("GIT_LITERAL_PATHSPECS", "1");
    match capture(commit_it) {
        Some((true, _)) => {}
        Some((false, said)) => {
            if let Ok(t) = &start {
                let _ = checkpoint::drop_ref(&folder, &t.refname());
            }
            let said = plainly(&said);
            let words = if said.is_empty() { "git did not commit.".to_owned() } else { format!("git did not commit. It said:\n\n{said}") };
            return refused(format!("{words}\n\nNothing was committed. The files are still waiting."));
        }
        None => return refused("git took too long to commit, so Neko stopped waiting. Check the folder before trying again."),
    }
    if g.head() == before {
        return refused("git made no commit. Nothing was committed.");
    }

    // The commit is a run of its own, so it has its line, its checkpoints and its Undo like any run that committed.
    let mut core = lock(&shared.core);
    let now = core.now();
    let run_row = Run {
        id: run.clone(),
        task: task.clone(),
        runtime: RUNTIME.to_owned(),
        model: None,
        status: RunStatus::Done,
        started_ms: now,
        ended_ms: Some(now),
        session: None,
        workdir: place.workdir.clone(),
        branch: place.branch.clone().or_else(|| Some(plan.branch.clone())),
        reason: None,
        usage: None,
        changes: None,
        undo: None,
        cat: None,
        rules_hash: None,
        ask: None,
    };
    if let Err(e) = core.store.insert_run(&run_row, now) {
        return Reply::error(ErrorCode::Internal, format!("The commit was made, but Neko could not record it: {e}"));
    }
    drop(core);
    match start {
        Ok(taken) => {
            if let Err(e) = crate::undo::record(shared, &folder, task, &run, taken) {
                let mut core = lock(&shared.core);
                crate::undo::set(shared, &mut core, &run, crate::undo::unavailable(&e));
            } else {
                crate::undo::at_end(shared, task, &run);
            }
        }
        Err(e) => {
            let mut core = lock(&shared.core);
            crate::undo::set(shared, &mut core, &run, crate::undo::unavailable(&e));
        }
    }
    // The row says what Neko did last (until the agent has newer words).
    if let Some(id) = g.head() {
        crate::undo::note_line(shared, task, &format!("Committed {}", id.chars().take(7).collect::<String>()));
    }
    Reply::Ok
}
