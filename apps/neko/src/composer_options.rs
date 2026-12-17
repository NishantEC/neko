//! Four composer directions to choose from (docs/knowledge/composer.md, "Composer options"): a development-only design probe.
//!
//! `NEKO_COMPOSER=pill|tab|drawer|glass` in a debug build draws the composer, and New thread's page around it, in one of four
//! directions; unset, and always in a release build, it is today's composer, untouched. The colours, texture, words and cat faces are
//! House's; the box, its places and the page change. Controls open today's menus or a plain stand-in popover; the behaviour behind
//! them is not rebuilt. Lives under `chips` to reach its menus.

use std::cell::Cell;
use std::rc::Rc;

use rune::{Shadow, TextEdit, col, el, row, text};
use rune_ui_style::Radius;

use super::*;
use crate::ui::base::{hit_area, paint, recipes, resolve};
use crate::ui::prompt_input::Phase;

/// Which composer is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// Today's composer.
    Today,
    /// A round one-line bar that grows into a box when the words wrap; everything else is in the `+` menu.
    Pill,
    /// A tab docked on the box's top edge holding where the thread works; a quiet line under it.
    Tab,
    /// A band attached above the box that is the agent's live state: working, waiting, what is queued.
    Drawer,
    /// The pill's look, with the drawer's behaviour attached on top of it in a thread.
    PillDrawer,
    /// A hairline box on a lifted fill, with a strip under it (T3's anatomy in House).
    Glass,
}

thread_local! {
    static LOOK: Cell<Option<Look>> = const { Cell::new(None) };
}

/// The look in use: a test's choice, else `NEKO_COMPOSER` in a development build, else today's.
pub fn look() -> Look {
    LOOK.with(Cell::get).unwrap_or_else(|| {
        static ENV: std::sync::OnceLock<Look> = std::sync::OnceLock::new();
        *ENV.get_or_init(|| {
            let want = if cfg!(debug_assertions) { std::env::var("NEKO_COMPOSER").unwrap_or_default().to_ascii_lowercase() } else { String::new() };
            match want.as_str() {
                "pill" => Look::Pill,
                "tab" => Look::Tab,
                "drawer" => Look::Drawer,
                "pilldrawer" => Look::PillDrawer,
                "glass" => Look::Glass,
                _ => Look::Today,
            }
        })
    })
}

/// Sets the look for this thread (tests; `None` gives back the default).
pub fn set_look(l: Option<Look>) {
    LOOK.with(|c| c.set(l));
}

/// Whether one of the directions is drawn.
pub fn on() -> bool {
    look() != Look::Today
}

/// Whether the place pickers of New thread are quiet words (not chips).
pub fn quiet_pickers() -> bool {
    matches!(look(), Look::Drawer | Look::Glass | Look::PillDrawer)
}

/// Whether the box is the pill (alone, or with the drawer on it).
pub fn is_pill() -> bool {
    matches!(look(), Look::Pill | Look::PillDrawer)
}

/// Whether the live drawer is part of the look.
fn has_drawer() -> bool {
    matches!(look(), Look::Drawer | Look::PillDrawer)
}

/// The most lines the pill grows to before it scrolls: 40% of the window's height (22 pt a line, the box's own padding taken off).
pub fn max_rows() -> usize {
    let h = crate::sidebar_lab::HEIGHT.with(Cell::get);
    (((h * 0.4) - 90.0) / 22.0).floor().clamp(3.0, 12.0) as usize
}

/// The words the chips show: values, never field names.
pub struct Values {
    pub runtime: String,
    pub model: String,
    pub effort: Option<&'static str>,
    pub access: PermissionMode,
    /// Whether the access is the thread's own choice (so not Settings' default).
    pub access_chosen: bool,
}

pub fn values(s: &App) -> Option<Values> {
    let subject = s.subject()?;
    let own_default = subject.cat.filter(|_| subject.own).and_then(|c| c.model.clone());
    let model = match (&subject.choices.model, own_default) {
        (Some(m), _) => s.model_name(m),
        (None, Some(m)) => s.model_name(&m),
        _ => "Auto".to_owned(),
    };
    let (access, access_chosen) = s.access_in(&subject);
    Some(Values { runtime: s.chip_runtime(), model, effort: subject.choices.effort.map(effort_words), access, access_chosen })
}

impl Values {
    /// The chip's words in order, each with whether it is the first ink: "Opus", "High".
    fn summary(&self, with_access: bool) -> Vec<(String, bool)> {
        let mut v = vec![(self.model.clone(), true)];
        if let Some(e) = self.effort {
            v.push((e.to_owned(), false));
        }
        if with_access && self.access_chosen {
            v.push((access_short(self.access).to_owned(), false));
        }
        v
    }

    /// The chip's words as one line, for a label and for tests ("Sonnet · High").
    pub fn line(&self, with_access: bool) -> String {
        self.summary(with_access).into_iter().map(|(w, _)| w).collect::<Vec<_>>().join(" \u{b7} ")
    }
}

// ---- small pieces -------------------------------------------------------------------------------------------------------------

fn pill(t: &Theme, key: &str, label: String, help: String, open: bool, h: f32, round: bool) -> El {
    let radius = if round { h / 2.0 } else { Radius::fit(t.radius.md, h) };
    let f = row().key(key.to_owned()).role("button").label(label).help(help).expanded(open).focusable(true).h(h).px(t.space.at(2.0)).gap(t.space.at(1.0)).center_y().radius(radius).round_as(t);
    let mat = if open { &t.mat.outline } else { &t.mat.ghost };
    paint_state(f, mat, states(None, false, false))
}

fn mark(t: &Theme, key: &str, runtime: &str) -> El {
    row().key(format!("{key}-mark")).size(t.control.icon_sm, t.control.icon_sm).mr(t.space.at(0.5)).center().child(crate::provider_mark::mark(t, runtime, t.control.icon_sm))
}

fn chevron(t: &Theme) -> El {
    glyph(&crate::ui::icons::CHEVRON_DOWN, t.control.icon_sm, t.ink_faint())
}

fn muted(t: &Theme, key: &str, words: String) -> El {
    text(words).key(key.to_owned()).font(t.ty.xs).color(t.ink_muted()).truncate().min_w(0.0)
}

/// The material of the box (House's field), for the pieces that join it.
fn field_paint(t: &Theme, e: El) -> El {
    let parts = recipes::field(t);
    paint(e, &resolve(&parts.root, states(None, false, false)))
}

/// A hairline between the pieces that join the box.
fn divider(t: &Theme) -> El {
    el().w_full().h(1.0).fill(t.ink().alpha(0.07))
}

// ---- the model chip and its popover -------------------------------------------------------------------------------------------

/// "✳ Opus · High" as one chip, the model first ink and the rest second; one popover with Model, Effort and (when asked) Access.
fn summary_chip(s: &App, t: &Theme, layer: &mut Vec<El>, v: &Values, with_access: bool, h: f32, dots: bool) -> El {
    let open = s.composer.chip_open == Some(Chip::Model);
    let line = v.line(with_access);
    let mut f = pill(t, "chip-model", format!("Model and effort: {line}"), "The model, the effort and what the agent may do (\u{2318}\u{21e7}M)".to_owned(), open, h, false).child(mark(t, "chip-model", &v.runtime));
    for (i, (w, first)) in v.summary(with_access).into_iter().enumerate() {
        if i > 0 && dots {
            f = f.child(text("\u{b7}").font(t.ty.sm).color(t.ink_faint()).a11y_hidden());
        }
        f = f.child(text(w).font(t.ty.sm).color(if first { t.ink() } else { t.ink_muted() }).truncate().min_w(0.0).a11y_hidden());
    }
    f = f.child(chevron(t));
    let mut parts = model_section(s);
    parts.push(Part::Rule);
    if s.effort_supported() {
        parts.extend(effort_section(s));
    }
    if with_access {
        parts.push(Part::Rule);
        parts.extend(access_section(s));
    }
    menu_parts(t, layer, "chip-model-menu", "Model", f, open, 300.0, parts)
}

fn model_section(s: &App) -> Vec<Part> {
    let Some(sub) = s.subject() else { return Vec::new() };
    let current = sub.choices.model.clone();
    let mut parts = vec![Part::Note("Model".to_owned())];
    parts.extend(match s.other_models() {
        Some(models) => other_model_parts(current.as_deref(), &models, &s.chip_runtime()),
        None => model_parts(current.as_deref(), &s.model_costs),
    });
    parts
}

fn effort_section(s: &App) -> Vec<Part> {
    let Some(sub) = s.subject() else { return Vec::new() };
    let current = sub.choices.effort;
    let mut parts = vec![Part::Note("Effort".to_owned()), Part::Row(row_of("chip-effort-default", "Auto", current.is_none(), Rc::new(|s: &mut App| s.choose(|c| c.effort = None))).description("Claude Code's choice"))];
    for e in [Effort::Low, Effort::Medium, Effort::High] {
        parts.push(Part::Row(row_of(&format!("chip-effort-{}", e.flag()), effort_words(e), current == Some(e), Rc::new(move |s: &mut App| s.choose(|c| c.effort = Some(e)))).description(effort_line(e))));
    }
    parts
}

fn access_section(s: &App) -> Vec<Part> {
    let Some(sub) = s.subject() else { return Vec::new() };
    let (mode, chosen) = s.access_in(&sub);
    let mut parts = vec![Part::Note("Access".to_owned()), Part::Row(row_of("chip-access-as-settings", "As in Settings", !chosen, Rc::new(|s: &mut App| s.choose(|c| c.access = None))).description(access_words(s.settings_access())))];
    for m in [PermissionMode::Ask, PermissionMode::Follow, PermissionMode::Full] {
        parts.push(Part::Row(row_of(&format!("chip-access-{}", access_key(m)), access_words(m), chosen && mode == m, Rc::new(move |s: &mut App| s.choose(|c| c.access = Some(m)))).description(access_line(m))));
    }
    parts
}

/// Access as quiet words with a chevron (it opens today's choices): "Ask before risky steps ⌄".
fn access_words_button(s: &App, t: &Theme, layer: &mut Vec<El>, v: &Values, h: f32) -> El {
    let open = s.composer.chip_open == Some(Chip::Access);
    let words = access_short(v.access);
    let f = pill(t, "chip-access", format!("Access: {words}"), format!("What the agent may do without asking ({}) (\u{2318}\u{21e7}A)", access_words(v.access)), open, h, false)
        .child(text(words).font(t.ty.xs).color(if v.access_chosen { t.ink() } else { t.ink_muted() }).truncate().min_w(0.0).a11y_hidden())
        .child(chevron(t));
    menu_parts(t, layer, "chip-access-menu", "Access", f, open, 380.0, access_section(s))
}

/// The Workflow chip as a mode ("Build ⌄"), opening today's Workflow menu.
fn mode_chip_words(s: &App, t: &Theme, layer: &mut Vec<El>) -> Option<El> {
    if !s.recipe_chip_shown() {
        return None;
    }
    let open = s.composer.chip_open == Some(Chip::Recipe);
    let shown = s.recipe_shown();
    let f = pill(t, "chip-recipe", format!("Workflow: {}", shown.name()), format!("How this thread's work is run: {} (\u{2318}\u{21e7}R)", shown.sentence()), open, t.control.sm, false)
        .child(text(shown.short()).font(t.ty.sm).color(t.ink_muted()).a11y_hidden())
        .child(chevron(t));
    let rows: Vec<DropdownMenuItem<App>> = neko_protocol::recipes::Recipe::ALL
        .iter()
        .map(|r| {
            let r = *r;
            row_of(&format!("chip-recipe-{}", r.key()), r.name(), shown == r, Rc::new(move |s: &mut App| s.choose_recipe(r))).description(r.sentence())
        })
        .collect();
    Some(menu(t, layer, "chip-recipe-menu", "Workflow", f, open, 560.0, rows))
}

// ---- where the thread works, in words ----------------------------------------------------------------------------------------

fn branch_of(s: &App) -> Option<String> {
    if s.open_task().is_some() {
        return s.pane_root().and_then(|r| s.pane.overview.get(&r).and_then(|o| o.branch.clone()));
    }
    s.start_branch()
}

/// The folder part: "acme-calc · its own copy" in a thread; the project and where in New thread.
fn place_of(s: &App) -> String {
    if let Some(task) = s.open_task() {
        return task.folder.as_deref().and_then(|f| crate::pane_view::folder_words(s, f).or_else(|| Some(crate::task_view::show_path(f, "", s.home.as_deref())))).unwrap_or_default();
    }
    if let Some(w) = s.where_it_works() {
        return w;
    }
    format!("{} \u{b7} {}", s.chip_project_name(), if s.new_thread.in_folder { "your folder" } else { "its own copy" })
}

fn place_words(s: &App) -> String {
    [Some(place_of(s)).filter(|p| !p.is_empty()), branch_of(s)].into_iter().flatten().collect::<Vec<_>>().join(" \u{b7} ")
}

fn keys_hint(s: &App) -> String {
    use crate::keymap::role_verb as v;
    let r = s.send_keys();
    format!("\u{21a9} {} \u{b7} \u{2325}\u{21a9} {} \u{b7} \u{21e7}\u{2318}\u{21a9} {}", v(r[0]), v(r[1]), v(neko_protocol::SendMode::Interrupt))
}

fn idle_hint(s: &App) -> String {
    if s.open_is_running() { keys_hint(s) } else { "Return sends \u{b7} \u{21e7}Return starts a new line".to_owned() }
}

// ---- the footer and the `+` ---------------------------------------------------------------------------------------------------

/// The `+` of the pill: attach, and where the thread works and what it may do (the settings that left the box).
pub fn plus_menu(s: &App, t: &Theme, layer: &mut Vec<El>) -> El {
    let open = s.composer.chip_open == Some(Chip::Access);
    let trigger = row().key("reply-attach").role("button").label("Attach files, and settings").help("Attach files or pictures, and what the agent may do (\u{2318}U)").expanded(open).focusable(true).size(36.0, 36.0).center().radius(18.0);
    let trigger = paint_state(trigger, if open { &t.mat.outline } else { &t.mat.ghost }, states(None, false, false)).child(glyph(&crate::ui::icons::PLUS, t.control.icon, t.ink_muted()));
    let mut attach = DropdownMenuItem::new("Attach files or pictures").key("plus-attach").on_select(|s: &mut App| s.attach_pick());
    attach.checked = None;
    let mut parts = vec![Part::Row(attach), Part::Rule];
    let place = place_words(s);
    if !place.is_empty() {
        parts.push(Part::Note(place));
        parts.push(Part::Rule);
    }
    parts.extend(access_section(s));
    menu_parts(t, layer, "chip-access-menu", "Add or change", trigger, open, 360.0, parts)
}

/// The footer's chips for the look, after the `+` (the pill's `+` is [`plus_menu`]; its context and send mode are not in the box).
pub fn tools(s: &App, t: &Theme, layer: &mut Vec<El>) -> Vec<El> {
    let Some(v) = values(s) else { return Vec::new() };
    match look() {
        Look::Pill | Look::PillDrawer | Look::Tab => vec![summary_chip(s, t, layer, &v, false, t.control.sm, true)],
        Look::Drawer => {
            // One element that takes the room: the mode at the left, the model at the right of it.
            let mut line = row().key("drawer-footer").grow(1000.0).shrink().min_w(0.0).center_y().children(mode_chip_words(s, t, layer));
            line = line.child(row().grow(1.0)).child(summary_chip(s, t, layer, &v, true, t.control.sm, true));
            vec![line]
        }
        Look::Glass => vec![summary_chip(s, t, layer, &v, false, 28.0, false)],
        Look::Today => Vec::new(),
    }
}

/// The glass box has a paperclip at the left, the others a `+`.
pub fn attach_button(t: &Theme) -> El {
    if look() != Look::Glass {
        return crate::attach_view::plus(t);
    }
    let press: crate::ui::agent::PressTx<App> = Rc::new(|s: &mut App, _: &mut rune::Tx| s.attach_pick());
    crate::ui::agent::icon_button(t, "reply-attach", "Attach files or pictures (\u{2318}U)", &crate::ui::icons::PAPERCLIP, None, false, Some(press))
}

/// How many lines the empty box holds (New thread).
pub fn rows() -> (usize, usize) {
    match look() {
        Look::Pill => (1, 8),
        Look::PillDrawer => (1, max_rows()),
        Look::Glass => (2, 10),
        Look::Tab | Look::Drawer => (3, 12),
        Look::Today => (4, 12),
    }
}

// ---- the box ------------------------------------------------------------------------------------------------------------------

/// The box: PromptInput's well, restyled in place (the copy of rune-ui's component is not edited). `attached` is whether something is
/// joined to its top edge (a tab, a drawer): its top corners are square then.
pub fn style_well(well: El, t: &Theme, attached: bool) -> El {
    let ink = t.ink();
    let r = t.radius.xl;
    let corners = if attached { [0.0, 0.0, r, r] } else { [r; 4] };
    match look() {
        Look::Tab | Look::Drawer => well.corners(corners).round_as(t),
        Look::Glass => {
            let w = paint(well, &t.mat.floating.base).radius(t.radius.lg).round_as(t).pt(14.0).pb(8.0).px(16.0).gap(4.0).border(1.0, ink.alpha(0.10));
            w.box_shadow(Shadow { y: 1.0, blur: 2.0, color: ink.alpha(0.05), ..Shadow::default() })
        }
        Look::Pill | Look::PillDrawer | Look::Today => well,
    }
}

type Access = Rc<dyn for<'b> Fn(&'b mut App) -> &'b mut TextEdit>;

/// What the pill is made of.
pub struct PillArgs<'a> {
    pub key: &'a str,
    pub edit: &'a TextEdit,
    pub access: Access,
    pub placeholder: String,
    pub phase: Phase,
    pub rows: (usize, usize),
    pub on_submit: Rc<dyn Fn(&mut App)>,
    pub on_stop: Option<Rc<dyn Fn(&mut App)>>,
    pub spellcheck: bool,
    pub attachments: Vec<El>,
    pub lead: El,
    pub tools: Vec<El>,
    /// Something is joined to the top edge (the drawer): the top corners are square.
    pub attached: bool,
    /// About how many characters fit on a line, to know when the words wrap.
    pub per_line: usize,
}

/// The pill: one row, at least 48 high, half-round; the text grows it into a rounded box when it wraps. `+`, the words, the model chip
/// and the round send, in one line.
pub fn pill_box(t: &Theme, a: PillArgs<'_>) -> El {
    let disabled = a.phase == Phase::Disabled;
    let streaming = a.phase == Phase::Streaming;
    let has_words = !a.edit.text.trim().is_empty();
    let ready = a.phase == Phase::Ready;
    let send = a.on_submit.clone();
    let on_enter = a.on_submit.clone();
    let on_escape = a.on_stop.clone();
    let words_in = a.access.clone();
    let access = a.access.clone();
    let mut input = rune::text_input(a.edit, t.ty.md)
        .key(format!("{}-input", a.key))
        .w_full()
        .color(t.ink())
        .placeholder(a.placeholder.clone(), t.ink_faint())
        .caret(t.ink(), t.c.accent.fg.alpha(0.28))
        .label("Message")
        .spellcheck(a.spellcheck)
        .pill_colors(t.c.selected, Some(t.ink()))
        .on_submit(move |s: &mut App, _: &mut rune::Tx| {
            if ready && !words_in(s).text.trim().is_empty() {
                on_enter(s);
            }
        })
        .on_input_key(move |s: &mut App, k: &rune::KeyEvent, _: &mut rune::Tx| {
            if k.key == rune::Key::Escape && streaming && let Some(f) = &on_escape {
                f(s);
                return true;
            }
            false
        });
    if disabled {
        input = input.disabled(true).read_only(true).focusable(false);
    } else {
        input = input.on_edit(rune::edit_access(move |s: &mut App| access(s)));
    }
    let field = rune::auto_grow(input, a.rows.0, a.rows.1);
    // Send: round ink with words; Stop while the agent works and the box is empty.
    let h = t.control.sm + 4.0;
    let key = format!("{}-submit", a.key);
    let live = if streaming { a.on_stop.is_some() } else { ready && has_words };
    let face = row().key(key.clone()).role("button").label(if streaming { "Stop" } else { "Send" }).help(if streaming { "Stop (Escape)" } else { "Send (Return)" }).focusable(live).size(h, h).center().radius(h / 2.0);
    let (material, arrow) = if live { (&t.mat.ink, t.c.primary.fg) } else { (&t.mat.raised, t.ink_faint()) };
    let mut face = paint_state(face, material, states(None, false, false)).child(glyph(if streaming { &crate::ui::icons::STOP } else { &crate::ui::icons::ARROW_UP }, t.control.icon, arrow));
    if !live {
        face = face.disabled(true);
    }
    let press: Option<Rc<dyn Fn(&mut App)>> = if streaming { a.on_stop.clone() } else if live { Some(send) } else { None };
    if let Some(f) = press.clone() {
        face = face.on_press(move |s: &mut App| f(s));
    }
    let slop = t.control.slop(h);
    let send_button = hit_area(&key, face, slop, slop, press);
    // One line: a round bar with everything in it. Wrapped or several lines: the box keeps its radius and the controls drop to a footer
    // row under the text (the text then has the whole width, and the controls stay where the eye knows them).
    let text = &a.edit.text;
    let per_line = a.per_line.max(10);
    let multi = text.contains('\n') || text.chars().count() > per_line;
    let est: usize = text.split('\n').map(|l| l.chars().count().max(1).div_ceil(per_line)).sum();
    // Past its most the text scrolls inside, fading under the top edge.
    let overflow = est > a.rows.1;
    let r = 24.0;
    let corners = if a.attached { [0.0, 0.0, r, r] } else { [r; 4] };
    let mut well = col().key(a.key.to_owned()).role("group").label("Message composer").w_full().corners(corners).round_as(t);
    well = field_paint(t, well);
    if !disabled && let Some((w, o, c)) = recipes::field(t).root.live().focus_ring {
        well = well.focus_within_ring(w, o, c);
    }
    if !a.attachments.is_empty() {
        well = well.child(row().key(format!("{}-attachments", a.key)).w_full().gap(t.space.at(2.0)).flex_wrap().px(t.space.at(3.0)).pt(t.space.at(2.5)).children(a.attachments));
    }
    if multi {
        let mut text_box = col().key(format!("{}-text", a.key)).w_full().px(t.space.at(4.5)).pt(t.space.at(3.5)).pb(t.space.at(1.0)).child(field);
        if overflow {
            text_box = text_box.clip_fade(0.0, 20.0, 0.0, 0.0);
        }
        let footer = row().key(format!("{}-bar", a.key)).w_full().pl(t.space.at(1.5)).pr(t.space.at(2.0)).pb(6.0).pt(2.0).gap(t.space.at(2.0)).center_y().child(a.lead).child(row().grow(1.0)).children(a.tools).child(send_button);
        well.child(text_box).child(footer)
    } else {
        let bar = row().key(format!("{}-bar", a.key)).w_full().min_h(48.0).pl(t.space.at(1.5)).pr(t.space.at(2.0)).gap(t.space.at(2.0)).items_end().pb(6.0).pt(6.0).child(a.lead).child(col().grow(1.0).shrink().min_w(0.0).justify_center().min_h(36.0).child(field)).children(a.tools).child(send_button);
        well.child(bar)
    }
}

// ---- what is joined to the box ------------------------------------------------------------------------------------------------

/// The tab docked on the box's top edge: where the thread works at the left, the context at the right.
fn tab(t: &Theme, left: Vec<El>, right: Vec<El>, h: f32) -> El {
    let r = t.radius.xl;
    let e = row().key("composer-tab").w_full().h(h).px(t.space.at(3.0)).gap(t.space.at(2.0)).center_y().corners([r, r, 0.0, 0.0]).round_as(t);
    field_paint(t, e).children(left).child(row().grow(1.0).shrink().min_w(0.0)).children(right)
}

/// The drawer's request: a plain permission request (not a plan or a question), the one to answer in the band.
fn drawer_request(s: &App) -> Option<neko_protocol::Permission> {
    let id = s.pending_request()?;
    let p = s.book()?.permissions.get(&id)?.clone();
    (p.person.is_none() && p.draft.is_none()).then_some(p)
}

/// Whether the drawer answers the open thread's request (so the card above the composer is not drawn).
pub fn drawer_has_request(s: &App) -> bool {
    has_drawer() && drawer_request(s).is_some()
}

fn text_action(t: &Theme, key: &str, words: &str, ink: rune::Color, press: impl Fn(&mut App) + 'static) -> El {
    row().key(key.to_owned()).role("button").label(words.to_owned()).focusable(true).h(28.0).px(t.space.at(2.0)).center_y().radius(t.radius.md).round_as(t).hover(t.c.hover).child(text(words.to_owned()).font(t.ty.sm).color(ink).a11y_hidden()).on_press(press)
}

/// The drawer: the agent's live state on top of the box, and what is queued as rows in it. None when nothing is going on.
fn drawer_band(s: &App, t: &Theme) -> Option<El> {
    let task = s.open_task().filter(|t| t.is_thread())?;
    let running = s.open_is_running();
    let queued: Vec<&neko_protocol::Queued> = s.book().map(|b| b.queued.iter().collect()).unwrap_or_default();
    let request = drawer_request(s);
    if !running && request.is_none() && queued.is_empty() {
        return None;
    }
    let r = t.radius.xl;
    let mut band = col().key("composer-drawer").w_full().role("group").label("What the agent is doing").corners([r, r, 0.0, 0.0]).round_as(t);
    band = field_paint(t, band);
    let line = |key: &str| row().key(key.to_owned()).w_full().min_h(40.0).px(t.space.at(4.0)).gap(t.space.at(2.5)).center_y();
    if let Some(p) = &request {
        let id = p.id.clone();
        let id2 = p.id.clone();
        let what = format!("{}: {}", p.title, p.detail.lines().next().unwrap_or(""));
        band = band.child(
            line("drawer-waiting")
                .child(el().size(8.0, 8.0).radius(4.0).fill(t.c.warning.fg))
                .child(text("Waiting for you").font(t.ty.sm).color(t.c.warning.fg).a11y_hidden())
                .child(text(what).font(t.ty.sm).color(t.ink_muted()).truncate().grow(1.0).shrink().min_w(0.0).a11y_hidden())
                .child(text_action(t, "drawer-allow", "Allow", t.ink(), move |s: &mut App| s.decide(&id, neko_protocol::Decision::AllowOnce)))
                .child(text_action(t, "drawer-deny", "Deny", t.c.danger.fg, move |s: &mut App| s.decide(&id2, neko_protocol::Decision::Deny))),
        );
        // The reason, under it in the second ink: the full explanation without a click (the card above the box stays for plans and questions).
        if look() == Look::PillDrawer && !p.why.is_empty() {
            band = band.child(text(p.why.clone()).key("drawer-why").font(t.ty.xs).color(t.ink_muted()).wrap().min_w(0.0).pl(t.space.at(9.5)).pr(t.space.at(4.0)).pb(t.space.at(2.0)));
        }
    } else if running {
        let (step, n) = s
            .book()
            .map(|b| {
                let tools: Vec<(&str, &str)> = b.parts.iter().filter_map(|p| if let neko_protocol::PartBody::Tool { name, summary, .. } = &p.body { Some((name.as_str(), summary.as_str())) } else { None }).collect();
                (tools.last().map(|(n, s)| format!("{n} {s}").trim().to_owned()), tools.len())
            })
            .unwrap_or_default();
        let who = crate::composer::agent_name(s);
        let mut said = format!("Working \u{b7} {}", step.unwrap_or_else(|| format!("{who} is thinking")));
        if n > 0 {
            said = format!("{said} \u{b7} step {n}");
        }
        band = band.child(
            line("drawer-working")
                .child(crate::status_mark::glyph(t, crate::status_mark::Mark::Working, t.control.icon - 2.0, crate::sidebar::panel_bg(t)))
                .child(text(said).font(t.ty.sm).color(t.ink_muted()).truncate().grow(1.0).shrink().min_w(0.0).a11y_hidden())
                .child(text_action(t, "drawer-stop", "Stop", t.c.danger.fg, |s: &mut App| s.ask_stop())),
        );
    }
    let _ = task;
    let n = queued.len();
    for (i, q) in queued.into_iter().enumerate() {
        band = band.child(divider(t)).child(crate::composer::waiting_row(t, q, i, i + 1 < n));
    }
    Some(band)
}

/// The box with what is joined to it: the tab, or the drawer. Returns the context ring back when the box did not take it.
pub fn compose(s: &App, t: &Theme, well: El, ring: Option<El>) -> (El, Option<El>) {
    match look() {
        Look::Tab => {
            let mut left = Vec::new();
            if let Some(b) = branch_of(s) {
                left.push(glyph(&crate::icons::BRANCH, t.control.icon_sm, t.ink_faint()));
                left.push(muted(t, "composer-tab-branch", b).shrink());
            }
            let place = place_of(s);
            if !place.is_empty() {
                left.push(muted(t, "composer-tab-place", place).shrink());
            }
            (col().key("composer-stack").w_full().child(tab(t, left, ring.into_iter().collect(), 34.0)).child(divider(t)).child(well), None)
        }
        Look::Drawer | Look::PillDrawer => match drawer_band(s, t) {
            Some(band) => (col().key("composer-stack").w_full().child(band).child(divider(t)).child(well), ring),
            None => (well, ring),
        },
        _ => (well, ring),
    }
}

/// Whether something is joined to the box's top edge.
pub fn attached(s: &App) -> bool {
    match look() {
        Look::Tab => s.open_task().is_some(),
        Look::Drawer | Look::PillDrawer => {
            let running = s.open_is_running();
            running || drawer_request(s).is_some() || s.book().is_some_and(|b| !b.queued.is_empty())
        }
        _ => false,
    }
}

/// Whether the old cards above the composer (queued messages, the activity bar) give way to the drawer.
pub fn drawer_replaces_cards() -> bool {
    has_drawer()
}

/// Under the box of an open thread.
pub fn thread_strip(s: &App, t: &Theme, layer: &mut Vec<El>, ring: Option<El>) -> Option<El> {
    let v = values(s)?;
    let strip = || row().key("composer-strip").w_full().px(t.space.at(3.0)).pt(t.space.at(1.5)).gap(t.space.at(2.0)).center_y().min_h(28.0);
    match look() {
        Look::Tab => Some(strip().child(access_words_button(s, t, layer, &v, 24.0)).child(row().grow(1.0)).child(muted(t, "composer-strip-keys", idle_hint(s)).shrink())),
        Look::Drawer => Some(strip().child(muted(t, "composer-strip-place", place_words(s)).grow(1.0).shrink()).children(ring)),
        Look::Glass => {
            let mut r = strip().child(glyph(&crate::ui::icons::FOLDER, t.control.icon_sm, t.ink_faint())).child(muted(t, "composer-strip-place", place_of(s)).grow(1.0).shrink());
            if let Some(b) = branch_of(s) {
                r = r.child(glyph(&crate::icons::BRANCH, t.control.icon_sm, t.ink_faint())).child(muted(t, "composer-strip-branch", b).shrink());
            }
            Some(r.child(access_words_button(s, t, layer, &v, 24.0)).children(ring))
        }
        Look::Pill | Look::PillDrawer | Look::Today => None,
    }
}

// ---- New thread's page --------------------------------------------------------------------------------------------------------

fn headline(s: &App, t: &Theme, centred: bool) -> El {
    let words = crate::new_thread_view::headline(s).replace("work on", "build");
    let h = text(words).key("new-thread-headline").role("heading").level(1).font(rune_ui_style::weight(t.ty.xl, t.ty.semibold)).color(t.ink()).wrap().min_w(0.0);
    if centred { h.align(rune::Align::Center) } else { h }
}

/// The cats as small suggestions under the pill: "Ask miso". Pressing one sends the thread to its clowder.
fn cat_chips(s: &App, t: &Theme) -> Option<El> {
    let cats: Vec<&neko_protocol::Cat> = s.cats.iter().filter(|c| c.is_active()).take(4).collect();
    if cats.is_empty() {
        return None;
    }
    let mut r = row().key("new-thread-cats").w_full().gap(t.space.at(2.0)).center_y().flex_wrap().justify_center();
    for c in cats {
        let id = c.id.clone();
        r = r.child(
            crate::ui::agent::chip(t, format!("new-thread-ask-{}", c.id), None)
                .role("button")
                .label(format!("Ask {}", c.name))
                .focusable(true)
                .child(crate::faces::portrait(t, &format!("new-thread-ask-{}-face", c.id), &c.face, 16.0))
                .child(text(format!("Ask {}", c.name)).font(t.ty.sm).color(t.ink()).a11y_hidden())
                .on_press(move |s: &mut App| s.new_thread.crew = Some(id.clone())),
        );
    }
    Some(r)
}

/// "Start with": a few things to begin from (Drawer). Pressing one puts it in the box.
fn start_with(t: &Theme) -> El {
    let mut c = col().key("new-thread-start").w_full().gap(1.0).child(muted(t, "new-thread-start-title", "Start with".to_owned()).px(t.space.at(3.0)).pb(t.space.at(1.0)));
    for (i, w) in ["Find out why the nightly build is slow", "Check every page for broken links", "Draft the release notes for 0.2"].into_iter().enumerate() {
        c = c.child(
            row().key(format!("new-thread-start-{i}")).role("button").label(w.to_owned()).focusable(true).w_full().h(34.0).px(t.space.at(3.0)).center_y().radius(t.radius.md).round_as(t).hover(t.c.hover).child(text(w).font(t.ty.sm).color(t.ink()).truncate().min_w(0.0).a11y_hidden()).on_press(move |s: &mut App| s.draft = TextEdit::new(w)),
        );
    }
    c
}

/// The soft warm glow behind the pill: the identity colour, faint, fading out.
fn glow(t: &Theme) -> El {
    let c = t.c.accent.fg;
    el().key("new-thread-glow").absolute(-140.0, -150.0).size(920.0, 440.0).a11y_hidden().radial_gradient([0.5, 0.5], [460.0, 220.0], [(0.0, c.alpha(0.13)), (0.55, c.alpha(0.05)), (1.0, c.alpha(0.0))])
}

/// The page's content for the look: the headline, the box and what goes with it. `boxed` is the composer built for New thread,
/// `pieces` the project, place and branch pickers, `line` the one line of words when there are no pickers.
pub fn new_page(s: &App, t: &Theme, layer: &mut Vec<El>, band: Option<El>, boxed: El, pieces: Vec<El>, line: Option<El>) -> Vec<El> {
    let v = values(s);
    let stack = |kids: Vec<El>| col().w_full().gap(t.space.at(1.5)).children(band).children(kids);
    match look() {
        Look::Pill | Look::PillDrawer => {
            let centre = col().key("new-thread-pill").w_full().child(glow(t)).child(boxed);
            let mut kids = vec![centre];
            // Pill and drawer: the context line under the pill, on a new thread only (in a thread it is in the `+` menu).
            if look() == Look::PillDrawer {
                let mut context = row().key("composer-strip").w_full().px(t.space.at(3.0)).gap(t.space.at(0.5)).center_y().min_h(28.0).justify_center();
                let n = pieces.len();
                for (i, p) in pieces.into_iter().enumerate() {
                    context = context.child(p);
                    if i + 1 < n {
                        context = context.child(text("\u{b7}").font(t.ty.xs).color(t.ink_faint()).a11y_hidden());
                    }
                }
                kids.push(context.children(line));
            }
            let mut out = vec![headline(s, t, true), stack(kids)];
            out.extend(cat_chips(s, t));
            out
        }
        Look::Tab => {
            let (r, _) = (t.radius.xl, 0);
            let left = pieces;
            let tab_row = row().key("composer-tab").w_full().h(44.0).px(t.space.at(2.0)).gap(t.space.at(1.0)).center_y().flex_wrap().corners([r, r, 0.0, 0.0]).round_as(t);
            let tab_row = field_paint(t, tab_row).children(left).children(line);
            let mut kids = vec![col().key("composer-stack").w_full().child(tab_row).child(divider(t)).child(boxed)];
            if let Some(v) = &v {
                kids.push(row().key("composer-strip").w_full().px(t.space.at(3.0)).pt(t.space.at(1.5)).center_y().min_h(28.0).child(access_words_button(s, t, layer, v, 24.0)).child(row().grow(1.0)).child(muted(t, "composer-strip-keys", idle_hint(s)).shrink()));
            }
            vec![headline(s, t, false), stack(kids)]
        }
        Look::Drawer => {
            let mut context = row().key("composer-strip").w_full().px(t.space.at(3.0)).gap(t.space.at(0.5)).center_y().min_h(28.0);
            let n = pieces.len();
            for (i, p) in pieces.into_iter().enumerate() {
                context = context.child(p);
                if i + 1 < n {
                    context = context.child(text("\u{b7}").font(t.ty.xs).color(t.ink_faint()).a11y_hidden());
                }
            }
            context = context.children(line);
            vec![headline(s, t, true), stack(vec![boxed, context]), start_with(t)]
        }
        Look::Glass => {
            let mut strip = row().key("composer-strip").w_full().px(t.space.at(3.0)).gap(t.space.at(0.5)).center_y().min_h(28.0);
            let n = pieces.len();
            for (i, p) in pieces.into_iter().enumerate() {
                strip = strip.child(p);
                if i + 1 < n {
                    strip = strip.child(text("\u{b7}").font(t.ty.xs).color(t.ink_faint()).a11y_hidden());
                }
            }
            strip = strip.children(line).child(row().grow(1.0));
            if let Some(v) = &v {
                strip = strip.child(access_words_button(s, t, layer, v, 24.0));
            }
            let alone = muted(t, "new-thread-alone", "or start without a project".to_owned()).align(rune::Align::Center).w_full().mt(t.space.at(-2.0));
            vec![headline(s, t, true), alone, stack(vec![boxed, strip])]
        }
        Look::Today => vec![boxed],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chip_says_values_not_field_names() {
        let v = Values { runtime: "claude".into(), model: "Opus 5.5".into(), effort: Some("High"), access: PermissionMode::Full, access_chosen: true };
        assert_eq!(v.line(false), "Opus 5.5 \u{b7} High");
        assert_eq!(v.line(true), "Opus 5.5 \u{b7} High \u{b7} Full access");
        let w = Values { effort: None, access_chosen: false, ..v };
        assert_eq!(w.line(true), "Opus 5.5");
    }
}
