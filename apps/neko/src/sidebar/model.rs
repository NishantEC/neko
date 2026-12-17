//! The sidebar's view model: what [`super::draw`] draws, the same for the real app ([`super::real`]) and the Sidebar lab
//! (`crate::sidebar_lab`). Both map their data onto [`Side`]; a press names an [`Act`], and the source says who does it.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;

use rune::El;

/// The places the rail selects (and Threads, Home's own "All ›" page).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Hash)]
pub enum Place {
    #[default]
    Home,
    Threads,
    NeedsYou,
    Cats,
    Rounds,
    Briefing,
    Usage,
    Help,
    Settings,
}

impl Place {
    pub fn id(self) -> &'static str {
        match self {
            Place::Home => "home",
            Place::Threads => "threads",
            Place::NeedsYou => "needs-you",
            Place::Cats => "cats",
            Place::Rounds => "rounds",
            Place::Briefing => "briefing",
            Place::Usage => "usage",
            Place::Help => "help",
            Place::Settings => "settings",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Place::Home => "Home",
            Place::Threads => "Threads",
            Place::NeedsYou => "Inbox",
            Place::Cats => "Cats",
            Place::Rounds => "Schedules",
            Place::Briefing => "Catch up",
            Place::Usage => "Usage",
            Place::Help => "Help",
            Place::Settings => "Settings",
        }
    }

    /// Whether the place shows the panel beside the rail: Home (and its Threads page) and Cats. Needs you, Rounds, Briefing, Usage,
    /// Help and Settings open a page (or, Help, do one thing) and hide it: the rail, the hairline, then the main area, which takes the
    /// panel's width. The one place this is decided: the drawing, the window's widths and the presses all ask it.
    pub fn has_panel(self) -> bool {
        matches!(self, Place::Home | Place::Threads | Place::Cats)
    }

    /// The rail's tile that is lit for this place (Threads is a page of Home).
    pub fn tile(self) -> Place {
        if self == Place::Threads { Place::Home } else { self }
    }
}

/// A thread's state, as the sidebar draws it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThreadState {
    /// A run is going (the turning ring).
    Working,
    /// A request or question waits for the person (amber).
    NeedsYou,
    /// The last run failed (red).
    Failed,
    /// Its last run finished.
    Done,
    /// Nothing to say in a word (not started, stopped, waiting, or long done): its line says it.
    Idle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrState {
    Open,
    Draft,
    Merged,
    Closed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pr {
    pub number: u32,
    pub state: PrState,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Project {
    pub id: String,
    pub name: String,
    /// Index into [`HUES`].
    pub hue: usize,
    /// Whether its name opens a Project page (No project and a removed project have none).
    pub page: bool,
    /// Whether it has a card on Home (No project has one only while it has threads open; its snoozed, settled and archived threads
    /// are still in the quiet line).
    pub card: bool,
    /// What is wrong with it, said on its card: its folder is not found (with Locate… and Remove), or it was removed.
    pub trouble: Option<Trouble>,
}

/// What a project's card says is wrong with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// "Folder not found", with Locate… and Remove.
    Missing,
    /// "Earlier, removed project": it still has threads.
    Removed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Thread {
    pub id: String,
    /// Index into [`Data::projects`].
    pub project: usize,
    pub title: String,
    pub state: ThreadState,
    pub unread: bool,
    /// When it comes back, while it is snoozed.
    pub snoozed: Option<String>,
    pub settled: bool,
    /// Archived: listed only while Search's "Show archived threads" is on, in Home's quiet line.
    pub archived: bool,
    pub pinned: bool,
    /// Its kittens (0 = none).
    pub kittens: u8,
    pub pr: Option<Pr>,
    /// Seconds since its last activity: the lists' order (newest first).
    pub idle_s: u64,
    /// The same, as few characters ("now", "4m", "3h", "Mon").
    pub age: String,
    /// Index into [`Data::cats`] when the thread is in that cat's clowder.
    pub cat: Option<usize>,
    /// What it needs, why it failed, or the agent's last line.
    pub line: String,
    /// The branch it works on ("neko/x7k2m9qa"), when the window knows it: the row's third line, as T3 Code's.
    pub branch: Option<String>,
    /// The runtime of its newest run ("claude", "codex", "gemini"): its provider's mark at the row's right.
    pub provider: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cat {
    pub id: String,
    pub name: String,
    /// A face id for `crate::faces`.
    pub face: String,
    pub purpose: String,
    /// Needs you over Failed over Working; Idle is napping.
    pub state: ThreadState,
    /// What it is doing, after its state word: what it needs, why it stopped, the thread it works on, or its purpose.
    pub doing: String,
    /// Seconds since it last did anything (`u64::MAX`: never).
    pub idle_s: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Data {
    pub projects: Vec<Project>,
    pub threads: Vec<Thread>,
    pub cats: Vec<Cat>,
}

impl Data {
    /// The threads of project `p` (all of them: snoozed and settled too).
    pub fn threads_in(&self, p: usize) -> impl Iterator<Item = &Thread> {
        self.threads.iter().filter(move |t| t.project == p)
    }

    /// The threads of cat `c`'s clowder.
    pub fn clowder(&self, c: usize) -> impl Iterator<Item = &Thread> {
        self.threads.iter().filter(move |t| t.cat == Some(c))
    }

    /// Whether a thread is in the lists (not snoozed, not settled).
    pub fn active(t: &Thread) -> bool {
        t.snoozed.is_none() && !t.settled && !t.archived
    }
}

/// Who acts on a press.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The real app: presses open threads, pages and the daemon's work.
    Real,
    /// The Sidebar lab: presses change only the lab.
    Lab,
}

/// What a press asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// A rail tile (or All ›, or the Threads page's back chevron).
    Go(Place),
    Search,
    NewThread,
    NewCat,
    AddProject,
    /// Open a thread.
    Thread(String),
    /// Open a cat's page.
    Cat(String),
    /// Open a project's page.
    Project(String),
    /// Fold or open what a fold key names ([`project_key`], [`more_key`], [`clowder_key`], [`REST_KEY`], [`ALL_KEY`]).
    Fold(String),
    /// A right-click on a thread's row: its menu.
    ThreadMenu(String),
    /// A right-click on a project's card: its menu.
    ProjectMenu(String),
    /// A missing project's Locate…: choose where its folder is now.
    Locate(String),
    /// A missing project's Remove.
    RemoveProject(String),
}

/// The fold keys.
pub fn project_key(id: &str) -> String {
    format!("project:{id}")
}
pub fn more_key(id: &str) -> String {
    format!("more:{id}")
}
pub fn clowder_key(id: &str) -> String {
    format!("clowder:{id}")
}
pub const REST_KEY: &str = "rest";
pub const ALL_KEY: &str = "all-threads";

/// The menus only the real app has (a thread's, a project's): built when open, anchored in the row that asked.
pub trait Menus {
    /// The anchor of a thread's open menu, its surface pushed to `layer`; None when its menu is not open.
    fn thread_menu(&self, id: &str, layer: &mut Vec<El>) -> Option<El>;
    /// The same for a project's menu.
    fn project_menu(&self, id: &str, layer: &mut Vec<El>) -> Option<El>;
}

/// Everything the sidebar draws.
pub struct Side<'a> {
    pub src: Source,
    /// The place the panel shows (Home, Threads or Cats).
    pub place: Place,
    /// The rail's lit tile: the page open in the main area, else the panel's place. The panel shows only when it has one
    /// ([`Side::has_panel`]).
    pub lit: Place,
    pub data: &'a Data,
    /// The open row: a thread's id, or `cat:<id>`.
    pub selected: Option<String>,
    /// The thread whose menu is open: like the open one, it keeps a row in its card.
    pub menu_thread: Option<String>,
    /// "Fold all" (Some(true)) or "Open all" (Some(false)), the lab's; None: each fold at rest.
    pub fold_all: Option<bool>,
    /// Folds flipped from how they rest.
    pub flipped: &'a HashSet<String>,
    /// The count on the rail's Needs you.
    pub waiting: usize,
    /// The threads are on their way from the daemon.
    pub loading: bool,
    /// A quiet line at the card's foot (the daemon is not there).
    pub foot: Option<String>,
    /// The usage meter at the card's foot: a limit past half used, or reported close (`usage.md`, "The meter"). None at rest.
    pub meter: Option<crate::usage::Meter>,
    pub menus: Option<&'a dyn Menus>,
    /// A thread's menu is anchored once, in the first row that shows it.
    pub menu_placed: Cell<bool>,
    /// What floats over the window (an open menu's surface), for the window's layer.
    pub layer: RefCell<Vec<El>>,
}

impl Side<'_> {
    /// Whether the panel shows: the place in view has one ([`Place::has_panel`]).
    pub fn has_panel(&self) -> bool {
        self.lit.has_panel()
    }

    pub fn is_selected(&self, id: &str) -> bool {
        self.selected.as_deref() == Some(id)
    }

    /// Whether the fold `key` is shut. `folded_at_rest`: how it starts (a napping cat's clowder starts shut).
    pub fn is_folded(&self, key: &str, folded_at_rest: bool) -> bool {
        self.fold_all.unwrap_or(folded_at_rest) != self.flipped.contains(key)
    }

    /// Whether `key` is flipped open (Show more, the rest, every thread).
    pub fn is_open(&self, key: &str) -> bool {
        self.flipped.contains(key)
    }
}

/// The projects' identity tints, light and dark: a tinted folder where a project needs one, taken toward the ink until they read on
/// the surface by [`hue`].
pub const HUES: [(&str, &str); 8] = [
    ("#2f7f86", "#5fb8be"), // teal
    ("#3b6fd4", "#7aa2f0"), // blue
    ("#7a55c7", "#a98bea"), // violet
    ("#c2486e", "#ec86a6"), // rose
    ("#b7791f", "#e2ad55"), // amber
    ("#3f8a4f", "#77c288"), // green
    ("#5d6b7a", "#9aa8b6"), // slate
    ("#c4612d", "#ee9566"), // orange
];

/// A project's tint on `under`, taken toward the ink until it reads (3:1).
pub fn hue(t: &crate::ui::base::Theme, hue: usize, under: rune::Color) -> rune::Color {
    let (light, dark) = HUES[hue % HUES.len()];
    let c = rune_ui_style::hex(if t.dark { dark } else { light });
    crate::ui::portrait::seen_on(c, t.ink(), under, crate::ui::portrait::DOT_CONTRAST)
}

/// How long ago, in a few characters: "now", "4m", "3h", "2d", "3w" (the lab's ages; the real app's are `threads::age`).
pub fn age(min: u32) -> String {
    match min {
        0 => "now".to_owned(),
        1..=59 => format!("{min}m"),
        60..=1439 => format!("{}h", min / 60),
        1440..=20159 => format!("{}d", min / 1440),
        _ => format!("{}w", min / 10080),
    }
}

/// The first letter in lower case ("Fix push notifications" → "fix push notifications"): what a cat works on, after "Working".
pub fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_lowercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ages_read_short() {
        assert_eq!([age(0), age(4), age(180), age(2 * 1440), age(30 * 1440)], ["now", "4m", "3h", "2d", "4w"]);
    }

    #[test]
    fn places_light_their_tile() {
        assert_eq!(Place::Threads.tile(), Place::Home);
    }

    #[test]
    fn only_home_threads_and_cats_have_a_panel() {
        let with: Vec<Place> = [Place::Home, Place::Threads, Place::NeedsYou, Place::Cats, Place::Rounds, Place::Briefing, Place::Usage, Place::Help, Place::Settings].into_iter().filter(|p| p.has_panel()).collect();
        assert_eq!(with, [Place::Home, Place::Threads, Place::Cats]);
    }
}
