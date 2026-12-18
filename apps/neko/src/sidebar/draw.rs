//! The sidebar's drawing (docs/knowledge/app-shell.md, "The sidebar"; docs/knowledge/design.md, "Sidebar"): option E of the Sidebar
//! lab, the owner's pick. A 56 point rail of places on the window's ground and, where the place has one, the panel beside it showing
//! that place, inside the window's one grey card ([`super::card`]), which holds the main area too; one hairline in the card divides
//! the panel from the main area (the owner, 2026-12-16). It draws a [`Side`] and nothing else, so the real app ([`super::real`]) and
//! the lab (`crate::sidebar_lab`) share it.
//!
//! * **The rail:** places only, as 16 point icons on one stroke: Home, Needs you (the amber count), Cats, Rounds, Briefing and
//!   Usage; Help and Settings at the foot. The lit place is a filled rounded tile (House's raised pebble); every tile says its name
//!   and its key in a tooltip to its right. Needs you, Rounds, Briefing, Usage, Help and Settings open their page and hide the panel
//!   ([`Place::has_panel`]); the rail lights the page, and the main area takes the panel's width.
//! * **Home** (the default): "Home" with Search and New thread at the right; then three sections, 20 points apart:
//!   - **Cats:** one row across the panel: the top six cats that fit, the busy ones first (needs you, working, could not go on),
//!     then the most recent. Each is its 28 point face (its ring turning while it works, an amber or red dot when it needs the
//!     person or could not go on) with its name under it. "+ New cat" ends the row; where more cats are than fit, "All ›" after it
//!     opens the Cats place. With no cat, the row is the one compact "+ New cat" line.
//!   - **Threads:** the top six threads across projects, needs you then working first, then the most recent. Two-line rows:
//!     the title with its age at the right; the project · the state word · the PR · the kittens. "All ›" opens every thread.
//!   - **Projects:** a card each: the folder on the project's hue, the name (it opens the Project page) and a chevron that folds
//!     it; its three latest threads, then "and N more". Under the cards, one quiet line counts what is snoozed and settled.
//! * **Cats:** "Cats" with "New cat" at the right; every cat as a two-line row (face, name, state; its purpose), its clowder
//!   threads nested under it (folding), napping cats last.
//! * **One mark a row:** a thread's lead is its status mark (the turning ring, the amber or red dot) or, at rest, its unread dot;
//!   an unread title is semibold either way.
//! * **Filipiuk's rule:** "Home", every section's header, each row's lead (face, mark, folder), the first face of Home's cats and the
//!   quiet line's icon start at one x, [`ICON_X`] from the panel's left edge; every title, name and line starts at [`TEXT_X`].
//!
//! No button sits inside a list option: a cat's fold chevron is the pointer's only and stays out of the accessibility tree.

use rune::{Color, El, Key, KeyEvent, LineCap, Side as Edge, Tx, col, el, row, text};
use rune_ui_style::{ButtonVariant, tabular, weight};

use super::model::{ALL_KEY, Act, PrState, REST_KEY, Side, Source, Thread, ThreadState, Trouble, clowder_key, hue, more_key, project_key};
pub use super::model::Place;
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
/// Every icon in the rail and the panel.
const ICON: f32 = 16.0;
/// The panel's header ("Home" and its buttons).
pub const HEAD: f32 = 44.0;
/// How far the sections sit in from the panel's edges, both sides.
pub const BODY_X: f32 = 8.0;
/// A row's own padding, both sides (the pill reaches this far past the icons and the ages): T3 Code's 10, so every left edge is 18
/// points from the panel's.
pub const ROW_PX: f32 = 10.0;
/// Where every icon and every header's words start, from the panel's left edge.
pub const ICON_X: f32 = BODY_X + ROW_PX;
/// The lead column (a face, a mark, a folder) and the gap after it.
pub const LEAD: f32 = 20.0;
pub const LEAD_GAP: f32 = 8.0;
/// Where every title, name and line starts, from the panel's left edge.
pub const TEXT_X: f32 = ICON_X + LEAD + LEAD_GAP;
/// A project card's inner padding: its rows sit this far in, and pad this much less, so their icons stay on [`ICON_X`].
const TILE_PAD: f32 = 4.0;
/// Row heights: a single line, a cat, a two-line row, a section header.
pub const ROW_1: f32 = 30.0;
pub const ROW_CAT: f32 = 32.0;
pub const ROW_2: f32 = 44.0;
/// A thread row, T3 Code's (measured from its screenshots at 1440 x 900): [`ROW_PAD_TOP`] above, a [`LINE_H`] top line (the
/// project's badge and name, the status), a [`LINE_H`] title, a [`LINE_3`] third line (the branch, the provider's mark), and
/// [`ROW_PAD_BOTTOM`] below: 77 points, [`THREAD_GAP`] apart (an 83 point pitch).
pub const ROW_PAD_TOP: f32 = 4.0;
pub const LINE_H: f32 = 24.0;
pub const LINE_3: f32 = 18.0;
pub const ROW_PAD_BOTTOM: f32 = 7.0;
pub const THREAD_GAP: f32 = 6.0;
/// The project's badge (T3's `ProjectMonogram`, `size-4`) and the gap after it.
pub const BADGE: f32 = 16.0;
pub const BADGE_GAP: f32 = 8.0;
/// The provider's mark at a row's right.
pub const PROVIDER: f32 = 14.0;
pub const SEC_HEAD: f32 = 28.0;
/// The space between sections, between stacked rows, and between project cards.
pub const SECTION_GAP: f32 = 20.0;
pub const ROW_GAP: f32 = 2.0;
pub const CARD_GAP: f32 = 8.0;
/// A cat's face in a row.
const FACE: f32 = 20.0;
/// Home's cats: a cell each ([`CELL`] wide, [`ROW_FACES`] high), the face [`FACE_CELL`] across with the name under it; [`CELLS`] cells
/// fit across the panel, "+ New cat" and "All ›" among them.
pub const CELL: f32 = 48.0;
pub const FACE_CELL: f32 = 28.0;
pub const ROW_FACES: f32 = 56.0;
pub const CELLS: usize = 5;
/// The icons on a meta line.
const META_ICON: f32 = 12.0;
/// How many cats and threads Home shows; how many threads a project card shows; the cap of a long list.
pub const TOP: usize = 6;
pub const CARD_ROWS: usize = 3;
const CAP: usize = 30;

/// How far from the window's top the card, and the panel's header in it, start: under the traffic lights, which stand over the rail.
pub fn card_top() -> f32 {
    BAND - super::INSET
}

/// A press: the act, done by the app or by the lab.
fn act(v: &Side, a: Act) -> impl Fn(&mut App, &mut Tx) + 'static {
    let src = v.src;
    move |s: &mut App, tx: &mut Tx| match src {
        Source::Real => super::real::act(s, &a, tx),
        Source::Lab => crate::sidebar_lab::act(s, &a),
    }
}

/// A press for rune-ui's Button, whose handler has no `Tx`: only for the acts that need none (Search, New thread, New cat).
fn act_plain(v: &Side, a: Act) -> impl Fn(&mut App) + 'static {
    let src = v.src;
    move |s: &mut App| match src {
        Source::Real => super::real::act_plain(s, &a),
        Source::Lab => crate::sidebar_lab::act(s, &a),
    }
}

/// A right-click that opens a menu, in the real app only (the lab has none).
fn on_menu(v: &Side, e: El, a: Act) -> El {
    if v.src != Source::Real {
        return e;
    }
    let f = act(v, a);
    e.on_secondary_press(move |s: &mut App, _: rune::PointerPress, tx: &mut Tx| f(s, tx))
}

/// A thread's open menu, anchored at the right of the first row that shows the thread.
fn with_thread_menu(v: &Side, e: El, id: &str) -> El {
    let Some(m) = v.menus else { return e };
    if v.menu_placed.get() {
        return e;
    }
    match m.thread_menu(id, &mut v.layer.borrow_mut()) {
        Some(anchor) => {
            v.menu_placed.set(true);
            e.child(anchor.pin(None, Some(6.0), Some(ROW_PX), None))
        }
        None => e,
    }
}

// ---------------------------------------------------------------------------------------------------------------------------------
// The orders.

/// A thread's rank: needs you, then working, then the rest; pinned first in each; each newest first.
fn thread_rank(t: &Thread) -> (u8, bool, u64) {
    let r = match t.state {
        ThreadState::NeedsYou => 0,
        ThreadState::Working => 1,
        _ => 2,
    };
    (r, !t.pinned, t.idle_s)
}

/// Home's threads: the top [`TOP`] active threads across projects.
pub fn top_threads<'a>(v: &Side<'a>) -> Vec<&'a Thread> {
    let mut l: Vec<&Thread> = v.data.threads.iter().filter(|x| super::model::Data::active(x)).collect();
    l.sort_by_key(|x| thread_rank(x));
    l.truncate(TOP);
    l
}

/// Every cat in order: the busy ones first (needs you, working, could not go on), then the most recent; napping cats last.
pub fn cats_in_order(v: &Side) -> Vec<usize> {
    let mut l: Vec<usize> = (0..v.data.cats.len()).collect();
    l.sort_by_key(|&c| {
        let cat = &v.data.cats[c];
        let r = match cat.state {
            ThreadState::NeedsYou => 0,
            ThreadState::Working => 1,
            ThreadState::Failed => 2,
            _ => 3,
        };
        (r, cat.idle_s)
    });
    l
}

/// Home's cats: the first [`TOP`] of [`cats_in_order`].
pub fn top_cats(v: &Side) -> Vec<usize> {
    let mut l = cats_in_order(v);
    l.truncate(TOP);
    l
}

/// The cats Home's row shows: the first of [`top_cats`] that fit beside "+ New cat", and whether "All ›" follows it (more cats than
/// fit). The row has [`CELLS`] cells: up to four cats and "+ New cat"; past that, three, "+ New cat" and "All ›".
pub fn row_cats(v: &Side) -> (Vec<usize>, bool) {
    let mut l = top_cats(v);
    let more = v.data.cats.len() + 1 > CELLS;
    l.truncate(if more { CELLS - 2 } else { CELLS - 1 });
    (l, more)
}

/// A project's latest active threads, pinned first, newest first.
fn latest_in<'a>(v: &Side<'a>, p: usize) -> Vec<&'a Thread> {
    let mut l: Vec<&Thread> = v.data.threads_in(p).filter(|x| super::model::Data::active(x)).collect();
    l.sort_by_key(|x| (!x.pinned, x.idle_s));
    l
}

// ---------------------------------------------------------------------------------------------------------------------------------
// The view.

/// The whole sidebar as it stands in the window row: the rail, the card's inset, and the panel where the place has one
/// ([`Side::has_panel`]) with the one hairline that divides it from the main area. No line between the rail and the card; the card
/// itself is drawn behind by the window ([`super::card`]), so the panel has no fill of its own.
pub fn view(t: &Theme, v: &Side) -> El {
    let panel = v.has_panel();
    let mut r = row().key("sidebar-root").w(super::outer_width(panel)).h_full().child(rail(t, v));
    if panel {
        r = r.child(card(t, v));
    }
    r
}

// ---------------------------------------------------------------------------------------------------------------------------------
// The rail.

fn rail(t: &Theme, v: &Side) -> El {
    let lit = v.lit.tile();
    let needs = v.waiting;
    let places: [(Place, &'static rune::Icon, &str); 6] = [
        (Place::Home, &crate::ui::icons::HOME, "⌘1"),
        (Place::NeedsYou, &crate::ui::icons::INBOX, "⌘2"),
        (Place::Cats, &crate::icons::PAW, ""),
        (Place::Rounds, &crate::icons::ROUNDS, "⌘3"),
        (Place::Briefing, &crate::icons::BRIEFING, "⌘4"),
        (Place::Usage, &crate::icons::GAUGE, "⌘5"),
    ];
    let mut top = col().key("rail-places").role("listbox").label("Places").w_full().items_center().gap(4.0).focus_group();
    for (i, (pl, icon, keys)) in places.into_iter().enumerate() {
        let sel = lit == pl;
        let mut tip = if keys.is_empty() { pl.name().to_owned() } else { format!("{}  {keys}", pl.name()) };
        let mut tl = tile(t, v, pl, sel, i, places.len(), icon);
        if pl == Place::NeedsYou && needs > 0 {
            tip = format!("Inbox · {needs} waiting  {keys}");
            tl = tl.description(if needs == 1 { "1 waiting".to_owned() } else { format!("{needs} waiting") }).child(count_badge(t, needs, tile_under(t, sel)));
        }
        top = top.child(tl.help(tip).help_side(Edge::Right));
    }
    let mut foot = col().key("rail-foot").role("listbox").label("More").w_full().items_center().gap(4.0).focus_group();
    for (i, (pl, icon, tip)) in [(Place::Help, &crate::icons::HELP, "Help"), (Place::Settings, &crate::ui::icons::GEAR, "Settings  ⌘,")].into_iter().enumerate() {
        foot = foot.child(tile(t, v, pl, lit == pl, i, 2, icon).help(tip.to_owned()).help_side(Edge::Right));
    }
    col()
        .key("rail")
        .role("navigation")
        .label("Places")
        .w(RAIL)
        .h_full()
        .pt(card_top() + (HEAD - TILE) / 2.0)
        .pb(super::INSET + 4.0)
        .child(top)
        .child(el().grow(1.0).w_full().window_drag())
        .child(foot)
}

/// A rail tile: the place's icon; the lit one House's raised pebble (as the open row is), the pointer's a wash.
fn tile(t: &Theme, v: &Side, p: Place, selected: bool, i: usize, n: usize, icon: &'static rune::Icon) -> El {
    let ink = if selected { t.ink() } else { t.ink_muted() };
    let r = row()
        .key(format!("rail-{}", p.id()))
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
        .on_press_tx(act(v, Act::Go(p)));
    paint_state(if selected { raised(t, r) } else { r }, &t.mat.row, States::default())
}

/// What a rail tile sits on: the lit one's pebble, else the window's ground (the rail is outside the card).
fn tile_under(t: &Theme, selected: bool) -> Color {
    if selected { raised_fill(t) } else { crate::view::ground(t) }
}

/// The amber count on Needs you, over the tile's top right corner, ringed in what it sits on.
fn count_badge(t: &Theme, n: usize, under: Color) -> El {
    let words = if n > 99 { "99+".to_owned() } else { n.to_string() };
    let w = if words.len() == 1 { 16.0 } else { 8.0 + 7.0 * words.len() as f32 };
    row()
        .key("needs-you-badge")
        .absolute(TILE - w + 6.0, -4.0)
        .h(16.0)
        .w(w)
        .radius(8.0)
        .center()
        .fill(t.c.warning.solid)
        .box_shadow(rune::Shadow { spread: 1.5, color: under, ..rune::Shadow::default() })
        .child(text(words).key("needs-you-count").font(tabular(weight(t.ty.xs, t.ty.semibold))).color(t.c.warning.on_solid).a11y_hidden())
}

// ---------------------------------------------------------------------------------------------------------------------------------
// The panel.

/// The panel: the place's header and its list on the card, [`super::INSET`] from the rail, with no fill of its own, and the one
/// hairline at its right from the card's top to its foot (keyed `sidebar-card`). Above the card, under the traffic lights, its
/// strip drags the window.
fn card(t: &Theme, v: &Side) -> El {
    let p = v.place;
    let list = col().key("sidebar-scroll").w_full().grow(1.0).min_h(0.0).scroll(rune::ScrollSpec { stick_bottom: false }).scroll_edge_fade(16.0).child(body(t, v, p));
    let mut inner = col().key("sidebar").role("navigation").label("Sidebar").w_full().h_full().child(head(t, v, p)).child(list);
    if let Some(m) = &v.meter {
        inner = inner.child(crate::usage_view::meter_button(t, m, v.lit == Place::Usage));
    }
    if let Some(words) = &v.foot {
        inner = inner.child(row().w_full().px(ICON_X).py(t.space.at(3.0)).child(text(words.clone()).key("connection").role("status").font(t.ty.sm).color(t.ink_faint())));
    }
    let line = el().key("sidebar-line").pin(Some(SIDEBAR), Some(card_top()), None, Some(super::INSET)).w(super::HAIRLINE).fill(t.c.line).a11y_hidden();
    col()
        .key("sidebar-card")
        .ml(super::INSET)
        .w(SIDEBAR + super::HAIRLINE)
        .h_full()
        .pt(card_top())
        .pb(super::INSET)
        .child(inner.w(SIDEBAR))
        .child(line)
        .child(el().key("sidebar-strip").absolute(0.0, 0.0).w(SIDEBAR).h(card_top()).window_drag())
}

/// A ghost icon button a small control high.
fn icon_button(t: &Theme, v: &Side, key: &str, name: &str, icon: &'static rune::Icon, keys: &str, a: Act) -> El {
    let b = Button::<App>::new(key, name).variant(ButtonVariant::Ghost).size(Size::Sm).icon_only(icon).on_press(act_plain(v, a)).build(t);
    let tip = Tooltip::new(name.to_owned());
    if keys.is_empty() { tip.wrap(b) } else { tip.keys(keys.to_owned()).wrap(b) }
}

/// The panel's header: the place's name at [`ICON_X`] (a back chevron before it on Threads), its buttons at the right.
fn head(t: &Theme, v: &Side, p: Place) -> El {
    let mut h = row().key("side-head").w_full().h(HEAD).pl(ICON_X).pr(BODY_X + 2.0).gap(2.0).center_y().window_drag();
    if p == Place::Threads {
        let back = row().key("side-back").role("button").label("Back to Home").focusable(true).press_on_return().size(LEAD, LEAD).ml(-2.0).mr(LEAD_GAP - 2.0).center().radius(t.radius.md).round_as(t);
        h = h.child(paint_state(back, &t.mat.ghost, States::default()).child(glyph(&crate::ui::icons::CHEVRON_LEFT, ICON, t.ink_muted())).on_press_tx(act(v, Act::Go(Place::Home))));
    }
    h = h.child(text(p.name()).key("side-title").role("heading").level(2).font(weight(t.ty.base, t.ty.semibold)).color(t.ink()).truncate().min_w(0.0).grow(1.0));
    match p {
        Place::Home | Place::Threads => {
            h = h.child(icon_button(t, v, "search-open", "Search", &crate::ui::icons::SEARCH, "⌘K", Act::Search));
            h = h.child(icon_button(t, v, "threads-new", "New thread", &crate::ui::icons::PLUS, "⌘N", Act::NewThread));
        }
        Place::Cats => {
            let b = Button::<App>::new("cats-new", "New cat").variant(ButtonVariant::Ghost).size(Size::Sm).icon(&crate::ui::icons::PLUS).on_press(act_plain(v, Act::NewCat)).build(t);
            h = h.child(Tooltip::new("New cat… · an assistant that keeps an area going").wrap(b));
        }
        _ => {}
    }
    h
}

fn body(t: &Theme, v: &Side, p: Place) -> El {
    let b = col().key(format!("side-body-{}", p.id())).w_full().px(BODY_X).pt(4.0).pb(t.space.at(6.0));
    match p {
        Place::Threads => all_threads(t, v, b),
        Place::Cats => cats_place(t, v, b),
        _ => home(t, v, b),
    }
}

// ---------------------------------------------------------------------------------------------------------------------------------
// Home.

fn home(t: &Theme, v: &Side, b: El) -> El {
    b.child(cats_section(t, v)).child(threads_section(t, v).mt(SECTION_GAP)).child(projects_section(t, v).mt(SECTION_GAP))
}

/// A section's header: its words at [`ICON_X`], and "All ›" at the right when there is more to see.
fn section_head(t: &Theme, v: &Side, key: &str, title: &str, all: Option<(String, Place)>) -> El {
    let mut h = row()
        .key(format!("side-sec-{key}"))
        .w_full()
        .h(SEC_HEAD)
        .pl(ROW_PX)
        .pr(2.0)
        .center_y()
        .child(text(title.to_owned()).key(format!("side-sec-{key}-label")).role("heading").level(3).font(weight(t.ty.sm, t.ty.medium)).color(t.ink_muted()).grow(1.0));
    if let Some((label, to)) = all {
        let mut a = row().key(format!("side-{key}-all")).role("button").label(label).focusable(true).press_on_return().h(22.0).pl(6.0).pr(3.0).gap(1.0).center_y().radius(t.radius.md).round_as(t);
        a = paint_state(a, &t.mat.ghost, States::default());
        h = h.child(a.child(text("All").font(weight(t.ty.xs, t.ty.medium)).color(t.ink_muted()).a11y_hidden()).child(glyph(&crate::ui::icons::CHEVRON_RIGHT, META_ICON, t.ink_faint())).on_press_tx(act(v, Act::Go(to))));
    }
    h
}

/// Cats: one row of faces, "+ New cat" at its end, "All ›" after it when more cats are than fit; with none, the one compact
/// "+ New cat" line.
fn cats_section(t: &Theme, v: &Side) -> El {
    let s = col().key("side-cats").role("group").label("Cats").w_full().gap(ROW_GAP).child(section_head(t, v, "cats", "Cats", None));
    if v.data.cats.is_empty() {
        return s.child(new_cat_row(t, v, None));
    }
    let (shown, more) = row_cats(v);
    let keys: Vec<String> = shown.iter().map(|&c| format!("cat-{}", v.data.cats[c].id)).collect();
    let k = shown.len();
    let mut list = row().key("side-cats-list").role("listbox").label("Cats").focus_group();
    for (i, c) in shown.into_iter().enumerate() {
        list = list.child(cat_cell(t, v, c, i, k, &keys));
    }
    // The first face starts at ICON_X, as every lead does: the cell's own air is taken from the section's inset.
    let mut r = row().key("side-cats-row").ml(ICON_X - BODY_X - (CELL - FACE_CELL) / 2.0).child(list).child(new_cat_cell(t, v));
    if more {
        r = r.child(all_cell(t, v));
    }
    s.child(r)
}

/// A cell of Home's row: what a press does, the pointer's wash, the focus ring; the face (or the round mark) over its words.
fn cell(t: &Theme, key: String, role: &'static str, mark: El, words: El) -> El {
    let c = col().key(key).role(role).focusable(true).press_on_return().w(CELL).h(ROW_FACES).pt(6.0).gap(4.0).items_center().radius(t.radius.lg).round_as(t);
    c.child(mark).child(words)
}

/// A cell's words: one short line under the face, cut where it is longer than the cell.
fn cell_words(t: &Theme, key: String, words: &str, ink: Color) -> El {
    text(words.to_owned()).key(key).font(t.ty.xs).color(ink).truncate().max_w(CELL - 2.0).min_w(0.0).a11y_hidden()
}

/// A cat in Home's row: its face (ringed while it works, its dot when it needs the person or could not go on) over its name. A press
/// opens the cat; Left and Right move along the row as Up and Down do.
fn cat_cell(t: &Theme, v: &Side, c: usize, i: usize, n: usize, keys: &[String]) -> El {
    let cat = &v.data.cats[c];
    let selected = v.is_selected(&format!("cat:{}", cat.id));
    let under = row_under(t, selected);
    let st = cat.state;
    let (word, _, doing) = cat_doing(t, v, c);
    let key = format!("cat-{}", cat.id);
    let said = if doing.is_empty() { word.to_owned() } else { format!("{word}, {doing}") };
    let mut face = el().size(FACE_CELL, FACE_CELL).child(face_in(t, &format!("{key}-face"), &cat.face, FACE_CELL, st == ThreadState::Working, under));
    if let Some(d) = cat_dot(t, st, under) {
        face = face.child(el().key(format!("{key}-dot")).absolute(FACE_CELL - 7.0, FACE_CELL - 7.0).size(8.0, 8.0).radius(4.0).fill(d).box_shadow(rune::Shadow { spread: 1.5, color: under, ..rune::Shadow::default() }).a11y_hidden());
    }
    let r = cell(t, key.clone(), "option", face, cell_words(t, format!("{key}-name"), &cat.name, t.ink()))
        .label(cat.name.clone())
        .description(said)
        .help(if doing.is_empty() { format!("{} · {word}", cat.name) } else { format!("{} · {word} · {doing}", cat.name) })
        .position_in_set(i + 1, n)
        .focus_selected(selected);
    let (back, ahead) = (i.checked_sub(1).map(|j| keys[j].clone()), keys.get(i + 1).cloned());
    pill(t, r, selected)
        .on_key(move |_: &mut App, ev: &KeyEvent, tx: &mut Tx| {
            let m = ev.mods;
            if m.alt || m.cmd || m.shift || m.ctrl {
                return false;
            }
            let to = match ev.key {
                Key::Left => back.clone(),
                Key::Right => ahead.clone(),
                _ => return false,
            };
            if let Some(k) = to {
                tx.focus(k, true);
            }
            true
        })
        .on_press_tx(act(v, Act::Cat(cat.id.clone())))
}

/// "+ New cat" at the end of Home's row: a dashed round mark the size of a face, its words under it.
fn new_cat_cell(t: &Theme, v: &Side) -> El {
    let ghost = row().size(FACE_CELL, FACE_CELL).center().radius(FACE_CELL / 2.0).border(1.0, t.ink_faint()).border_dash(2.0, 2.0).child(glyph(&crate::ui::icons::PLUS, ICON, t.ink_muted()));
    let c = cell(t, "new-cat".to_owned(), "button", ghost, cell_words(t, "new-cat-words".to_owned(), "New cat", t.ink_muted())).label("New cat…").description("An assistant that keeps an area going").help("New cat… · an assistant that keeps an area going");
    paint_state(c, &t.mat.row, States::default()).on_press_tx(act(v, Act::NewCat))
}

/// "All ›" at the very end of Home's row, where more cats are than fit: it opens the Cats place.
fn all_cell(t: &Theme, v: &Side) -> El {
    let n = v.data.cats.len();
    let mark = row().size(FACE_CELL, FACE_CELL).center().radius(FACE_CELL / 2.0).fill(t.c.line).child(glyph(&crate::ui::icons::CHEVRON_RIGHT, ICON, t.ink_muted()));
    let c = cell(t, "side-cats-all".to_owned(), "button", mark, cell_words(t, "side-cats-all-words".to_owned(), "All", t.ink_muted())).label(format!("All {n} cats")).help(format!("All {n} cats"));
    paint_state(c, &t.mat.row, States::default()).on_press_tx(act(v, Act::Go(Place::Cats)))
}

/// A cat's state word, its ink, and what it is doing.
fn cat_doing(t: &Theme, v: &Side, c: usize) -> (&'static str, Color, String) {
    let cat = &v.data.cats[c];
    match cat.state {
        ThreadState::NeedsYou => ("Waiting for you", t.c.warning.fg, cat.doing.clone()),
        ThreadState::Failed => ("Stuck", t.c.danger.fg, cat.doing.clone()),
        ThreadState::Working => ("Working", t.ink_muted(), cat.doing.clone()),
        _ => ("Napping", t.ink_faint(), cat.doing.clone()),
    }
}

/// The one dot a cat's row may carry: amber when it needs the person, red when it could not go on.
fn cat_dot(t: &Theme, st: ThreadState, under: Color) -> Option<Color> {
    match st {
        ThreadState::NeedsYou => Some(seen_on(t.c.warning.solid, t.c.warning.fg, under, DOT_CONTRAST)),
        ThreadState::Failed => Some(seen_on(t.c.danger.solid, t.c.danger.fg, under, DOT_CONTRAST)),
        _ => None,
    }
}

/// No cats yet: the one quiet row that makes the first (only the person makes cats); Home's says only "New cat…", the Cats place's
/// adds what a cat is.
fn new_cat_row(t: &Theme, v: &Side, hint: Option<&str>) -> El {
    let ghost = row().size(FACE, FACE).center().radius(FACE / 2.0).border(1.0, t.ink_faint()).border_dash(2.0, 2.0).child(glyph(&crate::ui::icons::PLUS, META_ICON, t.ink_muted()));
    let r = row()
        .key("new-cat")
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
    let mut words = row().grow(1.0).min_w(0.0).gap(6.0).center_y().child(text("New cat…").font(weight(t.ty.sm, t.ty.medium)).color(t.ink()).a11y_hidden());
    if let Some(hint) = hint {
        words = words.child(text(hint.to_owned()).key("new-cat-hint").font(t.ty.xs).color(t.ink_faint()).truncate().min_w(0.0).shrink().a11y_hidden());
    }
    paint_state(r, &t.mat.row, States::default()).child(ghost).child(words).on_press_tx(act(v, Act::NewCat))
}

/// Threads: the top six across projects.
fn threads_section(t: &Theme, v: &Side) -> El {
    let active = v.data.threads.iter().filter(|x| super::model::Data::active(x)).count();
    let all = (active > TOP).then(|| (format!("All {active} threads"), Place::Threads));
    let s = col().key("side-threads").role("group").label("Threads").w_full().gap(ROW_GAP).child(section_head(t, v, "threads", "Threads", all));
    let top = top_threads(v);
    if top.is_empty() {
        if v.loading {
            return s.child(row().key("threads-none").w_full().h(ROW_1).pl(TEXT_X - BODY_X).center_y().child(text("Loading…").key("threads-none-line").font(t.ty.xs).color(t.ink_faint())));
        }
        return s.child(quiet_row(t, v, "side-no-threads", &crate::icons::COMPOSE, "No threads yet", "start one with +", Act::NewThread));
    }
    let n = top.len();
    let mut list = col().key("side-threads-list").role("listbox").label("Threads").w_full().gap(THREAD_GAP).focus_group();
    for (i, th) in top.into_iter().enumerate() {
        list = list.child(thread_row(t, v, th, "top-", i, n, super::panel_bg(t), true));
    }
    s.child(list)
}

/// Projects: a card each, then the quiet line of what is snoozed and settled. With no project of the person's, "Add project…".
fn projects_section(t: &Theme, v: &Side) -> El {
    let mut s = col().key("side-projects").role("group").label("Projects").w_full().gap(ROW_GAP).child(section_head(t, v, "projects", "Projects", None));
    if v.data.projects.iter().any(|p| p.card) {
        let mut cards = col().key("side-cards").role("list").label("Projects").w_full().gap(CARD_GAP).focus_group();
        for pi in (0..v.data.projects.len()).filter(|&pi| v.data.projects[pi].card) {
            cards = cards.child(project_card(t, v, pi));
        }
        s = s.child(cards);
    }
    if !v.data.projects.iter().any(|p| p.page) {
        let add = quiet_row(t, v, "add-project", &crate::icons::FOLDER_PLUS, "Add project…", "a folder to work in", Act::AddProject);
        s = s.child(if v.data.projects.iter().any(|p| p.card) { add.mt(CARD_GAP - ROW_GAP) } else { add });
    }
    if let Some(q) = rest_line(t, v) {
        s = s.child(q.mt(6.0));
    }
    s
}

/// A project's tile: a step lifted from the card.
pub fn tile_bg(t: &Theme) -> Color {
    let panel = super::panel_bg(t);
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

/// Keys on a project's name and chevron: Left folds it, Right opens it; ⌥⌘↑ and ⌥⌘↓ move it (the real app).
fn project_keys(v: &Side, id: &str, folded: bool) -> impl Fn(&mut App, &KeyEvent, &mut Tx) -> bool + 'static {
    let (src, id) = (v.src, id.to_owned());
    move |s: &mut App, ev: &KeyEvent, tx: &mut Tx| {
        let m = ev.mods;
        let plain = !(m.alt || m.cmd || m.shift || m.ctrl);
        let fold = || Act::Fold(project_key(&id));
        let run = |s: &mut App, tx: &mut Tx, a: &Act| match src {
            Source::Real => super::real::act(s, a, tx),
            Source::Lab => crate::sidebar_lab::act(s, a),
        };
        match ev.key {
            Key::Left if plain && !folded => run(s, tx, &fold()),
            Key::Right if plain && folded => run(s, tx, &fold()),
            Key::Up | Key::Down if m.alt && m.cmd && !m.shift && !m.ctrl && src == Source::Real => s.move_workspace(&id, if ev.key == Key::Up { -1 } else { 1 }),
            _ => return false,
        }
        true
    }
}

/// One project's card: the folder on its hue, its name (it opens the Project page) and the chevron that folds it (an amber count
/// when something waits); its three latest threads, then "and N more". No button holds another: the head is a plain row with the
/// name and the chevron as its two buttons, and a press elsewhere on it folds the card.
fn project_card(t: &Theme, v: &Side, pi: usize) -> El {
    let p = &v.data.projects[pi];
    let latest = latest_in(v, pi);
    let fold = project_key(&p.id);
    let folded = v.is_folded(&fold, false);
    let needs = latest.iter().filter(|x| x.state == ThreadState::NeedsYou).count();
    let tint = hue(t, p.hue, tile_bg(t));
    let key = format!("ws-{}", p.id);
    let mut head = row()
        .key(key.clone())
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
    let open = if latest.len() == 1 { "1 thread".to_owned() } else { format!("{} threads", latest.len()) };
    let said = match needs {
        0 => open,
        1 => format!("{open}, 1 waiting for you"),
        n => format!("{open}, {n} waiting for you"),
    };
    let words = text(p.name.clone()).key(format!("{key}-name")).font(weight(t.ty.sm, t.ty.semibold)).color(t.ink()).truncate().min_w(0.0).shrink().a11y_hidden();
    let name = if p.page {
        let b = row().key(format!("{key}-open")).role("button").label(format!("Open {}", p.name)).description(said.clone()).focusable(true).press_on_return().min_w(0.0).shrink().center_y().child(words);
        b.on_press_tx(act(v, Act::Project(p.id.clone()))).on_key(project_keys(v, &p.id, folded))
    } else {
        words
    };
    let chevron = row()
        .key(format!("{key}-fold"))
        .role("button")
        .label(format!("{} {}", if folded { "Show the threads of" } else { "Hide the threads of" }, p.name))
        .description(said)
        .expanded(!folded)
        .focusable(true)
        .press_on_return()
        // The rest of the header is the chevron's: a press anywhere after the name folds the card, as the header did in the lab.
        .h(META_ICON + 8.0)
        .min_w(META_ICON + 8.0)
        .grow(1.0)
        .ml(-4.0)
        .pl(4.0)
        .center_y()
        .child(glyph(if folded { &crate::ui::icons::CHEVRON_RIGHT } else { &crate::ui::icons::CHEVRON_DOWN }, META_ICON, t.ink_faint()))
        .on_press_tx(act(v, Act::Fold(fold.clone())))
        .on_key(project_keys(v, &p.id, folded));
    let name = row().grow(1.0).min_w(0.0).gap(4.0).center_y().child(name).child(chevron);
    head = head.child(row().key(format!("{key}-icon")).w(LEAD).h(ICON).child(glyph(icon, ICON, tint))).child(name);
    if needs > 0 {
        head = head.child(count_pill(t, &format!("{key}-count"), needs));
    } else if folded && !latest.is_empty() {
        head = head.child(text(latest.len().to_string()).font(tabular(t.ty.xs)).color(t.ink_faint()).a11y_hidden());
    }
    if let Some(anchor) = v.menus.and_then(|m| m.project_menu(&p.id, &mut v.layer.borrow_mut())) {
        head = head.child(anchor.pin(None, Some(4.0), Some(ROW_PX), None));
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
        .child(head);
    if let Some(trouble) = p.trouble {
        tile = tile.child(trouble_line(t, v, &key, &p.id, trouble));
    }
    // A right-click anywhere on the card opens the project's menu (the real app's).
    let mut tile = on_menu(v, tile, Act::ProjectMenu(p.id.clone()));
    if folded {
        return tile;
    }
    // A project with nothing open shows just its name: no line says so (and while the daemon's list is on its way, Threads says "Loading…").
    if latest.is_empty() {
        return tile;
    }
    let open = v.is_open(&more_key(&p.id));
    let shown = if open { latest.len().min(CAP) } else { latest.len().min(CARD_ROWS) };
    // The open thread always has a row in its card: when it is older than the rows shown, it follows them (a thread opened from
    // Search, or a link, is where the person can see it).
    let mut rows: Vec<&Thread> = latest.iter().take(shown).copied().collect();
    let kept = latest.iter().skip(shown).find(|x| v.is_selected(&x.id) || v.menu_thread.as_deref() == Some(x.id.as_str()));
    if let Some(th) = kept {
        rows.push(th);
    }
    let n = rows.len();
    let mut list = col().key(format!("{key}-list")).role("listbox").label(format!("Threads in {}", p.name)).w_full().gap(THREAD_GAP).focus_group();
    for (i, th) in rows.into_iter().enumerate() {
        list = list.child(thread_row(t, v, th, "thread-", i, n, tile_bg(t), false).pl(ROW_PX - TILE_PAD).pr(ROW_PX - TILE_PAD));
    }
    tile = tile.child(list);
    let rest = latest.len().saturating_sub(CARD_ROWS + usize::from(kept.is_some()));
    if rest > 0 {
        let words = if open { "Show fewer".to_owned() } else { format!("and {rest} more") };
        let mut more = row()
            .key(format!("{key}-more"))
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
        tile = tile.child(more.child(text(words).font(t.ty.xs).color(t.ink_muted()).a11y_hidden()).on_press_tx(act(v, Act::Fold(more_key(&p.id)))));
    }
    tile
}

/// What is wrong with a project, under its card's header: "Folder not found" in the warning ink with Locate… and Remove, or "Earlier,
/// removed project" in the faint ink.
fn trouble_line(t: &Theme, v: &Side, key: &str, id: &str, trouble: Trouble) -> El {
    let link = |k: String, words: &str, a: Act| {
        let r = row().key(k).role("button").label(words.to_owned()).focusable(true).press_on_return().h(24.0).px(6.0).center_y().radius(t.radius.md).round_as(t);
        paint_state(r, &t.mat.ghost, States::default()).child(text(words.to_owned()).font(weight(t.ty.xs, t.ty.medium)).color(t.ink_muted()).a11y_hidden()).on_press_tx(act(v, a))
    };
    let at = TEXT_X - BODY_X - TILE_PAD;
    match trouble {
        Trouble::Removed => row().key(format!("{key}-removed")).w_full().h(ROW_1).pl(at).center_y().child(text("Earlier, removed project").font(t.ty.xs).color(t.ink_faint()).truncate().min_w(0.0)),
        Trouble::Missing => row()
            .key(format!("{key}-missing"))
            .w_full()
            .h(ROW_1)
            .pl(at)
            .gap(4.0)
            .center_y()
            .child(text("Folder not found").role("status").font(weight(t.ty.xs, t.ty.medium)).color(t.c.warning.fg).grow(1.0).truncate().min_w(0.0))
            .child(link(format!("{key}-locate"), "Locate…", Act::Locate(id.to_owned())))
            .child(link(format!("{key}-remove"), "Remove", Act::RemoveProject(id.to_owned()))),
    }
}

/// The amber count of things waiting.
fn count_pill(t: &Theme, key: &str, n: usize) -> El {
    row().key(key.to_owned()).h(18.0).min_w(18.0).px(6.0).radius(9.0).center().fill(t.c.warning.bg).child(text(n.to_string()).font(tabular(weight(t.ty.xs, t.ty.semibold))).color(t.c.warning.fg).a11y_hidden())
}

/// The quiet line under the cards: how many are snoozed and settled; a press lists them.
fn rest_line(t: &Theme, v: &Side) -> Option<El> {
    let snoozed = v.data.threads.iter().filter(|x| x.snoozed.is_some()).count();
    let settled = v.data.threads.iter().filter(|x| x.settled && !x.archived).count();
    let archived = v.data.threads.iter().filter(|x| x.archived).count();
    if snoozed + settled + archived == 0 {
        return None;
    }
    let open = v.is_open(REST_KEY);
    let mut parts = Vec::new();
    if snoozed > 0 {
        parts.push(format!("{snoozed} snoozed"));
    }
    if settled > 0 {
        parts.push(format!("{settled} put away"));
    }
    if archived > 0 {
        parts.push(format!("{archived} archived"));
    }
    let words = parts.join(" · ");
    let mut r = row()
        .key("side-rest")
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
        .child(row().key("side-rest-icon").w(LEAD).child(glyph(&crate::icons::ARCHIVE_BOX, ICON, t.ink_faint())))
        .child(text(words).key("side-rest-words").font(t.ty.xs).color(t.ink_muted()).grow(1.0).a11y_hidden())
        .child(glyph(if open { &crate::ui::icons::CHEVRON_DOWN } else { &crate::ui::icons::CHEVRON_RIGHT }, META_ICON, t.ink_faint()))
        .on_press_tx(act(v, Act::Fold(REST_KEY.to_owned())));
    let mut s = col().key("side-rest-group").w_full().gap(ROW_GAP).child(r);
    if open {
        let mut l: Vec<&Thread> = v.data.threads.iter().filter(|x| !super::model::Data::active(x)).collect();
        l.sort_by_key(|x| (x.archived, x.settled, x.idle_s));
        let n = l.len().min(CAP);
        let mut list = col().key("side-rest-list").role("listbox").label("Snoozed and put away").w_full().gap(THREAD_GAP).focus_group();
        for (i, th) in l.into_iter().take(n).enumerate() {
            list = list.child(thread_row(t, v, th, "rest-", i, n, super::panel_bg(t), true));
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
        (false, _) => super::panel_bg(t),
        (true, true) => rune_ui_style::over(super::panel_bg(t), t.c.selected),
        (true, false) => raised_fill(t),
    }
}

/// A row's pill: the pointer's wash, the focus ring, and when selected House's raised pebble.
fn pill(t: &Theme, r: El, selected: bool) -> El {
    if crate::view::flat() { paint_state(r, &t.mat.row, States { selected, ..States::default() }) } else { paint_state(if selected { raised(t, r) } else { r }, &t.mat.row, States::default()) }
}

/// The unread dot's blue (the theme family's own: House's is #5c9eff in dark and #3082f6 in light), taken toward the ink until it shows.
fn unread_ink(t: &Theme, under: Color) -> Color {
    seen_on(crate::themes::blue(crate::appearance::family_now(), t.dark), t.ink(), under, DOT_CONTRAST)
}

/// A thread's state word and ink; None at rest.
fn state_word(t: &Theme, th: &Thread) -> Option<(String, Color, bool)> {
    if let Some(when) = &th.snoozed {
        return Some((format!("Snoozed until {when}"), t.ink_muted(), false));
    }
    if th.archived {
        return Some(("Archived".to_owned(), t.ink_muted(), false));
    }
    if th.settled {
        return Some(("Put away".to_owned(), t.ink_muted(), false));
    }
    match th.state {
        ThreadState::Working => Some(("Working".to_owned(), t.ink_muted(), false)),
        ThreadState::NeedsYou => Some(("Waiting for you".to_owned(), t.c.warning.fg, true)),
        ThreadState::Failed => Some(("Failed".to_owned(), t.c.danger.fg, true)),
        ThreadState::Done => Some(("Done".to_owned(), t.ink_muted(), false)),
        // Not started, stopped, waiting or long done: its last line says more than "Idle" (and every row keeps its second line).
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

fn mark_of(th: &Thread) -> Option<Mark> {
    if !super::model::Data::active(th) {
        return None;
    }
    match th.state {
        ThreadState::Working => Some(Mark::Working),
        ThreadState::NeedsYou => Some(Mark::NeedsYou),
        ThreadState::Failed => Some(Mark::Failed),
        _ => None,
    }
}

/// The project's monogram, as T3 Code makes it (`projectMonogram`, MIT, adapted): the first letter of its name and, after it, the
/// first digit in its first word ("t3code" → "T3"), else the first letter of its last word ("harbor-api" → "HA"), else the last
/// letter of its one word ("postplan" → "PN", "x" → "XX"); upper case. "PR" for a name with no letter or digit.
pub fn monogram(name: &str) -> String {
    let words: Vec<&str> = name.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let Some(first) = words.first() else { return "PR".to_owned() };
    let a = first.chars().next().unwrap_or('P');
    let digit = first.chars().skip(1).find(|c| c.is_numeric());
    let b = digit.or_else(|| if words.len() > 1 { words.last().and_then(|w| w.chars().next()) } else { first.chars().last() }).unwrap_or(a);
    a.to_uppercase().take(1).chain(b.to_uppercase().take(1)).collect()
}

/// A project's badge: its monogram in its hue on a 14% wash of it, a [`BADGE`] point tile with a quarter-round corner (T3 Code's
/// `ProjectMonogram`).
pub fn badge(t: &Theme, key: &str, name: &str, hue_index: usize, under: Color) -> El {
    let ink = hue(t, hue_index, under);
    let m = monogram(name);
    let size = if m.chars().count() > 1 { 7.5 } else { 8.5 };
    let font = weight(rune::TextStyle { size, line_height: BADGE, ..t.ty.xs }, 700.0);
    el().key(key.to_owned()).size(BADGE, BADGE).radius(BADGE / 4.0).fill(ink.alpha(0.14)).center().a11y_hidden().child(text(m).font(font).color(ink).a11y_hidden())
}

/// What the row says at its top right (T3 Code's "✓ Done", "Waiting 18s"): the status mark and its word while it works, needs the
/// person or failed; "Done" when it finished; else its age. The unread dot stands before it.
/// Needs you or Failed on a thread with no known branch: the word goes to the third line (where T3 Code has the branch) and the
/// top keeps the mark and the age, so the word is said once.
fn word_below(th: &Thread) -> bool {
    th.branch.is_none() && super::model::Data::active(th) && matches!(th.state, ThreadState::NeedsYou | ThreadState::Failed)
}

fn top_right(t: &Theme, th: &Thread, key: &str, under: Color) -> El {
    let mut r = row().key(format!("{key}-status")).gap(4.0).center_y().a11y_hidden();
    if th.unread && mark_of(th).is_none() {
        r = r.child(el().key(format!("{key}-unread")).size(7.0, 7.0).radius(3.5).fill(unread_ink(t, under)).mr(2.0));
    }
    let word = match (mark_of(th), th.state) {
        (Some(_), ThreadState::Working) => Some(("Working", t.ink_muted())),
        (Some(_), ThreadState::NeedsYou) if !word_below(th) => Some(("Waiting for you", t.c.warning.fg)),
        (Some(_), ThreadState::Failed) if !word_below(th) => Some(("Failed", t.c.danger.fg)),
        (None, ThreadState::Done) if !th.settled && th.snoozed.is_none() && !th.archived => Some(("Done", t.ink_muted())),
        _ => None,
    };
    if let Some(m) = mark_of(th) {
        r = r.child(el().key(format!("{key}-mark")).size(MARK, MARK).child(crate::status_mark::glyph(t, m, MARK, under)));
    }
    match word {
        Some((w, ink)) => r.child(text(w).key(format!("{key}-word")).font(weight(t.ty.xs, t.ty.medium)).color(ink)),
        None => r.child(text(th.age.clone()).key(format!("{key}-age")).font(tabular(t.ty.xs)).color(t.ink_faint())),
    }
}

/// A thread row, T3 Code's anatomy (docs/knowledge/threads.md, "What a row shows"): where the list crosses projects, a top line with
/// the project's badge and name and, at the right, the status (or the age); the title (semibold while unread); a third line with the
/// branch (else the state's reason or the agent's last line), the PR and the kittens, and at its right the provider's mark. Inside a
/// project's card the top line goes: the status stands at the title's right. Title, badge and branch share one left edge.
#[allow(clippy::too_many_arguments)]
fn thread_row(t: &Theme, v: &Side, th: &Thread, prefix: &str, i: usize, n: usize, ground: Color, project: bool) -> El {
    let selected = v.is_selected(&th.id);
    let under = if selected { row_under(t, true) } else { ground };
    let key = format!("{prefix}{}", th.id);
    let pname = v.data.projects.get(th.project).map(|p| p.name.as_str()).unwrap_or_default();
    let phue = v.data.projects.get(th.project).map_or(0, |p| p.hue);
    let mut said = Vec::new();
    if th.unread {
        said.push("Unread".to_owned());
    }
    if th.pinned {
        said.push("Pinned".to_owned());
    }
    let word = state_word(t, th);
    if let Some((w, _, _)) = &word {
        said.push(match th.state {
            // The one word and its one reason, as every surface says them ("Failed · Claude Code is not signed in.").
            ThreadState::NeedsYou | ThreadState::Failed if super::model::Data::active(th) => format!("{w} \u{b7} {}", th.line),
            _ => w.clone(),
        });
    }
    said.push(th.age.clone());
    if let Some(pr) = th.pr {
        said.push(format!("pull request {} {}", pr.number, pr_words(pr.state)));
    }
    if th.kittens > 0 {
        said.push(if th.kittens == 1 { "1 kitten".to_owned() } else { format!("{} kittens", th.kittens) });
    }
    said.push(format!("in {pname}"));
    if let Some(b) = &th.branch {
        said.push(format!("branch {b}"));
    }
    said.push(format!("on {}", crate::provider_mark::words(&th.provider)));
    let r = col()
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
        .h(thread_row_h(project))
        .pt(ROW_PAD_TOP)
        .pb(ROW_PAD_BOTTOM)
        .pl(ROW_PX)
        .pr(ROW_PX)
        .radius(t.radius.lg)
        .round_as(t);
    let r = pill(t, r, selected);
    let title = text(th.title.clone()).key(format!("{key}-title")).font(weight(t.ty.sm, if th.unread { t.ty.semibold } else { t.ty.regular })).color(t.ink()).truncate().grow(1.0).min_w(0.0).a11y_hidden();
    let status = top_right(t, th, &key, under);
    let mut c = r;
    if project {
        let top = row()
            .key(format!("{key}-top"))
            .w_full()
            .h(LINE_H)
            .gap(BADGE_GAP)
            .center_y()
            .child(badge(t, &format!("{key}-badge"), pname, phue, under))
            .child(text(pname.to_owned()).key(format!("{key}-project")).font(t.ty.xs).color(t.ink_muted()).truncate().min_w(0.0).shrink().a11y_hidden())
            .child(el().grow(1.0))
            .child(status);
        c = c.child(top).child(row().key(format!("{key}-line1")).w_full().h(LINE_H).center_y().child(title));
    } else {
        c = c.child(row().key(format!("{key}-line1")).w_full().h(LINE_H).gap(LEAD_GAP).center_y().child(title).child(status));
    }
    c = c.child(meta(t, th, &key, under, word));
    let r = with_thread_menu(v, c, &th.id).on_press_tx(act(v, Act::Thread(th.id.clone())));
    on_menu(v, r, Act::ThreadMenu(th.id.clone()))
}

/// A thread row's height: with its project's top line, or without it (inside the project's card).
pub fn thread_row_h(project: bool) -> f32 {
    ROW_PAD_TOP + if project { LINE_H } else { 0.0 } + LINE_H + LINE_3 + ROW_PAD_BOTTOM
}

/// The third line: what the row would say about where it stands (a state's reason in its ink, or a snooze, settled or archived
/// word), else the branch, else the agent's last line; then the PR and the kittens; and at the right the provider's mark.
fn meta(t: &Theme, th: &Thread, key: &str, under: Color, word: Option<(String, Color, bool)>) -> El {
    let mut parts: Vec<El> = Vec::new();
    // Snoozed, settled and archived win the line; Needs you and Failed have it when no branch is known (their word, never the
    // question itself: that is the thread's card, said once on screen).
    let telling = th.snoozed.is_some() || th.settled || th.archived || word_below(th);
    match (&word, &th.branch) {
        (Some((w, ink, strong)), _) if telling => {
            parts.push(text(w.clone()).key(format!("{key}-state")).font(weight(t.ty.xs, if *strong { t.ty.medium } else { t.ty.regular })).color(*ink).truncate().min_w(24.0).shrink().a11y_hidden());
        }
        (_, Some(b)) => {
            parts.push(text(b.clone()).key(format!("{key}-branch")).font(t.ty.xs).color(t.ink_muted()).truncate_middle().min_w(24.0).shrink().a11y_hidden());
        }
        (Some((w, ink, _)), None) if !matches!(th.state, ThreadState::Working | ThreadState::Done) => {
            parts.push(text(w.clone()).key(format!("{key}-state")).font(t.ty.xs).color(*ink).truncate().min_w(24.0).shrink().a11y_hidden());
        }
        _ if !th.line.is_empty() => {
            parts.push(text(th.line.trim_end_matches('.').to_owned()).key(format!("{key}-state")).font(t.ty.xs).color(t.ink_muted()).truncate().min_w(24.0).shrink().a11y_hidden());
        }
        _ => {}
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
    let mut m = row().key(format!("{key}-line3")).w_full().h(LINE_3).gap(5.0).center_y().min_w(0.0);
    for (i, p) in parts.into_iter().enumerate() {
        if i > 0 {
            m = m.child(text("·").font(t.ty.xs).color(t.ink_faint()).a11y_hidden());
        }
        m = m.child(p);
    }
    // The provider of its newest run, at the row's right edge (T3 Code's ✳).
    m.child(el().grow(1.0).min_w(LEAD_GAP)).child(row().key(format!("{key}-provider")).size(PROVIDER, PROVIDER).center().a11y_hidden().child(crate::provider_mark::mark_in(&th.provider, PROVIDER, t.ink_muted())))
}

/// A one-line thread row for a cat's clowder: the mark, the title, the age, under the cat's name.
fn clowder_row(t: &Theme, v: &Side, th: &Thread, i: usize, n: usize) -> El {
    let selected = v.is_selected(&th.id);
    let under = row_under(t, selected);
    let key = format!("clowder-{}", th.id);
    let pname = v.data.projects.get(th.project).map(|p| p.name.as_str()).unwrap_or_default();
    let mut lead = el().key(format!("{key}-lead")).size(MARK, MARK).center().a11y_hidden();
    if let Some(m) = mark_of(th) {
        lead = lead.child(el().key(format!("{key}-mark")).size(MARK, MARK).child(crate::status_mark::glyph(t, m, MARK, under)));
    } else if th.unread {
        lead = lead.child(el().size(7.0, 7.0).radius(3.5).fill(unread_ink(t, under)));
    }
    let r = row()
        .key(key.clone())
        .role("option")
        .label(th.title.clone())
        .description(format!("{}, in {pname}", state_word(t, th).map(|w| w.0).unwrap_or_else(|| th.age.clone())))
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
    let r = pill(t, r, selected)
        .child(lead)
        .child(text(th.title.clone()).key(format!("{key}-title")).font(weight(t.ty.xs, if th.unread { t.ty.semibold } else { t.ty.regular })).color(t.ink()).truncate().grow(1.0).min_w(0.0).a11y_hidden())
        .child(text(th.age.clone()).font(tabular(t.ty.xs)).color(t.ink_faint()).a11y_hidden());
    let r = with_thread_menu(v, r, &th.id).on_press_tx(act(v, Act::Thread(th.id.clone())));
    on_menu(v, r, Act::ThreadMenu(th.id.clone()))
}

/// A cat's face at `size` points: the illustrated tile, and while it works a thin turning ring round it (outside its box, so the
/// tile itself stays on [`ICON_X`]).
fn face_in(t: &Theme, key: &str, face: &str, size: f32, working: bool, under: Color) -> El {
    let mut b = el().key(key.to_owned()).size(size, size).a11y_hidden().child(crate::faces::portrait(t, &format!("{key}-tile"), face, size));
    if working {
        let (gap, stroke) = (1.5, 1.5);
        let outer = size + 2.0 * (gap + stroke);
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
#[allow(clippy::too_many_arguments)]
fn quiet_row(t: &Theme, v: &Side, key: &str, icon: &'static rune::Icon, words: &str, hint: &str, a: Act) -> El {
    let r = row().key(key.to_owned()).role("button").label(words.to_owned()).description(hint.to_owned()).focusable(true).press_on_return().w_full().h(ROW_1).pl(ROW_PX).pr(ROW_PX).gap(LEAD_GAP).center_y().radius(t.radius.lg).round_as(t);
    paint_state(r, &t.mat.row, States::default())
        .child(row().key(format!("{key}-icon")).w(LEAD).child(glyph(icon, ICON, t.ink_muted())))
        .child(row().grow(1.0).min_w(0.0).gap(6.0).center_y().child(text(words.to_owned()).font(weight(t.ty.sm, t.ty.medium)).color(t.ink()).a11y_hidden()).child(text(hint.to_owned()).font(t.ty.xs).color(t.ink_faint()).truncate().min_w(0.0).shrink().a11y_hidden()))
        .on_press_tx(act(v, a))
}

/// A quiet empty state for a whole place, with its one action.
fn quiet_empty(t: &Theme, v: &Side, key: &str, icon: &'static rune::Icon, title: &str, words: &str, action: Option<(&str, &str, Act)>) -> El {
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
    if let Some((k, label, a)) = action {
        let b = Button::<App>::new(k, label).variant(ButtonVariant::Secondary).size(Size::Sm).icon(&crate::ui::icons::PLUS).on_press(act_plain(v, a)).build(t);
        c = c.child(row().pt(t.space.at(2.0)).child(b));
    }
    c
}

// ---------------------------------------------------------------------------------------------------------------------------------
// The other places.

/// Every active thread, needs you and working first, then the newest; a long list shows [`CAP`] and "Show n more".
fn all_threads(t: &Theme, v: &Side, b: El) -> El {
    let mut l: Vec<&Thread> = v.data.threads.iter().filter(|x| super::model::Data::active(x)).collect();
    if l.is_empty() {
        return b.child(quiet_empty(t, v, "side-empty-threads", &crate::icons::COMPOSE, "No threads yet", "Start one and it shows here, what is waiting for you first.", Some(("side-empty-new", "New thread", Act::NewThread))));
    }
    l.sort_by_key(|x| thread_rank(x));
    let all = v.is_open(ALL_KEY);
    let total = l.len();
    let shown = if all { total } else { total.min(CAP) };
    let mut list = col().key("side-all-list").role("listbox").label("Threads").w_full().gap(THREAD_GAP).focus_group();
    for (i, th) in l.into_iter().take(shown).enumerate() {
        list = list.child(thread_row(t, v, th, "all-", i, shown, super::panel_bg(t), true));
    }
    let mut b = b.child(section_head(t, v, "all", &format!("{total} open"), None)).child(list.mt(ROW_GAP));
    if total > CAP {
        b = b.child(show_more(t, v, "side-all-more", if all { "Show fewer".to_owned() } else { format!("Show {} more", total - CAP) }, ALL_KEY));
    }
    b
}

fn show_more(t: &Theme, v: &Side, key: &str, words: String, fold: &str) -> El {
    let r = row().key(key.to_owned()).role("button").label(words.clone()).focusable(true).press_on_return().w_full().h(ROW_1).pl(TEXT_X - BODY_X).center_y().radius(t.radius.lg).round_as(t);
    paint_state(r, &t.mat.row, States::default()).child(text(words).font(weight(t.ty.xs, t.ty.medium)).color(t.ink_muted()).a11y_hidden()).on_press_tx(act(v, Act::Fold(fold.to_owned())))
}

/// Cats: every cat as a two-line row with its clowder nested under it; napping cats last, under their own quiet header. With none,
/// the one row that makes the first.
fn cats_place(t: &Theme, v: &Side, mut b: El) -> El {
    if v.data.cats.is_empty() {
        return b.child(new_cat_row(t, v, Some("an assistant that keeps an area going")));
    }
    let order = cats_in_order(v);
    let (busy, napping): (Vec<usize>, Vec<usize>) = order.into_iter().partition(|&c| v.data.cats[c].state != ThreadState::Idle);
    let has_busy = !busy.is_empty();
    let n = v.data.cats.len();
    let mut i = 0;
    for (key, title, group) in [("busy", "At work", busy), ("napping", "Napping", napping)] {
        if group.is_empty() {
            continue;
        }
        let mut list = col().key(format!("side-cats-{key}")).role("listbox").label(title).w_full().gap(ROW_GAP).focus_group();
        for c in group {
            list = list.child(cat_card_row(t, v, c, i, n));
            i += 1;
        }
        let first = key == "busy" || !has_busy;
        let s = col().w_full().gap(ROW_GAP).child(section_head(t, v, key, title, None)).child(list);
        b = b.child(if first { s } else { s.mt(SECTION_GAP) });
    }
    b
}

/// A cat in the Cats place: the face, the name and its state, its purpose; a chevron folds its clowder, nested under it.
fn cat_card_row(t: &Theme, v: &Side, c: usize, i: usize, n: usize) -> El {
    let cat = &v.data.cats[c];
    let selected = v.is_selected(&format!("cat:{}", cat.id));
    let under = row_under(t, selected);
    let st = cat.state;
    let (word, ink, _) = cat_doing(t, v, c);
    let clowder: Vec<&Thread> = {
        let mut l: Vec<&Thread> = v.data.clowder(c).filter(|x| super::model::Data::active(x)).collect();
        l.sort_by_key(|x| thread_rank(x));
        l
    };
    let fold = clowder_key(&cat.id);
    let shut = v.is_folded(&fold, st == ThreadState::Idle);
    let key = format!("cats-row-{}", cat.id);
    let k = clowder.len();
    let mut r = row()
        .key(key.clone())
        .role("option")
        .label(cat.name.clone())
        .description(format!("{word}. {}. {k} threads", cat.purpose))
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
    if k > 0 {
        r = r.expanded(!shut);
    }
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
    // The chevron is the pointer's way to fold; it stays out of the accessibility tree (a button inside an option is not allowed),
    // and the row itself says whether it is expanded.
    let chevron = row().key(format!("{key}-fold")).size(22.0, 22.0).center().radius(t.radius.md).round_as(t).a11y_hidden();
    let chevron = paint_state(chevron, &t.mat.ghost, States::default())
        .child(glyph(if shut { &crate::ui::icons::CHEVRON_RIGHT } else { &crate::ui::icons::CHEVRON_DOWN }, META_ICON, t.ink_faint()))
        .on_press_tx(act(v, Act::Fold(fold.clone())));
    let face = el().key(format!("{key}-lead")).w(LEAD).h(FACE).child(face_in(t, &format!("{key}-face"), &cat.face, FACE, st == ThreadState::Working, under)).a11y_hidden();
    r = r.child(face).child(words);
    if k > 0 {
        r = r.child(chevron);
        // Left and Right fold and open the clowder from the keyboard, as the row says it is expanded.
        let (src, f, open) = (v.src, fold.clone(), !shut);
        r = r.on_key(move |s: &mut App, ev: &KeyEvent, tx: &mut Tx| {
            let m = ev.mods;
            let plain = !(m.alt || m.cmd || m.shift || m.ctrl);
            if !plain || !matches!((&ev.key, open), (Key::Left, true) | (Key::Right, false)) {
                return false;
            }
            let a = Act::Fold(f.clone());
            match src {
                Source::Real => super::real::act(s, &a, tx),
                Source::Lab => crate::sidebar_lab::act(s, &a),
            }
            true
        });
    }
    let r = r.on_press_tx(act(v, Act::Cat(cat.id.clone())));
    let mut g = col().key(format!("{key}-group")).w_full().gap(ROW_GAP).child(r);
    if !shut && k > 0 {
        let shown = k.min(5);
        let mut list = col().key(format!("{key}-clowder")).role("listbox").label(format!("{}'s clowder", cat.name)).w_full().gap(ROW_GAP).focus_group();
        for (j, th) in clowder.into_iter().take(shown).enumerate() {
            list = list.child(clowder_row(t, v, th, j, shown));
        }
        g = g.child(list);
        if k > shown {
            g = g.child(row().w_full().h(24.0).pl(TEXT_X - BODY_X + LEAD).center_y().child(text(format!("and {} more", k - shown)).font(t.ty.xs).color(t.ink_faint())));
        }
    }
    g
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_columns_line_up() {
        // T3's measured edges: row content 18pt from the panel, text 28 further in (design.md, Filipiuk's rule).
        assert_eq!(ICON_X, 18.0);
        assert_eq!(TEXT_X, 46.0);
    }
}
