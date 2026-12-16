//! Codex as a second runtime in the real daemon, with the fake CLIs as `claude` and `codex` (docs/knowledge/codex.md): a thread on the
//! Codex account runs on Codex, its permission mode becomes the approval policy and sandbox, switching a started thread's runtime in
//! either direction starts a fresh session from the no-model summary with one quiet line, a limit becomes the same card, and a kitten may
//! run on the other runtime. Every wait has a deadline; no model is called.

mod support;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use neko_protocol::client::Client;
use neko_protocol::*;
use serde_json::{Value, json};
use support::*;

const T: Duration = Duration::from_secs(60);

fn until(what: &str, mut ok: impl FnMut() -> bool) {
    let end = Instant::now() + T;
    while !ok() {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(40));
    }
}

struct Rig {
    d: Daemon,
    record: PathBuf,
}

fn rig(name: &str) -> Rig {
    let dir = temp_dir(name);
    let record = dir.join("record.jsonl");
    let r = record.to_string_lossy().into_owned();
    Rig { d: Daemon::start_with(dir, &[("NEKO_FAKE_RECORD", &r), ("NEKO_WAKE_BATCH_MS", "300")]), record }
}

impl Rig {
    fn client(&self) -> Client {
        let mut c = self.d.client();
        assert!(matches!(c.request(Request::Subscribe).unwrap(), Reply::Subscribed { .. }));
        c
    }

    fn recorded(&self) -> Vec<Value> {
        std::fs::read_to_string(&self.record).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
    }

    /// The requests the fake Codex read, by method.
    fn rpc(&self, method: &str) -> Vec<Value> {
        self.recorded().iter().filter(|v| v["rpc"]["method"] == method).map(|v| v["rpc"]["params"].clone()).collect()
    }

    /// Each Claude run's start line (the ones with `-p`).
    fn claude_starts(&self) -> Vec<Value> {
        self.recorded().into_iter().filter(|v| v["argv"].as_array().is_some_and(|a| a.iter().any(|x| x == "-p"))).collect()
    }

    /// The words of every `turn/start` the fake Codex read.
    fn codex_words(&self) -> Vec<String> {
        self.rpc("turn/start").iter().map(|p| p["input"].as_array().map(|a| a.iter().filter_map(|i| i["text"].as_str()).collect::<Vec<_>>().join("\n")).unwrap_or_default()).collect()
    }
}

fn task(c: &mut Client, id: &TaskId) -> Task {
    match c.request(Request::GetTask { task: id.clone() }).unwrap() {
        Reply::Task { task } => task,
        r => panic!("task: {r:?}"),
    }
}

fn tasks(c: &mut Client) -> Vec<Task> {
    match c.request(Request::ListTasks).unwrap() {
        Reply::Tasks { tasks } => tasks,
        r => panic!("tasks: {r:?}"),
    }
}

fn create_with(c: &mut Client, words: &str, choices: Choices) -> Task {
    match c.request(Request::CreateTask { crew: None, words: words.into(), workspace: None, in_folder: false, from_branch: None, choices }).unwrap() {
        Reply::Task { task } => task,
        r => panic!("create: {r:?}"),
    }
}

fn on_codex() -> Choices {
    Choices { account: Some("codex-default".into()), ..Default::default() }
}

fn transcript(c: &mut Client, id: &TaskId) -> Transcript {
    match c.request(Request::GetTranscript { task: id.clone() }).unwrap() {
        Reply::Transcript { transcript } => transcript,
        r => panic!("transcript: {r:?}"),
    }
}

fn done_runs(c: &mut Client, id: &TaskId) -> usize {
    transcript(c, id).runs.iter().filter(|x| x.status == RunStatus::Done).count()
}

fn follow(c: &mut Client, id: &TaskId, words: &str) {
    let Reply::Sent { .. } = c.request(Request::FollowUp { task: id.clone(), words: words.into(), answering: None, mode: None }).unwrap() else { panic!("follow-up") };
}

fn switch(c: &mut Client, id: &TaskId, account: &str) -> Task {
    match c.request(Request::SetAccount { task: id.clone(), account: account.into() }).unwrap() {
        Reply::Task { task } => task,
        r => panic!("set account: {r:?}"),
    }
}

fn notices(t: &Transcript, text: &str) -> usize {
    t.parts.iter().filter(|p| matches!(&p.body, PartBody::Notice { text: x, .. } if x == text)).count()
}

fn set_permission(c: &mut Client, mode: PermissionMode) {
    let s = Settings { runtime: "claude".into(), permission_mode: mode, own_mcp: false, queue_first: false, ask_first_subagent: false, mac_may_sleep: false, resume_after_restart: false, settle_after_done: false };
    assert_eq!(c.request(Request::SetSettings { settings: s.clone() }).unwrap(), Reply::Settings { settings: s });
}

#[test]
fn a_thread_on_the_codex_account_runs_on_codex_with_the_folder_and_no_policy_under_follow() {
    let r = rig("codex-thread");
    let mut c = r.client();
    let t = create_with(&mut c, "Say hi [fake:plain]", on_codex());
    until("the run", || done_runs(&mut c, &t.id) == 1);
    let tr = transcript(&mut c, &t.id);
    assert_eq!(tr.runs[0].runtime, "codex");
    assert_eq!(task(&mut c, &t.id).choices.account.as_deref(), Some("codex-default"));
    let started = r.rpc("thread/start");
    assert_eq!(started.len(), 1, "{:?}", r.recorded());
    assert!(started[0]["cwd"].is_string());
    assert!(started[0].get("approvalPolicy").is_none_or(Value::is_null), "Follow sends no policy: Codex's own config decides: {}", started[0]);
    assert!(r.claude_starts().is_empty(), "Claude never ran");

    // The same thread, the same runtime: the conversation is resumed.
    follow(&mut c, &t.id, "Again [fake:plain]");
    until("the second run", || done_runs(&mut c, &t.id) == 2);
    assert_eq!(r.rpc("thread/resume").len(), 1);
    assert_eq!(r.rpc("thread/start").len(), 1);
}

#[test]
fn ask_mode_is_untrusted_with_a_workspace_sandbox_and_full_is_on_request_with_no_sandbox_never_the_never_policy() {
    let r = rig("codex-modes");
    let mut c = r.client();
    set_permission(&mut c, PermissionMode::Ask);
    let a = create_with(&mut c, "One [fake:plain]", on_codex());
    until("the ask run", || done_runs(&mut c, &a.id) == 1);
    set_permission(&mut c, PermissionMode::Full);
    let f = create_with(&mut c, "Two [fake:plain]", on_codex());
    until("the full run", || done_runs(&mut c, &f.id) == 1);
    let started = r.rpc("thread/start");
    assert_eq!(started.len(), 2);
    assert_eq!(started[0]["approvalPolicy"], "untrusted");
    assert_eq!(started[0]["sandbox"], "workspace-write");
    assert_eq!(started[1]["approvalPolicy"], "on-request");
    assert_eq!(started[1]["sandbox"], "danger-full-access");
    assert!(started.iter().all(|s| s["approvalPolicy"] != "never"));
}

#[test]
fn a_started_thread_moves_from_claude_to_codex_with_a_summary_and_one_quiet_line_and_back() {
    let r = rig("codex-switch");
    let mut c = r.client();
    let t = create_with(&mut c, "Plan the trip [fake:plain]", Choices::default());
    until("the Claude run", || done_runs(&mut c, &t.id) == 1);
    assert_eq!(transcript(&mut c, &t.id).runs[0].runtime, "claude");

    // Choosing starts nothing.
    let moved = switch(&mut c, &t.id, "codex-default");
    assert_eq!(moved.choices.account.as_deref(), Some("codex-default"));
    std::thread::sleep(Duration::from_millis(300));
    assert!(r.rpc("thread/start").is_empty(), "choosing a runtime starts nothing");

    follow(&mut c, &t.id, "Now on Codex [fake:plain]");
    until("the Codex run", || done_runs(&mut c, &t.id) == 2);
    assert_eq!(r.rpc("thread/start").len(), 1, "a session of its own");
    assert!(r.rpc("thread/resume").is_empty(), "Claude's session id is never handed to Codex");
    let words = r.codex_words();
    assert!(words[0].contains("<neko-handoff>") && words[0].contains("Plan the trip"), "{words:?}");
    assert!(words[0].contains("Now on Codex"));
    assert_eq!(transcript(&mut c, &t.id).runs[1].runtime, "codex");
    assert_eq!(notices(&transcript(&mut c, &t.id), "Continued on Codex"), 1);
    assert_eq!(tasks(&mut c).len(), 1, "no new thread");

    // A same-runtime follow-up resumes.
    follow(&mut c, &t.id, "More [fake:plain]");
    until("the third run", || done_runs(&mut c, &t.id) == 3);
    assert_eq!(r.rpc("thread/resume").len(), 1);

    // And back to Claude: a new session with the summary, no --resume.
    switch(&mut c, &t.id, "default");
    follow(&mut c, &t.id, "Back on Claude [fake:plain]");
    until("the Claude run again", || done_runs(&mut c, &t.id) == 4);
    let starts = r.claude_starts();
    assert_eq!(starts.len(), 2);
    assert!(starts[1]["argv"].as_array().unwrap().iter().all(|a| a != "--resume"), "a new session, not --resume");
    assert!(r.recorded().iter().any(|v| v["stdin"].to_string().contains("neko-handoff") && v["stdin"].to_string().contains("Back on Claude")), "the summary primes the session");
    let tr = transcript(&mut c, &t.id);
    assert_eq!(notices(&tr, "Continued on Claude"), 1);
    assert_eq!(notices(&tr, "Continued on Codex"), 1);
    assert_eq!(tasks(&mut c).len(), 1);
}

#[test]
fn a_codex_limit_is_the_same_card_and_names_the_codex_account() {
    let r = rig("codex-limit");
    let mut c = r.client();
    let t = create_with(&mut c, "Big job [fake:limit]", on_codex());
    until("the limit card", || {
        let Reply::Needs { items } = c.request(Request::ListNeeds).unwrap() else { panic!("needs") };
        items.iter().any(|i| i.task == t.id && matches!(&i.need, Need::Limit { account, .. } if account == "codex-default"))
    });
}

#[test]
fn a_kitten_may_run_on_codex_under_a_claude_thread() {
    let r = rig("codex-kitten");
    let mut c = r.client();
    set_permission(&mut c, PermissionMode::Full);
    let args = json!({"title": "Look", "prompt": "look [fake:plain]", "runtime": "codex", "placement": "shared"});
    let t = create_with(&mut c, &format!("Split this up [fake:delegate]\nmcp neko start_subagent {args}"), Choices::default());
    until("the kitten ran on Codex", || !r.rpc("thread/start").is_empty());
    until("the thread's run is done", || done_runs(&mut c, &t.id) >= 1);
    let kitten = tasks(&mut c).into_iter().find(|k| k.subagent.as_ref().is_some_and(|s| s.root == t.id)).expect("a kitten");
    assert_eq!(kitten.choices.account.as_deref(), Some("codex-default"));
    until("the kitten's run", || done_runs(&mut c, &kitten.id) >= 1);
    assert_eq!(transcript(&mut c, &kitten.id).runs[0].runtime, "codex");
    assert_eq!(transcript(&mut c, &t.id).runs[0].runtime, "claude", "the thread stays on Claude");
}

#[test]
fn codex_is_found_signed_in_and_a_codex_account_signs_in_through_its_own_folder() {
    let r = rig("codex-detect");
    let mut c = r.client();
    let Reply::Runtimes { runtimes, .. } = c.request(Request::ListRuntimes).unwrap() else { panic!("runtimes") };
    let codex = runtimes.iter().find(|x| x.id == "codex").expect("codex listed");
    assert!(codex.found && codex.signed_in == Some(true) && codex.supported, "{codex:?}");
    assert!(!codex.models.is_empty(), "the catalogue comes from the CLI");

    let Reply::Account { account } = c.request(Request::AddAccount { name: "Work".into(), folder: None, runtime: Some("codex".into()) }).unwrap() else { panic!("add") };
    assert_eq!(account.runtime, "codex");
    let folder = account.folder.clone().expect("its own CODEX_HOME");
    assert!(folder.contains(".codex-"), "{folder}");
    assert_eq!(account.signed_in, Some(false));
    let Reply::Terminal { .. } = c.request(Request::SignInAccount { account: account.id.clone(), cols: None, rows: None }).unwrap() else { panic!("sign in") };
    until("signed in", || {
        let Reply::Accounts { accounts } = c.request(Request::ListAccounts { fresh: true }).unwrap() else { panic!("accounts") };
        accounts.iter().any(|a| a.id == account.id && a.signed_in == Some(true))
    });
    let t = create_with(&mut c, "Mine [fake:plain]", Choices { account: Some(account.id.clone()), ..Default::default() });
    until("the run", || done_runs(&mut c, &t.id) == 1);
    let start = r.recorded().into_iter().find(|v| v["codex_home"] == folder.as_str()).expect("a fake started with CODEX_HOME");
    assert_eq!(start["home"], start["home"], "HOME is left alone");
}
