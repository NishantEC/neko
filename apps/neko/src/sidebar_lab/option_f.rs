//! Option F of the Sidebar lab, "Rail, Home with Now" (version 2 of the owner's chosen direction; the private options.md and the
//! owner's brief): a places-only rail on the window ground, and beside it House's floating card showing the place the rail selects.
//!
//! * **The rail** (56 points, Tembo's): places only, as 16 point icons in 36 point tiles: Home, Needs you (the amber count), Cats (a
//!   small amber dot while a cat needs you), Rounds, Briefing and Usage; Help and Settings at the foot. No faces and no project tiles.
//!   The selected place is a filled rounded tile (a small piece of the card); every tile says its name in a tooltip to its right.
//! * **Home** is threads only: a header ("Home", Search and New thread at its right), **Now** (the six threads that matter now:
//!   working and needs-you first, newest first, then the most recent, across projects) and **Projects** (a card each: the folder in
//!   the project's tint, its name and a chevron, its three latest threads, then "and N more"), then one quiet line counting the
//!   snoozed and settled threads.
//! * **A thread row** is two lines, 44 points: the lead (the status mark, or the blue unread dot when the mark has nothing to say:
//!   one accent dot a row at most); the title with its age at the right; then the cat's tiny face when the thread is in a clowder,
//!   the project (in Now), the state word, the pull request and the kittens.
//! * **Cats** (the place for every assistant): a header with "New cat" at its right, then **Working now** (the cats working or
//!   needing the person) and **All cats** (the rest, napping). A cat's row is its face (24 points, the turning ring or the state dot),
//!   its name and state word, then its purpose; its clowder's threads nest under it (folding) and its rounds are a quiet line.
//! * **Needs you, Rounds, Briefing, Usage, Help and Settings**: a plain list from the lab's data in the same rows.
//! * **Filipiuk's rule:** "Home", every section header, every row's lead slot, each card's folder and each cat's face start at one
//!   x, [`ICON_X`] from the card's edge; the hover and selected pills reach 8 points further left. The right edge mirrors it.
//!   Measured in `tests/lab_option_f.rs`.
//!
//! A press changes only the lab (`Lab::select_press`, `Lab::fold_press`, `Lab::press`); nothing here reaches the daemon. F's folds
//! live in the lab's flipped folds, keyed `f-…`; its place is `Lab::rail`.

use rune::{Color, El, LineCap, Side, col, el, row, text};
use rune_ui_style::{ButtonVariant, tabular, weight};

use super::{Lab, LabCat, LabThread, PrState, Preset, ThreadState, age};
use crate::state::App;
use crate::status_mark::{MARK, Mark, SLOT};
use crate::ui::base::{Delta, Shape, Size, States, Theme, glyph, paint_state};
use crate::ui::button::Button;
use crate::ui::portrait::{DOT_CONTRAST, seen_on};
use crate::view::{BAND, SIDEBAR};

/// The rail's width.
pub const RAIL: f32 = 56.0;
/// A rail tile.
const TILE: f32 = 36.0;
/// Every icon in the rail and the card: rune-ui's 16 point grid, one 1.5 stroke.
const ICON: f32 = 16.0;
/// The icons on a row's second line.
const META_ICON: f32 = 12.0;
/// The card's header.
const HEAD: f32 = 44.0;
/// How far the body sits in from the card's edge (the pills' outer edge, with [`ROW_INSET`]).
const BODY_X: f32 = 8.0;
/// How far a row sits in from its list's or its card's edge.
const ROW_INSET: f32 = 4.0;
/// A row's own padding before its lead slot.
const ROW_PL: f32 = 8.0;
/// Where every icon and every header's words start, from the card's left edge (Filipiuk). The right edge mirrors it.
pub const ICON_X: f32 = BODY_X + ROW_INSET + ROW_PL;
/// The gap after a lead slot.
const LEAD_GAP: f32 = 8.0;
/// A two-line row.
const ROW_2: f32 = 44.0;
/// A one-line row.
const ROW_1: f32 = 32.0;
/// A section's header.
const HEADER: f32 = 28.0;
/// Between sections.
const SECTION_GAP: f32 = 24.0;
/// Between project cards.
const CARD_GAP: f32 = 8.0;
/// A two-line row's lead sits on the title's line: (44 − 36) / 2 + (18 − 16) / 2.
const LEAD_TOP: f32 = 5.0;
/// A cat's face in Cats, and in a row's second line.
const CAT_FACE: f32 = 24.0;
const TINY_FACE: f32 = 14.0;
/// Home's Now, a card's rows, and an open card's most.
pub const NOW_ROWS: usize = 6;
pub const CARD_ROWS: usize = 3;
const CARD_MAX: usize = 25;
/// How many rows a long list shows before "Show n more".
const CAP: usize = 12;

/// The places the rail holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Home,
    NeedsYou,
    Cats,
    Rounds,
    Briefing,
    Usage,
    Help,
    Settings,
}

impl Place {
    pub const ALL: [Place; 8] = [Place::Home, Place::NeedsYou, Place::Cats, Place::Rounds, Place::Briefing, Place::Usage, Place::Help, Place::Settings];
    pub fn id(self) -> &'static str {
        match self {
            Place::Home => "home",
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
            Place::NeedsYou => "Needs you",
            Place::Cats => "Cats",
            Place::Rounds => "Rounds",
            Place::Briefing => "Briefing",
            Place::Usage => "Usage",
            Place::Help => "Help",
            Place::Settings => "Settings",
        }
    }
    fn icon(self) -> &'static rune::Icon {
        match self {
            Place::Home => &crate::ui::icons::HOME,
            Place::NeedsYou => &crate::ui::icons::INBOX,
            Place::Cats => &crate::icons::CAT,
            Place::Rounds => &crate::icons::ROUNDS,
            Place::Briefing => &crate::icons::BRIEFING,
            Place::Usage => &crate::icons::GAUGE,
            Place::Help => &crate::icons::HELP,
            Place::Settings => &crate::ui::icons::GEAR,
        }
    }
    fn keys(self) -> &'static str {
        match self {
            Place::Home => "⌘1",
            Place::NeedsYou => "⌘2",
            Place::Cats => "⌘3",
            Place::Rounds => "⌘4",
            Place::Briefing => "⌘5",
            Place::Usage => "⌘6",
            Place::Help => "",
            Place::Settings => "⌘,",
        }
    }
}

/// The place the rail selects (anything else, such as C's `cat:miso`, is Home).
pub fn place(lab: &Lab) -> Place {
    Place::ALL.into_iter().find(|p| p.id() == lab.rail).unwrap_or(Place::Home)
}

/// The fold keys F keeps in the lab.
pub fn card_key(project_id: &str) -> String {
    format!("f-project:{project_id}")
}
pub fn more_key(project_id: &str) -> String {
    format!("f-more:{project_id}")
}
pub fn cat_key(cat_id: &str) -> String {
    format!("f-cat:{cat_id}")
}

/// How far from the window's top the card and the rail's first tile start: under the traffic lights (Tembo's titlebar line).
pub fn card_top() -> f32 {
    BAND - crate::sidebar::INSET
}

/// The six threads of Home's Now: those working or needing the person first (newest first), then the most recent; across
/// projects, snoozed and settled left out.
pub fn now(lab: &Lab) -> Vec<&LabThread> {
    let mut v: Vec<&LabThread> = lab.data.threads.iter().filter(|x| Lab::active(x)).collect();
    v.sort_by_key(|x| (!live(x), x.age_min, x.id.clone()));
    v.truncate(NOW_ROWS);
    v
}

fn live(t: &LabThread) -> bool {
    matches!(t.state, ThreadState::Working | ThreadState::NeedsYou)
}

/// Whether a cat is in Working now: working, needing the person, or stopped on a failure.
fn cat_live(st: ThreadState) -> bool {
    matches!(st, ThreadState::NeedsYou | ThreadState::Failed | ThreadState::Working)
}

/// A cat's rounds, as the lab's fake data has them (the data has no rounds of its own): a schedule and what it does.
pub fn rounds_of(cat: &LabCat) -> &'static [(&'static str, &'static str, &'static str)] {
    match cat.id.as_str() {
        "miso" => &[("Check the API is green", "Weekdays at 09:00", "09:00")],
        "mochi" => &[("Review new pull requests", "Every hour", "15:00")],
        "tofu" => &[("Draft the weekly changelog", "Fridays at 16:00", "Fri")],
        "kuro" => &[("Look at the on-call alerts", "Every 15 minutes", "14:45"), ("Rotate the staging keys", "Monthly, the 1st", "Jan 1")],
        "kinako" => &[("Rerun the search quality set", "Nightly at 02:00", "02:00")],
        _ => &[],
    }
}

pub fn view(_s: &App, t: &Theme, lab: &Lab, _lights: f32, _layer: &mut Vec<El>) -> El {
    let p = place(lab);
    row().key("lab-f").h_full().child(rail(t, lab, p)).child(card(t, lab, p))
}

// ---------------------------------------------------------------------------------------------------------------------------------
// The rail.

fn rail(t: &Theme, lab: &Lab, at: Place) -> El {
    let needs = lab.count(ThreadState::NeedsYou);
    let cat_needs = (0..lab.data.cats.len()).filter(|&c| lab.cat_state(c) == ThreadState::NeedsYou).count();
    let top_places = [Place::Home, Place::NeedsYou, Place::Cats, Place::Rounds, Place::Briefing, Place::Usage];
    let mut top = col().key("lab-f-rail-places").role("listbox").label("Places").w_full().items_center().gap(4.0).focus_group();
    for (i, p) in top_places.into_iter().enumerate() {
        let sel = p == at;
        let under = tile_under(t, sel);
        let mut tip = p.name().to_owned();
        let mut badge = None;
        if p == Place::NeedsYou && needs > 0 {
            tip = format!("Needs you · {needs} waiting");
            badge = Some(count_badge(t, needs, under));
        }
        if p == Place::Cats && cat_needs > 0 {
            tip = if cat_needs == 1 { "Cats · 1 needs you".to_owned() } else { format!("Cats · {cat_needs} need you") };
            badge = Some(el().key("lab-f-cats-dot").size(8.0, 8.0).radius(4.0).fill(seen_on(t.c.warning.solid, t.c.warning.fg, under, DOT_CONTRAST)).box_shadow(rune::Shadow { spread: 1.5, color: under, ..rune::Shadow::default() }).absolute(TILE - 10.0, 3.0).a11y_hidden());
        }
        let mut tl = tile(t, p, &tip, sel, i, top_places.len());
        if let Some(b) = badge {
            tl = tl.child(b);
        }
        top = top.child(tl);
    }
    let mut foot = col().key("lab-f-rail-foot").role("listbox").label("More").w_full().items_center().gap(4.0).focus_group();
    for (i, p) in [Place::Help, Place::Settings].into_iter().enumerate() {
        foot = foot.child(tile(t, p, p.name(), p == at, i, 2));
    }
    col()
        .key("lab-f-rail")
        .role("navigation")
        .label("Places")
        .w(RAIL)
        .h_full()
        .pb(crate::sidebar::INSET + (HEAD - TILE) / 2.0)
        .child(el().key("lab-f-rail-drag").w_full().h(card_top() + (HEAD - TILE) / 2.0).window_drag())
        .child(top)
        .child(el().w_full().grow(1.0).window_drag())
        .child(foot)
}

/// A rail tile: the place's icon in a 36 point square, its tooltip to its right; the selected one filled, the pointer's a wash.
fn tile(t: &Theme, p: Place, tip: &str, selected: bool, i: usize, n: usize) -> El {
    let ink = if selected { t.ink() } else { t.ink_muted() };
    let tip = if p.keys().is_empty() { tip.to_owned() } else { format!("{tip}  {}", p.keys()) };
    let r = row()
        .key(format!("lab-f-rail-{}", p.id()))
        .role("option")
        .label(p.name())
        .help(tip)
        .help_side(Side::Right)
        .focusable(true)
        .position_in_set(i + 1, n)
        .focus_selected(selected)
        .press_on_return()
        .size(TILE, TILE)
        .center()
        .radius(t.radius.md)
        .round_as(t)
        .child(glyph(p.icon(), ICON, ink))
        .on_press(rail_press(p));
    paint_state(if selected { filled(t, r) } else { r }, &t.mat.row, States::default())
}

/// A press on a rail tile: shows its place.
pub fn rail_press(p: Place) -> impl Fn(&mut App) + 'static {
    Lab::press(move |l: &mut Lab| l.rail = p.id().to_owned())
}

/// The selected tile: a small piece of the card (its colour and hairline edge), so the tile and the card it shows read as one.
fn filled(t: &Theme, e: El) -> El {
    let edge = if t.dark { Color::WHITE.alpha(0.07) } else { Color::BLACK.alpha(0.06) };
    let e = e.fill(crate::sidebar::panel_bg(t)).border(1.0, edge).box_shadow(rune::Shadow { y: 1.0, blur: 2.0, color: Color::BLACK.alpha(if t.dark { 0.3 } else { 0.05 }), ..rune::Shadow::default() });
    if t.dark { e.box_shadow(rune::Shadow { y: 1.0, inset: true, color: Color::WHITE.alpha(0.05), ..rune::Shadow::default() }) } else { e }
}

fn tile_under(t: &Theme, selected: bool) -> Color {
    if selected { crate::sidebar::panel_bg(t) } else { t.c.surface.bg }
}

/// The amber count on Needs you, over the tile's top right corner, ringed in what it sits on.
fn count_badge(t: &Theme, n: usize, under: Color) -> El {
    let words = if n > 99 { "99+".to_owned() } else { n.to_string() };
    let w = if words.len() == 1 { 16.0 } else { 8.0 + 7.0 * words.len() as f32 };
    row()
        .key("lab-f-needs-badge")
        .absolute(TILE - w + 4.0, -4.0)
        .h(16.0)
        .w(w)
        .radius(8.0)
        .center()
        .fill(t.c.warning.solid)
        .box_shadow(rune::Shadow { spread: 1.5, color: under, ..rune::Shadow::default() })
        .child(text(words).key("lab-f-needs-count").font(tabular(weight(t.ty.xs, t.ty.semibold))).color(t.c.warning.on_solid).a11y_hidden())
}

// ---------------------------------------------------------------------------------------------------------------------------------
// The card.

fn card(t: &Theme, lab: &Lab, p: Place) -> El {
    let body = match p {
        Place::Home => home(t, lab),
        Place::NeedsYou => needs_you(t, lab),
        Place::Cats => cats(t, lab),
        Place::Rounds => rounds(t, lab),
        Place::Briefing => briefing(t, lab),
        Place::Usage => usage(t, lab),
        Place::Help => links(t, "help", &[("Keyboard shortcuts", &crate::ui::icons::KEY_COMMAND), ("What's new", &crate::ui::icons::SPARKLE), ("Sidebar Lab", &crate::icons::LIST), ("Report a problem", &crate::ui::icons::BUG)]),
        Place::Settings => links(t, "settings", &[("General", &crate::ui::icons::GEAR), ("Cats", &crate::icons::CAT), ("Shortcuts", &crate::ui::icons::KEY_COMMAND), ("Plugins", &crate::ui::icons::PLUG), ("Usage", &crate::icons::GAUGE)]),
    };
    let body = col().key("lab-f-body").w_full().px(BODY_X).pt(t.space.at(1.0)).pb(t.space.at(6.0)).child(body);
    let list = col().key("lab-f-scroll").w_full().grow(1.0).min_h(0.0).scroll(rune::ScrollSpec { stick_bottom: false }).scroll_edge_fade(16.0).child(body);
    let inner = col().key("sidebar").role("navigation").label("Sidebar").w_full().h_full().child(head(t, p)).child(list);
    crate::sidebar::panel(t, inner)
        .key("lab-f-card")
        .pt(card_top())
        .child(el().key("lab-f-strip").absolute(0.0, 0.0).w(SIDEBAR + 2.0 * crate::sidebar::INSET).h(card_top()).window_drag())
}

/// The card's header: the place's name at the icons' x, its buttons at the right (their icons' right edge on the mirrored x).
fn head(t: &Theme, p: Place) -> El {
    let h = t.control.sm;
    let mut r = row()
        .key("lab-f-head")
        .w_full()
        .h(HEAD)
        .pl(ICON_X)
        .pr(ICON_X - (h - ICON) / 2.0)
        .gap(t.space.at(0.5))
        .center_y()
        .child(text(p.name()).key("lab-f-title").role("heading").level(2).font(weight(t.ty.base, t.ty.semibold)).color(t.ink()).truncate().min_w(0.0).grow(1.0));
    match p {
        Place::Home => {
            r = r.child(head_button(t, "lab-f-search", "Search", "⌘K", &crate::ui::icons::SEARCH, "search"));
            r = r.child(head_button(t, "lab-f-new", "New thread", "⌘N", &crate::ui::icons::PLUS, "new-thread"));
        }
        Place::Cats => {
            let b = Button::new("lab-f-new-cat", "New cat").variant(ButtonVariant::Ghost).size(Size::Sm).icon(&crate::ui::icons::PLUS).on_press(Lab::select_press("new-cat")).build(t);
            r = r.pr(ICON_X - t.space.at(2.0)).child(crate::ui::tooltip::Tooltip::new("Make an assistant that keeps an area going").wrap(b));
        }
        _ => {}
    }
    r
}

fn head_button(t: &Theme, key: &str, words: &str, keys: &str, icon: &'static rune::Icon, sel: &str) -> El {
    let b = Button::new(key, words).variant(ButtonVariant::Ghost).size(Size::Sm).icon_only(icon).on_press(Lab::select_press(sel)).build(t);
    crate::ui::tooltip::Tooltip::new(words).keys(keys).wrap(b)
}

/// A section's header: its words at the icons' x; a count, if any, at the right in the faint ink. A label, not a row: no wash.
fn header(t: &Theme, key: &str, words: &str, count: Option<usize>) -> El {
    let mut r = row()
        .key(format!("lab-f-{key}-head"))
        .w_full()
        .h(HEADER)
        .pl(ROW_INSET + ROW_PL)
        .pr(ROW_INSET + ROW_PL)
        .center_y()
        .child(text(words.to_owned()).key(format!("lab-f-{key}-label")).role("heading").level(3).font(weight(t.ty.sm, t.ty.semibold)).color(t.ink_muted()).grow(1.0).truncate().min_w(0.0));
    if let Some(n) = count {
        r = r.child(text(n.to_string()).key(format!("lab-f-{key}-count")).font(tabular(t.ty.xs)).color(t.ink_faint()).a11y_hidden());
    }
    r
}

/// A label's material: the row's focus ring for the keys, no wash under the pointer (a header is not a row).
fn label_mat(t: &Theme) -> rune_ui_style::Material {
    let mut m = t.mat.row.clone();
    m.hover = Delta::new();
    m.pressed = Delta::new();
    m
}

/// A list of rows, inset so each row's pill runs 8 points left of the icons.
fn list(key: &str, label: &str) -> El {
    col().key(format!("lab-f-{key}-list")).role("listbox").label(label.to_owned()).w_full().px(ROW_INSET).gap(2.0).focus_group()
}

// ---------------------------------------------------------------------------------------------------------------------------------
// Home.

fn home(t: &Theme, lab: &Lab) -> El {
    if lab.data.threads.is_empty() && lab.data.projects.is_empty() {
        return empty(
            t,
            "lab-f-empty-home",
            &crate::icons::COMPOSE,
            "No threads yet",
            "Start one and the work that matters now shows here, with a card for each project.",
            Some(("lab-f-empty-new", "New thread", "new-thread")),
        );
    }
    let mut b = col().key("lab-f-home").w_full();
    let rows = now(lab);
    let show_now = !rows.is_empty() && !now_in_cards(lab, &rows);
    if show_now {
        let n = rows.len();
        let mut l = list("now", "Now");
        for (i, th) in rows.into_iter().enumerate() {
            l = l.child(thread_row(t, lab, th, "lab-f-now-", i, n, crate::sidebar::panel_bg(t), Line { project: true, detail: false, face: true }, 0.0));
        }
        b = b.child(col().key("lab-f-now").w_full().gap(2.0).child(header(t, "now", "Now", None)).child(l));
    }
    if !lab.data.projects.is_empty() {
        let mut cards = col().key("lab-f-cards").role("list").label("Projects").w_full().gap(CARD_GAP).focus_group();
        for pi in 0..lab.data.projects.len() {
            cards = cards.child(project_card(t, lab, pi));
        }
        let projects = col().key("lab-f-projects").w_full().gap(2.0);
        b = b.child(if show_now { projects.mt(SECTION_GAP) } else { projects }.child(header(t, "projects", "Projects", None)).child(cards));
    }
    if let Some(q) = quiet_line(t, lab) {
        b = b.child(q);
    }
    b
}

/// Whether every thread of Now already shows in an open card's first rows (a new person's one project): Now would only repeat it.
fn now_in_cards(lab: &Lab, rows: &[&LabThread]) -> bool {
    rows.iter().all(|th| {
        let p = &lab.data.projects[th.project];
        !lab.is_folded(&card_key(&p.id), false) && lab.threads_in(th.project).filter(|x| Lab::active(x)).take(CARD_ROWS).any(|x| x.id == th.id)
    })
}

/// The tile's fill: a step lifted from the card (lighter in light, toward white in dark), and its hairline.
fn tile_bg(t: &Theme) -> Color {
    let panel = crate::sidebar::panel_bg(t);
    if t.dark { rune_ui_style::mix(panel, Color::WHITE, 0.04) } else { rune_ui_style::mix(panel, Color::WHITE, 0.55) }
}

fn tile_edge(t: &Theme) -> Color {
    if t.dark { Color::WHITE.alpha(0.05) } else { Color::BLACK.alpha(0.05) }
}

/// One project's card: its folder in the project's tint, its name and a chevron (folds the card); its three latest threads; "and
/// N more", which opens the rest.
fn project_card(t: &Theme, lab: &Lab, pi: usize) -> El {
    let p = &lab.data.projects[pi];
    let active: Vec<&LabThread> = lab.threads_in(pi).filter(|x| Lab::active(x)).collect();
    let fold = card_key(&p.id);
    let folded = lab.is_folded(&fold, false);
    let hue = Lab::hue(t, p.hue, tile_bg(t));
    let icon = if folded { &crate::ui::icons::FOLDER } else { &crate::ui::icons::FOLDER_OPEN };
    let chevron = glyph(if folded { &crate::ui::icons::CHEVRON_RIGHT } else { &crate::ui::icons::CHEVRON_DOWN }, t.control.icon_sm, t.ink_faint());
    let key = format!("lab-f-project-{}", p.id);
    let mut head = row()
        .key(format!("{key}-head"))
        .role("button")
        .label(p.name.clone())
        .description(if active.len() == 1 { "1 thread".to_owned() } else { format!("{} threads", active.len()) })
        .expanded(!folded)
        .focusable(true)
        .press_on_return()
        .w_full()
        .h(HEADER + 4.0)
        .pl(ROW_PL)
        .pr(ROW_PL)
        .gap(t.space.at(1.0))
        .center_y()
        .radius(t.radius.md)
        .round_as(t);
    head = paint_state(head, &label_mat(t), States::default());
    head = head
        .child(row().key(format!("{key}-icon")).w(SLOT).mr(LEAD_GAP - t.space.at(1.0)).center().child(glyph(icon, ICON, hue)))
        .child(text(p.name.clone()).key(format!("{key}-name")).font(weight(t.ty.sm, t.ty.semibold)).color(t.ink()).truncate().min_w(0.0).shrink().a11y_hidden())
        .child(chevron)
        .child(el().grow(1.0));
    if folded && !active.is_empty() {
        head = head.child(text(active.len().to_string()).key(format!("{key}-count")).font(tabular(t.ty.xs)).color(t.ink_faint()).a11y_hidden());
    }
    let head = head.on_press(Lab::fold_press(fold));
    let mut tile = col().key(key.clone()).role("group").label(p.name.clone()).w_full().padding(ROW_INSET).gap(2.0).radius(t.radius.lg).round_as(t).fill(tile_bg(t)).border(1.0, tile_edge(t)).child(head);
    if folded {
        return tile;
    }
    if active.is_empty() {
        return tile.child(row().key(format!("{key}-none")).w_full().h(ROW_1 - 4.0).pl(ROW_PL + SLOT + LEAD_GAP).center_y().child(text("No threads now").font(t.ty.xs).color(t.ink_faint())));
    }
    let open = lab.flipped.contains(&more_key(&p.id));
    let rows: Vec<&LabThread> = active.iter().copied().take(if open { CARD_MAX } else { CARD_ROWS }).collect();
    let n = rows.len();
    let mut l = col().key(format!("{key}-list")).role("listbox").label(format!("Threads in {}", p.name)).w_full().gap(2.0).focus_group();
    for (i, th) in rows.into_iter().enumerate() {
        l = l.child(thread_row(t, lab, th, "lab-", i, n, tile_bg(t), Line { project: false, detail: false, face: true }, 0.0));
    }
    tile = tile.child(l);
    let rest = active.len().saturating_sub(CARD_ROWS);
    if rest > 0 {
        let words = if open { "Show fewer".to_owned() } else { format!("and {rest} more") };
        let more = row()
            .key(format!("lab-f-more-{}", p.id))
            .role("button")
            .label(if open { format!("Show fewer threads in {}", p.name) } else { format!("Show {rest} more threads in {}", p.name) })
            .expanded(open)
            .focusable(true)
            .press_on_return()
            .w_full()
            .h(ROW_1 - 4.0)
            .pl(ROW_PL + SLOT + LEAD_GAP)
            .center_y()
            .radius(t.radius.md)
            .round_as(t);
        tile = tile.child(paint_state(more, &t.mat.row, States::default()).child(text(words).font(t.ty.xs).color(t.ink_muted()).a11y_hidden()).on_press(Lab::fold_press(more_key(&p.id))));
    }
    tile
}

/// What is out of the cards, in one quiet line: the snoozed and settled threads.
fn quiet_line(t: &Theme, lab: &Lab) -> Option<El> {
    let snoozed = lab.data.threads.iter().filter(|x| x.snoozed.is_some()).count();
    let settled = lab.data.threads.iter().filter(|x| x.settled).count();
    if snoozed == 0 && settled == 0 {
        return None;
    }
    let item = |key: &str, icon: &'static rune::Icon, words: String, sel: &str| {
        let b = row().key(key.to_owned()).role("button").label(words.clone()).focusable(true).press_on_return().h(ROW_1 - 4.0).pl(ROW_PL).pr(t.space.at(2.5)).gap(LEAD_GAP).center_y().radius(t.radius.md).round_as(t);
        paint_state(b, &t.mat.row, States { selected: lab.is_selected(sel), ..States::default() })
            .child(row().key(format!("{key}-icon")).w(SLOT).center().child(glyph(icon, ICON, t.ink_faint())))
            .child(text(words).font(t.ty.xs).color(t.ink_muted()).a11y_hidden())
            .on_press(Lab::select_press(sel.to_owned()))
    };
    let mut line = row().key("lab-f-quiet").w_full().px(ROW_INSET).mt(t.space.at(4.0)).gap(0.0).center_y();
    if snoozed > 0 {
        line = line.child(item("lab-f-snoozed", &crate::icons::MOON, format!("{snoozed} snoozed"), "snoozed"));
    }
    if settled > 0 {
        line = line.child(item("lab-f-settled", &crate::icons::ARCHIVE_BOX, format!("{settled} settled"), "settled"));
    }
    Some(line)
}

// ---------------------------------------------------------------------------------------------------------------------------------
// A thread's row.

/// What a row's second line says: the project (where the list crosses projects), and the specific need or failure in place of the
/// state word (Needs you's own list).
#[derive(Clone, Copy)]
struct Line {
    project: bool,
    detail: bool,
    /// The clowder's cat's face (not under the cat itself).
    face: bool,
}

/// The state word and its ink; `strong` is set in the medium weight. Idle has its last line instead, where the row has room.
fn state_word(t: &Theme, th: &LabThread, detail: bool) -> Option<(String, Color, bool)> {
    match th.state {
        ThreadState::NeedsYou => Some((if detail { th.line.clone() } else { "Needs you".to_owned() }, t.c.warning.fg, true)),
        ThreadState::Failed => Some((if detail { th.line.trim_end_matches('.').to_owned() } else { "Failed".to_owned() }, t.c.danger.fg, true)),
        // The ring says it works; the word stays quiet so a list of them is not a column of teal.
        ThreadState::Working => Some(("Working".to_owned(), t.ink_muted(), false)),
        ThreadState::Done => Some(("Done".to_owned(), t.ink_muted(), false)),
        ThreadState::Idle => None,
    }
}

fn pr_words(s: PrState) -> &'static str {
    match s {
        PrState::Open => "open",
        PrState::Draft => "draft",
        PrState::Merged => "merged",
        PrState::Closed => "closed",
    }
}

/// A two-line thread row: the lead (status mark, else the unread dot), the title and its age; then the cat's face, the project,
/// the state word, the PR and the kittens. `prefix` keys it; `indent` moves it right (a clowder under its cat).
#[allow(clippy::too_many_arguments)]
fn thread_row(t: &Theme, lab: &Lab, th: &LabThread, prefix: &str, i: usize, n: usize, ground: Color, line: Line, indent: f32) -> El {
    let selected = lab.is_selected(&th.id);
    let under = if selected { rune_ui_style::over(ground, t.c.selected) } else { ground };
    let key = format!("{prefix}{}", th.id);
    let project = lab.data.projects.get(th.project).map(|p| p.name.as_str()).unwrap_or_default();
    let cat = th.cat.and_then(|c| lab.data.cats.get(c));
    let face = cat.filter(|_| line.face);
    let word = state_word(t, th, line.detail);
    // What it says to VoiceOver, in the order it is seen.
    let mut said = Vec::new();
    if th.unread {
        said.push("unread".to_owned());
    }
    if let Some((w, _, _)) = &word {
        said.push(w.clone());
    }
    said.push(age(th.age_min));
    if let Some(c) = cat {
        said.push(format!("in {}'s clowder", c.name));
    }
    said.push(format!("in {project}"));
    if let Some(pr) = th.pr {
        said.push(format!("pull request {} {}", pr.number, pr_words(pr.state)));
    }
    if th.kittens > 0 {
        said.push(if th.kittens == 1 { "1 kitten".to_owned() } else { format!("{} kittens", th.kittens) });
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
        .h(ROW_2)
        .pl(ROW_PL + indent)
        .pr(ROW_PL)
        .gap(LEAD_GAP)
        .radius(t.radius.md)
        .round_as(t);
    let r = paint_state(r, &t.mat.row, States { selected, ..States::default() });
    // The lead: one accent at most. The status mark when it has something to say, else the unread dot.
    let mark = match th.state {
        ThreadState::Working => Some(Mark::Working),
        ThreadState::NeedsYou => Some(Mark::NeedsYou),
        ThreadState::Failed => Some(Mark::Failed),
        _ => None,
    };
    let mut lead = row().key(format!("{key}-lead")).size(SLOT, SLOT).center().a11y_hidden();
    if let Some(m) = mark {
        lead = lead.child(el().key(format!("{key}-mark")).size(MARK, MARK).child(crate::status_mark::glyph(t, m, MARK, under)));
    } else if th.unread {
        lead = lead.child(el().key(format!("{key}-unread")).size(7.0, 7.0).radius(3.5).fill(unread_ink(t, under)));
    }
    let lead = col().w(SLOT).h_full().child(lead.mt(LEAD_TOP));
    let title = text(th.title.clone()).key(format!("{key}-title")).font(weight(t.ty.sm, if th.unread { t.ty.semibold } else { t.ty.regular })).color(t.ink()).truncate().grow(1.0).min_w(0.0).a11y_hidden();
    let line1 = row().w_full().gap(t.space.at(2.0)).center_y().child(title).child(text(age(th.age_min)).key(format!("{key}-age")).font(tabular(t.ty.xs)).color(t.ink_faint()).a11y_hidden());
    // The second line: the face, then the parts apart by faint middle dots. The project and the idle line give way first.
    let faint = t.ink_faint();
    let dot = || text("·").font(t.ty.xs).color(faint).a11y_hidden();
    let mut parts: Vec<El> = Vec::new();
    if line.project {
        // Beside a state word the project gives way; beside a need's own words it keeps its whole name and the need gives way (the
        // lab's names are 14 characters at most).
        let e = text(project.to_owned()).key(format!("{key}-project")).font(t.ty.xs).color(t.ink_muted()).a11y_hidden();
        parts.push(if line.detail { e } else { e.truncate().min_w(24.0).shrink() });
    }
    match &word {
        Some((w, ink, strong)) => {
            let e = text(w.clone()).key(format!("{key}-word")).font(weight(t.ty.xs, if *strong { t.ty.medium } else { t.ty.regular })).color(*ink).a11y_hidden();
            // A state word keeps its width (the project gives way); a need or a failure's line truncates.
            parts.push(if line.detail { e.truncate().min_w(24.0).shrink() } else { e });
        }
        None if !line.project => parts.push(text(th.line.trim_end_matches('.').to_owned()).key(format!("{key}-word")).font(t.ty.xs).color(t.ink_muted()).truncate().min_w(24.0).shrink().a11y_hidden()),
        None => {}
    }
    if let Some(pr) = th.pr {
        let icon = if pr.state == PrState::Merged { &crate::icons::MERGED } else { &crate::icons::PULL_REQUEST };
        let ink = if matches!(pr.state, PrState::Draft | PrState::Closed) { t.ink_faint() } else { t.ink_muted() };
        parts.push(row().key(format!("{key}-pr")).gap(3.0).center_y().child(glyph(icon, META_ICON, ink)).child(text(pr.number.to_string()).font(tabular(t.ty.xs)).color(ink).a11y_hidden()));
    }
    if th.kittens > 0 {
        parts.push(row().key(format!("{key}-kittens")).gap(3.0).center_y().child(glyph(&crate::icons::PAW, META_ICON, t.ink_muted())).child(text(th.kittens.to_string()).font(tabular(t.ty.xs)).color(t.ink_muted()).a11y_hidden()));
    }
    let mut line2 = row().w_full().h(16.0).gap(t.space.at(1.25)).center_y().min_w(0.0);
    if let Some(c) = face {
        line2 = line2.child(tiny_face(t, &format!("{key}-face"), &c.face).mr(1.0));
    }
    for (k, p) in parts.into_iter().enumerate() {
        if k > 0 {
            line2 = line2.child(dot());
        }
        line2 = line2.child(p);
    }
    let words = col().grow(1.0).min_w(0.0).h_full().justify_center().gap(2.0).child(line1).child(line2);
    r.child(lead).child(words).on_press(Lab::select_press(th.id.clone()))
}

/// A cat's face at 14 points, a line's height: rune-ui's Portrait stops at 20, so its 20 point tile is drawn at 0.7 of its size
/// (layout keeps the 14 point box).
fn tiny_face(t: &Theme, key: &str, face: &str) -> El {
    let min = crate::ui::portrait::MIN;
    let off = (TINY_FACE - min) / 2.0;
    el().key(key.to_owned()).size(TINY_FACE, TINY_FACE).a11y_hidden().child(crate::faces::portrait(t, &format!("{key}-tile"), face, min).absolute(off, off).scale(TINY_FACE / min))
}

/// The unread dot's blue (the lab's blue hue: the theme's info is the identity teal, which says "working" here).
fn unread_ink(t: &Theme, under: Color) -> Color {
    Lab::hue(t, 1, under)
}

// ---------------------------------------------------------------------------------------------------------------------------------
// Cats.

fn cat_words(st: ThreadState) -> &'static str {
    match st {
        ThreadState::NeedsYou => "Needs you",
        ThreadState::Failed => "Could not go on",
        ThreadState::Working => "Working",
        _ => "Napping",
    }
}

fn cats(t: &Theme, lab: &Lab) -> El {
    if lab.data.cats.is_empty() {
        return empty(t, "lab-f-empty-cats", &crate::icons::CAT, "No cats yet", "A cat is an assistant that keeps an area going: it opens threads, hears back and runs its rounds. Only you make one.", Some(("lab-f-empty-new-cat", "New cat", "new-cat")));
    }
    let order = |c: usize| match lab.cat_state(c) {
        ThreadState::NeedsYou => 0,
        ThreadState::Failed => 1,
        ThreadState::Working => 2,
        _ => 3,
    };
    let mut working: Vec<usize> = (0..lab.data.cats.len()).filter(|&c| cat_live(lab.cat_state(c))).collect();
    working.sort_by_key(|&c| order(c));
    let rest: Vec<usize> = (0..lab.data.cats.len()).filter(|&c| !cat_live(lab.cat_state(c))).collect();
    let mut b = col().key("lab-f-cats").w_full();
    let mut first = true;
    for (key, words, v) in [("cats-working", "Working now", working), ("cats-all", "All cats", rest)] {
        if v.is_empty() {
            continue;
        }
        let n = v.len();
        let mut l = list(key, words);
        for (i, c) in v.into_iter().enumerate() {
            l = l.child(cat_block(t, lab, c, i, n));
        }
        let s = col().key(format!("lab-f-{key}")).w_full().gap(2.0).child(header(t, key, words, Some(n))).child(l);
        b = b.child(if first { s } else { s.mt(SECTION_GAP) });
        first = false;
    }
    b
}

/// A cat's row, and under it (open) its clowder's threads and its rounds' quiet line. A cat that works or needs the person is open
/// at rest; a napping one is folded.
fn cat_block(t: &Theme, lab: &Lab, ci: usize, i: usize, n: usize) -> El {
    use crate::ui::portrait::{ring_metrics, ringed};
    let c = &lab.data.cats[ci];
    let st = lab.cat_state(ci);
    let fold = cat_key(&c.id);
    let shut = lab.is_folded(&fold, !cat_live(st));
    let clowder: Vec<&LabThread> = {
        let mut v: Vec<&LabThread> = lab.clowder(ci).filter(|x| Lab::active(x)).collect();
        v.sort_by_key(|x| (!live(x) && x.state != ThreadState::Failed, x.age_min));
        v
    };
    let rounds = rounds_of(c);
    let selected = lab.is_selected(&format!("cat:{}", c.id));
    let under = if selected { rune_ui_style::over(crate::sidebar::panel_bg(t), t.c.selected) } else { crate::sidebar::panel_bg(t) };
    let key = format!("lab-f-cat-{}", c.id);
    let (gap, stroke) = ring_metrics(CAT_FACE);
    let ring_room = gap + stroke;
    let (word_ink, strong) = match st {
        ThreadState::NeedsYou => (t.c.warning.fg, true),
        ThreadState::Failed => (t.c.danger.fg, true),
        ThreadState::Working => (t.ink_muted(), false),
        _ => (t.ink_faint(), false),
    };
    let threads_said = if clowder.len() == 1 { "1 thread".to_owned() } else { format!("{} threads", clowder.len()) };
    let chevron = glyph(if shut { &crate::ui::icons::CHEVRON_RIGHT } else { &crate::ui::icons::CHEVRON_DOWN }, t.control.icon_sm, t.ink_faint());
    let id = c.id.clone();
    let r = row()
        .key(key.clone())
        .role("treeitem")
        .label(c.name.clone())
        .description(format!("{}, {}, {threads_said}", cat_words(st), c.purpose))
        .expanded(!shut)
        .focusable(true)
        .position_in_set(i + 1, n)
        .focus_selected(selected)
        .press_on_return()
        .w_full()
        .h(ROW_2 + 4.0)
        // The face's tile (not its ring) starts at the icons' x.
        .pl(ROW_PL - ring_room)
        .pr(ROW_PL)
        .gap(LEAD_GAP - ring_room + 2.0)
        .center_y()
        .radius(t.radius.md)
        .round_as(t);
    let r = paint_state(r, &t.mat.row, States { selected, ..States::default() });
    let face = face_in(t, &format!("{key}-face"), &c.face, CAT_FACE, st, under);
    let line1 = row()
        .w_full()
        .gap(t.space.at(1.5))
        .center_y()
        .child(text(c.name.clone()).key(format!("{key}-name")).font(weight(t.ty.sm, t.ty.semibold)).color(t.ink()).truncate().min_w(0.0).shrink().a11y_hidden())
        .child(text("·").font(t.ty.xs).color(t.ink_faint()).a11y_hidden())
        .child(text(cat_words(st)).key(format!("{key}-word")).font(weight(t.ty.xs, if strong { t.ty.medium } else { t.ty.regular })).color(word_ink).truncate().min_w(0.0).shrink().a11y_hidden())
        .child(el().grow(1.0))
        .child(chevron);
    let line2 = text(c.purpose.clone()).key(format!("{key}-purpose")).font(t.ty.xs).color(t.ink_muted()).truncate().w_full().min_w(0.0).a11y_hidden();
    let r = r
        .child(face)
        .child(col().grow(1.0).min_w(0.0).gap(2.0).child(line1).child(line2))
        .on_press(Lab::press(move |l: &mut Lab| {
            l.toggle_fold(&cat_key(&id));
            l.selected = Some(format!("cat:{id}"));
        }));
    let mut block = col().key(format!("{key}-block")).w_full().gap(2.0).child(r);
    if shut {
        return block;
    }
    // The clowder's titles start at the cat's name, their marks under its face.
    let indent = ringed(CAT_FACE) - ring_room + (LEAD_GAP - ring_room + 2.0) - SLOT - LEAD_GAP;
    let m = clowder.len().min(CAP);
    if !clowder.is_empty() {
        let mut l = col().key(format!("{key}-clowder")).role("group").label(format!("{}'s clowder", c.name)).w_full().gap(2.0);
        for (k, th) in clowder.into_iter().take(CAP).enumerate() {
            l = l.child(thread_row(t, lab, th, &format!("lab-f-clowder-{}-", c.id), k, m, crate::sidebar::panel_bg(t), Line { project: true, detail: false, face: false }, indent));
        }
        block = block.child(l);
    } else {
        block = block.child(row().key(format!("{key}-none")).w_full().h(ROW_1 - 4.0).pl(ROW_PL + indent + SLOT + LEAD_GAP).center_y().child(text("No threads now").font(t.ty.xs).color(t.ink_faint())));
    }
    if !rounds.is_empty() {
        let words = if rounds.len() == 1 { format!("{} · {}", rounds[0].0, rounds[0].1.to_lowercase()) } else { format!("{} rounds · {}", rounds.len(), rounds.iter().map(|r| r.1.to_lowercase()).collect::<Vec<_>>().join(", ")) };
        let q = row()
            .key(format!("{key}-rounds"))
            .role("note")
            .label(format!("Rounds: {words}"))
            .w_full()
            .h(ROW_1 - 4.0)
            .pl(ROW_PL + indent)
            .pr(ROW_PL)
            .gap(LEAD_GAP)
            .center_y()
            .child(row().w(SLOT).center().child(glyph(&crate::icons::ROUNDS, META_ICON, t.ink_faint())))
            .child(text(words).font(t.ty.xs).color(t.ink_faint()).truncate().min_w(0.0).a11y_hidden());
        block = block.child(q);
    }
    block.pb(t.space.at(1.0))
}

/// A cat's face in its state: the illustrated tile with rune-ui Portrait's ring (turning while it works) or dot at its foot (amber,
/// red), drawn here because `faces::portrait_in` takes the protocol's status and the lab keeps clear of the protocol.
fn face_in(t: &Theme, key: &str, face: &str, size: f32, st: ThreadState, under: Color) -> El {
    use crate::ui::portrait::{RING_CONTRAST, ring_metrics, ringed};
    let (gap, stroke) = ring_metrics(size);
    let outer = ringed(size);
    let inset = gap + stroke;
    let mut b = el().key(key.to_owned()).size(outer, outer).a11y_hidden().child(crate::faces::portrait(t, &format!("{key}-tile"), face, size).absolute(inset, inset));
    match st {
        ThreadState::Working => {
            let id = t.identity();
            let c = seen_on(id.solid, id.fg, under, RING_CONTRAST);
            let r = outer / 2.0 - stroke / 2.0;
            let track = rune::Shape::new().stroke_path(&circle(outer / 2.0, r), stroke, LineCap::Round, c.alpha(if t.dark { 0.28 } else { 0.22 }));
            let sweep = rune::Shape::new().stroke_path(&arc(outer / 2.0, r, 120.0), stroke, LineCap::Round, c);
            let mut moving = el().key(format!("{key}-arc")).size(outer, outer).shape(sweep).absolute(0.0, 0.0);
            if !t.reduced_motion {
                moving = moving.looping(rune::LoopSpec::rotation(2.4));
            }
            b = b.child(el().size(outer, outer).shape(track).absolute(0.0, 0.0)).child(moving);
        }
        ThreadState::NeedsYou | ThreadState::Failed => {
            let tone = if st == ThreadState::NeedsYou { t.c.warning } else { t.c.danger };
            let d = 9.0;
            let at = outer - d - 1.0;
            b = b.child(el().key(format!("{key}-dot")).size(d, d).radius(d / 2.0).fill(seen_on(tone.solid, tone.fg, under, DOT_CONTRAST)).box_shadow(rune::Shadow { spread: 1.5, color: under, ..rune::Shadow::default() }).absolute(at, at));
        }
        _ => {}
    }
    b
}

fn circle(c: f32, r: f32) -> rune::Path {
    let k = 0.5523 * r;
    rune::Path::new()
        .move_to([c, c - r])
        .cubic_to([c + k, c - r], [c + r, c - k], [c + r, c])
        .cubic_to([c + r, c + k], [c + k, c + r], [c, c + r])
        .cubic_to([c - k, c + r], [c - r, c + k], [c - r, c])
        .cubic_to([c - r, c - k], [c - k, c - r], [c, c - r])
        .close()
}

/// An arc of `sweep` degrees clockwise from twelve o'clock.
fn arc(c: f32, r: f32, sweep: f32) -> rune::Path {
    let pieces = (sweep / 60.0).ceil().max(1.0) as usize;
    let step = (sweep / pieces as f32).to_radians();
    let k = 4.0 / 3.0 * (step / 4.0).tan() * r;
    let at = |a: f32| (c + r * a.sin(), c - r * a.cos());
    let tangent = |a: f32| (a.cos(), a.sin());
    let (x0, y0) = at(0.0);
    let mut p = rune::Path::new().move_to([x0, y0]);
    for i in 0..pieces {
        let (a, b) = (step * i as f32, step * (i + 1) as f32);
        let ((x1, y1), (x2, y2)) = (at(a), at(b));
        let ((tx1, ty1), (tx2, ty2)) = (tangent(a), tangent(b));
        p = p.cubic_to([x1 + k * tx1, y1 + k * ty1], [x2 - k * tx2, y2 - k * ty2], [x2, y2]);
    }
    p
}

// ---------------------------------------------------------------------------------------------------------------------------------
// The other places.

/// A list of threads under a header, [`CAP`] at first and "Show n more".
fn thread_section(t: &Theme, lab: &Lab, key: &str, words: &str, v: Vec<&LabThread>, line: Line) -> El {
    let n = v.len();
    let more = format!("f-{key}:more");
    let all = lab.flipped.contains(&more);
    let shown = if all { n } else { n.min(CAP) };
    let mut l = list(key, words);
    for (i, th) in v.into_iter().take(shown).enumerate() {
        l = l.child(thread_row(t, lab, th, &format!("lab-f-{key}-"), i, shown, crate::sidebar::panel_bg(t), line, 0.0));
    }
    let mut s = col().key(format!("lab-f-{key}")).w_full().gap(2.0).child(header(t, key, words, Some(n))).child(l);
    if n > CAP {
        let w = if all { "Show fewer".to_owned() } else { format!("Show {} more", n - CAP) };
        let r = row().key(format!("lab-f-{key}-more")).role("button").label(w.clone()).focusable(true).press_on_return().w_full().h(ROW_1 - 4.0).pl(ROW_PL + SLOT + LEAD_GAP).center_y().radius(t.radius.md).round_as(t);
        s = s.child(col().w_full().px(ROW_INSET).child(paint_state(r, &t.mat.row, States::default()).child(text(w).font(t.ty.xs).color(t.ink_muted()).a11y_hidden()).on_press(Lab::fold_press(more))));
    }
    s
}

fn needs_you(t: &Theme, lab: &Lab) -> El {
    let mut needs: Vec<&LabThread> = lab.data.threads.iter().filter(|x| Lab::active(x) && x.state == ThreadState::NeedsYou).collect();
    needs.sort_by_key(|x| x.age_min);
    let mut failed: Vec<&LabThread> = lab.data.threads.iter().filter(|x| Lab::active(x) && x.state == ThreadState::Failed).collect();
    failed.sort_by_key(|x| x.age_min);
    if needs.is_empty() && failed.is_empty() {
        return empty(t, "lab-f-empty-needs", &crate::ui::icons::INBOX, "Nothing waits for you", "When a thread asks something or cannot go on, it shows here.", None);
    }
    let line = Line { project: true, detail: true, face: true };
    let mut b = col().key("lab-f-needs").w_full();
    let had = !needs.is_empty();
    if had {
        b = b.child(thread_section(t, lab, "waiting", "Waiting for you", needs, line));
    }
    if !failed.is_empty() {
        let s = thread_section(t, lab, "failed", "Could not go on", failed, line);
        b = b.child(if had { s.mt(SECTION_GAP) } else { s });
    }
    b
}

fn rounds(t: &Theme, lab: &Lab) -> El {
    let all: Vec<(usize, &(&str, &str, &str))> = lab.data.cats.iter().enumerate().flat_map(|(ci, c)| rounds_of(c).iter().map(move |r| (ci, r))).collect();
    if all.is_empty() {
        return empty(t, "lab-f-empty-rounds", &crate::icons::ROUNDS, "No rounds yet", "Work that starts by itself, on a schedule or for a cat, shows here.", None);
    }
    let n = all.len();
    let mut l = list("rounds", "Rounds");
    for (i, (ci, (title, when, next))) in all.into_iter().enumerate() {
        let c = &lab.data.cats[ci];
        let id = format!("round:{}-{i}", c.id);
        let selected = lab.is_selected(&id);
        let key = format!("lab-f-round-{}-{i}", c.id);
        let r = row()
            .key(key.clone())
            .role("option")
            .label((*title).to_owned())
            .description(format!("{}'s round, {when}, next {next}", c.name))
            .focusable(true)
            .position_in_set(i + 1, n)
            .focus_selected(selected)
            .press_on_return()
            .w_full()
            .h(ROW_2)
            .pl(ROW_PL)
            .pr(ROW_PL)
            .gap(LEAD_GAP)
            .radius(t.radius.md)
            .round_as(t);
        let r = paint_state(r, &t.mat.row, States { selected, ..States::default() });
        let lead = col().w(SLOT).h_full().child(row().size(SLOT, SLOT).mt(LEAD_TOP).center().child(glyph(&crate::icons::ROUNDS, ICON, t.ink_muted())));
        let line1 = row().w_full().gap(t.space.at(2.0)).center_y().child(text((*title).to_owned()).font(t.ty.sm).color(t.ink()).truncate().grow(1.0).min_w(0.0).a11y_hidden()).child(text((*next).to_owned()).font(tabular(t.ty.xs)).color(t.ink_faint()).a11y_hidden());
        let line2 = row()
            .w_full()
            .h(16.0)
            .gap(t.space.at(1.25))
            .center_y()
            .child(tiny_face(t, &format!("{key}-face"), &c.face).mr(1.0))
            .child(text(c.name.clone()).font(t.ty.xs).color(t.ink_muted()).a11y_hidden())
            .child(text("·").font(t.ty.xs).color(t.ink_faint()).a11y_hidden())
            .child(text((*when).to_owned()).font(t.ty.xs).color(t.ink_muted()).truncate().min_w(0.0).shrink().a11y_hidden());
        l = l.child(r.child(lead).child(col().grow(1.0).min_w(0.0).h_full().justify_center().gap(2.0).child(line1).child(line2)).on_press(Lab::select_press(id)));
    }
    col().key("lab-f-rounds").w_full().gap(2.0).child(header(t, "rounds", "Scheduled", Some(n))).child(l)
}

fn briefing(t: &Theme, lab: &Lab) -> El {
    let all = || lab.data.threads.iter().filter(|x| Lab::active(x));
    let needs = all().filter(|x| x.state == ThreadState::NeedsYou).count();
    let failed = all().filter(|x| x.state == ThreadState::Failed).count();
    let mut done: Vec<&LabThread> = all().filter(|x| x.state == ThreadState::Done && x.age_min < 12 * 60).collect();
    done.sort_by_key(|x| x.age_min);
    if needs + failed + done.len() == 0 {
        return empty(t, "lab-f-empty-briefing", &crate::icons::BRIEFING, "Nothing new", "What happens while you are away is gathered here.", None);
    }
    let mut parts = Vec::new();
    if needs > 0 {
        parts.push(format!("{needs} need you"));
    }
    if failed > 0 {
        parts.push(format!("{failed} could not go on"));
    }
    if !done.is_empty() {
        parts.push(format!("{} finished", done.len()));
    }
    let mut b = col().key("lab-f-briefing").w_full().child(
        text(format!("While you were away: {}.", parts.join(", ")))
            .key("lab-f-briefing-line")
            .font(t.ty.sm)
            .color(t.ink())
            .wrap()
            .min_w(0.0)
            .ml(ROW_INSET + ROW_PL)
            .mr(ROW_INSET + ROW_PL)
            .mt(t.space.at(1.0))
            .mb(SECTION_GAP - t.space.at(1.0)),
    );
    let mut waiting: Vec<&LabThread> = all().filter(|x| matches!(x.state, ThreadState::NeedsYou | ThreadState::Failed)).collect();
    waiting.sort_by_key(|x| (x.state != ThreadState::NeedsYou, x.age_min));
    let had = !waiting.is_empty();
    if had {
        b = b.child(thread_section(t, lab, "brief-needs", "Needs you", waiting, Line { project: true, detail: true, face: true }));
    }
    if !done.is_empty() {
        let s = thread_section(t, lab, "brief-done", "Finished", done, Line { project: true, detail: false, face: true });
        b = b.child(if had { s.mt(SECTION_GAP) } else { s });
    }
    b
}

/// The five-hour limit used, as the preset has it (the lab's data has no usage).
pub fn five_hour(lab: &Lab) -> Option<u32> {
    match lab.preset {
        Preset::Empty => None,
        Preset::NewUser => Some(12),
        Preset::Power => Some(64),
        Preset::Extreme => Some(91),
    }
}

fn usage(t: &Theme, lab: &Lab) -> El {
    let Some(five) = five_hour(lab) else {
        return empty(t, "lab-f-empty-usage", &crate::icons::GAUGE, "Nothing used yet", "Your limits and what each thread spent show here.", None);
    };
    let week = (five / 2 + 9).min(100);
    let bar = |key: &str, title: &str, pct: u32, when: &str| -> El {
        let ink = if pct >= 80 { t.c.warning.solid } else { t.identity().solid };
        let track = row().w_full().h(6.0).radius(3.0).fill(t.ink_muted().alpha(if t.dark { 0.25 } else { 0.16 })).child(el().w_frac(pct as f32 / 100.0).h_full().radius(3.0).fill(ink));
        col()
            .key(key.to_owned())
            .w_full()
            .px(ROW_INSET + ROW_PL)
            .gap(t.space.at(1.5))
            .child(row().w_full().child(text(title.to_owned()).font(weight(t.ty.sm, t.ty.medium)).color(t.ink()).grow(1.0)).child(text(format!("{pct}%")).key(format!("{key}-pct")).font(tabular(t.ty.sm)).color(t.ink_muted())))
            .child(track)
            .child(text(when.to_owned()).font(t.ty.xs).color(t.ink_muted()))
    };
    // What each project spent of the week, its share in the second ink: the five biggest.
    let mut by: Vec<(usize, usize)> = (0..lab.data.projects.len()).map(|p| (p, lab.threads_in(p).filter(|x| x.age_min < 7 * 1440).count())).filter(|x| x.1 > 0).collect();
    by.sort_by_key(|x| std::cmp::Reverse(x.1));
    by.truncate(5);
    let total: usize = by.iter().map(|x| x.1).sum::<usize>().max(1);
    let mut b = col().key("lab-f-usage").w_full().gap(SECTION_GAP).pt(t.space.at(2.0)).child(bar("lab-f-usage-five", "Five hours", five, "Resets at 17:00")).child(bar("lab-f-usage-week", "This week", week, "Resets Monday"));
    if !by.is_empty() {
        let mut l = list("usage-projects", "By project");
        for (p, k) in by {
            let pr = &lab.data.projects[p];
            let share = (k * week as usize / total) as u32;
            let r = row()
                .key(format!("lab-f-usage-{}", pr.id))
                .w_full()
                .h(ROW_1)
                .pl(ROW_PL)
                .pr(ROW_PL)
                .gap(LEAD_GAP)
                .center_y()
                .child(row().w(SLOT).center().child(glyph(&crate::ui::icons::FOLDER, ICON, Lab::hue(t, pr.hue, crate::sidebar::panel_bg(t)))))
                .child(text(pr.name.clone()).font(t.ty.sm).color(t.ink()).truncate().grow(1.0).min_w(0.0))
                .child(text(format!("{share}%")).font(tabular(t.ty.xs)).color(t.ink_muted()));
            l = l.child(r);
        }
        b = b.child(col().w_full().gap(2.0).child(header(t, "usage-projects", "This week by project", None)).child(l));
    }
    b
}

/// Help's and Settings' pages as one-line rows.
fn links(t: &Theme, key: &str, items: &[(&str, &'static rune::Icon)]) -> El {
    let n = items.len();
    let mut l = list(&format!("links-{key}"), key);
    for (i, (words, icon)) in items.iter().enumerate() {
        let id = format!("{key}:{}", words.to_lowercase().replace([' ', '\''], "-"));
        let selected = false;
        let r = row()
            .key(format!("lab-f-link-{id}"))
            .role("option")
            .label((*words).to_owned())
            .focusable(true)
            .position_in_set(i + 1, n)
            .press_on_return()
            .w_full()
            .h(ROW_1)
            .pl(ROW_PL)
            .pr(ROW_PL)
            .gap(LEAD_GAP)
            .center_y()
            .radius(t.radius.md)
            .round_as(t);
        l = l.child(
            paint_state(r, &t.mat.row, States { selected, ..States::default() })
                .child(row().w(SLOT).center().child(glyph(icon, ICON, t.ink_muted())))
                .child(text((*words).to_owned()).font(t.ty.sm).color(t.ink()).truncate().min_w(0.0).a11y_hidden())
                .on_press(Lab::select_press(id)),
        );
    }
    l.pt(t.space.at(1.0))
}

/// A quiet empty state: an icon in a well, what will be here, and the one thing to do (when there is one).
fn empty(t: &Theme, key: &str, icon: &'static rune::Icon, title: &str, words: &str, act: Option<(&str, &str, &str)>) -> El {
    let mut c = col()
        .key(key.to_owned())
        .w_full()
        .pt(t.space.at(10.0))
        .px(t.space.at(4.0))
        .gap(t.space.at(2.0))
        .items_center()
        .child(crate::ui::base::paint(row().size(40.0, 40.0).center().radius(t.radius.lg).round_as(t), &t.mat.well.base).child(glyph(icon, 20.0, t.ink_muted())).mb(t.space.at(1.0)))
        .child(text(title.to_owned()).font(weight(t.ty.sm, t.ty.semibold)).color(t.ink()).role("heading").level(2))
        .child(text(words.to_owned()).font(t.ty.xs).color(t.ink_muted()).wrap().min_w(0.0).align(rune::Align::Center));
    if let Some((k, w, sel)) = act {
        c = c.child(row().pt(t.space.at(2.0)).child(Button::new(k, w).variant(ButtonVariant::Secondary).size(Size::Sm).icon(&crate::ui::icons::PLUS).on_press(Lab::select_press(sel)).build(t)));
    }
    c
}

// ---------------------------------------------------------------------------------------------------------------------------------
// Scenes.

/// The lab's scenes for this option (`scenes.rs`, `sidebar-lab-f-*`: the lab's prefix, which the structure test knows), with the
/// overlay folded to its pill so the sidebar is what shows. `which`: `home`, `cats`, `needs`, `rounds`, `briefing`, `usage`,
/// `states` (a selected row, a card folded, another open past three), `empty`, `empty-cats`, `new`, `extreme`, `extreme-cats`.
pub fn scene(s: &mut App, which: &str) {
    let preset = match which {
        "empty" | "empty-cats" => Preset::Empty,
        "new" => Preset::NewUser,
        "extreme" | "extreme-cats" => Preset::Extreme,
        _ => Preset::Power,
    };
    let mut lab = Lab::new(preset);
    lab.option = super::Opt::F;
    lab.collapsed = true;
    lab.rail = match which {
        "cats" | "empty-cats" | "extreme-cats" => "cats",
        "needs" => "needs-you",
        "rounds" => "rounds",
        "briefing" => "briefing",
        "usage" => "usage",
        _ => "home",
    }
    .to_owned();
    if which == "states" {
        lab.selected = now(&lab).get(1).map(|x| x.id.clone());
        if let Some(p) = lab.data.projects.get(1).map(|p| p.id.clone()) {
            lab.toggle_fold(&card_key(&p));
        }
        if let Some(p) = lab.data.projects.first().map(|p| p.id.clone()) {
            lab.toggle_fold(&more_key(&p));
        }
    }
    s.lab = Some(Box::new(lab));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_the_rail_does_not_hold_is_home() {
        let mut l = Lab::new(Preset::Power);
        l.rail = "cat:miso".to_owned();
        assert_eq!(place(&l), Place::Home);
        l.rail = "cats".to_owned();
        assert_eq!(place(&l), Place::Cats);
    }

    #[test]
    fn now_puts_working_and_waiting_first_then_the_newest() {
        let l = Lab::new(Preset::NewUser);
        let v = now(&l);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].state, ThreadState::Working);
    }
}
