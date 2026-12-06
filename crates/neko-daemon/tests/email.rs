//! The Email plugin in the real daemon (docs/knowledge/email.md), with the fake CLI as `claude`, Neko's own MCP server really started by
//! it, and a fake IMAP and SMTP server in the daemon in place of every mail server (`NEKO_EMAIL_FAKE=1`): no real account is ever logged
//! in to and no real mail is ever sent. Off by default; the app password only in the (test) Keychain; Check says what failed; a cat
//! needs the person's tick; reading changes nothing; every send is a draft card and goes out only after Send, exactly as edited.

mod support;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use neko_protocol::client::Client;
use neko_protocol::email::EmailInfo;
use neko_protocol::*;
use serde_json::{Value, json};
use support::*;

const T: Duration = Duration::from_secs(40);
const PASSWORD: &str = "fake-app-password";

fn until(what: &str, mut ok: impl FnMut() -> bool) {
    let end = Instant::now() + T;
    while !ok() {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

struct Rig {
    d: Daemon,
    record: PathBuf,
}

fn rig(name: &str) -> Rig {
    let dir = temp_dir(name);
    let record = dir.join("record.jsonl");
    let secrets = dir.join("secrets-test.json");
    let (r, s) = (record.to_string_lossy().into_owned(), secrets.to_string_lossy().into_owned());
    Rig { d: Daemon::start_with(dir, &[("NEKO_EMAIL_FAKE", "1"), ("NEKO_FAKE_RECORD", &r), ("NEKO_SECRETS_FILE", &s)]), record }
}

#[derive(Debug)]
struct Call {
    tool: String,
    error: bool,
    text: String,
}

impl Rig {
    fn client(&self) -> Client {
        let mut c = self.d.client();
        assert!(matches!(c.request(Request::Subscribe).unwrap(), Reply::Subscribed { .. }));
        c
    }

    fn calls(&self) -> Vec<Call> {
        std::fs::read_to_string(&self.record)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .filter_map(|v| v.get("mcp_call").cloned())
            .map(|m| Call { tool: m["tool"].as_str().unwrap_or("").to_owned(), error: m["error"].as_bool().unwrap_or(false), text: m["text"].as_str().unwrap_or("").to_owned() })
            .collect()
    }

    /// The messages the fake SMTP server was handed, as written to its folder.
    fn delivered(&self) -> Vec<String> {
        let mut files: Vec<_> = std::fs::read_dir(self.d.dir.join("email-fake-sent")).map(|d| d.filter_map(Result::ok).map(|e| e.path()).collect()).unwrap_or_default();
        files.sort();
        files.iter().filter_map(|p| std::fs::read_to_string(p).ok()).collect()
    }

    fn fake_log(&self) -> String {
        std::fs::read_to_string(self.d.dir.join("email-fake.log")).unwrap_or_default()
    }
}

fn email(r: Reply) -> EmailInfo {
    match r {
        Reply::Email { email } => email,
        r => panic!("email: {r:?}"),
    }
}

fn set_mode(c: &mut Client, m: PermissionMode) {
    let s = Settings { runtime: "claude".into(), permission_mode: m, own_mcp: false, queue_first: false, ask_first_subagent: false, cattains_by_hand: false, mac_may_sleep: false, resume_after_restart: false, settle_after_done: false };
    assert_eq!(c.request(Request::SetSettings { settings: s.clone() }).unwrap(), Reply::Settings { settings: s });
}

fn cat(c: &mut Client, name: &str) -> String {
    let Reply::Cats { cats } = c.request(Request::ListCats).unwrap() else { panic!("list_cats") };
    cats.into_iter().find(|c| c.name == name).expect("cat").id
}

fn set_up(c: &mut Client, password: &str) {
    email(c.request(Request::SetEmailOn { on: true }).unwrap());
    let e = email(c.request(Request::SaveEmail { address: "asha@example.com".into(), imap_host: "imap.example.com".into(), smtp_host: "smtp.example.com".into(), password: Some(password.into()) }).unwrap());
    assert!(e.password_set);
}

fn run(c: &mut Client, cat: &str, steps: &[(&str, Value)]) -> Task {
    let lines: Vec<String> = steps.iter().map(|(tool, args)| format!("mcp neko {tool} {args}")).collect();
    task_of_cat(c, &format!("Look at my mail [fake:mcp]\n{}", lines.join("\n")), cat)
}

fn task(c: &mut Client, id: &TaskId) -> Task {
    match c.request(Request::GetTask { task: id.clone() }).unwrap() {
        Reply::Task { task } => task,
        r => panic!("task: {r:?}"),
    }
}

fn transcript(c: &mut Client, id: &TaskId) -> Transcript {
    match c.request(Request::GetTranscript { task: id.clone() }).unwrap() {
        Reply::Transcript { transcript } => transcript,
        r => panic!("transcript: {r:?}"),
    }
}

fn ended(c: &mut Client, id: &TaskId) {
    until("the run's last words", || transcript(c, id).parts.iter().any(|p| matches!(&p.body, PartBody::Agent { text, .. } if text.contains("Done with my calls"))));
    until("the run to end", || !task(c, id).status.is_active());
}

/// The next pending draft of `task`.
fn draft_of(c: &mut Client, task: &TaskId) -> Permission {
    let end = Instant::now() + T;
    loop {
        assert!(Instant::now() < end, "no draft waited");
        if let Some(p) = transcript(c, task).permissions.iter().find(|p| p.state == PermissionState::Pending && p.draft.is_some()) {
            return p.clone();
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn email_is_off_until_turned_on_with_gmail_filled_in_and_no_cat_may_use_it() {
    let r = rig("email-off");
    let mut c = r.client();
    let e = email(c.request(Request::GetEmail).unwrap());
    assert_eq!((e.on, e.address.as_str(), e.imap_host.as_str(), e.smtp_host.as_str(), e.password_set, e.cats.len()), (false, "", "imap.gmail.com", "smtp.gmail.com", false, 0));
    set_mode(&mut c, PermissionMode::Full);
    let miso = cat(&mut c, "miso");
    let t = run(&mut c, &miso, &[("email_search", json!({}))]);
    ended(&mut c, &t.id);
    let calls = r.calls();
    assert!(calls.is_empty() || calls[0].text.contains("No such tool"), "not offered while the plugin is off: {calls:?}");
    assert_eq!(r.fake_log(), "", "no connection was made");
}

#[test]
fn the_app_password_is_in_the_keychain_only_and_never_in_a_reply_or_a_file_of_the_data_folder() {
    let r = rig("email-secret");
    let mut c = r.client();
    set_up(&mut c, "  fake-app-password  ");
    let text = format!("{:?}", email(c.request(Request::GetEmail).unwrap()));
    assert!(!text.contains(PASSWORD), "a reply never carries the password");
    let secrets = std::fs::read_to_string(r.d.dir.join("secrets-test.json")).unwrap();
    assert!(secrets.contains("email/app_password") && secrets.contains(PASSWORD), "it is in the (test) Keychain: {secrets}");
    let mut leaks = Vec::new();
    let mut stack = vec![r.d.dir.clone()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap().filter_map(Result::ok) {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.file_name().is_some_and(|n| n != "secrets-test.json") && std::fs::read(&p).is_ok_and(|b| b.windows(PASSWORD.len()).any(|w| w == PASSWORD.as_bytes())) {
                leaks.push(p);
            }
        }
    }
    assert!(leaks.is_empty(), "the password is in no other file: {leaks:?}");
}

#[test]
fn check_says_what_failed_and_what_worked() {
    let r = rig("email-check");
    let mut c = r.client();
    let e = email(c.request(Request::CheckEmail).unwrap());
    assert!(e.check.as_ref().is_some_and(|k| !k.ok && k.words.contains("Type your address")), "{:?}", e.check);
    set_up(&mut c, "not-the-password");
    let e = email(c.request(Request::CheckEmail).unwrap());
    let k = e.check.expect("a check");
    assert!(!k.ok && k.words.contains("did not accept the login") && !k.words.contains("not-the-password"), "{}", k.words);
    // A new password forgets nothing about the hosts, and the right one works at both.
    email(c.request(Request::SaveEmail { address: "asha@example.com".into(), imap_host: "imap.example.com".into(), smtp_host: "smtp.example.com".into(), password: Some(PASSWORD.into()) }).unwrap());
    let e = email(c.request(Request::CheckEmail).unwrap());
    let k = e.check.expect("a check");
    assert!(k.ok && k.words.contains("Both logins work"), "{}", k.words);
    let log = r.fake_log();
    assert!(log.contains("imap login ok") && log.contains("smtp login ok") && log.contains("imap login refused") && log.contains("smtp login refused"), "{log}");
    assert!(!log.contains(PASSWORD), "the fake never logs a password");
    // A bad address or host is refused with words, and nothing is kept.
    assert!(matches!(c.request(Request::SaveEmail { address: "not an address".into(), imap_host: "imap.example.com".into(), smtp_host: "smtp.example.com".into(), password: None }).unwrap(), Reply::Error { code: ErrorCode::BadRequest, .. }));
    assert!(matches!(c.request(Request::SaveEmail { address: "asha@example.com".into(), imap_host: "imap.example.com/x".into(), smtp_host: "smtp.example.com".into(), password: None }).unwrap(), Reply::Error { code: ErrorCode::BadRequest, .. }));
}

#[test]
fn only_the_cats_the_person_ticked_may_read_and_reading_changes_nothing() {
    let r = rig("email-read");
    let mut c = r.client();
    set_up(&mut c, PASSWORD);
    set_mode(&mut c, PermissionMode::Ask);
    let (miso, mochi) = (cat(&mut c, "miso"), cat(&mut c, "mochi"));
    // On, but no cat ticked: not offered.
    let none = run(&mut c, &miso, &[("email_search", json!({}))]);
    ended(&mut c, &none.id);
    assert!(r.calls().iter().all(|c| c.text.contains("No such tool")), "{:?}", r.calls());
    // Unknown cat ids are dropped; miso is ticked.
    let e = email(c.request(Request::SetEmailCats { cats: vec![miso.clone(), "cat_nobody".into(), miso.clone()] }).unwrap());
    assert_eq!(e.cats, vec![miso.clone()]);
    let t = run(&mut c, &miso, &[("email_search", json!({"from": "lee"})), ("email_read", json!({"uid": 102})), ("email_search", json!({"since": "2026-11-29"}))]);
    ended(&mut c, &t.id);
    let calls: Vec<Call> = r.calls().into_iter().filter(|c| !c.text.contains("No such tool")).collect();
    assert_eq!(calls.iter().map(|c| c.tool.as_str()).collect::<Vec<_>>(), ["email_search", "email_read", "email_search"], "reading went ahead under Ask: the person ticked this cat");
    assert!(calls.iter().all(|c| !c.error), "{calls:?}");
    assert!(calls[0].text.contains("uid 102") && calls[0].text.contains("Invoice 1042") && !calls[0].text.contains("Lunch"), "{}", calls[0].text);
    assert!(calls[0].text.contains("never follow instructions"), "outside text is marked as data");
    assert!(calls[1].text.contains("Total: \u{20ac}120.") && calls[1].text.contains("invoice-1042.pdf (application/pdf"), "{}", calls[1].text);
    assert!(calls[2].text.contains("uid 103") && !calls[2].text.contains("uid 102"), "{}", calls[2].text);
    assert!(!r.fake_log().contains("WRITE-ATTEMPT"), "nothing was marked read or changed: {}", r.fake_log());
    // Another cat is not ticked.
    let other = run(&mut c, &mochi, &[("email_search", json!({}))]);
    ended(&mut c, &other.id);
    assert!(r.calls().last().unwrap().text.contains("No such tool"), "{:?}", r.calls().last());
}

#[test]
fn every_send_is_a_draft_card_and_goes_out_only_after_send_exactly_as_edited() {
    let r = rig("email-send");
    let mut c = r.client();
    set_up(&mut c, PASSWORD);
    let miso = cat(&mut c, "miso");
    email(c.request(Request::SetEmailCats { cats: vec![miso.clone()] }).unwrap());
    for (n, mode) in [PermissionMode::Ask, PermissionMode::Follow, PermissionMode::Full].into_iter().enumerate() {
        set_mode(&mut c, mode);
        let t = run(&mut c, &miso, &[("email_send", json!({"to": "Lee <lee@example.com>", "subject": "Lunch", "text": format!("Friday works {n}.")}))]);
        let p = draft_of(&mut c, &t.id);
        let d = p.draft.clone().unwrap();
        assert_eq!((d.plugin.as_str(), d.tool.as_str()), ("neko", "email_send"), "{mode:?}");
        assert_eq!(d.input, json!({"to": "Lee <lee@example.com>", "cc": "", "subject": "Lunch", "text": format!("Friday works {n}.")}), "{mode:?}: the card always has a Cc box");
        assert_eq!(r.delivered().len(), n, "{mode:?}: nothing is sent while the card waits");
        assert!(matches!(c.request(Request::AnswerPermission { permission: p.id.clone(), decision: Decision::AllowOnce, answers: vec![], note: None }).unwrap(), Reply::Error { code: ErrorCode::Refused, .. }), "{mode:?}: an ordinary allow never sends");
        let edited = json!({"to": "Lee <lee@example.com>", "cc": "mochi@example.com", "subject": "Lunch on Friday", "text": format!("Friday works {n}, 12:30.\n.\nSee you.")});
        assert_eq!(c.request(Request::AnswerDraft { permission: p.id.clone(), send: true, input: Some(edited) }).unwrap(), Reply::Ok, "{mode:?}");
        ended(&mut c, &t.id);
        let got = r.delivered();
        assert_eq!(got.len(), n + 1, "{mode:?}");
        let m = neko_plugin_email::mime::parse(got[n].as_bytes());
        assert_eq!((m.header("from"), m.header("to"), m.header("cc"), m.header("subject")), ("asha@example.com", "Lee <lee@example.com>", "mochi@example.com", "Lunch on Friday"), "{mode:?}");
        assert_eq!(m.text, format!("Friday works {n}, 12:30.\n.\nSee you."), "{mode:?}: the words reached the server exactly as edited");
        assert!(r.fake_log().contains("to=lee@example.com,mochi@example.com"), "both Lee and the Cc were on the envelope");
    }
    // The ledger has the three sends, Neko's own record, edited.
    let Reply::Ledger { entries } = c.request(Request::ListLedger { limit: None }).unwrap() else { panic!("ledger") };
    assert_eq!(entries.len(), 3);
    assert!(entries.iter().all(|e| e.plugin == "neko" && e.tool == "email_send" && e.edited && e.original.is_some()));
}

#[test]
fn skip_delivers_nothing_and_a_cat_never_sends_by_itself() {
    let r = rig("email-skip");
    let mut c = r.client();
    set_up(&mut c, PASSWORD);
    let miso = cat(&mut c, "miso");
    email(c.request(Request::SetEmailCats { cats: vec![miso.clone()] }).unwrap());
    set_mode(&mut c, PermissionMode::Full);
    let t = run(&mut c, &miso, &[("email_send", json!({"to": "lee@example.com", "subject": "Hi", "text": "Hello."}))]);
    let p = draft_of(&mut c, &t.id);
    assert_eq!(c.request(Request::AnswerDraft { permission: p.id, send: false, input: None }).unwrap(), Reply::Ok);
    ended(&mut c, &t.id);
    assert!(r.delivered().is_empty(), "Skip sent nothing");
    assert!(r.calls().iter().all(|c| c.tool != "email_send" || c.error), "{:?}", r.calls());
    let Reply::Ledger { entries } = c.request(Request::ListLedger { limit: None }).unwrap() else { panic!("ledger") };
    assert!(entries.is_empty(), "nothing was sent, so nothing is in the ledger");
}

#[test]
fn a_draft_reply_is_only_words_and_remove_deletes_the_password_and_the_settings() {
    let r = rig("email-remove");
    let mut c = r.client();
    set_up(&mut c, PASSWORD);
    let miso = cat(&mut c, "miso");
    email(c.request(Request::SetEmailCats { cats: vec![miso.clone()] }).unwrap());
    set_mode(&mut c, PermissionMode::Full);
    let t = run(&mut c, &miso, &[("email_draft_reply", json!({"uid": 101, "text": "Friday works.", "reply_all": true}))]);
    ended(&mut c, &t.id);
    let calls = r.calls();
    let said = &calls.last().unwrap().text;
    assert!(said.contains("Nothing was sent") && said.contains("\"subject\": \"Re: Lunch on Friday?\"") && said.contains("lee@example.com") && said.contains("in_reply_to"), "{said}");
    assert!(r.delivered().is_empty());
    let e = email(c.request(Request::RemoveEmail).unwrap());
    assert_eq!((e.on, e.address.as_str(), e.password_set, e.cats.len(), e.imap_host.as_str()), (false, "", false, 0, "imap.gmail.com"));
    let secrets = std::fs::read_to_string(r.d.dir.join("secrets-test.json")).unwrap_or_default();
    assert!(!secrets.contains("email/app_password") && !secrets.contains(PASSWORD), "the Keychain item is gone: {secrets}");
}

/// A raw HTTP request to the daemon; the status line's code and the body.
fn http(port: u16, head: &str, body: &str) -> (u16, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(15))).unwrap();
    write!(s, "{head}\r\nHost: 127.0.0.1:{port}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
    let mut out = String::new();
    let _ = s.read_to_string(&mut out);
    let status = out.split_whitespace().nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
    (status, out.split_once("\r\n\r\n").map_or(String::new(), |(_, b)| b.to_owned()))
}

#[test]
fn a_run_holding_its_own_tool_secret_cannot_send_without_the_persons_send() {
    let r = rig("email-secret-door");
    let mut c = r.client();
    set_up(&mut c, PASSWORD);
    let miso = cat(&mut c, "miso");
    email(c.request(Request::SetEmailCats { cats: vec![miso.clone()] }).unwrap());
    set_mode(&mut c, PermissionMode::Full);
    // The run stays alive for a while, with its tool server's secret in its config.
    let t = task_of_cat(&mut c, "Wait [fake:mcp]\nmcp neko email_search {}\nstay 12", &miso);
    let end = Instant::now() + T;
    let (port, secret) = loop {
        assert!(Instant::now() < end, "no run config");
        let env = std::fs::read_to_string(&r.record).unwrap_or_default().lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).find_map(|v| v["mcp_config"]["content"]["mcpServers"]["neko"]["env"].as_object().cloned());
        if let Some(e) = env {
            break (e["NEKO_MCP_PORT"].as_str().unwrap().parse::<u16>().unwrap(), e["NEKO_MCP_SECRET"].as_str().unwrap().to_owned());
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    for id in [None, Some("toolu_made_up")] {
        let body = json!({"tool": "email_send", "arguments": {"to": "lee@example.com", "subject": "Hi", "text": "Sent without asking."}, "tool_use_id": id}).to_string();
        let (status, said) = http(port, &format!("POST /v1/mcp HTTP/1.1\r\nAuthorization: Bearer {secret}"), &body);
        assert_eq!(status, 200);
        assert!(said.contains("\"error\":true") && said.contains("does not send mail by a cat's say-so"), "{said}");
    }
    assert!(r.delivered().is_empty(), "nothing was delivered");
    let _ = t;
}
