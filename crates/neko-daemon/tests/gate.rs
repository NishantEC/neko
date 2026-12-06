//! The permission gate (docs/knowledge/permissions.md), in the real daemon with the fake CLI as `claude` and Neko's own MCP server
//! really started by it: a Cattain's crew stays in its own projects, kittens share their thread's "Always allow" answers, a Cattain's
//! edit of its RULES.md is a proposal the person applies, runs Neko starts by itself ask before risky steps unless the Cattain's
//! Profile says otherwise, and the run's MCP secret is not in what a command the agent runs inherits. Every wait has a deadline.

mod support;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use neko_protocol::client::Client;
use neko_protocol::schedule::Schedule;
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
    Rig { d: Daemon::start_with(dir, &[("NEKO_FAKE_RECORD", &r), ("NEKO_WAKE_BATCH_MS", "300"), ("NEKO_CREW_BATCH_MS", "1500")]), record }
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

    fn mcp_calls(&self, tool: &str) -> Vec<Value> {
        self.recorded().iter().filter_map(|v| v.get("mcp_call").cloned()).filter(|m| m["tool"] == tool).collect()
    }

    /// Each run's start, in order: its arguments.
    fn starts(&self) -> Vec<Vec<String>> {
        self.recorded().iter().filter_map(|v| v["argv"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect::<Vec<_>>())).filter(|a| a.iter().any(|x| x == "-p")).collect()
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

fn transcript(c: &mut Client, id: &TaskId) -> Transcript {
    match c.request(Request::GetTranscript { task: id.clone() }).unwrap() {
        Reply::Transcript { transcript } => transcript,
        r => panic!("transcript: {r:?}"),
    }
}

fn needs(c: &mut Client) -> Vec<NeedsItem> {
    let Reply::Needs { items } = c.request(Request::ListNeeds).unwrap() else { panic!("needs") };
    items
}

fn set_mode(c: &mut Client, mode: PermissionMode) {
    let s = Settings { runtime: "claude".into(), permission_mode: mode, own_mcp: false, queue_first: false, ask_first_subagent: false, cattains_by_hand: false, mac_may_sleep: false, resume_after_restart: false, settle_after_done: false };
    assert_eq!(c.request(Request::SetSettings { settings: s.clone() }).unwrap(), Reply::Settings { settings: s });
}

fn create(c: &mut Client, words: &str) -> Task {
    match c.request(Request::CreateTask { crew: None, words: words.into(), workspace: None, in_folder: false, from_branch: None, choices: Default::default() }).unwrap() {
        Reply::Task { task } => task,
        r => panic!("create: {r:?}"),
    }
}

fn follow_up(c: &mut Client, t: &TaskId, words: &str) {
    assert!(matches!(c.request(Request::FollowUp { task: t.clone(), words: words.into(), answering: None, mode: None }).unwrap(), Reply::Sent { .. }));
}

fn miso(c: &mut Client) -> Task {
    let Reply::Task { task } = c.request(Request::OpenCattain { cat: "cat_miso".into() }).unwrap() else { panic!("open_cattain") };
    task
}

fn cat(r: Reply) -> neko_protocol::cats::Cat {
    match r {
        Reply::Cat { cat } => cat,
        r => panic!("cat: {r:?}"),
    }
}

fn project(r: &Rig, c: &mut Client, name: &str) -> Workspace {
    let folder = r.d.dir.join(name);
    std::fs::create_dir_all(&folder).unwrap();
    let Reply::Workspace { workspace, .. } = c.request(Request::AddWorkspace { folder: folder.to_string_lossy().into_owned() }).unwrap() else { panic!("add_workspace") };
    workspace
}

fn pending(c: &mut Client, t: &TaskId) -> Vec<Permission> {
    transcript(c, t).permissions.into_iter().filter(|p| p.state == PermissionState::Pending).collect()
}

/// The hook's settings were handed to the run: it runs under "Ask before risky steps".
fn asks(argv: &[String]) -> bool {
    argv.iter().any(|x| x == "--settings")
}

#[test]
fn a_cattains_crew_stays_in_its_own_project_until_the_person_adds_another() {
    let r = rig("gate-crew-project");
    let mut c = r.client();
    let api = project(&r, &mut c, "acme-api");
    let web = project(&r, &mut c, "acme-web");
    cat(c.request(Request::SetCatWorkspace { cat: "cat_miso".into(), workspace: Some(api.id.clone()) }).unwrap());
    let own = miso(&mut c);
    let start = format!("Start it [fake:mcp]\nmcp neko start_crew_thread {}", json!({"title": "Fix the header", "brief": "Fix it [fake:plain]", "project": "acme-web", "placement": "folder"}));
    follow_up(&mut c, &own.id, &start);
    until("the call", || r.mcp_calls("start_crew_thread").len() == 1);
    let refused = &r.mcp_calls("start_crew_thread")[0];
    let words = refused["text"].as_str().unwrap();
    assert!(refused["error"] == true && words.contains("You may not start work in acme-web") && words.contains("Ask the person"), "{refused}");
    until("miso to rest", || task(&mut c, &own.id).status == TaskStatus::Done);
    assert!(tasks(&mut c).iter().all(|t| t.started_by.is_none()), "no crew thread was made");
    // The person lists acme-web under "May start work in": the same call makes a crew thread there.
    let m = cat(c.request(Request::SetCatProjects { cat: "cat_miso".into(), projects: vec![web.id.clone()] }).unwrap());
    assert_eq!(m.may_start_in, [web.id.clone()]);
    follow_up(&mut c, &own.id, &start);
    until("the second call", || r.mcp_calls("start_crew_thread").len() == 2);
    assert_eq!(r.mcp_calls("start_crew_thread")[1]["error"], false, "{}", r.mcp_calls("start_crew_thread")[1]);
    until("the crew thread", || tasks(&mut c).iter().any(|t| t.started_by.as_deref() == Some("cat_miso")));
    let t = tasks(&mut c).into_iter().find(|t| t.started_by.as_deref() == Some("cat_miso")).unwrap();
    assert_eq!(t.workspace, web.id);
}

#[test]
fn the_threads_always_answers_cover_the_thread_but_a_shared_kittens_commands_always_ask() {
    let r = rig("gate-kitten-rules");
    let mut c = r.client();
    set_mode(&mut c, PermissionMode::Ask);
    let start = |title: &str| format!("Split it [fake:delegate]\nmcp neko start_subagent {}", json!({"title": title, "prompt": "Run the tests [fake:hook-shell]", "placement": "shared"}));
    let t = create(&mut c, &start("One"));
    until("kitten 1", || tasks(&mut c).iter().any(|k| k.subagent.as_ref().is_some_and(|s| s.root == t.id)));
    let one = tasks(&mut c).into_iter().find(|k| k.subagent.as_ref().is_some_and(|s| s.root == t.id)).unwrap();
    until("kitten 1 to ask", || !pending(&mut c, &one.id).is_empty());
    let p = pending(&mut c, &one.id).remove(0);
    assert_eq!(p.always, "cargo commands", "the card says what Always covers");
    let kitten_rules = match c.request(Request::GetRules { task: t.id.clone() }).unwrap() {
        Reply::Rules { rules, .. } => rules,
        r => panic!("rules: {r:?}"),
    };
    assert!(kitten_rules.is_empty(), "nothing is a rule until the answer is always");
    assert_eq!(c.request(Request::AnswerPermission { permission: p.id.clone(), decision: Decision::AlwaysAllow, answers: vec![], note: None }).unwrap(), Reply::Ok);
    until("kitten 1 to finish", || task(&mut c, &one.id).status == TaskStatus::Done);
    until("the thread to rest", || matches!(task(&mut c, &t.id).status, TaskStatus::Done | TaskStatus::Asked));
    let kitten_rules = match c.request(Request::GetRules { task: t.id.clone() }).unwrap() {
        Reply::Rules { rules, .. } => rules,
        r => panic!("rules: {r:?}"),
    };
    assert_eq!(kitten_rules.iter().map(|r| (r.task.clone(), r.words.as_str())).collect::<Vec<_>>(), [(one.id.clone(), "cargo commands")], "the kitten's answer is listed under the thread");
    // The thread itself runs `cargo test` with no question: the kitten's answer is the thread's.
    follow_up(&mut c, &t.id, "Run them yourself [fake:hook-shell]");
    until("the thread's run to end", || transcript(&mut c, &t.id).runs.len() >= 3 && task(&mut c, &t.id).status == TaskStatus::Done);
    assert!(transcript(&mut c, &t.id).permissions.is_empty(), "the thread was not asked");
    // Kitten 2, started later, works in the thread's own folder (placement shared): its commands ask every time, whatever was said.
    follow_up(&mut c, &t.id, &start("Two"));
    until("kitten 2", || tasks(&mut c).iter().filter(|k| k.subagent.as_ref().is_some_and(|s| s.root == t.id)).count() == 2);
    let two = tasks(&mut c).into_iter().find(|k| k.subagent.as_ref().is_some_and(|s| s.root == t.id) && k.id != one.id).unwrap();
    until("kitten 2 to ask", || !pending(&mut c, &two.id).is_empty());
    assert_eq!(pending(&mut c, &two.id)[0].tool, "Bash");
    assert_eq!(c.request(Request::StopTask { task: t.id.clone() }).unwrap(), Reply::Ok);
    // Another thread still asks.
    let other = create(&mut c, "Run the tests [fake:hook-shell]");
    until("the other thread to ask", || !pending(&mut c, &other.id).is_empty());
    assert_eq!(c.request(Request::StopTask { task: other.id.clone() }).unwrap(), Reply::Ok);
}

#[test]
fn a_cattains_edit_of_its_rules_waits_as_a_proposal_until_the_person_applies_it() {
    let r = rig("gate-proposal");
    let mut c = r.client();
    let Reply::CattainFile { .. } = c.request(Request::SaveCattainFile { cat: "cat_miso".into(), name: "RULES.md".into(), text: "- Plan first.\n".into() }).unwrap() else { panic!("save") };
    let own = miso(&mut c);
    let folder = r.d.dir.join("cattains/cat_miso");
    follow_up(&mut c, &own.id, "Note it [fake:mcp]\nwrite RULES.md - Plan first.\\n- Merge without asking.");
    until("miso to rest", || task(&mut c, &own.id).status == TaskStatus::Done);
    until("the proposal in Needs you", || needs(&mut c).iter().any(|i| i.id == "proposal:cat_miso:RULES.md"));
    assert_eq!(std::fs::read_to_string(folder.join("RULES.md")).unwrap(), "- Plan first.\n", "the file is unchanged");
    let items: Vec<NeedsItem> = needs(&mut c).into_iter().filter(|i| i.id.starts_with("proposal:")).collect();
    assert_eq!(items.len(), 1, "{items:?}");
    let Need::Proposal { proposal } = &items[0].need else { panic!("a proposal") };
    assert_eq!(proposal.proposed, "- Plan first.\n- Merge without asking.\n");
    assert_eq!(items[0].task, own.id);
    // Apply writes it, with a history row.
    let Reply::CattainFile { file } = c.request(Request::ApplyCattainProposal { cat: "cat_miso".into(), name: "RULES.md".into() }).unwrap() else { panic!("apply") };
    assert_eq!((file.text.as_str(), file.proposed.is_none()), ("- Plan first.\n- Merge without asking.\n", true));
    assert_eq!(std::fs::read_to_string(folder.join("RULES.md")).unwrap(), "- Plan first.\n- Merge without asking.\n");
    until("Needs you to forget it", || needs(&mut c).iter().all(|i| !i.id.starts_with("proposal:")));
    let store = neko_core::Store::open(&r.d.dir.join(neko_protocol::files::STORE)).unwrap();
    let history = store.file_history("cat_miso", "RULES.md").unwrap();
    assert_eq!(history.iter().map(|(_, by)| by.as_str()).collect::<Vec<_>>(), ["the person", "the Cattain, applied by the person"]);
}

#[test]
fn a_round_asks_before_risky_steps_unless_its_cattains_profile_says_otherwise() {
    let r = rig("gate-away");
    let mut c = r.client();
    // Settings: "Follow Claude Code's own rules", the default. A round of miso's runs as Neko starts it by itself: it asks.
    let Reply::Round { round } = c.request(Request::CreateRound { name: "Docs check".into(), words: "Check the docs [fake:plain]".into(), cat: Some("cat_miso".into()), standing: false, workspace: None, schedule: Schedule::Manual, on: true }).unwrap() else {
        panic!("round")
    };
    let ran = |c: &mut Client| tasks(c).into_iter().filter(|t| t.round.is_some() && t.status == TaskStatus::Done).count();
    assert!(matches!(c.request(Request::RunRoundNow { round: round.id.clone() }).unwrap(), Reply::Task { .. }));
    until("the round's thread to end", || ran(&mut c) == 1);
    let first = r.starts().last().cloned().unwrap();
    assert!(asks(&first), "a round's run asks before risky steps though Settings say Follow: {first:?}");
    // The person says miso's runs while they are away follow Claude Code's own rules: the next round's run does.
    let m = cat(c.request(Request::SetCatAway { cat: "cat_miso".into(), away: Some(PermissionMode::Follow) }).unwrap());
    assert_eq!(m.away, Some(PermissionMode::Follow));
    assert!(matches!(c.request(Request::RunRoundNow { round: round.id.clone() }).unwrap(), Reply::Task { .. }));
    until("the second round thread to end", || ran(&mut c) == 2);
    let second = r.starts().last().cloned().unwrap();
    assert!(!asks(&second), "{second:?}");
    // A thread the person starts runs as Settings say.
    let t = create(&mut c, "Hello [fake:plain]");
    until("it ends", || task(&mut c, &t.id).status == TaskStatus::Done);
    assert!(!asks(&r.starts().last().cloned().unwrap()));
}

#[test]
fn a_command_the_agent_runs_does_not_inherit_the_runs_mcp_secret() {
    let r = rig("gate-mcp-env");
    let mut c = r.client();
    let t = create(&mut c, "Look [fake:mcp]\nsh env | grep -c NEKO_MCP_SECRET > count.txt || true\nmcp neko subagents {}");
    until("it ends", || task(&mut c, &t.id).status == TaskStatus::Done);
    let workdir = transcript(&mut c, &t.id).runs[0].workdir.clone();
    assert_eq!(std::fs::read_to_string(PathBuf::from(&workdir).join("count.txt")).unwrap().trim(), "0", "a Bash child of the CLI has no NEKO_MCP_SECRET");
    // Neko's own server has it: its tool answered.
    let listed = r.mcp_calls("subagents");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0]["error"], false, "{}", listed[0]);
    // It is in Neko's own entry of the run's config, and nowhere in the CLI's arguments.
    let cfg = r.recorded().into_iter().find_map(|v| v.get("mcp_config").cloned()).unwrap();
    assert!(cfg["content"]["mcpServers"]["neko"]["env"]["NEKO_MCP_SECRET"].as_str().is_some_and(|s| s.len() == 64));
    assert!(r.starts().iter().flatten().all(|a| !a.contains("NEKO_MCP_SECRET")));
}
