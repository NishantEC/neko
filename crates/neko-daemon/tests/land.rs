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
    let task = match c.request(Request::CreateTask { crew: None, words, workspace: Some(w.id), in_folder: false, from_branch: from_branch.map(str::to_owned) }).unwrap() {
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
