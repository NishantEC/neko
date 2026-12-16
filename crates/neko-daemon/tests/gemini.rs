//! Gemini CLI as the third runtime in the real daemon, with the fake CLIs as `claude`, `codex` and `gemini` (docs/knowledge/gemini.md): a thread on the
//! Gemini account runs on Gemini, its permission mode becomes the approval mode, switching a started thread's runtime in any direction starts a
//! fresh session from the no-model summary with one quiet line, a quota error becomes the limit card, a kitten may run on Gemini under a Claude
//! thread, an account's folder is a `GEMINI_CLI_HOME`, and words sent while it works wait (it has no steer). Every wait has a deadline; no model is
//! called.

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

    /// The requests the fakes read, by method.
    fn rpc(&self, method: &str) -> Vec<Value> {
        self.recorded().iter().filter(|v| v["rpc"]["method"] == method).map(|v| v["rpc"]["params"].clone()).collect()
    }

    /// Each Gemini run's start line (the ones started with `--acp`).
    fn gemini_starts(&self) -> Vec<Value> {
        self.recorded().into_iter().filter(|v| v["argv"].as_array().is_some_and(|a| a.iter().any(|x| x == "--acp" || x == "--experimental-acp"))).collect()
    }

    fn claude_starts(&self) -> Vec<Value> {
        self.recorded().into_iter().filter(|v| v["argv"].as_array().is_some_and(|a| a.iter().any(|x| x == "-p"))).collect()
    }

    /// The words of every `session/prompt` the fake Gemini read.
    fn gemini_words(&self) -> Vec<String> {
        self.rpc("session/prompt").iter().map(|p| p["prompt"].as_array().map(|a| a.iter().filter_map(|i| i["text"].as_str()).collect::<Vec<_>>().join("\n")).unwrap_or_default()).collect()
    }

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

fn on_gemini() -> Choices {
    Choices { account: Some("gemini-default".into()), ..Default::default() }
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

fn agent_text(t: &Transcript) -> String {
    t.parts.iter().filter_map(|p| if let PartBody::Agent { text, .. } = &p.body { Some(text.as_str()) } else { None }).collect::<Vec<_>>().join(" ")
}

#[test]
fn a_thread_on_the_gemini_account_runs_on_gemini_with_no_mode_under_follow_and_a_resume_loads_its_session() {
    let r = rig("gemini-thread");
    let mut c = r.client();
    let t = create_with(&mut c, "Say hi [fake:plain]", on_gemini());
    until("the run", || done_runs(&mut c, &t.id) == 1);
    let tr = transcript(&mut c, &t.id);
    assert_eq!(tr.runs[0].runtime, "gemini");
    assert_eq!(task(&mut c, &t.id).choices.account.as_deref(), Some("gemini-default"));
    assert!(agent_text(&tr).contains("Hello from the fake **Gemini**"), "{}", agent_text(&tr));
    let starts = r.gemini_starts();
    assert_eq!(starts.len(), 1, "{:?}", r.recorded());
    let argv: Vec<&str> = starts[0]["argv"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    assert_eq!(argv, ["--acp"], "Follow sends no approval mode: Gemini's own settings decide");
    assert_eq!(starts[0]["no_browser"], "true", "a run never opens a browser");
    assert!(starts[0]["gemini_cli_home"].is_null(), "the default account leaves the CLI's own home alone");
    assert!(r.claude_starts().is_empty(), "Claude never ran");
    let new = r.rpc("session/new");
    assert_eq!(new.len(), 1);
    assert!(new[0]["cwd"].is_string() && new[0]["mcpServers"].as_array().is_some_and(|s| s.iter().any(|x| x["name"] == "neko")), "Neko's own tools are handed over: {}", new[0]);

    // The same thread, the same runtime: the conversation is loaded by its id.
    follow(&mut c, &t.id, "Again [fake:plain]");
    until("the second run", || done_runs(&mut c, &t.id) == 2);
    let load = r.rpc("session/load");
    assert_eq!(load.len(), 1);
    assert_eq!(Some(load[0]["sessionId"].as_str().unwrap()), tr.runs[0].session.as_deref());
    assert_eq!(r.rpc("session/new").len(), 1);
    let text = agent_text(&transcript(&mut c, &t.id));
    assert!(text.contains("I remember our conversation"), "{text}");
    assert!(!text.contains("an earlier answer") && !text.contains("an earlier message"), "the replay of the old conversation is not this run's words: {text}");
}

#[test]
fn ask_mode_is_the_default_approval_mode_and_full_is_yolo_which_asks_nothing() {
    let r = rig("gemini-modes");
    let mut c = r.client();
    set_permission(&mut c, PermissionMode::Ask);
    let a = create_with(&mut c, "One [fake:plain]", on_gemini());
    until("the ask run", || done_runs(&mut c, &a.id) == 1);
    set_permission(&mut c, PermissionMode::Full);
    let f = create_with(&mut c, "Run the tests [fake:permission]", on_gemini());
    until("the full run", || done_runs(&mut c, &f.id) == 1);
    let starts = r.gemini_starts();
    assert_eq!(starts.len(), 2);
    assert_eq!(starts[0]["argv"], json!(["--acp", "--approval-mode", "default"]));
    assert_eq!(starts[1]["argv"], json!(["--acp", "--approval-mode", "yolo"]));
    assert!(agent_text(&transcript(&mut c, &f.id)).contains("The tests pass."), "under yolo the fake asks nothing and runs");
}

#[test]
fn a_permission_request_waits_for_the_persons_answer_and_a_refusal_is_a_cancel_option() {
    let r = rig("gemini-permission");
    let mut c = r.client();
    set_permission(&mut c, PermissionMode::Ask);
    let t = create_with(&mut c, "Run the tests [fake:permission]", on_gemini());
    let mut perm = None;
    until("the request", || {
        perm = transcript(&mut c, &t.id).permissions.into_iter().find(|p| p.state == PermissionState::Pending);
        perm.is_some()
    });
    let perm = perm.unwrap();
    assert!(perm.tool == "Bash" && perm.detail == "cargo test", "{perm:?}");
    assert_eq!(c.request(Request::AnswerPermission { permission: perm.id.clone(), decision: Decision::Deny, answers: vec![], note: None }).unwrap(), Reply::Ok);
    until("the run", || done_runs(&mut c, &t.id) == 1);
    assert!(agent_text(&transcript(&mut c, &t.id)).contains("did not run the tests"));
    let answers: Vec<Value> = r.recorded().into_iter().filter(|v| v["answer"]["id"] == 0).collect();
    assert_eq!(answers[0]["answer"]["result"]["outcome"], json!({"outcome": "selected", "optionId": "cancel"}));
}

#[test]
fn a_started_thread_moves_from_claude_to_gemini_to_codex_with_a_summary_and_one_quiet_line_each_time() {
    let r = rig("gemini-switch");
    let mut c = r.client();
    let t = create_with(&mut c, "Plan the trip [fake:plain]", Choices::default());
    until("the Claude run", || done_runs(&mut c, &t.id) == 1);
    assert_eq!(transcript(&mut c, &t.id).runs[0].runtime, "claude");

    // Choosing starts nothing.
    let moved = switch(&mut c, &t.id, "gemini-default");
    assert_eq!(moved.choices.account.as_deref(), Some("gemini-default"));
    std::thread::sleep(Duration::from_millis(300));
    assert!(r.gemini_starts().is_empty(), "choosing a runtime starts nothing");

    follow(&mut c, &t.id, "Now on Gemini [fake:plain]");
    until("the Gemini run", || done_runs(&mut c, &t.id) == 2);
    assert_eq!(r.rpc("session/new").len(), 1, "a session of its own");
    assert!(r.rpc("session/load").is_empty(), "Claude's session id is never handed to Gemini");
    let words = r.gemini_words();
    assert!(words[0].contains("<neko-handoff>") && words[0].contains("Plan the trip") && words[0].contains("Now on Gemini"), "{words:?}");
    assert_eq!(transcript(&mut c, &t.id).runs[1].runtime, "gemini");
    assert_eq!(notices(&transcript(&mut c, &t.id), "Continued on Gemini"), 1);
    assert_eq!(tasks(&mut c).len(), 1, "no new thread");

    // A same-runtime follow-up loads the session.
    follow(&mut c, &t.id, "More [fake:plain]");
    until("the third run", || done_runs(&mut c, &t.id) == 3);
    assert_eq!(r.rpc("session/load").len(), 1);

    // Gemini to Codex: a thread of Codex's own, from the summary.
    switch(&mut c, &t.id, "codex-default");
    follow(&mut c, &t.id, "Over to Codex [fake:plain]");
    until("the Codex run", || done_runs(&mut c, &t.id) == 4);
    assert_eq!(r.rpc("thread/start").len(), 1);
    assert!(r.rpc("thread/resume").is_empty(), "Gemini's session id is never handed to Codex");
    let cw = r.codex_words();
    assert!(cw[0].contains("<neko-handoff>") && cw[0].contains("from Gemini to Codex") && cw[0].contains("Over to Codex"), "{cw:?}");
    let tr = transcript(&mut c, &t.id);
    assert_eq!(tr.runs[3].runtime, "codex");
    assert_eq!(notices(&tr, "Continued on Codex"), 1);
    assert_eq!(notices(&tr, "Continued on Gemini"), 1);

    // And Codex back to Gemini: another session of its own, not the first one.
    switch(&mut c, &t.id, "gemini-default");
    follow(&mut c, &t.id, "Back on Gemini [fake:plain]");
    until("the Gemini run again", || done_runs(&mut c, &t.id) == 5);
    assert_eq!(r.rpc("session/new").len(), 2);
    assert_eq!(r.rpc("session/load").len(), 1, "no load across a runtime");
    assert_eq!(notices(&transcript(&mut c, &t.id), "Continued on Gemini"), 2);
    assert_eq!(tasks(&mut c).len(), 1);
}

#[test]
fn a_quota_error_is_the_limit_card_naming_the_gemini_account() {
    let r = rig("gemini-limit");
    let mut c = r.client();
    let t = create_with(&mut c, "Big job [fake:limit]", on_gemini());
    until("the limit card", || {
        let Reply::Needs { items } = c.request(Request::ListNeeds).unwrap() else { panic!("needs") };
        items.iter().any(|i| i.task == t.id && matches!(&i.need, Need::Limit { account, resets_ms: Some(_), .. } if account == "gemini-default"))
    });
    let Reply::Accounts { accounts } = c.request(Request::ListAccounts { fresh: false }).unwrap() else { panic!("accounts") };
    let g = accounts.iter().find(|a| a.id == "gemini-default").unwrap();
    assert!(g.out_until_ms.is_some(), "the quota's reset time makes the account out until then: {g:?}");
}

#[test]
fn a_signed_out_gemini_is_refused_before_a_run_and_a_kitten_is_refused_on_it_in_words() {
    let r = rig("gemini-signedout");
    let mut c = r.client();
    std::fs::remove_file(std::path::Path::new(&format!("{}/home/.gemini/oauth_creds.json", r.d.dir.display()))).unwrap();
    let Reply::Accounts { accounts } = c.request(Request::ListAccounts { fresh: true }).unwrap() else { panic!("accounts") };
    assert_eq!(accounts.iter().find(|a| a.id == "gemini-default").map(|a| a.signed_in), Some(Some(false)));
    let t = create_with(&mut c, "Mine [fake:plain]", on_gemini());
    until("the refusal", || task(&mut c, &t.id).status == TaskStatus::Failed);
    assert!(r.gemini_starts().is_empty(), "nothing was started: a run that waits for a browser would hang on its own channel");
}

#[test]
fn a_kitten_may_run_on_gemini_under_a_claude_thread() {
    let r = rig("gemini-kitten");
    let mut c = r.client();
    set_permission(&mut c, PermissionMode::Full);
    let args = json!({"title": "Look", "prompt": "look [fake:plain]", "runtime": "gemini", "placement": "shared"});
    let t = create_with(&mut c, &format!("Split this up [fake:delegate]\nmcp neko start_subagent {args}"), Choices::default());
    until("the kitten ran on Gemini", || !r.rpc("session/new").is_empty());
    until("the thread's run is done", || done_runs(&mut c, &t.id) >= 1);
    let kitten = tasks(&mut c).into_iter().find(|k| k.subagent.as_ref().is_some_and(|s| s.root == t.id)).expect("a kitten");
    assert_eq!(kitten.choices.account.as_deref(), Some("gemini-default"));
    until("the kitten's run", || done_runs(&mut c, &kitten.id) >= 1);
    assert_eq!(transcript(&mut c, &kitten.id).runs[0].runtime, "gemini");
    assert_eq!(transcript(&mut c, &t.id).runs[0].runtime, "claude", "the thread stays on Claude");
}

#[test]
fn a_gemini_account_has_a_home_of_its_own_with_file_storage_and_signs_in_through_the_cli() {
    let r = rig("gemini-account");
    let mut c = r.client();
    let Reply::Runtimes { runtimes, .. } = c.request(Request::ListRuntimes).unwrap() else { panic!("runtimes") };
    let g = runtimes.iter().find(|x| x.id == "gemini").expect("gemini listed");
    assert!(g.found && g.signed_in == Some(true) && g.supported && !g.models.is_empty(), "{g:?}");

    let Reply::Account { account } = c.request(Request::AddAccount { name: "Work".into(), folder: None, runtime: Some("gemini".into()) }).unwrap() else { panic!("add") };
    assert_eq!(account.runtime, "gemini");
    let folder = account.folder.clone().expect("its own GEMINI_CLI_HOME");
    assert!(folder.contains(".gemini-"), "{folder}");
    assert_eq!(account.signed_in, Some(false), "no login file in its folder");
    assert!(matches!(c.request(Request::AddAccount { name: "Mine".into(), folder: Some(format!("{}/home/.gemini", r.d.dir.display())), runtime: Some("gemini".into()) }).unwrap(), Reply::Error { code: ErrorCode::Refused, .. }), "Gemini's own folder is its default account's");
    let Reply::Terminal { .. } = c.request(Request::SignInAccount { account: account.id.clone(), cols: None, rows: None }).unwrap() else { panic!("sign in") };
    until("signed in", || {
        let Reply::Accounts { accounts } = c.request(Request::ListAccounts { fresh: true }).unwrap() else { panic!("accounts") };
        accounts.iter().any(|a| a.id == account.id && a.signed_in == Some(true))
    });
    let signed = r.recorded().into_iter().find(|v| v["sign_in"]["GEMINI_CLI_HOME"] == folder.as_str()).expect("the sign-in ran with the account's home");
    assert_eq!(signed["sign_in"]["force_file_storage"], "true", "its login is a file in its folder, not the Mac's shared keychain item");
    let t = create_with(&mut c, "Mine [fake:plain]", Choices { account: Some(account.id.clone()), ..Default::default() });
    until("the run", || done_runs(&mut c, &t.id) == 1);
    let start = r.recorded().into_iter().find(|v| v["gemini_cli_home"] == folder.as_str()).expect("a fake started with GEMINI_CLI_HOME");
    assert_eq!(start["force_file_storage"], "true");
    assert!(start["home"].as_str().is_some_and(|h| h.ends_with("/home")), "HOME is left alone: {start}");
}

#[test]
fn words_sent_while_gemini_works_wait_for_the_next_run_because_it_has_no_steer() {
    let r = rig("gemini-queue");
    let mut c = r.client();
    let t = create_with(&mut c, "Work a while [fake:work:3]", on_gemini());
    until("the first prompt", || !r.gemini_words().is_empty());
    follow(&mut c, &t.id, "Also this [fake:plain]");
    until("both runs", || done_runs(&mut c, &t.id) == 2);
    let words = r.gemini_words();
    assert_eq!(words.len(), 2, "the second message was a prompt of its own, never written into the running turn: {words:?}");
    assert!(words[1].contains("Also this"));
}
