//! Option C of the Sidebar lab, "Rail and panel" (the private options.md, section C; Yasir 2 and 3, Tembo's rail): a 56 point rail of
//! tiles on the window ground, and beside it House's floating card showing whatever the rail selects.
//!
//! * **The rail:** Home, Needs you (the amber count), Briefing and Rounds; a short rule; one illustrated face per cat in its state (the
//!   turning ring while it works, the amber or red dot at its foot); a rule; one tile per project, its initials on its tint (an amber
//!   dot when something there waits). At the foot: Usage (a ring of the five-hour limit), Help and Settings. The middle (cats and
//!   projects) scrolls, the top and the foot stay. The selected tile is a raised pebble, as House's open row; every tile says its
//!   name in a tooltip to its right.
//! * **The card:** a breadcrumb ("Neko / acme-api") with New thread and Hide panel at its right, a hairline, then the area's threads
//!   as two-line rows (the status mark; the title, an unread dot at its right; the status word · age · PR · kittens) under sections
//!   that fold: Working, Needs you (failed threads too, with their red dot) and Done, and a quiet folded "Snoozed · Settled". A cat's
//!   area starts with its purpose line; Home is every project, newest first.
//! * **Compact:** Hide panel folds the card away and leaves the rail; a rail press opens it again (a press on the tile already shown
//!   folds it, as an editor's activity bar does). Below [`NARROW`] points of window the card starts folded: there `Lab::compact`
//!   means the opposite (the person opened it), so one flag holds both and nothing in `mod.rs` changes.
//! * **Filipiuk's rule:** a section's header words start at the status marks' x, and so do the breadcrumb and the purpose line
//!   (measured in `tests/lab_option_c.rs`).
//!
//! The lab's data has no rounds and no usage: Rounds shows an empty state, and the five-hour figure is the preset's own (Empty none,
//! New 12%, Power 64%, Extreme 91%).

use rune::{Color, El, LineCap, Side, col, el, row, text};
use rune_ui_style::{ButtonVariant, tabular, weight};

use super::{Lab, LabThread, PrState, Preset, ThreadState, age};
use crate::state::App;
use crate::status_mark::{MARK, Mark, SLOT};
use crate::ui::base::{Shape, Size, States, Theme, glyph, paint_state};
use crate::ui::button::Button;
use crate::ui::portrait::{DOT_CONTRAST, seen_on};
use crate::view::{BAND, SIDEBAR, raised, raised_fill};

/// The rail's width.
pub const RAIL: f32 = 56.0;
/// A rail tile (a 40 point square, 8 points of ground either side).
const TILE: f32 = 40.0;
/// A tile's glyph.
const TILE_ICON: f32 = 18.0;
/// A cat's face in the rail (its ring round it fits the tile).
const FACE: f32 = 30.0;
/// A project's initials tile inside its rail tile.
const CHIP: f32 = 28.0;
/// The breadcrumb's height.
const HEAD: f32 = 44.0;
/// Below this window width the card starts folded.
pub const NARROW: f32 = 900.0;
/// How many rows a long section shows before "Show n more".
const CAP: usize = 12;

/// How far from the window's top the card starts: under the traffic lights, which stand on the ground over the rail and the card's
/// corner (the rail leaves no room for them inside the card, as Tembo's titlebar line does).
pub fn card_top() -> f32 {
    BAND - crate::sidebar::INSET
}

/// A row's left padding: the 16 point mark slot starts here, and its 12 point mark 2 points further in.
fn row_pl(t: &Theme) -> f32 {
    t.space.at(1.5)
}

/// Where every left edge in the card lines up (Filipiuk): the status marks' x from the body's edge.
fn icon_x(t: &Theme) -> f32 {
    row_pl(t) + (SLOT - MARK) / 2.0
}

/// The body's side padding (House's).
fn body_px(t: &Theme) -> f32 {
    t.space.at(2.0)
}

/// Whether the window is narrow (the card starts folded).
fn narrow(s: &App) -> bool {
    // The window's width as the last view laid it out (the state's copy follows it a poll later).
    crate::WIDTH.with(std::cell::Cell::get).or(s.width).is_some_and(|w| w < NARROW)
}

/// Whether the card is folded away: `compact`, read the other way round in a narrow window.
pub fn folded(s: &App, lab: &Lab) -> bool {
    lab.compact != narrow(s)
}

/// A press on a rail tile: shows its area (opening the card), or folds the card when the area already shows.
pub fn rail_press(id: impl Into<String>) -> impl Fn(&mut App) + 'static {
    let id = id.into();
    move |s: &mut App| {
        let n = narrow(s);
        if let Some(l) = s.lab.as_mut() {
            let open = l.compact == n;
            if open && l.rail == id {
                l.compact = !n;
            } else {
                l.rail = id.clone();
                l.compact = n;
            }
        }
    }
}

/// Hide panel: folds the card away, leaving the rail.
pub fn fold_panel(s: &mut App) {
    let n = narrow(s);
    if let Some(l) = s.lab.as_mut() {
        l.compact = !n;
    }
}

/// What the rail selects, checked against the data (a cat or project gone after a preset change falls back to Home).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Area {
    Home,
    NeedsYou,
    Briefing,
    Rounds,
    Cat(usize),
    Project(usize),
    Usage,
    Help,
    Settings,
}

pub fn area(lab: &Lab) -> Area {
    let r = lab.rail.as_str();
    if let Some(id) = r.strip_prefix("cat:") {
        return lab.data.cats.iter().position(|c| c.id == id).map_or(Area::Home, Area::Cat);
    }
    if let Some(id) = r.strip_prefix("project:") {
        return lab.data.projects.iter().position(|p| p.id == id).map_or(Area::Home, Area::Project);
    }
    match r {
        "needs-you" => Area::NeedsYou,
        "briefing" => Area::Briefing,
        "rounds" => Area::Rounds,
        "usage" => Area::Usage,
        "help" => Area::Help,
        "settings" => Area::Settings,
        _ => Area::Home,
    }
}

fn area_name(lab: &Lab, a: Area) -> String {
    match a {
        Area::Home => "Home".to_owned(),
        Area::NeedsYou => "Needs you".to_owned(),
        Area::Briefing => "Briefing".to_owned(),
        Area::Rounds => "Rounds".to_owned(),
        Area::Cat(c) => lab.data.cats[c].name.clone(),
        Area::Project(p) => lab.data.projects[p].name.clone(),
        Area::Usage => "Usage".to_owned(),
        Area::Help => "Help".to_owned(),
        Area::Settings => "Settings".to_owned(),
    }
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

/// A project's initials: the first letters of its first two words ("acme-api" → "AA"), else its first two letters ("docs" → "Do").
pub fn initials(name: &str) -> String {
    let words: Vec<&str> = name.split(['-', '_', ' ', '.']).filter(|w| !w.is_empty()).collect();
    if words.len() >= 2 {
        return words.iter().take(2).filter_map(|w| w.chars().next()).collect::<String>().to_uppercase();
    }
    let mut ch = name.chars();
    match (ch.next(), ch.next()) {
        (Some(a), Some(b)) => format!("{}{}", a.to_uppercase(), b.to_lowercase()),
        (Some(a), None) => a.to_uppercase().to_string(),
        _ => String::new(),
    }
}

pub fn view(s: &App, t: &Theme, lab: &Lab, lights: f32, _layer: &mut Vec<El>) -> El {
    let shut = folded(s, lab);
    let rail = rail(t, lab, area(lab));
    let mut root = row().key("lab-c").h_full().child(rail);
    if shut {
        // The traffic lights stand over the rail and a little past it; the content starts clear of them.
        let room = (lights + 8.0 - RAIL).max(crate::sidebar::INSET);
        return root.child(el().key("lab-c-gutter").w(room).h_full().window_drag());
    }
    root = root.child(card(t, lab));
    root
}

// ---------------------------------------------------------------------------------------------------------------------------------
// The rail.

fn rail(t: &Theme, lab: &Lab, a: Area) -> El {
    let needs = lab.data.threads.iter().filter(|x| x.state == ThreadState::NeedsYou).count();
    let mut top = col().key("lab-c-rail-nav").role("listbox").label("Areas").w_full().items_center().gap(2.0).focus_group();
    let nav: [(&str, &str, &'static rune::Icon, &str, Area); 4] = [
        ("home", "Home", &crate::ui::icons::HOME, "⌘1", Area::Home),
        ("needs-you", "Needs you", &crate::ui::icons::INBOX, "⌘2", Area::NeedsYou),
        ("briefing", "Briefing", &crate::icons::BRIEFING, "⌘4", Area::Briefing),
        ("rounds", "Rounds", &crate::icons::ROUNDS, "⌘3", Area::Rounds),
    ];
    for (i, (id, words, icon, keys, ar)) in nav.into_iter().enumerate() {
        let sel = a == ar;
        let ink = if sel { t.ink() } else { t.ink_muted() };
        let mut tip = format!("{words}  {keys}");
        let mut badge = None;
        if ar == Area::NeedsYou && needs > 0 {
            tip = format!("Needs you · {needs} waiting  {keys}");
            badge = Some(count_badge(t, needs, tile_under(t, sel)));
        }
        let mut tl = tile(t, id, words, &tip, sel, i, 4, glyph(icon, TILE_ICON, ink));
        if let Some(b) = badge {
            tl = tl.child(b);
        }
        top = top.child(tl);
    }
    // The cats and the projects: the part that scrolls.
    let mut mid = col().w_full().items_center().gap(2.0).pb(t.space.at(2.0));
    if !lab.data.cats.is_empty() {
        mid = mid.child(rule(t, "lab-c-rule-cats"));
        let n = lab.data.cats.len();
        let mut cats = col().key("lab-c-rail-cats").role("listbox").label("Cats").items_center().gap(2.0).focus_group();
        for (ci, c) in lab.data.cats.iter().enumerate() {
            let sel = a == Area::Cat(ci);
            let st = lab.cat_state(ci);
            let under = tile_under(t, sel);
            let face = face_in(t, &format!("lab-c-rail-cat:{}-face", c.id), &c.face, FACE, st, under);
            let word = match st {
                ThreadState::NeedsYou => "needs you",
                ThreadState::Failed => "could not go on",
                ThreadState::Working => "working",
                _ => "napping",
            };
            cats = cats.child(tile(t, &format!("cat:{}", c.id), &c.name, &format!("{} · {word}", c.name), sel, ci, n, face));
        }
        mid = mid.child(cats);
    }
    if !lab.data.projects.is_empty() {
        mid = mid.child(rule(t, "lab-c-rule-projects"));
        let n = lab.data.projects.len();
        let mut ps = col().key("lab-c-rail-projects").role("listbox").label("Projects").items_center().gap(2.0).focus_group();
        for (pi, p) in lab.data.projects.iter().enumerate() {
            let sel = a == Area::Project(pi);
            let under = tile_under(t, sel);
            let hue = Lab::hue(t, p.hue, under);
            let chip = row()
                .size(CHIP, CHIP)
                .center()
                .radius(t.radius.md)
                .round_as(t)
                .fill(rune_ui_style::mix(under, hue, if t.dark { 0.26 } else { 0.16 }))
                .child(text(initials(&p.name)).font(weight(t.ty.xs, t.ty.semibold)).color(hue).a11y_hidden());
            let waiting = lab.threads_in(pi).filter(|x| x.state == ThreadState::NeedsYou).count();
            let tip = if waiting > 0 { format!("{} · {waiting} waiting", p.name) } else { p.name.clone() };
            let mut tl = tile(t, &format!("project:{}", p.id), &p.name, &tip, sel, pi, n, chip);
            if waiting > 0 {
                tl = tl.child(dot(seen_on(t.c.warning.solid, t.c.warning.fg, under, DOT_CONTRAST), under).absolute(TILE - 12.0, 4.0));
            }
            ps = ps.child(tl);
        }
        mid = mid.child(ps);
    } else {
        // Nothing yet: the one thing to do, where the projects will be.
        mid = mid.child(rule(t, "lab-c-rule-projects"));
        let add = row().size(CHIP, CHIP).center().radius(t.radius.md).round_as(t).border(1.0, t.ink_faint()).border_dash(3.0, 3.0).child(glyph(&crate::ui::icons::PLUS, t.control.icon_sm, t.ink_muted()));
        let one = tile(t, "add-project", "Add project…", "Add project…", false, 0, 1, add);
        mid = mid.child(col().key("lab-c-rail-projects").role("listbox").label("Projects").items_center().focus_group().child(one));
    }
    let mid = col().key("lab-c-rail-scroll").w_full().grow(1.0).min_h(0.0).scroll(rune::ScrollSpec { stick_bottom: false }).scroll_edge_fade(12.0).child(mid);
    // The foot: Usage, Help, Settings.
    let mut foot = col().key("lab-c-rail-foot").role("listbox").label("More").w_full().items_center().gap(2.0).pt(t.space.at(1.0)).focus_group();
    let usage = five_hour(lab);
    let sel = a == Area::Usage;
    let under = tile_under(t, sel);
    let (u_tip, u_face) = match usage {
        Some(p) => (format!("Usage · {p}% of the five-hour limit · resets 17:00"), usage_ring(t, p, under)),
        None => ("Usage · nothing used yet".to_owned(), glyph(&crate::icons::GAUGE, TILE_ICON, if sel { t.ink() } else { t.ink_muted() })),
    };
    foot = foot.child(tile(t, "usage", "Usage", &u_tip, sel, 0, 3, u_face));
    let sel = a == Area::Help;
    foot = foot.child(tile(t, "help", "Help", "Help", sel, 1, 3, glyph(&crate::icons::HELP, TILE_ICON, if sel { t.ink() } else { t.ink_muted() })));
    let sel = a == Area::Settings;
    foot = foot.child(tile(t, "settings", "Settings", "Settings  ⌘,", sel, 2, 3, glyph(&crate::ui::icons::GEAR, TILE_ICON, if sel { t.ink() } else { t.ink_muted() })));
    col()
        .key("lab-c-rail")
        .role("navigation")
        .label("Rail")
        .w(RAIL)
        .h_full()
        .pt(card_top() + (HEAD - TILE) / 2.0)
        .pb(crate::sidebar::INSET)
        .child(top)
        .child(mid)
        .child(foot)
}

/// A rail tile: a 40 point square, its tooltip to its right; the selected one a raised pebble, the pointer's a wash.
#[allow(clippy::too_many_arguments)]
fn tile(t: &Theme, id: &str, words: &str, tip: &str, selected: bool, i: usize, n: usize, face: El) -> El {
    let r = row()
        .key(format!("lab-c-rail-{id}"))
        .role("option")
        .label(words.to_owned())
        .help(tip.to_owned())
        .help_side(Side::Right)
        .focusable(true)
        .position_in_set(i + 1, n)
        .focus_selected(selected)
        .press_on_return()
        .size(TILE, TILE)
        .center()
        .radius(t.radius.lg)
        .round_as(t)
        .child(face)
        .on_press(rail_press(id));
    paint_state(if selected { pebble(t, r) } else { r }, &t.mat.row, States::default())
}

/// The selected rail tile: a small piece of the card (its colour, its hairline edge, a soft contact shadow), so the tile and the
/// card it opens read as one surface.
fn pebble(t: &Theme, e: El) -> El {
    let edge = if t.dark { Color::WHITE.alpha(0.08) } else { Color::BLACK.alpha(0.07) };
    let e = e.fill(crate::sidebar::panel_bg(t)).border(1.0, edge).box_shadow(rune::Shadow { y: 1.0, blur: 2.0, color: Color::BLACK.alpha(if t.dark { 0.35 } else { 0.06 }), ..rune::Shadow::default() });
    if t.dark { e.box_shadow(rune::Shadow { y: 1.0, inset: true, color: Color::WHITE.alpha(0.06), ..rune::Shadow::default() }) } else { e }
}

/// What a rail tile's insides sit on.
fn tile_under(t: &Theme, selected: bool) -> Color {
    if selected { crate::sidebar::panel_bg(t) } else { t.c.surface.bg }
}

/// What a thread row sits on: House's open row is the selected wash over the card (a raised pebble with textures everywhere).
fn row_under(t: &Theme, selected: bool) -> Color {
    match (selected, crate::view::flat()) {
        (false, _) => crate::sidebar::panel_bg(t),
        (true, true) => rune_ui_style::over(crate::sidebar::panel_bg(t), t.c.selected),
        (true, false) => raised_fill(t),
    }
}

/// The unread dot's blue (the theme's blue ramp, 500 in light and 400 in dark), taken toward the ink until it shows.
fn unread_ink(t: &Theme, under: Color) -> Color {
    seen_on(rune_ui_style::hex(if t.dark { "#5c9eff" } else { "#3082f6" }), t.ink(), under, DOT_CONTRAST)
}

/// The short rule between the rail's groups.
fn rule(t: &Theme, key: &str) -> El {
    row().key(key.to_owned()).w_full().h(13.0).center().child(el().size(16.0, 1.5).radius(0.75).fill(t.c.line))
}

/// The amber count on Needs you, over the tile's top right corner, ringed in what it sits on.
fn count_badge(t: &Theme, n: usize, under: Color) -> El {
    let words = if n > 99 { "99+".to_owned() } else { n.to_string() };
    let w = if words.len() == 1 { 16.0 } else { 8.0 + 7.0 * words.len() as f32 };
    row()
        .key("lab-c-needs-badge")
        .absolute(TILE - w + 3.0, -3.0)
        .h(16.0)
        .w(w)
        .radius(8.0)
        .center()
        .fill(t.c.warning.solid)
        .box_shadow(rune::Shadow { spread: 1.5, color: under, ..rune::Shadow::default() })
        .child(text(words).key("lab-c-needs-count").font(tabular(weight(t.ty.xs, t.ty.semibold))).color(t.c.warning.on_solid).a11y_hidden())
}

/// A small status dot ringed in the surface it sits on.
fn dot(c: Color, under: Color) -> El {
    el().size(8.0, 8.0).radius(4.0).fill(c).box_shadow(rune::Shadow { spread: 1.5, color: under, ..rune::Shadow::default() }).a11y_hidden()
}

/// Usage: a ring of the five-hour limit, teal, amber from 80%.
fn usage_ring(t: &Theme, pct: u32, under: Color) -> El {
    let size = 18.0;
    let stroke = 2.5;
    let r = size / 2.0 - stroke / 2.0;
    let c = size / 2.0;
    let ink = if pct >= 80 { seen_on(t.c.warning.solid, t.c.warning.fg, under, DOT_CONTRAST) } else { seen_on(t.identity().solid, t.identity().fg, under, DOT_CONTRAST) };
    let track = rune::Shape::new().stroke_path(&circle(c, r), stroke, LineCap::Round, t.ink_muted().alpha(if t.dark { 0.3 } else { 0.22 }));
    let sweep = rune::Shape::new().stroke_path(&arc(c, r, 360.0 * pct.min(100) as f32 / 100.0), stroke, LineCap::Round, ink);
    el().key("lab-c-usage-ring").size(size, size).a11y_hidden().child(el().size(size, size).shape(track).absolute(0.0, 0.0)).child(el().size(size, size).shape(sweep).absolute(0.0, 0.0))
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

/// A cat's face in its state: the illustrated tile (`faces::portrait`) with rune-ui Portrait's own ring (turning while it works)
/// or dot at its foot (amber, red), drawn here because `faces::portrait_in` takes the protocol's task status and the lab's code
/// keeps clear of the protocol (`tests/sidebar_lab.rs`). The same metrics as `ui/portrait.rs`, so it matches House's faces.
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
            let d = (size * 0.3).round().clamp(9.0, 18.0);
            let at = outer - d - 1.0;
            b = b.child(el().key(format!("{key}-dot")).size(d, d).radius(d / 2.0).fill(seen_on(tone.solid, tone.fg, under, DOT_CONTRAST)).box_shadow(rune::Shadow { spread: 1.5, color: under, ..rune::Shadow::default() }).absolute(at, at));
        }
        _ => {}
    }
    b
}

// ---------------------------------------------------------------------------------------------------------------------------------
// The card.

fn card(t: &Theme, lab: &Lab) -> El {
    let a = area(lab);
    let name = area_name(lab, a);
    let new = Button::new("lab-c-new", "New thread").variant(ButtonVariant::Ghost).size(Size::Sm).icon_only(&crate::ui::icons::PLUS).on_press(Lab::select_press("new-thread")).build(t);
    let new = crate::ui::tooltip::Tooltip::new("New thread").keys("⌘N").wrap(new);
    let hide = Button::new("lab-c-fold", "Hide panel").variant(ButtonVariant::Ghost).size(Size::Sm).icon_only(&crate::ui::icons::PANEL_LEFT).on_press(fold_panel).build(t);
    let hide = crate::ui::tooltip::Tooltip::new("Hide panel").keys("⌃⌘S").wrap(hide);
    let crumb = row()
        .key("lab-c-crumb")
        .role("heading")
        .level(2)
        .label(format!("Neko, {name}"))
        .grow(1.0)
        .min_w(0.0)
        .gap(t.space.at(1.0))
        .center_y()
        .child(text("Neko").key("lab-c-crumb-root").font(t.ty.sm).color(t.ink_muted()).a11y_hidden())
        .child(text("/").font(t.ty.sm).color(t.ink_faint()).a11y_hidden())
        .child(text(name).key("lab-c-crumb-here").font(weight(t.ty.sm, t.ty.semibold)).color(t.ink()).truncate().min_w(0.0).a11y_hidden());
    let head = row()
        .key("lab-c-head")
        .w_full()
        .h(HEAD)
        .pl(body_px(t) + icon_x(t))
        .pr(t.space.at(2.0))
        .gap(t.space.at(0.5))
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], t.c.line)
        .child(crumb)
        .child(new)
        .child(hide);
    let body = body(t, lab, a);
    let list = col().key("lab-c-scroll").w_full().grow(1.0).min_h(0.0).scroll(rune::ScrollSpec { stick_bottom: false }).child(body);
    let inner = col().key("sidebar").role("navigation").label("Sidebar").w_full().h_full().child(head).child(list);
    // The card under the lights' line: a strip of ground over it (the window drags there), then House's floating card.
    crate::sidebar::panel(t, inner)
        .key("lab-c-card")
        .pt(card_top())
        .child(el().key("lab-c-strip").absolute(0.0, 0.0).w(SIDEBAR + 2.0 * crate::sidebar::INSET).h(card_top()).window_drag())
}

/// The card's body for an area.
fn body(t: &Theme, lab: &Lab, a: Area) -> El {
    let mut b = col().key("lab-c-body").w_full().px(body_px(t)).pt(t.space.at(3.0)).pb(t.space.at(4.0));
    let all = || lab.data.threads.iter();
    match a {
        Area::Home => {
            if lab.data.threads.is_empty() {
                return b.child(empty_home(t));
            }
            b = sections(t, lab, b, "home", all().collect(), true);
        }
        Area::Project(p) => {
            b = sections(t, lab, b, &format!("project:{}", lab.data.projects[p].id), lab.threads_in(p).collect(), false);
        }
        Area::Cat(c) => {
            let cat = &lab.data.cats[c];
            let clowder: Vec<&LabThread> = lab.clowder(c).collect();
            let st = match lab.cat_state(c) {
                ThreadState::NeedsYou => ("Needs you", t.c.warning.fg),
                ThreadState::Failed => ("Could not go on", t.c.danger.fg),
                ThreadState::Working => ("Working", t.c.accent.fg),
                _ => ("Napping", t.ink_muted()),
            };
            let n = clowder.len();
            let words = col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text(cat.purpose.clone()).key("lab-c-purpose-words").font(t.ty.sm).color(t.ink()).wrap().min_w(0.0))
                .child(
                    row()
                        .gap(t.space.at(1.5))
                        .child(text(st.0).font(weight(t.ty.xs, t.ty.medium)).color(st.1))
                        .child(text("·").font(t.ty.xs).color(t.ink_faint()))
                        .child(text(if n == 1 { "1 thread".to_owned() } else { format!("{n} threads") }).font(t.ty.xs).color(t.ink_muted())),
                );
            let face = crate::faces::portrait(t, "lab-c-purpose-face", &cat.face, 36.0);
            let purpose = row().key("lab-c-purpose").w_full().pl(icon_x(t)).pr(t.space.at(2.0)).pb(t.space.at(5.0)).gap(t.space.at(2.5)).center_y().child(face).child(words);
            b = b.child(purpose);
            b = sections(t, lab, b, &format!("cat:{}", cat.id), clowder, true);
        }
        Area::NeedsYou => {
            let mut v: Vec<&LabThread> = all().filter(|x| Lab::active(x) && matches!(x.state, ThreadState::NeedsYou | ThreadState::Failed)).collect();
            v.sort_by_key(|x| (x.state != ThreadState::NeedsYou, x.age_min));
            if v.is_empty() {
                return b.child(quiet_empty(t, "lab-c-empty-needs", &crate::ui::icons::INBOX, "Nothing waits for you", "When a thread asks something or cannot go on, it shows here."));
            }
            b = b.child(section(t, lab, "needs-you", "needs", "Needs you", v, true, false));
        }
        Area::Briefing => {
            let needs = all().filter(|x| x.state == ThreadState::NeedsYou).count();
            let failed = all().filter(|x| x.state == ThreadState::Failed).count();
            let done: Vec<&LabThread> = {
                let mut v: Vec<&LabThread> = all().filter(|x| Lab::active(x) && x.state == ThreadState::Done && x.age_min < 12 * 60).collect();
                v.sort_by_key(|x| x.age_min);
                v
            };
            if needs + failed + done.len() == 0 {
                return b.child(quiet_empty(t, "lab-c-empty-briefing", &crate::icons::BRIEFING, "Nothing new", "What happens while you are away is gathered here."));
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
            b = b.child(text(format!("While you were away: {}.", parts.join(", "))).key("lab-c-briefing-line").font(t.ty.sm).color(t.ink()).wrap().min_w(0.0).ml(icon_x(t)).mr(t.space.at(2.0)).mb(t.space.at(5.0)));
            let mut waiting: Vec<&LabThread> = all().filter(|x| Lab::active(x) && matches!(x.state, ThreadState::NeedsYou | ThreadState::Failed)).collect();
            waiting.sort_by_key(|x| (x.state != ThreadState::NeedsYou, x.age_min));
            if !waiting.is_empty() {
                b = b.child(section(t, lab, "briefing", "needs", "Needs you", waiting, true, false));
            }
            if !done.is_empty() {
                b = b.child(section(t, lab, "briefing", "finished", "Finished", done, true, true).mt(t.space.at(5.0)));
            }
        }
        Area::Rounds => {
            return b.child(quiet_empty(t, "lab-c-empty-rounds", &crate::icons::ROUNDS, "No rounds yet", "Work that starts by itself, on a schedule or for a cat, shows here."));
        }
        Area::Usage => b = b.child(usage_panel(t, lab)),
        Area::Help => b = b.child(link_list(t, "help", &[("Keyboard shortcuts", &crate::ui::icons::KEY_COMMAND), ("What's new", &crate::ui::icons::SPARKLE), ("Sidebar Lab", &crate::icons::LIST), ("Report a problem", &crate::ui::icons::BUG)])),
        Area::Settings => b = b.child(link_list(t, "settings", &[("General", &crate::ui::icons::GEAR), ("Cats", &crate::icons::CAT), ("Shortcuts", &crate::ui::icons::KEY_COMMAND), ("Plugins", &crate::ui::icons::PLUG), ("Usage", &crate::icons::GAUGE)])),
    }
    b
}

/// An area's threads under Working, Needs you and Done, then the quiet "Snoozed · Settled" fold. `place`: name each row's project
/// (Home and a cat's clowder cross projects).
fn sections(t: &Theme, lab: &Lab, mut b: El, area_key: &str, threads: Vec<&LabThread>, place: bool) -> El {
    let mut working: Vec<&LabThread> = threads.iter().copied().filter(|x| Lab::active(x) && x.state == ThreadState::Working).collect();
    let mut needs: Vec<&LabThread> = threads.iter().copied().filter(|x| Lab::active(x) && matches!(x.state, ThreadState::NeedsYou | ThreadState::Failed)).collect();
    let mut done: Vec<&LabThread> = threads.iter().copied().filter(|x| Lab::active(x) && matches!(x.state, ThreadState::Done | ThreadState::Idle)).collect();
    let mut rest: Vec<&LabThread> = threads.iter().copied().filter(|x| !Lab::active(x)).collect();
    working.sort_by_key(|x| x.age_min);
    needs.sort_by_key(|x| (x.state != ThreadState::NeedsYou, x.age_min));
    done.sort_by_key(|x| x.age_min);
    rest.sort_by_key(|x| (x.settled, x.age_min));
    let mut first = true;
    for (key, title, v) in [("working", "Working", working), ("needs", "Needs you", needs), ("done", "Done", done)] {
        if v.is_empty() {
            continue;
        }
        let s = section(t, lab, area_key, key, title, v, place, false);
        b = b.child(if first { s } else { s.mt(t.space.at(5.0)) });
        first = false;
    }
    if !rest.is_empty() {
        let s = section(t, lab, area_key, "rest", "Snoozed · Settled", rest, place, true);
        b = b.child(if first { s } else { s.mt(t.space.at(5.0)) });
    } else if first {
        b = b.child(quiet_empty(t, "lab-c-empty-area", &crate::ui::icons::FOLDER, "No threads here yet", "Start a thread and it shows here, sorted by what needs you."));
    }
    b
}

/// One section: its header (the words at the marks' x, a chevron after them, the count at the right) and, open, its rows; a long
/// section shows [`CAP`] rows and "Show n more".
#[allow(clippy::too_many_arguments)]
fn section(t: &Theme, lab: &Lab, area_key: &str, key: &str, title: &str, v: Vec<&LabThread>, place: bool, quiet: bool) -> El {
    let fold = format!("c:{area_key}:{key}");
    let shut = lab.is_folded(&fold, key == "rest");
    let n = v.len();
    let ink = if quiet { t.ink_faint() } else { t.ink_muted() };
    let chevron = glyph(if shut { &crate::ui::icons::CHEVRON_RIGHT } else { &crate::ui::icons::CHEVRON_DOWN }, t.control.icon_sm, t.ink_faint());
    let head = row()
        .key(format!("lab-c-sec-{key}"))
        .role("button")
        .label(format!("{title}, {n}"))
        .expanded(!shut)
        .focusable(true)
        .press_on_return()
        .w_full()
        .h(crate::sidebar::header(t))
        .pl(icon_x(t))
        .pr(t.space.at(2.0))
        .gap(t.space.at(1.0))
        .center_y()
        .child(text(title.to_owned()).key(format!("lab-c-sec-{key}-label")).font(weight(t.ty.sm, t.ty.semibold)).color(ink).a11y_hidden())
        .child(chevron)
        .child(row().grow(1.0))
        .child(text(n.to_string()).key(format!("lab-c-sec-{key}-count")).font(tabular(t.ty.xs)).color(t.ink_faint()).a11y_hidden())
        .on_press(Lab::fold_press(fold.clone()));
    let mut s = col().key(format!("lab-c-section-{key}")).w_full().gap(2.0).child(head);
    if shut {
        return s;
    }
    let more_key = format!("c:{area_key}:{key}:more");
    let all = lab.is_folded(&more_key, false);
    let shown = if all { n } else { n.min(CAP) };
    let mut list = col().key(format!("lab-c-list-{key}")).role("listbox").label(title.to_owned()).w_full().gap(2.0).focus_group();
    for (i, th) in v.into_iter().take(shown).enumerate() {
        list = list.child(thread_row(t, lab, th, i, shown, place));
    }
    s = s.child(list);
    if n > CAP {
        let words = if all { "Show fewer".to_owned() } else { format!("Show {} more", n - CAP) };
        let r = row()
            .key(format!("lab-c-more-{key}"))
            .role("button")
            .label(words.clone())
            .focusable(true)
            .press_on_return()
            .w_full()
            .h(crate::sidebar::row_1(t) - 4.0)
            .pl(row_pl(t) + SLOT + t.space.at(2.0))
            .center_y()
            .radius(t.radius.lg)
            .round_as(t)
            .child(text(words).font(weight(t.ty.xs, t.ty.medium)).color(t.ink_muted()).a11y_hidden())
            .on_press(Lab::fold_press(more_key));
        s = s.child(paint_state(r, &t.mat.row, States::default()));
    }
    s
}

/// A thread's row: the status mark; the title (semibold while unread, the unread dot at its right); the status word · age · PR ·
/// kittens (and the project, where the area crosses projects).
fn thread_row(t: &Theme, lab: &Lab, th: &LabThread, i: usize, n: usize, place: bool) -> El {
    let selected = lab.is_selected(&th.id);
    let under = row_under(t, selected);
    let project = lab.data.projects.get(th.project).map(|p| p.name.as_str()).unwrap_or_default();
    let (word, word_ink, strong): (String, Color, bool) = match (&th.state, &th.snoozed, th.settled) {
        (_, Some(when), _) => (format!("Snoozed until {when}"), t.ink_muted(), false),
        (_, _, true) => ("Settled".to_owned(), t.ink_muted(), false),
        (ThreadState::NeedsYou, _, _) => (th.line.clone(), t.c.warning.fg, true),
        (ThreadState::Failed, _, _) => (th.line.trim_end_matches('.').to_owned(), t.c.danger.fg, true),
        // The ring says it is working; the word stays quiet so a section of them is not a column of teal.
        (ThreadState::Working, _, _) => ("Working".to_owned(), t.ink_muted(), false),
        (ThreadState::Done, _, _) => ("Done".to_owned(), t.ink_muted(), false),
        // Not started, stopped or long done: its last line says more than "Idle".
        (ThreadState::Idle, _, _) => (th.line.trim_end_matches('.').to_owned(), t.ink_muted(), false),
    };
    let where_ = match &th.place {
        super::Place::OwnCopy(b) => format!("its own copy on {b}"),
        super::Place::Branch(b) => format!("branch {b}"),
        super::Place::Folder => "the project's folder".to_owned(),
    };
    let mut said = vec![word.clone(), age(th.age_min)];
    if let Some(pr) = th.pr {
        said.push(format!("pull request {} {}", pr.number, pr_words(pr.state)));
    }
    if th.kittens > 0 {
        said.push(if th.kittens == 1 { "1 kitten".to_owned() } else { format!("{} kittens", th.kittens) });
    }
    if th.unread {
        said.push("unread".to_owned());
    }
    said.push(format!("in {project}, {where_}"));
    let r = row()
        .key(format!("lab-{}", th.id))
        .role("option")
        .label(th.title.clone())
        .help(th.title.clone())
        .description(said.join(", "))
        .focusable(true)
        .position_in_set(i + 1, n)
        .focus_selected(selected)
        .press_on_return()
        .w_full()
        .h(crate::sidebar::row_2(t))
        .pl(row_pl(t))
        .pr(t.space.at(2.5))
        .gap(t.space.at(2.0))
        .radius(t.radius.lg)
        .round_as(t);
    let r = if crate::view::flat() { paint_state(r, &t.mat.row, States { selected, ..States::default() }) } else { paint_state(if selected { raised(t, r) } else { r }, &t.mat.row, States::default()) };
    let mark = match th.state {
        ThreadState::Working => Mark::Working,
        ThreadState::NeedsYou => Mark::NeedsYou,
        ThreadState::Failed => Mark::Failed,
        ThreadState::Done | ThreadState::Idle => Mark::Idle,
    };
    // The mark on the title's line (House's 9 points down a 52 point row).
    let lead = col().w(SLOT).h_full().child(row().w(SLOT).h(SLOT).mt(9.0).center().child(el().key(format!("lab-{}-mark", th.id)).size(MARK, MARK).child(crate::status_mark::glyph(t, mark, MARK, under))));
    let title = text(th.title.clone()).key(format!("lab-{}-title", th.id)).font(weight(t.ty.sm, if th.unread { t.ty.semibold } else { t.ty.regular })).color(t.ink()).truncate().grow(1.0).min_w(0.0).a11y_hidden();
    let mut line1 = row().w_full().gap(t.space.at(2.0)).center_y().child(title);
    if th.unread {
        line1 = line1.child(el().key(format!("lab-{}-unread", th.id)).size(7.0, 7.0).radius(3.5).fill(unread_ink(t, under)).a11y_hidden());
    }
    let faint = t.ink_faint();
    let sep = || text("·").font(t.ty.xs).color(faint).a11y_hidden();
    let mut line2 = row().w_full().gap(t.space.at(1.25)).center_y().min_w(0.0);
    line2 = line2.child(text(word).font(weight(t.ty.xs, if strong { t.ty.medium } else { t.ty.regular })).color(word_ink).truncate().min_w(24.0).shrink().a11y_hidden());
    line2 = line2.child(sep()).child(text(age(th.age_min)).font(tabular(t.ty.xs)).color(t.ink_muted()).a11y_hidden());
    if let Some(pr) = th.pr {
        let icon = if pr.state == PrState::Merged { &crate::icons::MERGED } else { &crate::icons::PULL_REQUEST };
        let ink = match pr.state {
            PrState::Open => t.ink_muted(),
            PrState::Draft | PrState::Closed => t.ink_faint(),
            PrState::Merged => t.ink_muted(),
        };
        line2 = line2.child(sep()).child(row().key(format!("lab-{}-pr", th.id)).gap(3.0).center_y().child(glyph(icon, 12.0, ink)).child(text(format!("{}", pr.number)).font(tabular(t.ty.xs)).color(ink).a11y_hidden()));
    }
    if th.kittens > 0 {
        line2 = line2.child(sep()).child(row().key(format!("lab-{}-kittens", th.id)).gap(3.0).center_y().child(glyph(&crate::icons::PAW, 12.0, t.ink_muted())).child(text(th.kittens.to_string()).font(tabular(t.ty.xs)).color(t.ink_muted()).a11y_hidden()));
    }
    // Where the area crosses projects: the project's initials on its tint at the line's end, the rail tile's own chip in small
    // (not with one project: it would say the same thing on every row).
    if place && lab.data.projects.len() > 1 && let Some(p) = lab.data.projects.get(th.project) {
        let hue = Lab::hue(t, p.hue, under);
        let chip = row()
            .key(format!("lab-{}-project", th.id))
            .h(16.0)
            .px(4.0)
            .radius(4.0)
            .center()
            .fill(rune_ui_style::mix(under, hue, if t.dark { 0.24 } else { 0.14 }))
            .child(text(initials(&p.name)).font(weight(t.ty.xs, t.ty.semibold)).color(hue).a11y_hidden());
        line2 = line2.child(row().grow(1.0).min_w(4.0)).child(chip);
    }
    let words = col().grow(1.0).min_w(0.0).h_full().justify_center().gap(2.0).child(line1).child(line2);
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

/// Home with nothing yet: what the panel will hold and the one thing to do.
fn empty_home(t: &Theme) -> El {
    let start = Button::new("lab-c-empty-new", "New thread").variant(ButtonVariant::Secondary).size(Size::Sm).icon(&crate::ui::icons::PLUS).on_press(Lab::select_press("new-thread")).build(t);
    col()
        .key("lab-c-empty")
        .w_full()
        .pt(t.space.at(10.0))
        .px(t.space.at(4.0))
        .gap(t.space.at(2.0))
        .items_center()
        .child(crate::ui::base::paint(row().key("lab-c-empty-well").size(40.0, 40.0).center().radius(t.radius.lg).round_as(t), &t.mat.well.base).child(glyph(&crate::icons::COMPOSE, 20.0, t.ink_muted())).mb(t.space.at(1.0)))
        .child(text("No threads yet").font(weight(t.ty.base, t.ty.semibold)).color(t.ink()).role("heading").level(2))
        .child(text("Start one and it shows here, sorted by what needs you. Add a project and it gets a tile in the rail.").font(t.ty.sm).color(t.ink_muted()).wrap().min_w(0.0).align(rune::Align::Center))
        .child(row().pt(t.space.at(2.0)).child(start))
}

/// A quiet empty state inside an area.
fn quiet_empty(t: &Theme, key: &str, icon: &'static rune::Icon, title: &str, words: &str) -> El {
    col()
        .key(key.to_owned())
        .w_full()
        .pt(t.space.at(8.0))
        .px(t.space.at(4.0))
        .gap(t.space.at(1.5))
        .items_center()
        .child(glyph(icon, 20.0, t.ink_faint()).mb(t.space.at(1.0)))
        .child(text(title.to_owned()).font(weight(t.ty.sm, t.ty.semibold)).color(t.ink()).role("heading").level(2))
        .child(text(words.to_owned()).font(t.ty.xs).color(t.ink_muted()).wrap().min_w(0.0).align(rune::Align::Center))
}

/// Usage: the five-hour limit and the week, each a bar (the preset's own figures).
fn usage_panel(t: &Theme, lab: &Lab) -> El {
    let Some(five) = five_hour(lab) else {
        return quiet_empty(t, "lab-c-empty-usage", &crate::icons::GAUGE, "Nothing used yet", "Your limits and what each thread spent show here.");
    };
    let week = (five / 2 + 9).min(100);
    let bar = |key: &str, title: &str, pct: u32, when: &str| -> El {
        let ink = if pct >= 80 { t.c.warning.solid } else { t.identity().solid };
        let track = row().w_full().h(6.0).radius(3.0).fill(t.ink_muted().alpha(if t.dark { 0.25 } else { 0.16 })).child(el().w_frac(pct as f32 / 100.0).h_full().radius(3.0).fill(ink));
        col()
            .key(key.to_owned())
            .w_full()
            .pl(icon_x(t))
            .pr(t.space.at(2.0))
            .gap(t.space.at(1.5))
            .child(row().w_full().child(text(title.to_owned()).font(weight(t.ty.sm, t.ty.medium)).color(t.ink()).grow(1.0)).child(text(format!("{pct}%")).font(tabular(t.ty.sm)).color(t.ink_muted())))
            .child(track)
            .child(text(when.to_owned()).font(t.ty.xs).color(t.ink_muted()))
    };
    col().w_full().gap(t.space.at(5.0)).child(bar("lab-c-usage-five", "Five hours", five, "Resets at 17:00")).child(bar("lab-c-usage-week", "This week", week, "Resets Monday"))
}

/// Help's and Settings' pages as one-line rows.
fn link_list(t: &Theme, key: &str, items: &[(&str, &'static rune::Icon)]) -> El {
    let n = items.len();
    let mut l = col().key(format!("lab-c-links-{key}")).role("listbox").label(key.to_owned()).w_full().gap(2.0).focus_group();
    for (i, (words, icon)) in items.iter().enumerate() {
        let id = format!("{key}:{}", words.to_lowercase().replace(' ', "-"));
        let r = row()
            .key(format!("lab-c-link-{id}"))
            .role("option")
            .label((*words).to_owned())
            .focusable(true)
            .position_in_set(i + 1, n)
            .press_on_return()
            .w_full()
            .h(crate::sidebar::row_1(t))
            .pl(row_pl(t))
            .gap(t.space.at(2.0))
            .center_y()
            .radius(t.radius.lg)
            .round_as(t)
            .child(row().w(SLOT).center().child(glyph(icon, t.control.icon, t.ink_muted())))
            .child(text((*words).to_owned()).font(t.ty.sm).color(t.ink()).a11y_hidden())
            .on_press(Lab::select_press(id));
        l = l.child(paint_state(r, &t.mat.row, States::default()));
    }
    l
}

/// The lab's scenes for this option (`scenes.rs`, `sidebar-lab-c-*`: the lab's prefix, which the structure test knows): the power
/// user at Home unless `which` says otherwise.
pub fn scene(s: &mut App, which: &str) {
    let preset = match which {
        "empty" => Preset::Empty,
        "new" => Preset::NewUser,
        "extreme" => Preset::Extreme,
        _ => Preset::Power,
    };
    let mut lab = Lab::new(preset);
    lab.option = super::Opt::C;
    match which {
        "project" => {
            lab.rail = "project:acme-api".to_owned();
            lab.selected = lab.data.threads.iter().find(|x| x.project == 0 && Lab::active(x) && x.state == ThreadState::Done).map(|x| x.id.clone());
        }
        "cat" => lab.rail = format!("cat:{}", lab.data.cats.first().map_or("miso", |c| c.id.as_str())),
        "needs" => lab.rail = "needs-you".to_owned(),
        "briefing" => lab.rail = "briefing".to_owned(),
        "usage" => lab.rail = "usage".to_owned(),
        "compact" => lab.compact = true,
        "rest" => {
            lab.rail = "project:acme-api".to_owned();
            lab.toggle_fold("c:project:acme-api:rest");
            lab.toggle_fold("c:project:acme-api:done");
        }
        "extreme" => lab.rail = "project:billing".to_owned(),
        _ => {}
    }
    s.lab = Some(Box::new(lab));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initials_read_as_the_project() {
        assert_eq!([initials("acme-api"), initials("docs"), initials("marketing-site"), initials("x")], ["AA", "Do", "MS", "X"]);
    }

    #[test]
    fn a_missing_pick_falls_back_to_home() {
        let mut l = Lab::new(Preset::Power);
        l.rail = "project:nowhere".to_owned();
        assert_eq!(area(&l), Area::Home);
        l.rail = "cat:miso".to_owned();
        assert_eq!(area(&l), Area::Cat(0));
    }
}
