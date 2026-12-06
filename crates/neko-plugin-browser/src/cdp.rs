//! A small Chrome DevTools Protocol client: JSON messages over one WebSocket to a page, plus the two plain HTTP calls Chrome's
//! debugging port answers (`/json/list`, `/json/new`). Written here, not a crate: it is a hundred lines, Neko already speaks WebSocket
//! (tungstenite, MIT), and a call here is always one request and its one answer, each with a deadline.
//!
//! [`Cdp`] is the seam: the page code ([`crate::page`]) talks to a `&mut dyn Cdp`, so tests can hand it anything.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

/// Why a call did not give an answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CdpError {
    /// The browser did not answer in time.
    Timeout,
    /// The link to the browser is gone (it quit, or was closed by the person).
    Closed,
    /// The browser answered with an error of its own (its words).
    Browser(String),
    /// Something else in words.
    Other(String),
}

impl std::fmt::Display for CdpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CdpError::Timeout => write!(f, "the browser did not answer in time"),
            CdpError::Closed => write!(f, "the browser was closed"),
            CdpError::Browser(m) | CdpError::Other(m) => write!(f, "{m}"),
        }
    }
}

/// One DevTools session on one page.
pub trait Cdp {
    /// Sends `method` with `params` and waits for its answer (its `result`), at most `within`.
    fn call(&mut self, method: &str, params: Value, within: Duration) -> Result<Value, CdpError>;
}

/// The real session: a WebSocket to `ws://127.0.0.1:PORT/devtools/page/ID`.
pub struct WsCdp {
    socket: tungstenite::WebSocket<TcpStream>,
    next: u64,
}

fn io_closed(e: &tungstenite::Error) -> bool {
    matches!(e, tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed | tungstenite::Error::Io(_))
}

impl WsCdp {
    /// Connects to a page's debugging address. Only a loopback address is ever used.
    pub fn connect(ws_url: &str, within: Duration) -> Result<Self, CdpError> {
        let rest = ws_url.strip_prefix("ws://").ok_or_else(|| CdpError::Other("The browser gave an address Neko does not understand.".into()))?;
        let authority = rest.split('/').next().unwrap_or("");
        let addr = authority.to_socket_addrs().map_err(|_| CdpError::Other("The browser's address could not be read.".into()))?.next().ok_or(CdpError::Closed)?;
        if !addr.ip().is_loopback() {
            return Err(CdpError::Other("Neko only talks to a browser on this Mac.".into()));
        }
        let stream = TcpStream::connect_timeout(&addr, within).map_err(|_| CdpError::Closed)?;
        let _ = stream.set_read_timeout(Some(within));
        let _ = stream.set_write_timeout(Some(within));
        let (socket, _) = tungstenite::client(ws_url, stream).map_err(|e| CdpError::Other(format!("The browser did not accept the link: {e}")))?;
        Ok(WsCdp { socket, next: 0 })
    }
}

impl Cdp for WsCdp {
    fn call(&mut self, method: &str, params: Value, within: Duration) -> Result<Value, CdpError> {
        self.next += 1;
        let id = self.next;
        let end = Instant::now() + within;
        let msg = json!({"id": id, "method": method, "params": params}).to_string();
        self.socket.get_mut().set_write_timeout(Some(within)).ok();
        self.socket.send(tungstenite::Message::text(msg)).map_err(|e| if io_closed(&e) { CdpError::Closed } else { CdpError::Other(e.to_string()) })?;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(CdpError::Timeout);
            }
            self.socket.get_mut().set_read_timeout(Some(left)).ok();
            match self.socket.read() {
                Ok(tungstenite::Message::Text(t)) => {
                    let Ok(v) = serde_json::from_str::<Value>(t.as_str()) else { continue };
                    if v["id"].as_u64() != Some(id) {
                        continue; // an event, or the answer to a call that gave up
                    }
                    if let Some(e) = v.get("error") {
                        return Err(CdpError::Browser(e["message"].as_str().unwrap_or("the browser refused").to_owned()));
                    }
                    return Ok(v["result"].clone());
                }
                Ok(tungstenite::Message::Close(_)) => return Err(CdpError::Closed),
                Ok(_) => {}
                Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => return Err(CdpError::Timeout),
                Err(e) => return Err(if io_closed(&e) { CdpError::Closed } else { CdpError::Other(e.to_string()) }),
            }
        }
    }
}

/// One plain HTTP request to the debugging port (`GET` or `PUT`), and its body. Only a loopback `host:port`.
pub fn http(addr: &str, method: &str, path: &str, within: Duration) -> Result<String, CdpError> {
    let sock = addr.to_socket_addrs().map_err(|_| CdpError::Closed)?.next().ok_or(CdpError::Closed)?;
    if !sock.ip().is_loopback() {
        return Err(CdpError::Other("Neko only talks to a browser on this Mac.".into()));
    }
    let mut s = TcpStream::connect_timeout(&sock, within).map_err(|_| CdpError::Closed)?;
    let _ = s.set_read_timeout(Some(within));
    let _ = s.set_write_timeout(Some(within));
    write!(s, "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").map_err(|_| CdpError::Closed)?;
    // A real Chrome ignores `Connection: close` and leaves the socket open after its answer, so "read to the end" waited out the whole
    // deadline on every call (found against a real Chrome). Read until the body `Content-Length` promised has arrived, or the other
    // side closes.
    let mut raw = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        match s.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => raw.extend_from_slice(&chunk[..n]),
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) && raw.is_empty() => return Err(CdpError::Timeout),
            Err(_) if raw.is_empty() => return Err(CdpError::Closed),
            Err(_) => break,
        }
        if http_complete(&raw) {
            break;
        }
    }
    let text = String::from_utf8_lossy(&raw).into_owned();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    if head.split_whitespace().nth(1) != Some("200") {
        return Err(CdpError::Other(format!("The browser answered {} to {path}.", head.split_whitespace().nth(1).unwrap_or("nothing"))));
    }
    Ok(body.to_owned())
}

/// Whether `raw` holds a whole HTTP answer: its head, and as many body bytes as `Content-Length` says (an answer with none is
/// complete only when the other side closes).
fn http_complete(raw: &[u8]) -> bool {
    let Some(end) = raw.windows(4).position(|w| w == b"\r\n\r\n") else { return false };
    let head = String::from_utf8_lossy(&raw[..end]).to_ascii_lowercase();
    let want = head.lines().find_map(|l| l.strip_prefix("content-length:")).and_then(|v| v.trim().parse::<usize>().ok());
    want.is_some_and(|n| raw.len() >= end + 4 + n)
}

/// The debugging address of the first page of the browser at `addr`: made if there is none.
pub fn page_ws(addr: &str, within: Duration) -> Result<String, CdpError> {
    let pick = |body: &str| -> Option<String> {
        let list: Value = serde_json::from_str(body).ok()?;
        list.as_array()?.iter().find(|t| t["type"] == "page").and_then(|t| t["webSocketDebuggerUrl"].as_str()).map(str::to_owned)
    };
    if let Some(u) = pick(&http(addr, "GET", "/json/list", within)?) {
        return Ok(u);
    }
    let made = http(addr, "PUT", "/json/new?about:blank", within)?;
    let v: Value = serde_json::from_str(&made).map_err(|_| CdpError::Other("The browser's new page could not be read.".into()))?;
    v["webSocketDebuggerUrl"].as_str().map(str::to_owned).ok_or_else(|| CdpError::Other("The browser made no page.".into()))
}

/// The debugging address of the browser itself (for a polite quit), from `/json/version`.
pub fn browser_ws(addr: &str, within: Duration) -> Result<String, CdpError> {
    let v: Value = serde_json::from_str(&http(addr, "GET", "/json/version", within)?).map_err(|_| CdpError::Other("The browser's version could not be read.".into()))?;
    v["webSocketDebuggerUrl"].as_str().map(str::to_owned).ok_or_else(|| CdpError::Other("The browser gave no address to quit by.".into()))
}
