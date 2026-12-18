//! What the window holds, and what each thing the person or the daemon does changes in it. No drawing here and no I/O: the link
//! is reached only through [`App::send`].

use std::collections::{HashMap, HashSet};

use neko_protocol::{
    Briefing, BriefingSettings, Cat, Change, Decision, DiffPatch, DiffSummary, ErrorCode, GENERAL, Need, NeedsItem, Part, PartBody, Permission, PermissionId, PermissionMode, Reply, Request, Run, RunId, RunStatus, RuntimeInfo,
    ServerMessage, Settings, Task, TaskId, Transcript, UndoStorage, Workspace,
};
use rune::TextEdit;

use crate::link::{Conn, Incoming};
use crate::notify::{self, ClickDo, Here, Notifier, Switches};
use crate::window_place;

/// Under this window width the sidebar folds by itself (points).
pub const FOLD_BELOW: f32 = 1000.0;

/// How the app stands with its daemon.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Daemon {
    /// Not connected yet (just launched, or the daemon is starting).
    Starting,
    Connected,
    /// The connection ended; the link is trying again. The words say why.
    Lost(String),
    /// A picture or a test with no daemon at all.
    Absent,
}

/// How many of a workspace's tasks the sidebar shows before "Show more".
pub const SECTION_ROWS: usize = 8;

/// Something only the window's transaction can do (the folder panel, the Finder), asked from a handler that has none (a menu row,
/// the picker); `lib.rs`'s `poll` does it at the next frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// The Mac's folder panel, for a new workspace (`select`: the composer picks it) or for a workspace's folder that moved.
    PickFolder(Pick),
    Reveal(String),
    /// Words for the clipboard, made when the daemon's answer arrives (Copy diff waits for every file's lines).
    Copy(String),
    /// Bring the window forward (a notification or a link opened a task).
    Front,
    /// Scroll the conversation to the element with this key (a message Search found).
    ScrollTo(String),
    /// Open Terminal.app (the account band: sign in there).
    OpenTerminal,
    /// Open Terminal.app at a folder (a terminal's own "Terminal.app" button).
    OpenTerminalAt(String),
    /// Open an address in the person's own browser (a dev server's link).
    OpenUrl(String),
    /// The Mac's panel for files to attach to the message being written (`attach.rs`).
    PickFiles,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    Add { select: bool },
    Locate(String),
    /// A folder holding a plugin (`neko-plugin.json`), to add.
    PluginFolder,
    /// The folder a plugin's folder setting names: (plugin, setting key).
    PluginSetting(String, String),
    /// A folder whose Claude Code sessions the import sheet lists.
    ImportFolder,
}

/// A question the window is asking before it acts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Confirm {
    RemoveWorkspace(String),
    RemoveTask(TaskId),
    /// Undo (or redo) over files that changed since: the files, named in the question.
    UndoAnyway { task: TaskId, run: RunId, redo: bool, files: Vec<String> },
    /// Undo moves a thread's own branch back past the run's commits, or Revert adds commits that take them back (`revert`): the
    /// question names the commits and the branch ("Undo this run's 2 commits?").
    UndoCommits { task: TaskId, run: RunId, commits: u32, branch: Option<String>, revert: bool },
    /// Merge the kittens' branches into the thread's (the merge card's button): the question names every branch.
    MergeKittens { task: TaskId, part: neko_protocol::PartId, branches: Vec<String>, into: String },
    /// Land the thread's branch in its base (the Land row): the question names both branches.
    Land { task: TaskId, how: neko_protocol::LandHow, branch: String, base: String },
    /// Take a landing back (the landing line's Undo or Revert): the question names the base.
    UndoLand { task: TaskId, part: neko_protocol::PartId, kind: neko_protocol::land::LandUndoKind, branch: String, base: String, before: String },
    ClearUndo,
    /// Retire a cat (its id).
    RetireCat(String),
    /// Remove a round (its id): its past tasks stay.
    RemoveRound(String),
    /// Remove a plugin (its id): its settings and secrets go.
    RemovePlugin(String),
    /// Stop a thread whose kittens would stop with it (Thread ▸ Stop asks first).
    StopWithKittens { task: TaskId, kittens: usize },
    /// Put every key back to what it was (Settings ▸ Shortcuts ▸ Reset all).
    ResetKeys,
}

/// What a cat is doing, as the sidebar and its page say it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CatState {
    Napping,
    Working(usize),
    NeedsYou,
}

impl CatState {
    pub fn words(self) -> String {
        match self {
            CatState::Napping => "napping".to_owned(),
            CatState::Working(n) => format!("working on {n}"),
            CatState::NeedsYou => "waiting for you".to_owned(),
        }
    }
}

/// What the pane's Changes tab shows (docs/knowledge/undo.md): a run's changes, the thread's, or what is uncommitted in its folder.
#[derive(Clone, Debug, PartialEq)]
pub struct Review {
    /// The thread (a kitten's changes are the thread's).
    pub task: TaskId,
    pub source: neko_protocol::DiffSource,
    /// The run, for the source `Run`.
    pub run: Option<RunId>,
    /// The files must be asked for again (a run of the thread ended).
    pub stale: bool,
    /// Copy diff was pressed and waits for the last file's lines.
    pub copy_wanted: bool,
    /// The run the person opened it from: "This run" goes back to it.
    pub from: Option<RunId>,
    pub summary: Option<DiffSummary>,
    /// Why there is nothing to show.
    pub error: Option<String>,
    /// Each file's lines, as they arrive.
    pub patches: HashMap<String, DiffPatch>,
    /// Files open (each is folded until the person opens it; a small review opens on its own).
    pub open: HashSet<String>,
    /// The generated files at the end of the list are shown (folded into one line until then).
    pub show_generated: bool,
}

/// Why something was not done, in a small panel: the words, and a folder to reveal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub title: String,
    pub words: String,
    pub reveal: Option<String>,
}

pub struct App {
    /// Every task of every workspace, newest first, as the daemon last said.
    pub tasks: Vec<Task>,
    /// Every cat: the active ones first, then the retired (as the daemon last said).
    pub cats: Vec<Cat>,
    /// The Cattains' files, the words being edited in them, and the Profile's fields (`cattain.rs`).
    pub cattains: crate::cattain::Cattains,
    /// The panel that names a cat: a new one (None) or a rename (its id), and the name being typed.
    pub naming: Option<(Option<String>, TextEdit)>,
    /// What committing and landing can do for each thread, and the commit sheet (docs/knowledge/commit.md).
    pub ship: crate::ship::Ship,
    /// The workspaces: General first, then the person's order, then the removed ones (as the daemon last said).
    pub workspaces: Vec<Workspace>,
    /// The workspace New thread makes the next task in (General's id by default). Remembered for the next launch.
    pub workspace: String,
    /// The project chip's menu is open.
    pub picker_open: bool,
    /// What the composer remembers beyond its words: the activity bar, the folded queue, the mode menu, a recalled message (`composer.rs`).
    pub composer: crate::composer::Composer,
    /// What New thread asks beyond the project: where the thread works and the branch it starts from (`new_thread.rs`).
    pub new_thread: crate::new_thread::NewThread,
    /// Sections of the sidebar the person folded, by workspace id. Remembered for the next launch.
    pub folded: HashSet<String>,
    /// Sections showing every task, not only the newest [`SECTION_ROWS`].
    pub show_all: HashSet<String>,
    /// The place the sidebar's panel shows (Home, Threads, Cats or Needs you; `sidebar::model::Place`). Not remembered.
    pub side_place: crate::sidebar::model::Place,
    /// The sidebar's folds opened from rest: a project card's "and N more", a cat's clowder, the snoozed and settled, every thread
    /// (`sidebar::model`'s fold keys; a project's own fold is [`App::folded`]). Not remembered.
    pub side_open: HashSet<String>,
    /// The thread in view is read as its words arrive even when Neko is not in front. Only the QA rig sets it: it has no window to
    /// focus, and a real window that is behind another app must leave what arrives unread.
    pub read_unfronted: bool,
    /// How the Threads section is grouped (View ▸ Group by). Remembered for the next launch.
    pub grouping: crate::threads::Grouping,
    /// The Settled folds that are open, by group id (a project's, or `all`, or `archived`). Not remembered.
    pub settled_open: HashSet<String>,
    /// View ▸ Show settled: every Settled fold is open and the threads in it are listed. Remembered for the next launch.
    pub show_settled: bool,
    /// View ▸ Show archived: an Archived fold at the end of the Threads. Remembered for the next launch.
    pub show_archived: bool,
    /// Settings ▸ Appearance: the window's mode, the text size and the width of a thread's messages. Remembered for the next launch
    /// (`appearance.rs`).
    pub mode: crate::appearance::Mode,
    pub text_size: crate::appearance::TextSize,
    pub conversation_width: crate::appearance::Width,
    /// Settings ▸ Appearance ▸ Theme: the colour family (its light variant in Light, its dark one in Dark). Remembered likewise.
    pub theme_family: crate::themes::Family,
    /// The Snooze panel: the thread, the day chosen (0 today, 1 tomorrow, then the next days) and the time being typed.
    pub snooze_dialog: Option<crate::snooze::SnoozeDialog>,
    /// The Import from Claude Code sheet, while it is open (`import.rs`), and whether its quiet offer was dismissed for good.
    pub import: Option<crate::import::ImportSheet>,
    pub import_offer_dismissed: bool,
    /// The toasts showing (Settled, Archived, Unpinned, each with Undo), and their timers.
    pub toasts: crate::ui::toast::ToastHost,
    /// Where a thread is placed while it works: the time it had when it began (`threads.rs`), so its row does not move as it streams.
    pub sort_hold: HashMap<TaskId, i64>,
    /// The menu that is open (a workspace's, by `ws-menu-<id>`, or the task's, `task-more`).
    pub menu_open: Option<String>,
    /// Renaming a workspace: its id and the name being typed.
    pub renaming: Option<(String, TextEdit)>,
    pub confirm: Option<Confirm>,
    pub refusal: Option<Refusal>,
    /// What `poll` does at the next frame.
    pub effects: Vec<Effect>,
    /// The open task; None is New thread.
    pub open: Option<TaskId>,
    /// The words in New thread's composer.
    pub draft: TextEdit,
    pub daemon: Daemon,
    pub conn: Option<Conn>,
    /// The request that is creating a task from these words (kept until the daemon answers, then cleared or put back).
    pub creating: Option<(u64, String)>,
    /// One quiet line under the composer: why the last task could not be added.
    pub notice: Option<String>,
    /// The person's own choice of sidebar (⌃⌘S), until the window crosses [`FOLD_BELOW`] again.
    pub sidebar_choice: Option<bool>,
    /// The window's width at the last frame (None before the first layout).
    pub width: Option<f32>,
    /// Now, for "Today" and the greeting: milliseconds since the epoch, and the local zone's offset from UTC in seconds.
    pub now_ms: i64,
    pub utc_offset_s: i64,
    pub clock: fn() -> (i64, i64),
    /// The window's frame keeper (`window_place.rs`); `persist` only in the real window.
    pub window: window_place::Keeper,
    pub persist: bool,
    /// The title the window was last given.
    pub title_set: String,
    /// What the menu bar last showed (sidebar shown, full screen), so it is replaced only when that changes.
    pub menu_shown: Option<(bool, bool, bool, bool, u32)>,
    /// The keys the person changed (`keymap.rs`), kept in the prefs, and what Settings ▸ Shortcuts is doing.
    pub keymap: crate::keymap::Keymap,
    pub keys_ui: crate::keymap::Ui,
    pub full_screen: bool,
    /// Until when (seconds of the window's clock) the raw menu fix-ups keep running after a menu change.
    pub menu_fix_until: f64,
    pub handle: Option<rune::AppHandle<App>>,
    /// Each task's runs, parts and requests, as the daemon last said (loaded when the task is opened, kept by events).
    pub books: HashMap<TaskId, Book>,
    /// The words in each task's own composer.
    pub replies: HashMap<TaskId, TextEdit>,
    /// Attachments, and the `@` and `/` menus (`attach.rs`).
    pub attach: crate::attach::Attach,
    /// Side questions, the fork menu and the selection's bar (`side.rs`).
    pub side: crate::side::Side,
    /// The message editor and the versions in view (`edit.rs`).
    pub edit: crate::edit::EditState,
    /// Folds the person opened (by key).
    pub open_folds: HashSet<String>,
    /// Whether the task's conversation shows its newest content (it reports this).
    pub at_bottom: bool,
    /// Settings (⌘,) shows instead of the content.
    pub settings_open: bool,
    /// Which of Settings' pages shows (kept while Settings is closed, so ⌘, comes back to it).
    pub settings_page: crate::settings_view::Page,
    /// The words in Settings' search field (emptied each time Settings opens).
    pub settings_query: TextEdit,
    /// The option Search (⌘K) chose in Settings: marked on its page like a found option, until the page changes. And the scroll to it,
    /// waiting a frame or two for the page to be drawn (`search.rs`).
    pub settings_mark: Option<String>,
    pub settings_reveal: Option<(String, u8)>,
    /// The agent CLIs and the settings, as the daemon last said.
    pub runtimes: Option<(Vec<RuntimeInfo>, Settings)>,
    /// The person's home folder, so paths under it read `~/…` (None: shown whole).
    pub home: Option<String>,
    /// Whether each message's actions show (pointer over it or focus in it), by the message's key (rune-ui's `reveal_actions`).
    pub reveals: HashMap<String, crate::ui::message::Reveal>,
    /// The context ring's panel is open (in the open task's composer).
    pub context_open: bool,
    /// The task whose words stream to this window.
    pub watching: Option<TaskId>,
    /// Requests sent and what their reply is for.
    pub asked: HashMap<u64, Asked>,
    /// What to say to assistive technology at the next frame: a queue, merged into one announcement (`announce.rs`, [`App::say`]).
    pub announce: crate::announce::Queue,
    /// Return was pressed in Home before the daemon answered: the words in the composer are sent as soon as it does.
    pub queued: bool,
    /// The daemon's list of tasks has arrived (until then the sidebar says it is loading).
    pub tasks_loaded: bool,
    /// Since when the app has waited for its daemon (None: connected, or no daemon at all).
    pub waiting_since: Option<std::time::Instant>,
    /// How long the app waits for its daemon before it says so and offers Retry.
    pub slow_after: std::time::Duration,
    /// The slow line was drawn (so the frame that crosses the wait redraws once).
    pub slow_shown: bool,
    /// What waits for the person, oldest first, grouped by workspace: the daemon's list, replaced whole each time it changes.
    pub needs: Vec<NeedsItem>,
    /// The daemon's list has arrived.
    pub needs_loaded: bool,
    /// The Needs you list shows instead of the content (⌘2).
    pub needs_open: bool,
    /// The task the person came from to the list (Escape goes back to it).
    pub needs_back: Option<TaskId>,
    /// Items answered here, hidden at once until the daemon's list drops them (or a refusal brings one back).
    pub needs_hidden: HashSet<String>,
    /// The words in each question's reply box, by item.
    pub needs_replies: HashMap<String, TextEdit>,
    /// What is picked and typed on the cards that ask a question (`ask_card.rs`), by item id.
    pub ask_ui: HashMap<String, crate::ask_card::AskUi>,
    /// What Neko sent for the person, as the daemon last said (the list at the end of Needs you), and whether it shows.
    pub sent: Vec<neko_protocol::outbox::SentEntry>,
    pub sent_open: bool,
    /// One quiet line over the list ("That was already answered.").
    pub needs_notice: Option<String>,
    /// The element to focus at the next frame (the next item after one is answered).
    pub focus_next: Option<String>,
    /// The next focus move draws no ring: a page opened (by pointer or shortcut) puts the keyboard on its first item quietly.
    pub focus_quiet: bool,
    /// The request in the open task the window last moved the keyboard for (a new one takes it out of the composer).
    pub request_seen: Option<String>,
    /// The page of the card above the composer each thread shows (`pager.rs`): the item it is on and where that item stood.
    pub pager: HashMap<TaskId, (String, usize)>,
    /// When the keyboard last moved to another Needs you item: ⌘↩ is ignored for a moment after, so a doubled key cannot approve
    /// the next request unread (`needs_view.rs`).
    pub needs_moved: Option<std::time::Instant>,
    /// The answers this window gave to requests, newest last (the last few): tests and the QA driver read them; never sent.
    pub answers: Vec<(PermissionId, Decision)>,
    /// The threads and kittens this window asked to stop, newest last (the last few): tests and the QA driver read them; never sent.
    pub stops: Vec<TaskId>,
    /// The notification model and its poster (a recorder everywhere but the real window).
    pub notifier: Notifier,
    /// Neko is the frontmost app with its window focused (the real window reads it every frame).
    pub front: bool,
    /// Whether the system lets Neko post ([`notify::Allowed`]'s code), written by the system's answer on another thread.
    pub allowed: std::sync::Arc<std::sync::atomic::AtomicU8>,
    /// A task a link or a notification asked for before the daemon's list arrived.
    pub pending_link: Option<TaskId>,
    /// Clicks on a notification that came before the daemon answered (one may have launched the app): done once it does.
    pub pending_clicks: Vec<ClickDo>,
    /// The main window, for the Dock badge (the real window only).
    pub window_handle: Option<rune::WindowHandle>,
    /// The count the Dock icon shows now.
    pub badge_set: Option<u32>,
    /// A run's changes, open in the task (Review).
    pub review: Option<Review>,
    /// How much room undo takes (Settings ▸ Workspaces), as the daemon last said.
    pub undo_storage: Option<UndoStorage>,
    /// The right pane (docs/knowledge/app-shell.md): its tabs, its open state, each thread's overview.
    pub pane: crate::pane::Pane,
    /// Every round, oldest first, as the daemon last said (with each one's next time, status and last line).
    pub rounds: Vec<neko_protocol::Round>,
    /// Every round is paused.
    pub rounds_paused: bool,
    /// The daemon's list of rounds has arrived.
    pub rounds_loaded: bool,
    /// The Rounds page shows instead of the content (⌘3).
    pub rounds_open: bool,
    /// The Project page shows instead of the content: the project's id (`projects.rs`).
    pub project_open: Option<String>,
    /// What each project brings, as the daemon last said.
    pub project_brings: std::collections::HashMap<String, neko_protocol::ProjectBrings>,
    /// What each project's checks are, as the daemon says (protocol 45).
    pub project_checks: std::collections::HashMap<String, neko_protocol::checks::ProjectChecks>,
    /// Projects' recipes for new threads and the house rules (protocol 52).
    pub recipes: crate::recipes::Recipes,
    /// The add or edit form on the Project page's Checks.
    pub checks_form: Option<crate::checks::CheckForm>,
    /// Offer cards the person answered here.
    pub checks_answered: std::collections::HashSet<neko_protocol::PartId>,
    /// The New round / Edit panel, while it is open.
    pub round_form: Option<crate::rounds::RoundForm>,
    /// Every plugin, oldest first, as the daemon last said (docs/knowledge/plugins.md).
    pub plugins: Vec<neko_protocol::Plugin>,
    /// The Add sheet, what is pending on plugins, and the fields being typed in (`plugins.rs`).
    pub plugin_ui: crate::plugins::Ui,
    /// The browser plugin: whether it is on, each thread's cat's browser and its latest picture (`browser.rs`).
    pub browser: crate::browser::State,
    /// Terminals and the dev server in the right pane (`terminal.rs`).
    pub term: crate::terminal::State,
    /// Telegram: whether it is on, the token being typed, the code, whom it is paired with (`telegram.rs`).
    pub telegram: crate::telegram::State,
    /// Email: whether it is on, the address, hosts and app password being typed, which cats may use it (`email.rs`).
    pub email: crate::email::State,
    /// Claude accounts: the list, the add form, the sign-in terminal (`accounts.rs`).
    pub accounts: crate::accounts::State,
    /// The rounds whose history shows on their card, and each one's lines (newest first) as the daemon last said.
    pub round_history_open: HashSet<String>,
    pub round_history: HashMap<String, Vec<neko_protocol::RoundRun>>,
    /// What happened while the person was away, as the daemon last said (replaced whole each time it changes).
    pub briefing: Option<Briefing>,
    /// The Briefing page shows instead of the content (⌘4).
    pub briefing_open: bool,
    /// The task the person came from to the Briefing (Escape goes back to it).
    pub briefing_back: Option<TaskId>,
    /// The subagents whose own transcript was asked for (once each), so a card has its live line after a restart.
    pub sub_asked: HashSet<TaskId>,
    /// The prompt of each draft kitten as the person is editing it (the daemon has it too: it is saved a moment after a change).
    pub draft_edits: HashMap<TaskId, TextEdit>,
    /// The prompt last sent for a draft and when (seconds of the window's clock), so a change is saved once and never in a burst.
    pub draft_saved: HashMap<TaskId, (String, f64)>,
    /// The morning time and whether its notification is posted, as the daemon last said.
    pub briefing_settings: Option<BriefingSettings>,
    /// The Usage page shows instead of the content (⌘5, docs/knowledge/usage.md).
    pub usage_open: bool,
    /// The task the person came from to Usage (Escape goes back to it).
    pub usage_back: Option<TaskId>,
    /// The range Usage shows.
    pub usage_range: crate::usage::Range,
    /// What the daemon said for that range (None until it answers).
    pub usage: Option<neko_protocol::UsageReport>,
    /// Each model's runs and reported cost over the last 30 days, for the Model chip's menu (empty until the daemon answers).
    pub model_costs: Vec<neko_protocol::ModelUsage>,
    /// The limit windows Claude Code last reported, as the daemon keeps them (empty until one is).
    pub limits: Vec<neko_protocol::LimitWindow>,
    /// Each thread's use with its kittens', for its Overview line.
    pub thread_usage: HashMap<TaskId, neko_protocol::ThreadTotals>,
    /// The threads whose use was asked for and not yet answered, and those whose runs ended since it was.
    pub usage_asked: HashSet<TaskId>,
    pub usage_stale: HashSet<TaskId>,
    /// The morning time being typed in Settings ▸ Briefing.
    pub briefing_time: TextEdit,
    /// The Search palette (⌘K): its text, what the daemon found, and where to scroll once a found message's thread is open.
    pub palette: crate::search::Palette,
    /// Runs the person pressed Stop on that have not ended yet: a stop is polite first and may take a few seconds
    /// (docs/knowledge/run-guard.md), so the band says "Stopping…" meanwhile.
    pub stopping: std::collections::HashSet<neko_protocol::RunId>,
    /// The Sidebar lab while it is open (`sidebar_lab`): fake data only, never sent anywhere. None: the real sidebar.
    pub lab: Option<Box<crate::sidebar_lab::Lab>>,
    /// What the lab asks of the window at the next poll (its size, its appearance).
    pub lab_fx: Vec<crate::sidebar_lab::LabFx>,
    /// How many requests were handed to [`App::send`], connected or not (the lab's test proves it sends none).
    pub sends_tried: std::cell::Cell<u64>,
}

impl Review {
    pub fn new(task: TaskId, source: neko_protocol::DiffSource, run: Option<RunId>, from: Option<RunId>) -> Review {
        Review { task, source, run, stale: false, copy_wanted: false, from, summary: None, error: None, patches: HashMap::new(), open: HashSet::new(), show_generated: false }
    }
}

/// The picker's last line: a folder the person adds as a workspace, there and then.
pub const ADD_FOLDER: &str = "Add folder…";

/// How long the app waits for its daemon before a calm line says so, with Retry.
pub const SLOW_AFTER: std::time::Duration = std::time::Duration::from_secs(6);

/// What a sent request's reply is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Asked {
    /// A follow-up: its words go back in the box if it is refused.
    FollowUp(TaskId, String),
    /// Send now or Discard on a waiting message: a refusal is said in the notice under the composer.
    Queued,
    /// Edit on a waiting message: its words come back into the composer once it has left the list.
    EditQueued(TaskId, String),
    /// A folder added as a workspace; `select`: the composer makes the next task there.
    AddWorkspace { select: bool },
    /// A change to a workspace (rename, remove, locate, move): a refusal is said in a panel.
    Workspace,
    RemoveTask(TaskId),
    /// Pin, settle or archive (or their opposites): a refusal is said in a toast.
    Shelf,
    /// Make cat or Not now on a suggestion, by its Needs you item (`cattain.rs`): a refusal is said in a toast and the item comes back.
    Suggestion { item: String },
    /// A snooze: the toast says until when, with Undo; a refusal is said in a toast.
    Snooze,
    /// The import sheet's list of a folder's Claude Code sessions, or its Import.
    ImportList,
    Import,
    /// A change to the model, effort or access chips: a refusal is said under the composer.
    Choices,
    /// An answer from the Needs you list or a notification: a refusal says so plainly.
    Answer { item: String, task: TaskId, from_notification: bool },
    /// Undo or redo of a run: files changed since ask first; a refusal is said in a panel.
    Undo { task: TaskId, run: RunId, redo: bool },
    /// Revert on a run that committed on a branch that is not Neko's own.
    Revert,
    /// The menus' lists for `@` and `/` (`attach.rs`).
    Mentions,
    /// A side question (`side.rs`): a refusal is said in its panel.
    Side,
    /// A fork: the new thread opens when it comes; a refusal is said in a toast.
    Fork,
    /// Save on an edited message (`edit.rs`): a refusal is said in the editor.
    EditMessage,
    /// A press on a thread's merge card, or the Land row (the thread, to look at its overview again): a refusal is said in a panel.
    Landing { task: TaskId, merge: bool },
    /// What a commit would hold (`get_commit`), for the run card's and the Overview's Commit….
    CommitPlan(TaskId),
    /// What the thread's landing lines can do now (`get_landed`).
    Landed(TaskId),
    /// What opening a pull request would do (`get_pr_plan`), the sheet's Open, Push, Stop watching, and a project's settings
    /// (`pull-requests.md`).
    PrPlan(TaskId),
    OpenPr(TaskId),
    PushPr(TaskId),
    WatchPr,
    PrSettings,
    /// The commit sheet's Commit: a refusal (a hook's words) is said in the sheet.
    Commit(TaskId),
    /// A landing line's Undo or Revert, after its question: a refusal is said in a panel.
    UndoLand(TaskId),
    /// A review's file list, or one file's lines.
    Diff,
    /// A change to a cat: a refusal is said in a panel. `open`: the cat made opens its thread, on its Profile.
    Cat { open: bool },
    /// `open_cattain`: its own thread opens when it comes.
    OpenCattain,
    /// One of a Cattain's files, read, saved or restored.
    CattainFile,
    ClearUndo,
    /// A change to a round (switch, pause, remove): a refusal is said in a panel.
    Round,
    /// Save in the round panel: it closes when the daemon accepts it, and says why when it does not.
    RoundForm,
    /// Run now: a refusal is said in a panel.
    RoundRun,
    /// A round's history, for its card.
    RoundHistory(String),
    /// Add in the Add sheet: it closes when the daemon accepts the paste, and says why when it does not.
    PluginAdd,
    /// A folder added as a plugin.
    PluginFolder,
    /// A plugin's check: the answer comes up to ten seconds later.
    PluginTest(String),
    /// A change to one plugin (approve, decline, switch, a setting, who may use it); `item` is the Needs you card it came from.
    Plugin { plugin: String, item: Option<String>, did: crate::plugins::Did },
    PluginRemove(String),
    /// Safe mode asked for or left (`plugins.rs`).
    PluginSafe,
    /// Allow all or Deny on a project's servers (the card, or Settings).
    ProjectPlugins { item: Option<String>, did: crate::plugins::Did },
    /// What a project brings, for its page.
    ProjectBrings,
    /// A project's checks: the list, a switch, the form (protocol 45).
    Checks,
    Recipe,
    /// "Mark as read" in the Briefing.
    BriefingRead,
    /// A change to the briefing's settings (the morning time, its switch).
    BriefingSettings,
    Other,
}

/// A task's transcript as the window holds it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Book {
    pub runs: Vec<Run>,
    pub parts: Vec<Part>,
    pub permissions: HashMap<PermissionId, Permission>,
    /// The daemon's whole transcript arrived (until then, events only add to what is there).
    pub loaded: bool,
    /// The agent is thinking now (the daemon says so as it happens; never stored).
    pub thinking: bool,
    /// Claude Code is trying a busy provider again (protocol 42; never stored).
    pub retry: Option<neko_protocol::RetryNote>,
    /// What waits above the composer: queued, steered and interrupting messages (protocol 15), oldest first.
    pub queued: Vec<neko_protocol::Queued>,
}

impl Book {
    pub fn from(t: Transcript) -> Book {
        Book { runs: t.runs, parts: t.parts, permissions: t.permissions.into_iter().map(|p| (p.id.clone(), p)).collect(), loaded: true, thinking: false, retry: None, queued: t.queued }
    }

    fn run(&mut self, r: Run) {
        match self.runs.iter_mut().find(|x| x.id == r.id) {
            Some(x) => *x = r,
            None => {
                self.runs.push(r);
                self.runs.sort_by(|a, b| (a.started_ms, &a.id.0).cmp(&(b.started_ms, &b.id.0)));
            }
        }
    }

    fn part(&mut self, p: Part) {
        // A part that moved (the person's steered words, put where the agent read them) leaves its old place first.
        if let Some(i) = self.parts.iter().position(|x| x.id == p.id && x.seq != p.seq) {
            self.parts.remove(i);
        }
        match self.parts.iter_mut().find(|x| x.id == p.id) {
            Some(x) => *x = p,
            None => {
                let at = self.parts.iter().position(|x| x.seq > p.seq).unwrap_or(self.parts.len());
                self.parts.insert(at, p);
            }
        }
    }

    fn delta(&mut self, part: &neko_protocol::PartId, more: &str) {
        if let Some(p) = self.parts.iter_mut().find(|x| &x.id == part) {
            match &mut p.body {
                PartBody::Agent { text, .. } | PartBody::Thinking { text, .. } => text.push_str(more),
                _ => {}
            }
        }
    }

    /// The run in progress, if any.
    pub fn running(&self) -> Option<&Run> {
        self.runs.iter().rev().find(|r| r.status == RunStatus::Running)
    }

    /// What the task's runs cost so far, as reported (None when none reported a cost).
    pub fn cost(&self) -> Option<f64> {
        self.runs.iter().filter_map(|r| r.usage.as_ref().and_then(|u| u.cost_usd)).fold(None, |a, c| Some(a.unwrap_or(0.0) + c))
    }
}

/// The key of an item's row in the Needs you list.
pub fn need_key(item: &str) -> String {
    format!("need-{item}")
}

/// What is left, in words, after an item leaves the list.
fn left_words(n: usize) -> String {
    match n {
        0 => "Nothing in your inbox.".to_owned(),
        1 => "1 thing in your inbox.".to_owned(),
        n => format!("{n} things in your inbox."),
    }
}

/// The real clock: now and the local offset.
pub fn system_clock() -> (i64, i64) {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
    (now, crate::clock::local_offset_s(now / 1000))
}

impl Default for App {
    fn default() -> Self {
        App {
            tasks: Vec::new(),
            cats: Vec::new(),
            new_thread: crate::new_thread::NewThread::default(),
            cattains: Default::default(),
            naming: None,
            ship: Default::default(),
            workspaces: Vec::new(),
            workspace: GENERAL.to_owned(),
            picker_open: false,
            composer: Default::default(),
            folded: HashSet::new(),
            show_all: HashSet::new(),
            side_place: crate::sidebar::model::Place::Home,
            side_open: HashSet::new(),
            read_unfronted: false,
            grouping: crate::threads::Grouping::default(),
            settled_open: HashSet::new(),
            show_settled: false,
            show_archived: false,
            mode: crate::appearance::Mode::default(),
            text_size: crate::appearance::TextSize::default(),
            theme_family: crate::themes::Family::default(),
            conversation_width: crate::appearance::Width::default(),
            snooze_dialog: None,
            import: None,
            import_offer_dismissed: false,
            toasts: crate::ui::toast::ToastHost::new(),
            sort_hold: HashMap::new(),
            menu_open: None,
            renaming: None,
            confirm: None,
            refusal: None,
            effects: Vec::new(),
            open: None,
            draft: TextEdit::default(),
            daemon: Daemon::Absent,
            conn: None,
            creating: None,
            notice: None,
            sidebar_choice: None,
            width: None,
            now_ms: 0,
            utc_offset_s: 0,
            clock: || (0, 0),
            window: window_place::Keeper::default(),
            persist: false,
            title_set: String::new(),
            menu_shown: None,
            keymap: crate::keymap::Keymap::default(),
            keys_ui: crate::keymap::Ui::default(),
            full_screen: false,
            menu_fix_until: 0.0,
            handle: None,
            books: HashMap::new(),
            replies: HashMap::new(),
            attach: Default::default(),
            side: Default::default(),
            edit: Default::default(),
            open_folds: HashSet::new(),
            at_bottom: true,
            settings_open: false,
            settings_page: crate::settings_view::Page::default(),
            settings_query: TextEdit::default(),
            settings_mark: None,
            settings_reveal: None,
            runtimes: None,
            home: None,
            reveals: HashMap::new(),
            context_open: false,
            watching: None,
            asked: HashMap::new(),
            announce: crate::announce::Queue::default(),
            queued: false,
            tasks_loaded: false,
            waiting_since: None,
            slow_after: SLOW_AFTER,
            slow_shown: false,
            needs: Vec::new(),
            needs_loaded: false,
            needs_open: false,
            needs_back: None,
            needs_hidden: HashSet::new(),
            needs_replies: HashMap::new(),
            ask_ui: HashMap::new(),
            sent: Vec::new(),
            sent_open: false,
            needs_notice: None,
            focus_next: None,
            focus_quiet: false,
            request_seen: None,
            pager: HashMap::new(),
            needs_moved: None,
            answers: Vec::new(),
            stops: Vec::new(),
            notifier: Notifier::default(),
            front: true,
            allowed: std::sync::Arc::new(std::sync::atomic::AtomicU8::new(0)),
            pending_link: None,
            pending_clicks: Vec::new(),
            window_handle: None,
            badge_set: None,
            review: None,
            undo_storage: None,
            pane: crate::pane::Pane::default(),
            rounds: Vec::new(),
            rounds_paused: false,
            rounds_loaded: false,
            rounds_open: false,
            project_open: None,
            project_brings: std::collections::HashMap::new(),
            project_checks: std::collections::HashMap::new(),
            recipes: Default::default(),
            checks_form: None,
            checks_answered: std::collections::HashSet::new(),
            round_form: None,
            plugins: Vec::new(),
            plugin_ui: crate::plugins::Ui::default(),
            browser: crate::browser::State::default(),
            term: crate::terminal::State::default(),
            telegram: crate::telegram::State::default(),
            email: crate::email::State::default(),
            accounts: crate::accounts::State::default(),
            round_history_open: HashSet::new(),
            round_history: HashMap::new(),
            briefing: None,
            briefing_open: false,
            briefing_back: None,
            sub_asked: HashSet::new(),
            draft_edits: HashMap::new(),
            draft_saved: HashMap::new(),
            briefing_settings: None,
            usage_open: false,
            usage_back: None,
            usage_range: crate::usage::Range::Week,
            usage: None,
            model_costs: Vec::new(),
            limits: Vec::new(),
            thread_usage: HashMap::new(),
            usage_asked: HashSet::new(),
            usage_stale: HashSet::new(),
            briefing_time: TextEdit::default(),
            palette: Default::default(),
            stopping: Default::default(),
            lab: None,
            lab_fx: Vec::new(),
            sends_tried: std::cell::Cell::new(0),
        }
    }
}

/// Local midnight of the day `now_ms` is in, in milliseconds since the epoch.
pub fn midnight(now_ms: i64, utc_offset_s: i64) -> i64 {
    let local = now_ms / 1000 + utc_offset_s;
    (local.div_euclid(86_400) * 86_400 - utc_offset_s) * 1000
}

impl App {
    /// The open task, if it is one the daemon has.
    /// Why Merge, Undo, Redo and Revert wait on this thread right now: a run of it is going, and the daemon refuses them until it ends
    /// (`undo::guarded`). The buttons say it instead of a dialog after the press.
    pub fn busy_words(&self, task: &TaskId) -> Option<&'static str> {
        let going = self.books.get(task).is_some_and(|b| b.running().is_some()) || self.tasks.iter().any(|t| &t.id == task && t.status == neko_protocol::TaskStatus::Working);
        going.then_some("Neko is working on this thread. This waits until the run ends.")
    }

    pub fn open_task(&self) -> Option<&Task> {
        self.open.as_ref().and_then(|id| self.tasks.iter().find(|t| &t.id == id))
    }

    /// What the window's title says: the open task's title and its workspace's name, Settings, Needs you, else "Neko".
    pub fn window_title(&self) -> String {
        if let Some(w) = self.project_open.as_ref().and_then(|id| self.workspace_of(id)) {
            return format!("{} — project", w.name);
        }
        if self.settings_open {
            return "Settings".to_owned();
        }
        if self.needs_open {
            return "Inbox".to_owned();
        }
        if self.rounds_open {
            return "Schedules".to_owned();
        }
        if self.briefing_open {
            return "Catch up".to_owned();
        }
        match self.open_task() {
            Some(t) => {
                let title = if t.subagent.is_some() { self.crumb_words(t) } else { t.title.clone() };
                match self.workspace_of(&t.workspace) {
                    Some(w) => format!("{title} — {}", w.name),
                    None => title,
                }
            }
            None => "Neko".to_owned(),
        }
    }

    /// A cat by its id, active or retired.
    pub fn cat(&self, id: &str) -> Option<&Cat> {
        self.cats.iter().find(|c| c.id == id)
    }

    /// Adds or replaces a cat, keeping the daemon's order (active first, oldest first; then the retired).
    fn upsert_cat(&mut self, cat: Cat) {
        // The Profile's purpose follows a change saved elsewhere, unless the person is typing in it.
        if self.cattains.purpose.get(&cat.id).is_some_and(|d| !d.focused) {
            self.cattains.purpose.remove(&cat.id);
        }
        self.cats.retain(|c| c.id != cat.id);
        self.cats.push(cat);
        self.cats.sort_by(|a, b| (!a.is_active(), a.created_ms, &a.id).cmp(&(!b.is_active(), b.created_ms, &b.id)));
    }

    /// The active cats, oldest first.
    pub fn active_cats(&self) -> Vec<&Cat> {
        self.cats.iter().filter(|c| c.is_active()).collect()
    }

    /// A task's cat's name ("Neko" until the cats arrive).
    /// A cat's face id (the first face for a cat not known yet, as the portrait draws an unknown one).
    pub fn cat_face(&self, id: &str) -> &str {
        self.cat(id).map_or("", |c| c.face.as_str())
    }

    /// The name of the cat a task was given, when it has one (a thread has none: the words then say "the agent").
    pub fn cat_of(&self, task: &Task) -> Option<&Cat> {
        task.cat.as_deref().and_then(|c| self.cat(c))
    }

    /// The tasks a cat has at work now (working, waiting on a request, or asked a question), newest first.
    pub fn cat_work(&self, id: &str) -> Vec<&Task> {
        let mut v: Vec<&Task> = self.tasks.iter().filter(|t| t.is_thread() && t.cat.as_deref() == Some(id) && (t.status.is_active() || t.status == neko_protocol::TaskStatus::Asked)).collect();
        v.sort_by_key(|t| std::cmp::Reverse(t.created_ms));
        v
    }

    /// What a cat is doing now: something of it waits for the person, it works on some tasks, or it naps.
    pub fn cat_state(&self, id: &str) -> CatState {
        if self.visible_needs().iter().any(|i| i.cat == id && !i.is_low()) {
            return CatState::NeedsYou;
        }
        match self.tasks.iter().filter(|t| t.is_thread() && t.cat.as_deref() == Some(id) && t.status.is_active()).count() {
            0 => CatState::Napping,
            n => CatState::Working(n),
        }
    }

    fn cat_request(&mut self, r: Request, open: bool) {
        if let Some(id) = self.send(r) {
            self.asked.insert(id, Asked::Cat { open });
        }
    }

    /// A change to a cat from its Profile or Settings: a refusal is said in a panel.
    pub fn cat_change(&mut self, r: Request) {
        self.cat_request(r, false);
    }

    pub fn set_cat_face(&mut self, id: &str, face: &str) {
        self.menu_open = None;
        self.cat_request(Request::SetCatFace { cat: id.to_owned(), face: face.to_owned() }, false);
    }

    pub fn set_cat_workspace(&mut self, id: &str, workspace: Option<String>) {
        self.menu_open = None;
        self.cat_request(Request::SetCatWorkspace { cat: id.to_owned(), workspace }, false);
    }

    /// New cat…: the panel that names it.
    pub fn start_new_cat(&mut self) {
        let mut edit = TextEdit::default();
        edit.focused = true;
        self.naming = Some((None, edit));
    }

    pub fn start_rename_cat(&mut self, id: &str) {
        if let Some(c) = self.cat(id) {
            let mut edit = TextEdit::new(&c.name);
            edit.focused = true;
            self.naming = Some((Some(c.id.clone()), edit));
        }
    }

    /// The naming panel's button: make the cat (its page opens) or rename it.
    pub fn finish_naming(&mut self) {
        let Some((id, edit)) = self.naming.take() else { return };
        let name = edit.text.trim().to_owned();
        if name.is_empty() {
            return;
        }
        match id {
            None => self.cat_request(Request::CreateCat { name, face: None, purpose: None, workspace: None }, true),
            Some(id) if self.cat(&id).is_some_and(|c| c.name != name) => self.cat_request(Request::RenameCat { cat: id, name }, false),
            Some(_) => {}
        }
    }

    pub fn ask_retire_cat(&mut self, id: &str) {
        self.menu_open = None;
        self.confirm = Some(Confirm::RetireCat(id.to_owned()));
    }

    /// Bring back (Settings ▸ Cats).
    pub fn bring_back_cat(&mut self, id: &str) {
        self.cat_request(Request::BringBackCat { cat: id.to_owned() }, false);
    }

    pub fn workspace_of(&self, id: &str) -> Option<&Workspace> {
        self.workspaces.iter().find(|w| w.id == id)
    }

    /// The workspace Home's composer makes the next task in (General until the list arrives).
    pub fn chosen(&self) -> Option<&Workspace> {
        self.workspace_of(&self.workspace)
    }

    /// The workspace's tasks, newest first.
    pub fn tasks_in(&self, id: &str) -> Vec<&Task> {
        self.tasks.iter().filter(|t| t.listed() && t.workspace == id).collect()
    }

    /// How many things in the workspace need the person (the sidebar's quiet count): the daemon's items there.
    pub fn needs_in(&self, id: &str) -> usize {
        self.visible_needs().iter().filter(|i| i.workspace == id && !i.is_low()).count()
    }

    /// The items the list shows: the daemon's, less those answered here and not yet gone from its list.
    pub fn visible_needs(&self) -> Vec<&NeedsItem> {
        self.needs.iter().filter(|i| !self.needs_hidden.contains(&i.id) && !matches!(&i.need, Need::Permission { permission } if self.stopping.contains(&permission.run))).collect()
    }

    /// The count on the Dock icon: everything waiting, while its switch is on.
    pub fn badge_count(&self) -> u32 {
        if self.notifier.switches.badge { self.visible_needs().iter().filter(|i| !i.is_low()).count() as u32 } else { 0 }
    }

    /// Whether the system lets Neko post, as it last said.
    pub fn allowed(&self) -> notify::Allowed {
        notify::Allowed::from_code(self.allowed.load(std::sync::atomic::Ordering::SeqCst))
    }

    /// Where the person is, for the notifications.
    pub fn here(&self) -> Here {
        let looking = !self.settings_open && !self.needs_open && !self.rounds_open && !self.briefing_open && !self.usage_open;
        Here { front: self.front, task: self.open.clone().filter(|_| looking), needs_view: self.needs_open || self.briefing_open, briefing_view: self.briefing_open }
    }

    /// The Needs you list (⌘2, the sidebar's row), with the keyboard on its first item.
    pub fn open_needs(&mut self) {
        if !self.needs_open {
            self.needs_back = self.open.clone().filter(|_| !self.settings_open);
        }
        self.open = None;
        self.review = None;
        self.context_open = false;
        self.settings_open = false;
        self.rounds_open = false;
        self.briefing_open = false;
        self.usage_open = false;
        self.project_open = None;
        self.needs_open = true;
        self.needs_notice = None;
        self.follow_open();
        // What Neko sent, asked for now so the end of the page says "Sent from Neko" only once there is something sent (`draft_card::sent_section`).
        self.send(Request::ListLedger { limit: Some(50) });
        // With its ring: ⌘↩ acts on the item that has the keyboard, so it shows which one that is.
        self.focus_next = self.visible_needs().first().map(|i| need_key(&i.id));
        // A project's servers card is answered only by a press, never by ⌘↩, so arriving on it shows no ring.
        self.focus_quiet = self.visible_needs().first().is_some_and(|i| matches!(&i.need, Need::Plugin { ask } if ask.project.is_some()));
        self.needs_moved = Some(std::time::Instant::now());
    }

    /// Escape in the list: back to the task the person came from, else Home.
    pub fn leave_needs(&mut self) {
        if self.briefing_open {
            return self.leave_briefing();
        }
        match self.needs_back.take().filter(|t| self.tasks.iter().any(|x| &x.id == t)) {
            Some(t) => self.open_task_id(&t),
            None => self.go_new_thread(),
        }
    }

    /// The daemon's list, as it is now.
    fn set_needs(&mut self, items: Vec<NeedsItem>) {
        let before = self.visible_needs().len();
        self.needs = items;
        self.needs_loaded = true;
        let live: HashSet<String> = self.needs.iter().map(|i| i.id.clone()).collect();
        self.needs_hidden.retain(|h| live.contains(h));
        self.needs_replies.retain(|k, _| live.contains(k));
        let here = self.here();
        let whose: HashMap<TaskId, notify::Whose> = self.needs.iter().map(|i| (i.task.clone(), self.whose(&i.task))).collect();
        self.notifier.needs_with(&self.needs, &here, &|i| whose.get(&i.task).cloned().unwrap_or_default());
        let after = self.visible_needs().len();
        if self.needs_open && after < before {
            self.say(left_words(after), false);
        }
    }

    /// Hides an answered item at once and gives the keyboard to the next one (or the one before it, at the end).
    pub fn answered(&mut self, item: &str) {
        let shown: Vec<String> = self.visible_needs().iter().map(|i| i.id.clone()).collect();
        let at = shown.iter().position(|i| i == item);
        self.needs_hidden.insert(item.to_owned());
        self.needs_notice = None;
        if let Some(at) = at {
            let next = shown.get(at + 1).or_else(|| at.checked_sub(1).and_then(|b| shown.get(b)));
            // After the last one, the keyboard goes to the rail's Needs you (its empty page has no control of its own).
            self.focus_next = Some(next.map_or_else(|| "rail-needs-you".to_owned(), |n| need_key(n)));
            self.needs_moved = Some(std::time::Instant::now());
            self.say(left_words(shown.len() - 1), false);
        }
    }

    /// An answer to a request in the list: the same request the task's own control sends.
    pub fn answer_need(&mut self, item: &str, decision: Decision) {
        let Some((task, perm)) = self.needs.iter().find(|i| i.id == item).and_then(|i| if let Need::Permission { permission } = &i.need { Some((i.task.clone(), permission.id.clone())) } else { None }) else { return };
        // A draft is answered by Send or Skip on its own card, never as an ordinary request.
        if self.needs.iter().any(|i| i.id == item && matches!(&i.need, Need::Permission { permission } if permission.draft.is_some())) {
            return;
        }
        self.note_answer(&perm, decision);
        if let Some(id) = self.send(Request::AnswerPermission { permission: perm, decision, answers: vec![], note: None }) {
            self.asked.insert(id, Asked::Answer { item: item.to_owned(), task, from_notification: false });
            self.answered(item);
        }
    }

    /// The words in a question's reply box: a follow-up that answers that run's question (refused if it was answered already).
    pub fn reply_need(&mut self, item: &str) {
        let Some((task, run)) = self.needs.iter().find(|i| i.id == item).and_then(|i| if let Need::Question { run, .. } = &i.need { Some((i.task.clone(), run.clone())) } else { None }) else { return };
        let words = self.needs_replies.get(item).map(|r| r.text.clone()).unwrap_or_default();
        if words.trim().is_empty() {
            return;
        }
        if let Some(id) = self.send(Request::FollowUp { task: task.clone(), words, answering: Some(run), mode: None }) {
            self.asked.insert(id, Asked::Answer { item: item.to_owned(), task, from_notification: false });
            self.needs_replies.remove(item);
            self.answered(item);
        }
    }

    /// Opening an item: its task, where it waits (the newest part).
    pub fn open_need(&mut self, item: &str) {
        if let Some(task) = self.needs.iter().find(|i| i.id == item).map(|i| i.task.clone()) {
            self.open_task_id(&task);
            // It lands on that item's page of the card above the composer.
            self.wait_open_item(&task, item);
        }
    }

    /// The reply box of a question in the list.
    pub fn need_reply_mut(&mut self, item: &str) -> &mut TextEdit {
        self.needs_replies.entry(item.to_owned()).or_default()
    }

    /// A click on one of Neko's notifications (from `rune-notify`, any thread, handed here through the app's handle).
    pub fn clicked(&mut self, action: Option<String>, typed: Option<String>, info: Vec<(String, String)>) {
        let what = notify::read_click(action.as_deref(), typed.as_deref(), &info);
        self.act_on(what);
    }

    fn act_on(&mut self, what: ClickDo) {
        if !matches!(what, ClickDo::Open(_) | ClickDo::OpenBriefing | ClickDo::OpenNeeds(_) | ClickDo::Nothing) && self.daemon != Daemon::Connected {
            self.pending_clicks.push(what);
            return;
        }
        match what {
            ClickDo::Open(task) => {
                self.effects.push(Effect::Front);
                self.go_to_task(task);
            }
            ClickDo::OpenNeeds(item) => {
                self.effects.push(Effect::Front);
                self.open_needs();
                if self.visible_needs().iter().any(|i| i.id == item) {
                    self.focus_next = Some(need_key(&item));
                }
            }
            ClickDo::Answer { task, permission, decision } => {
                let item = format!("perm:{}", permission.0);
                if let Some(id) = self.send(Request::AnswerPermission { permission, decision, answers: vec![], note: None }) {
                    self.asked.insert(id, Asked::Answer { item: item.clone(), task, from_notification: true });
                    self.needs_hidden.insert(item);
                }
            }
            ClickDo::Reply { task, run, words } => {
                let item = format!("question:{}", run.0);
                if let Some(id) = self.send(Request::FollowUp { task: task.clone(), words, answering: Some(run), mode: None }) {
                    self.asked.insert(id, Asked::Answer { item: item.clone(), task, from_notification: true });
                    self.needs_hidden.insert(item);
                }
            }
            ClickDo::OpenBriefing => {
                self.effects.push(Effect::Front);
                self.open_briefing();
            }
            ClickDo::Nothing => {}
        }
    }

    /// A link the system opened with Neko (`neko://task/<id>`). Anything else is ignored. True when it was one of Neko's.
    pub fn open_link(&mut self, link: &str) -> bool {
        if crate::deeplink::is_briefing(link) {
            self.effects.push(Effect::Front);
            self.open_briefing();
            return true;
        }
        let Some(task) = crate::deeplink::parse(link) else { return false };
        self.effects.push(Effect::Front);
        self.go_to_task(task);
        true
    }

    /// Opens a task a link or a notification named: now if the window knows it, once the list arrives if it does not yet, and
    /// Home with a quiet line if it is gone.
    fn go_to_task(&mut self, task: TaskId) {
        if self.tasks.iter().any(|t| t.id == task) {
            self.open_task_id(&task);
        } else if !self.tasks_loaded {
            self.pending_link = Some(task);
        } else {
            self.go_new_thread();
            self.notice = Some("That thread is not in Neko any more.".to_owned());
        }
    }

    /// The switches on Settings ▸ Notifications, remembered for the next launch in the real window.
    pub fn set_switches(&mut self, sw: Switches) {
        self.notifier.switches = sw;
        if self.persist {
            let _ = std::thread::Builder::new().name("neko-prefs".into()).spawn(move || {
                let _ = rune::prefs::Prefs::open(crate::PREFS_ID).set(notify::SWITCHES_KEY, &sw);
            });
        }
    }

    /// "Send a test notification" (the system asks the person first, the first time).
    pub fn send_test(&mut self) {
        self.notifier.test();
        self.read_allowed_soon();
    }

    /// Asks the system again whether Neko may post (the real window only; it never asks the person).
    pub fn read_allowed_soon(&self) {
        if self.persist {
            notify::read_allowed(self.allowed.clone());
        }
    }

    /// The newest run's last words in a task, when the window has them.
    /// A Cattain's own thread resting on its crew alone (no kittens of its own at work).
    pub fn rests_on_crew(&self, t: &Task) -> bool {
        t.cattain && t.status == neko_protocol::TaskStatus::Waiting && self.live_subagents(&t.id).is_empty()
    }

    /// Whose thread `task` is (a subagent's: its thread's), for a notification's words: a Cattain's own, one in a Cattain's crew, or
    /// the person's (docs/knowledge/needs-you.md, "Notifications").
    pub fn whose(&self, task: &TaskId) -> notify::Whose {
        let Some(t) = self.tasks.iter().find(|t| &t.id == task) else { return notify::Whose::Thread };
        let root = t.subagent.as_ref().and_then(|s| self.tasks.iter().find(|x| x.id == s.root)).unwrap_or(t);
        let name = |id: &str| self.cat(id).map(|c| c.name.clone());
        if root.cattain {
            return root.cat.as_deref().and_then(name).map_or(notify::Whose::Thread, notify::Whose::Cattain);
        }
        root.crew_of().and_then(name).map_or(notify::Whose::Thread, notify::Whose::Crew)
    }

    /// Whether this Cattain hears its crew's turns: it is active and its own thread has run (the daemon wakes only such a one).
    fn hears_its_crew(&self, cat: Option<&str>) -> bool {
        let Some(c) = cat.and_then(|c| self.cat(c)).filter(|c| c.is_active()) else { return false };
        c.thread.as_ref().and_then(|id| self.tasks.iter().find(|t| &t.id == id)).is_some_and(|t| t.status != neko_protocol::TaskStatus::New)
    }

    fn last_words(&self, task: &TaskId) -> Option<String> {
        let b = self.books.get(task)?;
        let run = b.runs.last()?;
        b.parts.iter().rev().find_map(|p| match &p.body {
            PartBody::Agent { text, .. } if p.run.as_ref() == Some(&run.id) && !text.trim().is_empty() => Some(text.clone()),
            _ => None,
        })
    }

    /// The projects of the sidebar: the person's own in their order, the removed ones that still have threads, then No project. Before
    /// the daemon's list arrives, No project alone.
    pub fn sections(&self) -> Vec<Workspace> {
        if self.workspaces.is_empty() {
            return vec![Workspace { id: GENERAL.into(), name: "No project".into(), folder: None, created_ms: 0, removed_ms: None, position: 0, missing: false }];
        }
        let mut out: Vec<Workspace> = self.workspaces.iter().filter(|w| !w.is_general() && (w.is_active() || self.tasks.iter().any(|t| t.workspace == w.id))).cloned().collect();
        out.extend(self.workspaces.iter().filter(|w| w.is_general()).cloned());
        out
    }

    /// The composer's picker: each workspace a new task can be made in (one line each, the same name told apart by its folder),
    /// then "Add folder…".
    pub fn picker_options(&self) -> Vec<(String, Option<String>)> {
        let live: Vec<&Workspace> = if self.workspaces.is_empty() { Vec::new() } else { self.workspaces.iter().filter(|w| w.is_active()).collect() };
        let mut out: Vec<(String, Option<String>)> = Vec::new();
        if live.is_empty() {
            out.push(("No project".into(), Some(GENERAL.into())));
        }
        for w in &live {
            let twins = live.iter().filter(|x| x.name == w.name).count() > 1;
            let mut label = w.name.clone();
            if twins && let Some(f) = &w.folder {
                label = format!("{} ({})", w.name, crate::task_view::show_path(f, "", self.home.as_deref()));
            }
            if w.missing {
                label = format!("{label} (not found)");
            }
            out.push((label, Some(w.id.clone())));
        }
        out.push((ADD_FOLDER.into(), None));
        out
    }

    /// A choice in the picker, by its words.
    pub fn pick(&mut self, label: &str) {
        self.picker_open = false;
        match self.picker_options().into_iter().find(|(l, _)| l == label).and_then(|(_, id)| id) {
            Some(id) => self.choose_workspace(&id),
            None if label == ADD_FOLDER => self.effects.push(Effect::PickFolder(Pick::Add { select: true })),
            None => {}
        }
    }

    /// The workspace new tasks go to, remembered for the next launch in the real window.
    pub fn choose_workspace(&mut self, id: &str) {
        if self.workspace != id {
            // Another project: back to a worktree from its own branch (the safe default).
            self.new_thread.in_folder = false;
            self.new_thread.from_branch = None;
        }
        self.workspace = id.to_owned();
        self.ask_branches();
        if self.persist {
            let id = id.to_owned();
            let _ = std::thread::Builder::new().name("neko-prefs".into()).spawn(move || {
                let _ = rune::prefs::Prefs::open(crate::PREFS_ID).set(crate::WORKSPACE_KEY, &id);
            });
        }
    }

    /// Folds or opens a workspace's section, remembered for the next launch.
    pub fn toggle_fold(&mut self, id: &str) {
        if !self.folded.remove(id) {
            self.folded.insert(id.to_owned());
        }
        self.save_folded();
    }

    pub fn set_folded(&mut self, id: &str, folded: bool) {
        if folded != self.folded.contains(id) {
            self.toggle_fold(id);
        }
    }

    fn save_folded(&self) {
        if self.persist {
            let mut list: Vec<String> = self.folded.iter().cloned().collect();
            list.sort();
            let _ = std::thread::Builder::new().name("neko-prefs".into()).spawn(move || {
                let _ = rune::prefs::Prefs::open(crate::PREFS_ID).set(crate::FOLDED_KEY, &list);
            });
        }
    }

    /// New thread in this workspace (a section's button): the screen, the project chosen, the keyboard in the composer.
    pub fn new_thread_in(&mut self, id: &str) {
        self.choose_workspace(id);
        self.go_new_thread_and_focus();
    }

    /// ⌘N: a new thread in the workspace of the thread in view (when it can take one), else in the workspace chosen last.
    pub fn new_thread_here(&mut self) {
        if let Some(w) = self.open_task().and_then(|t| self.workspace_of(&t.workspace)).filter(|w| w.is_active()).map(|w| w.id.clone()) {
            self.choose_workspace(&w);
        }
        self.go_new_thread_and_focus();
    }

    /// Adds a folder as a workspace (from the folder panel).
    pub fn add_workspace(&mut self, folder: String, select: bool) {
        let chosen = folder.clone();
        if let Some(id) = self.send(Request::AddWorkspace { folder }) {
            self.asked.insert(id, Asked::AddWorkspace { select });
            // The chip names the folder from now, and a send waits for the project (the folder race).
            if select {
                self.begin_adding(&chosen);
            }
        }
    }

    fn workspace_request(&mut self, r: Request) {
        if let Some(id) = self.send(r) {
            self.asked.insert(id, Asked::Workspace);
        }
    }

    pub fn start_rename(&mut self, id: &str) {
        self.menu_open = None;
        if let Some(w) = self.workspace_of(id) {
            let mut edit = TextEdit::new(&w.name);
            edit.focused = true;
            self.renaming = Some((id.to_owned(), edit));
        }
    }

    /// Save in the rename panel.
    pub fn finish_rename(&mut self) {
        if let Some((id, edit)) = self.renaming.take() {
            let name = edit.text.trim().to_owned();
            if !name.is_empty() && self.workspace_of(&id).is_some_and(|w| w.name != name) {
                self.workspace_request(Request::RenameWorkspace { workspace: id, name });
            }
        }
    }

    pub fn ask_remove_workspace(&mut self, id: &str) {
        self.menu_open = None;
        self.confirm = Some(Confirm::RemoveWorkspace(id.to_owned()));
    }

    pub fn ask_remove_task(&mut self, id: &TaskId) {
        self.menu_open = None;
        self.confirm = Some(Confirm::RemoveTask(id.clone()));
    }

    /// The answer to the open question: go ahead.
    pub fn confirmed(&mut self) {
        match self.confirm.take() {
            Some(Confirm::RemoveWorkspace(id)) => {
                if self.workspace == id {
                    self.choose_workspace(GENERAL);
                }
                self.workspace_request(Request::RemoveWorkspace { workspace: id });
            }
            Some(Confirm::RemoveTask(task)) => {
                if let Some(id) = self.send(Request::RemoveTask { task: task.clone() }) {
                    self.asked.insert(id, Asked::RemoveTask(task));
                }
            }
            Some(Confirm::UndoAnyway { task, run, redo, .. }) => self.send_undo(task, run, redo, true, true),
            Some(Confirm::UndoCommits { task, run, revert: true, .. }) => {
                if let Some(id) = self.send(Request::RevertRun { task: task.clone(), run: run.clone(), confirmed: true }) {
                    self.asked.insert(id, Asked::Revert);
                }
            }
            Some(Confirm::UndoCommits { task, run, .. }) => self.send_undo(task, run, false, false, true),
            Some(Confirm::UndoLand { task, part, kind, .. }) => self.send_undo_land(task, part, kind),
            Some(Confirm::MergeKittens { task, part, .. }) => self.send_merge(task, part, neko_protocol::MergeAction::Merge),
            Some(Confirm::Land { task, how, .. }) => {
                if let Some(id) = self.send(Request::Land { task: task.clone(), how, confirmed: true }) {
                    self.asked.insert(id, Asked::Landing { task, merge: false });
                }
            }
            Some(Confirm::RetireCat(id)) => {
                // Its thread stays open and readable: a retired Cattain takes no new crew.
                self.cat_request(Request::RetireCat { cat: id }, false);
            }
            Some(Confirm::StopWithKittens { task, .. }) => self.stop_task(&task),
            Some(Confirm::ResetKeys) => self.reset_all_keys(),
            Some(Confirm::ClearUndo) => {
                if let Some(id) = self.send(Request::ClearUndo) {
                    self.asked.insert(id, Asked::ClearUndo);
                }
            }
            Some(Confirm::RemoveRound(id)) => self.remove_round(&id),
            Some(Confirm::RemovePlugin(id)) => self.remove_plugin(&id),
            None => {}
        }
    }

    /// Review on a run's change line (or the Briefing's row): the thread's Changes tab, on that run's files; none: the tab as it was.
    pub fn open_review(&mut self, task: &TaskId, run: Option<RunId>) {
        if self.open.as_ref() != Some(task) {
            self.open_task_id(task);
        }
        self.open_changes(run);
    }

    /// Opens or folds a file of the review; its lines are asked for the first time it opens.
    pub fn review_flip(&mut self, path: &str) {
        let Some(r) = &mut self.review else { return };
        if r.open.remove(path) {
            return;
        }
        r.open.insert(path.to_owned());
        if !r.patches.contains_key(path) {
            let (task, run, source) = (r.task.clone(), r.run.clone(), r.source);
            self.ask_lines(task, run, source, path, false);
        }
    }

    /// Shows or folds the generated files at the end of the review.
    pub fn review_generated_flip(&mut self) {
        if let Some(r) = &mut self.review {
            r.show_generated = !r.show_generated;
        }
    }

    /// "Show all": every line of a file that was cut.
    pub fn review_all(&mut self, path: &str) {
        if let Some(r) = &self.review {
            let (task, run, source) = (r.task.clone(), r.run.clone(), r.source);
            self.ask_lines(task, run, source, path, true);
        }
    }

    fn ask_lines(&mut self, task: TaskId, run: Option<RunId>, source: neko_protocol::DiffSource, path: &str, full: bool) {
        if let Some(id) = self.send(Request::GetDiffFile { task, source, run, path: path.to_owned(), full }) {
            self.asked.insert(id, Asked::Diff);
        }
    }

    /// Undo, Redo or Revert on a run's card, the pane, the Changes footer or the Briefing's row, as `offer` (what the daemon offers
    /// for that run) says. A run that committed asks first, naming its commits and its branch; files changed since ask first, a
    /// refusal is said in a panel, exactly as on the run's own card.
    pub fn press_undo(&mut self, task: &TaskId, run: &RunId, action: neko_protocol::undo::Action, offer: &neko_protocol::undo::Offer) {
        use neko_protocol::undo::Action;
        let (task, run) = (task.clone(), run.clone());
        match action {
            Action::Redo => self.send_undo(task, run, true, false, false),
            Action::Undo if offer.branch.is_none() => self.send_undo(task, run, false, false, false),
            Action::Undo => self.confirm = Some(Confirm::UndoCommits { task, run, commits: offer.commits, branch: offer.branch.clone(), revert: false }),
            Action::Revert => self.confirm = Some(Confirm::UndoCommits { task, run, commits: offer.commits, branch: offer.branch.clone(), revert: true }),
        }
    }

    /// A press on a thread's merge card. Merge asks first, naming the branches; Undo merge and Leave do not.
    pub fn press_merge(&mut self, task: &TaskId, part: &neko_protocol::PartId, action: neko_protocol::MergeAction, branches: Vec<String>, into: String) {
        match action {
            neko_protocol::MergeAction::Merge => self.confirm = Some(Confirm::MergeKittens { task: task.clone(), part: part.clone(), branches, into }),
            other => self.send_merge(task.clone(), part.clone(), other),
        }
    }

    fn send_merge(&mut self, task: TaskId, part: neko_protocol::PartId, action: neko_protocol::MergeAction) {
        if let Some(id) = self.send(Request::MergeKittens { task: task.clone(), part, action }) {
            self.asked.insert(id, Asked::Landing { task, merge: true });
        }
    }

    /// The Land row's Merge into main / Squash: asks first, naming both branches.
    pub fn press_land(&mut self, task: &TaskId, how: neko_protocol::LandHow, branch: &str, base: &str) {
        self.confirm = Some(Confirm::Land { task: task.clone(), how, branch: branch.to_owned(), base: base.to_owned() });
    }

    fn send_undo(&mut self, task: TaskId, run: RunId, redo: bool, anyway: bool, confirmed: bool) {
        let r = if redo { Request::RedoRun { task: task.clone(), run: run.clone(), anyway } } else { Request::UndoRun { task: task.clone(), run: run.clone(), anyway, confirmed } };
        if let Some(id) = self.send(r) {
            self.asked.insert(id, Asked::Undo { task, run, redo });
        }
    }

    /// Settings ▸ Workspaces: "Clear undo history…" asks first.
    pub fn ask_clear_undo(&mut self) {
        self.confirm = Some(Confirm::ClearUndo);
    }

    /// The room undo takes, asked again (Settings ▸ Workspaces shows it).
    pub fn ask_undo_storage(&mut self) {
        self.send(Request::UndoStorage);
    }

    /// Up (-1) or down (1) among the workspaces the person added: the keyboard's move and the menu's Move up / Move down.
    pub fn move_workspace(&mut self, id: &str, by: i32) {
        self.menu_open = None;
        let order: Vec<&str> = self.workspaces.iter().filter(|w| !w.is_general() && w.is_active()).map(|w| w.id.as_str()).collect();
        let Some(at) = order.iter().position(|w| *w == id) else { return };
        let to = at as i32 + by;
        if to < 0 || to >= order.len() as i32 {
            return;
        }
        self.workspace_request(Request::MoveWorkspace { workspace: id.to_owned(), to: to as u32 });
    }

    /// Whether the workspace can move up (-1) or down (1).
    pub fn can_move(&self, id: &str, by: i32) -> bool {
        let order: Vec<&str> = self.workspaces.iter().filter(|w| !w.is_general() && w.is_active()).map(|w| w.id.as_str()).collect();
        order.iter().position(|w| *w == id).is_some_and(|at| {
            let to = at as i32 + by;
            to >= 0 && to < order.len() as i32
        })
    }

    pub fn locate(&mut self, id: &str, folder: String) {
        self.workspace_request(Request::LocateWorkspace { workspace: id.to_owned(), folder });
    }

    /// Adds or replaces a workspace, keeping General first, then the person's order, then the removed ones.
    fn upsert_workspace(&mut self, mut w: Workspace) {
        // The daemon calls it General; the person reads No project, everywhere.
        if w.is_general() {
            w.name = "No project".to_owned();
        }
        self.workspaces.retain(|x| x.id != w.id);
        self.workspaces.push(w);
        self.workspaces.sort_by_key(|w| (!w.is_general(), w.removed_ms.is_some(), w.position, w.removed_ms.unwrap_or(0), w.created_ms));
    }

    /// The open task's transcript.
    pub fn book(&self) -> Option<&Book> {
        self.open.as_ref().and_then(|id| self.books.get(id))
    }

    /// The newest request still waiting for the person in the open task (Escape answers it no).
    pub fn pending_request(&self) -> Option<PermissionId> {
        let b = self.book()?;
        b.permissions.values().filter(|p| p.state == neko_protocol::PermissionState::Pending).max_by_key(|p| (p.asked_ms, p.id.0.clone())).map(|p| p.id.clone())
    }

    /// Whether the open task's agent is at work.
    pub fn open_is_working(&self) -> bool {
        // A Cattain resting on its crew is not at work itself: its crew threads are threads of their own (nothing to stop here).
        self.open_task().is_some_and(|t| t.status.is_active() || (t.status == neko_protocol::TaskStatus::Waiting && !self.rests_on_crew(t))) || self.book().is_some_and(|b| b.running().is_some())
    }

    /// The open task's composer.
    pub fn reply_mut(&mut self) -> &mut TextEdit {
        let id = self.open.clone().unwrap_or(TaskId(String::new()));
        self.replies.entry(id).or_default()
    }

    pub fn reply_box(&self) -> Option<&TextEdit> {
        self.open.as_ref().and_then(|id| self.replies.get(id))
    }

    /// Opens or shuts a fold.
    pub fn flip(&mut self, key: &str) {
        if !self.open_folds.remove(key) {
            self.open_folds.insert(key.to_owned());
        }
    }

    /// Whether a message's actions show now.
    pub fn reveal(&self, key: &str) -> crate::ui::message::Reveal {
        self.reveals.get(key).copied().unwrap_or_default()
    }

    pub fn is_open(&self, key: &str) -> bool {
        self.open_folds.contains(key)
    }

    /// Asks for the open task's transcript and its streaming words.
    fn follow_open(&mut self) {
        let want = self.open.clone();
        if self.watching != want {
            self.send(Request::WatchTask { task: want.clone() });
            self.watching = want.clone();
        }
        if let Some(id) = want {
            self.send(Request::GetTranscript { task: id });
        }
    }

    /// Return in a task's composer: the words continue the conversation.
    pub fn follow_up(&mut self) {
        self.send_words(None);
    }

    /// Start on a thread that opens on a brief another thread's agent left (`make_cattain`): its first run is told the brief.
    pub fn start_brief(&mut self) {
        if let Some(task) = self.open.clone()
            && let Some(id) = self.send(Request::StartBrief { task })
        {
            self.asked.insert(id, Asked::Queued);
        }
    }

    /// Stop (the composer's button, Escape): the open task's agent stops.
    pub fn stop(&mut self) {
        if let Some(task) = self.open.clone() {
            self.stop_task(&task);
        }
    }

    /// The person pressed Stop on this run (it may still be ending), or it ended stopped.
    pub fn run_was_stopped(&self, run: &neko_protocol::RunId) -> bool {
        self.stopping.contains(run) || self.books.values().any(|b| b.runs.iter().any(|r| &r.id == run && r.status == RunStatus::Stopped))
    }

    /// The thread's newest run is being stopped and has not ended yet: its band says "Stopping…" and nothing else about waiting.
    pub fn is_stopping(&self, task: &TaskId) -> bool {
        self.books.get(task).and_then(Book::running).is_some_and(|r| self.stopping.contains(&r.id))
    }

    /// Stops a task's agent (the open thread's Stop, a kitten's), and remembers its running run until it ends ("Stopping…").
    pub fn stop_task(&mut self, id: &TaskId) {
        self.stops.push(id.clone());
        let extra = self.stops.len().saturating_sub(8);
        self.stops.drain(..extra);
        if let Some(r) = self.books.get(id).and_then(Book::running) {
            self.stopping.insert(r.id.clone());
            // What waited on the person expires at once (the daemon does the same): the card loses its buttons, Needs you drops it.
            let run = r.id.clone();
            if let Some(b) = self.books.get_mut(id) {
                for p in b.permissions.values_mut().filter(|p| p.run == run && p.state == neko_protocol::PermissionState::Pending) {
                    p.state = neko_protocol::PermissionState::Expired;
                }
            }
        }
        self.send(Request::StopTask { task: id.clone() });
    }

    /// An answer to a permission request.
    pub fn decide(&mut self, permission: &PermissionId, decision: Decision) {
        // A draft is answered by Send or Skip on its own card: no key and no ordinary answer sends it.
        if self.book().is_some_and(|b| b.permissions.get(permission).is_some_and(|p| p.draft.is_some())) {
            return;
        }
        self.note_answer(permission, decision);
        self.send(Request::AnswerPermission { permission: permission.clone(), decision, answers: vec![], note: None });
    }

    fn note_answer(&mut self, permission: &PermissionId, decision: Decision) {
        self.answers.push((permission.clone(), decision));
        let extra = self.answers.len().saturating_sub(8);
        self.answers.drain(..extra);
    }

    /// Settings (⌘,).
    pub fn open_settings(&mut self) {
        self.settings_open = true;
        self.project_open = None;
        self.settings_query = TextEdit::default();
        self.settings_mark = None;
        if self.settings_page == crate::settings_view::Page::Notifications {
            self.read_allowed_soon();
        }
        self.needs_open = false;
        self.rounds_open = false;
        self.briefing_open = false;
        self.usage_open = false;
        self.send(Request::ListRuntimes);
        self.ask_house_rules();
        self.ask_undo_storage();
    }

    pub fn set_permission_mode(&mut self, mode: PermissionMode) {
        if let Some((_, s)) = &self.runtimes {
            let settings = Settings { permission_mode: mode, ..s.clone() };
            self.send(Request::SetSettings { settings });
        }
    }

    /// Settings ▸ Plugins: whether runs also get the person's own Claude Code MCP servers (the other settings stay as they are).
    pub fn set_own_mcp(&mut self, on: bool) {
        if let Some((_, s)) = &self.runtimes {
            let settings = Settings { own_mcp: on, ..s.clone() };
            self.send(Request::SetSettings { settings });
        }
    }

    pub fn set_runtime(&mut self, id: &str) {
        if let Some((_, s)) = &self.runtimes {
            let settings = Settings { runtime: id.to_owned(), ..s.clone() };
            self.send(Request::SetSettings { settings });
        }
    }

    /// Whether the sidebar shows: the person's choice, else wide windows only.
    pub fn sidebar_shown(&self) -> bool {
        // The Sidebar lab shows its sidebar at every width: it is there to be looked at.
        self.lab.is_some() || self.sidebar_choice.unwrap_or(self.width.is_none_or(|w| w >= FOLD_BELOW))
    }

    /// Whether the sidebar's panel shows beside the rail: the sidebar shows and the place in view has one
    /// (`sidebar::model::Place::has_panel`: Home, Threads, Cats). Needs you, Rounds, Briefing, Usage and Settings hide it.
    pub fn sidebar_panel_shown(&self) -> bool {
        self.sidebar_shown()
            && match self.lab.as_deref() {
                Some(l) => l.lit().has_panel(),
                None => crate::sidebar::real::has_panel(self),
            }
    }

    /// The width the sidebar takes in the window, where the main area starts: the rail, the card's inset beside it, and the panel and
    /// its hairline where it shows; none while it is hidden.
    pub fn sidebar_width(&self) -> f32 {
        if self.sidebar_shown() { crate::sidebar::outer_width(self.sidebar_panel_shown()) } else { 0.0 }
    }

    /// What the window takes from the main area's width: the sidebar ([`Self::sidebar_width`]), or the card's inset from the window's
    /// left edge while it is hidden, and the card's inset at the right.
    pub fn frame_width(&self) -> f32 {
        let inset = crate::sidebar::INSET;
        if self.sidebar_shown() { self.sidebar_width() + inset } else { 2.0 * inset }
    }

    pub fn toggle_sidebar(&mut self) {
        self.sidebar_choice = Some(!self.sidebar_shown());
    }

    /// A new width: crossing [`FOLD_BELOW`] gives the sidebar back to the window's own rule.
    pub fn set_width(&mut self, w: f32) {
        let crossed = self.width.is_some_and(|old| (old >= FOLD_BELOW) != (w >= FOLD_BELOW));
        if crossed {
            self.sidebar_choice = None;
        }
        // Crossing into or out of a sheet leaves the sheet shut: it opens only when asked.
        if self.width.is_some_and(|old| (old >= crate::pane::SHEET_BELOW) != (w >= crate::pane::SHEET_BELOW)) {
            self.pane.sheet = false;
        }
        self.width = Some(w);
    }

    pub fn go_new_thread(&mut self) {
        self.project_open = None;
        self.open = None;
        self.review = None;
        self.context_open = false;
        self.settings_open = false;
        self.needs_open = false;
        self.rounds_open = false;
        self.briefing_open = false;
        self.usage_open = false;
        self.follow_open();
    }

    /// New Task (⌘N, the sidebar's button): Home, with the keyboard in the composer.
    pub fn go_new_thread_and_focus(&mut self) {
        self.go_new_thread();
        self.draft.focused = true;
        self.ask_branches();
    }

    pub fn open_task_id(&mut self, id: &TaskId) {
        if self.open.as_ref() != Some(id) {
            self.review = None;
        }
        self.open = Some(id.clone());
        self.project_open = None;
        self.context_open = false;
        self.settings_open = false;
        self.needs_open = false;
        self.rounds_open = false;
        self.briefing_open = false;
        self.usage_open = false;
        self.notifier.opened(id);
        self.at_bottom = true;
        self.read_open();
        self.follow_open();
    }

    /// The thread in view is read: told to the daemon (which tells every screen), and drawn read at once.
    fn read_open(&mut self) {
        let Some(id) = self.open.clone() else { return };
        let now = self.now_ms;
        let Some(t) = self.tasks.iter_mut().find(|t| t.id == id).filter(|t| t.unread()) else { return };
        t.last_read_ms = t.activity_ms.max(now);
        t.back_from_snooze = false;
        if t.thread_status == neko_protocol::ThreadStatus::Failed {
            t.thread_status = neko_protocol::ThreadStatus::Idle;
        }
        self.send(Request::MarkRead { task: id });
    }

    /// Mark as unread (a thread's menu, `u` in the list): the daemon makes it so and every screen hears.
    pub fn mark_unread(&mut self, id: &TaskId) {
        self.menu_open = None;
        self.send(Request::MarkUnread { task: id.clone() });
    }

    /// Mark as read (a thread's menu).
    pub fn mark_read(&mut self, id: &TaskId) {
        self.menu_open = None;
        self.send(Request::MarkRead { task: id.clone() });
    }

    /// View ▸ Group by: remembered for the next launch.
    pub fn set_grouping(&mut self, g: crate::threads::Grouping) {
        self.menu_open = None;
        self.grouping = g;
        if self.persist {
            let key = g.key();
            let _ = std::thread::Builder::new().name("neko-prefs".into()).spawn(move || {
                let _ = rune::prefs::Prefs::open(crate::PREFS_ID).set(crate::GROUPING_KEY, &key);
            });
        }
    }

    /// The link is set up (after the first frame, `lib.rs`): the app waits for the daemon from now.
    pub fn link_started(&mut self, conn: Conn) {
        self.conn = Some(conn);
        if self.daemon != Daemon::Connected {
            self.daemon = Daemon::Starting;
            self.waiting_since = Some(std::time::Instant::now());
        }
    }

    /// The daemon has not answered for longer than [`App::slow_after`]: a calm line says so, with Retry.
    pub fn daemon_slow(&self) -> bool {
        matches!(self.daemon, Daemon::Starting | Daemon::Lost(_)) && self.waiting_since.is_some_and(|at| at.elapsed() >= self.slow_after)
    }

    /// Retry: the link starts the daemon again now, and the wait starts over.
    pub fn retry_link(&mut self) {
        if let Some(c) = &self.conn {
            c.retry();
            self.waiting_since = Some(std::time::Instant::now());
        }
    }

    /// Sends a request; None when there is no daemon to send it to.
    pub fn send(&self, r: Request) -> Option<u64> {
        self.sends_tried.set(self.sends_tried.get() + 1);
        self.conn.as_ref().and_then(|c| c.send(r))
    }

    /// Adds or replaces a task, keeping newest first.
    pub(crate) fn upsert(&mut self, mut task: Task) {
        // One short line, whatever the store holds (a title kept from before titles were cut): the sidebar, the band and the
        // window's title all read this.
        // A title that was cut ("Add a multiply(a, b) function to calc.py and a test for it…") was made before short titles: it is
        // made again from the words. A title the person gave, or a short one, is only kept to one line.
        task.title = if task.title.ends_with('\u{2026}') && !task.words.is_empty() { neko_protocol::title::short_title(&task.words) } else { neko_protocol::title::title(&task.title) };
        // A thread that works keeps its place in its group, taking the time it had before it began; the hold ends with the work.
        if task.thread_status == neko_protocol::ThreadStatus::Working {
            let before = self.tasks.iter().find(|t| t.id == task.id).map(|t| t.activity_ms);
            self.sort_hold.entry(task.id.clone()).or_insert_with(|| before.unwrap_or(task.activity_ms));
        } else {
            self.sort_hold.remove(&task.id);
        }
        self.tasks.retain(|t| t.id != task.id);
        self.draft_follows(&task);
        let at = self.tasks.iter().position(|t| (t.created_ms, &t.id) < (task.created_ms, &task.id)).unwrap_or(self.tasks.len());
        self.tasks.insert(at, task);
    }

    /// One thing from the link.
    pub fn take(&mut self, i: Incoming) {
        match i {
            Incoming::Connected(_) => {
                self.daemon = Daemon::Connected;
                self.waiting_since = None;
                self.send(Request::Subscribe);
                self.send(Request::ListTasks);
                self.send(Request::ListWorkspaces);
                self.send(Request::ListRuntimes);
                self.send(Request::ListNeeds);
                self.send(Request::ListCats);
                self.send(Request::ListRounds);
                self.send(Request::ListPlugins);
                self.ask_safe_mode();
                self.browser_ask_info();
                self.telegram_ask_info();
                self.email_ask_info();
                self.send(Request::GetBriefing { from_ms: None, to_ms: None });
                self.send(Request::GetBriefingSettings);
                self.send(Request::GetLimits);
                self.accounts_ask(false);
                if self.usage_open {
                    self.ask_usage();
                }
                // A new connection watches nothing yet.
                self.watching = None;
                self.follow_open();
                if std::mem::take(&mut self.queued) {
                    let background = std::mem::take(&mut self.new_thread.queued_background);
                    self.start_thread(background);
                }
                for c in std::mem::take(&mut self.pending_clicks) {
                    self.act_on(c);
                }
            }
            Incoming::Lost(why) => {
                self.plugins_lost();
                self.browser_link_lost();
                self.terminal_link_lost();
                self.telegram_link_lost();
                self.email_link_lost();
                self.accounts_link_lost();
                self.daemon = Daemon::Lost(why);
                self.waiting_since.get_or_insert_with(std::time::Instant::now);
                // An answer that will never come: the words go back in the box.
                self.folder_failed();
                if let Some((_, words)) = self.creating.take()
                    && self.draft.text.is_empty()
                {
                    self.draft = TextEdit::new(&words);
                }
                if let Some(words) = self.new_thread.background.drain().map(|(_, w)| w).next()
                    && self.draft.text.is_empty()
                {
                    self.draft = TextEdit::new(&words);
                }
            }
            Incoming::Message(ServerMessage::Event { change, .. }) => self.change(change),
            Incoming::Message(ServerMessage::Reply { id, reply }) => self.reply(id, reply),
        }
    }

    /// A change the daemon pushed.
    pub fn change(&mut self, change: Change) {
        match change {
            Change::TaskCreated { task } => {
                self.pane_task_seen(&task, false);
                self.upsert(task);
            }
            // A working thread's newest line (version 28): its row follows the words; nothing else about it changed.
            Change::TaskLine { task, line, activity_ms } => {
                if let Some(t) = self.tasks.iter_mut().find(|t| t.id == task) {
                    t.latest_line = line;
                    t.neko_acted = false;
                    t.activity_ms = t.activity_ms.max(activity_ms);
                }
            }
            Change::TaskUpdated { task } => {
                let before = self.tasks.iter().find(|t| t.id == task.id).map(|t| t.status);
                // A subagent finishing is not news: its thread says it, when the thread is done (its requests still reach Needs you).
                if before != Some(task.status) && task.is_thread() {
                    self.say_status(&task);
                }
                // A run finished with nothing asked: "Done" (a question or a failure to act on is an item of the list instead).
                // Not for a crew thread whose Cattain hears it: that news is the Cattain's. Not for a Cattain's own turn either: a Cattain
                // tags the person with `ask_person` when something is theirs, and nothing else of a Cattain's notifies. (A turn that ends
                // while its crew or kittens work is Waiting from the start now, never Done first: the daemon decides one final status.)
                // What needs the person still reaches Needs you (docs/knowledge/cats.md, "The crew"; needs-you.md, "Notifications").
                let crews = task.round.is_none() && self.hears_its_crew(task.crew_of());
                if task.is_thread() && !task.cattain && task.status == neko_protocol::TaskStatus::Done && before.is_some_and(neko_protocol::TaskStatus::is_active) && !crews {
                    let words = self.last_words(&task.id);
                    let here = self.here();
                    // A crew thread nobody hears (its Cattain has not run, or is retired) is the person's news: it says whose crew.
                    let title = notify::titled(&neko_protocol::title::title(&task.title), &self.whose(&task.id));
                    self.notifier.finished(&task.id, &title, words.as_deref(), &here);
                }
                let id = task.id.clone();
                self.upsert(task);
                // The person is looking at it: what it just said is read as it arrives (when Neko is in front, and the page is the thread).
                if (self.front || self.read_unfronted) && self.open.as_ref() == Some(&id) && !self.settings_open && !self.needs_open && !self.rounds_open && !self.briefing_open && !self.usage_open {
                    self.read_open();
                }
            }
            Change::TaskRemoved { task } => {
                self.tasks.retain(|t| t.id != task);
                self.draft_edits.remove(&task);
                self.draft_saved.remove(&task);
                self.books.remove(&task);
                self.replies.remove(&task);
                self.terminal_forget_task(&task);
                if self.open.as_ref() == Some(&task) {
                    self.go_new_thread();
                }
                if self.confirm == Some(Confirm::RemoveTask(task)) {
                    self.confirm = None;
                }
            }
            Change::WorkspaceAdded { workspace } | Change::WorkspaceUpdated { workspace } => {
                if !workspace.is_active() && self.workspace == workspace.id {
                    self.workspace = GENERAL.to_owned();
                }
                // A project taken off the list has no page to stay on.
                if !workspace.is_active() && self.project_open.as_deref() == Some(workspace.id.as_str()) {
                    self.go_new_thread();
                }
                self.upsert_workspace(workspace);
            }
            Change::RunChanged { run } => {
                self.send_saw_run(&run);
                // The pane's overview and the thread's changes end where the newest run left the folder: an undo or a new run moves it.
                let had_changes = self.books.get(&run.task).and_then(|b| b.runs.iter().find(|r| r.id == run.id)).is_some_and(|r| r.undo.as_ref().is_some_and(neko_protocol::RunUndo::changed));
                self.pane_run_changed(&run, had_changes);
                if run.status != RunStatus::Running || run.undo.as_ref().is_some_and(neko_protocol::RunUndo::ready) {
                    let root = self.root_of(&run.task);
                    self.ship_changed(&root);
                }
                let book = self.books.entry(run.task.clone()).or_default();
                if run.status != RunStatus::Running {
                    book.retry = None;
                }
                book.run(run);
            }
            Change::PartChanged { part } => {
                if let PartBody::PullRequest { .. } = &part.body {
                    // Opened, looked at, merged: what Open and Push can do is asked again.
                    let root = self.root_of(&part.task);
                    self.ship_changed(&root);
                }
                if let PartBody::Landed { how, base, after, state, .. } = &part.body {
                    let root = self.root_of(&part.task);
                    self.ship_changed(&root);
                    // The Overview the pane holds is older than this landing, and asking again takes a round trip (seconds on a big
                    // repository): until the answer comes it says what the landing line says, so the Land row is not offered again.
                    if matches!(state, neko_protocol::LandedState::Landed)
                        && let Some(o) = self.pane.overview.get_mut(&root)
                    {
                        o.land = None;
                        o.landed = Some(neko_protocol::LandedIn { base: base.clone(), how: *how, id: after.clone() });
                    }
                    if matches!(state, neko_protocol::LandedState::Landed) {
                        self.pane.stale.insert(root.clone());
                        self.pane.asked.remove(&root);
                    }
                }
                self.send_saw_part(&part);
                self.books.entry(part.task.clone()).or_default().part(part);
            }
            Change::PartDelta { task, part, text } => {
                if let Some(b) = self.books.get_mut(&task) {
                    b.delta(&part, &text);
                }
            }
            Change::PermissionChanged { permission } => {
                // An answer that made a rule, or took it away: the thread's list of rules is asked again.
                if (permission.state == neko_protocol::PermissionState::AlwaysAllowed) && self.pane.rules.contains_key(&self.root_of(&permission.task)) {
                    let root = self.root_of(&permission.task);
                    self.pane.rules_asked.remove(&root);
                    self.ask_rules(&root, true);
                }
                self.books.entry(permission.task.clone()).or_default().permissions.insert(permission.id.clone(), permission);
            }
            Change::Retrying { task, retry } => {
                if let Some(b) = self.books.get_mut(&task) {
                    b.retry = retry;
                }
            }
            Change::Activity { task, thinking } => {
                if let Some(b) = self.books.get_mut(&task) {
                    b.thinking = thinking;
                }
            }
            Change::SettingsChanged { settings } => {
                if let Some((_, s)) = &mut self.runtimes {
                    *s = settings;
                }
            }
            Change::NeedsChanged { items } => self.set_needs(items),
            Change::CatAdded { cat } => {
                // A Cattain an agent made says so once, with Undo (docs/knowledge/cats.md, "Made by asking").
                if self.cat(&cat.id).is_none() {
                    if cat.made_in.is_some() {
                        self.cattain_made_toast(&cat);
                    }
                    self.cattains.made_now.insert(cat.id.clone());
                }
                self.upsert_cat(cat);
            }
            Change::CatUpdated { cat } => self.upsert_cat(cat),
            Change::CattainFileChanged { file } => self.take_cattain_file(file),
            Change::RoundAdded { round } | Change::RoundUpdated { round } => {
                let id = round.id.clone();
                self.upsert_round(round);
                self.refresh_round_history(&id);
            }
            Change::RoundRemoved { round } => {
                self.rounds.retain(|r| r.id != round);
                self.round_history.remove(&round);
                self.round_history_open.remove(&round);
                if self.confirm == Some(Confirm::RemoveRound(round)) {
                    self.confirm = None;
                }
            }
            Change::RoundsPaused { paused } => self.rounds_paused = paused,
            Change::PluginAdded { plugin } | Change::PluginUpdated { plugin } => self.upsert_plugin(plugin),
            Change::PluginRemoved { plugin } => {
                self.drop_plugin(&plugin);
                // A project's page counts its servers: a removed one is read again.
                if let Some(ws) = self.project_open.clone() {
                    self.ask_brings(&ws);
                }
            }
            Change::SafeMode { on } => self.safe_mode_changed(on),
            Change::BriefingChanged { briefing } => self.set_briefing(briefing),
            Change::LimitsChanged { limits } => {
                self.limits = limits;
                // Claude Code said something new while the page is open: its bars and its forecast move now.
                if self.usage_open {
                    self.ask_usage();
                }
            }
            Change::BriefingSettingsChanged { settings } => self.set_briefing_settings(settings),
            Change::BriefingDue { counts } => self.briefing_due(&counts),
            Change::ChannelChanged { channel } => self.telegram_changed(channel),
            Change::EmailChanged { email } => self.email_changed(email),
            Change::AccountsChanged { accounts } => self.accounts_changed(accounts),
            Change::QueueChanged { task, queued } => self.books.entry(task).or_default().queued = queued,
            Change::SideAnswer { task, side, text, state, note } => self.side_answer(&task, &side, text, state, note),
        }
    }

    /// Tells assistive technology what a task's new state means, when it matters. A thread that needs the person is urgent and is
    /// merged with the others of the same frame; the thread in view says its answer's first line when it is done (its conversation is
    /// not a live region while it streams, so this is the one time the answer is read out).
    fn say_status(&mut self, task: &Task) {
        use neko_protocol::TaskStatus as S;
        let in_view = self.open.as_ref() == Some(&task.id);
        match task.status {
            // In view, the request's own announcement says it (who asks, what, and the keys: `lib.rs`).
            S::NeedsYou if in_view => {}
            S::NeedsYou => self.announce.push_needs(task.title.clone(), format!("{} is waiting for you", task.title)),
            S::Asked => self.announce.push_needs(task.title.clone(), format!("{} has a question for you", task.title)),
            S::Done => {
                let first = if in_view { self.last_words(&task.id).and_then(|w| w.lines().map(str::trim).find(|l| !l.is_empty()).map(str::to_owned)) } else { None };
                self.say(first.map_or_else(|| format!("{} is done", task.title), |f| format!("{} is done: {f}", task.title)), false);
            }
            S::Failed => self.say(format!("{} could not finish", task.title), false),
            S::Stopped => self.say(format!("Stopped: {}", task.title), false),
            _ => {}
        }
    }

    fn reply(&mut self, id: u64, reply: Reply) {
        let mine = self.creating.as_ref().is_some_and(|(c, _)| *c == id);
        let asked = self.asked.remove(&id);
        match (&asked, &reply) {
            (Some(Asked::Snooze), Reply::Task { task }) => self.snoozed_said(task),
            (Some(Asked::Snooze), Reply::Error { message, .. }) => {
                self.shelf_refused(message.clone());
                return;
            }
            _ => {}
        }
        if matches!(asked, Some(Asked::Mentions)) {
            self.mentions_answered(id, &reply);
            return;
        }
        self.attach_answered(id, &reply);
        // A follow-up's fate: what the window shows of the words now (`composer.rs`).
        if matches!(asked, Some(Asked::FollowUp(..))) {
            self.send_answered(id, &reply);
        }
        if self.accounts_reply(id, &reply) || self.terminal_reply(id, &reply) || self.browser_reply(id, &reply) || self.telegram_reply(id, &reply) || self.email_reply(id, &reply) {
            return;
        }
        if self.cattain_reply(&asked, &reply) || self.side_reply(&asked, &reply) || self.edit_reply(&asked, &reply) {
            return;
        }
        if self.import_reply(&asked, &reply) {
            return;
        }
        if self.ship_reply(&asked, &reply) || self.checks_reply(&asked, &reply) || self.recipes_reply(&asked, &reply) {
            return;
        }
        let Some(reply) = self.plugin_reply(&asked, reply) else { return };
        if self.new_thread_reply(id, &reply) || self.take_found(id, &reply) {
            return;
        }
        // A thread started with ⌘Return: it is in the sidebar; the screen stays.
        if self.is_background(id) {
            match reply {
                Reply::Task { task } => {
                    self.background_answered(id);
                    self.background_started(task);
                }
                Reply::Error { message, .. } => self.background_refused(id, message),
                _ => {}
            }
            return;
        }
        match reply {
            Reply::Transcript { transcript } => {
                let id = transcript.task.id.clone();
                let id_for_lines = id.clone();
                self.upsert(transcript.task.clone());
                // Words that streamed in between are in the stored part or arrive as deltas after it: the whole replaces.
                self.books.insert(id, Book::from(transcript));
                self.ask_subagent_lines(&id_for_lines);
                // A fork shows what it carries: the thread it came from is read too, once.
                self.ask_fork_source(&id_for_lines);
                return;
            }
            Reply::Runtimes { runtimes, settings } => {
                self.runtimes = Some((runtimes, settings));
                return;
            }
            Reply::Settings { settings } => {
                if let Some((_, s)) = &mut self.runtimes {
                    *s = settings;
                }
                return;
            }
            Reply::DayUsage { .. } => return,
            Reply::Usage { report } => {
                self.usage = Some(report);
                return;
            }
            Reply::ModelCosts { models, .. } => {
                self.model_costs = models;
                return;
            }
            Reply::ThreadUsage { totals } => {
                self.usage_asked.remove(&totals.task);
                self.thread_usage.insert(totals.task.clone(), totals);
                return;
            }
            Reply::Limits { limits } => {
                self.limits = limits;
                return;
            }
            Reply::Rounds { rounds, paused } => {
                self.rounds_loaded = true;
                self.rounds_paused = paused;
                self.rounds.clear();
                for r in rounds {
                    self.upsert_round(r);
                }
                return;
            }
            Reply::Round { round } => {
                self.upsert_round(round);
                if matches!(asked, Some(Asked::RoundForm)) {
                    self.round_form = None;
                }
                return;
            }
            Reply::RoundRuns { runs } => {
                if let Some(Asked::RoundHistory(id)) = asked {
                    self.round_history.insert(id, runs);
                }
                return;
            }
            Reply::Error { message, .. } if matches!(asked, Some(Asked::RoundForm)) => {
                if let Some(f) = &mut self.round_form {
                    f.error = Some(message);
                }
                return;
            }
            Reply::Error { message, .. } if matches!(asked, Some(Asked::Round | Asked::RoundRun)) => {
                let title = if matches!(asked, Some(Asked::RoundRun)) { "Neko did not run this schedule" } else { "Neko could not do that" };
                self.refusal = Some(Refusal { title: title.into(), words: message, reveal: None });
                return;
            }
            Reply::Needs { items } => {
                self.set_needs(items);
                return;
            }
            Reply::Briefing { briefing } => {
                let read = matches!(asked, Some(Asked::BriefingRead));
                self.set_briefing(briefing);
                if read {
                    self.caught_up();
                }
                return;
            }
            Reply::BriefingSettings { settings } => {
                self.set_briefing_settings(settings);
                return;
            }
            Reply::Ledger { entries } => {
                self.sent = entries;
                return;
            }
            Reply::Error { message, .. } if matches!(asked, Some(Asked::BriefingRead | Asked::BriefingSettings)) => {
                self.refusal = Some(Refusal { title: "Neko could not do that".into(), words: message, reveal: None });
                return;
            }
            Reply::Error { code, message } if matches!(asked, Some(Asked::Answer { .. })) => {
                let Some(Asked::Answer { item, task, from_notification }) = asked else { return };
                if code == ErrorCode::AlreadyAnswered {
                    if from_notification && !self.front {
                        let title = self.tasks.iter().find(|t| t.id == task).map_or_else(|| "Neko".to_owned(), |t| t.title.clone());
                        self.notifier.stale(&task, &title);
                    } else {
                        self.needs_notice = Some("That was already answered.".to_owned());
                        self.say("That was already answered.", false);
                    }
                } else {
                    // Not answered: the item comes back, with why.
                    self.needs_hidden.remove(&item);
                    self.needs_notice = Some(message);
                }
                return;
            }
            Reply::Diff { diff } => {
                if let Some(r) = &mut self.review
                    && r.task == diff.task
                    && r.run == diff.run
                    && r.source == diff.source
                {
                    r.error = None;
                    // A small review opens on its own (few files, each short); a big one stays folded with its counts. Generated
                    // files stay folded into their one line either way.
                    let small: Vec<String> = if neko_protocol::undo::opens_by_default(&diff.files) { diff.files.iter().filter(|f| !f.generated).map(|f| f.path.clone()).collect() } else { Vec::new() };
                    r.summary = Some(diff);
                    for p in small {
                        self.review_flip(&p);
                    }
                }
                return;
            }
            Reply::DiffFile { file } => {
                if let Some(r) = &mut self.review {
                    r.patches.insert(file.path.clone(), file);
                }
                self.copy_diff_if_ready();
                return;
            }
            Reply::Overview { overview } => {
                self.take_overview(overview);
                return;
            }
            Reply::Rules { task, rules } => {
                self.pane.rules_asked.remove(&task);
                self.pane.rules.insert(task, rules);
                return;
            }
            Reply::Error { message, .. } if matches!(asked, Some(Asked::Diff)) => {
                if let Some(r) = &mut self.review {
                    r.error = Some(message);
                }
                return;
            }
            Reply::ChangedSince { files } => {
                if let Some(Asked::Undo { task, run, redo }) = asked {
                    self.confirm = Some(Confirm::UndoAnyway { task, run, redo, files });
                }
                return;
            }
            Reply::Ok if matches!(asked, Some(Asked::Undo { .. })) => {
                if let Some(Asked::Undo { redo, .. }) = asked {
                    self.say(if redo { "Redone: the run's changes are back." } else { "Undone: the files are as they were before the run." }, false);
                }
                return;
            }
            Reply::Ok if matches!(asked, Some(Asked::Landing { .. })) => {
                if let Some(Asked::Landing { task, merge }) = asked {
                    // The Land row and the card are asked about again.
                    let root = self.root_of(&task);
                    self.pane.stale.insert(root.clone());
                    self.pane.asked.remove(&root);
                    self.say(if merge { "Done: the branches are merged into this thread." } else { "Landed. The thread's branch is kept." }, false);
                }
                return;
            }
            Reply::Error { message, .. } if matches!(asked, Some(Asked::Landing { .. })) => {
                if let Some(Asked::Landing { task, merge }) = asked {
                    let root = self.root_of(&task);
                    self.pane.stale.insert(root.clone());
                    self.pane.asked.remove(&root);
                    self.refusal = Some(Refusal { title: if merge { "Neko did not merge" } else { "Neko did not land this thread" }.into(), words: message, reveal: None });
                }
                return;
            }
            Reply::Ok if matches!(asked, Some(Asked::Revert)) => {
                self.say("Reverted: new commits took the run's commits back.", false);
                return;
            }
            Reply::Error { message, .. } if matches!(asked, Some(Asked::Revert)) => {
                self.refusal = Some(Refusal { title: "Neko did not revert this run".into(), words: message, reveal: None });
                return;
            }
            Reply::Error { message, .. } if matches!(asked, Some(Asked::Undo { .. })) => {
                let redo = matches!(asked, Some(Asked::Undo { redo: true, .. }));
                self.refusal = Some(Refusal { title: if redo { "Neko did not redo this run" } else { "Neko did not undo this run" }.into(), words: message, reveal: None });
                return;
            }
            Reply::UndoStorage { storage } => {
                self.undo_storage = Some(storage);
                return;
            }
            Reply::Cats { cats } => {
                self.cats.clear();
                for c in cats {
                    self.upsert_cat(c);
                }
                return;
            }
            Reply::Cat { cat } => {
                let id = cat.id.clone();
                self.upsert_cat(cat);
                if matches!(asked, Some(Asked::Cat { open: true })) {
                    self.settings_open = false;
                    self.open_cattain_on(&id, crate::pane::Tab::Profile);
                }
                return;
            }
            Reply::Error { message, .. } if matches!(asked, Some(Asked::Cat { .. })) => {
                self.refusal = Some(Refusal { title: "Neko could not do that".into(), words: message, reveal: None });
                return;
            }
            Reply::Ok if matches!(asked, Some(Asked::ClearUndo)) => {
                self.ask_undo_storage();
                self.say("The undo history was cleared.", false);
                return;
            }
            Reply::Error { message, .. } if matches!(asked, Some(Asked::ClearUndo)) => {
                self.refusal = Some(Refusal { title: "Neko kept the undo history".into(), words: message, reveal: None });
                return;
            }
            Reply::Workspaces { workspaces } => {
                self.workspaces.clear();
                for w in workspaces {
                    self.upsert_workspace(w);
                }
                // The choice remembered from last time holds while its workspace takes new tasks.
                if !self.chosen().is_some_and(Workspace::is_active) {
                    self.workspace = GENERAL.to_owned();
                }
                self.ask_branches();
                self.ask_every_branch();
                return;
            }
            Reply::Workspace { workspace, .. } => {
                let id = workspace.id.clone();
                self.upsert_workspace(workspace);
                if matches!(asked, Some(Asked::AddWorkspace { select: true })) {
                    self.folder_added(&id);
                }
                self.folded.remove(&id);
                return;
            }
            Reply::Error { code, message } if matches!(asked, Some(Asked::RemoveTask(_))) => {
                let Some(Asked::RemoveTask(task)) = asked else { return };
                let reveal = (code == ErrorCode::UnsavedWork).then(|| self.place_of(&task)).flatten();
                self.refusal = Some(Refusal { title: "Neko kept this thread".into(), words: message, reveal });
                return;
            }
            Reply::Error { message, .. } if matches!(asked, Some(Asked::Workspace | Asked::AddWorkspace { .. })) => {
                if matches!(asked, Some(Asked::AddWorkspace { select: true })) {
                    self.folder_failed();
                }
                self.refusal = Some(Refusal { title: "Neko could not do that".into(), words: message, reveal: None });
                return;
            }
            Reply::Ok if matches!(asked, Some(Asked::EditQueued(..))) => {
                if let Some(Asked::EditQueued(task, words)) = asked {
                    self.queued_edited(task, words);
                }
                return;
            }
            Reply::Error { message, .. } if matches!(asked, Some(Asked::Queued | Asked::EditQueued(..))) => {
                self.notice = Some(message);
                return;
            }
            Reply::Error { message, .. } if matches!(asked, Some(Asked::Choices)) => {
                self.choice_refused(message);
                return;
            }
            Reply::Error { message, .. } if matches!(asked, Some(Asked::Shelf)) => {
                self.shelf_refused(message);
                return;
            }
            Reply::Error { message, .. } if matches!(asked, Some(Asked::FollowUp(..))) => {
                if let Some(Asked::FollowUp(task, words)) = asked {
                    let r = self.replies.entry(task).or_default();
                    if r.text.is_empty() {
                        *r = TextEdit::new(&words);
                    }
                }
                self.notice = Some(message);
                return;
            }
            _ => {}
        }
        match reply {
            Reply::Tasks { tasks } => {
                self.tasks_loaded = true;
                // A list answers from the store, so it replaces what the window had (a task made meanwhile comes as an event).
                for t in tasks {
                    self.upsert(t);
                }
                if let Some(t) = self.pending_link.take() {
                    self.go_to_task(t);
                }
            }
            Reply::Task { task } => {
                if mine {
                    self.creating = None;
                    let id = task.id.clone();
                    self.upsert(task);
                    self.open_task_id(&id);
                    // The keyboard follows the words: into the new task's composer (Home's has gone).
                    self.replies.entry(id).or_default().focused = true;
                    return;
                }
                self.upsert(task);
            }
            Reply::Error { message, .. } if mine => {
                if let Some((_, words)) = self.creating.take()
                    && self.draft.text.is_empty()
                {
                    self.draft = TextEdit::new(&words);
                }
                self.notice = Some(message);
            }
            _ => {}
        }
    }

    /// Where a task works: its newest run's folder, else the folder it was made in.
    pub fn place_of(&self, task: &TaskId) -> Option<String> {
        let run = self.books.get(task).and_then(|b| b.runs.iter().rev().find(|r| !r.workdir.is_empty()).map(|r| r.workdir.clone()));
        run.or_else(|| self.tasks.iter().find(|t| &t.id == task).and_then(|t| t.folder.clone()))
    }

    /// Everything waiting in the link's inbox. True when something changed.
    pub fn drain_link(&mut self) -> bool {
        let got = self.conn.as_ref().map(Conn::drain).unwrap_or_default();
        let any = !got.is_empty();
        for i in got {
            self.take(i);
        }
        any
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(id: &str, ms: i64) -> Task {
        Task::blank(TaskId(id.into()), "default", &format!("words of {id}"), id, ms, None)
    }

    #[test]
    fn tasks_stay_newest_first_and_are_never_doubled() {
        let mut a = App::default();
        a.take(Incoming::Message(ServerMessage::Reply { id: 1, reply: Reply::Tasks { tasks: vec![task("b", 2), task("a", 1)] } }));
        a.take(Incoming::Message(ServerMessage::Event { revision: 3, change: Change::TaskCreated { task: task("c", 3) } }));
        a.take(Incoming::Message(ServerMessage::Event { revision: 3, change: Change::TaskCreated { task: task("c", 3) } }));
        assert_eq!(a.tasks.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(), ["c", "b", "a"]);
    }

    #[test]
    fn the_answer_to_my_words_opens_the_task_and_a_refusal_puts_them_back() {
        let mut a = App { creating: Some((7, "Fix the build".into())), ..App::default() };
        a.take(Incoming::Message(ServerMessage::Reply { id: 7, reply: Reply::Task { task: task("t", 5) } }));
        assert_eq!(a.open, Some(TaskId("t".into())));
        assert_eq!(a.window_title(), "t");
        let mut b = App { creating: Some((8, "Too long".into())), ..App::default() };
        b.take(Incoming::Message(ServerMessage::Reply { id: 8, reply: Reply::error(neko_protocol::ErrorCode::InvalidWords, "No.") }));
        assert_eq!(b.draft.text, "Too long");
        assert_eq!(b.notice.as_deref(), Some("No."));
        let mut c = App { creating: Some((9, "Kept".into())), ..App::default() };
        c.take(Incoming::Lost("gone".into()));
        assert_eq!(c.draft.text, "Kept", "a lost connection gives the words back");
    }

    #[test]
    fn a_task_title_is_one_short_line_everywhere() {
        let mut long = task("t", 5);
        long.title = "Look at the failing nightly build, find the cause, fix it, and then write up what happened\nLogs:\nerror".into();
        let mut a = App::default();
        a.take(Incoming::Message(ServerMessage::Reply { id: 1, reply: Reply::Tasks { tasks: vec![long] } }));
        a.open_task_id(&TaskId("t".into()));
        let title = a.window_title();
        assert!(!title.contains('\n') && title.chars().count() <= neko_protocol::title::MAX + 1, "{title}");
        assert_eq!(a.tasks[0].title, title, "the sidebar and the window agree");
    }

    #[test]
    fn without_a_daemon_the_words_stay_in_the_box() {
        let mut a = App { draft: TextEdit::new("Hello"), ..App::default() };
        a.submit();
        assert_eq!(a.draft.text, "Hello");
        assert!(a.notice.is_some());
        assert!(!a.queued, "no link at all: nothing to send it to later");
    }

    #[test]
    fn the_sidebar_folds_under_1000_and_the_choice_lasts_until_the_edge_is_crossed() {
        let mut a = App::default();
        assert!(a.sidebar_shown(), "before the first layout: shown");
        a.set_width(1200.0);
        assert!(a.sidebar_shown());
        a.set_width(900.0);
        assert!(!a.sidebar_shown(), "narrow: folded");
        a.toggle_sidebar();
        assert!(a.sidebar_shown(), "asked for");
        a.set_width(880.0);
        assert!(a.sidebar_shown(), "still narrow: the choice holds");
        a.set_width(1100.0);
        a.set_width(900.0);
        assert!(!a.sidebar_shown(), "crossing the edge gives it back to the rule");
    }

    fn ws(id: &str, name: &str, position: i64) -> Workspace {
        Workspace { id: id.into(), name: name.into(), folder: (id != GENERAL).then(|| format!("/Users/example/{name}")), created_ms: position, removed_ms: None, position, missing: false }
    }

    fn with_workspaces() -> App {
        let mut a = App::default();
        a.take(Incoming::Message(ServerMessage::Reply { id: 1, reply: Reply::Workspaces { workspaces: vec![ws("ws_b", "acme-web", 2), ws(GENERAL, "General", 0), ws("ws_a", "acme-api", 1)] } }));
        a
    }

    #[test]
    fn workspaces_keep_general_first_and_the_persons_order() {
        let mut a = with_workspaces();
        assert_eq!(a.workspaces.iter().map(|w| w.name.as_str()).collect::<Vec<_>>(), ["No project", "acme-api", "acme-web"]);
        let mut gone = ws("ws_a", "acme-api", 1);
        gone.removed_ms = Some(9);
        a.change(Change::WorkspaceUpdated { workspace: gone });
        assert_eq!(a.workspaces.iter().map(|w| w.name.as_str()).collect::<Vec<_>>(), ["No project", "acme-web", "acme-api"], "removed ones go last");
        assert!(a.sections().iter().all(|w| w.id != "ws_a"), "a removed project with no threads has no section");
        let mut t = task("t", 1);
        t.workspace = "ws_a".into();
        a.change(Change::TaskCreated { task: t });
        assert!(a.sections().iter().any(|w| w.id == "ws_a"), "its threads stay readable under it");
        assert_eq!(a.picker_options().iter().map(|o| o.0.as_str()).collect::<Vec<_>>(), ["No project", "acme-web", ADD_FOLDER], "no new thread in a removed project");
    }

    #[test]
    fn the_picker_chooses_where_the_next_task_goes_and_command_n_follows_the_task_in_view() {
        let mut a = with_workspaces();
        assert_eq!(a.workspace, GENERAL);
        a.pick("acme-web");
        assert_eq!(a.workspace, "ws_b");
        a.pick(ADD_FOLDER);
        assert_eq!(a.effects, [Effect::PickFolder(Pick::Add { select: true })], "Add folder… opens the folder panel");
        let mut t = task("t", 1);
        t.workspace = "ws_a".into();
        t.title = "Fix the build".into();
        a.change(Change::TaskCreated { task: t });
        a.open_task_id(&TaskId("t".into()));
        assert_eq!(a.window_title(), "Fix the build — acme-api");
        a.new_thread_here();
        assert_eq!((a.workspace.as_str(), a.open.as_ref()), ("ws_a", None), "⌘N: a new thread in the project of the thread in view");
        // Two workspaces with one name are told apart by their folders.
        a.change(Change::WorkspaceAdded { workspace: Workspace { folder: Some("/Users/example/old/acme-web".into()), ..ws("ws_c", "acme-web", 3) } });
        let labels: Vec<String> = a.picker_options().into_iter().map(|o| o.0).collect();
        assert!(labels.contains(&"acme-web (/Users/example/acme-web)".to_owned()) && labels.contains(&"acme-web (/Users/example/old/acme-web)".to_owned()), "{labels:?}");
    }

    #[test]
    fn a_removed_task_leaves_the_window_and_a_refusal_says_why() {
        let mut a = with_workspaces();
        a.change(Change::TaskCreated { task: task("t", 1) });
        a.open_task_id(&TaskId("t".into()));
        a.change(Change::TaskRemoved { task: TaskId("t".into()) });
        assert!(a.tasks.is_empty() && a.open.is_none());
        a.asked.insert(4, Asked::RemoveTask(TaskId("u".into())));
        a.take(Incoming::Message(ServerMessage::Reply { id: 4, reply: Reply::error(ErrorCode::UnsavedWork, "This thread's worktree has changes that are not committed.") }));
        assert!(a.refusal.as_ref().is_some_and(|r| r.words.contains("not committed")));
    }

}
