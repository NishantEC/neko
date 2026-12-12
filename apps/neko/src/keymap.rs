//! The key table (docs/knowledge/app-shell.md, "Shortcuts"): every command Neko answers to by a key, with its id, name, group, when it
//! works and its default key. The menu bar, Search's key hints, the window's own key handling and Settings ▸ Shortcuts all read this
//! one table, so a key changed once changes everywhere.
//!
//! * A chord is written as the menu bar writes it: `shift+cmd+g`, modifiers in the order ctrl, alt, shift, cmd, then the key.
//! * The person's changes are a small map from a command's id to a chord ("" is "None"), kept in the app's prefs; the table's
//!   defaults stay the ones written here. The three keys that send while the agent works (Return, ⌥Return, ⌘Return) have roles
//!   (steer, queue, interrupt) that can be given out in any order.
//! * A **fixed** command is listed so the page tells the whole truth and conflicts see it, but is not changed here: Escape, ⌘↩ and
//!   ⌘⌫ on a waiting request and the like mean one thing by where the keyboard is.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use neko_protocol::SendMode;
use rune::{Chord, Key, KeyEvent, KeyPlatform, TextEdit, Tx};
use serde::{Deserialize, Serialize};

use crate::state::App;

/// The prefs key the changes are kept under.
pub const KEY: &str = "keymap";

/// Where a command works. Two commands may share a chord only where their contexts never meet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ctx {
    Anywhere,
    /// A thread is open (its composer included).
    Thread,
    Composer,
    /// The New thread screen.
    Home,
    Needs,
    Briefing,
    Settings,
}

impl Ctx {
    /// Whether both can apply at the same moment.
    pub fn overlaps(self, other: Ctx) -> bool {
        self == other || self == Ctx::Anywhere || other == Ctx::Anywhere || matches!((self, other), (Ctx::Thread, Ctx::Composer) | (Ctx::Composer, Ctx::Thread))
    }
}

/// Who acts on the chord.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Via {
    /// The window's `on_key`, when no control took the key.
    Window,
    /// The window's key preview: works while a text field has the keyboard.
    Typing,
    /// Only the menu bar's key equivalent (the system routes it).
    Menu,
    /// Somewhere else, by where the keyboard is: listed, never changed.
    Fixed,
}

/// One command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    /// The menu item's id for a command that is in the menu bar; otherwise its own word.
    pub id: &'static str,
    pub name: &'static str,
    pub group: &'static str,
    /// When it works, in a few plain words.
    pub when: &'static str,
    pub ctx: Ctx,
    pub via: Via,
    /// The default chord; None is "None".
    pub default: Option<&'static str>,
    /// Held down, it repeats.
    pub repeat: bool,
    /// Other words that find it.
    pub keywords: &'static str,
    /// How a fixed command's keys are drawn when they are not one chord ("P S U A Z").
    pub shown: Option<&'static str>,
}

impl Command {
    pub fn fixed(&self) -> bool {
        self.via == Via::Fixed
    }
}

/// The groups, in the order the page lists them.
pub const GROUPS: [&str; 7] = ["Threads", "Navigation", "Composer", "Panes", "Terminal", "Window", "Fixed keys"];

fn c(id: &'static str, name: &'static str, group: &'static str, when: &'static str, ctx: Ctx, via: Via, default: Option<&'static str>, keywords: &'static str) -> Command {
    Command { id, name, group, when, ctx, via, default, repeat: false, keywords, shown: None }
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

fn build() -> Vec<Command> {
    use Ctx::*;
    use Via::*;
    let mut v = vec![
        // Threads
        c("neko-new-task", "New thread", "Threads", "Anywhere", Anywhere, Window, Some("cmd+n"), "start compose create"),
        c("neko-stop", "Stop the thread", "Threads", "A thread is working", Anywhere, Typing, Some("cmd+."), "cancel period interrupt"),
        c("neko-pin", "Pin or unpin the thread", "Threads", "A thread is open", Thread, Window, Some("shift+cmd+p"), "pinned"),
        c("neko-settle", "Settle the thread", "Threads", "A thread is open", Thread, Window, Some("shift+cmd+s"), "settled put away"),
        c("neko-archive", "Archive the thread", "Threads", "A thread is open", Thread, Window, Some("ctrl+cmd+a"), "archived restore"),
        c("neko-side", "Ask a side question", "Threads", "A thread is open, also while typing", Thread, Typing, Some("alt+cmd+s"), "side btw quick question copy conversation"),
        c("neko-fork", "Fork the thread from here", "Threads", "A thread is open, also while typing", Thread, Typing, Some("alt+cmd+f"), "branch copy new thread summary"),
        c("neko-comment", "Comment on the selected text", "Threads", "Words are selected in the conversation", Thread, Typing, Some("alt+cmd+c"), "quote selection reply"),
        c("neko-unread", "Mark the thread unread", "Threads", "A thread is open", Thread, Window, Some("shift+cmd+u"), "unread read"),
        c("neko-snooze", "Snooze the thread", "Threads", "A thread is open", Thread, Typing, Some("alt+cmd+z"), "snoozed later tomorrow next week remind"),
        Command { repeat: true, ..c("neko-previous", "Previous thread", "Threads", "Anywhere", Anywhere, Window, Some("cmd+["), "up before") },
        Command { repeat: true, ..c("neko-next", "Next thread", "Threads", "Anywhere", Anywhere, Window, Some("cmd+]"), "down after") },
        Command { repeat: true, ..c("step-up", "Thread before, in the sidebar", "Threads", "Anywhere", Anywhere, Window, Some("alt+cmd+up"), "previous option arrow") },
        Command { repeat: true, ..c("step-down", "Thread after, in the sidebar", "Threads", "Anywhere", Anywhere, Window, Some("alt+cmd+down"), "next option arrow") },
        c("neko-next-unread", "Next unread thread", "Threads", "Anywhere", Anywhere, Typing, Some("alt+shift+cmd+down"), "unread inbox"),
        c("neko-previous-unread", "Previous unread thread", "Threads", "Anywhere", Anywhere, Typing, Some("alt+shift+cmd+up"), "unread inbox"),
        c("neko-next-ask", "Next that needs you", "Threads", "A thread waits for you", Anywhere, Typing, Some("shift+cmd+."), "ask question request pager"),
        // Navigation
        c("neko-home", "Home", "Navigation", "Anywhere", Anywhere, Window, Some("cmd+1"), "new thread start"),
        c("neko-needs", "Needs you", "Navigation", "Anywhere", Anywhere, Window, Some("cmd+2"), "waiting inbox"),
        c("neko-rounds", "Rounds", "Navigation", "Anywhere", Anywhere, Window, Some("cmd+3"), "schedule"),
        c("neko-briefing", "Briefing", "Navigation", "Anywhere", Anywhere, Window, Some("cmd+4"), "away summary"),
        c("neko-usage", "Usage", "Navigation", "Anywhere", Anywhere, Window, Some("cmd+5"), "limits tokens"),
        c("neko-search", "Search", "Navigation", "Anywhere", Anywhere, Window, Some("cmd+k"), "find palette"),
        c("neko-settings", "Settings", "Navigation", "Anywhere", Anywhere, Window, Some("cmd+,"), "preferences"),
        c("settings-find", "Search settings", "Navigation", "Settings is open", Settings, Window, Some("cmd+f"), "find"),
        // Composer
        c("chip-model", "Choose the model", "Composer", "A thread is open", Thread, Window, Some("shift+cmd+m"), "chip"),
        c("chip-effort", "Choose the effort", "Composer", "A thread is open", Thread, Window, Some("shift+cmd+e"), "chip thinking"),
        c("chip-recipe", "Choose the recipe", "Composer", "A thread is open, before its first run, or New thread", Thread, Window, Some("shift+cmd+r"), "chip recipe review plan build"),
        c("chip-access", "Choose the access", "Composer", "A thread is open", Thread, Window, Some("shift+cmd+a"), "chip permissions"),
        c("attach-files", "Attach files or pictures", "Composer", "A thread is open, or New thread; also while typing", Anywhere, Typing, Some("cmd+u"), "upload attachment image screenshot paperclip plus"),
        // Panes
        c("neko-sidebar", "Hide or show the sidebar", "Panes", "Anywhere", Anywhere, Window, Some("ctrl+cmd+s"), "toggle threads"),
        c("neko-pane", "Hide or show the right pane", "Panes", "Anywhere", Anywhere, Window, Some("alt+cmd+b"), "toggle details"),
        c("neko-changes", "Changes", "Panes", "Anywhere", Anywhere, Window, Some("shift+cmd+g"), "diff review"),
        c("changes-2", "Changes, a second key", "Panes", "Anywhere", Anywhere, Window, Some("cmd+d"), "diff review"),
        c("review-expand", "Expand or fold Review", "Panes", "A thread is open", Thread, Window, Some("alt+cmd+return"), "changes diff wide"),
        c("browser-pick", "Point at an element in the Browser tab", "Panes", "A thread is open and the Browser plugin is on; also while typing", Thread, Typing, Some("alt+shift+cmd+p"), "browser pick element select inspect chip selector"),
        // Terminal and dev server (docs/knowledge/terminal.md). Every one holds ⌘, which a terminal never sends to its shell, so all of
        // them work while a terminal tab has the keyboard.
        c("neko-terminal", "Show or hide the terminal", "Terminal", "Anywhere, also inside a terminal", Anywhere, Window, Some("cmd+j"), "shell console"),
        c("neko-dev-start", "Start the dev server", "Terminal", "A thread is open", Thread, Window, Some("alt+cmd+r"), "run server vite npm"),
        c("neko-dev-output", "Show the dev server's output", "Terminal", "A thread is open", Thread, Window, Some("alt+shift+cmd+o"), "logs server"),
        c("neko-dev-browser", "Open the dev server in the browser", "Terminal", "A thread is open", Thread, Window, Some("alt+shift+cmd+w"), "localhost link"),
        // Window
        c("neko-close-window", "Close the window (Neko keeps running)", "Window", "Anywhere", Anywhere, Window, Some("cmd+w"), "quit"),
        c("neko-full-screen", "Enter or exit full screen", "Window", "Anywhere", Anywhere, Menu, Some("ctrl+cmd+f"), ""),
        c("neko-import", "Import from Claude Code", "Window", "Anywhere", Anywhere, Menu, None, "sessions bring in history past resume"),
        c("neko-about", "About Neko", "Window", "Anywhere", Anywhere, Menu, None, "version"),
        c("neko-safe-mode", "Start with or without plugins", "Window", "Anywhere", Anywhere, Menu, None, "safe mode extensions"),
        c("neko-help", "Neko Help", "Window", "Anywhere", Anywhere, Menu, None, "readme"),
        // The Sidebar lab (docs/knowledge/sidebar-lab.md): four sidebar designs on fake data, for choosing one. Opens and closes it.
        c("neko-sidebar-lab", "Sidebar Lab", "Window", "Anywhere", Anywhere, Window, Some("alt+shift+cmd+l"), "design options dev compare fake data"),
    ];
    // ⌃1 … ⌃9 and ⌥⌘1 … ⌥⌘9.
    for n in 1..=9u8 {
        let chord: &'static str = leak(format!("ctrl+{n}"));
        let name: &'static str = leak(format!("Open thread {n} of the sidebar"));
        v.push(c(leak(format!("thread-{n}")), name, "Threads", "Anywhere, even while typing; not in a terminal", Anywhere, Typing, Some(chord), "jump control"));
    }
    for n in 1..=9u8 {
        let chord: &'static str = leak(format!("alt+cmd+{n}"));
        let name: &'static str = leak(format!("Right pane, tab {n}"));
        v.push(c(leak(format!("pane-tab-{n}")), name, "Panes", "A thread is open", Thread, Window, Some(chord), "overview changes kittens"));
    }
    // What is listed and never changed.
    let mut fixed = |id: &'static str, name: &'static str, when: &'static str, ctx: Ctx, key: Option<&'static str>, shown: Option<&'static str>, keywords: &'static str| {
        v.push(Command { shown, ..c(id, name, "Fixed keys", when, ctx, Fixed, key, keywords) });
    };
    fixed("allow-request", "Allow the waiting request once", "A request is waiting", Thread, Some("cmd+return"), None, "permission approve allow return");
    fixed("deny-request", "Deny the waiting request", "A request is waiting", Thread, Some("cmd+backspace"), None, "permission deny no delete");
    fixed("pager-digit", "Pick an answer on the card above the composer", "A card waits and no box has the keyboard", Thread, None, Some("1 2 3 …"), "ask question answer option digit number");
    fixed("undo-toast", "Take back what the newest toast offers", "A toast offers Undo", Anywhere, Some("cmd+z"), None, "undo");
    fixed("escape", "Close, go back or give focus back (on a request's own card: deny it)", "Anywhere", Anywhere, Some("escape"), None, "back deny");
    fixed("composer-send", "Send", "Composer focused", Composer, Some("return"), None, "enter");
    fixed("composer-paste-attach", "Paste a picture or files from the clipboard as attachments (text pastes as ever)", "Composer focused", Composer, Some("cmd+v"), None, "paste screenshot image attachment");
    fixed("composer-menu", "Pick from the @ or / menu: move, pick, close (Escape keeps the words)", "A menu is open over the box and has a row", Composer, None, Some("↑ ↓ ↩ ⇥ Esc"), "mention slash command skill file thread menu");
    fixed("composer-newline", "New line", "Composer focused", Composer, Some("shift+return"), None, "enter");
    fixed("composer-stop", "Stop the run, from an empty composer", "Composer focused", Composer, Some("escape"), None, "escape");
    fixed("composer-recall", "The last message, or the newest queued one", "Composer empty", Composer, Some("up"), None, "recall edit");
    fixed("composer-send-now", "Send (while Claude works it does the job set under Send keys)", "Composer focused", Composer, Some("cmd+return"), None, "command return");
    fixed("composer-interrupt", "Interrupt and send", "A run is working", Composer, Some("shift+cmd+return"), None, "interrupt shift command return");
    fixed("home-background", "Start a new thread without opening it", "New thread screen", Home, Some("alt+cmd+return"), None, "background option command return");
    fixed("needs-open", "Open a Needs you item (never answers it)", "Needs you is open", Needs, Some("return"), None, "needs you return");
    fixed("needs-allow", "Allow the Needs you request that has the keyboard, once", "Needs you is open", Needs, Some("cmd+return"), None, "needs you approve allow");
    fixed("briefing-read", "Mark the Briefing read", "Briefing is open", Briefing, Some("cmd+return"), None, "briefing");
    fixed("row-menu", "With a thread's menu open: pin, settle, unread, archive, snooze", "A thread's menu is open", Anywhere, None, Some("P S U A Z"), "menu letters row");
    v
}

/// Every command, in the order the page lists them within a group.
pub fn commands() -> &'static [Command] {
    static TABLE: OnceLock<Vec<Command>> = OnceLock::new();
    TABLE.get_or_init(build)
}

pub fn find(id: &str) -> Option<&'static Command> {
    commands().iter().find(|c| c.id == id)
}

/// The chords the system or the menu bar's own items keep: never given to a command. Each says whose it is.
pub fn reserved(chord: &str) -> Option<String> {
    let want: Chord = chord.parse().ok()?;
    let same = |other: &str| other.parse::<Chord>().is_ok_and(|o| o.same_keys(&want, KeyPlatform::Mac));
    for (menu, title, key) in crate::menu::NATIVE.iter() {
        if let Some(k) = key
            && same(k)
        {
            return Some(format!("{menu} ▸ {title}"));
        }
    }
    for (key, whose) in SYSTEM {
        if same(key) {
            return Some((*whose).to_owned());
        }
    }
    None
}

/// What macOS keeps for itself.
const SYSTEM: [(&str, &str); 10] = [
    ("cmd+tab", "Switch application (macOS)"),
    ("shift+cmd+tab", "Switch application (macOS)"),
    ("cmd+space", "Spotlight (macOS)"),
    ("cmd+`", "Switch windows (macOS)"),
    ("shift+cmd+3", "Screenshot (macOS)"),
    ("shift+cmd+4", "Screenshot (macOS)"),
    ("shift+cmd+5", "Screenshot (macOS)"),
    ("alt+cmd+escape", "Force Quit (macOS)"),
    ("ctrl+cmd+q", "Lock Screen (macOS)"),
    ("cmd+h", "Hide Neko (macOS)"),
];

/// The roles of the three keys that send while the agent works, in the order Return, ⌥Return, ⌘Return.
pub type SendKeys = [SendMode; 3];

/// Today's roles: Return steers, ⌥Return queues, ⌘Return steers.
pub const SEND_DEFAULT: SendKeys = [SendMode::Steer, SendMode::Queue, SendMode::Steer];

/// What a role is called on a button or a menu: the one set of words every page and hint uses.
pub fn role_name(m: SendMode) -> &'static str {
    match m {
        SendMode::Steer => "Steer",
        SendMode::Queue => "Queue",
        SendMode::Interrupt => "Interrupt",
    }
}

/// What a key with that role does, as a verb ("Return steers").
pub fn role_verb(m: SendMode) -> &'static str {
    match m {
        SendMode::Steer => "steers",
        SendMode::Queue => "queues",
        SendMode::Interrupt => "interrupts",
    }
}

/// The roles in the order of the page's segmented controls.
pub const ROLE_ORDER: [SendMode; 3] = [SendMode::Steer, SendMode::Queue, SendMode::Interrupt];

/// What each role means, in one line. Shown under the Shortcuts page's controls.
pub const ROLES_MEANING: &str = "Steer goes into the turn that is running. Queue waits for it to end. Interrupt stops it and sends at once.";

/// What the three keys do with nothing running: the same on every page.
pub const SEND_AT_REST: &str = "With nothing running, Return and ⌘Return send and ⇧Return is a new line.";

/// The names of those three keys.
pub const SEND_SLOTS: [&str; 3] = ["Return", "⌥Return", "⌘Return"];

/// What the person changed: a map from a command id to its chord ("" is "None"), and the roles of the send keys when they were
/// changed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Keymap {
    #[serde(default)]
    keys: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    send: Option<SendKeys>,
    /// Counts the changes, so the menu bar knows to be rebuilt.
    #[serde(skip)]
    pub rev: u32,
}

impl Keymap {
    /// What was read from the prefs, without anything that is no longer a command, a fixed one, or a chord.
    pub fn sanitized(mut self) -> Keymap {
        self.keys.retain(|id, chord| find(id).is_some_and(|c| !c.fixed()) && (chord.is_empty() || chord.parse::<Chord>().is_ok()));
        self
    }

    /// The chord a command has now.
    pub fn chord(&self, id: &str) -> Option<String> {
        match self.keys.get(id) {
            Some(c) if c.is_empty() => None,
            Some(c) => Some(c.clone()),
            None => find(id).and_then(|c| c.default).map(str::to_owned),
        }
    }

    /// The chord as the person reads it ("⇧ ⌘ G"), or None.
    pub fn label(&self, id: &str) -> Option<String> {
        self.chord(id).map(|c| glyphs(&c))
    }

    pub fn changed(&self, id: &str) -> bool {
        self.keys.contains_key(id)
    }

    /// Any key or send role changed.
    pub fn any_changed(&self) -> bool {
        !self.keys.is_empty() || self.send.is_some()
    }

    /// Gives a command a chord (None: no key). A chord equal to the default is no change at all.
    pub fn set(&mut self, id: &str, chord: Option<String>) {
        let Some(cmd) = find(id).filter(|c| !c.fixed()) else { return };
        match (&chord, cmd.default) {
            (Some(c), Some(d)) if same(c, d) => {
                self.keys.remove(id);
            }
            (None, None) => {
                self.keys.remove(id);
            }
            _ => {
                self.keys.insert(id.to_owned(), chord.unwrap_or_default());
            }
        }
        self.rev += 1;
    }

    pub fn reset(&mut self, id: &str) {
        if self.keys.remove(id).is_some() {
            self.rev += 1;
        }
    }

    pub fn reset_all(&mut self) {
        self.keys.clear();
        self.send = None;
        self.rev += 1;
    }

    /// The send keys' roles: the person's, else what Settings' old choice said (`queue_first`).
    pub fn send(&self, queue_first: bool) -> SendKeys {
        self.send.unwrap_or(if queue_first { [SendMode::Queue, SendMode::Steer, SendMode::Steer] } else { SEND_DEFAULT })
    }

    pub fn send_changed(&self) -> bool {
        self.send.is_some()
    }

    pub fn set_send(&mut self, queue_first: bool, slot: usize, role: SendMode) {
        let mut roles = self.send(queue_first);
        roles[slot.min(2)] = role;
        self.send = (roles != SEND_DEFAULT).then_some(roles);
        self.rev += 1;
    }

    pub fn reset_send(&mut self) {
        self.send = None;
        self.rev += 1;
    }

    /// The commands the key event is, at this moment's key (the table's order). More than one only where their contexts differ.
    pub fn matching(&self, ev: &KeyEvent, tx: &Tx) -> Vec<&'static Command> {
        let all: Vec<(&'static Command, String)> = commands()
            .iter()
            .filter(|cmd| !cmd.fixed())
            .filter_map(|cmd| self.chord(cmd.id).map(|c| (cmd, c)))
            .filter(|(_, c)| c.parse::<Chord>().is_ok_and(|c| c.matches_tx(ev, tx)))
            .collect();
        // Rune lets a chord on punctuation (⌘.) match with the Shift that types it too (⇧⌘.): when Shift is held, the chord that names
        // Shift is the one meant.
        let exact: Vec<&'static Command> = all.iter().filter(|(_, c)| c.split('+').any(|p| p == "shift") == ev.mods.shift).map(|(cmd, _)| *cmd).collect();
        if exact.is_empty() { all.into_iter().map(|(cmd, _)| cmd).collect() } else { exact }
    }

    /// The other commands that have `chord` where `ctx` applies, fixed ones too.
    pub fn taken_by(&self, id: &str, chord: &str, ctx: Ctx) -> Vec<&'static Command> {
        commands()
            .iter()
            .filter(|o| o.id != id && o.ctx.overlaps(ctx))
            .filter(|o| {
                let theirs = if o.fixed() { o.default.map(str::to_owned) } else { self.chord(o.id) };
                theirs.is_some_and(|t| same(&t, chord))
            })
            .collect()
    }
}

/// Whether two chords are the same keys.
pub fn same(a: &str, b: &str) -> bool {
    match (a.parse::<Chord>(), b.parse::<Chord>()) {
        (Ok(a), Ok(b)) => a.same_keys(&b, KeyPlatform::Mac),
        _ => a == b,
    }
}

/// The key as a cap reads: a named key as its glyph or word, a letter in capitals.
fn key_label(key: &str) -> String {
    match key {
        "return" | "enter" => "↩".into(),
        "backspace" => "Delete".into(),
        "delete" => "Del".into(),
        "escape" => "Esc".into(),
        "tab" => "Tab".into(),
        "space" => "Space".into(),
        "up" => "↑".into(),
        "down" => "↓".into(),
        "left" => "←".into(),
        "right" => "→".into(),
        "pageup" => "Page Up".into(),
        "pagedown" => "Page Down".into(),
        "home" => "Home".into(),
        "end" => "End".into(),
        k => k.to_uppercase(),
    }
}

/// A chord as the keys are drawn for people: "shift+cmd+g" is "⇧ ⌘ G" (control, option, shift, command, then the key).
pub fn glyphs(chord: &str) -> String {
    let parts: Vec<&str> = chord.split('+').collect();
    let mut out: Vec<String> = Vec::new();
    for (name, mark) in [("ctrl", "⌃"), ("alt", "⌥"), ("shift", "⇧"), ("cmd", "⌘")] {
        if parts.contains(&name) {
            out.push(mark.to_owned());
        }
    }
    // A chord on the plus key ends in an empty part.
    let key = if chord.ends_with('+') { "+" } else { parts.last().copied().unwrap_or_default() };
    out.push(key_label(key));
    out.join(" ")
}

/// What a chord is called aloud: "Shift Command G".
pub fn spoken(chord: &str) -> String {
    crate::ui::kbd::spoken(&glyphs(chord))
}

/// The chord a key event is, in the table's form, for recording one. None for a key that has no name (a bare modifier).
pub fn chord_of(ev: &KeyEvent, tx: &Tx) -> Option<String> {
    let name = |c: char| -> Option<String> {
        Some(match c {
            ' ' => "space".to_owned(),
            '+' => "plus".to_owned(),
            c if c.is_control() => return None,
            c => c.to_lowercase().to_string(),
        })
    };
    // The key's own character, whatever Option makes it type (⌥Z types "Ω").
    let base = tx.key_base();
    let key = match &ev.key {
        Key::Enter => "return".to_owned(),
        Key::Backspace => "backspace".to_owned(),
        Key::Delete => "delete".to_owned(),
        Key::Escape => "escape".to_owned(),
        Key::Tab => "tab".to_owned(),
        Key::Left => "left".to_owned(),
        Key::Right => "right".to_owned(),
        Key::Up => "up".to_owned(),
        Key::Down => "down".to_owned(),
        Key::Home => "home".to_owned(),
        Key::End => "end".to_owned(),
        Key::PageUp => "pageup".to_owned(),
        Key::PageDown => "pagedown".to_owned(),
        Key::Function(n) => format!("f{n}"),
        Key::Command(ch) => name(base.unwrap_or(*ch))?,
        Key::Text(t) => {
            let mut cs = t.chars();
            let ch = cs.next()?;
            if cs.next().is_some() {
                return None;
            }
            name(base.unwrap_or(ch))?
        }
        _ => return None,
    };
    let m = ev.mods;
    let mut parts: Vec<&str> = Vec::new();
    if m.ctrl {
        parts.push("ctrl");
    }
    if m.alt {
        parts.push("alt");
    }
    if m.shift {
        parts.push("shift");
    }
    if m.cmd {
        parts.push("cmd");
    }
    parts.push(&key);
    let chord = parts.join("+");
    chord.parse::<Chord>().is_ok().then_some(chord)
}

/// What the Shortcuts page is doing besides showing.
#[derive(Clone, Debug, Default)]
pub struct Ui {
    /// The command that waits for the next chord pressed.
    pub recording: Option<String>,
    /// A chord another command has too: Replace or Cancel.
    pub clash: Option<Clash>,
    /// Why the last chord was not taken, under its row.
    pub note: Option<(String, String)>,
    /// The page's filter.
    pub filter: TextEdit,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Clash {
    pub id: String,
    pub chord: String,
    pub with: Vec<(String, String)>,
}

impl App {
    /// The send keys' roles now.
    pub fn send_keys(&self) -> SendKeys {
        self.keymap.send(self.queue_first())
    }

    /// Writes the changes where they are kept (the real window only).
    fn keys_changed(&mut self) {
        if self.persist {
            let map = self.keymap.clone();
            let _ = std::thread::Builder::new().name("neko-prefs".into()).spawn(move || {
                let _ = rune::prefs::Prefs::open(crate::PREFS_ID).set(KEY, &map);
            });
        }
    }

    /// Edit on a row: the next chord pressed is its new key.
    pub fn start_recording(&mut self, id: &str) {
        if find(id).is_some_and(|c| !c.fixed()) {
            self.keys_ui.recording = Some(id.to_owned());
            self.keys_ui.clash = None;
            self.keys_ui.note = None;
        }
    }

    pub fn stop_recording(&mut self) {
        self.keys_ui.recording = None;
        self.keys_ui.clash = None;
        self.keys_ui.note = None;
    }

    /// A command's key, from the person: None clears it.
    pub fn set_key(&mut self, id: &str, chord: Option<String>) {
        self.keymap.set(id, chord);
        self.stop_recording();
        self.keys_changed();
    }

    pub fn reset_key(&mut self, id: &str) {
        self.keymap.reset(id);
        self.stop_recording();
        self.keys_changed();
    }

    pub fn reset_all_keys(&mut self) {
        self.keymap.reset_all();
        self.stop_recording();
        self.keys_changed();
    }

    pub fn set_send_role(&mut self, slot: usize, role: SendMode) {
        let q = self.queue_first();
        self.keymap.set_send(q, slot, role);
        self.keys_changed();
    }

    pub fn reset_send_roles(&mut self) {
        self.keymap.reset_send();
        self.keys_changed();
    }

    /// Replace: the chord goes to the command and the ones that had it are left with no key.
    pub fn replace_clash(&mut self) {
        let Some(clash) = self.keys_ui.clash.take() else { return };
        for (other, _) in &clash.with {
            self.keymap.set(other, None);
        }
        self.set_key(&clash.id, Some(clash.chord));
    }

    /// A chord was pressed for `id`: take it, or say why not.
    pub fn bind_chord(&mut self, id: &str, chord: String) {
        let Some(cmd) = find(id) else { return };
        if self.keymap.chord(id).is_some_and(|now| same(&now, &chord)) {
            self.stop_recording();
            return;
        }
        let shown = glyphs(&chord).replace(' ', "");
        if let Some(whose) = reserved(&chord) {
            self.keys_ui.note = Some((id.to_owned(), format!("{shown} is kept for {whose}. Press another key.")));
            return;
        }
        let taken = self.keymap.taken_by(id, &chord, cmd.ctx);
        if let Some(fixed) = taken.iter().find(|o| o.fixed()) {
            self.keys_ui.note = Some((id.to_owned(), format!("{shown} is {} and cannot be changed. Press another key.", crate::turn::lower_first(fixed.name))));
            return;
        }
        if !taken.is_empty() {
            self.keys_ui.recording = None;
            self.keys_ui.note = None;
            self.keys_ui.clash = Some(Clash { id: id.to_owned(), chord, with: taken.iter().map(|o| (o.id.to_owned(), o.name.to_owned())).collect() });
            return;
        }
        self.set_key(id, Some(chord));
    }

    /// While a row waits for its key: every key goes to it. Escape cancels, Backspace clears, a chord is taken or refused.
    pub fn record_key(&mut self, ev: &KeyEvent, tx: &Tx) -> bool {
        let Some(id) = self.keys_ui.recording.clone() else { return false };
        let m = ev.mods;
        let plain = !(m.cmd || m.ctrl || m.alt || m.shift);
        if ev.key == Key::Escape && plain {
            self.stop_recording();
            return true;
        }
        if ev.key == Key::Backspace && plain {
            self.set_key(&id, None);
            return true;
        }
        let Some(chord) = chord_of(ev, tx) else { return true };
        // Without ⌘ or ⌃ a key would be taken from typing (⌥ and ⇧ type characters).
        if !(m.cmd || m.ctrl) && !matches!(ev.key, Key::Function(_)) {
            self.keys_ui.note = Some((id, "Hold ⌘ or ⌃ too, or typing would lose that key. Press another key.".to_owned()));
            return true;
        }
        self.bind_chord(&id, chord);
        true
    }
}

/// Runs a command by its id. False: it does not apply now, so the key goes on to whatever else wants it.
pub fn run(id: &str, s: &mut App, tx: &mut Tx) -> bool {
    use crate::chips::Chip;
    let thread = s.thread_in_view().is_some();
    let step = |s: &mut App, tx: &mut Tx, by: i32| {
        if s.step_thread(by) {
            tx.instant();
        }
        true
    };
    match id {
        "browser-pick" => {
            if !s.browser_pick_start() {
                return false;
            }
            tx.instant();
            true
        }
        "attach-files" => {
            if !s.attach_ready() {
                return false;
            }
            s.attach_pick();
            true
        }
        "settings-find" => {
            if !s.settings_open {
                return false;
            }
            tx.focus("settings-search", true);
            true
        }
        "chip-model" | "chip-effort" | "chip-access" | "chip-recipe" => {
            let chip = match id {
                "chip-model" => Chip::Model,
                "chip-effort" => Chip::Effort,
                "chip-recipe" => Chip::Recipe,
                _ => Chip::Access,
            };
            if s.open_chip(chip) {
                tx.instant();
                return true;
            }
            false
        }
        "review-expand" => {
            if s.toggle_review_expanded() {
                tx.instant();
                return true;
            }
            false
        }
        "changes-2" => {
            s.open_changes(None);
            tx.instant();
            true
        }
        "step-up" => step(s, tx, -1),
        "step-down" => step(s, tx, 1),
        "neko-previous" => step(s, tx, -1),
        "neko-next" => step(s, tx, 1),
        // The side question's panel, the fork menu and the comment (docs/knowledge/side-and-fork.md): each applies only where it can.
        "neko-side" => {
            if !thread || !s.side_open(None) {
                return false;
            }
            tx.instant();
            true
        }
        "neko-fork" => {
            if !thread || !s.fork_menu_here() {
                return false;
            }
            tx.instant();
            true
        }
        "neko-comment" => {
            if !thread || !s.comment_selection() {
                return false;
            }
            tx.focus("reply-input", true);
            true
        }
        "neko-pin" | "neko-settle" | "neko-archive" | "neko-unread" | "neko-snooze" => {
            if !thread {
                return false;
            }
            crate::menu::action(id)(s, tx);
            true
        }
        _ if id.starts_with("thread-") || id.starts_with("pane-tab-") => {
            let n: usize = id.rsplit('-').next().and_then(|n| n.parse().ok()).unwrap_or(0);
            if n == 0 {
                return false;
            }
            if id.starts_with("thread-") {
                if s.open_nth_thread(n - 1) {
                    tx.instant();
                }
            } else {
                s.select_tab_shown(n - 1);
                tx.instant();
            }
            true
        }
        _ => {
            crate::menu::action(id)(s, tx);
            true
        }
    }
}

/// The table's keys for one kind of dispatch: the first command (in the table's order) that is the key and applies now.
pub fn dispatch(s: &mut App, ev: &KeyEvent, tx: &mut Tx, via: Via) -> bool {
    let found: Vec<&'static Command> = s.keymap.matching(ev, tx).into_iter().filter(|c| c.via == via).collect();
    for cmd in found {
        // A terminal tab with the keyboard gets every key a shell can use: ⌃ and ⌥ chords with no ⌘ (⌃1 … ⌃9 by default) are the
        // shell's there. A chord with ⌘ is never sent to a shell, so it stays the app's.
        if s.term.focused && !s.keymap.chord(cmd.id).is_some_and(|c| c.split('+').any(|p| p == "cmd")) {
            continue;
        }
        if tx.key_repeat() && !cmd.repeat {
            return true;
        }
        if run(cmd.id, s, tx) {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_default_parses_and_ids_are_unique() {
        let mut ids: Vec<&str> = commands().iter().map(|c| c.id).collect();
        let n = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), n, "ids are unique");
        for cmd in commands() {
            if let Some(d) = cmd.default {
                assert!(d.parse::<Chord>().is_ok(), "{} has a default that parses: {d}", cmd.id);
            }
            assert!(GROUPS.contains(&cmd.group), "{} is in a known group", cmd.id);
        }
    }

    #[test]
    fn no_two_commands_share_a_default_where_they_can_both_apply() {
        let all = commands();
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                let (Some(x), Some(y)) = (a.default, b.default) else { continue };
                // Fixed keys share by where the keyboard is (⌘↩ answers a request, sends, or marks the Briefing read).
                if same(x, y) && a.ctx.overlaps(b.ctx) && !(a.fixed() && b.fixed()) {
                    panic!("{} and {} both take {x} where both apply", a.id, b.id);
                }
            }
        }
    }

    #[test]
    fn no_default_takes_a_key_that_is_reserved() {
        for cmd in commands().iter().filter(|c| !c.fixed()) {
            if let Some(d) = cmd.default {
                assert_eq!(reserved(d), None, "{} takes a reserved key", cmd.id);
            }
        }
    }

    #[test]
    fn the_next_ask_chord_matches_shift_command_period() {
        let c: Chord = "shift+cmd+.".parse().unwrap();
        let ev = KeyEvent { key: Key::Command('.'), mods: rune::Mods { cmd: true, shift: true, ..Default::default() } };
        assert!(c.matches(&ev), "{c:?}");
    }

    #[test]
    fn chords_are_drawn_as_keys_are() {
        assert_eq!(glyphs("shift+cmd+g"), "⇧ ⌘ G");
        assert_eq!(glyphs("alt+shift+cmd+down"), "⌥ ⇧ ⌘ ↓");
        assert_eq!(glyphs("ctrl+cmd+s"), "⌃ ⌘ S");
        assert_eq!(glyphs("alt+cmd+return"), "⌥ ⌘ ↩");
        assert_eq!(glyphs("cmd+,"), "⌘ ,");
        assert_eq!(glyphs("cmd+backspace"), "⌘ Delete");
    }

    #[test]
    fn a_change_is_remembered_and_going_back_to_the_default_is_no_change() {
        let mut k = Keymap::default();
        assert_eq!(k.chord("neko-next-unread").as_deref(), Some("alt+shift+cmd+down"));
        k.set("neko-next-unread", Some("ctrl+cmd+j".into()));
        assert_eq!(k.chord("neko-next-unread").as_deref(), Some("ctrl+cmd+j"));
        assert!(k.changed("neko-next-unread") && k.any_changed());
        k.set("neko-next-unread", Some("alt+shift+cmd+down".into()));
        assert!(!k.changed("neko-next-unread"), "the default again is no change");
        k.set("neko-pin", None);
        assert_eq!(k.chord("neko-pin"), None);
        assert!(k.changed("neko-pin"));
        k.reset("neko-pin");
        assert_eq!(k.chord("neko-pin").as_deref(), Some("shift+cmd+p"));
        k.set("neko-pin", None);
        k.set_send(false, 0, SendMode::Queue);
        k.reset_all();
        assert!(!k.any_changed());
    }

    #[test]
    fn what_was_kept_is_read_back_and_what_is_no_longer_a_command_is_dropped() {
        let mut k = Keymap::default();
        k.set("neko-pin", Some("ctrl+cmd+p".into()));
        k.set("neko-settle", None);
        k.set_send(false, 0, SendMode::Queue);
        let json = serde_json::to_string(&k).unwrap();
        let back: Keymap = serde_json::from_str(&json).unwrap();
        assert_eq!(back.chord("neko-pin").as_deref(), Some("ctrl+cmd+p"));
        assert_eq!(back.chord("neko-settle"), None);
        assert_eq!(back.send(false), [SendMode::Queue, SendMode::Queue, SendMode::Steer]);
        let odd: Keymap = serde_json::from_str(r#"{"keys":{"gone":"cmd+j","neko-pin":"not a chord","allow-request":"cmd+j","neko-stop":"ctrl+cmd+j"}}"#).unwrap();
        let odd = odd.sanitized();
        assert_eq!(odd.chord("neko-pin").as_deref(), Some("shift+cmd+p"), "a broken chord is dropped");
        assert_eq!(odd.chord("neko-stop").as_deref(), Some("ctrl+cmd+j"));
        assert!(!odd.changed("gone") && !odd.changed("allow-request"));
    }

    #[test]
    fn the_system_s_keys_cannot_be_taken_and_neither_can_neko_s_native_menus() {
        assert!(reserved("cmd+q").is_some_and(|w| w.contains("Quit")));
        assert!(reserved("cmd+h").is_some());
        assert!(reserved("cmd+tab").is_some());
        assert!(reserved("cmd+space").is_some());
        assert!(reserved("cmd+c").is_some());
        assert_eq!(reserved("ctrl+cmd+j"), None);
    }

    #[test]
    fn the_roles_of_the_send_keys_start_as_they_were_and_follow_the_old_choice() {
        let k = Keymap::default();
        assert_eq!(k.send(false), SEND_DEFAULT);
        assert_eq!(k.send(true), [SendMode::Queue, SendMode::Steer, SendMode::Steer]);
        let mut k = Keymap::default();
        k.set_send(false, 2, SendMode::Interrupt);
        assert_eq!(k.send(false), [SendMode::Steer, SendMode::Queue, SendMode::Interrupt]);
        k.set_send(false, 2, SendMode::Steer);
        assert!(!k.send_changed(), "back to the default is no change");
    }

    #[test]
    fn a_chord_two_commands_have_clashes_only_where_both_apply() {
        let k = Keymap::default();
        // ⌘N is New thread, anywhere.
        let t = k.taken_by("neko-pin", "cmd+n", Ctx::Thread);
        assert_eq!(t.iter().map(|c| c.id).collect::<Vec<_>>(), ["neko-new-task"]);
        // ⌥⌘↩ is two commands that never meet: Review's (in a thread) and the New thread screen's.
        let t = k.taken_by("neko-pin", "alt+cmd+return", Ctx::Thread);
        assert_eq!(t.iter().map(|c| c.id).collect::<Vec<_>>(), ["review-expand"]);
        let t = k.taken_by("neko-settings", "cmd+return", Ctx::Anywhere);
        assert!(t.iter().any(|c| c.fixed()), "⌘↩ is taken by fixed keys");
    }
}
