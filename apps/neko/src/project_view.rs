//! The Project page (docs/knowledge/projects.md): one project's name and folder, what runs in it now, the cats that work here, its
//! threads and rounds, and what it brings (skills, CLAUDE.md, MCP servers). Built from what the app already holds (threads, cats,
//! rounds, plugins), so it changes as runs start and end with no polling of its own; only what the folder holds is asked for.

use neko_protocol::{Cat, Round, Task, TaskStatus, Workspace};
use rune::{El, Tx, col, el, row, text};
use rune_ui_style::{ButtonVariant, Size, tabular, weight};

use std::rc::Rc;

use crate::pane_view::{press_row, section};
use crate::state::{App, CatState};
use crate::threads::{self, Line};
use crate::ui::agent::{PressTx, icon_button, mono};
use crate::ui::base::Theme;
use crate::ui::button::Button;
use crate::ui::icons;

const COLUMN: f32 = 760.0;
/// Threads listed before "Show more".
const THREADS_SHOWN: usize = 8;

/// A thread of this project that is at work or waits on the person (or on a timer or its kittens).
pub fn is_running(t: &Task) -> bool {
    t.is_thread() && !t.archived && (t.needs_you || matches!(t.status, TaskStatus::Working | TaskStatus::NeedsYou | TaskStatus::Asked | TaskStatus::Waiting))
}

/// The threads in view for a project, newest activity first: every thread (a cat's own included) made there.
pub fn threads_of<'a>(s: &'a App, ws: &str) -> Vec<&'a Task> {
    let mut v: Vec<&Task> = s.tasks.iter().filter(|t| t.is_thread() && !t.archived && t.workspace == ws).collect();
    v.sort_by_key(|t| std::cmp::Reverse(t.activity_ms.max(t.created_ms)));
    v
}

/// Every cat with a thread, a crew thread or a round in this project.
pub fn cats_here<'a>(s: &'a App, ws: &str) -> Vec<&'a Cat> {
    s.cats
        .iter()
        .filter(|c| c.is_active())
        .filter(|c| c.workspace.as_deref() == Some(ws) || s.tasks.iter().any(|t| t.is_thread() && t.cat.as_deref() == Some(c.id.as_str()) && t.workspace == ws) || s.rounds.iter().any(|r| r.cat.as_deref() == Some(c.id.as_str()) && r.workspace == ws))
        .collect()
}

pub fn rounds_here<'a>(s: &'a App, ws: &str) -> Vec<&'a Round> {
    s.rounds.iter().filter(|r| r.workspace == ws).collect()
}

/// What a cat does in this project now: working on n threads here, needing the person, or napping (until its next round here).
pub fn cat_words(s: &App, c: &Cat, ws: &str) -> String {
    let live: Vec<&Task> = s.tasks.iter().filter(|t| is_running(t) && t.workspace == ws && t.cat.as_deref() == Some(c.id.as_str())).collect();
    if s.visible_needs().iter().any(|i| i.cat == c.id && !i.is_low() && s.tasks.iter().any(|t| t.id == i.task && t.workspace == ws)) {
        return "needs you".to_owned();
    }
    if !live.is_empty() {
        return "working".to_owned();
    }
    let zone = s.zone();
    match s.rounds.iter().filter(|r| r.cat.as_deref() == Some(c.id.as_str()) && r.workspace == ws && r.on).filter_map(|r| r.next_due_ms).min() {
        Some(ms) => {
            // "napping until 18:00" for later today; another day keeps its day ("tomorrow 09:00").
            let at = crate::rounds::when(ms, s.now_ms, &*zone);
            format!("napping until {}", at.strip_prefix("today ").unwrap_or(&at))
        }
        None => "napping".to_owned(),
    }
}

fn thread_row(s: &App, t: &Theme, key: &str, task: &Task) -> El {
    let line = match threads::second_line(task, s.thread_need(task), s.thread_line(task).as_deref()) {
        Line::NeedsYou(w) | Line::Failed(w) | Line::Quiet(w) => w,
    };
    let when = threads::age(s.now_ms, s.utc_offset_s, task.activity_ms.max(task.created_ms));
    let id = task.id.clone();
    let words = threads::state_words(task);
    press_row(t, format!("{key}-{}", task.id.0), format!("{}, {}{line}, {when}", task.title, if words.is_empty() { String::new() } else { format!("{words}, ") }), t.control.lg + 8.0)
        .child(row().size(16.0, 16.0).center().child(crate::status_mark::bare_mark(t, &format!("{key}-{}-mark", task.id.0), task, crate::sidebar::pane_bg(t), 12.0)).a11y_hidden())
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(text(task.title.clone()).font(weight(t.ty.sm, t.ty.medium)).color(t.ink()).truncate().min_w(0.0).a11y_hidden())
                .child(text(line).key(format!("{key}-{}-line", task.id.0)).font(t.ty.xs).color(t.ink_faint()).truncate().min_w(0.0).a11y_hidden()),
        )
        .child(text(when).font(tabular(t.ty.xs)).color(t.ink_faint()).a11y_hidden())
        .on_press(move |s: &mut App| s.open_task_id(&id))
}

fn cat_row(s: &App, t: &Theme, key: &str, c: &Cat, ws: &str) -> El {
    let words = cat_words(s, c, ws);
    let status = match s.cat_state(&c.id) {
        CatState::NeedsYou => Some(TaskStatus::NeedsYou),
        CatState::Working(_) => Some(TaskStatus::Working),
        CatState::Napping => None,
    };
    let id = c.id.clone();
    press_row(t, format!("{key}-{}", c.id), format!("{}, {words}", c.name), t.control.lg + 4.0)
        .child(crate::faces::portrait_in(t, &format!("{key}-{}-face", c.id), &c.face, 24.0, status, crate::sidebar::panel_bg(t)).a11y_hidden())
        .child(text(c.name.clone()).font(weight(t.ty.sm, t.ty.medium)).color(t.ink()).truncate().min_w(0.0).grow(1.0).a11y_hidden())
        .child(text(words).key(format!("{key}-{}-words", c.id)).font(t.ty.xs).color(t.ink_faint()).a11y_hidden())
        .on_press(move |s: &mut App| s.open_cattain(&id))
}

fn empty_line(t: &Theme, key: &str, words: &str) -> El {
    text(words.to_owned()).key(key.to_owned()).font(t.ty.sm).color(t.ink_faint()).wrap().min_w(0.0)
}

/// Running now: threads at work or waiting on the person here, each with its status line, and the cats that work here.
fn running(s: &App, t: &Theme, ws: &str) -> El {
    let live: Vec<&Task> = threads_of(s, ws).into_iter().filter(|x| is_running(x)).collect();
    // A napping cat is not running: it is listed under Cats here, with when it wakes.
    let working: Vec<&Cat> = cats_here(s, ws).into_iter().filter(|c| matches!(cat_words(s, c, ws).as_str(), "working" | "needs you")).collect();
    let mut rows: Vec<El> = Vec::new();
    for task in &live {
        rows.push(thread_row(s, t, "project-running", task));
    }
    for c in &working {
        rows.push(cat_row(s, t, "project-running-cat", c, ws));
    }
    if rows.is_empty() {
        rows.push(empty_line(t, "project-running-empty", "Nothing is running here. A thread you start in this project shows here while it works."));
    }
    section(t, "project-running", "Running now", (!live.is_empty()).then_some(live.len()), rows)
}

fn cats(s: &App, t: &Theme, ws: &str) -> El {
    let here = cats_here(s, ws);
    let mut rows: Vec<El> = here.iter().map(|c| cat_row(s, t, "project-cat", c, ws)).collect();
    if rows.is_empty() {
        rows.push(empty_line(t, "project-cats-empty", "No cat has worked here yet. A cat that works in this project is listed here."));
    }
    section(t, "project-cats", "Cats here", (!here.is_empty()).then_some(here.len()), rows)
}

fn threads_section(s: &App, t: &Theme, w: &Workspace) -> El {
    let all = threads_of(s, &w.id);
    let shown = s.is_open(&format!("project-threads-all-{}", w.id));
    let take = if shown { all.len() } else { THREADS_SHOWN };
    let mut rows: Vec<El> = all.iter().take(take).map(|x| thread_row(s, t, "project-thread", x)).collect();
    if all.len() > take {
        let k = format!("project-threads-all-{}", w.id);
        rows.push(row().child(Button::<App>::new("project-threads-more", format!("Show {} more", all.len() - take)).variant(ButtonVariant::Link).size(Size::Sm).on_press(move |s: &mut App| s.flip(&k)).build(t)));
    }
    if all.is_empty() {
        rows.push(empty_line(t, "project-threads-empty", "No threads in this project yet. Start one from New thread."));
        if w.is_active() && !w.missing && s.import_offer_in(&w.id) {
            rows.push(crate::import_view::offer(s, t, true, Some(&w.id)));
        }
    }
    if w.is_active() {
        let id = w.id.clone();
        rows.push(row().pt(t.space.at(1.0)).child(Button::<App>::new("project-new-thread", "New thread in this project").variant(ButtonVariant::Secondary).size(Size::Sm).icon(&icons::PLUS).disabled(w.missing).on_press(move |s: &mut App| s.new_thread_in(&id)).build(t)));
    }
    section(t, "project-threads", "Threads", (!all.is_empty()).then_some(all.len()), rows)
}

fn rounds_section(s: &App, t: &Theme, ws: &str) -> El {
    let mine = rounds_here(s, ws);
    let zone = s.zone();
    let mut rows: Vec<El> = mine
        .iter()
        .map(|r| {
            let next = r.next_due_ms.map_or_else(|| if r.on { "Nothing is due".to_owned() } else { "Off".to_owned() }, |ms| format!("Next: {}", crate::rounds::when(ms, s.now_ms, &*zone)));
            let whose = r.cat.as_deref().and_then(|c| s.cat(c)).map(|c| c.name.clone());
            let label = match &whose {
                Some(n) => format!("{}, {n}, {next}", r.name),
                None => format!("{}, {next}", r.name),
            };
            press_row(t, format!("project-round-{}", r.id), label, t.control.md + 4.0)
                .child(crate::ui::base::glyph(&crate::icons::ROUNDS, t.control.icon_sm, t.ink_faint()))
                .child(text(r.name.clone()).font(t.ty.sm).color(t.ink()).truncate().min_w(0.0).grow(1.0).a11y_hidden())
                .child(text(next).font(t.ty.xs).color(t.ink_faint()).a11y_hidden())
                .on_press(|s: &mut App| s.open_rounds())
        })
        .collect();
    if mine.is_empty() {
        rows.push(empty_line(t, "project-rounds-empty", "No rounds here. A round starts work by itself at the times you choose."));
    }
    section(t, "project-rounds", "Rounds here", (!mine.is_empty()).then_some(mine.len()), rows)
}

fn fact(t: &Theme, key: &str, label: &str, value: El) -> El {
    row().key(key.to_owned()).w_full().gap(t.space.at(3.0)).center_y().min_h(t.control.md).child(text(label.to_owned()).font(t.ty.sm).color(t.ink_muted()).w(120.0).a11y_hidden()).child(value)
}

fn value(t: &Theme, key: &str, words: String) -> El {
    text(words).key(key.to_owned()).font(t.ty.sm).color(t.ink()).wrap().min_w(0.0).shrink()
}

/// What it brings: skills, CLAUDE.md, MCP servers with how many are approved, and the project's own settings file.
fn brings(s: &App, t: &Theme, w: &Workspace) -> El {
    let key = "project-brings";
    let Some(b) = s.project_brings.get(&w.id) else {
        return section(t, key, "What it brings", None, vec![empty_line(t, "project-brings-loading", if w.missing { "The folder is not there, so there is nothing to read." } else { "Reading the folder…" })]);
    };
    let mut rows: Vec<El> = Vec::new();
    let skills = if b.skills == 0 { "none".to_owned() } else { format!("{} (from .claude/skills)", b.skills) };
    rows.push(fact(t, "project-brings-skills", "Skills", value(t, "project-brings-skills-value", skills)));
    rows.push(fact(t, "project-brings-claude-md", "CLAUDE.md", value(t, "project-brings-claude-md-value", if b.claude_md { "yes".into() } else { "no".into() })));
    let mcp = if b.mcp_total == 0 {
        match &b.problem {
            Some(p) => format!("none, {p}"),
            None => "none (no .mcp.json servers)".to_owned(),
        }
    } else {
        let mut words = format!("{} ({} approved", b.mcp_total, b.mcp_approved);
        if b.mcp_waiting > 0 {
            words.push_str(&format!(", {} waiting", b.mcp_waiting));
        }
        words.push(')');
        if b.mcp_off > 0 {
            words.push_str(&format!(", {} off in Claude Code's settings", b.mcp_off));
        }
        words
    };
    let mut line = row().w_full().gap(t.space.at(2.0)).center_y().child(value(t, "project-brings-mcp-value", mcp));
    if b.mcp_total > 0 {
        let label = if b.mcp_waiting > 0 { "Review and approve" } else { "Review" };
        line = line.child(Button::<App>::new("project-brings-review", label).variant(ButtonVariant::Link).size(Size::Sm).on_press(|s: &mut App| s.open_plugins(None)).build(t));
    }
    rows.push(fact(t, "project-brings-mcp", "MCP servers", line));
    rows.push(fact(t, "project-brings-settings", "Project settings", value(t, "project-brings-settings-value", if b.settings_file { "yes (.claude/settings.json)".into() } else { "no".into() })));
    rows.push(text("Skills, CLAUDE.md and settings need no approval: Claude Code loads them itself from this folder. MCP servers run only after you approve them.").key("project-brings-note").font(t.ty.sm).color(t.ink_faint()).wrap().min_w(0.0));
    section(t, key, "What it brings", None, rows)
}

/// The page.
pub fn project_view(s: &App, t: &Theme, w: &Workspace) -> El {
    let shown = crate::task_view::show_path(w.folder.as_deref().unwrap_or(""), "", s.home.as_deref());
    let folder = w.folder.clone().unwrap_or_default();
    let reveal: PressTx<App> = Rc::new(move |_: &mut App, tx: &mut Tx| {
        let _ = tx.reveal_path(&folder);
    });
    let mut head = row().w_full().gap(t.space.at(3.0)).center_y().child(text(w.name.clone()).key("project-title").role("heading").level(1).font(weight(t.ty.xl, t.ty.medium)).color(t.ink()).truncate().min_w(0.0).shrink());
    head = head.child(el().grow(1.0));
    let mut top = col().key("project-head").w_full().gap(t.space.at(1.0)).child(head);
    let mut place = row().w_full().gap(t.space.at(1.5)).center_y().child(text(shown.clone()).key("project-folder").role("note").label(format!("Folder {shown}")).font(mono(t, t.ty.sm)).color(t.ink_muted()).truncate_middle().min_w(0.0).shrink());
    if !w.missing {
        place = place.child(icon_button(t, "project-reveal", "Reveal in Finder", &icons::FOLDER_OPEN, None, false, Some(reveal)));
    } else {
        place = place.child(text("Folder not found").key("project-missing").role("status").font(t.ty.sm).color(t.c.warning.fg));
    }
    top = top.child(place);
    let page = col()
        .key("project")
        .w_full()
        .max_w(COLUMN)
        .gap(t.space.at(6.0))
        .child(top)
        .child(running(s, t, &w.id))
        .child(cats(s, t, &w.id))
        .child(threads_section(s, t, w))
        .child(rounds_section(s, t, &w.id))
        .child(brings(s, t, w))
        .child(crate::recipes_view::project_section(s, t, w))
        .child(crate::checks_view::project_section(s, t, w))
        .child(crate::pr_view::project_section(s, t, w))
        .child(crate::terminal_view::project_section(s, t, w));
    col().key("project-scroll").w_full().grow(1.0).min_h(0.0).items_center().px(t.space.at(8.0)).pt(t.space.at(6.0)).pb(t.space.at(10.0)).scroll(rune::ScrollSpec { stick_bottom: false }).child(page)
}
