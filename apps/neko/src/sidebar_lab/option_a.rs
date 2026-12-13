//! Option A of the Sidebar lab, "Refined list": House's floating card, tightened after Yasir's two sidebars and Filipiuk's
//! alignment rule (the private options.md, section A).
//!
//! Three tiers kept apart by space: the top navigation (New thread, Needs you, Briefing, Rounds, Usage), then two labelled sections
//! that fold (Projects: a tinted folder, the name and the count, the threads as two-line rows; Cats: a face, a name and a state
//! word), then the foot (the five-hour usage card, Settings and Help sharing a row). Projects come before Cats, unlike the brief's
//! order: the threads are the main content, and with the cats above them a third project never reached the window at 1280 by 800.
//!
//! **One column for every lead and one for every label.** Every icon, face, folder and unread dot is centred on the icon column (x 16
//! to 32 in the card); every label, title and section word starts at x 40, and the section headers' words start at x 16, exactly
//! where the icons do. The hover and selected pill starts at x 8, so it reaches left past both (Filipiuk). Measured by
//! `tests/lab_option_a.rs`.
//!
//! At rest a project shows what waits on the person (needs you, failed; at most two), else its one most pressing thread, and folds
//! the rest behind "N more"; snoozed and settled threads leave the rows and are counted on the same quiet line ("3 snoozed · 12
//! settled"), which opens them in place. So the extreme preset's 500 threads draw as a few dozen rows until the person asks for
//! more. Cats show three, the busiest first, and the rest behind "3 napping"; a cat that needs the person shows what waits under it,
//! every other cat's clowder is shut until its chevron opens it. A thread of a cat's clowder is in one row only: under its cat while
//! it shows there, else in its project.
//!
//! Presses change only the lab (select, fold); nothing here reaches the daemon or the store.

use std::cell::RefCell;
use std::collections::HashMap;

use rune::{Color, El, Pixels, col, el, row, text};
use rune_ui_style::{ButtonVariant, hex, tabular, weight};

use super::{Lab, LabCat, LabThread, Place, PrState, ThreadState, age};
use crate::sidebar::{GROUP_GAP_STEPS, ROW_GAP_STEPS, SECTION_GAP_STEPS, header, panel_bg, row_2};
use crate::state::App;
use crate::status_mark::{MARK, Mark, SLOT};
use crate::ui::base::{Delta, Shape, Size, States, Theme, glyph, paint_state};
use crate::ui::button::Button;
use crate::ui::portrait::{DOT_CONTRAST, Portrait, seen_on};

/// The most rows a project shows at rest (only those that want the eye, see [`at_rest`]) before "N more".
pub const ROWS: usize = 2;
/// A cat's face in its row: the smallest portrait (the icon column's 16 and a little, as a face reads smaller than a glyph).
pub const FACE: f32 = 20.0;
/// The unread dot.
const DOT: f32 = 6.0;
/// A quiet line's height (a clowder thread, "N more", the snoozed and settled count).
const QUIET: f32 = 28.0;
/// The foot's rows (Settings, Help): a control high, a step under the nav's rows, as they matter less.
fn foot_row(t: &Theme) -> f32 {
    header(t)
}

/// The fold keys this option uses (read with [`Lab::is_folded`], pressed with [`Lab::fold_press`]).
pub fn cats_key() -> String {
    "cats".to_owned()
}
pub fn projects_key() -> String {
    "projects".to_owned()
}
pub fn project_key(id: &str) -> String {
    format!("project:{id}")
}
pub fn cat_key(id: &str) -> String {
    format!("cat:{id}")
}
/// "N more" and the shelf (snoozed and settled) stay shut until pressed, whatever Fold all and Open all say, so Open all on the
/// extreme preset still draws a few rows a project.
pub fn more_key(id: &str) -> String {
    format!("more:{id}")
}
pub fn shelf_key(id: &str) -> String {
    format!("shelf:{id}")
}

/// The x where the icon column starts, from the card's left edge, and where every label starts. Tests measure against these.
pub fn icon_x(t: &Theme) -> f32 {
    pad(t) + t.metrics.gap
}
pub fn label_x(t: &Theme) -> f32 {
    icon_x(t) + t.control.icon_lg + t.metrics.gap
}
/// The body's inset from the card's edges: where every pill starts.
fn pad(t: &Theme) -> f32 {
    t.space.at(2.0)
}

/// A scene (`sidebar-lab-a-*`: the `sidebar-lab` prefix is how `tests/structure.rs` knows the lab): the lab open on option A with
/// `preset`. `states`: every cat listed and a napping one's clowder open, the first project's other threads and its snoozed and
/// settled ones shown with its third row selected, a later project with something waiting folded (its amber dot).
pub fn scene(s: &mut App, preset: super::Preset, states: bool) {
    let mut lab = Lab::new(preset);
    lab.option = super::Opt::A;
    if states {
        lab.toggle_fold(CATS_MORE);
        if let Some(c) = (0..lab.data.cats.len()).find(|&c| lab.cat_state(c) == ThreadState::Idle && lab.clowder(c).count() > 0) {
            let key = cat_key(&lab.data.cats[c].id);
            lab.toggle_fold(&key);
        }
        if let Some(id) = lab.data.projects.first().map(|p| p.id.clone()) {
            lab.toggle_fold(&more_key(&id));
            lab.toggle_fold(&shelf_key(&id));
            // The third row: selected, between two rows at rest.
            let nested = nested_threads(&lab);
            let pick = rows_of(&lab, 0, &nested).get(2).map(|x| x.id.clone());
            lab.selected = pick;
        }
        if let Some(p) = (0..lab.data.projects.len()).find(|&p| p > 0 && lab.threads_in(p).any(|x| x.state == ThreadState::NeedsYou)) {
            let key = project_key(&lab.data.projects[p].id);
            lab.toggle_fold(&key);
        }
    }
    s.lab = Some(Box::new(lab));
}

/// The whole sidebar for option A: the floating card, fed by `lab`'s data.
pub fn view(_s: &App, t: &Theme, lab: &Lab, lights: f32, _layer: &mut Vec<El>) -> El {
    let mut body = col().key("lab-a-body").w_full().px(pad(t)).pb(t.space.at(4.0)).child(nav(t, lab));
    let empty = lab.data.projects.is_empty() && lab.data.cats.is_empty();
    if empty {
        body = body.child(empty_state(t));
    } else {
        // The projects first: the threads are the main content and must be in view at 1280 by 800 with the usage card pinned under
        // them (with the cats above, the nav and the cats took the window before a third project showed).
        body = body.child(projects_section(t, lab)).child(cats_section(t, lab));
    }
    let list = col().key("lab-a-scroll").w_full().grow(1.0).min_h(0.0).scroll(rune::ScrollSpec { stick_bottom: false }).child(body);
    let column = col().key("sidebar").role("navigation").label("Sidebar").w_full().h_full().child(super::band(t, lights)).child(list).child(foot(t, lab));
    crate::sidebar::panel(t, column)
}

/// What a row sits on: the panel, or the selected wash over it (a dot's ring and a colour's contrast are taken against it).
fn under(t: &Theme, selected: bool) -> Color {
    if !selected {
        panel_bg(t)
    } else if crate::view::flat() {
        rune_ui_style::over(panel_bg(t), t.c.selected)
    } else {
        crate::view::raised_fill(t)
    }
}

/// A row's look: the sidebar's row material (hover, the keyboard's ring), the selected wash on the selected row (House's raised pebble
/// in the card look).
fn skin(t: &Theme, r: El, selected: bool) -> El {
    if crate::view::flat() {
        return paint_state(r, &t.mat.row, States { selected, ..States::default() });
    }
    paint_state(if selected { crate::view::raised(t, r) } else { r }, &t.mat.row, States::default())
}

/// A header's look: a label, not a row: no wash under the pointer or when pressed (it read as the selected row), the keyboard's ring.
fn label_skin(t: &Theme, r: El) -> El {
    let mut m = t.mat.row.clone();
    m.hover = Delta::new();
    m.pressed = Delta::new();
    paint_state(r, &m, States::default())
}

fn chevron(t: &Theme, folded: bool) -> El {
    glyph(if folded { &crate::ui::icons::CHEVRON_RIGHT } else { &crate::ui::icons::CHEVRON_DOWN }, t.control.icon_sm, t.ink_faint())
}

/// The amber "look at me" dot: on Needs you, and on a folded project with something waiting inside.
fn amber_dot(t: &Theme, key: String, under: Color) -> El {
    let c = seen_on(t.c.warning.solid, t.c.warning.fg, under, DOT_CONTRAST);
    el().key(key).size(DOT, DOT).radius(DOT / 2.0).fill(c).a11y_hidden()
}

fn count(t: &Theme, key: String, n: usize) -> El {
    text(n.to_string()).key(key).font(tabular(t.ty.sm)).color(t.ink_muted()).a11y_hidden()
}

// ---------------------------------------------------------------------------------------------------------------------------------
// The top navigation

fn nav(t: &Theme, lab: &Lab) -> El {
    let needs = lab.count(ThreadState::NeedsYou);
    let unread = lab.data.threads.iter().filter(|x| x.unread && Lab::active(x)).count();
    // A standing round per cat, as the power user has them (the lab has no rounds of its own).
    let rounds = lab.data.cats.len();
    let under_needs = under(t, lab.is_selected("needs-you"));
    let needs_trail = (needs > 0).then(|| row().gap(t.space.at(2.0)).center_y().child(amber_dot(t, "lab-a-needs-dot".to_owned(), under_needs)).child(count(t, "lab-a-needs-count".to_owned(), needs)));
    let items: [(&str, &str, &'static rune::Icon, Option<El>, String); 5] = [
        ("new-thread", "New thread", &crate::icons::COMPOSE, None, String::new()),
        ("needs-you", "Needs you", &crate::ui::icons::INBOX, needs_trail, if needs > 0 { format!("{needs} waiting") } else { String::new() }),
        ("briefing", "Briefing", &crate::icons::BRIEFING, (unread > 0).then(|| count(t, "lab-a-briefing-count".to_owned(), unread)), if unread > 0 { format!("{unread} unread") } else { String::new() }),
        ("rounds", "Rounds", &crate::icons::ROUNDS, (rounds > 0).then(|| count(t, "lab-a-rounds-count".to_owned(), rounds)), if rounds > 0 { format!("{rounds} rounds") } else { String::new() }),
        ("usage", "Usage", &crate::icons::GAUGE, None, String::new()),
    ];
    let mut c = col().key("lab-a-nav").role("list").label("Go to").w_full().gap(t.space.at(ROW_GAP_STEPS));
    for (id, words, icon, trail, said) in items {
        c = c.child(nav_row(t, lab, id, words, icon, trail, said, header(t)));
    }
    c
}

/// A one-line row: its icon on the icon column, its words, a count or anything else right-aligned.
#[allow(clippy::too_many_arguments)]
fn nav_row(t: &Theme, lab: &Lab, id: &str, words: &str, icon: &'static rune::Icon, trail: Option<El>, said: String, h: f32) -> El {
    // Nothing selected is the start: New thread, as the real sidebar has it at home.
    let selected = lab.is_selected(id) || (id == "new-thread" && lab.selected.is_none());
    let ink = if selected { t.ink() } else { t.ink_muted() };
    let mut r = row()
        .key(format!("lab-nav-{id}"))
        .role("link")
        .label(words.to_owned())
        .focusable(true)
        .w_full()
        .h(h)
        .pl(t.metrics.gap)
        .pr(t.metrics.gap)
        .gap(t.metrics.gap)
        .center_y()
        .radius(t.radius.md)
        .round_as(t);
    if selected {
        r = r.checked(true);
    }
    if !said.is_empty() {
        r = r.description(said);
    }
    let r = skin(t, r, selected)
        .child(row().key(format!("lab-nav-{id}-icon")).size(t.control.icon_lg, t.control.icon_lg).center().child(glyph(icon, t.control.icon_lg, ink)))
        .child(text(words.to_owned()).key(format!("lab-nav-{id}-words")).font(weight(t.ty.base, if selected { t.ty.medium } else { t.ty.regular })).color(ink).grow(1.0).truncate().min_w(0.0).a11y_hidden());
    let r = match trail {
        Some(e) => r.child(e),
        None => r,
    };
    r.on_press(Lab::select_press(id))
}

// ---------------------------------------------------------------------------------------------------------------------------------
// Section headers

/// A section's header: its word on the icon column's x, a chevron after it, folding the section.
fn section_head(t: &Theme, key: &str, words: &str, folded: bool, n: usize) -> El {
    let r = row()
        .key(format!("lab-a-{key}-head"))
        .role("button")
        .label(words.to_owned())
        .description(format!("{n}"))
        .expanded(!folded)
        .focusable(true)
        .w_full()
        .h(header(t))
        .pl(t.metrics.gap)
        .pr(t.metrics.gap)
        .gap(t.space.at(1.0))
        .center_y()
        .radius(t.radius.md)
        .round_as(t);
    label_skin(t, r)
        .child(text(words.to_owned()).key(format!("lab-a-{key}-heading")).font(weight(t.ty.sm, t.ty.semibold)).color(t.ink_muted()).a11y_hidden())
        .child(chevron(t, folded))
        .child(row().grow(1.0))
        .on_press(Lab::fold_press(key.to_owned()))
}

fn section(t: &Theme, key: &str, words: &str, head: El) -> El {
    col().key(format!("lab-a-{key}-section")).role("group").label(words.to_owned()).w_full().gap(t.space.at(ROW_GAP_STEPS)).pt(t.space.at(GROUP_GAP_STEPS)).child(head)
}

/// A quiet line of guidance where a section has nothing yet, on the header's x.
fn hint(t: &Theme, key: &str, words: &str) -> El {
    col().key(key.to_owned()).w_full().px(t.metrics.gap).py(t.space.at(1.0)).child(text(words.to_owned()).font(t.ty.xs).color(t.ink_muted()).wrap().w_full().min_w(0.0))
}

// ---------------------------------------------------------------------------------------------------------------------------------
// Cats

fn cats_section(t: &Theme, lab: &Lab) -> El {
    let folded = lab.is_folded(&cats_key(), false);
    let mut sec = section(t, "cats", "Cats", section_head(t, "cats", "Cats", folded, lab.data.cats.len()));
    if folded {
        return sec;
    }
    if lab.data.cats.is_empty() {
        return sec.child(hint(t, "lab-a-cats-none", "A cat is an agent with a standing job. Ask any thread to make one."));
    }
    let order = cat_order(lab);
    let all = lab.flipped.contains(CATS_MORE);
    let shown = if all { order.len() } else { order.len().min(CATS) };
    let mut list = col().key("lab-a-cats").role("list").label("Cats").w_full().gap(t.space.at(ROW_GAP_STEPS)).focus_group();
    for &ci in &order[..shown] {
        list = list.child(cat_group(t, lab, ci, &lab.data.cats[ci]));
    }
    sec = sec.child(list);
    // The rest behind one quiet line: "3 napping" when every one of them naps, else "3 more".
    if order.len() > CATS {
        let rest = &order[CATS..];
        let napping = rest.iter().all(|&c| matches!(lab.cat_state(c), ThreadState::Idle | ThreadState::Done));
        let words = if all { "Show fewer".to_owned() } else if napping { format!("{} napping", rest.len()) } else { format!("{} more", rest.len()) };
        let said = if all { "Show fewer cats".to_owned() } else { format!("Show {} more cats", rest.len()) };
        let link = row().key("lab-a-cats-more").role("button").label(said).expanded(all).focusable(true).h(QUIET).px(t.space.at(1.0)).center_y().radius(t.radius.sm).round_as(t);
        let link = paint_state(link, &t.mat.ghost, States::default()).child(text(words).font(tabular(t.ty.xs)).color(t.ink_faint()).a11y_hidden()).on_press(Lab::fold_press(CATS_MORE));
        sec = sec.child(row().w_full().pl(label_x(t) - pad(t) - t.space.at(1.0)).child(link));
    }
    sec
}

/// The cats a section shows before "N more", and the fold key of that line (shut whatever Fold all and Open all say).
pub const CATS: usize = 3;
pub const CATS_MORE: &str = "cats-more";

/// The cats in the order the section lists them: needs you, failed, working, then napping; the lab's order within each.
pub fn cat_order(lab: &Lab) -> Vec<usize> {
    let rank = |st: ThreadState| match st {
        ThreadState::NeedsYou => 0,
        ThreadState::Failed => 1,
        ThreadState::Working => 2,
        _ => 3,
    };
    let mut order: Vec<usize> = (0..lab.data.cats.len()).collect();
    order.sort_by_key(|&c| rank(lab.cat_state(c)));
    order
}

/// Whether a thread waits on the person: it needs them or failed.
fn waits(th: &LabThread) -> bool {
    matches!(th.state, ThreadState::NeedsYou | ThreadState::Failed)
}

/// The threads of cat `ci`'s clowder drawn under it. At rest a cat that needs the person shows only what waits on them (needs you or
/// failed: what it asks is a press away) and every other cat is shut; its chevron opens the whole clowder. Fold all shuts every one,
/// Open all opens every one, and a press flips each from there.
pub fn clowder_shown(lab: &Lab, ci: usize) -> Vec<&LabThread> {
    let cat = &lab.data.cats[ci];
    let listed = if lab.flipped.contains(CATS_MORE) { usize::MAX } else { CATS };
    if lab.is_folded(&cats_key(), false) || !cat_order(lab).into_iter().take(listed).any(|c| c == ci) {
        return Vec::new();
    }
    let all: Vec<&LabThread> = lab.clowder(ci).filter(|x| Lab::active(x)).collect();
    let flipped = lab.flipped.contains(&cat_key(&cat.id));
    match lab.fold_all {
        Some(true) if !flipped => Vec::new(),
        Some(false) if flipped => Vec::new(),
        Some(_) => all,
        None if flipped => all,
        None if lab.cat_state(ci) == ThreadState::NeedsYou => all.into_iter().filter(|x| waits(x)).collect(),
        None => Vec::new(),
    }
}

/// The threads drawn under their cats (they leave their projects' rows: one thread, one row).
pub fn nested_threads(lab: &Lab) -> Vec<String> {
    (0..lab.data.cats.len()).flat_map(|ci| clowder_shown(lab, ci).into_iter().map(|x| x.id.clone())).collect()
}

fn cat_words(st: ThreadState) -> &'static str {
    match st {
        ThreadState::NeedsYou => "Needs you",
        ThreadState::Failed => "Failed",
        ThreadState::Working => "Working",
        ThreadState::Done | ThreadState::Idle => "Napping",
    }
}

fn state_ink(t: &Theme, st: ThreadState) -> Color {
    match st {
        ThreadState::NeedsYou => t.c.warning.fg,
        ThreadState::Failed => t.c.danger.fg,
        ThreadState::Working => t.c.accent.fg,
        ThreadState::Done | ThreadState::Idle => t.ink_faint(),
    }
}

fn cat_group(t: &Theme, lab: &Lab, ci: usize, cat: &LabCat) -> El {
    let id = format!("cat:{}", cat.id);
    let selected = lab.is_selected(&id);
    let st = lab.cat_state(ci);
    let clowder = lab.clowder(ci).filter(|x| Lab::active(x)).count();
    let shown = clowder_shown(lab, ci);
    let open = !shown.is_empty();
    let ground = under(t, selected);
    // The face alone: the state is said once, at the row's right, with the same mark a thread's meta line uses (a ring round a 20
    // point face crowded the name and said the state twice).
    let face = portrait(t, &format!("lab-cat-{}-face", cat.id), &cat.face, &cat.name, ground);
    // The face is centred on the icon column, so the row's own inset is what is left of the column's half.
    let room = FACE;
    let centre = t.metrics.gap + t.control.icon_lg / 2.0;
    let pl = (centre - room / 2.0).max(0.0);
    let gap = (t.metrics.gap + t.control.icon_lg + t.metrics.gap) - pl - room;
    let words = cat_words(st);
    let mut r = row()
        .key(format!("lab-cat-{}", cat.id))
        .role("option")
        .label(cat.name.clone())
        .description(format!("{words}. {}", cat.purpose))
        .help(cat.purpose.clone())
        .focusable(true)
        .focus_selected(selected)
        .position_in_set(1, 1 + shown.len())
        .press_on_return()
        .w_full()
        .h(header(t))
        .pl(pl)
        .pr(t.metrics.gap)
        .gap(0.0)
        .center_y()
        .radius(t.radius.md)
        .round_as(t);
    if clowder > 0 {
        r = r.expanded(open);
    }
    let name = text(cat.name.clone()).key(format!("lab-cat-{}-name", cat.id)).font(weight(t.ty.sm, if selected { t.ty.semibold } else { t.ty.medium })).color(t.ink()).truncate().min_w(0.0).a11y_hidden();
    let mut r = skin(t, r, selected).child(face).child(el().w(gap.max(0.0))).child(name);
    if clowder > 0 {
        // The chevron folds the clowder (or, showing only what waits, opens the rest); the row itself selects the cat.
        let key = cat_key(&cat.id);
        let fold = row()
            .key(format!("lab-fold-cat-{}", cat.id))
            .role("button")
            .label(format!("{} {}'s threads", if shown.len() == clowder { "Hide" } else { "Show" }, cat.name))
            .focusable(false)
            .size(t.control.icon_lg + t.space.at(1.0), t.control.icon_lg + t.space.at(1.0))
            .ml(t.space.at(0.5))
            .center()
            .radius(t.radius.sm)
            .round_as(t)
            .child(chevron(t, !open))
            .on_press(Lab::fold_press(key));
        r = r.child(paint_state(fold, &t.mat.ghost, States::default()));
    }
    let ink = seen_on(state_ink(t, st), state_ink(t, st), ground, 4.5);
    let strong = matches!(st, ThreadState::NeedsYou | ThreadState::Failed);
    let mut state = row().key(format!("lab-cat-{}-state", cat.id)).gap(t.space.at(1.0)).center_y().a11y_hidden();
    let m = match st {
        ThreadState::Working => Some((Mark::Working, 10.0)),
        ThreadState::NeedsYou => Some((Mark::NeedsYou, MARK)),
        ThreadState::Failed => Some((Mark::Failed, MARK)),
        _ => None,
    };
    if let Some((m, size)) = m {
        state = state.child(crate::status_mark::glyph(t, m, size, ground));
    }
    state = state.child(text(words).font(weight(t.ty.xs, if strong { t.ty.medium } else { t.ty.regular })).color(ink));
    r = r.child(row().grow(1.0)).child(state);
    let r = r.on_press(Lab::select_press(id));
    // One list per cat: it, then its open clowder, as options of the same list (House's way).
    let mut g = col().key(format!("lab-a-cat-{}-group", cat.id)).role("listbox").label(cat.name.clone()).w_full().gap(t.space.at(ROW_GAP_STEPS)).child(r);
    if open {
        g = g.child(clowder_rows(t, lab, cat, &shown));
    }
    g
}

/// A cat's clowder under it, Yasir's way: a hairline down from the face's centre, the threads stepped in so their marks stand under
/// the cat's name.
fn clowder_rows(t: &Theme, lab: &Lab, cat: &LabCat, threads: &[&LabThread]) -> El {
    let centre = t.metrics.gap + t.control.icon_lg / 2.0;
    let mut list = col().key(format!("lab-a-cat-{}-clowder", cat.id)).w_full().gap(t.space.at(ROW_GAP_STEPS));
    // The cat is the list's first option; its threads follow it.
    let n = threads.len() + 1;
    for (i, th) in threads.iter().enumerate() {
        list = list.child(clowder_row(t, lab, th, i + 1, n));
    }
    // The rows start a step right of the line, so their pill does not cover it; their mark lands on the label column.
    let step = t.space.at(2.0);
    let line = el().w(1.0).h_full().fill(t.c.line).a11y_hidden();
    row().w_full().child(el().w(centre - 0.5)).child(line).child(col().grow(1.0).min_w(0.0).ml(step - 0.5).child(list))
}

fn clowder_row(t: &Theme, lab: &Lab, th: &LabThread, i: usize, n: usize) -> El {
    let selected = lab.is_selected(&th.id);
    let ground = under(t, selected);
    let centre = t.metrics.gap + t.control.icon_lg / 2.0;
    let step = t.space.at(2.0);
    // The row starts at centre + step from the body's edge; the mark's slot should start on the label column.
    let pl = (label_x(t) - pad(t)) - (centre + step);
    let r = row()
        .key(format!("lab-{}", th.id))
        .role("option")
        .label(th.title.clone())
        .description(spoken(th))
        .focusable(true)
        .position_in_set(i + 1, n)
        .focus_selected(selected)
        .press_on_return()
        .w_full()
        .h(QUIET)
        .pl(pl.max(0.0))
        .pr(t.metrics.gap)
        .gap(t.space.at(1.5))
        .center_y()
        .radius(t.radius.md)
        .round_as(t);
    let title = text(th.title.clone()).key(format!("lab-{}-title", th.id)).font(weight(t.ty.sm, if th.unread { t.ty.semibold } else { t.ty.regular })).color(t.ink()).truncate().grow(1.0).min_w(0.0).a11y_hidden();
    skin(t, r, selected)
        .child(row().key(format!("lab-{}-mark", th.id)).size(SLOT, SLOT).center().child(crate::status_mark::glyph(t, mark(th), MARK, ground)))
        .child(title)
        .child(text(age(th.age_min)).font(tabular(t.ty.xs)).color(t.ink_faint()).a11y_hidden())
        .on_press(Lab::select_press(th.id.clone()))
}

thread_local! {
    /// The illustrations scaled once per face and size.
    static ART: RefCell<HashMap<(String, u32), Option<Pixels>>> = RefCell::new(HashMap::new());
}

/// A face's illustration at `size` (the app bundle's copy, else the repository's), or `None` for the drawn face.
fn picture(face: &str, size: f32) -> Option<Pixels> {
    let key = (face.to_owned(), (size * 2.0).round() as u32);
    if let Some(hit) = ART.with(|a| a.borrow().get(&key).cloned()) {
        return hit;
    }
    let mut dirs = Vec::new();
    if let Some(contents) = std::env::current_exe().ok().and_then(|exe| exe.parent().and_then(|m| m.parent()).map(std::path::Path::to_path_buf)) {
        dirs.push(contents.join("Resources").join("cats"));
    }
    dirs.push(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets").join("cats"));
    let made = crate::faces::scaled_picture(&dirs, face, size).map(|img| {
        let (w, h) = img.dimensions();
        let p = Pixels::new();
        p.set(w, h, img.into_raw());
        p
    });
    ART.with(|a| a.borrow_mut().insert(key, made.clone()));
    made
}

/// A cat's face: the tile `faces::portrait` draws (the illustration on its ground), with no ring or dot (the row says the state).
fn portrait(t: &Theme, key: &str, face: &str, name: &str, ground: Color) -> El {
    let px = picture(face, FACE);
    let p = Portrait::new(key, name, FACE).ground(hex(crate::faces::coat(face).ground)).ringed(false).under(ground).decorative(true);
    match &px {
        Some(px) => p.image(px).build(t),
        None => p.face(crate::faces::drawing(face, FACE)).build(t),
    }
}

// ---------------------------------------------------------------------------------------------------------------------------------
// Projects

fn projects_section(t: &Theme, lab: &Lab) -> El {
    let folded = lab.is_folded(&projects_key(), false);
    let mut sec = section(t, "projects", "Projects", section_head(t, "projects", "Projects", folded, lab.data.projects.len()));
    if folded {
        return sec;
    }
    if lab.data.projects.is_empty() {
        return sec.child(hint(t, "lab-a-projects-none", "Add a folder to start threads in it."));
    }
    // Threads shown under an open cat are not repeated in their project.
    let nested = nested_threads(lab);
    let mut groups = col().key("lab-a-projects").role("list").label("Projects").w_full().gap(t.space.at(SECTION_GAP_STEPS)).focus_group();
    for pi in 0..lab.data.projects.len() {
        groups = groups.child(project(t, lab, pi, &nested));
    }
    sec = sec.child(groups);
    sec
}

/// Needs you first, then failed, working, unread, then the rest; the newest first within each.
fn urgency(th: &LabThread) -> u8 {
    match th.state {
        ThreadState::NeedsYou => 0,
        ThreadState::Failed => 1,
        ThreadState::Working => 2,
        _ if th.unread => 3,
        _ => 4,
    }
}

/// Project `pi`'s threads in the rows, in their order ([`urgency`], then the newest), less those drawn under their cat.
pub fn rows_of<'a>(lab: &'a Lab, pi: usize, nested: &[String]) -> Vec<&'a LabThread> {
    let mut active: Vec<&LabThread> = lab.threads_in(pi).filter(|x| Lab::active(x) && !nested.contains(&x.id)).collect();
    active.sort_by_key(|x| (urgency(x), x.age_min));
    active
}

/// How many of a project's rows show at rest: those that wait on the person (needs you, failed), at most [`ROWS`], else its one
/// most pressing row (working, then unread, then the newest). The rest wait behind "N more", so a power user sees every project at a
/// glance: at 1280 by 800 at least three projects and their first rows sit above the usage card (tested).
pub fn at_rest(rows: &[&LabThread]) -> usize {
    rows.iter().filter(|x| waits(x)).count().clamp(1, ROWS).min(rows.len())
}

fn project(t: &Theme, lab: &Lab, pi: usize, nested: &[String]) -> El {
    let p = &lab.data.projects[pi];
    let key = project_key(&p.id);
    // Element keys say "project-<id>" (a colon in a key reads as a key path); the fold key keeps the lab's "project:<id>".
    let pid = &p.id;
    let folded = lab.is_folded(&key, false);
    let all: Vec<&LabThread> = lab.threads_in(pi).collect();
    let active = rows_of(lab, pi, nested);
    let snoozed = all.iter().filter(|x| x.snoozed.is_some()).count();
    let settled = all.iter().filter(|x| x.settled).count();
    let needs = all.iter().filter(|x| x.state == ThreadState::NeedsYou && Lab::active(x)).count();
    let n_active = all.iter().filter(|x| Lab::active(x)).count();
    let ground = panel_bg(t);
    let hue = Lab::hue(t, p.hue, ground);
    let mut head = row()
        .key(format!("lab-project-{pid}"))
        .role("button")
        .label(p.name.clone())
        .description(format!("{n_active} threads{}", if needs > 0 { format!(", {needs} need you") } else { String::new() }))
        .expanded(!folded)
        .focusable(true)
        .w_full()
        .h(header(t))
        .pl(t.metrics.gap)
        .pr(t.metrics.gap)
        .gap(t.metrics.gap)
        .center_y()
        .radius(t.radius.md)
        .round_as(t);
    head = label_skin(t, head)
        .child(row().key(format!("lab-project-{pid}-mark")).size(t.control.icon_lg, t.control.icon_lg).center().child(glyph(&crate::ui::icons::FOLDER, t.control.icon_lg, hue)))
        .child(
            row()
                .grow(1.0)
                .min_w(0.0)
                .gap(t.space.at(1.0))
                .center_y()
                .child(text(p.name.clone()).key(format!("lab-project-{pid}-name")).font(weight(t.ty.sm, t.ty.medium)).color(t.ink()).truncate().shrink().min_w(0.0).a11y_hidden())
                .child(chevron(t, folded)),
        );
    // Folded, the project still says when something inside waits: the one amber dot.
    if folded && needs > 0 {
        head = head.child(amber_dot(t, format!("lab-project-{pid}-dot"), ground));
    }
    head = head.child(count(t, format!("lab-project-{pid}-count"), n_active)).on_press(Lab::fold_press(key.clone()));
    let mut g = col().key(format!("lab-project-{pid}-section")).role("group").label(p.name.clone()).w_full().gap(t.space.at(ROW_GAP_STEPS)).child(head);
    if folded {
        return g;
    }
    let more_open = lab.flipped.contains(&more_key(&p.id));
    let shelf_open = lab.flipped.contains(&shelf_key(&p.id));
    let rest = at_rest(&active);
    let shown = if more_open { active.len() } else { rest };
    let hidden = active.len() - shown;
    let mut rows: Vec<&LabThread> = active[..shown].to_vec();
    let shelved: Vec<&LabThread> = all.iter().copied().filter(|x| !Lab::active(x)).collect();
    if shelf_open {
        rows.extend(shelved.iter().copied());
    }
    if rows.is_empty() && shelved.is_empty() {
        return g.child(hint(t, &format!("lab-project-{pid}-none"), "No threads yet. Press \u{2318}N to start one."));
    }
    let n = rows.len();
    let mut list = col().key(format!("lab-project-{pid}-list")).role("listbox").label(format!("Threads in {}", p.name)).w_full().gap(t.space.at(ROW_GAP_STEPS)).focus_group();
    for (i, th) in rows.into_iter().enumerate() {
        list = list.child(thread_row(t, lab, th, i, n));
    }
    g = g.child(list);
    if let Some(q) = quiet_line(t, &p.id, hidden, more_open && active.len() > rest, snoozed, settled, shelf_open) {
        g = g.child(q);
    }
    g
}

/// The project's last line, in the faint ink on the label column: "4 more" (or "Show fewer"), then "3 snoozed · 12 settled", each
/// its own press. None when there is nothing to say.
fn quiet_line(t: &Theme, id: &str, hidden: usize, fewer: bool, snoozed: usize, settled: usize, shelf_open: bool) -> Option<El> {
    let mut parts: Vec<El> = Vec::new();
    let link = |key: String, words: String, said: String, press: String| {
        let r = row().key(key).role("button").label(said).focusable(true).h(QUIET).px(t.space.at(1.0)).center_y().radius(t.radius.sm).round_as(t);
        paint_state(r, &t.mat.ghost, States::default()).child(text(words).font(tabular(t.ty.xs)).color(t.ink_faint()).a11y_hidden()).on_press(Lab::fold_press(press))
    };
    if hidden > 0 {
        parts.push(link(format!("lab-project-{id}-more"), format!("{hidden} more"), format!("Show {hidden} more threads"), more_key(id)));
    } else if fewer {
        parts.push(link(format!("lab-project-{id}-more"), "Show fewer".to_owned(), "Show fewer threads".to_owned(), more_key(id)));
    }
    let shelf: Vec<String> = [(snoozed, "snoozed"), (settled, "settled")].iter().filter(|(n, _)| *n > 0).map(|(n, w)| format!("{n} {w}")).collect();
    if !shelf.is_empty() {
        let words = shelf.join(" \u{b7} ");
        let said = format!("{} {words}", if shelf_open { "Hide" } else { "Show" });
        parts.push(link(format!("lab-project-{id}-shelf"), if shelf_open { format!("Hide {words}") } else { words }, said, shelf_key(id)));
    }
    if parts.is_empty() {
        return None;
    }
    // The words start on the label column (each link has a step of its own padding).
    let mut r = row().key(format!("lab-project-{id}-quiet")).w_full().pl(label_x(t) - pad(t) - t.space.at(1.0)).gap(0.0).center_y();
    for (i, p) in parts.into_iter().enumerate() {
        if i > 0 {
            r = r.child(text("\u{b7}").font(t.ty.xs).color(t.ink_faint()).a11y_hidden());
        }
        r = r.child(p);
    }
    Some(r)
}

/// The status mark of a lab thread.
fn mark(th: &LabThread) -> Mark {
    match th.state {
        ThreadState::Working => Mark::Working,
        ThreadState::NeedsYou => Mark::NeedsYou,
        ThreadState::Failed => Mark::Failed,
        ThreadState::Done => Mark::Done,
        ThreadState::Idle => Mark::Idle,
    }
}

fn status_word(th: &LabThread) -> Option<&'static str> {
    match th.state {
        ThreadState::Working => Some("Working"),
        ThreadState::NeedsYou => Some("Needs you"),
        ThreadState::Failed => Some("Failed"),
        ThreadState::Done => Some("Done"),
        ThreadState::Idle => None,
    }
}

fn pr_words(pr: &super::Pr) -> String {
    match pr.state {
        PrState::Open => format!("#{}", pr.number),
        PrState::Draft => format!("#{} draft", pr.number),
        PrState::Merged => format!("#{} merged", pr.number),
        PrState::Closed => format!("#{} closed", pr.number),
    }
}

/// What a row says to assistive technology after its title.
fn spoken(th: &LabThread) -> String {
    let mut parts: Vec<String> = Vec::new();
    if th.unread {
        parts.push("Unread".to_owned());
    }
    if let Some(when) = &th.snoozed {
        parts.push(format!("Snoozed until {when}"));
    } else if th.settled {
        parts.push("Settled".to_owned());
    } else if let Some(w) = status_word(th) {
        parts.push(w.to_owned());
    }
    parts.push(age(th.age_min));
    match (&th.pr, &th.place) {
        (Some(pr), _) => parts.push(format!("pull request {}", pr_words(pr))),
        (None, Place::OwnCopy(b) | Place::Branch(b)) => parts.push(format!("on {b}")),
        (None, Place::Folder) => {}
    }
    if th.kittens > 0 {
        parts.push(if th.kittens == 1 { "1 kitten".to_owned() } else { format!("{} kittens", th.kittens) });
    }
    parts.join(", ")
}

/// A thread's two-line row: the unread dot on the icon column, the title on the label column, and under it the meta line: status
/// word · age · branch or pull request · kittens.
fn thread_row(t: &Theme, lab: &Lab, th: &LabThread, i: usize, n: usize) -> El {
    let selected = lab.is_selected(&th.id);
    let ground = under(t, selected);
    let r = row()
        .key(format!("lab-{}", th.id))
        .role("option")
        .label(th.title.clone())
        .help(th.title.clone())
        .description(spoken(th))
        .focusable(true)
        .position_in_set(i + 1, n)
        .focus_selected(selected)
        .press_on_return()
        .w_full()
        .h(row_2(t))
        .pl(t.metrics.gap)
        .pr(t.metrics.gap)
        .gap(t.metrics.gap)
        .center_y()
        .radius(t.radius.lg)
        .round_as(t);
    // The dot sits on the title's line, centred on the icon column.
    let title_h = t.ty.sm.line_height;
    let words_h = title_h + LINE_GAP + t.ty.xs.line_height;
    let top = (row_2(t) - words_h) / 2.0 + (title_h - DOT) / 2.0;
    let mut lead = col().key(format!("lab-{}-lead", th.id)).w(t.control.icon_lg).h_full().items_center();
    if th.unread {
        let c = seen_on(t.identity().solid, t.identity().fg, ground, DOT_CONTRAST);
        lead = lead.child(el().key(format!("lab-{}-unread", th.id)).size(DOT, DOT).mt(top).radius(DOT / 2.0).fill(c).a11y_hidden());
    }
    let title = text(th.title.clone()).key(format!("lab-{}-title", th.id)).font(weight(t.ty.sm, if th.unread { t.ty.semibold } else { t.ty.regular })).color(t.ink()).truncate().w_full().min_w(0.0).a11y_hidden();
    let words = col().grow(1.0).min_w(0.0).gap(LINE_GAP).child(title).child(meta(t, th, ground));
    skin(t, r, selected).child(lead).child(words).on_press(Lab::select_press(th.id.clone()))
}

/// The gap between a two-line row's lines (House's).
const LINE_GAP: f32 = 2.0;
/// A small glyph in the meta line: the xs step's cap height and a little.
const META_ICON: f32 = 12.0;

fn meta(t: &Theme, th: &LabThread, ground: Color) -> El {
    let quiet = t.ink_muted();
    let faint = t.ink_faint();
    let xs = tabular(t.ty.xs);
    let mut parts: Vec<El> = Vec::new();
    // The state first, so a glance down the left edge finds what needs the person.
    if let Some(when) = &th.snoozed {
        parts.push(row().gap(t.space.at(1.0)).center_y().child(glyph(&crate::icons::MOON, META_ICON, quiet)).child(text(format!("Until {when}")).font(xs).color(quiet)));
    } else if th.settled {
        parts.push(row().gap(t.space.at(1.0)).center_y().child(glyph(&crate::icons::ARCHIVE_BOX, META_ICON, quiet)).child(text("Settled").font(xs).color(quiet)));
    } else if let Some(w) = status_word(th).filter(|_| th.state != ThreadState::Done) {
        let ink = match th.state {
            ThreadState::NeedsYou => seen_on(t.c.warning.fg, t.c.warning.fg, ground, 4.5),
            ThreadState::Failed => seen_on(t.c.danger.fg, t.c.danger.fg, ground, 4.5),
            ThreadState::Working => seen_on(t.c.accent.fg, t.c.accent.fg, ground, 4.5),
            _ => quiet,
        };
        let strong = matches!(th.state, ThreadState::NeedsYou | ThreadState::Failed);
        parts.push(
            row()
                .key(format!("lab-{}-state", th.id))
                .gap(t.space.at(1.0))
                .center_y()
                .child(crate::status_mark::glyph(t, mark(th), if th.state == ThreadState::Working { 10.0 } else { MARK }, ground))
                .child(text(w).font(weight(t.ty.xs, if strong { t.ty.medium } else { t.ty.regular })).color(ink)),
        );
    }
    // Done is the usual state, so it is only its tick before the age (a "Done" on most rows was noise; the row says it in words).
    let mut when = row().key(format!("lab-{}-age", th.id)).gap(t.space.at(1.0)).center_y();
    if th.state == ThreadState::Done && Lab::active(th) {
        when = when.child(row().key(format!("lab-{}-state", th.id)).child(crate::status_mark::glyph(t, Mark::Done, META_ICON, ground)));
    }
    parts.push(when.child(text(age(th.age_min)).font(xs).color(faint)));
    let mut place: Option<El> = None;
    if let Some(pr) = &th.pr {
        let icon = if pr.state == PrState::Merged { &crate::icons::MERGED } else { &crate::icons::PULL_REQUEST };
        let ink = if pr.state == PrState::Closed { faint } else { quiet };
        parts.push(row().key(format!("lab-{}-pr", th.id)).gap(t.space.at(0.75)).center_y().child(glyph(icon, META_ICON, ink)).child(text(pr_words(pr)).font(xs).color(ink)));
    } else if let Place::OwnCopy(b) | Place::Branch(b) = &th.place {
        place = Some(row().key(format!("lab-{}-branch", th.id)).gap(t.space.at(0.75)).center_y().min_w(0.0).shrink().child(glyph(&crate::icons::BRANCH, META_ICON, faint)).child(text(b.clone()).font(xs).color(faint).truncate().min_w(0.0).shrink()));
    }
    let kittens = (th.kittens > 0).then(|| row().key(format!("lab-{}-kittens", th.id)).gap(t.space.at(0.75)).center_y().child(glyph(&crate::icons::PAW, META_ICON, quiet)).child(text(th.kittens.to_string()).font(xs).color(quiet)));
    let mut m = row().w_full().min_w(0.0).gap(t.space.at(1.5)).center_y().a11y_hidden();
    let dot = || text("\u{b7}").font(t.ty.xs).color(faint);
    let mut first = true;
    for p in parts {
        if !first {
            m = m.child(dot());
        }
        first = false;
        m = m.child(p);
    }
    // The branch gives way first; the kittens never do.
    if let Some(p) = place {
        m = m.child(dot()).child(p);
    }
    if let Some(k) = kittens {
        m = m.child(dot()).child(k);
    }
    m
}

// ---------------------------------------------------------------------------------------------------------------------------------
// The empty state and the foot

/// Nothing yet: one short paragraph and the one thing to do, on the header's x.
fn empty_state(t: &Theme) -> El {
    let add = Button::new("lab-a-add-project", "Add project…").variant(ButtonVariant::Secondary).size(Size::Sm).icon(&crate::icons::FOLDER_PLUS).on_press(Lab::select_press("add-project")).build(t);
    col()
        .key("lab-a-empty")
        .w_full()
        .pt(t.space.at(GROUP_GAP_STEPS))
        .px(t.metrics.gap)
        .gap(t.space.at(2.0))
        .child(text("Start with a project").font(weight(t.ty.sm, t.ty.semibold)).color(t.ink()))
        .child(text("Add a folder and start a thread in it. Its threads gather here, and so do your cats, the agents that keep a job.").font(t.ty.xs).color(t.ink_muted()).wrap().min_w(0.0))
        .child(row().pt(t.space.at(1.0)).child(add))
}

/// The foot: the five-hour usage card (the lab's numbers are made up), then Settings and Help.
fn foot(t: &Theme, lab: &Lab) -> El {
    let (used, resets) = (0.62_f32, "17:00");
    let selected = lab.is_selected("usage-card");
    let ink = if used >= 0.8 { t.c.warning.fg } else { t.ink_muted() };
    let pct = format!("{}%", (used * 100.0).round());
    let bar = crate::view::well(t, row().key("lab-a-usage-bar").grow(1.0).h(4.0).radius(2.0)).child(el().w_frac(used).h(4.0).radius(2.0).fill(ink)).a11y_hidden();
    let card = col()
        .key("lab-a-usage")
        .role("button")
        .label("Five-hour limit")
        .description(format!("{pct} used, resets at {resets}"))
        .focusable(true)
        .w_full()
        .padding(t.metrics.gap)
        .gap(t.space.at(1.5))
        .radius(t.radius.lg)
        .round_as(t)
        .child(
            row()
                .w_full()
                .center_y()
                .child(text("Five-hour limit").key("lab-a-usage-title").font(weight(t.ty.sm, t.ty.medium)).color(t.ink()).grow(1.0).a11y_hidden())
                .child(text(format!("Resets {resets}")).font(tabular(t.ty.xs)).color(t.ink_faint()).a11y_hidden()),
        )
        .child(row().w_full().gap(t.space.at(2.0)).center_y().child(bar).child(text(pct).font(tabular(t.ty.xs)).color(t.ink_muted()).a11y_hidden()))
        .on_press(Lab::select_press("usage-card"));
    // A card on the card: a step lighter than the panel (in dark lifted toward white, never sunk below it) and one hairline.
    let fill = if selected { under(t, true) } else if t.dark { rune_ui_style::mix(panel_bg(t), Color::WHITE, 0.045) } else { t.c.floating.bg };
    let edge = if t.dark { Color::WHITE.alpha(0.08) } else { Color::BLACK.alpha(0.07) };
    let card = paint_state(card, &t.mat.row, States::default()).fill(fill).border(1.0, edge);
    let settings = nav_row(t, lab, "settings", "Settings", &crate::ui::icons::GEAR, None, String::new(), foot_row(t));
    let help = nav_row(t, lab, "help", "Help", &crate::icons::HELP, None, String::new(), foot_row(t));
    // The foot keeps the lists' room: Settings and Help share one row (each half keeps its icon on a column).
    col()
        .key("lab-a-foot")
        .w_full()
        .px(pad(t))
        .pt(t.space.at(2.0))
        .pb(pad(t))
        .gap(t.space.at(ROW_GAP_STEPS))
        // The one line in the sidebar: where the lists scroll under the foot.
        .border_sides([1.0, 0.0, 0.0, 0.0], t.c.line)
        .child(card)
        .child(row().key("lab-a-foot-row").w_full().gap(t.space.at(ROW_GAP_STEPS)).child(row().w_frac(0.5).child(settings)).child(row().grow(1.0).child(help)))
}
