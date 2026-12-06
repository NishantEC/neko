//! Landing a thread's branch in its base through the real daemon, with the fake CLI committing in real temporary repositories
//! (docs/knowledge/workspaces.md, "Landing"): merge and squash, a conflict found first with `git merge-tree`, a base that is checked
//! out nowhere, and what is never touched. Every wait has a deadline.

mod support;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use neko_protocol::client::Client;
use neko_protocol::*;
use support::*;

const T: Duration = Duration::from_secs(60);

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git").arg("-C").arg(dir).args(args).env("GIT_TERMINAL_PROMPT", "0").env("GIT_OPTIONAL_LOCKS", "0").output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

fn commit_all(dir: &Path, message: &str) {
    git(dir, &["add", "-A"]);
    git(dir, &["-c", "user.name=Asha", "-c", "user.email=asha@example.com", "-c", "commit.gpgsign=false", "commit", "-q", "-m", message]);
}

/// A repository on `main` with one commit, in a folder of its own that is removed on drop.
struct Repo(PathBuf);

impl Repo {
    fn new(name: &str) -> Repo {
        let r = temp_dir(name).canonicalize().unwrap().join("acme-api");
        std::fs::create_dir_all(&r).unwrap();
        git(&r, &["init", "-q", "-b", "main"]);
        std::fs::write(r.join("README.md"), "# Acme\nA small project.\n").unwrap();
        commit_all(&r, "first");
        Repo(r)
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.0.parent().unwrap());
    }
}

fn watcher(d: &Daemon) -> Client {
    let mut c = d.client();
    assert!(matches!(c.request(Request::Subscribe).unwrap(), Reply::Subscribed { .. }));
    c
}

fn wait_done(c: &mut Client, task: &TaskId) {
    let end = Instant::now() + T;
    loop {
        assert!(Instant::now() < end, "timed out waiting for {task:?}");
        if let Reply::Task { task: t } = c.request(Request::GetTask { task: task.clone() }).unwrap()
            && matches!(t.status, TaskStatus::Done | TaskStatus::Failed)
        {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// A thread in the project that makes `n` commits on its own branch; returns it.
fn thread(c: &mut Client, repo: &Repo, n: usize, from_branch: Option<&str>) -> Task {
    let w = match c.request(Request::AddWorkspace { folder: repo.0.to_string_lossy().into_owned() }).unwrap() {
        Reply::Workspace { workspace, .. } => workspace,
        r => panic!("add: {r:?}"),
    };
    let words = format!("Write a changelog [fake:commit:{n}]");
    let task = match c.request(Request::CreateTask { crew: None, words, workspace: Some(w.id), in_folder: false, from_branch: from_branch.map(str::to_owned), choices: Default::default() }).unwrap() {
        Reply::Task { task } => task,
        r => panic!("create: {r:?}"),
    };
    wait_done(c, &task.id);
    task
}

fn land_row(c: &mut Client, task: &TaskId) -> Option<Land> {
    match c.request(Request::GetLand { task: task.clone() }).unwrap() {
        Reply::Land { land } => land,
        r => panic!("land: {r:?}"),
    }
}

fn land(c: &mut Client, task: &TaskId, how: LandHow, confirmed: bool) -> Reply {
    c.request(Request::Land { task: task.clone(), how, confirmed }).unwrap()
}

fn branches(r: &Path) -> String {
    git(r, &["for-each-ref", "--format=%(refname) %(objectname)", "refs/heads"])
}

#[test]
fn squash_puts_exactly_one_commit_with_the_threads_diff_on_main_and_keeps_the_branch() {
    let repo = Repo::new("land-squash");
    let d = Daemon::start("land-squash");
    let mut c = watcher(&d);
    let first = git(&repo.0, &["rev-parse", "main"]);
    let t = thread(&mut c, &repo, 3, None);
    let row = land_row(&mut c, &t.id).expect("a row: the thread's branch is ahead");
    assert_eq!((row.base.as_str(), row.ahead, row.conflicts.is_empty(), row.why.is_none()), ("main", 3, true, true), "{row:?}");
    assert!(row.branch.starts_with("neko/"));
    assert_eq!(row.words(), format!("{} \u{b7} 3 commits ahead of main", row.branch));
    // Neko asks first: nothing moves without the person's yes.
    let Reply::Error { code: ErrorCode::Refused, message } = land(&mut c, &t.id, LandHow::Squash, false) else { panic!("expected a refusal") };
    assert!(message.starts_with(&format!("Squash {} into main?", row.branch)), "{message}");
    assert_eq!(git(&repo.0, &["rev-parse", "main"]), first);
    let thread_diff = git(&repo.0, &["diff", "--stat", "main", &row.branch]);
    assert_eq!(land(&mut c, &t.id, LandHow::Squash, true), Reply::Ok);
    assert_eq!(git(&repo.0, &["rev-list", "--count", &format!("{first}..main")]), "1", "exactly one new commit");
    assert_eq!(git(&repo.0, &["rev-parse", "main~1"]), first);
    assert_eq!(git(&repo.0, &["diff", "--stat", &first, "main"]), thread_diff, "its diff is the thread's");
    assert_eq!(git(&repo.0, &["rev-list", "--count", "--merges", &format!("{first}..main")]), "0");
    assert!(branches(&repo.0).contains(&format!("refs/heads/{} ", row.branch)), "the neko/* branch is kept");
    // main is the person's checkout: its files and index follow, and it is clean.
    assert_eq!(git(&repo.0, &["status", "--porcelain"]), "");
    assert!(repo.0.join("CHANGELOG.md").exists() && repo.0.join("CHANGELOG-1.md").exists());
    // Landed: no row any more, though commits are still "ahead" by count.
    assert_eq!(land_row(&mut c, &t.id), None);
}

#[test]
fn merge_keeps_the_commits_with_a_merge_commit() {
    let repo = Repo::new("land-merge");
    let d = Daemon::start("land-merge");
    let mut c = watcher(&d);
    let first = git(&repo.0, &["rev-parse", "main"]);
    let t = thread(&mut c, &repo, 2, None);
    let row = land_row(&mut c, &t.id).unwrap();
    assert_eq!(land(&mut c, &t.id, LandHow::Merge, true), Reply::Ok);
    assert_eq!(git(&repo.0, &["rev-list", "--count", "--merges", &format!("{first}..main")]), "1");
    assert_eq!(git(&repo.0, &["rev-parse", "main^2"]), git(&repo.0, &["rev-parse", &row.branch]), "the thread's tip is the second parent");
    assert_eq!(git(&repo.0, &["status", "--porcelain"]), "");
    assert_eq!(land_row(&mut c, &t.id), None, "the whole branch is in main");
}

#[test]
fn a_conflicting_base_shows_the_files_and_changes_nothing() {
    let repo = Repo::new("land-conflict");
    let d = Daemon::start("land-conflict");
    let mut c = watcher(&d);
    let t = thread(&mut c, &repo, 2, None);
    // main moved on, with its own CHANGELOG.md and CHANGELOG-1.md.
    std::fs::write(repo.0.join("CHANGELOG.md"), "# Another history\n").unwrap();
    std::fs::write(repo.0.join("CHANGELOG-1.md"), "# Another one\n").unwrap();
    commit_all(&repo.0, "main wrote its own");
    let before = (branches(&repo.0), git(&repo.0, &["status", "--porcelain=v2", "--branch"]), std::fs::read(repo.0.join(".git/index")).unwrap());
    let row = land_row(&mut c, &t.id).unwrap();
    assert_eq!(row.conflicts, vec!["CHANGELOG-1.md".to_owned(), "CHANGELOG.md".to_owned()]);
    assert_eq!(row.conflict_words().as_deref(), Some("Conflicts in 2 files"));
    for how in [LandHow::Merge, LandHow::Squash] {
        let Reply::Error { code: ErrorCode::Refused, message } = land(&mut c, &t.id, how, true) else { panic!("expected a refusal") };
        assert!(message.starts_with("Conflicts in 2 files: CHANGELOG-1.md, CHANGELOG.md"), "{message}");
    }
    let after = (branches(&repo.0), git(&repo.0, &["status", "--porcelain=v2", "--branch"]), std::fs::read(repo.0.join(".git/index")).unwrap());
    assert_eq!(before, after, "no branch, file or index changed");
}

#[test]
fn a_base_checked_out_nowhere_moves_by_plumbing_and_the_checkout_is_not_touched() {
    let repo = Repo::new("land-plumbing");
    git(&repo.0, &["branch", "side"]);
    git(&repo.0, &["switch", "-q", "side"]);
    let d = Daemon::start("land-plumbing");
    let mut c = watcher(&d);
    let first = git(&repo.0, &["rev-parse", "main"]);
    let t = thread(&mut c, &repo, 2, Some("main"));
    let row = land_row(&mut c, &t.id).unwrap();
    assert_eq!(row.base, "main");
    let checkout = (git(&repo.0, &["rev-parse", "HEAD"]), git(&repo.0, &["status", "--porcelain=v2", "--branch"]), std::fs::read(repo.0.join(".git/index")).unwrap());
    assert_eq!(land(&mut c, &t.id, LandHow::Squash, true), Reply::Ok);
    assert_eq!(git(&repo.0, &["rev-list", "--count", &format!("{first}..main")]), "1");
    assert_eq!(git(&repo.0, &["rev-parse", "main~1"]), first);
    assert_eq!(git(&repo.0, &["diff", "--stat", &first, "main"]), git(&repo.0, &["diff", "--stat", &first, &row.branch]));
    assert_eq!(checkout, (git(&repo.0, &["rev-parse", "HEAD"]), git(&repo.0, &["status", "--porcelain=v2", "--branch"]), std::fs::read(repo.0.join(".git/index")).unwrap()), "the person's checkout (on side) did not change");
    assert!(!repo.0.join("CHANGELOG.md").exists(), "no file was written into it");
}

#[test]
fn a_checkout_with_uncommitted_changes_blocks_landing_into_it() {
    let repo = Repo::new("land-dirty");
    let d = Daemon::start("land-dirty");
    let mut c = watcher(&d);
    let first = git(&repo.0, &["rev-parse", "main"]);
    let t = thread(&mut c, &repo, 1, None);
    std::fs::write(repo.0.join("README.md"), "# Acme\nMy own words.\n").unwrap();
    let row = land_row(&mut c, &t.id).unwrap();
    assert!(row.why.as_deref().is_some_and(|w| w.starts_with("main has changes that are not committed")), "{row:?}");
    let Reply::Error { code: ErrorCode::Refused, message } = land(&mut c, &t.id, LandHow::Merge, true) else { panic!("expected a refusal") };
    assert!(message.contains("not committed"), "{message}");
    assert_eq!(git(&repo.0, &["rev-parse", "main"]), first);
    assert_eq!(std::fs::read_to_string(repo.0.join("README.md")).unwrap(), "# Acme\nMy own words.\n");
}

// ---- The landing line and its Undo (core loop, deep slice 3) --------------------------------------------------------------------

fn landed_part(c: &mut Client, task: &TaskId) -> Part {
    match c.request(Request::GetTranscript { task: task.clone() }).unwrap() {
        Reply::Transcript { transcript } => transcript.parts.into_iter().rev().find(|p| matches!(p.body, PartBody::Landed { .. })).expect("a landing line"),
        r => panic!("transcript: {r:?}"),
    }
}

fn landed_state(p: &Part) -> LandedState {
    let PartBody::Landed { state, .. } = &p.body else { panic!("not a landing line") };
    state.clone()
}

fn landed_now(c: &mut Client, task: &TaskId) -> Vec<LandedNow> {
    match c.request(Request::GetLanded { task: task.clone() }).unwrap() {
        Reply::Landings { items } => items,
        r => panic!("landings: {r:?}"),
    }
}

fn undo_land(c: &mut Client, task: &TaskId, part: &PartId, kind: LandUndoKind, confirmed: bool) -> Reply {
    c.request(Request::UndoLand { task: task.clone(), part: part.clone(), kind, confirmed }).unwrap()
}

fn overview(c: &mut Client, task: &TaskId) -> Overview {
    match c.request(Request::GetOverview { task: task.clone() }).unwrap() {
        Reply::Overview { overview } => overview,
        r => panic!("overview: {r:?}"),
    }
}

fn refusal(r: Reply) -> String {
    match r {
        Reply::Error { code: ErrorCode::Refused, message } => message,
        r => panic!("expected a refusal, got {r:?}"),
    }
}

#[test]
fn a_squash_leaves_a_line_and_undo_puts_main_back_when_it_has_not_moved() {
    let repo = Repo::new("land-undo-reset");
    let d = Daemon::start("land-undo-reset");
    let mut c = watcher(&d);
    let first = git(&repo.0, &["rev-parse", "main"]);
    let t = thread(&mut c, &repo, 2, None);
    let row = land_row(&mut c, &t.id).unwrap();
    assert!(overview(&mut c, &t.id).landed.is_none(), "nothing landed yet");
    assert_eq!(land(&mut c, &t.id, LandHow::Squash, true), Reply::Ok);
    let squashed = git(&repo.0, &["rev-parse", "main"]);
    // The thread says so, in order, with both of main's tips.
    let part = landed_part(&mut c, &t.id);
    let PartBody::Landed { how, branch, base, before, after, state } = &part.body else { unreachable!() };
    assert_eq!((*how, branch.as_str(), base.as_str(), before.as_str(), after.as_str(), state), (LandHow::Squash, row.branch.as_str(), "main", first.as_str(), squashed.as_str(), &LandedState::Landed));
    assert_eq!(land::landed_words(*how, base, after, state, before), format!("Squashed into main as {}", &squashed[..7]));
    // The Overview says "Landed in main", and the Land row is gone.
    let o = overview(&mut c, &t.id);
    assert!(o.land.is_none());
    let row_line = |c: &mut Client| match c.request(Request::GetTask { task: t.id.clone() }).unwrap() {
        Reply::Task { task } => task.latest_line,
        r => panic!("{r:?}"),
    };
    assert_eq!(row_line(&mut c), "Landed in main", "the row says what Neko did last");
    assert_eq!(o.landed, Some(LandedIn { base: "main".into(), how: LandHow::Squash, id: squashed.clone() }));
    // Main has not moved since: Undo is a reset, asked first, naming main.
    let now = landed_now(&mut c, &t.id);
    assert_eq!((now.len(), now[0].kind, now[0].why.clone()), (1, Some(LandUndoKind::Reset), None));
    let said = refusal(undo_land(&mut c, &t.id, &part.id, LandUndoKind::Reset, false));
    assert!(said.starts_with("Move main back to before this landing?"), "{said}");
    assert_eq!(git(&repo.0, &["rev-parse", "main"]), squashed, "nothing moved without the yes");
    // What the person confirmed must be what the daemon would do.
    assert!(matches!(undo_land(&mut c, &t.id, &part.id, LandUndoKind::Revert, true), Reply::Error { code: ErrorCode::Refused, .. }));
    assert_eq!(undo_land(&mut c, &t.id, &part.id, LandUndoKind::Reset, true), Reply::Ok);
    assert_eq!(git(&repo.0, &["rev-parse", "main"]), first, "main is where it was");
    assert_eq!(git(&repo.0, &["status", "--porcelain"]), "", "the checkout is clean again");
    assert!(!repo.0.join("CHANGELOG.md").exists(), "the squashed files went with it");
    assert!(branches(&repo.0).contains(&format!("refs/heads/{} ", row.branch)), "the neko/ branch is kept");
    assert_eq!(landed_state(&landed_part(&mut c, &t.id)), LandedState::Undone);
    assert_eq!(row_line(&mut c), "Undone");
    // The Land row is back, because the branch has commits main lacks again; "Landed" is not said any more.
    let o = overview(&mut c, &t.id);
    assert_eq!(o.land.map(|l| l.ahead), Some(2));
    assert!(o.landed.is_none());
    assert!(landed_now(&mut c, &t.id).is_empty(), "an undone line has nothing more to do");
}

#[test]
fn when_main_moved_since_undo_is_a_revert_after_a_confirm_and_never_a_reset() {
    let repo = Repo::new("land-undo-revert");
    let d = Daemon::start("land-undo-revert");
    let mut c = watcher(&d);
    let t = thread(&mut c, &repo, 2, None);
    assert_eq!(land(&mut c, &t.id, LandHow::Merge, true), Reply::Ok);
    let merged = git(&repo.0, &["rev-parse", "main"]);
    // The person adds a commit of their own on main.
    std::fs::write(repo.0.join("NOTES.md"), "mine\n").unwrap();
    git(&repo.0, &["add", "-A"]);
    git(&repo.0, &["-c", "user.name=Asha", "-c", "user.email=asha@example.com", "commit", "-q", "-m", "my own change"]);
    let mine = git(&repo.0, &["rev-parse", "main"]);
    let part = landed_part(&mut c, &t.id);
    let now = landed_now(&mut c, &t.id);
    assert_eq!(now[0].kind, Some(LandUndoKind::Revert));
    // A reset is refused even when asked for: the person's commit is not Neko's to drop.
    assert!(matches!(undo_land(&mut c, &t.id, &part.id, LandUndoKind::Reset, true), Reply::Error { code: ErrorCode::Refused, .. }));
    assert_eq!(git(&repo.0, &["rev-parse", "main"]), mine);
    let said = refusal(undo_land(&mut c, &t.id, &part.id, LandUndoKind::Revert, false));
    assert!(said.starts_with("Revert this landing on main?"), "{said}");
    assert_eq!(undo_land(&mut c, &t.id, &part.id, LandUndoKind::Revert, true), Reply::Ok);
    // One new commit on top; the person's commit and history are intact; the merged files are gone, theirs stays.
    assert_eq!(git(&repo.0, &["rev-parse", "main~1"]), mine);
    git(&repo.0, &["merge-base", "--is-ancestor", &merged, "main"]);
    assert!(!repo.0.join("CHANGELOG.md").exists() && repo.0.join("NOTES.md").exists());
    assert_eq!(git(&repo.0, &["status", "--porcelain"]), "");
    let PartBody::Landed { state: LandedState::Reverted { id }, .. } = landed_part(&mut c, &t.id).body else { panic!("expected reverted") };
    assert_eq!(id, git(&repo.0, &["rev-parse", "main"]));
}

#[test]
fn undo_is_refused_while_main_has_changes_that_are_not_committed() {
    let repo = Repo::new("land-undo-dirty");
    let d = Daemon::start("land-undo-dirty");
    let mut c = watcher(&d);
    let t = thread(&mut c, &repo, 1, None);
    assert_eq!(land(&mut c, &t.id, LandHow::Squash, true), Reply::Ok);
    let squashed = git(&repo.0, &["rev-parse", "main"]);
    let part = landed_part(&mut c, &t.id);
    std::fs::write(repo.0.join("README.md"), "# Acme\nMy own words.\n").unwrap();
    let now = landed_now(&mut c, &t.id);
    assert_eq!(now[0].kind, None);
    assert!(now[0].why.as_deref().is_some_and(|w| w.contains("not committed")), "{now:?}");
    assert!(matches!(undo_land(&mut c, &t.id, &part.id, LandUndoKind::Reset, true), Reply::Error { code: ErrorCode::Refused, .. }));
    assert_eq!(git(&repo.0, &["rev-parse", "main"]), squashed);
    assert_eq!(std::fs::read_to_string(repo.0.join("README.md")).unwrap(), "# Acme\nMy own words.\n");
}

#[test]
fn a_base_open_nowhere_goes_back_by_update_ref_and_the_checkout_is_not_touched() {
    let repo = Repo::new("land-undo-plumbing");
    git(&repo.0, &["branch", "side"]);
    git(&repo.0, &["switch", "-q", "side"]);
    let d = Daemon::start("land-undo-plumbing");
    let mut c = watcher(&d);
    let first = git(&repo.0, &["rev-parse", "main"]);
    let t = thread(&mut c, &repo, 1, Some("main"));
    assert_eq!(land(&mut c, &t.id, LandHow::Squash, true), Reply::Ok);
    let part = landed_part(&mut c, &t.id);
    assert_eq!(landed_now(&mut c, &t.id)[0].kind, Some(LandUndoKind::Reset));
    let checkout = (git(&repo.0, &["rev-parse", "HEAD"]), std::fs::read(repo.0.join(".git/index")).unwrap());
    assert_eq!(undo_land(&mut c, &t.id, &part.id, LandUndoKind::Reset, true), Reply::Ok);
    assert_eq!(git(&repo.0, &["rev-parse", "main"]), first);
    assert_eq!(checkout, (git(&repo.0, &["rev-parse", "HEAD"]), std::fs::read(repo.0.join(".git/index")).unwrap()));
}

#[test]
fn undoing_the_commit_is_refused_while_it_is_landed_and_allowed_once_the_landing_is_undone() {
    let repo = Repo::new("land-undo-first");
    let d = Daemon::start("land-undo-first");
    let mut c = watcher(&d);
    let t = thread(&mut c, &repo, 2, None);
    let run = match c.request(Request::GetTranscript { task: t.id.clone() }).unwrap() {
        Reply::Transcript { transcript } => transcript.runs.last().cloned().unwrap(),
        r => panic!("{r:?}"),
    };
    assert_eq!(land(&mut c, &t.id, LandHow::Squash, true), Reply::Ok);
    let before = git(&repo.0, &["rev-parse", &run.branch.clone().unwrap()]);
    let said = refusal(c.request(Request::UndoRun { task: t.id.clone(), run: run.id.clone(), anyway: false, confirmed: true }).unwrap());
    assert!(said.contains("Undo the landing first."), "{said}");
    let said = refusal(c.request(Request::RevertRun { task: t.id.clone(), run: run.id.clone(), confirmed: true }).unwrap());
    assert!(said.contains("Undo the landing first.") || said.contains("cannot"), "{said}");
    assert_eq!(git(&repo.0, &["rev-parse", &run.branch.clone().unwrap()]), before, "the branch did not move");
    // The landing's undo comes first; then the commit's own is allowed.
    let part = landed_part(&mut c, &t.id);
    assert_eq!(undo_land(&mut c, &t.id, &part.id, LandUndoKind::Reset, true), Reply::Ok);
    assert_eq!(c.request(Request::UndoRun { task: t.id.clone(), run: run.id.clone(), anyway: false, confirmed: true }).unwrap(), Reply::Ok);
    assert_ne!(git(&repo.0, &["rev-parse", &run.branch.unwrap()]), before, "now the branch moved back");
}

#[test]
fn after_landing_the_overview_says_what_is_committed() {
    let repo = Repo::new("land-overview-committed");
    let d = Daemon::start("land-overview-committed");
    let mut c = watcher(&d);
    let t = thread(&mut c, &repo, 2, None);
    assert_eq!(land(&mut c, &t.id, LandHow::Squash, true), Reply::Ok);
    let o = overview(&mut c, &t.id);
    assert!(o.land.is_none() && o.landed.is_some());
    let done = o.committed.expect("Committed on neko/…: what the landing took into main");
    assert!(done.branch.starts_with("neko/") && done.changes.files == 2, "{done:?}");
}

// ---- A real clone (core loop, deep slice 5) -------------------------------------------------------------------------------------

/// A clone of a bare "origin" that has history: main checked out in the clone, `origin/main` beside it, the person's identity set.
fn clone_of_origin(name: &str) -> Repo {
    let base = temp_dir(name).canonicalize().unwrap();
    let seed = base.join("seed");
    std::fs::create_dir_all(seed.join("scripts")).unwrap();
    git(&seed, &["init", "-q", "-b", "main"]);
    for i in 1..=6 {
        std::fs::write(seed.join("scripts").join(format!("tool{i}.sh")), format!("echo {i}\n")).unwrap();
        std::fs::write(seed.join("README.md"), format!("# Acme\nVersion {i}.\n")).unwrap();
        commit_all(&seed, &format!("Change {i}"));
    }
    // For looking at a bigger, real history by hand: NEKO_LAND_SRC names a repository to clone instead.
    if let Ok(src) = std::env::var("NEKO_LAND_SRC") {
        let r = base.join("acme-api");
        git(&base, &["clone", "-q", "--no-hardlinks", "-b", "main", &src, r.to_str().unwrap()]);
        git(&r, &["config", "user.name", "Asha"]);
        git(&r, &["config", "user.email", "asha@example.com"]);
        return Repo(r);
    }
    let origin = base.join("origin.git");
    git(&base, &["clone", "-q", "--bare", seed.to_str().unwrap(), origin.to_str().unwrap()]);
    std::fs::remove_dir_all(&seed).unwrap();
    let r = base.join("acme-api");
    git(&base, &["clone", "-q", origin.to_str().unwrap(), r.to_str().unwrap()]);
    git(&r, &["config", "user.name", "Asha"]);
    git(&r, &["config", "user.email", "asha@example.com"]);
    git(&r, &["config", "commit.gpgsign", "false"]);
    Repo(r)
}

/// A thread whose run left uncommitted changes (the fake edits files); Neko commits them on the thread's branch, as in real work.
fn committed_thread(c: &mut Client, repo: &Repo) -> Task {
    let w = match c.request(Request::AddWorkspace { folder: repo.0.to_string_lossy().into_owned() }).unwrap() {
        Reply::Workspace { workspace, .. } => workspace,
        r => panic!("add: {r:?}"),
    };
    let words = "Add multiply\n[fake:small]".to_owned();
    let task = match c.request(Request::CreateTask { crew: None, words, workspace: Some(w.id), in_folder: false, from_branch: None, choices: Default::default() }).unwrap() {
        Reply::Task { task } => task,
        r => panic!("create: {r:?}"),
    };
    wait_done(c, &task.id);
    let plan = match c.request(Request::GetCommit { task: task.id.clone() }).unwrap() {
        Reply::CommitPlan { plan: Some(p) } => p,
        r => panic!("plan: {r:?}"),
    };
    let files = plan.files.iter().map(|f| f.path.clone()).collect();
    assert_eq!(c.request(Request::Commit { task: task.id.clone(), message: "Add multiply".into(), files, branch: None }).unwrap(), Reply::Ok);
    task
}

fn landed_as_it_should_be(c: &mut Client, repo: &Repo, t: &Task, how: LandHow) {
    let first = git(&repo.0, &["rev-parse", "main"]);
    let row = land_row(c, &t.id).expect("a row before landing");
    assert!(row.ahead >= 1);
    assert_eq!(land(c, &t.id, how, true), Reply::Ok);
    let landed = git(&repo.0, &["rev-parse", "main"]);
    assert_ne!(landed, first);
    let part = landed_part(c, &t.id);
    assert_eq!(landed_state(&part), LandedState::Landed);
    let o = overview(c, &t.id);
    assert!(o.land.is_none(), "the Land row is gone after landing: {:?}", o.land);
    assert_eq!(o.landed.as_ref().map(|l| (l.base.as_str(), l.how, l.id.as_str())), Some(("main", how, landed.as_str())), "Landed in main");
    let now = landed_now(c, &t.id);
    assert_eq!((now.len(), now[0].kind, now[0].why.clone()), (1, Some(LandUndoKind::Reset), None), "Undo is on");
    // The row says what Neko did last, whatever the latest run's state was (a stopped run included).
    match c.request(Request::GetTask { task: t.id.clone() }).unwrap() {
        Reply::Task { task } => assert!(task.neko_acted && task.latest_line == "Landed in main", "{:?} {}", task.latest_line, task.neko_acted),
        r => panic!("{r:?}"),
    }
    // Undo puts main back.
    assert_eq!(undo_land(c, &t.id, &part.id, LandUndoKind::Reset, true), Reply::Ok);
    assert_eq!(git(&repo.0, &["rev-parse", "main"]), first);
}

#[test]
fn landing_on_a_real_clone_is_seen_as_landed_squash() {
    let repo = clone_of_origin("land-clone-squash");
    let d = Daemon::start("land-clone-squash");
    let mut c = watcher(&d);
    let t = committed_thread(&mut c, &repo);
    landed_as_it_should_be(&mut c, &repo, &t, LandHow::Squash);
}

#[test]
fn landing_on_a_real_clone_is_seen_as_landed_merge() {
    let repo = clone_of_origin("land-clone-merge");
    let d = Daemon::start("land-clone-merge");
    let mut c = watcher(&d);
    let t = committed_thread(&mut c, &repo);
    landed_as_it_should_be(&mut c, &repo, &t, LandHow::Merge);
}

#[test]
fn landing_on_a_real_clone_after_a_stopped_run_is_seen_as_landed() {
    let repo = clone_of_origin("land-clone-stopped");
    let d = Daemon::start("land-clone-stopped");
    let mut c = watcher(&d);
    let w = match c.request(Request::AddWorkspace { folder: repo.0.to_string_lossy().into_owned() }).unwrap() {
        Reply::Workspace { workspace, .. } => workspace,
        r => panic!("add: {r:?}"),
    };
    let words = "scripts/failed-tests.py has no tests\n[fake:small]".to_owned();
    let task = match c.request(Request::CreateTask { crew: None, words, workspace: Some(w.id), in_folder: false, from_branch: None, choices: Default::default() }).unwrap() {
        Reply::Task { task } => task,
        r => panic!("create: {r:?}"),
    };
    wait_done(&mut c, &task.id);
    assert!(matches!(c.request(Request::FollowUp { task: task.id.clone(), words: "Count [fake:slow]".into(), answering: None, mode: None }).unwrap(), Reply::Sent { .. }));
    std::thread::sleep(Duration::from_millis(800));
    c.request(Request::StopTask { task: task.id.clone() }).unwrap();
    let end = Instant::now() + T;
    loop {
        assert!(Instant::now() < end, "stop timed out");
        if let Reply::Task { task: t } = c.request(Request::GetTask { task: task.id.clone() }).unwrap()
            && t.status == TaskStatus::Stopped
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let plan = match c.request(Request::GetCommit { task: task.id.clone() }).unwrap() {
        Reply::CommitPlan { plan: Some(p) } => p,
        r => panic!("plan: {r:?}"),
    };
    let files = plan.files.iter().map(|f| f.path.clone()).collect();
    assert_eq!(c.request(Request::Commit { task: task.id.clone(), message: "Add x".into(), files, branch: None }).unwrap(), Reply::Ok);
    landed_as_it_should_be(&mut c, &repo, &task, LandHow::Squash);
}

/// Right after a landing the app asks for the Overview, the commit plan and what the landing line can do together. They used to be
/// answered one after the other on the connection, so the line said "Checking…" for as long as the Overview took (the audit's
/// "never ends"). Git reads now run on threads of their own: the landing's answer overtakes a queue of Overviews.
#[test]
fn what_a_landing_line_can_do_is_not_queued_behind_other_git_reads() {
    let repo = Repo::new("land-not-queued");
    let d = Daemon::start("land-not-queued");
    let mut c = watcher(&d);
    let t = thread(&mut c, &repo, 2, None);
    assert_eq!(land(&mut c, &t.id, LandHow::Squash, true), Reply::Ok);
    let (tx, rx) = std::sync::mpsc::channel();
    let link = neko_protocol::client::Link::open(d.port(), &d.token(), "test", move |e| {
        if let neko_protocol::client::LinkEvent::Message(ServerMessage::Reply { id, .. }) = e {
            let _ = tx.send(id);
        }
    })
    .unwrap();
    let overviews: Vec<u64> = (0..40).map(|_| link.send(Request::GetOverview { task: t.id.clone() })).collect();
    let landed = link.send(Request::GetLanded { task: t.id.clone() });
    let mut order = Vec::new();
    let end = Instant::now() + T;
    while order.len() < overviews.len() + 1 {
        assert!(Instant::now() < end, "timed out");
        if let Ok(id) = rx.recv_timeout(Duration::from_secs(1)) {
            order.push(id);
        }
    }
    let at = order.iter().position(|id| *id == landed).unwrap();
    assert!(at < overviews.len(), "the landing's answer came last, behind every Overview: {order:?}");
}
