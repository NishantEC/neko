//! The real app's sidebar: the app's state (`App`: threads, projects, cats, what needs the person) as a [`Side`], drawn by
//! [`super::draw`], and what each press does in the app.
//!
//! * **Threads** are the listed threads (no kittens, no cat's own thread: the cat's row stands for it), archived ones left out.
//!   Pinned ones come first in their rank. Their order is the time they are placed by ([`App::sort_ms`]), so a row does not move
//!   while it streams.
//! * **Projects** are the sidebar's sections ([`App::sections`]): the person's projects in their order, a removed one that still has
//!   threads, and No project while it has threads open.
//! * **Cats** are the active cats: needs you ([`App::cat_state`]), else could not go on (a thread of its own or of its clowder
//!   failed), else working, else napping.
//! * **The panel** shows on Home, Threads and Cats only ([`Place::has_panel`]); the rail's Needs you opens ⌘2's page, as Rounds,
//!   Briefing, Usage and Settings open theirs, and the main area takes the panel's width.

use std::collections::{HashMap, HashSet};

use neko_protocol::{NeedsItem, Task, TaskId, TaskStatus, ThreadStatus};
use rune::{El, Tx};

use super::model::{Act, Cat, Data, Menus, Place, Pr, PrState, Project, Side, Source, Thread, ThreadState, Trouble, lower_first, project_key};
use crate::state::{App, CatState, Daemon, Pick};
use crate::threads::{self, Line};
use crate::ui::base::Theme;

/// The sidebar, for the window's row: the rail, and the panel where the place has one.
pub fn sidebar(s: &App, t: &Theme, _lights: f32, layer: &mut Vec<El>) -> El {
    let data = data(s);
    let flipped = flipped(s);
    let menus = RealMenus { s, t };
    let side = Side {
        src: Source::Real,
        place: s.side_place,
        lit: lit(s),
        data: &data,
        selected: selected(s),
        menu_thread: s.menu_open.as_deref().and_then(|m| m.strip_prefix("thread-menu-")).map(str::to_owned),
        fold_all: None,
        flipped: &flipped,
        waiting: s.visible_needs().iter().filter(|i| !i.is_low()).count(),
        loading: s.daemon != Daemon::Absent && !s.tasks_loaded,
        foot: connection(s).map(str::to_owned),
        meter: s.usage_meter(),
        menus: Some(&menus),
        menu_placed: std::cell::Cell::new(false),
        layer: std::cell::RefCell::new(Vec::new()),
    };
    let el = super::draw::view(t, &side);
    layer.extend(side.layer.take());
    el
}

/// Whether the panel shows beside the rail (the sidebar itself shown or not): the lit place has one.
pub fn has_panel(s: &App) -> bool {
    lit(s).has_panel()
}

/// The rail's lit tile: the page open in the main area, else the panel's place.
pub fn lit(s: &App) -> Place {
    if s.settings_open {
        Place::Settings
    } else if s.needs_open {
        Place::NeedsYou
    } else if s.rounds_open {
        Place::Rounds
    } else if s.briefing_open {
        Place::Briefing
    } else if s.usage_open {
        Place::Usage
    } else {
        s.side_place
    }
}

/// Whether a page of the rail's (or Settings, or a project's) covers the main area.
fn page_open(s: &App) -> bool {
    s.settings_open || s.needs_open || s.rounds_open || s.briefing_open || s.usage_open || s.project_open.is_some()
}

/// The open row: a cat's (its own thread is open), else the open thread's (a kitten's thread when a kitten is open).
fn selected(s: &App) -> Option<String> {
    if page_open(s) {
        return None;
    }
    let open = s.open.as_ref()?;
    if let Some(c) = s.cattain_of(open) {
        return Some(format!("cat:{}", c.id));
    }
    let task = s.tasks.iter().find(|t| &t.id == open)?;
    Some(task.subagent.as_ref().map_or_else(|| task.id.0.clone(), |sub| sub.root.0.clone()))
}

/// The folds flipped from rest: the projects the person folded (remembered), and the rest opened this session.
fn flipped(s: &App) -> HashSet<String> {
    let mut f: HashSet<String> = s.folded.iter().map(|id| project_key(id)).collect();
    f.extend(s.side_open.iter().cloned());
    // Search's "Show settled threads" (and "Show archived threads") opens Home's quiet line; a press on it still folds it.
    if s.show_settled || s.show_archived {
        let rest = super::model::REST_KEY.to_owned();
        if !f.remove(&rest) {
            f.insert(rest);
        }
    }
    f
}

/// The quiet line at the card's foot while the daemon is not there.
fn connection(s: &App) -> Option<&'static str> {
    match &s.daemon {
        _ if s.daemon_slow() => Some("Neko has not started"),
        Daemon::Starting => Some("Starting Neko…"),
        Daemon::Lost(_) => Some("Reconnecting to Neko…"),
        Daemon::Connected | Daemon::Absent => None,
    }
}

fn idle_s(s: &App, ms: i64) -> u64 {
    ((s.now_ms - ms).max(0) / 1000) as u64
}

/// A thread's line without the state word its row already says ("Needs you · Run cargo test" is "Run cargo test").
fn bare(line: &Line) -> String {
    let w = line.words();
    for lead in ["Waiting for you \u{b7} ", "Failed \u{b7} "] {
        if let Some(rest) = w.strip_prefix(lead) {
            return rest.to_owned();
        }
    }
    w.to_owned()
}

/// The app's records as the sidebar's data.
pub fn data(s: &App) -> Data {
    let by_id: HashMap<&TaskId, &Task> = s.tasks.iter().map(|t| (&t.id, t)).collect();
    // A thread's first request: its own, or one of its kittens' (the root's).
    let mut need_of: HashMap<TaskId, &NeedsItem> = HashMap::new();
    for item in s.visible_needs().into_iter().filter(|i| !i.is_low()) {
        let root = by_id.get(&item.task).and_then(|t| t.subagent.as_ref()).map_or_else(|| item.task.clone(), |sub| sub.root.clone());
        need_of.entry(root).or_insert(item);
    }
    let mut kittens: HashMap<&TaskId, u8> = HashMap::new();
    for t in &s.tasks {
        if let Some(sub) = &t.subagent {
            let n = kittens.entry(&sub.root).or_default();
            *n = n.saturating_add(1);
        }
    }
    let mut projects: Vec<Project> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    // Archived threads are out of the lists; Search's "Show archived threads" brings them into Home's quiet line.
    let listed = |t: &&Task| t.listed() && (!t.archived || s.show_archived);
    for (i, w) in s.sections().into_iter().enumerate() {
        let open = s.tasks.iter().filter(listed).any(|t| t.workspace == w.id && !t.settled && !t.snoozed() && !t.archived);
        let any = s.tasks.iter().filter(listed).any(|t| t.workspace == w.id);
        // No project has a card only while it has threads open; with only snoozed, settled or archived ones it is still their project.
        if w.is_general() && !any {
            continue;
        }
        let trouble = if !w.is_active() {
            Some(Trouble::Removed)
        } else if w.missing {
            Some(Trouble::Missing)
        } else {
            None
        };
        index.insert(w.id.clone(), projects.len());
        projects.push(Project { id: w.id.clone(), name: s.project_name(&w), hue: i, page: w.is_active() && !w.is_general(), card: !w.is_general() || open, trouble });
    }
    let cats: Vec<&neko_protocol::Cat> = s.active_cats();
    let cat_index: HashMap<&str, usize> = cats.iter().enumerate().map(|(i, c)| (c.id.as_str(), i)).collect();
    let general = index.get(neko_protocol::GENERAL).copied();
    let mut threads = Vec::new();
    for task in s.tasks.iter().filter(listed) {
        let Some(project) = index.get(&task.workspace).copied().or(general) else { continue };
        let need = need_of.get(&task.id).copied();
        let n = kittens.get(&task.id).copied().unwrap_or(0);
        let rests = task.status == TaskStatus::Waiting || task.thread_status == ThreadStatus::Waiting;
        let says = if n > 0 || rests { s.thread_line(task) } else { None };
        let line = threads::second_line(task, need, says.as_deref());
        // A thread that came back from a snooze says so, quietly, until it is opened.
        let back = task.back_from_snooze && !task.snoozed();
        let line = match line {
            Line::Quiet(w) if back => Line::Quiet(format!("Back from snooze \u{b7} {w}")),
            l => l,
        };
        let state = if need.is_some() || task.status == TaskStatus::NeedsYou {
            ThreadState::NeedsYou
        } else if task.thread_status == ThreadStatus::Working || task.status == TaskStatus::Working {
            ThreadState::Working
        } else if matches!(line, Line::Failed(_)) {
            ThreadState::Failed
        } else if task.status == TaskStatus::Done && says.is_none() && !back && !task.neko_acted {
            // Done, unless Neko acted on it since ("Landed in main", "Committed a1cfcc7"): then its line says what Neko did.
            // Done, unless its kittens have something to say ("2 draft kittens"): then its line says it.
            ThreadState::Done
        } else {
            ThreadState::Idle
        };
        // What it needs, why it failed or what it said last, without the word the row says itself ("Run cargo test · Kitten 1").
        let line = bare(&line);
        let pr = s.newest_pr(&task.id).map(|p| Pr {
            number: p.number as u32,
            state: match p.state {
                neko_protocol::pr::PrState::Open => PrState::Open,
                neko_protocol::pr::PrState::Draft => PrState::Draft,
                neko_protocol::pr::PrState::Merged => PrState::Merged,
                neko_protocol::pr::PrState::Closed => PrState::Closed,
            },
        });
        threads.push(Thread {
            id: task.id.0.clone(),
            project,
            title: task.title.clone(),
            state,
            unread: task.unread(),
            snoozed: task.snoozed_until_ms.map(|at| threads::when(s.now_ms, s.utc_offset_s, at)),
            settled: task.settled,
            archived: task.archived,
            pinned: task.pinned,
            kittens: n,
            pr,
            idle_s: idle_s(s, s.sort_ms(task)),
            age: threads::age(s.now_ms, s.utc_offset_s, task.activity_ms.max(task.created_ms)),
            cat: task.crew_of().and_then(|c| cat_index.get(c).copied()),
            line,
            branch: s.branch_of(task),
            provider: s.provider_of(task),
        });
    }
    let cats = cats.into_iter().map(|c| cat(s, c, &threads, &need_of)).collect();
    Data { projects, threads, cats }
}

/// A cat: its state, what it is doing, and when it last did anything (its own thread and its clowder).
fn cat(s: &App, c: &neko_protocol::Cat, threads: &[Thread], need_of: &HashMap<TaskId, &NeedsItem>) -> Cat {
    let mine: Vec<&Task> = s.tasks.iter().filter(|t| t.is_thread() && !t.archived && t.cat.as_deref() == Some(c.id.as_str())).collect();
    let row = |t: &Task| threads.iter().find(|x| x.id == t.id.0);
    let failed = mine.iter().copied().find(|t| !t.settled && !t.snoozed() && (t.thread_status == ThreadStatus::Failed || row(t).is_some_and(|x| x.state == ThreadState::Failed)));
    let purpose = c.purpose.as_deref().map(str::trim).unwrap_or_default().to_owned();
    let (state, doing) = match s.cat_state(&c.id) {
        CatState::NeedsYou => {
            let item = s.visible_needs().into_iter().find(|i| i.cat == c.id && !i.is_low()).or_else(|| mine.iter().find_map(|t| need_of.get(&t.id).copied()));
            (ThreadState::NeedsYou, item.map(threads::need_words).unwrap_or_default())
        }
        _ if failed.is_some() => {
            let t = failed.expect("a thread that failed");
            let words = row(t).map_or_else(|| bare(&threads::second_line(t, None, None)), |x| x.line.clone());
            (ThreadState::Failed, words.trim_end_matches('.').to_owned())
        }
        CatState::Working(_) => {
            let crew = s.crew_at_work(&c.id);
            let words = match crew.first() {
                Some(x) => lower_first(&x.title),
                None => mine.iter().find(|t| t.cattain).map(|t| t.latest_line.clone()).filter(|l| !l.is_empty()).unwrap_or_else(|| "on its own thread".to_owned()),
            };
            (ThreadState::Working, words)
        }
        CatState::Napping => (ThreadState::Idle, purpose.clone()),
    };
    let idle = mine.iter().map(|t| idle_s(s, t.activity_ms.max(t.created_ms))).min().unwrap_or(u64::MAX);
    Cat { id: c.id.clone(), name: c.name.clone(), face: c.face.clone(), purpose, state, doing, idle_s: idle }
}

/// What a press does in the app, for the acts that need no `Tx` (rune-ui's Button gives none): Search, New thread, New cat, a
/// thread, a cat, a project, a fold, a list place. The others (Add project…, a page's tile) go through [`act`].
pub fn act_plain(s: &mut App, a: &Act) {
    match a {
        Act::Search => s.toggle_palette(),
        Act::NewThread => s.new_thread_here(),
        Act::NewCat => s.start_new_cat(),
        Act::Thread(id) => s.open_task_id(&TaskId(id.clone())),
        Act::Cat(id) => s.open_cattain(id),
        Act::Project(id) => s.open_project(id),
        _ => debug_assert!(false, "{a:?} needs a Tx: sidebar::real::act"),
    }
}

/// What a press does in the app.
pub fn act(s: &mut App, a: &Act, tx: &mut Tx) {
    match a {
        Act::Go(p) if p.has_panel() => {
            s.side_place = *p;
            // A place with a panel is shown beside what the person reads; a page of the rail's gives way to Home.
            if s.settings_open || s.needs_open || s.rounds_open || s.briefing_open || s.usage_open {
                s.go_new_thread();
            }
        }
        Act::Go(p) => {
            // A place with no panel opens its page (⌘2's Needs you, Rounds, Briefing, Usage, Settings) and the panel steps aside.
            let id = match p {
                Place::NeedsYou => "neko-needs",
                Place::Rounds => "neko-rounds",
                Place::Briefing => "neko-briefing",
                Place::Usage => "neko-usage",
                Place::Settings => "neko-settings",
                _ => "neko-help",
            };
            crate::menu::action(id)(s, tx);
        }
        Act::Search => s.toggle_palette(),
        Act::NewThread => s.new_thread_here(),
        Act::NewCat => s.start_new_cat(),
        Act::AddProject => crate::pick_folder(s, Pick::Add { select: false }, tx),
        Act::Thread(id) => s.open_task_id(&TaskId(id.clone())),
        Act::Cat(id) => s.open_cattain(id),
        Act::Project(id) => s.open_project(id),
        Act::Fold(key) => match key.strip_prefix("project:") {
            Some(id) => s.toggle_fold(id),
            None => {
                if !s.side_open.remove(key) {
                    s.side_open.insert(key.clone());
                }
            }
        },
        Act::ThreadMenu(id) => s.menu_open = Some(format!("thread-menu-{id}")),
        Act::Locate(id) => crate::pick_folder(s, Pick::Locate(id.clone()), tx),
        Act::RemoveProject(id) => s.ask_remove_workspace(id),
        Act::ProjectMenu(id) => {
            if s.workspace_of(id).is_some_and(|w| w.is_active() && !w.is_general()) {
                s.menu_open = Some(format!("ws-menu-{id}"));
            }
        }
    }
}

/// A thread's and a project's menus, while open.
struct RealMenus<'a> {
    s: &'a App,
    t: &'a Theme,
}

impl Menus for RealMenus<'_> {
    fn thread_menu(&self, id: &str, layer: &mut Vec<El>) -> Option<El> {
        if self.s.menu_open.as_deref() != Some(format!("thread-menu-{id}").as_str()) {
            return None;
        }
        let task = self.s.tasks.iter().find(|t| t.id.0 == id)?;
        Some(super::thread_menu(self.s, self.t, task, layer))
    }

    fn project_menu(&self, id: &str, layer: &mut Vec<El>) -> Option<El> {
        if self.s.menu_open.as_deref() != Some(format!("ws-menu-{id}").as_str()) {
            return None;
        }
        let w = self.s.workspace_of(id)?;
        Some(super::project_menu(self.s, self.t, w, layer))
    }
}

impl App {
    /// The branch a thread works on, for its row's third line, from what the window already knows (no request is made for it): the
    /// Overview's branch once the pane has read it; else its own copy's branch (`neko/` and the last eight letters of its id, as the
    /// daemon names it in `workplace::place`) when a run of it worked in that copy, or when its project is a repository and it did
    /// not choose the folder itself; else, working in the folder itself, the branch that checkout is on. None for No project, for a
    /// folder that is not a repository, and while nothing says.
    pub fn branch_of(&self, task: &Task) -> Option<String> {
        if let Some(b) = self.pane.overview.get(&task.id).and_then(|o| o.branch.clone()) {
            return Some(b);
        }
        let id = task.id.0.as_str();
        let short = id[id.len().saturating_sub(8)..].to_lowercase();
        let own = format!("neko/{short}");
        let copy = format!("/worktrees/{short}");
        if self.books.get(&task.id).is_some_and(|b| b.runs.iter().any(|r| r.workdir.contains(&copy))) {
            return Some(own);
        }
        let list = self.new_thread.branches.get(&task.workspace).filter(|l| l.git)?;
        if task.in_folder { list.current.clone() } else { Some(own) }
    }
}
