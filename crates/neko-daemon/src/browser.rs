//! The browser plugin in the daemon (docs/knowledge/browser.md): each cat's own Chrome profile, the tools a run is given
//! (`browser_open`, `browser_read`, `browser_click`, `browser_type`, `browser_screenshot`, served through Neko's own MCP server while
//! the plugin is on), the picture the Browser tab shows, Take over and I'm done, and removal.
//!
//! - **Off until the person turns it on** (`bundled_plugins`, store 25): with the switch off a run is offered no browser tool and a call
//!   to one says so; nothing is ever launched.
//! - **One browser for each cat**, found by the thread's cat (a thread with no cat has one of its own). Its profile is
//!   `<data>/browser/profiles/<key>/chrome`, so a sign-in belongs to one cat and the person's own Chrome is never touched. The browser
//!   is opened by a run's first tool call, runs headless, and is closed after five idle minutes (the sign-in is on disk).
//! - **Take over** closes the headless browser and opens the same profile in a window the person can use; the cat's tools say so and
//!   wait. **I'm done** closes the window and the cat has its browser again, on the page the person left it on.
//! - **A password field is never typed into by the model** (`neko_plugin_browser::js::IS_PASSWORD`): the tool answers that the person
//!   takes over. A click or a redirect that leaves for a site the person was not asked about is undone and said.
//! - Nothing here waits on a browser while holding the core's lock, and a screen's picture request never waits for a tool call: it
//!   reads the last picture, and only takes a fresh one when the cat is not in the middle of a step.
//!
//! `NEKO_BROWSER_CDP_URL` (debug daemons only) connects to a Chrome somebody else runs, in a context and a page of its own, instead of
//! starting one: `scripts/qa/browser-real.sh` uses it with the shared headless Chrome. The product path is not touched by it.
//!
//! Tests and the QA rig set `NEKO_BROWSER_FAKE` on a debug daemon: `1` starts a fake CDP server in the daemon for each launch
//! (`neko_plugin_browser::fake`), `none` says there is no Chrome. A release build never reads it.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, TryLockError};
use std::time::{Duration, Instant};

use neko_plugin_browser::cdp::{Cdp, WsCdp, page_ws};
use neko_plugin_browser::chrome::{ChromeLauncher, ExistingChrome, Launcher, Running, reap};
use neko_plugin_browser::fake::FakeLauncher;
use neko_plugin_browser::page::{Page, PageError, TEXT_MAX};
use neko_plugin_browser::tools::{PASSWORD_WORDS, TAKEN_WORDS};
use neko_protocol::{BrowserInfo, BrowserShot, BrowserState, ErrorCode, Reply, TaskId};
use serde_json::{Value, json};

use crate::runs::McpRun;
use crate::server::{Shared, lock};

/// A browser nobody has used for this long is closed. Its sign-ins are on disk, so the next call opens it again where it was.
const IDLE_CLOSE: Duration = Duration::from_secs(5 * 60);
/// How old a picture may be before a screen's request takes a fresh one (when the cat is not mid-step).
const FRESH_MS: i64 = 1_200;
/// How long the person's request waits for a cat that is in the middle of a step.
const BUSY_WAIT: Duration = Duration::from_secs(6);
/// How long a page may take to load during `browser_open` (shorter than the page code's own limit: the tool must answer).
const OPEN_LOAD: Duration = Duration::from_secs(14);

/// One cat's browser.
struct Profile {
    running: Option<Box<dyn Running>>,
    cdp: Option<WsCdp>,
    headed: bool,
    taken: bool,
    /// The page the cat was on, for opening again where it was.
    url: String,
    title: String,
    last_used: Instant,
    /// Sites the person was asked about (and allowed) since this browser opened.
    allowed: HashSet<String>,
    reaped: bool,
}

/// What a screen is shown; kept apart from the profile so a screen never waits for a step.
#[derive(Default, Clone)]
struct Cache {
    state: Option<BrowserState>,
    url: String,
    title: String,
    png: Option<String>,
    at_ms: i64,
    notice: Option<String>,
}

struct Entry {
    profile: Mutex<Profile>,
    cache: Mutex<Cache>,
}

struct Host {
    data: PathBuf,
    launcher: Box<dyn Launcher>,
    entries: Mutex<HashMap<String, Arc<Entry>>>,
    closing: AtomicBool,
}

fn hosts() -> &'static Mutex<HashMap<PathBuf, Arc<Host>>> {
    static H: OnceLock<Mutex<HashMap<PathBuf, Arc<Host>>>> = OnceLock::new();
    H.get_or_init(|| Mutex::new(HashMap::new()))
}

fn launcher_for(data: &Path) -> Box<dyn Launcher> {
    match neko_core::dev::var("NEKO_BROWSER_FAKE").as_deref() {
        Some("none") => Box::new(FakeLauncher { log: None, missing: true }),
        Some(_) => Box::new(FakeLauncher::new(Some(data.join("browser-fake.log")))),
        // Debug builds only: connect to a Chrome somebody else runs (a context and a page of its own) instead of starting one.
        None => match neko_core::dev::var("NEKO_BROWSER_CDP_URL") {
            Some(url) => Box::new(ExistingChrome::from_url(&url)),
            None => Box::new(ChromeLauncher::new()),
        },
    }
}

fn host(shared: &Shared) -> Arc<Host> {
    let data = shared.runs.data_dir.clone();
    let mut map = lock(hosts());
    if let Some(h) = map.get(&data) {
        return h.clone();
    }
    let h = Arc::new(Host { launcher: launcher_for(&data), data: data.clone(), entries: Mutex::new(HashMap::new()), closing: AtomicBool::new(false) });
    let weak = Arc::downgrade(&h);
    // Closes a browser nobody has used for a while.
    let _ = std::thread::Builder::new().name("neko-browser-idle".into()).spawn(move || {
        loop {
            std::thread::sleep(Duration::from_secs(20));
            let Some(h) = weak.upgrade() else { return };
            if h.closing.load(Ordering::SeqCst) {
                return;
            }
            let entries: Vec<Arc<Entry>> = lock(&h.entries).values().cloned().collect();
            for e in entries {
                if let Ok(mut p) = e.profile.try_lock()
                    && p.running.is_some()
                    && !p.taken
                    && p.last_used.elapsed() >= IDLE_CLOSE
                {
                    close(&mut p);
                    lock(&e.cache).state = Some(BrowserState::Idle);
                }
            }
        }
    });
    map.insert(data, h.clone());
    h
}

fn now_ms(shared: &Shared) -> i64 {
    lock(&shared.core).now()
}

fn plock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    lock(m)
}

/// Quits the browser of a profile, keeping the profile on disk and the page it was on.
fn close(p: &mut Profile) {
    p.cdp = None;
    if let Some(mut r) = p.running.take() {
        r.stop();
    }
    p.headed = false;
    p.allowed.clear();
}

impl Host {
    fn entry(&self, key: &str) -> Arc<Entry> {
        lock(&self.entries)
            .entry(key.to_owned())
            .or_insert_with(|| {
                Arc::new(Entry {
                    profile: Mutex::new(Profile { running: None, cdp: None, headed: false, taken: false, url: String::new(), title: String::new(), last_used: Instant::now(), allowed: HashSet::new(), reaped: false }),
                    cache: Mutex::new(Cache::default()),
                })
            })
            .clone()
    }

    fn profile_dir(&self, key: &str) -> PathBuf {
        neko_plugin_browser::profile_dir(&self.data, key)
    }

    fn pid_file(&self, key: &str) -> PathBuf {
        self.profile_dir(key).parent().map(|p| p.join("pid")).unwrap_or_default()
    }

    /// Opens the browser of `key` if it is not open (a call after the person quit it, or after it idled out), and connects to its page.
    fn ensure(&self, key: &str, p: &mut Profile, headed: bool) -> Result<(), String> {
        if p.running.as_mut().is_some_and(|r| !r.alive()) {
            p.cdp = None;
            p.running = None;
        }
        if p.running.is_none() {
            let dir = self.profile_dir(key);
            if !p.reaped {
                p.reaped = true;
                reap(&self.pid_file(key), &dir);
            }
            let start = (!p.url.is_empty()).then(|| p.url.clone());
            // The page it is opened on was allowed when it was first opened.
            if let Some(host) = start.as_deref().and_then(neko_plugin_browser::host_of) {
                p.allowed.insert(host);
            }
            let run = self.launcher.launch(&dir, headed, start.as_deref())?;
            if let Some(pid) = run.pid() {
                let _ = std::fs::write(self.pid_file(key), pid.to_string());
            }
            p.running = Some(run);
            p.headed = headed;
            p.cdp = None;
        }
        if p.cdp.is_none() {
            let addr = p.running.as_ref().map(|r| r.addr()).unwrap_or_default();
            let ws = match p.running.as_ref().and_then(|r| r.page_ws()) {
                Some(ws) => ws,
                None => page_ws(&addr, Duration::from_secs(10)).map_err(|e| format!("The browser did not give a page: {e}."))?,
            };
            let mut cdp = WsCdp::connect(&ws, Duration::from_secs(10)).map_err(|e| format!("Neko could not reach the browser: {e}."))?;
            // A browser opened on a page is still loading it when its link comes up: wait, so the first read is not of an empty page.
            if !p.url.is_empty() {
                Page::new(&mut cdp as &mut dyn Cdp).wait_ready(Duration::from_secs(8));
            }
            p.cdp = Some(cdp);
        }
        Ok(())
    }
}

/// Which profile a thread's browser is: its cat's, else the thread's own. A kitten uses its thread's. Also the name to show.
fn key_of(shared: &Shared, task: &TaskId) -> (String, Option<String>) {
    let core = lock(&shared.core);
    let root = core.store.get_task(task).ok().flatten().map(|t| t.subagent.as_ref().map_or(t.id.clone(), |s| s.root.clone())).unwrap_or_else(|| task.clone());
    let cat = core.store.get_task(&root).ok().flatten().and_then(|t| t.cat);
    match cat {
        Some(id) => {
            let name = core.store.get_cat(&id).ok().flatten().map(|c| c.name);
            (id, name)
        }
        None => (root.0, None),
    }
}

fn on(shared: &Shared) -> bool {
    lock(&shared.core).store.bundled_on(neko_plugin_browser::PLUGIN).unwrap_or(false)
}

fn answer(text: impl Into<String>, error: bool) -> Value {
    json!({"text": text.into(), "error": error})
}

/// `{"on": …}` for the run's MCP server: whether to list the browser's tools.
pub fn offered(shared: &Shared) -> Value {
    json!({"on": on(shared)})
}

/// The same site, for a redirect: `www.` does not count as another.
fn same_site(a: &str, b: &str) -> bool {
    let strip = |h: &str| h.strip_prefix("www.").unwrap_or(h).to_owned();
    strip(a) == strip(b)
}

/// A page call, opening the browser first and opening it again once if it went away under the call.
fn with_page<T>(h: &Host, key: &str, p: &mut Profile, mut f: impl FnMut(&mut Page<'_>) -> Result<T, PageError>) -> Result<T, String> {
    for attempt in 0..2 {
        h.ensure(key, p, false)?;
        let r = {
            let cdp = p.cdp.as_mut().expect("ensure connects");
            f(&mut Page::new(cdp as &mut dyn Cdp))
        };
        match r {
            Ok(v) => return Ok(v),
            Err(PageError::Gone) if attempt == 0 => {
                // The person closed it, or it crashed: start it again.
                p.cdp = None;
                p.running = None;
            }
            Err(PageError::Gone) => return Err("The browser keeps closing. Try again, or open Settings to see whether Chrome works.".into()),
            Err(PageError::Password) => return Err(PASSWORD_WORDS.to_owned()),
            Err(PageError::Said(m)) => return Err(m),
        }
    }
    Err("The browser could not be used.".into())
}

/// A fresh picture and where the page is, into the cache. Best effort: a step's answer never depends on it.
fn refresh(shared: &Shared, e: &Entry, p: &mut Profile, state: BrowserState) {
    let at = now_ms(shared);
    let Some(cdp) = p.cdp.as_mut() else { return };
    let mut page = Page::new(cdp as &mut dyn Cdp);
    let where_ = page.whereabouts().ok();
    let shot = page.screenshot().ok();
    if let Some(w) = &where_ {
        p.url = w.url.clone();
        p.title = w.title.clone();
    }
    let mut c = plock(&e.cache);
    c.state = Some(state);
    c.at_ms = at;
    c.notice = None;
    if let Some(w) = where_ {
        c.url = w.url;
        c.title = w.title;
    }
    if shot.is_some() {
        c.png = shot;
    }
}

/// One tool call from a run.
pub fn tool(shared: &Arc<Shared>, run: &McpRun, name: &str, args: &Value) -> Value {
    if !on(shared) {
        return answer("The browser plugin is off. Tell the person it is in Settings, under Plugins: they turn it on there.", true);
    }
    let h = host(shared);
    let (key, _) = key_of(shared, &run.task);
    let e = h.entry(&key);
    let mut p = plock(&e.profile);
    if p.taken {
        return answer(TAKEN_WORDS, true);
    }
    p.last_used = Instant::now();
    let text = |k: &str| args[k].as_str().map(str::trim).filter(|v| !v.is_empty());
    let said = match name {
        "browser_open" => open(&h, &key, &mut p, args["url"].as_str().unwrap_or("")),
        "browser_read" => with_page(&h, &key, &mut p, |pg| pg.read(TEXT_MAX)).map(|r| (r.render(), None)),
        "browser_click" => with_page(&h, &key, &mut p, |pg| pg.click(text("selector"), text("text"))).and_then(|what| after_click(&h, &key, &mut p, what)).map(|t| (t, None)),
        "browser_type" => {
            let words = args["text"].as_str().unwrap_or("").to_owned();
            let submit = args["submit"].as_bool().unwrap_or(false);
            with_page(&h, &key, &mut p, |pg| pg.type_text(text("selector"), text("field"), &words, submit)).and_then(|()| after_click(&h, &key, &mut p, format!("typed {} characters", words.chars().count()))).map(|t| (t, None))
        }
        "browser_screenshot" => with_page(&h, &key, &mut p, |pg| pg.screenshot()).map(|png| {
            let w = p.cdp.as_mut().and_then(|c| Page::new(c as &mut dyn Cdp).whereabouts().ok());
            (format!("A picture of the page{}. The person sees it in this cat's Browser tab.", w.map(|w| format!(" {} ({})", w.title, w.url)).unwrap_or_default()), Some(png))
        }),
        other => Err(format!("Neko has no browser tool called {other}.")),
    };
    // The picture the Browser tab shows follows every step, so the person sees the cat work.
    if p.cdp.is_some() {
        refresh(shared, &e, &mut p, BrowserState::Open);
    }
    match said {
        Ok((text, Some(png))) => json!({"text": text, "error": false, "image": png}),
        Ok((text, None)) => answer(text, false),
        Err(why) => {
            if p.cdp.is_none() {
                plock(&e.cache).notice = Some(why.clone());
            }
            answer(why, true)
        }
    }
}

/// `browser_open`: opens the address, then holds the cat to the site it was allowed to open.
fn open(h: &Host, key: &str, p: &mut Profile, url: &str) -> Result<(String, Option<String>), String> {
    let url = neko_plugin_browser::clean_url(url)?;
    let asked = neko_plugin_browser::host_of(&url).unwrap_or_default();
    let before = p.url.clone();
    let (at, loaded) = with_page(h, key, p, |pg| pg.open(&url, OPEN_LOAD))?;
    let now = neko_plugin_browser::host_of(&at.url).unwrap_or_default();
    if !same_site(&asked, &now) && !p.allowed.iter().any(|a| same_site(a, &now)) {
        // Redirected to a site nobody was asked about: back to where it was.
        let back = if before.is_empty() { "about:blank".to_owned() } else { before };
        let _ = with_page(h, key, p, |pg| pg.open(&back, Duration::from_secs(5)).map(|_| ()));
        return Err(format!("{asked} sent the browser to {now}, a site the person was not asked about. The browser went back. If you want {now}, open it with browser_open."));
    }
    p.allowed.insert(asked);
    p.url = at.url.clone();
    p.title = at.title.clone();
    let mut text = format!("Opened {} ({}).", at.title, at.url);
    if !loaded {
        text.push_str(" The page was still loading after a few seconds; read it again in a moment.");
    }
    text.push_str(" Use browser_read to read it.");
    Ok((text, None))
}

/// After a click or typing: if the page now sits on a site the person was not asked about, go back and say so.
fn after_click(h: &Host, key: &str, p: &mut Profile, what: String) -> Result<String, String> {
    std::thread::sleep(Duration::from_millis(150));
    // A click that follows a link is still loading the next page: wait for it, so the title said is the new page's.
    let at = with_page(h, key, p, |pg| {
        pg.wait_ready(Duration::from_secs(4));
        pg.whereabouts()
    })?;
    let now = neko_plugin_browser::host_of(&at.url).unwrap_or_default();
    let known = p.url.clone();
    if !now.is_empty() && !p.allowed.iter().any(|a| same_site(a, &now)) {
        let back = if known.is_empty() { "about:blank".to_owned() } else { known };
        let _ = with_page(h, key, p, |pg| pg.open(&back, Duration::from_secs(5)).map(|_| ()));
        return Err(format!("That led to {now}, a site the person was not asked about, so the browser went back. If you want {now}, open it with browser_open."));
    }
    p.url = at.url.clone();
    p.title = at.title.clone();
    Ok(format!("Done: {what}. The page is now {} ({}).", at.title, at.url))
}

// ---- What the person does -----------------------------------------------------------------------------------------------------

fn info(shared: &Shared) -> BrowserInfo {
    let h = host(shared);
    let (chrome, problem) = match h.launcher.available() {
        Ok(name) => (Some(name), None),
        Err(why) => (None, Some(why)),
    };
    BrowserInfo { on: on(shared), chrome, problem, profiles: neko_plugin_browser::profile_keys(&h.data).len() as u32 }
}

pub fn get(shared: &Shared) -> Reply {
    Reply::Browser { browser: info(shared) }
}

fn close_all(h: &Host) {
    let entries: Vec<Arc<Entry>> = lock(&h.entries).values().cloned().collect();
    for e in entries {
        let mut p = plock(&e.profile);
        close(&mut p);
        p.taken = false;
        let mut c = plock(&e.cache);
        c.state = None;
        c.png = None;
    }
}

/// Safe mode began: every cat's browser is closed (the profiles stay, the switch is left as it was).
pub fn close_for_safe_mode(shared: &Shared) {
    let h = host(shared);
    close_all(&h);
}

/// `set_browser_on`: Off closes every browser, keeps every profile.
pub fn set_on(shared: &Shared, on: bool) -> Reply {
    let h = host(shared);
    {
        let core = lock(&shared.core);
        let now = core.now();
        if let Err(e) = core.store.set_bundled_on(neko_plugin_browser::PLUGIN, on, now) {
            return Reply::error(ErrorCode::Internal, format!("Neko could not keep that: {e}"));
        }
    }
    if !on {
        close_all(&h);
    }
    get(shared)
}

/// `remove_browser`: every browser closed, every profile deleted, the plugin off.
pub fn remove(shared: &Shared) -> Reply {
    let h = host(shared);
    close_all(&h);
    lock(&h.entries).clear();
    if let Err(e) = neko_plugin_browser::remove_all(&h.data) {
        return Reply::error(ErrorCode::Internal, format!("Neko could not delete the browser's data: {e}. Nothing else was changed."));
    }
    {
        let core = lock(&shared.core);
        let now = core.now();
        if let Err(e) = core.store.set_bundled_on(neko_plugin_browser::PLUGIN, false, now) {
            return Reply::error(ErrorCode::Internal, format!("Neko deleted the profiles but could not keep the switch: {e}"));
        }
    }
    get(shared)
}

fn shot_of(task: &TaskId, name: Option<String>, state: BrowserState, c: &Cache) -> BrowserShot {
    BrowserShot { task: task.clone(), state, cat: name, url: c.url.clone(), title: c.title.clone(), png: c.png.clone(), at_ms: c.at_ms, notice: c.notice.clone() }
}

/// Waits for the cat's step to end, a few seconds at most.
fn lock_for(e: &Entry, within: Duration) -> Option<MutexGuard<'_, Profile>> {
    let end = Instant::now() + within;
    loop {
        match e.profile.try_lock() {
            Ok(g) => return Some(g),
            Err(TryLockError::Poisoned(g)) => return Some(g.into_inner()),
            Err(TryLockError::WouldBlock) if Instant::now() < end => std::thread::sleep(Duration::from_millis(40)),
            Err(TryLockError::WouldBlock) => return None,
        }
    }
}

/// `browser_shot`: the last picture, fresh when the cat is not mid-step.
pub fn shot(shared: &Shared, task: &TaskId) -> Reply {
    let h = host(shared);
    let (key, name) = key_of(shared, task);
    if !on(shared) {
        return Reply::BrowserShot { shot: shot_of(task, name, BrowserState::Off, &Cache::default()) };
    }
    let e = h.entry(&key);
    let now = now_ms(shared);
    let stale = now - plock(&e.cache).at_ms > FRESH_MS;
    if stale && let Ok(mut p) = e.profile.try_lock() {
        // A browser nobody has opened stays shut: only look at one that is open.
        if p.running.as_mut().is_some_and(|r| r.alive()) && p.cdp.is_some() {
            let state = if p.taken { BrowserState::Taken } else { BrowserState::Open };
            refresh(shared, &e, &mut p, state);
        } else if p.taken {
            plock(&e.cache).notice = Some("The window was closed. Press I'm done to give the browser back.".into());
        }
    }
    let taken = match e.profile.try_lock() {
        Ok(p) => p.taken,
        Err(TryLockError::Poisoned(g)) => g.into_inner().taken,
        Err(TryLockError::WouldBlock) => plock(&e.cache).state == Some(BrowserState::Taken),
    };
    let c = plock(&e.cache).clone();
    let state = if taken {
        BrowserState::Taken
    } else if c.state == Some(BrowserState::Open) {
        BrowserState::Open
    } else {
        BrowserState::Idle
    };
    Reply::BrowserShot { shot: shot_of(task, name, state, &c) }
}

/// `browser_pick`: a frozen look at the page the cat's browser is on, for pointing at an element in the Browser tab. The picture and the
/// elements are taken one after the other under the browser's lock, so they are of the same moment. Nothing is opened for it: with no
/// page open there is nothing to point at, and the answer says so.
pub fn pick(shared: &Shared, task: &TaskId) -> Reply {
    if !on(shared) {
        return Reply::error(ErrorCode::Refused, "The browser plugin is off. Turn it on in Settings first.");
    }
    let h = host(shared);
    let (key, _) = key_of(shared, task);
    let e = h.entry(&key);
    let Some(mut p) = lock_for(&e, BUSY_WAIT) else {
        return Reply::error(ErrorCode::Busy, "The cat is in the middle of a step in its browser. Try again in a moment.");
    };
    if !p.running.as_mut().is_some_and(|r| r.alive()) || p.cdp.is_none() {
        return Reply::error(ErrorCode::Refused, "No page is open in this cat's browser yet. Ask the cat to open one, then point at it.");
    }
    let looked = {
        let cdp = p.cdp.as_mut().expect("checked above");
        let mut page = Page::new(cdp as &mut dyn Cdp);
        page.pick(neko_protocol::PICK_MAX).and_then(|pick| page.screenshot().map(|png| (pick, png)))
    };
    match looked {
        Ok((pick, png)) => {
            p.last_used = Instant::now();
            Reply::BrowserPicked {
                pick: neko_protocol::BrowserPick {
                    task: task.clone(),
                    url: pick.at.url,
                    title: pick.at.title,
                    width: pick.width,
                    height: pick.height,
                    png: Some(png),
                    elements: pick
                        .elements
                        .into_iter()
                        .map(|e| neko_protocol::PickElement { selector: e.selector, short: e.short, tag: e.tag, text: e.text, role: e.role, name: e.name, x: e.x, y: e.y, w: e.w, h: e.h })
                        .collect(),
                },
            }
        }
        Err(PageError::Said(m)) => Reply::error(ErrorCode::Refused, m),
        Err(_) => Reply::error(ErrorCode::Refused, "The browser could not be looked at just now. Try again."),
    }
}

/// `browser_take_over`: the headless browser is closed and the same profile opens in a window for the person.
pub fn take_over(shared: &Shared, task: &TaskId) -> Reply {
    if !on(shared) {
        return Reply::error(ErrorCode::Refused, "The browser plugin is off. Turn it on in Settings first.");
    }
    let h = host(shared);
    let (key, name) = key_of(shared, task);
    let e = h.entry(&key);
    let Some(mut p) = lock_for(&e, BUSY_WAIT) else {
        return Reply::error(ErrorCode::Busy, "The cat is in the middle of a step in its browser. Try again in a moment.");
    };
    if !p.taken {
        // The page the cat was on, so the window opens there.
        if let Some(cdp) = p.cdp.as_mut()
            && let Ok(w) = Page::new(cdp as &mut dyn Cdp).whereabouts()
        {
            p.url = w.url;
            p.title = w.title;
        }
        close(&mut p);
        if let Err(why) = h.ensure(&key, &mut p, true) {
            let mut c = plock(&e.cache);
            c.notice = Some(why.clone());
            return Reply::error(ErrorCode::Refused, why);
        }
        p.taken = true;
        if let Some(cdp) = p.cdp.as_mut() {
            Page::new(cdp as &mut dyn Cdp).bring_to_front();
        }
        refresh(shared, &e, &mut p, BrowserState::Taken);
    }
    p.last_used = Instant::now();
    let c = plock(&e.cache).clone();
    Reply::BrowserShot { shot: shot_of(task, name, BrowserState::Taken, &c) }
}

/// `browser_hand_back`: the window closes, the sign-ins stay, the cat has its browser again.
pub fn hand_back(shared: &Shared, task: &TaskId) -> Reply {
    let h = host(shared);
    let (key, name) = key_of(shared, task);
    let e = h.entry(&key);
    let Some(mut p) = lock_for(&e, BUSY_WAIT) else {
        return Reply::error(ErrorCode::Busy, "The browser is busy for a moment. Try again.");
    };
    if p.taken {
        if p.cdp.is_some() {
            refresh(shared, &e, &mut p, BrowserState::Taken);
        }
        close(&mut p);
        p.taken = false;
        p.last_used = Instant::now();
        let mut c = plock(&e.cache);
        c.state = Some(BrowserState::Idle);
        c.notice = Some("Handed back. Sign-ins are kept for this cat.".into());
    }
    let c = plock(&e.cache).clone();
    Reply::BrowserShot { shot: shot_of(task, name, BrowserState::Idle, &c) }
}

/// A request that may wait on a browser (starting, a step in flight): answered on a thread of its own, so a connection never waits for it.
pub fn is_slow(r: &neko_protocol::Request) -> bool {
    use neko_protocol::Request as R;
    matches!(r, R::GetBrowser | R::SetBrowserOn { .. } | R::RemoveBrowser | R::BrowserShot { .. } | R::BrowserPick { .. } | R::BrowserTakeOver { .. } | R::BrowserHandBack { .. })
}

/// Answers a browser request on a thread of its own and sends the reply to its connection.
pub fn spawn(shared: &Arc<Shared>, conn: u64, reply_id: u64, request: neko_protocol::Request) {
    use neko_protocol::Request as R;
    let s = shared.clone();
    let spawned = std::thread::Builder::new().name("neko-browser-request".into()).spawn(move || {
        let reply = match request {
            R::GetBrowser => get(&s),
            R::SetBrowserOn { on } => set_on(&s, on),
            R::RemoveBrowser => remove(&s),
            R::BrowserShot { task } => shot(&s, &task),
            R::BrowserPick { task } => pick(&s, &task),
            R::BrowserTakeOver { task } => take_over(&s, &task),
            R::BrowserHandBack { task } => hand_back(&s, &task),
            _ => Reply::error(ErrorCode::BadRequest, "That is not a browser request."),
        };
        s.send_to(conn, &neko_protocol::ServerMessage::Reply { id: reply_id, reply });
    });
    if spawned.is_err() {
        shared.send_to(conn, &neko_protocol::ServerMessage::Reply { id: reply_id, reply: Reply::error(ErrorCode::Internal, "Neko could not start to answer that.") });
    }
}

/// The daemon is stopping: every browser it opened is closed.
pub fn stopping(shared: &Shared) {
    let h = lock(hosts()).get(&shared.runs.data_dir).cloned();
    if let Some(h) = h {
        h.closing.store(true, Ordering::SeqCst);
        // A step in flight finishes or is abandoned with the process; the browsers are asked to quit, not waited on forever.
        let entries: Vec<Arc<Entry>> = lock(&h.entries).values().cloned().collect();
        for e in entries {
            if let Some(mut p) = lock_for(&e, Duration::from_secs(2)) {
                close(&mut p);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_redirect_to_www_is_the_same_site() {
        assert!(same_site("example.com", "www.example.com"));
        assert!(same_site("www.example.com", "example.com"));
        assert!(!same_site("example.com", "example.org"));
    }

    #[test]
    fn the_tool_names_the_plugin_offers_are_the_ones_the_policy_knows() {
        use neko_core::claude::stream::action;
        use neko_core::runtime::Action;
        for name in neko_plugin_browser::tools::NAMES {
            let a = action(&format!("mcp__neko__{name}"), &json!({"url": "https://example.com/"}), "/w");
            if *name == "browser_open" {
                assert!(matches!(a, Action::Browse { .. }), "{name} asks as a site");
            } else {
                assert!(matches!(a, Action::Internal { .. }), "{name} acts on a page already allowed");
            }
        }
    }
}
