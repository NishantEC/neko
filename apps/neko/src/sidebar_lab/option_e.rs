//! Option E of the Sidebar lab, "Rail, Home with cats" (V1, the owner's chosen direction; Tembo's rail and Home): a 56 point rail
//! of places on the window ground, and beside it House's floating card showing the place the rail selects.
//!
//! * **The rail:** places only, as 16 point icons on one stroke: Home, Needs you (the amber count), Cats, Rounds, Briefing and
//!   Usage; Help and Settings at the foot. No faces and no project tiles. The selected place is a filled rounded tile (House's
//!   raised pebble); every tile says its name in a tooltip to its right.
//! * **Home** (the default): "Home" with Search and New thread at the right; then three sections, 20 points apart:
//!   - **Cats:** the top six cats, the busy ones first (needs you, working, could not go on), then the most recent. One compact
//!     row each: the 20 point face (its ring turning while it works), the name, the state word and what it is doing, and one
//!     dot at the right when it needs the person (amber) or could not go on (red). "All ›" opens the Cats place.
//!   - **Threads:** the top six threads across projects, needs you then working first, then the most recent. Two-line rows:
//!     the title with its age at the right; the project · the state word · the PR · the kittens. "All ›" opens every thread.
//!   - **Projects:** B's cards, one a project: the folder on the project's hue, the name and a chevron that folds it; its three
//!     latest threads, then "and N more". Under the cards, one quiet line counts what is snoozed and settled (a press lists them).
//! * **Cats:** "Cats" with "New cat" at the right; every cat as a two-line row (face, name, state; its purpose), its clowder
//!   threads nested under it (folding), napping cats last.
//! * **Needs you, Rounds, Briefing, Usage, Help, Settings:** simple lists from the lab's data in the same rows (Rounds is an empty
//!   state: the lab has no rounds).
//! * **One mark a row:** a thread's lead is its status mark (the turning ring, the amber or red dot) or, at rest, its unread dot;
//!   an unread title is semibold either way.
//! * **Filipiuk's rule:** "Home", every section's header, each row's lead (face, mark, folder) and the quiet line's icon start at
//!   one x, [`ICON_X`] from the card's left edge; every title, name and line starts at [`TEXT_X`]. The hover and selected pills
//!   reach 8 points left of that. `tests/lab_option_e.rs` measures it.
//!
//! A press changes only the lab (its `rail`, `selected` and folds, keyed `e-…`); nothing here reaches the daemon.

use rune::{Color, El, LineCap, Side, col, el, row, text};
use rune_ui_style::{ButtonVariant, tabular, weight};

use super::{Lab, LabThread, PrState, Preset, ThreadState, age};
use crate::state::App;
use crate::status_mark::{MARK, Mark};
use crate::ui::base::{Delta, Shape, Size, States, Theme, glyph, paint_state};
use crate::ui::button::Button;
use crate::ui::portrait::{DOT_CONTRAST, RING_CONTRAST, seen_on};
use crate::ui::tooltip::Tooltip;
use crate::view::{BAND, SIDEBAR, raised, raised_fill};

/// The rail's width.
pub const RAIL: f32 = 56.0;
/// A rail tile: a 36 point square, 10 points of ground either side.
const TILE: f32 = 36.0;
/// Every icon in the rail and the card.
const ICON: f32 = 16.0;
/// The card's header ("Home" and its buttons).
const HEAD: f32 = 44.0;
/// How far the sections sit in from the card's edges, both sides.
const BODY_X: f32 = 8.0;
/// A row's own padding, both sides (the pill reaches this far past the icons and the ages).
const ROW_PX: f32 = 8.0;
/// Where every icon and every header's words start, from the card's left edge.
pub const ICON_X: f32 = BODY_X + ROW_PX;
/// The lead column (a face, a mark, a folder) and the gap after it.
const LEAD: f32 = 20.0;
const LEAD_GAP: f32 = 8.0;
/// Where every title, name and line starts, from the card's left edge.
pub const TEXT_X: f32 = ICON_X + LEAD + LEAD_GAP;
/// A project card's inner padding: its rows sit this far in, and pad this much less, so their icons stay on [`ICON_X`].
const TILE_PAD: f32 = 4.0;
/// Row heights: a single line, a cat, a two-line row, a section header.
const ROW_1: f32 = 30.0;
const ROW_CAT: f32 = 32.0;
const ROW_2: f32 = 44.0;
const SEC_HEAD: f32 = 28.0;
/// The space between sections, between stacked rows, and between project cards.
const SECTION_GAP: f32 = 20.0;
const ROW_GAP: f32 = 2.0;
const CARD_GAP: f32 = 8.0;
/// A cat's face in a row.
const FACE: f32 = 20.0;
/// The icons on a meta line.
const META_ICON: f32 = 12.0;
/// How many cats and threads Home shows; how many threads a project card shows; the cap of a long list.
pub const TOP: usize = 6;
pub const CARD_ROWS: usize = 3;
const CAP: usize = 30;

/// The fold keys E keeps in the lab.
pub fn project_key(id: &str) -> String {
    format!("e-project:{id}")
}
pub fn more_key(id: &str) -> String {
    format!("e-more:{id}")
}
pub fn clowder_key(id: &str) -> String {
    format!("e-cat:{id}")
}
pub const REST_KEY: &str = "e-rest";
pub const ALL_KEY: &str = "e-threads-more";

/// How far from the window's top the card starts: under the traffic lights, which stand on the ground over the rail.
pub fn card_top() -> f32 {
    BAND - crate::sidebar::INSET
}

/// The places the rail selects (and Threads, Home's own "All ›" page).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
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
            Place::NeedsYou => "Needs you",
            Place::Cats => "Cats",
            Place::Rounds => "Rounds",
            Place::Briefing => "Briefing",
            Place::Usage => "Usage",
            Place::Help => "Help",
            Place::Settings => "Settings",
        }
    }
    /// The rail's tile that is lit for this place (Threads is a page of Home).
    fn tile(self) -> Place {
        if self == Place::Threads { Place::Home } else { self }
    }
}

/// What the rail selects; anything else (another option's pick) is Home.
pub fn place(lab: &Lab) -> Place {
    match lab.rail.as_str() {
        "threads" => Place::Threads,
        "needs-you" => Place::NeedsYou,
        "cats" => Place::Cats,
        "rounds" => Place::Rounds,
        "briefing" => Place::Briefing,
        "usage" => Place::Usage,
        "help" => Place::Help,
        "settings" => Place::Settings,
        _ => Place::Home,
    }
}

/// A press that shows a place.
pub fn go(p: Place) -> impl Fn(&mut App) + 'static {
    Lab::press(move |l: &mut Lab| l.rail = p.id().to_owned())
}

// ---------------------------------------------------------------------------------------------------------------------------------
// The orders.

/// A thread's rank on Home: needs you, then working, then the rest; each newest first.
fn thread_rank(t: &LabThread) -> (u8, u32) {
    let r = match t.state {
        ThreadState::NeedsYou => 0,
        ThreadState::Working => 1,
        _ => 2,
    };
    (r, t.age_min)
}

/// Home's threads: the top [`TOP`] active threads across projects.
pub fn top_threads(lab: &Lab) -> Vec<&LabThread> {
    let mut v: Vec<&LabThread> = lab.data.threads.iter().filter(|x| Lab::active(x)).collect();
    v.sort_by_key(|x| thread_rank(x));
    v.truncate(TOP);
    v
}

/// How recently a cat did anything: its newest clowder thread's age (a cat with none is the oldest).
fn cat_age(lab: &Lab, c: usize) -> u32 {
    lab.clowder(c).map(|x| x.age_min).min().unwrap_or(u32::MAX)
}

/// Every cat in order: the busy ones first (needs you, working, could not go on), then the most recent; napping cats last.
pub fn cats_in_order(lab: &Lab) -> Vec<usize> {
    let mut v: Vec<usize> = (0..lab.data.cats.len()).collect();
    v.sort_by_key(|&c| {
        let r = match lab.cat_state(c) {
            ThreadState::NeedsYou => 0,
            ThreadState::Working => 1,
            ThreadState::Failed => 2,
            _ => 3,
        };
        (r, cat_age(lab, c))
    });
    v
}

/// Home's cats: the first [`TOP`] of [`cats_in_order`].
pub fn top_cats(lab: &Lab) -> Vec<usize> {
    let mut v = cats_in_order(lab);
    v.truncate(TOP);
    v
}

/// A project's latest active threads, newest first.
fn latest_in(lab: &Lab, p: usize) -> Vec<&LabThread> {
    let mut v: Vec<&LabThread> = lab.threads_in(p).filter(|x| Lab::active(x)).collect();
    v.sort_by_key(|x| x.age_min);
    v
}

// ---------------------------------------------------------------------------------------------------------------------------------
// The view.

pub fn view(_s: &App, t: &Theme, lab: &Lab, _lights: f32, _layer: &mut Vec<El>) -> El {
    let p = place(lab);
    row().key("lab-e").h_full().child(rail(t, lab, p)).child(card(t, lab, p))
}

// ---------------------------------------------------------------------------------------------------------------------------------
// The rail.

fn rail(t: &Theme, lab: &Lab, p: Place) -> El {
    let lit = p.tile();
    let needs = lab.count(ThreadState::NeedsYou);
    let places: [(Place, &'static rune::Icon, &str); 6] = [
        (Place::Home, &crate::ui::icons::HOME, "⌘1"),
        (Place::NeedsYou, &crate::ui::icons::INBOX, "⌘2"),
        (Place::Cats, &crate::icons::CAT, "⌘3"),
        (Place::Rounds, &crate::icons::ROUNDS, "⌘4"),
        (Place::Briefing, &crate::icons::BRIEFING, "⌘5"),
        (Place::Usage, &crate::icons::GAUGE, "⌘6"),
    ];
    let mut top = col().key("lab-e-rail-places").role("listbox").label("Places").w_full().items_center().gap(4.0).focus_group();
    for (i, (pl, icon, keys)) in places.into_iter().enumerate() {
        let sel = lit == pl;
        let mut tip = format!("{}  {keys}", pl.name());
        let mut tl = tile(t, pl, sel, i, places.len(), icon);
        if pl == Place::NeedsYou && needs > 0 {
            tip = format!("Needs you · {needs} waiting  {keys}");
            tl = tl.child(count_badge(t, needs, tile_under(t, sel)));
        }
        top = top.child(tl.help(tip).help_side(Side::Right));
    }
    let mut foot = col().key("lab-e-rail-foot").role("listbox").label("More").w_full().items_center().gap(4.0).focus_group();
    for (i, (pl, icon, tip)) in [(Place::Help, &crate::icons::HELP, "Help"), (Place::Settings, &crate::ui::icons::GEAR, "Settings  ⌘,")].into_iter().enumerate() {
        foot = foot.child(tile(t, pl, lit == pl, i, 2, icon).help(tip.to_owned()).help_side(Side::Right));
    }
    col()
        .key("lab-e-rail")
        .role("navigation")
        .label("Places")
        .w(RAIL)
        .h_full()
        .pt(card_top() + (HEAD - TILE) / 2.0)
        .pb(crate::sidebar::INSET + 4.0)
        .child(top)
        .child(el().grow(1.0).w_full().window_drag())
        .child(foot)
}

/// A rail tile: the place's icon; the selected one a raised pebble (a small piece of the card), the pointer's a wash.
fn tile(t: &Theme, p: Place, selected: bool, i: usize, n: usize, icon: &'static rune::Icon) -> El {
    let ink = if selected { t.ink() } else { t.ink_muted() };
    let r = row()
        .key(format!("lab-e-rail-{}", p.id()))
        .role("option")
        .label(p.name())
        .focusable(true)
        .position_in_set(i + 1, n)
        .focus_selected(selected)
        .press_on_return()
        .size(TILE, TILE)
        .center()
        .radius(t.radius.lg)
        .round_as(t)
        .child(glyph(icon, ICON, ink))
        .on_press(go(p));
    paint_state(if selected { pebble(t, r) } else { r }, &t.mat.row, States::default())
}

/// The selected rail tile: the card's colour, its hairline edge and a soft contact shadow, so the tile and the card it opens read
/// as one surface.
fn pebble(t: &Theme, e: El) -> El {
    let edge = if t.dark { Color::WHITE.alpha(0.08) } else { Color::BLACK.alpha(0.07) };
    let e = e.fill(crate::sidebar::panel_bg(t)).border(1.0, edge).box_shadow(rune::Shadow { y: 1.0, blur: 2.0, color: Color::BLACK.alpha(if t.dark { 0.35 } else { 0.06 }), ..rune::Shadow::default() });
    if t.dark { e.box_shadow(rune::Shadow { y: 1.0, inset: true, color: Color::WHITE.alpha(0.06), ..rune::Shadow::default() }) } else { e }
}

fn tile_under(t: &Theme, selected: bool) -> Color {
    if selected { crate::sidebar::panel_bg(t) } else { t.c.surface.bg }
}

/// The amber count on Needs you, over the tile's top right corner, ringed in what it sits on.
fn count_badge(t: &Theme, n: usize, under: Color) -> El {
    let words = if n > 99 { "99+".to_owned() } else { n.to_string() };
    let w = if words.len() == 1 { 16.0 } else { 8.0 + 7.0 * words.len() as f32 };
    row()
        .key("lab-e-needs-badge")
        .absolute(TILE - w + 6.0, -4.0)
        .h(16.0)
        .w(w)
        .radius(8.0)
        .center()
        .fill(t.c.warning.solid)
        .box_shadow(rune::Shadow { spread: 1.5, color: under, ..rune::Shadow::default() })
        .child(text(words).key("lab-e-needs-count").font(tabular(weight(t.ty.xs, t.ty.semibold))).color(t.c.warning.on_solid).a11y_hidden())
}

// ---------------------------------------------------------------------------------------------------------------------------------
// The card.

fn card(t: &Theme, lab: &Lab, p: Place) -> El {
    let list = col().key("lab-e-scroll").w_full().grow(1.0).min_h(0.0).scroll(rune::ScrollSpec { stick_bottom: false }).scroll_edge_fade(16.0).child(body(t, lab, p));
    let inner = col().key("sidebar").role("navigation").label("Sidebar").w_full().h_full().child(head(t, lab, p)).child(list);
    crate::sidebar::panel(t, inner)
        .key("lab-e-card")
        .pt(card_top())
        .child(el().key("lab-e-strip").absolute(0.0, 0.0).w(SIDEBAR + 2.0 * crate::sidebar::INSET).h(card_top()).window_drag())
}

/// A ghost icon button a small control high.
fn icon_button(t: &Theme, key: &str, name: &str, icon: &'static rune::Icon, keys: &str, press: impl Fn(&mut App) + 'static) -> El {
    let b = Button::new(key, name).variant(ButtonVariant::Ghost).size(Size::Sm).icon_only(icon).on_press(press).build(t);
    let tip = Tooltip::new(name.to_owned());
    if keys.is_empty() { tip.wrap(b) } else { tip.keys(keys.to_owned()).wrap(b) }
}

/// The card's header: the place's name at [`ICON_X`] (a back chevron before it on Threads), its buttons at the right.
fn head(t: &Theme, lab: &Lab, p: Place) -> El {
    let mut h = row().key("lab-e-head").w_full().h(HEAD).pl(ICON_X).pr(BODY_X + 2.0).gap(2.0).center_y().window_drag();
    if p == Place::Threads {
        let back = row().key("lab-e-back").role("button").label("Back to Home").focusable(true).press_on_return().size(LEAD, LEAD).ml(-2.0).mr(LEAD_GAP - 2.0).center().radius(t.radius.md).round_as(t);
        h = h.child(paint_state(back, &t.mat.ghost, States::default()).child(glyph(&crate::ui::icons::CHEVRON_LEFT, ICON, t.ink_muted())).on_press(go(Place::Home)));
    }
    h = h.child(text(p.name()).key("lab-e-title").role("heading").level(2).font(weight(t.ty.base, t.ty.semibold)).color(t.ink()).truncate().min_w(0.0).grow(1.0));
    match p {
        Place::Home | Place::Threads => {
            h = h.child(icon_button(t, "lab-e-search", "Search", &crate::ui::icons::SEARCH, "⌘K", Lab::select_press("search")));
            h = h.child(icon_button(t, "lab-e-new", "New thread", &crate::ui::icons::PLUS, "⌘N", Lab::select_press("new-thread")));
        }
        Place::Cats => {
            let b = Button::new("lab-e-new-cat", "New cat").variant(ButtonVariant::Ghost).size(Size::Sm).icon(&crate::ui::icons::PLUS).on_press(Lab::select_press("new-cat")).build(t);
            h = h.child(Tooltip::new("New cat… · an assistant that keeps an area going").wrap(b));
        }
        Place::NeedsYou => {
            let n = lab.data.threads.iter().filter(|x| Lab::active(x) && matches!(x.state, ThreadState::NeedsYou | ThreadState::Failed)).count();
            if n > 0 {
                h = h.child(text(n.to_string()).key("lab-e-head-count").font(tabular(t.ty.sm)).color(t.ink_faint()).mr(ROW_PX - 2.0));
            }
        }
        Place::Rounds => {
            h = h.child(icon_button(t, "lab-e-new-round", "New round", &crate::ui::icons::PLUS, "", Lab::select_press("new-round")));
        }
        _ => {}
    }
    h
}

fn body(t: &Theme, lab: &Lab, p: Place) -> El {
    let b = col().key(format!("lab-e-body-{}", p.id())).w_full().px(BODY_X).pt(4.0).pb(t.space.at(6.0));
    match p {
        Place::Home => home(t, lab, b),
        Place::Threads => all_threads(t, lab, b),
        Place::Cats => cats_place(t, lab, b),
        Place::NeedsYou => needs_place(t, lab, b),
        Place::Rounds => b.child(quiet_empty(t, "lab-e-empty-rounds", &crate::icons::ROUNDS, "No rounds yet", "A saved prompt on a schedule. Each run is a thread, or a message to a cat.", Some(("lab-e-empty-new-round", "New round", "new-round")))),
        Place::Briefing => briefing_place(t, lab, b),
        Place::Usage => b.child(usage_place(t, lab)),
        Place::Help => b.child(link_list(t, "help", &[("Keyboard shortcuts", &crate::ui::icons::KEY_COMMAND), ("What's new", &crate::ui::icons::SPARKLE), ("Sidebar Lab", &crate::icons::LIST), ("Report a problem", &crate::ui::icons::BUG)])),
        Place::Settings => b.child(link_list(t, "settings", &[("General", &crate::ui::icons::GEAR), ("Cats", &crate::icons::CAT), ("Shortcuts", &crate::ui::icons::KEY_COMMAND), ("Plugins", &crate::ui::icons::PLUG), ("Usage", &crate::icons::GAUGE)])),
    }
}

// ---------------------------------------------------------------------------------------------------------------------------------
// Home.

fn home(t: &Theme, lab: &Lab, b: El) -> El {
    b.child(cats_section(t, lab)).child(threads_section(t, lab).mt(SECTION_GAP)).child(projects_section(t, lab).mt(SECTION_GAP))
}

/// A section's header: its words at [`ICON_X`], and "All ›" at the right when there is more to see.
fn section_head(t: &Theme, key: &str, title: &str, all: Option<(String, Place)>) -> El {
    let mut h = row()
        .key(format!("lab-e-sec-{key}"))
        .w_full()
        .h(SEC_HEAD)
        .pl(ROW_PX)
        .pr(2.0)
        .center_y()
        .child(text(title.to_owned()).key(format!("lab-e-sec-{key}-label")).role("heading").level(3).font(weight(t.ty.sm, t.ty.medium)).color(t.ink_muted()).grow(1.0));
    if let Some((label, to)) = all {
        let mut a = row().key(format!("lab-e-{key}-all")).role("button").label(label).focusable(true).press_on_return().h(22.0).pl(6.0).pr(3.0).gap(1.0).center_y().radius(t.radius.md).round_as(t);
        a = paint_state(a, &t.mat.ghost, States::default());
        h = h.child(a.child(text("All").font(weight(t.ty.xs, t.ty.medium)).color(t.ink_muted()).a11y_hidden()).child(glyph(&crate::ui::icons::CHEVRON_RIGHT, META_ICON, t.ink_faint())).on_press(go(to)));
    }
    h
}

/// Cats: the top six, one compact row each; one quiet row to make the first.
fn cats_section(t: &Theme, lab: &Lab) -> El {
    let n = lab.data.cats.len();
    let all = (n > 0).then(|| (format!("All {n} cats"), Place::Cats));
    let mut s = col().key("lab-e-cats").role("group").label("Cats").w_full().gap(ROW_GAP).child(section_head(t, "cats", "Cats", all));
    if n == 0 {
        return s.child(new_cat_row(t));
    }
    let top = top_cats(lab);
    let k = top.len();
    let mut list = col().key("lab-e-cats-list").role("listbox").label("Cats").w_full().gap(ROW_GAP).focus_group();
    for (i, c) in top.into_iter().enumerate() {
        list = list.child(cat_row(t, lab, c, i, k));
    }
    s = s.child(list);
    s
}

/// A cat's state word, its ink, and what it is doing.
fn cat_doing(t: &Theme, lab: &Lab, c: usize) -> (&'static str, Color, String) {
    let st = lab.cat_state(c);
    let lead = lab.clowder(c).filter(|x| x.state == st).min_by_key(|x| x.age_min);
    match (st, lead) {
        (ThreadState::NeedsYou, Some(x)) => ("Needs you", t.c.warning.fg, x.line.trim_end_matches('.').to_owned()),
        (ThreadState::Failed, Some(x)) => ("Stuck", t.c.danger.fg, x.line.trim_end_matches('.').to_owned()),
        (ThreadState::Working, Some(x)) => ("Working", t.ink_muted(), lower_first(&x.title)),
        _ => ("Napping", t.ink_faint(), lab.data.cats[c].purpose.clone()),
    }
}

fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_lowercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// The one dot a cat's row may carry: amber when it needs the person, red when it could not go on.
fn cat_dot(t: &Theme, st: ThreadState, under: Color) -> Option<Color> {
    match st {
        ThreadState::NeedsYou => Some(seen_on(t.c.warning.solid, t.c.warning.fg, under, DOT_CONTRAST)),
        ThreadState::Failed => Some(seen_on(t.c.danger.solid, t.c.danger.fg, under, DOT_CONTRAST)),
        _ => None,
    }
}

/// A compact cat row: the face (ringed while it works), the name, the state word · what it is doing, the dot at the right.
fn cat_row(t: &Theme, lab: &Lab, c: usize, i: usize, n: usize) -> El {
    let cat = &lab.data.cats[c];
    let id = format!("cat:{}", cat.id);
    let selected = lab.is_selected(&id);
    let under = row_under(t, selected);
    let st = lab.cat_state(c);
    let (word, ink, doing) = cat_doing(t, lab, c);
    let loud = matches!(st, ThreadState::NeedsYou | ThreadState::Failed);
    let key = format!("lab-e-cat-{}", cat.id);
    let mut r = row()
        .key(key.clone())
        .role("option")
        .label(cat.name.clone())
        .description(format!("{word}, {doing}"))
        .help(format!("{} · {word} · {doing}", cat.name))
        .focusable(true)
        .position_in_set(i + 1, n)
        .focus_selected(selected)
        .press_on_return()
        .w_full()
        .h(ROW_CAT)
        .pl(ROW_PX)
        .pr(ROW_PX)
        .gap(LEAD_GAP)
        .center_y()
        .radius(t.radius.lg)
        .round_as(t);
    r = pill(t, r, selected);
    let words = row()
        .grow(1.0)
        .min_w(0.0)
        .gap(6.0)
        .center_y()
        .child(text(cat.name.clone()).key(format!("{key}-name")).font(weight(t.ty.sm, t.ty.medium)).color(t.ink()).a11y_hidden())
        .child(text(word).key(format!("{key}-state")).font(weight(t.ty.xs, if loud { t.ty.medium } else { t.ty.regular })).color(ink).a11y_hidden())
        .child(text("·").font(t.ty.xs).color(t.ink_faint()).a11y_hidden())
        .child(text(doing).key(format!("{key}-doing")).font(t.ty.xs).color(t.ink_faint()).truncate().min_w(0.0).shrink().a11y_hidden());
    r = r.child(face_in(t, &format!("{key}-face"), &cat.face, st == ThreadState::Working, under)).child(words);
    if let Some(d) = cat_dot(t, st, under) {
        r = r.child(el().key(format!("{key}-dot")).size(7.0, 7.0).radius(3.5).fill(d).a11y_hidden());
    }
    r.on_press(Lab::select_press(id))
}

/// No cats yet: the one quiet row that makes the first (only the person makes cats).
fn new_cat_row(t: &Theme) -> El {
    let ghost = row().size(FACE, FACE).center().radius(FACE / 2.0).border(1.0, t.ink_faint()).border_dash(2.0, 2.0).child(glyph(&crate::ui::icons::PLUS, META_ICON, t.ink_muted()));
    let r = row()
        .key("lab-e-new-cat-row")
        .role("button")
        .label("New cat…")
        .description("An assistant that keeps an area going")
        .focusable(true)
        .press_on_return()
        .w_full()
        .h(ROW_CAT)
        .pl(ROW_PX)
        .pr(ROW_PX)
        .gap(LEAD_GAP)
        .center_y()
        .radius(t.radius.lg)
        .round_as(t);
    paint_state(r, &t.mat.row, States::default())
        .child(ghost)
        .child(
            row()
                .grow(1.0)
                .min_w(0.0)
                .gap(6.0)
                .center_y()
                .child(text("New cat…").font(weight(t.ty.sm, t.ty.medium)).color(t.ink()).a11y_hidden())
                .child(text("keeps an area going").font(t.ty.xs).color(t.ink_faint()).truncate().min_w(0.0).shrink().a11y_hidden()),
        )
        .on_press(Lab::select_press("new-cat"))
}

/// Threads: the top six across projects.
fn threads_section(t: &Theme, lab: &Lab) -> El {
    let active = lab.data.threads.iter().filter(|x| Lab::active(x)).count();
    let all = (active > TOP).then(|| (format!("All {active} threads"), Place::Threads));
    let s = col().key("lab-e-threads").role("group").label("Threads").w_full().gap(ROW_GAP).child(section_head(t, "threads", "Threads", all));
    let top = top_threads(lab);
    if top.is_empty() {
        return s.child(quiet_row(t, "lab-e-no-threads", &crate::icons::COMPOSE, "No threads yet", "start one with +", "new-thread"));
    }
    let n = top.len();
    let mut list = col().key("lab-e-threads-list").role("listbox").label("Threads").w_full().gap(ROW_GAP).focus_group();
    for (i, th) in top.into_iter().enumerate() {
        list = list.child(thread_row(t, lab, th, "lab-e-top-", i, n, crate::sidebar::panel_bg(t), true));
    }
    s.child(list)
}

/// Projects: a card each, then the quiet line of what is snoozed and settled.
fn projects_section(t: &Theme, lab: &Lab) -> El {
    let mut s = col().key("lab-e-projects").role("group").label("Projects").w_full().gap(ROW_GAP).child(section_head(t, "projects", "Projects", None));
    if lab.data.projects.is_empty() {
        return s.child(quiet_row(t, "lab-e-add-project", &crate::icons::FOLDER_PLUS, "Add project…", "a folder to work in", "add-project"));
    }
    let mut cards = col().key("lab-e-cards").role("list").label("Projects").w_full().gap(CARD_GAP).focus_group();
    for pi in 0..lab.data.projects.len() {
        cards = cards.child(project_card(t, lab, pi));
    }
    s = s.child(cards);
    if let Some(q) = rest_line(t, lab) {
        s = s.child(q.mt(6.0));
    }
    s
}

/// A project's tile: a step lifted from the card.
pub fn tile_bg(t: &Theme) -> Color {
    let panel = crate::sidebar::panel_bg(t);
    if t.dark { rune_ui_style::mix(panel, Color::WHITE, 0.045) } else { rune_ui_style::mix(panel, Color::WHITE, 0.55) }
}

fn tile_edge(t: &Theme) -> Color {
    if t.dark { Color::WHITE.alpha(0.05) } else { Color::BLACK.alpha(0.05) }
}

/// A header's material: the focus ring for the keys, a faint wash under the pointer.
fn label_mat(t: &Theme) -> rune_ui_style::Material {
    let mut m = t.mat.row.clone();
    m.pressed = Delta::new();
    m
}

/// One project's card: the folder on its hue, its name and chevron (an amber count when something waits); its three latest
/// threads, then "and N more".
fn project_card(t: &Theme, lab: &Lab, pi: usize) -> El {
    let p = &lab.data.projects[pi];
    let latest = latest_in(lab, pi);
    let fold = project_key(&p.id);
    let folded = lab.is_folded(&fold, false);
    let needs = latest.iter().filter(|x| x.state == ThreadState::NeedsYou).count();
    let hue = Lab::hue(t, p.hue, tile_bg(t));
    let key = format!("lab-e-project-{}", p.id);
    let mut head = row()
        .key(key.clone())
        .role("button")
        .label(p.name.clone())
        .description(if needs > 0 { format!("{} threads, {needs} need you", latest.len()) } else { format!("{} threads", latest.len()) })
        .expanded(!folded)
        .focusable(true)
        .press_on_return()
        .w_full()
        .h(ROW_1)
        .pl(ROW_PX - TILE_PAD)
        .pr(ROW_PX - TILE_PAD)
        .gap(LEAD_GAP)
        .center_y()
        .radius(t.radius.md)
        .round_as(t);
    head = paint_state(head, &label_mat(t), States::default());
    let icon = if folded { &crate::ui::icons::FOLDER } else { &crate::ui::icons::FOLDER_OPEN };
    let name = row()
        .grow(1.0)
        .min_w(0.0)
        .gap(4.0)
        .center_y()
        .child(text(p.name.clone()).key(format!("{key}-name")).font(weight(t.ty.sm, t.ty.semibold)).color(t.ink()).truncate().min_w(0.0).shrink().a11y_hidden())
        .child(glyph(if folded { &crate::ui::icons::CHEVRON_RIGHT } else { &crate::ui::icons::CHEVRON_DOWN }, META_ICON, t.ink_faint()));
    head = head.child(row().key(format!("{key}-icon")).w(LEAD).h(ICON).child(glyph(icon, ICON, hue))).child(name);
    if needs > 0 {
        head = head.child(count_pill(t, &format!("{key}-count"), needs));
    } else if folded && !latest.is_empty() {
        head = head.child(text(latest.len().to_string()).font(tabular(t.ty.xs)).color(t.ink_faint()).a11y_hidden());
    }
    let mut tile = col()
        .key(format!("{key}-card"))
        .role("group")
        .label(p.name.clone())
        .w_full()
        .padding(TILE_PAD)
        .gap(ROW_GAP)
        .radius(t.radius.lg + TILE_PAD)
        .round_as(t)
        .fill(tile_bg(t))
        .border(1.0, tile_edge(t))
        .child(head.on_press(Lab::fold_press(fold)));
    if folded {
        return tile;
    }
    if latest.is_empty() {
        return tile.child(row().w_full().h(ROW_1).pl(TEXT_X - BODY_X - TILE_PAD).center_y().child(text("Nothing open here").font(t.ty.xs).color(t.ink_faint())));
    }
    let open = lab.flipped.contains(&more_key(&p.id));
    let shown = if open { latest.len().min(CAP) } else { latest.len().min(CARD_ROWS) };
    let mut list = col().key(format!("{key}-list")).role("listbox").label(format!("Threads in {}", p.name)).w_full().gap(ROW_GAP).focus_group();
    for (i, th) in latest.iter().take(shown).enumerate() {
        list = list.child(thread_row(t, lab, th, "lab-e-p-", i, shown, tile_bg(t), false).pl(ROW_PX - TILE_PAD).pr(ROW_PX - TILE_PAD));
    }
    tile = tile.child(list);
    let rest = latest.len().saturating_sub(CARD_ROWS);
    if rest > 0 {
        let words = if open { "Show fewer".to_owned() } else { format!("and {rest} more") };
        let mut more = row()
            .key(format!("lab-e-more-{}", p.id))
            .role("button")
            .label(if open { format!("Show fewer threads in {}", p.name) } else { format!("Show {rest} more threads in {}", p.name) })
            .expanded(open)
            .focusable(true)
            .press_on_return()
            .w_full()
            .h(26.0)
            .pl(TEXT_X - BODY_X - TILE_PAD)
            .center_y()
            .radius(t.radius.md)
            .round_as(t);
        more = paint_state(more, &t.mat.row, States::default());
        tile = tile.child(more.child(text(words).font(t.ty.xs).color(t.ink_muted()).a11y_hidden()).on_press(Lab::fold_press(more_key(&p.id))));
    }
    tile
}

/// The amber count of things waiting.
fn count_pill(t: &Theme, key: &str, n: usize) -> El {
    row().key(key.to_owned()).h(18.0).min_w(18.0).px(6.0).radius(9.0).center().fill(t.c.warning.bg).child(text(n.to_string()).font(tabular(weight(t.ty.xs, t.ty.semibold))).color(t.c.warning.fg).a11y_hidden())
}

/// The quiet line under the cards: how many are snoozed and settled; a press lists them.
fn rest_line(t: &Theme, lab: &Lab) -> Option<El> {
    let snoozed = lab.data.threads.iter().filter(|x| x.snoozed.is_some()).count();
    let settled = lab.data.threads.iter().filter(|x| x.settled).count();
    if snoozed + settled == 0 {
        return None;
    }
    let open = lab.flipped.contains(REST_KEY);
    let mut parts = Vec::new();
    if snoozed > 0 {
        parts.push(format!("{snoozed} snoozed"));
    }
    if settled > 0 {
        parts.push(format!("{settled} settled"));
    }
    let words = parts.join(" · ");
    let mut r = row()
        .key("lab-e-rest")
        .role("button")
        .label(words.clone())
        .expanded(open)
        .focusable(true)
        .press_on_return()
        .w_full()
        .h(ROW_1 - 2.0)
        .pl(ROW_PX)
        .pr(ROW_PX)
        .gap(LEAD_GAP)
        .center_y()
        .radius(t.radius.lg)
        .round_as(t);
    r = paint_state(r, &t.mat.row, States::default());
    let r = r
        .child(row().key("lab-e-rest-icon").w(LEAD).child(glyph(&crate::icons::ARCHIVE_BOX, ICON, t.ink_faint())))
        .child(text(words).key("lab-e-rest-words").font(t.ty.xs).color(t.ink_muted()).grow(1.0).a11y_hidden())
        .child(glyph(if open { &crate::ui::icons::CHEVRON_DOWN } else { &crate::ui::icons::CHEVRON_RIGHT }, META_ICON, t.ink_faint()))
        .on_press(Lab::fold_press(REST_KEY));
    let mut s = col().key("lab-e-rest-group").w_full().gap(ROW_GAP).child(r);
    if open {
        let mut v: Vec<&LabThread> = lab.data.threads.iter().filter(|x| !Lab::active(x)).collect();
        v.sort_by_key(|x| (x.settled, x.age_min));
        let n = v.len().min(CAP);
        let mut list = col().key("lab-e-rest-list").role("listbox").label("Snoozed and settled").w_full().gap(ROW_GAP).focus_group();
        for (i, th) in v.into_iter().take(n).enumerate() {
            list = list.child(thread_row(t, lab, th, "lab-e-rest-", i, n, crate::sidebar::panel_bg(t), true));
        }
        s = s.child(list);
    }
    Some(s)
}

// ---------------------------------------------------------------------------------------------------------------------------------
// Rows.

/// What a row sits on: House's open row is the raised pebble (the selected wash where everything is flat).
fn row_under(t: &Theme, selected: bool) -> Color {
    match (selected, crate::view::flat()) {
        (false, _) => crate::sidebar::panel_bg(t),
        (true, true) => rune_ui_style::over(crate::sidebar::panel_bg(t), t.c.selected),
        (true, false) => raised_fill(t),
    }
}

/// A row's pill: the pointer's wash, the focus ring, and when selected House's raised pebble.
fn pill(t: &Theme, r: El, selected: bool) -> El {
    if crate::view::flat() { paint_state(r, &t.mat.row, States { selected, ..States::default() }) } else { paint_state(if selected { raised(t, r) } else { r }, &t.mat.row, States::default()) }
}

/// The unread dot's blue, taken toward the ink until it shows.
fn unread_ink(t: &Theme, under: Color) -> Color {
    seen_on(rune_ui_style::hex(if t.dark { "#5c9eff" } else { "#3082f6" }), t.ink(), under, DOT_CONTRAST)
}

/// A thread's state word and ink; None at rest.
fn state_word(t: &Theme, th: &LabThread) -> Option<(String, Color, bool)> {
    if let Some(when) = &th.snoozed {
        return Some((format!("Snoozed until {when}"), t.ink_muted(), false));
    }
    if th.settled {
        return Some(("Settled".to_owned(), t.ink_muted(), false));
    }
    match th.state {
        ThreadState::Working => Some(("Working".to_owned(), t.ink_muted(), false)),
        ThreadState::NeedsYou => Some(("Needs you".to_owned(), t.c.warning.fg, true)),
        ThreadState::Failed => Some(("Failed".to_owned(), t.c.danger.fg, true)),
        ThreadState::Done => Some(("Done".to_owned(), t.ink_muted(), false)),
        // Not started, stopped or long done: its last line says more than "Idle" (and every row keeps its second line).
        ThreadState::Idle => Some((th.line.trim_end_matches('.').to_owned(), t.ink_muted(), false)),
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

/// A two-line thread row. Line one: the title (semibold while unread) and its age at the right. Line two: the project (where the
/// list crosses projects) · the state word · the PR · the kittens. The lead is one mark: the status mark, else the unread dot.
#[allow(clippy::too_many_arguments)]
fn thread_row(t: &Theme, lab: &Lab, th: &LabThread, prefix: &str, i: usize, n: usize, ground: Color, project: bool) -> El {
    let selected = lab.is_selected(&th.id);
    let under = if selected { row_under(t, true) } else { ground };
    let key = format!("{prefix}{}", th.id);
    let pname = lab.data.projects.get(th.project).map(|p| p.name.as_str()).unwrap_or_default();
    let mut said = Vec::new();
    if th.unread {
        said.push("Unread".to_owned());
    }
    let word = state_word(t, th);
    if let Some((w, _, _)) = &word {
        said.push(match th.state {
            ThreadState::NeedsYou | ThreadState::Failed if Lab::active(th) => format!("{w}: {}", th.line),
            _ => w.clone(),
        });
    }
    said.push(age(th.age_min));
    if let Some(pr) = th.pr {
        said.push(format!("pull request {} {}", pr.number, pr_words(pr.state)));
    }
    if th.kittens > 0 {
        said.push(if th.kittens == 1 { "1 kitten".to_owned() } else { format!("{} kittens", th.kittens) });
    }
    said.push(format!("in {pname}"));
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
        .pl(ROW_PX)
        .pr(ROW_PX)
        .gap(LEAD_GAP)
        .radius(t.radius.lg)
        .round_as(t);
    let r = pill(t, r, selected);
    // The lead, on the title's line: the status mark, else the unread dot (one mark a row).
    let mark = match th.state {
        ThreadState::Working => Some(Mark::Working),
        ThreadState::NeedsYou => Some(Mark::NeedsYou),
        ThreadState::Failed => Some(Mark::Failed),
        _ => None,
    };
    let mark = if Lab::active(th) { mark } else { None };
    let mut lead = el().key(format!("{key}-lead")).size(MARK, MARK).a11y_hidden();
    if let Some(m) = mark {
        lead = lead.child(el().key(format!("{key}-mark")).size(MARK, MARK).child(crate::status_mark::glyph(t, m, MARK, under)));
    } else if th.unread {
        lead = lead.center().child(el().key(format!("{key}-unread")).size(7.0, 7.0).radius(3.5).fill(unread_ink(t, under)));
    }
    let lead = col().w(LEAD).h_full().child(lead.mt(9.0));
    let title = text(th.title.clone()).key(format!("{key}-title")).font(weight(t.ty.sm, if th.unread { t.ty.semibold } else { t.ty.regular })).color(t.ink()).truncate().grow(1.0).min_w(0.0).a11y_hidden();
    let when = text(age(th.age_min)).key(format!("{key}-age")).font(tabular(t.ty.xs)).color(t.ink_faint()).a11y_hidden();
    let line1 = row().w_full().gap(LEAD_GAP).center_y().child(title).child(when);
    let words = col().grow(1.0).min_w(0.0).h_full().justify_center().gap(2.0).child(line1).child(meta(t, th, &key, under, project.then_some(pname), word));
    r.child(lead).child(words).on_press(Lab::select_press(th.id.clone()))
}

/// The meta line: the project · the state word · the PR · the kittens, apart by faint middle dots.
fn meta(t: &Theme, th: &LabThread, key: &str, under: Color, project: Option<&str>, word: Option<(String, Color, bool)>) -> El {
    let mut parts: Vec<El> = Vec::new();
    if let Some(p) = project {
        parts.push(text(p.to_owned()).key(format!("{key}-project")).font(t.ty.xs).color(t.ink_muted()).truncate().min_w(24.0).shrink().a11y_hidden());
    }
    if let Some((w, ink, strong)) = word {
        parts.push(text(w).key(format!("{key}-state")).font(weight(t.ty.xs, if strong { t.ty.medium } else { t.ty.regular })).color(ink).truncate().min_w(24.0).shrink().a11y_hidden());
    }
    if let Some(pr) = th.pr {
        let (icon, ink) = match pr.state {
            PrState::Open => (&crate::icons::PULL_REQUEST, seen_on(t.c.success.solid, t.c.success.fg, under, 4.5)),
            PrState::Draft | PrState::Closed => (&crate::icons::PULL_REQUEST, t.ink_faint()),
            PrState::Merged => (&crate::icons::MERGED, t.ink_muted()),
        };
        parts.push(row().key(format!("{key}-pr")).gap(3.0).center_y().child(glyph(icon, META_ICON, ink)).child(text(pr.number.to_string()).font(tabular(t.ty.xs)).color(ink).a11y_hidden()));
    }
    if th.kittens > 0 {
        parts.push(row().key(format!("{key}-kittens")).gap(3.0).center_y().child(glyph(&crate::icons::PAW, META_ICON, t.ink_muted())).child(text(th.kittens.to_string()).font(tabular(t.ty.xs)).color(t.ink_muted()).a11y_hidden()));
    }
    let mut m = row().w_full().gap(5.0).center_y().min_w(0.0);
    for (i, p) in parts.into_iter().enumerate() {
        if i > 0 {
            m = m.child(text("·").font(t.ty.xs).color(t.ink_faint()).a11y_hidden());
        }
        m = m.child(p);
    }
    m
}

/// A one-line thread row for a cat's clowder: the mark, the title, the age, under the cat's name.
fn clowder_row(t: &Theme, lab: &Lab, th: &LabThread, i: usize, n: usize) -> El {
    let selected = lab.is_selected(&th.id);
    let under = row_under(t, selected);
    let key = format!("lab-e-clowder-{}", th.id);
    let pname = lab.data.projects.get(th.project).map(|p| p.name.as_str()).unwrap_or_default();
    let mark = match th.state {
        ThreadState::Working => Some(Mark::Working),
        ThreadState::NeedsYou => Some(Mark::NeedsYou),
        ThreadState::Failed => Some(Mark::Failed),
        _ => None,
    };
    let mut lead = el().key(format!("{key}-lead")).size(MARK, MARK).center().a11y_hidden();
    if let Some(m) = mark {
        lead = lead.child(crate::status_mark::glyph(t, m, MARK, under));
    } else if th.unread {
        lead = lead.child(el().size(7.0, 7.0).radius(3.5).fill(unread_ink(t, under)));
    }
    let r = row()
        .key(key.clone())
        .role("option")
        .label(th.title.clone())
        .description(format!("{}, in {pname}", state_word(t, th).map(|w| w.0).unwrap_or_else(|| age(th.age_min))))
        .help(th.title.clone())
        .focusable(true)
        .position_in_set(i + 1, n)
        .focus_selected(selected)
        .press_on_return()
        .w_full()
        .h(ROW_1)
        .pl(TEXT_X - BODY_X)
        .pr(ROW_PX)
        .gap(LEAD_GAP)
        .center_y()
        .radius(t.radius.lg)
        .round_as(t);
    pill(t, r, selected)
        .child(lead)
        .child(text(th.title.clone()).key(format!("{key}-title")).font(weight(t.ty.xs, if th.unread { t.ty.semibold } else { t.ty.regular })).color(t.ink()).truncate().grow(1.0).min_w(0.0).a11y_hidden())
        .child(text(age(th.age_min)).font(tabular(t.ty.xs)).color(t.ink_faint()).a11y_hidden())
        .on_press(Lab::select_press(th.id.clone()))
}

/// A cat's face at 20 points: the illustrated tile, and while it works a thin turning ring round it (outside the column, so the
/// tile itself stays on [`ICON_X`]).
fn face_in(t: &Theme, key: &str, face: &str, working: bool, under: Color) -> El {
    let mut b = el().key(key.to_owned()).size(LEAD, FACE).a11y_hidden().child(crate::faces::portrait(t, &format!("{key}-tile"), face, FACE));
    if working {
        let (gap, stroke) = (1.5, 1.5);
        let outer = FACE + 2.0 * (gap + stroke);
        let r = outer / 2.0 - stroke / 2.0;
        let c = seen_on(t.identity().solid, t.identity().fg, under, RING_CONTRAST);
        let track = rune::Shape::new().stroke_path(&circle(outer / 2.0, r), stroke, LineCap::Round, c.alpha(if t.dark { 0.28 } else { 0.22 }));
        let sweep = rune::Shape::new().stroke_path(&arc(outer / 2.0, r, 120.0), stroke, LineCap::Round, c);
        let mut moving = el().key(format!("{key}-arc")).size(outer, outer).shape(sweep).absolute(-(gap + stroke), -(gap + stroke));
        if !t.reduced_motion {
            moving = moving.looping(rune::LoopSpec::rotation(2.4));
        }
        b = b.child(el().size(outer, outer).shape(track).absolute(-(gap + stroke), -(gap + stroke))).child(moving);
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

/// A quiet one-line row where a list is empty: an icon, the words, a hint; a press does the one thing.
fn quiet_row(t: &Theme, key: &str, icon: &'static rune::Icon, words: &str, hint: &str, sel: &str) -> El {
    let r = row().key(key.to_owned()).role("button").label(words.to_owned()).description(hint.to_owned()).focusable(true).press_on_return().w_full().h(ROW_1).pl(ROW_PX).pr(ROW_PX).gap(LEAD_GAP).center_y().radius(t.radius.lg).round_as(t);
    paint_state(r, &t.mat.row, States::default())
        .child(row().key(format!("{key}-icon")).w(LEAD).child(glyph(icon, ICON, t.ink_muted())))
        .child(row().grow(1.0).min_w(0.0).gap(6.0).center_y().child(text(words.to_owned()).font(weight(t.ty.sm, t.ty.medium)).color(t.ink()).a11y_hidden()).child(text(hint.to_owned()).font(t.ty.xs).color(t.ink_faint()).truncate().min_w(0.0).shrink().a11y_hidden()))
        .on_press(Lab::select_press(sel.to_owned()))
}

/// A quiet empty state for a whole place, with its one action.
fn quiet_empty(t: &Theme, key: &str, icon: &'static rune::Icon, title: &str, words: &str, action: Option<(&str, &str, &str)>) -> El {
    let mut c = col()
        .key(key.to_owned())
        .w_full()
        .pt(t.space.at(10.0))
        .px(t.space.at(4.0))
        .gap(t.space.at(1.5))
        .items_center()
        .child(crate::ui::base::paint(row().size(40.0, 40.0).center().radius(t.radius.lg).round_as(t), &t.mat.well.base).child(glyph(icon, 20.0, t.ink_muted())).mb(t.space.at(1.5)))
        .child(text(title.to_owned()).font(weight(t.ty.sm, t.ty.semibold)).color(t.ink()).role("heading").level(2))
        .child(text(words.to_owned()).font(t.ty.xs).color(t.ink_muted()).wrap().min_w(0.0).align(rune::Align::Center));
    if let Some((k, label, sel)) = action {
        let b = Button::new(k, label).variant(ButtonVariant::Secondary).size(Size::Sm).icon(&crate::ui::icons::PLUS).on_press(Lab::select_press(sel.to_owned())).build(t);
        c = c.child(row().pt(t.space.at(2.0)).child(b));
    }
    c
}

// ---------------------------------------------------------------------------------------------------------------------------------
// The other places.

/// Every active thread, needs you and working first, then the newest; a long list shows [`CAP`] and "Show n more".
fn all_threads(t: &Theme, lab: &Lab, b: El) -> El {
    let mut v: Vec<&LabThread> = lab.data.threads.iter().filter(|x| Lab::active(x)).collect();
    if v.is_empty() {
        return b.child(quiet_empty(t, "lab-e-empty-threads", &crate::icons::COMPOSE, "No threads yet", "Start one and it shows here, what needs you first.", Some(("lab-e-empty-new", "New thread", "new-thread"))));
    }
    v.sort_by_key(|x| thread_rank(x));
    let all = lab.flipped.contains(ALL_KEY);
    let total = v.len();
    let shown = if all { total } else { total.min(CAP) };
    let mut list = col().key("lab-e-all-list").role("listbox").label("Threads").w_full().gap(ROW_GAP).focus_group();
    for (i, th) in v.into_iter().take(shown).enumerate() {
        list = list.child(thread_row(t, lab, th, "lab-", i, shown, crate::sidebar::panel_bg(t), true));
    }
    let mut b = b.child(section_head(t, "all", &format!("{total} open"), None)).child(list.mt(ROW_GAP));
    if total > CAP {
        b = b.child(show_more(t, "lab-e-all-more", if all { "Show fewer".to_owned() } else { format!("Show {} more", total - CAP) }, ALL_KEY));
    }
    b
}

fn show_more(t: &Theme, key: &str, words: String, fold: &str) -> El {
    let r = row().key(key.to_owned()).role("button").label(words.clone()).focusable(true).press_on_return().w_full().h(ROW_1).pl(TEXT_X - BODY_X).center_y().radius(t.radius.lg).round_as(t);
    paint_state(r, &t.mat.row, States::default()).child(text(words).font(weight(t.ty.xs, t.ty.medium)).color(t.ink_muted()).a11y_hidden()).on_press(Lab::fold_press(fold.to_owned()))
}

/// Cats: every cat as a two-line row with its clowder nested under it; napping cats last, under their own quiet header.
fn cats_place(t: &Theme, lab: &Lab, mut b: El) -> El {
    if lab.data.cats.is_empty() {
        return b.child(quiet_empty(t, "lab-e-empty-cats", &crate::icons::CAT, "No cats yet", "A cat is an assistant you make: it keeps an area going, opens threads and reports back.", Some(("lab-e-empty-new-cat", "New cat", "new-cat"))));
    }
    let order = cats_in_order(lab);
    let (busy, napping): (Vec<usize>, Vec<usize>) = order.into_iter().partition(|&c| lab.cat_state(c) != ThreadState::Idle);
    let n = lab.data.cats.len();
    let mut i = 0;
    for (key, title, group) in [("busy", "At work", busy), ("napping", "Napping", napping)] {
        if group.is_empty() {
            continue;
        }
        let mut list = col().key(format!("lab-e-cats-{key}")).role("listbox").label(title).w_full().gap(ROW_GAP).focus_group();
        for c in group {
            list = list.child(cat_card_row(t, lab, c, i, n));
            i += 1;
        }
        let first = key == "busy" || !b_has_busy(lab);
        let s = col().w_full().gap(ROW_GAP).child(section_head(t, key, title, None)).child(list);
        b = b.child(if first { s } else { s.mt(SECTION_GAP) });
    }
    b
}

fn b_has_busy(lab: &Lab) -> bool {
    (0..lab.data.cats.len()).any(|c| lab.cat_state(c) != ThreadState::Idle)
}

/// A cat in the Cats place: the face, the name and its state, its purpose; a chevron folds its clowder, nested under it.
fn cat_card_row(t: &Theme, lab: &Lab, c: usize, i: usize, n: usize) -> El {
    let cat = &lab.data.cats[c];
    let id = format!("cat:{}", cat.id);
    let selected = lab.is_selected(&id);
    let under = row_under(t, selected);
    let st = lab.cat_state(c);
    let (word, ink, _) = cat_doing(t, lab, c);
    let clowder: Vec<&LabThread> = {
        let mut v: Vec<&LabThread> = lab.clowder(c).filter(|x| Lab::active(x)).collect();
        v.sort_by_key(|x| thread_rank(x));
        v
    };
    let fold = clowder_key(&cat.id);
    let shut = lab.is_folded(&fold, st == ThreadState::Idle);
    let key = format!("lab-e-cats-row-{}", cat.id);
    let k = clowder.len();
    let mut r = row()
        .key(key.clone())
        .role("option")
        .label(cat.name.clone())
        .description(format!("{word}. {}. {k} threads", cat.purpose))
        .expanded(!shut)
        .focusable(true)
        .position_in_set(i + 1, n)
        .focus_selected(selected)
        .press_on_return()
        .w_full()
        .h(ROW_2)
        .pl(ROW_PX)
        .pr(ROW_PX - 2.0)
        .gap(LEAD_GAP)
        .center_y()
        .radius(t.radius.lg)
        .round_as(t);
    r = pill(t, r, selected);
    let line1 = row()
        .w_full()
        .gap(6.0)
        .center_y()
        .child(text(cat.name.clone()).key(format!("{key}-name")).font(weight(t.ty.sm, t.ty.medium)).color(t.ink()).a11y_hidden())
        .child(if st == ThreadState::Idle { el() } else { text(word).font(weight(t.ty.xs, t.ty.medium)).color(ink).a11y_hidden() })
        .child(el().grow(1.0));
    let line1 = match cat_dot(t, st, under) {
        Some(d) => line1.child(el().key(format!("{key}-dot")).size(7.0, 7.0).radius(3.5).fill(d).a11y_hidden()),
        None => line1,
    };
    let words = col().grow(1.0).min_w(0.0).gap(2.0).child(line1).child(text(cat.purpose.clone()).key(format!("{key}-purpose")).font(t.ty.xs).color(t.ink_muted()).truncate().min_w(0.0).a11y_hidden());
    let id2 = cat.id.clone();
    // The chevron is the pointer's way to fold; it stays out of the accessibility tree (a button inside an option is not allowed),
    // and the row itself says whether it is expanded.
    let chevron = row().key(format!("{key}-fold")).size(22.0, 22.0).center().radius(t.radius.md).round_as(t).a11y_hidden();
    let chevron = paint_state(chevron, &t.mat.ghost, States::default())
        .child(glyph(if shut { &crate::ui::icons::CHEVRON_RIGHT } else { &crate::ui::icons::CHEVRON_DOWN }, META_ICON, t.ink_faint()))
        .on_press(Lab::fold_press(clowder_key(&id2)));
    let mut face = el().key(format!("{key}-lead")).w(LEAD).h(FACE).child(face_in(t, &format!("{key}-face"), &cat.face, st == ThreadState::Working, under));
    face = face.a11y_hidden();
    r = r.child(face).child(words);
    if k > 0 {
        r = r.child(chevron);
    }
    let r = r.on_press(Lab::select_press(id));
    let mut g = col().key(format!("{key}-group")).w_full().gap(ROW_GAP).child(r);
    if !shut && k > 0 {
        let shown = k.min(5);
        let mut list = col().key(format!("{key}-clowder")).role("listbox").label(format!("{}'s clowder", cat.name)).w_full().gap(ROW_GAP).focus_group();
        for (j, th) in clowder.into_iter().take(shown).enumerate() {
            list = list.child(clowder_row(t, lab, th, j, shown));
        }
        g = g.child(list);
        if k > shown {
            g = g.child(row().w_full().h(24.0).pl(TEXT_X - BODY_X + LEAD).center_y().child(text(format!("and {} more", k - shown)).font(t.ty.xs).color(t.ink_faint())));
        }
    }
    g
}

/// Needs you: what waits for the person, then what could not go on; the second line says what each needs.
fn needs_place(t: &Theme, lab: &Lab, mut b: El) -> El {
    let pick = |st: ThreadState| -> Vec<&LabThread> {
        let mut v: Vec<&LabThread> = lab.data.threads.iter().filter(|x| Lab::active(x) && x.state == st).collect();
        v.sort_by_key(|x| x.age_min);
        v
    };
    let (needs, failed) = (pick(ThreadState::NeedsYou), pick(ThreadState::Failed));
    if needs.is_empty() && failed.is_empty() {
        return b.child(quiet_empty(t, "lab-e-empty-needs", &crate::ui::icons::INBOX, "Nothing waits for you", "When a thread asks something or cannot go on, it shows here.", None));
    }
    let mut first = true;
    for (key, title, v) in [("needs", "Waiting for you", needs), ("failed", "Could not go on", failed)] {
        if v.is_empty() {
            continue;
        }
        let n = v.len();
        let mut list = col().key(format!("lab-e-{key}-list")).role("listbox").label(title).w_full().gap(ROW_GAP).focus_group();
        for (i, th) in v.into_iter().enumerate() {
            list = list.child(ask_row(t, lab, th, i, n));
        }
        let s = col().w_full().gap(ROW_GAP).child(section_head(t, key, title, None)).child(list);
        b = b.child(if first { s } else { s.mt(SECTION_GAP) });
        first = false;
    }
    b
}

/// A row in Needs you: the mark; the title and its age; what it needs (in the state's colour) · the project.
fn ask_row(t: &Theme, lab: &Lab, th: &LabThread, i: usize, n: usize) -> El {
    let selected = lab.is_selected(&th.id);
    let under = row_under(t, selected);
    let key = format!("lab-{}", th.id);
    let pname = lab.data.projects.get(th.project).map(|p| p.name.as_str()).unwrap_or_default();
    let (m, ink) = if th.state == ThreadState::NeedsYou { (Mark::NeedsYou, t.c.warning.fg) } else { (Mark::Failed, t.c.danger.fg) };
    let r = row()
        .key(key.clone())
        .role("option")
        .label(th.title.clone())
        .description(format!("{}, {}, in {pname}", th.line, age(th.age_min)))
        .help(th.title.clone())
        .focusable(true)
        .position_in_set(i + 1, n)
        .focus_selected(selected)
        .press_on_return()
        .w_full()
        .h(ROW_2)
        .pl(ROW_PX)
        .pr(ROW_PX)
        .gap(LEAD_GAP)
        .radius(t.radius.lg)
        .round_as(t);
    let lead = col().w(LEAD).h_full().child(el().key(format!("{key}-mark")).size(MARK, MARK).mt(9.0).child(crate::status_mark::glyph(t, m, MARK, under)).a11y_hidden());
    let line1 = row()
        .w_full()
        .gap(LEAD_GAP)
        .center_y()
        .child(text(th.title.clone()).key(format!("{key}-title")).font(weight(t.ty.sm, if th.unread { t.ty.semibold } else { t.ty.regular })).color(t.ink()).truncate().grow(1.0).min_w(0.0).a11y_hidden())
        .child(text(age(th.age_min)).font(tabular(t.ty.xs)).color(t.ink_faint()).a11y_hidden());
    let line2 = row()
        .w_full()
        .gap(5.0)
        .center_y()
        .min_w(0.0)
        .child(text(th.line.trim_end_matches('.').to_owned()).key(format!("{key}-line")).font(weight(t.ty.xs, t.ty.medium)).color(ink).truncate().min_w(24.0).shrink().a11y_hidden())
        .child(text("·").font(t.ty.xs).color(t.ink_faint()).a11y_hidden())
        .child(text(pname.to_owned()).font(t.ty.xs).color(t.ink_muted()).truncate().min_w(24.0).shrink().a11y_hidden());
    pill(t, r, selected).child(lead).child(col().grow(1.0).min_w(0.0).h_full().justify_center().gap(2.0).child(line1).child(line2)).on_press(Lab::select_press(th.id.clone()))
}

/// Briefing: one sentence of what happened, then what waits, what finished and what is unread.
fn briefing_place(t: &Theme, lab: &Lab, mut b: El) -> El {
    let all = || lab.data.threads.iter().filter(|x| Lab::active(x));
    let mut waiting: Vec<&LabThread> = all().filter(|x| matches!(x.state, ThreadState::NeedsYou | ThreadState::Failed)).collect();
    waiting.sort_by_key(|x| (x.state != ThreadState::NeedsYou, x.age_min));
    let mut done: Vec<&LabThread> = all().filter(|x| x.state == ThreadState::Done && x.age_min < 12 * 60).collect();
    done.sort_by_key(|x| x.age_min);
    let unread = all().filter(|x| x.unread).count();
    if waiting.is_empty() && done.is_empty() && unread == 0 {
        return b.child(quiet_empty(t, "lab-e-empty-briefing", &crate::icons::BRIEFING, "Nothing new", "What happens while you are away is gathered here.", None));
    }
    let mut parts = Vec::new();
    let needs = waiting.iter().filter(|x| x.state == ThreadState::NeedsYou).count();
    if needs > 0 {
        parts.push(format!("{needs} need you"));
    }
    if waiting.len() > needs {
        parts.push(format!("{} could not go on", waiting.len() - needs));
    }
    if !done.is_empty() {
        parts.push(format!("{} finished", done.len()));
    }
    if unread > 0 {
        parts.push(format!("{unread} unread"));
    }
    b = b.child(text(format!("While you were away: {}.", parts.join(", "))).key("lab-e-briefing-line").font(t.ty.sm).color(t.ink()).wrap().min_w(0.0).ml(ROW_PX).mr(ROW_PX).mt(4.0).mb(SECTION_GAP - 4.0));
    let mut first = true;
    for (key, title, v) in [("brief-waiting", "Waiting", waiting), ("brief-finished", "Finished", done)] {
        if v.is_empty() {
            continue;
        }
        let n = v.len().min(12);
        let mut list = col().key(format!("lab-e-{key}-list")).role("listbox").label(title).w_full().gap(ROW_GAP).focus_group();
        for (i, th) in v.into_iter().take(n).enumerate() {
            list = list.child(thread_row(t, lab, th, &format!("lab-e-{key}-"), i, n, crate::sidebar::panel_bg(t), true));
        }
        let s = col().w_full().gap(ROW_GAP).child(section_head(t, key, title, None)).child(list);
        b = b.child(if first { s } else { s.mt(SECTION_GAP) });
        first = false;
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

/// Usage: the five-hour limit and the week, each a bar; then the busiest projects by threads at work.
fn usage_place(t: &Theme, lab: &Lab) -> El {
    let Some(five) = five_hour(lab) else {
        return quiet_empty(t, "lab-e-empty-usage", &crate::icons::GAUGE, "Nothing used yet", "Your limits and what each thread spent show here.", None);
    };
    let week = (five / 2 + 9).min(100);
    let bar = |key: &str, title: &str, pct: u32, when: &str| -> El {
        let ink = if pct >= 80 { t.c.warning.solid } else { t.identity().solid };
        let track = row().w_full().h(6.0).radius(3.0).fill(t.ink_muted().alpha(if t.dark { 0.25 } else { 0.16 })).child(el().w_frac(pct as f32 / 100.0).h_full().radius(3.0).fill(ink));
        col()
            .key(key.to_owned())
            .w_full()
            .px(ROW_PX)
            .gap(6.0)
            .child(row().w_full().child(text(title.to_owned()).font(weight(t.ty.sm, t.ty.medium)).color(t.ink()).grow(1.0)).child(text(format!("{pct}%")).font(tabular(t.ty.sm)).color(t.ink_muted())))
            .child(track)
            .child(text(when.to_owned()).font(t.ty.xs).color(t.ink_muted()))
    };
    let mut c = col().key("lab-e-usage").w_full().pt(4.0).gap(SECTION_GAP).child(bar("lab-e-usage-five", "Five hours", five, "Resets at 17:00")).child(bar("lab-e-usage-week", "This week", week, "Resets Monday"));
    // The projects with the most threads at work, as rows.
    let mut busy: Vec<(usize, usize)> = (0..lab.data.projects.len()).map(|p| (p, lab.threads_in(p).filter(|x| matches!(x.state, ThreadState::Working | ThreadState::NeedsYou)).count())).filter(|x| x.1 > 0).collect();
    busy.sort_by_key(|x| std::cmp::Reverse(x.1));
    busy.truncate(5);
    if !busy.is_empty() {
        let mut list = col().key("lab-e-usage-projects").w_full().gap(ROW_GAP);
        for (p, n) in busy {
            let pr = &lab.data.projects[p];
            list = list.child(
                row()
                    .w_full()
                    .h(ROW_1)
                    .pl(ROW_PX)
                    .pr(ROW_PX)
                    .gap(LEAD_GAP)
                    .center_y()
                    .child(row().w(LEAD).child(glyph(&crate::ui::icons::FOLDER, ICON, Lab::hue(t, pr.hue, crate::sidebar::panel_bg(t)))))
                    .child(text(pr.name.clone()).font(t.ty.sm).color(t.ink()).truncate().min_w(0.0).grow(1.0))
                    .child(text(if n == 1 { "1 at work".to_owned() } else { format!("{n} at work") }).font(tabular(t.ty.xs)).color(t.ink_muted())),
            );
        }
        c = c.child(col().w_full().gap(ROW_GAP).child(section_head(t, "usage-projects", "At work now", None)).child(list));
    }
    c
}

/// Help's and Settings' pages as one-line rows.
fn link_list(t: &Theme, key: &str, items: &[(&str, &'static rune::Icon)]) -> El {
    let n = items.len();
    let mut l = col().key(format!("lab-e-links-{key}")).role("listbox").label(key.to_owned()).w_full().gap(ROW_GAP).focus_group();
    for (i, (words, icon)) in items.iter().enumerate() {
        let id = format!("{key}:{}", words.to_lowercase().replace(' ', "-"));
        let selected = false;
        let r = row()
            .key(format!("lab-e-link-{id}"))
            .role("option")
            .label((*words).to_owned())
            .focusable(true)
            .position_in_set(i + 1, n)
            .press_on_return()
            .w_full()
            .h(ROW_1)
            .pl(ROW_PX)
            .pr(ROW_PX)
            .gap(LEAD_GAP)
            .center_y()
            .radius(t.radius.lg)
            .round_as(t);
        l = l.child(pill(t, r, selected).child(row().w(LEAD).child(glyph(icon, ICON, t.ink_muted()))).child(text((*words).to_owned()).font(t.ty.sm).color(t.ink()).a11y_hidden()).on_press(Lab::select_press(id)));
    }
    l
}

// ---------------------------------------------------------------------------------------------------------------------------------
// Scenes.

/// The lab's scenes for this option (`scenes.rs`, `sidebar-lab-e-*`): the power user at Home unless `which` says otherwise.
pub fn scene(s: &mut App, which: &str) {
    let preset = match which {
        "empty" | "empty-cats" => Preset::Empty,
        "new" => Preset::NewUser,
        "extreme" | "extreme-cats" => Preset::Extreme,
        _ => Preset::Power,
    };
    let mut lab = Lab::new(preset);
    lab.option = super::Opt::E;
    match which {
        "cats" | "empty-cats" | "extreme-cats" => lab.rail = "cats".to_owned(),
        "threads" => lab.rail = "threads".to_owned(),
        "needs" => lab.rail = "needs-you".to_owned(),
        "rounds" => lab.rail = "rounds".to_owned(),
        "briefing" => lab.rail = "briefing".to_owned(),
        "usage" => lab.rail = "usage".to_owned(),
        "states" => {
            // A selected thread in the Threads section, the second project folded, the snoozed and settled list open.
            lab.selected = top_threads(&lab).get(1).map(|x| x.id.clone());
            if let Some(p) = lab.data.projects.get(1).map(|p| project_key(&p.id)) {
                lab.toggle_fold(&p);
            }
            if let Some(p) = lab.data.projects.first().map(|p| more_key(&p.id)) {
                lab.flipped.insert(p);
            }
            lab.flipped.insert(REST_KEY.to_owned());
        }
        _ => {}
    }
    s.lab = Some(Box::new(lab));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_options_pick_falls_back_to_home() {
        let mut l = Lab::new(Preset::Power);
        l.rail = "project:acme-api".to_owned();
        assert_eq!(place(&l), Place::Home);
        l.rail = "cats".to_owned();
        assert_eq!(place(&l), Place::Cats);
        assert_eq!(Place::Threads.tile(), Place::Home);
    }

    #[test]
    fn the_columns_line_up() {
        assert_eq!(ICON_X, 16.0);
        assert_eq!(TEXT_X, 44.0);
    }
}
