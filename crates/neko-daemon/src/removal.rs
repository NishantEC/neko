//! Removing a plugin so that nothing is left, even when the daemon is killed in the middle (docs/knowledge/plugins.md, "Remove").
//!
//! A removal is several steps (the Keychain items, the rows, the files, the profiles). Before the first, a mark is written to
//! `<data>/removing/<name>.json`: what is being removed and the Keychain accounts that go with it, names only. The steps are
//! the ones the plugin's own request makes, each safe to do twice. When the request ends (done, or refused with words such as "kept,
//! because the Keychain would not"), the mark is deleted. A mark found at start means a daemon was killed part way: the same steps
//! run again until they finish, and a Keychain that still refuses leaves the mark for the next start.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use neko_protocol::{Reply, Request, ServerMessage};

use crate::server::{Shared, lock};

const DIR: &str = "removing";

/// What was being removed.
#[derive(Debug)]
struct Marker {
    /// `plugin`, `browser` or `telegram`.
    kind: String,
    /// The plugin's id, for `plugin`.
    plugin: Option<String>,
    /// The Keychain accounts that go with it.
    accounts: Vec<String>,
}

impl Marker {
    fn to_json(&self) -> Vec<u8> {
        serde_json::json!({ "kind": self.kind, "plugin": self.plugin, "accounts": self.accounts }).to_string().into_bytes()
    }

    fn from_bytes(b: &[u8]) -> Option<Marker> {
        let v: serde_json::Value = serde_json::from_slice(b).ok()?;
        Some(Marker {
            kind: v.get("kind")?.as_str()?.to_owned(),
            plugin: v.get("plugin").and_then(|p| p.as_str()).map(str::to_owned),
            accounts: v.get("accounts").and_then(|a| a.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect()).unwrap_or_default(),
        })
    }
}

fn dir(data: &Path) -> PathBuf {
    data.join(DIR)
}

fn file(data: &Path, m: &Marker) -> PathBuf {
    let name = m.plugin.as_deref().unwrap_or(&m.kind);
    dir(data).join(format!("{name}.json"))
}

/// Test hook (a debug daemon only): the daemon dies at this point of a removal, as a kill would end it.
pub fn die_if(point: &str) {
    if neko_core::dev::var("NEKO_DIE_IN_REMOVE").as_deref() == Some(point) {
        std::process::exit(9);
    }
}

pub fn is_removal(r: &Request) -> bool {
    matches!(r, Request::RemovePlugin { .. } | Request::RemoveBrowser | Request::RemoveChannel { .. })
}

fn write(data: &Path, m: &Marker) -> std::io::Result<()> {
    std::fs::create_dir_all(dir(data))?;
    let tmp = dir(data).join(".writing");
    std::fs::write(&tmp, m.to_json())?;
    std::fs::rename(tmp, file(data, m))
}

fn clear(data: &Path, m: &Marker) {
    let _ = std::fs::remove_file(file(data, m));
}

/// What the request removes, marked first. None when the request cannot be marked (no such plugin: the request itself says so).
fn marker_of(shared: &Shared, request: &Request) -> Option<Marker> {
    match request {
        Request::RemovePlugin { plugin } => {
            let p = lock(&shared.core).plugins().ok()?.into_iter().find(|p| &p.id == plugin)?;
            Some(Marker { kind: "plugin".into(), plugin: Some(p.id.clone()), accounts: crate::plugins::accounts_of(&p) })
        }
        Request::RemoveBrowser => Some(Marker { kind: "browser".into(), plugin: None, accounts: Vec::new() }),
        Request::RemoveChannel { .. } => Some(Marker { kind: "telegram".into(), plugin: None, accounts: Vec::new() }),
        _ => None,
    }
}

fn run(shared: &Arc<Shared>, request: Request) -> Reply {
    let data = shared.runs.data_dir.clone();
    let marker = marker_of(shared, &request);
    if let Some(m) = &marker
        && let Err(e) = write(&data, m)
    {
        return Reply::error(neko_protocol::ErrorCode::Internal, format!("Nothing was removed, because Neko could not note what it was about to do: {e}"));
    }
    die_if("after-mark");
    let reply = match request {
        Request::RemovePlugin { plugin } => crate::plugins::remove(shared, &plugin),
        Request::RemoveBrowser => crate::browser::remove(shared),
        other => crate::channels::handle(shared, other),
    };
    // Done, or refused with words and left as it was: either way there is nothing to finish.
    if let Some(m) = &marker {
        clear(&data, m);
    }
    reply
}

/// Answers a removal on a thread of its own, sending the reply to the connection that asked.
pub fn spawn(shared: &Arc<Shared>, conn: u64, reply_id: u64, request: Request) {
    let s = shared.clone();
    let spawned = std::thread::Builder::new().name("neko-removal".into()).spawn(move || {
        let reply = run(&s, request);
        s.send_to(conn, &ServerMessage::Reply { id: reply_id, reply });
    });
    if spawned.is_err() {
        shared.send_to(conn, &ServerMessage::Reply { id: reply_id, reply: Reply::error(neko_protocol::ErrorCode::Internal, "Neko could not start a thread for this.") });
    }
}

/// At start: every removal a killed daemon began is finished. On a thread of its own (the Keychain may take its time).
pub fn resume(shared: Arc<Shared>) {
    let data = shared.runs.data_dir.clone();
    let Ok(entries) = std::fs::read_dir(dir(&data)) else { return };
    let marks: Vec<Marker> = entries.filter_map(Result::ok).filter_map(|e| std::fs::read(e.path()).ok()).filter_map(|b| Marker::from_bytes(&b)).collect();
    let _ = std::fs::remove_file(dir(&data).join(".writing"));
    if marks.is_empty() {
        return;
    }
    let _ = std::thread::Builder::new().name("neko-removal-resume".into()).spawn(move || {
        for m in marks {
            let done = match m.kind.as_str() {
                "plugin" => m.plugin.as_deref().map(|id| crate::plugins::finish_remove(&shared, id, &m.accounts)).unwrap_or(Ok(())),
                "browser" => match crate::browser::remove(&shared) {
                    Reply::Error { message, .. } => Err(message),
                    _ => Ok(()),
                },
                "telegram" => match crate::channels::handle(&shared, Request::RemoveChannel { channel: "telegram".into() }) {
                    Reply::Error { message, .. } => Err(message),
                    _ => Ok(()),
                },
                _ => Ok(()),
            };
            match done {
                Ok(()) => clear(&shared.runs.data_dir, &m),
                Err(why) => eprintln!("neko-daemon: could not finish removing {}: {why}; it is tried again at the next start", m.plugin.as_deref().unwrap_or(&m.kind)),
            }
        }
    });
}
