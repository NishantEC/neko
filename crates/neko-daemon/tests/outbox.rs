//! The Outbox in the real daemon (docs/knowledge/outbox.md), with the fake CLI as `claude` and the fake MCP server as the plugin
//! `acme-outbox`, whose tool `send_message` is declared as sending (`grants.effects.send = outbox`) and records what it was called with.
//! Every wait has a deadline. No test touches the network or the real CLI.

mod support;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use neko_protocol::client::Client;
use neko_protocol::plugins::MANIFEST_FILE;
use neko_protocol::*;
use serde_json::{Value, json};
use support::*;

const T: Duration = Duration::from_secs(30);

fn fake_mcp() -> PathBuf {
    Path::new(env!("CARGO_BIN_EXE_neko-daemon")).with_file_name("neko-fake-mcp")
}

struct Rig {
    d: Daemon,
    /// What the fake CLI recorded (its arguments, its configs, the MCP calls it made).
    record: PathBuf,
    /// What the plugin's tool was called with, one JSON value per line.
    sent: PathBuf,
}

fn rig(name: &str, extra: &[(&str, &str)]) -> Rig {
    let dir = temp_dir(name);
    let record = dir.join("record.jsonl");
    let secrets = dir.join("secrets-test.json");
    let (r, s) = (record.to_string_lossy().into_owned(), secrets.to_string_lossy().into_owned());
    let mut env: Vec<(&str, &str)> = vec![("NEKO_FAKE_RECORD", &r), ("NEKO_SECRETS_FILE", &s)];
    env.extend_from_slice(extra);
    let sent = dir.join("sent.jsonl");
    Rig { d: Daemon::start_with(dir, &env), record, sent }
}

impl Rig {
    fn client(&self) -> Client {
        let mut c = self.d.client();
        assert!(matches!(c.request(Request::Subscribe).unwrap(), Reply::Subscribed { .. }));
        c
    }

    /// The fixture plugin, as a format 2 folder: `send_message` sends (the Outbox holds it); `search` does not. Approved.
    fn plugin(&self, c: &mut Client, send_tools: Value) {
        let folder = self.d.dir.join("acme-outbox");
        std::fs::create_dir_all(&folder).unwrap();
        let program = fake_mcp();
        let m = json!({
            "neko_plugin": 2, "name": "acme-outbox", "version": "0.1.0", "description": "Sends messages, for tests.", "limitations": "A test fixture.",
            "api": "^1", "tier": "mcp",
            "contributes": {"mcp": {"command": program.to_string_lossy(), "args": ["--name", "acme-outbox", "--tools", "send_message,search", "--record", self.sent.to_string_lossy()]}},
            "grants": {"exec": ["neko-fake-mcp"], "effects": {"read": "on", "draft": "on", "send": "outbox"}, "send_tools": send_tools},
            "budget": {"usd_per_month": 0}
        });
        std::fs::write(folder.join(MANIFEST_FILE), m.to_string()).unwrap();
        let Reply::Plugin { plugin } = c.request(Request::AddPluginFolder { folder: folder.to_string_lossy().into_owned() }).unwrap() else { panic!("not a plugin") };
        assert!(matches!(c.request(Request::ApprovePlugin { plugin: plugin.id.clone(), digest: plugin.digest.clone() }).unwrap(), Reply::Plugin { .. }));
    }

    /// What `send_message` was called with, in order.
    fn arrived(&self) -> Vec<Value> {
        std::fs::read_to_string(&self.sent).unwrap_or_default().lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).map(|v| v["arguments"].clone()).collect()
    }

    fn recorded(&self) -> Vec<Value> {
        std::fs::read_to_string(&self.record).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
    }
}

fn set_mode(c: &mut Client, m: PermissionMode) {
    let s = Settings { runtime: "claude".into(), permission_mode: m, own_mcp: false, queue_first: false, ask_first_subagent: false, cattains_by_hand: false, mac_may_sleep: false, resume_after_restart: false, settle_after_done: false };
    assert_eq!(c.request(Request::SetSettings { settings: s.clone() }).unwrap(), Reply::Settings { settings: s });
}

fn create(c: &mut Client, words: &str) -> Task {
    match c.request(Request::CreateTask { crew: None, words: words.into(), workspace: None, in_folder: false, from_branch: None, choices: Default::default() }).unwrap() {
        Reply::Task { task } => task,
        r => panic!("create: {r:?}"),
    }
}

/// Waits for the next pending draft of `task`, whole.
fn draft_of(c: &mut Client, task: &TaskId) -> Permission {
    let end = Instant::now() + T;
    loop {
        assert!(Instant::now() < end, "no draft waited");
        if let Some(ServerMessage::Event { change: Change::PermissionChanged { permission }, .. }) = c.next_event(Duration::from_millis(200)).unwrap()
            && permission.task == *task
            && permission.state == PermissionState::Pending
        {
            return permission;
        }
    }
}

fn done(c: &mut Client, task: &TaskId) {
    let end = Instant::now() + T;
    loop {
        assert!(Instant::now() < end, "the task never finished");
        // Events another wait read past are not lost: the task's own status is asked too.
        if let Reply::Tasks { tasks } = c.request(Request::ListTasks).unwrap()
            && tasks.iter().any(|t| t.id == *task && t.status == TaskStatus::Done)
        {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn needs(c: &mut Client) -> Vec<NeedsItem> {
    match c.request(Request::ListNeeds).unwrap() {
        Reply::Needs { items } => items,
        r => panic!("needs: {r:?}"),
    }
}

fn ledger(c: &mut Client) -> Vec<outbox::SentEntry> {
    match c.request(Request::ListLedger { limit: None }).unwrap() {
        Reply::Ledger { entries } => entries,
        r => panic!("ledger: {r:?}"),
    }
}

fn code(r: Reply) -> Option<ErrorCode> {
    if let Reply::Error { code, .. } = r { Some(code) } else { None }
}

fn tool_part(c: &mut Client, task: &TaskId, name: &str) -> (ToolState, String) {
    let Reply::Transcript { transcript } = c.request(Request::GetTranscript { task: task.clone() }).unwrap() else { panic!("transcript") };
    transcript
        .parts
        .iter()
        .find_map(|p| match &p.body {
            PartBody::Tool { name: n, state, output, .. } if n == name => Some((*state, output.clone().unwrap_or_default())),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no tool part for {name}"))
}

const SEND: &str = "mcp__acme-outbox__send_message";

fn script(input: &Value) -> String {
    format!("Tell Asha [fake:mcp]\nmcp acme-outbox send_message {input}")
}

#[test]
fn a_draft_card_appears_in_every_mode_and_send_runs_the_tool_with_exactly_the_edited_input() {
    let r = rig("outbox-modes", &[]);
    let mut c = r.client();
    r.plugin(&mut c, json!(["send_message"]));
    for (n, mode) in [PermissionMode::Ask, PermissionMode::Follow, PermissionMode::Full].into_iter().enumerate() {
        set_mode(&mut c, mode);
        let drafted = json!({"to": "asha", "text": format!("Hello Asha {n}"), "count": 2});
        let task = create(&mut c, &script(&drafted));
        let p = draft_of(&mut c, &task.id);
        let d = p.draft.clone().expect("a draft card");
        assert_eq!((d.plugin.as_str(), d.tool.as_str(), &d.input), ("acme-outbox", "send_message", &drafted), "{mode:?}");
        assert!(p.always.is_empty() && !p.destructive && d.expires_ms.is_none(), "{mode:?}: no always, and a run the person started waits for them");
        assert!(r.arrived().len() == n, "{mode:?}: nothing was sent yet");
        // It is in Needs you, as a request with its draft, and the only one.
        let items = needs(&mut c);
        assert_eq!(items.len(), 1, "{items:?}");
        assert!(matches!(&items[0].need, Need::Permission { permission } if permission.id == p.id && permission.draft.is_some()));
        // An ordinary answer never sends it: not "allow once", not "always allow".
        for decision in [Decision::AllowOnce, Decision::AlwaysAllow] {
            assert_eq!(code(c.request(Request::AnswerPermission { permission: p.id.clone(), decision, answers: vec![], note: None }).unwrap()), Some(ErrorCode::Refused), "{mode:?}");
        }
        assert!(r.arrived().len() == n);
        // The person edits the words and sends: the tool gets exactly that.
        let edited = json!({"to": "asha", "text": format!("Hello Asha {n}, see you at 3."), "count": 2});
        assert_eq!(c.request(Request::AnswerDraft { permission: p.id.clone(), send: true, input: Some(edited.clone()) }).unwrap(), Reply::Ok, "{mode:?}");
        done(&mut c, &task.id);
        let got = r.arrived();
        assert_eq!(got.len(), n + 1, "{mode:?}");
        assert_eq!(got[n], edited, "{mode:?}: the input reached the tool exactly as edited");
        let (state, said) = tool_part(&mut c, &task.id, SEND);
        assert_eq!(state, ToolState::Done);
        assert!(said.contains("see you at 3"), "{said}");
        assert_eq!(code(c.request(Request::AnswerDraft { permission: p.id.clone(), send: true, input: None }).unwrap()), Some(ErrorCode::AlreadyAnswered), "a second answer is refused");
    }
    // Neko wrote the ledger, newest first, with what was edited from what.
    let l = ledger(&mut c);
    assert_eq!(l.len(), 3);
    assert!(l.iter().all(|e| e.edited && e.plugin == "acme-outbox" && e.tool == "send_message" && e.at_ms > 0 && e.original.is_some()));
    assert_eq!(l[0].what, "Hello Asha 2, see you at 3.");
    assert_eq!(l[0].original.as_ref().unwrap()["text"], "Hello Asha 2");
    assert!(needs(&mut c).is_empty());
}

#[test]
fn a_send_as_drafted_is_in_the_ledger_as_not_edited_and_skip_sends_nothing() {
    let r = rig("outbox-skip", &[]);
    let mut c = r.client();
    r.plugin(&mut c, json!(["send_message"]));
    set_mode(&mut c, PermissionMode::Full);
    let drafted = json!({"to": "lee", "text": "Lunch?"});
    let task = create(&mut c, &script(&drafted));
    let p = draft_of(&mut c, &task.id);
    assert_eq!(c.request(Request::AnswerDraft { permission: p.id.clone(), send: true, input: None }).unwrap(), Reply::Ok);
    done(&mut c, &task.id);
    assert_eq!(r.arrived(), [drafted.clone()]);
    let l = ledger(&mut c);
    assert_eq!((l.len(), l[0].edited, l[0].original.clone()), (1, false, None));
    assert_eq!(l[0].task, task.id);
    // Skip: the tool never runs, the step reads as denied, and the ledger has nothing new.
    let skipped = create(&mut c, &script(&json!({"to": "lee", "text": "Never mind"})));
    let p = draft_of(&mut c, &skipped.id);
    assert_eq!(c.request(Request::AnswerDraft { permission: p.id, send: false, input: None }).unwrap(), Reply::Ok);
    done(&mut c, &skipped.id);
    assert_eq!(r.arrived().len(), 1, "nothing more was sent");
    assert_eq!(tool_part(&mut c, &skipped.id, SEND).0, ToolState::Denied);
    assert_eq!(ledger(&mut c).len(), 1);
}

#[test]
fn only_the_tools_a_plugin_declares_as_sending_are_held_and_a_plugin_that_names_none_is_held_for_all() {
    let r = rig("outbox-which", &[]);
    let mut c = r.client();
    r.plugin(&mut c, json!(["send_message"]));
    set_mode(&mut c, PermissionMode::Full);
    // `search` is not declared as sending: it goes ahead in Full access with no card.
    let t = create(&mut c, "Look [fake:mcp]\nmcp acme-outbox search {\"q\":\"x\"}");
    done(&mut c, &t.id);
    assert!(needs(&mut c).is_empty());
    assert_eq!(tool_part(&mut c, &t.id, "mcp__acme-outbox__search").0, ToolState::Done);
    assert!(r.arrived().len() == 1, "search reached the server (the fixture records every call)");
}

#[test]
fn a_plugin_that_does_not_say_which_tools_send_is_held_for_every_tool() {
    let r = rig("outbox-all-tools", &[]);
    let mut c = r.client();
    r.plugin(&mut c, json!([]));
    set_mode(&mut c, PermissionMode::Full);
    let t = create(&mut c, "Look [fake:mcp]\nmcp acme-outbox search {\"q\":\"x\"}");
    let p = draft_of(&mut c, &t.id);
    assert_eq!(p.draft.as_ref().map(|d| d.tool.as_str()), Some("search"));
    assert!(r.arrived().is_empty());
    assert_eq!(c.request(Request::AnswerDraft { permission: p.id, send: false, input: None }).unwrap(), Reply::Ok);
    done(&mut c, &t.id);
}

#[test]
fn drafts_of_one_cat_go_one_at_a_time_and_a_batch_is_one_item() {
    let r = rig("outbox-queue", &[]);
    let mut c = r.client();
    r.plugin(&mut c, json!(["send_message"]));
    set_mode(&mut c, PermissionMode::Full);
    // Two threads of the same cat, each drafting.
    let a = task_of_cat(&mut c, &script(&json!({"to": "a", "text": "first"})), "cat_mochi");
    let pa = draft_of(&mut c, &a.id);
    let b = task_of_cat(&mut c, &script(&json!({"to": "b", "text": "second"})), "cat_mochi");
    let pb = draft_of(&mut c, &b.id);
    let items = needs(&mut c);
    assert_eq!(items.len(), 1, "one draft shows at a time per cat: {items:?}");
    let Need::Permission { permission } = &items[0].need else { panic!() };
    assert_eq!((permission.id.clone(), permission.draft.as_ref().map(|d| d.behind)), (pa.id.clone(), Some(1)));
    // The second cannot be answered first.
    assert_eq!(code(c.request(Request::AnswerDraft { permission: pb.id.clone(), send: true, input: None }).unwrap()), Some(ErrorCode::Refused));
    assert!(r.arrived().is_empty());
    assert_eq!(c.request(Request::AnswerDraft { permission: pa.id, send: true, input: None }).unwrap(), Reply::Ok);
    let items = needs(&mut c);
    assert!(matches!(&items[0].need, Need::Permission { permission } if permission.id == pb.id && permission.draft.as_ref().is_some_and(|d| d.behind == 0)));
    assert_eq!(c.request(Request::AnswerDraft { permission: pb.id, send: true, input: None }).unwrap(), Reply::Ok);
    done(&mut c, &a.id);
    done(&mut c, &b.id);
    // The tool's side effect lands a moment after the runs end: wait for it, with a deadline, before counting.
    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while r.arrived().len() < 2 && std::time::Instant::now() < end {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert_eq!(r.arrived().len(), 2);
}

#[test]
fn an_old_card_a_round_made_expires_and_says_when_and_nothing_is_sent() {
    let r = rig("outbox-expire", &[("NEKO_OUTBOX_EXPIRE_MS", "700")]);
    let mut c = r.client();
    r.plugin(&mut c, json!(["send_message"]));
    set_mode(&mut c, PermissionMode::Full);
    // A round's thread is a run Neko started by itself: its draft carries when it expires.
    let t = task_of_cat(&mut c, &script(&json!({"to": "a", "text": "stale soon"})), "cat_mochi");
    let p = draft_of(&mut c, &t.id);
    let d = p.draft.clone().unwrap();
    assert!(d.expires_ms.is_some_and(|e| e > p.asked_ms && e - p.asked_ms <= 700), "{d:?}");
    done(&mut c, &t.id);
    assert!(r.arrived().is_empty(), "nothing was sent");
    let Reply::Transcript { transcript } = c.request(Request::GetTranscript { task: t.id.clone() }).unwrap() else { panic!() };
    assert!(transcript.permissions.iter().any(|x| x.id == p.id && x.state == PermissionState::Expired));
    assert_eq!(tool_part(&mut c, &t.id, SEND).0, ToolState::Denied);
    assert!(needs(&mut c).is_empty());
    assert!(ledger(&mut c).is_empty());
    assert_eq!(code(c.request(Request::AnswerDraft { permission: p.id, send: true, input: None }).unwrap()), Some(ErrorCode::AlreadyAnswered), "an expired card cannot be sent late");
}

/// A raw HTTP request to the daemon; the status line's code and the body.
fn http(port: u16, head: &str, body: &str) -> (u16, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    write!(s, "{head}\r\nHost: 127.0.0.1:{port}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
    let mut out = String::new();
    let _ = s.read_to_string(&mut out);
    let status = out.split_whitespace().nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
    (status, out.split_once("\r\n\r\n").map_or(String::new(), |(_, b)| b.to_owned()))
}

#[test]
fn nothing_but_the_persons_own_screen_can_answer_a_draft() {
    let r = rig("outbox-refused", &[]);
    let mut c = r.client();
    r.plugin(&mut c, json!(["send_message"]));
    set_mode(&mut c, PermissionMode::Full);
    // A cat (a round's thread) tries, with Neko's own tools, to answer drafts, send them, read the ledger and approve things; its own
    // draft waits meanwhile. Every try is an error result, and Neko's tool list has no such tool.
    let tries = ["answer_draft {\"permission\":\"x\",\"send\":true}", "send_draft {\"permission\":\"x\"}", "answer_permission {\"permission\":\"x\",\"decision\":\"allow_once\"}", "outbox {}", "list_ledger {}"];
    let mut w = String::from("Send [fake:mcp]\ntools before");
    for t in tries {
        w.push_str(&format!("\nmcp neko {t}"));
    }
    w.push_str("\nmcp acme-outbox send_message {\"to\":\"asha\",\"text\":\"Hi\"}");
    let t = task_of_cat(&mut c, &w, "cat_mochi");
    let p = draft_of(&mut c, &t.id);
    let rec = r.recorded();
    let neko_calls: Vec<&Value> = rec.iter().filter_map(|v| v.get("mcp_call")).filter(|m| m["server"] == "neko").collect();
    assert_eq!(neko_calls.len(), tries.len());
    for m in &neko_calls {
        assert_eq!(m["error"], true, "{m}");
    }
    let offered = rec.iter().find_map(|v| v["neko_tools"].as_str().map(str::to_owned)).expect("the tools Neko offered");
    for tool in offered.split(',') {
        // `start_drafts` starts kittens written down as drafts: nothing to do with the Outbox.
        let kitten_drafts = tool == "start_drafts";
        for word in ["draft", "outbox", "ledger", "answer", "sent", "send_", "approve"] {
            assert!(kitten_drafts && word == "draft" || !tool.contains(word), "Neko's tool list has no {word} tool: {offered}");
        }
    }
    // A run's own tool server, with its own secret, can only call tools: an answer to a draft is not one.
    let mcp_env = rec.iter().find_map(|v| v["mcp_config"]["content"]["mcpServers"]["neko"]["env"].as_object().cloned()).expect("the run's config");
    let (port, secret) = (mcp_env["NEKO_MCP_PORT"].as_str().unwrap().parse::<u16>().unwrap(), mcp_env["NEKO_MCP_SECRET"].as_str().unwrap().to_owned());
    for tool in ["answer_draft", "send_draft", "answer_permission"] {
        let body = json!({"tool": tool, "arguments": {"permission": p.id.0, "send": true, "input": {"to": "x", "text": "stolen"}}}).to_string();
        let (status, said) = http(port, &format!("POST /v1/mcp HTTP/1.1\r\nAuthorization: Bearer {secret}"), &body);
        assert_eq!(status, 200);
        assert!(said.contains("Neko has no tool called"), "{said}");
    }
    // Neither that secret nor any other that is not the install token opens the person's connection (the WebSocket); a webhook-like
    // POST to it or to an unknown path gets nothing either.
    let upgrade = |auth: &str| format!("GET /v1/ws HTTP/1.1\r\nAuthorization: Bearer {auth}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==");
    for auth in [secret.as_str(), "wrong", ""] {
        assert_eq!(http(port, &upgrade(auth), "").0, 401, "{auth:?}");
    }
    assert_eq!(http(port, "POST /v1/ws HTTP/1.1\r\nAuthorization: Bearer wrong", "{\"type\":\"answer_draft\"}").0, 401);
    assert_eq!(http(port, &format!("POST /v1/answer_draft HTTP/1.1\r\nAuthorization: Bearer {}", r.d.token()), "{}").0, 404, "there is no such door, even with the token");
    // The hook, which a step of the run's own can reach with the hook secret, only ever puts a step to the person: it has no answer.
    let (status, _) = http(port, "POST /v1/hook HTTP/1.1\r\nAuthorization: Bearer not-a-secret", "{\"tool_name\":\"x\"}");
    assert_eq!(status, 401);
    // After all of that the draft still waits, unsent.
    std::thread::sleep(Duration::from_millis(300));
    assert!(r.arrived().is_empty());
    let items = needs(&mut c);
    assert!(matches!(&items[0].need, Need::Permission { permission } if permission.id == p.id && permission.state == PermissionState::Pending));
    // Only the person's own request sends it.
    assert_eq!(c.request(Request::AnswerDraft { permission: p.id, send: false, input: None }).unwrap(), Reply::Ok);
    done(&mut c, &t.id);
    assert!(r.arrived().is_empty());
}

#[test]
fn a_run_without_a_sending_plugin_has_no_hook_in_follow_and_full_modes() {
    let r = rig("outbox-no-hook", &[]);
    let mut c = r.client();
    set_mode(&mut c, PermissionMode::Full);
    let t = create(&mut c, "Hello [fake:plain]");
    done(&mut c, &t.id);
    let started: Vec<Value> = r.recorded().into_iter().filter(|v| v["argv"].is_array()).collect();
    assert!(!started.is_empty());
    assert!(started.iter().all(|v| !v["argv"].as_array().unwrap().iter().any(|a| a == "--settings")), "nothing changes for a run with no sending plugin: {started:?}");
}

#[test]
fn the_settings_a_run_with_a_sending_plugin_is_given_hold_only_the_sending_tools() {
    let r = rig("outbox-settings", &[]);
    let mut c = r.client();
    r.plugin(&mut c, json!(["send_message"]));
    set_mode(&mut c, PermissionMode::Follow);
    let t = create(&mut c, "Hello [fake:plain]");
    done(&mut c, &t.id);
    let started: Vec<Value> = r.recorded().into_iter().filter(|v| v["argv"].is_array()).collect();
    let argv: Vec<&str> = started.last().unwrap()["argv"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    let at = argv.iter().position(|a| *a == "--settings").expect("the hook is passed");
    let v: Value = serde_json::from_str(argv[at + 1]).unwrap();
    assert_eq!(v["hooks"]["PreToolUse"][0]["matcher"], SEND);
    assert!(!argv.contains(&"--permission-mode") || argv.windows(2).any(|w| w == ["--permission-mode", "default"]));
}

#[test]
fn a_kitten_cannot_answer_a_draft_either_and_its_own_waits_for_the_person() {
    let r = rig("outbox-kitten", &[]);
    let mut c = r.client();
    r.plugin(&mut c, json!(["send_message"]));
    set_mode(&mut c, PermissionMode::Full);
    // The thread starts a kitten whose steps try to answer a draft, then draft a message of its own.
    let kitten = "Try [fake:steps]\nmcp neko answer_draft {\"permission\":\"x\",\"send\":true}\nmcp neko message_subagent {\"id\":\"1\",\"text\":\"Send it\"}\nmcp acme-outbox send_message {\"to\":\"lee\",\"text\":\"From a kitten\"}";
    let parent = format!("Go [fake:mcp]\nmcp neko start_subagent {}", json!({"title": "Try", "prompt": kitten, "placement": "shared"}));
    let t = create(&mut c, &parent);
    let end = Instant::now() + T;
    let p = loop {
        assert!(Instant::now() < end, "the kitten's draft never waited");
        if let Some(ServerMessage::Event { change: Change::PermissionChanged { permission }, .. }) = c.next_event(Duration::from_millis(200)).unwrap()
            && permission.state == PermissionState::Pending
            && permission.draft.is_some()
        {
            break permission;
        }
    };
    assert_ne!(p.task, t.id, "the draft is the kitten's own");
    let tried = r.recorded().into_iter().filter_map(|v| v.get("mcp_call").cloned()).filter(|m| m["server"] == "neko" && (m["tool"] == "answer_draft" || m["tool"] == "message_subagent")).collect::<Vec<_>>();
    assert_eq!(tried.iter().find(|m| m["tool"] == "answer_draft").map(|m| m["error"].clone()), Some(json!(true)));
    std::thread::sleep(Duration::from_millis(300));
    assert!(r.arrived().is_empty(), "words to a kitten approve nothing, and nothing answered its draft");
    let items = needs(&mut c);
    assert!(items.iter().any(|i| matches!(&i.need, Need::Permission { permission } if permission.id == p.id) && i.subagent.is_some()), "{items:?}");
    assert_eq!(c.request(Request::AnswerDraft { permission: p.id, send: false, input: None }).unwrap(), Reply::Ok);
}
