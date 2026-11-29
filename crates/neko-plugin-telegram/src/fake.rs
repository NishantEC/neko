//! A fake Telegram Bot API on 127.0.0.1, for tests and the QA rig. Neko's tests never call the real Telegram.
//!
//! It answers the five methods Neko uses with the shapes of Telegram's public Bot API documentation (`getMe`, `getUpdates` with
//! `offset` confirming what came before and a long poll that wakes when an update arrives, `sendMessage`, `editMessageText`,
//! `answerCallbackQuery`), refuses a wrong token with 401, and has a few control endpoints a test or a rig step reaches with curl:
//!
//! - `/_fake/say?chat=1001&name=Asha&text=hello[&reply_to=7][&from=1001][&type=private]`: a message from a chat arrives.
//! - `/_fake/press?chat=1001&message=last&data=a`: a button under a message of the bot is pressed (`last`: the newest message).
//! - `/_fake/sent`: every call the bot made so far, as a JSON array of `{"method", "params"}`.
//!
//! Every call is also appended to the log file given at start, one JSON object a line, never with the token. Placeholder ids only.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

/// The longest a fake long poll waits, whatever the caller asked: a test never sits for twenty-five seconds.
const POLL_CAP: Duration = Duration::from_secs(3);

#[derive(Default)]
struct State {
    updates: Vec<(i64, Value)>,
    next_update: i64,
    next_message: i64,
    sent: Vec<Value>,
    messages: HashMap<i64, Value>,
}

struct Inner {
    token: String,
    log: Option<PathBuf>,
    st: Mutex<State>,
    wake: Condvar,
    stop: AtomicBool,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A running fake. Dropping it stops it.
pub struct FakeBot {
    inner: Arc<Inner>,
    port: u16,
}

impl FakeBot {
    pub fn start(token: &str, log: Option<PathBuf>) -> std::io::Result<FakeBot> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let port = listener.local_addr()?.port();
        let inner = Arc::new(Inner { token: token.to_owned(), log, st: Mutex::new(State { next_update: 100, next_message: 40, ..State::default() }), wake: Condvar::new(), stop: AtomicBool::new(false) });
        let i = inner.clone();
        std::thread::Builder::new().name("neko-fake-telegram".into()).spawn(move || {
            for conn in listener.incoming() {
                if i.stop.load(Ordering::SeqCst) {
                    return;
                }
                if let Ok(c) = conn {
                    let i = i.clone();
                    let _ = std::thread::Builder::new().name("neko-fake-telegram-conn".into()).spawn(move || serve(&i, c));
                }
            }
        })?;
        Ok(FakeBot { inner, port })
    }

    /// `http://127.0.0.1:<port>`.
    pub fn addr(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    /// A message from `chat` arrives (a private chat, from the same id). Returns its message id.
    pub fn say(&self, chat: i64, name: &str, text: &str, reply_to: Option<i64>) -> i64 {
        self.inner.arrive(chat, chat, name, text, reply_to, "private")
    }

    /// A button is pressed under message `message` (None: the newest the bot sent).
    pub fn press(&self, chat: i64, message: Option<i64>, data: &str) -> bool {
        self.inner.press(chat, message, data)
    }

    /// Every call the bot made, oldest first.
    pub fn sent(&self) -> Vec<Value> {
        lock(&self.inner.st).sent.clone()
    }

    /// The calls to one method.
    pub fn sent_to(&self, method: &str) -> Vec<Value> {
        self.sent().into_iter().filter(|c| c["method"] == method).map(|c| c["params"].clone()).collect()
    }

    /// The text (and buttons) a message has now.
    pub fn message(&self, id: i64) -> Option<Value> {
        lock(&self.inner.st).messages.get(&id).cloned()
    }

    /// The newest message the bot sent.
    pub fn last_message_id(&self) -> Option<i64> {
        lock(&self.inner.st).messages.keys().max().copied()
    }
}

impl Inner {
    fn arrive(&self, chat: i64, from: i64, name: &str, text: &str, reply_to: Option<i64>, kind: &str) -> i64 {
        let mut st = lock(&self.st);
        st.next_message += 1;
        let mid = st.next_message;
        let mut m = json!({"message_id": mid, "from": {"id": from, "is_bot": false, "first_name": name}, "chat": {"id": chat, "first_name": name, "type": kind}, "date": 1_700_000_000, "text": text});
        if let Some(r) = reply_to {
            m["reply_to_message"] = json!({"message_id": r, "from": {"id": 123_456_789, "is_bot": true, "first_name": "Neko Test"}, "chat": {"id": chat, "type": kind}, "date": 1_700_000_000, "text": "..."});
        }
        st.next_update += 1;
        let uid = st.next_update;
        st.updates.push((uid, json!({"update_id": uid, "message": m})));
        drop(st);
        self.wake.notify_all();
        mid
    }

    fn press(&self, chat: i64, message: Option<i64>, data: &str) -> bool {
        let mut st = lock(&self.st);
        let Some(mid) = message.or_else(|| st.messages.keys().max().copied()) else { return false };
        st.next_update += 1;
        let uid = st.next_update;
        let cb = json!({"id": format!("cb{uid}"), "from": {"id": chat, "is_bot": false, "first_name": "Asha"}, "message": {"message_id": mid, "chat": {"id": chat, "type": "private"}, "date": 1_700_000_000}, "chat_instance": "1", "data": data});
        st.updates.push((uid, json!({"update_id": uid, "callback_query": cb})));
        drop(st);
        self.wake.notify_all();
        true
    }
}

impl Drop for FakeBot {
    fn drop(&mut self) {
        self.inner.stop.store(true, Ordering::SeqCst);
        self.inner.wake.notify_all();
        let _ = TcpStream::connect(("127.0.0.1", self.port));
    }
}

fn unescape(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => {
                if let Some(v) = std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()) {
                    out.push(v);
                    i += 2;
                } else {
                    out.push(b'%');
                }
            }
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn form(s: &str) -> HashMap<String, String> {
    s.split('&').filter(|p| !p.is_empty()).filter_map(|p| p.split_once('=').map(|(k, v)| (unescape(k), unescape(v))).or_else(|| Some((unescape(p), String::new())))).collect()
}

fn respond(mut c: TcpStream, status: u16, body: &Value) {
    let text = body.to_string();
    let _ = write!(c, "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}", text.len());
    let _ = c.flush();
}

fn refuse(c: TcpStream, code: u16, description: &str) {
    respond(c, code, &json!({"ok": false, "error_code": code, "description": description}));
}

fn serve(inner: &Arc<Inner>, stream: TcpStream) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let Ok(clone) = stream.try_clone() else { return };
    let mut r = BufReader::new(clone);
    let mut line = String::new();
    if r.read_line(&mut line).is_err() {
        return;
    }
    let mut parts = line.split_whitespace();
    let (_method, target) = (parts.next().unwrap_or(""), parts.next().unwrap_or("").to_owned());
    let mut len = 0usize;
    loop {
        let mut h = String::new();
        if r.read_line(&mut h).is_err() || h == "\r\n" || h.is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':')
            && k.eq_ignore_ascii_case("content-length")
        {
            len = v.trim().parse().unwrap_or(0);
        }
    }
    let mut body = vec![0u8; len.min(1 << 20)];
    if r.read_exact(&mut body).is_err() && len > 0 {
        return;
    }
    let (path, query) = target.split_once('?').unwrap_or((target.as_str(), ""));
    if let Some(ctl) = path.strip_prefix("/_fake/") {
        let mut args = form(query);
        args.extend(form(&String::from_utf8_lossy(&body)));
        return control(inner, stream, ctl, &args);
    }
    let Some(rest) = path.strip_prefix("/bot") else { return refuse(stream, 404, "Not Found") };
    let Some((token, method)) = rest.split_once('/') else { return refuse(stream, 404, "Not Found") };
    if token != inner.token {
        return refuse(stream, 401, "Unauthorized");
    }
    let params: Value = serde_json::from_slice(&body).unwrap_or_else(|_| json!({}));
    bot(inner, stream, method, &params);
}

fn control(inner: &Arc<Inner>, c: TcpStream, what: &str, a: &HashMap<String, String>) {
    let num = |k: &str, d: i64| a.get(k).and_then(|v| v.parse().ok()).unwrap_or(d);
    let out = match what {
        "say" => {
            let chat = num("chat", 1001);
            let id = inner.arrive(chat, num("from", chat), a.get("name").map_or("Asha", String::as_str), a.get("text").map_or("", String::as_str), a.get("reply_to").and_then(|v| v.parse().ok()), a.get("type").map_or("private", String::as_str));
            json!({"ok": true, "message_id": id})
        }
        "press" => {
            let message = a.get("message").filter(|m| m.as_str() != "last").and_then(|m| m.parse().ok());
            json!({"ok": inner.press(num("chat", 1001), message, a.get("data").map_or("", String::as_str))})
        }
        "sent" => Value::Array(lock(&inner.st).sent.clone()),
        _ => return refuse(c, 404, "Not Found"),
    };
    respond(c, 200, &out);
}

fn note(inner: &Inner, st: &mut State, method: &str, params: &Value) {
    let entry = json!({"method": method, "params": params});
    if let Some(p) = &inner.log
        && let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p)
    {
        let _ = writeln!(f, "{entry}");
    }
    st.sent.push(entry);
}

fn bot(inner: &Arc<Inner>, c: TcpStream, method: &str, p: &Value) {
    match method {
        "getMe" => respond(c, 200, &json!({"ok": true, "result": {"id": 123_456_789, "is_bot": true, "first_name": "Neko Test", "username": "neko_test_bot", "can_join_groups": true, "can_read_all_group_messages": false, "supports_inline_queries": false}})),
        "getUpdates" => {
            let offset = p.get("offset").and_then(Value::as_i64).unwrap_or(0);
            let wait = Duration::from_secs(p.get("timeout").and_then(Value::as_u64).unwrap_or(0)).min(POLL_CAP);
            let until = Instant::now() + wait;
            let mut st = lock(&inner.st);
            st.updates.retain(|(id, _)| *id >= offset);
            loop {
                if !st.updates.is_empty() || inner.stop.load(Ordering::SeqCst) {
                    break;
                }
                let left = until.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    break;
                }
                st = inner.wake.wait_timeout(st, left).unwrap_or_else(std::sync::PoisonError::into_inner).0;
            }
            let out: Vec<Value> = st.updates.iter().map(|(_, u)| u.clone()).collect();
            drop(st);
            respond(c, 200, &json!({"ok": true, "result": out}));
        }
        "sendMessage" => {
            let text = p.get("text").and_then(Value::as_str).unwrap_or("");
            if text.is_empty() {
                return refuse(c, 400, "Bad Request: message text is empty");
            }
            if text.chars().count() > 4096 {
                return refuse(c, 400, "Bad Request: message is too long");
            }
            let mut st = lock(&inner.st);
            st.next_message += 1;
            let mid = st.next_message;
            let chat = p.get("chat_id").and_then(Value::as_i64).unwrap_or(0);
            let msg = json!({"message_id": mid, "from": {"id": 123_456_789, "is_bot": true, "first_name": "Neko Test", "username": "neko_test_bot"}, "chat": {"id": chat, "type": "private"}, "date": 1_700_000_000, "text": text, "reply_markup": p.get("reply_markup").cloned().unwrap_or(Value::Null)});
            st.messages.insert(mid, msg.clone());
            let mut logged = p.clone();
            logged["message_id"] = json!(mid);
            note(inner, &mut st, "sendMessage", &logged);
            drop(st);
            respond(c, 200, &json!({"ok": true, "result": msg}));
        }
        "editMessageText" => {
            let mut st = lock(&inner.st);
            let mid = p.get("message_id").and_then(Value::as_i64).unwrap_or(0);
            let Some(m) = st.messages.get_mut(&mid) else {
                drop(st);
                return refuse(c, 400, "Bad Request: message to edit not found");
            };
            m["text"] = p.get("text").cloned().unwrap_or(Value::Null);
            m["reply_markup"] = p.get("reply_markup").cloned().unwrap_or(Value::Null);
            let msg = m.clone();
            note(inner, &mut st, "editMessageText", p);
            drop(st);
            respond(c, 200, &json!({"ok": true, "result": msg}));
        }
        "answerCallbackQuery" => {
            note(inner, &mut lock(&inner.st), "answerCallbackQuery", p);
            respond(c, 200, &json!({"ok": true, "result": true}));
        }
        _ => refuse(c, 404, "Not Found"),
    }
}
