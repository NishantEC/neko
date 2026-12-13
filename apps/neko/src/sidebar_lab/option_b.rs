//! Option B of the Sidebar lab, "Project cards" (after the Tembo reference; the brief is in `mod.rs` and the private options.md).
//!
//! In House's floating card, from the top:
//!
//! - **The band** (the lights' room, Search, Hide sidebar), then **the top bar**: "Home" and four icon buttons at its right: Needs
//!   you (an amber dot while anything waits), Briefing (a blue dot while anything is unread), Filter (only the threads that need a
//!   look: needs you, failed, working) and New thread (+).
//! - **The cats strip:** every cat's illustrated face (28 points) in a row that scrolls sideways when they do not fit, each in its
//!   state (the turning ring while it works, an amber or red dot), named in its tooltip ("miso · needs you"). Pressing a face opens its
//!   clowder as a card above the projects.
//! - **Projects as cards:** each project a rounded tile a step lifted from the sidebar's card: a folder tinted in the project's hue,
//!   its name, a chevron that folds the card, an amber count while something in it waits; then its three threads that matter most
//!   (needs you, failed, working, then the newest) and "and 12 more", which opens the rest of the card.
//! - **A thread row** is two lines: the title (semibold while unread), then the meta line: the status word in its colour · the age
//!   · the pull request's icon and number · the kittens. A blue dot left of the title says unread; under the pointer a drag handle
//!   takes the dot's place (it does nothing yet: the lab only shows it).
//! - **One quiet line** counts what is out of the cards: snoozed and settled threads.
//! - **Recent:** the six newest threads not already in an open card, each with a small project chip.
//! - **The foot:** the workspace switcher row (Neko's mark, "Neko · 3 running", the up-down chevron).
//!
//! **Filipiuk's rule:** every section header's text starts at the icons' x ([`ICON_X`] from the card's left edge): "Home", the
//! cats' faces, each card's folder, each row's unread dot, "Recent", the quiet line's icons and the foot's mark. The hover and
//! selected washes reach further left than that, 8 points past it. `tests/lab_option_b.rs` measures it in the laid-out tree.
//!
//! A press changes only the lab ([`Lab::select_press`], [`Lab::fold_press`], [`Lab::press`]); nothing here reaches the daemon.
//! The open state of B's own folds (a card's "more", the filter, an open clowder) lives in the lab's flipped folds, keyed `b-…`.

use rune::{Color, El, col, el, row, text};
use rune_ui_style::{tabular, weight};

use super::{Lab, LabThread, Preset, PrState, ThreadState, age};
use crate::state::App;
use crate::ui::base::{Delta, Shape, States, Theme, glyph, paint_state};
use crate::ui::portrait::{Activity, DOT_CONTRAST, Portrait, seen_on};

/// How far the sections sit in from the card's edge.
const BODY_X: f32 = 8.0;
/// How far a row sits in from a tile's edge (and the Recent rows from the body's): its wash runs this far past the icons.
const ROW_INSET: f32 = 4.0;
/// A row's own padding before its lead slot.
const ROW_PL: f32 = 8.0;
/// Where every icon, and every section header's text, starts, from the card's left edge.
pub const ICON_X: f32 = BODY_X + ROW_INSET + ROW_PL;
/// The lead slot (unread dot, drag handle, folder): the status mark's slot.
const SLOT: f32 = crate::status_mark::SLOT;
/// The gap after the lead slot: titles and names start at `ICON_X + SLOT + LEAD_GAP`.
const LEAD_GAP: f32 = 8.0;
/// How far down a two-line row its lead sits: on the title's line.
const LEAD_TOP: f32 = 9.0;
/// A cat's face in the strip.
const FACE: f32 = 28.0;
/// The icons on a row's meta line.
const META_ICON: f32 = 12.0;
/// Rows a card shows before "and N more".
pub const CARD_ROWS: usize = 3;
/// Rows Recent shows.
pub const RECENT_ROWS: usize = 6;
/// Rows an open card shows at most (Extreme has 25 a project; a card never grows past this).
const CARD_MAX: usize = 25;

/// The fold keys B keeps in the lab.
pub fn more_key(project_id: &str) -> String {
    format!("b-more:{project_id}")
}
pub fn clowder_key(cat_id: &str) -> String {
    format!("b-cat:{cat_id}")
}
pub const FILTER_KEY: &str = "b-filter";
pub const RECENT_KEY: &str = "b-recent";

/// The whole sidebar for option B: the floating card, fed by `lab`'s data.
pub fn view(_s: &App, t: &Theme, lab: &Lab, lights: f32, _layer: &mut Vec<El>) -> El {
    let filter = lab.flipped.contains(FILTER_KEY);
    let mut body = col().key("lab-b-body").w_full().pb(t.space.at(4.0));
    if filter {
        body = body.child(filter_line(t));
    }
    if !lab.data.cats.is_empty() {
        body = body.child(cats_strip(t, lab));
    }
    if lab.data.projects.is_empty() {
        body = body.child(empty_state(t));
    } else {
        let mut shown_in_cards: Vec<&str> = Vec::new();
        let mut cards = col().key("lab-b-cards").role("list").label("Projects").w_full().px(BODY_X).gap(t.space.at(2.0)).focus_group();
        for (ci, c) in lab.data.cats.iter().enumerate() {
            if lab.flipped.contains(&clowder_key(&c.id)) {
                cards = cards.child(clowder_card(t, lab, ci));
            }
        }
        let mut any = false;
        for pi in 0..lab.data.projects.len() {
            if let Some((card, ids)) = project_card(t, lab, pi, filter) {
                cards = cards.child(card);
                shown_in_cards.extend(ids);
                any = true;
            }
        }
        if !any && filter {
            cards = cards.child(row().key("lab-b-filter-none").w_full().h(crate::sidebar::row_1(t)).pl(ICON_X - BODY_X).center_y().child(text("Nothing needs a look").font(t.ty.sm).color(t.ink_faint())));
        }
        body = body.child(cards.mt(t.space.at(if lab.data.cats.is_empty() { 1.0 } else { 3.0 })));
        if let Some(q) = quiet_line(t, lab) {
            body = body.child(q);
        }
        if let Some(r) = recent(t, lab, &shown_in_cards, filter) {
            body = body.child(r);
        }
    }
    let list = col().key("lab-b-scroll").w_full().grow(1.0).min_h(0.0).scroll(rune::ScrollSpec { stick_bottom: false }).scroll_edge_fade(24.0).child(body);
    let column = col().key("sidebar").role("navigation").label("Sidebar").w_full().h_full().child(super::band(t, lights)).child(top_bar(t, lab, filter)).child(list).child(foot(t, lab));
    crate::sidebar::panel(t, column)
}

/// The tile's fill: a step lifted from the sidebar's card (lighter in light, toward white in dark).
pub fn tile_bg(t: &Theme) -> Color {
    let panel = crate::sidebar::panel_bg(t);
    if t.dark { rune_ui_style::mix(panel, Color::WHITE, 0.045) } else { rune_ui_style::mix(panel, Color::WHITE, 0.55) }
}

fn tile_edge(t: &Theme) -> Color {
    if t.dark { Color::WHITE.alpha(0.05) } else { Color::BLACK.alpha(0.05) }
}

/// A label's material: the row's focus ring for the keys, no wash under the pointer (a header is not a row).
fn label_mat(t: &Theme) -> rune_ui_style::Material {
    let mut m = t.mat.row.clone();
    m.hover = Delta::new();
    m.pressed = Delta::new();
    m
}

/// Home and its four buttons.
fn top_bar(t: &Theme, lab: &Lab, filter: bool) -> El {
    let needs = lab.data.threads.iter().filter(|x| x.state == ThreadState::NeedsYou).count();
    let unread = lab.data.threads.iter().filter(|x| x.unread).count();
    let amber = seen_on(t.c.warning.solid, t.c.warning.fg, crate::sidebar::panel_bg(t), DOT_CONTRAST);
    let blue = unread_ink(t, crate::sidebar::panel_bg(t));
    let needs_b = icon_button(t, "lab-b-needs-you", if needs == 0 { "Needs you".to_owned() } else { format!("Needs you, {needs} waiting") }, &crate::ui::icons::INBOX, lab.is_selected("needs-you"), (needs > 0).then_some(amber), Lab::select_press("needs-you"));
    let needs_b = crate::ui::tooltip::Tooltip::new(if needs == 0 { "Needs you".to_owned() } else { format!("Needs you · {needs} waiting") }).keys("⌘2").wrap(needs_b);
    let brief = icon_button(t, "lab-b-briefing", if unread == 0 { "Briefing".to_owned() } else { format!("Briefing, {unread} unread") }, &crate::icons::BRIEFING, lab.is_selected("briefing"), (unread > 0).then_some(blue), Lab::select_press("briefing"));
    let brief = crate::ui::tooltip::Tooltip::new(if unread == 0 { "Briefing".to_owned() } else { format!("Briefing · {unread} unread") }).keys("⌘4").wrap(brief);
    let filt = icon_button(t, "lab-b-filter", "Show only what needs a look".to_owned(), &crate::icons::FILTER, filter, None, Lab::fold_press(FILTER_KEY));
    let filt = crate::ui::tooltip::Tooltip::new(if filter { "Show everything" } else { "Show only what needs a look" }).wrap(filt.checked(filter));
    let new = icon_button(t, "lab-b-new", "New thread".to_owned(), &crate::ui::icons::PLUS, lab.is_selected("new-thread"), None, Lab::select_press("new-thread"));
    let new = crate::ui::tooltip::Tooltip::new("New thread").keys("⌘N").wrap(new);
    row()
        .key("lab-b-top")
        .w_full()
        .h(crate::sidebar::row_1(t))
        .pl(ICON_X)
        .pr(BODY_X)
        .center_y()
        .child(text("Home").key("lab-b-home").role("heading").level(2).font(weight(t.ty.base, t.ty.semibold)).color(t.ink()).grow(1.0))
        .child(needs_b)
        .child(brief)
        .child(filt)
        .child(new)
}

/// A ghost icon button a control high, with an optional dot badge at its top right (ringed in the panel's colour).
fn icon_button(t: &Theme, key: &str, name: String, icon: &'static rune::Icon, on: bool, dot: Option<Color>, press: impl Fn(&mut App) + 'static) -> El {
    let h = t.control.sm;
    let ink = if on { t.ink() } else { t.ink_muted() };
    let mut face = row().key(key.to_owned()).role("button").label(name).focusable(true).size(h, h).center().radius(rune_ui_style::Radius::fit(t.radius.md, h)).round_as(t);
    face = paint_state(face, &t.mat.ghost, States { selected: on, ..States::default() }).child(glyph(icon, t.control.icon, ink));
    if let Some(c) = dot {
        let d = 7.0;
        face = face.child(el().key(format!("{key}-dot")).size(d, d).radius(d / 2.0).fill(c).box_shadow(rune::Shadow { spread: 1.5, color: crate::sidebar::panel_bg(t), ..rune::Shadow::default() }).absolute(h - d - 6.0, 6.0).a11y_hidden());
    }
    face.on_press(press)
}

/// The unread dot's blue (the lab's blue hue: the theme's `info` is the identity teal, which says "working" here).
fn unread_ink(t: &Theme, under: Color) -> Color {
    Lab::hue(t, 1, under)
}

/// The line under the top bar while the filter is on, with a way back.
fn filter_line(t: &Theme) -> El {
    row()
        .key("lab-b-filter-line")
        .w_full()
        .h(28.0)
        .pl(ICON_X)
        .pr(BODY_X + ROW_INSET)
        .gap(t.space.at(1.5))
        .center_y()
        .child(text("Needs you, failed and working").font(t.ty.xs).color(t.ink_muted()).grow(1.0).truncate().min_w(0.0))
        .child(paint_state(row().key("lab-b-filter-clear").role("button").label("Show everything").focusable(true).h(22.0).px(t.space.at(1.5)).center_y().radius(t.radius.sm).round_as(t), &t.mat.ghost, States::default()).child(text("Show all").font(weight(t.ty.xs, t.ty.medium)).color(t.ink_muted()).a11y_hidden()).on_press(Lab::fold_press(FILTER_KEY)))
}

/// A cat's state in the strip, and its words.
fn cat_activity(st: ThreadState) -> (Activity, &'static str) {
    match st {
        ThreadState::NeedsYou => (Activity::NeedsYou, "needs you"),
        ThreadState::Failed => (Activity::Failed, "failed"),
        ThreadState::Working => (Activity::Working, "working"),
        _ => (Activity::None, "napping"),
    }
}

/// A cat's portrait in its state: the illustrated face (`crate::faces`) in rune-ui's Portrait, ringed while it works, a dot when it
/// needs the person or failed. `under`: the surface it sits on.
fn face(t: &Theme, key: &str, face: &str, size: f32, a: Activity, ringed: bool, under: Color) -> El {
    let inner = crate::faces::portrait(t, &format!("{key}-art"), face, size);
    Portrait::new(key, crate::faces::words(face), size).ground(rune_ui_style::hex(crate::faces::coat(face).ground)).face(inner).state(a).ringed(ringed).under(under).decorative(true).build(t)
}

/// The cats: a face each, scrolling sideways when they do not fit.
fn cats_strip(t: &Theme, lab: &Lab) -> El {
    let under = crate::sidebar::panel_bg(t);
    let ring = crate::faces::ringed(FACE);
    let room = (ring - FACE) / 2.0;
    let mut faces = row().key("lab-b-cats").role("list").label("Cats").gap(0.0).pl(ICON_X - room).pr(BODY_X).focus_group();
    for (ci, c) in lab.data.cats.iter().enumerate() {
        let (a, words) = cat_activity(lab.cat_state(ci));
        let open = lab.flipped.contains(&clowder_key(&c.id));
        let key = format!("lab-b-cat-{}", c.id);
        let id = c.id.clone();
        let mut b = row()
            .key(key.clone())
            .role("button")
            .label(c.name.clone())
            .description(format!("{words}. {}", c.purpose))
            .expanded(open)
            .focusable(true)
            .size(ring, ring)
            .center()
            .radius(ring / 2.0);
        b = paint_state(b, &t.mat.ghost, States { selected: open, ..States::default() });
        let b = b
            .child(face(t, &format!("{key}-face"), &c.face, FACE, a, true, under))
            .on_press(Lab::press(move |l: &mut Lab| {
                l.toggle_fold(&clowder_key(&id));
                l.selected = Some(format!("cat:{id}"));
            }));
        faces = faces.child(crate::ui::tooltip::Tooltip::new(format!("{} · {words}", c.name)).wrap(b));
    }
    row().key("lab-b-cats-strip").w_full().scroll_x().scroll_edge_fade(16.0).child(faces)
}

/// The threads that lead a card: those that need a look first (needs you, failed, working), then the newest.
fn rank(t: &LabThread) -> (u8, u32) {
    let r = match t.state {
        ThreadState::NeedsYou => 0,
        ThreadState::Failed => 1,
        ThreadState::Working => 2,
        _ => 3,
    };
    (r, t.age_min)
}

fn wants_look(t: &LabThread) -> bool {
    matches!(t.state, ThreadState::NeedsYou | ThreadState::Failed | ThreadState::Working)
}

/// One project's card, and the ids of the threads it shows; None when the filter leaves it empty.
fn project_card<'a>(t: &Theme, lab: &'a Lab, pi: usize, filter: bool) -> Option<(El, Vec<&'a str>)> {
    let p = &lab.data.projects[pi];
    let mut active: Vec<&LabThread> = lab.threads_in(pi).filter(|x| Lab::active(x) && (!filter || wants_look(x))).collect();
    if filter && active.is_empty() {
        return None;
    }
    active.sort_by_key(|x| rank(x));
    let key = format!("project:{}", p.id);
    let folded = lab.is_folded(&key, false);
    let needs = active.iter().filter(|x| x.state == ThreadState::NeedsYou).count();
    let hue = Lab::hue(t, p.hue, tile_bg(t));
    let icon = if folded { &crate::ui::icons::FOLDER } else { &crate::ui::icons::FOLDER_OPEN };
    let chevron = glyph(if folded { &crate::ui::icons::CHEVRON_RIGHT } else { &crate::ui::icons::CHEVRON_DOWN }, t.control.icon_sm, t.ink_faint());
    let mut head = row()
        .key(format!("lab-{key}"))
        .role("button")
        .label(p.name.clone())
        .description(if needs > 0 { format!("{} threads, {needs} need you", active.len()) } else { format!("{} threads", active.len()) })
        .expanded(!folded)
        .focusable(true)
        .w_full()
        .h(crate::sidebar::header(t))
        .pl(ROW_PL)
        .pr(t.space.at(1.5))
        .gap(t.space.at(1.0))
        .center_y()
        .radius(t.radius.md)
        .round_as(t);
    head = paint_state(head, &label_mat(t), States::default());
    head = head
        .child(row().key(format!("lab-{key}-icon")).w(SLOT).mr(LEAD_GAP - t.space.at(1.0)).center().child(glyph(icon, t.control.icon, hue)))
        .child(text(p.name.clone()).key(format!("lab-{key}-name")).font(weight(t.ty.sm, t.ty.semibold)).color(t.ink()).truncate().min_w(0.0).shrink().a11y_hidden())
        .child(chevron)
        .child(el().grow(1.0));
    if needs > 0 {
        head = head.child(pill(t, &format!("lab-{key}-count"), needs));
    } else if folded {
        head = head.child(text(active.len().to_string()).font(tabular(t.ty.xs)).color(t.ink_faint()).a11y_hidden());
    }
    let head = head.on_press(Lab::fold_press(key.clone()));
    let mut tile = col().key(format!("lab-{key}-card")).role("group").label(p.name.clone()).w_full().padding(ROW_INSET).gap(t.space.at(0.5)).radius(t.radius.lg).round_as(t).fill(tile_bg(t)).border(1.0, tile_edge(t)).child(head);
    let mut ids = Vec::new();
    if !folded {
        let more_open = lab.flipped.contains(&more_key(&p.id));
        let take = if more_open { CARD_MAX } else { CARD_ROWS };
        let rows: Vec<&LabThread> = active.iter().copied().take(take).collect();
        let n = rows.len();
        let mut list = col().key(format!("lab-{key}-list")).role("listbox").label(format!("Threads in {}", p.name)).w_full().gap(t.space.at(0.5)).focus_group();
        for (i, th) in rows.into_iter().enumerate() {
            ids.push(th.id.as_str());
            list = list.child(thread_row(t, lab, th, "lab-", i, n, tile_bg(t), None));
        }
        tile = tile.child(list);
        let rest = active.len().saturating_sub(CARD_ROWS);
        if rest > 0 {
            let words = if more_open { "Show fewer".to_owned() } else { format!("and {rest} more") };
            let mut more = row()
                .key(format!("lab-b-more-{}", p.id))
                .role("button")
                .label(if more_open { format!("Show fewer threads in {}", p.name) } else { format!("Show {rest} more threads in {}", p.name) })
                .expanded(more_open)
                .focusable(true)
                .w_full()
                .h(28.0)
                .pl(ROW_PL + SLOT + LEAD_GAP)
                .center_y()
                .radius(t.radius.md)
                .round_as(t);
            more = paint_state(more, &t.mat.row, States::default());
            tile = tile.child(more.child(text(words).font(t.ty.xs).color(t.ink_muted()).a11y_hidden()).on_press(Lab::fold_press(more_key(&p.id))));
        }
    }
    Some((tile, ids))
}

/// A cat's clowder as a card above the projects (its face pressed in the strip), with a way to put it away.
fn clowder_card(t: &Theme, lab: &Lab, ci: usize) -> El {
    let c = &lab.data.cats[ci];
    let (a, words) = cat_activity(lab.cat_state(ci));
    let ink = match a {
        Activity::NeedsYou => t.c.warning.fg,
        Activity::Failed => t.c.danger.fg,
        Activity::Working => t.c.accent.fg,
        _ => t.ink_muted(),
    };
    let mut threads: Vec<&LabThread> = lab.clowder(ci).filter(|x| Lab::active(x)).collect();
    threads.sort_by_key(|x| rank(x));
    let key = format!("lab-b-clowder-{}", c.id);
    let id = c.id.clone();
    let close = row().key(format!("{key}-close")).role("button").label(format!("Close {}'s clowder", c.name)).focusable(true).size(24.0, 24.0).center().radius(t.radius.sm).round_as(t);
    let close = paint_state(close, &t.mat.ghost, States::default()).child(glyph(&crate::ui::icons::CLOSE, t.control.icon_sm, t.ink_faint())).on_press(Lab::fold_press(clowder_key(&id)));
    let head = row()
        .key(format!("{key}-head"))
        .w_full()
        .h(crate::sidebar::header(t) + 4.0)
        .pl(ROW_PL - 2.0)
        .pr(t.space.at(1.0))
        .gap(t.space.at(1.5))
        .center_y()
        .child(face(t, &format!("{key}-face"), &c.face, 20.0, Activity::None, false, tile_bg(t)))
        .child(text(c.name.clone()).font(weight(t.ty.sm, t.ty.semibold)).color(t.ink()).truncate().min_w(0.0).shrink())
        .child(text("·").font(t.ty.xs).color(t.ink_faint()).a11y_hidden())
        .child(text(capital(words)).font(weight(t.ty.xs, t.ty.medium)).color(ink))
        .child(el().grow(1.0))
        .child(close);
    let mut tile = col().key(key.clone()).role("group").label(format!("{}'s clowder", c.name)).w_full().padding(ROW_INSET).gap(t.space.at(0.5)).radius(t.radius.lg).round_as(t).fill(tile_bg(t)).border(1.0, tile_edge(t)).child(head);
    if threads.is_empty() {
        tile = tile.child(row().w_full().h(28.0).pl(ROW_PL + SLOT + LEAD_GAP).center_y().child(text("No threads in its clowder now").font(t.ty.xs).color(t.ink_faint())));
    } else {
        let n = threads.len().min(5);
        let mut list = col().key(format!("{key}-list")).role("listbox").label(format!("{}'s clowder", c.name)).w_full().gap(t.space.at(0.5)).focus_group();
        for (i, th) in threads.into_iter().take(5).enumerate() {
            let p = &lab.data.projects[th.project];
            list = list.child(thread_row(t, lab, th, "lab-b-clowder-row-", i, n, tile_bg(t), Some((&p.name, p.hue))));
        }
        tile = tile.child(list);
    }
    tile
}

/// The amber count of things waiting (House's pill).
fn pill(t: &Theme, key: &str, n: usize) -> El {
    row().key(key.to_owned()).h(18.0).min_w(18.0).px(t.space.at(1.5)).radius(9.0).center().fill(t.c.warning.bg).child(text(n.to_string()).font(tabular(weight(t.ty.xs, t.ty.semibold))).color(t.c.warning.fg).a11y_hidden())
}

/// The status word and its ink: Working (the identity teal), Needs you (amber), Failed (red), Done (the second ink); none at rest.
fn status_word(t: &Theme, st: ThreadState) -> Option<(&'static str, Color, bool)> {
    match st {
        ThreadState::Working => Some(("Working", t.c.accent.fg, false)),
        ThreadState::NeedsYou => Some(("Needs you", t.c.warning.fg, true)),
        ThreadState::Failed => Some(("Failed", t.c.danger.fg, true)),
        ThreadState::Done => Some(("Done", t.ink_muted(), false)),
        ThreadState::Idle => None,
    }
}

/// "needs you" as a line's first words: "Needs you".
fn capital(w: &str) -> String {
    let mut c = w.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// A two-line thread row: the lead slot (the unread dot; the drag handle under the pointer), the title, the meta line. `prefix` keys
/// it (`lab-` in a card, so the row is `lab-t-12`); `chip` names its project where the row is not under it (Recent, a clowder).
#[allow(clippy::too_many_arguments)]
fn thread_row(t: &Theme, lab: &Lab, th: &LabThread, prefix: &str, i: usize, n: usize, ground: Color, chip: Option<(&str, usize)>) -> El {
    let selected = lab.is_selected(&th.id);
    let under = if selected { rune_ui_style::over(ground, t.c.selected) } else { ground };
    let key = format!("{prefix}{}", th.id);
    let mut said = Vec::new();
    if th.unread {
        said.push("Unread".to_owned());
    }
    if let Some((w, _, _)) = status_word(t, th.state) {
        said.push(match th.state {
            ThreadState::NeedsYou | ThreadState::Failed => format!("{w}: {}", th.line),
            _ => w.to_owned(),
        });
    }
    said.push(age(th.age_min));
    if let Some(pr) = th.pr {
        said.push(format!("pull request {} {}", pr.number, pr_words(pr.state)));
    }
    if th.kittens > 0 {
        said.push(if th.kittens == 1 { "1 kitten".to_owned() } else { format!("{} kittens", th.kittens) });
    }
    if let Some((p, _)) = chip {
        said.push(format!("in {p}"));
    }
    let r = row()
        .key(key.clone())
        .role("option")
        .label(th.title.clone())
        .description(said.join(", "))
        .help(th.title.clone())
        .focusable(true)
        .position_in_set(i + 1, n)
        .focus_selected(selected)
        .press_on_return()
        .w_full()
        .h(crate::sidebar::row_2(t))
        .pl(ROW_PL)
        .pr(t.space.at(2.0))
        .gap(LEAD_GAP)
        .radius(t.radius.md)
        .round_as(t)
        .hover_group();
    let r = paint_state(r, &t.mat.row, States { selected, ..States::default() });
    // The lead: the unread dot at rest, the drag handle under the pointer (visual only), on the title's line.
    let mut lead = el().key(format!("{key}-lead")).size(SLOT, SLOT).center().a11y_hidden();
    if th.unread {
        let d = 7.0;
        lead = lead.child(el().key(format!("{key}-unread")).size(d, d).radius(d / 2.0).fill(unread_ink(t, under)).group_opacity(1.0, 0.0));
    }
    lead = lead.child(row().w(SLOT).h(SLOT).center().absolute(0.0, 0.0).child(glyph(&crate::ui::icons::GRIP, t.control.icon_sm, t.ink_faint())).group_opacity(0.0, 1.0));
    let lead = col().w(SLOT).h_full().child(lead.mt(LEAD_TOP));
    let title = text(th.title.clone()).key(format!("{key}-title")).font(weight(t.ty.sm, if th.unread { t.ty.semibold } else { t.ty.regular })).color(t.ink()).truncate().w_full().min_w(0.0).a11y_hidden();
    let words = col().grow(1.0).min_w(0.0).h_full().justify_center().gap(2.0).child(title).child(meta(t, th, under, chip));
    r.child(lead).child(words).on_press(Lab::select_press(th.id.clone()))
}

fn pr_words(s: PrState) -> &'static str {
    match s {
        PrState::Open => "open",
        PrState::Draft => "draft",
        PrState::Merged => "merged",
        PrState::Closed => "closed",
    }
}

/// The meta line: status word · age · PR · kittens (· the project chip), apart by faint middle dots.
fn meta(t: &Theme, th: &LabThread, under: Color, chip: Option<(&str, usize)>) -> El {
    let dot = || text("·").font(t.ty.xs).color(t.ink_faint()).a11y_hidden();
    let mut parts: Vec<El> = Vec::new();
    if let Some((w, ink, strong)) = status_word(t, th.state) {
        let mut s = row().gap(t.space.at(1.0)).center_y();
        if th.state == ThreadState::Working {
            // The one Working mark (status_mark.rs), small, before the word.
            s = s.child(crate::status_mark::glyph(t, crate::status_mark::Mark::Working, 10.0, under));
        }
        parts.push(s.child(text(w).font(weight(t.ty.xs, if strong { t.ty.semibold } else { t.ty.medium })).color(ink).a11y_hidden()));
    }
    parts.push(text(age(th.age_min)).font(tabular(t.ty.xs)).color(t.ink_muted()).a11y_hidden());
    if let Some(pr) = th.pr {
        let (icon, ink) = match pr.state {
            PrState::Open => (&crate::icons::PULL_REQUEST, seen_on(t.c.success.solid, t.c.success.fg, under, 4.5)),
            PrState::Draft => (&crate::icons::PULL_REQUEST, t.ink_faint()),
            PrState::Merged => (&crate::icons::MERGED, t.ink_muted()),
            PrState::Closed => (&crate::icons::PULL_REQUEST, t.ink_faint()),
        };
        parts.push(row().gap(3.0).center_y().child(glyph(icon, META_ICON, ink)).child(text(pr.number.to_string()).font(tabular(t.ty.xs)).color(ink).a11y_hidden()));
    }
    if th.kittens > 0 {
        parts.push(row().gap(3.0).center_y().child(glyph(&crate::icons::PAW, META_ICON, t.ink_muted())).child(text(th.kittens.to_string()).font(tabular(t.ty.xs)).color(t.ink_muted()).a11y_hidden()));
    }
    let mut m = row().w_full().gap(t.space.at(1.5)).center_y().min_w(0.0);
    for (i, p) in parts.into_iter().enumerate() {
        if i > 0 {
            m = m.child(dot());
        }
        m = m.child(p);
    }
    if let Some((name, hue)) = chip {
        m = m.child(el().grow(1.0)).child(project_chip(t, name, hue, under));
    }
    m
}

/// A small project chip: the project's tinted dot and its name, on a quiet fill.
fn project_chip(t: &Theme, name: &str, hue: usize, under: Color) -> El {
    let c = Lab::hue(t, hue, under);
    row()
        .h(16.0)
        .px(t.space.at(1.5))
        .gap(t.space.at(1.0))
        .center_y()
        .radius(5.0)
        .round_as(t)
        .fill(t.ink().alpha(if t.dark { 0.08 } else { 0.055 }))
        .shrink()
        .min_w(0.0)
        .max_w(96.0)
        .child(el().size(6.0, 6.0).radius(3.0).fill(c))
        .child(text(name.to_owned()).font(t.ty.xs).color(t.ink_muted()).truncate().min_w(0.0).a11y_hidden())
}

/// What is out of the cards, in one quiet line: snoozed and settled threads, each a press away.
fn quiet_line(t: &Theme, lab: &Lab) -> Option<El> {
    let snoozed = lab.data.threads.iter().filter(|x| x.snoozed.is_some()).count();
    let settled = lab.data.threads.iter().filter(|x| x.settled).count();
    if snoozed == 0 && settled == 0 {
        return None;
    }
    let item = |key: &str, icon: &'static rune::Icon, words: String, sel: &str| {
        let mut b = row().key(key.to_owned()).role("button").label(words.clone()).focusable(true).h(24.0).pl(ROW_PL).pr(t.space.at(2.0)).gap(LEAD_GAP).center_y().radius(t.radius.sm).round_as(t);
        b = paint_state(b, &t.mat.row, States { selected: lab.is_selected(sel), ..States::default() });
        b.child(row().key(format!("{key}-icon")).w(SLOT).center().child(glyph(icon, META_ICON, t.ink_faint()))).child(text(words).font(t.ty.xs).color(t.ink_faint()).a11y_hidden()).on_press(Lab::select_press(sel.to_owned()))
    };
    let mut line = row().key("lab-b-quiet").w_full().pl(ICON_X - ROW_PL).pr(BODY_X).mt(t.space.at(2.0)).gap(0.0).center_y();
    if snoozed > 0 {
        line = line.child(item("lab-b-snoozed", &crate::icons::MOON, format!("{snoozed} snoozed"), "snoozed"));
    }
    if settled > 0 {
        line = line.child(item("lab-b-settled", &crate::icons::ARCHIVE_BOX, format!("{settled} settled"), "settled"));
    }
    Some(line)
}

/// Recent: the newest threads not already in an open card, each with its project chip; folds like a section.
fn recent(t: &Theme, lab: &Lab, in_cards: &[&str], filter: bool) -> Option<El> {
    let mut all: Vec<&LabThread> = lab.data.threads.iter().filter(|x| Lab::active(x) && !in_cards.contains(&x.id.as_str()) && (!filter || wants_look(x))).collect();
    if all.is_empty() {
        return None;
    }
    all.sort_by_key(|x| x.age_min);
    all.truncate(RECENT_ROWS);
    let folded = lab.is_folded(RECENT_KEY, false);
    let chevron = glyph(if folded { &crate::ui::icons::CHEVRON_RIGHT } else { &crate::ui::icons::CHEVRON_DOWN }, t.control.icon_sm, t.ink_faint());
    let mut head = row()
        .key("lab-b-recent-head")
        .role("button")
        .label("Recent")
        .expanded(!folded)
        .focusable(true)
        .w_full()
        .h(crate::sidebar::header(t))
        .pl(ICON_X - BODY_X)
        .gap(t.space.at(1.0))
        .center_y()
        .radius(t.radius.md)
        .round_as(t);
    head = paint_state(head, &label_mat(t), States::default());
    let head = head.child(text("Recent").key("lab-b-recent-heading").role("heading").level(2).font(weight(t.ty.sm, t.ty.semibold)).color(t.ink_muted()).a11y_hidden()).child(chevron).on_press(Lab::fold_press(RECENT_KEY));
    let mut sec = col().key("lab-b-recent").role("group").label("Recent").w_full().px(BODY_X).pt(t.space.at(5.0)).gap(t.space.at(0.5)).child(head);
    if !folded {
        let n = all.len();
        let mut list = col().key("lab-b-recent-list").role("listbox").label("Recent threads").w_full().px(ROW_INSET).gap(t.space.at(0.5)).focus_group();
        for (i, th) in all.into_iter().enumerate() {
            let p = &lab.data.projects[th.project];
            list = list.child(thread_row(t, lab, th, "lab-", i, n, crate::sidebar::panel_bg(t), Some((&p.name, p.hue))));
        }
        sec = sec.child(list);
    }
    Some(sec)
}

/// When there is nothing yet: one tile that says what goes here and how to start.
fn empty_state(t: &Theme) -> El {
    let add = crate::ui::button::Button::<App>::new("lab-b-add-project", "Add project…").variant(rune_ui_style::ButtonVariant::Secondary).size(rune_ui_style::Size::Sm).icon(&crate::icons::FOLDER_PLUS).on_press(|s: &mut App| {
        if let Some(l) = s.lab.as_mut() {
            l.selected = Some("add-project".to_owned());
        }
    }).build(t);
    let tile = col()
        .key("lab-b-empty")
        .w_full()
        .px(ROW_INSET + ROW_PL).py(t.space.at(4.0))
        .gap(t.space.at(1.5))
        .radius(t.radius.lg)
        .round_as(t)
        .fill(tile_bg(t))
        .border(1.0, tile_edge(t))
        .child(row().gap(t.space.at(2.0)).center_y().child(glyph(&crate::ui::icons::FOLDER, t.control.icon, t.ink_faint())).child(text("No projects yet").font(weight(t.ty.sm, t.ty.semibold)).color(t.ink())))
        .child(text("Add a folder and its threads gather here, a card for each project. ⌘N starts a thread without one.").font(t.ty.xs).color(t.ink_muted()).wrap().min_w(0.0).pl(t.control.icon + t.space.at(2.0)))
        .child(row().pl(t.control.icon + t.space.at(2.0)).pt(t.space.at(1.5)).child(add));
    col().w_full().px(BODY_X).mt(t.space.at(2.0)).child(tile)
}

/// The foot: the workspace switcher row, Neko's mark and how many runs are going.
fn foot(t: &Theme, lab: &Lab) -> El {
    let running = lab.data.threads.iter().filter(|x| x.state == ThreadState::Working).count();
    let words = if running == 0 { "nothing running".to_owned() } else { format!("{running} running") };
    let selected = lab.is_selected("workspace");
    let id = t.identity();
    let mark = row().key("lab-b-mark").size(20.0, 20.0).center().radius(6.0).round_as(t).fill(id.solid).child(glyph(&crate::icons::CAT, 13.0, id.on_solid));
    let mut r = row()
        .key("lab-b-workspace")
        .role("button")
        .label(format!("Neko, {words}"))
        .description("Switch workspace")
        .focusable(true)
        .w_full()
        .h(crate::sidebar::row_1(t) + 4.0)
        .pl(ROW_PL)
        .pr(t.space.at(2.0))
        .gap(LEAD_GAP)
        .center_y()
        .radius(t.radius.md)
        .round_as(t);
    r = paint_state(r, &t.mat.row, States { selected, ..States::default() });
    let r = r
        .child(mark)
        .child(row().grow(1.0).min_w(0.0).gap(t.space.at(1.5)).center_y().child(text("Neko").font(weight(t.ty.sm, t.ty.semibold)).color(t.ink()).a11y_hidden()).child(text("·").font(t.ty.xs).color(t.ink_faint()).a11y_hidden()).child(text(words).font(tabular(t.ty.sm)).color(t.ink_muted()).truncate().min_w(0.0).a11y_hidden()))
        .child(glyph(&crate::ui::icons::CHEVRON_UP_DOWN, t.control.icon_sm, t.ink_faint()))
        .on_press(Lab::select_press("workspace"));
    col().key("lab-b-foot").w_full().px(BODY_X + ROW_INSET).pb(t.space.at(1.0)).pt(t.space.at(1.0)).child(r)
}

/// A scene: the lab open on option B with `preset` (fake data only), for pictures and tests.
pub fn scene(s: &mut App, preset: Preset) {
    let mut lab = Lab::new(preset);
    lab.option = super::Opt::B;
    s.lab = Some(Box::new(lab));
}

/// A scene with a few of B's states set: a selected thread, a clowder open.
pub fn scene_states(s: &mut App) {
    scene(s, Preset::Power);
    if let Some(l) = s.lab.as_mut() {
        if let Some(c) = l.data.cats.first().map(|c| c.id.clone()) {
            l.toggle_fold(&clowder_key(&c));
        }
        // The second thread acme-api's card shows (the cards lead with what needs a look).
        let mut first: Vec<&LabThread> = l.data.threads.iter().filter(|x| Lab::active(x) && x.project == 0).collect();
        first.sort_by_key(|x| rank(x));
        let sel = first.get(1).map(|x| x.id.clone());
        l.selected = sel;
        let first = l.data.projects.get(1).map(|p| format!("project:{}", p.id));
        if let Some(k) = first {
            l.toggle_fold(&k);
        }
    }
}
