//! Neko commits itself through the real daemon, with the fake CLI editing files in real temporary repositories (docs/knowledge/commit.md):
//! the plan (files, generated ones left out, the suggested message), exactly the chosen files committed with the person's identity, a
//! failing hook shown plainly, a branch that is not Neko's own named first, and Undo of the commit agreeing with the run before it.

mod support;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use neko_protocol::client::Client;
use neko_protocol::undo::{self, Action};
use neko_protocol::*;
use support::*;

const T: Duration = Duration::from_secs(60);

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git").arg("-C").arg(dir).args(args).env("GIT_TERMINAL_PROMPT", "0").env("GIT_OPTIONAL_LOCKS", "0").output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

/// A repository on `main` with one commit and the person's identity in its own config.
struct Repo(PathBuf);

impl Repo {
    fn new(name: &str) -> Repo {
        let r = temp_dir(name).canonicalize().unwrap().join("acme-calc");
        std::fs::create_dir_all(&r).unwrap();
        git(&r, &["init", "-q", "-b", "main"]);
        git(&r, &["config", "user.name", "Asha"]);
        git(&r, &["config", "user.email", "asha@example.com"]);
        git(&r, &["config", "commit.gpgsign", "false"]);
        std::fs::write(r.join("README.md"), "# Acme\nA small project.\n").unwrap();
        git(&r, &["add", "-A"]);
        git(&r, &["commit", "-q", "-m", "first"]);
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

fn thread(c: &mut Client, repo: &Repo, words: &str, in_folder: bool) -> Task {
    let w = match c.request(Request::AddWorkspace { folder: repo.0.to_string_lossy().into_owned() }).unwrap() {
        Reply::Workspace { workspace, .. } => workspace,
        r => panic!("add: {r:?}"),
    };
    let task = match c.request(Request::CreateTask { crew: None, words: words.into(), workspace: Some(w.id), in_folder, from_branch: None, choices: Default::default() }).unwrap() {
        Reply::Task { task } => task,
        r => panic!("create: {r:?}"),
    };
    wait_done(c, &task.id);
    task
}

fn runs(c: &mut Client, task: &TaskId) -> Vec<Run> {
    match c.request(Request::GetTranscript { task: task.clone() }).unwrap() {
        Reply::Transcript { transcript } => transcript.runs,
        r => panic!("transcript: {r:?}"),
    }
}

fn plan(c: &mut Client, task: &TaskId) -> Option<CommitPlan> {
    match c.request(Request::GetCommit { task: task.clone() }).unwrap() {
        Reply::CommitPlan { plan } => plan,
        r => panic!("plan: {r:?}"),
    }
}

fn commit(c: &mut Client, task: &TaskId, message: &str, files: &[&str], branch: Option<&str>) -> Reply {
    c.request(Request::Commit { task: task.clone(), message: message.into(), files: files.iter().map(|f| (*f).to_owned()).collect(), branch: branch.map(str::to_owned) }).unwrap()
}

fn refusal(r: Reply) -> String {
    match r {
        Reply::Error { code: ErrorCode::Refused, message } => message,
        r => panic!("expected a refusal, got {r:?}"),
    }
}

#[test]
fn the_plan_lists_the_files_without_the_generated_ones_and_suggests_the_threads_title() {
    let repo = Repo::new("commit-plan");
    let d = Daemon::start("commit-plan");
    let mut c = watcher(&d);
    let t = thread(&mut c, &repo, "Add multiply\n[fake:pycache]", false);
    let p = plan(&mut c, &t.id).expect("the run left changes that are not committed");
    assert!(p.own && p.branch.starts_with("neko/"), "{p:?}");
    assert_eq!(p.message, "Add multiply");
    let mut paths: Vec<&str> = p.files.iter().map(|f| f.path.as_str()).collect();
    paths.sort();
    assert_eq!(paths, ["calc.py", "logo.png", "test_calc.py"]);
    assert_eq!(p.generated, 2, "__pycache__ stays out, as Changes counts it");
    assert!(p.why.is_none());
}

#[test]
fn commit_adds_exactly_the_files_chosen_with_the_persons_identity_and_is_a_line_with_its_own_undo() {
    let repo = Repo::new("commit-files");
    let d = Daemon::start("commit-files");
    let mut c = watcher(&d);
    let t = thread(&mut c, &repo, "Add multiply\n[fake:pycache]", false);
    let tree = PathBuf::from(&runs(&mut c, &t.id)[0].workdir);
    let before = git(&tree, &["rev-parse", "HEAD"]);
    // An empty message and a file that is not waiting are refused, and nothing is committed.
    assert!(refusal(commit(&mut c, &t.id, "  ", &["calc.py"], None)).contains("Write a message"));
    assert!(refusal(commit(&mut c, &t.id, "Add multiply", &["nope.py"], None)).contains("nope.py is not one of the files"));
    assert!(refusal(commit(&mut c, &t.id, "Add multiply", &["__pycache__/calc.cpython-312.pyc"], None)).contains("is not one of the files"), "a generated file is never offered, so it is never committed");
    assert_eq!(git(&tree, &["rev-parse", "HEAD"]), before);
    let row_line = |c: &mut Client| match c.request(Request::GetTask { task: t.id.clone() }).unwrap() {
        Reply::Task { task } => task.latest_line,
        r => panic!("{r:?}"),
    };
    assert!(!row_line(&mut c).starts_with("Committed"), "nothing committed yet");
    // Two of the three files, with a message the person edited.
    assert_eq!(commit(&mut c, &t.id, "Add multiply and its test", &["calc.py", "test_calc.py"], None), Reply::Ok);
    let after = git(&tree, &["rev-parse", "HEAD"]);
    assert_eq!(row_line(&mut c), format!("Committed {}", &after[..7]), "the row says what Neko did last");
    assert_eq!(git(&tree, &["rev-parse", "HEAD~1"]), before, "one new commit on the thread's branch");
    let mut held: Vec<String> = git(&tree, &["show", "--name-only", "--format=", "HEAD"]).lines().map(str::to_owned).collect();
    held.sort();
    assert_eq!(held, ["calc.py", "test_calc.py"], "exactly the chosen files");
    assert_eq!(git(&tree, &["log", "-1", "--format=%an <%ae>|%s"]), "Asha <asha@example.com>|Add multiply and its test");
    assert!(git(&tree, &["status", "--porcelain", "--untracked-files=all"]).contains("logo.png"), "the file left out is still waiting");
    // The commit is a run of its own, newest, with the card line's facts.
    let all = runs(&mut c, &t.id);
    assert_eq!(all.len(), 2);
    let run = &all[1];
    assert_eq!((run.runtime.as_str(), run.status), ("neko", RunStatus::Done));
    let u = run.undo.as_ref().unwrap();
    assert_eq!((u.state, u.committed, u.commits), (UndoState::Applied, true, 1));
    assert_eq!(u.head.as_ref().map(|h| h.subject.as_str()), Some("Add multiply and its test"));
    assert!(after.starts_with(&u.head.as_ref().unwrap().id));
    // Every Undo agrees: the first run waits for the commit, the commit's own is the one to press.
    let o = undo::offers(&all);
    assert_eq!(o[0].action, Some((Action::Undo, false)));
    assert_eq!(o[1].action, Some((Action::Undo, true)));
    // Undo asks first, then moves the branch back and the files stay.
    assert!(refusal(c.request(Request::UndoRun { task: t.id.clone(), run: run.id.clone(), anyway: false, confirmed: false }).unwrap()).starts_with("Undo this run's 1 commit?"));
    assert_eq!(git(&tree, &["rev-parse", "HEAD"]), after);
    assert_eq!(c.request(Request::UndoRun { task: t.id.clone(), run: run.id.clone(), anyway: false, confirmed: true }).unwrap(), Reply::Ok);
    assert_eq!(git(&tree, &["rev-parse", "HEAD"]), before, "the branch is back");
    assert_eq!(row_line(&mut c), "Undone");
    assert!(tree.join("calc.py").exists(), "the files stay");
    assert_eq!(plan(&mut c, &t.id).map(|p| p.files.len()), Some(3), "waiting to be committed again");
    let o = undo::offers(&runs(&mut c, &t.id));
    assert_eq!(o[1].action, Some((Action::Redo, true)), "the commit can be redone");
    assert_eq!(o[0].action, Some((Action::Undo, true)), "with the commit taken back, the first run is the newest that stands");
}

#[test]
fn a_failing_pre_commit_hook_is_shown_plainly_and_nothing_is_recorded() {
    let repo = Repo::new("commit-hook");
    let d = Daemon::start("commit-hook");
    let mut c = watcher(&d);
    let hooks = repo.0.join(".git/hooks");
    std::fs::create_dir_all(&hooks).unwrap();
    let hook = hooks.join("pre-commit");
    std::fs::write(&hook, "#!/bin/sh\necho 'lint: calc.py has no docstring' >&2\nexit 1\n").unwrap();
    git(&repo.0, &["config", "core.hooksPath", hooks.to_str().unwrap()]);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let t = thread(&mut c, &repo, "Add multiply\n[fake:small]", false);
    let tree = PathBuf::from(&runs(&mut c, &t.id)[0].workdir);
    let before = git(&tree, &["rev-parse", "HEAD"]);
    let said = refusal(commit(&mut c, &t.id, "Add multiply", &["README.md", "calc.py"], None));
    assert!(said.contains("lint: calc.py has no docstring"), "the hook's own words: {said}");
    assert!(said.contains("Nothing was committed"), "{said}");
    assert_eq!(git(&tree, &["rev-parse", "HEAD"]), before, "never --no-verify");
    assert_eq!(runs(&mut c, &t.id).len(), 1, "no run was recorded");
    assert!(plan(&mut c, &t.id).is_some(), "the files are still waiting");
    // Once the hook passes, the same press commits.
    std::fs::write(&hook, "#!/bin/sh\nexit 0\n").unwrap();
    assert_eq!(commit(&mut c, &t.id, "Add multiply", &["README.md", "calc.py"], None), Reply::Ok);
    assert_ne!(git(&tree, &["rev-parse", "HEAD"]), before);
    assert_eq!(runs(&mut c, &t.id).len(), 2);
}

#[test]
fn on_the_persons_own_branch_a_commit_needs_that_branch_named() {
    let repo = Repo::new("commit-own-branch");
    let d = Daemon::start("commit-own-branch");
    let mut c = watcher(&d);
    let t = thread(&mut c, &repo, "Add multiply\n[fake:small]", true);
    let p = plan(&mut c, &t.id).expect("the folder has changes");
    assert!(!p.own);
    assert_eq!(p.branch, "main");
    let before = git(&repo.0, &["rev-parse", "main"]);
    let said = refusal(commit(&mut c, &t.id, "Add multiply", &["README.md", "calc.py"], None));
    assert!(said.starts_with("Commit on main?"), "{said}");
    assert!(refusal(commit(&mut c, &t.id, "Add multiply", &["README.md", "calc.py"], Some("develop"))).starts_with("Commit on main?"), "naming another branch is no yes");
    assert_eq!(git(&repo.0, &["rev-parse", "main"]), before, "main did not move");
    assert_eq!(commit(&mut c, &t.id, "Add multiply", &["README.md", "calc.py"], Some("main")), Reply::Ok);
    assert_eq!(git(&repo.0, &["rev-parse", "main~1"]), before);
    // On a branch that is not Neko's own, Undo is Revert, never a reset.
    let all = runs(&mut c, &t.id);
    assert_eq!(undo::offers(&all)[1].action, Some((Action::Revert, true)));
}

#[test]
fn nothing_to_commit_means_no_plan() {
    let repo = Repo::new("commit-none");
    let d = Daemon::start("commit-none");
    let mut c = watcher(&d);
    let t = thread(&mut c, &repo, "Just answer [fake:plain]", false);
    assert_eq!(plan(&mut c, &t.id), None);
    assert!(refusal(commit(&mut c, &t.id, "Nothing", &["README.md"], None)).contains("nothing to commit"));
}

#[test]
fn a_copy_starts_ready_to_run_and_the_clones_never_reach_commit_or_the_changes() {
    let repo = Repo::new("commit-ready");
    std::fs::write(repo.0.join(".gitignore"), "node_modules/\n.env\n").unwrap();
    git(&repo.0, &["add", "-A"]);
    git(&repo.0, &["commit", "-q", "-m", "ignore"]);
    std::fs::create_dir_all(repo.0.join("node_modules/tiny")).unwrap();
    std::fs::write(repo.0.join("node_modules/tiny/index.js"), "module.exports = 7;\n").unwrap();
    std::fs::write(repo.0.join(".env"), "TOKEN=example\n").unwrap();
    let d = Daemon::start("commit-ready");
    let mut c = watcher(&d);
    let t = thread(&mut c, &repo, "Add multiply\n[fake:pycache]", false);
    let tree = PathBuf::from(&runs(&mut c, &t.id)[0].workdir);
    assert!(tree.join("node_modules/tiny/index.js").is_file() && tree.join(".env").is_file(), "the copy was made ready");
    let Reply::Overview { overview } = c.request(Request::GetOverview { task: t.id.clone() }).unwrap() else { panic!("no overview") };
    assert_eq!(overview.ready.expect("the Overview says what was cloned").lines(), ["Ready to run: node_modules and 1 .env file cloned"]);
    let mut shown: Vec<&str> = overview.uncommitted_files.iter().map(|f| f.path.as_str()).collect();
    shown.sort();
    assert!(shown.iter().all(|p| !p.contains("node_modules") && !p.starts_with(".env")), "no cloned file among the changes: {shown:?}");
    assert!(shown.contains(&"calc.py"));
    let p = plan(&mut c, &t.id).unwrap();
    assert!(p.files.iter().all(|f| !f.path.contains("node_modules") && !f.path.starts_with(".env")), "{p:?}");
    assert_eq!(commit(&mut c, &t.id, "Add multiply", &["calc.py"], None), Reply::Ok);
    assert!(!git(&tree, &["ls-files"]).contains("node_modules"), "nothing cloned was committed");
}
