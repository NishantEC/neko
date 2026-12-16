//! Gemini CLI's Agent Client Protocol, line by line, into Neko's events (docs/knowledge/gemini.md).
//!
//! `gemini --acp` speaks JSON-RPC 2.0 as one JSON object per line on stdio: the protocol editors such as Zed use to drive an agent. The shapes
//! were read from the installed CLI's own bundled source (0.67.0, Apache-2.0, treated as data) and the public protocol's names; no code or
//! text of the google-gemini/gemini-cli project was copied. Pure: a [`Mapper`] is fed one stdout line at a time and says what it means, and
//! which lines Neko must write back. No I/O; the one clock read is the reset time of a quota error.
//!
//! The run's conversation, in order:
//!
//! 1. `initialize` (protocol version, client info);
//! 2. `session/new {cwd, mcpServers}` or `session/load {sessionId, cwd, mcpServers}`: the answer names the session and the model;
//! 3. after a load, one `session/set_mode` as a barrier: `session/load` streams the old conversation back as `session/update`
//!    notifications, which are not this run's and are dropped until the barrier's answer comes;
//! 4. `session/prompt {sessionId, prompt: [content blocks]}`: the answer ends the turn (`stopReason`, `usage`);
//! 5. notifications: `session/update` (`agent_message_chunk`, `agent_thought_chunk`, `tool_call`, `tool_call_update`, `usage_update`);
//! 6. requests the agent makes of Neko and waits on: `session/request_permission` (options `proceed_once`, `cancel`, ...).
//!
//! There is no steer (a second prompt aborts the first one) and no limit snapshot: quota arrives only as an error.

use std::collections::{HashMap, HashSet};

use serde_json::{Value, json};

use crate::claude::stream as claude;
use crate::runtime::{Action, AgentEvent, Failure, LimitReport, Outcome, Reported, shorten};

/// What one line means.
#[derive(Clone, Debug, PartialEq)]
pub enum Said {
    Event(AgentEvent),
    /// A line Neko writes to Gemini now (the next request of the start-up, or the answer to a request that cannot be asked of the person).
    Write(Value),
    /// A request to answer later, with the person's decision (or the policy's).
    Ask(Ask),
    /// The turn ended (whatever its result): the run is over once the process has been told so.
    TurnEnded,
}

/// A `session/request_permission` waiting for the person's answer.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    /// The JSON-RPC id, to answer with.
    pub rpc_id: Value,
    /// The id Neko's events use: the JSON-RPC id as text.
    pub key: String,
    pub tool: String,
    pub action: Action,
    pub tool_use: Option<String>,
    /// The option that allows this once, and the one that refuses.
    pub allow: String,
    pub deny: String,
}

/// What a run is to ask of Gemini, set once.
#[derive(Clone, Debug, Default)]
pub struct Plan {
    /// `session/new` or `session/load` parameters, without the session id: `{cwd, mcpServers}`.
    pub session_params: Value,
    /// Load this session (`session/load`), else start one.
    pub resume: Option<String>,
    /// The prompt's content blocks.
    pub prompt: Vec<Value>,
    /// The person's words, as the agent will have read them (for the `Consumed` event).
    pub words: String,
    pub workdir: String,
    /// A `/plan` run or a kitten that may only look: whatever would change something is refused here, before the person is asked.
    pub read_only: bool,
    /// The approval mode to set after a load (the barrier). None: the one the CLI says it is in.
    pub mode: Option<String>,
}

const INIT: u64 = 1;
const SESSION: u64 = 2;
const BARRIER: u64 = 3;
const PROMPT: u64 = 4;

/// The longest tool output kept for the fold.
const MAX_OUTPUT: usize = claude::MAX_OUTPUT;

/// The text Gemini puts in a chunk when its approval mode changes: not the agent's words.
const MODE_UPDATE: &str = "[MODE_UPDATE]";

#[derive(Default)]
pub struct Mapper {
    plan: Plan,
    pub session: Option<String>,
    /// The failure the turn ended with, when it did.
    pub failure: Option<Failure>,
    /// The turn ended as the person's cancel.
    pub interrupted: bool,
    /// How many turns ended well.
    pub turns: u32,
    /// Lines that were not JSON, shortened.
    pub noise: Vec<String>,
    model: Option<String>,
    text_open: bool,
    think_open: bool,
    /// Tool calls told, by id; the ones finished.
    seen: HashSet<String>,
    finished: HashSet<String>,
    /// Shell commands that are open: they may rightly be silent (a test run).
    open_commands: HashSet<String>,
    /// The `session/load` replay is being sent: its updates are not this run's.
    replaying: bool,
    /// The model call's context (`usage_update`): tokens used and the window.
    context: Option<u64>,
    window: Option<u64>,
    /// Where each tool call said its path is, for the permission request that names only the call.
    paths: HashMap<String, String>,
}

fn s(v: &Value) -> Option<&str> {
    v.as_str()
}

/// A JSON-RPC request.
pub fn request(id: u64, method: &str, params: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
}

/// A JSON-RPC notification.
pub fn notification(method: &str, params: Value) -> Value {
    json!({"jsonrpc": "2.0", "method": method, "params": params})
}

/// The answer to a request of the agent's.
pub fn result(id: &Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

/// A JSON-RPC id as text (numbers and strings both).
pub fn request_key(id: &Value) -> String {
    match id {
        Value::String(t) => t.clone(),
        other => other.to_string(),
    }
}

impl Mapper {
    pub fn new(plan: Plan) -> Mapper {
        Mapper { plan, ..Mapper::default() }
    }

    /// The first line Neko writes: `initialize`.
    pub fn hello() -> Vec<Value> {
        vec![request(INIT, "initialize", json!({"protocolVersion": 1, "clientCapabilities": {}, "clientInfo": {"name": "neko", "title": "Neko", "version": env!("CARGO_PKG_VERSION")}}))]
    }

    /// While a shell command that may rightly be silent is open, how long silence is healthy.
    pub fn quiet_ms(&self) -> Option<u64> {
        (!self.open_commands.is_empty()).then_some(claude::BASH_MAX_MS + claude::QUIET_SLACK_MS)
    }

    /// One line of Gemini's stdout.
    pub fn feed(&mut self, line: &str) -> Vec<Said> {
        let line = line.trim();
        if line.is_empty() {
            return Vec::new();
        }
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            if self.noise.len() < 20 {
                self.noise.push(shorten(line, 300));
            }
            // A CLI that wants a sign-in in the middle of a run asks it on its own stdout and reads the answer from stdin, which is this
            // channel: it cannot go on. Said at once instead of waiting for it.
            let lower = line.to_lowercase();
            if self.failure.is_none() && ["opening authentication page", "authenticate", "authorization", "sign in", "log in"].iter().any(|w| lower.contains(w)) && self.session.is_none() {
                self.failure = Some(Failure::NotSignedIn);
                return vec![Said::TurnEnded];
            }
            return Vec::new();
        };
        let method = s(&v["method"]);
        match (method, v.get("id")) {
            (Some(m), Some(id)) if !id.is_null() => self.server_request(m, id.clone(), &v["params"]),
            (Some(m), _) => self.notification(m, &v["params"]),
            (None, Some(id)) => self.response(id, &v),
            _ => Vec::new(),
        }
    }

    fn response(&mut self, id: &Value, v: &Value) -> Vec<Said> {
        let n = id.as_u64().unwrap_or(0);
        if let Some(e) = v.get("error").filter(|e| !e.is_null()) {
            let words = s(&e["message"]).unwrap_or("Gemini refused the request.").to_owned();
            let code = e["code"].as_i64();
            return match n {
                INIT | SESSION => {
                    self.failure = Some(failure_of_start(code, &words, n == SESSION && self.plan.resume.is_some()));
                    vec![Said::TurnEnded]
                }
                // The barrier is only a barrier: whatever it answers, the replay is over.
                BARRIER => self.send_prompt(),
                PROMPT => {
                    let mut out = Vec::new();
                    self.close_open(&mut out);
                    out.push(Said::Event(AgentEvent::StepEnded));
                    let (failure, resets) = failure_of(code, &words);
                    if let (Failure::UsageLimit { .. }, Some(at)) = (&failure, resets) {
                        out.push(Said::Event(AgentEvent::RateLimit {
                            status: "rejected".to_owned(),
                            resets_at: Some(at),
                            windows: vec![LimitReport { kind: if words.to_lowercase().contains("daily") { "daily".to_owned() } else { "window".to_owned() }, utilization: Some(1.0), status: Some("rejected".to_owned()), resets_at: Some(at) }],
                        }));
                    }
                    self.failure = Some(failure);
                    out.push(Said::TurnEnded);
                    out
                }
                _ => Vec::new(),
            };
        }
        let result = &v["result"];
        match n {
            INIT => {
                let params = self.plan.session_params.clone();
                vec![Said::Write(match &self.plan.resume {
                    Some(t) => {
                        let mut p = params;
                        p["sessionId"] = json!(t);
                        request(SESSION, "session/load", p)
                    }
                    None => request(SESSION, "session/new", params),
                })]
            }
            SESSION => {
                let id = s(&result["sessionId"]).map(str::to_owned).or_else(|| self.plan.resume.clone());
                self.model = s(&result["models"]["currentModelId"]).map(str::to_owned);
                let Some(session) = id else {
                    self.failure = Some(Failure::Reported("Gemini did not say which conversation this is.".to_owned()));
                    return vec![Said::TurnEnded];
                };
                self.session = Some(session.clone());
                let mut out = vec![Said::Event(AgentEvent::Started { session: Some(session.clone()), model: self.model.clone() })];
                if self.plan.resume.is_some() {
                    // The replay of the old conversation is on its way: a request that is answered after it marks its end.
                    self.replaying = true;
                    let mode = self.plan.mode.clone().or_else(|| s(&result["modes"]["currentModeId"]).map(str::to_owned)).unwrap_or_else(|| "default".to_owned());
                    out.push(Said::Write(request(BARRIER, "session/set_mode", json!({"sessionId": session, "modeId": mode}))));
                } else {
                    out.extend(self.send_prompt());
                }
                out
            }
            BARRIER => self.send_prompt(),
            PROMPT => self.prompt_done(result),
            _ => Vec::new(),
        }
    }

    /// The prompt itself: the turn begins, and the words are in the conversation.
    fn send_prompt(&mut self) -> Vec<Said> {
        self.replaying = false;
        let Some(session) = self.session.clone() else { return Vec::new() };
        vec![
            Said::Event(AgentEvent::Consumed { text: self.plan.words.clone() }),
            Said::Event(AgentEvent::StepBegan),
            Said::Write(request(PROMPT, "session/prompt", json!({"sessionId": session, "prompt": self.plan.prompt.clone()}))),
        ]
    }

    fn close_open(&mut self, out: &mut Vec<Said>) {
        if self.text_open {
            self.text_open = false;
            out.push(Said::Event(AgentEvent::TextDone));
        }
        if self.think_open {
            self.think_open = false;
            out.push(Said::Event(AgentEvent::ThinkingDone));
        }
    }

    fn prompt_done(&mut self, result: &Value) -> Vec<Said> {
        let mut out = Vec::new();
        self.close_open(&mut out);
        out.push(Said::Event(AgentEvent::StepEnded));
        if let Some(u) = self.usage_event(result) {
            out.push(Said::Event(u));
        }
        match s(&result["stopReason"]).unwrap_or("end_turn") {
            "cancelled" => self.interrupted = true,
            "refusal" => self.failure = Some(Failure::Reported("Gemini declined to answer this.".to_owned())),
            "max_tokens" => self.failure = Some(Failure::Reported("Gemini stopped because the conversation no longer fits in its context window.".to_owned())),
            "max_turn_requests" => self.failure = Some(Failure::Reported("Gemini stopped after too many steps in a row (or a loop it noticed). Say what to do next.".to_owned())),
            _ => self.turns += 1,
        }
        out.push(Said::TurnEnded);
        out
    }

    /// This turn's usage as the prompt's answer gives it: the sums over every model call of the turn. Gemini counts cached tokens inside the
    /// prompt tokens, and its thinking tokens apart from the answer's.
    fn usage_event(&self, result: &Value) -> Option<AgentEvent> {
        let u = &result["usage"];
        if !u.is_object() {
            return None;
        }
        let (input, cached) = (u["inputTokens"].as_u64().unwrap_or(0), u["cachedReadTokens"].as_u64().unwrap_or(0));
        let output = u["outputTokens"].as_u64().unwrap_or(0) + u["thoughtTokens"].as_u64().unwrap_or(0);
        if input == 0 && output == 0 {
            return None;
        }
        let model = result["_meta"]["quota"]["model_usage"].as_array().and_then(|a| a.first()).and_then(|m| s(&m["model"])).map(str::to_owned).or_else(|| self.model.clone());
        Some(AgentEvent::Usage(Reported { input_tokens: input.saturating_sub(cached), output_tokens: output, cached_tokens: cached, cost_usd: None, model, context_tokens: self.context, context_window: self.window, cache_write_tokens: None }))
    }

    fn notification(&mut self, method: &str, p: &Value) -> Vec<Said> {
        if method != "session/update" || self.replaying {
            return Vec::new();
        }
        let u = &p["update"];
        let mut out = Vec::new();
        match s(&u["sessionUpdate"]).unwrap_or("") {
            "agent_message_chunk" => {
                let text = s(&u["content"]["text"]).unwrap_or("");
                if text.starts_with(MODE_UPDATE) || text.is_empty() {
                    return out;
                }
                if self.think_open {
                    self.think_open = false;
                    out.push(Said::Event(AgentEvent::ThinkingDone));
                }
                self.text_open = true;
                out.push(Said::Event(AgentEvent::TextDelta(text.to_owned())));
            }
            "agent_thought_chunk" => {
                if self.text_open {
                    self.text_open = false;
                    out.push(Said::Event(AgentEvent::TextDone));
                }
                if !self.think_open {
                    self.think_open = true;
                    out.push(Said::Event(AgentEvent::ThinkingStarted));
                }
                if let Some(t) = s(&u["content"]["text"]).filter(|t| !t.is_empty()) {
                    out.push(Said::Event(AgentEvent::ThinkingDelta(t.to_owned())));
                }
            }
            "tool_call" => {
                self.close_open(&mut out);
                self.tool_call(u, &mut out);
            }
            "tool_call_update" => {
                self.close_open(&mut out);
                self.tool_call(u, &mut out);
            }
            "usage_update" => {
                self.context = u["used"].as_u64().or(self.context);
                self.window = u["size"].as_u64().or(self.window);
            }
            _ => {}
        }
        out
    }

    /// A tool call, new or updated: told when it begins, and again when it ends. An update for a call never told begins it first.
    fn tool_call(&mut self, u: &Value, out: &mut Vec<Said>) {
        let id = s(&u["toolCallId"]).unwrap_or("").to_owned();
        if id.is_empty() {
            return;
        }
        if self.seen.insert(id.clone()) {
            let (name, input) = tool_of(u, &self.plan.workdir);
            if let Some(p) = input["file_path"].as_str() {
                self.paths.insert(id.clone(), p.to_owned());
            }
            if name == "Bash" {
                self.open_commands.insert(id.clone());
            }
            out.push(Said::Event(AgentEvent::ToolStarted { id: id.clone(), name: name.clone(), summary: claude::summary(&name, &input, &self.plan.workdir), input: claude::input_words(&name, &input, &self.plan.workdir) }));
        }
        let status = s(&u["status"]).unwrap_or("");
        if matches!(status, "completed" | "failed") && self.finished.insert(id.clone()) {
            self.open_commands.remove(&id);
            out.push(Said::Event(AgentEvent::ToolFinished { id, ok: status == "completed", output: shorten(&content_text(&u["content"]), MAX_OUTPUT), exit: None }));
        }
    }

    fn server_request(&mut self, method: &str, id: Value, p: &Value) -> Vec<Said> {
        match method {
            "session/request_permission" => {
                let tc = &p["toolCall"];
                let key = request_key(&id);
                let kind = s(&tc["kind"]).unwrap_or("other");
                let title = s(&tc["title"]).unwrap_or("").to_owned();
                let meta = &tc["_meta"]["gemini-cli"]["mcp"];
                let (name, input) = match (s(&meta["server_name"]), s(&meta["tool_name"])) {
                    (Some(server), Some(tool)) => (format!("mcp__{server}__{tool}"), json!({"title": title})),
                    _ => tool_of(tc, &self.plan.workdir),
                };
                let options = p["options"].as_array().cloned().unwrap_or_default();
                let pick = |kind: &str, fallback: &str| options.iter().find(|o| s(&o["kind"]) == Some(kind)).and_then(|o| s(&o["optionId"])).unwrap_or(fallback).to_owned();
                let (allow, deny) = (pick("allow_once", "proceed_once"), pick("reject_once", "cancel"));
                // Whatever would change the Mac is refused at once in a run that may only look, before anyone is asked.
                if self.plan.read_only && !meta.is_object() && matches!(kind, "edit" | "delete" | "move" | "execute") {
                    return vec![Said::Write(result(&id, json!({"outcome": {"outcome": "selected", "optionId": deny}})))];
                }
                let action = claude::action(&name, &input, &self.plan.workdir);
                vec![Said::Ask(Ask { rpc_id: id, key, tool: name, action, tool_use: s(&tc["toolCallId"]).map(str::to_owned), allow, deny })]
            }
            // The editor's file and terminal methods are not offered (the client says so in `initialize`): refused, so the agent does not wait.
            other => vec![Said::Write(json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": format!("Neko does not handle {other}")}}))],
        }
    }
}

/// The text of a tool call's content items: words as they are, a diff as the file it changed.
fn content_text(content: &Value) -> String {
    content
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| match s(&c["type"]) {
            Some("content") => s(&c["content"]["text"]).map(str::to_owned),
            Some("diff") => s(&c["path"]).map(|p| format!("changed {p}")),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// A tool call as Neko's own tool names know it: Gemini says only a kind, a title and where it acts, so a command is the title and a file is its
/// first location. Neko's names (`Bash`, `Edit`, ...) are the ones its policy, summaries and folds already speak.
fn tool_of(tc: &Value, workdir: &str) -> (String, Value) {
    let title = s(&tc["title"]).unwrap_or("").trim().to_owned();
    let located = tc["locations"].as_array().and_then(|l| l.first()).and_then(|l| s(&l["path"])).map(str::to_owned);
    let diff = tc["content"].as_array().into_iter().flatten().find(|c| s(&c["type"]) == Some("diff"));
    let path = located.or_else(|| diff.and_then(|d| s(&d["path"])).map(str::to_owned)).unwrap_or_else(|| workdir.to_owned());
    match s(&tc["kind"]).unwrap_or("other") {
        "execute" => ("Bash".to_owned(), json!({"command": title})),
        "edit" => {
            let new = diff.is_some_and(|d| s(&d["oldText"]).is_none_or(str::is_empty) && s(&d["_meta"]["kind"]).is_none_or(|k| k == "add"));
            (if new { "Write" } else { "Edit" }.to_owned(), json!({"file_path": path}))
        }
        "delete" | "move" => ("Edit".to_owned(), json!({"file_path": path})),
        "read" => ("Read".to_owned(), json!({"file_path": path})),
        "search" => ("Grep".to_owned(), json!({"pattern": title, "path": workdir})),
        "fetch" => ("WebFetch".to_owned(), json!({"url": title})),
        "think" => ("Task".to_owned(), json!({"description": title})),
        _ => ("Tool".to_owned(), json!({"title": title})),
    }
}

/// How long a quota message says to wait, in seconds: "reset after 3h20m5s", "Suggested retry after 30s".
pub fn wait_in(words: &str) -> Option<u64> {
    let lower = words.to_lowercase();
    let at = ["reset after ", "retry after ", "resets in ", "try again in "].iter().find_map(|m| lower.find(m).map(|i| i + m.len()))?;
    let (mut total, mut digits, mut any) = (0.0_f64, String::new(), false);
    for c in lower[at..].chars() {
        match c {
            '0'..='9' | '.' => digits.push(c),
            'h' | 'm' | 's' if !digits.is_empty() => {
                let n: f64 = digits.parse().ok()?;
                total += n * match c {
                    'h' => 3600.0,
                    'm' => 60.0,
                    _ => 1.0,
                };
                digits.clear();
                any = true;
            }
            ' ' if digits.is_empty() => {}
            _ => break,
        }
    }
    any.then_some(total.ceil() as u64)
}

fn now_s() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// What a prompt that failed says went wrong, and when a quota resets (Unix seconds) if it said. A quota error is code 429 or says so in its
/// words; Gemini reports it only as an error, never as a snapshot of windows.
pub fn failure_of(code: Option<i64>, words: &str) -> (Failure, Option<i64>) {
    let lower = words.to_lowercase();
    let quota = code == Some(429) || ["quota", "rate limit", "resource_exhausted", "exhausted your capacity", "capacity exceeded", "spending cap", "spend cap"].iter().any(|w| lower.contains(w));
    if quota {
        let at = wait_in(words).map(|s| now_s() + s as i64);
        return (Failure::UsageLimit { resets: at.map(claude::reset_words) }, at);
    }
    if is_auth(&lower) || code == Some(401) {
        return (Failure::NotSignedIn, None);
    }
    if matches!(code, Some(500 | 502 | 503 | 504 | 529)) || lower.contains("overloaded") || lower.contains("unavailable") {
        return (Failure::Busy { tries: 0, secs: None, model: None }, None);
    }
    (Failure::Reported(if words.trim().is_empty() { "Gemini said the run failed and gave no reason.".to_owned() } else { shorten(words.trim(), 600) }), None)
}

fn is_auth(lower: &str) -> bool {
    ["authentication required", "not logged in", "auth method", "manual authorization is required", "unauthenticated", "api key is missing", "api key not valid", "please log in", "login required", "sign in"].iter().any(|w| lower.contains(w))
}

/// A failure that came as a JSON-RPC error to one of the start-up requests. A session that cannot be loaded says so in words the daemon's
/// lost-session path reads ("No conversation found"), and a new session is then made, told what was done.
fn failure_of_start(code: Option<i64>, words: &str, resuming: bool) -> Failure {
    let lower = words.to_lowercase();
    if resuming && !is_auth(&lower) && (lower.contains("not found") || lower.contains("no session") || lower.contains("no previous") || lower.contains("invalid session") || lower.contains("could not find") || lower.contains("does not exist") || lower.contains("no such")) {
        return Failure::Reported(format!("No conversation found: {}", shorten(words, 300)));
    }
    failure_of(code, words).0
}

/// How a run ended, from what the stream said, whether it was stopped, and how the process ended.
pub fn outcome(m: &Mapper, stopped: bool, code: Option<i32>, success: bool, stderr: &str) -> Outcome {
    if stopped || m.interrupted {
        return Outcome::Stopped;
    }
    if let Some(f) = &m.failure {
        return Outcome::Failed(f.clone());
    }
    if m.turns > 0 && (success || code.is_none()) {
        return Outcome::Done;
    }
    let lower = stderr.to_lowercase();
    if is_auth(&lower) {
        return Outcome::Failed(Failure::NotSignedIn);
    }
    if m.turns > 0 {
        return Outcome::Done;
    }
    let words = stderr.lines().rev().find(|l| !l.trim().is_empty()).map(str::trim).or_else(|| m.noise.last().map(String::as_str)).unwrap_or("").to_owned();
    Outcome::Failed(Failure::Crashed { code, words: shorten(&words, 400) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan() -> Plan {
        Plan { session_params: json!({"cwd": "/w", "mcpServers": []}), resume: None, prompt: vec![json!({"type": "text", "text": "hi"})], words: "hi".into(), workdir: "/w".into(), ..Plan::default() }
    }

    fn feed(m: &mut Mapper, lines: &[&str]) -> Vec<Said> {
        lines.iter().flat_map(|l| m.feed(l)).collect()
    }

    fn events(said: &[Said]) -> Vec<AgentEvent> {
        said.iter().filter_map(|s| if let Said::Event(e) = s { Some(e.clone()) } else { None }).collect()
    }

    #[test]
    fn the_start_goes_initialize_session_prompt_and_names_the_session() {
        let mut m = Mapper::new(plan());
        let said = m.feed(r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}"#);
        assert!(matches!(&said[0], Said::Write(v) if v["method"] == "session/new" && v["id"] == 2 && v["params"]["cwd"] == "/w"));
        let said = m.feed(r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s-1","models":{"currentModelId":"gemini-2.5-pro"}}}"#);
        assert_eq!(said[0], Said::Event(AgentEvent::Started { session: Some("s-1".into()), model: Some("gemini-2.5-pro".into()) }));
        assert_eq!(said[1], Said::Event(AgentEvent::Consumed { text: "hi".into() }));
        assert!(matches!(&said[3], Said::Write(v) if v["method"] == "session/prompt" && v["params"]["sessionId"] == "s-1" && v["params"]["prompt"][0]["text"] == "hi"));
    }

    #[test]
    fn a_load_drops_the_replayed_conversation_until_its_barrier_answers() {
        let mut m = Mapper::new(Plan { resume: Some("s-9".into()), ..plan() });
        let said = m.feed(r#"{"jsonrpc":"2.0","id":1,"result":{}}"#);
        assert!(matches!(&said[0], Said::Write(v) if v["method"] == "session/load" && v["params"]["sessionId"] == "s-9"));
        let said = m.feed(r#"{"jsonrpc":"2.0","id":2,"result":{"modes":{"currentModeId":"default"}}}"#);
        assert_eq!(said[0], Said::Event(AgentEvent::Started { session: Some("s-9".into()), model: None }));
        assert!(matches!(&said[1], Said::Write(v) if v["method"] == "session/set_mode" && v["params"]["modeId"] == "default"), "the barrier, not the prompt");
        // The old conversation, streamed back: not this run's words.
        let said = feed(&mut m, &[
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s-9","update":{"sessionUpdate":"user_message_chunk","content":{"type":"text","text":"old"}}}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s-9","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"old answer"}}}}"#,
        ]);
        assert!(said.is_empty());
        let said = m.feed(r#"{"jsonrpc":"2.0","id":3,"result":{}}"#);
        assert!(matches!(said.last(), Some(Said::Write(v)) if v["method"] == "session/prompt"));
        // A session that is gone says so in the words the lost-session path reads.
        let mut m = Mapper::new(Plan { resume: Some("s-9".into()), ..plan() });
        m.feed(r#"{"jsonrpc":"2.0","id":1,"result":{}}"#);
        let said = m.feed(r#"{"jsonrpc":"2.0","id":2,"error":{"code":-32603,"message":"Could not find session s-9"}}"#);
        assert_eq!(said, vec![Said::TurnEnded]);
        assert!(matches!(&m.failure, Some(Failure::Reported(w)) if w.to_lowercase().contains("no conversation found")));
    }

    #[test]
    fn words_stream_and_thinking_and_a_mode_note_are_told_apart() {
        let mut m = Mapper::new(plan());
        let upd = |u: &str| format!(r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"s","update":{u}}}}}"#);
        let said = feed(&mut m, &[
            &upd(r#"{"sessionUpdate":"agent_thought_chunk","content":{"type":"text","text":"**Plan**\nlook"}}"#),
            &upd(r#"{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"[MODE_UPDATE] yolo"}}"#),
            &upd(r#"{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Hel"}}"#),
            &upd(r#"{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"lo"}}"#),
        ]);
        assert_eq!(events(&said), vec![AgentEvent::ThinkingStarted, AgentEvent::ThinkingDelta("**Plan**\nlook".into()), AgentEvent::ThinkingDone, AgentEvent::TextDelta("Hel".into()), AgentEvent::TextDelta("lo".into())]);
    }

    #[test]
    fn a_tool_call_is_one_step_told_once_and_a_command_is_a_bash_step() {
        let mut m = Mapper::new(plan());
        let upd = |u: &str| format!(r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"s","update":{u}}}}}"#);
        let said = feed(&mut m, &[&upd(r#"{"sessionUpdate":"tool_call","toolCallId":"c1","status":"in_progress","title":"cargo test","kind":"execute","content":[]}"#)]);
        assert!(matches!(&events(&said)[0], AgentEvent::ToolStarted { name, summary, .. } if name == "Bash" && summary == "cargo test"));
        assert_eq!(m.quiet_ms(), Some(660_000));
        let said = feed(&mut m, &[
            &upd(r#"{"sessionUpdate":"tool_call_update","toolCallId":"c1","status":"in_progress"}"#),
            &upd(r#"{"sessionUpdate":"tool_call_update","toolCallId":"c1","status":"completed","content":[{"type":"content","content":{"type":"text","text":"3 passed"}}]}"#),
            &upd(r#"{"sessionUpdate":"tool_call_update","toolCallId":"c1","status":"completed"}"#),
        ]);
        assert_eq!(events(&said), vec![AgentEvent::ToolFinished { id: "c1".into(), ok: true, output: "3 passed".into(), exit: None }], "finished once");
        assert_eq!(m.quiet_ms(), None);
        let said = feed(&mut m, &[&upd(r#"{"sessionUpdate":"tool_call","toolCallId":"c2","status":"pending","title":"Writing to a.txt","kind":"edit","content":[{"type":"diff","path":"/w/a.txt","oldText":"","newText":"x","_meta":{"kind":"add"}}],"locations":[{"path":"/w/a.txt"}]}"#)]);
        assert!(matches!(&events(&said)[0], AgentEvent::ToolStarted { name, summary, .. } if name == "Write" && summary == "a.txt"));
    }

    #[test]
    fn a_permission_request_is_asked_with_its_action_and_answered_by_option() {
        let mut m = Mapper::new(plan());
        let req = r#"{"jsonrpc":"2.0","id":0,"method":"session/request_permission","params":{"sessionId":"s","options":[{"optionId":"proceed_always","name":"Allow for this session","kind":"allow_always"},{"optionId":"proceed_once","name":"Allow","kind":"allow_once"},{"optionId":"cancel","name":"Reject","kind":"reject_once"}],"toolCall":{"toolCallId":"c1","title":"cargo test","kind":"execute","content":[]}}}"#;
        let said = m.feed(req);
        let Said::Ask(a) = &said[0] else { panic!("{said:?}") };
        assert_eq!((a.key.as_str(), a.rpc_id.clone(), a.allow.as_str(), a.deny.as_str()), ("0", json!(0), "proceed_once", "cancel"), "never the 'for this session' option");
        assert_eq!(a.action, Action::Command { command: "cargo test".into() });
        assert_eq!(a.tool_use.as_deref(), Some("c1"));
        // Neko's own server's tool is named from the call's metadata.
        let said = m.feed(r#"{"jsonrpc":"2.0","id":1,"method":"session/request_permission","params":{"options":[],"toolCall":{"toolCallId":"c2","title":"start_subagent","kind":"other","_meta":{"gemini-cli":{"mcp":{"server_name":"neko","tool_name":"start_subagent"}}}}}}"#);
        let Said::Ask(a) = &said[0] else { panic!() };
        assert_eq!(a.tool, "mcp__neko__start_subagent");
        assert!(matches!(a.action, Action::Internal { .. }), "{:?}", a.action);
        // What the editor's own methods would be is refused, so the agent does not wait for it.
        let said = m.feed(r#"{"jsonrpc":"2.0","id":9,"method":"fs/read_text_file","params":{}}"#);
        assert!(matches!(&said[0], Said::Write(v) if v["id"] == 9 && v["error"]["code"] == -32601));
    }

    #[test]
    fn a_run_that_may_only_look_refuses_a_change_before_anyone_is_asked() {
        let mut m = Mapper::new(Plan { read_only: true, ..plan() });
        let said = m.feed(r#"{"jsonrpc":"2.0","id":5,"method":"session/request_permission","params":{"options":[{"optionId":"proceed_once","kind":"allow_once"},{"optionId":"cancel","kind":"reject_once"}],"toolCall":{"toolCallId":"c1","title":"rm x","kind":"execute"}}}"#);
        assert!(matches!(&said[0], Said::Write(v) if v["id"] == 5 && v["result"]["outcome"]["optionId"] == "cancel"), "{said:?}");
        let said = m.feed(r#"{"jsonrpc":"2.0","id":6,"method":"session/request_permission","params":{"options":[],"toolCall":{"toolCallId":"c2","title":"https://example.com","kind":"fetch"}}}"#);
        assert!(matches!(&said[0], Said::Ask(_)), "a look at the web still asks");
    }

    #[test]
    fn usage_is_the_turns_and_the_input_excludes_what_was_cached() {
        let mut m = Mapper::new(plan());
        feed(&mut m, &[r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"usage_update","used":900,"size":1000000}}}"#]);
        let said = m.feed(r#"{"jsonrpc":"2.0","id":4,"result":{"stopReason":"end_turn","usage":{"inputTokens":1000,"outputTokens":40,"cachedReadTokens":300,"thoughtTokens":10,"totalTokens":1040},"_meta":{"quota":{"model_usage":[{"model":"gemini-2.5-pro","token_count":{"input_tokens":1000,"output_tokens":40}}]}}}}"#);
        let usage = events(&said).into_iter().find_map(|e| if let AgentEvent::Usage(r) = e { Some(r) } else { None }).expect("usage");
        assert_eq!((usage.input_tokens, usage.cached_tokens, usage.output_tokens), (700, 300, 50));
        assert_eq!((usage.context_tokens, usage.context_window, usage.model.as_deref()), (Some(900), Some(1_000_000), Some("gemini-2.5-pro")));
        assert!(said.contains(&Said::TurnEnded) && m.turns == 1);
        assert_eq!(outcome(&m, false, Some(0), true, ""), Outcome::Done);
    }

    #[test]
    fn a_cancelled_prompt_is_a_stop() {
        let mut m = Mapper::new(plan());
        m.feed(r#"{"jsonrpc":"2.0","id":4,"result":{"stopReason":"cancelled"}}"#);
        assert_eq!(outcome(&m, false, Some(0), true, ""), Outcome::Stopped);
    }

    #[test]
    fn a_quota_error_is_a_usage_limit_with_when_it_resets_and_other_failures_are_told_apart() {
        let mut m = Mapper::new(plan());
        let said = m.feed(r#"{"jsonrpc":"2.0","id":4,"error":{"code":429,"message":"You have exhausted your daily quota on this model. Your quota will reset after 3h20m5s."}}"#);
        let Some(AgentEvent::RateLimit { status, resets_at: Some(at), windows }) = events(&said).into_iter().find(|e| matches!(e, AgentEvent::RateLimit { .. })) else { panic!("{said:?}") };
        assert_eq!(status, "rejected");
        assert!((at - now_s() - 12_005).abs() < 5, "{at}");
        assert_eq!(windows[0].kind, "daily");
        assert!(matches!(&m.failure, Some(Failure::UsageLimit { resets: Some(_) })));
        assert!(matches!(failure_of(Some(429), "Rate limit exceeded. Try again later.").0, Failure::UsageLimit { resets: None }));
        assert!(matches!(failure_of(Some(-32000), "Authentication required.").0, Failure::NotSignedIn));
        assert!(matches!(failure_of(Some(503), "The model is overloaded").0, Failure::Busy { .. }));
        assert!(matches!(failure_of(Some(400), "bad request").0, Failure::Reported(w) if w == "bad request"));
        assert_eq!(wait_in("Suggested retry after 30s."), Some(30));
        assert_eq!(wait_in("quota will reset after 1h 2m"), Some(3720));
        assert_eq!(wait_in("nothing here"), None);
    }

    #[test]
    fn a_sign_in_asked_on_stdout_ends_the_run_at_once() {
        let mut m = Mapper::new(plan());
        let said = m.feed("Opening authentication page in your browser. Do you want to continue? [Y/n]:");
        assert_eq!(said, vec![Said::TurnEnded]);
        assert_eq!(m.failure, Some(Failure::NotSignedIn));
    }
}
