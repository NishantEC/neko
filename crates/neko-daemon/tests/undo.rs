//! Undo through the real daemon, with the fake CLI as `claude` editing real files (docs/knowledge/undo.md): run, review, undo,
//! redo, the follow-up that tells the agent; files changed since and "Undo anyway"; a run that committed; the size guard; a plain
//! folder through the shadow repository; housekeeping and the storage figure. Every wait has a deadline.

mod support;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use neko_protocol::client::Client;

use neko_protocol::*;
use support::*;

const T: Duration = Duration::from_secs(60);

fn watcher(d: &Daemon) -> Client {
    let mut c = d.client();
    assert!(matches!(c.request(Request::Subscribe).unwrap(), Reply::Subscribed { .. }));
    c
}

fn wait_status(c: &mut Client, task: &TaskId, want: &[TaskStatus]) {
    let end = Instant::now() + T;
    loop {
        assert!(Instant::now() < end, "timed out waiting for {task:?} to be {want:?}");
        if let Some(ServerMessage::Event { change: Change::TaskUpdated { task: t }, .. }) = c.next_event(Duration::from_millis(200)).unwrap()
            && &t.id == task
            && want.contains(&t.status)
        {
            return;
        }
    }
}

fn add(c: &mut Client, folder: &Path) -> Workspace {
    match c.request(Request::AddWorkspace { folder: folder.to_string_lossy().into_owned() }).unwrap() {
        Reply::Workspace { workspace, .. } => workspace,
        r => panic!("add: {r:?}"),
    }
}

/// Makes a task and waits for its first run to end.
fn run_task(c: &mut Client, words: &str, w: Option<&Workspace>) -> Task {
    let task = match c.request(Request::CreateTask { crew: None, words: words.into(), workspace: w.map(|w| w.id.clone()), in_folder: false, from_branch: None, choices: Default::default() }).unwrap() {
        Reply::Task { task } => task,
        r => panic!("create: {r:?}"),
    };
    wait_status(c, &task.id, &[TaskStatus::Done, TaskStatus::Failed]);
    task
}

fn transcript(c: &mut Client, task: &TaskId) -> Transcript {
    match c.request(Request::GetTranscript { task: task.clone() }).unwrap() {
        Reply::Transcript { transcript } => transcript,
        r => panic!("transcript: {r:?}"),
    }
}

fn last_run(c: &mut Client, task: &TaskId) -> Run {
    transcript(c, task).runs.pop().unwrap()
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git").arg("-C").arg(dir).args(args).env("GIT_TERMINAL_PROMPT", "0").env("GIT_OPTIONAL_LOCKS", "0").output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

fn write(dir: &Path, rel: &str, bytes: &[u8]) {
    let p = dir.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, bytes).unwrap();
}

/// The files the fake's `edit` script changes, in a fresh folder.
fn seed(dir: &Path) {
    write(dir, "README.md", b"# Acme\nA small project.\n");
    write(dir, "OLD.md", b"# Old notes\n");
    write(dir, "docs/guide.md", b"# Guide\nStart here.\n");
    write(dir, "logo.png", &[0x89, b'P', b'N', b'G', 0, 1]);
}

fn repo(dir: &Path) -> PathBuf {
    let r = dir.join("acme-api");
    std::fs::create_dir_all(&r).unwrap();
    git(&r, &["init", "-q", "-b", "main"]);
    seed(&r);
    git(&r, &["add", "."]);
    git(&r, &["-c", "user.name=Asha", "-c", "user.email=asha@example.com", "-c", "commit.gpgsign=false", "commit", "-q", "-m", "first"]);
    r.canonicalize().unwrap()
}

/// Every file under `dir` but `.git`: its bytes.
fn files(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut m = BTreeMap::new();
    fn walk(base: &Path, dir: &Path, m: &mut BTreeMap<String, Vec<u8>>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            if e.file_name() == ".git" {
                continue;
            }
            if e.path().is_dir() {
                walk(base, &e.path(), m);
            } else {
                m.insert(e.path().strip_prefix(base).unwrap().to_string_lossy().into_owned(), std::fs::read(e.path()).unwrap());
            }
        }
    }
    walk(dir, dir, &mut m);
    m
}

/// What of the person's repository a run, a checkpoint, an undo and a redo must not change (the task's own `neko/` branch aside).
fn person(r: &Path) -> (Vec<u8>, String, String, String) {
    let refs = git(r, &["for-each-ref", "refs/heads", "refs/stash", "refs/tags", "refs/remotes"]).lines().filter(|l| !l.contains("refs/heads/neko/")).collect::<Vec<_>>().join("\n");
    (std::fs::read(r.join(".git/index")).unwrap(), git(r, &["status", "--porcelain=v2", "--branch", "--untracked-files=all"]), refs, git(r, &["stash", "list"]))
}

struct Outside(PathBuf);

impl Drop for Outside {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn undo(c: &mut Client, task: &TaskId, run: &RunId, anyway: bool) -> Reply {
    c.request(Request::UndoRun { task: task.clone(), run: run.clone(), anyway, confirmed: false }).unwrap()
}

fn redo(c: &mut Client, task: &TaskId, run: &RunId, anyway: bool) -> Reply {
    c.request(Request::RedoRun { task: task.clone(), run: run.clone(), anyway }).unwrap()
}

#[test]
fn run_review_undo_redo_and_the_agent_is_told() {
    let outside = Outside(temp_dir("undo-e2e-outside").canonicalize().unwrap());
    let r = repo(&outside.0);
    let d = Daemon::start("undo-e2e");
    let mut c = watcher(&d);
    let w = add(&mut c, &r);
    let theirs = person(&r);
    let task = run_task(&mut c, "Tidy the project [fake:edit]", Some(&w));
    let run = last_run(&mut c, &task.id);
    let tree = PathBuf::from(&run.workdir);
    let u = run.undo.clone().expect("the run has its undo");
    assert_eq!(u.state, UndoState::Applied);
    assert_eq!(u.changes.map(|c| c.files), Some(5), "{u:?}");
    assert!(!u.committed);
    let refs = git(&r, &["for-each-ref", "--format=%(refname)", "refs/neko/"]);
    assert_eq!(refs.lines().count(), 2, "a start and an end checkpoint: {refs}");
    assert!(refs.contains(&format!("refs/neko/checkpoints/{}/{}/start", task.id.0, run.id.0)));

    // Review: exactly the run's change.
    let Reply::Diff { diff } = c.request(Request::GetDiff { task: task.id.clone(), run: Some(run.id.clone()), source: DiffSource::Run }).unwrap() else { panic!("no diff") };
    let by = |p: &str| diff.files.iter().find(|f| f.path == p).unwrap_or_else(|| panic!("{p} in {:?}", diff.files)).clone();
    assert_eq!(by("README.md").status, FileStatus::Modified);
    assert_eq!((by("README.md").added, by("README.md").removed), (1, 1));
    assert_eq!(by("src/retry/mod.rs").status, FileStatus::Added);
    assert_eq!(by("OLD.md").status, FileStatus::Deleted);
    assert_eq!(by("docs/start.md").old_path.as_deref(), Some("docs/guide.md"));
    assert!(by("logo.png").binary);
    assert_eq!((by("logo.png").old_size, by("logo.png").new_size), (Some(6), Some(8)));
    let Reply::DiffFile { file } = c.request(Request::GetDiffFile { task: task.id.clone(), run: Some(run.id.clone()), path: "README.md".into(), full: false, source: DiffSource::Run }).unwrap() else { panic!("no file") };
    assert_eq!(file.lines, vec!["@@ -1,2 +1,2 @@", " # Acme", "-A small project.", "+A tidy project."]);
    let Reply::Diff { diff: all } = c.request(Request::GetDiff { task: task.id.clone(), run: None, source: DiffSource::Thread }).unwrap() else { panic!("no diff") };
    assert_eq!(all.files, diff.files, "one run: all changes are its changes");
    assert_eq!((all.source, diff.source), (DiffSource::Thread, DiffSource::Run));
    // The right pane's other sources: the folder now against its branch's newest commit (the run committed nothing, so it is the
    // run's own change), and the thread's overview in one reply.
    let Reply::Diff { diff: loose } = c.request(Request::GetDiff { task: task.id.clone(), run: None, source: DiffSource::Uncommitted }).unwrap() else { panic!("no uncommitted diff") };
    assert_eq!(loose.source, DiffSource::Uncommitted);
    let paths = |d: &DiffSummary| d.files.iter().map(|f| f.path.clone()).collect::<std::collections::BTreeSet<_>>();
    assert_eq!(paths(&loose), paths(&diff), "uncommitted: what the run left in its worktree");
    let Reply::DiffFile { file: loose_file } =
        c.request(Request::GetDiffFile { task: task.id.clone(), run: None, path: "README.md".into(), full: false, source: DiffSource::Uncommitted }).unwrap()
    else {
        panic!("no uncommitted file")
    };
    assert_eq!(loose_file.lines, vec!["@@ -1,2 +1,2 @@", " # Acme", "-A small project.", "+A tidy project."]);
    let Reply::Overview { overview } = c.request(Request::GetOverview { task: task.id.clone() }).unwrap() else { panic!("no overview") };
    assert_eq!(overview.folder.as_deref(), Some(run.workdir.as_str()));
    assert_eq!(overview.branch, run.branch);
    assert_eq!(overview.changes.as_ref().map(|c| c.files.len()), Some(5), "{overview:?}");
    assert_eq!(overview.uncommitted.map(|c| c.files), Some(5));

    // Undo: the files as they were before the run; nothing of the person's moved.
    let changed = files(&tree);
    assert_eq!(undo(&mut c, &task.id, &run.id, false), Reply::Ok);
    assert_eq!(files(&tree), files(&r), "the worktree is as the run found it");
    assert_eq!(last_run(&mut c, &task.id).undo.unwrap().state, UndoState::Undone);
    assert_eq!(person(&r), theirs, "the person's checkout, index, branches and stash are untouched");
    assert_eq!(git(&tree, &["rev-parse", "--abbrev-ref", "HEAD"]), format!("neko/{}", &task.id.0[task.id.0.len() - 8..].to_lowercase()));

    // Redo, and undo again.
    assert_eq!(redo(&mut c, &task.id, &run.id, false), Reply::Ok);
    assert_eq!(files(&tree), changed, "redo puts the run's changes back exactly");
    assert_eq!(undo(&mut c, &task.id, &run.id, false), Reply::Ok);

    // The follow-up tells the agent, and the undone run can no longer be redone.
    assert!(matches!(c.request(Request::FollowUp { task: task.id.clone(), words: "Carry on".into(), answering: None, mode: None }).unwrap(), Reply::Sent { .. }));
    // Events of the thread's last changes (the row line "Undone", `undo::note_line`) are still queued and say Done: wait for the new run
    // first, then for its end.
    wait_status(&mut c, &task.id, &[TaskStatus::Working]);
    wait_status(&mut c, &task.id, &[TaskStatus::Done, TaskStatus::Failed]);
    let t = transcript(&mut c, &task.id);
    let said: Vec<&str> = t.parts.iter().filter_map(|p| if let PartBody::Agent { text, .. } = &p.body { Some(text.as_str()) } else { None }).collect();
    let heard = said.last().unwrap();
    assert!(heard.contains("the person undid the changes of your last run") && heard.ends_with("Carry on"), "the agent heard: {heard}");
    assert!(t.parts.iter().any(|p| matches!(&p.body, PartBody::Person { text } if text == "Carry on")), "the person's words are stored as they typed them");
    assert!(t.parts.iter().any(|p| matches!(&p.body, PartBody::Notice { text, .. } if text.contains("can no longer be redone"))));
    // The follow-up changed nothing, so the worktree was as it began and was tidied away, its checkpoints with it.
    assert_eq!(t.runs[0].undo.as_ref().unwrap().state, UndoState::Removed);
    assert_eq!(t.runs[1].undo.as_ref().unwrap().state, UndoState::Removed);
    assert!(matches!(redo(&mut c, &task.id, &run.id, false), Reply::Error { code: ErrorCode::Refused, .. }));
    assert_eq!(person(&r), theirs);
}

#[test]
fn files_changed_since_are_named_and_undo_anyway_keeps_them_first() {
    let outside = Outside(temp_dir("undo-since-outside").canonicalize().unwrap());
    let r = repo(&outside.0);
    let d = Daemon::start("undo-since");
    let mut c = watcher(&d);
    let w = add(&mut c, &r);
    let task = run_task(&mut c, "Tidy the project [fake:edit]", Some(&w));
    let run = last_run(&mut c, &task.id);
    let tree = PathBuf::from(&run.workdir);
    // The person edits after the run.
    write(&tree, "README.md", b"# Acme\nMy own words.\n");
    write(&tree, "mine.txt", b"mine\n");
    let held = files(&tree);
    let Reply::ChangedSince { files: mut differ } = undo(&mut c, &task.id, &run.id, false) else { panic!("expected changed_since") };
    differ.sort();
    assert_eq!(differ, vec!["README.md".to_owned(), "mine.txt".to_owned()]);
    assert_eq!(files(&tree), held, "nothing was overwritten");
    assert_eq!(last_run(&mut c, &task.id).undo.unwrap().state, UndoState::Applied);
    // Undo anyway: the folder as it was is kept first, then the run is undone.
    assert_eq!(undo(&mut c, &task.id, &run.id, true), Reply::Ok);
    assert_eq!(files(&tree), files(&r), "undone over the person's edits");
    assert!(git(&r, &["for-each-ref", "--format=%(refname)", "refs/neko/"]).contains("before_undo-1"), "the state before was kept");
    // Redo brings back exactly what was there before the undo, the person's edits too.
    assert_eq!(redo(&mut c, &task.id, &run.id, false), Reply::Ok);
    assert_eq!(files(&tree), held);
}

fn undo_confirmed(c: &mut Client, task: &TaskId, run: &RunId) -> Reply {
    c.request(Request::UndoRun { task: task.clone(), run: run.clone(), anyway: false, confirmed: true }).unwrap()
}

#[test]
fn a_run_that_committed_twice_on_the_threads_own_branch_is_undone_after_a_question_and_redone() {
    let outside = Outside(temp_dir("undo-commit-outside").canonicalize().unwrap());
    let r = repo(&outside.0);
    let d = Daemon::start("undo-commit");
    let mut c = watcher(&d);
    let w = add(&mut c, &r);
    let before = person(&r);
    let task = run_task(&mut c, "Write a changelog [fake:commit:2]", Some(&w));
    let run = last_run(&mut c, &task.id);
    let u = run.undo.clone().unwrap();
    assert!((u.committed, u.commits) == (true, 2), "{u:?}");
    let tree = PathBuf::from(&run.workdir);
    let (start, end) = (git(&r, &["rev-parse", "main"]), git(&tree, &["rev-parse", "HEAD"]));
    assert_ne!(start, end);
    assert_eq!(git(&tree, &["rev-list", "--count", &format!("{start}..{end}")]), "2");
    let offer = neko_protocol::undo::offers(&transcript(&mut c, &task.id).runs).pop().unwrap();
    assert_eq!((offer.action, offer.commits), (Some((neko_protocol::undo::Action::Undo, true)), 2), "{offer:?}");
    assert!(run.branch.as_deref().is_some_and(|b| b.starts_with("neko/")));
    // Without the person's yes nothing moves, and the refusal asks the question.
    let Reply::Error { code: ErrorCode::Refused, message } = undo(&mut c, &task.id, &run.id, false) else { panic!("expected a refusal") };
    assert!(message.starts_with("Undo this run's 2 commits?"), "{message}");
    assert_eq!(git(&tree, &["rev-parse", "HEAD"]), end, "no commit moved");
    // Confirmed: the branch goes back to the run's start, the files too, and the person's own checkout is untouched.
    assert_eq!(undo_confirmed(&mut c, &task.id, &run.id), Reply::Ok);
    assert_eq!(git(&tree, &["rev-parse", "HEAD"]), start);
    assert_eq!(git(&tree, &["status", "--porcelain"]), "", "branch, index and files agree");
    assert!(!tree.join("CHANGELOG.md").exists() && !tree.join("CHANGELOG-1.md").exists());
    assert_eq!(person(&r), before, "the person's checkout, branches and stash are as they were");
    assert_eq!(git(&r, &["rev-parse", "main"]), start);
    assert_eq!(last_run(&mut c, &task.id).undo.unwrap().state, UndoState::Undone);
    // Redo puts both commits back.
    assert_eq!(redo(&mut c, &task.id, &run.id, false), Reply::Ok);
    assert_eq!(git(&tree, &["rev-parse", "HEAD"]), end);
    assert!(tree.join("CHANGELOG.md").exists() && tree.join("CHANGELOG-1.md").exists());
    assert_eq!(git(&tree, &["status", "--porcelain"]), "");
    assert_eq!(person(&r), before);
    // Its diff stays readable all along.
    let Reply::Diff { diff } = c.request(Request::GetDiff { task: task.id.clone(), run: Some(run.id.clone()), source: DiffSource::Run }).unwrap() else { panic!("no diff") };
    assert_eq!(diff.files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), vec!["CHANGELOG-1.md", "CHANGELOG.md"]);
}

#[test]
fn a_run_that_committed_on_another_branch_is_reverted_with_new_commits_never_reset() {
    let outside = Outside(temp_dir("undo-revert-outside").canonicalize().unwrap());
    let r = repo(&outside.0);
    let d = Daemon::start("undo-revert");
    let mut c = watcher(&d);
    let w = add(&mut c, &r);
    // The thread works in the person's own folder, on its own branch (main): not one of Neko's.
    let task = match c.request(Request::CreateTask { crew: None, words: "Write a changelog [fake:commit]".into(), workspace: Some(w.id.clone()), in_folder: true, from_branch: None, choices: Default::default() }).unwrap() {
        Reply::Task { task } => task,
        other => panic!("create: {other:?}"),
    };
    wait_status(&mut c, &task.id, &[TaskStatus::Done, TaskStatus::Failed]);
    let run = last_run(&mut c, &task.id);
    assert_eq!(run.branch.as_deref(), Some("main"), "{run:?}");
    let (first, end) = (git(&r, &["rev-parse", "HEAD~1"]), git(&r, &["rev-parse", "HEAD"]));
    let offer = neko_protocol::undo::offers(&transcript(&mut c, &task.id).runs).pop().unwrap();
    assert_eq!((offer.action, offer.commits, offer.branch.as_deref()), (Some((neko_protocol::undo::Action::Revert, true)), 1, Some("main")));
    // Undo is refused whatever is said: Neko never resets a branch that is not its own.
    let Reply::Error { code: ErrorCode::Refused, message } = undo_confirmed(&mut c, &task.id, &run.id) else { panic!("expected a refusal") };
    assert!(message.contains("Revert the commits instead"), "{message}");
    assert_eq!(git(&r, &["rev-parse", "HEAD"]), end);
    // Revert asks first, too.
    let Reply::Error { code: ErrorCode::Refused, message } = c.request(Request::RevertRun { task: task.id.clone(), run: run.id.clone(), confirmed: false }).unwrap() else { panic!("expected a refusal") };
    assert!(message.starts_with("Revert this run's 1 commit on main?"), "{message}");
    assert_eq!(git(&r, &["rev-parse", "HEAD"]), end);
    assert_eq!(c.request(Request::RevertRun { task: task.id.clone(), run: run.id.clone(), confirmed: true }).unwrap(), Reply::Ok);
    assert_eq!(git(&r, &["rev-list", "--count", &format!("{end}..HEAD")]), "1", "one new commit on top, nothing rewritten");
    assert_eq!(git(&r, &["rev-parse", "HEAD~1"]), end);
    assert!(!r.join("CHANGELOG.md").exists());
    assert_eq!(git(&r, &["diff", &first, "HEAD", "--stat"]), "", "the tree is the one before the run");
    assert_eq!(last_run(&mut c, &task.id).undo.unwrap().state, UndoState::Reverted);
}

#[test]
fn past_the_size_guard_there_is_no_checkpoint_and_the_run_says_why() {
    let d = Daemon::start_with(temp_dir("undo-size"), &[("NEKO_UNDO_MAX_FILES", "10")]);
    let mut c = watcher(&d);
    let task = run_task(&mut c, "Write many files [fake:many:30]", None);
    assert_eq!(transcript(&mut c, &task.id).task.status, TaskStatus::Done, "the run itself still works");
    let run = last_run(&mut c, &task.id);
    let u = run.undo.unwrap();
    assert_eq!(u.state, UndoState::Unavailable);
    let why = u.why.unwrap();
    assert!(why.starts_with("the folder has 30 new or changed files (") && why.ends_with("more than undo keeps (10 files or 100.0 MB)"), "{why}");
    let o = neko_protocol::undo::offers(&transcript(&mut c, &task.id).runs);
    assert_eq!(o[0].line, Some(format!("Undo is not available for this run: {why}.")));
    assert!(matches!(undo(&mut c, &task.id, &run.id, false), Reply::Error { code: ErrorCode::Refused, .. }));
}

#[test]
fn a_plain_folder_is_undone_through_the_shadow_repository_and_nothing_is_written_into_it() {
    let outside = Outside(temp_dir("undo-plain-outside").canonicalize().unwrap());
    let notes = outside.0.join("notes");
    seed(&notes);
    let before = files(&notes);
    let d = Daemon::start("undo-plain");
    let mut c = watcher(&d);
    let w = add(&mut c, &notes);
    let task = run_task(&mut c, "Tidy the notes [fake:edit]", Some(&w));
    let run = last_run(&mut c, &task.id);
    assert_eq!(run.undo.as_ref().unwrap().changes.map(|c| c.files), Some(5));
    assert!(!notes.join(".git").exists(), "no repository in the person's folder");
    // No branch to compare with: Uncommitted is refused in words, and the overview has the thread's changes and no uncommitted figure.
    let Reply::Error { code, message } = c.request(Request::GetDiff { task: task.id.clone(), run: None, source: DiffSource::Uncommitted }).unwrap() else { panic!("a plain folder has nothing uncommitted") };
    assert_eq!(code, ErrorCode::Refused);
    assert!(message.contains("not a git repository"), "{message}");
    let Reply::Overview { overview } = c.request(Request::GetOverview { task: task.id.clone() }).unwrap() else { panic!("no overview") };
    assert_eq!((overview.changes.map(|c| c.files.len()), overview.uncommitted), (Some(5), None));
    assert!(!notes.join(".git").exists(), "asking wrote nothing into the folder");
    let shadow = d.dir.join("undo").join(format!("{}.git", &task.id.0[task.id.0.len() - 8..].to_lowercase()));
    assert!(shadow.join("HEAD").is_file(), "the shadow repository is in Neko's data folder");
    assert_eq!(undo(&mut c, &task.id, &run.id, false), Reply::Ok);
    assert_eq!(files(&notes), before, "undone exactly, and nothing of Neko's is in the folder");
    let Reply::UndoStorage { storage } = c.request(Request::UndoStorage).unwrap() else { panic!("no storage") };
    assert!(storage.bytes > 0 && storage.checkpoints == 2 && storage.tasks == 1, "{storage:?}");
    // Removing the task removes its shadow repository; the person's folder stays.
    assert_eq!(c.request(Request::RemoveTask { task: task.id.clone() }).unwrap(), Reply::Ok);
    assert!(!shadow.exists());
    assert_eq!(files(&notes), before);
}

#[test]
fn housekeeping_prunes_old_checkpoints_removes_tidied_ones_and_clears_on_request() {
    let outside = Outside(temp_dir("undo-house-outside").canonicalize().unwrap());
    let r = repo(&outside.0);
    let d = Daemon::start_with(temp_dir("undo-house"), &[("NEKO_UNDO_KEEP_MS", "0")]);
    let mut c = watcher(&d);
    let w = add(&mut c, &r);
    let neko_refs = |task: &TaskId| git(&r, &["for-each-ref", "--format=%(refname)", &format!("refs/neko/checkpoints/{}/", task.0)]).lines().count();

    // A run that changed nothing: its worktree is tidied away, and its checkpoints with it.
    let quiet = run_task(&mut c, "Just look [fake:plain]", Some(&w));
    assert_eq!(neko_refs(&quiet.id), 0, "refs for a tidied worktree go with it");
    assert_eq!(last_run(&mut c, &quiet.id).undo.unwrap().state, UndoState::Removed);

    // Two runs: everything older than the newest run's pair goes when the task finishes (here at once).
    let task = run_task(&mut c, "Tidy the project [fake:edit]", Some(&w));
    assert!(matches!(c.request(Request::FollowUp { task: task.id.clone(), words: "[fake:many:3]".into(), answering: None, mode: None }).unwrap(), Reply::Sent { .. }));
    wait_status(&mut c, &task.id, &[TaskStatus::Done]);
    let t = transcript(&mut c, &task.id);
    assert_eq!(t.runs[0].undo.as_ref().unwrap().state, UndoState::Removed, "the older run's checkpoints were pruned");
    assert_eq!(t.runs[1].undo.as_ref().unwrap().state, UndoState::Applied, "never the newest pair");
    assert_eq!(neko_refs(&task.id), 2);

    // Clear undo history: every ref and row goes.
    assert_eq!(c.request(Request::ClearUndo).unwrap(), Reply::Ok);
    assert_eq!(git(&r, &["for-each-ref", "refs/neko/"]), "");
    assert_eq!(last_run(&mut c, &task.id).undo.unwrap().state, UndoState::Removed);
    let Reply::UndoStorage { storage } = c.request(Request::UndoStorage).unwrap() else { panic!("no storage") };
    assert_eq!((storage.checkpoints, storage.tasks), (0, 0));

    // Removing a task removes its refs.
    assert!(matches!(c.request(Request::FollowUp { task: task.id.clone(), words: "[fake:many:2]".into(), answering: None, mode: None }).unwrap(), Reply::Sent { .. }));
    wait_status(&mut c, &task.id, &[TaskStatus::Done]);
    assert_eq!(neko_refs(&task.id), 2);
    // Its worktree holds uncommitted files: the person commits them, so the task may go.
    let tree = PathBuf::from(&last_run(&mut c, &task.id).workdir);
    git(&tree, &["add", "-A"]);
    git(&tree, &["-c", "user.name=Asha", "-c", "user.email=asha@example.com", "-c", "commit.gpgsign=false", "commit", "-q", "-m", "keep"]);
    assert_eq!(c.request(Request::RemoveTask { task: task.id.clone() }).unwrap(), Reply::Ok);
    assert_eq!(neko_refs(&task.id), 0, "a removed task's checkpoints go");
}

#[test]
fn generated_files_are_counted_apart_listed_last_and_undone_with_the_rest() {
    let outside = Outside(temp_dir("undo-generated-outside").canonicalize().unwrap());
    let r = repo(&outside.0);
    let d = Daemon::start("undo-generated");
    let mut c = watcher(&d);
    let w = add(&mut c, &r);
    let task = run_task(&mut c, "Add multiply and a test [fake:pycache]", Some(&w));
    let run = last_run(&mut c, &task.id);
    let tree = PathBuf::from(&run.workdir);
    let u = run.undo.clone().unwrap();
    let ch = u.changes.unwrap();
    assert_eq!((ch.files, ch.generated, ch.added, ch.removed), (3, 2, 6, 0), "the run card counts what git shows, the compiled files apart: {u:?}");
    assert!(tree.join("__pycache__/calc.cpython-312.pyc").exists());
    // Review lists the source first and the generated files last, and only the source has lines.
    let Reply::Diff { diff } = c.request(Request::GetDiff { task: task.id.clone(), run: Some(run.id.clone()), source: DiffSource::Run }).unwrap() else { panic!("no diff") };
    let order: Vec<(&str, bool)> = diff.files.iter().map(|f| (f.path.as_str(), f.generated)).collect();
    assert_eq!(order, vec![("logo.png", false) /* changed (the seed has one), so first */, ("calc.py", false), ("test_calc.py", false), ("__pycache__/calc.cpython-312.pyc", true), ("__pycache__/test_calc.cpython-312-pytest-8.pyc", true)]);
    assert_eq!((diff.added, diff.removed, diff.generated()), (6, 0, 2));
    // The Overview counts the same way, uncommitted too.
    let Reply::Overview { overview } = c.request(Request::GetOverview { task: task.id.clone() }).unwrap() else { panic!("no overview") };
    let unc = overview.uncommitted.unwrap();
    assert_eq!((unc.files, unc.generated, unc.added), (3, 2, 6), "{overview:?}");
    assert_eq!(overview.uncommitted_files.last().map(|f| f.generated), Some(true));
    assert!(overview.committed.is_none(), "nothing was committed");
    // Undo puts everything back, the compiled files too; redo brings them all.
    assert_eq!(undo(&mut c, &task.id, &run.id, false), Reply::Ok);
    assert_eq!(files(&tree), files(&r), "the worktree is as the run found it");
    assert!(!tree.join("__pycache__").exists() && !tree.join("calc.py").exists());
    assert_eq!(redo(&mut c, &task.id, &run.id, false), Reply::Ok);
    assert!(tree.join("__pycache__/calc.cpython-312.pyc").exists() && tree.join("calc.py").exists());
}

#[test]
fn after_a_commit_the_overview_says_committed_and_not_committed_and_one_undo_agrees_with_the_cards() {
    let outside = Outside(temp_dir("undo-after-commit-outside").canonicalize().unwrap());
    let r = repo(&outside.0);
    let d = Daemon::start("undo-after-commit");
    let mut c = watcher(&d);
    let w = add(&mut c, &r);
    let task = run_task(&mut c, "Add multiply [fake:small]", Some(&w));
    let first = last_run(&mut c, &task.id);
    let Reply::Overview { overview } = c.request(Request::GetOverview { task: task.id.clone() }).unwrap() else { panic!("no overview") };
    assert!(overview.committed.is_none());
    assert_eq!(overview.uncommitted.map(|u| u.files), Some(2));
    // The next run only commits what is there.
    assert!(matches!(c.request(Request::FollowUp { task: task.id.clone(), words: "Commit it [fake:commit-all]".into(), answering: None, mode: None }).unwrap(), Reply::Sent { .. }));
    wait_status(&mut c, &task.id, &[TaskStatus::Done, TaskStatus::Failed]);
    let t = transcript(&mut c, &task.id);
    let second = t.runs.last().unwrap().clone();
    let u = second.undo.clone().unwrap();
    assert!(u.committed && u.commits == 1, "{u:?}");
    let head = u.head.clone().expect("the run says which commit it made");
    assert_eq!(head.subject, "Add multiply");
    assert_eq!(head.id.len(), 7, "{head:?}");
    assert_eq!(u.changes.map(|c| c.files), Some(0), "the commit changed no file: the files were already there");
    // The Overview: committed on the thread's branch, nothing uncommitted.
    let Reply::Overview { overview } = c.request(Request::GetOverview { task: task.id.clone() }).unwrap() else { panic!("no overview") };
    let committed = overview.committed.clone().expect("committed on the thread's branch");
    assert_eq!((committed.changes.files, committed.changes.added), (2, 3), "{overview:?}");
    assert_eq!(committed.branch, second.branch.clone().unwrap());
    assert_eq!(overview.uncommitted.map(|u| (u.files, u.added)), Some((0, 0)));
    assert!(overview.uncommitted_files.is_empty());
    // One truth: the newest card that can be undone is the commit run's, and the older run says to undo it first.
    let offers = neko_protocol::undo::offers(&t.runs);
    assert_eq!(offers[1].action, Some((neko_protocol::undo::Action::Undo, true)), "{offers:?}");
    assert_eq!(offers[0].action, Some((neko_protocol::undo::Action::Undo, false)));
    assert_eq!(offers[0].line.as_deref(), Some(neko_protocol::undo::LINE_NEWER_FIRST));
    assert_ne!(first.id, second.id);
}
