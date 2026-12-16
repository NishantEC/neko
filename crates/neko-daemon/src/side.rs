//! Side questions (docs/knowledge/side-and-fork.md): a quick question put to a fork of a thread's conversation, answered in a panel and
//! never in the thread.
//!
//! The question runs as `claude --resume <the thread's newest session> --fork-session`: the CLI copies the conversation into a session
//! of its own, so the thread's session and its transcript are never written. The answer is streamed as `side_answer` changes to the
//! screens watching the thread, kept nowhere, and gone when the panel is closed.
//!
//! **It cannot change anything.** Four layers, each enough for the plain cases and together for the odd ones:
//!
//! 1. Claude Code's own plan mode (`--permission-mode plan`), never the thread's wider mode: a side question is never broader than the
//!    thread that asked it.
//! 2. `--disallowedTools`: no edit tool, no shell, no sub-agent at all ([`BLOCKED`]), so what the person's own settings allow cannot
//!    reach them either.
//! 3. No MCP servers (a strict, empty configuration): none of the plugins and none of Neko's tools.
//! 4. Anything the CLI still asks about is answered here: a read is allowed, everything else is denied with a reason.
//!
//! A side question counts as a run for the number of runs at once and for heat (`running`, `heat::level`), and it never waits for the
//! thread's own run: it reads, so it can run beside one that writes.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

use neko_core::runtime::{Action, AgentEvent, Answer, Control, Failure, Outcome, StartSpec};
use neko_protocol::{Change, ErrorCode, PermissionMode, Reply, ServerMessage, SideState, TaskId};

use crate::heat::{self, Heat};
use crate::server::{Shared, lock};

/// What a side question's agent is not given at all.
pub const BLOCKED: [&str; 9] = ["Edit", "Write", "MultiEdit", "NotebookEdit", "Bash", "BashOutput", "KillShell", "Task", "Agent"];

/// The longest a side question may take: it is meant to be quick.
const LIMIT: Duration = Duration::from_secs(10 * 60);

/// What the agent is told besides the question.
pub const SIDE_PROMPT: &str = "<neko-side>\nThis is a side question, asked in a copy of the conversation. Answer it briefly. You may read files, but you cannot change anything or run commands, and nothing you do here reaches the thread it was asked from.\n</neko-side>";

/// A side question while it lives.
pub struct SideRun {
    pub task: TaskId,
    pub control: Arc<dyn Control>,
    pub stopped: Arc<AtomicBool>,
}

/// The side questions being answered, by their id.
pub type Sides = std::sync::Mutex<HashMap<String, SideRun>>;

/// How many agents run now: the threads' own runs and the side questions.
pub fn running(shared: &Shared) -> usize {
    lock(&shared.runs.active).len() + lock(&shared.runs.sides).len()
}

fn refused(words: impl Into<String>) -> Reply {
    Reply::error(ErrorCode::Refused, words)
}

fn push(shared: &Shared, task: &TaskId, side: &str, text: &str, state: SideState, note: Option<String>) {
    shared.stream(task, &ServerMessage::Event { revision: 0, change: Change::SideAnswer { task: task.clone(), side: side.to_owned(), text: text.to_owned(), state, note } });
}

/// The thread's newest conversation: the session of its newest run that said one.
pub fn session_of(shared: &Shared, task: &TaskId) -> Option<String> {
    let core = lock(&shared.core);
    let old = neko_protocol::edits::superseded(&core.store.parts_of(task).unwrap_or_default());
    core.store.runs_of(task).ok().and_then(|runs| neko_protocol::edits::newest_session(&runs, &old))
}

/// Starts a side question. Replies `ok` at once; the answer comes as `side_answer` changes.
pub fn ask(shared: &Arc<Shared>, task_id: &TaskId, side: &str, question: &str) -> Reply {
    let question = question.trim();
    if question.is_empty() {
        return Reply::error(ErrorCode::InvalidWords, "Write the question first.");
    }
    if question.len() > neko_protocol::MAX_WORDS_BYTES {
        return Reply::error(ErrorCode::InvalidWords, "That question is too long.");
    }
    if side.is_empty() || side.len() > 64 {
        return Reply::error(ErrorCode::BadRequest, "A side question needs an id.");
    }
    let Some(task) = lock(&shared.core).store.get_task(task_id).ok().flatten() else {
        return Reply::error(ErrorCode::NotFound, "There is no such thread.");
    };
    if task.subagent.is_some() {
        return refused("A kitten is read, not asked: ask its thread instead.");
    }
    if let Some(held) = crate::account::hold(shared) {
        return held;
    }
    let Some(session) = session_of(shared, task_id) else {
        return refused("This thread has no conversation to ask about yet. Send it a message first.");
    };
    if running(shared) >= crate::subagents::max_runs() {
        return refused("Neko is already running as many agents as it may at once. Try again when one has finished.");
    }
    if heat::level() == Heat::Wait {
        return refused("This Mac is too warm or short of memory for another agent right now. Try again in a minute.");
    }
    // One at a time for a thread: a new question ends the one still being answered.
    let older: Vec<String> = lock(&shared.runs.sides).iter().filter(|(_, s)| &s.task == task_id).map(|(id, _)| id.clone()).collect();
    for id in older {
        close_one(shared, &id);
    }
    // Where it reads: the folder the thread works in now. Reading there beside the thread's own run is harmless; it writes nothing.
    let owner = crate::subagents::folder_task(shared, task_id);
    let Some(place) = lock(&shared.core).store.place(&owner).ok().flatten() else {
        return refused("This thread has no folder yet. Send it a message first.");
    };
    // Its folder may have been tidied away after the thread's last run: it comes back first, as it does for a run.
    if let Err(e) = neko_core::workplace::reopen(&shared.runs.data_dir, &owner, &place) {
        return refused(match e {
            neko_core::workplace::PlaceError::Gone(f) => format!("The folder {f} is gone."),
            neko_core::workplace::PlaceError::Other(w) => w,
        });
    }
    let fresh = lock(&shared.core).store.get_task(task_id).ok().flatten().unwrap_or_else(|| task.clone());
    // On the runtime the thread is on now (its account's), asking the session its newest run made.
    let runtime_id = crate::accounts::runtime_for(shared, &fresh);
    let Some(runtime) = shared.runs.runtimes.iter().find(|r| r.id() == runtime_id).cloned() else {
        return refused(format!("Neko cannot run {runtime_id} yet."));
    };
    let spec = StartSpec {
        words: question.to_owned(),
        workdir: PathBuf::from(&place.workdir),
        resume: Some(session),
        // Never the thread's own mode: plan mode below is narrower than every one of them, and no hook or MCP server is wired in.
        mode: PermissionMode::Follow,
        hook: None,
        instructions: Some(SIDE_PROMPT.to_owned()),
        mcp_config: None,
        own_mcp: false,
        model: fresh.choices.model.clone(),
        add_dirs: Vec::new(),
        disallowed: BLOCKED.iter().map(|s| (*s).to_owned()).collect(),
        effort: fresh.choices.effort.map(|e| e.flag().to_owned()),
        plan: true,
        fork: true,
        outbox: Vec::new(),
        config_dir: crate::accounts::config_dir_of(shared, &fresh),
    };
    let started = match runtime.start(spec) {
        Ok(s) => s,
        Err(f) => {
            let who = neko_core::conductor::Who { id: runtime.id().to_owned(), name: runtime.name().to_owned(), sign_in: runtime.sign_in_line().to_owned(), install: runtime.install_line().to_owned(), pricing: neko_protocol::Pricing::Unknown };
            let (words, _) = neko_core::conductor::notice(&who, &f);
            return refused(words);
        }
    };
    let control = started.control.clone();
    let pricing = shared.runs.detections(Duration::from_secs(60)).remove(runtime.id()).and_then(|d| d.login).map_or(neko_protocol::Pricing::Unknown, |l| l.pricing());
    let stopped = Arc::new(AtomicBool::new(false));
    lock(&shared.runs.sides).insert(side.to_owned(), SideRun { task: task_id.clone(), control: control.clone(), stopped: stopped.clone() });
    crate::power::poke(shared);
    push(shared, task_id, side, "", SideState::Working, None);
    let (s, task) = (shared.clone(), task_id.clone());
    let side_for_thread = side.to_owned();
    shared.runs.threads.fetch_add(1, Ordering::SeqCst);
    let spawned = std::thread::Builder::new().name("neko-side".into()).spawn(move || {
        let side = side_for_thread;
        let who = neko_core::conductor::Who { id: runtime.id().to_owned(), name: runtime.name().to_owned(), sign_in: runtime.sign_in_line().to_owned(), install: runtime.install_line().to_owned(), pricing };
        let mut text = String::new();
        let mut last_sent = Instant::now() - Duration::from_secs(1);
        let (began, mut heard) = (Instant::now(), Instant::now());
        let mut limit: Option<Failure> = None;
        // What Claude Code reported it used, kept under the thread when the question ends (Usage counts it).
        let mut used: Option<neko_core::runtime::Reported> = None;
        let outcome = loop {
            let ev = match started.events.recv_timeout(Duration::from_secs(1)) {
                Ok(ev) => {
                    heard = Instant::now();
                    Some(ev)
                }
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => break Outcome::Failed(limit.take().unwrap_or(Failure::Crashed { code: None, words: String::new() })),
            };
            if limit.is_none() && !stopped.load(Ordering::SeqCst) {
                if began.elapsed() >= LIMIT {
                    limit = Some(Failure::TimedOut);
                    control.stop();
                } else if heard.elapsed() >= s.runs.limits.stall {
                    limit = Some(Failure::Stalled);
                    control.stop();
                }
            }
            match ev {
                Some(AgentEvent::TextDelta(d)) => {
                    text.push_str(&d);
                    if last_sent.elapsed() >= Duration::from_millis(60) {
                        last_sent = Instant::now();
                        push(&s, &task, &side, text.trim(), SideState::Working, None);
                    }
                }
                Some(AgentEvent::TextDone) if !text.trim().is_empty() && !text.ends_with("\n\n") => text.push_str("\n\n"),
                Some(AgentEvent::PermissionAsked { id, action, .. }) => {
                    // The last layer: a read is allowed, everything else is told no.
                    let answer = if matches!(action, Action::Read { .. }) { Answer::Allow } else { Answer::Deny };
                    let _ = control.answer(&id, answer);
                }
                Some(AgentEvent::Usage(r)) => used = Some(r),
                Some(AgentEvent::DraftAsked { id, .. }) => {
                    let _ = control.answer(&id, Answer::Deny);
                }
                Some(AgentEvent::Finished(o)) => break o,
                _ => {}
            }
        };
        if let Some(r) = used {
            let mut core = lock(&s.core);
            let now = core.now();
            let pricing = who.pricing;
            let _ = core.store.record_side_usage(&side, &task, now, r.input_tokens, r.output_tokens, r.cached_tokens, r.cache_write_tokens, r.cost_usd, pricing);
        }
        let was_stopped = stopped.load(Ordering::SeqCst);
        let outcome = match limit.take() {
            Some(f) if !was_stopped => Outcome::Failed(f),
            _ => outcome,
        };
        let (state, note) = match outcome {
            _ if was_stopped => (SideState::Stopped, None),
            Outcome::Done => (SideState::Done, None),
            Outcome::Stopped | Outcome::Interrupted => (SideState::Stopped, None),
            Outcome::Failed(f) => (SideState::Failed, Some(neko_core::conductor::notice(&who, &f).0)),
        };
        // The person closed the panel: nothing more is said to it.
        let closed = lock(&s.runs.sides).remove(&side).is_none();
        if !closed || !was_stopped {
            push(&s, &task, &side, text.trim(), state, note);
        }
        s.runs.threads.fetch_sub(1, Ordering::SeqCst);
    });
    if spawned.is_err() {
        shared.runs.threads.fetch_sub(1, Ordering::SeqCst);
        lock(&shared.runs.sides).remove(side);
        return Reply::error(ErrorCode::Internal, "Neko could not start a thread for this question.");
    }
    Reply::Ok
}

fn close_one(shared: &Shared, side: &str) {
    if let Some(run) = lock(&shared.runs.sides).remove(side) {
        run.stopped.store(true, Ordering::SeqCst);
        run.control.stop();
    }
}

/// Stops a side question and forgets it.
pub fn close(shared: &Shared, task: &TaskId, side: &str) -> Reply {
    let mine = lock(&shared.runs.sides).get(side).is_none_or(|s| &s.task == task);
    if mine {
        close_one(shared, side);
    }
    Reply::Ok
}

/// The daemon is stopping: every side question ends at once.
pub fn kill_all(shared: &Shared) {
    for (_, s) in lock(&shared.runs.sides).drain() {
        s.stopped.store(true, Ordering::SeqCst);
        s.control.kill();
    }
}
