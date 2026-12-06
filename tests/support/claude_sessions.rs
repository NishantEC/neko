//! Claude Code session files made by hand for tests (docs/knowledge/import.md): placeholder words only, written into a folder of the
//! test's own standing in for `~/.claude`. No test reads a real session file, ever. Included with `#[path]` by the three suites.
#![allow(dead_code)]

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

/// The folder name Claude Code uses for a project's folder: every character that is not a letter or a digit becomes `-`.
pub fn encoded(folder: &str) -> String {
    folder.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect()
}

/// `2026-12-01T10:00:00.000Z` plus `secs` seconds, for a session that began on the first of December 2026 at ten.
pub fn at(day: u32, secs: u32) -> String {
    format!("2026-12-{day:02}T{:02}:{:02}:{:02}.000Z", 10 + secs / 3600, secs % 3600 / 60, secs % 60)
}

/// A line the person wrote.
pub fn user(sid: &str, uuid: &str, ts: &str, cwd: &str, branch: &str, text: &str) -> String {
    json!({"type": "user", "uuid": uuid, "sessionId": sid, "timestamp": ts, "cwd": cwd, "gitBranch": branch, "version": "2.1.0", "isSidechain": false, "userType": "external", "message": {"role": "user", "content": text}}).to_string()
}

/// A line of the agent's: one block of a message `msg` (a message is written once for each block, each line with the message's usage).
pub fn assistant(sid: &str, uuid: &str, ts: &str, cwd: &str, msg: &str, block: Value, usage: (u64, u64, u64, u64)) -> String {
    json!({"type": "assistant", "uuid": uuid, "sessionId": sid, "timestamp": ts, "cwd": cwd, "gitBranch": "main", "isSidechain": false,
        "message": {"id": msg, "role": "assistant", "model": "claude-sonnet-5-5", "content": [block],
            "usage": {"input_tokens": usage.0, "output_tokens": usage.1, "cache_read_input_tokens": usage.2, "cache_creation_input_tokens": usage.3}}})
    .to_string()
}

pub fn text(t: &str) -> Value {
    json!({"type": "text", "text": t})
}

pub fn tool_use(id: &str, name: &str, input: Value) -> Value {
    json!({"type": "tool_use", "id": id, "name": name, "input": input})
}

/// The result Claude Code writes as a user line.
pub fn tool_result(sid: &str, uuid: &str, ts: &str, cwd: &str, call: &str, out: &str, is_error: bool) -> String {
    json!({"type": "user", "uuid": uuid, "sessionId": sid, "timestamp": ts, "cwd": cwd, "gitBranch": "main", "isSidechain": false,
        "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": call, "content": out, "is_error": is_error}]}})
    .to_string()
}

/// A session of `turns` messages from Asha, each answered with words and one command, written on `day` of December 2026 in `cwd`.
/// The first message is "Fix the login test".
pub fn session_lines(sid: &str, cwd: &str, day: u32, turns: u32) -> Vec<String> {
    let mut lines = vec![json!({"type": "summary", "summary": "Fix the login test", "leafUuid": "u0"}).to_string()];
    let mut n = 0u32;
    for i in 0..turns {
        let words = if i == 0 { "Fix the login test".to_owned() } else { format!("And now the part {i}") };
        n += 1;
        lines.push(user(sid, &format!("{sid}-u{n}"), &at(day, i * 60), cwd, "main", &words));
        n += 1;
        lines.push(assistant(sid, &format!("{sid}-a{n}"), &at(day, i * 60 + 5), cwd, &format!("msg_{sid}_{i}"), text(&format!("Looking at part {i} now.")), (10, 20, 1000, 200)));
        n += 1;
        let call = format!("toolu_{sid}_{i}");
        lines.push(assistant(sid, &format!("{sid}-a{n}"), &at(day, i * 60 + 6), cwd, &format!("msg_{sid}_{i}"), tool_use(&call, "Bash", json!({"command": format!("cargo test part_{i}")})), (10, 20, 1000, 200)));
        n += 1;
        lines.push(tool_result(sid, &format!("{sid}-u{n}"), &at(day, i * 60 + 9), cwd, &call, "test result: ok. 1 passed", false));
        n += 1;
        lines.push(assistant(sid, &format!("{sid}-a{n}"), &at(day, i * 60 + 12), cwd, &format!("msg_{sid}_{i}b"), text(&format!("Part {i} is done and the test passes.")), (5, 7, 1500, 0)));
    }
    lines
}

/// Writes `lines` as the session `sid` of `folder` under `config` (the folder standing in for `~/.claude`). Returns the file.
pub fn write(config: &Path, folder: &str, sid: &str, lines: &[String]) -> PathBuf {
    let dir = config.join("projects").join(encoded(folder));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(format!("{sid}.jsonl"));
    std::fs::write(&file, lines.join("\n") + "\n").unwrap();
    file
}
