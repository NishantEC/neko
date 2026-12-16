//! Codex's app-server protocol, line by line, into Neko's events (docs/knowledge/codex.md).
//!
//! `codex app-server` speaks JSON-RPC (without the `"jsonrpc"` field) as one JSON object per line on stdio. The shapes were read from the
//! schema the installed CLI prints itself (`codex app-server generate-json-schema`, 0.177); no code or text of the openai/codex project was
//! copied. Pure: a [`Mapper`] is fed one stdout line at a time and says what it means, and which lines Neko must write back (the next request of
//! the start-up, the answer to a server request). No I/O, no clock.
//!
//! The run's conversation, in order:
//!
//! 1. `initialize` (client info), then the `initialized` notification;
//! 2. `thread/start` (folder, approval policy, sandbox, model, instructions, MCP servers) or `thread/resume {threadId}`: its answer names the
//!    thread (the session id Neko keeps) and the model;
//! 3. `turn/start` with the person's words; its answer names the turn;
//! 4. notifications: `item/started`, `item/agentMessage/delta`, `item/reasoning/*Delta`, `item/completed`, `thread/tokenUsage/updated`,
//!    `account/rateLimits/updated`, `error`, `turn/completed`;
//! 5. requests the server makes of Neko and waits on: `item/commandExecution/requestApproval`, `item/fileChange/requestApproval`,
//!    `item/permissions/requestApproval`, `mcpServer/elicitation/request`, `item/tool/requestUserInput`.
//!
//! A steer is `turn/steer {expectedTurnId}`; an interrupt is `turn/interrupt`; the turn then completes with status `interrupted`.

use std::collections::{HashMap, HashSet};

use serde_json::{Value, json};

use crate::claude::stream as claude;
use crate::runtime::{Action, AgentEvent, Failure, LimitReport, Outcome, Reported, shorten};

/// What one line means.
#[derive(Clone, Debug, PartialEq)]
pub enum Said {
    Event(AgentEvent),
    /// A line Neko writes to Codex now (the next request of the start-up, or the answer to a request that cannot be asked of the person).
    Write(Value),
    /// A request to answer later, with the person's decision (or the policy's): its JSON-RPC id, how to answer it, and the event that asks.
    Ask(Ask),
    /// The turn ended (whatever its status): the run is over once the process has been told so.
    TurnEnded,
}

/// A server request waiting for the person's answer.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    /// The JSON-RPC id, to answer with.
    pub rpc_id: Value,
    /// The id Neko's events use: the JSON-RPC id as text.
    pub key: String,
    pub tool: String,
    pub action: Action,
    pub tool_use: Option<String>,
    pub kind: AskKind,
}

/// How a request is answered.
#[derive(Clone, Debug, PartialEq)]
pub enum AskKind {
    /// `{decision: accept | decline}` (a command or a file change).
    Decision,
    /// Extra permissions: allowed, the very ones asked for are granted for this turn; denied, none.
    Permissions { requested: Value },
    /// An MCP server's own question: `{action: accept | decline}`.
    Elicitation,
    /// The agent's questions to the person (`request_user_input`): each question's id by its words.
    Questions { ids: Vec<(String, String)> },
}

/// What a run is to ask of Codex, set once.
#[derive(Clone, Debug, Default)]
pub struct Plan {
    /// `thread/start` or `thread/resume` parameters, without the thread id.
    pub thread_params: Value,
    /// Resume this thread (`thread/resume {threadId}`), else start one.
    pub resume: Option<String>,
    /// Continue `resume` as a new thread of its own (`thread/fork {threadId}`): a side question and the first run of a forked thread.
    pub fork: bool,
    /// The `input` items of the first turn.
    pub input: Vec<Value>,
    /// `turn/start` extras (effort, a model, a sandbox policy for this one turn).
    pub turn_params: Value,
    /// The folder, to shorten paths.
    pub workdir: String,
}

const INIT: u64 = 1;
const THREAD: u64 = 2;
const TURN: u64 = 3;
/// The first id Neko uses for requests it makes later (a steer, an interrupt).
pub const LATER: u64 = 100;

/// The longest tool output kept for the fold.
const MAX_OUTPUT: usize = claude::MAX_OUTPUT;

#[derive(Default)]
pub struct Mapper {
    plan: Plan,
    pub thread: Option<String>,
    pub turn: Option<String>,
    /// The failure the turn ended with, when it did.
    pub failure: Option<Failure>,
    /// The turn ended as the person's interrupt.
    pub interrupted: bool,
    /// How many turns ended well.
    pub turns: u32,
    /// Lines that were not JSON, shortened.
    pub noise: Vec<String>,
    /// Items that streamed their words, so their whole text is not said twice.
    streamed: HashSet<String>,
    /// Reasoning items that said they began.
    thinking: HashSet<String>,
    /// User messages already told as consumed.
    consumed: HashSet<String>,
    /// File changes seen at their start, by item id, for the approval that names only the item.
    changes: HashMap<String, Vec<String>>,
    /// Commands that are open: they may rightly be silent (a test run).
    open_commands: HashSet<String>,
    /// Usage: the thread's total when the run began (the first total minus the call it contains) and the latest.
    base: Option<Breakdown>,
    latest: Option<(Breakdown, Breakdown)>,
    window: Option<u64>,
    model: Option<String>,
    /// The latest limit snapshot: when the window that was reached resets.
    resets_at: Option<i64>,
    /// An `error` the server said it will not retry.
    last_error: Option<(String, Option<String>)>,
    retries: u32,
    started: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Breakdown {
    input: u64,
    cached: u64,
    write: u64,
    output: u64,
}

impl Breakdown {
    fn of(v: &Value) -> Breakdown {
        Breakdown { input: v["inputTokens"].as_u64().unwrap_or(0), cached: v["cachedInputTokens"].as_u64().unwrap_or(0), write: v["cacheWriteInputTokens"].as_u64().unwrap_or(0), output: v["outputTokens"].as_u64().unwrap_or(0) }
    }

    fn minus(self, o: Breakdown) -> Breakdown {
        Breakdown { input: self.input.saturating_sub(o.input), cached: self.cached.saturating_sub(o.cached), write: self.write.saturating_sub(o.write), output: self.output.saturating_sub(o.output) }
    }
}

fn s(v: &Value) -> Option<&str> {
    v.as_str()
}

/// A JSON-RPC request.
pub fn request(id: u64, method: &str, params: Value) -> Value {
    json!({"id": id, "method": method, "params": params})
}

/// The text of a user message's content items.
fn user_text(content: &Value) -> String {
    content.as_array().map(|items| items.iter().filter_map(|i| s(&i["text"])).collect::<Vec<_>>().join("\n")).unwrap_or_default()
}

impl Mapper {
    pub fn new(plan: Plan) -> Mapper {
        Mapper { plan, ..Mapper::default() }
    }

    /// The first line Neko writes: `initialize`.
    pub fn hello() -> Vec<Value> {
        vec![request(INIT, "initialize", json!({"clientInfo": {"name": "neko", "title": "Neko", "version": env!("CARGO_PKG_VERSION")}, "capabilities": {"experimentalApi": false}}))]
    }

    /// While a command that may rightly be silent is open, how long silence is healthy.
    pub fn quiet_ms(&self) -> Option<u64> {
        (!self.open_commands.is_empty()).then_some(claude::BASH_MAX_MS + claude::QUIET_SLACK_MS)
    }

    /// One line of Codex's stdout.
    pub fn feed(&mut self, line: &str) -> Vec<Said> {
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
        let method = s(&v["method"]);
        match (method, v.get("id")) {
            // A request of the server's: it waits for an answer.
            (Some(m), Some(id)) if !id.is_null() => self.server_request(m, id.clone(), &v["params"]),
            (Some(m), _) => self.notification(m, &v["params"]),
            (None, Some(id)) => self.response(id, &v),
            _ => Vec::new(),
        }
    }

    fn response(&mut self, id: &Value, v: &Value) -> Vec<Said> {
        let n = id.as_u64().unwrap_or(0);
        if let Some(e) = v.get("error").filter(|e| !e.is_null()) {
            let words = s(&e["message"]).unwrap_or("Codex refused the request.").to_owned();
            return match n {
                INIT | THREAD | TURN => {
                    self.failure = Some(failure_of_words(&words, n == THREAD && self.plan.resume.is_some()));
                    vec![Said::TurnEnded]
                }
                // A steer or an interrupt that failed: the turn is over or cannot take words. Its words stay unread, and the daemon queues them.
                _ => Vec::new(),
            };
        }
        let result = &v["result"];
        match n {
            INIT => {
                let mut out = vec![Said::Write(json!({"method": "initialized"}))];
                let params = self.plan.thread_params.clone();
                out.push(Said::Write(match &self.plan.resume {
                    Some(t) => {
                        let mut p = params;
                        p["threadId"] = json!(t);
                        request(THREAD, if self.plan.fork { "thread/fork" } else { "thread/resume" }, p)
                    }
                    None => request(THREAD, "thread/start", params),
                }));
                out
            }
            THREAD => {
                let id = s(&result["thread"]["id"]).map(str::to_owned);
                self.thread = id.clone().or_else(|| self.plan.resume.clone());
                self.model = s(&result["model"]).map(str::to_owned);
                self.started = true;
                let Some(thread) = self.thread.clone() else {
                    self.failure = Some(Failure::Reported("Codex did not say which conversation this is.".to_owned()));
                    return vec![Said::TurnEnded];
                };
                let mut params = self.plan.turn_params.clone();
                params["threadId"] = json!(thread);
                params["input"] = Value::Array(self.plan.input.clone());
                vec![Said::Event(AgentEvent::Started { session: Some(thread), model: self.model.clone() }), Said::Write(request(TURN, "turn/start", params))]
            }
            TURN => {
                if let Some(t) = s(&result["turn"]["id"]) {
                    self.turn.get_or_insert_with(|| t.to_owned());
                }
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    fn notification(&mut self, method: &str, p: &Value) -> Vec<Said> {
        let mut out = Vec::new();
        match method {
            "turn/started" => {
                if let Some(t) = s(&p["turn"]["id"]) {
                    self.turn = Some(t.to_owned());
                }
                out.push(Said::Event(AgentEvent::StepBegan));
            }
            "item/started" => self.item_started(&p["item"], &mut out),
            "item/completed" => self.item_completed(&p["item"], &mut out),
            "item/agentMessage/delta" | "item/plan/delta" => {
                if let (Some(id), Some(d)) = (s(&p["itemId"]), s(&p["delta"])) {
                    self.streamed.insert(id.to_owned());
                    if !d.is_empty() {
                        out.push(Said::Event(AgentEvent::TextDelta(d.to_owned())));
                    }
                }
            }
            "item/reasoning/textDelta" | "item/reasoning/summaryTextDelta" => {
                if let Some(id) = s(&p["itemId"]) {
                    if self.thinking.insert(id.to_owned()) {
                        out.push(Said::Event(AgentEvent::ThinkingStarted));
                    }
                    if let Some(d) = s(&p["delta"]).filter(|d| !d.is_empty()) {
                        out.push(Said::Event(AgentEvent::ThinkingDelta(d.to_owned())));
                    }
                }
            }
            "thread/tokenUsage/updated" => self.token_usage(&p["tokenUsage"]),
            "account/rateLimits/updated" => {
                if let Some(e) = self.rate_limit(&p["rateLimits"]) {
                    out.push(Said::Event(e));
                }
            }
            "error" => {
                let words = s(&p["error"]["message"]).unwrap_or("").to_owned();
                if p["willRetry"].as_bool() == Some(true) {
                    self.retries += 1;
                    out.push(Said::Event(AgentEvent::Retrying { attempt: self.retries, max: 0, delay_ms: 0, status: http_status(&p["error"]["codexErrorInfo"]) }));
                } else {
                    self.last_error = Some((words, info_name(&p["error"]["codexErrorInfo"])));
                }
            }
            "serverRequest/resolved" => {
                // The session tells it on only while the request still waits.
                out.push(Said::Event(AgentEvent::PermissionWithdrawn { id: request_key(&p["requestId"]) }));
            }
            "turn/completed" => self.turn_completed(&p["turn"], &mut out),
            _ => {}
        }
        out
    }

    fn item_started(&mut self, item: &Value, out: &mut Vec<Said>) {
        let id = s(&item["id"]).unwrap_or("").to_owned();
        match s(&item["type"]).unwrap_or("") {
            "userMessage" => self.user_message(item, out),
            "reasoning" => {
                if self.thinking.insert(id) {
                    out.push(Said::Event(AgentEvent::ThinkingStarted));
                }
            }
            "commandExecution" => {
                self.open_commands.insert(id.clone());
                let command = s(&item["command"]).unwrap_or("").to_owned();
                let input = json!({"command": command});
                out.push(tool_started(&id, "Bash", &input, &self.plan.workdir));
            }
            "fileChange" => {
                let (name, paths) = file_changes(&item["changes"]);
                self.changes.insert(id.clone(), paths.clone());
                let input = json!({"file_path": paths.first().cloned().unwrap_or_default(), "files": paths});
                out.push(tool_started(&id, name, &input, &self.plan.workdir));
            }
            "mcpToolCall" => {
                let name = format!("mcp__{}__{}", s(&item["server"]).unwrap_or(""), s(&item["tool"]).unwrap_or(""));
                out.push(tool_started(&id, &name, &item["arguments"], &self.plan.workdir));
            }
            "webSearch" => {
                let query = s(&item["query"]).unwrap_or("");
                out.push(tool_started(&id, "WebSearch", &json!({"query": query}), &self.plan.workdir));
            }
            _ => {}
        }
    }

    fn item_completed(&mut self, item: &Value, out: &mut Vec<Said>) {
        let id = s(&item["id"]).unwrap_or("").to_owned();
        match s(&item["type"]).unwrap_or("") {
            "userMessage" => self.user_message(item, out),
            "agentMessage" | "plan" => {
                if !self.streamed.contains(&id)
                    && let Some(t) = s(&item["text"]).filter(|t| !t.is_empty())
                {
                    out.push(Said::Event(AgentEvent::TextDelta(t.to_owned())));
                }
                out.push(Said::Event(AgentEvent::TextDone));
            }
            "reasoning" => {
                if self.thinking.insert(id) {
                    out.push(Said::Event(AgentEvent::ThinkingStarted));
                }
                out.push(Said::Event(AgentEvent::ThinkingDone));
            }
            "commandExecution" => {
                self.open_commands.remove(&id);
                let status = s(&item["status"]).unwrap_or("");
                let code = item["exitCode"].as_i64().map(|c| c as i32);
                let output = s(&item["aggregatedOutput"]).unwrap_or("");
                // A command that ran and exited non-zero finished its step; only one that could not run (declined, never started) did not.
                let ok = status != "declined" && (status != "failed" || code.is_some());
                out.push(Said::Event(AgentEvent::ToolFinished { id, ok, output: shorten(output, MAX_OUTPUT), exit: code.filter(|c| *c != 0) }));
            }
            "fileChange" => {
                let status = s(&item["status"]).unwrap_or("");
                let words = match status {
                    "declined" => "The person said no to this change.".to_owned(),
                    "failed" => "The change could not be applied.".to_owned(),
                    _ => String::new(),
                };
                out.push(Said::Event(AgentEvent::ToolFinished { id, ok: status == "completed", output: words, exit: None }));
            }
            "mcpToolCall" => {
                let ok = s(&item["status"]) == Some("completed") && item["error"].is_null();
                let output = match s(&item["error"]["message"]) {
                    Some(e) => e.to_owned(),
                    None => item["result"]["content"].as_array().map(|c| c.iter().filter_map(|x| s(&x["text"])).collect::<Vec<_>>().join("\n")).unwrap_or_default(),
                };
                out.push(Said::Event(AgentEvent::ToolFinished { id, ok, output: shorten(&output, MAX_OUTPUT), exit: None }));
            }
            "webSearch" => out.push(Said::Event(AgentEvent::ToolFinished { id, ok: true, output: String::new(), exit: None })),
            _ => {}
        }
    }

    fn user_message(&mut self, item: &Value, out: &mut Vec<Said>) {
        let id = s(&item["id"]).unwrap_or("").to_owned();
        if self.consumed.insert(id) {
            out.push(Said::Event(AgentEvent::Consumed { text: user_text(&item["content"]) }));
        }
    }

    fn token_usage(&mut self, u: &Value) {
        let (total, last) = (Breakdown::of(&u["total"]), Breakdown::of(&u["last"]));
        if self.base.is_none() {
            self.base = Some(total.minus(last));
        }
        self.window = u["modelContextWindow"].as_u64().or(self.window);
        self.latest = Some((total, last));
    }

    fn usage_event(&self) -> Option<AgentEvent> {
        let ((total, last), base) = (self.latest?, self.base.unwrap_or_default());
        let run = total.minus(base);
        let fresh = |b: Breakdown| b.input.saturating_sub(b.cached).saturating_sub(b.write);
        Some(AgentEvent::Usage(Reported {
            input_tokens: fresh(run),
            output_tokens: run.output,
            cached_tokens: run.cached,
            cost_usd: None,
            model: self.model.clone(),
            context_tokens: Some(last.input),
            context_window: self.window,
            cache_write_tokens: Some(run.write),
        }))
    }

    /// A limit snapshot as the windows Neko draws. Codex gives a primary and a secondary window by minutes; the shorter is the five-hour
    /// window and the longer the weekly one (by their durations, never by their names).
    fn rate_limit(&mut self, snap: &Value) -> Option<AgentEvent> {
        if !snap.is_object() {
            return None;
        }
        let mut windows = Vec::new();
        let reached = !snap["rateLimitReachedType"].is_null();
        for key in ["primary", "secondary"] {
            let w = &snap[key];
            let Some(used) = w["usedPercent"].as_f64() else { continue };
            let mins = w["windowDurationMins"].as_i64();
            let kind = match mins {
                Some(m) if m <= 360 => "five_hour".to_owned(),
                Some(m) if m >= 6 * 24 * 60 => "seven_day".to_owned(),
                Some(m) => format!("window_{m}m"),
                None => if key == "primary" { "five_hour".to_owned() } else { "seven_day".to_owned() },
            };
            let status = if used >= 100.0 { "rejected" } else if used >= 80.0 { "allowed_warning" } else { "allowed" };
            let resets_at = w["resetsAt"].as_i64();
            if used >= 100.0 || (reached && key == "primary") {
                self.resets_at = resets_at.or(self.resets_at);
            }
            windows.push(LimitReport { kind, utilization: Some(used / 100.0), status: Some(status.to_owned()), resets_at });
        }
        if windows.is_empty() && !reached {
            return None;
        }
        if reached {
            for w in windows.iter_mut().filter(|w| w.utilization.is_some_and(|u| u >= 0.995)) {
                w.status = Some("rejected".to_owned());
            }
        }
        let status = if windows.iter().any(|w| w.status.as_deref() == Some("rejected")) || reached {
            "rejected"
        } else if windows.iter().any(|w| w.status.as_deref() == Some("allowed_warning")) {
            "allowed_warning"
        } else {
            "allowed"
        };
        Some(AgentEvent::RateLimit { status: status.to_owned(), resets_at: windows.iter().filter_map(|w| w.resets_at).max(), windows })
    }

    fn turn_completed(&mut self, turn: &Value, out: &mut Vec<Said>) {
        out.push(Said::Event(AgentEvent::StepEnded));
        if let Some(u) = self.usage_event() {
            out.push(Said::Event(u));
        }
        match s(&turn["status"]).unwrap_or("completed") {
            "interrupted" => self.interrupted = true,
            "failed" => {
                let words = s(&turn["error"]["message"]).map(str::to_owned).or_else(|| self.last_error.as_ref().map(|e| e.0.clone())).unwrap_or_default();
                let info = info_name(&turn["error"]["codexErrorInfo"]).or_else(|| self.last_error.as_ref().and_then(|e| e.1.clone()));
                self.failure = Some(failure_of(info.as_deref(), &words, http_status(&turn["error"]["codexErrorInfo"]), self.resets_at, self.model.clone(), self.retries));
            }
            _ => self.turns += 1,
        }
        out.push(Said::TurnEnded);
    }

    fn server_request(&mut self, method: &str, id: Value, p: &Value) -> Vec<Said> {
        let key = request_key(&id);
        let ask = |tool: &str, action: Action, kind: AskKind, tool_use: Option<String>| Ask { rpc_id: id.clone(), key: key.clone(), tool: tool.to_owned(), action, tool_use, kind };
        let item = s(&p["itemId"]).map(str::to_owned);
        let asked = match method {
            "item/commandExecution/requestApproval" => {
                let command = s(&p["command"]).unwrap_or("").to_owned();
                let action = if p["networkApprovalContext"].is_object() {
                    Action::Network { target: s(&p["networkApprovalContext"]["host"]).map(str::to_owned).unwrap_or_else(|| shorten(&p["networkApprovalContext"].to_string(), 120)) }
                } else {
                    Action::Command { command }
                };
                ask("Bash", action, AskKind::Decision, item)
            }
            "item/fileChange/requestApproval" => {
                let path = item.as_deref().and_then(|i| self.changes.get(i)).and_then(|c| c.first().cloned()).or_else(|| s(&p["grantRoot"]).map(str::to_owned)).unwrap_or_else(|| self.plan.workdir.clone());
                ask("Edit", Action::Edit { path }, AskKind::Decision, item)
            }
            "item/permissions/requestApproval" => {
                let why = s(&p["reason"]).filter(|r| !r.is_empty()).map(|r| format!(": {}", shorten(r, 160))).unwrap_or_default();
                ask("Permissions", Action::Other { summary: format!("Codex asks for more access than it has{why}") }, AskKind::Permissions { requested: p["permissions"].clone() }, item)
            }
            "mcpServer/elicitation/request" => {
                let server = s(&p["serverName"]).unwrap_or("").to_owned();
                let message = s(&p["message"]).unwrap_or("").to_owned();
                let meta = &p["_meta"];
                let named = ["tool_name", "toolName", "tool"].iter().find_map(|k| s(&meta[*k])).map(str::to_owned);
                let tool = named.or_else(|| crate::subagents::TOOL_NAMES.iter().find(|n| server == crate::subagents::SERVER && message.contains(*n)).map(|n| (*n).to_owned()));
                match tool {
                    Some(t) => {
                        let full = format!("mcp__{server}__{t}");
                        let action = claude::action(&full, &meta["tool_params"], &self.plan.workdir);
                        ask(&full, action, AskKind::Elicitation, None)
                    }
                    None => ask("mcp", Action::Other { summary: format!("{server}: {}", shorten(&message, 160)) }, AskKind::Elicitation, None),
                }
            }
            "item/tool/requestUserInput" => {
                let questions: Vec<Value> = p["questions"].as_array().cloned().unwrap_or_default();
                let ids: Vec<(String, String)> = questions.iter().filter_map(|q| Some((s(&q["question"])?.trim().to_owned(), s(&q["id"])?.to_owned()))).collect();
                let asks: Vec<neko_protocol::AskQuestion> = questions
                    .iter()
                    .filter_map(|q| {
                        Some(neko_protocol::AskQuestion {
                            question: s(&q["question"])?.trim().to_owned(),
                            header: s(&q["header"]).unwrap_or("").trim().to_owned(),
                            options: q["options"].as_array().map(|o| o.iter().filter_map(|x| Some(neko_protocol::AskOption { label: s(&x["label"])?.trim().to_owned(), description: s(&x["description"]).unwrap_or("").trim().to_owned() })).collect()).unwrap_or_default(),
                            multi: false,
                        })
                    })
                    .collect();
                let detail = asks.first().map(|q| q.question.clone()).unwrap_or_default();
                let action = Action::Person { tool: "AskUserQuestion".to_owned(), detail, ask: (!asks.is_empty()).then_some(neko_protocol::PersonAsk::Questions { questions: asks }) };
                ask("AskUserQuestion", action, AskKind::Questions { ids }, item)
            }
            // Tools Neko does not provide, token refreshes, attestation, the older approval shapes: refused at once, so Codex does not wait.
            "item/tool/call" => return vec![Said::Write(json!({"id": id, "result": {"success": false, "errorMessage": "Neko does not provide this tool."}}))],
            other => return vec![Said::Write(json!({"id": id, "error": {"code": -32601, "message": format!("Neko does not handle {other}")}}))],
        };
        vec![Said::Ask(asked)]
    }
}

/// A JSON-RPC id as text (numbers and strings both).
pub fn request_key(id: &Value) -> String {
    match id {
        Value::String(t) => t.clone(),
        other => other.to_string(),
    }
}

fn tool_started(id: &str, name: &str, input: &Value, workdir: &str) -> Said {
    Said::Event(AgentEvent::ToolStarted { id: id.to_owned(), name: name.to_owned(), summary: claude::summary(name, input, workdir), input: claude::input_words(name, input, workdir) })
}

/// The tool name and the paths of a file change item: one added file is a Write, everything else an Edit.
fn file_changes(changes: &Value) -> (&'static str, Vec<String>) {
    let list = changes.as_array().cloned().unwrap_or_default();
    let paths: Vec<String> = list.iter().filter_map(|c| s(&c["path"]).map(str::to_owned)).collect();
    let write = list.len() == 1 && s(&list[0]["kind"]["type"]) == Some("add");
    (if write { "Write" } else { "Edit" }, paths)
}

fn info_name(info: &Value) -> Option<String> {
    match info {
        Value::String(t) => Some(t.clone()),
        Value::Object(o) => o.keys().next().cloned(),
        _ => None,
    }
}

fn http_status(info: &Value) -> Option<u16> {
    info.as_object()?.values().find_map(|v| v["httpStatusCode"].as_u64()).map(|n| n as u16)
}

/// What a failed turn says went wrong.
pub fn failure_of(info: Option<&str>, words: &str, status: Option<u16>, resets_at: Option<i64>, model: Option<String>, retries: u32) -> Failure {
    let lower = words.to_lowercase();
    match info {
        Some("usageLimitExceeded" | "sessionBudgetExceeded" | "apiKeySpendLimitExceeded" | "projectSpendLimitExceeded" | "organizationSpendLimitExceeded") => Failure::UsageLimit { resets: resets_at.map(claude::reset_words) },
        Some("unauthorized") => Failure::NotSignedIn,
        Some("serverOverloaded" | "internalServerError" | "responseTooManyFailedAttempts" | "responseStreamDisconnected" | "responseStreamConnectionFailed") if status.is_none_or(|s| claude::BUSY_STATUSES.contains(&u64::from(s))) => Failure::Busy { tries: retries, secs: None, model },
        _ if lower.contains("usage limit") || lower.contains("hit your limit") => Failure::UsageLimit { resets: resets_at.map(claude::reset_words) },
        _ if lower.contains("not logged in") || lower.contains("log in") && lower.contains("codex") => Failure::NotSignedIn,
        _ => Failure::Reported(if words.trim().is_empty() { "Codex said the run failed and gave no reason.".to_owned() } else { shorten(words.trim(), 600) }),
    }
}

/// A failure that came as a JSON-RPC error to one of the start-up requests. A thread that cannot be resumed says "No conversation found", so
/// the daemon's lost-session path (a new session, told what was done) takes it.
fn failure_of_words(words: &str, resuming: bool) -> Failure {
    let lower = words.to_lowercase();
    if resuming && (lower.contains("not found") || lower.contains("no rollout") || lower.contains("no such") || lower.contains("does not exist")) {
        return Failure::Reported(format!("No conversation found: {}", shorten(words, 300)));
    }
    failure_of(None, words, None, None, None, 0)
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
    if lower.contains("not logged in") || lower.contains("codex login") {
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
        Plan { thread_params: json!({"cwd": "/w"}), resume: None, fork: false, input: vec![json!({"type": "text", "text": "hi"})], turn_params: json!({}), workdir: "/w".into() }
    }

    fn feed(m: &mut Mapper, lines: &[&str]) -> Vec<Said> {
        lines.iter().flat_map(|l| m.feed(l)).collect()
    }

    fn events(said: &[Said]) -> Vec<AgentEvent> {
        said.iter().filter_map(|s| if let Said::Event(e) = s { Some(e.clone()) } else { None }).collect()
    }

    #[test]
    fn the_start_goes_initialize_thread_turn_and_names_the_thread() {
        let mut m = Mapper::new(plan());
        let said = m.feed(r#"{"id":1,"result":{"userAgent":"codex"}}"#);
        assert_eq!(said[0], Said::Write(json!({"method": "initialized"})));
        assert!(matches!(&said[1], Said::Write(v) if v["method"] == "thread/start" && v["id"] == 2 && v["params"]["cwd"] == "/w"));
        let said = m.feed(r#"{"id":2,"result":{"thread":{"id":"th_1"},"model":"gpt-x"}}"#);
        assert_eq!(said[0], Said::Event(AgentEvent::Started { session: Some("th_1".into()), model: Some("gpt-x".into()) }));
        assert!(matches!(&said[1], Said::Write(v) if v["method"] == "turn/start" && v["params"]["threadId"] == "th_1" && v["params"]["input"][0]["text"] == "hi"));
    }

    #[test]
    fn a_resume_asks_for_the_thread_by_its_id() {
        let mut m = Mapper::new(Plan { resume: Some("th_9".into()), ..plan() });
        let said = m.feed(r#"{"id":1,"result":{}}"#);
        assert!(matches!(&said[1], Said::Write(v) if v["method"] == "thread/resume" && v["params"]["threadId"] == "th_9"));
        // A thread Codex no longer has says so in the words the daemon's lost-session path reads.
        let said = m.feed(r#"{"id":2,"error":{"code":-32600,"message":"no rollout found for thread id th_9"}}"#);
        assert_eq!(said, vec![Said::TurnEnded]);
        assert!(matches!(&m.failure, Some(Failure::Reported(w)) if w.to_lowercase().contains("no conversation found")));
    }

    #[test]
    fn a_fork_asks_for_a_thread_of_its_own_from_the_one_resumed() {
        let mut m = Mapper::new(Plan { resume: Some("th_9".into()), fork: true, ..plan() });
        let said = m.feed(r#"{"id":1,"result":{}}"#);
        assert!(matches!(&said[1], Said::Write(v) if v["method"] == "thread/fork" && v["params"]["threadId"] == "th_9"));
        let said = m.feed(r#"{"id":2,"result":{"thread":{"id":"th_10"},"model":"m"}}"#);
        assert_eq!(said[0], Said::Event(AgentEvent::Started { session: Some("th_10".into()), model: Some("m".into()) }), "the fork's own id, not the first's");
    }

    #[test]
    fn words_stream_once_and_a_message_that_never_streamed_arrives_whole() {
        let mut m = Mapper::new(plan());
        let said = feed(&mut m, &[
            r#"{"method":"item/agentMessage/delta","params":{"itemId":"a1","delta":"Hel"}}"#,
            r#"{"method":"item/agentMessage/delta","params":{"itemId":"a1","delta":"lo"}}"#,
            r#"{"method":"item/completed","params":{"item":{"id":"a1","type":"agentMessage","text":"Hello"}}}"#,
            r#"{"method":"item/completed","params":{"item":{"id":"a2","type":"agentMessage","text":"Whole"}}}"#,
        ]);
        assert_eq!(events(&said), vec![AgentEvent::TextDelta("Hel".into()), AgentEvent::TextDelta("lo".into()), AgentEvent::TextDone, AgentEvent::TextDelta("Whole".into()), AgentEvent::TextDone]);
    }

    #[test]
    fn a_command_is_a_bash_step_and_a_failing_one_still_finished_its_step() {
        let mut m = Mapper::new(plan());
        let said = feed(&mut m, &[r#"{"method":"item/started","params":{"item":{"id":"c1","type":"commandExecution","command":"cargo test","status":"inProgress"}}}"#]);
        assert!(matches!(&events(&said)[0], AgentEvent::ToolStarted { name, summary, .. } if name == "Bash" && summary == "cargo test"));
        assert_eq!(m.quiet_ms(), Some(660_000));
        let said = feed(&mut m, &[r#"{"method":"item/completed","params":{"item":{"id":"c1","type":"commandExecution","command":"cargo test","status":"failed","exitCode":101,"aggregatedOutput":"boom"}}}"#]);
        assert_eq!(events(&said), vec![AgentEvent::ToolFinished { id: "c1".into(), ok: true, output: "boom".into(), exit: Some(101) }]);
        assert_eq!(m.quiet_ms(), None);
        let said = feed(&mut m, &[r#"{"method":"item/completed","params":{"item":{"id":"c2","type":"commandExecution","command":"rm x","status":"declined"}}}"#]);
        assert!(matches!(&events(&said)[0], AgentEvent::ToolFinished { ok: false, .. }));
    }

    #[test]
    fn an_approval_is_asked_with_the_action_and_answered_by_its_rpc_id() {
        let mut m = Mapper::new(plan());
        let said = m.feed(r#"{"id":"r7","method":"item/commandExecution/requestApproval","params":{"itemId":"c1","command":"cargo test","threadId":"t","turnId":"u"}}"#);
        let Said::Ask(a) = &said[0] else { panic!("{said:?}") };
        assert_eq!((a.key.as_str(), a.rpc_id.clone()), ("r7", json!("r7")));
        assert_eq!(a.action, Action::Command { command: "cargo test".into() });
        assert_eq!(a.tool_use.as_deref(), Some("c1"));
        // A file change names its path from the item that began it.
        feed(&mut m, &[r#"{"method":"item/started","params":{"item":{"id":"f1","type":"fileChange","status":"inProgress","changes":[{"path":"/w/a.txt","kind":{"type":"update"},"diff":""}]}}}"#]);
        let said = m.feed(r#"{"id":8,"method":"item/fileChange/requestApproval","params":{"itemId":"f1"}}"#);
        let Said::Ask(a) = &said[0] else { panic!() };
        assert_eq!(a.action, Action::Edit { path: "/w/a.txt".into() });
        // What Neko does not serve is refused at once.
        let said = m.feed(r#"{"id":9,"method":"account/chatgptAuthTokens/refresh","params":{}}"#);
        assert!(matches!(&said[0], Said::Write(v) if v["id"] == 9 && v["error"]["code"] == -32601));
        // A request the server took back is said to be withdrawn (the session passes it on only while it still waits).
        let said = m.feed(r#"{"method":"serverRequest/resolved","params":{"requestId":"r7","threadId":"t"}}"#);
        assert_eq!(events(&said), vec![AgentEvent::PermissionWithdrawn { id: "r7".into() }]);
    }

    #[test]
    fn usage_is_this_runs_alone_and_the_input_excludes_what_was_cached() {
        let mut m = Mapper::new(plan());
        // The thread already held 1000 input and 100 output from earlier runs; this run's one call added 300 input (200 cached) and 50 out.
        feed(&mut m, &[r#"{"method":"thread/tokenUsage/updated","params":{"tokenUsage":{"total":{"inputTokens":1300,"cachedInputTokens":700,"outputTokens":150,"reasoningOutputTokens":0,"totalTokens":1450},"last":{"inputTokens":300,"cachedInputTokens":200,"outputTokens":50,"reasoningOutputTokens":0,"totalTokens":350},"modelContextWindow":272000}}}"#]);
        let said = feed(&mut m, &[r#"{"method":"turn/completed","params":{"turn":{"id":"u","status":"completed","items":[]}}}"#]);
        let usage = events(&said).into_iter().find_map(|e| if let AgentEvent::Usage(r) = e { Some(r) } else { None }).expect("usage");
        assert_eq!((usage.input_tokens, usage.cached_tokens, usage.output_tokens), (100, 200, 50));
        assert_eq!((usage.context_tokens, usage.context_window), (Some(300), Some(272_000)));
        assert!(said.contains(&Said::TurnEnded) && m.turns == 1);
    }

    #[test]
    fn a_limit_snapshot_names_its_windows_by_their_length_and_a_reached_one_is_rejected() {
        let mut m = Mapper::new(plan());
        let said = m.feed(r#"{"method":"account/rateLimits/updated","params":{"rateLimits":{"primary":{"usedPercent":100,"windowDurationMins":300,"resetsAt":1900000000},"secondary":{"usedPercent":40,"windowDurationMins":10080,"resetsAt":1900400000},"rateLimitReachedType":"rate_limit_reached"}}}"#);
        let Some(AgentEvent::RateLimit { status, resets_at, windows }) = events(&said).pop() else { panic!() };
        assert_eq!((status.as_str(), resets_at), ("rejected", Some(1_900_400_000)));
        assert_eq!(windows[0], LimitReport { kind: "five_hour".into(), utilization: Some(1.0), status: Some("rejected".into()), resets_at: Some(1_900_000_000) });
        assert_eq!(windows[1].kind, "seven_day");
        // The turn that ends on the limit fails as a usage limit, with when it resets.
        feed(&mut m, &[r#"{"method":"turn/completed","params":{"turn":{"id":"u","status":"failed","error":{"message":"You've hit your usage limit","codexErrorInfo":"usageLimitExceeded"}}}}"#]);
        assert!(matches!(&m.failure, Some(Failure::UsageLimit { resets: Some(_) })));
    }

    #[test]
    fn failures_are_told_apart() {
        assert!(matches!(failure_of(Some("unauthorized"), "", None, None, None, 0), Failure::NotSignedIn));
        assert!(matches!(failure_of(Some("serverOverloaded"), "busy", None, None, Some("m".into()), 2), Failure::Busy { tries: 2, .. }));
        assert!(matches!(failure_of(Some("badRequest"), "bad", None, None, None, 0), Failure::Reported(w) if w == "bad"));
        assert!(matches!(failure_of(None, "", None, None, None, 0), Failure::Reported(_)));
    }

    #[test]
    fn a_steered_message_is_consumed_once_with_its_words() {
        let mut m = Mapper::new(plan());
        let said = feed(&mut m, &[
            r#"{"method":"item/started","params":{"item":{"id":"u1","type":"userMessage","content":[{"type":"text","text":"also this"}]}}}"#,
            r#"{"method":"item/completed","params":{"item":{"id":"u1","type":"userMessage","content":[{"type":"text","text":"also this"}]}}}"#,
        ]);
        assert_eq!(events(&said), vec![AgentEvent::Consumed { text: "also this".into() }]);
    }

    #[test]
    fn the_interrupted_turn_is_a_stop() {
        let mut m = Mapper::new(plan());
        feed(&mut m, &[r#"{"method":"turn/completed","params":{"turn":{"id":"u","status":"interrupted"}}}"#]);
        assert_eq!(outcome(&m, false, Some(0), true, ""), Outcome::Stopped);
    }
}
