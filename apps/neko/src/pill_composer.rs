//! The composer: a round bar that grows into a box, with a tray tucked behind its bottom edge (where the thread works, the workflow and
//! the access) and the agent's live state as a drawer tucked behind its top edge (docs/knowledge/composer.md). New thread draws it under
//! a centred headline, with the cats as "Ask" chips. Lives under `chips` to reach its menus.

use std::cell::Cell;
use std::rc::Rc;

use rune::{Align, Side, Spring, SpringPair, TextEdit, Transition, Vec2, col, el, row, text};
use rune_ui_style::{Radius, tabular};

use super::*;
use crate::ui::base::{hit_area, paint, recipes};
use crate::ui::prompt_input::Phase;

/// The most lines the pill grows to before it scrolls: 40% of the window's height (22 pt a line, the box's own padding taken off).
pub fn max_rows() -> usize {
    let h = crate::sidebar_lab::HEIGHT.with(Cell::get);
    (((h * 0.4) - 90.0) / 22.0).floor().clamp(3.0, 12.0) as usize
}

/// The words the chip shows: values, never field names.
pub struct Values {
    pub runtime: String,
    pub model: String,
    pub effort: Option<&'static str>,
}

pub fn values(s: &App) -> Option<Values> {
    let subject = s.subject()?;
    let own_default = subject.cat.filter(|_| subject.own).and_then(|c| c.model.clone());
    let model = match (&subject.choices.model, own_default) {
        (Some(m), _) => s.model_name(m),
        (None, Some(m)) => s.model_name(&m),
        _ => "Default".to_owned(),
    };
    Some(Values { runtime: s.chip_runtime(), model, effort: subject.choices.effort.map(effort_words) })
}

impl Values {
    /// The chip's words in order, each with whether it is the first ink: "Opus", "High".
    fn summary(&self) -> Vec<(String, bool)> {
        let mut v = vec![(self.model.clone(), true)];
        if let Some(e) = self.effort {
            v.push((e.to_owned(), false));
        }
        v
    }

    /// The chip's words as one line, for a label and for tests ("Sonnet · High").
    pub fn line(&self) -> String {
        self.summary().into_iter().map(|(w, _)| w).collect::<Vec<_>>().join(" \u{b7} ")
    }
}

// ---- small pieces -------------------------------------------------------------------------------------------------------------

/// A footer chip: quiet words that open a menu, as T3's composer has them. Ghost at rest, the outline while its menu is open.
fn chip_face(t: &Theme, key: &str, label: String, help: String, open: bool) -> El {
    let h = 28.0;
    let f = row().key(key.to_owned()).role("button").label(label).help(help).expanded(open).focusable(true).h(h).pl(t.space.at(2.0)).pr(t.space.at(1.5)).gap(t.space.at(1.0)).center_y().radius(Radius::fit(t.radius.md, h)).round_as(t);
    let mat = if open { &t.mat.outline } else { &t.mat.ghost };
    paint_state(f, mat, states(None, false, false))
}

fn chip_words(t: &Theme, words: String, open: bool) -> El {
    text(words).font(t.ty.sm).color(if open { t.ink() } else { t.ink_muted() }).truncate().min_w(0.0).a11y_hidden()
}

fn mark(t: &Theme, key: &str, runtime: &str) -> El {
    row().key(format!("{key}-mark")).size(t.control.icon_sm, t.control.icon_sm).center().child(crate::provider_mark::mark(t, runtime, t.control.icon_sm))
}

fn chevron(t: &Theme) -> El {
    glyph(&crate::ui::icons::CHEVRON_DOWN, t.control.icon_sm, t.ink_faint())
}

/// The material of the box (House's field), for the pieces that join it.
fn field_paint(t: &Theme, e: El) -> El {
    paint_state(e, &t.mat.raised, states(None, false, false))
}

/// A hairline between the pieces that join the box.
fn divider(t: &Theme) -> El {
    el().w_full().h(1.0).fill(t.ink().alpha(0.07))
}

// ---- the chips and their menus ------------------------------------------------------------------------------------------------

/// "✳ Sonnet": the provider's mark and the model. Its menu has the provider (or account, with more than one) and the model, one line a
/// row; ⌘⇧M opens it.
fn model_chip(s: &App, t: &Theme, layer: &mut Vec<El>, v: &Values) -> El {
    let open = matches!(s.composer.chip_open, Some(Chip::Model | Chip::Account));
    let mut label = format!("Model: {}", v.model);
    if let Some(sub) = s.subject().filter(|_| s.accounts_many()) {
        label = format!("{label}, account {}", s.account_name(&s.chip_account(&sub).0));
    }
    let f = chip_face(t, "chip-model", label, "The model for the next message (\u{2318}\u{21e7}M)".to_owned(), open).child(mark(t, "chip-model", &v.runtime)).child(chip_words(t, v.model.clone(), open)).child(chevron(t));
    let mut parts = Vec::new();
    if s.accounts_many() {
        parts.extend(account_section(s, t));
        parts.push(Part::Rule);
    }
    parts.extend(model_section(s));
    menu_parts(t, layer, "chip-model-menu", "Model", f, open, 240.0, parts)
}

/// "High": how hard the model thinks. ⌘⇧E opens it.
fn effort_chip(s: &App, t: &Theme, layer: &mut Vec<El>, v: &Values) -> El {
    let open = s.composer.chip_open == Some(Chip::Effort);
    let words = v.effort.unwrap_or("Auto").to_owned();
    let f = chip_face(t, "chip-effort", format!("Effort: {words}"), "How hard the model thinks (\u{2318}\u{21e7}E)".to_owned(), open)
        .child(glyph(&crate::ui::icons::SPARKLE, t.control.icon_sm, t.ink_faint()))
        .child(chip_words(t, words, open))
        .child(chevron(t));
    menu_parts(t, layer, "chip-effort-menu", "Effort", f, open, 200.0, effort_section(s))
}

/// An access mode in a chip's few words.
pub fn access_short(m: PermissionMode) -> &'static str {
    match m {
        PermissionMode::Ask => "Ask first",
        PermissionMode::Follow => "Own rules",
        PermissionMode::Full => "Full access",
    }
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
    let mut parts = vec![Part::Row(row_of("chip-effort-default", "Auto", current.is_none(), Rc::new(|s: &mut App| s.choose(|c| c.effort = None))).hint("Claude Code's choice"))];
    for e in [Effort::Low, Effort::Medium, Effort::High] {
        parts.push(Part::Row(row_of(&format!("chip-effort-{}", e.flag()), effort_words(e), current == Some(e), Rc::new(move |s: &mut App| s.choose(|c| c.effort = Some(e)))).hint(effort_line(e))));
    }
    parts
}

/// The Claude account (or provider) the thread's next message runs on; on a thread that has started, the next message goes on there
/// from a summary.
fn account_section(s: &App, t: &Theme) -> Vec<Part> {
    let Some(sub) = s.subject() else { return Vec::new() };
    let (id, _) = s.chip_account(&sub);
    let providers = s.providers_offered();
    let mut parts = vec![Part::Note(if providers { "Provider" } else { "Account" }.to_owned())];
    for a in s.accounts.list.iter().filter(|a| s.account_offered(a)) {
        let pick = a.id.clone();
        let name = s.account_name(&a.id);
        // An account reads "Default account", never a bare "Default" beside the Model menu's own Default.
        let name = if providers { name } else { format!("{name} account") };
        let mut r = row_of(&format!("chip-account-{}", a.id), &name, a.id == id, Rc::new(move |s: &mut App| s.choose_account(&pick)));
        r = if providers { r.image(crate::provider_mark::mark(t, &a.runtime, t.control.icon_sm)).hint(provider_line(&a.runtime)) } else { r.icon(&crate::ui::icons::USER) };
        if a.signed_in == Some(false) {
            r = r.trailing("Not signed in");
        }
        parts.push(Part::Row(r));
    }
    if s.account_started() {
        parts.push(Part::Note("Goes on from a summary of the thread".to_owned()));
    }
    parts
}

// ---- the tray -----------------------------------------------------------------------------------------------------------------

/// How much of the tray shows under the pill: it is pinned out of flow to the wrapper's bottom edge, `TRAY_H` tall, under the pill
/// (`compose`), so the pill covers its top and `TRAY_SHOW` points stay in sight.
const TRAY_SHOW: f32 = 34.0;
const TRAY_H: f32 = 58.0;

/// The dot that says an access mode: Ask in the House teal, Follow in quiet ink, Full in the warning colour.
fn mode_dot(t: &Theme, m: PermissionMode) -> El {
    let c = match m {
        PermissionMode::Full => t.c.warning.fg,
        PermissionMode::Ask => t.c.accent.fg,
        PermissionMode::Follow => t.ink_muted(),
    };
    el().size(7.0, 7.0).radius(3.5).fill(c).a11y_hidden()
}

fn small_chevron(t: &Theme) -> El {
    glyph(&crate::ui::icons::CHEVRON_DOWN, 12.0, t.ink_faint())
}

/// A tray chip: quiet words that open a menu; a wash while hovered or open (the words go to full ink with it).
fn tray_face(t: &Theme, key: &str, label: String, help: String, open: bool) -> El {
    let f = row().key(key.to_owned()).role("button").label(label).help(help).expanded(open).focusable(true).h(26.0).px(8.0).gap(6.0).center_y().radius(8.0).round_as(t).hover_group();
    if open { f.fill(t.c.hover) } else { f.hover(t.c.hover) }
}

fn tray_words(t: &Theme, words: impl Into<String>, open: bool, own: Option<rune::Color>) -> El {
    let base = own.unwrap_or(if open { t.ink() } else { t.ink_muted() });
    text(words.into()).font(t.ty.sm).color(base).group_color(own.unwrap_or(t.ink())).truncate().min_w(0.0).a11y_hidden()
}

/// A floating menu above its chip: `surface` mounted on `layer`, opening upward, its `align` edge on the chip's, closed by a press
/// outside, Escape or Tab, with focus going back to the chip (`ui::popup::mount` opens downward, from the trigger's left edge).
fn float_up(t: &Theme, layer: &mut Vec<El>, surface: El, key: &str, anchor: &str, align: Align, close: crate::ui::base::Press<App>) {
    let outside = close.clone();
    let tab = close.clone();
    let modal = surface
        .on_key(move |s: &mut App, k: &rune::KeyEvent, _: &mut rune::Tx| {
            if k.key == rune::Key::Tab {
                tab(s);
                return true;
            }
            false
        })
        .focus_return(anchor.to_owned())
        .modal(true, move |s: &mut App| close(s));
    layer.push(rune_kit::scrim(format!("{key}-scrim"), move |s: &mut App| outside(s)));
    let from = Vec2 { x: if align == Align::End { 1.0 } else { 0.0 }, y: 1.0 };
    let motion = Transition::scale_anchor(0.97, from).springs(SpringPair::new(Spring::new(0.14, 0.0), Spring::new(0.09, 0.0)));
    let placed = modal.anchored_fit(anchor.to_owned(), Side::Top, align, t.space.at(1.0));
    layer.push(if t.reduced_motion { placed } else { placed.transition(motion) });
}

/// A tray chip and, while it is open, its menu above it.
#[allow(clippy::too_many_arguments)]
fn pop(s: &App, t: &Theme, layer: &mut Vec<El>, key: &str, name: &str, chip: Chip, align: Align, trigger: El, width: f32, body: Vec<El>) -> El {
    let open = s.composer.chip_open == Some(chip);
    let anchor = format!("{key}-trigger");
    let trigger = row().key(anchor.clone()).expanded(open).child(trigger.on_press(move |s: &mut App| {
        s.open_chip(chip);
    }));
    if open {
        let close: crate::ui::base::Press<App> = Rc::new(|s: &mut App| s.composer.chip_open = None);
        let list = col().key(format!("{key}-list")).role("menu").label(name.to_owned()).focus_group().w_full().children(body);
        let surface = col().key(format!("{key}-content")).label(name.to_owned()).w(width).padding(4.0).radius(12.0).round_as(t).child(list);
        float_up(t, layer, paint(surface, &t.mat.floating.base), key, &anchor, align, close);
    }
    trigger
}

fn head(t: &Theme, words: &str) -> El {
    row().px(8.0).pt(8.0).pb(4.0).child(text(words.to_owned()).font(t.ty.xs).color(t.ink_faint()).a11y_hidden())
}

fn rule(t: &Theme) -> El {
    el().h(1.0).mt(4.0).mb(4.0).mx(6.0).fill(t.c.line).a11y_hidden()
}

fn note(t: &Theme, words: &str) -> El {
    row().w_full().px(8.0).pt(4.0).pb(6.0).child(text(words.to_owned()).font(t.ty.xs).color(t.ink_faint()).wrap().min_w(0.0).grow(1.0).shrink().a11y_hidden())
}

/// One menu row: a check (its room kept when not chosen), a dot for an access, the name over its sentence, quiet words at the right.
struct MenuRow {
    key: String,
    name: String,
    sentence: String,
    trailing: Option<String>,
    dot: Option<PermissionMode>,
    on: bool,
    disabled: bool,
    pick: Pick,
}

fn menu_row(t: &Theme, r: MenuRow) -> El {
    let ink = if r.disabled { t.ink_faint() } else { t.ink() };
    let mut e = row().key(r.key).role("menuitemcheckbox").label(r.name.clone()).description(r.sentence.clone()).help(r.sentence.clone()).checked(r.on).min_h(30.0).px(8.0).py(5.0).gap(8.0).center_y().radius(8.0).round_as(t);
    e = e.child(row().size(14.0, 14.0).center().children(r.on.then(|| glyph(&crate::ui::icons::CHECK, 14.0, ink))));
    if let Some(m) = r.dot {
        e = e.child(mode_dot(t, m));
    }
    e = e.child(col().grow(1.0).shrink().min_w(0.0).gap(1.0).child(text(r.name).font(t.ty.sm).color(ink).a11y_hidden()).child(text(r.sentence).font(t.ty.xs).color(t.ink_faint()).wrap().min_w(0.0).a11y_hidden()));
    if let Some(w) = r.trailing {
        e = e.child(text(w).font(tabular(t.ty.xs)).color(t.ink_faint()).a11y_hidden());
    }
    if r.disabled {
        return e.disabled(true);
    }
    let pick = r.pick;
    e = e.focusable(true).focus_highlight(t.c.hover).focus_selected(r.on);
    if r.on {
        e = e.autofocus();
    }
    e.on_press(move |s: &mut App| {
        pick(s);
        s.composer.chip_open = None;
    })
}

/// "Build+review": how the thread's work is run, before its first run. ⌘⇧R opens it.
fn recipe_chip(s: &App, t: &Theme, layer: &mut Vec<El>) -> El {
    let open = s.composer.chip_open == Some(Chip::Recipe);
    let shown = s.recipe_shown();
    let f = tray_face(t, "chip-recipe", format!("Workflow: {}", shown.name()), "How the work is run (\u{2318}\u{21e7}R)".to_owned(), open)
        .child(glyph(&crate::ui::icons::ARROW_RIGHT, 14.0, t.ink_faint()))
        .child(tray_words(t, shown.short(), open, None))
        .child(small_chevron(t));
    let mut body = vec![head(t, "Workflow")];
    for r in neko_protocol::recipes::Recipe::ALL {
        body.push(menu_row(t, MenuRow { key: format!("chip-recipe-{}", r.key()), name: r.name().to_owned(), sentence: r.sentence().to_owned(), trailing: None, dot: None, on: shown == r, disabled: false, pick: Rc::new(move |s: &mut App| s.choose_recipe(r)) }));
    }
    body.push(note(t, "Chosen before the first message. A project\u{2019}s default is on its page."));
    pop(s, t, layer, "chip-recipe-menu", "Workflow", Chip::Recipe, Align::Start, f, 300.0, body)
}

/// "Ask first": what the agent may do without asking. ⌘⇧A opens it. A thread in a cat's clowder cannot be given more than its cat: the
/// wider rows are faint, with the reason, and the daemon refuses them too.
fn access_chip(s: &App, t: &Theme, layer: &mut Vec<El>) -> Option<El> {
    let sub = s.subject()?;
    let (mode, chosen) = s.access_in(&sub);
    let open = s.composer.chip_open == Some(Chip::Access);
    let own = (mode == PermissionMode::Full).then_some(t.c.warning.fg);
    let f = tray_face(t, "chip-access", format!("Access: {}", access_words(mode)), "What the agent may do without asking (\u{2318}\u{21e7}A)".to_owned(), open)
        .child(mode_dot(t, mode))
        .child(tray_words(t, access_short(mode), open, own))
        .child(small_chevron(t));
    let settings = s.settings_access();
    let limit = s.limit_of(&sub);
    // "As in Settings" says what then applies: Settings' mode, or, when the thread's cat has less, the cat's.
    let (applies, applies_long) = match &limit {
        Some((cap, who)) if cap.rank() < settings.rank() => (access_short(*cap), format!("{} ({who}\u{2019}s limit)", access_words(*cap))),
        _ => (access_short(settings), access_words(settings).to_owned()),
    };
    let mut body = vec![head(t, "Access")];
    body.push(menu_row(t, MenuRow { key: "chip-access-as-settings".to_owned(), name: "As in Settings".to_owned(), sentence: applies_long, trailing: Some(applies.to_owned()), dot: None, on: !chosen, disabled: false, pick: Rc::new(|s: &mut App| s.choose(|c| c.access = None)) }));
    body.push(rule(t));
    for m in [PermissionMode::Ask, PermissionMode::Follow, PermissionMode::Full] {
        let wider = limit.as_ref().filter(|(cap, _)| m.rank() > cap.rank());
        let mut r = MenuRow {
            key: format!("chip-access-{}", access_key(m)),
            name: access_words(m).to_owned(),
            sentence: access_line(m).to_owned(),
            trailing: None,
            dot: Some(m),
            on: chosen && mode == m && sub.choices.access == Some(m),
            disabled: false,
            pick: Rc::new(move |s: &mut App| s.choose(|c| c.access = Some(m))),
        };
        if let Some((cap, who)) = wider {
            r.disabled = true;
            r.sentence = format!("{who} has \u{201c}{}\u{201d}", access_words(*cap));
            r.trailing = Some(format!("{who}\u{2019}s limit"));
        }
        body.push(menu_row(t, r));
    }
    Some(pop(s, t, layer, "chip-access-menu", "Access", Chip::Access, Align::End, f, 340.0, body))
}

/// The words for where a thread in view works: its branch, else its folder's name; nothing when it has neither.
fn place_words(s: &App) -> Option<String> {
    let task = s.open_task()?;
    if let Some(b) = s.branch_of(task) {
        return Some(b);
    }
    let folder = task.folder.as_deref()?.trim_end_matches('/');
    folder.rsplit('/').next().filter(|n| !n.is_empty()).map(str::to_owned)
}

/// The tray tucked behind the pill's bottom edge: where the thread works at the left (in a thread its branch, on New thread the pickers,
/// given as `place`), the workflow before a first message, and the access at the right. None when there is no thread to choose for.
pub fn tray(s: &App, t: &Theme, layer: &mut Vec<El>, place: Option<El>) -> Option<El> {
    s.subject()?;
    // The padding above is what the pill covers (24); the chips are centred in the 34 that show.
    let mut tray = row().key("composer-tray").pin(Some(8.0), None, Some(8.0), Some(0.0)).h(TRAY_H).pt(TRAY_H - TRAY_SHOW).pl(12.0).pr(6.0).gap(6.0).center_y().corners([0.0, 0.0, 18.0, 18.0]).round_as(t).fill(t.ink().alpha(0.045));
    if let Some(p) = place {
        tray = tray.child(p);
    }
    if s.recipe_chip_shown() {
        tray = tray.child(recipe_chip(s, t, layer));
    }
    tray = tray.child(row().grow(1.0));
    tray = tray.children(access_chip(s, t, layer));
    Some(tray)
}

/// In a thread: the branch glyph and the branch (or the folder's name), truncating.
fn thread_place(s: &App, t: &Theme) -> Option<El> {
    let words = place_words(s)?;
    Some(row().key("composer-place").gap(6.0).center_y().min_w(0.0).shrink().child(glyph(&crate::icons::BRANCH, 14.0, t.ink_faint())).child(text(words.clone()).key("composer-place-words").label(format!("Works in {words}")).font(t.ty.sm).color(t.ink_muted()).truncate().min_w(0.0).shrink()))
}

// ---- the footer ---------------------------------------------------------------------------------------------------------------

/// The box's left: the `+`.
pub fn plus_menu(_s: &App, t: &Theme, _layer: &mut Vec<El>) -> El {
    plus_button(t)
}

/// The `+` of the box: attach files or pictures (⌘U), straight to the Mac's file panel.
pub fn plus_button(t: &Theme) -> El {
    let h = 32.0;
    let trigger = row().key("reply-attach").role("button").label("Attach files or pictures").help("Attach files or pictures (\u{2318}U)").focusable(true).size(h, h).center().radius(h / 2.0);
    paint_state(trigger, &t.mat.ghost, states(None, false, false)).child(glyph(&crate::ui::icons::PLUS, t.control.icon, t.ink_muted())).on_press(|s: &mut App| s.attach_pick())
}

/// The chips after the `+`: the model and the effort; then, at the right, the send mode while words wait for a working agent and the
/// context ring. The workflow and the access are in the tray behind the box.
pub fn tools(s: &App, t: &Theme, layer: &mut Vec<El>, ring: Option<El>) -> Vec<El> {
    let mut out = Vec::new();
    if let Some(v) = values(s) {
        out.push(model_chip(s, t, layer, &v));
        if s.effort_supported() {
            out.push(effort_chip(s, t, layer, &v));
        }
    }
    out.push(row().grow(1.0));
    out.extend(crate::composer::mode_chip(s, t, layer));
    out.extend(ring);
    out
}

// ---- the box ------------------------------------------------------------------------------------------------------------------

type Access = Rc<dyn for<'b> Fn(&'b mut App) -> &'b mut TextEdit>;

/// What the box is made of.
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
    /// About how many characters fit on a line, to know when the words wrap.
    pub per_line: usize,
}

/// The box: one row, at least 48 high, radius 24 (a pill); the same radius holds when the text wraps and it becomes a box, the words on
/// top and the controls in a footer under them.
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
    let text = &a.edit.text;
    let per_line = a.per_line.max(10);
    // One line: the text has no new line, fits in a line and nothing is attached.
    let one_line = a.attachments.is_empty() && !text.contains('\n') && text.chars().count() <= per_line;
    let mut well = field_paint(t, col().key(a.key.to_owned()).role("group").label("Message composer").w_full().radius(BOX_RADIUS).round_as(t));
    if !disabled && let Some((w, o, c)) = recipes::field(t).root.live().focus_ring {
        well = well.focus_within_ring(w, o, c);
    }
    // The words sit in the same place of the tree in both shapes (the box, then `-text`), so the caret and the keyboard stay in the field
    // when a new line turns the pill into a box.
    let text_key = format!("{}-text", a.key);
    if one_line {
        // The `+`, the words, the chips and Send in one row, 48 high: the text is centred in it. The chips carry a spacer that pushes the
        // send mode and the ring right in the footer; the words outgrow it a thousand to one, so here it takes nothing.
        let line = row().key(text_key).w_full().min_h(48.0).padding(6.0).gap(8.0).center_y().child(a.lead).child(field.grow(1000.0).min_w(0.0)).children(a.tools).child(send_button);
        return well.child(line);
    }
    // The text on top with the whole width, the controls in a footer row under it (as T3's and every other agent's composer). It grows
    // with the words to its most, then scrolls inside, fading under the top edge.
    let est: usize = text.split('\n').map(|l| l.chars().count().max(1).div_ceil(per_line)).sum();
    let overflow = est > a.rows.1;
    if !a.attachments.is_empty() {
        well = well.child(row().key(format!("{}-attachments", a.key)).w_full().gap(t.space.at(2.0)).flex_wrap().px(t.space.at(3.0)).pt(t.space.at(3.0)).children(a.attachments));
    }
    let mut text_box = col().key(text_key).w_full().min_h(48.0).px(16.0).pt(14.0).pb(4.0).child(field);
    if overflow {
        text_box = text_box.clip_fade(0.0, 20.0, 0.0, 0.0);
    }
    let footer = row().key(format!("{}-bar", a.key)).w_full().pl(t.space.at(2.0)).pr(t.space.at(2.0)).pb(t.space.at(2.0)).pt(t.space.at(0.5)).gap(t.space.at(0.5)).center_y().child(a.lead).children(a.tools).child(send_button);
    well.child(text_box).child(footer)
}

/// The box's corner radius: all four corners, one line or many.
pub const BOX_RADIUS: f32 = 24.0;

// ---- the drawer ---------------------------------------------------------------------------------------------------------------

/// The drawer's request: a plain permission request (not a plan, a question, a draft or a step that cannot be undone), alone in what
/// waits, answered in the band. The others keep their card above the box.
fn drawer_request(s: &App) -> Option<neko_protocol::Permission> {
    if s.waits().len() != 1 {
        return None;
    }
    let id = s.pending_request()?;
    let p = s.book()?.permissions.get(&id)?.clone();
    (p.person.is_none() && p.draft.is_none() && !p.destructive).then_some(p)
}

/// Whether the drawer answers the open thread's request (so the card above the composer is not drawn).
pub fn drawer_has_request(s: &App) -> bool {
    drawer_request(s).is_some()
}

fn text_action(t: &Theme, key: &str, words: &str, label: String, ink: rune::Color, press: impl Fn(&mut App) + 'static) -> El {
    row().key(key.to_owned()).role("button").label(label).focusable(true).h(28.0).px(t.space.at(2.0)).center_y().radius(t.radius.md).round_as(t).hover(t.c.hover).child(text(words.to_owned()).font(t.ty.sm).color(ink).a11y_hidden()).on_press(press)
}

/// The drawer: the agent's live state on top of the box, and what is queued as rows in it. None when nothing is going on.
fn drawer_band(s: &App, t: &Theme) -> Option<El> {
    s.open_task().filter(|t| t.is_thread())?;
    let running = s.open_is_running();
    let queued = crate::composer::waiting_rows(s, t);
    let request = drawer_request(s);
    if !running && request.is_none() && queued.is_empty() {
        return None;
    }
    // Tucked behind the pill's top edge, tinted by what is going on: the tray's grey while the agent works or words queue, amber for a
    // request waiting. (A request that cannot be undone would be `t.c.danger.fg.alpha(0.08)`; one never reaches the drawer yet.)
    let tint = if request.is_some() { t.c.warning.fg.alpha(0.09) } else { t.ink().alpha(0.045) };
    let mut band = col().key("composer-drawer").role("group").label("What the agent is doing").mx(8.0).mb(-DRAWER_UNDER).pb(DRAWER_UNDER + 6.0).corners([18.0, 18.0, 0.0, 0.0]).round_as(t).fill(tint);
    let line = |key: &str| row().key(key.to_owned()).w_full().min_h(40.0).px(t.space.at(4.0)).gap(t.space.at(2.5)).center_y();
    let live = request.is_some() || running;
    if let Some(p) = &request {
        // The request's own keys and answers (`turn.rs`): ⌘↩ allows once, ⌘⌫ denies, Escape here denies, Always allow where a rule can
        // cover the step; the keyboard comes here when it appears.
        let key = format!("perm-{}", p.id.0);
        let who = crate::composer::agent_name(s);
        let one = p.detail.lines().next().unwrap_or("").trim().to_owned();
        let single = p.detail.lines().count() <= 1 && one.chars().count() <= 70;
        let what = if one.is_empty() || !single { p.title.clone() } else { format!("{}: {}", p.title, one) };
        // The words on one line, the answers under them (they carry their keys and can be wide), then the reason.
        let head = line("drawer-waiting")
            .child(el().size(8.0, 8.0).radius(4.0).fill(t.c.warning.fg))
            .child(text("Waiting for you").font(t.ty.sm).color(t.c.warning.fg).a11y_hidden())
            .child(text(what).font(t.ty.sm).color(t.ink_muted()).truncate().grow(1.0).shrink().min_w(0.0).a11y_hidden());
        let answers = col().w_full().pl(t.space.at(9.5)).pr(t.space.at(4.0)).pb(t.space.at(1.0)).child(crate::turn::request_answers(t, p, true).w_full());
        let mut ask = col().key(key.clone()).role("alertdialog").label(format!("{who} asks to {}", crate::keyboard::asks_to(p))).description("Command Return allows once, Command Delete denies; Escape here denies too.").focusable(true).w_full().child(head).child(answers);
        // The reason, one line under it in the second ink: the explanation without a click.
        let pad = t.space.at(9.5);
        if !p.why.is_empty() {
            ask = ask.child(text(format!("{who} asks because {}", crate::turn::lower_first(&p.why))).key(format!("{key}-why")).font(t.ty.xs).color(t.ink_muted()).wrap().min_w(0.0).pl(pad).pr(t.space.at(4.0)).pb(t.space.at(2.0)));
        }
        // A command of more than a line is read in full before it is allowed.
        if !single && !p.detail.is_empty() {
            ask = ask.child(col().w_full().pl(pad).pr(t.space.at(4.0)).pb(t.space.at(2.5)).child(crate::ui::agent::pre(t, &format!("{key}-detail"), &p.detail, t.ink(), 96.0)));
        }
        band = band.child(col().key("waiting").role("region").label("Waiting for you").w_full().child(crate::turn::request_keys(ask, p)));
    } else if running {
        let workdir = s.open_task().and_then(|t| t.folder.clone()).unwrap_or_default();
        let (step, n) = s
            .book()
            .map(|b| {
                let tools: Vec<&neko_protocol::PartBody> = b.parts.iter().map(|p| &p.body).filter(|p| matches!(p, neko_protocol::PartBody::Tool { .. })).collect();
                let last = tools.last().and_then(|p| match p {
                    neko_protocol::PartBody::Tool { name, summary, input, output, .. } => Some(crate::task_view::step_phrase(name, summary, input, output.as_deref(), true, &workdir, s.home.as_deref())),
                    _ => None,
                });
                (last, tools.len())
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
                .child(text_action(t, "drawer-stop", "Stop", format!("Stop {who}"), t.c.danger.fg, |s: &mut App| s.ask_stop())),
        );
    }
    if !queued.is_empty() {
        if live {
            band = band.child(divider(t));
        }
        band = band.child(col().key("waiting").role("list").label("Messages waiting").w_full().children(queued));
    }
    Some(band)
}

/// How far the pill covers the drawer's bottom.
const DRAWER_UNDER: f32 = 24.0;

/// The pill in its wrapper, with the tray tucked behind its bottom edge and the drawer, when there is something to show, behind its top
/// edge. The pill is raised a layer (`paint_order`) so it covers both while the tree stays in reading order for Tab and for
/// assistive technology: the drawer (a request's answers), the words, then the tray. `place` is where the thread works, for the tray's
/// left.
pub fn compose(s: &App, t: &Theme, layer: &mut Vec<El>, well: El) -> El {
    let place = thread_place(s, t);
    wrap(s, t, layer, well, place)
}

/// The wrapper: 34 points of room under the pill for the part of the tray that shows.
fn wrap(s: &App, t: &Theme, layer: &mut Vec<El>, well: El, place: Option<El>) -> El {
    let mut w = col().key("composer-wrap").w_full().pb(TRAY_SHOW);
    w = w.children(drawer_band(s, t));
    w = w.child(well.paint_order(1));
    w.children(tray(s, t, layer, place))
}

// ---- New thread's page --------------------------------------------------------------------------------------------------------

/// The cats as small suggestions under the box: "Ask miso". Pressing one sends the thread to its clowder.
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
                .child(crate::faces::portrait_drawn(t, &format!("new-thread-ask-{}-face", c.id), &c.face, 16.0))
                .child(text(format!("Ask {}", c.name)).font(t.ty.sm).color(t.ink()).a11y_hidden())
                .on_press(move |s: &mut App| s.new_thread.crew = Some(id.clone())),
        );
    }
    Some(r)
}

/// The page's content: the headline, the box with its tray (the project, where it works and the branch as quiet words that still open
/// their menus, then the workflow and the access) and the cats. `boxed` is the composer built for New thread, `pieces` the pickers,
/// `line` the one line of words when there are no pickers.
pub fn new_page(s: &App, t: &Theme, layer: &mut Vec<El>, band: Option<El>, boxed: El, pieces: Vec<El>, line: Option<El>) -> Vec<El> {
    let headline = text(crate::new_thread_view::headline(s)).key("new-thread-headline").role("heading").level(1).font(rune_ui_style::weight(t.ty.xl, t.ty.semibold)).color(t.ink()).wrap().min_w(0.0).align(rune::Align::Center);
    let mut place = row().key("composer-place").gap(t.space.at(0.5)).center_y().min_w(0.0).shrink();
    let n = pieces.len();
    for (i, p) in pieces.into_iter().enumerate() {
        place = place.child(p);
        if i + 1 < n {
            place = place.child(text("\u{b7}").font(t.ty.xs).color(t.ink_faint()).a11y_hidden());
        }
    }
    if let Some(l) = line {
        if n > 0 {
            place = place.child(text("\u{b7}").font(t.ty.xs).color(t.ink_faint()).a11y_hidden());
        }
        place = place.child(l);
    }
    let centre = col().key("new-thread-pill").w_full().child(wrap(s, t, layer, boxed, Some(place)));
    let stack = col().w_full().gap(t.space.at(1.5)).children(band).child(centre);
    let mut out = vec![headline, stack];
    out.extend(cat_chips(s, t));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chip_says_values_not_field_names() {
        let v = Values { runtime: "claude".into(), model: "Opus 5.5".into(), effort: Some("High") };
        assert_eq!(v.line(), "Opus 5.5 \u{b7} High");
        let w = Values { effort: None, ..v };
        assert_eq!(w.line(), "Opus 5.5");
    }
}
