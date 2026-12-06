//! An own copy starts ready to run (docs/knowledge/workspaces.md, "Ready to run"): ignored `node_modules` and `.env` files are cloned
//! into a new worktree with copy-on-write, nothing else is, a refused clone is skipped without a full copy, and the copy is always
//! made. All with real temporary git repositories.

#[path = "../../../tests/support/scratch.rs"]
mod scratch;

use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use neko_core::checkpoint::{self, Folder, Kind, Limits};
use neko_core::ready;
use neko_core::workplace;
use neko_protocol::{SkipWhy, TaskId};

struct Temp(PathBuf);

impl Temp {
    fn new(name: &str) -> Temp {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("neko-ready-{name}-{}-{n}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Temp(dir.canonicalize().unwrap())
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        scratch::remove(&self.0);
    }
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git").arg("-C").arg(dir).args(args).env("GIT_TERMINAL_PROMPT", "0").output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn s(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

fn task(n: u32) -> TaskId {
    TaskId(format!("task_01KAB00000000000000000{n:04}"))
}

/// "acme-web": a JS project with a workspace package, ignored `node_modules` and `.env` files, a tracked `.env.example`.
fn acme_web(t: &Temp) -> (PathBuf, PathBuf) {
    let repo = t.0.join("acme-web");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["config", "user.email", "asha@example.com"]);
    git(&repo, &["config", "user.name", "Asha"]);
    write(&repo.join(".gitignore"), "node_modules/\n.env\n.env.*\n!.env.example\n");
    write(&repo.join("package.json"), "{\"name\":\"acme-web\",\"private\":true}\n");
    write(&repo.join(".env.example"), "TOKEN=\n");
    write(&repo.join("packages/ui/package.json"), "{\"name\":\"ui\"}\n");
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "first"]);
    write(&repo.join("node_modules/tiny/index.js"), "module.exports = 7;\n");
    write(&repo.join("node_modules/tiny/package.json"), "{\"name\":\"tiny\",\"main\":\"index.js\"}\n");
    write(&repo.join(".env"), "TOKEN=example\n");
    write(&repo.join(".env.local"), "MODE=dev\n");
    write(&repo.join("packages/ui/node_modules/inner/index.js"), "module.exports = 1;\n");
    let data = t.0.join("data");
    std::fs::create_dir_all(&data).unwrap();
    (repo, data)
}

#[test]
fn ignored_node_modules_and_env_files_are_cloned_into_the_copy() {
    let t = Temp::new("cloned");
    let (repo, data) = acme_web(&t);
    let p = workplace::prepare(&data, &task(1), Some(&s(&repo)), &Default::default()).unwrap();
    let tree = Path::new(&p.workdir);
    assert_eq!(std::fs::read_to_string(tree.join("node_modules/tiny/index.js")).unwrap(), "module.exports = 7;\n");
    assert_eq!(std::fs::read_to_string(tree.join(".env")).unwrap(), "TOKEN=example\n");
    assert_eq!(std::fs::read_to_string(tree.join(".env.local")).unwrap(), "MODE=dev\n");
    // A nested workspace package's node_modules too.
    assert!(tree.join("packages/ui/node_modules/inner/index.js").is_file());
    // The clone is its own file: writing in the copy leaves the source alone.
    std::fs::write(tree.join(".env"), "TOKEN=other\n").unwrap();
    assert_eq!(std::fs::read_to_string(repo.join(".env")).unwrap(), "TOKEN=example\n");
    let r = ready::load_report(&data, &workplace::short_id(&task(1))).expect("the report is kept");
    assert_eq!((r.node_modules, r.env_files), (2, 2));
    assert_eq!(r.lines(), ["Ready to run: 2 node_modules folders and 2 .env files cloned"]);
    assert!(r.skipped.is_empty());
}

#[test]
fn a_tracked_env_is_never_cloned() {
    let t = Temp::new("tracked");
    let (repo, data) = acme_web(&t);
    // A tracked .env (force-added although ignored) comes with the checkout; it is never counted as cloned.
    write(&repo.join("packages/ui/.env"), "TRACKED=1\n");
    git(&repo, &["add", "-f", "packages/ui/.env"]);
    git(&repo, &["commit", "-q", "-m", "tracked env"]);
    let p = workplace::prepare(&data, &task(2), Some(&s(&repo)), &Default::default()).unwrap();
    let tree = Path::new(&p.workdir);
    let r = ready::load_report(&data, &workplace::short_id(&task(2))).unwrap();
    assert_eq!(r.env_files, 2, "the root .env and .env.local, not the tracked one: {r:?}");
    assert_eq!(std::fs::read_to_string(tree.join("packages/ui/.env")).unwrap(), "TRACKED=1\n");
    assert_eq!(git(tree, &["status", "--porcelain"]), "", "nothing cloned shows as a change");
}

#[test]
fn an_untracked_unignored_env_is_not_cloned() {
    let t = Temp::new("untracked");
    let (repo, data) = acme_web(&t);
    // Not ignored: `.env.staging` does not match `.env` or `!.env.*` rules once the rules change.
    write(&repo.join(".gitignore"), "node_modules/\n.env\n");
    git(&repo, &["add", ".gitignore"]);
    git(&repo, &["commit", "-q", "-m", "rules"]);
    write(&repo.join(".env.staging"), "S=1\n");
    let p = workplace::prepare(&data, &task(3), Some(&s(&repo)), &Default::default()).unwrap();
    let tree = Path::new(&p.workdir);
    assert!(!tree.join(".env.staging").exists(), "an untracked file git does not ignore stays out");
    assert!(!tree.join(".env.local").exists(), "so does .env.local, which these rules no longer ignore");
    assert!(tree.join(".env").is_file());
}

#[test]
fn a_clone_refused_for_another_disk_is_skipped_without_a_full_copy() {
    let t = Temp::new("exdev");
    let (repo, data) = acme_web(&t);
    let tree = t.0.join("tree");
    std::fs::create_dir_all(&tree).unwrap();
    std::fs::create_dir_all(tree.join("packages/ui")).unwrap();
    let copied = std::cell::Cell::new(0);
    // 18 is EXDEV, what clonefile answers across volumes.
    let r = ready::make_ready_with(&repo, &tree, &|_, _| {
        copied.set(copied.get() + 1);
        Err(io::Error::from_raw_os_error(18))
    });
    assert!(copied.get() >= 4, "every path was tried");
    assert_eq!((r.node_modules, r.env_files), (0, 0));
    assert_eq!(r.skipped.len(), 2, "one line for each kind: {r:?}");
    assert!(r.skipped.iter().all(|k| k.why == SkipWhy::OtherDisk));
    assert_eq!(r.lines(), ["node_modules not cloned (another disk)", ".env not cloned (another disk)"]);
    assert!(!tree.join("node_modules").exists() && !tree.join(".env").exists() && !tree.join("packages/ui/node_modules").exists(), "no full copy was made");
    let _ = data;
}

#[test]
fn the_copy_is_made_even_when_cloning_fails_and_a_destination_that_exists_is_left_alone() {
    let t = Temp::new("fails");
    let (repo, data) = acme_web(&t);
    // Cloning cannot work here, whatever the cause; the worktree is still made and a report names what was skipped.
    let tree = t.0.join("wt");
    git(&repo, &["worktree", "add", "-q", "-b", "neko/x", &s(&tree), "HEAD"]);
    let r = ready::make_ready_with(&repo, &tree, &|_, _| Err(io::Error::other("no")));
    assert!(tree.join("package.json").is_file());
    assert!(r.skipped.iter().all(|k| k.why == SkipWhy::Failed));
    assert!(!tree.join("node_modules").exists());
    // A destination that exists is left alone.
    write(&tree.join(".env"), "MINE=1\n");
    let r = ready::make_ready(&repo, &tree);
    assert_eq!(std::fs::read_to_string(tree.join(".env")).unwrap(), "MINE=1\n");
    assert_eq!(r.env_files, 1, "only .env.local was cloned: {r:?}");
    let _ = data;
}

#[test]
fn nothing_to_clone_says_nothing() {
    let t = Temp::new("nothing");
    let repo = t.0.join("acme-api");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["config", "user.email", "asha@example.com"]);
    git(&repo, &["config", "user.name", "Asha"]);
    write(&repo.join("README.md"), "Acme\n");
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "first"]);
    let data = t.0.join("data");
    let p = workplace::prepare(&data, &task(4), Some(&s(&repo)), &Default::default()).unwrap();
    assert!(Path::new(&p.workdir).is_dir());
    assert!(ready::load_report(&data, &workplace::short_id(&task(4))).is_none());
}

#[test]
fn checkpoints_never_hold_cloned_files_and_removing_the_task_removes_them() {
    let t = Temp::new("checkpoint");
    let (repo, data) = acme_web(&t);
    let id = task(5);
    let p = workplace::prepare(&data, &id, Some(&s(&repo)), &Default::default()).unwrap();
    let tree = PathBuf::from(&p.workdir);
    assert!(tree.join("node_modules/tiny/index.js").is_file());
    write(&tree.join("src/app.js"), "console.log(1)\n");
    let f = Folder { kind: Kind::Repo, work: tree.clone(), shadow: None };
    let snap = checkpoint::take(&f, &checkpoint::tmp_dir(&data), "test", &Limits::default()).unwrap();
    let listed = git(&tree, &["ls-tree", "-r", "--name-only", &snap.tree]);
    assert!(listed.contains("src/app.js"));
    assert!(!listed.contains("node_modules") && !listed.contains(".env.local") && !listed.lines().any(|l| l == ".env"), "{listed}");
    // The thread's changes (Commit… reads the same ignore rules): only the new file.
    assert_eq!(git(&tree, &["status", "--porcelain", "--untracked-files=all"]), "?? src/app.js");
    // Remove: the worktree goes (after the file is committed), the clones with it, the report too.
    git(&tree, &["add", "src/app.js"]);
    git(&tree, &["commit", "-q", "-m", "work"]);
    workplace::remove_place(&data, &id, &p).unwrap();
    assert!(!tree.exists(), "the clones went with the worktree");
    assert!(ready::load_report(&data, &workplace::short_id(&id)).is_none());
    assert!(repo.join("node_modules/tiny/index.js").is_file(), "the source is untouched");
}

#[test]
fn a_kittens_own_copy_is_made_ready_too() {
    let t = Temp::new("kitten");
    let (repo, data) = acme_web(&t);
    let base = git(&repo, &["rev-parse", "HEAD"]);
    let p = workplace::prepare_copy(&data, &task(6), "neko/abcd-1", &repo, &base, None).unwrap();
    assert!(Path::new(&p.workdir).join("node_modules/tiny/index.js").is_file());
    assert!(Path::new(&p.workdir).join(".env").is_file());
    assert!(ready::load_report(&data, &workplace::short_id(&task(6))).is_some());
}

/// Not a check: `NEKO_TIMING_REPO=/path/to/repo cargo test -p neko-core --test ready -- --ignored --nocapture timing` prints the
/// median of 5 for a bare `git worktree add` and for `workplace::prepare` (which also clones).
#[test]
#[ignore]
fn timing_of_a_new_copy() {
    let Ok(repo) = std::env::var("NEKO_TIMING_REPO") else { return };
    let repo = PathBuf::from(repo);
    let t = Temp::new("timing");
    let median = |mut v: Vec<u128>| {
        v.sort_unstable();
        v[v.len() / 2]
    };
    let mut bare = Vec::new();
    let mut with_clone = Vec::new();
    for n in 0..5u32 {
        let tree = t.0.join(format!("bare{n}"));
        let began = std::time::Instant::now();
        git(&repo, &["worktree", "add", "-q", "-b", &format!("timing-bare-{n}"), &s(&tree), "HEAD"]);
        bare.push(began.elapsed().as_micros());
        let id = task(100 + n);
        let began = std::time::Instant::now();
        workplace::prepare(&t.0.join("data"), &id, Some(&s(&repo)), &Default::default()).unwrap();
        with_clone.push(began.elapsed().as_micros());
    }
    println!("TIMING bare git worktree add: median {} ms of {:?}", median(bare.clone()) as f64 / 1000.0, bare);
    println!("TIMING prepare (add + clone): median {} ms of {:?}", median(with_clone.clone()) as f64 / 1000.0, with_clone);
    for n in 0..5u32 {
        git(&repo, &["worktree", "remove", "--force", &s(&t.0.join(format!("bare{n}")))]);
        git(&repo, &["branch", "-D", &format!("timing-bare-{n}")]);
        git(&repo, &["worktree", "remove", "--force", &s(&workplace::worktree_root(&t.0.join("data"), &task(100 + n)))]);
        git(&repo, &["branch", "-D", &format!("neko/{}", workplace::short_id(&task(100 + n)))]);
    }
}
