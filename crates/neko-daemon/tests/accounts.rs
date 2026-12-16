//! Claude accounts in the real daemon, with the fake CLI as `claude` (docs/knowledge/accounts.md): an account's folder reaches a run as
//! `CLAUDE_CONFIG_DIR` (never as HOME), signed in or not is what the CLI says, a thread's account may change at any time and its next run
//! then starts a session of its own from a summary (same-account runs still resume), a usage limit becomes a card that offers each other
//! signed-in account, and Continue goes on in the same thread, only when asked. Every wait has a deadline; no model is called.

mod support;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use neko_protocol::accounts::{Account, AccountChoice};
use neko_protocol::client::Client;
use neko_protocol::*;
use serde_json::Value;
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
    dir: PathBuf,
    record: PathBuf,
}

fn rig(name: &str) -> Rig {
    let dir = temp_dir(name);
    let record = dir.join("record.jsonl");
    let r = record.to_string_lossy().into_owned();
    Rig { d: Daemon::start_with(dir.clone(), &[("NEKO_FAKE_RECORD", &r)]), dir, record }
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

    /// Each run's start line (the ones with `-p`).
    fn starts(&self) -> Vec<Value> {
        self.recorded().into_iter().filter(|v| v["argv"].as_array().is_some_and(|a| a.iter().any(|x| x == "-p"))).collect()
    }

    fn home(&self) -> String {
        home_of(&self.dir).to_string_lossy().into_owned()
    }
}

fn accounts(c: &mut Client, fresh: bool) -> Vec<Account> {
    match c.request(Request::ListAccounts { fresh }).unwrap() {
        Reply::Accounts { accounts } => accounts,
        r => panic!("accounts: {r:?}"),
    }
}

fn add(c: &mut Client, name: &str) -> Account {
    match c.request(Request::AddAccount { name: name.into(), folder: None, runtime: None }).unwrap() {
        Reply::Account { account } => account,
        r => panic!("add: {r:?}"),
    }
}

fn task(c: &mut Client, id: &TaskId) -> Task {
    match c.request(Request::GetTask { task: id.clone() }).unwrap() {
        Reply::Task { task } => task,
        r => panic!("task: {r:?}"),
    }
}

fn create_with(c: &mut Client, words: &str, choices: Choices) -> Task {
    match c.request(Request::CreateTask { crew: None, words: words.into(), workspace: None, in_folder: false, from_branch: None, choices }).unwrap() {
        Reply::Task { task } => task,
        r => panic!("create: {r:?}"),
    }
}

fn create(c: &mut Client, words: &str) -> Task {
    create_with(c, words, Choices::default())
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

fn has_done_run(c: &mut Client, id: &TaskId) -> bool {
    transcript(c, id).runs.iter().any(|x| x.status == RunStatus::Done)
}

fn limit_card(c: &mut Client, id: &TaskId) -> Option<(String, Vec<AccountChoice>)> {
    let Reply::Needs { items } = c.request(Request::ListNeeds).unwrap() else { panic!("needs") };
    items.into_iter().find(|i| &i.task == id).and_then(|i| match i.need {
        Need::Limit { account, options, .. } => Some((account, options)),
        _ => None,
    })
}

fn refused(r: Reply) -> bool {
    matches!(r, Reply::Error { code: ErrorCode::Refused, .. })
}

fn tasks_len(c: &mut Client) -> usize {
    match c.request(Request::ListTasks).unwrap() {
        Reply::Tasks { tasks } => tasks.len(),
        r => panic!("tasks: {r:?}"),
    }
}

#[test]
fn an_account_is_added_signed_in_through_the_cli_and_its_folder_reaches_a_run_as_claude_config_dir_never_home() {
    let r = rig("accounts-env");
    let mut c = r.client();
    let list = accounts(&mut c, false);
    assert_eq!(list.len(), 3, "Claude's default, Codex's and Gemini's, each with no folder");
    assert_eq!((list[1].id.as_str(), list[2].id.as_str()), ("codex-default", "gemini-default"));
    assert!(list[0].is_default() && list[0].folder.is_none() && list[0].name == "Default");

    let personal = add(&mut c, "Personal");
    let want = format!("{}/.claude-personal", r.home());
    assert_eq!(personal.folder.as_deref(), Some(want.as_str()), "~/.claude-<slug>, made empty");
    assert!(std::path::Path::new(&want).is_dir());
    assert_eq!(accounts(&mut c, true).iter().find(|a| a.id == personal.id).map(|a| a.signed_in), Some(Some(false)), "the CLI said so: its folder has no login");
    assert!(matches!(c.request(Request::AddAccount { name: "personal".into(), folder: None, runtime: None }).unwrap(), Reply::Error { code: ErrorCode::InvalidName, .. }), "names are unique without case");
    assert!(refused(c.request(Request::AddAccount { name: "Mine".into(), folder: Some(format!("{}/.claude", r.home())), runtime: None }).unwrap()), "Claude Code's own folder is the Default account");

    // A thread on the account that is not signed in is held, never run.
    let held = create_with(&mut c, "Hold [fake:plain]", Choices { account: Some(personal.id.clone()), ..Default::default() });
    std::thread::sleep(Duration::from_millis(500));
    assert!(r.starts().is_empty(), "nothing ran on an account with no sign-in yet");
    let _ = held;

    // Signing in: a terminal of the daemon's own runs the CLI's login for that folder.
    let Reply::Terminal { terminal } = c.request(Request::SignInAccount { account: personal.id.clone(), cols: Some(80), rows: Some(24) }).unwrap() else { panic!("sign in") };
    assert_eq!(terminal.kind, TerminalKind::SignIn);
    until("the fake's login", || r.recorded().iter().any(|v| v["auth_login"]["CLAUDE_CONFIG_DIR"] == want.as_str()));
    until("signed in", || accounts(&mut c, true).iter().any(|a| a.id == personal.id && a.signed_in == Some(true)));

    // A thread made on it runs with the variable, and HOME is the daemon's own.
    let u = create_with(&mut c, "Mine [fake:plain]", Choices { account: Some(personal.id.clone()), ..Default::default() });
    until("the run", || has_done_run(&mut c, &u.id));
    assert_eq!(task(&mut c, &u.id).choices.account.as_deref(), Some(personal.id.as_str()));
    let start = r.starts().into_iter().find(|v| v["config_dir"] == want.as_str()).expect("a run with the account's folder");
    assert_eq!(start["home"], r.home().as_str(), "HOME is never changed");

    // A run on the default account has no variable at all, and its thread is pinned there.
    let d = create(&mut c, "Plain [fake:plain]");
    until("the default run", || has_done_run(&mut c, &d.id));
    assert_eq!(task(&mut c, &d.id).choices.account.as_deref(), Some("default"), "pinned at its first run");
    assert!(r.starts().iter().any(|v| v["config_dir"].is_null()), "the default account passes no CLAUDE_CONFIG_DIR");

    // A same-account follow-up resumes the conversation, as always.
    let Reply::Sent { .. } = c.request(Request::FollowUp { task: d.id.clone(), words: "Again [fake:plain]".into(), answering: None, mode: None }).unwrap() else { panic!("follow-up") };
    until("the second default run", || done_runs(&mut c, &d.id) == 2);
    assert!(r.starts().last().unwrap()["argv"].as_array().unwrap().iter().any(|a| a == "--resume"), "the same account resumes");

    // A started thread may change account at any time: nothing runs by itself, and the next message starts a session of its own on the
    // new account, from a summary (a conversation lives in its account's folder), with one quiet line in the transcript.
    let Reply::Task { task: moved } = c.request(Request::SetAccount { task: d.id.clone(), account: personal.id.clone() }).unwrap() else { panic!("set account") };
    assert_eq!(moved.choices.account.as_deref(), Some(personal.id.as_str()));
    let count = r.starts().len();
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(r.starts().len(), count, "choosing an account starts nothing");
    let Reply::Sent { .. } = c.request(Request::FollowUp { task: d.id.clone(), words: "On Personal now [fake:plain]".into(), answering: None, mode: None }).unwrap() else { panic!("follow-up") };
    until("the run on Personal", || done_runs(&mut c, &d.id) == 3);
    let handoff = r.starts().pop().unwrap();
    assert_eq!(handoff["config_dir"], want.as_str());
    assert!(handoff["argv"].as_array().unwrap().iter().all(|a| a != "--resume"), "a new session, not --resume");
    assert!(handoff["prompt"].as_str().is_none_or(|p| !p.contains("[fake:limit]")));
    assert!(transcript(&mut c, &d.id).parts.iter().any(|p| matches!(&p.body, PartBody::Notice { text, .. } if text == "Continued on Personal")));
    let Reply::Sent { .. } = c.request(Request::FollowUp { task: d.id.clone(), words: "And again [fake:plain]".into(), answering: None, mode: None }).unwrap() else { panic!("follow-up") };
    until("the next run on Personal", || done_runs(&mut c, &d.id) == 4);
    let next = r.starts().pop().unwrap();
    assert!(next["argv"].as_array().unwrap().iter().any(|a| a == "--resume") && next["config_dir"] == want.as_str(), "the new session is resumed from then on");
    assert_eq!(transcript(&mut c, &d.id).parts.iter().filter(|p| matches!(&p.body, PartBody::Notice { text, .. } if text.starts_with("Continued on"))).count(), 1, "one line, where it switched");

    // An account with threads (or the default one) is not removed.
    assert!(refused(c.request(Request::RemoveAccount { account: personal.id.clone() }).unwrap()), "threads are on it");
    assert!(refused(c.request(Request::RemoveAccount { account: "default".into() }).unwrap()));
}

#[test]
fn a_usage_limit_is_a_card_that_offers_the_other_signed_in_accounts_and_continue_goes_on_in_the_same_thread_only_when_asked() {
    let r = rig("accounts-limit");
    let mut c = r.client();
    let personal = add(&mut c, "Personal");

    let t = create(&mut c, "Fix the build [fake:limit]");
    until("the limit card", || limit_card(&mut c, &t.id).is_some());
    let (account, options) = limit_card(&mut c, &t.id).unwrap();
    assert_eq!(account, "default");
    assert!(options.is_empty(), "Personal is not signed in: nothing to offer yet");
    assert!(refused(c.request(Request::ContinueOnAccount { task: t.id.clone(), account: personal.id.clone() }).unwrap()), "an account that is not signed in is refused");

    // Signed in: the card now has one button for it. Nothing starts by itself.
    let Reply::Terminal { .. } = c.request(Request::SignInAccount { account: personal.id.clone(), cols: None, rows: None }).unwrap() else { panic!("sign in") };
    until("signed in", || accounts(&mut c, true).iter().any(|a| a.id == personal.id && a.signed_in == Some(true)));
    until("the option", || limit_card(&mut c, &t.id).is_some_and(|(_, o)| o.iter().any(|x| x.id == personal.id)));
    assert_eq!(r.starts().len(), 1, "no run began by itself");
    assert!(refused(c.request(Request::ContinueOnAccount { task: t.id.clone(), account: "default".into() }).unwrap()), "the account that is out is not offered");

    // Continue: the same thread, no new one.
    let Reply::Task { task: same } = c.request(Request::ContinueOnAccount { task: t.id.clone(), account: personal.id.clone() }).unwrap() else { panic!("continue") };
    assert_eq!(same.id, t.id, "the same thread goes on");
    assert_eq!(same.choices.account.as_deref(), Some(personal.id.as_str()));
    until("the run on Personal", || has_done_run(&mut c, &t.id));
    assert_eq!(tasks_len(&mut c), 1, "no new thread");
    let want = personal.folder.clone().unwrap();
    let starts = r.starts();
    assert_eq!(starts.len(), 2, "the summary's own [fake:limit] is not played again");
    assert_eq!(starts[1]["config_dir"], want.as_str(), "the run has CLAUDE_CONFIG_DIR");
    assert!(starts[1]["argv"].as_array().unwrap().iter().all(|a| a != "--resume"), "a summary, not --resume: a conversation cannot cross folders");
    let tr = transcript(&mut c, &t.id);
    assert!(tr.parts.iter().any(|p| matches!(&p.body, PartBody::Notice { text, .. } if text == "Continued on Personal")), "{:?}", tr.parts);
    assert!(tr.runs.len() == 2 && tr.runs.iter().all(|x| x.workdir == tr.runs[0].workdir), "the same folder");
    assert!(limit_card(&mut c, &t.id).is_none(), "the card is answered");
}
