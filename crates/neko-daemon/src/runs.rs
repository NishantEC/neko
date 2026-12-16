//! Running tasks (docs/knowledge/runtimes.md, transcript.md, permissions.md, run-guard.md): one run at a time per task, each on its
//! own thread, its events written through the run's book and pushed to screens; Stop, answers and follow-ups reach it from any
//! connection. With no run active the daemon sets no timer at all.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use neko_core::conductor::{self, AnswerError, Out, RunBook, Who};
use neko_core::runtime::{Answer, Control, Detection, Failure, HookLink, Outcome, Runtime, StartSpec};
use neko_core::workplace::{self, PlaceError};
use neko_core::{Core, Place};
use neko_protocol::{Change, Decision, ErrorCode, FailureKind, PermissionId, PermissionMode, Pricing, Reply, RuntimeInfo, ServerMessage, Task, TaskId, TaskStatus, Tone};

use crate::server::{Shared, lock};

/// The longest one run may work, and the longest it may say nothing. Neither counts time waiting for the person; silence is
/// longer while a shell command that may rightly be silent is open (docs/knowledge/run-guard.md).
pub struct Limits {
    /// Working time, not time on the clock.
    pub wall: Duration,
    pub stall: Duration,
}

/// The working time one run may take.
pub const WALL: Duration = Duration::from_secs(4 * 3600);
/// The silence one run may keep.
pub const STALL: Duration = Duration::from_secs(5 * 60);

impl Limits {
    /// [`WALL`] and [`STALL`]; tests shorten them with `NEKO_RUN_LIMIT_MS` and `NEKO_RUN_STALL_MS`.
    pub fn from_env() -> Limits {
        let ms = |k: &str, d: Duration| neko_core::dev::var(k).and_then(|v| v.parse().ok()).map_or(d, Duration::from_millis);
        Limits { wall: ms("NEKO_RUN_LIMIT_MS", WALL), stall: ms("NEKO_RUN_STALL_MS", STALL) }
    }
}

/// A task's run while it lives.
pub struct Active {
    pub control: Option<Arc<dyn Control>>,
    pub book: Option<Arc<Mutex<RunBook>>>,
    /// Stop was asked before the agent was up.
    pub cancelled: Arc<AtomicBool>,
    /// The secret this run's hook helper carries ("Ask before risky steps" only).
    pub secret: Option<String>,
    /// The secret this run's own MCP server (`neko-daemon --mcp`) carries: every run has one (docs/knowledge/subagents.md).
    pub mcp_secret: Option<String>,
    /// The person interrupted this run's turn: the run ends as interrupted, and the words that did it start the next (`queue.rs`).
    pub interrupting: bool,
    /// The run's id, chosen when it was asked for (a follow-up's reply names it).
    pub run: neko_protocol::RunId,
    /// The reports the run's first message carries (a wake, or reports that waited when the person wrote). They are settled when the
    /// agent's first model call begins, which is when the model reads them; a run that ends before leaves them waiting.
    pub carried: Vec<neko_core::subagents::WakeRow>,
    /// The CLI has consumed the run's first message (its echo came).
    pub first_read: bool,
    /// Messages written into the running agent and not consumed yet, oldest first: each is settled by its echo alone
    /// (docs/knowledge/runtimes.md, "When a run ends"). What is left when the run ends was not read.
    pub steers: Vec<Steer>,
}

/// One message written into a running agent, until the CLI consumes it.
pub struct Steer {
    /// Its number in the daemon, so it is the one taken off when read.
    pub id: u64,
    pub words: String,
    pub what: Steered,
}

static STEERS: AtomicU64 = AtomicU64::new(1);

impl Steer {
    pub fn new(words: &str, what: Steered) -> Steer {
        Steer { id: STEERS.fetch_add(1, Ordering::Relaxed), words: words.to_owned(), what }
    }
}

/// What a steered message was.
pub enum Steered {
    /// The person's words: the row above the composer that says "Steered" until it is read.
    Person(neko_protocol::QueuedId),
    /// Its kittens' (or crew's, timers') reports, steered in while it worked.
    Wake(Vec<neko_core::subagents::WakeRow>),
}

/// The run that holds a task's slot now, if it is the one with this control.
pub fn same_control(a: &Active, c: &Arc<dyn Control>) -> bool {
    a.control.as_ref().is_some_and(|mine| std::ptr::eq(Arc::as_ptr(mine) as *const (), Arc::as_ptr(c) as *const ()))
}

/// A run, as its MCP server reaches it.
pub struct McpRun {
    pub task: TaskId,
    pub book: Arc<Mutex<RunBook>>,
    pub control: Option<Arc<dyn Control>>,
}

/// The running run whose own MCP server carries `secret`.
pub fn by_mcp_secret(shared: &Shared, secret: &str) -> Option<McpRun> {
    lock(&shared.runs.active).iter().find_map(|(task, a)| match (&a.mcp_secret, &a.book) {
        (Some(s), Some(b)) if crate::files::same_token(s, secret) => Some(McpRun { task: task.clone(), book: b.clone(), control: a.control.clone() }),
        _ => None,
    })
}

/// A run, as its hook helper reaches it.
pub struct HookRun {
    pub task: TaskId,
    pub book: Arc<Mutex<RunBook>>,
    pub control: Option<Arc<dyn Control>>,
}

/// The running run whose hook carries `secret`.
pub fn by_secret(shared: &Shared, secret: &str) -> Option<HookRun> {
    lock(&shared.runs.active).iter().find_map(|(task, a)| match (&a.secret, &a.book) {
        (Some(s), Some(b)) if crate::files::same_token(s, secret) => Some(HookRun { task: task.clone(), book: b.clone(), control: a.control.clone() }),
        _ => None,
    })
}

static HOOK_CALLS: AtomicU64 = AtomicU64::new(1);

/// A number for a hook call that came without a tool-use id.
pub fn next_hook() -> u64 {
    HOOK_CALLS.fetch_add(1, Ordering::Relaxed)
}

/// The runtimes, what was found of them, and the active runs.
pub struct Runs {
    pub runtimes: Vec<Arc<dyn Runtime>>,
    pub active: Mutex<HashMap<TaskId, Active>>,
    /// Side questions being answered (`side.rs`): they count with `active` for how many agents run and for heat, and are not a thread's run.
    pub sides: crate::side::Sides,
    found: Mutex<Option<(Instant, HashMap<String, Detection>)>>,
    pub data_dir: PathBuf,
    pub limits: Limits,
    /// Hook helpers waiting for an answer, by their request id.
    pub hooks: Mutex<HashMap<String, Sender<(Answer, String, Option<serde_json::Value>)>>>,
    /// Run threads still alive (a run's last writes come after it is released): shutdown waits for them before the checkpoint.
    pub threads: Arc<AtomicU64>,
    /// Tasks whose run is being undone or redone: no run starts meanwhile.
    pub undoing: Mutex<std::collections::HashSet<TaskId>>,
    /// Threads that owe a review pass, and the one whose next run is it (`recipes.rs`).
    pub owing: crate::recipes::Owing,
    /// What one checkpoint may take (docs/knowledge/undo.md).
    pub undo_limits: neko_core::checkpoint::Limits,
    /// Threads whose next run is an edited message's (`edit.rs`): the run before the edited one, and so the session it forks.
    pub editing: Mutex<HashMap<TaskId, crate::edit::EditBase>>,
}

impl Runs {
    pub fn new(runtimes: Vec<Arc<dyn Runtime>>, data_dir: PathBuf) -> Runs {
        Runs {
            runtimes,
            active: Mutex::new(HashMap::new()),
            sides: Mutex::new(HashMap::new()),
            found: Mutex::new(None),
            data_dir,
            limits: Limits::from_env(),
            hooks: Mutex::new(HashMap::new()),
            threads: Arc::new(AtomicU64::new(0)),
            undoing: Mutex::new(Default::default()),
            owing: Default::default(),
            undo_limits: neko_core::checkpoint::Limits::from_env(),
            editing: Mutex::new(HashMap::new()),
        }
    }

    /// What was found of each runtime, read again when older than `fresh`.
    pub fn detections(&self, fresh: Duration) -> HashMap<String, Detection> {
        if let Some((at, d)) = lock(&self.found).as_ref()
            && at.elapsed() < fresh
        {
            return d.clone();
        }
        let d: HashMap<String, Detection> = self.runtimes.iter().map(|r| (r.id().to_owned(), r.detect())).collect();
        *lock(&self.found) = Some((Instant::now(), d.clone()));
        d
    }

    /// Settings' list: each runtime Neko runs, then the ones it knows of but cannot run yet. `folder` is the folder whose own
    /// Claude Code settings count too (the newest task's).
    pub fn infos(&self, fresh: Duration, folder: Option<&std::path::Path>) -> Vec<RuntimeInfo> {
        let found = self.detections(fresh);
        let list: Vec<RuntimeInfo> = self
            .runtimes
            .iter()
            .map(|r| {
                let d = found.get(r.id()).cloned().unwrap_or_default();
                RuntimeInfo {
                    id: r.id().to_owned(),
                    name: r.name().to_owned(),
                    found: d.found,
                    version: d.version,
                    signed_in: d.signed_in,
                    login: d.login.map(|l| l.words(vendor(r.id()))),
                    sign_in: r.sign_in_line().to_owned(),
                    install: r.install_line().to_owned(),
                    supported: true,
                    // What its own settings let it do without asking: read, never written.
                    rules: (r.id() == "claude" && d.found).then(|| std::env::var_os("HOME").map(|h| neko_core::claude::rules::summary(std::path::Path::new(&h), folder))).flatten(),
                    effort: d.effort,
                    models: d.models,
                }
            })
            .collect();
        list
    }
}

fn vendor(id: &str) -> &'static str {
    match id {
        "claude" => "Claude",
        "codex" => "ChatGPT",
        "gemini" => "Google",
        _ => "Agent",
    }
}

/// Pushes a run book's changes, answers the runtime's requests and the waiting hooks. Called with the core locked, so events
/// leave in order.
pub fn push(shared: &Shared, task: &TaskId, outs: Vec<Out>, control: Option<&Arc<dyn Control>>) {
    for o in outs {
        match o {
            Out::Change(revision, change) => {
                // A request waiting on the person: a crew thread's tells its Cattain (crew.rs), in the hub's next pass.
                let asks = matches!(&change, Change::PermissionChanged { permission } if permission.state == neko_protocol::PermissionState::Pending);
                shared.broadcast(&ServerMessage::Event { revision, change });
                if asks {
                    crate::subagents::poke(shared);
                }
            }
            Out::Delta { part, text } => shared.stream(task, &ServerMessage::Event { revision: 0, change: Change::PartDelta { task: task.clone(), part, text } }),
            Out::Answer { request, answer } => {
                if let Some(c) = control {
                    let _ = c.answer(&request, answer);
                }
            }
            Out::PersonAnswer { request, allow, answers, message } => {
                if let Some(c) = control {
                    let _ = c.answer_person(&request, allow, &answers, message.as_deref());
                }
            }
            Out::Activity { thinking } => shared.stream(task, &ServerMessage::Event { revision: 0, change: Change::Activity { task: task.clone(), thinking } }),
            Out::HookAnswer { request, answer, why } => {
                if let Some(tx) = lock(&shared.runs.hooks).remove(&request) {
                    let _ = tx.send((answer, why, None));
                }
            }
            Out::HookSend { request, input, why } => {
                if let Some(tx) = lock(&shared.runs.hooks).remove(&request) {
                    let _ = tx.send((Answer::Allow, why, Some(input)));
                }
            }
        }
    }
}

/// A notice outside a run, and the task's new status. `failure`: the kind the person can act on, if it is one ("Needs you").
fn fail_before_run(shared: &Shared, task: &Task, text: String, next: Option<String>, failure: Option<FailureKind>) {
    let mut core = lock(&shared.core);
    let line = neko_core::thread::failure_line(&text);
    if let Ok(outs) = conductor::standalone_notice(&mut core, task, Tone::Error, text, next, failure) {
        push(shared, &task.id, outs, None);
    }
    let now = core.now();
    match core.store.set_task_status(&task.id, TaskStatus::Failed, now) {
        Ok((t, rev)) => shared.broadcast(&ServerMessage::Event { revision: rev, change: Change::TaskUpdated { task: t } }),
        // The store cannot be written (a full disk): every screen still hears that it failed and why, though it is not kept, so the
        // thread never sits there as if nothing had been asked (stress test, 2026-12-13).
        Err(_) => {
            let mut t = core.store.get_task(&task.id).ok().flatten().unwrap_or_else(|| task.clone());
            t.status = TaskStatus::Failed;
            t.thread_status = neko_protocol::ThreadStatus::Failed;
            t.failure_line = line;
            let rev = core.store.revision().unwrap_or(0);
            shared.broadcast(&ServerMessage::Event { revision: rev, change: Change::TaskUpdated { task: t } });
        }
    }
}

/// Why a run could not be written, in the person's words: a full disk says so.
fn store_failed(e: &neko_core::StoreError) -> String {
    let said = e.to_string();
    if said.contains("disk is full") || said.contains("disk I/O") {
        "The disk is full, so Neko could not save this run. Free some space, then send it again.".to_owned()
    } else {
        format!("Neko could not write to its store: {said}.")
    }
}

/// Starts the task's agent on `words` (None: the task's own words, for its first run). Refused when one is already running. Returns
/// the run's id: its row is written a moment later, on the run's own thread, unless the run fails before it can start (a notice says
/// why then).
pub fn start(shared: &Arc<Shared>, task: Task, words: Option<String>) -> Result<neko_protocol::RunId, Reply> {
    start_with(shared, task, words, None, true)
}

/// Starts a run told `words` that the transcript already shows in a part of its own (a brief, `make_cattain`): no person part is written.
pub fn start_shown(shared: &Arc<Shared>, task: Task, words: String) -> Result<neko_protocol::RunId, Reply> {
    start_with(shared, task, Some(words), None, false)
}

/// Wakes a thread with the reports of its subagents: a run that resumes its conversation and is told them (no words of the person's).
pub fn start_wake(shared: &Arc<Shared>, task: Task, wakes: Vec<neko_core::subagents::WakeRow>) -> Result<neko_protocol::RunId, Reply> {
    start_with(shared, task, None, Some(wakes), true)
}

fn start_with(shared: &Arc<Shared>, task: Task, words: Option<String>, wake: Option<Vec<neko_core::subagents::WakeRow>>, shown: bool) -> Result<neko_protocol::RunId, Reply> {
    let cancelled = Arc::new(AtomicBool::new(false));
    let run_id = neko_protocol::RunId(lock(&shared.core).new_id("run"));
    // The reports the run's first message carries: a wake's, or reports that were waiting when the person wrote (they go with the
    // words, so the agent reads them before anything else). Known to the run from the moment it holds the slot, so nothing delivers
    // them again meanwhile; settled when the model first reads (`queue::step_began`); a run that ends before leaves them waiting
    // (docs/knowledge/subagents.md).
    let carried = match &wake {
        Some(w) => w.clone(),
        None => crate::subagents::waiting_reports(shared, &task.id),
    };
    {
        let mut active = lock(&shared.runs.active);
        if active.contains_key(&task.id) {
            return Err(Reply::error(ErrorCode::Busy, "Neko is already working on this thread."));
        }
        if lock(&shared.runs.undoing).contains(&task.id) {
            return Err(Reply::error(ErrorCode::Busy, "Neko is undoing a run of this thread. Send it again in a moment."));
        }
        active.insert(task.id.clone(), Active { control: None, book: None, cancelled: cancelled.clone(), secret: None, mcp_secret: None, interrupting: false, run: run_id.clone(), carried: carried.clone(), first_read: false, steers: Vec::new() });
    }
    // A run works: the Mac stays awake (docs/knowledge/run-guard.md, "Sleep").
    crate::power::poke(shared);
    let s = shared.clone();
    let id = task.id.clone();
    let threads = shared.runs.threads.clone();
    threads.fetch_add(1, Ordering::SeqCst);
    let mine = run_id.clone();
    let spawned = std::thread::Builder::new().name(format!("neko-run-{}", workplace::short_id(&task.id))).spawn(move || {
        run(&s, &task, words, wake, carried, shown, &mine, &cancelled);
        release(&s, &task.id, &cancelled);
        // Words that waited for this run to end start the next one (docs/knowledge/composer.md); then the run is not the last one yet.
        // Otherwise a subagent that ended leaves its report, and the kittens a question came up from hear who has it
        // (docs/knowledge/subagents.md). The thread's status was decided once, before the run let go of its slot.
        // The checks of the run that just ended, when they failed and the agent may try again, send what they said first
        // (docs/knowledge/checks.md): words the person queued come before, and end that chain.
        // Commits the run made are counted against its pull request (docs/knowledge/pull-requests.md).
        crate::pr::after_run(&s, &task.id);
        if !crate::queue::after_run(&s, &task.id) && !crate::checks::followup(&s, &task.id) && !crate::recipes::after_run(&s, &task.id) {
            crate::subagents::ended(&s, &task.id);
        }
        s.runs.threads.fetch_sub(1, Ordering::SeqCst);
    });
    if spawned.is_err() {
        threads.fetch_sub(1, Ordering::SeqCst);
        lock(&shared.runs.active).remove(&id);
        return Err(Reply::error(ErrorCode::Internal, "Neko could not start a thread for this run."));
    }
    Ok(run_id)
}

/// Forgets this run (and only this one: a new run of the task may already be starting), so the task can take a follow-up. Done
/// after the run's final status is written and pushed: a run that ends never writes over one that started after it. Words a screen
/// sends between the two wait as a queued message, which this run starts as soon as it is released (`queue::after_run`).
fn release(shared: &Shared, task: &TaskId, mine: &Arc<AtomicBool>) {
    let mut active = lock(&shared.runs.active);
    if active.get(task).is_some_and(|a| Arc::ptr_eq(&a.cancelled, mine)) {
        active.remove(task);
    }
}

/// Whether Neko starts this run by itself, with no person writing now: a wake (kittens' reports, its crew, a timer, a watch, a standing
/// round), a kitten's run, a round's thread or a crew thread its Cattain started on its first words, and words its Cattain wrote to it.
pub fn started_by_neko(task: &Task, words: Option<&str>, wake: bool) -> bool {
    wake || task.subagent.is_some() || (words.is_none() && (task.round.is_some() || task.started_by.is_some())) || words.is_some_and(|w| neko_core::crew::read_from_cattain(w).is_some())
}

#[allow(clippy::too_many_arguments)]
fn run(shared: &Arc<Shared>, task: &Task, words: Option<String>, wake: Option<Vec<neko_core::subagents::WakeRow>>, carried: Vec<neko_core::subagents::WakeRow>, shown: bool, run_id: &neko_protocol::RunId, cancelled: &Arc<AtomicBool>) {
    // How many tries of checks this run's chain used before it (docs/knowledge/checks.md): none for a run nobody's checks started.
    let used = crate::checks::begin(shared, &task.id);
    // An edited message's run (`edit.rs`): it forks the session before the edited one, whatever came after it.
    let editing = lock(&shared.runs.editing).remove(&task.id);
    // The recipe (docs/knowledge/recipes.md): whether this run is the review pass, and whether it is one the person began (only those are reviewed).
    let is_review = crate::recipes::take_review_mark(shared, &task.id);
    // A review owed by an earlier run that a queued message pre-empted is not owed any more: this run decides afresh.
    crate::recipes::clear(shared, &task.id);
    let build_run = !is_review && crate::recipes::is_build_run(task, words.as_deref(), wake.is_some(), shown);
    let first_run = lock(&shared.core).store.runs_of(&task.id).map(|r| r.is_empty()).unwrap_or(false);
    // The person's words reach the transcript even when the run cannot start, so nothing they sent is lost.
    let keep_words = |w: &Option<String>| {
        if let Some(w) = w.as_ref().filter(|_| shown) {
            person(shared, &task.id, w);
        }
    };
    // Where it works: prepared once, then the same for every follow-up. A subagent in the shared folder works where its parent works
    // (a folder that parent made and keeps); one with a copy of its own has a worktree made for it when it first runs. `owner` is the
    // task whose folder it is.
    let owner = crate::subagents::folder_task(shared, &task.id);
    let own_copy = task.subagent.as_ref().is_some_and(|s| s.placement == neko_protocol::SubPlace::OwnCopy);
    let stored = lock(&shared.core).store.place(&owner);
    let place = match stored {
        // Its folder may have been tidied away after the last run: it comes back first.
        Ok(Some(p)) => workplace::reopen(&shared.runs.data_dir, &owner, &p).map(|()| p),
        _ if own_copy => crate::subagents::copy_place(shared, task),
        _ if task.subagent.is_some() => Err(PlaceError::Other("The thread this kitten belongs to has no folder to work in.".into())),
        _ => workplace::prepare(&shared.runs.data_dir, &task.id, task.folder.as_deref(), &workplace::Placement { in_folder: task.in_folder, from_branch: task.from_branch.clone() }),
    };
    let place: Place = match place {
        Ok(p) => p,
        Err(PlaceError::Gone(f)) => {
            keep_words(&words);
            fail_before_run(shared, task, format!("The folder {f} is gone."), Some("Put it back, or start a new thread with another folder.".into()), Some(FailureKind::FolderMissing));
            return release(shared, &task.id, cancelled);
        }
        Err(PlaceError::Other(why)) => {
            keep_words(&words);
            fail_before_run(shared, task, why, Some("Try again, or start a new thread without a folder.".into()), None);
            return release(shared, &task.id, cancelled);
        }
    };
    {
        let mut core = lock(&shared.core);
        let now = core.now();
        let _ = core.store.set_place(&task.id, &place, now);
    }
    // The thread's own choices (the composer's chips, protocol 30) are read now, so a choice made while the last run ended counts.
    let fresh = lock(&shared.core).store.get_task(&task.id).ok().flatten().unwrap_or_else(|| task.clone());
    // The account this run uses (docs/knowledge/accounts.md) says which runtime it is on: a Codex account is a thread on Codex (docs/knowledge/codex.md).
    let wanted = crate::accounts::resolve(shared, &fresh);
    let runtime_id = crate::accounts::runtime_for(shared, &fresh);
    let settings = lock(&shared.core).store.settings().unwrap_or(neko_protocol::Settings { runtime: "claude".into(), permission_mode: Default::default(), own_mcp: false, queue_first: false, ask_first_subagent: false, mac_may_sleep: false, resume_after_restart: false, settle_after_done: false });
    let Some(runtime) = shared.runs.runtimes.iter().find(|r| r.id() == runtime_id).cloned() else {
        keep_words(&words);
        fail_before_run(shared, task, format!("Neko cannot run {runtime_id} yet."), Some("Choose Claude Code in Settings (⌘,), then send a follow-up.".into()), None);
        return release(shared, &task.id, cancelled);
    };
    let detected = shared.runs.detections(Duration::from_secs(60)).remove(runtime.id()).unwrap_or_default();
    let who = Who {
        id: runtime.id().to_owned(),
        name: runtime.name().to_owned(),
        sign_in: runtime.sign_in_line().to_owned(),
        install: runtime.install_line().to_owned(),
        pricing: detected.login.as_ref().map_or(Pricing::Unknown, |l| l.pricing()),
    };
    let early = if !detected.found {
        Some(Failure::NotInstalled)
    } else if detected.signed_in == Some(false) {
        Some(Failure::NotSignedIn)
    } else {
        None
    };
    // Only a session the CLI itself said it was in at a run's start is resumed: a run's session is written from its CLI's own start,
    // never before (docs/knowledge/runtimes.md, "A lost session").
    // Versions an edit replaced are not the conversation: their sessions are never resumed (`neko_protocol::edits`).
    let resume = {
        let core = lock(&shared.core);
        let old = neko_protocol::edits::superseded(&core.store.parts_of(&task.id).unwrap_or_default());
        core.store.runs_of(&task.id).ok().and_then(|runs| neko_protocol::edits::newest_session(&runs, &old))
    };
    // The edited message's run resumes the session before the edited run (a fork of it), or starts fresh when that was the first message.
    let (resume, edit_fork) = match &editing {
        Some(e) => (e.session.clone(), e.session.is_some()),
        None => (resume, false),
    };
    // A forked thread's first run (docs/knowledge/side-and-fork.md): until one of its runs has a conversation of its own, it forks the
    // conversation it was made from (`--resume <that session> --fork-session`) or, from a summary, starts fresh; what the fork wants the
    // agent to know goes before the person's first words.
    let pending_fork = if resume.is_none() { lock(&shared.core).store.fork_of(&task.id).ok().flatten() } else { None };
    let forking = edit_fork || pending_fork.as_ref().is_some_and(|f| f.session.is_some());
    let resume = resume.or_else(|| pending_fork.as_ref().and_then(|f| f.session.clone()));
    // What the task's cat hands this run, read from its folder now (docs/knowledge/cats.md): RULES.md to a Cattain's own thread,
    // CREW.md to its crew. The run records the version. A Cattain's own thread runs with its access and model, and may read its project.
    let handed = match crate::cattains::handed(shared, task) {
        Ok(h) => h,
        Err(why) => {
            keep_words(&words);
            fail_before_run(shared, task, why, Some("Try again in a moment.".into()), None);
            return release(shared, &task.id, cancelled);
        }
    };
    // A question it had put is answered by this run's words: the kittens it came up from are told who has it now.
    let asked_before = lock(&shared.core).store.newest_ask(&task.id).ok().flatten().map(|a| a.chain).unwrap_or_default();
    let own = handed.as_ref().filter(|h| h.own);
    // Everything else a Cattain hands (its crew, and kittens working for it or its crew) never has more access than the Cattain.
    // The account is the thread's own choice, else its cat's, its project's, else the runtime's default one, pinned on the thread by its first
    // run. One that the CLI says is signed out fails before anything starts, for that account alone.
    if let Some(name) = crate::accounts::signed_out(shared, &wanted) {
        keep_words(&words);
        fail_before_run(shared, task, format!("{name} has no sign-in yet."), Some("Sign it in under Settings \u{25b8} Accounts, then send a follow-up.".into()), None);
        return release(shared, &task.id, cancelled);
    }
    let (account_id, config_dir) = crate::accounts::pin_for_run(shared, &fresh);
    // When the account is not the one the conversation lives in, this run starts a session of its own on the new account, told what was
    // done so far; a run on the same account resumes as always (docs/knowledge/accounts.md, "Continuing on another account").
    let handoff = crate::accounts::handoff(shared, &fresh, resume.as_deref(), runtime.id(), &account_id);
    let (resume, forking) = if handoff.is_some() { (None, false) } else { (resume, forking) };
    let person_mode = crate::choices::thread_mode(shared, &fresh, settings.permission_mode);
    // What the thread has, for the runs Neko starts by itself in it: Settings' Full access counts, and so does the thread's own.
    let base = if crate::choices::thread_of(shared, &fresh).choices.access.is_some() { person_mode } else { settings.permission_mode };
    // A run Neko starts by itself (a round's, a crew thread its Cattain started or wrote to, a wake, a kitten) runs in the Cattain's mode
    // for runs while the person is away: "Ask before risky steps" unless its Profile says otherwise (Full access when Settings say so),
    // and never wider than the same thread's own (docs/knowledge/permissions.md, "Runs Neko starts by itself").
    let mode = if let (Some(own), true) = (fresh.choices.access, task.subagent.is_some()) {
        // A kitten told to have less than its thread has it (`start_subagent` with an `access`), never more.
        own.narrower(person_mode)
    } else if started_by_neko(task, words.as_deref(), wake.is_some()) {
        neko_protocol::cats::away_mode(base, handed.as_ref().and_then(|h| h.cat.away), person_mode)
    } else {
        person_mode
    };
    // A model belongs to one runtime: a cat's model is a Claude alias, so a thread of it on another runtime has the runtime's own default.
    let model = fresh.choices.model.clone().or_else(|| own.filter(|_| runtime.id() == "claude").and_then(|h| h.cat.model.clone()));
    let effort = fresh.choices.effort.map(|e| e.flag().to_owned());
    let read_too = handed.as_ref().map(|h| lock(&shared.core).read_too(h)).unwrap_or_default();
    let begun = {
        let mut core = lock(&shared.core);
        let r = RunBook::begin(&mut core, &task.id, who.clone(), place.clone(), mode, Some(run_id.clone()), words.as_deref().filter(|_| shown), handed.as_ref());
        r.map(|(book, outs)| {
            push(shared, &task.id, outs, None);
            book
        })
    };
    let book = match begun {
        Ok(b) => b,
        Err(e) => {
            fail_before_run(shared, task, store_failed(&e), None, None);
            return release(shared, &task.id, cancelled);
        }
    };
    // The run records its account: a later run on another account cannot resume this one's conversation. The switch is one quiet line.
    {
        let mut core = lock(&shared.core);
        let _ = core.store.set_run_account(&run_id, &account_id);
        if let Some(h) = &handoff
            && let Ok(outs) = conductor::standalone_notice(&mut core, task, Tone::Info, format!("Continued on {}", h.to), None, None)
        {
            drop(core);
            push(shared, &task.id, outs, None);
        }
    }
    crate::subagents::touch_chain(shared, task, &asked_before);
    let mut book = book;
    book.set_read_too(read_too.clone());
    let book = Arc::new(Mutex::new(book));
    let run_id = lock(&book).run.id.clone();
    // The run's plugin config lives until the agent has ended, and goes before the run is finalised: a thread seen as done never has its
    // config folder still on disk (a race the tests saw under load, when the folder was only dropped as this function returned).
    let plugin_slot: Mutex<Option<crate::plugins::RunFiles>> = Mutex::new(None);
    let finish = |outcome: Outcome| {
        // The agent has ended: its config (and the secrets in it) goes now, before the run can be seen as done.
        drop(plugin_slot.lock().ok().and_then(|mut g| g.take()));
        // The project's own checks, when the run ended well and changed files (docs/knowledge/checks.md): before the changes are counted
        // and the end checkpoint is taken, so what a formatter wrote belongs to the run.
        let mut outcome = outcome;
        let (mut checks_rest, mut checks_gave_up) = (false, false);
        if outcome == Outcome::Done && lock(&book).run.ask.is_none() && !cancelled.load(Ordering::SeqCst) {
            if let Some(c) = crate::checks::after_agent(shared, task, &owner, &place, &run_id, used, cancelled) {
                if c.quitting {
                    // The daemon is stopping: what was said is written and the run is left for the quit to mark interrupted.
                    let mut b = lock(&book);
                    let mut core = lock(&shared.core);
                    let now = core.now();
                    if let Ok(outs) = b.save_words(&mut core, now) {
                        push(shared, &task.id, outs, None);
                    }
                    drop(core);
                    drop(b);
                    return release(shared, &task.id, cancelled);
                }
                if c.stopped {
                    outcome = Outcome::Stopped;
                }
                (checks_rest, checks_gave_up) = (c.rests, c.gave_up);
            }
        }
        // Build, then review: a run the person began that ended well with changes owes one review pass; the thread rests until it starts.
        let review_owed = build_run && outcome == Outcome::Done && !checks_rest && !checks_gave_up && lock(&book).run.ask.is_none() && !cancelled.load(Ordering::SeqCst) && crate::recipes::owe(shared, task, &owner, &place, &run_id);
        let changes = workplace::changes(&place);
        // The end checkpoint, before anything can be tidied away or a follow-up start (docs/knowledge/undo.md).
        crate::undo::at_end(shared, &task.id, &run_id);
        // A worktree or scratch folder with nothing in it goes now, before a follow-up can start (it makes it again). Not while a
        // subagent still works in it, nor while a timer or watch waits on it (docs/knowledge/waits.md), and never a subagent's: the folder is its thread's.
        let shares = task.subagent.as_ref().is_some_and(|s| s.placement == neko_protocol::SubPlace::Shared);
        let tidied = if shares || crate::subagents::has_live_subagents(shared, &task.id) || crate::waits::has_waits(&lock(&shared.core), &task.id) { workplace::Tidied::Kept } else { workplace::tidy(&shared.runs.data_dir, &task.id, &place) };
        crate::undo::after_run(shared, &task.id, matches!(tidied, workplace::Tidied::Removed { .. }) && place.branch.is_some());
        // What the agent did not read: the person's steers come back above the composer (queued after a run that ended well, held as
        // "Not read" after a stop or a failure); reports it did not read stay waiting (docs/knowledge/composer.md).
        let well = matches!(outcome, Outcome::Done | Outcome::Interrupted);
        let (unread, reports) = crate::queue::take_unread(shared, &task.id, cancelled);
        if reports && matches!(outcome, Outcome::Failed(_)) {
            crate::subagents::hold_reports(shared, &task.id, &run_id);
        }
        // One final status, decided here and written before the run lets go of its slot: Waiting when the thread still waits on its
        // kittens, an unread report, its crew, a timer or a watch; a question a kitten put to it and it left unanswered goes up as its
        // own (docs/knowledge/subagents.md).
        let ended_well = outcome == Outcome::Done;
        let passed_up = if ended_well { crate::subagents::unanswered_question(shared, task) } else { None };
        let rests = ended_well && (checks_rest || review_owed || crate::subagents::waits_on_anything(shared, task));
        let mut b = lock(&book);
        if b.run.ask.is_none()
            && let Some(ask) = passed_up
        {
            b.run.ask = Some(ask);
        }
        let mut core = lock(&shared.core);
        let now = core.now();
        if let Ok(outs) = b.finish(&mut core, outcome, changes, now, rests) {
            push(shared, &task.id, outs, None);
        }
        // Checks that failed a third time: the thread did not finish, and Needs you says so.
        if checks_gave_up && let Ok((t, rev)) = core.store.set_task_status(&task.id, TaskStatus::Failed, now) {
            shared.broadcast(&ServerMessage::Event { revision: rev, change: Change::TaskUpdated { task: t } });
        }
        drop(core);
        drop(b);
        crate::queue::put_back(shared, &task.id, &unread, well);
        release(shared, &task.id, cancelled);
        // What the Cattain wrote in its folder during the run (NOTES.md, DIGEST.md) reaches every screen now.
        if let Some(h) = own {
            crate::cattains::look(shared, &h.cat.id);
        }
    };
    if let Some(f) = early {
        return finish(Outcome::Failed(f));
    }
    if cancelled.load(Ordering::SeqCst) {
        return finish(Outcome::Stopped);
    }
    // Asking before risky steps, the run's hook helper reaches the daemon with a secret of its own.
    // The helper is this binary (`NEKO_HOOK_HELPER` names another in a debug build, for tests); the runtime refuses to start without it.
    let helper = neko_core::dev::var_os("NEKO_HOOK_HELPER").map(PathBuf::from).or_else(|| std::env::current_exe().ok()).unwrap_or_default();
    // Every mode has the link: the Outbox's tools reach the hook in all of them (docs/knowledge/outbox.md); the runtime uses it only when
    // the mode asks about every step or the run has plugins that send.
    let hook = crate::files::random_hex(32).ok().map(|secret| HookLink { port: shared.port, secret, helper });
    if mode == PermissionMode::Ask && hook.is_none() {
        return finish(Outcome::Failed(Failure::Crashed { code: None, words: "Neko could not make a secret for this run's hook.".into() }));
    }
    if let Some(a) = lock(&shared.runs.active).get_mut(&task.id) {
        a.secret = hook.as_ref().map(|h| h.secret.clone());
        a.book = Some(book.clone());
    }
    // Undo (docs/knowledge/undo.md): runs the person undid cannot be redone after this one starts, and the agent hears first that
    // they were undone. Then the start checkpoint, before the agent can touch anything.
    let told = crate::undo::before_run(shared, &task.id, editing.as_ref().map(|e| &e.from));
    crate::undo::at_start(shared, &task.id, &owner, &run_id, &place);
    let said = match &wake {
        Some(wakes) => neko_core::subagents::wake_message(wakes, task.subagent.is_some()),
        None => words.clone().unwrap_or_else(|| task.words.clone()),
    };
    // `/plan <message>`: the person's own words run once in plan mode, the message without the command; the transcript keeps what was typed.
    let (said, plan) = if wake.is_none() && !started_by_neko(task, words.as_deref(), false) { crate::choices::split_plan(&said) } else { (said, false) };
    // Plan, build, review: the thread's first run is a plan the person approves (the same run builds after the approval).
    let plan = plan || crate::recipes::plans_first(shared, task, build_run, first_run);
    // Reports that waited for the person's words go with them, after them.
    let said = match (&wake, carried.is_empty()) {
        (None, false) => format!("{said}\n\n{}", neko_core::subagents::wake_message(&carried, task.subagent.is_some())),
        _ => said,
    };
    let said = match told {
        Some(line) => format!("{line}\n\n{said}"),
        None => said,
    };
    // How the person answered the cats this thread's agent suggested, told once.
    let said = match crate::cattains::news(shared, task) {
        Some(line) => format!("{line}\n\n{said}"),
        None => said,
    };
    let said = match &handoff {
        Some(h) => format!("{}\n\n{said}", h.context),
        None => said,
    };
    let said = match pending_fork.as_ref().and_then(|f| f.context.as_deref()) {
        Some(context) => neko_core::forks::first_words(Some(context), &said),
        None => said,
    };
    // The cat's block is text for the agent only: the mode and the hook above come from Settings and the Cattain's Profile, never from
    // the words. After it, what Neko tells every agent about subagents, and a subagent's own few lines (docs/knowledge/subagents.md).
    let cat_block = handed.as_ref().map(|h| lock(&shared.core).block_for(h));
    let thread_title = task.subagent.as_ref().and_then(|s| lock(&shared.core).store.get_task(&s.root).ok().flatten()).map(|t| t.title);
    let instructions = crate::recipes::instructions(shared, Some(neko_core::subagents::instructions(cat_block.as_deref(), task.subagent.as_ref().zip(thread_title.as_deref()).map(|(s, t)| (s.number.as_str(), t, s.branch.as_deref())))));
    // This run's own MCP server finds the daemon with a secret made for this run alone.
    let mcp_helper = neko_core::dev::var_os("NEKO_MCP_HELPER").map(PathBuf::from).or_else(|| std::env::current_exe().ok()).unwrap_or_default();
    let Some(mcp_secret) = crate::files::random_hex(32).ok() else {
        return finish(Outcome::Failed(Failure::Crashed { code: None, words: "Neko could not make a secret for this run's tools.".into() }));
    };
    if !neko_core::find::executable(&mcp_helper) {
        return finish(Outcome::Failed(Failure::Crashed { code: None, words: "Neko could not find its own tool server, so the run did not start.".into() }));
    }
    if let Some(a) = lock(&shared.runs.active).get_mut(&task.id) {
        a.mcp_secret = Some(mcp_secret.clone());
    }
    // The plugins this cat may use, approved as they are now, in a config for this run alone; it goes when this function returns, which
    // is when the run ends (docs/knowledge/plugins.md). A plugin's tool asks through the same route as every other tool.
    let link = neko_core::runtime::McpLink { port: shared.port, secret: mcp_secret };
    let plugin_files = crate::plugins::for_run(shared, &shared.runs.data_dir, &handed.as_ref().map_or_else(|| task.cat.clone().unwrap_or_default(), |h| h.cat.id.clone()), &task.workspace, &run_id.0, &mcp_helper, &link);

    // Codex is given Neko's own tools (the kittens) and nothing else: a plugin's tools, and the Outbox that holds the ones that send, work through
    // Claude Code's hook, which Codex has not. Said in the thread, so nothing is quietly missing (docs/knowledge/codex.md).
    let on_claude = runtime.id() == "claude";
    let mut left_out = plugin_files.left_out.clone();
    if !on_claude && !plugin_files.names.is_empty() {
        left_out.push(format!("Plugins do not work on {} yet: {} {} left out of this run.", runtime.name(), plugin_files.names.join(", "), if plugin_files.names.len() == 1 { "was" } else { "were" }));
    }
    let (plugin_names, outbox) = if on_claude { (plugin_files.names.clone(), plugin_files.outbox.clone()) } else { (Vec::new(), Vec::new()) };
    {
        let mut b = lock(&book);
        b.set_plugins(plugin_names);
        b.set_outbox(outbox.clone(), started_by_neko(task, words.as_deref(), wake.is_some()));
        for words in &left_out {
            let mut core = lock(&shared.core);
            if let Ok(outs) = conductor::standalone_notice(&mut core, task, Tone::Warning, words.clone(), None, None) {
                push(shared, &task.id, outs, None);
            }
        }
    }
    let disallowed: Vec<String> = if task.subagent.as_ref().is_some_and(|s| s.placement == neko_protocol::SubPlace::Shared) { neko_core::subagents::SHARED_READ_ONLY.iter().map(|s| (*s).to_owned()).collect() } else { Vec::new() };
    let spec = StartSpec { words: said, workdir: PathBuf::from(&place.workdir), resume, mode, hook, instructions, mcp_config: plugin_files.config.clone(), own_mcp: settings.own_mcp, model, add_dirs: read_too, disallowed, effort, plan, fork: forking, outbox, config_dir };
    // From here the run owns its plugin config; `finish` drops it, and so does leaving this function by any other road.
    if let Ok(mut slot) = plugin_slot.lock() {
        *slot = Some(plugin_files);
    }
    let mut started = match runtime.start(spec.clone()) {
        Ok(s) => s,
        Err(f) => return finish(Outcome::Failed(f)),
    };
    let mut control = started.control.clone();
    // Whether the CLI said which session it is in: a resume it could not make fails before that (docs/knowledge/runtimes.md).
    let mut in_session = false;
    if let Some(a) = lock(&shared.runs.active).get_mut(&task.id) {
        a.control = Some(control.clone());
        a.book = Some(book.clone());
    }
    if cancelled.load(Ordering::SeqCst) {
        control.stop();
    }
    // The wall limit counts working time only: each pass adds the time since the last one, unless the run was waiting for the person
    // (docs/knowledge/run-guard.md). The silence limit counts from the last thing the CLI said, and waits longer while a call that may
    // rightly be silent is open (`quiet`: a shell command's own limit and a minute).
    let mut worked = Duration::ZERO;
    let mut last_pass = Instant::now();
    let mut heard = Instant::now();
    let mut quiet = Duration::ZERO;
    let mut limit: Option<Failure> = None;
    // Claude Code is trying a busy provider again: since when (for "over 41 s" on the card), and whether screens were told.
    let mut retry_since: Option<Instant> = None;
    let mut retrying = false;
    // The daemon is stopping (`stop_all` ended the agent through the run guard): every word the person saw is written now, and the
    // run is left for the quit to mark interrupted (`interrupted_at_quit`), so a follow-up resumes it.
    let quit = || {
        let mut b = lock(&book);
        let mut core = lock(&shared.core);
        let now = core.now();
        if let Ok(outs) = b.save_words(&mut core, now) {
            push(shared, &task.id, outs, None);
        }
        release(shared, &task.id, cancelled);
    };
    loop {
        let ev = match started.events.recv_timeout(Duration::from_secs(1)) {
            Ok(ev) => {
                heard = Instant::now();
                Some(ev)
            }
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) if shared.stopping.load(Ordering::SeqCst) => return quit(),
            Err(RecvTimeoutError::Disconnected) => {
                finish(limit.take().map_or(Outcome::Failed(Failure::Crashed { code: None, words: String::new() }), Outcome::Failed));
                return;
            }
        };
        if let Some(neko_core::runtime::AgentEvent::Alive { quiet_ms }) = &ev {
            quiet = Duration::from_millis(quiet_ms.unwrap_or(0));
        }
        let mut b = lock(&book);
        let now = Instant::now();
        let since = now.saturating_duration_since(last_pass);
        last_pass = now;
        // Waiting for the person is neither a stall nor work.
        if b.waiting() {
            heard = now;
        } else {
            worked += since;
        }
        if limit.is_none() {
            if worked >= shared.runs.limits.wall {
                limit = Some(Failure::TimedOut);
                control.stop();
            } else if heard.elapsed() >= shared.runs.limits.stall.max(quiet) {
                limit = Some(Failure::Stalled);
                control.stop();
            }
        }
        // Anything but another retry ends the retrying screens were told about (the run went on, or ended).
        if retrying && !matches!(ev, Some(neko_core::runtime::AgentEvent::Retrying { .. } | neko_core::runtime::AgentEvent::Alive { .. }) | None) {
            retrying = false;
            shared.stream(&task.id, &ServerMessage::Event { revision: 0, change: Change::Retrying { task: task.id.clone(), retry: None } });
        }
        match ev {
            Some(neko_core::runtime::AgentEvent::Retrying { attempt, max, delay_ms, .. }) => {
                retry_since.get_or_insert_with(Instant::now);
                retrying = true;
                drop(b);
                shared.stream(&task.id, &ServerMessage::Event { revision: 0, change: Change::Retrying { task: task.id.clone(), retry: Some(neko_protocol::RetryNote { attempt, max, delay_ms }) } });
            }
            // That it is alive is counted above; nothing else comes of it.
            Some(neko_core::runtime::AgentEvent::Alive { .. }) => {}
            Some(neko_core::runtime::AgentEvent::Finished(_)) if shared.stopping.load(Ordering::SeqCst) => {
                drop(b);
                return quit();
            }
            // The conversation it was to resume is gone (Claude Code no longer has it): a new session starts at once, told in short
            // what was said, and the transcript says so in one quiet line. The run goes on; the next one resumes the new session.
            Some(neko_core::runtime::AgentEvent::Finished(o)) if !in_session && spec.resume.is_some() && lost_session(&o) && !cancelled.load(Ordering::SeqCst) && limit.is_none() => {
                drop(b);
                eprintln!("neko-daemon: Claude Code no longer has the session this thread resumed; starting a new one");
                {
                    let mut core = lock(&shared.core);
                    if let Ok(outs) = conductor::standalone_notice(&mut core, task, Tone::Info, format!("Started a new {} session", who.name), None, None) {
                        push(shared, &task.id, outs, None);
                    }
                }
                let summary = lock(&shared.core).store.parts_of(&task.id).map(|p| earlier(&task.words, &p, &run_id)).unwrap_or_default();
                let mut fresh = spec.clone();
                fresh.resume = None;
                fresh.words = if summary.is_empty() { spec.words.clone() } else { format!("{summary}\n\n{}", spec.words) };
                started = match runtime.start(fresh) {
                    Ok(s) => s,
                    Err(f) => return finish(Outcome::Failed(f)),
                };
                control = started.control.clone();
                if let Some(a) = lock(&shared.runs.active).get_mut(&task.id).filter(|a| Arc::ptr_eq(&a.cancelled, cancelled)) {
                    a.control = Some(control.clone());
                    a.first_read = false;
                }
                in_session = true;
                heard = Instant::now();
            }
            Some(neko_core::runtime::AgentEvent::Finished(o)) => {
                drop(b);
                // A run the limits ended failed with that reason, not "stopped".
                // One the person ended to say something else is interrupted, not stopped (unless they also pressed Stop).
                let interrupted = lock(&shared.runs.active).get(&task.id).is_some_and(|a| a.interrupting) && !cancelled.load(Ordering::SeqCst);
                // Ended by a stop or a limit, it may have left git's index lock behind (a `git commit` cut off): a lock no live process
                // holds goes now, before the end checkpoint needs git (docs/knowledge/run-guard.md).
                if o == Outcome::Stopped {
                    crate::gitlock::clear_stale(shared, &task.id, std::path::Path::new(&place.workdir));
                }
                // Busy, it says how long it kept trying: from the first retry to its end.
                let o = match o {
                    Outcome::Failed(Failure::Busy { tries, secs: None, model }) => Outcome::Failed(Failure::Busy { tries, secs: retry_since.map(|t| t.elapsed().as_secs()), model }),
                    o => o,
                };
                finish(match (limit.take(), o) {
                    (Some(f), Outcome::Stopped) => Outcome::Failed(f),
                    (None, Outcome::Stopped) if interrupted => Outcome::Interrupted,
                    (_, o) => o,
                });
                return;
            }
            Some(neko_core::runtime::AgentEvent::StepBegan) => {
                drop(b);
                crate::queue::step_began(shared, task, &run_id);
            }
            Some(neko_core::runtime::AgentEvent::StepEnded) => {}
            Some(neko_core::runtime::AgentEvent::Consumed { text }) => {
                drop(b);
                crate::queue::consumed(shared, task, &run_id, &text);
            }
            Some(neko_core::runtime::AgentEvent::RateLimit { status, resets_at, windows }) => {
                crate::subagents::rate_limit(shared, &status, resets_at);
                crate::usage::limits_reported(shared, &account_id, &windows);
            }
            Some(neko_core::runtime::AgentEvent::Unchecked { tool_use }) => {
                // Claude Code ran a step our hook could not check. Asking before risky steps, that run stops now.
                if mode == PermissionMode::Ask && limit.is_none() {
                    limit = Some(Failure::Unchecked { step: tool_use.as_deref().and_then(|t| b.step_words(t)) });
                    control.kill();
                }
            }
            Some(ev) => {
                if matches!(&ev, neko_core::runtime::AgentEvent::Started { session: Some(_), .. }) {
                    in_session = true;
                }
                let mut core = lock(&shared.core);
                let now = core.now();
                if let Ok(outs) = b.on(&mut core, ev, now) {
                    push(shared, &task.id, outs, Some(&control));
                }
            }
            None => {
                let mut core = lock(&shared.core);
                let now = core.now();
                if let Ok(outs) = b.tick(&mut core, now) {
                    push(shared, &task.id, outs, Some(&control));
                }
            }
        }
    }
}

/// Whether a run ended because the CLI could not resume the conversation it was given: Claude Code says "No conversation found with
/// session ID: …" and exits before its start.
fn lost_session(o: &Outcome) -> bool {
    let said = match o {
        Outcome::Failed(Failure::Crashed { words, .. } | Failure::Reported(words)) => words,
        _ => return false,
    };
    said.to_lowercase().contains("no conversation found")
}

/// The longest summary of a thread a new session is told (its earlier session lost), and the most one message gives it.
const EARLIER_LIMIT: usize = 6_000;
const EARLIER_EACH: usize = 600;

/// What was said in a thread before this run, in short, for a new session told it in place of a conversation Claude Code lost: the
/// thread's first words (`first`, the task's own), then the person's words and the agent's, newest kept, each cut, built from Neko's
/// own parts (no model).
pub fn earlier(first: &str, parts: &[neko_protocol::Part], this_run: &neko_protocol::RunId) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut size = 0;
    let said = parts.iter().filter(|p| p.run.as_ref() != Some(this_run)).filter_map(|p| match &p.body {
        neko_protocol::PartBody::Person { text } => Some(("The person", text.as_str())),
        neko_protocol::PartBody::Agent { text, .. } if !text.trim().is_empty() => Some(("You", text.as_str())),
        _ => None,
    });
    // The first run is told the thread's own words, which no part holds.
    let opening = (!first.trim().is_empty() && !parts.iter().any(|p| matches!(&p.body, neko_protocol::PartBody::Person { text } if text.trim() == first.trim()))).then_some(("The person", first));
    let all: Vec<(&str, &str)> = opening.into_iter().chain(said).collect();
    for (who, text) in all.into_iter().rev() {
        let mut t: String = text.trim().chars().take(EARLIER_EACH).collect();
        if t.len() < text.trim().len() {
            t.push('…');
        }
        let line = format!("{who}: {t}");
        if size + line.len() > EARLIER_LIMIT {
            break;
        }
        size += line.len();
        lines.push(line);
    }
    if lines.is_empty() {
        return String::new();
    }
    lines.reverse();
    format!(
        "<neko-earlier>\nClaude Code no longer has this thread's earlier conversation, so this is a new session. What was said before, in short, oldest first:\n\n{}\n</neko-earlier>",
        lines.join("\n\n")
    )
}

fn person(shared: &Shared, task: &TaskId, words: &str) {
    let mut core = lock(&shared.core);
    if let Ok(outs) = conductor::person_part(&mut core, task, words) {
        push(shared, task, outs, None);
    }
}

/// Stops the task's agent. Fine when none is running.
pub fn stop(shared: &Arc<Shared>, task: &TaskId) -> Reply {
    if let Some(a) = lock(&shared.runs.active).get(task) {
        a.cancelled.store(true, Ordering::SeqCst);
        if let Some(c) = &a.control {
            c.stop();
        }
    }
    // Everything it started stops with it, and a thread that only waits is stopped (docs/knowledge/subagents.md).
    crate::subagents::stop_tree(shared, task);
    Reply::Ok
}

/// Stop was pressed: the requests this task's run has waiting expire at once (`Book::expire_waiting`).
pub fn expire_waiting(shared: &Shared, task: &TaskId) {
    let Some(book) = lock(&shared.runs.active).get(task).and_then(|a| a.book.clone()) else { return };
    let control = lock(&shared.runs.active).get(task).and_then(|a| a.control.clone());
    let mut b = lock(&book);
    let mut core = lock(&shared.core);
    let now = core.now();
    if let Ok(outs) = b.expire_waiting(&mut core, now) {
        drop(core);
        push(shared, task, outs, control.as_ref());
    }
}

/// The person's answer to a request, with what they picked for Claude Code's `AskUserQuestion` (`answers`) or their note when they
/// sent its plan back (`note`).
pub fn answer_with(shared: &Shared, perm: &PermissionId, d: Decision, answers: &[neko_protocol::QuestionAnswer], note: Option<&str>) -> Reply {
    let Ok(Some(p)) = lock(&shared.core).store.get_permission(perm) else { return Reply::error(ErrorCode::NotFound, "There is no such request.") };
    // A draft card is the person's own to send or skip, with its own request (`answer_draft`): no ordinary answer, an "allow" from a
    // notification or a key among them, sends it.
    if p.draft.is_some() {
        return Reply::error(ErrorCode::Refused, "A draft is answered with Send or Skip on its own card.");
    }
    let (book, control) = match lock(&shared.runs.active).get(&p.task) {
        Some(Active { book: Some(b), control, .. }) => (b.clone(), control.clone()),
        _ => return Reply::error(ErrorCode::AlreadyAnswered, "This request has expired: its run has ended."),
    };
    let mut b = lock(&book);
    let mut core = lock(&shared.core);
    let now = core.now();
    match b.answer_with(&mut core, perm, d, answers, note, now) {
        Ok(outs) => {
            push(shared, &p.task, outs, control.as_ref());
            Reply::Ok
        }
        Err(AnswerError::NotFound) => Reply::error(ErrorCode::NotFound, "There is no such request."),
        Err(AnswerError::Settled) => Reply::error(ErrorCode::AlreadyAnswered, "This request was already answered."),
        Err(AnswerError::Behind | AnswerError::TooLong | AnswerError::IsDraft) => Reply::error(ErrorCode::Refused, "A draft is answered with Send or Skip on its own card."),
        Err(AnswerError::Store(e)) => Reply::error(ErrorCode::Internal, e.to_string()),
    }
}

/// Removes a task: refused while its agent works, and when its folder holds unsaved work (nothing is deleted then).
pub fn remove_task(shared: &Shared, task: &TaskId) -> Reply {
    if lock(&shared.runs.active).contains_key(task) {
        return Reply::error(ErrorCode::Busy, "Neko is working on this thread. Stop it first.");
    }
    let found = match lock(&shared.core).store.get_task(task) {
        Ok(Some(t)) => t,
        Ok(None) => return Reply::error(ErrorCode::NotFound, "There is no such thread."),
        Err(e) => return Reply::error(ErrorCode::Internal, e.to_string()),
    };
    if found.subagent.is_some() {
        return Reply::error(ErrorCode::Refused, "A kitten goes with its thread. Remove the thread to remove it.");
    }
    if found.cattain {
        return Reply::error(ErrorCode::Refused, format!("This is {}'s own thread. Retire {} in its Profile instead.", found.title, found.title));
    }
    // Its subagents go with it, once none of them works (their folder is the thread's).
    let below = lock(&shared.core).store.subagents_of(task).unwrap_or_default();
    if below.iter().any(|t| lock(&shared.runs.active).contains_key(&t.id) || t.is_live_subagent() && t.status != TaskStatus::Waiting) {
        return Reply::error(ErrorCode::Busy, "A kitten of this thread is still working. Stop the thread first.");
    }
    // A kitten's own copy goes with it when nothing in it is unsaved; a copy with uncommitted work stops the removal (nothing is
    // deleted then), and its branch keeps its commits in the repository.
    for t in below.iter().filter(|t| t.subagent.as_ref().is_some_and(|s| s.placement == neko_protocol::SubPlace::OwnCopy)) {
        let place = lock(&shared.core).store.place(&t.id).ok().flatten();
        if let Some(p) = &place
            && let Err(why) = workplace::remove_place(&shared.runs.data_dir, &t.id, p)
        {
            return Reply::error(ErrorCode::UnsavedWork, format!("{} has work that is not saved. {why}", t.subagent_name().unwrap_or_default()));
        }
    }
    for t in &below {
        crate::undo::forget_task(shared, &t.id, None);
        let mut core = lock(&shared.core);
        let now = core.now();
        let _ = core.store.delete_wakes_of_task(&t.id);
        if let Ok(revision) = core.store.delete_task(&t.id, now) {
            shared.broadcast(&ServerMessage::Event { revision, change: Change::TaskRemoved { task: t.id.clone() } });
        }
    }
    let _ = lock(&shared.core).store.delete_wakes_of_task(task);
    let _ = lock(&shared.core).store.delete_waits_of_task(task);
    crate::pr::forget_task(shared, task);
    let _ = lock(&shared.core).store.delete_queue_of_task(task);
    // Its terminals end first: a shell in a folder about to be deleted must not outlive it (docs/knowledge/terminal.md).
    crate::terminals::end_task(shared, task);
    let place = lock(&shared.core).store.place(task).ok().flatten();
    if let Some(p) = &place
        && let Err(why) = workplace::remove_place(&shared.runs.data_dir, task, p)
    {
        return Reply::error(ErrorCode::UnsavedWork, why);
    }
    // Its checkpoints go with it: Neko's refs in the repository, its shadow repository.
    crate::undo::forget_task(shared, task, place.as_ref());
    let mut core = lock(&shared.core);
    // A run may have started meanwhile (a follow-up from another screen): then nothing is removed.
    if lock(&shared.runs.active).contains_key(task) {
        return Reply::error(ErrorCode::Busy, "Neko is working on this thread. Stop it first.");
    }
    let now = core.now();
    match core.store.delete_task(task, now) {
        Ok(revision) => {
            shared.broadcast(&ServerMessage::Event { revision, change: Change::TaskRemoved { task: task.clone() } });
            Reply::Ok
        }
        Err(e) => Reply::error(ErrorCode::Internal, e.to_string()),
    }
}

/// At start: runs the last daemon left running are interrupted, with a notice in each task. That daemon did not stop cleanly (a clean
/// stop marks its runs itself, `interrupted_at_quit`), so the words of the last few seconds may not have reached the disk: the notice
/// says so. Returns the tasks it interrupted.
pub fn recover(core: &mut Core) -> Vec<TaskId> {
    interrupt(core, "Neko stopped unexpectedly while this was running. Its last few seconds of words may be missing.")
}

/// At a clean stop, after every run wrote its words (`stop_all`): each run still running is interrupted, with a notice that nothing
/// was lost. Returns the tasks it interrupted.
pub fn interrupted_at_quit(core: &mut Core) -> Vec<TaskId> {
    interrupt(core, "Neko was quit while this was running. Everything it said is kept.")
}

fn interrupt(core: &mut Core, words: &str) -> Vec<TaskId> {
    // What was being read or interrupted is settled first; queued messages stay for the person.
    crate::queue::settle_at_stop(core);
    let Ok(tasks) = core.store.interrupt_leftovers(core.now()) else { return Vec::new() };
    for t in &tasks {
        if let Ok(Some(task)) = core.store.get_task(t) {
            let _ = conductor::standalone_notice(core, &task, Tone::Warning, words.into(), Some("Send a follow-up to carry on.".into()), None);
        }
    }
    tasks
}

/// The daemon is stopping: every running agent is ended through its run guard, and requests waiting for the person expire (the
/// hook helpers see `stopping`). Returns at once; the run threads write their words and end (`run`'s `quit`).
pub fn stop_all(shared: &Shared) {
    crate::side::kill_all(shared);
    // At once, with SIGKILL: a polite stop's seconds would hold the quit up (docs/knowledge/run-guard.md).
    for a in lock(&shared.runs.active).values() {
        if let Some(c) = &a.control {
            c.kill();
        }
    }
    // A hook helper waiting on an answer is told no now.
    for (_, tx) in lock(&shared.runs.hooks).drain() {
        let _ = tx.send((Answer::Deny, "Neko is stopping.".into(), None));
    }
}

/// A task's transcript, sent to one connection from inside its running run's lock (if it has one): the open part carries every word
/// streamed so far (the store lags it by the write rate), and no streamed word can be sent between the snapshot and the reply, so a
/// screen that opens a task while words stream misses none and doubles none.
pub fn send_transcript(shared: &Shared, conn: u64, reply_id: u64, task: &TaskId) {
    let book = lock(&shared.runs.active).get(task).and_then(|a| a.book.clone());
    let held = book.as_ref().map(|b| lock(b));
    let reply = {
        let core = lock(&shared.core);
        let s = &core.store;
        match (s.get_task(task), s.runs_of(task), s.parts_of(task), s.permissions_of(task)) {
            (Ok(Some(t)), Ok(runs), Ok(mut parts), Ok(permissions)) => {
                let queued = s.queued_of(task).unwrap_or_default();
                if let Some(open) = held.as_ref().and_then(|b| b.open_part()) {
                    match parts.iter_mut().find(|p| p.id == open.id) {
                        Some(p) => *p = open.clone(),
                        None => parts.push(open.clone()),
                    }
                }
                Reply::Transcript { transcript: neko_protocol::Transcript { task: t, runs, parts, permissions, queued } }
            }
            (Ok(None), ..) => Reply::error(ErrorCode::NotFound, "There is no such thread."),
            (Err(e), ..) | (_, Err(e), ..) | (_, _, Err(e), _) | (.., Err(e)) => Reply::error(ErrorCode::Internal, e.to_string()),
        }
    };
    shared.send_to(conn, &ServerMessage::Reply { id: reply_id, reply });
    drop(held);
}
