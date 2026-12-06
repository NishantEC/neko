//! Attachments and mentions (docs/knowledge/composer.md, "Attachments, @ and /"; protocol 49).
//!
//! An attachment is a file the person put in a message: a pasted or dropped screenshot, or any file. The daemon copies it into the
//! thread's folder under `.neko/attachments/<id>/<name>` and ends the message's words with one line for each, so the words are the
//! whole truth and need no side table: they survive queueing, steering, a restart and a resume, and the agent can read them.
//!
//! ```text
//! [Image #1: /Users/example/acme-api/.neko/attachments/3f9a1c20/screenshot.png]
//! [File: /Users/example/acme-api/.neko/attachments/77be0d41/brief.pdf]
//! ```
//!
//! The Claude Code runtime turns each `Image` line whose file is under a `.neko/attachments/` folder into an image content block of the
//! same message (`{"type":"image","source":{"type":"base64","media_type":..., "data":...}}`); the screen draws the lines as chips and a
//! thumbnail under the person's words and shows only the rest as the words.

use serde::{Deserialize, Serialize};

/// The folder, inside a thread's folder, that holds its attachments. Neko writes a `.gitignore` of `*` in `.neko/`, so the folder is
/// never committed.
pub const DIR: &str = ".neko/attachments";
/// An image over this size is refused (Claude's own limit for one image is 5 MB).
pub const MAX_IMAGE_BYTES: u64 = 5 * 1024 * 1024;
/// A file over this size is refused.
pub const MAX_FILE_BYTES: u64 = 20 * 1024 * 1024;
/// A message carries at most this many attachments.
pub const MAX_PER_MESSAGE: usize = 10;

/// One attachment on its way to the daemon: a file the daemon reads itself (`path`, a picker or a drop), or bytes the screen holds
/// (`data`, base64: a pasted picture).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttachmentIn {
    /// The name shown and kept ("screenshot.png"); the daemon cleans it.
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<String>,
}

/// One attachment found in a message's words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attached {
    /// "Image #1" or "File".
    pub label: String,
    pub image: bool,
    pub path: String,
}

impl Attached {
    pub fn name(&self) -> String {
        self.path.rsplit('/').next().unwrap_or(&self.path).to_owned()
    }
}

/// The line that stands for an attachment at the end of the words.
pub fn line(image_number: Option<usize>, path: &str) -> String {
    match image_number {
        Some(n) => format!("[Image #{n}: {path}]"),
        None => format!("[File: {path}]"),
    }
}

fn parse_line(l: &str) -> Option<Attached> {
    let inner = l.strip_prefix('[')?.strip_suffix(']')?;
    let (label, path) = inner.split_once(": ")?;
    let image = label.strip_prefix("Image #").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    (image || label == "File").then(|| Attached { label: label.to_owned(), image, path: path.to_owned() }).filter(|a| a.path.contains(DIR))
}

/// The words without their attachment lines, and the attachments they ended with. Only the trailing lines count.
pub fn split(words: &str) -> (String, Vec<Attached>) {
    let mut lines: Vec<&str> = words.lines().collect();
    let mut found = Vec::new();
    while let Some(last) = lines.last() {
        if last.trim().is_empty() && !found.is_empty() {
            lines.pop();
            continue;
        }
        match parse_line(last.trim_end()) {
            Some(a) => {
                found.push(a);
                lines.pop();
            }
            None => break,
        }
    }
    found.reverse();
    if found.is_empty() {
        return (words.to_owned(), found);
    }
    (lines.join("\n").trim_end().to_owned(), found)
}

/// The image's media type, from its name (None: not a picture Claude takes: png, jpeg, gif and webp).
pub fn image_type(name: &str) -> Option<&'static str> {
    match name.rsplit('.').next()?.to_ascii_lowercase().as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        _ => None,
    }
}

/// A file name that is safe as one path part: no folders, no leading dots, no control characters.
pub fn clean_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let cleaned: String = base.chars().map(|c| if c.is_control() || matches!(c, ':' | '[' | ']') { '_' } else { c }).collect();
    let cleaned = cleaned.trim().trim_start_matches('.').to_owned();
    if cleaned.is_empty() { "attachment".to_owned() } else { cleaned.chars().take(120).collect() }
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Standard base64 with padding.
pub fn encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (u32::from(c[0]) << 16) | (u32::from(*c.get(1).unwrap_or(&0)) << 8) | u32::from(*c.get(2).unwrap_or(&0));
        out.push(B64[(n >> 18) as usize & 63] as char);
        out.push(B64[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 { B64[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if c.len() > 2 { B64[n as usize & 63] as char } else { '=' });
    }
    out
}

/// Decodes standard base64 (padding optional, whitespace ignored). None for anything else.
pub fn decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0u32);
    for b in text.bytes().filter(|b| !b.is_ascii_whitespace() && *b != b'=') {
        let v = B64.iter().position(|x| *x == b)? as u32;
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// What the `@` and `/` menus list for a thread (reply to `get_mentions`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mentions {
    /// The thread has a folder to read files, skills and commands from; false: "No project".
    pub project: bool,
    /// The project's files that match the query, best first (at most eight), relative to its folder.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    /// How many files the project has (the index's size).
    #[serde(default)]
    pub file_count: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skills: Vec<Described>,
    /// Claude Code commands: `.claude/commands/*.md`, the project's and the person's own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commands: Vec<Described>,
}

/// A skill or a command, with its one line.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Described {
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// "project" or "yours".
    pub source: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_round_trips() {
        for n in 0..40usize {
            let bytes: Vec<u8> = (0..n).map(|i| (i * 37 + 11) as u8).collect();
            assert_eq!(decode(&encode(&bytes)).unwrap(), bytes);
        }
        assert_eq!(encode(b"Man"), "TWFu");
        assert_eq!(encode(b"Ma"), "TWE=");
        assert_eq!(decode("TWE").unwrap(), b"Ma");
        assert!(decode("T!E=").is_none());
    }

    #[test]
    fn words_end_with_their_attachments() {
        let w = format!("Look at Image #1\n\n{}\n{}", line(Some(1), "/p/.neko/attachments/ab/s.png"), line(None, "/p/.neko/attachments/cd/a b.pdf"));
        let (words, found) = split(&w);
        assert_eq!(words, "Look at Image #1");
        assert_eq!(found.len(), 2);
        assert!(found[0].image && found[0].label == "Image #1" && found[0].name() == "s.png");
        assert!(!found[1].image && found[1].name() == "a b.pdf");
        // Only lines that point into an attachments folder count: typed lookalikes are words.
        let (words, found) = split("see\n[Image #1: /etc/passwd]");
        assert!(found.is_empty() && words.contains("passwd"));
        assert_eq!(split("plain").0, "plain");
    }

    #[test]
    fn names_are_one_safe_part() {
        assert_eq!(clean_name("../../etc/pass:wd"), "pass_wd");
        assert_eq!(clean_name(".hidden"), "hidden");
        assert_eq!(clean_name("  "), "attachment");
        assert_eq!(image_type("A.JPEG"), Some("image/jpeg"));
        assert_eq!(image_type("a.pdf"), None);
    }
}
