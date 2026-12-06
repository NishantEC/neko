//! The browser plugin against a REAL Chrome (docs/knowledge/browser.md, "Proved against a real Chrome"). Not part of the gate: every
//! test here is `#[ignore]`d, and `scripts/qa/browser-real.sh` runs them with the machine's shared headless Chrome
//! (`NEKO_BROWSER_CDP_URL`) and a tiny local web server for a placeholder page (`NEKO_PROOF_URL`). The daemon is a debug build with the
//! fake CLI as `claude`, so no model is called; the fake CLI calls Neko's own MCP server, which is how a real cat's tools are reached.
//!
//! The product's own path (a Chrome profile for each cat, `ChromeLauncher`) is NOT exercised here: this run connects to a Chrome that
//! somebody else runs.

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
        std::thread::sleep(Duration::from_millis(80));
    }
}

fn proof_url() -> String {
    std::env::var("NEKO_PROOF_URL").expect("NEKO_PROOF_URL (run scripts/qa/browser-real.sh)")
}

struct Rig {
    d: Daemon,
    record: PathBuf,
}

fn rig(name: &str) -> Rig {
    let cdp = std::env::var("NEKO_BROWSER_CDP_URL").expect("NEKO_BROWSER_CDP_URL (run scripts/qa/browser-real.sh)");
    let dir = temp_dir(name);
    let record = dir.join("record.jsonl");
    let r = record.to_string_lossy().into_owned();
    Rig { d: Daemon::start_with(dir, &[("NEKO_BROWSER_CDP_URL", &cdp), ("NEKO_FAKE_RECORD", &r)]), record }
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

    fn dump(&self) {
        for (i, c) in self.calls().iter().enumerate() {
            eprintln!("[{i}] {} error={} :: {}", c.tool, c.error, c.text.replace('\n', " | ").chars().take(500).collect::<String>());
        }
    }
}

fn set_mode(c: &mut Client, m: PermissionMode) {
    let s = Settings { runtime: "claude".into(), permission_mode: m, own_mcp: false, queue_first: false, ask_first_subagent: false, cattains_by_hand: false, mac_may_sleep: false, resume_after_restart: false, settle_after_done: false };
    assert_eq!(c.request(Request::SetSettings { settings: s.clone() }).unwrap(), Reply::Settings { settings: s });
}

fn turn_on(c: &mut Client) {
    match c.request(Request::SetBrowserOn { on: true }).unwrap() {
        Reply::Browser { browser } => assert!(browser.on && browser.chrome.is_some(), "{browser:?}"),
        r => panic!("set_browser_on: {r:?}"),
    }
}

fn shot(c: &mut Client, t: &TaskId) -> BrowserShot {
    match c.request(Request::BrowserShot { task: t.clone() }).unwrap() {
        Reply::BrowserShot { shot } => shot,
        r => panic!("browser_shot: {r:?}"),
    }
}

fn miso(c: &mut Client) -> String {
    let Reply::Cats { cats } = c.request(Request::ListCats).unwrap() else { panic!("list_cats") };
    cats.into_iter().find(|c| c.name == "miso").expect("miso").id
}

fn run(c: &mut Client, cat: &str, steps: &[(&str, Value)]) -> Task {
    let lines: Vec<String> = steps.iter().map(|(tool, args)| format!("mcp neko {tool} {args}")).collect();
    task_of_cat(c, &format!("Look at a page [fake:mcp]\n{}", lines.join("\n")), cat)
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

fn decode(b64: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in b64.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => continue,
        };
        acc = acc << 6 | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    out
}

/// Keeps a picture for a person to look at, when the script says where (`NEKO_PROOF_OUT`).
fn keep(name: &str, png_b64: &str) {
    if let Ok(dir) = std::env::var("NEKO_PROOF_OUT") {
        std::fs::write(std::path::Path::new(&dir).join(name), decode(png_b64)).unwrap();
    }
}

/// Width and height from a PNG's header.
fn png_size(bytes: &[u8]) -> (u32, u32) {
    assert!(bytes.starts_with(&[0x89, b'P', b'N', b'G']), "a real PNG");
    (u32::from_be_bytes(bytes[16..20].try_into().unwrap()), u32::from_be_bytes(bytes[20..24].try_into().unwrap()))
}

#[test]
#[ignore = "needs the shared Chrome: scripts/qa/browser-real.sh"]
fn a_cats_tools_open_read_click_type_and_see_a_page_in_real_chrome() {
    let r = rig("browser-real-tools");
    let mut c = r.client();
    turn_on(&mut c);
    set_mode(&mut c, PermissionMode::Full);
    let cat = miso(&mut c);
    let t = run(
        &mut c,
        &cat,
        &[
            ("browser_open", json!({"url": proof_url()})),
            ("browser_read", json!({})),
            ("browser_click", json!({"selector": "#save"})),
            ("browser_read", json!({})),
            ("browser_type", json!({"field": "Search", "text": "miso", "submit": true})),
            ("browser_read", json!({})),
            ("browser_type", json!({"selector": "#pw", "text": "hunter2"})),
            ("browser_click", json!({"text": "Next page"})),
            ("browser_read", json!({})),
            ("browser_screenshot", json!({})),
        ],
    );
    ended(&mut c, &t.id);
    r.dump();
    let calls = r.calls();
    assert_eq!(calls.len(), 10, "{calls:?}");
    assert!(!calls[0].error && calls[0].text.contains("Opened Neko Proof Page"), "{:?}", calls[0]);
    assert!(calls[1].text.contains("Placeholder heading") && calls[1].text.contains("button \"Save\"") && calls[1].text.contains("link \"Next page\""), "{}", calls[1].text);
    assert!(calls[1].text.contains("password or secret field"), "the password field is marked: {}", calls[1].text);
    assert!(!calls[2].error && calls[3].text.contains("Saved by a click"), "the click reached the page: {}", calls[3].text);
    assert!(!calls[4].error, "{:?}", calls[4]);
    assert!(calls[5].text.contains("Searched: miso"), "typing and Return reached the page: {}", calls[5].text);
    assert!(!calls[5].text.contains("text field \"miso\""), "a typed value is never given back as a label: {}", calls[5].text);
    assert!(calls[5].text.contains("text field \"Search\""), "{}", calls[5].text);
    assert!(calls[6].error && calls[6].text.contains("password or secret field") && !calls[6].text.contains("hunter2"), "{:?}", calls[6]);
    assert!(!calls[7].error, "{:?}", calls[7]);
    assert!(calls[8].text.contains("Second placeholder page"), "{}", calls[8].text);
    assert!(!calls[9].error, "{:?}", calls[9]);
    let s = shot(&mut c, &t.id);
    assert_eq!(s.state, BrowserState::Open);
    let png = s.png.expect("a picture follows the step");
    let (w, h) = png_size(&decode(&png));
    eprintln!("tab picture {w}x{h}");
    assert!(w <= 640 && w > 100 && h > 50, "{w}x{h}");
    keep("tab-picture.png", &png);
}

#[test]
#[ignore = "needs the shared Chrome: scripts/qa/browser-real.sh"]
fn pointing_at_an_element_finds_every_visible_element_with_a_selector_that_matches_it_alone_in_real_chrome() {
    let r = rig("browser-real-pick");
    let mut c = r.client();
    turn_on(&mut c);
    set_mode(&mut c, PermissionMode::Full);
    let cat = miso(&mut c);
    let t = run(&mut c, &cat, &[("browser_open", json!({"url": proof_url()})), ("browser_type", json!({"selector": "#q", "text": "secret-looking words"}))]);
    ended(&mut c, &t.id);
    let pick = match c.request(Request::BrowserPick { task: t.id.clone() }).unwrap() {
        Reply::BrowserPicked { pick } => pick,
        r => panic!("pick: {r:?}"),
    };
    for e in &pick.elements {
        eprintln!("{:<28} {:<40} role={:<8} name={:<14} text={:<22} box=({}, {}, {}, {})", e.short, e.selector, e.role, e.name, e.text.chars().take(20).collect::<String>(), e.x, e.y, e.w, e.h);
    }
    eprintln!("viewport {}x{}, {} elements", pick.width, pick.height, pick.elements.len());
    assert!(pick.width >= 600.0 && pick.height >= 300.0 && pick.elements.len() >= 12, "{}x{} {}", pick.width, pick.height, pick.elements.len());
    let find = |short: &str| pick.elements.iter().find(|e| e.short == short).unwrap_or_else(|| panic!("no {short} in the look"));
    let save = find("button#save");
    assert_eq!((save.selector.as_str(), save.role.as_str(), save.name.as_str(), save.text.as_str()), ("#save", "button", "Save", "Save"));
    assert!(save.w > 40.0 && save.h > 20.0 && save.x >= 0.0 && save.y >= 0.0 && save.x + save.w <= pick.width && save.y + save.h <= pick.height, "{save:?}");
    let cancel = find("button.cancel");
    assert_eq!(cancel.selector, "button.cancel");
    let close = find("button.icon-close");
    assert_eq!((close.role.as_str(), close.name.as_str()), ("button", "Close dialog"), "the accessible name is the aria-label, not the letter on it");
    let second = pick.elements.iter().find(|e| e.tag == "li" && e.text == "Mochi").expect("the second list item");
    assert_eq!(second.selector, "li:nth-of-type(2)", "the shortest selector that matches it alone (these are the page's only list items)");
    let nav = pick.elements.iter().find(|e| e.tag == "nav").expect("the nav");
    assert_eq!((nav.role.as_str(), nav.name.as_str()), ("navigation", ""), "a container's name is not all the words inside it");
    // A field's value is never in the look, as a text or a name, nor is a password's label.
    assert!(!pick.elements.iter().any(|e| e.text.contains("secret-looking") || e.name.contains("secret-looking")), "a typed value must not appear");
    let pw = pick.elements.iter().find(|e| e.selector == "#pw").expect("the password field");
    assert!(pw.name.is_empty() && pw.text.is_empty(), "{pw:?}");
    let mut sel: Vec<&str> = pick.elements.iter().map(|e| e.selector.as_str()).collect();
    let n = sel.len();
    sel.sort();
    sel.dedup();
    assert_eq!(sel.len(), n, "no two elements share a selector");
    keep("pick-picture.png", &pick.png.clone().expect("a picture of the same moment"));
    // The selectors are ones the cat's own tools can use: click the Cancel button by the selector the look gave.
    let use_it = run(&mut c, &cat, &[("browser_click", json!({"selector": cancel.selector})), ("browser_read", json!({}))]);
    ended(&mut c, &use_it.id);
    let calls = r.calls();
    let last = calls.last().unwrap();
    assert!(!calls[calls.len() - 2].error && last.text.contains("Cancelled"), "the selector reached the right element: {last:?}");
}

#[test]
#[ignore = "needs the shared Chrome: scripts/qa/browser-real.sh"]
fn a_click_that_leaves_for_another_site_is_undone_and_a_redirect_is_not_followed_in_real_chrome() {
    let r = rig("browser-real-leave");
    let mut c = r.client();
    turn_on(&mut c);
    set_mode(&mut c, PermissionMode::Full);
    let cat = miso(&mut c);
    let t = run(&mut c, &cat, &[("browser_open", json!({"url": proof_url()})), ("browser_click", json!({"selector": "#away"})), ("browser_open", json!({"url": format!("{}/redirect.html", proof_url())}))]);
    ended(&mut c, &t.id);
    r.dump();
    let calls = r.calls();
    assert!(calls[1].error && calls[1].text.contains("localhost") && calls[1].text.contains("went back"), "{:?}", calls[1]);
    assert!(calls[2].error && calls[2].text.contains("localhost"), "{:?}", calls[2]);
    assert!(shot(&mut c, &t.id).url.starts_with("http://127.0.0.1"), "back where it was");
}

#[test]
#[ignore = "needs the shared Chrome: scripts/qa/browser-real.sh"]
fn a_new_site_asks_under_ask_before_risky_steps_in_real_chrome() {
    let r = rig("browser-real-ask");
    let mut c = r.client();
    turn_on(&mut c);
    set_mode(&mut c, PermissionMode::Ask);
    let cat = miso(&mut c);
    let t = run(&mut c, &cat, &[("browser_open", json!({"url": proof_url()})), ("browser_read", json!({}))]);
    let mut asked = None;
    until("the request", || {
        asked = transcript(&mut c, &t.id).permissions.iter().find(|p| p.state == PermissionState::Pending).cloned();
        asked.is_some()
    });
    let p = asked.take().unwrap();
    eprintln!("asked: {} / {}", p.title, p.detail);
    assert!(p.title.starts_with("Open 127.0.0.1") && p.title.ends_with("in the cat's browser"), "{}", p.title);
    assert!(r.calls().is_empty(), "nothing opened before the person allowed it");
    assert_eq!(c.request(Request::AnswerPermission { permission: p.id, decision: Decision::AllowOnce, answers: vec![], note: None }).unwrap(), Reply::Ok);
    ended(&mut c, &t.id);
    assert!(r.calls()[0].text.contains("Opened Neko Proof Page"), "{:?}", r.calls());
}

#[test]
#[ignore = "needs the shared Chrome: scripts/qa/browser-real.sh"]
fn take_over_and_im_done_keep_the_page_in_real_chrome() {
    let r = rig("browser-real-takeover");
    let mut c = r.client();
    turn_on(&mut c);
    set_mode(&mut c, PermissionMode::Full);
    let cat = miso(&mut c);
    let t = run(&mut c, &cat, &[("browser_open", json!({"url": format!("{}/other.html", proof_url())}))]);
    ended(&mut c, &t.id);
    let s = match c.request(Request::BrowserTakeOver { task: t.id.clone() }).unwrap() {
        Reply::BrowserShot { shot } => shot,
        r => panic!("take over: {r:?}"),
    };
    eprintln!("taken: {:?} {} {}", s.state, s.url, s.title);
    assert_eq!(s.state, BrowserState::Taken);
    assert!(s.url.ends_with("/other.html"), "the person's page opens where the cat was: {}", s.url);
    let waiting = run(&mut c, &cat, &[("browser_read", json!({}))]);
    ended(&mut c, &waiting.id);
    let last = r.calls().pop().unwrap();
    assert!(last.error && last.text.contains("taken over"), "{last:?}");
    let back = match c.request(Request::BrowserHandBack { task: t.id.clone() }).unwrap() {
        Reply::BrowserShot { shot } => shot,
        r => panic!("hand back: {r:?}"),
    };
    assert_eq!(back.state, BrowserState::Idle);
    let after = run(&mut c, &cat, &[("browser_read", json!({}))]);
    ended(&mut c, &after.id);
    let last = r.calls().pop().unwrap();
    assert!(!last.error && last.text.contains("Second placeholder page"), "the cat has its browser again on the page the person left it on: {last:?}");
}
