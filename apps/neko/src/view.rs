//! The window: a sidebar and the content beside it, under one 52 point header band (docs/knowledge/app-shell.md).
//!
//! The band runs across the sidebar and the content on the traffic lights' centre line. Every part of it that is not a control drags
//! the window. The lights' room comes from Rune (`Cx::titlebar_inset`, zero in full screen). Everything drawn here comes from
//! rune-ui's copies (`crate::ui`) and the theme file; the only colours are the theme's.

use rune::{Color, Cx, El, Shadow, Tx, col, el, row, text};
use rune_ui_style::weight;

use std::rc::Rc;

use neko_protocol::TaskStatus;
use rune_ui_style::ButtonVariant;

use crate::icons;
use crate::state::{App, Confirm, Effect};
use crate::themes::Family;
use crate::ui::agent::{PressTx, icon_button};
use crate::ui::alert_dialog::AlertDialog;
use crate::ui::base::{Shape, Size, States, Theme, paint, paint_state};
use crate::ui::button::Button;
use crate::ui::dialog::Dialog;
use crate::ui::dropdown_menu::{DropdownMenu, DropdownMenuItem};
use crate::ui::input::Input;
use crate::ui::split::{Region, Split};
use crate::ui::tooltip::Tooltip;

/// The header band's height, shared by the sidebar and the content.
pub const BAND: f32 = 52.0;
/// The sidebar's width.
pub const SIDEBAR: f32 = 256.0;
/// The reading column of a task, and Home's composer: code, cards, steps and the composer use its whole width.
pub const COLUMN: f32 = 680.0;
/// The measure of prose (the agent's answers, a report's summary): at most about 75 characters of 15 point Figtree a line, under the column
/// so a long answer does not run to 100 characters a line.
pub const MEASURE: f32 = 528.0;
/// The key of the window's root (its size is the window's).
pub const ROOT: &str = "neko-root";

thread_local! {
    /// The appearance and Reduce Motion of the last view built, for the tests.
    pub static LOOK: std::cell::Cell<(bool, bool)> = const { std::cell::Cell::new((false, false)) };
}

/// The theme file (`themes/neko.json`): House's warm paper on a warm window ground, deep warm charcoal in dark, and one identity
/// colour (a deep teal) for focus and work.
pub const THEME: &str = include_str!("../themes/neko.json");

/// Which surfaces the window is built of (docs/knowledge/design.md, "Surfaces"). The owner chose the hybrid; since 2026-12-16 the
/// window's one grey card (`sidebar::card`) holds everything right of the rail, the panel, the main area and the right pane, in every
/// look. A and B stay reachable in a development build for comparisons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surfaces {
    /// The owner's pick (the default): the rail on the window's ground, everything else on the card, lifted off that ground in dark
    /// and a warmer step in light; cards in it are flat with a hairline; controls keep their lit edge; only the card and overlays cast
    /// shadows.
    Hybrid,
    /// A: the card is the window's ground in dark (no lift); no grain and no gradient fills; controls keep their lit edge, and only
    /// what floats (menus, the palette, sheets, toasts) casts a shadow; a raised control that lost its shadow gets a hairline rim.
    Flush,
    /// B: the hybrid's card with textured controls and cards (gradient fills, grain).
    Card,
}

thread_local! {
    /// A test's choice of surfaces (none: the environment's, else A).
    static SURFACES: std::cell::Cell<Option<Surfaces>> = const { std::cell::Cell::new(None) };
}

/// The surfaces in use: a test's choice, else `NEKO_SURFACES=card` (B) or `=flush` (A) in a development build, else the hybrid.
pub fn surfaces() -> Surfaces {
    SURFACES.with(std::cell::Cell::get).unwrap_or_else(|| {
        static ENV: std::sync::OnceLock<Surfaces> = std::sync::OnceLock::new();
        *ENV.get_or_init(|| {
            let want = if cfg!(debug_assertions) { std::env::var("NEKO_SURFACES").unwrap_or_default().to_ascii_lowercase() } else { String::new() };
            match want.as_str() {
                "card" | "b" => Surfaces::Card,
                "flush" | "a" => Surfaces::Flush,
                _ => Surfaces::Hybrid,
            }
        })
    })
}

/// Sets the surfaces for this thread (tests; `None` gives back the default).
pub fn set_surfaces(s: Option<Surfaces>) {
    SURFACES.with(|c| c.set(s));
}

/// Whether the card is the window's own ground in dark (A only).
pub fn flush() -> bool {
    surfaces() == Surfaces::Flush
}

/// Whether everything is plain (A and the hybrid): flat controls, flat cards with a hairline, one content ground.
pub fn flat() -> bool {
    surfaces() != Surfaces::Card
}

/// B's theme: the theme file with the materials it had before A (gradient fills on raised and ink controls, grain). The values are
/// the old file's, kept here so both can be rendered side by side until the owner picks.
fn card_theme_json(family: Family) -> String {
    {
        let mut v: serde_json::Value = serde_json::from_str(family.json()).expect("the theme file is JSON");
        for (mode, part, key, value) in [
            ("light", "component", "raised-top", serde_json::json!("{neutral.0}")),
            ("light", "component", "raised-bottom", serde_json::json!("{neutral.100}")),
            ("light", "component", "ink-top", serde_json::json!("{neutral.750}")),
            ("dark", "component", "raised-top", serde_json::json!("{neutral.850}")),
            ("dark", "component", "raised-bottom", serde_json::json!("{neutral.900}")),
            ("dark", "component", "ink-top", serde_json::json!("{neutral.0}")),
            ("light", "number", "grain", serde_json::json!(0.06)),
            ("dark", "number", "grain", serde_json::json!(0.1)),
            ("dark", "role", "surface", serde_json::json!({ "bg": { "$value": "{neutral.975}" }, "fg": { "$value": "{neutral.100}" } })),
        ] {
            if value.is_object() {
                v["modes"][mode][part][key] = value;
            } else {
                v["modes"][mode][part][key]["$value"] = value;
            }
        }
        v.to_string()
    }
}

/// The theme in the system's appearance, with the person's Reduce Motion. House's type scale, its identity colour and its scrim are
/// in the theme file. In A the controls' contact shadows become a hairline and the danger control's gradient a fill (upstream ask:
/// a theme number for the controls' shadow, `docs/knowledge/rune-ui-in-neko.md`).
pub fn theme(dark: bool, reduced_motion: bool) -> Theme {
    theme_scaled(dark, reduced_motion, crate::appearance::TextSize::Default)
}

/// A family's theme file with every step of its type ramp at `pct` percent: sizes to half points and line heights to whole ones, as
/// the kit's own `TypeScale::scaled` does, and the tracking in proportion. Done on the file, so the kit's menus, the key caps and
/// every component that reads a step follow together; the controls' heights are not in the ramp and stay. Kept for each (family,
/// surfaces, pct).
fn scaled_theme_json(family: Family, flat: bool, pct: u32) -> std::rc::Rc<String> {
    thread_local! {
        static CACHE: std::cell::RefCell<std::collections::HashMap<(Family, bool, u32), std::rc::Rc<String>>> = std::cell::RefCell::new(std::collections::HashMap::new());
    }
    CACHE.with(|c| {
        c.borrow_mut()
            .entry((family, flat, pct))
            .or_insert_with(|| {
                let base = if flat { family.json().to_owned() } else { card_theme_json(family) };
                if pct == 100 {
                    return std::rc::Rc::new(base);
                }
                let mut v: serde_json::Value = serde_json::from_str(&base).expect("the theme file is JSON");
                let k = pct as f64 / 100.0;
                if let Some(steps) = v["type"].as_object_mut() {
                    for (name, step) in steps.iter_mut().filter(|(n, _)| !n.starts_with('$')) {
                        let _ = name;
                        for (prop, round) in [("size", 0), ("line-height", 1), ("tracking", 2)] {
                            if let Some(n) = step[prop]["$value"].as_f64() {
                                let x = n * k;
                                step[prop]["$value"] = serde_json::json!(match round {
                                    0 => (x * 2.0).round() / 2.0,
                                    1 => x.round(),
                                    _ => (x * 100.0).round() / 100.0,
                                });
                            }
                        }
                    }
                }
                std::rc::Rc::new(v.to_string())
            })
            .clone()
    })
}

/// [`theme`] with the person's text size (Settings ▸ Appearance): every text style of the theme scaled by it. House's colours.
pub fn theme_scaled(dark: bool, reduced_motion: bool, size: crate::appearance::TextSize) -> Theme {
    theme_in(Family::House, dark, reduced_motion, size)
}

/// The theme of a colour family (Settings ▸ Appearance ▸ Theme) in a look, at the person's text size. The window and every view built
/// from it use this; `theme` and `theme_scaled` are House's, for what is not about the person's choice (and the tests).
pub fn theme_in(family: Family, dark: bool, reduced_motion: bool, size: crate::appearance::TextSize) -> Theme {
    // The theme file names Figtree, so the fonts must be known before it is read. `AppSpec` installs them for the window, but a
    // caller that builds a theme on its own (a test) would otherwise depend on some other test in its process having done it first.
    static FONTS: std::sync::Once = std::sync::Once::new();
    FONTS.call_once(|| {
        rune_ui_style::fonts::install(crate::ui::FONTS);
    });
    let flat = flat();
    let source = scaled_theme_json(family, flat, size.percent());
    let mut t = Theme::from_json(&source, dark).expect("the theme file is valid (tested)").with_reduced_motion(reduced_motion);
    if flat {
        flatten(&mut t);
    }
    // A text field never rings: the caret says where typing goes, and a ring round the resting composer after a pointer press is
    // chrome (the well's focus and open rings are Rune's focus-within, drawn for the pointer too). Every other control keeps its ring,
    // which Rune draws only after Tab or an arrow key since the last pointer press.
    t.mat.well.focus = rune_ui_style::Delta::new();
    t.mat.well.open = rune_ui_style::Delta::new();
    t
}

thread_local! {
    /// The theme of the last view, for a row built later than the view that made its list (`theme_now`).
    static THEME_NOW: std::cell::RefCell<Option<((bool, bool, bool, crate::appearance::TextSize, Family), Rc<Theme>)>> = const { std::cell::RefCell::new(None) };
}

/// The theme the last view used, kept: a long conversation builds a row when it comes near the viewport, not in the view, and parsing
/// the theme file again for each would cost more than the row.
pub fn theme_now() -> Rc<Theme> {
    let (dark, reduced) = LOOK.with(std::cell::Cell::get);
    let look = (dark, reduced, flat(), crate::appearance::text_now(), crate::appearance::family_now());
    THEME_NOW.with(|c| {
        let mut c = c.borrow_mut();
        match &*c {
            Some((l, t)) if *l == look => t.clone(),
            _ => {
                let t = Rc::new(theme_in(look.4, dark, reduced, look.3));
                *c = Some((look, t.clone()));
                t
            }
        }
    })
}

/// A's controls: no drop shadow (only what floats casts one), no gradient fill; the lit top edge stays, and a raised control or chip
/// that lost its shadow gets a hairline rim so it still reads on the paper.
fn flatten(t: &mut Theme) {
    use rune_ui_style::Layer;
    let rim = t.c.line.alpha((t.c.line.a * 1.6).min(1.0));
    let flat = |r: &mut rune_ui_style::Recipe, add_rim: bool| {
        let had_shadow = r.layers.iter().any(|l| matches!(l, Layer::Shadow(_)));
        r.layers.retain(|l| !matches!(l, Layer::Shadow(_)));
        for l in &mut r.layers {
            if let Layer::Gradient { bottom, .. } = l {
                *l = Layer::Fill(*bottom);
            }
        }
        if add_rim && had_shadow && !r.layers.iter().any(|l| matches!(l, Layer::InnerRim { .. })) {
            r.layers.push(Layer::InnerRim { color: rim, width: 1.0 });
        }
    };
    flat(&mut t.mat.raised.base, true);
    flat(&mut t.mat.chip.base, true);
    flat(&mut t.mat.ink.base, false);
    flat(&mut t.mat.danger.base, false);
}

/// The fill of a raised surface (a receipt, a request, a Needs you card, a Usage card, the open sidebar row, the rail's lit tile): the
/// floating surface in light; in dark a small step above the card ([`crate::sidebar::panel_bg`]) it sits on, as B's was above its
/// panel (the page's colour, which it was while the content sat on the page, is darker than the card and would read as a hole). A
/// hairline sets it off in A and the hybrid ([`raised`]); B lights it from above.
pub fn raised_fill(t: &Theme) -> Color {
    if !t.dark {
        t.c.floating.bg
    } else {
        rune_ui_style::mix(t.c.surface.bg, Color::WHITE, 0.105)
    }
}

/// The window's ground: what the rail and the band's strip above the card stand on. A and the hybrid: in dark the page's colour (the
/// theme's `surface` is a step off it, for code blocks and slabs), in light the warm `surface`. B: the warm window ground.
pub fn ground(t: &Theme) -> Color {
    if flat() && t.dark { t.c.page.bg } else { t.c.surface.bg }
}

/// The theme with the page's colour set to the card's, for a rune-ui part that draws "on the page" from inside the card (the
/// thinking line's shimmer fades to the page's colour). Neko's own drawing names the card's colour ([`crate::sidebar::panel_bg`]).
pub fn on_card(t: &Theme) -> Theme {
    let mut c = t.clone();
    c.c.page.bg = crate::sidebar::panel_bg(t);
    c
}

/// A raised surface (a receipt, a card that asks, B's open sidebar row). A: its fill and one hairline, flat, no shadow. B: the
/// theme's raised material, lit from above in dark.
pub fn raised(t: &Theme, e: El) -> El {
    if flat() {
        return e.fill(raised_fill(t)).border(1.0, t.c.line);
    }
    let e = paint(e, &t.mat.raised.base).fill(raised_fill(t));
    if t.dark {
        e.gradient(Color::WHITE.alpha(0.035), Color::WHITE.alpha(0.0)).box_shadow(Shadow { y: 1.0, inset: true, color: Color::WHITE.alpha(0.09), ..Shadow::default() })
    } else {
        e
    }
}

/// A secondary button's words in the danger ink: Allow on a request that cannot be undone, which stands beside Deny at the same
/// weight (both secondary, neither the default), so the red is in the words and not in a filled button that invites the press.
pub fn red_words(t: &Theme) -> impl Fn(rune_ui_style::Parts) -> rune_ui_style::Parts + 'static {
    let ink = t.c.danger.fg;
    move |mut p: rune_ui_style::Parts| {
        p.label = rune_ui_style::Tint::new(ink);
        p
    }
}

/// A well: a surface pressed into the page (the person's words, a receipt's files, Home's lists).
pub fn well(t: &Theme, e: El) -> El {
    paint(e, &t.mat.well.base)
}

/// How long ago, in a few words ("12 min", "3 h", "2 days").
pub fn since(s: &App, ms: i64) -> String {
    crate::needs_view::waited(ms, s.now_ms)
}

/// The colour a task's state is drawn in, or none for a state that needs no colour (done, new, stopped). Work is the identity
/// colour; waiting on the person amber; a failure red.
pub fn state_ink(t: &Theme, st: TaskStatus) -> Option<Color> {
    match st {
        TaskStatus::Working => Some(t.c.accent.fg),
        TaskStatus::NeedsYou | TaskStatus::Asked => Some(t.c.warning.fg),
        TaskStatus::Failed => Some(t.c.danger.fg),
        // A thread that waits is not busy: the second ink, still.
        _ => None,
    }
}

/// The tasks that are live: working first, then those that need the person, newest first inside each.
pub fn live_tasks(s: &App) -> Vec<&neko_protocol::Task> {
    let mut v: Vec<&neko_protocol::Task> = s.tasks.iter().filter(|t| t.is_thread() && matches!(t.status, TaskStatus::Working | TaskStatus::NeedsYou | TaskStatus::Asked | TaskStatus::Waiting)).collect();
    v.sort_by_key(|t| (t.status != TaskStatus::Working, std::cmp::Reverse(t.created_ms)));
    v
}

pub fn view(s: &App, cx: &mut Cx<App>) -> El {
    crate::trace::first_frame();
    // The Sidebar lab may force light or dark for its comparisons, then Settings ▸ Appearance ▸ Mode; otherwise the system's appearance.
    let t = theme_in(s.theme_family, s.lab.as_ref().and_then(|l| l.dark()).or(s.mode.forced()).unwrap_or_else(|| cx.system_dark()), cx.is_reduced_motion(), s.text_size);
    LOOK.with(|l| l.set((t.dark, t.reduced_motion)));
    crate::appearance::remember(s.conversation_width, s.text_size, cx.system_increased_contrast(), s.theme_family);
    cx.help_look(crate::ui::tooltip::look(&t));
    let full_screen = cx.is_full_screen();
    crate::FULL_SCREEN.with(|c| c.set(full_screen));
    let lights = if full_screen { 0.0 } else { cx.titlebar_inset() };
    if let Some([w, _]) = cx.layout_size(ROOT) {
        // The width is the window's; the state follows it in `poll` (`lib.rs`), never from the view.
        crate::WIDTH.with(|c| c.set(Some(w)));
    }
    if let Some([_, h]) = cx.layout_size(ROOT) {
        crate::sidebar_lab::HEIGHT.with(|c| c.set(h));
    }
    let shown = s.sidebar_shown();
    let mut layer = Vec::new();
    // The rail on the window's ground; everything right of it (the sidebar's panel, the content and the right pane) inside one grey
    // card, the panel divided from the main area by one hairline (the owner, 2026-12-16).
    let ground = ground(&t);
    // The keys that act from anywhere (⌃1 … ⌃9, ⌘., a request's ⌘↩ and ⌘⌫) are read before a focused field types them (`lib.rs`).
    let mut root = row().key(ROOT).w_full().h_full().fill(ground).color(t.ink()).on_key_preview(crate::key_preview).on_drop_files(|s: &mut App, files: &[std::path::PathBuf], _: &mut Tx| s.attach_paths(files));
    root = root.child(crate::sidebar::card(&t, if shown { crate::sidebar::draw::RAIL + crate::sidebar::INSET } else { crate::sidebar::INSET }));
    if shown {
        // Above the content beside it (while it comes in it paints over it, never under it), but under a dialog's scrim: `raise` put
        // it above the whole window, so an open dialog left the sidebar undimmed.
        // While the Sidebar lab is open its option stands here, fed by its own fake data; the real sidebar comes back when it closes.
        let side = if s.lab.is_some() { crate::sidebar_lab::sidebar(s, &t, lights, &mut layer) } else { crate::sidebar::sidebar(s, &t, lights, &mut layer) };
        root = root.child(side.paint_order(1));
    }
    let page = if s.settings_open {
        crate::settings_view::settings_view(s, &t, &mut layer)
    } else if let Some(w) = s.project_open.as_ref().and_then(|id| s.workspace_of(id)) {
        crate::project_view::project_view(s, &t, w)
    } else if s.needs_open {
        crate::needs_view::needs_view(s, &t)
    } else if s.rounds_open {
        crate::rounds_view::rounds_view(s, &t, &mut layer)
    } else if s.briefing_open {
        crate::briefing_view::briefing_view(s, &t)
    } else if s.usage_open {
        crate::usage_view::usage_view(s, &t)
    } else {
        match s.open_task() {
            Some(_) => crate::task_view::task_view(s, &t, &mut layer),
            None => crate::new_thread_view::new_thread(s, &t, &mut layer),
        }
    };
    let page = page_swap(page);
    // No fill: the content lies on the card. Its band stands above the card, on the traffic lights' line, over the window's ground.
    let content = col().key("content").role("main").label(main_label(s)).grow(1.0).min_w(0.0).h_full().child(content_band(s, &t, lights, &mut layer).mt(-crate::sidebar::draw::card_top())).child(page);
    // A thread's right pane: docked beside the conversation (a region the person can drag), or a sheet over its right edge.
    let main = match s.pane_root() {
        // Review expanded (⌥⌘↩): the pane takes the conversation's area, so a long diff line has the width of the content.
        Some(thread) if s.review_expanded() => {
            let side = crate::pane_view::pane(s, &t, &thread, &mut layer);
            col().key("window-main").grow(1.0).min_w(0.0).h_full().child(col().key("review-expanded").w_full().h_full().child(side))
        }
        Some(thread) if !s.pane_is_sheet() && s.pane_docked_open() => {
            let side = crate::pane_view::pane(s, &t, &thread, &mut layer);
            let split = Split::<App>::new("window", "Window regions")
                .center(content)
                .right(Region::new(side).name("details").width(s.pane_width_shown()).min(crate::pane::MIN_WIDTH).max(crate::pane::MAX_WIDTH).max_fraction(crate::pane::MAX_FRACTION).default(crate::pane::DEFAULT_WIDTH).collapsible(true))
                .center_min(crate::pane::CENTER_MIN)
                .on_resize(|s: &mut App, _, w| if !s.reviewing() { s.set_pane_width(w) })
                .on_collapse(|s: &mut App, _, hidden| s.set_pane_open(!hidden))
                .build(&t);
            col().key("window-main").grow(1.0).min_w(0.0).h_full().child(split)
        }
        Some(thread) => {
            if s.pane.sheet {
                crate::pane_view::sheet(s, &t, &thread, &mut layer);
            }
            content
        }
        None => content,
    };
    dialogs(s, &t, &mut layer);
    // Search (⌘K): over everything but the toasts.
    crate::search_view::palette(s, &t, cx.layout_size(ROOT).map_or(800.0, |[_, h]| h), &mut layer);
    // Toasts (Settled, Archived, Unpinned, each with Undo): bottom centre, over the page, last so nothing covers them.
    // Where a composer is on screen (a thread's, New thread's), they stand above it, so a toast never covers the box being typed in.
    let mut toasts = Vec::new();
    crate::ui::toast::Toasts::new("toasts", &s.toasts, |s: &mut App| &mut s.toasts).position(crate::ui::toast::Position::BottomCenter).on_action(|s: &mut App, tag: &str| s.toast_action(tag)).mount(&t, &mut toasts);
    let composer_top = if s.toasts.is_empty() { None } else { cx.window_layout_with("reply-area", |r| r[1].round()).or_else(|| cx.window_layout_with("composer-block", |r| r[1].round())) };
    // Centred on the content column, not the window: beside the sidebar a window-centred toast sits off the reading line.
    let column = if s.toasts.is_empty() { None } else { cx.window_layout_with("content", |r| (r[0].round(), r[2].round(), r[3].round())) };
    match (composer_top.filter(|y| *y > 120.0), column) {
        (top, Some((x, w, h))) => layer.push(col().key("toasts-in-column").absolute(x, 0.0).w(w).h(top.unwrap_or(h)).children(toasts)),
        (Some(top), None) => layer.push(col().key("toasts-above-composer").absolute(0.0, 0.0).w_full().h(top).children(toasts)),
        (None, None) => layer.extend(toasts),
    }
    // The Sidebar lab's controls: over everything, bottom right.
    if let Some(lab) = s.lab.as_deref() {
        layer.push(crate::sidebar_lab::overlay::overlay(s, lab, &t));
    }
    // The main area inside the card: from the card's top to its foot, the card's inset in from the window's right edge (and its left
    // while the sidebar is hidden). The bands rise out of it onto the strip above the card (`content`, `pane_view::pane`), so the
    // pane's hairline, like the panel's, runs only inside the card; its corners at the foot are the card's, so nothing drawn at its
    // edge (a diff's row, a terminal) shows past the curve.
    let inset = crate::sidebar::INSET;
    let r = crate::sidebar::PANEL_RADIUS;
    let card_left = !s.sidebar_panel_shown();
    let inner = col().key("card-main").w_full().grow(1.0).min_h(0.0).pt(crate::sidebar::draw::card_top()).clip_corners([0.0, 0.0, r, if card_left { r } else { 0.0 }]).child(main);
    let frame = col().key("card-frame").grow(1.0).min_w(0.0).h_full().pl(if shown { 0.0 } else { inset }).pr(inset).pb(inset).child(inner);
    crate::ui::base::overlay_root(root.child(frame), layer)
}

/// How a page of the content (Home, a task's conversation, Review, a cat's page, Needs you, Settings) comes and goes: it fades in, and when another page replaces it, it is gone in
/// that frame. Rune's default fades a removed element out over a quarter second, so two pages that swap in one press were both
/// drawn, one over the other, until it ended.
pub fn page_swap(page: El) -> El {
    page.transition(rune::Transition::opacity()).transition_motion(rune::Curve::tween(0.18, rune::Easing::EASE_OUT), rune::Anim::INSTANT)
}

fn main_label(s: &App) -> String {
    if let Some(w) = s.project_open.as_ref().and_then(|id| s.workspace_of(id)) {
        return format!("Project {}", w.name);
    }
    if s.settings_open {
        return "Settings".to_owned();
    }
    if s.needs_open {
        return "Inbox".to_owned();
    }
    if s.rounds_open {
        return "Schedules".to_owned();
    }
    if s.briefing_open {
        return "Catch up".to_owned();
    }
    if s.usage_open {
        return "Usage".to_owned();
    }
    s.open_task().map_or_else(|| "Home".to_owned(), |t| t.title.clone())
}

/// The room the traffic lights take at the band's left, and a little air after them.
pub fn lights_room(lights: f32) -> El {
    el().w(if lights > 0.0 { lights + 8.0 } else { 12.0 }).h_full()
}

pub fn toggle_button(t: &Theme, shown: bool) -> El {
    let (key, words) = if shown { ("sidebar-hide", "Hide sidebar") } else { ("sidebar-show", "Show sidebar") };
    let b = Button::new(key, words).variant(ButtonVariant::Ghost).size(Size::Sm).icon_only(&icons::SIDEBAR).on_press(|s: &mut App| s.toggle_sidebar()).build(t);
    Tooltip::new(words).keys("⌃⌘S").wrap(b)
}

/// The calm line when the daemon has not answered for a few seconds, with Retry (under the composer, Home's or the task's).
pub fn slow_line(s: &App, t: &Theme) -> Option<El> {
    if !s.daemon_slow() {
        return None;
    }
    let words = "Neko's background service has not started yet.";
    let retry = Button::new("daemon-retry", "Retry").variant(ButtonVariant::Secondary).size(Size::Sm).on_press(|s: &mut App| s.retry_link()).build(t);
    Some(
        row()
            .key("daemon-slow")
            .gap(t.space.at(3.0))
            .center_y()
            .child(text(words).key("daemon-slow-words").role("status").font(t.ty.sm).color(t.ink_muted()).wrap().min_w(0.0).shrink())
            .child(retry),
    )
}

/// Under this content width (points) the band drops the task's folder line, so the title keeps its room.
pub const NARROW_BAND: f32 = 700.0;
/// The least room the band's title keeps before anything else does.
pub const TITLE_MIN: f32 = 140.0;

/// The content's band: the sidebar's button when it is folded; in a task, its title, the run counter, its project, its menu, and the
/// pane button while the pane is shut (the folder and the branch are in the pane's Overview). A task a cat was given (before threads
/// needed none, or by a round) names the cat in words, quietly, after the title: no face leads the band.
fn content_band(s: &App, t: &Theme, lights: f32, layer: &mut Vec<El>) -> El {
    let mut band = row().key("content-band").w_full().h(BAND).center_y().px(12.0).gap(t.space.at(2.5)).window_drag();
    if !s.sidebar_shown() {
        band = band.child(lights_room(lights).w(if lights > 0.0 { (lights - 4.0 - crate::sidebar::INSET).max(0.0) } else { 0.0 })).child(toggle_button(t, false));
    } else if lights + 8.0 > s.sidebar_width() + 12.0 {
        // The rail alone (a place with no panel) is narrower than the traffic lights: the band starts after them, as it does with the
        // sidebar hidden.
        band = band.child(el().key("band-lights").w(lights + 8.0 - s.sidebar_width() - 12.0).h_full());
    }
    // Settings' title stands where a thread's does; its pages are listed under it.
    if s.settings_open {
        return band.child(text("Settings").key("settings-title").role("heading").level(1).font(weight(t.ty.lg, t.ty.semibold)).color(t.ink()).truncate().min_w(0.0).shrink());
    }
    let Some(task) = s.open_task().filter(|_| !s.settings_open && !s.needs_open && !s.rounds_open && !s.briefing_open && !s.usage_open) else { return band };
    let sub = task.subagent.is_some();
    // The title always wins the room: in a narrow content area the folder line goes first and the workspace's name shortens.
    let room = s.width.map_or(f32::MAX, |w| w - s.frame_width() - if s.pane_visible() && !s.pane_is_sheet() { s.pane_width_shown() + 1.0 } else { 0.0 });
    let narrow = room < NARROW_BAND;
    let own = s.cattain_of(&task.id).filter(|_| !sub);
    band = if sub {
        // A subagent's band says whose conversation it is: `Fix login / Kitten 1`, the thread's title a way back.
        band.child(crate::subagents_view::crumb(s, t, task, narrow))
    } else if let Some(c) = own {
        // A Cattain's own thread leads with its name and its purpose, in words (docs/knowledge/cats.md).
        band.child(crate::cattain_view::band_lead(t, c, TITLE_MIN))
    } else {
        band.child(text(task.title.clone()).key("band-title").role("heading").level(1).font(weight(t.ty.lg, t.ty.semibold)).color(t.ink()).truncate().min_w(TITLE_MIN).shrink())
    };
    // Its state in words when it has one that needs saying, the words of the row's second line ("Failed · Claude Code is not signed
    // in."): a quiet line after the title. A thread that works, is done or is new says nothing here.
    if !sub && let Some(state) = state_line(s, t, task, narrow) {
        band = band.child(state);
    }
    // A thread in a Cattain's crew names it, quietly; pressing it opens the Cattain.
    if let Some(c) = task.crew_of().and_then(|c| s.cat(c)).filter(|_| !sub) {
        let id = c.id.clone();
        let face = row().key("task-cat").role("button").label(format!("In {}'s clowder", c.name)).help(format!("Open {}", c.name)).focusable(true).px(t.space.at(1.5)).h(t.control.sm).gap(t.space.at(1.5)).center_y().radius(t.radius.md).round_as(t);
        band = band.child(
            paint_state(face, &t.mat.row, States::default())
                .child(text(format!("{}'s clowder", c.name)).font(weight(t.ty.sm, t.ty.medium)).color(t.ink_muted()).a11y_hidden())
                .on_press(move |s: &mut App| s.open_cattain(&id)),
        );
    }
    band = band.child(row().grow(1.0).min_w(t.space.at(4.0)).h_full());
    // No step pill and no breathing dot: the working ring in the sidebar and the conversation's own running step say it works. Only
    // while Stop is being honoured does the band say so ("Stopping…").
    if let Some(w) = crate::turn::stopping(s, t) {
        band = band.child(w);
    }
    if let Some(w) = s.workspace_of(&task.workspace).filter(|_| own.is_none()) {
        band = band.child(
            text(w.name.clone())
                .key("task-workspace")
                .role("note")
                .label(format!("Project: {}", w.name))
                .font(weight(t.ty.sm, t.ty.medium))
                .color(t.ink_muted())
                .truncate()
                // With room, the folder path (cut in its middle) gives way before the workspace's name does.
                .min_w(if narrow { 0.0 } else { 72.0 })
                .shrink()
                .max_w(if narrow { 110.0 } else { 180.0 }),
        );
    }
    // A subagent is removed with its thread, never alone: it has no menu. A Cattain's own thread is kept as long as the Cattain is: its
    // Profile has Retire.
    if !sub && own.is_none() {
        band = band.child(task_menu(s, t, task, layer));
    }
    // The pane's own button is in its header while it is docked and open; otherwise it is here, the band's last control.
    if !(s.pane_visible() && !s.pane_is_sheet()) {
        band = band.child(crate::pane_view::toggle_button(t, s.pane_visible()));
    }
    band
}

/// The thread's state in the band: [`crate::threads::described`]'s word and reason, in the ink of the row's second line. Only the
/// states that need saying (Needs you, Failed, Stopped, Interrupted, Waiting); a narrow band keeps the word and drops the reason.
fn state_line(s: &App, t: &Theme, task: &neko_protocol::Task, narrow: bool) -> Option<El> {
    use neko_protocol::status::State;
    // While Stop is being honoured the band says "Stopping…" and nothing else: not "Needs you" for a request that already expired.
    if s.is_stopping(&task.id) {
        return None;
    }
    let d = s.thread_described(task);
    let ink = match d.state {
        State::NeedsYou => t.c.warning.fg,
        State::Failed => t.c.danger.fg,
        State::Stopped | State::Interrupted | State::Waiting => t.ink_muted(),
        State::Working | State::Done | State::New => return None,
    };
    let line = d.line();
    let shown = if narrow { d.word.to_owned() } else { line.clone() };
    Some(text(shown).key("band-state").role("note").label(line).font(weight(t.ty.sm, t.ty.medium)).color(ink).truncate().min_w(0.0).shrink().max_w(if narrow { 120.0 } else { 340.0 }))
}

/// The task's menu at the band's right: Remove task…, off while its agent works.
fn task_menu(s: &App, t: &Theme, task: &neko_protocol::Task, layer: &mut Vec<El>) -> El {
    let open = s.menu_open.as_deref() == Some("task-more");
    let face: PressTx<App> = Rc::new(|s: &mut App, _: &mut rune::Tx| s.menu_open = if s.menu_open.as_deref() == Some("task-more") { None } else { Some("task-more".into()) });
    let trigger = icon_button(t, "task-more-button", "Thread options", &crate::ui::icons::MORE, None, false, Some(face)).expanded(open);
    let id = task.id.clone();
    let menu = DropdownMenu::new("task-more")
        .trigger(trigger)
        .open(open)
        .min_width(210.0)
        .on_close(|s: &mut App| s.menu_open = None)
        .item(crate::sidebar::shelf_item(s, task, crate::shelf::Shelf::Pin, task.id.clone()))
        .item(crate::sidebar::shelf_item(s, task, crate::shelf::Shelf::Settle, task.id.clone()))
        .item(crate::sidebar::shelf_item(s, task, crate::shelf::Shelf::Archive, task.id.clone()))
        .item({
            let id = task.id.clone();
            if task.snoozed() {
                DropdownMenuItem::new("Unsnooze").on_select(move |s: &mut App| s.unsnooze_thread(&id))
            } else {
                DropdownMenuItem::new("Snooze…").disabled(!s.can_snooze(&task.id)).on_select(move |s: &mut App| s.open_snooze_dialog(&id))
            }
        })
        .separator()
        .item({
            let id = task.id.clone();
            let any = s.book().is_some_and(|b| b.runs.iter().any(|r| r.undo.as_ref().is_some_and(neko_protocol::RunUndo::ready)));
            DropdownMenuItem::new("All changes").disabled(!any).on_select(move |s: &mut App| {
                s.open_task_id(&id);
                s.open_changes_source(neko_protocol::DiffSource::Thread);
            })
        })
        .item(DropdownMenuItem::new("Remove thread…").danger(true).disabled(s.open_is_working()).on_select(move |s: &mut App| s.ask_remove_task(&id)));
    menu_named(menu, t, layer, "Thread options", open)
}

/// The panels that ask or say something: rename a workspace, remove one, remove a task, and why something was not done.
fn dialogs(s: &App, t: &Theme, layer: &mut Vec<El>) {
    crate::snooze::dialog(s, t, layer);
    crate::import_view::dialog(s, t, layer);
    if let Some((id, edit)) = &s.renaming {
        let name = s.workspace_of(id).map_or_else(String::new, |w| w.name.clone());
        let field = Input::new("rename-input", edit, |s: &mut App| &mut s.renaming.as_mut().expect("renaming").1).name("Name").on_submit(|s: &mut App| s.finish_rename()).build(t);
        let cancel = Button::new("rename-cancel", "Cancel").variant(ButtonVariant::Secondary).on_press(|s: &mut App| s.renaming = None).build(t);
        let save = Button::new("rename-save", "Rename").disabled(edit.text.trim().is_empty()).on_press(|s: &mut App| s.finish_rename()).build(t);
        Dialog::new("rename", format!("Rename {name}"))
            .description("Only the name in Neko changes. The folder keeps its own name.")
            .child(field)
            .footer(vec![cancel, save])
            .width(400.0)
            .open(true)
            .return_focus(format!("ws-{id}"))
            .on_close(|s: &mut App| s.renaming = None)
            .build(t, layer);
    }
    match &s.confirm {
        Some(Confirm::RemoveWorkspace(id)) => {
            let w = s.workspace_of(id);
            let name = w.map_or_else(String::new, |w| w.name.clone());
            let n = s.tasks_in(id).len();
            let tasks = match n {
                0 => String::new(),
                1 => " Its thread stays readable in the sidebar under “Earlier, removed project”.".to_owned(),
                n => format!(" Its {n} threads stay readable in the sidebar under “Earlier, removed project”."),
            };
            AlertDialog::new("remove-workspace", format!("Remove {name} from Neko?"))
                .description(format!("Nothing on disk is touched: the folder and its files stay where they are.{tasks} No new thread can be made in it until you add the folder again."))
                .destructive()
                .cancel("Cancel", |s: &mut App| s.confirm = None)
                .action("Remove", |s: &mut App| s.confirmed())
                .open(true)
                .return_focus(format!("ws-{id}"))
                .build(t, layer);
        }
        Some(Confirm::RemoveTask(task)) => {
            let title = s.tasks.iter().find(|x| &x.id == task).map_or_else(String::new, |x| x.title.clone());
            AlertDialog::new("remove-task", "Remove this thread?")
                .description(format!(
                    "“{title}” and its conversation leave Neko. Its worktree or scratch folder goes too when nothing in it is unsaved; a branch with commits keeps them. Neko deletes nothing with unsaved work."
                ))
                .destructive()
                .cancel("Cancel", |s: &mut App| s.confirm = None)
                .action("Remove", |s: &mut App| s.confirmed())
                .open(true)
                .return_focus("task-more-button")
                .build(t, layer);
        }
        Some(Confirm::UndoAnyway { redo, files, .. }) => {
            let verb = if *redo { "Redo" } else { "Undo" };
            let named = match files.len() {
                0 => String::new(),
                1..=5 => files.join(", "),
                n => format!("{} and {} more", files[..4].join(", "), n - 4),
            };
            let which = if files.len() == 1 { "This file changed" } else { "These files changed" };
            AlertDialog::new("undo-anyway", format!("{verb} over files that changed since?"))
                .description(format!("{which} after the run: {named}. Neko keeps the folder as it is now as a checkpoint of its own first, so Redo can bring it back."))
                .destructive()
                .cancel("Cancel", |s: &mut App| s.confirm = None)
                .action(format!("{verb} anyway"), |s: &mut App| s.confirmed())
                .open(true)
                .build(t, layer);
        }
        Some(Confirm::RetireCat(id)) => {
            let name = s.cat(id).map_or_else(String::new, |c| c.name.clone());
            let n = s.tasks.iter().filter(|x| x.is_thread() && x.cat.as_deref() == Some(id.as_str())).count();
            let tasks = match n {
                0 => String::new(),
                1 => format!(" Its thread stays readable, still {name}'s."),
                n => format!(" Its {n} threads stay readable, still {name}'s."),
            };
            // Where it comes back from is a link: it closes the question and opens that page of Settings.
            let back = row()
                .key("retire-cat-back")
                .w_full()
                .flex_wrap()
                .center_y()
                .child(text(format!("You can bring {name} back from ")).font(t.ty.base).color(t.ink_muted()))
                .child(crate::settings_view::page_link(t, "retire-cat-settings", crate::settings_view::Page::Cattains))
                .child(text(".").font(t.ty.base).color(t.ink_muted()));
            Dialog::<App>::new("retire-cat", format!("Retire {name}?"))
                .width(400.0)
                .click_outside(false)
                .description(format!("{name} takes no new work after this, and its schedules stop running.{tasks}"))
                .child(back)
                .footer(vec![
                    Button::<App>::new("retire-cat-cancel", "Cancel").variant(ButtonVariant::Secondary).on_press(|s: &mut App| s.confirm = None).build(t),
                    Button::<App>::new("retire-cat-action", "Retire").variant(ButtonVariant::Destructive).on_press(|s: &mut App| s.confirmed()).build(t),
                ])
                .on_close(|s: &mut App| s.confirm = None)
                .open(true)
                .return_focus("cat-retire")
                .build(t, layer);
        }
        Some(Confirm::RemoveRound(id)) => {
            let name = s.round(id).map_or_else(String::new, |r| r.name.clone());
            AlertDialog::new("remove-round", format!("Remove the schedule {name}?"))
                .description("It stops starting by itself, and its history goes. The threads it made stay where they are.")
                .destructive()
                .cancel("Cancel", |s: &mut App| s.confirm = None)
                .action("Remove", |s: &mut App| s.confirmed())
                .open(true)
                .return_focus("rounds-new")
                .build(t, layer);
        }
        Some(Confirm::RemovePlugin(id)) => {
            let name = s.plugin(id).map_or_else(String::new, |p| p.name.clone());
            let words = s.plugin(id).map_or_else(String::new, |p| crate::plugins::remove_words(p, s.home.as_deref()));
            AlertDialog::new("remove-plugin", format!("Remove {name}?"))
                .description(words)
                .destructive()
                .cancel("Cancel", |s: &mut App| s.confirm = None)
                .action("Remove", |s: &mut App| s.confirmed())
                .open(true)
                .return_focus(format!("plugin-{id}-remove"))
                .build(t, layer);
        }
        Some(Confirm::ResetKeys) => {
            AlertDialog::new("reset-keys", "Put every key back?")
                .description("Every shortcut goes back to the key Neko came with, and Return, \u{2325}Return and \u{2318}Return get their first jobs again. Nothing else changes.")
                .destructive()
                .cancel("Cancel", |s: &mut App| s.confirm = None)
                .action("Reset all", |s: &mut App| s.confirmed())
                .open(true)
                .return_focus("shortcuts-reset-all")
                .build(t, layer);
        }
        Some(Confirm::StopWithKittens { task, kittens }) => {
            let who = if s.tasks.iter().any(|x| &x.id == task && x.subagent.is_some()) { "this kitten" } else { "the agent" };
            let them = if *kittens == 1 { "1 kitten".to_owned() } else { format!("{kittens} kittens") };
            AlertDialog::new("stop-kittens", format!("Stop {who} and {them}?"))
                .description(if *kittens == 1 { "Its kitten stops too. What they changed so far stays." } else { "Its kittens stop too. What they changed so far stays." })
                .destructive()
                .cancel("Cancel", |s: &mut App| s.confirm = None)
                .action("Stop", |s: &mut App| s.confirmed())
                .open(true)
                .return_focus("reply-input")
                .build(t, layer);
        }
        Some(Confirm::UndoCommits { commits, branch, revert, .. }) => {
            let (title, words, go) = if *revert {
                (
                    neko_protocol::undo::revert_question(*commits, branch.as_deref()),
                    format!("Neko adds new commits that take them back. {} keeps its history; nothing is rewritten.", branch.as_deref().unwrap_or("The branch")),
                    "Revert",
                )
            } else {
                (
                    neko_protocol::undo::undo_question(*commits),
                    format!("{} goes back to where it was before the run, and the files with it. Redo brings the commits back. No other branch is touched.", branch.as_deref().unwrap_or("The thread's branch")),
                    "Undo",
                )
            };
            AlertDialog::new("undo-commits", title)
                .description(words)
                .destructive()
                .cancel("Cancel", |s: &mut App| s.confirm = None)
                .action(go, |s: &mut App| s.confirmed())
                .open(true)
                .build(t, layer);
        }
        Some(Confirm::MergeKittens { branches, into, .. }) => {
            AlertDialog::new("merge-kittens", neko_protocol::land::merge_question(branches, into))
                .description(format!("Neko merges each branch with a merge commit and never forces anything. If one conflicts, nothing is merged and the files are listed in Inbox. You can undo the merge afterwards. {into} is the only branch that changes."))
                .cancel("Cancel", |s: &mut App| s.confirm = None)
                .action("Merge", |s: &mut App| s.confirmed())
                .open(true)
                .build(t, layer);
        }
        Some(Confirm::Land { how, branch, base, .. }) => {
            let (words, go) = match how {
                neko_protocol::LandHow::Merge => (format!("{base} gets a merge commit that holds all of {branch}'s commits. {branch} is kept."), "Merge"),
                neko_protocol::LandHow::Squash => (format!("{base} gets one new commit with everything {branch} changed. {branch} is kept."), "Squash"),
            };
            AlertDialog::new("land", neko_protocol::land::land_question(*how, branch, base))
                .description(format!("{words} Neko checked first that nothing conflicts."))
                .cancel("Cancel", |s: &mut App| s.confirm = None)
                .action(go, |s: &mut App| s.confirmed())
                .open(true)
                .build(t, layer);
        }
        Some(Confirm::UndoLand { kind, branch, base, before, .. }) => {
            let go = match kind {
                neko_protocol::land::LandUndoKind::Reset => "Undo",
                neko_protocol::land::LandUndoKind::Revert => "Revert",
            };
            AlertDialog::new("undo-land", neko_protocol::land::undo_land_question(*kind, base))
                .description(neko_protocol::land::undo_land_words(*kind, base, branch, before))
                .cancel("Cancel", |s: &mut App| s.confirm = None)
                .action(go, |s: &mut App| s.confirmed())
                .open(true)
                .build(t, layer);
        }
        Some(Confirm::ClearUndo) => {
            AlertDialog::new("clear-undo", "Clear the undo history?")
                .description("Every checkpoint goes: no run can be reviewed, undone or redone after this. Your files and commits are not touched.")
                .destructive()
                .cancel("Cancel", |s: &mut App| s.confirm = None)
                .action("Clear", |s: &mut App| s.confirmed())
                .open(true)
                .return_focus("settings-clear-undo")
                .build(t, layer);
        }
        None => {}
    }
    crate::rounds_view::dialog(s, t, layer);
    crate::plugins_view::dialog(s, t, layer);
    crate::ship_view::commit_sheet(s, t, layer);
    crate::pr_view::sheet(s, t, layer);
    if let Some((id, edit)) = &s.naming {
        let renaming = id.as_ref().and_then(|i| s.cat(i)).map(|c| c.name.clone());
        let field = Input::new("cat-name-input", edit, |s: &mut App| &mut s.naming.as_mut().expect("naming").1).name("Name").placeholder("miso").on_submit(|s: &mut App| s.finish_naming()).build(t);
        let cancel = Button::new("cat-name-cancel", "Cancel").variant(ButtonVariant::Secondary).on_press(|s: &mut App| s.naming = None).build(t);
        let save = Button::new("cat-name-save", if renaming.is_some() { "Rename" } else { "Make cat" }).disabled(edit.text.trim().is_empty()).on_press(|s: &mut App| s.finish_naming()).build(t);
        let (title, words, back) = match &renaming {
            Some(n) => (format!("Rename {n}"), "Its threads keep it; the new name shows everywhere, and reaches Claude from the next run.".to_owned(), "cat-rename".to_owned()),
            None => ("New cat".to_owned(), "A name of up to 40 characters, not another cat's. You can give it a face, a purpose and standing rules on its page.".to_owned(), "settings-new-cat".to_owned()),
        };
        let mut dialog = Dialog::new("cat-name", title).description(words);
        if renaming.is_none() {
            // The face a new cat gets: the first no active cat has (docs/knowledge/cats.md).
            let taken: Vec<&str> = s.active_cats().iter().map(|c| c.face.as_str()).collect();
            let face = neko_protocol::cats::FACES.iter().find(|f| !taken.contains(f)).copied().unwrap_or(neko_protocol::cats::FACES[0]);
            let said = format!("It gets the {} face. You can change it on its page.", crate::faces::words(face));
            dialog = dialog.child(
                row().key("cat-name-face").role("note").label(said.clone()).w_full().gap(t.space.at(3.0)).center_y().child(crate::faces::portrait(t, "cat-name-face-img", face, 40.0)).child(text(said).font(t.ty.sm).color(t.ink_muted()).wrap().min_w(0.0).shrink().a11y_hidden()),
            );
        }
        dialog.child(field).footer(vec![cancel, save]).width(400.0).open(true).return_focus(back).on_close(|s: &mut App| s.naming = None).build(t, layer);
    }
    if let Some(r) = &s.refusal {
        let mut buttons = Vec::new();
        if let Some(path) = r.reveal.clone() {
            buttons.push(
                Button::new("refusal-reveal", "Reveal in Finder")
                    .variant(ButtonVariant::Secondary)
                    .on_press(move |s: &mut App| {
                        s.effects.push(Effect::Reveal(path.clone()));
                        s.refusal = None;
                    })
                    .build(t),
            );
        }
        buttons.push(Button::new("refusal-ok", "OK").on_press(|s: &mut App| s.refusal = None).build(t));
        Dialog::new("refusal", r.title.clone()).description(r.words.clone()).footer(buttons).width(400.0).open(true).on_close(|s: &mut App| s.refusal = None).build(t, layer);
    }
}

/// A rune-ui DropdownMenu, its open surface named for assistive technology (the kit's own leaves the modal surface unnamed; the
/// name is added on the built element, never in the copy).
pub fn menu_named(menu: DropdownMenu<App>, t: &Theme, layer: &mut Vec<El>, name: &str, open: bool) -> El {
    let before = layer.len();
    let trigger = menu.build(t, layer);
    if open && layer.len() > before
        && let Some(surface) = layer.pop()
    {
        layer.push(surface.label(name.to_owned()));
    }
    trigger
}
