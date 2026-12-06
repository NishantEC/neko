//! A fake Chrome: a small CDP server on a loopback port that answers what [`crate::page`] asks, with a few made-up pages on
//! `example.com` and `example.org`, so the daemon's tests and the QA rig never start a real browser. It speaks the two things a real
//! one does: the debugging port's plain HTTP (`/json/version`, `/json/list`, `/json/new`) and a WebSocket per page and for the
//! browser, with `Page.navigate`, `Runtime.evaluate` (the marker comments in [`crate::js`] say what is asked), `Page.captureScreenshot`
//! (a real, small PNG), `Input.*` and `Browser.close`.
//!
//! [`FakeLauncher`] is a [`Launcher`] that starts one of these in this process for each launch and writes a line to a log for each
//! start and stop, so a scenario can see that Take over opened a visible window and I'm done closed it.

use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::Duration;

use serde_json::{Value, json};

use crate::chrome::{Launcher, Running};
use crate::js::parse_marker;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[derive(Clone)]
struct El {
    selector: &'static str,
    tag: &'static str,
    kind: &'static str,
    label: &'static str,
    href: Option<&'static str>,
}

struct FakePage {
    title: String,
    text: String,
    elements: Vec<El>,
}

/// The fake web.
fn page(url: &str) -> FakePage {
    let host = crate::host_of(url).unwrap_or_default();
    let path = url.split_once("://").map(|(_, r)| r.split_once('/').map_or("", |(_, p)| p)).unwrap_or("").split(['?', '#']).next().unwrap_or("").to_owned();
    match (host.as_str(), path.as_str()) {
        ("example.com", "" | "index.html") => FakePage {
            title: "Example Domain".into(),
            text: "Example Domain\nThis domain is for use in illustrative examples in documents. You may use this domain in literature without prior coordination or asking for permission.\nMore information...".into(),
            elements: vec![
                El { selector: "body > div > p:nth-of-type(2) > a", tag: "a", kind: "", label: "More information...", href: Some("https://example.com/more") },
                El { selector: "a#signin", tag: "a", kind: "", label: "Sign in", href: Some("https://example.com/login") },
                El { selector: "a#elsewhere", tag: "a", kind: "", label: "Example Org", href: Some("https://example.org/") },
            ],
        },
        ("example.com", "more") => FakePage { title: "More Information".into(), text: "More Information\nThe second page of the fake example site.".into(), elements: vec![] },
        ("example.com", "login") => FakePage {
            title: "Sign in".into(),
            text: "Sign in\nEmail\nPassword".into(),
            elements: vec![
                El { selector: "#email", tag: "input", kind: "email", label: "Email", href: None },
                El { selector: "#password", tag: "input", kind: "password", label: "", href: None },
                El { selector: "button#continue", tag: "button", kind: "submit", label: "Continue", href: None },
            ],
        },
        ("example.org", _) => FakePage { title: "Example Org".into(), text: "Example Org\nA second example site, for a site that was not asked about.".into(), elements: vec![] },
        _ => FakePage { title: host.clone(), text: format!("A fake page for {url}."), elements: vec![] },
    }
}

/// The fake's page size, which is also the size of its picture, so a box here is a box in the picture.
const VIEW: (u32, u32) = (480, 300);

/// What pointing at an element finds on a fake page: (selector, short, tag, text, role, name, x, y, w, h), outer before inner. The boxes
/// sit where [`screenshot_png`] draws a heading and lines of text, so a highlight lands on something in the picture.
#[allow(clippy::type_complexity)]
fn pickables(url: &str) -> Vec<(&'static str, &'static str, &'static str, &'static str, &'static str, &'static str, f64, f64, f64, f64)> {
    let host = crate::host_of(url).unwrap_or_default();
    let path = url.split_once("://").map(|(_, r)| r.split_once('/').map_or("", |(_, p)| p)).unwrap_or("").split(['?', '#']).next().unwrap_or("").to_owned();
    match (host.as_str(), path.as_str()) {
        ("example.com", "" | "index.html") => vec![
            ("body > div", "div", "div", "", "", "", 20.0, 40.0, 440.0, 220.0),
            ("h1", "h1", "h1", "Example Domain", "heading", "Example Domain", 28.0, 48.0, 168.0, 20.0),
            ("body > div > p:nth-of-type(1)", "p", "p", "This domain is for use in illustrative examples in documents.", "", "", 28.0, 80.0, 330.0, 70.0),
            ("body > div > p:nth-of-type(2)", "p", "p", "More information...", "", "", 28.0, 122.0, 160.0, 22.0),
            ("body > div > p:nth-of-type(2) > a", "a", "a", "More information...", "link", "More information...", 28.0, 124.0, 150.0, 18.0),
            ("a#signin", "a#signin", "a", "Sign in", "link", "Sign in", 28.0, 168.0, 70.0, 18.0),
            ("a#elsewhere", "a#elsewhere", "a", "Example Org", "link", "Example Org", 28.0, 190.0, 100.0, 18.0),
        ],
        ("example.com", "login") => vec![
            ("#email", "input#email", "input", "", "textbox", "Email", 28.0, 60.0, 220.0, 28.0),
            ("#password", "input#password", "input", "", "textbox", "", 28.0, 100.0, 220.0, 28.0),
            ("button#continue", "button#continue", "button", "Continue", "button", "Continue", 28.0, 144.0, 90.0, 30.0),
        ],
        _ => vec![],
    }
}

fn resolve(url: &str) -> Result<String, String> {
    let host = crate::host_of(url).unwrap_or_default();
    if host.ends_with(".invalid") || host.is_empty() {
        return Err("net::ERR_NAME_NOT_RESOLVED".into());
    }
    let path = url.split_once("://").map(|(_, r)| r.split_once('/').map_or("", |(_, p)| p)).unwrap_or("");
    if host == "example.com" && path.starts_with("redirect") {
        return Ok("https://example.org/".into());
    }
    // A browser writes the address with its path: `https://example.com` is `https://example.com/`.
    let after = url.split_once("://").map_or("", |(_, r)| r);
    Ok(if after.contains(['/', '?', '#']) { url.to_owned() } else { format!("{url}/") })
}

struct State {
    url: String,
    focused: Option<(&'static str, bool)>,
    /// What was typed: (field's selector, text).
    typed: Vec<(String, String)>,
    shots: u32,
    navigations: Vec<String>,
    /// How many more `readyState` questions find the page still loading. A real Chrome that was just opened on an address, or has just
    /// been navigated, answers a title and a read from an empty document until it has loaded.
    loading: u32,
    /// Browser contexts and pages made over the browser's own link (`Target.*`, what [`crate::chrome::ExistingChrome`] does), and
    /// what was closed: lines like `context ctx1`, `target tgt1 in ctx1`, `close tgt1`, `dispose ctx1`.
    targets: Vec<String>,
    /// What the pointer is over in pick mode, for a test that wants to know the fake saw it.
    picks: u32,
}

/// How many `readyState` questions a fresh navigation takes to load.
const LOADING_QUESTIONS: u32 = 2;

/// A running fake browser.
pub struct FakeCdp {
    addr: SocketAddr,
    state: Arc<Mutex<State>>,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl FakeCdp {
    /// Starts on a free loopback port, open on `start_url` (or a blank page).
    pub fn start(start_url: Option<&str>) -> std::io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let addr = listener.local_addr()?;
        let first = start_url.filter(|u| u.starts_with("http")).and_then(|u| resolve(u).ok()).unwrap_or_else(|| "about:blank".to_owned());
        let loading = if first.starts_with("http") { LOADING_QUESTIONS } else { 0 };
        let state = Arc::new(Mutex::new(State { url: first.clone(), focused: None, typed: vec![], shots: 0, navigations: vec![first], loading, targets: vec![], picks: 0 }));
        let stop = Arc::new(AtomicBool::new(false));
        let (s, st) = (state.clone(), stop.clone());
        let handle = std::thread::Builder::new().name("neko-fake-cdp".into()).spawn(move || {
            for conn in listener.incoming() {
                if st.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(conn) = conn else { continue };
                let (s, st) = (s.clone(), st.clone());
                let _ = std::thread::Builder::new().name("neko-fake-cdp-conn".into()).spawn(move || serve(conn, addr, &s, &st));
            }
        })?;
        Ok(FakeCdp { addr, state, stop, handle: Some(handle) })
    }

    /// `127.0.0.1:PORT`.
    pub fn addr(&self) -> String {
        self.addr.to_string()
    }

    /// The address of the page now.
    pub fn url(&self) -> String {
        lock(&self.state).url.clone()
    }

    /// Every address navigated to, in order.
    pub fn navigations(&self) -> Vec<String> {
        lock(&self.state).navigations.clone()
    }

    /// What was typed, as (selector, text).
    pub fn typed(&self) -> Vec<(String, String)> {
        lock(&self.state).typed.clone()
    }

    /// What was made and closed over the browser's own link, in order (see [`State::targets`]).
    pub fn targets(&self) -> Vec<String> {
        lock(&self.state).targets.clone()
    }

    /// How many times a page was looked over for pointing at an element.
    pub fn picks(&self) -> u32 {
        lock(&self.state).picks
    }

    /// How many pictures were taken.
    pub fn shots(&self) -> u32 {
        lock(&self.state).shots
    }

    /// Stops listening and closes every link.
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(self.addr);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for FakeCdp {
    fn drop(&mut self) {
        self.stop();
    }
}

fn serve(mut conn: TcpStream, addr: SocketAddr, state: &Arc<Mutex<State>>, stop: &Arc<AtomicBool>) {
    let _ = conn.set_read_timeout(Some(Duration::from_secs(5)));
    // Wait for the whole request head to arrive (it may come in pieces) before deciding what it is.
    let mut peek = [0u8; 2048];
    let mut n = 0;
    for _ in 0..400 {
        n = conn.peek(&mut peek).unwrap_or(0);
        if peek[..n].windows(4).any(|w| w == b"\r\n\r\n") || n == 0 && stop.load(Ordering::SeqCst) {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let head = String::from_utf8_lossy(&peek[..n]).to_ascii_lowercase();
    if head.contains("upgrade: websocket") {
        let Ok(mut ws) = tungstenite::accept(conn) else { return };
        let _ = ws.get_mut().set_read_timeout(Some(Duration::from_millis(150)));
        loop {
            if stop.load(Ordering::SeqCst) {
                let _ = ws.close(None);
                return;
            }
            match ws.read() {
                Ok(tungstenite::Message::Text(t)) => {
                    let Ok(msg) = serde_json::from_str::<Value>(t.as_str()) else { continue };
                    let (result, quit) = call(state, msg["method"].as_str().unwrap_or(""), &msg["params"]);
                    let reply = json!({"id": msg["id"], "result": result}).to_string();
                    if ws.send(tungstenite::Message::text(reply)).is_err() {
                        return;
                    }
                    if quit {
                        stop.store(true, Ordering::SeqCst);
                        let _ = TcpStream::connect(addr);
                        let _ = ws.close(None);
                        return;
                    }
                }
                Ok(tungstenite::Message::Close(_)) | Err(tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed) => return,
                Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
                Err(_) => return,
                Ok(_) => {}
            }
        }
    }
    // Plain HTTP: the debugging port's own pages.
    let mut raw = [0u8; 2048];
    let n = conn.read(&mut raw).unwrap_or(0);
    let req = String::from_utf8_lossy(&raw[..n]).into_owned();
    let path = req.split_whitespace().nth(1).unwrap_or("");
    let target = |id: &str| {
        let s = lock(state);
        json!({"id": id, "type": "page", "title": page(&s.url).title, "url": s.url, "webSocketDebuggerUrl": format!("ws://{addr}/devtools/page/{id}")})
    };
    let body = if path.starts_with("/json/version") {
        Some(json!({"Browser": "FakeChrome/1.0", "webSocketDebuggerUrl": format!("ws://{addr}/devtools/browser/fake")}))
    } else if path.starts_with("/json/list") {
        Some(json!([target("fake1")]))
    } else if path.starts_with("/json/new") {
        Some(target("fake1"))
    } else {
        None
    };
    let (status, text) = match body {
        Some(b) => ("200 OK", b.to_string()),
        None => ("404 Not Found", String::new()),
    };
    // Like a real Chrome: `Content-Length:N` with no space, `Connection: close` ignored, and the socket left open once the answer is
    // written, until the client hangs up. A client that reads to the end waits for nothing here but its own deadline (found against a
    // real Chrome: every call of the first client took its whole timeout).
    let _ = write!(conn, "HTTP/1.1 {status}\r\nContent-Security-Policy:frame-ancestors 'none'\r\nContent-Length:{}\r\nContent-Type:application/json; charset=UTF-8\r\n\r\n{text}", text.len());
    let _ = conn.flush();
    let _ = conn.set_read_timeout(Some(Duration::from_millis(100)));
    for _ in 0..50 {
        if stop.load(Ordering::SeqCst) {
            break;
        }
        match conn.read(&mut raw) {
            Ok(0) => break,
            Ok(_) => {}
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            Err(_) => break,
        }
    }
    let _ = conn.shutdown(Shutdown::Both);
}

fn navigate(s: &mut State, url: &str) -> Result<(), String> {
    let to = resolve(url)?;
    s.focused = None;
    s.navigations.push(to.clone());
    s.url = to;
    s.loading = LOADING_QUESTIONS;
    Ok(())
}

/// One CDP call; whether the browser quits after it.
fn call(state: &Arc<Mutex<State>>, method: &str, params: &Value) -> (Value, bool) {
    let mut s = lock(state);
    match method {
        "Page.navigate" => {
            let url = params["url"].as_str().unwrap_or("");
            match navigate(&mut s, url) {
                Ok(()) => (json!({"frameId": "fake"}), false),
                Err(e) => (json!({"frameId": "fake", "errorText": e}), false),
            }
        }
        "Page.captureScreenshot" => {
            s.shots += 1;
            let p = page(&s.url);
            (json!({"data": base64(&screenshot_png(&s.url, &p.title))}), false)
        }
        "Input.insertText" => {
            let (sel, password) = s.focused.unwrap_or(("", false));
            let text = params["text"].as_str().unwrap_or("").to_owned();
            // A password typed would be recorded under this name, so a test can tell it happened.
            s.typed.push((if password { format!("PASSWORD:{sel}") } else { sel.to_owned() }, text));
            (json!({}), false)
        }
        "Input.dispatchKeyEvent" => (json!({}), false),
        "Browser.close" => (json!({}), true),
        // The browser's own link (what ExistingChrome uses to borrow a Chrome somebody else runs).
        "Target.createBrowserContext" => {
            let id = format!("ctx{}", s.targets.iter().filter(|l| l.starts_with("context ")).count() + 1);
            s.targets.push(format!("context {id}"));
            (json!({"browserContextId": id}), false)
        }
        "Target.createTarget" => {
            let id = "fake1".to_owned();
            s.targets.push(format!("target {id} in {}", params["browserContextId"].as_str().unwrap_or("")));
            if let Some(u) = params["url"].as_str().filter(|u| u.starts_with("http")) {
                let _ = navigate(&mut s, u);
            }
            (json!({"targetId": id}), false)
        }
        "Target.closeTarget" => {
            s.targets.push(format!("close {}", params["targetId"].as_str().unwrap_or("")));
            (json!({"success": true}), false)
        }
        "Target.disposeBrowserContext" => {
            s.targets.push(format!("dispose {}", params["browserContextId"].as_str().unwrap_or("")));
            (json!({}), false)
        }
        "Runtime.evaluate" => {
            let expr = params["expression"].as_str().unwrap_or("");
            let Some((kind, args)) = parse_marker(expr) else { return (json!({"result": {"type": "undefined"}}), false) };
            let mut p = page(&s.url);
            let loading = s.loading > 0;
            if loading && kind != "ready" {
                // Not loaded yet: the address is known, the document is empty.
                p.title = String::new();
                p.text = String::new();
                p.elements = vec![];
            }
            let value: Value = match kind.as_str() {
                "ready" => {
                    if loading {
                        s.loading -= 1;
                        json!("loading")
                    } else {
                        json!("complete")
                    }
                }
                "where" => json!({"url": s.url, "title": p.title}),
                "size" => json!({"w": VIEW.0, "h": VIEW.1}),
                "pick" => {
                    s.picks += 1;
                    let els: Vec<Value> = pickables(&s.url)
                        .into_iter()
                        .filter(|_| !loading)
                        .map(|(selector, short, tag, text, role, name, x, y, w, h)| json!({"selector": selector, "short": short, "tag": tag, "text": text, "role": role, "name": name, "x": x, "y": y, "w": w, "h": h}))
                        .collect();
                    json!({"url": s.url, "title": p.title, "width": VIEW.0, "height": VIEW.1, "elements": els})
                }
                "focused" => json!({"password": s.focused.is_some_and(|f| f.1)}),
                "read" => {
                    let els: Vec<Value> = p
                        .elements
                        .iter()
                        .map(|e| {
                            let mut o = json!({"selector": e.selector, "tag": e.tag, "kind": e.kind, "label": e.label});
                            if let Some(h) = e.href {
                                o["href"] = json!(h);
                            }
                            if e.kind == "password" {
                                o["password"] = json!(true);
                            }
                            o
                        })
                        .collect();
                    json!({"url": s.url, "title": p.title, "text": p.text, "truncated": false, "elements": els})
                }
                "click" => {
                    let want = args["text"].as_str().map(str::to_lowercase);
                    let sel = args["selector"].as_str();
                    let hit = p.elements.iter().find(|e| match (sel, &want) {
                        (Some(s), _) => e.selector == s,
                        (None, Some(w)) => e.tag != "input" && e.label.to_lowercase().contains(w.as_str()),
                        _ => false,
                    });
                    match hit {
                        Some(e) => {
                            if let Some(h) = e.href {
                                let _ = navigate(&mut s, h);
                            }
                            json!({"ok": true, "tag": e.tag, "label": e.label})
                        }
                        None => json!({"ok": false, "error": "nothing on the page matches"}),
                    }
                }
                "focus" => {
                    let want = args["text"].as_str().map(str::to_lowercase);
                    let sel = args["selector"].as_str();
                    let hit = p.elements.iter().find(|e| e.tag == "input" && match (sel, &want) {
                        (Some(s), _) => e.selector == s,
                        (None, Some(w)) => e.label.to_lowercase().contains(w.as_str()) || e.selector.contains(w.as_str()) || (e.kind == "password" && "password".contains(w.as_str())),
                        _ => false,
                    });
                    match hit {
                        Some(e) if e.kind == "password" => {
                            s.focused = Some((e.selector, true));
                            json!({"ok": false, "password": true})
                        }
                        Some(e) => {
                            s.focused = Some((e.selector, false));
                            json!({"ok": true, "tag": e.tag, "kind": e.kind})
                        }
                        None => json!({"ok": false, "error": "no field on the page matches"}),
                    }
                }
                _ => Value::Null,
            };
            (json!({"result": {"type": "object", "value": value}}), false)
        }
        _ => (json!({}), false),
    }
}

// ---- A real, small PNG ------------------------------------------------------------------------------------------------------------

fn crc32(data: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &b in data {
        c ^= u32::from(b);
        for _ in 0..8 {
            c = if c & 1 == 1 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
    }
    !c
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend((data.len() as u32).to_be_bytes());
    let mut body = kind.to_vec();
    body.extend(data);
    out.extend(&body);
    out.extend(crc32(&body).to_be_bytes());
}

/// A 4-bit palette PNG of `w` by `h`, `px` giving each pixel's palette index (0 to 15). The data is stored, not squeezed: simple, and small
/// enough at this size.
pub fn png(w: u32, h: u32, palette: &[[u8; 3]], px: impl Fn(u32, u32) -> u8) -> Vec<u8> {
    let mut raw = Vec::with_capacity(((w as usize + 1) / 2 + 1) * h as usize);
    for y in 0..h {
        raw.push(0);
        for x in (0..w).step_by(2) {
            let hi = px(x, y) & 15;
            let lo = if x + 1 < w { px(x + 1, y) & 15 } else { 0 };
            raw.push(hi << 4 | lo);
        }
    }
    let mut z = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65_535).collect();
    for (i, b) in blocks.iter().enumerate() {
        z.push(u8::from(i + 1 == blocks.len()));
        z.extend((b.len() as u16).to_le_bytes());
        z.extend((!(b.len() as u16)).to_le_bytes());
        z.extend(*b);
    }
    let (mut a, mut bsum) = (1u32, 0u32);
    for &x in &raw {
        a = (a + u32::from(x)) % 65_521;
        bsum = (bsum + a) % 65_521;
    }
    z.extend((bsum << 16 | a).to_be_bytes());
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut ihdr = Vec::new();
    ihdr.extend(w.to_be_bytes());
    ihdr.extend(h.to_be_bytes());
    ihdr.extend([4, 3, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"PLTE", &palette.iter().flatten().copied().collect::<Vec<u8>>());
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

/// The picture of a fake page: a quiet browser frame with the address as a bar, a heading bar and lines of text, the widths taken from the
/// address so each page looks its own.
pub fn screenshot_png(url: &str, title: &str) -> Vec<u8> {
    const PALETTE: [[u8; 3]; 5] = [[250, 250, 248], [236, 236, 232], [214, 214, 208], [60, 60, 56], [190, 190, 184]];
    let seed = url.bytes().fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(u32::from(b)));
    let (w, h) = VIEW;
    let width_of = |i: u32| 120 + (seed.rotate_left(i * 5) % 280);
    let heading = 40 + (title.len() as u32 * 9).min(240);
    png(w, h, &PALETTE, |x, y| {
        if y < 28 {
            // The address bar.
            if (36..300).contains(&x) && (7..21).contains(&y) { 2 } else { 1 }
        } else if y == 28 {
            2
        } else if (52..64).contains(&y) && (28..28 + heading).contains(&x) {
            3
        } else {
            let line = (y.saturating_sub(84)) / 22;
            if y >= 84 && (y - 84) % 22 < 8 && line < 8 && (28..28 + width_of(line)).contains(&x) { 4 } else { 0 }
        }
    })
}

/// Standard base64 (with padding).
pub fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (u32::from(c[0]) << 16) | (u32::from(*c.get(1).unwrap_or(&0)) << 8) | u32::from(*c.get(2).unwrap_or(&0));
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

/// The fake as a [`Running`] browser, with the launches logged.
struct FakeRunning {
    fake: FakeCdp,
    log: Option<PathBuf>,
    headed: bool,
    stopped: bool,
}

fn log_line(log: &Option<PathBuf>, line: &str) {
    if let Some(p) = log
        && let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p)
    {
        let _ = writeln!(f, "{line}");
    }
}

impl Running for FakeRunning {
    fn addr(&self) -> String {
        self.fake.addr()
    }

    fn alive(&mut self) -> bool {
        !self.stopped && !self.fake.stop.load(Ordering::SeqCst)
    }

    fn stop(&mut self) {
        if !self.stopped {
            self.stopped = true;
            log_line(&self.log, &format!("stop {}", if self.headed { "headed" } else { "headless" }));
            self.fake.stop();
        }
    }

    fn pid(&self) -> Option<u32> {
        None
    }
}

/// Starts a fake browser in this process for each launch.
pub struct FakeLauncher {
    /// A file each start and stop is written to, one line each: `launch headed|headless <profile folder name> <url>`, `stop …`.
    pub log: Option<PathBuf>,
    /// Says there is no Chrome on this Mac.
    pub missing: bool,
}

impl FakeLauncher {
    pub fn new(log: Option<PathBuf>) -> Self {
        FakeLauncher { log, missing: false }
    }
}

impl Launcher for FakeLauncher {
    fn available(&self) -> Result<String, String> {
        if self.missing { Err(crate::chrome::NOT_FOUND.to_owned()) } else { Ok("Fake Chrome".to_owned()) }
    }

    fn launch(&self, profile: &Path, headed: bool, start_url: Option<&str>) -> Result<Box<dyn Running>, String> {
        if self.missing {
            return Err(crate::chrome::NOT_FOUND.to_owned());
        }
        // A sign-in, as far as a fake can keep one: a file in the profile, made once and left there.
        let default = profile.join("Default");
        std::fs::create_dir_all(&default).map_err(|e| format!("The fake browser's folder could not be made: {e}."))?;
        if !default.join("Cookies").exists() {
            let _ = std::fs::write(default.join("Cookies"), "fake cookies");
        }
        let fake = FakeCdp::start(start_url).map_err(|e| format!("The fake browser could not start: {e}."))?;
        let name = profile.parent().and_then(|p| p.file_name()).and_then(|n| n.to_str()).unwrap_or("?");
        log_line(&self.log, &format!("launch {} {name} {}", if headed { "headed" } else { "headless" }, start_url.unwrap_or("about:blank")));
        Ok(Box::new(FakeRunning { fake, log: self.log.clone(), headed, stopped: false }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cdp::{WsCdp, page_ws};
    use crate::page::{LOAD, Page, PageError};

    fn session(f: &FakeCdp) -> WsCdp {
        let ws = page_ws(&f.addr(), Duration::from_secs(3)).unwrap();
        WsCdp::connect(&ws, Duration::from_secs(3)).unwrap()
    }

    #[test]
    fn a_page_is_opened_read_clicked_and_pictured() {
        let f = FakeCdp::start(None).unwrap();
        let mut c = session(&f);
        let mut p = Page::new(&mut c);
        let (at, loaded) = p.open("https://example.com/", LOAD).unwrap();
        assert!(loaded);
        assert_eq!(at.title, "Example Domain");
        let r = p.read(1000).unwrap();
        assert!(r.text.contains("illustrative examples"));
        assert!(r.render().contains("link \"More information...\""));
        assert_eq!(p.click(None, Some("more information")).unwrap(), "a \"More information...\"");
        assert_eq!(p.whereabouts().unwrap().url, "https://example.com/more");
        let shot = p.screenshot().unwrap();
        assert!(shot.starts_with("iVBOR"), "a PNG, in base64");
        assert_eq!(f.shots(), 1);
        assert!(matches!(p.open("https://nothing.invalid/", LOAD), Err(PageError::Said(m)) if m.contains("ERR_NAME_NOT_RESOLVED")));
    }

    #[test]
    fn a_redirect_shows_in_the_address() {
        let f = FakeCdp::start(None).unwrap();
        let mut c = session(&f);
        let (at, _) = Page::new(&mut c).open("https://example.com/redirect", LOAD).unwrap();
        assert_eq!(at.url, "https://example.org/");
    }

    #[test]
    fn text_goes_into_a_field_but_never_into_a_password_field() {
        let f = FakeCdp::start(Some("https://example.com/login")).unwrap();
        let mut c = session(&f);
        let mut p = Page::new(&mut c);
        assert_eq!(p.whereabouts().unwrap().url, "https://example.com/login", "started on the address it was given");
        assert_eq!(p.whereabouts().unwrap().title, "", "and, like a real Chrome just started, still loading it: an empty document");
        assert!(p.wait_ready(LOAD));
        assert_eq!(p.whereabouts().unwrap().title, "Sign in");
        p.type_text(Some("#email"), None, "asha@example.com", false).unwrap();
        assert_eq!(p.type_text(Some("#password"), None, "hunter2", true), Err(PageError::Password));
        assert_eq!(p.type_text(None, Some("password"), "hunter2", false), Err(PageError::Password), "found by its label too");
        assert_eq!(f.typed(), vec![("#email".to_owned(), "asha@example.com".to_owned())], "no password was typed, not even once");
        assert!(p.read(1000).unwrap().render().contains("a password or secret field"));
    }

    #[test]
    fn the_debugging_ports_http_answers_are_read_though_the_socket_stays_open() {
        // A real Chrome leaves the socket open after its answer: the client must stop at Content-Length, not wait for a close.
        let f = FakeCdp::start(None).unwrap();
        let t = std::time::Instant::now();
        for _ in 0..3 {
            assert!(crate::cdp::browser_ws(&f.addr(), Duration::from_secs(5)).unwrap().contains("/devtools/browser/"));
            assert!(page_ws(&f.addr(), Duration::from_secs(5)).unwrap().contains("/devtools/page/"));
        }
        assert!(t.elapsed() < Duration::from_secs(2), "six calls took {:?}: the client waited for a close", t.elapsed());
    }

    #[test]
    fn a_borrowed_chrome_gets_a_context_and_a_page_of_its_own_and_gives_back_only_those() {
        let f = FakeCdp::start(None).unwrap();
        let l = crate::chrome::ExistingChrome::from_url(&format!("http://{}", f.addr()));
        assert_eq!(l.available().unwrap(), "Shared Chrome (test)");
        let mut r = l.launch(Path::new("/unused"), true, Some("https://example.com/")).unwrap();
        assert!(r.alive());
        let ws = r.page_ws().expect("a page of its own, not the first of the list");
        let mut c = WsCdp::connect(&ws, Duration::from_secs(3)).unwrap();
        let mut p = Page::new(&mut c);
        assert!(p.wait_ready(LOAD));
        assert_eq!(p.whereabouts().unwrap().title, "Example Domain");
        r.stop();
        assert_eq!(f.targets(), ["context ctx1", "target fake1 in ctx1", "close fake1", "dispose ctx1"], "it closes its own page and context and nothing else");
        assert!(crate::chrome::ExistingChrome::from_url("127.0.0.1:1").available().is_err());
        assert_eq!(crate::chrome::ExistingChrome::from_url("http://127.0.0.1:9333/").addr, "127.0.0.1:9333");
    }

    #[test]
    fn the_picture_is_a_png_of_the_size_it_says() {
        let b = screenshot_png("https://example.com/", "Example Domain");
        assert_eq!(&b[..8], &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
        assert_eq!(u32::from_be_bytes(b[16..20].try_into().unwrap()), 480);
        assert_eq!(u32::from_be_bytes(b[20..24].try_into().unwrap()), 300);
        assert!(b.len() < 100_000);
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"Ma"), "TWE=");
        assert_eq!(base64(b"M"), "TQ==");
    }

    #[test]
    fn the_launcher_logs_what_it_starts_and_keeps_a_profile_on_disk() {
        let dir = std::env::temp_dir().join(format!("neko-fake-launch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let log = dir.join("launches.log");
        std::fs::create_dir_all(&dir).unwrap();
        let l = FakeLauncher::new(Some(log.clone()));
        let profile = crate::profile_dir(&dir, "cat_miso");
        let mut r = l.launch(&profile, true, Some("https://example.com/")).unwrap();
        assert!(r.alive());
        r.stop();
        assert!(!r.alive());
        let text = std::fs::read_to_string(&log).unwrap();
        assert!(text.contains("launch headed cat_miso https://example.com/") && text.contains("stop headed"), "{text}");
        assert!(profile.join("Default/Cookies").exists(), "the sign-in outlives the browser");
        assert!(FakeLauncher { log: None, missing: true }.available().is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
