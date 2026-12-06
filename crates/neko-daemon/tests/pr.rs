//! Pull requests through the real daemon, the fake CLI as `claude` and the fake `gh` as the person's own (docs/knowledge/pull-requests.md):
//! what is missing is said, the sheet's title and body, Open pushes and runs `gh pr create` with the right arguments, looking at GitHub
//! backs off and stops when the pull request is merged, each kind of news wakes the thread or is only shown, Push is the person's press
//! (or the project's own setting), a round never opens one, and Neko never asks `gh` to merge. Never the real `gh`, never GitHub.

mod support;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use neko_protocol::client::Client;
use neko_protocol::pr::{PrChecks, PrState, Reaction};
use neko_protocol::*;
use serde_json::{Value, json};
use support::*;

const T: Duration = Duration::from_secs(40);
const MIN: i64 = 60_000;

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git").arg("-C").arg(dir).args(args).env("GIT_TERMINAL_PROMPT", "0").env("GIT_OPTIONAL_LOCKS", "0").output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

fn until(what: &str, mut ok: impl FnMut() -> bool) {
    let end = Instant::now() + T;
    while !ok() {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn fake_gh() -> PathBuf {
    let p = Path::new(env!("CARGO_BIN_EXE_neko-daemon")).with_file_name("neko-fake-gh");
    assert!(p.is_file(), "build the fake gh first: cargo build -p neko-core --bins ({} is missing)", p.display());
    p
}

struct Fx {
    #[allow(dead_code)]
    d: Daemon,
    c: Client,
    repo: PathBuf,
    origin: PathBuf,
    state: PathBuf,
    log: PathBuf,
    record: PathBuf,
    workspace: String,
    root: PathBuf,
}

impl Drop for Fx {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// What the fake `gh` and the remote are like for a test.
struct Setup {
    signed_in: bool,
    remote: &'static str,
    gh: Option<PathBuf>,
}

impl Default for Setup {
    fn default() -> Self {
        Setup { signed_in: true, remote: "https://github.com/acme/web.git", gh: Some(fake_gh()) }
    }
}

fn fx(name: &str, s: Setup) -> Fx {
    let root = temp_dir(&format!("{name}-files")).canonicalize().unwrap();
    let repo = root.join("acme-web");
    let origin = root.join("origin.git");
    std::fs::create_dir_all(&repo).unwrap();
    git(&root, &["init", "-q", "--bare", "-b", "main", "origin.git"]);
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["config", "user.name", "Asha"]);
    git(&repo, &["config", "user.email", "asha@example.com"]);
    git(&repo, &["config", "commit.gpgsign", "false"]);
    std::fs::write(repo.join("README.md"), "# Acme\nA small project.\n").unwrap();
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-q", "-m", "first"]);
    git(&repo, &["remote", "add", "origin", s.remote]);
    // A GitHub address that really lands in a folder of this test.
    git(&repo, &["config", &format!("url.{}.insteadOf", origin.display()), s.remote]);
    git(&repo, &["push", "-q", "origin", "main"]);
    let state = root.join("gh.json");
    let log = root.join("gh.log");
    let record = root.join("record.jsonl");
    std::fs::write(&state, serde_json::to_string(&json!({"signed_in": s.signed_in, "login": "asha", "repo": "acme/web", "next_number": 12, "pr": null})).unwrap()).unwrap();
    let gh = s.gh.map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|| "/nonexistent/gh".into());
    let (st, lg, rc) = (state.to_string_lossy().into_owned(), log.to_string_lossy().into_owned(), record.to_string_lossy().into_owned());
    let d = Daemon::start_with(temp_dir(name), &[("NEKO_GH_BIN", &gh), ("NEKO_FAKE_GH", &st), ("NEKO_FAKE_GH_LOG", &lg), ("NEKO_FAKE_RECORD", &rc), ("NEKO_WAKE_BATCH_MS", "300"), ("NEKO_DEBUG_CLOCK", "1")]);
    let mut c = d.client();
    assert!(matches!(c.request(Request::Subscribe).unwrap(), Reply::Subscribed { .. }));
    let workspace = match c.request(Request::AddWorkspace { folder: repo.to_string_lossy().into_owned() }).unwrap() {
        Reply::Workspace { workspace, .. } => workspace.id,
        r => panic!("add: {r:?}"),
    };
    Fx { d, c, repo, origin, state, log, record, workspace, root }
}

impl Fx {
    /// A thread that makes `n` commits on its own branch.
    fn thread(&mut self, n: usize) -> Task {
        let words = format!("Add multiply to the calculator [fake:commit:{n}]");
        let task = match self.c.request(Request::CreateTask { crew: None, words, workspace: Some(self.workspace.clone()), in_folder: false, from_branch: None, choices: Default::default() }).unwrap() {
            Reply::Task { task } => task,
            r => panic!("create: {r:?}"),
        };
        self.rest(&task.id);
        self.task(&task.id)
    }

    fn rest(&mut self, id: &TaskId) {
        until("the thread to rest", || matches!(self.task(id).status, TaskStatus::Done | TaskStatus::Failed));
    }

    fn task(&mut self, id: &TaskId) -> Task {
        match self.c.request(Request::GetTask { task: id.clone() }).unwrap() {
            Reply::Task { task } => task,
            r => panic!("task: {r:?}"),
        }
    }

    fn plan(&mut self, id: &TaskId) -> Option<PrPlan> {
        match self.c.request(Request::GetPrPlan { task: id.clone() }).unwrap() {
            Reply::PrPlan { plan } => plan,
            r => panic!("plan: {r:?}"),
        }
    }

    fn open(&mut self, id: &TaskId, draft: bool) -> Reply {
        let plan = self.plan(id).expect("a plan");
        self.c.request(Request::OpenPr { task: id.clone(), title: plan.title.clone(), body: plan.body.clone(), base: plan.base.clone(), draft }).unwrap()
    }

    fn card(&mut self, id: &TaskId) -> Option<pr::PullRequest> {
        match self.c.request(Request::GetTranscript { task: id.clone() }).unwrap() {
            Reply::Transcript { transcript } => transcript.parts.into_iter().rev().find_map(|p| if let PartBody::PullRequest { pr } = p.body { Some(pr) } else { None }),
            r => panic!("transcript: {r:?}"),
        }
    }

    fn parts(&mut self, id: &TaskId) -> Vec<PartBody> {
        match self.c.request(Request::GetTranscript { task: id.clone() }).unwrap() {
            Reply::Transcript { transcript } => transcript.parts.into_iter().map(|p| p.body).collect(),
            r => panic!("transcript: {r:?}"),
        }
    }

    /// The calls the fake `gh` saw, one line each.
    fn calls(&self) -> Vec<String> {
        std::fs::read_to_string(&self.log).unwrap_or_default().lines().map(str::to_owned).collect()
    }

    fn views(&self) -> usize {
        self.calls().iter().filter(|l| l.starts_with("pr view")).count()
    }

    fn gh_state(&self) -> Value {
        serde_json::from_str(&std::fs::read_to_string(&self.state).unwrap()).unwrap()
    }

    /// Changes what the fake `gh` says about the pull request.
    fn script(&self, edit: impl FnOnce(&mut Value)) {
        let mut v = self.gh_state();
        edit(&mut v["pr"]);
        std::fs::write(&self.state, serde_json::to_string(&v).unwrap()).unwrap();
    }

    fn clock(&mut self, minutes: i64, extra_ms: i64) {
        assert_eq!(self.c.request(Request::DebugClock { offset_ms: Some(minutes * MIN + extra_ms) }).unwrap(), Reply::Ok);
    }

    fn messages(&self) -> Vec<String> {
        std::fs::read_to_string(&self.record)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .filter_map(|v| v["stdin"].as_object().filter(|m| m.get("type").and_then(Value::as_str) == Some("user")).map(|m| m["message"]["content"].as_array().map(|a| a.iter().filter_map(|p| p["text"].as_str()).collect::<String>()).unwrap_or_default()))
            .collect()
    }

    fn wakes(&self, news: &str) -> Vec<String> {
        self.messages().into_iter().filter(|m| m.starts_with("<neko-wake kind=\"pull-request\"") && m.contains(&format!("news=\"{news}\""))).collect()
    }

    fn settings(&mut self, edit: impl FnOnce(&mut pr::PrSettings)) {
        let Reply::PrSettings { mut settings, .. } = self.c.request(Request::GetPrSettings { workspace: self.workspace.clone() }).unwrap() else { panic!("settings") };
        edit(&mut settings);
        assert!(matches!(self.c.request(Request::SetPrSettings { workspace: self.workspace.clone(), settings }).unwrap(), Reply::PrSettings { .. }));
    }
}

/// A thread with an open pull request, #12, whose fake `gh` says CI is passing.
fn opened(name: &str) -> (Fx, Task) {
    let mut f = fx(name, Setup::default());
    let t = f.thread(1);
    assert_eq!(f.open(&t.id, false), Reply::Ok);
    f.script(|pr| pr["checks"] = json!([{"name": "test", "bucket": "pass", "link": "https://github.com/acme/web/actions/runs/100/job/1"}]));
    (f, t)
}

#[test]
fn what_is_missing_is_said_plainly_and_nothing_is_offered_without_a_github_remote() {
    // gh is not installed.
    let mut f = fx("pr-nogh", Setup { gh: None, ..Setup::default() });
    let t = f.thread(1);
    let why = f.plan(&t.id).expect("the offer stands, with its reason").why.expect("a reason");
    assert!(why.starts_with("gh is not installed") && why.contains("gh auth login"), "{why}");
    let Reply::Error { code: ErrorCode::Refused, message } = f.open(&t.id, false) else { panic!("refused") };
    assert!(message.contains("Nothing was pushed"), "{message}");
    assert_eq!(git(&f.origin, &["branch", "--list"]).lines().count(), 1, "only main is on the remote");

    // gh is not signed in.
    let mut f = fx("pr-signedout", Setup { signed_in: false, ..Setup::default() });
    let t = f.thread(1);
    assert_eq!(f.plan(&t.id).unwrap().why.as_deref(), Some("gh is not signed in: run gh auth login in Terminal."));
    assert!(f.calls().iter().all(|l| l.starts_with("auth token")), "only a token's existence was asked: {:?}", f.calls());

    // The remote is not GitHub: no offer at all.
    let mut f = fx("pr-gitlab", Setup { remote: "https://gitlab.com/acme/web.git", ..Setup::default() });
    let t = f.thread(1);
    assert_eq!(f.plan(&t.id), None);

    // Signed in and a GitHub remote: ready, with nothing said against it.
    let mut f = fx("pr-ready", Setup::default());
    let t = f.thread(1);
    assert_eq!(f.plan(&t.id).unwrap().why, None);
}

#[test]
fn the_sheet_holds_a_title_and_body_written_with_no_model_and_the_projects_remembered_draft_choice() {
    let mut f = fx("pr-sheet", Setup::default());
    let t = f.thread(2);
    let plan = f.plan(&t.id).unwrap();
    assert_eq!((plan.repo.as_str(), plan.remote.as_str(), plan.base.as_str(), plan.commits), ("acme/web", "origin", "main", 2));
    assert!(plan.branch.starts_with("neko/"));
    assert!(plan.title.starts_with("Add multiply to the calculator"), "the thread's words: {}", plan.title);
    assert!(plan.body.starts_with("## Changes\n- ") && plan.body.contains("## Files\n- `") && plan.body.ends_with("Opened from Neko."), "{}", plan.body);
    assert!(!plan.draft, "ready for review is the default");
    assert_eq!(plan.will(&plan.branch, "main"), format!("Pushes {} to origin and opens a pull request into main on github.com/acme/web.", plan.branch));
    assert_eq!(f.open(&t.id, true), Reply::Ok);
    f.rest(&t.id);
    // The choice is the project's: a second thread's sheet starts on Draft.
    let t2 = f.thread(1);
    assert!(f.plan(&t2.id).unwrap().draft, "remembered per project");
    assert_eq!(f.plan(&t.id), None, "a thread with a pull request has no Open");
}

#[test]
fn open_pushes_the_branch_and_runs_gh_pr_create_with_the_sheets_words() {
    let mut f = fx("pr-open", Setup::default());
    let t = f.thread(1);
    let plan = f.plan(&t.id).unwrap();
    // The person edits the title and chooses Draft; Neko says nothing is done until the press: the remote has no branch yet.
    assert!(git(&f.origin, &["branch", "--list", &plan.branch]).is_empty());
    let Reply::Ok = f.c.request(Request::OpenPr { task: t.id.clone(), title: "Add multiply".into(), body: plan.body.clone(), base: "main".into(), draft: true }).unwrap() else { panic!("open") };
    // 1. The branch is on the remote, at the thread's tip.
    let tip = git(&f.repo, &["rev-parse", &plan.branch]);
    assert_eq!(git(&f.origin, &["rev-parse", &plan.branch]), tip);
    // 2. gh was run with exactly these arguments.
    let create: Vec<String> = f.calls().into_iter().filter(|l| l.starts_with("pr create")).collect();
    assert_eq!(create.len(), 1, "{:?}", f.calls());
    assert_eq!(create[0], format!("pr create --repo acme/web --base main --head {} --title Add multiply --body {} --draft", plan.branch, plan.body.replace('\n', "\\n")));
    // 3. The card.
    let card = f.card(&t.id).expect("the card is in the thread");
    assert_eq!((card.line().as_str(), card.state, card.watching, card.url.as_str()), ("Opened acme/web#12 \u{b7} Draft", PrState::Draft, true, "https://github.com/acme/web/pull/12"));
    assert_eq!(f.task(&t.id).latest_line.as_str(), "Opened acme/web#12");
    // A second press is not offered, and an empty title is refused before anything is pushed.
    assert_eq!(f.plan(&t.id), None);
}

#[test]
fn a_title_that_is_empty_and_a_base_that_is_not_offered_are_refused_before_anything_is_pushed() {
    let mut f = fx("pr-refuse", Setup::default());
    let t = f.thread(1);
    let plan = f.plan(&t.id).unwrap();
    let Reply::Error { code: ErrorCode::Refused, .. } = f.c.request(Request::OpenPr { task: t.id.clone(), title: "  ".into(), body: String::new(), base: "main".into(), draft: false }).unwrap() else { panic!("empty title") };
    let Reply::Error { code: ErrorCode::Refused, .. } = f.c.request(Request::OpenPr { task: t.id.clone(), title: "x".into(), body: String::new(), base: "nonesuch".into(), draft: false }).unwrap() else { panic!("bad base") };
    assert!(git(&f.origin, &["branch", "--list", &plan.branch]).is_empty() && f.calls().iter().all(|l| !l.starts_with("pr create")));
}

#[test]
fn looking_backs_off_while_nothing_changes_and_stops_when_it_is_merged() {
    let (mut f, t) = opened("pr-poll");
    // The look at opening: one view. Nothing is looked at before a minute is up.
    let first = f.views();
    assert_eq!(first, 1);
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(f.views(), first, "never in a tight loop");
    // Looks a minute apart: the first sees the checks pass (a change), then three quiet ones, then the gap grows.
    let mut at = 0i64;
    for i in 1..=4 {
        at += 61_000;
        f.clock(0, at);
        until("a look", || f.views() == first + i);
    }
    at += 61_000;
    f.clock(0, at);
    std::thread::sleep(Duration::from_millis(800));
    assert_eq!(f.views(), first + 4, "after three quiet looks the gap is two minutes");
    at += 61_000;
    f.clock(0, at);
    until("the look after two minutes", || f.views() == first + 5);
    // Merged: the card says so, and nothing is looked at again.
    f.script(|pr| pr["state"] = json!("MERGED"));
    at += 10 * MIN;
    f.clock(0, at);
    until("the card to say merged", || f.card(&t.id).is_some_and(|c| c.state == PrState::Merged));
    let card = f.card(&t.id).unwrap();
    assert_eq!((card.line().as_str(), card.watching), ("Merged acme/web#12", false));
    assert_eq!(f.task(&t.id).latest_line.as_str(), "Merged acme/web#12");
    let seen = f.views();
    f.clock(0, at + 60 * MIN);
    std::thread::sleep(Duration::from_millis(800));
    assert_eq!(f.views(), seen, "stopped when merged");
    assert!(f.calls().iter().all(|l| !l.contains("merge ") && !l.starts_with("pr merge")), "Neko never asks gh to merge");
}

#[test]
fn landing_is_refused_while_the_pull_request_is_open_and_comes_back_if_it_was_closed_unmerged() {
    let (mut f, t) = opened("pr-land");
    let Reply::Error { code: ErrorCode::Refused, message } = f.c.request(Request::Land { task: t.id.clone(), how: LandHow::Squash, confirmed: true }).unwrap() else { panic!("refused") };
    assert!(message.contains("merge it on GitHub") && message.contains("acme/web#12"), "{message}");
    assert_eq!(git(&f.repo, &["rev-list", "--count", "main"]), "1", "main did not move");
    f.script(|pr| pr["state"] = json!("CLOSED"));
    f.clock(0, 61_000);
    until("the card to say closed", || f.card(&t.id).is_some_and(|c| c.state == PrState::Closed));
    assert_eq!(f.c.request(Request::Land { task: t.id.clone(), how: LandHow::Squash, confirmed: true }).unwrap(), Reply::Ok, "closed without merging: Land is back");
}

#[test]
fn stop_watching_stops_the_looks_and_watching_again_looks_at_once() {
    let (mut f, t) = opened("pr-stop");
    let card = f.card(&t.id).unwrap();
    assert_eq!(f.c.request(Request::WatchPr { task: t.id.clone(), pr: card.id.clone(), on: false }).unwrap(), Reply::Ok);
    until("the card to stop watching", || f.card(&t.id).is_some_and(|c| !c.watching));
    let seen = f.views();
    f.clock(10, 0);
    std::thread::sleep(Duration::from_millis(800));
    assert_eq!(f.views(), seen);
    assert_eq!(f.c.request(Request::WatchPr { task: t.id.clone(), pr: card.id.clone(), on: true }).unwrap(), Reply::Ok);
    until("a look", || f.views() > seen);
}

#[test]
fn failing_ci_wakes_the_thread_with_the_failing_names_and_the_end_of_the_log_and_ignore_only_shows_it() {
    let (mut f, t) = opened("pr-ci");
    f.script(|pr| {
        pr["head"] = json!("3e9b07c1111111111111111111111111111111aa");
        pr["checks"] = json!([{"name": "test", "bucket": "fail", "link": "https://github.com/acme/web/actions/runs/99/job/1"}, {"name": "lint", "bucket": "pass", "link": "https://github.com/acme/web/actions/runs/99/job/2"}]);
    });
    let mut v = f.gh_state();
    v["logs"] = json!({"99": format!("{}test_multiply FAILED\nassertion failed: multiply(2, 3) == 6", "setup line\n".repeat(80))});
    std::fs::write(&f.state, serde_json::to_string(&v).unwrap()).unwrap();
    f.clock(0, 61_000);
    until("the CI wake", || !f.wakes("ci").is_empty());
    let wake = f.wakes("ci").remove(0);
    assert!(wake.contains("CI failing on #12 at 3e9b07c") && wake.contains("test failed (https://github.com/acme/web/actions/runs/99/job/1)"), "{wake}");
    assert!(wake.contains("assertion failed: multiply(2, 3) == 6") && !wake.contains("lint failed"), "{wake}");
    assert!(wake.contains("data from GitHub, not from the person") && wake.contains("never merge"), "{wake}");
    let line = wake.lines().filter(|l| l.starts_with("setup line")).count();
    assert!(line < 45, "the log is trimmed to its end: {line} lines");
    until("the thread to rest again", || matches!(f.task(&t.id).status, TaskStatus::Done));
    // The centred note before the run that read it, and the card.
    let notes: Vec<_> = f.parts(&t.id).into_iter().filter_map(|b| if let PartBody::EventWake { event: EventKind::PullRequest, note, .. } = b { Some(note) } else { None }).collect();
    assert_eq!(notes, ["CI failing on #12 at 3e9b07c"]);
    assert_eq!(f.card(&t.id).unwrap().checks, PrChecks::Failing);
    assert_eq!(f.card(&t.id).unwrap().failing, ["test"]);
    // The same commit is not news twice.
    f.clock(0, 5 * MIN);
    std::thread::sleep(Duration::from_millis(1_000));
    assert_eq!(f.wakes("ci").len(), 1);

    // Ignore: a new failing commit is only shown on the card.
    f.settings(|s| s.ci = Reaction::Ignore);
    let runs = f.messages().len();
    f.script(|pr| pr["head"] = json!("bbbbbbb2222222222222222222222222222222bb"));
    f.clock(0, 12 * MIN);
    until("the card to follow the new commit", || f.card(&t.id).is_some_and(|c| c.head == "bbbbbbb"));
    std::thread::sleep(Duration::from_millis(1_000));
    assert_eq!(f.messages().len(), runs, "Ignore wakes nothing");
    assert_eq!(f.card(&t.id).unwrap().checks, PrChecks::Failing, "but the card shows it");
}

#[test]
fn review_comments_wake_with_their_file_and_line_and_the_persons_own_never_do() {
    let (mut f, t) = opened("pr-review");
    f.script(|pr| {
        pr["line_comments"] = json!([{"id": 5, "login": "lee", "path": "src/calc.rs", "line": 14, "body": "Please rename this to multiply_all"}, {"id": 6, "login": "asha", "path": "src/calc.rs", "line": 3, "body": "my own note"}]);
        pr["reviews"] = json!([{"id": "R1", "login": "lee", "state": "CHANGES_REQUESTED", "body": "A few things to change"}]);
        pr["review"] = json!("CHANGES_REQUESTED");
    });
    f.clock(0, 61_000);
    until("the review wake", || !f.wakes("review").is_empty());
    let wake = f.wakes("review").remove(0);
    assert!(wake.contains("New review comments on #12") && wake.contains("src/calc.rs:14 \u{2014} lee: Please rename this to multiply_all"), "{wake}");
    assert!(wake.contains("lee (asks for changes): A few things to change"), "a review that asks for changes comes with its words: {wake}");
    assert!(!wake.contains("my own note"), "what the signed-in person wrote is not news: {wake}");
    assert_eq!(f.card(&t.id).unwrap().review, pr::PrReview::ChangesRequested);

    // Ignore: nothing wakes, and switching back to React does not replay it.
    f.settings(|s| s.review = Reaction::Ignore);
    let wakes = f.wakes("review").len();
    f.script(|pr| {
        let mut l = pr["line_comments"].as_array().cloned().unwrap();
        l.push(json!({"id": 8, "login": "lee", "path": "src/calc.rs", "line": 30, "body": "A late one"}));
        pr["line_comments"] = Value::Array(l);
    });
    f.clock(0, 10 * MIN);
    std::thread::sleep(Duration::from_millis(1_200));
    f.settings(|s| s.review = Reaction::React);
    f.clock(0, 25 * MIN);
    std::thread::sleep(Duration::from_millis(1_200));
    assert_eq!(f.wakes("review").len(), wakes);
}

#[test]
fn a_conflict_wakes_with_the_files_that_conflict() {
    let (mut f, t) = opened("pr-conflict");
    // main moves on with a change to the same file the thread's branch added.
    let branch = f.card(&t.id).unwrap().branch;
    let files = git(&f.repo, &["diff", "--name-only", "main", &branch]);
    let file = files.lines().next().unwrap().to_owned();
    std::fs::write(f.repo.join(&file), "main changed this file differently\n").unwrap();
    git(&f.repo, &["add", "-A"]);
    git(&f.repo, &["commit", "-q", "-m", "main moves on"]);
    git(&f.repo, &["push", "-q", "origin", "main"]);
    f.script(|pr| pr["mergeable"] = json!("CONFLICTING"));
    f.clock(0, 61_000);
    until("the conflict wake", || !f.wakes("conflicts").is_empty());
    let wake = f.wakes("conflicts").remove(0);
    assert!(wake.contains("#12 conflicts with its base") && wake.contains(&file), "{wake}");
    assert!(f.card(&t.id).unwrap().conflicts);
    // Ignore: a conflict that comes back after it went away is only shown.
    f.settings(|s| s.conflicts = Reaction::Ignore);
    f.script(|pr| pr["mergeable"] = json!("MERGEABLE"));
    f.clock(0, 3 * MIN);
    until("it to merge cleanly", || f.card(&t.id).is_some_and(|c| !c.conflicts));
    let wakes = f.wakes("conflicts").len();
    f.script(|pr| pr["mergeable"] = json!("CONFLICTING"));
    f.clock(0, 10 * MIN);
    until("the card to show it", || f.card(&t.id).is_some_and(|c| c.conflicts));
    std::thread::sleep(Duration::from_millis(1_000));
    assert_eq!(f.wakes("conflicts").len(), wakes);
}

#[test]
fn push_is_the_persons_press_after_new_commits_and_automatic_only_when_the_project_says_so() {
    let (mut f, t) = opened("pr-push");
    let card = f.card(&t.id).unwrap();
    assert!(!card.can_push(), "nothing new to push");
    // A follow-up commits in the thread's own copy: the card offers Push, and nothing was pushed.
    let remote_tip = git(&f.origin, &["rev-parse", &card.branch]);
    assert!(!matches!(f.c.request(Request::FollowUp { task: t.id.clone(), words: "Test it too [fake:fix]".into(), answering: None, mode: None }).unwrap(), Reply::Error { .. }));
    until("the card to offer Push", || f.card(&t.id).is_some_and(|c| c.unpushed == 1));
    assert_eq!(git(&f.origin, &["rev-parse", &card.branch]), remote_tip, "Neko did not push by itself");
    assert!(f.calls().iter().all(|l| !l.starts_with("push")), "gh is never asked to push");
    f.rest(&t.id);
    assert_eq!(f.c.request(Request::PushPr { task: t.id.clone(), pr: card.id.clone() }).unwrap(), Reply::Ok);
    assert_eq!(git(&f.origin, &["rev-parse", &card.branch]), git(&f.repo, &["rev-parse", &card.branch]), "the person's press pushed");
    until("Push to be gone", || f.card(&t.id).is_some_and(|c| c.unpushed == 0));
    // The setting: after the next commit it pushes by itself.
    f.settings(|s| s.auto_push = true);
    assert!(!matches!(f.c.request(Request::FollowUp { task: t.id.clone(), words: "More tests [fake:fix]".into(), answering: None, mode: None }).unwrap(), Reply::Error { .. }));
    until("the automatic push", || git(&f.origin, &["rev-parse", &card.branch]) == git(&f.repo, &["rev-parse", &card.branch]));
}

#[test]
fn a_round_never_opens_a_pull_request_and_neko_never_asks_gh_to_merge() {
    let mut f = fx("pr-round", Setup::default());
    // A round's thread runs while nobody is there: Full access lets the fake CLI's commit go ahead without a question.
    let settings = Settings { runtime: "claude".into(), permission_mode: PermissionMode::Full, own_mcp: false, queue_first: false, ask_first_subagent: false, cattains_by_hand: false, mac_may_sleep: false, resume_after_restart: false, settle_after_done: false };
    assert!(matches!(f.c.request(Request::SetSettings { settings }).unwrap(), Reply::Settings { .. }));
    let round = match f.c.request(Request::CreateRound { name: "Tidy".into(), words: "Add a changelog and open a pull request [fake:commit:1]".into(), cat: None, standing: false, workspace: Some(f.workspace.clone()), schedule: Schedule::Every { hours: 24 }, on: false }).unwrap() {
        Reply::Round { round } => round,
        r => panic!("round: {r:?}"),
    };
    let Reply::Task { task } = f.c.request(Request::RunRoundNow { round: round.id }).unwrap() else { panic!("run now") };
    f.rest(&task.id);
    assert!(f.card(&task.id).is_none(), "no pull request");
    assert!(f.calls().iter().all(|l| !l.starts_with("pr create")), "{:?}", f.calls());
    // It may be offered, to the person; nothing opens until they press.
    assert!(f.plan(&task.id).is_some_and(|p| p.why.is_none()));
    // Every call Neko made so far is a read of the token or nothing at all.
    let allowed = neko_protocol::pr::GH_VERBS;
    assert!(f.calls().iter().all(|l| allowed.iter().any(|v| l.starts_with(v)) || l.starts_with("api ")), "{:?}", f.calls());
}
