//! What a terminal and a dev server need that is not a process (docs/knowledge/terminal.md): which command a project's dev server runs
//! (read from its files, never by a model, never run to find out), the address a dev server prints, and the text a screen holds.
//!
//! The person's own command for a project is one settings row (`dev:<workspace>`), so the store did not change.

use std::path::Path;

use neko_protocol::DevSource;
use rusqlite::OptionalExtension;

use crate::store::{Store, StoreError};

/// The command that runs a package.json script in this folder's package manager (`pnpm run dev`), by the lock file the folder keeps.
pub fn package_runner(dir: &Path) -> &'static str {
    if dir.join("pnpm-lock.yaml").exists() {
        "pnpm run"
    } else if dir.join("yarn.lock").exists() {
        "yarn run"
    } else if dir.join("bun.lockb").exists() || dir.join("bun.lock").exists() {
        "bun run"
    } else {
        "npm run"
    }
}

/// The dev server a folder names: package.json's `dev` script, else its `start` script. None when it names neither (and a `start` that
/// is npm's own placeholder is not one).
pub fn detect_dev(dir: &Path) -> Option<(String, DevSource)> {
    let text = std::fs::read_to_string(dir.join("package.json")).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    let scripts = v.get("scripts")?.as_object()?;
    for (name, source) in [("dev", DevSource::Dev), ("start", DevSource::Start)] {
        if scripts.get(name).and_then(|s| s.as_str()).is_some_and(|body| !body.trim().is_empty()) {
            return Some((format!("{} {name}", package_runner(dir)), source));
        }
    }
    None
}

/// The first address of this machine in `text` (localhost, 127.0.0.1, 0.0.0.0 or [::1], with a port), as a link a browser opens:
/// `Local:   http://localhost:5173/`, `ready on http://0.0.0.0:3000`, `Listening on localhost:8080`. A page of another host is not
/// one: Neko opens nothing that is not this machine's. `0.0.0.0` is written `localhost`.
pub fn first_url(text: &str) -> Option<String> {
    for line in text.lines() {
        if let Some(u) = url_in(line) {
            return Some(u);
        }
    }
    None
}

fn url_in(line: &str) -> Option<String> {
    let mut rest = line;
    let mut offset = 0;
    while offset < line.len() {
        rest = &line[offset..];
        let (scheme, at) = match (rest.find("http://"), rest.find("https://")) {
            (Some(a), Some(b)) if b < a => ("https://", b),
            (Some(a), _) => ("http://", a),
            (None, Some(b)) => ("https://", b),
            (None, None) => break,
        };
        let after = &rest[at + scheme.len()..];
        let end = after.find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | '`' | '\u{1b}')).unwrap_or(after.len());
        let token = after[..end].trim_end_matches(['.', ',', ';', ')', ']', '}']);
        if let Some(u) = local(scheme, token) {
            return Some(u);
        }
        offset += at + scheme.len();
    }
    // No scheme: "Listening on localhost:8080".
    for word in line.split(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '(' | ')')) {
        let word = word.trim_end_matches(['.', ',', ';']);
        if (word.starts_with("localhost:") || word.starts_with("127.0.0.1:")) && local("http://", word).is_some() {
            return local("http://", word);
        }
    }
    let _ = rest;
    None
}

/// `scheme` + `token` when the token is a host of this machine with a port.
fn local(scheme: &str, token: &str) -> Option<String> {
    let (host_port, path) = match token.find('/') {
        Some(i) => (&token[..i], &token[i..]),
        None => (token, ""),
    };
    let (host, port) = if let Some(rest) = host_port.strip_prefix('[') {
        let (h, p) = rest.split_once("]:")?;
        (format!("[{h}]"), p)
    } else {
        let (h, p) = host_port.rsplit_once(':')?;
        (h.to_owned(), p)
    };
    let port: u16 = port.parse().ok().filter(|p| *p > 0)?;
    let host = match host.as_str() {
        "localhost" | "127.0.0.1" | "[::1]" => host,
        "0.0.0.0" => "localhost".to_owned(),
        h if h.ends_with(".localhost") && !h.starts_with('.') => host,
        _ => return None,
    };
    let path = if path == "/" { "" } else { path };
    Some(format!("{scheme}{host}:{port}{path}"))
}

/// The last `n` lines of `text`, with the empty ones at the end dropped and each line's trailing spaces cut: what "Send output to
/// Claude" quotes.
pub fn last_lines(text: &str, n: usize) -> String {
    let mut lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    while lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    let from = lines.len().saturating_sub(n);
    lines[from..].join("\n")
}

impl Store {
    fn dev_key(workspace: &str) -> String {
        format!("dev:{workspace}")
    }

    /// The command the person set for a project's dev server, if they did.
    pub fn dev_command(&self, workspace: &str) -> Result<Option<String>, StoreError> {
        let v: Option<String> = self.conn.query_row("SELECT value FROM settings WHERE key = ?1", [Self::dev_key(workspace)], |r| r.get(0)).optional()?;
        Ok(v.filter(|c| !c.trim().is_empty()))
    }

    /// Sets it, or (with None, or only white space) goes back to reading the project.
    pub fn set_dev_command(&mut self, workspace: &str, command: Option<&str>) -> Result<(), StoreError> {
        let key = Self::dev_key(workspace);
        match command.map(str::trim).filter(|c| !c.is_empty()) {
            Some(c) => {
                self.conn.execute("INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = ?2", rusqlite::params![key, c])?;
            }
            None => {
                self.conn.execute("DELETE FROM settings WHERE key = ?1", [key])?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(files: &[(&str, &str)]) -> std::path::PathBuf {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let d = std::env::temp_dir().join(format!("neko-term-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
        std::fs::create_dir_all(&d).unwrap();
        for (n, c) in files {
            std::fs::write(d.join(n), c).unwrap();
        }
        d
    }

    #[test]
    fn dev_comes_before_start_and_the_lock_file_picks_the_runner() {
        let d = folder(&[("package.json", r#"{"scripts":{"start":"node a.js","dev":"vite"}}"#), ("pnpm-lock.yaml", "")]);
        assert_eq!(detect_dev(&d), Some(("pnpm run dev".to_owned(), DevSource::Dev)));
        let d = folder(&[("package.json", r#"{"scripts":{"start":"node a.js"}}"#)]);
        assert_eq!(detect_dev(&d), Some(("npm run start".to_owned(), DevSource::Start)));
        let d = folder(&[("package.json", r#"{"scripts":{"build":"tsc"}}"#), ("yarn.lock", "")]);
        assert_eq!(detect_dev(&d), None);
        assert_eq!(detect_dev(&folder(&[])), None);
        assert_eq!(detect_dev(&folder(&[("package.json", "not json")])), None);
    }

    #[test]
    fn addresses_of_this_machine_are_found_and_others_are_not() {
        assert_eq!(first_url("  Local:   http://localhost:5173/").as_deref(), Some("http://localhost:5173"));
        assert_eq!(first_url("ready on http://0.0.0.0:3000, press h").as_deref(), Some("http://localhost:3000"));
        assert_eq!(first_url("Server at https://127.0.0.1:8443/app/ (ctrl-c)").as_deref(), Some("https://127.0.0.1:8443/app/"));
        assert_eq!(first_url("Listening on localhost:8080.").as_deref(), Some("http://localhost:8080"));
        assert_eq!(first_url("on http://[::1]:4000/x").as_deref(), Some("http://[::1]:4000/x"));
        // Another host, no port, a bare word: none.
        assert_eq!(first_url("docs at https://example.com/guide and http://localhost/ here"), None);
        assert_eq!(first_url("nothing to see"), None);
        // The first line that has one wins; a foreign link before it is skipped.
        assert_eq!(first_url("Network: https://example.com:9000/\nLocal: http://localhost:5173/").as_deref(), Some("http://localhost:5173"));
    }

    #[test]
    fn the_last_lines_drop_the_empty_tail() {
        assert_eq!(last_lines("a\nb  \nc\n\n\n", 2), "b\nc");
        assert_eq!(last_lines("a\nb", 10), "a\nb");
        assert_eq!(last_lines("", 3), "");
    }

    #[test]
    fn the_person_s_command_is_kept_and_cleared() {
        let d = folder(&[]);
        let mut s = Store::open(&d.join("neko.sqlite3")).unwrap();
        assert_eq!(s.dev_command("ws_1").unwrap(), None);
        s.set_dev_command("ws_1", Some("  make serve ")).unwrap();
        assert_eq!(s.dev_command("ws_1").unwrap().as_deref(), Some("make serve"));
        s.set_dev_command("ws_1", Some("  ")).unwrap();
        assert_eq!(s.dev_command("ws_1").unwrap(), None);
    }
}
