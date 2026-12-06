//! The browser plugin in the real daemon (docs/knowledge/browser.md), with the fake CLI as `claude`, Neko's own MCP server really
//! started by it, and a fake CDP server in the daemon in place of Chrome (`NEKO_BROWSER_FAKE=1`): no real browser is ever started.
//! Off by default; a cat's tools open a page and the Browser tab's picture follows; a new site asks under "Ask before risky steps";
//! a password field is never typed into; a click that leaves for another site is undone; Take over opens a visible window and
//! "I'm done" closes it; Remove deletes the profiles.
//!
//! The fake CLI records every MCP call with its whole answer (`NEKO_FAKE_RECORD`); the tests read the answers there.

mod support;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use neko_protocol::client::Client;
use neko_protocol::*;
use serde_json::{Value, json};
use support::*;

const T: Duration = Duration::from_secs(40);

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

fn rig(name: &str, fake: &str) -> Rig {
    let dir = temp_dir(name);
    let record = dir.join("record.jsonl");
    let r = record.to_string_lossy().into_owned();
    Rig { d: Daemon::start_with(dir, &[("NEKO_BROWSER_FAKE", fake), ("NEKO_FAKE_RECORD", &r)]), record }
}

/// One MCP call of the fake CLI and what Neko answered.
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

    /// What the fake browser launcher wrote: one line for each start and stop.
    fn launches(&self) -> String {
        std::fs::read_to_string(self.d.dir.join("browser-fake.log")).unwrap_or_default()
    }

    fn profiles(&self) -> PathBuf {
        self.d.dir.join("browser/profiles")
    }

    /// Every MCP call so far, with its whole answer.
    fn calls(&self) -> Vec<Call> {
        std::fs::read_to_string(&self.record)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .filter_map(|v| v.get("mcp_call").cloned())
            .map(|m| Call { tool: m["tool"].as_str().unwrap_or("").to_owned(), error: m["error"].as_bool().unwrap_or(false), text: m["text"].as_str().unwrap_or("").to_owned() })
            .collect()
    }
}

fn set_mode(c: &mut Client, m: PermissionMode) {
    let s = Settings { runtime: "claude".into(), permission_mode: m, own_mcp: false, queue_first: false, ask_first_subagent: false, cattains_by_hand: false, mac_may_sleep: false, resume_after_restart: false, settle_after_done: false };
    assert_eq!(c.request(Request::SetSettings { settings: s.clone() }).unwrap(), Reply::Settings { settings: s });
}

fn browser(c: &mut Client) -> BrowserInfo {
    match c.request(Request::GetBrowser).unwrap() {
        Reply::Browser { browser } => browser,
        r => panic!("browser: {r:?}"),
    }
}

fn turn_on(c: &mut Client) {
    match c.request(Request::SetBrowserOn { on: true }).unwrap() {
        Reply::Browser { browser } => assert!(browser.on),
        r => panic!("set_browser_on: {r:?}"),
    }
}

fn shot(c: &mut Client, t: &TaskId) -> BrowserShot {
    match c.request(Request::BrowserShot { task: t.clone() }).unwrap() {
        Reply::BrowserShot { shot } => shot,
        r => panic!("browser_shot: {r:?}"),
    }
}

/// The id of the cat called miso (one of the three there from the start).
fn miso(c: &mut Client) -> String {
    let Reply::Cats { cats } = c.request(Request::ListCats).unwrap() else { panic!("list_cats") };
    cats.into_iter().find(|c| c.name == "miso").expect("miso").id
}

/// A thread of cat `cat` whose fake CLI calls these tools in turn, then ends.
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

/// Waits for the fake CLI's last words, "Done with my calls: …".
fn ended(c: &mut Client, id: &TaskId) {
    until("the run's last words", || transcript(c, id).parts.iter().any(|p| matches!(&p.body, PartBody::Agent { text, .. } if text.contains("Done with my calls"))));
    until("the run to end", || !task(c, id).status.is_active());
}

#[test]
fn the_browser_is_off_until_turned_on_and_a_run_is_offered_nothing_while_it_is() {
    let r = rig("browser-off", "1");
    let mut c = r.client();
    let b = browser(&mut c);
    assert!(!b.on, "off by default");
    assert_eq!(b.chrome.as_deref(), Some("Fake Chrome"));
    assert_eq!(b.profiles, 0);
    set_mode(&mut c, PermissionMode::Full);
    let cat = miso(&mut c);
    let t = run(&mut c, &cat, &[("browser_open", json!({"url": "https://example.com/"}))]);
    ended(&mut c, &t.id);
    let calls = r.calls();
    assert!(calls.is_empty() || calls[0].text.contains("No such tool"), "the tool is not offered while the plugin is off: {calls:?}");
    assert_eq!(r.launches(), "", "nothing was launched");
    assert_eq!(shot(&mut c, &t.id).state, BrowserState::Off);
    assert!(!r.profiles().exists(), "no profile was made");
}

#[test]
fn a_cats_run_opens_a_page_reads_it_and_the_tab_shows_the_picture() {
    let r = rig("browser-open", "1");
    let mut c = r.client();
    turn_on(&mut c);
    set_mode(&mut c, PermissionMode::Full);
    let cat = miso(&mut c);
    let t = run(&mut c, &cat, &[("browser_open", json!({"url": "example.com"})), ("browser_read", json!({})), ("browser_screenshot", json!({}))]);
    ended(&mut c, &t.id);
    let calls = r.calls();
    assert_eq!(calls.iter().map(|c| c.tool.as_str()).collect::<Vec<_>>(), ["browser_open", "browser_read", "browser_screenshot"]);
    assert!(calls.iter().all(|c| !c.error), "{calls:?}");
    assert!(calls[0].text.contains("Opened Example Domain (https://example.com/)"), "{}", calls[0].text);
    assert!(calls[1].text.contains("illustrative examples") && calls[1].text.contains("link \"More information...\""), "{}", calls[1].text);
    let s = shot(&mut c, &t.id);
    assert_eq!((s.state, s.url.as_str(), s.title.as_str()), (BrowserState::Open, "https://example.com/", "Example Domain"));
    assert!(s.png.as_deref().is_some_and(|p| p.starts_with("iVBOR")), "a PNG picture follows the step");
    assert!(r.launches().contains("launch headless") && r.launches().contains("about:blank"), "headless, first on a blank page: {}", r.launches());
    assert_eq!(browser(&mut c).profiles, 1, "a profile of its own on disk");
    // Another thread of the same cat has the same browser: no second launch, and it is on the page the first left.
    let again = run(&mut c, &cat, &[("browser_read", json!({}))]);
    ended(&mut c, &again.id);
    assert!(r.calls().last().unwrap().text.contains("Page: https://example.com/"));
    assert_eq!(r.launches().matches("launch").count(), 1, "{}", r.launches());
}

#[test]
fn a_new_site_asks_under_ask_before_risky_steps_and_nothing_opens_until_allowed() {
    let r = rig("browser-ask", "1");
    let mut c = r.client();
    turn_on(&mut c);
    set_mode(&mut c, PermissionMode::Ask);
    let cat = miso(&mut c);
    let t = run(&mut c, &cat, &[("browser_open", json!({"url": "https://example.org/"}))]);
    let mut asked = None;
    until("the request", || {
        asked = transcript(&mut c, &t.id).permissions.iter().find(|p| p.state == PermissionState::Pending).cloned();
        asked.is_some()
    });
    let p = asked.take().unwrap();
    assert_eq!((p.title.as_str(), p.detail.as_str()), ("Open example.org in the cat's browser", "https://example.org/"));
    assert_eq!(r.launches(), "", "nothing opens before the person allows it");
    assert_eq!(c.request(Request::AnswerPermission { permission: p.id.clone(), decision: Decision::Deny, answers: vec![], note: None }).unwrap(), Reply::Ok);
    until("the run to end", || !task(&mut c, &t.id).status.is_active());
    assert_eq!(r.launches(), "", "denied: no browser was started");
    // Allowed once: it opens.
    let t2 = run(&mut c, &cat, &[("browser_open", json!({"url": "https://example.org/"}))]);
    until("the second request", || {
        asked = transcript(&mut c, &t2.id).permissions.iter().find(|p| p.state == PermissionState::Pending).cloned();
        asked.is_some()
    });
    assert_eq!(c.request(Request::AnswerPermission { permission: asked.take().unwrap().id, decision: Decision::AllowOnce, answers: vec![], note: None }).unwrap(), Reply::Ok);
    ended(&mut c, &t2.id);
    assert!(r.calls().last().unwrap().text.contains("Opened Example Org"), "{:?}", r.calls().last());
}

#[test]
fn the_model_never_types_into_a_password_field_and_a_click_to_another_site_is_undone() {
    let r = rig("browser-guards", "1");
    let mut c = r.client();
    turn_on(&mut c);
    set_mode(&mut c, PermissionMode::Full);
    let cat = miso(&mut c);
    let t = run(
        &mut c,
        &cat,
        &[("browser_open", json!({"url": "https://example.com/login"})), ("browser_type", json!({"selector": "#email", "text": "asha@example.com"})), ("browser_type", json!({"selector": "#password", "text": "hunter2", "submit": true}))],
    );
    ended(&mut c, &t.id);
    let calls = r.calls();
    assert!(!calls[1].error, "an email goes in: {:?}", calls[1]);
    assert!(calls[2].error && calls[2].text.contains("password or secret field") && calls[2].text.contains("Take over"), "refused in words: {:?}", calls[2]);
    assert!(!calls.iter().any(|c| c.text.contains("hunter2")));
    let second = run(&mut c, &cat, &[("browser_open", json!({"url": "https://example.com/"})), ("browser_click", json!({"text": "Example Org"}))]);
    ended(&mut c, &second.id);
    let calls = r.calls();
    let last = calls.last().unwrap();
    assert!(last.error && last.text.contains("example.org") && last.text.contains("not asked about") && last.text.contains("went back"), "{last:?}");
    assert_eq!(shot(&mut c, &second.id).url, "https://example.com/", "back where it was: the browser never stays on a site nobody was asked about");
    let third = run(&mut c, &cat, &[("browser_open", json!({"url": "https://example.com/redirect"}))]);
    ended(&mut c, &third.id);
    let last = r.calls().pop().unwrap();
    assert!(last.error && last.text.contains("sent the browser to example.org"), "a redirect to another site is refused too: {last:?}");
}

#[test]
fn take_over_opens_a_window_the_cat_waits_and_im_done_gives_the_browser_back_where_it_was() {
    let r = rig("browser-takeover", "1");
    let mut c = r.client();
    turn_on(&mut c);
    set_mode(&mut c, PermissionMode::Full);
    let cat = miso(&mut c);
    let t = run(&mut c, &cat, &[("browser_open", json!({"url": "https://example.com/login"}))]);
    ended(&mut c, &t.id);
    let s = match c.request(Request::BrowserTakeOver { task: t.id.clone() }).unwrap() {
        Reply::BrowserShot { shot } => shot,
        r => panic!("take over: {r:?}"),
    };
    assert_eq!((s.state, s.url.as_str()), (BrowserState::Taken, "https://example.com/login"), "the window opens on the page the cat was on");
    assert!(r.launches().contains("stop headless") && r.launches().contains(&format!("launch headed {cat} https://example.com/login")), "{}", r.launches());
    assert_eq!(shot(&mut c, &t.id).state, BrowserState::Taken);
    // The cat is told to wait, and does not start a browser of its own.
    let waiting = run(&mut c, &cat, &[("browser_read", json!({}))]);
    ended(&mut c, &waiting.id);
    let last = r.calls().pop().unwrap();
    assert!(last.error && last.text.contains("taken over") && last.text.contains("I'm done"), "{last:?}");
    assert_eq!(r.launches().matches("launch").count(), 2, "one headless, one headed, no more: {}", r.launches());
    // I'm done.
    let back = match c.request(Request::BrowserHandBack { task: t.id.clone() }).unwrap() {
        Reply::BrowserShot { shot } => shot,
        r => panic!("hand back: {r:?}"),
    };
    assert_eq!(back.state, BrowserState::Idle);
    assert!(r.launches().contains("stop headed"), "the window closed: {}", r.launches());
    let after = run(&mut c, &cat, &[("browser_read", json!({}))]);
    ended(&mut c, &after.id);
    let last = r.calls().pop().unwrap();
    assert!(!last.error && last.text.contains("Sign in"), "the cat has its browser again, on the page the person left it on: {last:?}");
    assert!(r.launches().trim_end().ends_with(&format!("launch headless {cat} https://example.com/login")), "opened again headless on that page: {}", r.launches());
    assert!(r.profiles().join(&cat).join("chrome").exists(), "the profile stayed");
}

#[test]
fn removing_the_plugin_deletes_every_profile_and_turns_it_off() {
    let r = rig("browser-remove", "1");
    let mut c = r.client();
    turn_on(&mut c);
    set_mode(&mut c, PermissionMode::Full);
    let cat = miso(&mut c);
    let t = run(&mut c, &cat, &[("browser_open", json!({"url": "https://example.com/"}))]);
    ended(&mut c, &t.id);
    assert_eq!(browser(&mut c).profiles, 1);
    assert!(r.profiles().is_dir());
    match c.request(Request::RemoveBrowser).unwrap() {
        Reply::Browser { browser } => assert_eq!((browser.on, browser.profiles), (false, 0)),
        r => panic!("remove: {r:?}"),
    }
    assert!(!r.d.dir.join("browser").exists(), "every profile, and everything else the plugin kept, is gone");
    assert!(r.launches().contains("stop headless"), "its browser was closed first");
    assert_eq!(shot(&mut c, &t.id).state, BrowserState::Off);
}

#[test]
fn with_no_chrome_the_plugin_says_so_plainly_and_a_call_says_why_it_failed() {
    let r = rig("browser-nochrome", "none");
    let mut c = r.client();
    let b = browser(&mut c);
    assert!(b.chrome.is_none() && b.problem.as_deref().is_some_and(|p| p.contains("No Chrome was found")), "{b:?}");
    turn_on(&mut c);
    set_mode(&mut c, PermissionMode::Full);
    let cat = miso(&mut c);
    let t = run(&mut c, &cat, &[("browser_open", json!({"url": "https://example.com/"}))]);
    ended(&mut c, &t.id);
    let last = r.calls().pop().unwrap();
    assert!(last.error && last.text.contains("No Chrome was found"), "{last:?}");
    assert_eq!(shot(&mut c, &t.id).notice.as_deref().map(|n| n.contains("No Chrome")), Some(true));
}

#[test]
fn pointing_at_an_element_gives_a_frozen_look_at_the_cats_page_and_opens_nothing() {
    let r = rig("browser-pick", "1");
    let mut c = r.client();
    set_mode(&mut c, PermissionMode::Full);
    let cat = miso(&mut c);
    let t = run(&mut c, &cat, &[("browser_read", json!({}))]);
    // Off: refused, and nothing was started.
    match c.request(Request::BrowserPick { task: t.id.clone() }).unwrap() {
        Reply::Error { message, .. } => assert!(message.contains("plugin is off"), "{message}"),
        r => panic!("pick while off: {r:?}"),
    }
    turn_on(&mut c);
    // On, but no page is open for this cat: said in words, and still nothing is started by looking.
    match c.request(Request::BrowserPick { task: t.id.clone() }).unwrap() {
        Reply::Error { message, .. } => assert!(message.contains("No page is open"), "{message}"),
        r => panic!("pick with no page: {r:?}"),
    }
    assert_eq!(r.launches(), "", "pointing never starts a browser");
    let open = run(&mut c, &cat, &[("browser_open", json!({"url": "https://example.com/"}))]);
    ended(&mut c, &open.id);
    let pick = match c.request(Request::BrowserPick { task: open.id.clone() }).unwrap() {
        Reply::BrowserPicked { pick } => pick,
        r => panic!("pick: {r:?}"),
    };
    assert_eq!((pick.url.as_str(), pick.title.as_str(), pick.width, pick.height), ("https://example.com/", "Example Domain", 480.0, 300.0));
    assert!(pick.png.as_deref().is_some_and(|p| p.starts_with("iVBOR")), "the picture of the same moment");
    let more = pick.elements.iter().find(|e| e.text == "More information..." && e.tag == "a").expect("the link is in the look");
    assert_eq!((more.selector.as_str(), more.role.as_str(), more.name.as_str(), more.short.as_str()), ("body > div > p:nth-of-type(2) > a", "link", "More information...", "a"));
    assert!(more.w > 0.0 && more.h > 0.0 && more.x + more.w <= pick.width && more.y + more.h <= pick.height, "a box inside the page: {more:?}");
    assert!(pick.elements.iter().all(|e| !e.selector.is_empty()), "every element has a selector to act on");
    assert_eq!(r.launches().matches("launch").count(), 1, "{}", r.launches());
    // The selector it gives is one the cat's own tool can use.
    let click = run(&mut c, &cat, &[("browser_click", json!({"selector": more.selector}))]);
    ended(&mut c, &click.id);
    let last = r.calls().pop().unwrap();
    assert!(!last.error && last.text.contains("More Information"), "{last:?}");
}
