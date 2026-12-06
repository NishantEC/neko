//! Undo (docs/knowledge/undo.md): where a run's undo stands, its changes as a diff, and what a run's card offers.
//!
//! [`offers`] is the one place that decides which run may be undone or redone. The daemon refuses a request it does not offer;
//! the app draws what it offers. Both call it with the task's runs, so they cannot disagree.

use serde::{Deserialize, Serialize};

use crate::{Changes, Run, RunId, RunStatus, TaskId};

/// How many lines of one file's diff come at first; "Show all" asks for the rest.
pub const CUT_LINES: usize = 1_000;
/// The most lines one file's diff ever brings, even with "Show all".
pub const ALL_LINES: usize = 50_000;

/// Where a run's undo stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UndoState {
    /// The run is working: its start checkpoint is taken (or being taken), its end one is not yet.
    Taking,
    /// No checkpoint was made for it (too big, a repository mid-merge, …): `why` says why. The run itself still worked.
    Unavailable,
    /// Both checkpoints exist and the run's changes are in the folder.
    Applied,
    /// Undone: the folder is as it was before the run. Redo puts the changes back.
    Undone,
    /// Undone, and a newer run started from there: it can no longer be redone.
    Dropped,
    /// Its commits were reverted by new commits on a branch that is not Neko's own (version 29): nothing more to undo.
    Reverted,
    /// Its checkpoints were removed (cleared, pruned, or tidied away with its worktree).
    Removed,
}

/// A run's undo, as the daemon keeps it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunUndo {
    pub state: UndoState,
    /// Why there is no checkpoint, as the end of a sentence ("the folder has 12,000 new or changed files").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    /// What the run itself changed: its start checkpoint against its end one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changes: Option<Changes>,
    /// The run made commits on the task's branch: it is not undone (revert the commit instead), but its diff stays readable.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub committed: bool,
    /// How many commits it made on the task's branch (version 29; 0 for a run recorded before, whose commits were not counted).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub commits: u32,
    /// The newest commit it made, as git shows it: its short id and subject ("a1cfcc7", "Add multiply"). The run's card says it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head: Option<CommitLine>,
}

/// A commit in one line: a short id and its subject.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitLine {
    pub id: String,
    pub subject: String,
}

/// Whether a new file is clearly generated: a build or cache folder, a compiled or system file. Applied only to files a run added
/// (and only for display: what is counted and listed first, never what undo restores). Files git ignores never get here at all,
/// because a checkpoint is `git add -A`, which reads `.gitignore`, `.git/info/exclude` and the person's global excludes itself.
pub fn looks_generated(path: &str) -> bool {
    const FOLDERS: [&str; 13] = ["__pycache__", "node_modules", ".pytest_cache", ".mypy_cache", ".ruff_cache", ".next", ".gradle", "DerivedData", ".build", "dist", "build", "target", ".tox"];
    const NAMES: [&str; 3] = [".DS_Store", "Thumbs.db", "desktop.ini"];
    const EXTENSIONS: [&str; 11] = ["pyc", "pyo", "class", "o", "obj", "a", "so", "dylib", "dll", "exe", "rlib"];
    let mut parts = path.split('/').peekable();
    while let Some(part) = parts.next() {
        if parts.peek().is_some() {
            if FOLDERS.contains(&part) {
                return true;
            }
        } else {
            let ext = part.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
            return NAMES.contains(&part) || ext.is_some_and(|e| EXTENSIONS.contains(&e.as_str()));
        }
    }
    false
}

/// The order a review lists files in: changed source first, then new files, then removed ones, generated files last (stable, by path).
pub fn sort_for_review(files: &mut [DiffFile]) {
    let rank = |f: &DiffFile| match (f.generated, f.status) {
        (true, _) => 3,
        (_, FileStatus::Added) => 1,
        (_, FileStatus::Deleted) => 2,
        _ => 0,
    };
    files.sort_by(|a, b| rank(a).cmp(&rank(b)).then_with(|| a.path.cmp(&b.path)));
}

/// Small diffs open by default: every non-generated file has at most [`SMALL_FILE`] changed lines and there are at most
/// [`SMALL_FILES`] of them. A big review stays folded, with its counts.
pub const SMALL_FILE: u32 = 80;
pub const SMALL_FILES: usize = 6;

/// Whether a review opens its files on its own.
pub fn opens_by_default(files: &[DiffFile]) -> bool {
    let shown: Vec<&DiffFile> = files.iter().filter(|f| !f.generated).collect();
    !shown.is_empty() && shown.len() <= SMALL_FILES && shown.iter().all(|f| f.added + f.removed <= SMALL_FILE)
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

impl RunUndo {
    /// Both checkpoints exist.
    pub fn ready(&self) -> bool {
        matches!(self.state, UndoState::Applied | UndoState::Undone | UndoState::Dropped | UndoState::Reverted)
    }

    /// It changed something: a file, or a commit.
    pub fn changed(&self) -> bool {
        self.ready() && (self.committed || self.changes.is_some_and(|c| c.all_files() > 0))
    }
}

/// How one file changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileStatus {
    Added,
    Modified,
    Deleted,
    Renamed,
    Copied,
    /// A file became a link, or the other way round.
    TypeChanged,
    /// A submodule now points at another commit.
    Submodule,
}

/// One file of a diff, without its lines.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffFile {
    /// Its path in the task's folder (the new one, when renamed).
    pub path: String,
    /// Where it was before, when renamed or copied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_path: Option<String>,
    pub status: FileStatus,
    pub added: u32,
    pub removed: u32,
    /// Its lines are not text: it is named with its sizes, never shown.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub binary: bool,
    /// Bytes before and after (binary files only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_size: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_size: Option<u64>,
    /// Its mode before and after, when only that or that too changed ("100644", "100755").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_mode: Option<String>,
    /// A new file that is on the generated list ([`looks_generated`]): listed last, folded into "N generated files".
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub generated: bool,
}

/// Which changes a diff is of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiffSource {
    /// One run: its start checkpoint against its end one. (Asked with no run it means [`DiffSource::Thread`], as before version 14.)
    #[default]
    Run,
    /// Everything the thread's runs changed: its first run's start against where its newest run left the folder.
    Thread,
    /// What is in the folder now and not committed: the folder as it is against the newest commit of its branch. Only a folder
    /// in a git repository has one.
    Uncommitted,
}

impl DiffSource {
    pub fn is_run(&self) -> bool {
        *self == DiffSource::Run
    }
}

/// A run's changes (or the task's, with no run), file by file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffSummary {
    pub task: TaskId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<RunId>,
    /// Which changes these are (the one the screen asked for).
    #[serde(default, skip_serializing_if = "DiffSource::is_run")]
    pub source: DiffSource,
    /// The folder the paths are in (the worktree's top folder, or the plain folder).
    pub root: String,
    /// In review order ([`sort_for_review`]); generated files last.
    pub files: Vec<DiffFile>,
    /// Lines added and removed by the files that are not generated.
    pub added: u32,
    pub removed: u32,
}

impl DiffSummary {
    /// Files git would show, without the generated ones.
    pub fn source_files(&self) -> impl Iterator<Item = &DiffFile> {
        self.files.iter().filter(|f| !f.generated)
    }

    /// How many generated new files there are.
    pub fn generated(&self) -> u32 {
        self.files.iter().filter(|f| f.generated).count() as u32
    }
}

/// What the thread's own branch holds that its base lacks: the committed side of the Overview.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Committed {
    pub branch: String,
    pub changes: Changes,
}

/// A thread's right pane in one reply.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Overview {
    pub task: TaskId,
    /// The folder the newest run worked in, or the one chosen for the thread; `None` when it has none yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// What all the thread's runs changed (its files, with their counts); `None` when no run has a checkpoint pair yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changes: Option<DiffSummary>,
    /// What is uncommitted in the folder now; `None` when the folder is not in a git repository or is gone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uncommitted: Option<Changes>,
    /// The files that are uncommitted, in review order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub uncommitted_files: Vec<DiffFile>,
    /// What is committed on the thread's own branch and not yet in the branch it began from; `None` when nothing is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub committed: Option<Committed>,
    /// The Land row (version 29): the thread's own branch against the one it began from, when it is ahead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub land: Option<crate::Land>,
    /// The thread's branch is in its base (version 37): "Landed in main". Only when no Land row is showing, so only until the branch
    /// gets new commits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub landed: Option<crate::LandedIn>,
    /// What Neko cloned into this thread's own copy so it can run at once (version 41); `None` when nothing applied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ready: Option<Ready>,
}

/// Why a path was not cloned into an own copy.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkipWhy {
    /// The copy is on another volume, or one that cannot clone files.
    OtherDisk,
    /// Cloning failed for another reason.
    Failed,
}

/// A kind of path that was not cloned, and why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadySkip {
    /// `node_modules` or `.env`.
    pub what: String,
    pub why: SkipWhy,
}

/// What an own copy was made ready with: ignored dependency folders and env files cloned (copy-on-write) from the source checkout.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ready {
    /// How many `node_modules` folders were cloned.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub node_modules: u32,
    /// How many `.env` files were cloned.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub env_files: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skipped: Vec<ReadySkip>,
}

impl Ready {
    /// Nothing cloned and nothing skipped: nothing to say.
    pub fn is_empty(&self) -> bool {
        self.node_modules == 0 && self.env_files == 0 && self.skipped.is_empty()
    }

    /// The quiet lines for the Overview: what was cloned, then what was not ("node_modules not cloned (another disk)").
    pub fn lines(&self) -> Vec<String> {
        let mut out = Vec::new();
        let mut done = Vec::new();
        match self.node_modules {
            0 => {}
            1 => done.push("node_modules".to_owned()),
            n => done.push(format!("{n} node_modules folders")),
        }
        match self.env_files {
            0 => {}
            1 => done.push("1 .env file".to_owned()),
            n => done.push(format!("{n} .env files")),
        }
        if !done.is_empty() {
            out.push(format!("Ready to run: {} cloned", done.join(" and ")));
        }
        for s in &self.skipped {
            let why = match s.why {
                SkipWhy::OtherDisk => "another disk",
                SkipWhy::Failed => "it did not work",
            };
            out.push(format!("{} not cloned ({why})", s.what));
        }
        out
    }
}

/// One file's lines: a unified diff's hunks, each line with its mark first (`@`, `+`, `-`, a space, or `\`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffPatch {
    pub path: String,
    pub lines: Vec<String>,
    /// How many lines the whole diff has.
    pub total: u32,
    /// Cut: `lines` is the first part only.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cut: bool,
}

/// The room undo takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct UndoStorage {
    /// Bytes on disk in Neko's own undo folder (the shadow repositories).
    pub bytes: u64,
    /// Checkpoints kept, in repositories and shadow repositories.
    pub checkpoints: u32,
    /// Tasks that have them.
    pub tasks: u32,
}

/// What a run's card can do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Undo,
    Redo,
    /// A run that committed on a branch that is not Neko's own: new commits that revert its commits (version 29).
    Revert,
}

/// What a run's card shows for undo.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Offer {
    /// Review opens the run's diff.
    #[serde(default)]
    pub review: bool,
    /// Undo or Redo, and whether it can be pressed now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<(Action, bool)>,
    /// One quiet line for the special cases.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<String>,
    /// The run's changes are not in the folder now: its steps are marked "undone".
    #[serde(default)]
    pub undone: bool,
    /// The run committed on its branch: how many commits (0: unknown). Undo and Revert ask first ("Undo this run's 2 commits?").
    #[serde(default, skip_serializing_if = "is_zero")]
    pub commits: u32,
    /// The branch those commits are on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
}

/// Whether a branch is one Neko made for a thread (`neko/...`): Undo may move it back, never any other.
pub fn own_branch(branch: Option<&str>) -> bool {
    branch.is_some_and(|b| b.starts_with("neko/"))
}

fn count_words(commits: u32) -> String {
    match commits {
        0 => "commits".to_owned(),
        1 => "1 commit".to_owned(),
        n => format!("{n} commits"),
    }
}

/// The question before Undo moves a thread's own branch back.
pub fn undo_question(commits: u32) -> String {
    format!("Undo this run's {}?", count_words(commits))
}

/// The question before Revert adds commits to a branch that is not Neko's own.
pub fn revert_question(commits: u32, branch: Option<&str>) -> String {
    match branch {
        Some(b) => format!("Revert this run's {} on {b}?", count_words(commits)),
        None => format!("Revert this run's {}?", count_words(commits)),
    }
}

pub const LINE_REVERTED: &str = "Reverted: new commits undid this run's commits.";
pub const LINE_NEWER_FIRST: &str = "Undo the newer run first: runs are undone newest first.";
pub const LINE_NEWER_UNSAVED: &str = "A newer run has no checkpoint, so this one cannot be undone safely.";
pub const LINE_WAIT: &str = "Undo waits until the run in progress ends.";
pub const LINE_UNDONE: &str = "Undone: the files are as they were before this run.";
pub const LINE_REDO_EARLIER: &str = "Undone. Redo the earlier run first.";
pub const LINE_DROPPED: &str = "Undone. A newer message started from here, so it cannot be redone.";
pub const LINE_LANDED_FIRST: &str = "Undo the landing first.";
pub const LINE_REMOVED: &str = "The undo history of this run was removed.";

/// What each run's card offers, for a task's runs oldest first (one [`Offer`] per run). Undo goes newest first: only the newest
/// run that changed something and is not undone may be undone, and only when no newer run lacks a checkpoint. Redo goes the other
/// way: the oldest undone run first. Nothing can be pressed while a run works.
pub fn offers(runs: &[Run]) -> Vec<Offer> {
    offers_after(runs, &[])
}

/// When each landing that still stands was made (`PartBody::Landed` in state `Landed`): the times [`offers_after`] reads.
pub fn landed_ms(parts: &[crate::Part]) -> Vec<i64> {
    parts.iter().filter(|p| matches!(&p.body, crate::PartBody::Landed { state: crate::LandedState::Landed, .. })).map(|p| p.at_ms).collect()
}

/// [`offers`] with the landings that stand: a landing made after a run started has that run's commits in the base, so the run's
/// Undo (or Revert) waits ("Undo the landing first.") until the landing is undone. The newest action is the landing's.
pub fn offers_after(runs: &[Run], landed: &[i64]) -> Vec<Offer> {
    let mut all = offers_before(runs);
    for (r, o) in runs.iter().zip(all.iter_mut()) {
        if matches!(o.action, Some((Action::Undo | Action::Revert, true))) && landed.iter().any(|at| *at >= r.started_ms) {
            o.action = o.action.map(|(a, _)| (a, false));
            o.line = Some(LINE_LANDED_FIRST.to_owned());
        }
    }
    all
}

fn offers_before(runs: &[Run]) -> Vec<Offer> {
    let working = runs.iter().any(|r| r.status == RunStatus::Running);
    let state = |r: &Run| r.undo.as_ref().map(|u| u.state);
    runs.iter()
        .enumerate()
        .map(|(i, r)| {
            let Some(u) = &r.undo else { return Offer::default() };
            let later = &runs[i + 1..];
            match u.state {
                UndoState::Taking => Offer::default(),
                UndoState::Unavailable => {
                    Offer { line: Some(format!("Undo is not available for this run: {}.", u.why.as_deref().unwrap_or("Neko could not take a checkpoint"))), ..Offer::default() }
                }
                UndoState::Removed if u.committed || u.changes.is_some_and(|c| c.all_files() > 0) => Offer { line: Some(LINE_REMOVED.to_owned()), ..Offer::default() },
                UndoState::Removed => Offer::default(),
                _ if !u.changed() => Offer::default(),
                UndoState::Applied => {
                    let review = true;
                    let newer = later.iter().any(|x| x.undo.as_ref().is_some_and(|v| v.state == UndoState::Applied && v.changed()));
                    let unsaved = later.iter().any(|x| x.status != RunStatus::Running && matches!(state(x), Some(UndoState::Unavailable | UndoState::Removed)));
                    let (enabled, line) = if newer {
                        (false, Some(LINE_NEWER_FIRST))
                    } else if unsaved {
                        (false, Some(LINE_NEWER_UNSAVED))
                    } else if working {
                        (false, Some(LINE_WAIT))
                    } else {
                        (true, None)
                    };
                    // A run that committed: on the thread's own branch Undo moves the branch back (after a question); on any other
                    // branch only new commits can take its commits back.
                    let (action, commits, branch) = if u.committed {
                        let a = if own_branch(r.branch.as_deref()) { Action::Undo } else { Action::Revert };
                        (a, u.commits, r.branch.clone())
                    } else {
                        (Action::Undo, 0, None)
                    };
                    Offer { review, action: Some((action, enabled)), line: line.map(str::to_owned), undone: false, commits, branch }
                }
                UndoState::Reverted => Offer { review: true, action: None, line: Some(LINE_REVERTED.to_owned()), undone: true, ..Offer::default() },
                UndoState::Undone => {
                    let earlier = runs[..i].iter().any(|x| state(x) == Some(UndoState::Undone));
                    let (enabled, line) = if earlier { (false, LINE_REDO_EARLIER) } else if working { (false, LINE_WAIT) } else { (true, LINE_UNDONE) };
                    Offer { review: true, action: Some((Action::Redo, enabled)), line: Some(line.to_owned()), undone: true, ..Offer::default() }
                }
                UndoState::Dropped => Offer { review: true, action: None, line: Some(LINE_DROPPED.to_owned()), undone: true, ..Offer::default() },
            }
        })
        .collect()
}

/// The words a follow-up carries first after the person undid runs, so the agent does not assume its edits are still there.
pub fn told(undone: usize) -> String {
    if undone == 1 {
        "(Neko: the person undid the changes of your last run, so the files are as they were before it. Do not assume those edits are still there.)".to_owned()
    } else {
        format!("(Neko: the person undid the changes of your last {undone} runs, so the files are as they were before them. Do not assume those edits are still there.)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(n: u32, status: RunStatus, undo: Option<RunUndo>) -> Run {
        Run {
            id: RunId(format!("run_{n}")),
            task: TaskId("task_1".into()),
            runtime: "claude".into(),
            model: None,
            status,
            started_ms: n as i64,
            ended_ms: None,
            session: None,
            workdir: "/Users/example/acme-api".into(),
            branch: None,
            reason: None,
            usage: None,
            changes: None,
            undo,
            cat: None,
            rules_hash: None,
            ask: None,
        }
    }

    fn u(state: UndoState, files: u32) -> Option<RunUndo> {
        Some(RunUndo { state, why: None, changes: Some(Changes { files, added: files, removed: 0, generated: 0 }), committed: false, commits: 0, head: None })
    }

    #[test]
    fn only_the_newest_changed_run_is_undone_and_redo_goes_oldest_first() {
        let runs = vec![run(1, RunStatus::Done, u(UndoState::Applied, 2)), run(2, RunStatus::Done, u(UndoState::Applied, 1)), run(3, RunStatus::Done, u(UndoState::Applied, 0))];
        let o = offers(&runs);
        assert_eq!(o[0].action, Some((Action::Undo, false)));
        assert_eq!(o[0].line.as_deref(), Some(LINE_NEWER_FIRST));
        assert_eq!(o[1].action, Some((Action::Undo, true)), "the newest run that changed something");
        assert_eq!(o[2], Offer::default(), "a run that changed nothing offers nothing");

        let runs = vec![run(1, RunStatus::Done, u(UndoState::Undone, 2)), run(2, RunStatus::Done, u(UndoState::Undone, 1))];
        let o = offers(&runs);
        assert_eq!(o[0].action, Some((Action::Redo, true)));
        assert_eq!(o[1].action, Some((Action::Redo, false)));
        assert_eq!(o[1].line.as_deref(), Some(LINE_REDO_EARLIER));
        assert!(o[0].undone && o[1].undone);
    }

    #[test]
    fn a_run_that_committed_on_neko_s_own_branch_is_undone_by_moving_it_back_and_elsewhere_reverted() {
        let committed = |branch: &str| {
            let mut r = run(1, RunStatus::Done, Some(RunUndo { state: UndoState::Applied, why: None, changes: Some(Changes { files: 2, added: 4, removed: 0, generated: 0 }), committed: true, commits: 2, head: None }));
            r.branch = Some(branch.into());
            r
        };
        let own = offers(&[committed("neko/4f2a")]).remove(0);
        assert_eq!((own.action, own.commits, own.branch.as_deref()), (Some((Action::Undo, true)), 2, Some("neko/4f2a")));
        assert_eq!(undo_question(own.commits), "Undo this run's 2 commits?");
        let other = offers(&[committed("main")]).remove(0);
        assert_eq!((other.action, other.commits, other.branch.as_deref()), (Some((Action::Revert, true)), 2, Some("main")));
        assert_eq!(revert_question(other.commits, other.branch.as_deref()), "Revert this run's 2 commits on main?");
        assert_eq!(undo_question(1), "Undo this run's 1 commit?");
        let reverted = Some(RunUndo { state: UndoState::Reverted, why: None, changes: None, committed: true, commits: 2, head: None });
        let o = offers(&[run(1, RunStatus::Done, reverted)]).remove(0);
        assert_eq!((o.action, o.line.as_deref(), o.undone), (None, Some(LINE_REVERTED), true));
    }

    #[test]
    fn the_special_cases_say_why_in_one_line() {
        let mut committed = u(UndoState::Applied, 1);
        committed.as_mut().unwrap().committed = true;
        let missing = Some(RunUndo { state: UndoState::Unavailable, why: Some("the repository is in the middle of a merge".into()), changes: None, committed: false, commits: 0, head: None });
        let runs = vec![run(1, RunStatus::Done, u(UndoState::Applied, 3)), run(2, RunStatus::Done, missing), run(3, RunStatus::Done, committed)];
        let o = offers(&runs);
        assert_eq!(o[2].action, Some((Action::Revert, true)), "a branch that is not Neko's own: Revert, never a reset");
        assert_eq!((o[2].commits, o[2].branch.as_deref()), (0, None));
        assert!(o[2].review, "the diff of a run that committed stays readable");
        assert_eq!(o[1].line.as_deref(), Some("Undo is not available for this run: the repository is in the middle of a merge."));
        assert_eq!(o[0].line.as_deref(), Some(LINE_NEWER_FIRST), "a newer run that committed still comes first");
        let o = offers(&runs[..2]);
        assert_eq!(o[0].action, Some((Action::Undo, false)));
        assert_eq!(o[0].line.as_deref(), Some(LINE_NEWER_UNSAVED));

        let runs = vec![run(1, RunStatus::Done, u(UndoState::Dropped, 3)), run(2, RunStatus::Done, u(UndoState::Applied, 1)), run(3, RunStatus::Running, u(UndoState::Taking, 0))];
        let o = offers(&runs);
        assert_eq!(o[0].line.as_deref(), Some(LINE_DROPPED));
        assert_eq!(o[1].action, Some((Action::Undo, false)), "nothing is pressed while a run works");
        assert_eq!(o[1].line.as_deref(), Some(LINE_WAIT));
        assert_eq!(o[2], Offer::default());
        assert_eq!(offers(&[run(1, RunStatus::Done, None)]), vec![Offer::default()], "a run from before undo offers nothing");
    }

    #[test]
    fn generated_files_are_recognised_ordered_last_and_never_stop_a_small_review_opening() {
        for p in ["__pycache__/calc.cpython-312.pyc", "src/__pycache__/a.pyc", ".DS_Store", "docs/.DS_Store", "build/out.js", "node_modules/x/index.js", "lib/a.o", "App.class"] {
            assert!(looks_generated(p), "{p}");
        }
        for p in ["calc.py", "src/build.rs", "docs/build-notes.md", "targets.md", "README.md", "scripts/dist.sh"] {
            assert!(!looks_generated(p), "{p}");
        }
        let f = |path: &str, status, generated, added| DiffFile { path: path.into(), old_path: None, status, added, removed: 0, binary: false, old_size: None, new_size: None, old_mode: None, new_mode: None, generated };
        let mut files = vec![f("a.pyc", FileStatus::Added, true, 0), f("new.py", FileStatus::Added, false, 6), f("gone.py", FileStatus::Deleted, false, 0), f("calc.py", FileStatus::Modified, false, 2)];
        sort_for_review(&mut files);
        assert_eq!(files.iter().map(|x| x.path.as_str()).collect::<Vec<_>>(), ["calc.py", "new.py", "gone.py", "a.pyc"], "changed source, new files, removed ones, generated last");
        assert!(opens_by_default(&files), "three short files open on their own; the generated one does not count");
        files[0].added = SMALL_FILE + 1;
        assert!(!opens_by_default(&files), "one big diff keeps the review folded");
        let many: Vec<DiffFile> = (0..SMALL_FILES + 1).map(|i| f(&format!("f{i}.py"), FileStatus::Modified, false, 1)).collect();
        assert!(!opens_by_default(&many), "too many files stay folded");
        assert!(!opens_by_default(&[f("a.pyc", FileStatus::Added, true, 0)]), "nothing but generated files: nothing to open");
    }

    #[test]
    fn a_standing_landing_blocks_the_undo_of_the_runs_before_it_and_not_of_a_run_after_it() {
        let mut committed = run(1, RunStatus::Done, Some(RunUndo { state: UndoState::Applied, why: None, changes: Some(Changes::default()), committed: true, commits: 1, head: None }));
        committed.branch = Some("neko/4f2a".into());
        let after = run(2, RunStatus::Done, u(UndoState::Applied, 1));
        let runs = vec![committed, after];
        assert_eq!(offers_after(&runs, &[])[0].action, Some((Action::Undo, false)), "the newer run first");
        // The landing is newer than the first run and older than the second (started_ms 1 and 2).
        let o = offers_after(&runs, &[1]);
        assert_eq!((o[0].action, o[0].line.as_deref()), (Some((Action::Undo, false)), Some(LINE_NEWER_FIRST)), "the newer run still comes first");
        assert_eq!((o[1].action, o[1].line.as_deref()), (Some((Action::Undo, true)), None), "a run that started after the landing is not held by it");
        let o = offers_after(&runs[..1], &[5]);
        assert_eq!(o[0].line.as_deref(), Some(LINE_LANDED_FIRST));
        let o = offers_after(&runs[..1], &[]);
        assert_eq!(o[0].action, Some((Action::Undo, true)), "undone landing: the commit's Undo is back");
    }

    #[test]
    fn after_a_commit_only_run_the_newest_card_holds_the_enabled_undo_the_overview_presses() {
        let commit = Some(RunUndo { state: UndoState::Applied, why: None, changes: Some(Changes::default()), committed: true, commits: 1, head: Some(CommitLine { id: "a1cfcc7".into(), subject: "Add multiply".into() }) });
        let mut second = run(2, RunStatus::Done, commit);
        second.branch = Some("neko/4f2a".into());
        let runs = vec![run(1, RunStatus::Done, u(UndoState::Applied, 2)), second];
        let o = offers(&runs);
        assert!(runs[1].undo.as_ref().unwrap().changed(), "a run that only committed changed something");
        assert_eq!(o[1].action, Some((Action::Undo, true)));
        assert_eq!(o[0].action, Some((Action::Undo, false)));
        assert_eq!(o[0].line.as_deref(), Some(LINE_NEWER_FIRST));
        // The Overview presses the newest run that offers an action: that is the card above, never the blocked older one.
        let newest = runs.iter().zip(&o).rev().find(|(_, o)| o.action.is_some()).unwrap();
        assert_eq!(newest.0.id, runs[1].id);
        // A run that only added generated files still changed something undo restores.
        let compiled = Some(RunUndo { state: UndoState::Applied, why: None, changes: Some(Changes { files: 0, added: 0, removed: 0, generated: 2 }), committed: false, commits: 0, head: None });
        assert_eq!(offers(&[run(1, RunStatus::Done, compiled)])[0].action, Some((Action::Undo, true)));
    }
}
