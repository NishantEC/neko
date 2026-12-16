//! What a screen and the daemon say to each other (docs/knowledge/protocol.md).
//!
//! Every message is one JSON object in one WebSocket text frame. A screen sends [`ClientMessage`]s, each a [`Request`] with an id
//! it chose; the daemon answers each with a [`ServerMessage::Reply`] carrying the same id, and, once the screen has asked to
//! [`Request::Subscribe`], pushes a [`ServerMessage::Event`] for every change. The first request on a connection is
//! [`Request::Hello`]; a screen speaking another [`PROTOCOL_VERSION`] is refused there.
//!
//! The types are the contract. Their JSON shape is pinned by the round-trip tests in `tests/round_trip.rs`; a change to a shape is a
//! change to the version.

use serde::{Deserialize, Serialize};

#[cfg(feature = "ws")]
pub mod client;
#[cfg(feature = "ws")]
pub mod pump;
pub mod accounts;
pub mod attach;
pub mod briefing;
pub mod browser;
pub mod cats;
pub mod channel;
pub mod checks;
pub mod commit;
pub mod edits;
pub mod email;
pub mod import;
pub mod land;
pub mod outbox;
pub mod paths;
pub mod plugins;
pub mod pr;
pub mod recipes;
pub mod rounds;
pub mod schedule;
pub mod snooze;
pub mod terminal;
pub mod search;
pub mod title;
pub mod undo;
pub mod usage;
pub mod waits;
pub mod status;
pub mod words;

pub use briefing::{Briefing, BriefingCounts, BriefingSettings};
pub use browser::{BrowserInfo, BrowserPick, BrowserShot, BrowserState, PICK_MAX, PickElement};
pub use cats::{Cat, CattainFile};
pub use channel::{ChannelInfo, ChannelState};
pub use email::{EmailCheck, EmailInfo};
pub use import::{ClaudeSession, ClaudeSessions, ImportPick, ImportResult, ImportedOne, SessionState};
pub use commit::CommitPlan;
pub use pr::{PrPlan, PrSettings, PullRequest};
pub use land::{Land, LandHow, LandUndoKind, LandedIn, LandedNow, LandedState, MergeAction, MergeKitten, MergeState};
pub use plugins::{ProjectBrings, ProjectDigest, PluginProject, ProjectAsk, ProjectServerAsk, Access, AccessMode, Approval, Check, FieldKind, FieldValue, Manifest, Plugin, PluginAsk, PluginKind, PluginState, SettingField};
pub use rounds::{Round, RoundRun, RoundStatus, TaskRound};
pub use schedule::Schedule;
pub use search::{Found, FoundBy};
pub use undo::{Ready, ReadySkip, SkipWhy, DiffFile, DiffPatch, DiffSource, DiffSummary, FileStatus, Offer, Overview, RunUndo, UndoState, UndoStorage};
pub use usage::{KittenUsage, LimitWindow, ModelUsage, ProjectUsage, ThreadTotals, ThreadUsage, UsageReport, UsageSum};
pub use terminal::{DevServer, DevSource, DevState, TermColor, TermRun, TerminalId, TerminalInfo, TerminalKind, TerminalScreen};
pub use waits::{EventKind, Wait, WaitKind};

/// The version of this contract. A screen and a daemon talk only when theirs are equal. 2: tasks run (S1). 3: three permission
/// modes, the context window, a command's exit code, Claude Code's own rules in words. 4: a task can be `asked` (its run ended with
/// a question for the person). 5: workspaces (a task is made in one; list, add, rename, remove, locate and move them; remove a
/// task). 6: "Needs you" (the items waiting for the person, listed and pushed whole; a failure's notice says what kind it is; a
/// follow-up may say which question it answers). 7: undo (a run's checkpoints and where its undo stands; a run's changes as a diff,
/// per file; undo, redo; the storage undo uses, and clearing it). 8: cats (named agents with standing rules; every task has one; a
/// run records its cat and the version of its rules; "Needs you" items name the cat). 9: rounds (a cat's standing work that starts
/// by itself: its schedule, its history, pause all; a task says which round made it and when it was due). 10: the Briefing (what
/// happened while the person was away, derived by the daemon; mark it read; the morning time; an event when it is due). 11: plugins (MCP
/// servers first: added by pasting JSON or from a folder, approved by digest, set up in Settings, left to chosen cats; a "Needs you"
/// item asks for the approval). 12: threads (what a thread last said and is doing, read and unread). 13: subagents (a task may belong to another, with a number; a status Waiting; a card and a wake note
/// in the transcript; a request from a subagent says who asked; a setting that gives runs the person's own MCP servers). 14: a new thread needs no cat (`create_task` takes `in_folder` and `from_branch`
/// instead, a task's `cat` is optional, `set_task_cat` is gone, `list_branches` says where a thread can start from).
/// 15: the right pane (a diff has a source: a run, the thread, or what is uncommitted in the folder now; a thread's overview in one reply).
/// 16: steer, queue, interrupt (`follow_up` takes a `mode`; the messages waiting above a composer are a list the daemon keeps, in the transcript and in `queue_changed`; `send_queued_now`, `discard_queued`; a setting swaps Return and Option-Return).
/// 17: a thread can be pinned, settled or archived (`pin_task`, `settle_task`, `archive_task`; a task says which it is).
/// 18: search (`search` finds threads and kittens by title and by what was said in them; filters in the query).
/// 19: kittens get a place, an order and a draft (a subagent says whether it works in the shared folder or in a copy of its own, which
/// branch, which kitten it follows, whether it is a draft or was discarded; `start_draft`, `edit_draft`, `discard_draft`; a setting asks
/// before a thread's first kitten).
/// 20: questions go up (a run may carry the question it asked with Neko's tools, to its parent or to the person; a kitten says the
/// question it waits on and where it stands; a wake can be a question; a note says the agent answered or wrote to a kitten; a "Needs
/// you" question says which kitten it came from and through whom).
/// 21: a cat is a Cattain (its own thread, project, model and access; its four files read and saved with `get_cattain_file`,
/// `save_cattain_file`, `restore_cattain_file` and pushed in `cattain_file_changed`; `create_task` may start a thread in a Cattain's crew;
/// a task says whether it is a Cattain's own thread; the rules requests are gone, the rules being RULES.md).
/// 22: a thread's agent can make a Cattain (Neko's `make_cattain` tool: a cat says the thread that made it, `made_in`; the note
/// `cattain_made` in that thread; `undo_make_cattain` retires one that has no work yet; a setting keeps Cattains made by hand only).
/// 23: a Cattain runs its crew (a thread says the Cattain whose agent started it, `started_by`; the note `crew_wake` in a Cattain's
/// thread says which crew thread's turn end or request woke it).
/// 24: the Briefing reads the digests (a briefing lists the Cattains whose DIGEST.md changed in the window, with its Needs you and
/// New lines, and the Cattains made by asking in it; its counts say how many of each).
/// 25: timers and watches (a thread says the timers and watches it waits on, `waits`; `stop_waiting` stops one; the note `event_wake`
/// says a timer, a watch or a standing round woke it); a round belongs to a Cattain or to nobody (`cat` is optional) and may be
/// `standing` (it posts into its Cattain's own thread).
/// 26: runs that live (`Settings.mac_may_sleep`: unless it is on, the Mac stays awake while runs work; `Settings.resume_after_restart`:
/// threads a restart interrupted continue by themselves).
/// 27: the permission gate (a request says what "Always allow" covers, `always`, empty when it is never offered; a Cattain has the
/// mode for runs Neko starts by itself, `away`, and the projects besides its own it may start crew threads in, `may_start_in`, set
/// with `set_cat_away` and `set_cat_projects`; a Cattain's edit of its RULES.md or CREW.md is a proposal, `proposed` on the file and a
/// `proposal` in Needs you, applied or discarded with `apply_cattain_proposal` and `discard_cattain_proposal`).
/// 28: every send has a fate (`follow_up` replies `sent`: started, with the run's id, queued or steered); a steer the agent did not
/// read before its run ended comes back as `unread`; a thread made by an agent may open on its brief (`brief` part, `start_brief`).
/// 29 (roast fix batch 8; S15a takes 30, batch 6 takes 31): a run that committed on the thread's own `neko/*` branch can be undone (`undo_run` with
/// `confirmed`: the branch moves back to the run's start, `redo_run` moves it forward again) and on any other branch reverted
/// (`revert_run`, new commits); `RunUndo.commits`, `Offer.commits` and `Offer.branch`, `Action::Revert`, `UndoState::Reverted`; a
/// kitten's copy is merged by Neko (`merge_kittens`, the part `kitten_merge`, the need `merge_conflict`); a thread's branch lands in its
/// base (`get_land`, `land` with `merge` or `squash`, reply `land`).
/// 30 (S15a; batch 6, in parallel, takes 31): a thread has its own model, effort and access (`Task.choices`, set with `set_choices`; none: Settings' mode and the CLI's
/// own model and effort); `escalation_denied` refuses an access wider than the thread or cat that started a kitten or a clowder
/// thread; `start_subagent` may name an `access`.
/// 31 (roast fix batch 6): Needs you, one truth (docs/knowledge/needs-you.md): a question put with `ask_person` carries its `options`; Claude Code's own
/// `AskUserQuestion` and `ExitPlanMode` are requests with a card of their own (`Permission.person`), answered with
/// `answer_permission`'s `answers` or `note`; a failure the person can retry (a crash, a stall, the time limit) is in Needs you
/// (`FailureKind::Crashed`, `Stalled`, `TimedOut`); kitten drafts waiting for Start are one item (`Need::Drafts`); an account problem is
/// one item for Neko (`Need::Account`), and a send while Claude Code is not installed or not signed in is held (`ErrorCode::Account`);
/// a thread's latest line streams as a light change (`TaskLine`) that does not touch Needs you; one `status::describe` says a thread's
/// state in the same words everywhere.
/// 33 (Lane D, the browser plugin; Lane A's plugin host takes 32): `get_browser`, `set_browser_on`, `remove_browser` (reply `browser`), and
/// `browser_shot`, `browser_take_over`, `browser_hand_back` (reply `browser_shot`): a cat's own Chrome profile, its latest picture, and
/// the person taking it over to sign in.
/// 34 (the Outbox, docs/knowledge/outbox.md; after Lane D's browser, 33): a plugin's step that sends,
/// posts or pays is a draft card (`Permission.draft`), answered only with `answer_draft` (`send`, with the text as edited, or skip) and
/// never with `answer_permission`; `list_ledger` replies `ledger` with what Neko sent, written by Neko when the person pressed Send.
/// 35 (Lane C, channels; Lane B's Outbox takes 34): `get_channel`, `set_channel_on`, `set_channel_token`, `new_pairing_code`,
/// `unpair_channel`, `remove_channel` (reply `channel`) and the push `channel_changed`: Telegram as a bundled plugin that is off until
/// the person turns it on, gives a bot token and pairs one chat.
/// 36 (Lane B2, Email, docs/knowledge/email.md; Lane A2 takes 39): `get_email`, `set_email_on`, `save_email`, `check_email`,
/// `set_email_cats`, `remove_email` (reply `email`) and the push `email_changed`: Email as a bundled plugin that is off until the
/// person turns it on, gives an address, two hosts and an app password (kept in the Keychain), and says which cats may use it.
/// 37 (core loop, deep slice 3): Neko commits itself (`get_commit` replies `commit_plan`; `commit` with the message and the exact files;
/// the commit is a run of its own, runtime `neko`) and says what it landed (`PartBody::Landed`, `get_landed` replies `landings`,
/// `undo_land` moves the base back or reverts; `Overview.landed`).
/// 38 (core loop, deep slice 4): `create_task` takes `choices`, the model, effort and access the first run uses.
/// 39 (Lane A2, docs/knowledge/plugins.md, "Off, Remove, Go back, safe mode"): `go_back_plugin`, `set_safe_mode`, `get_safe_mode` (reply `safe_mode`),
/// the push `safe_mode`, and `previous` on a plugin.
/// 40 (project MCP servers and the Project page): `Plugin.project` and `PluginAsk.project` (one Needs you card per
/// project), `approve_project_plugins`, `decline_project_plugins` and `get_project_brings` (reply `project_brings`).
/// 41 (own copies start ready to run): `Overview.ready` (what Neko cloned into the thread's own copy, and what it skipped).
/// 42 (a busy provider): `FailureKind::Busy`, `BusyInfo`, `PartBody::Notice.busy`, `RetryNote` and the event `retrying`.
/// 43 (snooze, settle done threads, next unread; 42 is a busy provider): `snooze_task` (a thread leaves
/// the list and Needs you until a time and comes back unread; `Task.snoozed_until_ms`, `Task.back_from_snooze`),
/// `Settings.settle_after_done` ("Settle threads a day after they're done", off by default).
/// 44 (approvals in words, docs/knowledge/permissions.md): `Permission.never` (why no "Always" is offered) and `Permission.removed`
/// (an "always" rule the person took away), `get_rules` (reply `rules`) and `remove_rule`.
/// 45 (checks, docs/knowledge/checks.md): `get_checks`, `set_checks_on`, `set_check_enabled`, `save_check`, `remove_check`,
/// `reset_checks`, `set_checks_timeout` (reply `checks`) for a project's checks; `PartBody::Checks` (the Proof card, or the one quiet
/// offer); `FailureKind::ChecksFailing` and `answer_checks` (Try again, Leave it) for a thread whose checks failed three times.
/// 46 (usage you can read at a glance, docs/knowledge/usage.md; 45 is another lane's): `get_usage` (reply `usage`: tokens by kind, the
/// cache-hit rate, a split by project, thread and kitten), `get_thread_usage` (reply `thread_usage`), `get_limits` (reply `limits`) and
/// the push `limits_changed`: the limit windows Claude Code reports, kept.
/// 47 (a terminal and a dev server in the right pane, docs/knowledge/terminal.md; the shortcuts lane takes 48): `open_terminal`, `list_terminals`,
/// `terminal_screen`, `terminal_input`, `resize_terminal`, `close_terminal`, `terminal_text`, `get_dev_server`, `start_dev_server`,
/// `stop_dev_server`, `restart_dev_server`, `set_dev_command`: a shell (a real PTY, parsed by the daemon) in the thread's own folder,
/// and one dev server per thread; the daemon owns both and ends them by pid.
/// 48 (attachments, @ and /; 47 is the terminal's): `follow_up_attached` is `follow_up` with `attachments` (`AttachmentIn {name, path? | data?}`: the daemon copies
/// each under the thread's `.neko/attachments/` and ends the words with a line for each, `neko_protocol::attach`), and `get_mentions`
/// (reply `mentions`) lists a thread's files, skills and commands for the menus. Neko's own MCP server gained `read_thread`.
/// 49 (bringing in Claude Code sessions, docs/knowledge/import.md; 48 is the composer's, 50 the pull-request lane's): `list_claude_sessions` (reply `claude_sessions`:
/// the sessions of one project's folder, or of the one folder the person picked) and `import_claude_sessions` (reply `claude_imported`): each
/// session the person ticked becomes a thread. Nothing is read until one of them is asked.
/// 50 (pull requests, docs/knowledge/pull-requests.md; 48 and 49 are other lanes'): `get_pr_plan` (reply `pr_plan`), `open_pr`, `push_pr`,
/// `watch_pr`, `get_pr_settings` and `set_pr_settings` (reply `pr_settings`); `PartBody::PullRequest` (the card, changed in place at
/// each look at GitHub through the person's own `gh`) and `EventKind::PullRequest` (the centred note when CI, a review or a conflict woke the thread).
/// 51 (side questions and forks, docs/knowledge/side-and-fork.md; 49 and 50 are other lanes'): `ask_side` runs a read-only question in a fork of the
/// thread's session and streams `side_answer` to the screens watching the thread (never stored, never in the thread); `close_side` stops it;
/// `fork_thread` makes a new thread from a finished run (`summary: false` forks the conversation, true starts a fresh one from a summary) and
/// replies `task`; `PartBody::Forked` is the quiet line on both threads ("Forked from", "Forked into").
/// 52 (recipes and house rules, docs/knowledge/recipes.md; store 36): `Choices.recipe` (`just_build`, `build_review`, `plan_build_review`) is a thread's recipe,
/// set with `set_choices` or at `create_task`; `get_project_recipe` and `set_project_recipe` (reply `project_recipe`) are a project's default for new
/// threads; `get_house_rules` and `set_house_rules` (reply `house_rules`) are the sentences added to every run's system prompt.
/// 53 (what each model has cost, docs/knowledge/composer.md and usage.md; 52 is another lane's): `get_model_costs {from_ms}` (reply
/// `model_costs`) gives the Model chip's menu each model's runs and reported cost since `from_ms`; `UsageReport.by_model` gives the Usage
/// page the same split. Costs are what Claude Code reported; no price list exists.
/// 54 (point at an element, docs/knowledge/browser.md; store unchanged): `browser_pick {task}` (reply `browser_picked {pick}`) gives the
/// Browser tab a frozen look at the cat's page (a picture, the visible size and every visible element with a unique selector, its text,
/// role, name and box), so the screen finds what the pointer is over itself.
/// 57 (Claude accounts and one-press switching, docs/knowledge/accounts.md; store 39): `list_accounts` (reply `accounts`), `add_account`,
/// `rename_account`, `remove_account`, `set_account` (a thread's own, at any time), `set_account_default` (a cat's or a project's),
/// `sign_in_account` (a terminal of kind `sign_in` running `claude auth login` with the account's `CLAUDE_CONFIG_DIR`) and
/// `continue_on_account` (the same thread goes on at once on another account, from a no-model summary when the run starts); the push `accounts_changed`; `Choices.account`;
/// `LimitWindow.account`; `Need::Limit`, the card of a thread whose account ran out; a run on another account than its conversation lives in starts a session of its own (no `--resume`) and says "Continued on <name>" in one quiet notice.
/// 59 (Gemini CLI as the third runtime, docs/knowledge/gemini.md; store 41): the built-in account `gemini-default`, `add_account {runtime: "gemini"}` (its folder is a
/// `GEMINI_CLI_HOME`), `start_subagent {runtime: "gemini"}`, a Gemini model in `Choices.model`; nothing else on the wire changes.
/// 58 (Codex as the second runtime, docs/knowledge/codex.md; store 40): accounts have a runtime (`add_account {runtime}`, the Codex account `codex-default` every
/// Neko has), `RuntimeInfo.models` (what Codex's own catalogue lists) and `ModelChoice`; a thread is on Codex when its account is a Codex one, so the Provider
/// choice is `set_account`; a kitten may be on another runtime (`start_subagent {runtime}`); a run is compared by runtime and account for "Continued on Codex".
/// 56 (the new model of cats, docs/knowledge/cats.md; store 37): a new store has no cats, and an agent no longer makes one: `make_cattain` writes a suggestion
/// (`PartBody::CatSuggestion`, state `waiting`) that the person answers with `answer_cat_suggestion {task, part, make}`; it waits in Needs you as
/// `Need::CatSuggestion` (low priority: after everything else, no notification, no count on the Dock icon). `Settings.cattains_by_hand` ("Threads may
/// make cats") is gone; a stored value is ignored.
/// 55 (editing a message, docs/knowledge/composer.md "Editing a message you sent"; 54 is the browser lane's; no store change): `edit_message {task, run,
/// words, attachments}` replaces the person's last message (the one that started `run`) after undoing that run, and starts a new run in a fork of the
/// session before it (replies `sent`, or `refused` with words); `PartBody::Edited` is the quiet record that links the replaced run to the new one, so
/// the screen can fold the older versions behind "‹ 2 of 2 ›". Nothing is stored beside the parts table.
pub const PROTOCOL_VERSION: u32 = 59;

/// The WebSocket path, versioned with the contract.
pub const WS_PATH: &str = "/v1/ws";
/// The plain HTTP health and version check (same token).
pub const HELLO_PATH: &str = "/v1/hello";

/// The longest task a person may type, in bytes (a pasted page fits; a pasted log is refused with a reason).
pub const MAX_WORDS_BYTES: usize = 100_000;

macro_rules! id_type {
    ($(#[$m:meta])* $name:ident) => {
        $(#[$m])*
        #[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub String);
    };
}

id_type!(
    /// A task's id, as the daemon made it (`task_` then 26 letters and digits).
    TaskId
);
id_type!(
    /// A run's id (`run_` then 26 letters and digits): one start of an agent on a task.
    RunId
);
id_type!(
    /// A part of a task's transcript (`part_` …).
    PartId
);
id_type!(
    /// A permission request (`perm_` …).
    PermissionId
);
id_type!(
    /// A message waiting above a thread's composer (`queued_` …).
    QueuedId
);

/// Where a task stands: the state of its newest run, or new when none ever ran.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    /// No agent has worked on it.
    New,
    Working,
    /// Working, and waiting for the person to answer a request.
    NeedsYou,
    Done,
    Failed,
    Stopped,
    /// The daemon stopped while it ran; a follow-up continues it.
    Interrupted,
    /// The run finished with a question for the person (its last words end in a question mark, nothing pending): their turn. Not
    /// working; a follow-up answers it.
    Asked,
    /// No run, and the thread waits on its subagents: one is queued or working, or its report has not been read yet. The daemon wakes
    /// the thread when a report arrives (docs/knowledge/subagents.md).
    Waiting,
}

/// The id of General: the built-in workspace with no folder. Its tasks work in a scratch folder of their own.
pub const GENERAL: &str = "default";

/// A folder the person added, with a name (docs/knowledge/workspaces.md). General is the one with no folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Workspace {
    /// `default` for General, else `ws_` and 26 letters and digits.
    pub id: String,
    pub name: String,
    /// The folder, absolute and with links resolved. None: General.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    pub created_ms: i64,
    /// When the person removed it: it is then listed only for its tasks, and no new task can be made in it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub removed_ms: Option<i64>,
    /// Its place in the sidebar (General is always first).
    pub position: i64,
    /// Its folder was not there when the daemon last looked.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub missing: bool,
}

impl Workspace {
    pub fn is_general(&self) -> bool {
        self.id == GENERAL
    }

    /// Not removed: a new task can be made in it (when its folder is there).
    pub fn is_active(&self) -> bool {
        self.removed_ms.is_none()
    }
}

/// A task as a screen sees it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    pub id: TaskId,
    /// The workspace it was made in; never changes.
    pub workspace: String,
    /// The person's words, exactly as sent.
    pub words: String,
    /// A short title made from the words when the thread starts, with no model: their first clause, a few words ([`title::short_title`]).
    pub title: String,
    /// Milliseconds since the Unix epoch.
    pub created_ms: i64,
    pub status: TaskStatus,
    /// Its workspace's folder when it was made; None: a scratch folder of its own (General).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// The cat whose rules go with it (a [`Cat`]'s id), when it has one (version 14). A thread the person starts has none; a task made
    /// before version 14, or by a round, keeps the cat it was given, and that never changes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cat: Option<String>,
    /// The person chose to work in the project's own folder, not in a worktree of its own (version 14).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub in_folder: bool,
    /// The branch its worktree started from, when the person chose one (version 14); else it began on the commit the checkout is on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_branch: Option<String>,
    /// The round that made it and the time it was due; None for a task the person made.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub round: Option<TaskRound>,
    /// When the person last opened it (version 12). Activity after this is unread.
    #[serde(default)]
    pub last_read_ms: i64,
    /// When something last happened in it that the person did not do themselves: the agent's words, a run's end, a request
    /// (version 12). Never earlier than `created_ms` for a task the store holds.
    #[serde(default)]
    pub activity_ms: i64,
    /// The last line of the newest agent words, cut to [`LATEST_LINE_CHARS`] (version 12). Empty before the agent has said anything.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub latest_line: String,
    /// Why the last run failed, in a line, while the task is `Failed` (version 12); else empty.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub failure_line: String,
    /// What the thread is doing, derived by the daemon (version 12): `neko_core::thread::thread_status`.
    #[serde(default)]
    pub thread_status: ThreadStatus,
    /// Something waits for the person in it: a request, a question, a failure they can act on (version 12). A flag, apart from
    /// `thread_status`; the list is [`NeedsItem`]s.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub needs_you: bool,
    /// Set when this task is a subagent of another: whose it is and its number. A subagent is not listed as a thread.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent: Option<SubagentOf>,
    /// The person pinned it (version 16): it sits at the top of Threads, in any project. A pinned thread is never settled by itself.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pinned: bool,
    /// It is put away in its group's Settled fold (version 16), by the person or after a week idle. New activity brings it back.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub settled: bool,
    /// It sleeps (version 16): out of the lists until the person's next message in it, which wakes it. Never both pinned and settled.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub archived: bool,
    /// Snoozed until this time (version 43): out of the list and of Needs you, and back, unread and on top, at the time or when
    /// something new happens in it. `snooze_task` sets and ends it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snoozed_until_ms: Option<i64>,
    /// It came back from a snooze and the person has not opened it since (version 43): its row says "Back from snooze".
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub back_from_snooze: bool,
    /// It is a Cattain's own thread (version 21): its `cat`'s conversation with the person, which runs in the Cattain's folder. It is
    /// not listed under Threads; the Cattain is.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cattain: bool,
    /// The Cattain (a [`Cat`]'s id) whose agent started this thread in its crew with Neko's `start_crew_thread` (version 23). Its
    /// words are that Cattain's brief, not the person's. None for a thread the person started, in a crew or not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_by: Option<String>,
    /// The newest thing in the thread is something Neko did itself (its commit, a landing, an undo), newer than the last run's state: the
    /// row says it, even after a run that was stopped, failed or interrupted. A run's status or new agent words clear it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub neko_acted: bool,
    /// The timers and watches its agent set that still wait (version 24), oldest first. Derived by the daemon; a kitten has none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub waits: Vec<Wait>,
    /// What the person chose for this thread in the composer's chips (version 31): model, effort and access. A choice never made is
    /// none, and then Settings' mode, or the CLI's own model and effort, apply.
    #[serde(default, skip_serializing_if = "Choices::is_empty")]
    pub choices: Choices,
}

/// How hard the agent thinks, as Claude Code's `--effort` takes it (version 31).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effort {
    Low,
    Medium,
    High,
}

impl Effort {
    /// The word the CLI's `--effort` takes.
    pub fn flag(self) -> &'static str {
        match self {
            Effort::Low => "low",
            Effort::Medium => "medium",
            Effort::High => "high",
        }
    }
}

/// A thread's own model, effort and access (version 31). Each is none until the person chooses: the model and effort are then the
/// CLI's own, and the access is Settings' mode ([`PermissionMode`]).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choices {
    /// A model alias (`opus`, `sonnet`, `haiku`) or any name the CLI takes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<Effort>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub access: Option<PermissionMode>,
    /// How its work is run (version 52): none is Just build, or the project's default for a thread made by a person.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recipe: Option<recipes::Recipe>,
    /// The Claude account its runs use (version 57), an id from `list_accounts`. None until chosen, or until its first run began: that run
    /// pins the account the cat's, the project's or the default one gave. The person may change it at any time; the next run goes on there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
}

impl Choices {
    pub fn is_empty(&self) -> bool {
        self.model.is_none() && self.effort.is_none() && self.access.is_none() && self.recipe.is_none() && self.account.is_none()
    }
}

impl PermissionMode {
    /// How wide the mode is: "Ask before risky steps" is the narrowest, then "Follow Claude Code's own rules", then "Full access".
    pub fn rank(self) -> u8 {
        match self {
            PermissionMode::Ask => 0,
            PermissionMode::Follow => 1,
            PermissionMode::Full => 2,
        }
    }

    /// The narrower of two modes.
    pub fn narrower(self, other: PermissionMode) -> PermissionMode {
        if other.rank() < self.rank() { other } else { self }
    }
}

/// The longest a thread's `latest_line` is, in characters.
pub const LATEST_LINE_CHARS: usize = 120;

/// What a thread is doing, for a sidebar row (docs/knowledge/threads.md). Needs you is a flag beside it, not a value of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThreadStatus {
    /// A run is going.
    Working,
    /// The last run failed and the person has not opened the thread since.
    Failed,
    /// No run, and the thread waits on its subagents (docs/knowledge/subagents.md), its crew, a timer or a watch.
    Waiting,
    /// None of the above.
    #[default]
    Idle,
}

impl Task {
    /// A task as it is at birth, made by the person: new, in a scratch folder, read. Tests and the app's placeholder data start
    /// here; the daemon fills the rest from what is stored.
    pub fn blank(id: TaskId, workspace: &str, words: &str, title: &str, created_ms: i64, cat: Option<&str>) -> Task {
        Task {
            id,
            workspace: workspace.to_owned(),
            words: words.to_owned(),
            title: title.to_owned(),
            created_ms,
            status: TaskStatus::New,
            folder: None,
            cat: cat.map(str::to_owned),
            in_folder: false,
            from_branch: None,
            round: None,
            last_read_ms: created_ms,
            activity_ms: created_ms,
            latest_line: String::new(),
            failure_line: String::new(),
            thread_status: ThreadStatus::Idle,
            needs_you: false,
            subagent: None,
            pinned: false,
            settled: false,
            archived: false,
            snoozed_until_ms: None,
            back_from_snooze: false,
            cattain: false,
            started_by: None,
            waits: Vec::new(),
            neko_acted: false,
            choices: Default::default(),
        }
    }

    /// Something happened since the person last opened it.
    pub fn unread(&self) -> bool {
        self.activity_ms > self.last_read_ms
    }

    /// It is snoozed: out of the list and of Needs you until its time or until something new happens in it.
    pub fn snoozed(&self) -> bool {
        self.snoozed_until_ms.is_some()
    }
}

/// What makes a task a subagent (docs/knowledge/subagents.md): numbered under the thread that started it, no name, no face.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubagentOf {
    /// The task (a thread or another subagent) that started it, and that its report wakes.
    pub parent: TaskId,
    /// `1`, `2`, or `1.2` for the second subagent of Kitten 1: the thread's own counter, a dot for each level down.
    pub number: String,
    /// The top-level thread it belongs to.
    pub root: TaskId,
    /// Where it works (version 19): in its parent's folder, or in a copy of its own (a git worktree on its own branch).
    #[serde(default, skip_serializing_if = "SubPlace::is_shared")]
    pub placement: SubPlace,
    /// The sibling it starts after, from its branch (version 19): `1` for "After Kitten 1". It stays queued until that one is done.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
    /// Written but not started (version 19): it waits for the person's Start (or the agent's `start_drafts`). A draft is not waited on.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub draft: bool,
    /// A draft the person threw away (version 19). It never ran; its card says so.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub discarded: bool,
    /// The branch its own copy works on (`neko/4f2a-1`), known from the start so a card can say it before the copy exists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// The question it waits on, while it has ended with one (version 20): derived by the daemon from its newest run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question: Option<KittenQuestion>,
}

/// A kitten's question to the agent that started it (docs/knowledge/subagents.md, "Questions go up").
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KittenQuestion {
    pub text: String,
    /// The kittens below it that the question came up from, the one that first asked first ("1.2.1", "1.2"); empty when it is its own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chain: Vec<String>,
    /// Where it stands now.
    pub with: QuestionWith,
}

/// Who has a kitten's question now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuestionWith {
    /// The agent that started it, to answer or pass up.
    #[default]
    Parent,
    /// Its parent passed it up to the agent above (a kitten's own parent is a kitten).
    Up,
    /// It reached the person, in Needs you.
    Person,
}

/// Whom a run's question is for (version 20).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AskTo {
    /// A kitten asked the agent that started it (`ask_parent`).
    Parent,
    /// A thread's agent asked the person (`ask_person`).
    Person,
}

/// A question a run put with Neko's own tools (version 20). The run ends as `asked` whatever its last words are.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunAsk {
    pub to: AskTo,
    pub text: String,
    /// The answers the agent offered (version 31), at most [`MAX_OPTIONS`]: the person picks one with a button, or writes their own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
    /// The kittens it came up from, the one that first asked first ("1.2", "1"); empty when it is the asker's own question.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chain: Vec<String>,
    /// Neko passed it up because the agent that read it ended its turn without answering it or passing it on.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unanswered: bool,
}

/// Where a subagent works (docs/knowledge/subagents.md, "Where a kitten works").
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubPlace {
    /// In its parent's folder, on its parent's branch: for reading, or for work that touches different files.
    #[default]
    Shared,
    /// In a git worktree of its own, on its own branch, started from the parent's folder as it was (uncommitted changes included).
    OwnCopy,
}

impl SubPlace {
    pub fn is_shared(&self) -> bool {
        *self == SubPlace::Shared
    }
}

/// How many subagents of one thread run at once; more wait their turn (docs/knowledge/subagents.md).
pub const SUBAGENTS_PER_THREAD: usize = 3;
/// How many runs go at once across Neko that Neko starts by itself; more wait.
pub const RUNS_ACROSS_NEKO: usize = 8;
/// How many levels subagents nest.
pub const SUBAGENT_DEPTH: usize = 3;

impl SubagentOf {
    /// A subagent in its parent's folder, not a draft, after no one.
    pub fn new(parent: TaskId, number: impl Into<String>, root: TaskId) -> SubagentOf {
        SubagentOf { parent, number: number.into(), root, placement: SubPlace::Shared, after: None, draft: false, discarded: false, branch: None, question: None }
    }

    /// How deep it is: `1` is 1, `1.2` is 2.
    pub fn depth(&self) -> usize {
        self.number.split('.').count()
    }
}

impl Task {
    /// Whether it is a thread of its own (the sidebar lists these), not a subagent.
    pub fn is_thread(&self) -> bool {
        self.subagent.is_none()
    }

    /// A subagent that has not ended and is not a draft: its thread waits on it (a draft waits on the person).
    pub fn is_live_subagent(&self) -> bool {
        self.subagent.as_ref().is_some_and(|s| !s.draft) && matches!(self.status, TaskStatus::New | TaskStatus::Working | TaskStatus::NeedsYou | TaskStatus::Waiting)
    }

    /// Whether Threads lists it: a thread that is not a Cattain's own (a Cattain is listed by itself, version 21).
    pub fn listed(&self) -> bool {
        self.is_thread() && !self.cattain
    }

    /// The Cattain whose crew it is in: a thread that has a cat and is not that cat's own thread (version 21). A round's thread and a
    /// thread made before version 14 are in their cat's crew.
    pub fn crew_of(&self) -> Option<&str> {
        if self.cattain || self.subagent.is_some() { None } else { self.cat.as_deref() }
    }

    /// "Kitten 1.2" for a subagent.
    pub fn subagent_name(&self) -> Option<String> {
        self.subagent.as_ref().map(|s| format!("Kitten {}", s.number))
    }
}

/// Where a run stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    Running,
    Done,
    Failed,
    Stopped,
    Interrupted,
}

/// How the cost of a run is to be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Pricing {
    /// The CLI's login pays per call (an API key): the cost is money charged.
    Charged,
    /// The CLI's login is a subscription: the cost is what the same calls would cost on the API, not money charged.
    ApiEquivalent,
    /// The login kind is not known.
    #[default]
    Unknown,
}

/// What the agent CLI reported a run used. Never estimated: a figure the CLI did not report is absent.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct Usage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    /// Input tokens read from the prompt cache.
    pub cached_tokens: u64,
    /// Dollars, as the CLI reported them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub pricing: Pricing,
    /// Who reported it ("Claude Code").
    pub reported_by: String,
    /// How many tokens the conversation's context held at the run's last model call, as reported.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_tokens: Option<u64>,
    /// The model's context window, when the CLI reported it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_window: Option<u64>,
    /// Input written to the prompt cache, when reported (version 45). `input_tokens` counts it too; None for a run recorded before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_write_tokens: Option<u64>,
}

/// What a task's branch changed, from git.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Changes {
    /// Files git would show (generated and binary new files are counted in `generated`, not here).
    pub files: u32,
    /// Lines added and removed by those files.
    pub added: u32,
    pub removed: u32,
    /// New files that are clearly generated or binary (`undo::looks_generated`): `__pycache__/`, `*.pyc`, `.DS_Store`, build outputs.
    /// Quiet and last everywhere; undo still restores them.
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub generated: u32,
}

fn is_zero_u32(n: &u32) -> bool {
    *n == 0
}

impl Changes {
    /// Every file the run touched, generated ones too (what undo restores).
    pub fn all_files(&self) -> u32 {
        self.files + self.generated
    }
}

/// One start of an agent on a task, until it ends.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Run {
    pub id: RunId,
    pub task: TaskId,
    /// The runtime's id ("claude").
    pub runtime: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub status: RunStatus,
    pub started_ms: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_ms: Option<i64>,
    /// The CLI's own conversation id; a follow-up resumes it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    /// The folder it worked in.
    pub workdir: String,
    /// Its git branch, when it works in a worktree.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// Why it failed or stopped, in words a person can act on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<Usage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changes: Option<Changes>,
    /// Where its undo stands: its checkpoints, what it changed itself, undone or not (docs/knowledge/undo.md). None for a run that
    /// never started its agent, and for runs from before protocol 7.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undo: Option<RunUndo>,
    /// The cat whose rules went with this run (None for runs from before protocol 8).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cat: Option<String>,
    /// The version of the cat's rules it used ([`cats::rules_hash`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rules_hash: Option<String>,
    /// The question it asked with Neko's tools, if it did (version 20).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ask: Option<RunAsk>,
}

/// A tool call's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolState {
    Running,
    Done,
    /// It could not run: an error, cut off, timed out.
    Failed,
    /// The person (or Neko on their behalf, when no one answered) said no: their choice, not a failure.
    Denied,
}

/// How a notice in the transcript reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tone {
    Info,
    Warning,
    Error,
}

/// What a part of the transcript holds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PartBody {
    /// The person's words.
    Person { text: String },
    /// The agent's words (Markdown); `done` once the block is whole.
    Agent { text: String, done: bool },
    Thinking { text: String, done: bool },
    /// One tool call. `summary` is a few words after the name; `input` and `output` are shortened for the fold. `exit` is a
    /// command's exit code when it ran and ended with one other than zero: the step still finished (`done`), it is not a failure.
    Tool {
        call: String,
        name: String,
        summary: String,
        input: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        output: Option<String>,
        state: ToolState,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        exit: Option<i32>,
    },
    /// A request for permission, by its id.
    Permission { permission: PermissionId },
    /// Something Neko says: a failure, an interruption. `next` is what to do about it. `failure` says which failure the person can
    /// act on it was (signing in, the usage limit, a missing folder or CLI); None for anything else.
    Notice {
        tone: Tone,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        next: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        failure: Option<FailureKind>,
        /// What the busy provider cost (version 42): written with `failure: busy` only.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        busy: Option<BusyInfo>,
    },
    /// The words its cat hands the run changed since the task's last run: this run is the first with the new ones. `name` is the cat's
    /// name then; `file` (version 21) is the file they came from, RULES.md in a Cattain's own thread and CREW.md in its crew (absent
    /// before: the rules).
    RulesChanged {
        cat: String,
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        file: Option<String>,
    },
    /// A subagent was started here: the card in the conversation. Its state is the task's own (`subagent`).
    Subagent { subagent: TaskId, number: String, title: String },
    /// The thread was woken by a subagent's report: the centred note, and what the report carried. `status` is `done`, `failed`,
    /// `stopped`, `interrupted` or `asked`.
    Wake {
        number: String,
        title: String,
        status: String,
        /// Its final words, shortened to 16 KB.
        summary: String,
        /// Files it changed, with counts ("src/auth.rs +12 -3").
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        files: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        branch: Option<String>,
        /// Its question, when it ended `asked` (version 20).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        question: Option<String>,
    },
    /// The agent wrote to one of its kittens with `message_subagent` (version 20): the quiet note in its own conversation. `answer`: the
    /// kitten was waiting on a question, so these words are the answer.
    ToSubagent { number: String, text: String, answer: bool },
    /// Own-copy kittens committed (version 29): the card "Kitten 1 and 2 committed on 2 branches · Merge into this thread · Review".
    /// Neko merges them (`merge_kittens`); the model does not.
    KittenMerge { kittens: Vec<MergeKitten>, state: MergeState },
    /// The thread's branch was landed in its base (version 37): the line "Squashed into main as 3f2c1ab" with Undo. `before` and `after`
    /// are the base's tips (full ids) around the landing.
    Landed { how: LandHow, branch: String, base: String, before: String, after: String, state: LandedState },
    /// A pull request the thread opened (version 50): the card "Opened acme/web#12 · Draft" with Open on GitHub, changed in place each
    /// time Neko looks at GitHub (`pull-requests.md`).
    PullRequest { pr: pr::PullRequest },
    /// The card a run that had checks ends with, or the one quiet offer to turn them on (version 46, `checks.md`).
    Checks { proof: checks::Proof },
    /// A fork's quiet line (version 51): in the new thread "Forked from <thread> at <time>" (`into: false`), in the source "Forked into
    /// <thread>" (`into: true`), each with a link to the other. `run` is the run the fork was made from; `summary` says the new thread
    /// began from a summary and not from the conversation; `note` is a sentence that says what is not exact (a fork from an earlier run
    /// carries the whole conversation).
    Forked {
        into: bool,
        thread: TaskId,
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        run: Option<RunId>,
        at_ms: i64,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        summary: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        note: Option<String>,
        /// For a fork from a summary, in the new thread: the summary that was sent as its first message, so the person can read what the agent starts from.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        carried: Option<String>,
    },
    /// A message was edited (version 55): `from_run` (the run the old message started) is replaced by `to_run` (the run the edited one
    /// started). Stored beside the new run's own parts; never drawn. The versions of one message are the chain of these links
    /// (`edits.rs`); only the newest is live.
    Edited { from_run: RunId, to_run: RunId },
    /// The agent made a Cattain with Neko's `make_cattain` (version 22; protocol 56 writes `cat_suggestion` instead, and this note is only read): the quiet note in the thread that asked, "Made a Cattain: yuzu
    /// · iOS work · Open". `cat` is its id; `name` and `purpose` are as it was made (the cat itself says how it is now).
    CattainMade {
        cat: String,
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        purpose: Option<String>,
    },
    /// A thread's agent suggested a cat with Neko's `make_cattain` (version 56): the card "Claude suggests a cat: yuzu · iOS work",
    /// with Make cat and Not now while `state` is `waiting`. Nothing was made. `brief` and `rules` are what the cat starts with if
    /// the person makes it; `project` is the project's id and `project_name` its name when it had one.
    CatSuggestion {
        name: String,
        purpose: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        project: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        project_name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rules: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        brief: Option<String>,
        state: cats::SuggestState,
        /// The agent was told how the person answered (in the words before its next run).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        told: bool,
    },
    /// A Cattain's thread was woken by a thread of its crew (version 23): the centred note before the run that read it. `status` is
    /// how its turn ended (`done`, `failed`, `stopped`, `interrupted`, `asked`) or `needs_you` for a request waiting on the person;
    /// `summary` its last words (or the request), shortened to 16 KB; `question` what it asked, when it asked.
    CrewWake {
        thread: TaskId,
        title: String,
        status: String,
        summary: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        files: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        question: Option<String>,
    },
    /// The thread was woken by a timer, a watch or a standing round (version 24): the centred note before the run that read it.
    /// `note` is what the agent said the timer or watch is for (a round: its name); `detail` what happened (the files that changed,
    /// the check's last output, the round's words); `at_ms` the time a timer was set for, or a round was due.
    EventWake {
        event: EventKind,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        note: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        detail: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at_ms: Option<i64>,
        /// The timer or watch (`wait_…`) or round (`round_…`) it came from.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        from: String,
    },
    /// What the agent of another thread handed this one when it made it (version 27, `make_cattain` with a brief): "From the agent in
    /// “Plan the iOS release”", the brief, and Start while the thread has not run. Nothing runs until the person presses Start.
    Brief {
        /// The thread whose agent wrote it, and its title then.
        from: TaskId,
        thread: String,
        text: String,
    },
}

/// A failure the person can do something about (docs/knowledge/needs-you.md). Every other failure is a notice only.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureKind {
    /// The agent CLI is not installed.
    NotInstalled,
    NotSignedIn,
    UsageLimit,
    /// The folder the task works in is gone.
    FolderMissing,
    /// The CLI stopped unexpectedly, or said the run failed (version 31): the person can retry.
    Crashed,
    /// It said nothing for too long, so Neko stopped it (version 31).
    Stalled,
    /// It worked for the longest one run may work, so Neko stopped it (version 31).
    TimedOut,
    /// The model provider was busy or overloaded and Claude Code's own retries ran out (version 42, `transcript.md`, "When the provider
    /// is busy"): the person can try again, or with another model.
    Busy,
    /// The project's checks still failed after the agent's three tries (version 46, `checks.md`): Needs you offers Try again and Leave it.
    ChecksFailing,
}

impl FailureKind {
    /// A problem of the account or the Mac, not of one thread: Needs you shows it once, for Neko ([`Need::Account`]).
    pub fn is_account(&self) -> bool {
        matches!(self, FailureKind::NotInstalled | FailureKind::NotSignedIn | FailureKind::UsageLimit)
    }

    /// The run stopped unexpectedly: Needs you offers Retry.
    pub fn is_unexpected(&self) -> bool {
        matches!(self, FailureKind::Crashed | FailureKind::Stalled | FailureKind::TimedOut)
    }

    /// The provider was busy: Needs you offers Try again (and the thread's card, with another model).
    pub fn is_busy(&self) -> bool {
        matches!(self, FailureKind::Busy)
    }

    /// The thread's checks kept failing (version 46): Needs you offers Try again and Leave it.
    pub fn is_checks(&self) -> bool {
        matches!(self, FailureKind::ChecksFailing)
    }
}

/// What a busy provider cost a run (version 42): how many times Claude Code tried again, over how long (when known), and the model the
/// run asked for (the card offers the other one).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BusyInfo {
    /// The highest retry number Claude Code reported; 0 when it reported none.
    #[serde(default)]
    pub tries: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secs: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

impl BusyInfo {
    /// The model "Try again with" offers: Sonnet when the run was Opus, otherwise Opus. The id Claude Code takes, and its words.
    pub fn other_model(&self) -> (&'static str, &'static str) {
        if self.model.as_deref().is_some_and(|m| m.to_lowercase().contains("opus")) { ("sonnet", "Sonnet") } else { ("opus", "Opus") }
    }

    /// "Tried 6 times over 41 s.", or "Tried 6 times." when the time is not known; "It was busy each time." when no retry was reported.
    pub fn tried_words(&self) -> String {
        match (self.tries, self.secs) {
            (0, _) => "Claude Code gave up at once.".to_owned(),
            (n, Some(s)) => format!("Tried {} over {}.", times(n), span(s)),
            (n, None) => format!("Tried {}.", times(n)),
        }
    }
}

fn times(n: u32) -> String {
    if n == 1 { "once".to_owned() } else { format!("{n} times") }
}

fn span(secs: u32) -> String {
    if secs < 90 { format!("{secs} s") } else { format!("{} min", (secs + 30) / 60) }
}

/// One retry of a busy provider, as it happens (version 42).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RetryNote {
    pub attempt: u32,
    #[serde(default)]
    pub max: u32,
    /// How long Claude Code waits before this try, in ms.
    #[serde(default)]
    pub delay_ms: u64,
}

/// The most answers an `ask_person` question offers.
pub const MAX_OPTIONS: usize = 4;
/// The longest answer it offers, in characters.
pub const MAX_OPTION_CHARS: usize = 80;

/// What Claude Code's own person-facing tools put to the person (version 31): a request with a card of its own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PersonAsk {
    /// `ExitPlanMode`: the plan, to approve (the run goes on to do it) or to send back with a note ("Keep planning").
    Plan { plan: String },
    /// `AskUserQuestion`: one or more questions, each with its answers to pick from.
    Questions { questions: Vec<AskQuestion> },
}

/// One question of an `AskUserQuestion` call.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskQuestion {
    pub question: String,
    /// A word or two over it ("Branch").
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub header: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<AskOption>,
    /// More than one answer may be picked.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub multi: bool,
}

/// One answer to pick.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskOption {
    pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
}

/// The person's answer to one question of an `AskUserQuestion` request: the question as asked and what they picked or wrote (several
/// picks of a multi-select joined with ", ").
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionAnswer {
    pub question: String,
    pub answer: String,
}

/// What a "Needs you" item waits for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Need {
    /// A pending permission request, whole.
    Permission { permission: Permission },
    /// The run ended with a question: its last words, shortened to a line or two (or what the agent asked with `ask_person`). A
    /// follow-up that names this run answers it. `kitten`: the kitten whose question the agent passed up, `via` the kittens it came
    /// through on the way (version 20); `unanswered`: Neko passed it up because the agent did not answer it.
    Question {
        run: RunId,
        question: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        kitten: Option<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        via: Vec<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        unanswered: bool,
        /// The answers the agent offered (version 31): a button each, beside a box for the person's own words.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        options: Vec<String>,
    },
    /// The run failed for a reason the person can act on: the notice's words, what to do next, and the one line to copy (a
    /// sign-in or install command) when there is one.
    Failure {
        failure: FailureKind,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        next: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        command: Option<String>,
    },
    /// A plugin waits for the person to approve exactly what it will run (or, when it changed, to approve it again). It belongs to no
    /// task: the item's `task`, `workspace`, `cat` and `cat_name` are empty and its `title` is the plugin's name.
    Plugin { ask: PluginAsk },
    /// Kittens the agent wrote down as drafts, or that wait for the person's Start before a thread's first kitten runs (version 31):
    /// one item per thread, `count` of them, Start runs them all.
    Drafts { count: u32 },
    /// Claude Code is not installed, not signed in, or at its usage limit (version 31): one item for Neko, with no task. Sends are held
    /// while it is not installed or not signed in. `resets` says when a usage limit resets, in words ("at 15:00"), when it is known.
    Account {
        failure: FailureKind,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        next: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        command: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        resets: Option<String>,
    },
    /// A Cattain wrote its RULES.md or CREW.md (version 27): the change waits as a proposal until the person applies or discards it.
    /// The item's `task` is the Cattain's own thread, `title` its name.
    Proposal { proposal: cats::Proposal },
    /// Neko tried to merge a kitten's branch into the thread's and it conflicts (version 29): the kitten, its branch and the files.
    /// The thread's branch was left as it was. Item id `merge:<part id>`.
    MergeConflict { part: PartId, kitten: String, branch: String, files: Vec<String> },
    /// A thread's agent suggested a cat (version 56): Make cat or Not now. The lowest priority: it is listed after everything else, and
    /// it never notifies or counts on the Dock icon. Item id `suggest:<part id>`; the item's `task` is the thread that asked.
    CatSuggestion { part: PartId, name: String, purpose: String },
    /// The thread's account ran out of its usage limit (version 57): "Work is out until 17:05. Continue on Personal?". One button for each
    /// other account that is signed in and not known to be out (`options`), and Wait. Nothing happens by itself: the person's press on
    /// one of the buttons goes on in the same thread on that account (`continue_on_account`); Wait leaves the thread as it is, to be sent to
    /// again when the limit has reset. `resets` is Claude Code's own words for when ("at 17:05"); `resets_ms` the same as a time. Item
    /// id `limit:<part id>`.
    Limit {
        account: String,
        account_name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        resets: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        resets_ms: Option<i64>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        options: Vec<accounts::AccountChoice>,
    },
}

impl NeedsItem {
    /// A suggestion, not a request: it waits at the end of the list, never notifies and never counts on the Dock icon.
    pub fn is_low(&self) -> bool {
        matches!(self.need, Need::CatSuggestion { .. })
    }
}

/// One thing waiting for the person, derived by the daemon from what it stores (permissions, runs, notices). The list is oldest
/// first, grouped by workspace.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NeedsItem {
    /// Stable while it waits: `perm:<id>`, `question:<run id>`, `failure:<part id>`, `plugin:<id>`, `proposal:<cat>:<file>`.
    pub id: String,
    pub task: TaskId,
    pub workspace: String,
    /// The task's title.
    pub title: String,
    /// The task's cat and its name; both empty for a thread that has none (version 14: the app does not say them).
    #[serde(default)]
    pub cat: String,
    #[serde(default)]
    pub cat_name: String,
    /// Since when it has waited (ms since the epoch).
    pub since_ms: i64,
    pub need: Need,
    /// The subagent's number when the item is its own ("1.2"): then `title` is the thread's, and the item reads "Kitten 1.2 asks".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent: Option<String>,
}

/// One piece of a task's transcript, in order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Part {
    pub id: PartId,
    pub task: TaskId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<RunId>,
    /// Its place in the task's transcript.
    pub seq: u64,
    pub at_ms: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_ms: Option<i64>,
    pub body: PartBody,
}

/// Where a permission request stands. Pending is the only state that can be answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionState {
    Pending,
    Allowed,
    /// Allowed, and the same kind of step is allowed for the rest of this task.
    AlwaysAllowed,
    Denied,
    /// The run ended before anyone answered.
    Expired,
}

/// A person's answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    AllowOnce,
    AlwaysAllow,
    Deny,
}

/// The agent asking to do something risky.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Permission {
    pub id: PermissionId,
    pub task: TaskId,
    pub run: RunId,
    /// The tool's own name ("Bash").
    pub tool: String,
    /// What it wants to do, in words ("Run a command").
    pub title: String,
    /// Why Neko asks.
    pub why: String,
    /// The exact command, path or address.
    pub detail: String,
    /// Deletes or overwrites: no default answer, no "always".
    pub destructive: bool,
    /// Claude Code's own `ExitPlanMode` or `AskUserQuestion` (version 31): the plan or the questions, drawn as a card of their own and
    /// answered with `answer_permission`'s `note` (Keep planning) or `answers`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub person: Option<PersonAsk>,
    /// What "Always allow" would let go ahead for the rest of the thread, in words ("cargo and git commands", version 27). Empty:
    /// it is never offered (a destructive step, a protected path, a command line Neko cannot see all of).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub always: String,
    /// Why no "Always" is offered, in Neko's words (version 44): "Neko cannot see all of this command, so it asks every time."
    /// Empty when "Always" is offered, and for a card of its own (a question, a plan, a draft).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub never: String,
    /// The person took the "always" rule this answer made away (version 44): it no longer applies, and the next request asks again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub removed: bool,
    /// A step that sends, posts or pays for the person (version 34): shown as a draft card with the exact fields, editable, and
    /// answered only with `answer_draft`. Never "Always"; `always` is empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft: Option<outbox::Draft>,
    pub state: PermissionState,
    pub asked_ms: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answered_ms: Option<i64>,
}

/// A rule the person made by answering "Always allow" in a thread, as the thread's Overview lists it (version 44).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    /// The answer that made it: `remove_rule` takes this.
    pub permission: PermissionId,
    /// The thread or kitten where it was answered.
    pub task: TaskId,
    /// What it lets go ahead, in words ("git and cargo commands").
    pub words: String,
    pub at_ms: i64,
}

/// How a new task's agent may act (docs/knowledge/permissions.md).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PermissionMode {
    /// Claude Code's own rules, as in the terminal: what the person's settings allow runs without asking; what Claude Code would
    /// ask about is asked in the task. Neko adds nothing. The default, and what a store with no mode stored reads as.
    #[default]
    Follow,
    /// Enforced by Neko whatever the person's settings say: reading and editing inside the task's folder go ahead; every command,
    /// other folders, the network and anything destructive ask.
    Ask,
    /// Everything goes ahead.
    Full,
}

/// The daemon's settings a screen may change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    /// The runtime new tasks use ("claude").
    pub runtime: String,
    pub permission_mode: PermissionMode,
    /// Also give runs the MCP servers in the person's own Claude Code settings. Off by default: a run gets only Neko's own tool and
    /// the plugins the person approved (docs/knowledge/subagents.md).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub own_mcp: bool,
    /// While the agent works, Return queues the words and ⌥Return steers them (version 16). Off: Return steers, ⌥Return queues. The
    /// screen reads it to choose the mode it sends; the daemon never reads it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub queue_first: bool,
    /// Ask before a thread's first kitten (version 19): it is made a draft the person Starts. Off: kittens start by themselves.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ask_first_subagent: bool,
    /// The Mac may sleep while Neko works (version 26). Off (the default): while a run works, or a round is due within five minutes,
    /// the daemon keeps the Mac from sleeping when it is left idle (docs/knowledge/run-guard.md, "Sleep").
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mac_may_sleep: bool,
    /// After Neko restarts, continue interrupted threads (version 26): each thread whose run a restart cut off gets a new run that
    /// resumes its conversation with "Neko restarted; continue." Off by default (docs/knowledge/run-guard.md, "A restart").
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub resume_after_restart: bool,
    /// Settle threads a day after they are done (version 43): a thread that has been idle for a day with nothing waiting (no request,
    /// nothing unread, no timer or watch, no open copy with unlanded work) goes to the Settled fold. Off by default.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub settle_after_done: bool,
}

/// An agent CLI Neko knows, as found on this Mac.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeInfo {
    /// "claude", "codex", "gemini".
    pub id: String,
    /// "Claude Code".
    pub name: String,
    pub found: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// None when the CLI cannot say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signed_in: Option<bool>,
    /// Which login, in words ("Claude subscription (Max)", "API key").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub login: Option<String>,
    /// The one line that signs in.
    pub sign_in: String,
    /// The one line that installs it.
    pub install: String,
    /// Whether this Neko can run it yet.
    pub supported: bool,
    /// What the CLI's own settings let it do without asking, in one line ("Your Claude Code settings allow Bash, Edit and Write
    /// without asking."). Read from its settings files, never written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rules: Option<String>,
    /// Its `--help` lists an effort flag, so a thread's Effort chip can be shown (version 31).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub effort: bool,
    /// The models the CLI itself lists (version 58), for a runtime whose models Neko does not know by heart (Codex: read from its own
    /// offline catalogue). Empty for Claude Code, whose aliases are `cats::MODELS`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<ModelChoice>,
}

/// One model a runtime offers: the name the CLI takes, its words and one plain line.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelChoice {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub line: String,
}

/// What a day's runs used, as reported.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct UsageTotal {
    pub runs: u32,
    pub input_tokens: u64,
    pub output_tokens: u64,
    /// The sum of the costs reported; None when no run reported one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
    /// Some of the cost is an API-equivalent price, not money charged.
    pub api_equivalent: bool,
}

/// A task with everything said and done in it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Transcript {
    pub task: Task,
    pub runs: Vec<Run>,
    pub parts: Vec<Part>,
    pub permissions: Vec<Permission>,
    /// The messages waiting above the composer now, oldest first (version 16).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub queued: Vec<Queued>,
}

/// How words typed while the agent works reach it (version 16).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SendMode {
    /// Into the running agent's open input: it reads them at its next step. Today's behaviour, and the default.
    #[default]
    Steer,
    /// The daemon keeps them and sends them as the next run when this one ends.
    Queue,
    /// The turn is stopped and the words start a new turn at once.
    Interrupt,
}

/// What a message above the composer is doing (version 16).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QueuedKind {
    /// Held by the daemon; the next run starts with it when this one ends well.
    Queued,
    /// Sent into the running agent, which has not read it yet. It cannot be taken back.
    Steered,
    /// The turn is being stopped; a new one starts with these words.
    Interrupting,
    /// Steered into a run that ended before the agent read it, and held for the person: "Not read" with Send (version 27). A steer
    /// left unread by a run that ended well is queued instead, and goes next.
    Unread,
}

/// What became of words sent to a thread (version 27): `follow_up` replies with it. A send that was refused is an error with words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "fate", rename_all = "snake_case")]
pub enum SendFate {
    /// They started a run, this one: its person part opens it.
    Started { run: RunId },
    /// They wait above the composer and go when the run that is going ends (the row `queued` says so).
    Queued { queued: QueuedId },
    /// They were written into the running agent; the row `queued` says "Steered" until the agent reads them.
    Steered { queued: QueuedId },
}

/// A message waiting above a thread's composer, until it is read, sent or discarded (version 16).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Queued {
    pub id: QueuedId,
    pub task: TaskId,
    pub words: String,
    pub kind: QueuedKind,
    /// Milliseconds since the Unix epoch.
    pub at_ms: i64,
}

/// What a screen asks.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Request {
    /// The first request: who the screen is and which contract it speaks.
    Hello { client: String, protocol: u32 },
    /// Every task of every workspace, newest first.
    ListTasks,
    /// A new task from the person's words, in `workspace` (None: General). It has no cat (version 14). In a git project it works in a
    /// worktree of its own, from `from_branch` when given (else from the commit the checkout is on); `in_folder` works in the
    /// project's folder itself instead. Its agent starts by itself.
    CreateTask {
        words: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        workspace: Option<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        in_folder: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from_branch: Option<String>,
        /// A Cattain's id (version 21): the thread is in its crew, and reads its CREW.md on every run. Refused for a retired one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        crew: Option<String>,
    /// The thread's own model, effort and access from its first run (version 38), the same three as `set_choices`; none each until the
    /// person chose. An access wider than the cat's, for a thread in a clowder, is refused (`escalation_denied`) and no thread is made.
    #[serde(default, skip_serializing_if = "Choices::is_empty")]
    choices: Choices,
    },
    /// The branches a new thread in this project can start from (version 14): whether its folder is a git repository, the branch the
    /// checkout is on, and the local branches.
    ListBranches { workspace: String },
    /// Every cat: the active ones first (oldest first), then the retired.
    ListCats,
    /// A new cat. No face: the first of [`cats::FACES`] no active cat has.
    CreateCat {
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        face: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        purpose: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        workspace: Option<String>,
    },
    RenameCat { cat: String, name: String },
    SetCatFace { cat: String, face: String },
    /// An empty purpose clears it.
    SetCatPurpose { cat: String, purpose: String },
    /// None: no default workspace.
    SetCatWorkspace {
        cat: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        workspace: Option<String>,
    },
    /// The model a Cattain's own thread asks for (version 21). None: the CLI's default.
    SetCatModel {
        cat: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
    },
    /// The access a Cattain's own thread runs with (version 21). None: the mode in Settings.
    SetCatAccess {
        cat: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        access: Option<PermissionMode>,
    },
    /// The mode for runs Neko starts by itself for a Cattain (version 27): its rounds, crew threads, wakes and kittens. None: "Ask
    /// before risky steps" (Full access when Settings say Full access). Never wider than the Cattain's own access. Answers `cat`.
    SetCatAway {
        cat: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        away: Option<PermissionMode>,
    },
    /// The projects (workspace ids) besides its own a Cattain may start crew threads in (version 27). Answers `cat`.
    SetCatProjects { cat: String, projects: Vec<String> },
    /// Writes the Cattain's proposed RULES.md or CREW.md (version 27): it becomes the file, and what was there its previous version.
    /// Answers `cattain_file`.
    ApplyCattainProposal { cat: String, name: String },
    /// Drops the Cattain's proposed RULES.md or CREW.md (version 27); the file stays as it is. Answers `cattain_file`.
    DiscardCattainProposal { cat: String, name: String },
    /// A Cattain's own thread (version 21), made the first time it is asked for: answers `task`. Every screen hears `task_created` and
    /// `cat_updated` when it was made now.
    OpenCattain { cat: String },
    /// One of a Cattain's files as it is on disk now ([`cats::FILES`]; version 21).
    GetCattainFile { cat: String, name: String },
    /// Saves RULES.md or CREW.md exactly as given (at most [`cats::MAX_RULES`] bytes); what was there becomes the previous version.
    /// NOTES.md and DIGEST.md are the Cattain's and are refused.
    SaveCattainFile { cat: String, name: String, text: String },
    /// Puts the previous version of RULES.md or CREW.md back; the current one becomes the previous.
    RestoreCattainFile { cat: String, name: String },
    /// Retire a cat: it takes no new tasks; its tasks stay readable. Any cat may be retired, the last one too.
    RetireCat { cat: String },
    /// Bring a retired cat back. Refused when [`cats::MAX_ACTIVE`] are active.
    BringBackCat { cat: String },
    /// Takes back a Cattain an agent made (version 22): it is retired, as the toast's Undo says. Refused for one made by hand and for
    /// one that has work already (its own thread ran, a thread in its crew, a round). Answers `cat`.
    UndoMakeCattain { cat: String },
    /// The person's answer to a card in which a thread's agent suggested a cat (version 56): `make` makes the cat exactly as the agent
    /// asked (its name, purpose, project, rules and brief), `false` is "Not now". Answers `ok`; the card changes in place (`part_changed`)
    /// and the agent is told the outcome in its next run. Refused when the card was answered already, or the cat cannot be made (the
    /// name is taken, the limit).
    AnswerCatSuggestion { task: TaskId, part: PartId, make: bool },
    /// Every round, in the order they were made, and whether every round is paused.
    ListRounds,
    /// A new round. `workspace` None is General. It is on unless `on` is false.
    CreateRound {
        name: String,
        words: String,
        /// The Cattain it belongs to (version 24: None, a round of nobody's).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cat: Option<String>,
        /// It posts its words into its Cattain's own thread instead of starting a thread (version 24).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        standing: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        workspace: Option<String>,
        schedule: Schedule,
        #[serde(default = "yes", skip_serializing_if = "is_true")]
        on: bool,
    },
    /// Change a round whole (the screen sends every field). A new schedule counts from now.
    UpdateRound {
        round: String,
        name: String,
        words: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cat: Option<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        standing: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        workspace: Option<String>,
        schedule: Schedule,
    },
    /// Turn a round on or off. Turning one on that the brake turned off clears the brake and counts from now.
    SetRoundOn { round: String, on: bool },
    /// Remove a round. Its past tasks stay.
    RemoveRound { round: String },
    /// Run a round now, whatever its schedule says (also while it is off or every round is paused). Refused while its last task is
    /// still working or waiting for the person.
    RunRoundNow { round: String },
    /// Pause every round at once, or let them go on. Kept across restarts.
    SetRoundsPaused { paused: bool },
    /// A round's last runs, newest first, at most [`rounds::HISTORY_KEPT`].
    RoundHistory { round: String },
    /// Debug builds only, and only with `NEKO_DEBUG_CLOCK=1` in the daemon's environment: moves the rounds scheduler's clock forward
    /// by `offset_ms` from the real one (None: back to real time). Any other daemon refuses it. For the QA rig.
    DebugClock {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        offset_ms: Option<i64>,
    },
    /// What happened in a window: from the person's last "mark read" (the first time, the last 24 hours) up to now. A window may be
    /// given (`from_ms` inclusive, `to_ms` exclusive; either may be left out), for tests and tools.
    GetBriefing {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from_ms: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to_ms: Option<i64>,
    },
    /// The person has read the briefing: its next window starts now. Answers with the new briefing.
    MarkBriefingRead,
    /// The morning time and whether the notification is posted.
    GetBriefingSettings,
    SetBriefingSettings { settings: BriefingSettings },
    /// Every plugin, in the order they were added.
    ListPlugins,
    /// Add what people already have for other tools: one MCP server's JSON, or a `{"mcpServers": {…}}` block. Each server becomes a
    /// plugin that waits for approval; nothing runs. `name` names a single server that has none. Secret values in the paste go to the
    /// Keychain. Answers with the plugins added.
    AddMcpJson {
        json: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
    },
    /// Add a folder with a `neko-plugin.json`. The plugin waits for approval; nothing runs.
    AddPluginFolder { folder: String },
    /// Change a pasted plugin's manifest. Its approval then no longer matches: it is `changed` until approved again. A plugin from
    /// a folder is changed by editing the folder's file.
    UpdatePluginManifest { plugin: String, manifest: Manifest },
    /// Approve exactly the manifest with this digest. Refused when the plugin's manifest is not that one any more.
    ApprovePlugin { plugin: String, digest: String },
    /// Say no to the manifest the plugin has now: it does not run and does not ask again until the manifest changes.
    DeclinePlugin { plugin: String },
    /// Approve every server of a project named with the digest shown (version 38). Answers with the plugins.
    ApproveProjectPlugins { workspace: String, plugins: Vec<plugins::ProjectDigest> },
    /// Say no to every server of a project that waits (version 38). Answers with the plugins.
    DeclineProjectPlugins { workspace: String },
    /// What a project brings, read from its folder now (version 38). Answers with `project_brings`.
    GetProjectBrings { workspace: String },
    /// A project's checks as they stand, with what Neko reads from the folder (version 46). Answers with `checks`.
    GetChecks { workspace: String },
    /// Turn a project's checks on or off (version 46). Answers with `checks`.
    SetChecksOn { workspace: String, on: bool },
    /// One check's switch (version 46). Answers with `checks`.
    SetCheckEnabled { workspace: String, check: String, enabled: bool },
    /// (The field is `check`, not `id`: a request's own `id` is the message's.) Add a command of the person's own (no `check`) or change one (version 46). The list becomes the person's. Answers with `checks`.
    SaveCheck { workspace: String, #[serde(default, skip_serializing_if = "Option::is_none")] check: Option<String>, name: String, command: String },
    /// Take a command off the list (version 46). Answers with `checks`.
    RemoveCheck { workspace: String, check: String },
    /// Go back to what Neko reads from the folder (version 46). Answers with `checks`.
    ResetChecks { workspace: String },
    /// How long one check may run, in seconds (version 46). Answers with `checks`.
    SetChecksTimeout { workspace: String, secs: u64 },
    /// A project's recipe for new threads (version 52). Answers with `project_recipe`.
    GetProjectRecipe { workspace: String },
    /// Set it; none is Just build (version 52). Answers with `project_recipe`.
    SetProjectRecipe { workspace: String, #[serde(default, skip_serializing_if = "Option::is_none")] recipe: Option<recipes::Recipe> },
    /// The house rules added to every run (version 52). Answers with `house_rules`.
    GetHouseRules,
    /// Switch the house rules and say their text; a `text` of none puts Neko's own text back (version 52). Answers with `house_rules`.
    SetHouseRules { on: bool, #[serde(default, skip_serializing_if = "Option::is_none")] text: Option<String> },
    /// What the person picks on a thread whose checks failed three times (version 46).
    AnswerChecks { task: TaskId, answer: checks::ChecksAnswer },
    /// Open a shell (`$SHELL -l`) in the thread's folder (version 47). `cols` and `rows` are the window's measure. Answers with `terminal`.
    OpenTerminal { task: TaskId, #[serde(default, skip_serializing_if = "Option::is_none")] cols: Option<u16>, #[serde(default, skip_serializing_if = "Option::is_none")] rows: Option<u16> },
    /// The thread's terminals, the dev server's too (version 47). Answers with `terminals`.
    ListTerminals { task: TaskId },
    /// What a terminal shows, `scroll` lines up from the live screen (version 47). With `since` equal to the screen's `rev` the answer
    /// is `terminal_screen` with no screen. Answers with `terminal_screen`.
    TerminalScreen { terminal: TerminalId, #[serde(default, skip_serializing_if = "Option::is_none")] since: Option<u64>, #[serde(default)] scroll: u32 },
    /// Keys, typed or pasted, to the terminal's process (version 47). Never to the agent. Answers `ok`.
    TerminalInput { terminal: TerminalId, text: String },
    /// The window measured the terminal (version 47). Answers `ok`.
    ResizeTerminal { terminal: TerminalId, cols: u16, rows: u16 },
    /// End a terminal's process (polite first, then for sure, by pid) and forget it (version 47). Answers `ok`.
    CloseTerminal { terminal: TerminalId },
    /// The last `lines` lines a terminal shows or kept, as plain text (version 47). Answers `terminal_text`.
    TerminalText { terminal: TerminalId, lines: u32 },
    /// A thread's dev server: what Start would run, and the one that runs (version 47). Answers `dev_server`.
    GetDevServer { task: TaskId },
    /// Start the thread's dev server in a terminal of its own (version 47). When one runs already and `replace` is false it answers
    /// `busy`, and the window asks the person; with `replace` the first is stopped. Answers `dev_server`.
    StartDevServer { task: TaskId, #[serde(default)] replace: bool },
    /// Stop it, keeping its output (version 47). Answers `dev_server`.
    StopDevServer { task: TaskId },
    /// Stop it and start it again (version 47). Answers `dev_server`.
    RestartDevServer { task: TaskId },
    /// What a project's dev server would run: the person's own command, and what its folder names (version 47). Answers `dev_command`.
    GetDevCommand { workspace: String },
    /// The person's own dev command for a project (the Project page), or none to read it from the project again (version 47). Answers `ok`.
    SetDevCommand { workspace: String, #[serde(default, skip_serializing_if = "Option::is_none")] command: Option<String> },
    /// The sessions Claude Code kept for a project's folder (version 49), or for the one folder the person picked (`folder`). Read only
    /// when asked, and only that folder. Answers `claude_sessions`.
    ListClaudeSessions { workspace: String, #[serde(default, skip_serializing_if = "Option::is_none")] folder: Option<String> },
    /// Bring the ticked sessions into a project as threads (version 49). A session already in Neko is not made twice. Answers `claude_imported`.
    ImportClaudeSessions { workspace: String, sessions: Vec<import::ImportPick> },
    SetPluginEnabled { plugin: String, on: bool },
    /// Set (or, with no value, clear) one declared setting. A secret goes to the Keychain and is never sent back.
    SetPluginSetting {
        plugin: String,
        key: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        value: Option<String>,
    },
    /// Which cats may use the plugin.
    SetPluginAccess { plugin: String, access: Access },
    /// Start the plugin's server, say hello as MCP does and list its tools, within [`plugins::CHECK_SECONDS`]. The answer comes when
    /// the check ends (the daemon is never held up by it); the result is also the plugin's last check. Only an approved plugin is run.
    TestPlugin { plugin: String },
    /// Remove a plugin and its Keychain items.
    RemovePlugin { plugin: String },
    /// Put a folder plugin's files back as they were when the person approved the version before this one (the daemon keeps the
    /// last two approved copies). The two copies swap, so going back twice is going forward. Only for an approved plugin that has one.
    GoBackPlugin { plugin: String },
    /// Safe mode (version 39): with `on`, every plugin is off for this connection's session (nothing is deleted, the switches are
    /// left as they were). It ends when the connection closes, or with `on: false`. Answered with [`Reply::SafeMode`].
    SetSafeMode { on: bool },
    /// Whether safe mode is on now.
    GetSafeMode,
    /// Forget a task: its record goes, and its worktree or scratch folder when nothing unsaved is in it. Refused while it runs and
    /// when its folder holds unsaved work.
    RemoveTask { task: TaskId },
    /// Every workspace, General first, then in the person's order; removed ones last.
    ListWorkspaces,
    /// Add a folder as a workspace. A folder already added is answered with its workspace (restored if it was removed).
    AddWorkspace { folder: String },
    RenameWorkspace { workspace: String, name: String },
    /// Remove a workspace from the list. Nothing on disk is touched; its tasks stay readable.
    RemoveWorkspace { workspace: String },
    /// The workspace's folder moved: here it is now.
    LocateWorkspace { workspace: String, folder: String },
    /// Put a workspace at `to` among the workspaces the person added and has not removed (0 is first, after General).
    MoveWorkspace { workspace: String, to: u32 },
    /// One task. (`task`, not `id`: the message's own `id` is the request's.)
    GetTask { task: TaskId },
    /// Push an event for every change from now on.
    Subscribe,
    /// A task's runs, parts and permission requests.
    GetTranscript { task: TaskId },
    /// Words in the task's composer: they continue the same conversation. With `answering`, they answer the question that run
    /// ended with, and are refused (`already_answered`) unless the task still waits on it.
    FollowUp {
        task: TaskId,
        words: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        answering: Option<RunId>,
        /// How the words reach an agent that is working (version 16); none is `steer`. With no run going every mode starts one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mode: Option<SendMode>,
    },
    /// `follow_up` with files and pictures (version 49): the daemon copies each under the thread's `.neko/attachments/`, ends the words with
    /// a line for each (`attach::line`) and sends them as `follow_up` would. Answers `sent`, or an error in words and nothing is sent.
    FollowUpAttached {
        task: TaskId,
        words: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mode: Option<SendMode>,
        attachments: Vec<attach::AttachmentIn>,
    },
    /// `create_task` with files and pictures for the first message (version 49): the thread is made, its folder prepared, each attachment
    /// copied in and named at the end of the words (`attach`), and its first run is told them. Refused as a whole (no thread is left) when one
    /// attachment is. With no words the thread is started on "Look at the attached."
    CreateTaskAttached {
        words: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        workspace: Option<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        in_folder: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from_branch: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        crew: Option<String>,
        #[serde(default, skip_serializing_if = "Choices::is_empty")]
        choices: Choices,
        attachments: Vec<attach::AttachmentIn>,
    },
    /// What the `@` and `/` menus offer a thread (version 49): its project's files matching `query`, skills and commands. Answers
    /// `mentions`.
    GetMentions {
        /// The thread (in view), or none for New thread's composer, which names the project in `workspace`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        task: Option<TaskId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        workspace: Option<String>,
        query: String,
    },
    /// Send a waiting message now: into the running agent, or as a new run when none is going (version 16). Replies `ok`, or
    /// `not_found` when it was already sent or discarded.
    SendQueuedNow { task: TaskId, queued: QueuedId },
    /// Take a waiting message back (Discard, or Edit, which puts its words in the composer) (version 16). Replies `ok`, or `not_found`
    /// when it was already sent. A steered message cannot be taken back: `refused`.
    DiscardQueued { task: TaskId, queued: QueuedId },
    /// A thread's own model, effort and access (version 31), all three at once: none is "as before the person chose" (the CLI's own
    /// model and effort, Settings' mode). A kitten or a clowder thread asking for an access wider than the thread or cat that started
    /// it is refused with `escalation_denied`. Replies `task`; the change reaches the next run.
    SetChoices {
        task: TaskId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        effort: Option<Effort>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        access: Option<PermissionMode>,
        /// The thread's recipe (version 52); none leaves it as it is (a recipe is never cleared, Just build is a choice too).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        recipe: Option<recipes::Recipe>,
    },
    /// Stop the task's running agent.
    StopTask { task: TaskId },
    /// The person opened the thread: it is read as of now. Replies `task`.
    MarkRead { task: TaskId },
    /// Make the thread unread again (the person asked). Replies `task`.
    MarkUnread { task: TaskId },
    /// Pin the thread to the top of the list, or unpin it (version 16). Pinning brings a settled thread back; a thread that is not a
    /// thread (a subagent) is refused. Replies `task`.
    PinTask { task: TaskId, pinned: bool },
    /// Put the thread in its group's Settled fold, or bring it back (version 16). Settling unpins; a thread that is working is
    /// refused (`refused`). Replies `task`.
    SettleTask { task: TaskId, settled: bool },
    /// Snooze the thread until a time, or end its snooze with `until` left out (version 43). A snoozed thread is out of the list and of
    /// Needs you and comes back unread at the time, or earlier when something new happens in it. A thread that is working, or
    /// archived, is refused; a time that has passed is `invalid_words`. Replies `task`.
    SnoozeTask { task: TaskId, #[serde(default, skip_serializing_if = "Option::is_none")] until: Option<snooze::SnoozeUntil> },
    /// Start a draft kitten (version 19): it runs when there is room. Replies `task`; a kitten that is not a draft is refused.
    StartDraft { task: TaskId },
    /// Start a thread on the brief an agent left in it (version 27, `make_cattain` with a brief): its first run is told the brief.
    /// Replies `sent`; refused once the thread has run.
    StartBrief { task: TaskId },
    /// Change a draft kitten's prompt (version 19). Replies `task`; a kitten that is not a draft is refused.
    EditDraft { task: TaskId, prompt: String },
    /// Throw a draft kitten away (version 19): it never runs and its card says so. Replies `task`.
    DiscardDraft { task: TaskId },
    /// Archive the thread, or restore it without a run (version 16). A thread that is working or waits on its subagents is refused. A
    /// message to an archived thread wakes it. Replies `task`.
    ArchiveTask { task: TaskId, archived: bool },
    /// Stop one timer or watch a thread waits on (version 24): Stop watching. A thread that waited on nothing else is at rest. Replies
    /// `ok`; one that already fired or ended is `not_found`.
    StopWaiting { task: TaskId, wait: String },
    /// A chat channel (version 35): is it on, has it a bot, whom is it paired with. Replies `channel`.
    GetChannel { channel: String },
    /// Turn a channel on or off (version 35). Off stops polling and sending and keeps the token and the pairing. Replies `channel`.
    SetChannelOn { channel: String, on: bool },
    /// The bot's token (version 35), sent once: the daemon checks it with the channel's service and keeps it in the Keychain. Never
    /// stored in the store, never in a reply or a log. Replies `channel`, or an error in words.
    SetChannelToken { channel: String, token: String },
    /// Make a new one-time pairing code (version 35), after the old one ran out or was used up. Replies `channel`.
    NewPairingCode { channel: String },
    /// Forget the paired chat (version 35). The token stays until Remove. Replies `channel`.
    UnpairChannel { channel: String },
    /// Remove a channel (version 35): off, unpaired, its token out of the Keychain, its messages and settings forgotten. Replies `channel`.
    RemoveChannel { channel: String },
    /// The Email plugin: is it on, whose address, which hosts, whether a password is kept, which cats may use it (version 36).
    /// Replies `email`.
    GetEmail,
    /// Turn Email on or off (version 36). Off keeps the settings and the password. Replies `email`.
    SetEmailOn { on: bool },
    /// Keep the address and the two hosts, and, when `password` is given, the app password (version 36): it goes up once, into the
    /// Keychain, and is never stored, logged or sent back. Replies `email`.
    SaveEmail { address: String, imap_host: String, smtp_host: String, #[serde(default, skip_serializing_if = "Option::is_none")] password: Option<String> },
    /// Test the login at both hosts now (version 36). Replies `email`, whose `check` says in words what worked or what failed.
    CheckEmail,
    /// Which cats may use Email (version 36): exactly these. None at first. Replies `email`.
    SetEmailCats { cats: Vec<String> },
    /// Remove Email (version 36): off, the settings forgotten, the password out of the Keychain. Replies `email`.
    RemoveEmail,
    /// The browser plugin: is it on, which Chrome, how many cat profiles (version 31). Replies `browser`.
    GetBrowser,
    /// Turn the browser plugin on or off (version 31). Off closes every browser it has open and keeps the profiles. Replies `browser`.
    SetBrowserOn { on: bool },
    /// Remove the browser plugin's data (version 31): every browser closed, every cat's profile (its sign-ins) deleted, the plugin off.
    /// Replies `browser`.
    RemoveBrowser,
    /// The latest picture of the browser of this thread's cat (version 31). Asked again while the Browser tab is shown. Replies
    /// `browser_shot`.
    BrowserShot { task: TaskId },
    /// The person takes over this cat's browser (version 31): a window opens on its profile, and the cat's runs wait. Replies `browser_shot`.
    BrowserTakeOver { task: TaskId },
    /// The person is done (version 31): the window closes, the sign-ins are kept, the cat has its browser again. Replies `browser_shot`.
    BrowserHandBack { task: TaskId },
    /// The person points at an element in the Browser tab (version 54): a frozen look at this cat's page, with every element in view.
    /// Refused when no page is open. Replies `browser_picked`.
    BrowserPick { task: TaskId },
    /// Find threads and kittens (version 18) by their titles and by what was said in them. `query` holds the words and any filters
    /// (`project:`, `status:`, `cat:`, `since:`: `docs/knowledge/search.md`); an empty query asks for the most recent threads. At most
    /// `limit` results (12 when none; never more than 50). Replies `found`.
    Search {
        query: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        limit: Option<u32>,
    },
    /// Answer a permission request. A request already answered is refused. For `AskUserQuestion` (version 31) `answers` are what the
    /// person picked, with `allow_once`; for `ExitPlanMode`, `deny` with a `note` is "Keep planning" and the note is what the agent reads.
    AnswerPermission {
        permission: PermissionId,
        decision: Decision,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        answers: Vec<QuestionAnswer>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        note: Option<String>,
    },
    /// The "always" rules of a thread and its kittens that still apply (version 44). Replies `rules`.
    GetRules { task: TaskId },
    /// A quick question in a fork of the thread's conversation (version 51): read-only, and never in the thread. `side` is an id the
    /// screen made; the answer streams as `side_answer` changes to screens watching the thread. Replies `ok`; refused (`refused`) with
    /// words when the thread has no conversation yet, the machine is too busy or too warm, or the thread is a kitten.
    AskSide { task: TaskId, side: String, question: String },
    /// Stop a side question and forget it (version 51). Replies `ok`.
    CloseSide { task: TaskId, side: String },
    /// Fork the thread at the end of `run` (None: its newest run that ended; version 51): a new thread in the same project with its own
    /// copy of the files as that run left them. `summary`: its conversation starts from a summary Neko writes, with no model; else it
    /// continues a fork of the whole conversation. Replies `task` (the new thread) or `refused` with words.
    ForkThread {
        task: TaskId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        run: Option<RunId>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        summary: bool,
    },
    /// Edit the person's last message (version 55): `run` is the run it started. The run's file changes are undone (refused in words when
    /// they cannot be), then `words` (with a line for each attachment kept, `attach::line`; `attachments` are new ones to keep as well) is sent as a
    /// new run in a fork of the conversation as it was before that run (a fresh conversation when it was the thread's first message). The old
    /// message and run stay, read-only, as an earlier version. Replies `sent`, or `refused` with words (`busy` while the thread works).
    EditMessage {
        task: TaskId,
        run: RunId,
        words: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        attachments: Vec<attach::AttachmentIn>,
    },
    /// Take away the rule an "Always allow" answer made (version 44). It stops applying at the next request. Replies `ok`;
    /// `not_found` for an answer that made none or whose rule is gone already.
    RemoveRule { permission: PermissionId },
    /// Answer a draft card (version 34): `send` true presses Send, false Skip. `input` is what the person wants sent, edited from the
    /// draft's own `input` (None: as drafted). A draft is answered here and nowhere else: `answer_permission` refuses it. Replies `ok`;
    /// a draft already answered is `already_answered`; one that waits behind another of the same cat is `refused`.
    AnswerDraft {
        permission: PermissionId,
        send: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        input: Option<serde_json::Value>,
    },
    /// What Neko sent for the person (version 34), newest first, at most `limit` (50 when none, never more than 500). Replies `ledger`.
    ListLedger {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        limit: Option<u32>,
    },
    /// Send this task's text as it streams (or none). Other changes reach every subscriber.
    WatchTask {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        task: Option<TaskId>,
    },
    /// The agent CLIs Neko knows, as found on this Mac, and the settings.
    ListRuntimes,
    SetSettings { settings: Settings },
    /// What runs started since `from_ms` used.
    DayUsage { from_ms: i64 },
    /// The Usage view: what runs that started since `from_ms` used, by kind, project, thread and kitten, with the limits (version 45).
    GetUsage { from_ms: i64 },
    /// What each model's runs since `from_ms` used and cost, as Claude Code reported (version 53). Replies `model_costs`.
    GetModelCosts { from_ms: i64 },
    /// One thread's use with its kittens', for its Overview (version 45).
    GetThreadUsage { task: TaskId },
    /// The limit windows Claude Code last reported (version 45).
    GetLimits,
    /// The Claude accounts (version 57), the default one first. `fresh` asks the CLI again whether each is signed in, instead of
    /// answering from what it said a minute ago. Replies `accounts`.
    ListAccounts {
        #[serde(default)]
        fresh: bool,
    },
    /// Add an account: a name, and a configuration folder (none: `~/.claude-<slug>`). The folder is made empty, and nothing in it is read.
    /// Replies `account`; `invalid_name` for a name that is empty, long or taken, `refused` for a folder that is another account's or not
    /// a place a folder can be made.
    AddAccount {
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        folder: Option<String>,
        /// Which runtime the account logs in to (version 58): `claude` when absent, `codex` or `gemini`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        runtime: Option<String>,
    },
    /// Rename an account (the default one too). Replies `account`.
    RenameAccount { account: String, name: String },
    /// Take an account off the list. Its folder is left as it is, and never read. The default account, and one that threads are on, are
    /// refused with words. Replies `ok`.
    RemoveAccount { account: String },
    /// A thread's own account, before its first run. Once a run has started the thread stays where it is (`refused`). Replies `task`.
    SetAccount { task: TaskId, account: String },
    /// The account a cat's or a project's new threads use; none: the default account. Replies `ok`.
    SetAccountDefault {
        scope: accounts::AccountScope,
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        account: Option<String>,
    },
    /// Sign an account in: opens a terminal that runs `claude auth login` with `CLAUDE_CONFIG_DIR` set to the account's folder, so the
    /// person completes the browser sign-in themselves. Replies `terminal`. The terminal belongs to no thread.
    SignInAccount {
        account: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cols: Option<u16>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rows: Option<u16>,
    },
    /// The out-of-limit card's Continue: a new thread on `account` that starts from a summary of this one (no model writes it), in the
    /// same folder or its own copy, with a line on each thread pointing to the other. Only a person's press asks it. Replies `task`
    /// (the new thread), or `refused` with words.
    ContinueOnAccount { task: TaskId, account: String },
    /// Everything waiting for the person now ("Needs you").
    ListNeeds,
    /// What a run changed, between its start and end checkpoints: the files, with their counts (no lines yet). No run: the whole
    /// task, from its first run's start to where its newest run left the folder ("All changes").
    GetDiff {
        task: TaskId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        run: Option<RunId>,
        /// Which changes: `run` (the default; with no `run` it means the thread, as it did before version 14), `thread`, or
        /// `uncommitted` (the folder now against its branch's newest commit).
        #[serde(default, skip_serializing_if = "undo::DiffSource::is_run")]
        source: undo::DiffSource,
    },
    /// One file's lines of that diff (paged per file). `full`: all of them, not cut at [`undo::CUT_LINES`].
    GetDiffFile {
        task: TaskId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        run: Option<RunId>,
        path: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        full: bool,
        #[serde(default, skip_serializing_if = "undo::DiffSource::is_run")]
        source: undo::DiffSource,
    },
    /// A thread's right pane in one reply: its folder and branch, what all its runs changed, and what is uncommitted now. The
    /// screen asks again when a run of the thread (or of one of its subagents) changes.
    GetOverview { task: TaskId },
    /// Put the task's files back as they were before `run`. Refused unless it is the run [`undo::offers`] offers Undo for. When
    /// files changed since the run ended the answer is `changed_since` with them, and nothing is touched; `anyway` then saves
    /// the folder as it is as a checkpoint of its own first, and undoes.
    UndoRun {
        task: TaskId,
        run: RunId,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        anyway: bool,
        /// The person answered "Undo this run's 2 commits?" (version 29): a run that committed is undone only with this.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        confirmed: bool,
    },
    /// Put the undone run's changes back, with the same check.
    RedoRun {
        task: TaskId,
        run: RunId,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        anyway: bool,
    },
    /// Version 29: new commits that revert the commits of a run that committed on a branch that is not Neko's own. Refused unless
    /// `confirmed` ("Revert this run's 2 commits on main?" was answered yes) and the run is the one [`undo::offers`] offers Revert for.
    /// The folder must have no uncommitted changes and the branch no newer commits.
    RevertRun {
        task: TaskId,
        run: RunId,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        confirmed: bool,
    },
    /// A press on a thread's merge card (version 29): Neko merges the kittens' branches into the thread's own branch (`git merge
    /// --no-ff`, all or nothing, never forced), moves it back (`undo`), or closes the card (`leave`). Refused with words while the
    /// thread works, when its folder has uncommitted changes, or when the thread does not work in a branch of its own.
    MergeKittens { task: TaskId, part: PartId, action: MergeAction },
    /// The Land row for a thread: its own branch against the one it began from (answers `land`; `refused` when it has none).
    GetLand { task: TaskId },
    /// Land the thread's branch in its base: `merge` (`git merge --no-ff`) or `squash` (one new commit). Only with `confirmed`
    /// (the question named both branches), only when `git merge-tree` finds no conflict, and the thread's branch is kept.
    Land {
        task: TaskId,
        how: LandHow,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        confirmed: bool,
    },
    /// What committing would hold (version 37): the thread's uncommitted files (generated ones left out) and a suggested message
    /// (answers `commit_plan`; `None` when there is nothing to commit).
    GetCommit { task: TaskId },
    /// Commit exactly `files` in the thread's folder with `message` (`git add` of those files, `git commit`; never `--no-verify`:
    /// a hook that fails is shown with its own words). On a branch that is not Neko's own, `branch` must name it.
    Commit {
        task: TaskId,
        message: String,
        files: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        branch: Option<String>,
    },
    /// What opening a pull request would do (version 50; answers `pr_plan`): the title and body Neko wrote, the base, and why it cannot
    /// yet ("gh is not signed in"). `None` when the thread has nothing to offer.
    GetPrPlan { task: TaskId },
    /// Push the thread's branch (`git push -u <remote> <branch>`) and open a pull request with the person's own `gh pr create`. Only the
    /// person's press sends it; `title` and `base` are as the sheet showed them, `draft` is remembered for the project.
    OpenPr { task: TaskId, title: String, body: String, base: String, #[serde(default)] draft: bool },
    /// Push the thread's new commits to its pull request (the person's press; or by itself when the project says so).
    PushPr { task: TaskId, pr: String },
    /// Start or stop looking at a pull request (Watching… · Stop watching).
    WatchPr { task: TaskId, pr: String, on: bool },
    /// A project's pull request settings (answers `pr_settings`).
    GetPrSettings { workspace: String },
    SetPrSettings { workspace: String, settings: PrSettings },
    /// What the thread's landing lines can do now (answers `landings`).
    GetLanded { task: TaskId },
    /// Take a landing back: `kind` is what the person confirmed (the daemon refuses when the base is no longer as that needs), and
    /// only with `confirmed`.
    UndoLand {
        task: TaskId,
        part: PartId,
        kind: LandUndoKind,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        confirmed: bool,
    },
    /// How much room undo takes (Settings ▸ Workspaces).
    UndoStorage,
    /// Remove every checkpoint: the hidden refs in repositories and Neko's shadow repositories. No run can be undone after.
    ClearUndo,
}

/// A request and the id its reply will carry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientMessage {
    pub id: u64,
    #[serde(flatten)]
    pub request: Request,
}

/// Why a request failed, as a code a screen can act on and words a person can read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// The screen speaks another version.
    ProtocolMismatch,
    /// Hello must come first.
    HelloFirst,
    /// The message was not one this version knows.
    BadRequest,
    /// Empty words, or too many.
    InvalidWords,
    NotFound,
    /// The permission request was already answered, or has expired.
    AlreadyAnswered,
    /// The task's agent is busy and cannot take this now.
    Busy,
    /// The store failed; the words say how.
    Internal,
    /// The folder is not there, not a folder, or cannot be read.
    InvalidFolder,
    /// Not allowed for this workspace or task (General cannot be removed; a removed workspace takes no new task); the words say
    /// why.
    Refused,
    /// The task's folder holds work that is not saved (uncommitted changes, or files in its scratch folder): nothing is deleted.
    UnsavedWork,
    /// A cat's name is empty, too long, or another cat's; the words say which.
    InvalidName,
    /// What was pasted or read is not a plugin Neko can keep; the words say why.
    InvalidPlugin,
    /// A kitten or a clowder thread asked for more access than the thread or cat that started it has (version 31); the words say who
    /// has what.
    EscalationDenied,
    /// Claude Code is not installed or not signed in (version 31): the send was held and nothing ran. Needs you has the account's
    /// item with what to do; the words say which.
    Account,
}

/// The daemon's answer to one request.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Reply {
    Hello { daemon: String, protocol: u32, workspace: String },
    /// What became of a follow-up (version 27).
    Sent { fate: SendFate },
    /// What Neko sent for the person, newest first (version 34).
    Ledger { entries: Vec<outbox::SentEntry> },
    Tasks { tasks: Vec<Task> },
    Task { task: Task },
    /// Subscribed; `revision` is the last change the store holds.
    Subscribed { revision: u64 },
    Transcript { transcript: Transcript },
    Runtimes { runtimes: Vec<RuntimeInfo>, settings: Settings },
    Settings { settings: Settings },
    DayUsage { usage: UsageTotal },
    Usage { report: UsageReport },
    /// Each model's use since `from_ms` (version 53), biggest first.
    ModelCosts { from_ms: i64, models: Vec<ModelUsage> },
    ThreadUsage { totals: ThreadTotals },
    Limits { limits: Vec<LimitWindow> },
    /// The Claude accounts (version 57), the default one first.
    Accounts { accounts: Vec<accounts::Account> },
    /// One account, after an add or a rename.
    Account { account: accounts::Account },
    Workspaces { workspaces: Vec<Workspace> },
    /// One workspace; `existed` when the folder added was already one.
    Workspace {
        workspace: Workspace,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        existed: bool,
    },
    /// What waits for the person, oldest first, grouped by workspace.
    Needs { items: Vec<NeedsItem> },
    /// Where a new thread in a project can start from. `git` is false for a folder that is not a repository (or has no commit yet):
    /// then there is no branch to choose and no worktree. `current` is the branch the checkout is on (None: detached).
    Branches {
        workspace: String,
        git: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        current: Option<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        branches: Vec<String>,
    },
    /// What a search found, best first (version 18). `problem` says in words why a filter could not be used (and then nothing was
    /// found). `took_ms` is how long the daemon took.
    Found {
        query: String,
        hits: Vec<Found>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        problem: Option<String>,
        #[serde(default)]
        took_ms: u32,
    },
    /// A run's (or a task's) changes, file by file.
    Diff { diff: DiffSummary },
    /// One file's lines.
    DiffFile { file: DiffPatch },
    /// A thread's overview (`get_overview`).
    Overview { overview: Overview },
    /// A thread's "always" rules, oldest first (version 44).
    Rules { task: TaskId, rules: Vec<Rule> },
    /// The Land row (`get_land`): None when the thread has no branch of its own, or nothing to land.
    Land { land: Option<Land> },
    /// What a commit would hold (`get_commit`): None when there is nothing to commit.
    CommitPlan { plan: Option<CommitPlan> },
    /// What opening a pull request would do (`get_pr_plan`, version 50).
    PrPlan { plan: Option<PrPlan> },
    /// A project's pull request settings (version 50).
    PrSettings { workspace: String, settings: PrSettings },
    /// What the thread's landing lines can do now (`get_landed`).
    Landings { items: Vec<LandedNow> },
    /// Undo or redo did nothing: these files changed since (paths in the task's folder). Asking again with `anyway` goes ahead.
    ChangedSince { files: Vec<String> },
    UndoStorage { storage: UndoStorage },
    Cats { cats: Vec<Cat> },
    Cat { cat: Cat },
    CattainFile { file: CattainFile },
    Briefing { briefing: Briefing },
    BriefingSettings { settings: BriefingSettings },
    /// Every round, and whether all are paused.
    Rounds { rounds: Vec<Round>, paused: bool },
    Plugins { plugins: Vec<Plugin> },
    /// Whether safe mode is on (version 39).
    SafeMode { on: bool },
    Plugin { plugin: Plugin },
    /// What a project brings (version 38).
    ProjectBrings { brings: ProjectBrings },
    /// The menus' lists for a thread (version 49).
    Mentions { mentions: attach::Mentions },
    /// A project's checks (version 46).
    Checks { checks: checks::ProjectChecks },
    /// A project's recipe for new threads (version 52).
    ProjectRecipe { workspace: String, recipe: recipes::Recipe },
    /// The house rules (version 52).
    HouseRules { rules: recipes::HouseRules },
    /// A terminal that was opened (version 47).
    Terminal { terminal: TerminalInfo },
    /// The sessions of a folder, listed (version 49).
    ClaudeSessions { sessions: import::ClaudeSessions },
    /// What an import made (version 49).
    ClaudeImported { result: import::ImportResult },
    /// A thread's terminals (version 47).
    Terminals { task: TaskId, terminals: Vec<TerminalInfo> },
    /// What a terminal shows (version 47): no `screen` when it is still the one at `since`.
    TerminalScreen { info: TerminalInfo, #[serde(default, skip_serializing_if = "Option::is_none")] screen: Option<TerminalScreen> },
    /// Lines of a terminal as plain text (version 47).
    TerminalText { id: TerminalId, text: String },
    /// A thread's dev server (version 47).
    DevServer { dev: DevServer },
    /// A project's dev command: the person's own, and what the folder names (version 47).
    DevCommand { workspace: String, #[serde(default, skip_serializing_if = "Option::is_none")] custom: Option<String>, #[serde(default, skip_serializing_if = "Option::is_none")] found: Option<String>, #[serde(default, skip_serializing_if = "Option::is_none")] source: Option<DevSource> },
    /// A chat channel (version 35).
    Channel { channel: ChannelInfo },
    /// The Email plugin (version 36).
    Email { email: EmailInfo },
    /// The browser plugin (version 31).
    Browser { browser: BrowserInfo },
    /// A cat's browser as the Browser tab shows it (version 31).
    BrowserShot { shot: BrowserShot },
    /// A frozen look at a cat's page for pointing at an element (version 54).
    BrowserPicked { pick: BrowserPick },
    Round { round: Round },
    /// A round's history, newest first.
    RoundRuns { runs: Vec<RoundRun> },
    /// Done; the change arrives as events.
    Ok,
    Error { code: ErrorCode, message: String },
}

/// Where a side question stands (version 51).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SideState {
    Working,
    Done,
    /// It could not be answered (`note` says why).
    Failed,
    /// Stopped by the person.
    Stopped,
}

/// A change, pushed to subscribed screens.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Change {
    TaskCreated { task: Task },
    TaskUpdated { task: Task },
    /// The newest line of a task's agent words changed while it works (version 31): only `latest_line`, so a row's second line follows
    /// the words without the whole task, and Needs you is not looked at again.
    TaskLine {
        task: TaskId,
        line: String,
        /// When the words came (the task's `activity_ms`): a row the person is not looking at turns unread.
        #[serde(default)]
        activity_ms: i64,
    },
    /// The task was removed (`remove_task`).
    TaskRemoved { task: TaskId },
    WorkspaceAdded { workspace: Workspace },
    /// Renamed, removed, restored, located or moved: the whole row as it is now.
    WorkspaceUpdated { workspace: Workspace },
    RunChanged { run: Run },
    /// A part was added or replaced whole.
    PartChanged { part: Part },
    /// Words appended to a part as they stream; sent only to screens watching the task, and not stored as an event (`revision`
    /// is the last stored change).
    PartDelta { task: TaskId, part: PartId, text: String },
    PermissionChanged { permission: Permission },
    SettingsChanged { settings: Settings },
    /// Whether the agent is thinking right now (no words arrive while it does); sent only to screens watching the task, never
    /// stored.
    Activity { task: TaskId, thinking: bool },
    /// Claude Code is trying a busy provider again (version 42): which retry this is and the most it will make; `retry: None` once it
    /// is over (the run goes on, or ends). Sent only to screens watching the task, never stored.
    Retrying { task: TaskId, retry: Option<RetryNote> },
    /// A side question's answer so far (version 51), the whole of it each time; sent only to screens watching the task, never stored and
    /// never part of the thread. `state` says whether it is still being written.
    SideAnswer { task: TaskId, side: String, text: String, state: SideState, #[serde(default, skip_serializing_if = "Option::is_none")] note: Option<String> },
    /// What waits for the person changed: the whole list as it is now (it is derived, never stored; `revision` is the change that
    /// caused it).
    NeedsChanged { items: Vec<NeedsItem> },
    /// A chat channel changed (version 35): paired, unpaired, a code made, a problem. The whole channel.
    ChannelChanged { channel: ChannelInfo },
    /// The Email plugin changed (version 36): the whole of it.
    EmailChanged { email: EmailInfo },
    CatAdded { cat: Cat },
    /// Renamed, a new face, purpose, project, model or access, retired or brought back: the whole cat as it is now.
    CatUpdated { cat: Cat },
    /// One of a Cattain's files changed (version 21): saved or restored by the person, or written by the Cattain (seen when one of its
    /// runs ends, and when the file is asked for).
    CattainFileChanged { file: CattainFile },
    RoundAdded { round: Round },
    /// Changed in any way (edited, switched, run, skipped, braked, a new next time): the whole round as it is now.
    RoundUpdated { round: Round },
    RoundRemoved { round: String },
    /// Every round was paused, or let go on. The rounds follow as `round_updated`.
    RoundsPaused { paused: bool },
    /// The briefing's content changed: the whole briefing for the current window (derived, never stored; sent only when it differs,
    /// apart from the moment it was made).
    BriefingChanged { briefing: Briefing },
    /// Claude Code reported a limit window (version 45): every window kept, whole. Stored, so a screen that connects later asks `get_limits`.
    LimitsChanged { limits: Vec<LimitWindow> },
    /// The accounts changed (added, renamed, removed, signed in or out, out of a limit or back): the whole list (version 57).
    AccountsChanged { accounts: Vec<accounts::Account> },
    BriefingSettingsChanged { settings: BriefingSettings },
    /// It is the morning time and the window has news: the screen posts the notification. Sent once a day at most, and not stored
    /// (`revision` is the last stored change). A daemon with no screen connected keeps it until one is, for that day.
    BriefingDue { counts: BriefingCounts },
    PluginAdded { plugin: Plugin },
    /// Approved, declined, changed, switched, set up, checked, left to other cats: the whole plugin as it is now.
    PluginUpdated { plugin: Plugin },
    PluginRemoved { plugin: String },
    /// Safe mode began or ended (version 39): every plugin is off while it lasts, and the screens read the plugins and the bundled
    /// cards again.
    SafeMode { on: bool },
    /// The messages waiting above a thread's composer changed: the whole list as it is now, oldest first (version 16).
    QueueChanged { task: TaskId, queued: Vec<Queued> },
}

/// What the daemon sends.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ServerMessage {
    Reply { id: u64, reply: Reply },
    /// `revision` is the store's event sequence number of this change.
    Event { revision: u64, change: Change },
}

/// The daemon's address, written to `daemon.json` in the data folder (mode 0600) while it runs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DaemonInfo {
    pub pid: u32,
    /// Always a loopback port: the daemon binds 127.0.0.1 only.
    pub port: u16,
    pub protocol: u32,
    pub version: String,
}

/// The file names in the data folder.
pub mod files {
    /// The daemon's address while it runs.
    pub const DAEMON: &str = "daemon.json";
    /// The per-install token (mode 0600). Every request carries it.
    pub const TOKEN: &str = "token";
    /// Held (an exclusive lock) by the one daemon of this folder.
    pub const LOCK: &str = "daemon.lock";
    /// The SQLite store.
    pub const STORE: &str = "neko.sqlite3";
    /// Scratch folders of tasks with no folder chosen, one per task.
    pub const SCRATCH: &str = "scratch";
    /// Git worktrees of tasks in a repository, one per task.
    pub const WORKTREES: &str = "worktrees";
    /// Undo's own folder: a shadow repository per task whose folder is not a git repository, and temporary index files.
    pub const UNDO: &str = "undo";
    /// Each Cattain's own folder, by its id: RULES.md, CREW.md, NOTES.md, DIGEST.md and reports/ (version 21). Its own thread runs
    /// here.
    pub const CATTAINS: &str = "cattains";
}

fn yes() -> bool {
    true
}

fn is_true(b: &bool) -> bool {
    *b
}

impl ClientMessage {
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

impl ServerMessage {
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

impl Reply {
    pub fn error(code: ErrorCode, message: impl Into<String>) -> Reply {
        Reply::Error { code, message: message.into() }
    }
}

impl TaskStatus {
    /// Whether an agent is at work on it now.
    pub fn is_active(self) -> bool {
        matches!(self, TaskStatus::Working | TaskStatus::NeedsYou)
    }
}

impl PartBody {
    /// The words a person would copy from it.
    pub fn text(&self) -> &str {
        match self {
            PartBody::Person { text } | PartBody::Agent { text, .. } | PartBody::Thinking { text, .. } | PartBody::Notice { text, .. } => text,
            PartBody::Tool { summary, .. } => summary,
            PartBody::Wake { summary, .. } | PartBody::CrewWake { summary, .. } => summary,
            PartBody::EventWake { detail, .. } => detail,
            PartBody::Subagent { title, .. } => title,
            PartBody::ToSubagent { text, .. } | PartBody::Brief { text, .. } => text,
            PartBody::CattainMade { name, .. } | PartBody::CatSuggestion { name, .. } => name,
            PartBody::Forked { title, .. } => title,
            PartBody::Permission { .. } | PartBody::RulesChanged { .. } | PartBody::Edited { .. } | PartBody::KittenMerge { .. } | PartBody::Landed { .. } | PartBody::Checks { .. } | PartBody::PullRequest { .. } => "",
        }
    }
}
