//! One run's book (docs/knowledge/transcript.md): the agent's events become the task's stored transcript and the changes pushed to
//! screens.
//!
//! Words stream to screens at once ([`Out::Delta`]) but reach the disk at most every [`FLUSH_EVERY_MS`] and when their part ends:
//! the earlier project wrote 43 GB in 12 hours by storing every tick. Tool calls, permission requests and notices are written as
//! they happen. Logic only: the clock is handed in, and the caller does the I/O of running the agent and of git.

use std::collections::HashMap;

use neko_protocol::{
    Change, Changes, Decision, FailureKind, Part, PartBody, PartId, Permission, PermissionId, PermissionMode, PermissionState, Pricing, Run, RunId, RunStatus, Task, TaskId, TaskStatus, Tone, ToolState, Usage,
};

use crate::policy::{self, Verdict};
use crate::records::Place;
use crate::runtime::{Action, AgentEvent, Answer, Failure, Outcome};
use crate::{Core, StoreError};

/// The longest a part's words wait in memory before they are written.
pub const FLUSH_EVERY_MS: i64 = 3_000;

/// What the caller does after an event.
#[derive(Clone, Debug, PartialEq)]
pub enum Out {
    /// Push this stored change (with its revision) to every subscriber.
    Change(u64, Change),
    /// Push these words to screens watching the task (not stored yet).
    Delta { part: PartId, text: String },
    /// Answer the runtime's request now.
    Answer { request: String, answer: Answer },
    /// Answer the runtime's person-facing request (`AskUserQuestion`, `ExitPlanMode`) with what the person picked or wrote.
    PersonAnswer { request: String, allow: bool, answers: Vec<neko_protocol::QuestionAnswer>, message: Option<String> },
    /// Answer a waiting hook helper ("Ask before risky steps"): its request id (`hook:…`), the answer and why, in words for the
    /// agent.
    HookAnswer { request: String, answer: Answer, why: String },
    /// The person pressed Send on a draft card: the waiting hook lets the tool run with exactly this input (the draft as the person
    /// left it), and says why in words for the agent (docs/knowledge/outbox.md).
    HookSend { request: String, input: serde_json::Value, why: String },
    /// Tell screens watching the task whether the agent is thinking (not stored).
    Activity { thinking: bool },
}

/// The prefix of a request that came through the run's hook, not the CLI's own control channel.
pub const HOOK: &str = "hook:";

/// Why a hook's step was denied, in words the agent reads.
pub const DENIED: &str = "The person said no to this step in Neko. Do not try it another way; say what you would have done instead.";
/// What a step waiting on the person hears when they press Stop.
pub const STOPPED: &str = "The person stopped this run before answering in Neko, so the step did not run.";
pub const RUN_ENDED: &str = "This run ended before the person answered in Neko, so the step did not run.";
pub const EXPIRED: &str = "No one answered in Neko in time, so the step did not run.";

fn answer_out(request: String, answer: Answer, why: &str) -> Out {
    if request.starts_with(HOOK) { Out::HookAnswer { request, answer, why: why.to_owned() } } else { Out::Answer { request, answer } }
}

/// What the runtime is, for the words of a notice.
#[derive(Clone, Debug)]
pub struct Who {
    pub id: String,
    pub name: String,
    pub sign_in: String,
    pub install: String,
    pub pricing: Pricing,
}

/// Why an answer was refused.
#[derive(Debug)]
pub enum AnswerError {
    /// An older draft of the same cat waits: answer it first.
    Behind,
    /// A draft card is answered with `answer_draft` only, never as an ordinary request.
    IsDraft,
    /// What the person would send is longer than a draft may be.
    TooLong,
    NotFound,
    /// Already answered, or expired.
    Settled,
    Store(StoreError),
}

impl From<StoreError> for AnswerError {
    fn from(e: StoreError) -> Self {
        AnswerError::Store(e)
    }
}

/// The book of one run.
pub struct RunBook {
    pub run: Run,
    task: TaskId,
    who: Who,
    place: Place,
    mode: PermissionMode,
    /// The part whose words are arriving, and whether they changed since they were last written.
    open: Option<(Part, bool)>,
    last_flush: i64,
    tools: HashMap<String, Part>,
    /// Requests put to the person: Neko's id → the runtime's (or the hook's).
    asked: HashMap<PermissionId, String>,
    /// Requests (the hook's and the CLI's) and the tool calls they are for.
    hook_calls: HashMap<String, String>,
    /// Tool calls the person said no to (or no one answered): they end as denied, not failed.
    denied: std::collections::HashSet<String>,
    /// Whether the agent is thinking now, as screens were last told.
    thinking: bool,
    /// Tool calls the hook let go ahead: Claude Code's own ask for one of them is answered yes at once.
    approved: std::collections::HashSet<String>,
    /// The plugins whose servers this run was given, by name.
    plugins: Vec<String>,
    /// The plugins whose sending steps the Outbox holds, and whether Neko started this run by itself (its drafts then expire).
    outbox: Vec<crate::outbox::Rule>,
    auto: bool,
    /// Folders this run may also read without asking under "Ask before risky steps" (a Cattain's project, handed as `--add-dir`).
    read_too: Vec<std::path::PathBuf>,
    /// The task's `latest_line` as screens were last told, so a row's second line follows the words without a push per word.
    last_line: String,
    /// What a tool that must answer the same twice in one run said the first time, by its key (`make_cattain`, docs/knowledge/cats.md):
    /// the words and whether they were an error.
    pub said_once: HashMap<String, (String, bool)>,
    /// Bytes of part bodies written so far (for the write-rate check).
    pub written: u64,
    pub writes: u32,
}

fn part_kind_open(b: &PartBody) -> bool {
    matches!(b, PartBody::Agent { .. } | PartBody::Thinking { .. })
}

impl RunBook {
    /// Stores the new run, `id` when one was chosen (when the run was asked for, so the asker hears it at once; None: a new one), and
    /// the task's new status. `words`
    /// (the person's) is stored first as their part, unless None. `handed` is what the task's cat hands it (RULES.md or CREW.md): the
    /// run records the cat and the version of those words, and when they differ from the ones the task's last run used, one quiet
    /// part says so first. The run's session stays empty until the CLI's own start says which it is ([`AgentEvent::Started`]): a run
    /// that resumes a conversation the CLI no longer has must never pass that conversation on (docs/knowledge/runtimes.md).
    #[allow(clippy::too_many_arguments)]
    pub fn begin(core: &mut Core, task: &TaskId, who: Who, place: Place, mode: PermissionMode, id: Option<RunId>, words: Option<&str>, handed: Option<&crate::cattains::Handed>) -> Result<(RunBook, Vec<Out>), StoreError> {
        let now = core.now();
        let before = core.store.runs_of(task)?.into_iter().rev().find_map(|r| r.rules_hash);
        let changed = handed.filter(|h| before.as_ref().is_some_and(|b| *b != h.hash()));
        let run = Run {
            id: id.unwrap_or_else(|| RunId(core.new_id("run"))),
            task: task.clone(),
            runtime: who.id.clone(),
            model: None,
            status: RunStatus::Running,
            started_ms: now,
            ended_ms: None,
            session: None,
            workdir: place.workdir.clone(),
            branch: place.branch.clone().or_else(|| place.plain.then(|| crate::workplace::folder_branch(std::path::Path::new(&place.workdir))).flatten()),
            reason: None,
            usage: None,
            changes: None,
            undo: None,
            cat: handed.map(|h| h.cat.id.clone()),
            rules_hash: handed.map(crate::cattains::Handed::hash),
            ask: None,
        };
        let mut out = Vec::new();
        let last_line = core.store.get_task(task)?.map(|t| t.latest_line).unwrap_or_default();
        let rev = core.store.insert_run(&run, now)?;
        out.push(Out::Change(rev, Change::RunChanged { run: run.clone() }));
        let mut book = RunBook { run, task: task.clone(), who, place, mode, open: None, last_flush: now, tools: HashMap::new(), asked: HashMap::new(), hook_calls: HashMap::new(), denied: Default::default(), thinking: false, approved: Default::default(), plugins: Vec::new(), outbox: Vec::new(), auto: false, read_too: Vec::new(), last_line, said_once: HashMap::new(), written: 0, writes: 0 };
        if let Some(h) = changed {
            let p = book.new_part(core, PartBody::RulesChanged { cat: h.cat.id.clone(), name: h.cat.name.clone(), file: Some(h.file().to_owned()) }, now, true)?;
            out.extend(p);
        }
        if let Some(w) = words {
            let p = book.new_part(core, PartBody::Person { text: w.to_owned() }, now, true)?;
            out.extend(p);
        }
        out.extend(book.task_status(core, TaskStatus::Working, now)?);
        Ok((book, out))
    }

    /// The card for a subagent this run just started, where its tool was called.
    pub fn subagent_card(&mut self, core: &mut Core, sub: &Task, now: i64) -> Result<Vec<Out>, StoreError> {
        let Some(of) = &sub.subagent else { return Ok(Vec::new()) };
        self.new_part(core, PartBody::Subagent { subagent: sub.id.clone(), number: of.number.clone(), title: sub.title.clone() }, now, true)
    }

    /// A quiet note inside this run (not between its parts: the run stays one block). Used when Neko refuses something the agent asked
    /// for with its own tools and the person should read why.
    pub fn notice(&mut self, core: &mut Core, tone: Tone, text: String, now: i64) -> Result<Vec<Out>, StoreError> {
        self.new_part(core, PartBody::Notice { tone, text, next: None, failure: None, busy: None }, now, true)
    }

    /// The agent asked a question with Neko's tools (`ask_parent`, `ask_person`): the run carries it, and ends `asked` whatever its last
    /// words are. A second question in the same run replaces the first.
    pub fn set_ask(&mut self, core: &mut Core, ask: neko_protocol::RunAsk, now: i64) -> Result<Vec<Out>, StoreError> {
        self.run.ask = Some(ask);
        let rev = self.write_run(core, now)?;
        Ok(vec![Out::Change(rev, Change::RunChanged { run: self.run.clone() })])
    }

    /// The quiet note that this run's agent wrote to one of its kittens (`message_subagent`); `answer` when it was waiting on a question.
    pub fn to_subagent_note(&mut self, core: &mut Core, number: &str, text: &str, answer: bool, now: i64) -> Result<Vec<Out>, StoreError> {
        self.new_part(core, PartBody::ToSubagent { number: number.to_owned(), text: text.to_owned(), answer }, now, true)
    }

    /// The card where this run's agent suggested a cat (`make_cattain`): "Claude suggests a cat: yuzu · iOS work · Make cat · Not now". It
    /// is the person's to answer; nothing is made. Returns the part with the changes.
    pub fn cat_suggestion(&mut self, core: &mut Core, body: PartBody, now: i64) -> Result<(neko_protocol::Part, Vec<Out>), StoreError> {
        let outs = self.new_part(core, body, now, true)?;
        let part = outs.iter().find_map(|o| match o {
            Out::Change(_, Change::PartChanged { part }) => Some(part.clone()),
            _ => None,
        });
        Ok((part.ok_or_else(|| StoreError::Files("the suggestion was not stored".into()))?, outs))
    }

    /// The plugins this run's agent was given: a request for one of their tools says it is a plugin.
    pub fn set_plugins(&mut self, names: Vec<String>) {
        self.plugins = names;
    }

    /// The plugins whose sending steps the Outbox holds in this run, and whether Neko started the run by itself, with no person
    /// writing now (a round, a wake, a kitten): its drafts expire (docs/knowledge/outbox.md).
    pub fn set_outbox(&mut self, rules: Vec<crate::outbox::Rule>, auto: bool) {
        self.outbox = rules;
        self.auto = auto;
    }

    /// The plugins whose sending steps this run holds.
    pub fn outbox(&self) -> &[crate::outbox::Rule] {
        &self.outbox
    }

    /// Whether the person pressed Send for the tool call `tool_use` (or, for any other call, that it was let go ahead). A held tool
    /// gets into this set only through `answer_draft`, so a tool that sends can check here that it is running for the person.
    pub fn was_sent_by_person(&self, tool_use: &str) -> bool {
        self.approved.contains(tool_use)
    }

    /// Whether Neko started this run by itself.
    pub fn auto(&self) -> bool {
        self.auto
    }

    /// Whether every step of this run reaches the hook (asking before risky steps); in the other modes only the Outbox's do.
    pub fn asks_every_step(&self) -> bool {
        self.mode == PermissionMode::Ask
    }

    /// The folders the run may also read ([`crate::cattains::Handed`]: a Cattain's project).
    pub fn set_read_too(&mut self, dirs: Vec<std::path::PathBuf>) {
        self.read_too = dirs;
    }

    /// Writes the run's own fields and reads back where its undo stands (the daemon keeps that), so what is pushed is whole.
    fn write_run(&mut self, core: &mut Core, now: i64) -> Result<u64, StoreError> {
        let rev = core.store.update_run(&self.run, now)?;
        self.run.undo = core.store.get_run(&self.run.id)?.and_then(|r| r.undo);
        Ok(rev)
    }

    fn task_status(&self, core: &mut Core, s: TaskStatus, now: i64) -> Result<Vec<Out>, StoreError> {
        let current = core.store.get_task(&self.task)?.map(|t| t.status);
        if current == Some(s) {
            return Ok(Vec::new());
        }
        let (task, rev) = core.store.set_task_status(&self.task, s, now)?;
        Ok(vec![Out::Change(rev, Change::TaskUpdated { task })])
    }

    fn new_part(&mut self, core: &mut Core, body: PartBody, now: i64, ended: bool) -> Result<Vec<Out>, StoreError> {
        let part = Part {
            id: PartId(core.new_id("part")),
            task: self.task.clone(),
            run: Some(self.run.id.clone()),
            seq: core.store.next_part_seq(&self.task)?,
            at_ms: now,
            ended_ms: ended.then_some(now),
            body,
        };
        let rev = core.store.insert_part(&part, now)?;
        self.count(&part);
        let out = vec![Out::Change(rev, Change::PartChanged { part: part.clone() })];
        if !ended {
            if part_kind_open(&part.body) {
                self.open = Some((part, false));
            } else if let PartBody::Tool { call, .. } = &part.body {
                self.tools.insert(call.clone(), part);
            }
        }
        Ok(out)
    }

    /// The task's new line (a light change: Needs you is not looked at again for it), when the last line of its agent's words is not
    /// the one screens last heard (written with the part at `rev`).
    fn line_out(&mut self, core: &mut Core, rev: u64) -> Result<Option<Out>, StoreError> {
        let Some(task) = core.store.get_task(&self.task)? else { return Ok(None) };
        if task.latest_line == self.last_line {
            return Ok(None);
        }
        self.last_line = task.latest_line.clone();
        Ok(Some(Out::Change(rev, Change::TaskLine { task: task.id, line: task.latest_line, activity_ms: task.activity_ms })))
    }

    fn count(&mut self, p: &Part) {
        self.writes += 1;
        self.written += serde_json::to_string(&p.body).map_or(0, |s| s.len() as u64);
    }

    /// The part words are streaming into, with every word so far (the store may lag it by the write rate).
    pub fn open_part(&self) -> Option<&Part> {
        self.open.as_ref().map(|(p, _)| p)
    }

    /// Writes every word the open part holds now, whatever the write rate (the daemon is stopping: what the person saw is kept).
    pub fn save_words(&mut self, core: &mut Core, now: i64) -> Result<Vec<Out>, StoreError> {
        self.flush(core, now, false)
    }

    /// Writes the open part's words if they changed; `end` closes it (and pushes it whole).
    fn flush(&mut self, core: &mut Core, now: i64, end: bool) -> Result<Vec<Out>, StoreError> {
        let mut out = Vec::new();
        let Some((mut part, dirty)) = self.open.take() else { return Ok(out) };
        if end {
            match &mut part.body {
                PartBody::Agent { done, .. } | PartBody::Thinking { done, .. } => *done = true,
                _ => {}
            }
            part.ended_ms = Some(now);
        }
        if dirty || end {
            let rev = core.store.update_part(&part, now)?;
            self.count(&part);
            self.last_flush = now;
            if end {
                out.push(Out::Change(rev, Change::PartChanged { part: part.clone() }));
            }
            if matches!(part.body, PartBody::Agent { .. }) {
                out.extend(self.line_out(core, rev)?);
            }
        }
        if !end {
            self.open = Some((part, false));
        }
        Ok(out)
    }

    /// Appends streamed words, opening a part of the right kind first.
    fn words(&mut self, core: &mut Core, text: String, thinking: bool, now: i64) -> Result<Vec<Out>, StoreError> {
        let mut out = Vec::new();
        let same = matches!((&self.open, thinking), (Some((Part { body: PartBody::Thinking { .. }, .. }, _)), true) | (Some((Part { body: PartBody::Agent { .. }, .. }, _)), false));
        if !same {
            out.extend(self.flush(core, now, true)?);
            let body = if thinking { PartBody::Thinking { text: String::new(), done: false } } else { PartBody::Agent { text: String::new(), done: false } };
            out.extend(self.new_part(core, body, now, false)?);
        }
        if let Some((part, dirty)) = &mut self.open {
            match &mut part.body {
                PartBody::Agent { text: t, .. } | PartBody::Thinking { text: t, .. } => t.push_str(&text),
                _ => {}
            }
            *dirty = true;
            out.push(Out::Delta { part: part.id.clone(), text });
        }
        if now - self.last_flush >= FLUSH_EVERY_MS {
            out.extend(self.flush(core, now, false)?);
        }
        Ok(out)
    }

    /// Writes words that waited long enough. Call about once a second.
    pub fn tick(&mut self, core: &mut Core, now: i64) -> Result<Vec<Out>, StoreError> {
        if now - self.last_flush >= FLUSH_EVERY_MS { self.flush(core, now, false) } else { Ok(Vec::new()) }
    }

    /// The folder the run works in.
    pub fn workdir(&self) -> &str {
        &self.place.workdir
    }

    /// The step a tool call is, in a few words ("Bash cargo test"), while it runs or after.
    pub fn step_words(&self, call: &str) -> Option<String> {
        self.tools.get(call).and_then(|p| if let PartBody::Tool { name, summary, .. } = &p.body { Some(format!("{name} {summary}").trim().to_owned()) } else { None })
    }

    /// Whether a request is waiting for the person.
    pub fn waiting(&self) -> bool {
        !self.asked.is_empty()
    }

    /// One event from the runtime. `Finished` is [`RunBook::finish`]'s.
    pub fn on(&mut self, core: &mut Core, ev: AgentEvent, now: i64) -> Result<Vec<Out>, StoreError> {
        let mut out = Vec::new();
        // Anything else that arrives ends the thinking screens show.
        let thinks = matches!(ev, AgentEvent::ThinkingStarted | AgentEvent::ThinkingDelta(_) | AgentEvent::Usage(_) | AgentEvent::Unchecked { .. } | AgentEvent::Started { .. } | AgentEvent::StepBegan | AgentEvent::StepEnded | AgentEvent::Alive { .. } | AgentEvent::Consumed { .. });
        if self.thinking && !thinks {
            self.thinking = false;
            out.push(Out::Activity { thinking: false });
        }
        match ev {
            AgentEvent::ThinkingStarted => {
                if !self.thinking {
                    self.thinking = true;
                    out.push(Out::Activity { thinking: true });
                }
            }
            // That it is alive is the daemon's (the silence limit); the transcript has nothing to say of it.
            AgentEvent::Unchecked { .. } | AgentEvent::StepBegan | AgentEvent::StepEnded | AgentEvent::Alive { .. } | AgentEvent::Consumed { .. } => {}
            AgentEvent::Started { session, model } => {
                if session.is_some() {
                    self.run.session = session;
                }
                self.run.model = model.or(self.run.model.take());
                let rev = self.write_run(core, now)?;
                out.push(Out::Change(rev, Change::RunChanged { run: self.run.clone() }));
            }
            AgentEvent::TextDelta(t) => out.extend(self.words(core, t, false, now)?),
            AgentEvent::ThinkingDelta(t) => out.extend(self.words(core, t, true, now)?),
            AgentEvent::TextDone | AgentEvent::ThinkingDone => out.extend(self.flush(core, now, true)?),
            AgentEvent::ToolStarted { id, name, summary, input } => {
                out.extend(self.flush(core, now, true)?);
                out.extend(self.new_part(core, PartBody::Tool { call: id, name, summary, input, output: None, state: ToolState::Running, exit: None }, now, false)?);
            }
            AgentEvent::ToolFinished { id, ok, output, exit } => {
                if let Some(mut part) = self.tools.remove(&id) {
                    if let PartBody::Tool { output: o, state, exit: e, .. } = &mut part.body {
                        let said_no = self.denied.contains(&id);
                        *o = Some(output);
                        *state = if ok { ToolState::Done } else if said_no { ToolState::Denied } else { ToolState::Failed };
                        *e = exit;
                    }
                    part.ended_ms = Some(now);
                    let rev = core.store.update_part(&part, now)?;
                    self.count(&part);
                    out.push(Out::Change(rev, Change::PartChanged { part }));
                }
            }
            AgentEvent::PermissionAsked { id, tool, action, tool_use } => out.extend(self.asked(core, id, tool, action, tool_use, now)?),
            AgentEvent::DraftAsked { id, plugin, tool, input, tool_use } => out.extend(self.drafted(core, id, plugin, tool, input, tool_use, now)?),
            AgentEvent::PermissionWithdrawn { id } => {
                // A hook's step no one answered is denied; a step the CLI took back is not.
                if let Some(t) = self.hook_calls.remove(&id)
                    && id.starts_with(HOOK)
                {
                    self.denied.insert(t);
                }
                if let Some((perm, _)) = self.asked.iter().find(|(_, r)| **r == id).map(|(p, r)| (p.clone(), r.clone())) {
                    self.asked.remove(&perm);
                    if let Some((p, rev)) = core.store.settle_permission(&perm, PermissionState::Expired, now)? {
                        out.push(Out::Change(rev, Change::PermissionChanged { permission: p }));
                    }
                    if self.asked.is_empty() {
                        out.extend(self.task_status(core, TaskStatus::Working, now)?);
                    }
                }
            }
            // Limit news is the daemon's (it holds back what it starts by itself); the transcript has nothing to say of it.
            AgentEvent::RateLimit { .. } | AgentEvent::Retrying { .. } => {}
            AgentEvent::Usage(r) => {
                self.run.usage = Some(Usage {
                    input_tokens: r.input_tokens,
                    output_tokens: r.output_tokens,
                    cached_tokens: r.cached_tokens,
                    cost_usd: r.cost_usd,
                    model: r.model.clone(),
                    pricing: self.who.pricing,
                    reported_by: self.who.name.clone(),
                    context_tokens: r.context_tokens,
                    context_window: r.context_window,
                    cache_write_tokens: r.cache_write_tokens,
                });
                if self.run.model.is_none() {
                    self.run.model = r.model;
                }
                let rev = self.write_run(core, now)?;
                out.push(Out::Change(rev, Change::RunChanged { run: self.run.clone() }));
            }
            AgentEvent::Finished(o) => out.extend(self.finish(core, o, None, now, false)?),
        }
        Ok(out)
    }

    /// A permission request, from the CLI or from the run's hook: decided by the policy, or stored and put to the person.
    fn asked(&mut self, core: &mut Core, request: String, tool: String, action: Action, tool_use: Option<String>, now: i64) -> Result<Vec<Out>, StoreError> {
        let hook = request.starts_with(HOOK);
        // The hook already let this call go ahead (the person said yes, or Neko's policy did): Claude Code's own ask is answered.
        if !hook && tool_use.as_ref().is_some_and(|t| self.approved.contains(t)) {
            return Ok(vec![Out::Answer { request, answer: Answer::Allow }]);
        }
        // The Outbox rule, again at the second door: a step a plugin declares as sending that the hook did not hold and the person did
        // not send is never answered yes, in any mode.
        if !hook
            && let Action::Mcp { server, tool: name, .. } = &action
            && crate::outbox::holds(&self.outbox, server, name)
        {
            return Ok(vec![Out::Answer { request, answer: Answer::Deny }]);
        }
        let always = core.store.always_rules(&self.task)?;
        let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
        let data = core.data_dir().to_path_buf();
        let shared_kitten = core.store.get_task(&self.task)?.is_some_and(|t| t.subagent.is_some_and(|s| s.placement == neko_protocol::SubPlace::Shared));
        let cx = policy::Context {
            workdir: std::path::Path::new(&self.place.workdir),
            mode: self.mode,
            plain: self.place.plain,
            always: &always,
            plugins: &self.plugins,
            read_too: &self.read_too,
            home: home.as_deref(),
            data: Some(&data),
            shared_kitten,
            outbox: &self.outbox,
        };
        let ask = match policy::decide(&action, &cx) {
            Verdict::Allow => {
                if hook && let Some(t) = &tool_use {
                    self.approved.insert(t.clone());
                }
                return Ok(vec![answer_out(request, Answer::Allow, "Neko's policy allows this step.")]);
            }
            Verdict::Ask(a) => a,
        };
        if let Some(t) = &tool_use {
            self.hook_calls.insert(request.clone(), t.clone());
        }
        let mut out = self.flush(core, now, true)?;
        let person = match &action {
            Action::Person { ask, .. } => ask.clone(),
            _ => None,
        };
        // A file the step names reads as the thread reads it (relative to its folder, or ~/…), everywhere the request is shown.
        let detail = match &action {
            Action::Read { .. } | Action::Edit { .. } => crate::paths::show(&ask.detail, &self.place.workdir, home.as_deref().and_then(|h| h.to_str())),
            _ => ask.detail,
        };
        let perm = Permission {
            person,
            id: PermissionId(core.new_id("perm")),
            task: self.task.clone(),
            run: self.run.id.clone(),
            tool,
            title: ask.title,
            why: ask.why,
            detail,
            destructive: ask.destructive,
            always: policy::rule_words_in(&ask.rule, &self.place.workdir, home.as_deref().and_then(|h| h.to_str())),
            never: ask.never,
            removed: false,
            draft: None,
            state: PermissionState::Pending,
            asked_ms: now,
            answered_ms: None,
        };
        let rev = core.store.insert_permission(&perm, &ask.rule, now)?;
        out.push(Out::Change(rev, Change::PermissionChanged { permission: perm.clone() }));
        out.extend(self.new_part(core, PartBody::Permission { permission: perm.id.clone() }, now, true)?);
        self.asked.insert(perm.id.clone(), request);
        out.extend(self.task_status(core, TaskStatus::NeedsYou, now)?);
        Ok(out)
    }

    /// A step a plugin declares as sending, caught by the hook: stored as a request with a draft card, shown in the thread and in Needs
    /// you in every mode, waiting for the person's own tap. Nothing about the mode, an earlier answer or the policy lets it through.
    #[allow(clippy::too_many_arguments)]
    fn drafted(&mut self, core: &mut Core, request: String, plugin: String, tool: String, input: serde_json::Value, tool_use: Option<String>, now: i64) -> Result<Vec<Out>, StoreError> {
        if let Some(t) = &tool_use {
            self.hook_calls.insert(request.clone(), t.clone());
        }
        let mut out = self.flush(core, now, true)?;
        let perm = Permission {
            id: PermissionId(core.new_id("perm")),
            task: self.task.clone(),
            run: self.run.id.clone(),
            tool: format!("mcp__{plugin}__{tool}"),
            title: neko_protocol::outbox::title(&plugin, &tool),
            why: neko_protocol::outbox::why(&plugin, &tool),
            detail: neko_protocol::outbox::lead(&input, 200),
            destructive: false,
            person: None,
            always: String::new(),
            never: String::new(),
            removed: false,
            draft: Some(neko_protocol::outbox::Draft { plugin, tool, input, expires_ms: crate::outbox::expires_ms(now, self.auto), behind: 0 }),
            state: PermissionState::Pending,
            asked_ms: now,
            answered_ms: None,
        };
        let rev = core.store.insert_permission(&perm, "", now)?;
        out.push(Out::Change(rev, Change::PermissionChanged { permission: perm.clone() }));
        out.extend(self.new_part(core, PartBody::Permission { permission: perm.id.clone() }, now, true)?);
        self.asked.insert(perm.id.clone(), request);
        out.extend(self.task_status(core, TaskStatus::NeedsYou, now)?);
        Ok(out)
    }

    /// The person's answer to a draft card: Send (with the input as they left it, `input`; None is as drafted) or Skip. Neko writes the
    /// sent ledger here, before the tool is let go. Refused when the card was answered or has expired, when it is not a draft, and
    /// when an older draft of the same cat still waits (one at a time per cat).
    pub fn answer_draft(&mut self, core: &mut Core, perm: &PermissionId, send: bool, input: Option<serde_json::Value>, now: i64) -> Result<Vec<Out>, AnswerError> {
        let Some(p) = core.store.get_permission(perm)? else { return Err(AnswerError::NotFound) };
        let Some(draft) = p.draft.clone() else { return Err(AnswerError::NotFound) };
        if p.state != PermissionState::Pending {
            return Err(AnswerError::Settled);
        }
        if !crate::outbox::is_head(&core.store, &p)? {
            return Err(AnswerError::Behind);
        }
        let sending = input.unwrap_or_else(|| draft.input.clone());
        if send && serde_json::to_string(&sending).map_or(true, |t| t.len() > neko_protocol::outbox::MAX_INPUT_BYTES) {
            return Err(AnswerError::TooLong);
        }
        let state = if send { PermissionState::Allowed } else { PermissionState::Denied };
        let Some((settled, rev)) = core.store.settle_permission(perm, state, now)? else { return Err(AnswerError::Settled) };
        let mut out = vec![Out::Change(rev, Change::PermissionChanged { permission: settled })];
        if send {
            let task = core.store.get_task(&p.task)?;
            let cat_name = task.as_ref().and_then(|t| t.cat.clone()).and_then(|c| core.store.list_cats().ok().and_then(|cats| cats.into_iter().find(|x| x.id == c).map(|x| x.name))).unwrap_or_default();
            let edited = sending != draft.input;
            let entry = neko_protocol::outbox::SentEntry {
                id: core.new_id("sent"),
                at_ms: now,
                task: p.task.clone(),
                title: task.map(|t| t.title).unwrap_or_default(),
                cat_name,
                plugin: draft.plugin.clone(),
                tool: draft.tool.clone(),
                what: neko_protocol::outbox::lead(&sending, 140),
                input: sending.clone(),
                edited,
                original: edited.then(|| draft.input.clone()),
            };
            core.store.insert_sent(&entry, perm)?;
        }
        if let Some(request) = self.asked.remove(perm) {
            if let Some(t) = self.hook_calls.remove(&request) {
                if send {
                    self.approved.insert(t);
                } else {
                    self.denied.insert(t);
                }
            }
            out.push(if send {
                Out::HookSend { request, input: sending, why: neko_protocol::outbox::SENT.to_owned() }
            } else {
                Out::HookAnswer { request, answer: Answer::Deny, why: neko_protocol::outbox::SKIPPED.to_owned() }
            });
        }
        if self.asked.is_empty() {
            out.extend(self.task_status(core, TaskStatus::Working, now)?);
        }
        Ok(out)
    }

    /// The person's answer. Refused when it was answered already or has expired.
    pub fn answer(&mut self, core: &mut Core, perm: &PermissionId, d: Decision, now: i64) -> Result<Vec<Out>, AnswerError> {
        self.answer_with(core, perm, d, &[], None, now)
    }

    /// The person's answer, with what they picked for an `AskUserQuestion` (`answers`, allowed) or their note for an `ExitPlanMode`
    /// they sent back (`note`, denied: "Keep planning"). Through the hook, which can only allow or deny, the answers travel in the
    /// reason the agent reads.
    pub fn answer_with(&mut self, core: &mut Core, perm: &PermissionId, d: Decision, answers: &[neko_protocol::QuestionAnswer], note: Option<&str>, now: i64) -> Result<Vec<Out>, AnswerError> {
        let Some(p) = core.store.get_permission(perm)? else { return Err(AnswerError::NotFound) };
        if p.draft.is_some() {
            return Err(AnswerError::IsDraft);
        }
        let state = match d {
            Decision::AllowOnce => PermissionState::Allowed,
            // A destructive step, or one no rule can cover, is never allowed always: it counts once.
            Decision::AlwaysAllow if p.destructive || p.always.is_empty() => PermissionState::Allowed,
            Decision::AlwaysAllow => PermissionState::AlwaysAllowed,
            Decision::Deny => PermissionState::Denied,
        };
        let Some((settled, rev)) = core.store.settle_permission(perm, state, now)? else { return Err(AnswerError::Settled) };
        let mut out = vec![Out::Change(rev, Change::PermissionChanged { permission: settled })];
        if let Some(request) = self.asked.remove(perm) {
            let answer = if d == Decision::Deny { Answer::Deny } else { Answer::Allow };
            if let Some(t) = self.hook_calls.remove(&request) {
                if answer == Answer::Allow {
                    if request.starts_with(HOOK) {
                        self.approved.insert(t);
                    }
                } else {
                    self.denied.insert(t);
                }
            }
            let note = note.map(str::trim).filter(|n| !n.is_empty());
            if p.person.is_some() && (!answers.is_empty() || note.is_some()) {
                if request.starts_with(HOOK) {
                    out.push(Out::HookAnswer { request, answer: Answer::Deny, why: person_words(answers, note) });
                } else {
                    out.push(Out::PersonAnswer { request, allow: answer == Answer::Allow, answers: answers.to_vec(), message: note.map(|n| keep_planning(n)) });
                }
            } else {
                out.push(answer_out(request, answer, if answer == Answer::Allow { "The person allowed this step in Neko." } else { DENIED }));
            }
        }
        if self.asked.is_empty() {
            out.extend(self.task_status(core, TaskStatus::Working, now)?);
        }
        Ok(out)
    }

    /// The person pressed Stop: every request still waiting expires now, not when the run finally ends (a polite stop may take a few
    /// seconds), so its card has no buttons, Needs you drops it and the thread no longer says it waits. A hook still waiting hears no.
    pub fn expire_waiting(&mut self, core: &mut Core, now: i64) -> Result<Vec<Out>, StoreError> {
        let mut out = Vec::new();
        for p in core.store.pending_of_run(&self.run.id)? {
            if let Some((p, rev)) = core.store.settle_permission(&p.id, PermissionState::Expired, now)? {
                out.push(Out::Change(rev, Change::PermissionChanged { permission: p }));
            }
        }
        let had = !self.asked.is_empty();
        for (_, request) in self.asked.drain() {
            let call = self.hook_calls.remove(&request);
            if request.starts_with(HOOK) {
                if let Some(t) = call {
                    self.denied.insert(t);
                }
                out.push(answer_out(request, Answer::Deny, STOPPED));
            }
        }
        if had {
            out.extend(self.task_status(core, TaskStatus::Working, now)?);
        }
        Ok(out)
    }

    /// The end: open parts close, running tools fail, waiting requests expire, the run and the task take their final state, and a
    /// failure leaves a notice that says what to do next. `rests`: the thread still waits on something (a kitten, an unread report,
    /// its crew, a timer or a watch), so a run that ended well leaves it Waiting, not Done: one final status, decided here, never
    /// Done and then Waiting (docs/knowledge/subagents.md). A question put with Neko's tools is the person's turn whatever waits.
    pub fn finish(&mut self, core: &mut Core, outcome: Outcome, changes: Option<Changes>, now: i64, rests: bool) -> Result<Vec<Out>, StoreError> {
        let mut out = self.flush(core, now, true)?;
        if self.thinking {
            self.thinking = false;
            out.push(Out::Activity { thinking: false });
        }
        for (_, mut part) in std::mem::take(&mut self.tools) {
            if let PartBody::Tool { state, .. } = &mut part.body {
                *state = ToolState::Failed;
            }
            part.ended_ms = Some(now);
            let rev = core.store.update_part(&part, now)?;
            out.push(Out::Change(rev, Change::PartChanged { part }));
        }
        for p in core.store.pending_of_run(&self.run.id)? {
            if let Some((p, rev)) = core.store.settle_permission(&p.id, PermissionState::Expired, now)? {
                out.push(Out::Change(rev, Change::PermissionChanged { permission: p }));
            }
        }
        // A hook still waiting hears no: the step does not run.
        for (_, request) in self.asked.drain() {
            if request.starts_with(HOOK) {
                out.push(answer_out(request, Answer::Deny, RUN_ENDED));
            }
        }
        self.hook_calls.clear();
        let (status, task_status) = match &outcome {
            // A question put with Neko's tools (`ask_person`, the source of questions), or, narrowly, last words that are one question
            // alone in a run that changed nothing.
            Outcome::Done if self.run.ask.is_some() || asks_by_its_words(&core.store.parts_of(&self.task)?, &self.run.id, changes.as_ref()) => (RunStatus::Done, TaskStatus::Asked),
            Outcome::Done => (RunStatus::Done, TaskStatus::Done),
            Outcome::Stopped => (RunStatus::Stopped, TaskStatus::Stopped),
            Outcome::Interrupted => (RunStatus::Interrupted, TaskStatus::Interrupted),
            Outcome::Failed(_) => (RunStatus::Failed, TaskStatus::Failed),
        };
        let task_status = match task_status {
            TaskStatus::Done | TaskStatus::Asked if rests && self.run.ask.is_none() => TaskStatus::Waiting,
            s => s,
        };
        if let Outcome::Failed(f) = &outcome {
            let (text, next) = notice(&self.who, f);
            self.run.reason = Some(text.clone());
            out.extend(self.new_part(core, PartBody::Notice { tone: Tone::Error, text, next, failure: failure_kind(f), busy: busy_info(f) }, now, true)?);
        }
        if outcome == Outcome::Stopped {
            self.run.reason = Some("You stopped it.".to_owned());
        }
        if outcome == Outcome::Interrupted {
            self.run.reason = Some("You interrupted it with a new message.".to_owned());
        }
        self.run.status = status;
        self.run.ended_ms = Some(now);
        self.run.changes = changes;
        let rev = self.write_run(core, now)?;
        out.push(Out::Change(rev, Change::RunChanged { run: self.run.clone() }));
        out.extend(self.task_status(core, task_status, now)?);
        Ok(out)
    }
}

/// The tools that change files: a run that called one made edits, so a closing "Want me to also…?" is an offer, not a question that
/// stops the thread.
const EDITS: &[&str] = &["Edit", "MultiEdit", "Write", "NotebookEdit"];

/// The narrow fallback for a question the agent did not put with `ask_person` (docs/knowledge/needs-you.md): the run's last words
/// end with a question ([`ends_with_question`]), their last paragraph is that one question and nothing else, and the run changed no
/// file (no edit call, no changed file in `changes`).
pub fn asks_by_its_words(parts: &[Part], run: &RunId, changes: Option<&Changes>) -> bool {
    if !ends_with_question(parts, run) || changes.is_some_and(|c| c.files > 0) {
        return false;
    }
    if parts.iter().any(|p| p.run.as_ref() == Some(run) && matches!(&p.body, PartBody::Tool { name, .. } if EDITS.contains(&name.as_str()))) {
        return false;
    }
    let Some(PartBody::Agent { text, .. }) = parts.iter().rev().find(|p| p.run.as_ref() == Some(run) && matches!(&p.body, PartBody::Agent { text, .. } if !text.trim().is_empty())).map(|p| &p.body) else {
        return false;
    };
    let para = text.split("\n\n").map(str::trim).filter(|p| !p.is_empty()).last().unwrap_or("");
    one_question(para)
}

/// Whether a paragraph is a single sentence, a question: no sentence ends before its last character.
fn one_question(para: &str) -> bool {
    let plain = para.trim_end().trim_end_matches(['*', '_', '"', '\'', ')', ']', '`', '\u{201D}', '\u{2019}']);
    if !plain.ends_with('?') {
        return false;
    }
    let chars: Vec<char> = plain.chars().collect();
    let body = &chars[..chars.len() - 1];
    !body.windows(2).any(|w| matches!(w[0], '.' | '?' | '!') && w[1].is_whitespace()) && !body.contains(&'\n')
}

/// Whether a finished run ended with a question for the person: its last part is the agent's words and they end in a question mark
/// (closing quotes, brackets and emphasis aside). Its requests have all been settled by then.
pub fn ends_with_question(parts: &[Part], run: &RunId) -> bool {
    let last = parts.iter().rev().find(|p| p.run.as_ref() == Some(run) && !matches!(&p.body, PartBody::Agent { text, .. } if text.trim().is_empty()));
    match last.map(|p| &p.body) {
        Some(PartBody::Agent { text, .. }) => text.trim_end().trim_end_matches(['*', '_', '"', '\'', ')', ']', '`', '\u{201D}', '\u{2019}']).ends_with('?'),
        _ => false,
    }
}

/// Which failures the person can act on (docs/knowledge/needs-you.md): they are listed in "Needs you", a crash, a stall and the time
/// limit too (version 28: "Stopped unexpectedly", with Retry). A missing permission check and a step Neko could not check are notices
/// in the task only: their way out is in Settings or in looking at what ran.
pub fn failure_kind(f: &Failure) -> Option<FailureKind> {
    match f {
        Failure::NotInstalled => Some(FailureKind::NotInstalled),
        Failure::NotSignedIn => Some(FailureKind::NotSignedIn),
        Failure::UsageLimit { .. } => Some(FailureKind::UsageLimit),
        Failure::FolderGone => Some(FailureKind::FolderMissing),
        Failure::Crashed { .. } | Failure::Reported(_) => Some(FailureKind::Crashed),
        Failure::TimedOut => Some(FailureKind::TimedOut),
        Failure::Stalled => Some(FailureKind::Stalled),
        Failure::Busy { .. } => Some(FailureKind::Busy),
        Failure::HookMissing | Failure::Unchecked { .. } => None,
    }
}

/// What a busy provider cost, for the notice's card.
pub fn busy_info(f: &Failure) -> Option<neko_protocol::BusyInfo> {
    match f {
        Failure::Busy { tries, secs, model } => Some(neko_protocol::BusyInfo { tries: *tries, secs: secs.map(|s| s.min(u32::MAX as u64) as u32), model: model.clone() }),
        _ => None,
    }
}

/// What the agent reads when the person answered its `AskUserQuestion` or sent its plan back, through the hook (which cannot fill
/// answers in).
fn person_words(answers: &[neko_protocol::QuestionAnswer], note: Option<&str>) -> String {
    if let Some(n) = note {
        return keep_planning(n);
    }
    let lines: Vec<String> = answers.iter().map(|a| format!("- {}: {}", a.question, a.answer)).collect();
    format!("The person answered in Neko:\n{}\nGo on with these answers; do not ask them again.", lines.join("\n"))
}

/// What the agent reads when the person keeps it planning: their note, quoted.
fn keep_planning(note: &str) -> String {
    format!("The person wants you to keep planning, and said: \"{note}\". Change the plan, then show it again.")
}

/// A notice for a failure: what happened, and what to do next. Calm words, never a stack or JSON.
pub fn notice(who: &Who, f: &Failure) -> (String, Option<String>) {
    let n = &who.name;
    match f {
        Failure::NotInstalled => (format!("{n} is not installed on this Mac."), Some(format!("Install it with `{}`, sign in, then send a follow-up.", who.install))),
        Failure::NotSignedIn => (format!("{n} is not signed in."), Some(format!("Run `{}` in Terminal, then send a follow-up.", who.sign_in))),
        Failure::UsageLimit { resets: Some(r) } => (format!("{n} has reached its usage limit."), Some(format!("It resets {r}. Send a follow-up then to carry on."))),
        Failure::UsageLimit { resets: None } => (format!("{n} has reached its usage limit."), Some("Send a follow-up once the limit has reset to carry on.".to_owned())),
        Failure::FolderGone => ("The folder this thread works in is gone.".to_owned(), Some("Put the folder back, or start a new thread with another folder.".to_owned())),
        Failure::Crashed { code, words } => {
            let plain = !words.is_empty() && !words.trim_start().starts_with(['{', '[']) && !words.trim_start().starts_with("at ") && words.len() < 300;
            let mut t = format!("{n} stopped unexpectedly");
            if let Some(c) = code {
                t.push_str(&format!(" (exit code {c})"));
            }
            t.push('.');
            if plain {
                t.push_str(&format!(" It said: {}", words.trim()));
            }
            (t, Some("Send a follow-up to try again.".to_owned()))
        }
        Failure::Reported(words) => (format!("{n} could not finish: {words}"), Some("Send a follow-up to try again.".to_owned())),
        Failure::TimedOut => ("This worked for 4 hours, the longest one run may work, so Neko stopped it.".to_owned(), Some("Send a follow-up to carry on where it stopped.".to_owned())),
        Failure::Stalled => (format!("{n} said nothing for 5 minutes, so Neko stopped it."), Some("Send a follow-up to try again.".to_owned())),
        Failure::Busy { .. } => ("Anthropic is busy right now.".to_owned(), Some("Try again in a moment, or with another model.".to_owned())),
        Failure::HookMissing => (
            "Neko's permission check is missing, so it did not start this run.".to_owned(),
            Some("Reinstall Neko, or choose another permission mode in Settings (⌘,), then send a follow-up.".to_owned()),
        ),
        Failure::Unchecked { step } => (
            "Neko could not check a step, so it stopped the run.".to_owned(),
            Some(match step {
                Some(st) => format!("This step ran unchecked: {st}. Look at what it did, then send a follow-up."),
                None => "One step ran unchecked. Look at what it did, then send a follow-up.".to_owned(),
            }),
        ),
    }
}

/// The notes that say a thread was woken, one for each report, stored in its transcript (in the run that reads them, when there is one).
pub fn wake_notes(core: &mut Core, task: &TaskId, run: Option<&RunId>, wakes: &[crate::subagents::WakeRow]) -> Result<Vec<Out>, StoreError> {
    let mut out = Vec::new();
    for w in wakes {
        let now = core.now();
        let body = if w.is_event() {
            let event = match (w.kind, w.status.as_str()) {
                (crate::subagents::WakeKind::Timer, _) => neko_protocol::EventKind::Timer,
                (crate::subagents::WakeKind::Round, _) => neko_protocol::EventKind::Round,
                (crate::subagents::WakeKind::Pr, _) => neko_protocol::EventKind::PullRequest,
                (_, "ended") => neko_protocol::EventKind::WatchEnded,
                (_, "succeeded") => neko_protocol::EventKind::Command,
                _ => neko_protocol::EventKind::Files,
            };
            let (note, detail) = match event {
                // A round: its name, then its words (the person's).
                neko_protocol::EventKind::Round | neko_protocol::EventKind::PullRequest => (w.title.clone(), w.summary.clone()),
                neko_protocol::EventKind::Files | neko_protocol::EventKind::Command => (w.summary.clone(), w.files.join("\n")),
                _ => (w.summary.clone(), w.title.clone()),
            };
            PartBody::EventWake { event, note, detail, at_ms: w.at_ms, from: w.about.clone().unwrap_or_default() }
        } else if w.is_crew() {
            PartBody::CrewWake { thread: w.subagent.clone(), title: w.title.clone(), status: w.status.clone(), summary: w.summary.clone(), files: w.files.clone(), question: w.question.clone().filter(|_| w.status == "asked") }
        } else {
            PartBody::Wake { number: w.number.clone(), title: w.title.clone(), status: w.status.clone(), summary: w.summary.clone(), files: w.files.clone(), branch: w.branch.clone(), question: w.question.clone().filter(|_| w.status == "asked") }
        };
        let part = Part { id: PartId(core.new_id("part")), task: task.clone(), run: run.cloned(), seq: core.store.next_part_seq(task)?, at_ms: now, ended_ms: Some(now), body };
        let rev = core.store.insert_part(&part, now)?;
        out.push(Out::Change(rev, Change::PartChanged { part }));
    }
    Ok(out)
}

/// A notice on its own, outside any run (the runtime could not start). Stored as a part; returns the changes. `failure`: the kind
/// of failure the person can act on, if it is one.
pub fn standalone_notice(core: &mut Core, task: &Task, tone: Tone, text: String, next: Option<String>, failure: Option<FailureKind>) -> Result<Vec<Out>, StoreError> {
    let now = core.now();
    let part = Part { id: PartId(core.new_id("part")), task: task.id.clone(), run: None, seq: core.store.next_part_seq(&task.id)?, at_ms: now, ended_ms: Some(now), body: PartBody::Notice { tone, text, next, failure, busy: None } };
    let rev = core.store.insert_part(&part, now)?;
    Ok(vec![Out::Change(rev, Change::PartChanged { part })])
}

/// The person's words outside any run (a follow-up that could not start one). Stored as a part.
pub fn person_part(core: &mut Core, task: &TaskId, words: &str) -> Result<Vec<Out>, StoreError> {
    let now = core.now();
    let part = Part { id: PartId(core.new_id("part")), task: task.clone(), run: None, seq: core.store.next_part_seq(task)?, at_ms: now, ended_ms: Some(now), body: PartBody::Person { text: words.to_owned() } };
    let rev = core.store.insert_part(&part, now)?;
    Ok(vec![Out::Change(rev, Change::PartChanged { part })])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(seq: u64, run: &str, body: PartBody) -> Part {
        Part { id: PartId(format!("p{seq}")), task: TaskId("t".into()), run: Some(RunId(run.into())), seq, at_ms: 0, ended_ms: None, body }
    }

    fn words(seq: u64, run: &str, text: &str) -> Part {
        part(seq, run, PartBody::Agent { text: text.into(), done: true })
    }

    #[test]
    fn only_one_question_alone_in_a_run_that_changed_nothing_asks_by_its_words() {
        let run = RunId("r".into());
        let edit = Part { id: PartId("t".into()), task: TaskId("t".into()), run: Some(run.clone()), seq: 1, at_ms: 0, ended_ms: Some(0), body: PartBody::Tool { call: "c".into(), name: "Edit".into(), summary: String::new(), input: String::new(), output: None, state: ToolState::Done, exit: None } };
        let said = |t: &str| words(2, "r", t);
        assert!(asks_by_its_words(&[said("I looked at both.\n\nWhich branch should I use?")], &run, None), "one question, alone, nothing changed");
        assert!(!asks_by_its_words(&[edit.clone(), said("Done. Want me to also update the docs?")], &run, None), "an offer after edits");
        assert!(!asks_by_its_words(&[said("Done.\n\nWant me to also update the docs?")], &run, Some(&Changes { files: 2, added: 3, removed: 1, generated: 0 })), "files changed");
        assert!(!asks_by_its_words(&[said("Done. Want me to also update the docs?")], &run, None), "two sentences: an offer at the end of a report");
        assert!(!asks_by_its_words(&[said("Shall I merge? I won't until you say so.")], &run, None), "it ends with a statement");
        assert!(asks_by_its_words(&[said("Should I rename **all four**, or keep `Settings`?")], &run, None));
    }

    #[test]
    fn a_run_that_ends_with_a_question_is_the_persons_turn() {
        let run = RunId("r".into());
        assert!(ends_with_question(&[words(1, "r", "Which branch should I use?")], &run));
        assert!(ends_with_question(&[words(1, "r", "Should I push it?**\n\n")], &run), "emphasis and spaces aside");
        assert!(ends_with_question(&[words(1, "r", "Shall I go on?"), words(2, "r", "  ")], &run), "empty words are not the last part");
        assert!(!ends_with_question(&[words(1, "r", "Done. The tests pass.")], &run));
        assert!(!ends_with_question(&[words(1, "r", "Is this right? I checked it.")], &run), "a question in the middle is not one for the person");
        let tool = part(2, "r", PartBody::Tool { call: "c".into(), name: "Bash".into(), summary: "ls".into(), input: "ls".into(), output: None, state: ToolState::Done, exit: None });
        assert!(!ends_with_question(&[words(1, "r", "Shall I?"), tool], &run), "a step after the question");
        assert!(!ends_with_question(&[words(1, "other", "Shall I?")], &run), "another run's words");
    }
}
