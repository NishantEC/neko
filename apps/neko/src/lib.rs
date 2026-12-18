//! Neko on the desktop: a thin client over the daemon, drawn with Rune and rune-ui (docs/knowledge/app-shell.md).
//!
//! It draws what the daemon says and sends what the person asks; it keeps no records of its own beyond where its window was.

pub mod about;
pub mod appearance;
pub mod trace;
pub mod announce;
pub mod account_band;
pub mod ask_card;
pub mod attach;
pub mod attach_view;
pub mod briefing;
pub mod briefing_view;
pub mod usage;
pub mod usage_view;
pub mod busy_card;
pub mod browser;
pub mod browser_view;
pub mod terminal;
pub mod accounts;
pub mod accounts_view;
pub mod terminal_view;
pub mod cattain;
pub mod cattain_view;
pub mod checks;
pub mod checks_view;
pub mod chips;
pub mod clock;
pub mod composer;
pub mod controls;
pub mod draft_card;
pub mod crew_view;
pub mod deeplink;
pub mod dock;
pub mod faces;
pub mod icons;
pub mod keyboard;
pub mod keymap;
pub mod land_view;
pub mod link;
pub mod menu;
pub mod needs_view;
pub mod drawer_ask;
pub mod pager;
pub mod new_thread;
pub mod new_thread_view;
pub mod notify;
pub mod pane;
pub mod pr;
pub mod pr_view;
pub mod pane_view;
pub mod plugins;
pub mod plugins_view;
pub mod projects;
pub mod recipes;
pub mod recipes_view;
pub mod project_view;
pub mod projects_view;
pub mod provider_mark;
pub mod review_view;
pub mod rounds;
pub mod rounds_view;
pub mod scenes;
pub mod search;
pub mod search_view;
pub mod settings_view;
pub mod ship;
pub mod ship_view;
pub mod shelf;
pub mod import;
pub mod import_view;
pub mod snooze;
pub mod sidebar;
pub mod sidebar_lab;
pub mod side;
pub mod side_view;
pub mod edit;
pub mod edit_view;
pub mod state;
pub mod status_mark;
pub mod subagents;
pub mod subagents_view;
pub mod task_view;
pub mod email;
pub mod email_view;
pub mod telegram;
pub mod telegram_view;
pub mod threads;
pub mod turn;
/// rune-ui's components, copied in by the `rune-ui` CLI (`rune-ui.lock`); never edited here (docs/knowledge/rune-ui-in-neko.md).
pub mod ui;
pub mod view;
pub mod waits;
pub mod window_place;

use std::cell::Cell;
use std::path::PathBuf;

use rune::{Key, KeyEvent, Tx};
use state::{App, Daemon};

/// The prefs store for the window's frame (`~/Library/Application Support/dev.neko.app/prefs.json`), apart from the daemon's data.
pub const PREFS_ID: &str = "dev.neko.app";
/// The workspace chosen last for a new task (its id), in the same prefs.
pub const WORKSPACE_KEY: &str = "last-workspace";
/// The sidebar's folded workspace sections (their ids), in the same prefs.
pub const FOLDED_KEY: &str = "folded-workspaces";
/// How the Threads section is grouped (`project` or `none`), in the same prefs.
pub const GROUPING_KEY: &str = "thread-grouping";
/// View ▸ Show settled and View ▸ Show archived (true or false), in the same prefs.
pub const SHOW_SETTLED_KEY: &str = "show-settled";
pub const SHOW_ARCHIVED_KEY: &str = "show-archived";
/// The quiet offer to bring in Claude Code sessions was dismissed: it is never shown again.
pub const IMPORT_OFFER_KEY: &str = "import-offer-dismissed";

thread_local! {
    /// The window's width as the last layout saw it (written by the view, read by `poll`).
    pub static WIDTH: Cell<Option<f32>> = const { Cell::new(None) };
    /// Whether the window is full screen (or going there), as the view last saw it.
    pub static FULL_SCREEN: Cell<bool> = const { Cell::new(false) };
    /// The last run's window frame, read once before the window is made.
    static SAVED: Cell<Option<window_place::Frame>> = const { Cell::new(None) };
}

/// Whether this process renders headless (`--snap`, `--tree`, `--script`, …): it then never touches the daemon, the prefs or the Dock.
pub fn headless() -> bool {
    rune::is_headless()
}

/// The data folder: `NEKO_DATA_DIR`, else `~/Library/Application Support/neko` (the daemon's default too).
pub fn data_dir() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("NEKO_DATA_DIR").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(d));
    }
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support/neko"))
}

/// A fixed moment for pictures and tests: 2026-11-26 at 14:05, in a zone at UTC.
pub fn fixed_clock() -> (i64, i64) {
    (1_795_701_900_000, 0)
}

/// The state of a picture or a test: no daemon, no prefs, the fixed clock.
pub fn headless_state() -> App {
    let (now_ms, utc_offset_s) = fixed_clock();
    App { now_ms, utc_offset_s, clock: fixed_clock, home: Some("/Users/example".into()), cats: scenes::sample_cats(), ..App::default() }
}

fn init() -> App {
    // The width is known before the first frame (the picture's size, the window's saved frame), so a narrow window opens with its
    // sidebar already folded instead of folding a frame later.
    if headless() {
        let width = rune::tooling::headless_run().map(|r| r.size().0);
        return App { width, ..headless_state() };
    }
    trace::mark("init: start");
    let (now_ms, utc_offset_s) = state::system_clock();
    let saved = SAVED.with(Cell::get);
    let width = Some(saved.map_or(window_place::DEFAULT.0, |f| f.w.max(window_place::MIN.0)) as f32);
    // The workspace chosen last time (checked against the daemon's list when it arrives) and the folded sections.
    let prefs = rune::prefs::Prefs::open(PREFS_ID);
    let pane = pane::Pane { choice: prefs.get::<bool>(pane::OPEN_KEY), width: prefs.get::<f32>(pane::WIDTH_KEY).map_or(pane::DEFAULT_WIDTH, |w| w.clamp(pane::MIN_WIDTH, pane::MAX_WIDTH)), ..pane::Pane::default() };
    let workspace = prefs.get::<String>(WORKSPACE_KEY).filter(|w| !w.is_empty()).unwrap_or_else(|| neko_protocol::GENERAL.to_owned());
    let folded = prefs.get::<Vec<String>>(FOLDED_KEY).unwrap_or_default().into_iter().collect();
    let grouping = threads::Grouping::from_key(&prefs.get::<String>(GROUPING_KEY).unwrap_or_default());
    let (show_settled, show_archived) = (prefs.get::<bool>(SHOW_SETTLED_KEY).unwrap_or(false), prefs.get::<bool>(SHOW_ARCHIVED_KEY).unwrap_or(false));
    // Settings ▸ Appearance: the mode (told to the window at the first poll), the text size and the width of a thread's messages.
    let mode = appearance::Mode::from_key(&prefs.get::<String>(appearance::MODE_KEY).unwrap_or_default());
    let text_size = appearance::TextSize::from_key(&prefs.get::<String>(appearance::TEXT_KEY).unwrap_or_default());
    let conversation_width = appearance::Width::from_key(&prefs.get::<String>(appearance::WIDTH_KEY).unwrap_or_default());
    let lab_fx = if mode == appearance::Mode::System { Vec::new() } else { vec![sidebar_lab::LabFx::Scheme(mode.forced())] };
    // The real window posts real notifications; everything else keeps the recorder `App::default` gives.
    let mut notifier = notify::Notifier::new(Box::new(notify::System));
    notifier.switches = prefs.get::<notify::Switches>(notify::SWITCHES_KEY).unwrap_or_default();
    let keymap = prefs.get::<keymap::Keymap>(keymap::KEY).unwrap_or_default().sanitized();
    trace::mark("init: prefs read");
    let import_offer_dismissed = prefs.get::<bool>(IMPORT_OFFER_KEY).unwrap_or(false);
    App { daemon: Daemon::Starting, now_ms, utc_offset_s, clock: state::system_clock, window: window_place::Keeper::new(saved), persist: true, width, pane, workspace, folded, grouping, show_settled, show_archived, mode, text_size, conversation_width, lab_fx, home: std::env::var("HOME").ok(), notifier, keymap, import_offer_dismissed, ..App::default() }
}

/// New Task (⌘N): Home with the keyboard in the composer, in the workspace of the task in view.
pub fn new_thread(s: &mut App, tx: &mut Tx) {
    s.new_thread_here();
    tx.instant();
}

/// The Mac's folder panel: a folder to add as a workspace, or where a workspace's folder is now.
pub fn pick_folder(s: &App, pick: state::Pick, tx: &mut Tx) {
    let (title, start) = match &pick {
        state::Pick::Add { .. } => ("Add a folder as a project", None),
        state::Pick::Locate(id) => ("Where is this project's folder now?", s.workspace_of(id).and_then(|w| w.folder.as_deref()).and_then(|f| std::path::Path::new(f).parent()).filter(|p| p.is_dir()).map(PathBuf::from)),
        state::Pick::PluginFolder => ("Add a folder that holds a plugin", None),
        state::Pick::PluginSetting(..) => ("Choose a folder for this setting", None),
        state::Pick::ImportFolder => ("Choose a folder whose Claude Code sessions to list", None),
    };
    let options = rune::FileDialogOptions { title: title.into(), directory: start, ..Default::default() };
    tx.open_folder(options, move |s: &mut App, answer: rune::FileDialogResult, _: &mut Tx| {
        if let Ok(Some(path)) = answer {
            let path = path.to_string_lossy().into_owned();
            match &pick {
                state::Pick::Add { select } => s.add_workspace(path, *select),
                state::Pick::Locate(id) => s.locate(id, path),
                state::Pick::PluginFolder => s.add_plugin_folder(path),
                state::Pick::PluginSetting(plugin, key) => s.set_plugin_value(plugin, key, Some(path)),
                state::Pick::ImportFolder => s.import_pick_folder(path),
            }
        }
    });
}

/// The Mac's file panel: files or pictures to attach to the message being written.
fn pick_files(tx: &mut Tx) {
    let options = rune::FileDialogOptions { title: "Attach files or pictures".into(), ..Default::default() };
    tx.open_files(options, |s: &mut App, answer: rune::FileDialogFilesResult, _: &mut Tx| attach::picked(s, answer.ok().flatten()));
}

/// The digit 1 to 9 a key is: by where it sits (whatever the layout and the modifiers make it type) or, from a script, by its text.
fn digit(ev: &KeyEvent, tx: &Tx) -> Option<usize> {
    const DIGITS: [rune::PhysicalKeyCode; 9] = [
        rune::PhysicalKeyCode::Digit1,
        rune::PhysicalKeyCode::Digit2,
        rune::PhysicalKeyCode::Digit3,
        rune::PhysicalKeyCode::Digit4,
        rune::PhysicalKeyCode::Digit5,
        rune::PhysicalKeyCode::Digit6,
        rune::PhysicalKeyCode::Digit7,
        rune::PhysicalKeyCode::Digit8,
        rune::PhysicalKeyCode::Digit9,
    ];
    let typed = match &ev.key {
        Key::Text(t) => t.parse::<usize>().ok().filter(|n| (1..=9).contains(n)).map(|n| n - 1),
        _ => None,
    };
    DIGITS.iter().position(|code| tx.physical_key() == Some(*code)).or(typed)
}

/// The keys that act from anywhere, a field with the keyboard included. The window's preview (`view.rs`) runs them before a focused
/// field types anything, and [`on_key`] runs them when nothing has focus (a preview runs only along the focus).
///
/// * While Settings ▸ Shortcuts waits for a row's new key, every key is that row's (`keymap.rs`).
/// * The commands of the key table that work while typing (⌃1 … ⌃9, ⌘. Stop, ⌥⌘Z Snooze, ⌥⇧⌘↓ and ⌥⇧⌘↑ the unread threads, ⇧⌘.
///   the next ask), by whatever key the table gives them now.
/// * With asks waiting in the thread in view (`pager.rs`): ⌘↩ answers the one on show (allows a request once, not a destructive
///   one: that takes a press of its own button; approves a plan; submits questions), ⌘⌫ denies a request, digits pick an answer.
pub fn global_keys(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let m = ev.mods;
    if s.record_key(ev, tx) {
        return true;
    }
    // Pointing at an element in the Browser tab: Escape cancels, the arrows step, Return picks (before any field takes the key).
    if s.browser_pick_key(ev) {
        return true;
    }
    if keymap::dispatch(s, ev, tx, keymap::Via::Typing) {
        return true;
    }
    // A thread's row menu is open: its letters act (P, S, U, A, Z). Before the menu's typeahead, which would only move.
    if !(m.cmd || m.ctrl || m.alt || m.shift)
        && let Key::Text(ch) = &ev.key
        && ch.chars().count() == 1
        && s.menu_open.as_deref().is_some_and(|k| k.starts_with("thread-menu-"))
        && s.thread_menu_key(ch)
    {
        return true;
    }
    // The card above the composer (`pager.rs`): ⌘↩ and ⌘⌫ answer it, digits pick an answer.
    if pager::keys(s, ev, tx, digit(ev, tx)) {
        return true;
    }
    false
}

/// The window's preview of every key while anything in it has focus: [`global_keys`], before the focused control sees the key.
pub fn key_preview(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    global_keys(s, ev, tx)
}

/// Keys no control took.
pub fn on_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let m = ev.mods;
    if s.record_key(ev, tx) {
        return true;
    }
    // The commands of the key table, by the keys it gives them now: Search, New thread, the pages, the panes, the thread in view.
    if keymap::dispatch(s, ev, tx, keymap::Via::Window) {
        return true;
    }
    // ⌘↩ on the Briefing: mark it read.
    if s.briefing_open && ev.key == Key::Enter && m.cmd && !(m.shift || m.alt || m.ctrl) {
        s.mark_briefing_read();
        return true;
    }
    if rune_kit::shell::is_sidebar_toggle(ev) {
        s.toggle_sidebar();
        tx.instant();
        return true;
    }
    // ⌘Z after a toast with Undo takes the settle, archive or unpin back.
    if ev.is_command('z') && !(m.shift || m.alt || m.ctrl) && s.undo_toast() {
        return true;
    }
    if global_keys(s, ev, tx) {
        return true;
    }
    if ev.key == Key::Escape && !(m.cmd || m.shift || m.alt || m.ctrl) {
        // Escape closes, goes back or gives focus back. It never answers a request (⌘⌫ denies, and Escape on the request's own
        // card) and never stops a run (⌘. stops, and Escape in an empty composer): a reflexive Escape loses nothing.
        if s.context_open {
            s.context_open = false;
            return true;
        }
        // An open message editor closes first: the message is as it was.
        if s.edit_escape() {
            return true;
        }
        // A side question's panel, the fork menu or the selection's bar closes first.
        if s.side_escape() {
            return true;
        }
        // A narrow window's sheet closes first.
        if s.pane_visible() && s.pane_is_sheet() {
            s.close_sheet();
            return true;
        }
        // In the Needs you list and on the Briefing Escape goes back, whatever the task behind it is doing.
        if s.needs_open {
            s.leave_needs();
            return true;
        }
        if s.briefing_open {
            s.leave_briefing();
            return true;
        }
        if s.usage_open {
            s.leave_usage();
            return true;
        }
        // A subagent is read, never stopped by a stray Escape (it has a Stop button): Escape goes back to the thread.
        if !s.settings_open && !s.rounds_open && s.open_subagent().is_some() {
            s.open_parent();
            return true;
        }
        s.draft.focused = false;
        tx.blur();
        return true;
    }
    false
}

/// Each frame: what the link brought, the clock, the width, the window's title and frame, the menu.
pub fn poll(s: &mut App, t: f64, tx: &mut Tx) -> bool {
    let mut changed = s.drain_link();
    changed |= s.settings_follow_search();
    s.pane_sync();
    s.ship_sync();
    s.browser_sync();
    changed |= s.browser_tick(t, tx);
    changed |= s.term_tick(t, tx);
    changed |= s.accounts_tick(t, tx);
    s.palette_poll();
    changed |= s.attach_poll();
    s.save_drafts(t, None);
    for e in std::mem::take(&mut s.effects) {
        match e {
            state::Effect::Reveal(path) => {
                let _ = tx.reveal_path(&path);
            }
            state::Effect::Copy(words) => tx.copy(words),
            state::Effect::PickFolder(pick) => pick_folder(s, pick, tx),
            state::Effect::PickFiles => pick_files(tx),
            state::Effect::ScrollTo(key) => tx.scroll_into_view(task_view::reveal_key(s, &key)),
            state::Effect::OpenTerminal => open_terminal(s),
            state::Effect::OpenTerminalAt(folder) => open_terminal_at(s, &folder),
            state::Effect::OpenUrl(url) => {
                let _ = tx.open_url_then(&url, |_: &mut App, _, _| {});
            }
            state::Effect::Front => {
                if s.persist {
                    rune_notify::bring_to_front();
                }
            }
        }
        changed = true;
    }
    // The Sidebar lab's window changes: its width presets and its appearance (nothing else; it never reaches the daemon).
    for fx in std::mem::take(&mut s.lab_fx) {
        match fx {
            sidebar_lab::LabFx::Resize(w, h) => tx.resize_window((w, h)),
            sidebar_lab::LabFx::Scheme(d) => tx.set_color_scheme(match d {
                Some(true) => rune::ColorScheme::Dark,
                Some(false) => rune::ColorScheme::Light,
                None => rune::ColorScheme::System,
            }),
        }
        changed = true;
    }
    if let Some(key) = s.focus_next.take() {
        let ring = !std::mem::take(&mut s.focus_quiet);
        tx.focus(key, ring);
    }
    // A request appears in the thread in view. Words being typed keep the keyboard (the card's amber edge and its keycaps say ⌘↩
    // and ⌘⌫ answer it from there); otherwise the keyboard moves to the card, with no ring (a card that arrives by itself is not the
    // keyboard's doing: Tab, the arrows or ⌘2 show one), where Return presses nothing.
    let asking = s.wait_focus_key();
    if asking != s.request_seen {
        if let Some(key) = &asking {
            if !s.typing_in_composer() {
                if s.open.is_some() {
                    s.reply_mut().focused = false;
                }
                // Waits for the card to show: with the Overview pane open it is drawn a build later than this poll.
                tx.focus_when_shown(key.clone(), false);
            }
        }
        if asking.is_some()
            && let Some(words) = s.wait_announcement()
        {
            s.say(words, true);
        }
        s.request_seen = asking;
    }
    if let Some((words, urgent)) = s.take_announcement() {
        tx.announce(words, if urgent { rune::LiveRegion::Assertive } else { rune::LiveRegion::Polite });
    }
    let (now, offset) = (s.clock)();
    if now / 60_000 != s.now_ms / 60_000 {
        changed = true;
    }
    (s.now_ms, s.utc_offset_s) = (now, offset);
    // Toasts: their timers start here and end here (rune-ui's host needs the poll hook for the clock).
    changed |= s.toasts.poll(t, tx);
    // Words sent with no run yet say "Did not start" five seconds on: the window looks again then (`composer.rs`).
    if let Some(ms) = s.sends_due_in() {
        tx.wake_at(t + (ms.max(0) as f64) / 1000.0 + 0.05);
    }
    let late = s.composer.sends.iter().filter(|w| w.late(s.now_ms)).count();
    if late != s.composer.late_seen {
        s.composer.late_seen = late;
        changed = true;
    }
    if let Some(w) = WIDTH.with(Cell::get)
        && s.width != Some(w)
    {
        let before = (s.sidebar_shown(), s.pane_visible());
        let on_card = s.request_seen.as_ref().filter(|k| tx.focused() == Some(k.as_str())).cloned();
        s.set_width(w);
        let moved = before != (s.sidebar_shown(), s.pane_visible());
        changed |= moved;
        // The window's width arrives after the first build; a pane or sidebar that opens with it rebuilds the thread around the
        // card, and the keyboard it held would fall to the sidebar. It goes back to the card, quietly.
        if moved && let Some(key) = on_card {
            tx.focus_when_shown(key, false);
        }
    }
    s.full_screen = FULL_SCREEN.with(Cell::get);
    let title = s.window_title();
    if title != s.title_set {
        tx.set_title(title.clone());
        s.title_set = title;
    }
    if s.persist {
        // Whether Neko is in front decides what is worth a notification; coming back to it (from System Settings, say) reads
        // the permission again.
        let front = rune_notify::app_focused();
        if front && !s.front {
            s.read_allowed_soon();
        }
        s.front = front;
        let badge = s.badge_count();
        if s.badge_set != Some(badge)
            && let Some(w) = &s.window_handle
        {
            let words = if badge == 1 { "1 thing is waiting for you".to_owned() } else { format!("{badge} things are waiting for you") };
            w.set_taskbar(rune::Taskbar::new().badge(badge, words));
            s.badge_set = Some(badge);
            notify::log_event(serde_json::json!({"badge": badge}));
        }
        let (write, again) = s.window.look(t, window_place::current(s.full_screen));
        if let Some(f) = write {
            save_window(f);
        }
        if let Some(at) = again {
            tx.wake_after(std::time::Duration::from_secs_f64((at - t).max(0.05)));
        }
        let shown = (s.sidebar_shown(), s.pane_visible(), s.full_screen, s.plugin_ui.safe, s.keymap.rev);
        if s.menu_shown != Some(shown)
            && let Some(h) = &s.handle
        {
            let _ = h.set_menu(menu::items(&menu::model(&s.keymap, shown.0, shown.1, shown.2, shown.3)));
            s.menu_shown = Some(shown);
            s.menu_fix_until = t + 2.0;
        }
        if t < s.menu_fix_until {
            menu::native::fix_up();
            tx.wake_after(std::time::Duration::from_millis(250));
        }
    }
    // Waiting for the daemon: look again when the wait becomes long enough to say so.
    if let Some(at) = s.waiting_since {
        let left = s.slow_after.saturating_sub(at.elapsed());
        if left.is_zero() {
            if !s.slow_shown {
                s.slow_shown = true;
                changed = true;
            }
        } else {
            s.slow_shown = false;
            tx.wake_after(left + std::time::Duration::from_millis(20));
        }
    }
    // The minute changes the greeting and "Today": look again when it turns.
    tx.wake_after(std::time::Duration::from_millis((60_000 - now.rem_euclid(60_000)) as u64 + 50));
    changed
}

/// Writes the frame off the UI thread (no file I/O in the frame loop).
fn save_window(f: window_place::Frame) {
    let _ = std::thread::Builder::new().name("neko-prefs".into()).spawn(move || {
        let _ = rune::prefs::Prefs::open(PREFS_ID).set(window_place::KEY, &f);
    });
}

fn flush_window(s: &mut App, _: &mut Tx) {
    if s.persist
        && let Some(f) = s.window.flush(window_place::current(s.full_screen))
    {
        // At quit there is no frame loop left to keep smooth: write now, so it is on disk before the process ends.
        let _ = rune::prefs::Prefs::open(PREFS_ID).set(window_place::KEY, &f);
    }
}

/// The app, as both a window and a headless run build it.
pub fn spec() -> rune::AppSpec<App> {
    rune::AppSpec {
        scenes: scenes::SCENES,
        min_size: Some((window_place::MIN.0 as f32, window_place::MIN.1 as f32)),
        fonts: rune_ui_style::fonts::install(ui::FONTS),
        on_key: Some(on_key),
        poll: Some(poll),
        ..rune::AppSpec::new("Neko", (window_place::DEFAULT.0 as f32, window_place::DEFAULT.1 as f32), init, view::view)
    }
}

/// The app with its titlebar and menus, before it runs.
pub fn app() -> rune::App<App> {
    // Tab reaches every control, not only fields and lists, whatever the Mac's own Keyboard Navigation setting says.
    let mut app = rune::App::new(spec()).standard_menus().tab_visits_controls(true).titlebar(rune::Titlebar::new(view::BAND)).on_open_url(open_url);
    for item in menu::items(&menu::model(&keymap::Keymap::default(), true, false, false, false)) {
        app = app.menu_item(item);
    }
    app
}

/// Opens Terminal.app, where the account band's line is run. The real window only; tests and pictures open nothing.
fn open_terminal(s: &App) {
    if s.persist {
        let _ = std::process::Command::new("open").args(["-a", "Terminal"]).spawn();
    }
}

/// Opens Terminal.app at a folder (the terminal tab's own button). The real window only.
fn open_terminal_at(s: &App, folder: &str) {
    if s.persist && !folder.is_empty() {
        let _ = std::process::Command::new("open").args(["-a", "Terminal"]).arg(folder).spawn();
    }
}

/// A link the system opened with Neko (`neko://task/<id>`, from a notification, a browser or `open`): the task, in front.
fn open_url(s: &mut App, link: &str, tx: &mut Tx) {
    if s.open_link(link) {
        tx.instant();
    }
}

/// The app for a test's headless runtime: [`headless_state`], whatever the process's arguments.
pub fn test_app() -> rune::App<App> {
    app().init(headless_state)
}

/// Starts the link to the daemon of `dir`. Returns at once: finding, starting and greeting the daemon happen on the link's own
/// thread; `wake` is called there whenever something arrived, and the window drains it on its own thread.
pub fn begin_link(dir: PathBuf, daemon: Option<PathBuf>, wake: impl Fn() + Send + Sync + 'static) -> link::Conn {
    link::Conn::start(dir, daemon, wake)
}

/// After the window's first frame: starts the link ([`begin_link`]) and hands it to the window.
pub fn start_link(handle: &rune::AppHandle<App>, dir: PathBuf, daemon: Option<PathBuf>) {
    let waker = handle.clone();
    let conn = begin_link(dir, daemon, move || {
        waker.update_if(|s: &mut App, tx| {
            let changed = s.drain_link();
            if changed {
                tx.instant();
            }
            changed
        });
    });
    let for_state = handle.clone();
    handle.update(move |s: &mut App, _| {
        s.link_started(conn);
        s.handle = Some(for_state);
    });
}

/// Opens the window, starts (or finds) the daemon and connects to it.
pub fn run() {
    if headless() {
        app().run();
        return;
    }
    // Option held while Neko opens starts it without plugins, for this session (`plugins.rs`, safe mode).
    plugins::note_launch_keys();
    // Before the first window: no Enter Full Screen of AppKit's own (View has Neko's).
    trace::mark("run: before the first window");
    menu::native::prepare();
    trace::mark("menu prepared");
    let saved = rune::prefs::Prefs::open(PREFS_ID).get::<window_place::Frame>(window_place::KEY);
    SAVED.with(|c| c.set(saved));
    trace::mark("saved window frame read");
    let app = app().keep_running().on_window(window_place::remember).on_close(flush_window).on_quit(flush_window);
    let handle = app.handle();
    // A click on one of Neko's notifications, from any thread: installed now, so the click that launched the app arrives too.
    let clicks = app.handle();
    rune_notify::on_click(move |c: rune_notify::Click| {
        let action = c.action().map(str::to_owned);
        let typed = action.as_deref().and_then(|a| c.input(a)).map(str::to_owned);
        let info: Vec<(String, String)> = c.info.iter().filter(|(k, _)| !k.starts_with("rune.")).cloned().collect();
        clicks.update(move |s: &mut App, tx| {
            s.clicked(action, typed, info);
            tx.instant();
        });
    });
    trace::mark("app built (fonts registered, menus)");
    let mut started = false;
    // Nothing before the first frame waits for the daemon: the window opens with what it can show by itself, and the link (find or
    // start the daemon, connect, hello, the first lists) starts after the first frame, off the UI thread (`start_link`).
    let app = app.on_ready(move |window: &rune::WindowHandle| {
        if std::mem::replace(&mut started, true) {
            return;
        }
        trace::mark("on_ready: the window is up");
        // The Dock badge is the window's; whether Neko may post is asked of the system now (never of the person).
        let w = window.clone();
        handle.update(move |s: &mut App, _| {
            s.window_handle = Some(w);
            s.read_allowed_soon();
        });
        let Some(dir) = data_dir() else { return };
        start_link(&handle, dir, link::daemon_binary());
    });
    // Before Rune starts: the Dock registration must happen on this thread (`dock.rs`).
    dock::register_on_main_thread();
    trace::mark("dock registered");
    rune::run_windows(move |displays| {
        trace::mark("run_windows: displays known");
        let screens: Vec<window_place::Screen> = displays.iter().map(window_place::Screen::of).collect();
        let app = match window_place::restore(saved, &screens) {
            Some(open) => app.window_options(rune::WindowOptions { position: Some(open.position), physical_size: Some(open.size), ..Default::default() }),
            None => app,
        };
        [rune::WindowSpec::from_app("main", app)]
    });
}

#[cfg(test)]
mod tests {
    /// Nothing before the first frame waits for the daemon: `run` starts the link only from `on_ready` (after the first frame), and
    /// neither `init` nor `main`'s setup reaches the link. (The behaviour itself is tested in `tests/startup.rs`.)
    #[test]
    fn the_link_starts_only_after_the_first_frame() {
        let all = include_str!("lib.rs");
        let code = &all[..all.rfind("#[cfg(test)]").expect("this module")];
        let run = &code[code.find("pub fn run() {").expect("run")..];
        let run = &run[..run.find("\n}\n").expect("the end of run")];
        let ready = run.find(".on_ready(").expect("run starts the link from on_ready");
        let start = run.find("start_link(").expect("run starts the link");
        assert!(ready < start, "the link starts inside on_ready");
        assert!(!run.contains("Conn::start") && !run.contains("begin_link"), "run reaches the link only through start_link");
        let init = &code[code.find("fn init() -> App {").expect("init")..];
        let init = &init[..init.find("\n}\n").unwrap()];
        assert!(!init.contains("link") && !init.contains("Conn"), "init does not touch the link");
        assert_eq!(code.matches("link::Conn::start(").count(), 1, "one place starts the link: begin_link");
    }
}
