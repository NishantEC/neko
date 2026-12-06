//! Bringing in Claude Code sessions (docs/knowledge/import.md).
//!
//! Claude Code keeps each session as `<config>/projects/<encoded folder>/<session id>.jsonl`: one JSON record a line (user, assistant,
//! summary and bookkeeping records), each with its time, the folder it worked in and the git branch. This module reads such a file
//! line by line, never more than one line in memory at a time, and never changes it. It touches nothing until a caller names a folder:
//! it does not search the config folder, a home folder or any other place for sessions.
//!
//! A line that is not a record is counted and skipped. A record whose kind is not known is skipped without being counted: Claude
//! Code writes bookkeeping Neko has no use for.

use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

use neko_protocol::schedule::days_from_civil;
use neko_protocol::{ClaudeSession, SessionState, TaskId};
use serde_json::Value;

use crate::claude::stream::{MAX_OUTPUT, exit_code, input_words, summary};
use crate::runtime::shorten;

/// The most characters of the first message a listing keeps.
const FIRST_CHARS: usize = 140;

/// How Claude Code names a folder's own folder under `projects/`: every character that is not a letter or a digit becomes `-`.
pub fn encode_folder(folder: &str) -> String {
    folder.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect()
}

/// Claude Code's configuration folder: `CLAUDE_CONFIG_DIR` when set, else `~/.claude`. Only named here; nothing in it is read until a
/// caller asks for one folder's sessions.
pub fn config_home() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("CLAUDE_CONFIG_DIR").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(d));
    }
    std::env::var_os("HOME").filter(|h| !h.is_empty()).map(|h| PathBuf::from(h).join(".claude"))
}

/// The one folder Claude Code keeps the sessions of `folder` in: named, not searched for.
pub fn sessions_dir(config: &Path, folder: &str) -> PathBuf {
    config.join("projects").join(encode_folder(folder))
}

/// Whether `id` can be a session's file name (so a pick can never name another place).
pub fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 100 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// A time as the records write it ("2026-12-01T10:00:00.123Z"), in milliseconds since the epoch.
pub fn parse_time(t: &str) -> Option<i64> {
    let (date, rest) = t.split_once(['T', ' '])?;
    let mut d = date.split('-');
    let (y, mo, da): (i64, u32, u32) = (d.next()?.parse().ok()?, d.next()?.parse().ok()?, d.next()?.parse().ok()?);
    let clock = rest.trim_end_matches(['Z', 'z']);
    let (clock, offset) = match clock.rfind(['+', '-']).filter(|i| *i >= 5) {
        Some(i) => {
            let (c, z) = clock.split_at(i);
            let sign = if z.starts_with('-') { -1 } else { 1 };
            let mut p = z[1..].split(':');
            let h: i64 = p.next()?.parse().ok()?;
            let m: i64 = p.next().and_then(|m| m.parse().ok()).unwrap_or(0);
            (c, sign * (h * 3600 + m * 60))
        }
        None => (clock, 0),
    };
    let mut c = clock.split(':');
    let h: i64 = c.next()?.parse().ok()?;
    let m: i64 = c.next()?.parse().ok()?;
    let sec = c.next().unwrap_or("0");
    let (whole, frac) = sec.split_once('.').unwrap_or((sec, ""));
    let s: i64 = whole.parse().ok()?;
    let ms: i64 = if frac.is_empty() { 0 } else { format!("{:0<3}", &frac[..frac.len().min(3)]).parse().ok()? };
    if !(1..=12).contains(&mo) || !(1..=31).contains(&da) || h > 24 || m > 59 || s > 60 {
        return None;
    }
    Some((days_from_civil(y, mo, da) * 86_400 + h * 3600 + m * 60 + s - offset) * 1000 + ms)
}

/// What the person's message says on one line, for a list.
fn one_line(text: &str) -> String {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    if line.chars().count() > FIRST_CHARS { format!("{}…", line.chars().take(FIRST_CHARS).collect::<String>().trim_end()) } else { line.to_owned() }
}

/// One thing the agent did in a turn.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// Words of the agent.
    Said { text: String, at_ms: i64 },
    /// A tool call with the result Claude Code recorded for it.
    Tool { call: String, name: String, input: Value, output: Option<String>, error: bool, at_ms: i64, ended_ms: i64 },
}

/// What a turn's calls cost, as the records kept it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tokens {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    /// The context the last call held.
    pub context: u64,
}

/// One message of the person and what the agent did after it, until the next message.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Turn {
    /// The person's words. None for work that came before any message (a session that began mid-way).
    pub words: Option<String>,
    pub at_ms: i64,
    pub ended_ms: i64,
    pub steps: Vec<Step>,
    pub model: Option<String>,
    pub tokens: Option<Tokens>,
}

/// A session as read from its file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Session {
    pub id: String,
    pub started_ms: Option<i64>,
    pub ended_ms: Option<i64>,
    pub first: String,
    pub turns: Vec<Turn>,
    /// How many of the person's messages there are.
    pub messages: u32,
    pub branch: Option<String>,
    pub cwd: Option<String>,
    /// Lines that were not records.
    pub unreadable: u32,
    pub lines: u32,
}

/// The words a person did not type: Claude Code's own wrappers around a slash command and its output, and its note of an interruption.
fn is_machine_text(t: &str) -> bool {
    let t = t.trim_start();
    t.starts_with("<command-") || t.starts_with("<local-command-") || t.starts_with("Caveat: The messages below were generated by the user") || t.starts_with("[Request interrupted by user")
}

fn tool_text(content: &Value) -> String {
    match content {
        Value::String(t) => t.clone(),
        Value::Array(parts) => parts.iter().filter_map(|p| p["text"].as_str()).collect::<Vec<_>>().join("\n"),
        _ => String::new(),
    }
}

fn person_text(content: &Value) -> Option<String> {
    let text = match content {
        Value::String(t) => t.clone(),
        Value::Array(parts) => parts.iter().filter(|p| p["type"].as_str() == Some("text")).filter_map(|p| p["text"].as_str()).collect::<Vec<_>>().join("\n"),
        _ => return None,
    };
    let text = text.trim();
    (!text.is_empty() && !is_machine_text(text)).then(|| text.to_owned())
}

/// Reads a session from `reader`, one line at a time. With `full` false only what a list shows is kept (the turns hold no steps), so
/// a list of many large files stays quick. `id` is the file's name.
pub fn read_session(id: &str, reader: impl BufRead, full: bool) -> Session {
    let mut s = Session { id: id.to_owned(), ..Session::default() };
    let mut seen: HashSet<String> = HashSet::new();
    // Where a call's result goes: its turn and its place in the turn.
    let mut calls: HashMap<String, (usize, usize)> = HashMap::new();
    // The usage of each model message in the current turn: a message is written once for each block, so its newest line counts.
    let mut usage: HashMap<String, Tokens> = HashMap::new();
    let mut usage_turn = usize::MAX;
    let mut reader = reader;
    let mut line = String::new();
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {}
            // Not text (a byte that is not UTF-8): the line is lost, the rest is read.
            Err(e) if e.kind() == std::io::ErrorKind::InvalidData => {
                s.unreadable += 1;
                s.lines += 1;
                continue;
            }
            Err(_) => break,
        }
        if line.trim().is_empty() {
            continue;
        }
        s.lines += 1;
        let Ok(v) = serde_json::from_str::<Value>(&line) else {
            s.unreadable += 1;
            continue;
        };
        let Some(kind) = v["type"].as_str() else {
            s.unreadable += 1;
            continue;
        };
        if !matches!(kind, "user" | "assistant") || v["isSidechain"].as_bool() == Some(true) {
            continue;
        }
        if let Some(u) = v["uuid"].as_str()
            && !seen.insert(u.to_owned())
        {
            continue;
        }
        let at = v["timestamp"].as_str().and_then(parse_time);
        if let Some(at) = at {
            s.started_ms.get_or_insert(at);
            s.ended_ms = Some(s.ended_ms.map_or(at, |e| e.max(at)));
        }
        if s.cwd.is_none() {
            s.cwd = v["cwd"].as_str().filter(|c| !c.is_empty()).map(str::to_owned);
        }
        if let Some(b) = v["gitBranch"].as_str().filter(|b| !b.is_empty() && *b != "HEAD") {
            s.branch = Some(b.to_owned());
        }
        let at_ms = at.or(s.ended_ms).unwrap_or(0);
        let content = &v["message"]["content"];
        if kind == "user" {
            if v["isMeta"].as_bool() == Some(true) || v["isCompactSummary"].as_bool() == Some(true) {
                continue;
            }
            // A tool's result goes to its call.
            if full && let Value::Array(blocks) = content {
                for b in blocks.iter().filter(|b| b["type"].as_str() == Some("tool_result")) {
                    if let Some((t, i)) = b["tool_use_id"].as_str().and_then(|id| calls.get(id)).copied()
                        && let Some(Step::Tool { output, error, ended_ms, .. }) = s.turns.get_mut(t).and_then(|t| t.steps.get_mut(i))
                    {
                        *output = Some(tool_text(&b["content"]));
                        *error = b["is_error"].as_bool() == Some(true);
                        *ended_ms = at_ms;
                    }
                }
            }
            if let Some(words) = person_text(content) {
                if s.first.is_empty() {
                    s.first = one_line(&words);
                }
                s.messages += 1;
                s.turns.push(Turn { words: if full { Some(words) } else { None }, at_ms, ended_ms: at_ms, ..Turn::default() });
            }
            if let Some(t) = s.turns.last_mut() {
                t.ended_ms = t.ended_ms.max(at_ms);
            }
            continue;
        }
        // The agent. Work before any message of the person's still belongs to a turn.
        if !full {
            continue;
        }
        if s.turns.is_empty() {
            s.turns.push(Turn { at_ms, ended_ms: at_ms, ..Turn::default() });
        }
        let t = s.turns.len() - 1;
        if v["isApiErrorMessage"].as_bool() == Some(true) {
            continue;
        }
        let m = &v["message"];
        if usage_turn != t {
            usage.clear();
            usage_turn = t;
        }
        {
            let turn = &mut s.turns[t];
            turn.ended_ms = turn.ended_ms.max(at_ms);
            if let Some(model) = m["model"].as_str().filter(|m| !m.starts_with('<')) {
                turn.model = Some(model.to_owned());
            }
        }
        if m["usage"].is_object() {
            let u = &m["usage"];
            let n = |k: &str| u[k].as_u64().unwrap_or(0);
            let tk = Tokens { input: n("input_tokens"), output: n("output_tokens"), cache_read: n("cache_read_input_tokens"), cache_write: n("cache_creation_input_tokens"), context: n("input_tokens") + n("cache_read_input_tokens") + n("cache_creation_input_tokens") };
            let key = m["id"].as_str().map_or_else(|| format!("line{}", s.lines), str::to_owned);
            usage.insert(key, tk);
            let mut total = Tokens::default();
            for u in usage.values() {
                total.input += u.input;
                total.output += u.output;
                total.cache_read += u.cache_read;
                total.cache_write += u.cache_write;
            }
            total.context = tk.context;
            s.turns[t].tokens = Some(total);
        }
        for b in m["content"].as_array().into_iter().flatten() {
            match b["type"].as_str().unwrap_or("") {
                "text" => {
                    let text = b["text"].as_str().unwrap_or("").trim();
                    if !text.is_empty() {
                        s.turns[t].steps.push(Step::Said { text: text.to_owned(), at_ms });
                    }
                }
                "tool_use" => {
                    let call = b["id"].as_str().unwrap_or("").to_owned();
                    let name = b["name"].as_str().unwrap_or("tool").to_owned();
                    if !call.is_empty() {
                        calls.insert(call.clone(), (t, s.turns[t].steps.len()));
                    }
                    s.turns[t].steps.push(Step::Tool { call, name, input: b["input"].clone(), output: None, error: false, at_ms, ended_ms: at_ms });
                }
                _ => {}
            }
        }
    }
    s
}

/// A tool step as Neko's own runs write it.
pub fn tool_body(step: &Step, workdir: &str) -> Option<neko_protocol::PartBody> {
    let Step::Tool { call, name, input, output, error, .. } = step else { return None };
    let out = output.as_deref().unwrap_or("");
    let exit = if *error && name == "Bash" { exit_code(out) } else { None };
    let state = match output {
        None => neko_protocol::ToolState::Failed,
        Some(_) if !*error || exit.is_some() => neko_protocol::ToolState::Done,
        Some(o) if o.contains("doesn't want to proceed") || o.contains("was rejected") => neko_protocol::ToolState::Denied,
        Some(_) => neko_protocol::ToolState::Failed,
    };
    Some(neko_protocol::PartBody::Tool {
        call: call.clone(),
        name: name.clone(),
        summary: summary(name, input, workdir),
        input: input_words(name, input, workdir),
        output: output.as_ref().map(|o| shorten(o, MAX_OUTPUT)),
        state,
        exit,
    })
}

/// A session file's listing line (nothing of its steps is kept).
fn listed(folder: &str, path: &Path, id: &str) -> Option<ClaudeSession> {
    let file = std::fs::File::open(path).ok()?;
    let meta = file.metadata().ok()?;
    let session = read_session(id, BufReader::with_capacity(1 << 16, file), false);
    // A file with no message of the person's has nothing to bring in.
    if session.messages == 0 {
        return None;
    }
    let mtime = meta.modified().ok().and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as i64);
    Some(ClaudeSession {
        id: id.to_owned(),
        folder: folder.to_owned(),
        first: session.first.clone(),
        started_ms: session.started_ms.unwrap_or(mtime),
        ended_ms: session.ended_ms.unwrap_or(mtime),
        turns: session.messages,
        branch: session.branch.clone(),
        cwd: session.cwd.clone(),
        bytes: meta.len(),
        unreadable: session.unreadable,
        state: SessionState::New,
    })
}

/// The sessions kept in the one folder Claude Code uses for `folder`: reads each `*.jsonl` file in it, and nothing else. Newest first.
pub fn list_folder(config: &Path, folder: &str) -> Vec<ClaudeSession> {
    let dir = sessions_dir(config, folder);
    let Ok(entries) = std::fs::read_dir(&dir) else { return Vec::new() };
    let mut out: Vec<ClaudeSession> = entries
        .filter_map(Result::ok)
        .filter_map(|e| {
            let path = e.path();
            let id = path.file_stem()?.to_str()?.to_owned();
            (path.extension()? == "jsonl" && valid_id(&id) && e.file_type().ok()?.is_file()).then(|| listed(folder, &path, &id))?
        })
        .collect();
    out.sort_by(|a, b| b.started_ms.cmp(&a.started_ms).then_with(|| a.id.cmp(&b.id)));
    out
}

/// One session read whole, for an import. None when the file is not there.
pub fn read_one(config: &Path, folder: &str, id: &str) -> Option<Session> {
    if !valid_id(id) {
        return None;
    }
    let file = std::fs::File::open(sessions_dir(config, folder).join(format!("{id}.jsonl"))).ok()?;
    Some(read_session(id, BufReader::with_capacity(1 << 16, file), true))
}

/// The folders that hold sessions Neko lists for a project: its own folder, and the git worktrees of it that are Neko's own copies
/// (under `<data>/worktrees`). Only those, never another folder.
pub fn project_folders(project: &str, data_dir: &Path) -> Vec<String> {
    let mut out = vec![project.to_owned()];
    let copies = data_dir.join(neko_protocol::files::WORKTREES);
    let copies = copies.canonicalize().unwrap_or(copies);
    if let Some(list) = crate::workplace::git_out(Path::new(project), &["worktree", "list", "--porcelain"]) {
        for path in list.lines().filter_map(|l| l.strip_prefix("worktree ")) {
            let p = Path::new(path);
            let real = p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
            if real.starts_with(&copies) || p.starts_with(&copies) {
                out.push(path.to_owned());
            }
        }
    }
    out
}

/// The date as the thread's mark says it: "6 Dec 2026".
pub fn mark_date(ms: i64, zone: &dyn neko_protocol::schedule::Zone) -> String {
    let l = neko_protocol::schedule::local_parts(zone, ms);
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    format!("{} {} {}", l.day, MONTHS[(l.month as usize).clamp(1, 12) - 1], l.year)
}

/// The mark an imported thread starts with and what its tooltip adds: "Imported from Claude Code · session of 3 Dec" (the day the
/// session began, with the year when it is not the year of the import) and "Brought into Neko on 6 Dec 2026".
pub fn mark_words(session_ms: i64, imported_ms: i64, zone: &dyn neko_protocol::schedule::Zone) -> (String, String) {
    let (s, i) = (neko_protocol::schedule::local_parts(zone, session_ms), neko_protocol::schedule::local_parts(zone, imported_ms));
    let day = mark_date(session_ms, zone);
    let day = if s.year == i.year { day.rsplit_once(' ').map_or(day.clone(), |(d, _)| d.to_owned()) } else { day };
    (format!("{MARK_PREFIX} · session of {day}"), format!("Brought into Neko on {}", mark_date(imported_ms, zone)))
}

/// What a thread's imported mark begins with (the app finds it by this).
pub const MARK_PREFIX: &str = "Imported from Claude Code";

/// The task a session was brought in as, when it has been: by an import (its own setting) or by a run Neko itself made with it.
impl crate::Store {
    pub fn session_task(&self, session: &str) -> Result<Option<TaskId>, crate::StoreError> {
        use rusqlite::OptionalExtension;
        let by_import: Option<String> = self.conn.query_row("SELECT t.id FROM settings s JOIN tasks t ON t.id = s.value WHERE s.key = ?1", [format!("imported:{session}")], |r| r.get(0)).optional()?;
        if let Some(id) = by_import {
            return Ok(Some(TaskId(id)));
        }
        let by_run: Option<String> = self.conn.query_row("SELECT task_id FROM runs WHERE session = ?1 ORDER BY started_ms LIMIT 1", [session], |r| r.get(0)).optional()?;
        Ok(by_run.map(TaskId))
    }
}
