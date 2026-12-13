//! Undo in the daemon (docs/knowledge/undo.md): a checkpoint at each run's start and end, review, undo and redo, housekeeping and
//! the storage figure. Git's work runs with the core unlocked; only the rows are written with it locked, and every change is
//! pushed as the run it changed.

use std::path::PathBuf;
use std::sync::Arc;

use neko_core::checkpoint::{self, Folder, Kind, Refusal};
use neko_core::history::{self, Checkpoint};
use neko_core::{Core, Place};
use neko_protocol::undo::{self, Action};
use neko_protocol::{Change, DiffPatch, DiffSource, DiffSummary, ErrorCode, Overview, Reply, Run, RunId, RunUndo, ServerMessage, TaskId, Tone, UndoState, UndoStorage};

use crate::server::{Shared, lock};

/// Checkpoints older than this go when their task finishes a run (never its newest run's pair). Tests shorten it with
/// `NEKO_UNDO_KEEP_MS`.
pub const KEEP_MS: i64 = 30 * 24 * 60 * 60 * 1000;

fn keep_ms() -> i64 {
    neko_core::dev::number("NEKO_UNDO_KEEP_MS", KEEP_MS)
}

pub(crate) fn refname(task: &TaskId, run: &RunId, kind: &str) -> String {
    format!("{}/{}/{}/{kind}", checkpoint::REF_ROOT, task.0, run.0)
}

fn task_prefix(task: &TaskId) -> String {
    format!("{}/{}/", checkpoint::REF_ROOT, task.0)
}

/// Stores where a run's undo stands and tells every screen. Called with the core locked.
pub(crate) fn set(shared: &Shared, core: &mut Core, run: &RunId, u: RunUndo) {
    let now = core.now();
    if let Ok((run, revision)) = core.store.set_run_undo(run, &u, now) {
        shared.broadcast(&ServerMessage::Event { revision, change: Change::RunChanged { run } });
    }
}

pub(crate) fn unavailable(why: &Refusal) -> RunUndo {
    RunUndo { state: UndoState::Unavailable, why: Some(why.to_string()), changes: None, committed: false, commits: 0, head: None }
}

/// A snapshot that is kept under its ref and not yet written as a row (the run it belongs to may not exist yet).
pub struct Taken {
    snap: checkpoint::Snapshot,
    refname: String,
    kind: String,
}

impl Taken {
    pub fn refname(&self) -> String {
        self.refname.clone()
    }
}

/// Takes a snapshot and keeps it under its ref.
pub fn snapshot(shared: &Shared, f: &Folder, run: &RunId, kind: &str, refname: String) -> Result<Taken, Refusal> {
    let tmp = checkpoint::tmp_dir(&shared.runs.data_dir);
    let snap = checkpoint::take(f, &tmp, &format!("Neko checkpoint: {kind} of {}", run.0), &shared.runs.undo_limits)?;
    checkpoint::keep(f, &refname, &snap.commit)?;
    Ok(Taken { snap, refname, kind: kind.to_owned() })
}

/// Takes a snapshot and keeps it as the run's checkpoint of `kind`: its ref, then its row.
fn save(shared: &Shared, f: &Folder, task: &TaskId, run: &RunId, kind: &str, refname: String) -> Result<Checkpoint, Refusal> {
    let taken = snapshot(shared, f, run, kind, refname)?;
    record(shared, f, task, run, taken)
}

/// Writes a kept snapshot as the run's checkpoint row.
pub fn record(shared: &Shared, f: &Folder, task: &TaskId, run: &RunId, taken: Taken) -> Result<Checkpoint, Refusal> {
    let Taken { snap, refname, kind } = taken;
    let kind = kind.as_str();
    // A folder the person chose that is itself a git repository is checkpointed in a shadow repository, which has no commits of its
    // own: the folder's real HEAD is what says whether a run committed.
    let head = if f.kind == Kind::Shadow && !f.work.starts_with(&shared.runs.data_dir) {
        let real = Folder { kind: Kind::Repo, work: f.work.clone(), shadow: None };
        checkpoint::head(&real, std::time::Instant::now() + std::time::Duration::from_secs(10)).ok().flatten()
    } else {
        snap.head
    };
    let mut core = lock(&shared.core);
    let now = core.now();
    let c = Checkpoint {
        id: core.new_id("cp"),
        task: task.clone(),
        run: run.clone(),
        kind: kind.to_owned(),
        place: f.kind,
        work: f.work.to_string_lossy().into_owned(),
        shadow: f.shadow.as_ref().map(|s| s.to_string_lossy().into_owned()),
        refname,
        commit: snap.commit,
        tree: snap.tree,
        head,
        files: snap.files,
        bytes: snap.bytes,
        took_ms: snap.took.as_millis() as u64,
        made_ms: now,
        state: "kept".into(),
    };
    core.store.insert_checkpoint(&c, now).map_err(|e| Refusal::Failed(format!("Neko could not store the checkpoint: {e}")))?;
    Ok(c)
}

/// Before the agent starts: runs the person undid can no longer be redone (this run starts from the undone files), which a notice
/// says; the words the agent is told first, so it does not assume its edits are still there.
///
/// `edited` is the run an edit replaced (`edit.rs`): it is dropped like any undone run, but the agent was never in that conversation (the new
/// run forks the session before it), so it is not told of it.
pub fn before_run(shared: &Shared, task: &TaskId, edited: Option<&RunId>) -> Option<String> {
    let mut core = lock(&shared.core);
    let runs = core.store.runs_of(task).ok()?;
    let undone: Vec<Run> = runs.into_iter().filter(|r| r.undo.as_ref().is_some_and(|u| u.state == UndoState::Undone)).collect();
    if undone.is_empty() {
        return None;
    }
    for r in &undone {
        if let Some(mut u) = r.undo.clone() {
            u.state = UndoState::Dropped;
            set(shared, &mut core, &r.id, u);
        }
    }
    let undone: Vec<Run> = undone.into_iter().filter(|r| Some(&r.id) != edited).collect();
    if undone.is_empty() {
        return None;
    }
    if let Ok(Some(t)) = core.store.get_task(task) {
        let text = if undone.len() == 1 { "This message starts from the undone files, so the undone run can no longer be redone." } else { "This message starts from the undone files, so the undone runs can no longer be redone." };
        if let Ok(outs) = neko_core::conductor::standalone_notice(&mut core, &t, Tone::Info, text.to_owned(), None, None) {
            crate::runs::push(shared, task, outs, None);
        }
    }
    Some(undo::told(undone.len()))
}

/// The start checkpoint, taken before the agent starts (so it is of the folder before the run), within the limits' time. When it
/// cannot be taken the run goes ahead and its card says why undo is not available.
pub fn at_start(shared: &Shared, task: &TaskId, folder_of_task: &TaskId, run: &RunId, place: &Place) {
    // A subagent in the shared folder takes its checkpoints of its parent's folder (`folder_of_task` is the task that made it).
    let done = checkpoint::folder_for(&shared.runs.data_dir, folder_of_task, place).and_then(|f| save(shared, &f, task, run, history::START, refname(task, run, history::START)));
    let u = match done {
        Ok(_) => RunUndo { state: UndoState::Taking, why: None, changes: None, committed: false, commits: 0, head: None },
        Err(e) => unavailable(&e),
    };
    let mut core = lock(&shared.core);
    set(shared, &mut core, run, u);
}

/// The end checkpoint, taken when the agent has ended and before the folder may be tidied: what the run changed, and whether it
/// committed. Nothing when there is no start checkpoint.
pub fn at_end(shared: &Shared, task: &TaskId, run: &RunId) {
    let start = lock(&shared.core).store.checkpoint_of_run(run, history::START).ok().flatten();
    let Some(start) = start else { return };
    let f = folder_of(&start);
    let u = match save(shared, &f, task, run, history::END, refname(task, run, history::END)) {
        Ok(end) => match checkpoint::changes(&f, &start.tree, &end.tree) {
            Ok(c) => {
                let committed = start.head != end.head;
                let commits = match (committed, &start.head, &end.head) {
                    (true, Some(a), Some(b)) => checkpoint::commits_between(&real_folder(&f), a, b).unwrap_or(0),
                    _ => 0,
                };
                let head = match (committed, &end.head) {
                    (true, Some(h)) => checkpoint::commit_line(&real_folder(&f), h),
                    _ => None,
                };
                RunUndo { state: UndoState::Applied, why: None, changes: Some(c), committed, commits, head }
            }
            Err(e) => unavailable(&e),
        },
        Err(e) => unavailable(&e),
    };
    let mut core = lock(&shared.core);
    set(shared, &mut core, run, u);
}

/// Runs the last daemon cut off without ending them (it was killed, or crashed): they have a start checkpoint and no end, so they could
/// be neither reviewed nor undone ("Neko cannot undo this run now."). Their end checkpoint is taken now, of the folder as they left it,
/// before any run starts again (a thread that continues after the restart, `restart::resume`, would otherwise put its own files in it).
pub fn finish_cut_off(shared: &Shared, tasks: &[TaskId]) {
    for task in tasks {
        let runs = lock(&shared.core).store.runs_of(task).unwrap_or_default();
        for r in runs.iter().filter(|r| r.status != neko_protocol::RunStatus::Running && r.undo.as_ref().is_some_and(|u| u.state == UndoState::Taking)) {
            at_end(shared, task, &r.id);
        }
    }
}

/// The folder as git itself sees it (a shadow repository's work tree is the person's own repository: its commits are read there).
fn real_folder(f: &Folder) -> Folder {
    if f.kind == Kind::Shadow { Folder { kind: Kind::Repo, work: f.work.clone(), shadow: None } } else { f.clone() }
}

pub(crate) fn folder_of(c: &Checkpoint) -> Folder {
    Folder { kind: c.place, work: PathBuf::from(&c.work), shadow: c.shadow.as_ref().map(PathBuf::from) }
}

/// A folder git can read a checkpoint's objects from, also when its work tree is gone (a tidied worktree: its repository).
fn reader(c: &Checkpoint, place: Option<&Place>) -> Folder {
    let mut f = folder_of(c);
    if !f.work.is_dir() {
        match (c.place, place.and_then(|p| p.repo.as_ref())) {
            (Kind::Repo, Some(repo)) => f.work = PathBuf::from(repo),
            (Kind::Shadow, _) => f.work = f.shadow.clone().unwrap_or_default(),
            _ => {}
        }
    }
    f
}

/// Removes checkpoints: their refs, then marks the rows; runs that lose one can no longer be reviewed or undone. Called with the
/// core unlocked.
fn remove(shared: &Shared, list: &[Checkpoint], place: Option<&Place>) {
    let mut gone = Vec::new();
    let mut shadows = Vec::new();
    for c in list.iter().filter(|c| c.state == "kept") {
        let f = reader(c, place);
        if c.place == Kind::Shadow && !shadows.contains(&f) {
            shadows.push(f.clone());
        }
        if checkpoint::drop_ref(&f, &c.refname) || checkpoint::refs_under(&f, &c.refname).is_empty() {
            gone.push(c.clone());
        }
    }
    for f in shadows {
        checkpoint::shadow_gc(&f);
    }
    let mut core = lock(&shared.core);
    let now = core.now();
    let ids: Vec<String> = gone.iter().map(|c| c.id.clone()).collect();
    let _ = core.store.remove_checkpoints(&ids, now);
    let mut runs: Vec<RunId> = gone.iter().filter(|c| c.kind == history::START || c.kind == history::END).map(|c| c.run.clone()).collect();
    runs.dedup();
    for run in runs {
        if let Ok(Some(r)) = core.store.get_run(&run)
            && let Some(mut u) = r.undo
            && u.state != UndoState::Removed
        {
            u.state = UndoState::Removed;
            set(shared, &mut core, &run, u);
        }
    }
}

/// After a run: when its worktree was tidied away its checkpoints go with it; checkpoints older than 30 days go (never the newest
/// run's pair).
pub fn after_run(shared: &Shared, task: &TaskId, tidied: bool) {
    let (list, place, newest) = {
        let core = lock(&shared.core);
        let list = core.store.checkpoints_of(task).unwrap_or_default();
        let newest = core.store.runs_of(task).ok().and_then(|r| r.last().map(|r| r.id.clone()));
        (list, core.store.place(task).ok().flatten(), newest)
    };
    let now = lock(&shared.core).now();
    let old: Vec<Checkpoint> = list
        .into_iter()
        .filter(|c| c.state == "kept")
        .filter(|c| (tidied && c.place == Kind::Repo) || (now - c.made_ms >= keep_ms() && Some(&c.run) != newest.as_ref()))
        .collect();
    if !old.is_empty() {
        remove(shared, &old, place.as_ref());
    }
}

/// A task is being removed: its refs in the repository and its shadow repository go.
pub fn forget_task(shared: &Shared, task: &TaskId, place: Option<&Place>) {
    let list = lock(&shared.core).store.checkpoints_of(task).unwrap_or_default();
    if let Some(c) = list.iter().find(|c| c.place == Kind::Repo) {
        checkpoint::drop_refs(&reader(c, place), &task_prefix(task));
    }
    let shadow = checkpoint::shadow_dir(&shared.runs.data_dir, task);
    if shadow.starts_with(shared.runs.data_dir.join(neko_protocol::files::UNDO)) {
        let _ = std::fs::remove_dir_all(shadow);
    }
}

fn refused(words: impl Into<String>) -> Reply {
    Reply::error(ErrorCode::Refused, words)
}

/// The two trees a diff is between: a run's start and end, or for the whole task its first run's start and where its newest run
/// left the folder. With the folder to read them from.
fn ends(shared: &Shared, task: &TaskId, run: Option<&RunId>) -> Result<(String, String, Folder, String), Reply> {
    let core = lock(&shared.core);
    let place = core.store.place(task).ok().flatten();
    let list = core.store.checkpoints_of(task).map_err(|e| Reply::error(ErrorCode::Internal, e.to_string()))?;
    let kept = |run: &RunId, kind: &str| list.iter().rev().find(|c| &c.run == run && c.kind == kind && c.state == "kept").cloned();
    let none = || refused("There are no checkpoints for this to show.");
    match run {
        Some(r) => {
            let (Some(a), Some(b)) = (kept(r, history::START), kept(r, history::END)) else { return Err(none()) };
            Ok((a.tree.clone(), b.tree.clone(), reader(&b, place.as_ref()), b.work.clone()))
        }
        None => {
            let runs = core.store.runs_of(task).map_err(|e| Reply::error(ErrorCode::Internal, e.to_string()))?;
            let first = runs.iter().find_map(|r| r.undo.as_ref().filter(|u| u.ready()).and_then(|_| kept(&r.id, history::START))).ok_or_else(none)?;
            let last = runs.iter().rev().find(|r| r.undo.as_ref().is_some_and(RunUndo::ready)).ok_or_else(none)?;
            let state = last.undo.as_ref().map(|u| u.state);
            let at = if state == Some(UndoState::Applied) { kept(&last.id, history::BEFORE_UNDO).or_else(|| kept(&last.id, history::END)) } else { kept(&last.id, history::START) };
            let at = at.ok_or_else(none)?;
            Ok((first.tree.clone(), at.tree.clone(), reader(&at, place.as_ref()), at.work.clone()))
        }
    }
}

/// What is uncommitted in the task's folder now: the folder as it is against the newest commit of its branch. Only a folder in a git
/// repository has that (a task's own checkout, or a chosen folder that is a repository with commits); with the folder (the trees are
/// read from it) and where the paths are.
fn uncommitted_ends(shared: &Shared, task: &TaskId) -> Result<(String, String, Folder, String), Reply> {
    let place = lock(&shared.core).store.place(task).ok().flatten();
    let Some(place) = place else { return Err(refused("There is no folder for this thread yet.")) };
    let f = if place.branch.is_some() && place.repo.is_some() {
        Folder { kind: Kind::Repo, work: neko_core::workplace::worktree_root(&shared.runs.data_dir, &crate::subagents::folder_task(shared, task)), shadow: None }
    } else {
        Folder { kind: Kind::Repo, work: PathBuf::from(&place.workdir), shadow: None }
    };
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    if !f.work.is_dir() {
        return Err(refused("The thread's folder is gone, so nothing is waiting to be committed."));
    }
    match checkpoint::head(&f, until) {
        Ok(Some(_)) => {}
        _ => return Err(refused("This folder is not a git repository with commits, so there is nothing to compare with.")),
    }
    let tmp = checkpoint::tmp_dir(&shared.runs.data_dir);
    match checkpoint::tree_now(&f, &tmp, &shared.runs.undo_limits) {
        Ok(now) => {
            let root = f.work.to_string_lossy().into_owned();
            Ok(("HEAD^{tree}".to_owned(), now, f, root))
        }
        Err(e) => Err(refused(format!("Neko could not read the folder: {e}."))),
    }
}

/// What is uncommitted in the thread's folder now, in review order, with the folder (the person's own checkout for a thread that works
/// there, else the thread's worktree). Commit and the Overview read it.
pub fn uncommitted(shared: &Shared, task: &TaskId) -> Result<(Folder, Vec<neko_protocol::DiffFile>), Reply> {
    let (a, b, f, _) = uncommitted_ends(shared, task)?;
    let mut files = checkpoint::files(&f, &a, &b).map_err(|e| refused(format!("Neko could not read the changes: {e}.")))?;
    undo::sort_for_review(&mut files);
    Ok((f, files))
}

/// The two trees a diff is between, for any source.
fn trees(shared: &Shared, task: &TaskId, run: Option<&RunId>, source: DiffSource) -> Result<(String, String, Folder, String), Reply> {
    match (source, run) {
        (DiffSource::Uncommitted, _) => uncommitted_ends(shared, task),
        (DiffSource::Run, Some(r)) => ends(shared, task, Some(r)),
        (DiffSource::Run | DiffSource::Thread, _) => ends(shared, task, None),
    }
}

pub(crate) fn summary(shared: &Shared, task: &TaskId, run: Option<RunId>, source: DiffSource) -> Result<DiffSummary, Reply> {
    let (a, b, f, root) = trees(shared, task, run.as_ref(), source)?;
    match checkpoint::files(&f, &a, &b) {
        Ok(mut files) => {
            undo::sort_for_review(&mut files);
            let (added, removed) = (files.iter().filter(|x| !x.generated).map(|x| x.added).sum(), files.iter().filter(|x| !x.generated).map(|x| x.removed).sum());
            let run = if source == DiffSource::Run { run } else { None };
            Ok(DiffSummary { task: task.clone(), run, source, root, files, added, removed })
        }
        Err(e) => Err(refused(format!("Neko could not read the changes: {e}."))),
    }
}

/// A run's, the thread's, or the folder's uncommitted changes, file by file.
pub fn diff(shared: &Shared, task: &TaskId, run: Option<RunId>, source: DiffSource) -> Reply {
    match summary(shared, task, run, source) {
        Ok(diff) => Reply::Diff { diff },
        Err(r) => r,
    }
}

/// One file's lines, cut at [`undo::CUT_LINES`] unless `full` (then at [`undo::ALL_LINES`]).
pub fn diff_file(shared: &Shared, task: &TaskId, run: Option<RunId>, source: DiffSource, path: &str, full: bool) -> Reply {
    let (a, b, f, _) = match trees(shared, task, run.as_ref(), source) {
        Ok(e) => e,
        Err(r) => return r,
    };
    let files = match checkpoint::files(&f, &a, &b) {
        Ok(files) => files,
        Err(e) => return refused(format!("Neko could not read the changes: {e}.")),
    };
    let Some(file) = files.iter().find(|x| x.path == path) else { return Reply::error(ErrorCode::NotFound, "That file did not change here.") };
    let mut paths = vec![file.path.as_str()];
    if let Some(old) = &file.old_path {
        paths.push(old.as_str());
    }
    match checkpoint::patch(&f, &a, &b, &paths) {
        Ok(mut lines) => {
            let total = lines.len() as u32;
            let limit = if full { undo::ALL_LINES } else { undo::CUT_LINES };
            let cut = lines.len() > limit;
            lines.truncate(limit);
            Reply::DiffFile { file: DiffPatch { path: path.to_owned(), lines, total, cut } }
        }
        Err(e) => refused(format!("Neko could not read the changes: {e}.")),
    }
}

/// A thread's right pane in one reply: its folder and branch (the newest run's, else the one chosen), everything its runs changed,
/// and what is uncommitted now.
pub fn overview(shared: &Arc<Shared>, task: &TaskId) -> Reply {
    let (folder, branch) = {
        let core = lock(&shared.core);
        let runs = core.store.runs_of(task).unwrap_or_default();
        match runs.iter().rev().find(|r| !r.workdir.is_empty()) {
            Some(r) => (Some(r.workdir.clone()), r.branch.clone()),
            None => match core.store.place(task).ok().flatten() {
                Some(p) => ((!p.workdir.is_empty()).then(|| p.workdir.clone()), p.branch.clone()),
                None => (None, None),
            },
        }
    };
    let changes = summary(shared, task, None, DiffSource::Thread).ok();
    let mut uncommitted_files = uncommitted_ends(shared, task).ok().and_then(|(a, b, f, _)| checkpoint::files(&f, &a, &b).ok()).unwrap_or_default();
    undo::sort_for_review(&mut uncommitted_files);
    let uncommitted = uncommitted_ends(shared, task).is_ok().then(|| checkpoint::count(&uncommitted_files));
    let land = crate::land::get_row(shared, task);
    let landed = if land.is_none() { crate::land::landed_in(shared, task) } else { None };
    let committed = land.as_ref().and_then(|_| crate::land::committed(shared, task)).or_else(|| landed.as_ref().and_then(|_| crate::land::committed_landed(shared, task)));
    let ready = neko_core::ready::load_report(&shared.runs.data_dir, &neko_core::workplace::short_id(task)).filter(|_| branch.is_some());
    Reply::Overview { overview: Overview { task: task.clone(), folder, branch, changes, uncommitted, uncommitted_files, committed, land, landed, ready } }
}

/// Undo (or redo, `redo`) a run: only the one [`undo::offers`] offers. Never while the task works, one at a time per task. A run
/// that committed on the thread's own `neko/*` branch moves that branch back (or forward) too, and only with `confirmed`.
pub fn undo_run(shared: &Arc<Shared>, task: &TaskId, run: &RunId, anyway: bool, redo: bool, confirmed: bool) -> Reply {
    let reply = guarded(shared, task, "Undo", || undo_inner(shared, task, run, anyway, redo, confirmed));
    if matches!(reply, Reply::Ok) {
        note_line(shared, task, if redo { "Redone" } else { "Undone" });
    }
    reply
}

/// What Neko did last becomes the thread's row line (docs/knowledge/threads.md, "A row's lines"), until the agent says something newer.
pub fn note_line(shared: &Shared, task: &TaskId, line: &str) {
    let mut core = lock(&shared.core);
    let now = core.now();
    if let Ok((task, revision)) = core.store.set_note_line(task, line, now) {
        drop(core);
        shared.broadcast(&neko_protocol::ServerMessage::Event { revision, change: neko_protocol::Change::TaskUpdated { task } });
    }
}

/// Revert the commits of a run that committed on a branch that is not Neko's own: new commits, after `confirmed`.
pub fn revert_run(shared: &Arc<Shared>, task: &TaskId, run: &RunId, confirmed: bool) -> Reply {
    let reply = guarded(shared, task, "Undo", || revert_inner(shared, task, run, confirmed));
    if matches!(reply, Reply::Ok) {
        note_line(shared, task, "Reverted");
    }
    reply
}

/// Runs `go` on a thread's folder when nothing else is: no run of the thread, no other undo or merge, no kitten sharing the folder.
/// `what` names the action in the words of a refusal ("Undo waits until the run ends.").
pub fn guarded(shared: &Arc<Shared>, task: &TaskId, what: &str, go: impl FnOnce() -> Reply) -> Reply {
    {
        let active = lock(&shared.runs.active);
        if active.contains_key(task) {
            return Reply::error(ErrorCode::Busy, format!("Neko is working on this thread. {what} waits until the run ends."));
        }
        if !lock(&shared.runs.undoing).insert(task.clone()) {
            return Reply::error(ErrorCode::Busy, "Neko is already changing this thread's folder. Try again in a moment.");
        }
    }
    let reply = match sharing_kitten(shared, task) {
        Some(number) => refused(format!("Kitten {number} is still working in this folder. {what} waits until it ends.")),
        None => go(),
    };
    lock(&shared.runs.undoing).remove(task);
    reply
}

/// The number of a kitten that has not ended and works in this task's own folder (placement shared), if any: undo would write
/// files it may be reading or running commands against.
fn sharing_kitten(shared: &Shared, task: &TaskId) -> Option<String> {
    let live: Vec<neko_protocol::Task> = lock(&shared.core).store.subagents_of(task).unwrap_or_default().into_iter().filter(neko_protocol::Task::is_live_subagent).collect();
    live.into_iter().find(|k| k.subagent.as_ref().is_some_and(|s| s.placement == neko_protocol::SubPlace::Shared) && &crate::subagents::folder_task(shared, &k.id) == task).and_then(|k| k.subagent.map(|s| s.number))
}

fn undo_inner(shared: &Shared, task: &TaskId, run: &RunId, anyway: bool, redo: bool, confirmed: bool) -> Reply {
    let verb = if redo { "redo" } else { "undo" };
    let (runs, start, end, saved) = {
        let core = lock(&shared.core);
        let runs = match core.store.runs_of(task) {
            Ok(r) => r,
            Err(e) => return Reply::error(ErrorCode::Internal, e.to_string()),
        };
        let get = |k| core.store.checkpoint_of_run(run, k).ok().flatten();
        (runs, get(history::START), get(history::END), get(history::BEFORE_UNDO))
    };
    let parts = lock(&shared.core).store.parts_of(task).unwrap_or_default();
    let landed = undo::landed_ms(&parts);
    let Some(i) = runs.iter().position(|r| &r.id == run) else { return Reply::error(ErrorCode::NotFound, "There is no such run.") };
    if neko_protocol::edits::superseded(&parts).contains(run) {
        return refused("An edit of the message replaced this version, so its files are not changed from here.");
    }
    let offer = &undo::offers_after(&runs, &landed)[i];
    let want = if redo { Action::Redo } else { Action::Undo };
    if offer.action.is_some_and(|(a, _)| a == Action::Revert) && !redo {
        return refused("Neko moves only its own neko/ branches back. Revert the commits instead.");
    }
    if offer.action != Some((want, true)) {
        return refused(offer.line.clone().unwrap_or_else(|| format!("Neko cannot {verb} this run now.")));
    }
    let (Some(start), Some(end)) = (start, end) else { return refused("The checkpoints of this run are gone.") };
    let f = folder_of(&end);
    // A run that committed: only on the thread's own branch, in the worktree Neko made for it, and only after the question.
    let committed = runs[i].undo.as_ref().filter(|u| u.committed).map(|u| u.commits);
    if let Some(n) = committed {
        if !undo::own_branch(runs[i].branch.as_deref()) {
            return refused("Neko moves only its own neko/ branches back. Revert the commits instead.");
        }
        if !redo && !confirmed {
            return refused(format!("{} Neko moves the thread's branch back only after you say yes.", undo::undo_question(n)));
        }
        if !in_worktrees(&shared.runs.data_dir, &f.work) {
            return refused("This run's folder is not one of Neko's own worktrees, so Neko did not move its branch. Revert the commits instead.");
        }
    }
    let tmp = checkpoint::tmp_dir(&shared.runs.data_dir);
    let limits = shared.runs.undo_limits;
    let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
    let not_now = |e: Refusal| refused(format!("Neko did not {verb} this run: {e}. Nothing was changed."));
    if !f.work.is_dir() {
        return not_now(Refusal::Gone);
    }
    match (checkpoint::midway(&f, until), checkpoint::index_locked(&f, until)) {
        (Ok(Some(what)), _) => return not_now(Refusal::Midway(what)),
        (_, Ok(true)) => return not_now(Refusal::IndexLocked),
        (Err(e), _) | (_, Err(e)) => return not_now(e),
        _ => {}
    }
    if f.kind == Kind::Repo {
        let head = checkpoint::head(&f, until).ok().flatten();
        // Undone, a committed run leaves the branch at the run's start; redone, at its end.
        let expected = if redo { &start.head } else { &end.head };
        if &head != expected {
            return refused("The thread's branch has new commits since this run, so Neko did not touch it. Revert the commits instead.");
        }
        if committed.is_some() && checkpoint::branch_now(&f, until).ok().flatten() != runs[i].branch {
            return refused("The thread's folder is no longer on the branch this run committed to, so Neko did not touch it.");
        }
    }
    let applied = saved.as_ref().map_or(end.tree.clone(), |s| s.tree.clone());
    let (expect, target) = if redo { (start.tree.clone(), applied) } else { (applied, start.tree.clone()) };
    let now = match checkpoint::tree_now(&f, &tmp, &limits) {
        Ok(t) => t,
        Err(e) => return not_now(e),
    };
    let from = if now == expect {
        expect
    } else {
        let files = match checkpoint::differing(&f, &expect, &now) {
            Ok(v) => v,
            Err(e) => return not_now(e),
        };
        if !anyway {
            return Reply::ChangedSince { files };
        }
        // Even this can be taken back: the folder as it is now is kept first.
        let kind = if redo { history::BEFORE_REDO } else { history::BEFORE_UNDO };
        let n = lock(&shared.core).store.checkpoints_of(task).map_or(0, |l| l.iter().filter(|c| &c.run == run && c.kind == kind).count());
        match save(shared, &f, task, run, kind, refname(task, run, &format!("{kind}-{}", n + 1))) {
            Ok(c) => c.tree,
            Err(e) => return not_now(e),
        }
    };
    if let Err(e) = checkpoint::restore(&f, &tmp, &from, &target, &limits) {
        return not_now(e);
    }
    if committed.is_some() {
        let to = if redo { &end.head } else { &start.head };
        let moved = match to {
            Some(c) => checkpoint::move_branch(&f, c, until),
            None => Err(Refusal::Failed("the run's commit is gone".into())),
        };
        if let Err(e) = moved {
            // The files go back as they were: nothing is half done.
            let _ = checkpoint::restore(&f, &tmp, &target, &from, &limits);
            return not_now(e);
        }
    }
    let mut core = lock(&shared.core);
    if let Ok(Some(r)) = core.store.get_run(run)
        && let Some(mut u) = r.undo
    {
        u.state = if redo { UndoState::Applied } else { UndoState::Undone };
        set(shared, &mut core, run, u);
    }
    Reply::Ok
}

/// Whether `work` is inside the folder where Neko keeps the worktrees it made (so a branch there is one of its own).
fn in_worktrees(data: &std::path::Path, work: &std::path::Path) -> bool {
    let root = data.join(neko_protocol::files::WORKTREES);
    let (Ok(root), Ok(work)) = (root.canonicalize(), work.canonicalize()) else { return false };
    work.starts_with(root)
}

fn revert_inner(shared: &Shared, task: &TaskId, run: &RunId, confirmed: bool) -> Reply {
    let (runs, start, end) = {
        let core = lock(&shared.core);
        let runs = match core.store.runs_of(task) {
            Ok(r) => r,
            Err(e) => return Reply::error(ErrorCode::Internal, e.to_string()),
        };
        (runs, core.store.checkpoint_of_run(run, history::START).ok().flatten(), core.store.checkpoint_of_run(run, history::END).ok().flatten())
    };
    let landed = undo::landed_ms(&lock(&shared.core).store.parts_of(task).unwrap_or_default());
    let Some(i) = runs.iter().position(|r| &r.id == run) else { return Reply::error(ErrorCode::NotFound, "There is no such run.") };
    let offer = &undo::offers_after(&runs, &landed)[i];
    if offer.action != Some((Action::Revert, true)) {
        return refused(offer.line.clone().unwrap_or_else(|| "Neko cannot revert this run's commits now.".into()));
    }
    if !confirmed {
        return refused(format!("{} Neko adds the new commits only after you say yes.", undo::revert_question(offer.commits, offer.branch.as_deref())));
    }
    let (Some(start), Some(end)) = (start, end) else { return refused("The checkpoints of this run are gone.") };
    let (Some(from), Some(to)) = (start.head.clone(), end.head.clone()) else { return refused("The commits of this run are gone.") };
    let f = real_folder(&folder_of(&end));
    let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
    let not_now = |e: Refusal| refused(format!("Neko did not revert this run's commits: {e}. Nothing was changed."));
    if !f.work.is_dir() {
        return not_now(Refusal::Gone);
    }
    match (checkpoint::midway(&f, until), checkpoint::index_locked(&f, until)) {
        (Ok(Some(what)), _) => return not_now(Refusal::Midway(what)),
        (_, Ok(true)) => return not_now(Refusal::IndexLocked),
        (Err(e), _) | (_, Err(e)) => return not_now(e),
        _ => {}
    }
    if checkpoint::head(&f, until).ok().flatten().as_deref() != Some(to.as_str()) {
        return refused("The thread's branch has new commits since this run, so Neko did not touch it.");
    }
    if checkpoint::branch_now(&f, until).ok().flatten() != runs[i].branch {
        return refused("The thread's folder is no longer on the branch this run committed to, so Neko did not touch it.");
    }
    match checkpoint::is_clean(&f, until) {
        Ok(true) => {}
        Ok(false) => return refused("The folder has changes that are not committed. Commit or discard them first, then revert. Nothing was changed."),
        Err(e) => return not_now(e),
    }
    if let Err(e) = checkpoint::revert_range(&f, &from, &to, until) {
        return not_now(e);
    }
    let mut core = lock(&shared.core);
    if let Ok(Some(r)) = core.store.get_run(run)
        && let Some(mut u) = r.undo
    {
        u.state = UndoState::Reverted;
        set(shared, &mut core, run, u);
    }
    Reply::Ok
}

/// What undo keeps: the bytes of Neko's undo folder, and the checkpoints kept.
pub fn storage(shared: &Shared) -> Reply {
    let kept = lock(&shared.core).store.kept_checkpoints().unwrap_or_default();
    let mut tasks: Vec<&TaskId> = kept.iter().map(|c| &c.task).collect();
    tasks.sort();
    tasks.dedup();
    let bytes = checkpoint::disk_bytes(&shared.runs.data_dir.join(neko_protocol::files::UNDO));
    Reply::UndoStorage { storage: UndoStorage { bytes, checkpoints: kept.len() as u32, tasks: tasks.len() as u32 } }
}

/// Clears every checkpoint: refs in repositories, the shadow repositories, and the rows. Refused while any task works.
pub fn clear(shared: &Shared) -> Reply {
    if !lock(&shared.runs.active).is_empty() {
        return Reply::error(ErrorCode::Busy, "Neko is working on a thread. Clear the undo history once it ends.");
    }
    let (kept, places) = {
        let core = lock(&shared.core);
        let kept = core.store.kept_checkpoints().unwrap_or_default();
        let places: Vec<(TaskId, Option<Place>)> = kept.iter().map(|c| (c.task.clone(), core.store.place(&c.task).ok().flatten())).collect();
        (kept, places)
    };
    for (task, place) in &places {
        if let Some(c) = kept.iter().find(|c| &c.task == task && c.place == Kind::Repo) {
            checkpoint::drop_refs(&reader(c, place.as_ref()), &task_prefix(task));
        }
    }
    let undo_dir = shared.runs.data_dir.join(neko_protocol::files::UNDO);
    if let Ok(rd) = std::fs::read_dir(&undo_dir) {
        for e in rd.flatten() {
            if e.file_name().to_string_lossy().ends_with(".git") {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }
    remove(shared, &kept, None);
    Reply::Ok
}
