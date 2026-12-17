//! The Search palette's rows and its mount (docs/knowledge/search.md): rune-ui's Command, centred over a scrim.
//!
//! Items are built here, in the view, from the app's own lists and from what the daemon last found (`CommandItem` is not `Send`).
//! The daemon's threads and kittens carry the typed text as hidden keywords when Command could not match them itself, so it keeps them
//! whatever the daemon matched them by (an accent, a filter); Command's own fuzzy matching marks the letters in the title and in the
//! snippet, and filters Cattains, projects and actions as the text is typed.

use neko_protocol::{FoundBy, Task};
use rune::{El, Key, KeyEvent, Tx, col, el, row};

use crate::search::{ACTIONS, Category, LIMIT, Row};
use crate::state::App;
use crate::ui::base::Theme;
use crate::ui::command::{Command, CommandItem};
use crate::ui::tabs::{Tabs, TabsVariant};

/// The longest a project's name is in a row's hint before it is cut: a long name must not take the title's room.
const PROJECT_CHARS: usize = 16;

/// `words` cut to `max` characters with an ellipsis.
fn short(words: &str, max: usize) -> String {
    if words.chars().count() <= max {
        return words.to_owned();
    }
    format!("{}…", words.chars().take(max - 1).collect::<String>().trim_end())
}

/// The sheet's width.
pub const WIDTH: f32 = 600.0;
/// The most rows shown.
const ROWS: usize = LIMIT as usize;
/// The most rows a tab other than All shows (the list scrolls).
const TAB_ROWS: usize = 60;

/// How far down the window the sheet's top edge sits: about where its middle would be a little above the window's, and the same
/// whatever is found, so the field never moves while results come and go. The tallest the sheet gets is about 450 points.
pub fn top(window_height: f32) -> f32 {
    (window_height * 0.5 - 235.0).clamp(28.0, 150.0)
}

/// A thread's or kitten's row: its status mark, its title, the words it was found by under the title when they are not the title's,
/// and at the right its project and age (with "settled" or "archived" when it is put away).
fn found_item(s: &App, t: &Theme, task: &Task, kitten: bool, by: FoundBy, snippet: &str, typed: &str) -> CommandItem {
    let row = if kitten { Row::Kitten(task.id.clone()) } else { Row::Thread(task.id.clone()) };
    let under = t.c.floating.bg;
    let mut item = CommandItem::new(row.key(), task.title.clone(), if kitten { "Kittens" } else { "Threads" }).lead(crate::status_mark::bare_mark(t, &format!("pal-mark-{}", task.id.0), task, under, t.control.icon_lg));
    // What was said, when that is why the row is here; a kitten says which thread it belongs to when it is found by its title.
    if by == FoundBy::Message && !snippet.is_empty() {
        item = item.subtitle(snippet.to_owned());
    } else if kitten && let Some(parent) = s.thread_of(task) {
        let number = task.subagent.as_ref().map(|o| crate::subagents::name(&o.number)).unwrap_or_default();
        item = item.subtitle(format!("{number} in {}", parent.title));
    }
    let age = crate::threads::age(s.now_ms, s.utc_offset_s, task.activity_ms.max(task.created_ms));
    let project = s.workspace_of(&task.workspace).filter(|w| !w.is_general()).map(|w| short(&w.name, PROJECT_CHARS));
    let kept = if task.archived { Some("archived") } else if task.settled { Some("put away") } else { None };
    let hint: Vec<String> = kept.map(str::to_owned).into_iter().chain(project).chain(std::iter::once(age)).collect();
    item = item.hint(hint.join(" · "));
    // The daemon matched it by something Command's own fuzzy matching may not see (a stem, an accent, a filter): only then do the typed
    // words go in as hidden keywords, so a row Command can match itself has its letters marked in the title or the snippet.
    if !typed.is_empty() && crate::ui::command::search(std::slice::from_ref(&item), typed, crate::ui::command::Match::Fuzzy).is_empty() {
        item = item.keywords(typed.to_owned());
    }
    item
}

/// What the palette shows for the text now in its field: the rows of the tab in view, the keys of the recent ones, and how many
/// rows each tab has for this text (Command's own matching, so a number is the rows its tab would show).
pub struct Built {
    pub items: Vec<CommandItem>,
    pub recents: Vec<String>,
    /// All first, then the tabs in order.
    pub counts: [usize; 6],
}

/// Settings' rows, from Settings' own search index (`settings_view::entries`): each page, and each option a page marks. No second
/// index is kept here; Command only does the matching and the marking of letters.
fn settings_items(s: &App) -> Vec<CommandItem> {
    use crate::settings_view::{Page, entries};
    let mut out: Vec<CommandItem> = Page::ALL.iter().map(|p| CommandItem::new(Row::Page(*p).key(), p.title(), "Settings").icon(p.icon()).hint("Settings").keywords(format!("settings page {}", p.keywords()))).collect();
    for e in entries(s) {
        out.push(CommandItem::new(Row::Setting(e.page, e.key.clone()).key(), e.label.clone(), "Settings").icon(e.page.icon()).hint(e.page.title()).keywords(format!("setting {} {}", e.page.title(), e.keywords)));
    }
    out
}

/// Every row the palette has for the text now in its field, in the order its sections are shown, for the tab in view.
pub fn built(s: &App, t: &Theme) -> Built {
    use crate::ui::command::{Match, search};
    let typed = s.palette.query.text.trim();
    let mut threads: Vec<CommandItem> = Vec::new();
    let mut kittens: Vec<CommandItem> = Vec::new();
    // Nothing typed: the recent threads (the daemon's answer to the empty text); stale answers for other text do not show.
    let fresh = if typed.is_empty() { s.palette.answered.as_deref() == Some("") } else { s.palette.answered.is_some() };
    if fresh {
        for h in &s.palette.hits {
            let Some(task) = s.tasks.iter().find(|x| x.id == h.task) else { continue };
            let item = found_item(s, t, task, h.kitten, h.by, &h.snippet, typed);
            if h.kitten { kittens.push(item) } else { threads.push(item) }
        }
    }
    let recents: Vec<String> = if typed.is_empty() { threads.iter().map(|i| i.key.clone()).collect() } else { Vec::new() };
    let cattains: Vec<CommandItem> = s
        .active_cats()
        .into_iter()
        .map(|c| {
            let purpose = c.purpose.clone().unwrap_or_default();
            CommandItem::new(Row::Cattain(c.id.clone()).key(), c.name.clone(), "Cats").lead(crate::faces::portrait(t, &format!("pal-cat-{}", c.id), &c.face, t.control.icon_lg)).keywords(format!("cat {purpose}"))
        })
        .collect();
    let projects: Vec<CommandItem> = s
        .workspaces
        .iter()
        .filter(|w| !w.is_general() && w.is_active())
        .map(|w| CommandItem::new(Row::Project(w.id.clone()).key(), w.name.clone(), "Projects").icon(&crate::ui::icons::FOLDER).hint("Open project").keywords("project folder"))
        .collect();
    let actions: Vec<CommandItem> = ACTIONS
        .iter()
        .filter(|a| s.action_offered(a.id))
        .map(|a| {
            let mut i = CommandItem::new(Row::Action(a.id).key(), a.label, "Actions").icon(action_icon(a.id)).keywords(a.keywords);
            // The key is the menu bar's own (`menu::key_of`), so the two cannot disagree.
            if let Some(k) = a.menu.and_then(|m| crate::menu::key_of(&s.keymap, m)) {
                i = i.shortcut(k);
            }
            i
        })
        .collect();
    let settings = settings_items(s);
    let mut pool = Vec::new();
    if typed.is_empty() {
        // The first thing a person does with nothing typed is go somewhere: the recent threads, then the verbs.
        pool.extend(threads);
        pool.extend(actions);
        pool.extend(cattains);
        pool.extend(projects);
    } else {
        pool.extend(threads);
        pool.extend(kittens);
        pool.extend(cattains);
        pool.extend(projects);
        pool.extend(actions);
    }
    // The counts: each tab's rows that match. With nothing typed, All lists no option of Settings (they are found by typing), so it
    // does not count them; the Settings tab lists them all.
    let mut counts = [0usize; 6];
    for (i, c) in Category::ALL.iter().enumerate().skip(1) {
        let own: Vec<CommandItem> = if *c == Category::Settings { settings.clone() } else { pool.iter().filter(|r| c.holds(&r.group)).cloned().collect() };
        counts[i] = search(&own, typed, Match::Fuzzy).len();
    }
    counts[0] = if typed.is_empty() { counts[1..5].iter().sum() } else { counts[1..].iter().sum() };
    let c = s.palette.category;
    let items = match c {
        Category::All if typed.is_empty() => pool,
        Category::All => {
            pool.extend(settings);
            pool
        }
        Category::Settings => settings,
        c => pool.into_iter().filter(|i| c.holds(&i.group)).collect(),
    };
    Built { items, recents, counts }
}

fn action_icon(id: &str) -> &'static rune::Icon {
    use crate::ui::icons as i;
    match id {
        "new-thread" => &crate::icons::COMPOSE,
        "needs-you" => &i::INBOX,
        "briefing" => &crate::icons::BRIEFING,
        "rounds" | "pause-rounds" | "resume-rounds" => &crate::icons::ROUNDS,
        "pane" => &i::PANEL_RIGHT,
        "sidebar" => &crate::icons::SIDEBAR,
        "show-archived" | "hide-archived" | "show-settled" | "hide-settled" => &crate::icons::LIST,
        _ => &i::GEAR,
    }
}

/// The tabs across the top: a real tab list, each tab named, the chosen one selected, each with the number of rows it has.
fn tabs(t: &Theme, built: &Built, at: Category) -> El {
    let mut tabs = Tabs::<App>::new("palette-tabs", "Search categories").variant(TabsVariant::Line).selected(at.index());
    for (i, c) in Category::ALL.iter().enumerate() {
        tabs = tabs.tab(c.label(), Some(built.counts[i]));
    }
    let tabs = tabs.on_change(|s: &mut App, i| s.set_category(Category::ALL[i.min(Category::ALL.len() - 1)])).build(t);
    // Inside the panel, directly under the search line, in the panel's one surface (Command's `under_search`).
    row().key("palette-tabs-bar").w_full().px(t.metrics.inset - 4.0).child(tabs)
}

/// The words of the empty list: a filter's problem, what was searched, or what there is not yet.
fn nothing(s: &App) -> String {
    if let Some(p) = s.palette.problem.clone().filter(|_| !s.palette_loading()) {
        // The list's empty line is one centred line with no wrap or padding (rune-ui's Command): a long problem is cut into its
        // two sentences so each fits inside the panel.
        return p.replacen(". Try ", ".\nTry ", 1);
    }
    let typed = s.palette.query.text.trim();
    if typed.is_empty() { s.palette.category.none_yet().to_owned() } else { s.palette.category.none_found(typed) }
}

/// The palette, mounted as a modal over the window while it is open.
pub fn palette(s: &App, t: &Theme, window_height: f32, layer: &mut Vec<El>) {
    if !s.palette.open {
        return;
    }
    let built = built(s, t);
    let (items, recents) = (&built.items, &built.recents);
    let category = s.palette.category;
    let panel = Command::<App>::new("palette", &s.palette.query, |s: &mut App| &mut s.palette.query)
        .items(items)
        .placeholder("Search threads, cats, projects, actions and settings")
        .highlight(s.palette.at)
        .under_search(tabs(t, &built, category))
        .recents(recents)
        .recent_label("Recent")
        .loading(s.palette_loading())
        .empty(nothing(s))
        .limit(if category == Category::All { ROWS } else { TAB_ROWS })
        .width(WIDTH)
        .top(top(window_height))
        .hint("↩", "Open")
        .hint("⌘ ↩", "Open beside")
        .hint("← →", "Category")
        .hint("Tab", "New thread")
        .hint("Esc", "Close")
        .on_highlight(|s: &mut App, i| s.palette.at = i)
        .on_select(|s: &mut App, key: &str| s.palette_choose(key, false))
        .on_alt(|s: &mut App, key: &str| s.palette_choose(key, true))
        .build(t);
    // Tab turns the text into a new thread (also with nothing typed). The field would otherwise pass it on as a move of focus, so it is
    // taken before it gets there. ← and → switch the tab only where they would do nothing in the field (`App::palette_arrow`). The rest
    // is Command's own `dialog` (a scrim, the sheet placed from the top, focus trapped, Escape and a press outside close it).
    let sheet = panel.on_key_preview(|s: &mut App, k: &KeyEvent, tx: &mut Tx| {
        let plain = !(k.mods.cmd || k.mods.shift || k.mods.alt || k.mods.ctrl);
        if k.key == Key::Tab && plain {
            s.palette_new_thread();
            tx.instant();
            return true;
        }
        if plain && matches!(k.key, Key::Left | Key::Right) {
            return s.palette_arrow(k.key == Key::Right);
        }
        false
    });
    let sheet = sheet.focus_return("content").modal(true, |s: &mut App| s.close_palette());
    layer.push(el().key("palette-scrim").absolute(0.0, 0.0).w_full().h_full().fill(t.scrim_soft()).a11y_hidden());
    layer.push(col().key("palette-layer").absolute(0.0, 0.0).w_full().h_full().pt(top(window_height)).items_center().child(sheet));
}
