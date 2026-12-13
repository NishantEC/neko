//! Landing (docs/knowledge/subagents.md, "Merging"; docs/knowledge/workspaces.md, "Landing"): Neko, not the model, merges what
//! finished own-copy kittens committed into the thread's own branch, and lands the thread's branch in the one it began from.
//!
//! Every git command here is one of a few, never forced:
//!
//! - the thread's branch: `git merge --no-ff --no-edit -m <words> <kitten branch>` in the thread's own worktree; a conflict runs
//!   `git merge --abort` (and, when an earlier branch of the same press had merged, `git reset --keep <the tip before>`), so the
//!   branch is exactly as it was;
//! - Land: `git merge-tree --write-tree --name-only <base> <branch>` first (nothing is written to any folder), then `git merge
//!   --no-ff` or `git merge --squash` and `git commit` in the folder where the base branch is checked out, which must have no
//!   uncommitted changes; when the base is checked out nowhere, `git commit-tree` and `git update-ref <ref> <new> <old>` with the
//!   old value, so a branch that moved meanwhile is never overwritten.
//!
//! Neither deletes a branch, and no commit is amended, rebased or reset on a branch that is not the thread's own `neko/*` one.

use std::path::PathBuf;
use std::process::Output;
use std::sync::Arc;
use std::time::Duration;

use neko_core::{Place, find, workplace};
use neko_protocol::land::{self, LandUndoKind, LandedIn, LandedNow, LandedState, MergeAction, MergeKitten, MergeState};
use neko_protocol::{Change, ErrorCode, Land, LandHow, Part, PartBody, PartId, Reply, Request, Task, TaskId};

use crate::server::{Shared, lock};

const LIMIT: Duration = Duration::from_secs(60);

fn refused(words: impl Into<String>) -> Reply {
    Reply::error(ErrorCode::Refused, words)
}

/// git in one folder.
pub(crate) struct Git(pub(crate) PathBuf);

impl Git {
    pub(crate) fn run(&self, args: &[&str]) -> Option<Output> {
        let mut c = neko_core::checkpoint::command(&self.0);
        c.arg("-c").arg("commit.gpgsign=false").env("GIT_EDITOR", "true");
        c.args(args);
        find::run_for(c, LIMIT)
    }

    /// The command's output when it succeeded.
    pub(crate) fn out(&self, args: &[&str]) -> Option<String> {
        let o = self.run(args)?;
        o.status.success().then(|| String::from_utf8_lossy(&o.stdout).trim().to_owned())
    }

    pub(crate) fn ok(&self, args: &[&str]) -> bool {
        self.run(args).is_some_and(|o| o.status.success())
    }

    /// Like [`Git::run`], signing with Neko's own name when the person's git has none.
    pub(crate) fn run_signed(&self, args: &[&str]) -> Option<Output> {
        find::run_for(self.signed_command(args), LIMIT)
    }

    /// The command [`Git::run_signed`] runs: the person's own git identity, or Neko's when their git has none.
    pub(crate) fn signed_command(&self, args: &[&str]) -> std::process::Command {
        let mut c = neko_core::checkpoint::command(&self.0);
        c.arg("-c").arg("commit.gpgsign=false").env("GIT_EDITOR", "true");
        if self.out(&["config", "user.email"]).is_none_or(|e| e.is_empty()) {
            c.env("GIT_AUTHOR_NAME", "Neko").env("GIT_AUTHOR_EMAIL", "neko@localhost").env("GIT_COMMITTER_NAME", "Neko").env("GIT_COMMITTER_EMAIL", "neko@localhost");
        }
        c.args(args);
        c
    }

    pub(crate) fn head(&self) -> Option<String> {
        self.out(&["rev-parse", "--verify", "--quiet", "HEAD^{commit}"])
    }

    pub(crate) fn branch(&self) -> Option<String> {
        self.out(&["symbolic-ref", "--quiet", "--short", "HEAD"])
    }

    /// Nothing tracked is modified (an untracked file that is in the way makes git itself refuse).
    pub(crate) fn tracked_clean(&self) -> bool {
        self.out(&["status", "--porcelain", "--untracked-files=no", "--ignore-submodules=all"]).is_some_and(|s| s.is_empty())
    }

    pub(crate) fn clean(&self) -> bool {
        self.out(&["status", "--porcelain", "--untracked-files=all", "--ignore-submodules=all"]).is_some_and(|s| s.is_empty())
    }

    pub(crate) fn midway(&self) -> bool {
        ["MERGE_HEAD", "CHERRY_PICK_HEAD", "REVERT_HEAD", "rebase-merge", "rebase-apply"].iter().any(|n| {
            self.out(&["rev-parse", "--git-path", n]).is_some_and(|p| {
                let p = PathBuf::from(p);
                (if p.is_absolute() { p } else { self.0.join(p) }).exists()
            })
        })
    }

    pub(crate) fn count(&self, range: &str) -> u32 {
        self.out(&["rev-list", "--count", range]).and_then(|n| n.parse().ok()).unwrap_or(0)
    }
}

// ---- The merge card -------------------------------------------------------------------------------------------------------------

/// Where a thread's own branch is and where its worktree is: only a thread that works in a branch of its own has either.
pub(crate) struct Own {
    pub(crate) repo: PathBuf,
    pub(crate) tree: PathBuf,
    pub(crate) branch: String,
}

pub(crate) fn own(shared: &Shared, task: &TaskId) -> Result<Own, String> {
    let place = lock(&shared.core).store.place(task).ok().flatten();
    let Some(Place { branch: Some(branch), repo: Some(repo), .. }) = place.clone() else {
        return Err("This thread works in your own folder, not in a branch of its own, so Neko does not merge into it. Merge the branches yourself, or ask the thread to.".to_owned());
    };
    let tree = workplace::worktree_root(&shared.runs.data_dir, task);
    if !tree.join(".git").exists()
        && let Some(p) = &place
    {
        // Tidied away after its last run (nothing was in it): it comes back on its own branch.
        workplace::reopen(&shared.runs.data_dir, task, p).map_err(|_| "The thread's folder is gone and Neko could not make it again.".to_owned())?;
    }
    Ok(Own { repo: PathBuf::from(repo), tree, branch })
}

/// [`own`] that only looks: a copy that was tidied away is not made again (looking at a thread must never create a folder or a branch).
pub(crate) fn own_quiet(shared: &Shared, task: &TaskId) -> Option<Own> {
    let place = lock(&shared.core).store.place(task).ok().flatten()?;
    let (Some(branch), Some(repo)) = (place.branch, place.repo) else { return None };
    Some(Own { repo: PathBuf::from(repo), tree: workplace::worktree_root(&shared.runs.data_dir, task), branch })
}

fn parts(shared: &Shared, task: &TaskId) -> Vec<Part> {
    lock(&shared.core).store.parts_of(task).unwrap_or_default()
}

/// Stores a changed card and tells every screen (and "Needs you", which lists a conflict).
fn save(shared: &Shared, mut part: Part, kittens: Vec<MergeKitten>, state: MergeState) {
    part.body = PartBody::KittenMerge { kittens, state };
    let mut core = lock(&shared.core);
    let now = core.now();
    part.ended_ms = Some(now);
    if let Ok(revision) = core.store.update_part(&part, now) {
        shared.broadcast(&neko_protocol::ServerMessage::Event { revision, change: Change::PartChanged { part } });
    }
    drop(core);
    shared.needs_changed();
}

/// A kitten with a copy of its own ended well: when its branch holds commits the thread's branch lacks, it goes on the thread's open
/// merge card (a new card when there is none open).
pub fn kitten_ended(shared: &Arc<Shared>, kitten: &Task) {
    let Some(of) = &kitten.subagent else { return };
    // Only a kitten of a thread has a card: a kitten's own kittens are merged by the kitten that started them.
    let thread = &of.parent;
    let (is_thread, branch_of_thread) = {
        let core = lock(&shared.core);
        let t = core.store.get_task(thread).ok().flatten();
        (t.as_ref().is_some_and(|t| t.subagent.is_none()), core.store.place(thread).ok().flatten())
    };
    let (Some(branch), true) = (of.branch.clone(), is_thread) else { return };
    let Some(place) = lock(&shared.core).store.place(&kitten.id).ok().flatten() else { return };
    let Some(repo) = place.repo.clone().map(PathBuf::from) else { return };
    let mine = branch_of_thread.and_then(|p| p.branch).unwrap_or_else(|| "HEAD".to_owned());
    let commits = Git(repo).count(&format!("{mine}..{branch}"));
    if commits == 0 {
        return;
    }
    let item = MergeKitten { number: of.number.clone(), branch, commits };
    let open = parts(shared, thread).into_iter().rev().find(|p| matches!(&p.body, PartBody::KittenMerge { state, .. } if !state.closed()));
    match open {
        Some(part) => {
            let PartBody::KittenMerge { mut kittens, state } = part.body.clone() else { return };
            match kittens.iter_mut().find(|k| k.number == item.number) {
                Some(k) => *k = item,
                None => {
                    kittens.push(item);
                    kittens.sort_by(|a, b| number_key(&a.number).cmp(&number_key(&b.number)));
                }
            }
            // A new branch makes a conflict worth another try.
            let state = if matches!(state, MergeState::Conflict { .. }) { MergeState::Ready } else { state };
            save(shared, part, kittens, state);
        }
        None => {
            let mut core = lock(&shared.core);
            let now = core.now();
            let Ok(seq) = core.store.next_part_seq(thread) else { return };
            let part = Part { id: PartId(core.new_id("part")), task: thread.clone(), run: None, seq, at_ms: now, ended_ms: Some(now), body: PartBody::KittenMerge { kittens: vec![item], state: MergeState::Ready } };
            if let Ok(revision) = core.store.insert_part(&part, now) {
                shared.broadcast(&neko_protocol::ServerMessage::Event { revision, change: Change::PartChanged { part } });
            }
        }
    }
}

/// "1.2" sorts after "1" and before "2".
fn number_key(n: &str) -> Vec<u32> {
    n.split('.').map(|x| x.parse().unwrap_or(0)).collect()
}

/// A press on the merge card.
pub fn merge_kittens(shared: &Arc<Shared>, task: &TaskId, part: &PartId, action: MergeAction) -> Reply {
    let Some(card) = parts(shared, task).into_iter().find(|p| &p.id == part) else { return Reply::error(ErrorCode::NotFound, "There is no such card.") };
    let PartBody::KittenMerge { kittens, state } = card.body.clone() else { return refused("That is not a merge card.") };
    match action {
        MergeAction::Leave => {
            if state.closed() {
                return refused("This card is closed already.");
            }
            save(shared, card, kittens, MergeState::Left);
            Reply::Ok
        }
        MergeAction::Merge => crate::undo::guarded(shared, task, "Merge", || merge(shared, task, card, kittens, state)),
        MergeAction::Undo => crate::undo::guarded(shared, task, "Undo", || unmerge(shared, task, card, kittens, state)),
    }
}

fn merge(shared: &Shared, task: &TaskId, card: Part, kittens: Vec<MergeKitten>, state: MergeState) -> Reply {
    if state.closed() {
        return refused("This card is closed already.");
    }
    let own = match own(shared, task) {
        Ok(o) => o,
        Err(why) => return refused(why),
    };
    let g = Git(own.tree.clone());
    if g.midway() {
        return refused("The thread's folder is in the middle of a merge, rebase, cherry-pick or revert. Finish or abort it first. Nothing was merged.");
    }
    if g.branch().as_deref() != Some(own.branch.as_str()) {
        return refused(format!("The thread's folder is not on {} now, so Neko did not merge. Nothing was merged.", own.branch));
    }
    if !g.clean() {
        return refused("The thread's folder has changes that are not committed, and a merge would mix them up. Commit them (or undo that run) first. Nothing was merged.");
    }
    let Some(before) = g.head() else { return refused("The thread's branch has no commit yet. Nothing was merged.") };
    for k in &kittens {
        if !workplace::branch_exists(&own.repo, &k.branch) {
            return refused(format!("The branch {} is gone, so Neko did not merge. Nothing was merged.", k.branch));
        }
    }
    let mut merged = 0;
    for k in &kittens {
        // Already in (the agent, or the person, merged it): nothing to do.
        if g.ok(&["merge-base", "--is-ancestor", &k.branch, "HEAD"]) {
            continue;
        }
        let words = format!("Merge Kitten {} ({}) into {}", k.number, k.branch, own.branch);
        let done = g.run_signed(&["merge", "--no-ff", "--no-edit", "-m", &words, &k.branch]);
        if done.as_ref().is_some_and(|o| o.status.success()) {
            merged += 1;
            continue;
        }
        let mut files: Vec<String> = g.out(&["diff", "--name-only", "--diff-filter=U"]).unwrap_or_default().lines().map(str::to_owned).filter(|l| !l.is_empty()).collect();
        g.ok(&["merge", "--abort"]);
        if merged > 0 {
            // An earlier branch of this press went in: the thread's branch goes back to where it was (--keep refuses rather than lose a change).
            g.ok(&["reset", "--keep", &before]);
        }
        if files.is_empty() {
            files.push("(git did not say which files)".to_owned());
        }
        if g.head().as_deref() != Some(before.as_str()) || !g.clean() {
            return Reply::error(ErrorCode::Internal, format!("Merging {} did not work and the folder is not as it was. Look at {} before anything else.", k.branch, own.tree.display()));
        }
        let n = files.len();
        let listed = files.join(", ");
        save(shared, card, kittens.clone(), MergeState::Conflict { number: k.number.clone(), files });
        let noun = if n == 1 { "file" } else { "files" };
        return refused(format!("Kitten {}'s branch conflicts with this thread in {n} {noun}: {listed}. Nothing was merged.", k.number));
    }
    let head = g.head().unwrap_or_else(|| before.clone());
    save(shared, card, kittens, MergeState::Merged { before, head });
    Reply::Ok
}

fn unmerge(shared: &Shared, task: &TaskId, card: Part, kittens: Vec<MergeKitten>, state: MergeState) -> Reply {
    let MergeState::Merged { before, head } = state else { return refused("This card has not been merged.") };
    let own = match own(shared, task) {
        Ok(o) => o,
        Err(why) => return refused(why),
    };
    let g = Git(own.tree.clone());
    if g.midway() || g.branch().as_deref() != Some(own.branch.as_str()) {
        return refused(format!("The thread's folder is not on {} in a calm state, so Neko did not touch it.", own.branch));
    }
    if g.head().as_deref() != Some(head.as_str()) {
        return refused("The thread's branch has new commits since the merge, so Neko did not move it back. Nothing was changed.");
    }
    if !g.clean() {
        return refused("The thread's folder has changes that are not committed. Commit or undo them first. Nothing was changed.");
    }
    // The thread's own neko/* branch, in its own worktree, clean: --keep still refuses anything that would lose a change.
    if !g.ok(&["reset", "--keep", &before]) {
        return refused("git could not move the branch back. Nothing was changed.");
    }
    save(shared, card, kittens, MergeState::Ready);
    Reply::Ok
}

// ---- The Land row ---------------------------------------------------------------------------------------------------------------

/// Where the base branch is checked out: the folder (the person's checkout, usually), if anywhere.
fn checkout_of(repo: &Git, base: &str) -> Option<PathBuf> {
    let list = repo.out(&["worktree", "list", "--porcelain"])?;
    let want = format!("branch refs/heads/{base}");
    let mut dir: Option<PathBuf> = None;
    for line in list.lines() {
        if let Some(d) = line.strip_prefix("worktree ") {
            dir = Some(PathBuf::from(d));
        } else if line == want {
            return dir;
        }
    }
    None
}

/// What landing would do: the thread's branch, the base, how far ahead, and the files that would conflict.
struct Plan {
    own: Own,
    base: String,
    ahead: u32,
    conflicts: Vec<String>,
    /// The merged tree when it is clean.
    tree: Option<String>,
}

pub(crate) fn base_of(shared: &Shared, task: &TaskId, own: &Own) -> Option<String> {
    let from = lock(&shared.core).store.get_task(task).ok().flatten().and_then(|t| t.from_branch);
    let repo = Git(own.repo.clone());
    from.filter(|b| workplace::branch_exists(&own.repo, b)).or_else(|| repo.branch()).filter(|b| *b != own.branch)
}

/// Where a forked thread's own work begins: the checkpoint commit its branch was started from (docs/knowledge/side-and-fork.md). The
/// source's work at that run is already in the branch, so what the fork has to land, and what it shows as its changes, counts from here.
fn fork_point(shared: &Shared, task: &TaskId) -> Option<String> {
    let core = lock(&shared.core);
    core.store.fork_of(task).ok().flatten()?;
    core.store.place(task).ok().flatten().and_then(|p| p.base_commit)
}

/// Looks only: the Overview and the Land row ask this every time a run ends, so a worktree tidied away after a run that changed
/// nothing is not made again here (`plan_with` needs the branch, never the folder; a tidied branch is gone, so there is nothing to land).
/// Ten such threads left eleven worktrees before (stress test, 2026-12-13).
fn plan(shared: &Shared, task: &TaskId) -> Option<Plan> {
    let own = own_quiet(shared, task)?;
    plan_with(shared, task, own)
}

/// Whether the thread's own copy holds work that is not in its base yet: commits the base lacks, or changes not committed in its
/// folder. Looks and never touches: a copy that was tidied away is not made again (it holds nothing). A thread that works in the
/// person's own folder has no copy, so none. Used by "Settle threads a day after they're done" (docs/knowledge/threads.md).
pub fn has_unlanded_work(shared: &Shared, task: &TaskId) -> bool {
    let place = lock(&shared.core).store.place(task).ok().flatten();
    let Some(Place { branch: Some(branch), repo: Some(repo), .. }) = place else { return false };
    let repo = PathBuf::from(repo);
    let tree = workplace::worktree_root(&shared.runs.data_dir, task);
    if tree.join(".git").exists() && !Git(tree.clone()).clean() {
        return true;
    }
    if !workplace::branch_exists(&repo, &branch) {
        return false;
    }
    plan_with(shared, task, Own { repo, tree, branch }).is_some()
}

fn plan_with(shared: &Shared, task: &TaskId, own: Own) -> Option<Plan> {
    let base = base_of(shared, task, &own)?;
    let repo = Git(own.repo.clone());
    if !workplace::branch_exists(&own.repo, &own.branch) {
        return None;
    }
    let range = format!("{}..{}", fork_point(shared, task).unwrap_or_else(|| base.clone()), own.branch);
    let ahead = repo.count(&range);
    if ahead == 0 {
        return None;
    }
    // Nothing is written to any folder: git computes the merge in its object store.
    let o = repo.run(&["merge-tree", "--write-tree", "--name-only", &base, &own.branch])?;
    let text = String::from_utf8_lossy(&o.stdout).into_owned();
    let mut lines = text.lines();
    let tree = lines.next().map(str::trim).filter(|t| !t.is_empty()).map(str::to_owned);
    if o.status.success() {
        // A squash that landed it before leaves commits ahead but no change: nothing left to land.
        let base_tree = repo.out(&["rev-parse", &format!("{base}^{{tree}}")]);
        if tree.is_some() && tree == base_tree {
            return None;
        }
        return Some(Plan { own, base, ahead, conflicts: Vec::new(), tree });
    }
    if o.status.code() != Some(1) {
        return None;
    }
    let mut conflicts: Vec<String> = lines.take_while(|l| !l.is_empty()).map(str::to_owned).collect();
    conflicts.sort();
    conflicts.dedup();
    Some(Plan { own, base, ahead, conflicts, tree: None })
}

/// What the thread's own branch holds that its base lacks: its files and lines (merge base to branch), generated files counted apart.
pub fn committed(shared: &Shared, task: &TaskId) -> Option<neko_protocol::undo::Committed> {
    let p = plan(shared, task)?;
    let repo = Git(p.own.repo.clone());
    let mb = match fork_point(shared, task) {
        Some(fp) => fp,
        None => repo.out(&["merge-base", &p.base, &p.own.branch])?,
    };
    let folder = neko_core::checkpoint::Folder { kind: neko_core::checkpoint::Kind::Repo, work: p.own.repo.clone(), shadow: None };
    let files = neko_core::checkpoint::files(&folder, &mb, &p.own.branch).ok()?;
    Some(neko_protocol::undo::Committed { branch: p.own.branch, changes: neko_core::checkpoint::count(&files) })
}

/// What the thread's branch holds that the landing took into the base: from where it forked off the base the landing found, to its tip.
/// The Overview says "Committed on neko/…" with it once the branch has landed and no Land row shows.
pub fn committed_landed(shared: &Shared, task: &TaskId) -> Option<neko_protocol::undo::Committed> {
    let (_, _, branch, _, before, _) = landings(shared, task).pop()?;
    let own = own_quiet(shared, task)?;
    let repo = Git(own.repo.clone());
    let mb = repo.out(&["merge-base", &before, &branch])?;
    let folder = neko_core::checkpoint::Folder { kind: neko_core::checkpoint::Kind::Repo, work: own.repo.clone(), shadow: None };
    let files = neko_core::checkpoint::files(&folder, &mb, &branch).ok()?;
    Some(neko_protocol::undo::Committed { branch, changes: neko_core::checkpoint::count(&files) })
}

/// The Land row of a thread (`get_land`).
pub fn get(shared: &Arc<Shared>, task: &TaskId) -> Reply {
    Reply::Land { land: get_row(shared, task) }
}

/// The same row, for the overview.
pub fn get_row(shared: &Shared, task: &TaskId) -> Option<Land> {
    let p = plan(shared, task)?;
    let mut why = None;
    if lock(&shared.runs.active).contains_key(task) {
        why = Some("Neko is working on this thread.".to_owned());
    } else if let Some(w) = checkout_of(&Git(p.own.repo.clone()), &p.base)
        && !Git(w).tracked_clean()
    {
        why = Some(format!("{} has changes that are not committed in your checkout.", p.base));
    }
    Some(Land { task: task.clone(), branch: p.own.branch, base: p.base, ahead: p.ahead, conflicts: p.conflicts, why })
}

/// Land the thread's branch in its base: after the person's yes, with nothing in conflict, and the thread's branch is kept.
pub fn land(shared: &Arc<Shared>, task: &TaskId, how: LandHow, confirmed: bool) -> Reply {
    crate::undo::guarded(shared, task, "Landing", || land_inner(shared, task, how, confirmed))
}

fn land_inner(shared: &Shared, task: &TaskId, how: LandHow, confirmed: bool) -> Reply {
    if let Some(name) = crate::pr::open_pr_name(shared, task) {
        return refused(format!("This thread has a pull request ({name}): merge it on GitHub. Nothing was changed."));
    }
    let Some(p) = plan(shared, task) else { return refused("There is nothing to land: this thread has no commits its base lacks.") };
    if !confirmed {
        return refused(format!("{} Neko lands it only after you say yes.", land::land_question(how, &p.own.branch, &p.base)));
    }
    if !p.conflicts.is_empty() {
        let n = p.conflicts.len();
        return refused(format!("Conflicts in {n} {}: {}. Nothing was changed.", if n == 1 { "file" } else { "files" }, p.conflicts.join(", ")));
    }
    let title = lock(&shared.core).store.get_task(task).ok().flatten().map(|t| t.title).unwrap_or_default();
    let repo = Git(p.own.repo.clone());
    let merge_words = format!("Merge {} into {}", p.own.branch, p.base);
    let squash_words = format!("{}\n\nSquashed from {} ({} {}).", if title.trim().is_empty() { merge_words.clone() } else { title.trim().to_owned() }, p.own.branch, p.ahead, if p.ahead == 1 { "commit" } else { "commits" });
    let failed = |what: &str| Reply::error(ErrorCode::Refused, format!("git could not {what}. Nothing was changed."));
    let tip = |repo: &Git| repo.out(&["rev-parse", "--verify", &format!("refs/heads/{}", p.base)]);
    let tip_before = tip(&repo);
    let landed = match checkout_of(&repo, &p.base) {
        Some(w) => {
            let g = Git(w);
            if g.midway() {
                return refused(format!("{}'s checkout is in the middle of a merge, rebase, cherry-pick or revert. Nothing was changed.", p.base));
            }
            if !g.tracked_clean() {
                return refused(format!("{} has changes that are not committed in your checkout, so Neko did not land into it. Nothing was changed.", p.base));
            }
            let before = g.head();
            let ok = match how {
                LandHow::Merge => g.run_signed(&["merge", "--no-ff", "--no-edit", "-m", &merge_words, &p.own.branch]).is_some_and(|o| o.status.success()),
                LandHow::Squash => {
                    g.run_signed(&["merge", "--squash", &p.own.branch]).is_some_and(|o| o.status.success()) && g.run_signed(&["commit", "--quiet", "-m", &squash_words]).is_some_and(|o| o.status.success())
                }
            };
            if !ok {
                // Our own half-done step only: nothing was there to lose (the checkout had no changes).
                g.ok(&["merge", "--abort"]);
                if g.head() != before {
                    g.ok(&["reset", "--merge", before.as_deref().unwrap_or("HEAD")]);
                } else {
                    g.ok(&["reset", "--merge"]);
                }
                return failed("land it");
            }
            Reply::Ok
        }
        None => {
            // The base is checked out nowhere: the commit is made in the object store and the branch moves only if it is where it was.
            let Some(tree) = p.tree.clone() else { return failed("compute the merge") };
            let Some(old) = repo.out(&["rev-parse", "--verify", &format!("refs/heads/{}", p.base)]) else { return failed("read the base branch") };
            let (words, parents): (String, Vec<String>) = match how {
                LandHow::Merge => (merge_words, vec![old.clone(), p.own.branch.clone()]),
                LandHow::Squash => (squash_words, vec![old.clone()]),
            };
            let mut args = vec!["commit-tree".to_owned(), tree, "-m".to_owned(), words];
            for parent in &parents {
                args.push("-p".into());
                args.push(parent.clone());
            }
            let refs: Vec<&str> = args.iter().map(String::as_str).collect();
            let Some(o) = repo.run_signed(&refs).filter(|o| o.status.success()) else { return failed("make the commit") };
            let new = String::from_utf8_lossy(&o.stdout).trim().to_owned();
            if !repo.ok(&["update-ref", &format!("refs/heads/{}", p.base), &new, &old]) {
                return failed("move the branch (it changed meanwhile)");
            }
            Reply::Ok
        }
    };
    // The thread says what it landed, and Undo can take it back (`undo_land`).
    if matches!(landed, Reply::Ok)
        && let (Some(before), Some(after)) = (tip_before, tip(&repo))
        && before != after
    {
        record_landing(shared, task, how, &p.own.branch, &p.base, before, after);
    }
    landed
}

// ---- The landing line -----------------------------------------------------------------------------------------------------------

/// A landing happened: the line stands in the thread, in order, with the base's tips around it.
fn record_landing(shared: &Shared, task: &TaskId, how: LandHow, branch: &str, base: &str, before: String, after: String) {
    let mut core = lock(&shared.core);
    let now = core.now();
    let Ok(seq) = core.store.next_part_seq(task) else { return };
    let body = PartBody::Landed { how, branch: branch.to_owned(), base: base.to_owned(), before, after, state: LandedState::Landed };
    let part = Part { id: PartId(core.new_id("part")), task: task.clone(), run: None, seq, at_ms: now, ended_ms: Some(now), body };
    if let Ok(revision) = core.store.insert_part(&part, now) {
        shared.broadcast(&neko_protocol::ServerMessage::Event { revision, change: Change::PartChanged { part } });
    }
    drop(core);
    crate::undo::note_line(shared, task, &format!("Landed in {base}"));
}

/// The thread's landing lines that still stand, newest last: (part, how, base, before, after).
fn landings(shared: &Shared, task: &TaskId) -> Vec<(Part, LandHow, String, String, String, String)> {
    parts(shared, task)
        .into_iter()
        .filter_map(|p| match p.body.clone() {
            PartBody::Landed { how, branch, base, before, after, state: LandedState::Landed } => Some((p, how, branch, base, before, after)),
            _ => None,
        })
        .collect()
}

/// "Landed in main": the newest landing that still stands (the Overview shows it only while no Land row does).
pub fn landed_in(shared: &Shared, task: &TaskId) -> Option<LandedIn> {
    landings(shared, task).pop().map(|(_, how, _, base, _, after)| LandedIn { base, how, id: after })
}

/// How a landing can be taken back now, looked at the base every time: the base has not moved (it goes back), or it has and Neko adds
/// a revert commit; neither when its folder has changes that are not committed, a merge is under way, or the base is gone.
fn undo_kind(shared: &Shared, task: &TaskId, base: &str, before: &str, after: &str) -> Result<LandUndoKind, String> {
    let own = own(shared, task).map_err(|_| "This thread does not work in a branch of its own.".to_owned())?;
    let repo = Git(own.repo.clone());
    let Some(tip) = repo.out(&["rev-parse", "--verify", &format!("refs/heads/{base}")]) else { return Err(format!("{base} is gone, so there is nothing to take back.")) };
    let checkout = checkout_of(&repo, base);
    let calm = |w: &PathBuf| {
        let g = Git(w.clone());
        if g.midway() {
            return Err(format!("{base}'s checkout is in the middle of a merge, rebase, cherry-pick or revert."));
        }
        if !g.tracked_clean() {
            return Err(format!("{base} has changes that are not committed in your checkout. Commit or put them away first."));
        }
        Ok(())
    };
    if let Some(w) = &checkout {
        calm(w)?;
    }
    if tip == after {
        let _ = before;
        return Ok(LandUndoKind::Reset);
    }
    if !repo.ok(&["merge-base", "--is-ancestor", after, &tip]) {
        return Err(format!("{base} no longer holds this landing, so there is nothing to take back."));
    }
    if checkout.is_none() {
        return Err(format!("{base} has new commits and is not open in any folder, so Neko cannot add a revert to it here. Check it out first."));
    }
    Ok(LandUndoKind::Revert)
}

/// The requests that only look at a thread's git state, and can take a second on a real repository.
pub fn is_git_read(request: &Request) -> bool {
    matches!(request, Request::GetOverview { .. } | Request::GetCommit { .. } | Request::GetLand { .. } | Request::GetLanded { .. })
}

/// A [`is_git_read`] request answered on a thread of its own, the reply going to the connection that asked.
pub fn spawn_git_read(shared: &Arc<Shared>, conn: u64, reply_id: u64, request: Request) {
    let s = shared.clone();
    let spawned = std::thread::Builder::new().name("neko-git-read".into()).spawn(move || {
        let reply = match request {
            Request::GetOverview { task } => crate::undo::overview(&s, &task),
            Request::GetCommit { task } => crate::commit::get(&s, &task),
            Request::GetLand { task } => get(&s, &task),
            Request::GetLanded { task } => get_landed(&s, &task),
            _ => Reply::error(ErrorCode::Internal, "Not a git read."),
        };
        s.send_to(conn, &neko_protocol::ServerMessage::Reply { id: reply_id, reply });
    });
    if spawned.is_err() {
        shared.send_to(conn, &neko_protocol::ServerMessage::Reply { id: reply_id, reply: Reply::error(ErrorCode::Internal, "Neko could not start a thread for this.") });
    }
}

/// What the thread's landing lines can do now (`get_landed`): only the newest one that stands has an Undo.
pub fn get_landed(shared: &Arc<Shared>, task: &TaskId) -> Reply {
    let all = landings(shared, task);
    let last = all.len().saturating_sub(1);
    let items = all
        .into_iter()
        .enumerate()
        .map(|(i, (part, _, _, base, before, after))| {
            if i != last {
                return LandedNow { part: part.id, kind: None, why: None };
            }
            match undo_kind(shared, task, &base, &before, &after) {
                Ok(kind) => LandedNow { part: part.id, kind: Some(kind), why: None },
                Err(why) => LandedNow { part: part.id, kind: None, why: Some(why) },
            }
        })
        .collect();
    Reply::Landings { items }
}

/// Take a landing back, after the person's yes: the base goes back to where it was while it has not moved (`reset --keep`, never
/// `--hard`; `update-ref` with the old value when it is checked out nowhere), else one new commit reverts the landing. Never forced.
pub fn undo_land(shared: &Arc<Shared>, task: &TaskId, part: &PartId, kind: LandUndoKind, confirmed: bool) -> Reply {
    crate::undo::guarded(shared, task, "Undo", || undo_land_inner(shared, task, part, kind, confirmed))
}

fn undo_land_inner(shared: &Shared, task: &TaskId, part: &PartId, asked: LandUndoKind, confirmed: bool) -> Reply {
    let Some(card) = parts(shared, task).into_iter().find(|p| &p.id == part) else { return Reply::error(ErrorCode::NotFound, "There is no such line.") };
    let PartBody::Landed { how, branch, base, before, after, state: LandedState::Landed } = card.body.clone() else { return refused("This landing is not standing: there is nothing to take back.") };
    if landings(shared, task).last().is_none_or(|l| &l.0.id != part) {
        return refused("A later landing comes first.");
    }
    let kind = match undo_kind(shared, task, &base, &before, &after) {
        Ok(k) => k,
        Err(why) => return refused(format!("{why} Nothing was changed.")),
    };
    if kind != asked {
        return refused(format!("{base} is not as it was when you looked, so Neko did not touch it. Look at the line again and press Undo again. Nothing was changed."));
    }
    if !confirmed {
        return refused(format!("{} Neko changes {base} only after you say yes.", land::undo_land_question(kind, &base)));
    }
    let Ok(own) = own(shared, task) else { return refused("This thread does not work in a branch of its own.") };
    let repo = Git(own.repo.clone());
    let failed = |what: &str| refused(format!("git could not {what}. Nothing was changed."));
    let state = match (kind, checkout_of(&repo, &base)) {
        (LandUndoKind::Reset, Some(w)) => {
            let g = Git(w);
            if !g.ok(&["reset", "--quiet", "--keep", &before]) {
                return failed(&format!("move {base} back (a file in your checkout would be lost)"));
            }
            LandedState::Undone
        }
        (LandUndoKind::Reset, None) => {
            if !repo.ok(&["update-ref", &format!("refs/heads/{base}"), &before, &after]) {
                return failed(&format!("move {base} back (it changed meanwhile)"));
            }
            LandedState::Undone
        }
        (LandUndoKind::Revert, Some(w)) => {
            let g = Git(w);
            let args: Vec<&str> = match how {
                LandHow::Merge => vec!["revert", "--no-edit", "-m", "1", &after],
                LandHow::Squash => vec!["revert", "--no-edit", &after],
            };
            if !g.run_signed(&args).is_some_and(|o| o.status.success()) {
                g.ok(&["revert", "--abort"]);
                return refused(format!("Reverting this landing conflicts with what {base} has gained since. Nothing was changed."));
            }
            let Some(id) = g.head() else { return failed("read the revert") };
            LandedState::Reverted { id }
        }
        (LandUndoKind::Revert, None) => return failed("revert here"),
    };
    let reverted = matches!(state, LandedState::Reverted { .. });
    let mut card = card;
    card.body = PartBody::Landed { how, branch, base, before, after, state };
    let mut core = lock(&shared.core);
    let now = core.now();
    if let Ok(revision) = core.store.update_part(&card, now) {
        shared.broadcast(&neko_protocol::ServerMessage::Event { revision, change: Change::PartChanged { part: card } });
    }
    drop(core);
    crate::undo::note_line(shared, task, if reverted { "Reverted" } else { "Undone" });
    Reply::Ok
}
