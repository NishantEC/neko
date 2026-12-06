//! Claude Code's stream-json, line by line, into Neko's events (docs/knowledge/runtimes.md).
//!
//! Pure: a [`Mapper`] is fed one stdout line at a time and says what it means. No I/O, no clock. What the CLI sends, as read from
//! its documented SDK protocol (version 2.1):
//!
//! - `system` / `init`: the conversation's `session_id` and `model`.
//! - `stream_event` (with `--include-partial-messages`): the API's raw stream: `message_start`, `content_block_start`,
//!   `content_block_delta` (`text_delta`, `thinking_delta`), `content_block_stop`.
//! - `assistant`: whole content blocks (text, thinking, `tool_use` with its complete input), one or more per message.
//! - `user`: `tool_result` blocks for the tool calls.
//! - `result`: the turn's end, with `usage`, `total_cost_usd`, `modelUsage`, `is_error` and the final words or `errors`.
//! - `rate_limit_event`: the account's limit; `rejected` with `resetsAt` when it is reached.
//! - `control_request` / `can_use_tool`: a permission request (with `--permission-prompt-tool stdio`), answered with a
//!   `control_response`. `control_cancel_request` takes one back.
//!
//! Words are streamed from `stream_event` deltas; a message whose deltas never came (an older CLI, or no partial messages) gives
//! its words whole from the `assistant` event instead, so nothing is shown twice and nothing is lost.
//!
//! Thinking: Claude Code 2.1.331 sends thinking blocks with empty text and only a `signature` (the model's thoughts are not shown
//! to it either: its own transcript holds the same empty blocks). An empty delta, a `signature_delta` and a `redacted_thinking`
//! block say nothing a person can read, so they make no event at all.
//!
//! A subagent's own lines (`parent_tool_use_id` set) make no event, but the Mapper still follows the tool calls they open and close,
//! at any depth: [`Mapper::quiet_ms`] says how long silence is healthy while a shell command is open ([`quiet_for`]), for the daemon's
//! silence limit (docs/knowledge/run-guard.md). The runtime tells it with `AgentEvent::Alive` after every line.
//!
//! A shell command that ran and exited non-zero comes back as a `tool_result` with `is_error` and text that begins
//! "Exit code N". That step finished: it is `ok`, with its exit code. A tool that could not run (denied, an error, cut off) is not.

use std::collections::{HashMap, HashSet};

use serde_json::Value;

use crate::runtime::{Action, AgentEvent, Failure, Reported, shorten};

/// What one line means.
#[derive(Clone, Debug, PartialEq)]
pub enum Said {
    Event(AgentEvent),
    /// A permission request to answer: the CLI's request id, the tool's name, its input (to send back on allow), its tool-use id.
    Ask { request: String, tool: String, input: Value, tool_use: Option<String> },
    /// A control request Neko does not serve: answer it with an error so the CLI does not wait.
    Unsupported { request: String, subtype: String },
    /// The CLI consumed one of the `user` messages Neko wrote to its stdin (`--replay-user-messages` echoes it): it is read, in this
    /// turn or the next, with its text. Never drawn here: the daemon draws a steer where it was consumed.
    Consumed { text: String },
    /// The turn ended.
    TurnEnded { ok: bool },
}

/// The longest tool input and output kept for the fold.
pub const MAX_INPUT: usize = 2_000;
pub const MAX_OUTPUT: usize = 4_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Open {
    Text,
    Thinking,
}

/// The state between lines.
#[derive(Default)]
pub struct Mapper {
    started: bool,
    /// Messages whose words arrived as deltas.
    streamed: HashSet<String>,
    current: Option<String>,
    /// The block open in the stream, by its index.
    open: HashMap<u64, Open>,
    tools: HashMap<String, String>,
    /// Tool calls open now, at any depth (a subagent's own too), that may rightly run in silence: how long, in ms (see [`quiet_for`]).
    quiet: HashMap<String, u64>,
    /// The context the last top-level model call held, from its message's usage.
    context: Option<u64>,
    pub session: Option<String>,
    pub model: Option<String>,
    /// The CLI said the account's limit was reached; when it resets, in words.
    pub limit: Option<Option<String>>,
    /// The failure the last turn reported.
    pub failure: Option<Failure>,
    /// The highest retry number Claude Code reported in this turn (`api_retry`).
    retries: u32,
    pub turns: u32,
    /// Lines that were not JSON (kept short, for a crash's reason).
    pub noise: Vec<String>,
}

fn s(v: &Value) -> Option<&str> {
    v.as_str()
}

impl Mapper {
    pub fn new() -> Mapper {
        Mapper::default()
    }

    /// While a call that may rightly run in silence is open (at any depth), the longest silence that is still healthy, in ms: the
    /// longest of the open calls'. None when no such call is open. Read after each line ([`AgentEvent::Alive`]).
    pub fn quiet_ms(&self) -> Option<u64> {
        self.quiet.values().copied().max()
    }

    /// One line of the CLI's stdout. `workdir` makes paths short.
    pub fn feed(&mut self, line: &str, workdir: &str) -> Vec<Said> {
        let line = line.trim();
        if line.is_empty() {
            return Vec::new();
        }
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            if self.noise.len() < 20 {
                self.noise.push(shorten(line, 300));
            }
            return Vec::new();
        };
        let mut out = Vec::new();
        match s(&v["type"]).unwrap_or("") {
            // Claude Code's own news (hooks starting and answering, its state, its commands, notices): never shown. Two matter.
            "system" if s(&v["subtype"]) == Some("thinking_tokens") => out.push(Said::Event(AgentEvent::ThinkingStarted)),
            "system" if s(&v["tag"]) == Some("hook_no_verdict") || !v["hook_no_verdict"].is_null() => {
                out.push(Said::Event(AgentEvent::Unchecked { tool_use: s(&v["hook_no_verdict"]["tool_use_id"]).map(str::to_owned) }))
            }
            "system" if s(&v["subtype"]) == Some("api_retry") => {
                // Claude Code is trying a failed API call again: `attempt`, `max_retries`, `retry_delay_ms`, `error_status` (null for a
                // dropped connection). Documented in its SDK types; never seen from a real overload in a Neko run (runtimes.md).
                let attempt = v["attempt"].as_u64().unwrap_or(0) as u32;
                self.retries = self.retries.max(attempt);
                out.push(Said::Event(AgentEvent::Retrying {
                    attempt,
                    max: v["max_retries"].as_u64().unwrap_or(0) as u32,
                    delay_ms: v["retry_delay_ms"].as_u64().unwrap_or(0),
                    status: v["error_status"].as_u64().map(|n| n as u16),
                }));
            }
            "system" => self.system(&v, &mut out),
            // A subagent's own stream stays inside its tool call.
            "stream_event" if v["parent_tool_use_id"].is_null() => self.stream(&v["event"], &mut out),
            "assistant" => self.assistant(&v, workdir, &mut out),
            "user" => self.user(&v, &mut out),
            "result" => self.result(&v, &mut out),
            "rate_limit_event" => {
                let info = &v["rate_limit_info"];
                if let Some(status) = s(&info["status"]) {
                    out.push(Said::Event(AgentEvent::RateLimit { status: status.to_owned(), resets_at: info["resetsAt"].as_i64(), windows: limit_windows(info) }));
                }
                if s(&info["status"]) == Some("rejected") {
                    self.limit = Some(info["resetsAt"].as_i64().map(reset_words));
                }
            }
            "control_request" => {
                let request = s(&v["request_id"]).unwrap_or("").to_owned();
                let r = &v["request"];
                match s(&r["subtype"]).unwrap_or("") {
                    "can_use_tool" => out.push(Said::Ask {
                        request,
                        tool: s(&r["tool_name"]).unwrap_or("tool").to_owned(),
                        input: r["input"].clone(),
                        tool_use: s(&r["tool_use_id"]).map(str::to_owned),
                    }),
                    other => out.push(Said::Unsupported { request, subtype: other.to_owned() }),
                }
            }
            "control_cancel_request" => {
                if let Some(id) = s(&v["request_id"]) {
                    out.push(Said::Event(AgentEvent::PermissionWithdrawn { id: id.to_owned() }));
                }
            }
            _ => {}
        }
        out
    }

    fn start(&mut self, out: &mut Vec<Said>) {
        if !self.started {
            self.started = true;
            out.push(Said::Event(AgentEvent::Started { session: self.session.clone(), model: self.model.clone() }));
        }
    }

    fn system(&mut self, v: &Value, out: &mut Vec<Said>) {
        if s(&v["subtype"]) == Some("init") {
            if let Some(id) = s(&v["session_id"]) {
                self.session = Some(id.to_owned());
            }
            if let Some(m) = s(&v["model"]) {
                self.model = Some(m.to_owned());
            }
            self.start(out);
        }
    }

    fn close_open(&mut self, out: &mut Vec<Said>) {
        let mut open: Vec<_> = self.open.drain().collect();
        open.sort_by_key(|(i, _)| *i);
        for (_, o) in open {
            out.push(Said::Event(match o {
                Open::Text => AgentEvent::TextDone,
                Open::Thinking => AgentEvent::ThinkingDone,
            }));
        }
    }

    fn stream(&mut self, e: &Value, out: &mut Vec<Said>) {
        match s(&e["type"]).unwrap_or("") {
            "message_start" => {
                self.close_open(out);
                self.current = s(&e["message"]["id"]).map(str::to_owned);
                out.push(Said::Event(AgentEvent::StepBegan));
            }
            "content_block_start" => {
                let i = e["index"].as_u64().unwrap_or(0);
                match s(&e["content_block"]["type"]) {
                    Some("text") => {
                        self.open.insert(i, Open::Text);
                    }
                    Some("thinking") => {
                        self.open.insert(i, Open::Thinking);
                        out.push(Said::Event(AgentEvent::ThinkingStarted));
                    }
                    _ => {}
                }
            }
            "content_block_delta" => {
                let d = &e["delta"];
                let (event, words) = match s(&d["type"]) {
                    Some("text_delta") => (AgentEvent::TextDelta(s(&d["text"]).unwrap_or("").to_owned()), true),
                    Some("thinking_delta") => (AgentEvent::ThinkingDelta(s(&d["thinking"]).unwrap_or("").to_owned()), true),
                    _ => (AgentEvent::TextDone, false),
                };
                if words {
                    if let Some(m) = &self.current {
                        self.streamed.insert(m.clone());
                    }
                    // An empty piece (Claude Code's thinking comes with none) opens nothing.
                    let empty = matches!(&event, AgentEvent::TextDelta(t) | AgentEvent::ThinkingDelta(t) if t.is_empty());
                    if !empty {
                        self.start(out);
                        out.push(Said::Event(event));
                    }
                }
            }
            "content_block_stop" => {
                let i = e["index"].as_u64().unwrap_or(0);
                if let Some(o) = self.open.remove(&i) {
                    out.push(Said::Event(match o {
                        Open::Text => AgentEvent::TextDone,
                        Open::Thinking => AgentEvent::ThinkingDone,
                    }));
                }
            }
            "message_stop" => {
                self.close_open(out);
                out.push(Said::Event(AgentEvent::StepEnded));
            }
            _ => {}
        }
    }

    fn assistant(&mut self, v: &Value, workdir: &str, out: &mut Vec<Said>) {
        let m = &v["message"];
        let streamed = s(&m["id"]).is_some_and(|id| self.streamed.contains(id));
        if self.model.is_none() {
            self.model = s(&m["model"]).map(str::to_owned);
        }
        // Every call opened, at any depth, that may rightly run in silence (the silence limit waits for it).
        for block in m["content"].as_array().into_iter().flatten().filter(|b| s(&b["type"]) == Some("tool_use")) {
            if let (Some(id), Some(ms)) = (s(&block["id"]), quiet_for(s(&block["name"]).unwrap_or(""), &block["input"])) {
                self.quiet.insert(id.to_owned(), ms);
            }
        }
        // A subagent's own messages (parent_tool_use_id set) stay inside its tool call.
        if !v["parent_tool_use_id"].is_null() {
            return;
        }
        // The error Claude Code writes into the conversation when its retries ran out ("API Error: 529 …") is no answer: the run's end
        // says it, in Neko's words.
        if v["is_api_error_message"].as_bool() == Some(true) && (v["api_error_status"].as_u64().is_some_and(|n| BUSY_STATUSES.contains(&n)) || m["content"].as_array().into_iter().flatten().any(|b| s(&b["text"]).is_some_and(busy_words))) {
            return;
        }
        let u = &m["usage"];
        if u.is_object() {
            let held = ["input_tokens", "cache_read_input_tokens", "cache_creation_input_tokens"].iter().filter_map(|k| u[*k].as_u64()).sum::<u64>();
            if held > 0 {
                self.context = Some(held);
            }
        }
        for block in m["content"].as_array().into_iter().flatten() {
            match s(&block["type"]).unwrap_or("") {
                "text" if !streamed => {
                    let t = s(&block["text"]).unwrap_or("");
                    if !t.is_empty() {
                        self.start(out);
                        out.push(Said::Event(AgentEvent::TextDelta(t.to_owned())));
                        out.push(Said::Event(AgentEvent::TextDone));
                    }
                }
                "thinking" if !streamed => {
                    let t = s(&block["thinking"]).unwrap_or("");
                    if !t.is_empty() {
                        self.start(out);
                        out.push(Said::Event(AgentEvent::ThinkingDelta(t.to_owned())));
                        out.push(Said::Event(AgentEvent::ThinkingDone));
                    }
                }
                "tool_use" => {
                    self.close_open(out);
                    self.start(out);
                    let id = s(&block["id"]).unwrap_or("").to_owned();
                    let name = s(&block["name"]).unwrap_or("tool").to_owned();
                    let input = &block["input"];
                    self.tools.insert(id.clone(), name.clone());
                    out.push(Said::Event(AgentEvent::ToolStarted { id, summary: summary(&name, input, workdir), input: input_words(&name, input, workdir), name }));
                }
                _ => {}
            }
        }
    }

    fn user(&mut self, v: &Value, out: &mut Vec<Said>) {
        // A call's result closes it, at any depth.
        for block in v["message"]["content"].as_array().into_iter().flatten().filter(|b| s(&b["type"]) == Some("tool_result")) {
            if let Some(id) = s(&block["tool_use_id"]) {
                self.quiet.remove(id);
            }
        }
        if !v["parent_tool_use_id"].is_null() {
            return;
        }
        // The echo of a message from stdin (`--replay-user-messages`): counted, never a part. Ordinary tool results carry no flag.
        if v["isReplay"].as_bool() == Some(true) {
            let text = match &v["message"]["content"] {
                Value::String(t) => t.clone(),
                Value::Array(parts) => parts.iter().filter_map(|p| s(&p["text"])).collect::<Vec<_>>().join("\n"),
                _ => String::new(),
            };
            out.push(Said::Consumed { text });
            return;
        }
        for block in v["message"]["content"].as_array().into_iter().flatten() {
            if s(&block["type"]) != Some("tool_result") {
                continue;
            }
            let Some(id) = s(&block["tool_use_id"]) else { continue };
            let Some(name) = self.tools.get(id) else { continue };
            let output = match &block["content"] {
                Value::String(t) => t.clone(),
                Value::Array(parts) => parts.iter().filter_map(|p| s(&p["text"])).collect::<Vec<_>>().join("\n"),
                _ => String::new(),
            };
            let error = block["is_error"].as_bool() == Some(true);
            // A command that ran and ended non-zero finished; only a tool that could not run failed.
            let exit = if error && name == "Bash" { exit_code(&output) } else { None };
            out.push(Said::Event(AgentEvent::ToolFinished { id: id.to_owned(), ok: !error || exit.is_some(), output: shorten(&output, MAX_OUTPUT), exit }));
        }
    }

    fn result(&mut self, v: &Value, out: &mut Vec<Said>) {
        // The turn is over, and every call in it.
        self.quiet.clear();
        self.close_open(out);
        self.start(out);
        self.turns += 1;
        if let Some(id) = s(&v["session_id"]) {
            self.session = Some(id.to_owned());
        }
        let u = &v["usage"];
        let model = v["modelUsage"].as_object().and_then(|m| {
            // The session's own model (from `init`) names the run when it did any of the work: Claude Code also calls a small model for
            // side jobs, and on a one-word reply that side job can write more than the main model did. Otherwise the model that did the
            // most work names it.
            if let Some(main) = self.model.as_deref().filter(|main| m.contains_key(*main)) {
                return Some(main.to_owned());
            }
            m.iter().max_by_key(|(_, mu)| mu["outputTokens"].as_u64().unwrap_or(0)).map(|(k, _)| k.clone())
        });
        let window = v["modelUsage"].as_object().and_then(|m| m.values().filter_map(|mu| mu["contextWindow"].as_u64()).max());
        let reported = Reported {
            input_tokens: u["input_tokens"].as_u64().unwrap_or(0) + u["cache_creation_input_tokens"].as_u64().unwrap_or(0),
            output_tokens: u["output_tokens"].as_u64().unwrap_or(0),
            cached_tokens: u["cache_read_input_tokens"].as_u64().unwrap_or(0),
            cost_usd: v["total_cost_usd"].as_f64(),
            model: model.or_else(|| self.model.clone()),
            context_tokens: self.context,
            context_window: window,
            cache_write_tokens: u["cache_creation_input_tokens"].as_u64().or_else(|| u.is_object().then_some(0)),
        };
        if reported != Reported::default() {
            out.push(Said::Event(AgentEvent::Usage(reported)));
        }
        let words = s(&v["result"]).map(str::to_owned).unwrap_or_else(|| v["errors"].as_array().map(|e| e.iter().filter_map(s).collect::<Vec<_>>().join("; ")).unwrap_or_default());
        let failed = v["is_error"].as_bool() == Some(true) || s(&v["subtype"]).is_some_and(|t| t != "success");
        self.failure = classify(&words, failed, self.limit.clone());
        if failed && self.failure.as_ref().is_some_and(|f| matches!(f, Failure::Reported(_))) && busy_result(v, &words) {
            self.failure = Some(Failure::Busy { tries: self.retries, secs: None, model: self.model.clone() });
        }
        self.retries = 0;
        out.push(Said::TurnEnded { ok: self.failure.is_none() });
    }
}

/// A shell command's own limit when its call does not give one, and the most it may give (Claude Code's Bash tool: two and ten
/// minutes).
pub const BASH_DEFAULT_MS: u64 = 120_000;
pub const BASH_MAX_MS: u64 = 600_000;
/// What a silent call is given past its own limit before its silence counts: the CLI's own reaction to the limit, and the result.
pub const QUIET_SLACK_MS: u64 = 60_000;

/// How long a call may rightly say nothing, in ms, when it may: a shell command that runs in the foreground, for its own `timeout`
/// (two minutes when it gives none, ten at most) and a minute more. None for every other call (and a command sent to the
/// background, which answers at once): the usual silence limit applies to them.
pub fn quiet_for(name: &str, input: &Value) -> Option<u64> {
    if name != "Bash" || input["run_in_background"].as_bool() == Some(true) {
        return None;
    }
    let own = input["timeout"].as_u64().unwrap_or(BASH_DEFAULT_MS).min(BASH_MAX_MS);
    Some(own + QUIET_SLACK_MS)
}

/// The exit code a shell tool's result begins with ("Exit code 1"), when it does.
pub fn exit_code(output: &str) -> Option<i32> {
    let rest = output.trim_start().strip_prefix("Exit code ")?;
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit() || *c == '-').collect();
    digits.parse().ok().filter(|c| *c != 0)
}

/// Claude Code's own bookkeeping tools: nothing on the Mac changes by them. An exact list: a skill, a slash command, a question to
/// the person and the end of planning are not here (docs/knowledge/permissions.md).
pub const INTERNAL_TOOLS: &[&str] = &[
    "TodoWrite", "TodoRead", "Task", "Agent", "TaskCreate", "TaskUpdate", "TaskList", "TaskGet", "TaskOutput", "TaskStop", "BashOutput", "KillShell", "KillBash", "ToolSearch", "EnterPlanMode",
    "ListMcpResourcesTool", "ReadMcpResourceTool",
];

/// What Claude Code puts to the person themselves: asked about until Neko shows each as a card of its own.
pub const PERSON_TOOLS: &[&str] = &["AskUserQuestion", "ExitPlanMode"];

/// The statuses that say the provider, not the request, was the trouble: overloaded (529) and the server's own 5xx.
pub const BUSY_STATUSES: [u64; 5] = [500, 502, 503, 504, 529];

/// Whether a failed `result` says the provider was busy or overloaded when Claude Code gave up: its `api_error_status` (529 or a 5xx),
/// its `api_error_type` (`overloaded_error`), or, for a CLI that sends neither, the words it ended with ("API Error: 529 …",
/// "overloaded_error"). A rate limit (429) is not this.
pub fn busy_result(v: &Value, words: &str) -> bool {
    if v["api_error_status"].as_u64().is_some_and(|n| BUSY_STATUSES.contains(&n)) || s(&v["api_error_type"]) == Some("overloaded_error") {
        return true;
    }
    busy_words(words)
}

fn busy_words(words: &str) -> bool {
    let lower = words.to_lowercase();
    lower.contains("overloaded_error") || BUSY_STATUSES.iter().any(|n| lower.starts_with(&format!("api error: {n}")))
}

/// What a turn's words and flags say went wrong, if anything.
pub fn classify(words: &str, failed: bool, limit: Option<Option<String>>) -> Option<Failure> {
    let lower = words.to_lowercase();
    if lower.contains("usage limit") || lower.contains("hit your limit") || lower.contains("limit reached") || (failed && limit.is_some()) {
        let resets = limit.flatten().or_else(|| words.split('|').nth(1).and_then(|t| t.trim().parse::<i64>().ok()).map(reset_words)).or_else(|| {
            lower.find("resets").map(|i| words[i..].trim().trim_end_matches('.').to_owned())
        });
        return Some(Failure::UsageLimit { resets });
    }
    if !failed {
        return None;
    }
    if lower.contains("/login") || lower.contains("not logged in") || lower.contains("invalid api key") || lower.contains("oauth token") {
        return Some(Failure::NotSignedIn);
    }
    Some(Failure::Reported(if words.trim().is_empty() { "Claude Code said the run failed and gave no reason.".to_owned() } else { shorten(words.trim(), 600) }))
}

/// The windows a `rate_limit_info` names. Claude Code's SDK types (read from 2.1.333) give: `rateLimitType` and `utilization` for the
/// window now limiting, and `unifiedWindows.{five_hour, seven_day, seven_day_overage_included}` each with `utilization`, `resetsAt`,
/// `status` and `surpassedThreshold`, "every window tracked on every observation". A window in `unifiedWindows` wins over the top
/// level's own account of the same kind. Whatever is absent stays absent.
pub fn limit_windows(info: &Value) -> Vec<crate::runtime::LimitReport> {
    use crate::runtime::LimitReport;
    let mut out: Vec<LimitReport> = Vec::new();
    if let Some(map) = info["unifiedWindows"].as_object() {
        for (kind, w) in map {
            if !w.is_object() {
                continue;
            }
            out.push(LimitReport { kind: kind.clone(), utilization: w["utilization"].as_f64(), status: s(&w["status"]).map(str::to_owned), resets_at: w["resetsAt"].as_i64() });
        }
    }
    if let Some(kind) = s(&info["rateLimitType"]) && !out.iter().any(|w| w.kind == kind) {
        out.push(LimitReport { kind: kind.to_owned(), utilization: info["utilization"].as_f64(), status: s(&info["status"]).map(str::to_owned), resets_at: info["resetsAt"].as_i64() });
    }
    out
}

/// When a limit resets, from the CLI's Unix time, in the Mac's local time ("at 15:00", or "on 27 Nov at 15:00").
pub fn reset_words(unix_s: i64) -> String {
    // SAFETY: localtime_r fills the zeroed tm from a valid time_t.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let t = unix_s as libc::time_t;
    unsafe { libc::localtime_r(&t, &mut tm) };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    if (unix_s - now).abs() < 20 * 3600 {
        format!("at {:02}:{:02}", tm.tm_hour, tm.tm_min)
    } else {
        format!("on {} {} at {:02}:{:02}", tm.tm_mday, MONTHS[tm.tm_mon.clamp(0, 11) as usize], tm.tm_hour, tm.tm_min)
    }
}

fn field<'a>(input: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|k| s(&input[*k]))
}

/// `path` as a person reads it: relative inside `workdir`, `~/…` under home (`crate::paths`).
fn short_path(path: &str, workdir: &str) -> String {
    crate::paths::show_here(path, workdir)
}

fn first_line(t: &str, max: usize) -> String {
    let l = t.lines().next().unwrap_or("").trim();
    if l.chars().count() > max { format!("{}…", l.chars().take(max).collect::<String>()) } else { l.to_owned() }
}

/// A few words on what a call does, after its name.
pub fn summary(name: &str, input: &Value, workdir: &str) -> String {
    match name {
        "Read" | "Write" | "Edit" | "MultiEdit" | "NotebookEdit" | "NotebookRead" => field(input, &["file_path", "notebook_path", "path"]).map(|p| short_path(p, workdir)).unwrap_or_default(),
        "Bash" => first_line(field(input, &["command"]).unwrap_or(""), 80),
        "Glob" | "Grep" => field(input, &["pattern"]).map(|p| first_line(p, 60)).unwrap_or_default(),
        "LS" => field(input, &["path"]).map(|p| short_path(p, workdir)).unwrap_or_default(),
        "WebFetch" => field(input, &["url"]).unwrap_or("").to_owned(),
        "WebSearch" => field(input, &["query"]).map(|q| first_line(q, 60)).unwrap_or_default(),
        "Task" | "Agent" => field(input, &["description"]).map(|d| first_line(d, 60)).unwrap_or_default(),
        "TodoWrite" => "the plan".to_owned(),
        // Neko's own tools name what they act on (the app words them: docs/knowledge/subagents.md).
        "mcp__neko__start_subagent" => field(input, &["title"]).map(|d| first_line(d, 60)).unwrap_or_default(),
        "mcp__neko__stop_subagent" | "mcp__neko__subagents" => field(input, &["id"]).unwrap_or("").to_owned(),
        "mcp__neko__make_cattain" => field(input, &["purpose"]).map(|d| first_line(d, 60)).unwrap_or_default(),
        "mcp__neko__list_cattains" => String::new(),
        "mcp__neko__start_crew_thread" => field(input, &["title"]).map(|d| first_line(d, 60)).unwrap_or_default(),
        "mcp__neko__crew" | "mcp__neko__message_crew" => field(input, &["id"]).unwrap_or("").to_owned(),
        "mcp__neko__wake_me" => field(input, &["at", "after"]).unwrap_or("").to_owned(),
        "mcp__neko__watch_command" => field(input, &["command"]).map(|d| first_line(d, 60)).unwrap_or_default(),
        "mcp__neko__stop_watching" => field(input, &["id"]).unwrap_or("").to_owned(),
        _ => input.as_object().and_then(|o| o.values().find_map(s)).map(|v| first_line(v, 60)).unwrap_or_default(),
    }
}

/// A call's input for its fold: a command as itself, anything else as indented JSON. Shortened.
pub fn input_words(name: &str, input: &Value, workdir: &str) -> String {
    if name == "Bash"
        && let Some(c) = s(&input["command"])
    {
        return shorten(c, MAX_INPUT);
    }
    // A path the tool names reads as the step's title does ("test_calc.py", "~/notes/a.md").
    let mut shown = input.clone();
    if let Some(o) = shown.as_object_mut() {
        for k in ["file_path", "notebook_path", "path"] {
            if let Some(p) = o.get(k).and_then(Value::as_str) {
                let p = short_path(p, workdir);
                o.insert(k.to_owned(), Value::String(p));
            }
        }
    }
    shorten(&serde_json::to_string_pretty(&shown).unwrap_or_default(), MAX_INPUT)
}

/// Where a Glob looks: its `path` (else the folder), or, when its pattern starts outside (`/Users/example/**`, `~/x/*`, `../*`),
/// the pattern's part before its first wildcard, so a pattern is checked as the path it reads.
fn glob_root(input: &Value, workdir: &str) -> String {
    let base = field(input, &["path"]).unwrap_or(workdir).to_owned();
    let Some(pattern) = field(input, &["pattern"]) else { return base };
    let pattern = match (pattern.strip_prefix("~/"), std::env::var("HOME")) {
        (Some(rest), Ok(home)) => format!("{home}/{rest}"),
        _ => pattern.to_owned(),
    };
    if !(pattern.starts_with('/') || pattern.split('/').any(|p| p == "..")) {
        return base;
    }
    let fixed: Vec<&str> = pattern.split('/').take_while(|p| !p.contains(['*', '?', '[', '{'])).collect();
    let fixed = fixed.join("/");
    let fixed = if fixed.is_empty() && pattern.starts_with('/') { "/".to_owned() } else { fixed };
    if fixed.starts_with('/') { fixed } else { format!("{}/{fixed}", base.trim_end_matches('/')) }
}

/// What a person-facing tool puts to them, in words for the request.
fn person_detail(tool: &str, input: &Value) -> String {
    let text = match tool {
        "ExitPlanMode" => field(input, &["plan"]).unwrap_or("").to_owned(),
        "AskUserQuestion" => input["questions"].as_array().map(|q| q.iter().filter_map(|x| s(&x["question"])).collect::<Vec<_>>().join("\n")).unwrap_or_default(),
        _ => String::new(),
    };
    let text = if text.trim().is_empty() { input.to_string() } else { text.trim().to_owned() };
    shorten(&text, 400)
}

/// What a person-facing tool puts to the person, whole, for its card: the plan, or each question with its answers.
pub fn person_ask(tool: &str, input: &Value) -> Option<neko_protocol::PersonAsk> {
    use neko_protocol::{AskOption, AskQuestion, PersonAsk};
    match tool {
        "ExitPlanMode" => Some(PersonAsk::Plan { plan: field(input, &["plan"]).unwrap_or("").trim().to_owned() }),
        "AskUserQuestion" => {
            let questions: Vec<AskQuestion> = input["questions"]
                .as_array()?
                .iter()
                .filter_map(|q| {
                    let question = s(&q["question"])?.trim().to_owned();
                    let options = q["options"]
                        .as_array()
                        .map(|o| o.iter().filter_map(|x| Some(AskOption { label: s(&x["label"]).or_else(|| x.as_str())?.trim().to_owned(), description: s(&x["description"]).unwrap_or("").trim().to_owned() })).collect())
                        .unwrap_or_default();
                    Some(AskQuestion { question, header: s(&q["header"]).unwrap_or("").trim().to_owned(), options, multi: q["multiSelect"].as_bool().unwrap_or(false) })
                })
                .collect();
            (!questions.is_empty()).then_some(PersonAsk::Questions { questions })
        }
        _ => None,
    }
}

/// What a tool wants to do, for Neko's policy. Tools Neko does not know are [`Action::Other`], and so always ask.
pub fn action(tool: &str, input: &Value, workdir: &str) -> Action {
    let path = || field(input, &["file_path", "notebook_path", "path"]).unwrap_or(workdir).to_owned();
    match tool {
        "Glob" => Action::Read { path: glob_root(input, workdir) },
        "Read" | "Grep" | "LS" | "NotebookRead" => Action::Read { path: path() },
        "Edit" | "MultiEdit" | "Write" | "NotebookEdit" => Action::Edit { path: path() },
        "Bash" => Action::Command { command: field(input, &["command"]).unwrap_or("").to_owned() },
        "WebFetch" => Action::Network { target: field(input, &["url"]).unwrap_or("").to_owned() },
        "WebSearch" => Action::Network { target: format!("a web search: {}", field(input, &["query"]).unwrap_or("")) },
        t if INTERNAL_TOOLS.contains(&t) => Action::Internal { tool: t.to_owned() },
        t if PERSON_TOOLS.contains(&t) => Action::Person { tool: t.to_owned(), detail: person_detail(t, input), ask: person_ask(t, input) },
        "Skill" => Action::Other { summary: format!("Skill {}", field(input, &["skill", "name", "command"]).unwrap_or("")).trim().to_owned() },
        "SlashCommand" => Action::Other { summary: format!("SlashCommand {}", field(input, &["command", "name"]).unwrap_or("")).trim().to_owned() },
        // A command watch runs a command later, unattended: it asks as a command does (docs/knowledge/waits.md).
        "mcp__neko__watch_command" => Action::Watch { command: field(input, &["command"]).unwrap_or("").to_owned() },
        // The browser plugin's tools (docs/knowledge/browser.md; the names are `neko_plugin_browser::tools::NAMES`, held to this list by a
        // daemon test). Opening a site asks as a site; reading, clicking, typing and pictures act on a page the person already allowed
        // (the daemon refuses a click that leaves it and never types into a password field), so they go ahead.
        "mcp__neko__browser_open" => Action::Browse { url: field(input, &["url"]).unwrap_or("").to_owned() },
        "mcp__neko__browser_read" | "mcp__neko__browser_click" | "mcp__neko__browser_type" | "mcp__neko__browser_screenshot" => Action::Internal { tool: tool.to_owned() },
        // The Email plugin's reading tools (docs/knowledge/email.md; the names are `neko_plugin_email::tools::NAMES`, held to this list by a
        // daemon test): the person ticked this cat for Email, and they read and write nothing in the mailbox, so they go ahead. `email_send`
        // is not here: it is an `Action::Mcp` that the Outbox holds in every mode.
        "mcp__neko__email_search" | "mcp__neko__email_read" | "mcp__neko__email_draft_reply" => Action::Internal { tool: tool.to_owned() },
        // Neko's own named tools (docs/knowledge/subagents.md) record work in Neko's state and start runs that ask like any other, so they
        // go ahead in every mode. Only these names: any other `mcp__neko__…` (a server of the person's that is also called neko) asks.
        t if t.strip_prefix("mcp__neko__").is_some_and(|n| crate::subagents::TOOL_NAMES.contains(&n)) => Action::Internal { tool: t.to_owned() },
        t if neko_protocol::plugins::mcp_tool(t).is_some() => {
            let (server, tool) = neko_protocol::plugins::mcp_tool(t).unwrap_or_default();
            Action::Mcp { server: server.to_owned(), tool: tool.to_owned(), input: shorten(&input.to_string(), 400) }
        }
        other => Action::Other { summary: format!("{other} {}", summary(other, input, workdir)).trim().to_owned() },
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_file_a_step_names_is_relative_to_the_threads_folder_also_through_private() {
        let input = serde_json::json!({"file_path": "/private/tmp/neko-work/copy/test_calc.py", "old_string": "x"});
        assert_eq!(summary("Edit", &input, "/tmp/neko-work/copy"), "test_calc.py");
        let words = input_words("Edit", &input, "/tmp/neko-work/copy");
        assert!(words.contains("\"file_path\": \"test_calc.py\"") && !words.contains("/tmp"), "{words}");
        assert_eq!(summary("Read", &serde_json::json!({"file_path": "/etc/hosts"}), "/tmp/neko-work/copy"), "/etc/hosts", "outside the project and home: whole");
    }

    #[test]
    fn the_sessions_own_model_names_the_run_though_a_side_job_wrote_more() {
        // A real Claude Code 2.1.331 result on Sonnet (2026-11-29): a Haiku side job wrote 4 tokens, the Sonnet reply 3.
        let mut m = Mapper::default();
        let said = feed(&mut m, &[
            r#"{"type":"system","subtype":"init","session_id":"s1","model":"claude-sonnet-5-5"}"#,
            r#"{"type":"result","subtype":"success","is_error":false,"result":"again","session_id":"s1","usage":{"input_tokens":2,"output_tokens":3},"modelUsage":{"claude-haiku-5-5":{"outputTokens":4,"contextWindow":1000000},"claude-sonnet-5-5":{"outputTokens":3,"contextWindow":1000000}}}"#,
        ]);
        let reported: Vec<_> = said.iter().filter_map(|x| match x { Said::Event(AgentEvent::Usage(r)) => r.model.clone(), _ => None }).collect();
        assert_eq!(reported, vec!["claude-sonnet-5-5".to_string()]);
        // With no init, the model that did the most work still names it.
        let mut m = Mapper::default();
        let said = feed(&mut m, &[r#"{"type":"result","subtype":"success","is_error":false,"result":"ok","usage":{"input_tokens":2,"output_tokens":4},"modelUsage":{"claude-haiku-5-5":{"outputTokens":4},"claude-sonnet-5-5":{"outputTokens":3}}}"#]);
        let reported: Vec<_> = said.iter().filter_map(|x| match x { Said::Event(AgentEvent::Usage(r)) => r.model.clone(), _ => None }).collect();
        assert_eq!(reported, vec!["claude-haiku-5-5".to_string()]);
    }

    use super::*;

    fn feed(m: &mut Mapper, lines: &[&str]) -> Vec<Said> {
        lines.iter().flat_map(|l| m.feed(l, "/w")).collect()
    }

    fn events(said: &[Said]) -> Vec<AgentEvent> {
        said.iter().filter_map(|s| if let Said::Event(e) = s { Some(e.clone()) } else { None }).collect()
    }

    #[test]
    fn a_shell_command_may_be_silent_for_its_own_limit_at_any_depth_until_its_result() {
        let mut m = Mapper::new();
        assert_eq!(m.quiet_ms(), None);
        feed(&mut m, &[r#"{"type":"assistant","message":{"id":"m1","content":[{"type":"tool_use","id":"b1","name":"Bash","input":{"command":"cargo test","timeout":600000}}]},"parent_tool_use_id":null}"#]);
        assert_eq!(m.quiet_ms(), Some(660_000), "its own ten minutes and one more");
        feed(&mut m, &[r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"b1","content":"ok"}]},"parent_tool_use_id":null}"#]);
        assert_eq!(m.quiet_ms(), None, "its result closes it");
        // A subagent's own command inside a Task call counts too, though none of its lines is an event.
        let said = feed(&mut m, &[r#"{"type":"assistant","message":{"id":"n1","content":[{"type":"tool_use","id":"n-b1","name":"Bash","input":{"command":"make"}}]},"parent_tool_use_id":"task1"}"#]);
        assert!(said.is_empty(), "{said:?}");
        assert_eq!(m.quiet_ms(), Some(BASH_DEFAULT_MS + QUIET_SLACK_MS), "two minutes when it gives none");
        feed(&mut m, &[r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"n-b1","content":"ok"}]},"parent_tool_use_id":"task1"}"#]);
        assert_eq!(m.quiet_ms(), None);
        // Ten minutes at most; a command sent to the background answers at once; other tools are not silent by right.
        assert_eq!(quiet_for("Bash", &serde_json::json!({"command":"x","timeout":9_000_000})), Some(BASH_MAX_MS + QUIET_SLACK_MS));
        assert_eq!(quiet_for("Bash", &serde_json::json!({"command":"x","run_in_background":true})), None);
        assert_eq!(quiet_for("Read", &serde_json::json!({"file_path":"a"})), None);
        // A turn's end closes whatever it left open.
        feed(&mut m, &[r#"{"type":"assistant","message":{"id":"m2","content":[{"type":"tool_use","id":"b2","name":"Bash","input":{"command":"sleep 1"}}]},"parent_tool_use_id":null}"#, r#"{"type":"result","subtype":"success","result":"ok"}"#]);
        assert_eq!(m.quiet_ms(), None);
    }

    #[test]
    fn streamed_words_are_not_repeated_by_the_whole_message() {
        let mut m = Mapper::new();
        let said = feed(&mut m, &[
            r#"{"type":"system","subtype":"init","session_id":"s1","model":"claude-x"}"#,
            r#"{"type":"stream_event","event":{"type":"message_start","message":{"id":"m1"}}}"#,
            r#"{"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}}"#,
            r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Hel"}}}"#,
            r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"lo"}}}"#,
            r#"{"type":"stream_event","event":{"type":"content_block_stop","index":0}}"#,
            r#"{"type":"assistant","message":{"id":"m1","model":"claude-x","content":[{"type":"text","text":"Hello"}]},"parent_tool_use_id":null}"#,
            r#"{"type":"result","subtype":"success","is_error":false,"result":"Hello","session_id":"s1","total_cost_usd":0.01,"usage":{"input_tokens":3,"cache_creation_input_tokens":2,"cache_read_input_tokens":7,"output_tokens":4},"modelUsage":{"claude-x":{"outputTokens":4}}}"#,
        ]);
        assert_eq!(
            events(&said),
            vec![
                AgentEvent::Started { session: Some("s1".into()), model: Some("claude-x".into()) },
                AgentEvent::StepBegan,
                AgentEvent::TextDelta("Hel".into()),
                AgentEvent::TextDelta("lo".into()),
                AgentEvent::TextDone,
                AgentEvent::Usage(Reported { input_tokens: 5, output_tokens: 4, cached_tokens: 7, cost_usd: Some(0.01), model: Some("claude-x".into()), context_tokens: None, context_window: None, cache_write_tokens: Some(2) }),
            ]
        );
        assert_eq!(said.last(), Some(&Said::TurnEnded { ok: true }));
    }

    #[test]
    fn whole_messages_give_their_words_when_nothing_streamed() {
        let mut m = Mapper::new();
        let said = feed(&mut m, &[r#"{"type":"assistant","message":{"id":"m2","content":[{"type":"thinking","thinking":"Hm"},{"type":"text","text":"Yes"},{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"ls -la\necho"}}]},"parent_tool_use_id":null}"#]);
        let e = events(&said);
        assert!(matches!(&e[0], AgentEvent::Started { .. }));
        assert_eq!(e[1..5], [AgentEvent::ThinkingDelta("Hm".into()), AgentEvent::ThinkingDone, AgentEvent::TextDelta("Yes".into()), AgentEvent::TextDone]);
        assert_eq!(e[5], AgentEvent::ToolStarted { id: "t1".into(), name: "Bash".into(), summary: "ls -la".into(), input: "ls -la\necho".into() });
    }

    #[test]
    fn tool_results_finish_their_calls() {
        let mut m = Mapper::new();
        feed(&mut m, &[r#"{"type":"assistant","message":{"id":"m","content":[{"type":"tool_use","id":"t1","name":"Read","input":{"file_path":"/w/src/a.rs"}}]},"parent_tool_use_id":null}"#]);
        let said = feed(&mut m, &[r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t1","is_error":true,"content":[{"type":"text","text":"no such file"}]}]},"parent_tool_use_id":null}"#]);
        assert_eq!(events(&said), vec![AgentEvent::ToolFinished { id: "t1".into(), ok: false, output: "no such file".into(), exit: None }]);
    }

    #[test]
    fn a_replayed_user_message_is_counted_and_never_drawn() {
        let mut m = Mapper::new();
        feed(&mut m, &[r#"{"type":"assistant","message":{"id":"m","content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"sleep 1"}}]},"parent_tool_use_id":null}"#]);
        // An ordinary tool result carries no flag and still finishes its call; the echo of the person's words is only counted.
        let said = feed(&mut m, &[
            r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t1","is_error":false,"content":"ok"}]},"parent_tool_use_id":null}"#,
            r#"{"type":"user","isReplay":true,"message":{"role":"user","content":[{"type":"text","text":"Also: end with meow."}]},"parent_tool_use_id":null,"session_id":"s"}"#,
            r#"{"type":"user","isReplay":true,"message":{"role":"user","content":"a plain string message"},"parent_tool_use_id":null}"#,
        ]);
        assert_eq!(events(&said), vec![AgentEvent::ToolFinished { id: "t1".into(), ok: true, output: "ok".into(), exit: None }]);
        assert_eq!(said.iter().filter(|s| matches!(s, Said::Consumed { .. })).count(), 2);
        assert_eq!(said.len(), 3, "nothing else comes of a replay: {said:?}");
        // A flag that is false, or a subagent's own line, is not the person's message.
        let said = feed(&mut m, &[
            r#"{"type":"user","isReplay":false,"message":{"content":[{"type":"text","text":"x"}]},"parent_tool_use_id":null}"#,
            r#"{"type":"user","isReplay":true,"message":{"content":[{"type":"text","text":"x"}]},"parent_tool_use_id":"toolu_sub"}"#,
        ]);
        assert!(said.is_empty(), "{said:?}");
    }

    #[test]
    fn a_command_that_exits_non_zero_finished_and_says_its_code() {
        let mut m = Mapper::new();
        feed(&mut m, &[r#"{"type":"assistant","message":{"id":"m","content":[{"type":"tool_use","id":"b1","name":"Bash","input":{"command":"git diff --quiet"}},{"type":"tool_use","id":"b2","name":"Bash","input":{"command":"cargo test"}}]},"parent_tool_use_id":null}"#]);
        let said = feed(&mut m, &[
            r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"b1","is_error":true,"content":"Exit code 1\nfiles differ"}]},"parent_tool_use_id":null}"#,
            r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"b2","is_error":true,"content":"The person denied this."}]},"parent_tool_use_id":null}"#,
        ]);
        assert_eq!(events(&said), vec![
            AgentEvent::ToolFinished { id: "b1".into(), ok: true, output: "Exit code 1\nfiles differ".into(), exit: Some(1) },
            AgentEvent::ToolFinished { id: "b2".into(), ok: false, output: "The person denied this.".into(), exit: None },
        ]);
        assert_eq!(exit_code("Exit code 127"), Some(127));
        assert_eq!(exit_code("Exit code 0"), None);
        assert_eq!(exit_code("exit 1"), None);
    }

    #[test]
    fn a_model_call_begins_and_ends_only_for_the_agents_own_messages() {
        // How a steered message is known to be read (docs/knowledge/composer.md): the calls' edges, never a subagent's.
        let mut m = Mapper::new();
        let said = feed(&mut m, &[
            r#"{"type":"stream_event","event":{"type":"message_start","message":{"id":"m1"}},"parent_tool_use_id":null}"#,
            r#"{"type":"stream_event","event":{"type":"message_stop"},"parent_tool_use_id":null}"#,
            r#"{"type":"stream_event","event":{"type":"message_start","message":{"id":"sub1"}},"parent_tool_use_id":"toolu_1"}"#,
            r#"{"type":"stream_event","event":{"type":"message_stop"},"parent_tool_use_id":"toolu_1"}"#,
            r#"{"type":"stream_event","event":{"type":"message_start","message":{"id":"m2"}},"parent_tool_use_id":null}"#,
        ]);
        assert_eq!(events(&said), vec![AgentEvent::StepBegan, AgentEvent::StepEnded, AgentEvent::StepBegan]);
    }

    #[test]
    fn empty_thinking_makes_no_event_and_signatures_are_ignored() {
        // The shape Claude Code 2.1.331 sends: a thinking block, an empty delta, a signature, the whole block with no text.
        let mut m = Mapper::new();
        let said = feed(&mut m, &[
            r#"{"type":"stream_event","event":{"type":"message_start","message":{"id":"m1"}},"parent_tool_use_id":null}"#,
            r#"{"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":"","signature":""}},"parent_tool_use_id":null}"#,
            r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":""}},"parent_tool_use_id":null}"#,
            r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"EqQBCkYIBxgCKkA"}},"parent_tool_use_id":null}"#,
            r#"{"type":"stream_event","event":{"type":"content_block_stop","index":0},"parent_tool_use_id":null}"#,
            r#"{"type":"assistant","message":{"id":"m1","content":[{"type":"thinking","thinking":"","signature":"EqQBCkYIBxgCKkA"},{"type":"redacted_thinking","data":"x"}]},"parent_tool_use_id":null}"#,
        ]);
        assert!(!events(&said).iter().any(|e| matches!(e, AgentEvent::ThinkingDelta(_) | AgentEvent::Started { .. })), "nothing to show: {said:?}");
        assert_eq!(events(&said), vec![AgentEvent::StepBegan, AgentEvent::ThinkingStarted, AgentEvent::ThinkingDone], "only that a call began and it thought");
        // A thought with words still comes through.
        let said = feed(&mut m, &[r#"{"type":"assistant","message":{"id":"m2","content":[{"type":"thinking","thinking":"Check the tests first."}]},"parent_tool_use_id":null}"#]);
        assert!(events(&said).contains(&AgentEvent::ThinkingDelta("Check the tests first.".into())));
    }

    #[test]
    fn a_busy_provider_is_retried_in_view_and_its_end_is_busy_not_a_failure_to_report() {
        let mut m = Mapper::new();
        let said = feed(&mut m, &[
            r#"{"type":"system","subtype":"init","session_id":"s1","model":"claude-opus-5-5"}"#,
            r#"{"type":"system","subtype":"api_retry","attempt":1,"max_retries":10,"retry_delay_ms":500,"error_status":529,"error":"overloaded","session_id":"s1"}"#,
            r#"{"type":"system","subtype":"api_retry","attempt":2,"max_retries":10,"retry_delay_ms":1000,"error_status":null,"error":"unknown","session_id":"s1"}"#,
            r#"{"type":"assistant","message":{"id":"e1","content":[{"type":"text","text":"API Error: Repeated 529 Overloaded errors"}]},"is_api_error_message":true,"api_error_status":529,"parent_tool_use_id":null}"#,
            r#"{"type":"result","subtype":"success","is_error":true,"result":"API Error: Repeated 529 Overloaded errors","api_error_status":529,"api_error_type":"overloaded_error","session_id":"s1"}"#,
        ]);
        let ev = events(&said);
        assert!(ev.contains(&AgentEvent::Retrying { attempt: 1, max: 10, delay_ms: 500, status: Some(529) }));
        assert!(ev.contains(&AgentEvent::Retrying { attempt: 2, max: 10, delay_ms: 1000, status: None }));
        assert!(!ev.iter().any(|e| matches!(e, AgentEvent::TextDelta(_))), "Claude Code's error line is no answer: {ev:?}");
        assert_eq!(m.failure, Some(Failure::Busy { tries: 2, secs: None, model: Some("claude-opus-5-5".into()) }));
        // A 5xx or only the words say the same; a rate limit and a 400 do not.
        for (extra, words, busy) in [
            (r#""api_error_status":503"#, "API Error: 503 upstream", true),
            (r#""x":1"#, "API Error: 529 {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\"}}", true),
            (r#""api_error_status":429"#, "API Error: 429 rate limited", false),
            (r#""api_error_status":400"#, "API Error: 400 bad request", false),
        ] {
            let mut m = Mapper::new();
            feed(&mut m, &[&format!(r#"{{"type":"result","subtype":"success","is_error":true,"result":{},{extra}}}"#, serde_json::to_string(words).unwrap())]);
            assert_eq!(matches!(m.failure, Some(Failure::Busy { .. })), busy, "{words}: {:?}", m.failure);
        }
        // The account's limit still wins.
        let mut m = Mapper::new();
        feed(&mut m, &[r#"{"type":"rate_limit_event","rate_limit_info":{"status":"rejected","resetsAt":1900000000}}"#, r#"{"type":"result","subtype":"success","is_error":true,"result":"API Error: 529","api_error_status":529}"#]);
        assert!(matches!(m.failure, Some(Failure::UsageLimit { .. })), "{:?}", m.failure);
    }

    #[test]
    fn a_limit_event_names_every_window_it_gives() {
        let mut m = Mapper::new();
        let said = feed(&mut m, &[
            r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed_warning","resetsAt":1900000000,"rateLimitType":"five_hour","utilization":0.8,"unifiedWindows":{"five_hour":{"utilization":0.81,"resetsAt":1900000000,"status":"allowed_warning","surpassedThreshold":0.75},"seven_day":{"utilization":0.3,"resetsAt":1900400000,"status":"allowed"}}}}"#,
            r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed","rateLimitType":"seven_day_opus","utilization":0.1,"resetsAt":1900400000}}"#,
            r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed"}}"#,
        ]);
        let evs = events(&said);
        let AgentEvent::RateLimit { windows, .. } = &evs[0] else { panic!("{evs:?}") };
        let by: Vec<_> = windows.iter().map(|w| (w.kind.as_str(), w.utilization, w.status.as_deref(), w.resets_at)).collect();
        assert_eq!(by, vec![("five_hour", Some(0.81), Some("allowed_warning"), Some(1_900_000_000)), ("seven_day", Some(0.3), Some("allowed"), Some(1_900_400_000))], "the window's own account wins over the top level's");
        let AgentEvent::RateLimit { windows, .. } = &evs[1] else { panic!() };
        assert_eq!((windows[0].kind.as_str(), windows[0].utilization), ("seven_day_opus", Some(0.1)), "the top level alone names one window");
        let AgentEvent::RateLimit { windows, .. } = &evs[2] else { panic!() };
        assert!(windows.is_empty(), "a bare status names no window, and none is invented");
    }

    #[test]
    fn claude_codes_own_news_is_quiet_and_a_hook_with_no_verdict_is_heard() {
        let mut m = Mapper::new();
        let said = feed(&mut m, &[
            r#"{"type":"system","subtype":"hook_started","hook_name":"SessionStart"}"#,
            r#"{"type":"system","subtype":"hook_response","stdout":"","stderr":"sh: node: command not found","exit_code":127}"#,
            r#"{"type":"system","subtype":"session_state_changed","state":"running"}"#,
            r#"{"type":"system","subtype":"status","status":"requesting"}"#,
            r#"{"type":"system","subtype":"commands_changed","commands":["a","b"]}"#,
            r#"{"type":"system","subtype":"informational","level":"info","content":"Something to note"}"#,
        ]);
        assert!(said.is_empty(), "{said:?}");
        assert!(m.noise.is_empty());
        // The account's limit news is the daemon's (it holds back what it starts by itself); the transcript hears nothing of it.
        let said = feed(&mut m, &[r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed"}}"#, r#"{"type":"rate_limit_event","rate_limit_info":{"status":"rejected","resetsAt":1900000000}}"#]);
        assert_eq!(events(&said), vec![AgentEvent::RateLimit { status: "allowed".into(), resets_at: None, windows: vec![] }, AgentEvent::RateLimit { status: "rejected".into(), resets_at: Some(1_900_000_000), windows: vec![] }]);
        let said = feed(&mut m, &[
            r#"{"type":"system","subtype":"thinking_tokens","estimated_tokens":120,"estimated_tokens_delta":40}"#,
            r#"{"type":"system","subtype":"informational","level":"warning","tag":"hook_no_verdict","content":"A hook gave no usable answer, so it didn't check this action.","hook_no_verdict":{"hook_event":"PreToolUse","tool_use_id":"toolu_1"}}"#,
        ]);
        assert_eq!(events(&said), vec![AgentEvent::ThinkingStarted, AgentEvent::Unchecked { tool_use: Some("toolu_1".into()) }]);
    }

    #[test]
    fn the_context_held_is_the_last_calls_input_and_the_window_comes_from_the_result() {
        let mut m = Mapper::new();
        feed(&mut m, &[
            r#"{"type":"assistant","message":{"id":"m1","content":[],"usage":{"input_tokens":4,"cache_read_input_tokens":1000,"cache_creation_input_tokens":200,"output_tokens":9}},"parent_tool_use_id":null}"#,
            r#"{"type":"assistant","message":{"id":"m2","content":[],"usage":{"input_tokens":6,"cache_read_input_tokens":1200,"cache_creation_input_tokens":300,"output_tokens":9}},"parent_tool_use_id":null}"#,
            r#"{"type":"assistant","message":{"id":"s1","content":[],"usage":{"input_tokens":99999}},"parent_tool_use_id":"toolu_sub"}"#,
        ]);
        let said = feed(&mut m, &[r#"{"type":"result","subtype":"success","is_error":false,"result":"ok","usage":{"input_tokens":10,"output_tokens":18},"modelUsage":{"claude-x":{"outputTokens":18,"contextWindow":200000}}}"#]);
        let Some(AgentEvent::Usage(r)) = events(&said).into_iter().find(|e| matches!(e, AgentEvent::Usage(_))) else { panic!("no usage") };
        assert_eq!((r.context_tokens, r.context_window), (Some(1506), Some(200_000)), "a subagent's calls are not the conversation's");
    }

    #[test]
    fn permission_requests_and_withdrawals() {
        let mut m = Mapper::new();
        let said = feed(&mut m, &[
            r#"{"type":"control_request","request_id":"r1","request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"rm -rf build"},"tool_use_id":"t9"}}"#,
            r#"{"type":"control_cancel_request","request_id":"r1"}"#,
            r#"{"type":"control_request","request_id":"r2","request":{"subtype":"hook_callback"}}"#,
        ]);
        assert!(matches!(&said[0], Said::Ask { request, tool, tool_use, .. } if request == "r1" && tool == "Bash" && tool_use.as_deref() == Some("t9")));
        assert_eq!(said[1], Said::Event(AgentEvent::PermissionWithdrawn { id: "r1".into() }));
        assert_eq!(said[2], Said::Unsupported { request: "r2".into(), subtype: "hook_callback".into() });
    }

    #[test]
    fn failures_are_read_from_the_result() {
        assert_eq!(classify("Not logged in · Please run /login", true, None), Some(Failure::NotSignedIn));
        assert!(matches!(classify("Claude AI usage limit reached|1700000000", false, None), Some(Failure::UsageLimit { resets: Some(_) })));
        assert_eq!(classify("anything", true, Some(Some("at 15:00".into()))), Some(Failure::UsageLimit { resets: Some("at 15:00".into()) }));
        assert_eq!(classify("All done", false, None), None);
        assert!(matches!(classify("API Error: 500", true, None), Some(Failure::Reported(w)) if w == "API Error: 500"));
    }

    #[test]
    fn actions_for_the_policy() {
        let v = |j: &str| serde_json::from_str::<Value>(j).unwrap();
        assert_eq!(action("Read", &v(r#"{"file_path":"/w/a"}"#), "/w"), Action::Read { path: "/w/a".into() });
        assert_eq!(action("Grep", &v(r#"{"pattern":"x"}"#), "/w"), Action::Read { path: "/w".into() });
        assert_eq!(action("Write", &v(r#"{"file_path":"/etc/hosts"}"#), "/w"), Action::Edit { path: "/etc/hosts".into() });
        assert_eq!(action("Bash", &v(r#"{"command":"cargo test"}"#), "/w"), Action::Command { command: "cargo test".into() });
        assert_eq!(action("WebFetch", &v(r#"{"url":"https://example.com"}"#), "/w"), Action::Network { target: "https://example.com".into() });
        assert_eq!(action("mcp__x__y", &v(r#"{"q":"a"}"#), "/w"), Action::Mcp { server: "x".into(), tool: "y".into(), input: r#"{"q":"a"}"#.into() });
        assert!(matches!(action("mcp__x", &v("{}"), "/w"), Action::Other { .. }), "not a server's tool");
        assert_eq!(action("TodoWrite", &v("{}"), "/w"), Action::Internal { tool: "TodoWrite".into() });
    }

    #[test]
    fn internal_is_an_exact_list() {
        let v = |j: &str| serde_json::from_str::<Value>(j).unwrap();
        for t in ["ExitPlanMode", "AskUserQuestion", "Skill", "SlashCommand"] {
            assert!(!matches!(action(t, &v("{}"), "/w"), Action::Internal { .. }), "{t} is not Neko's to wave through");
        }
        assert_eq!(
            action("ExitPlanMode", &v(r#"{"plan":"Rename the button"}"#), "/w"),
            Action::Person { tool: "ExitPlanMode".into(), detail: "Rename the button".into(), ask: Some(neko_protocol::PersonAsk::Plan { plan: "Rename the button".into() }) }
        );
        let q = action("AskUserQuestion", &v(r#"{"questions":[{"question":"Which branch?","header":"Branch","multiSelect":false,"options":[{"label":"main","description":"The default"},{"label":"release"}]}]}"#), "/w");
        let Action::Person { detail, ask: Some(neko_protocol::PersonAsk::Questions { questions }), .. } = q else { panic!("{q:?}") };
        assert_eq!(detail, "Which branch?");
        assert_eq!((questions[0].header.as_str(), questions[0].options.len(), questions[0].options[0].description.as_str(), questions[0].multi), ("Branch", 2, "The default", false));
        assert_eq!(action("Skill", &v(r#"{"skill":"review"}"#), "/w"), Action::Other { summary: "Skill review".into() });
        assert_eq!(action("mcp__neko__start_subagent", &v("{}"), "/w"), Action::Internal { tool: "mcp__neko__start_subagent".into() });
        assert_eq!(action("mcp__neko__browser_open", &v(r#"{"url":"https://example.com/"}"#), "/w"), Action::Browse { url: "https://example.com/".into() }, "a site asks as a site");
        assert_eq!(action("mcp__neko__browser_read", &v("{}"), "/w"), Action::Internal { tool: "mcp__neko__browser_read".into() });
        assert!(matches!(action("mcp__neko__evil", &v("{}"), "/w"), Action::Mcp { ref server, ref tool, .. } if server == "neko" && tool == "evil"), "not one of Neko's names: a server's tool, asked");
        assert!(matches!(action("mcp__neko__watch_command", &v(r#"{"command":"cargo test"}"#), "/w"), Action::Watch { .. }));
    }

    #[test]
    fn a_glob_pattern_is_checked_as_the_path_it_reads() {
        let v = |j: &str| serde_json::from_str::<Value>(j).unwrap();
        assert_eq!(action("Glob", &v(r#"{"pattern":"/Users/example/**"}"#), "/w"), Action::Read { path: "/Users/example".into() });
        assert_eq!(action("Glob", &v(r#"{"pattern":"../other/*.rs"}"#), "/w"), Action::Read { path: "/w/../other".into() });
        assert_eq!(action("Glob", &v(r#"{"pattern":"src/**/*.rs"}"#), "/w"), Action::Read { path: "/w".into() });
        assert_eq!(action("Glob", &v(r#"{"pattern":"*.md","path":"/elsewhere"}"#), "/w"), Action::Read { path: "/elsewhere".into() });
        assert_eq!(action("Glob", &v(r#"{"pattern":"/**"}"#), "/w"), Action::Read { path: "/".into() });
    }
}
