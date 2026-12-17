//! Three composer faces to choose from (docs/knowledge/composer.md, "Composer options"): a development-only design probe.
//!
//! `NEKO_COMPOSER=a|b|c` in a debug build draws the composer in one of three looks (A: "T3 anatomy", B: "soft material", C: "one
//! summary chip, one quiet line"); unset, and always in a release build, it is today's composer, untouched. Only layout, sizes and
//! materials change: the colours, words and faces are House's. The controls open today's menus or a plain stand-in popover; the
//! behaviour behind them is not rebuilt. Lives under `chips` to reach its menus.

use std::cell::Cell;

use rune::{Shadow, col, el, row, text};
use rune_ui_style::Radius;

use super::*;

/// Which composer is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// Today's composer.
    Today,
    /// A: T3's anatomy: a hairline box, one model chip, a strip under the box.
    A,
    /// B: soft material: a pressed-in well, ghost pills that name their field.
    B,
    /// C: today's box, one summary chip, one quiet line under it.
    C,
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
                "a" => Look::A,
                "b" => Look::B,
                "c" => Look::C,
                _ => Look::Today,
            }
        })
    })
}

/// Sets the look for this thread (tests; `None` gives back the default).
pub fn set_look(l: Option<Look>) {
    LOOK.with(|c| c.set(l));
}

/// Whether one of the three options is drawn.
pub fn on() -> bool {
    look() != Look::Today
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
    /// The chip's words in order, each with whether it is the first ink: "Opus 5.5", "High".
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

/// The box itself: the PromptInput's well, restyled in place (the copy of rune-ui's component is not edited).
pub fn style_well(well: El, t: &Theme) -> El {
    let ink = t.ink();
    match look() {
        Look::A => well.radius(t.radius.lg).round_as(t).pt(14.0).pb(8.0).px(16.0).gap(4.0).border(1.0, ink.alpha(0.08)).box_shadow(Shadow { y: 1.0, blur: 2.0, color: ink.alpha(0.05), ..Shadow::default() }),
        Look::B => well.radius(t.radius.xl).round_as(t).pt(14.0).pb(6.0).px(16.0).gap(4.0).box_shadow(Shadow { y: 1.0, blur: 2.0, color: ink.alpha(0.08), inset: true, ..Shadow::default() }),
        Look::C | Look::Today => well,
    }
}

/// A chip: what the footer and the strips are made of. `h` high, text of size `font`, a ghost until its menu is open.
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

/// "✳ Opus 5.5 · High" as one chip (A and C), in the order the words are chosen, the model first ink and the rest second.
fn summary_chip(s: &App, t: &Theme, layer: &mut Vec<El>, v: &Values, with_access: bool, h: f32) -> El {
    let open = s.composer.chip_open == Some(Chip::Model);
    let line = v.line(with_access);
    let mut f = pill(t, "chip-model", format!("Model and effort: {line}"), "The model, the effort and what the agent may do (\u{2318}\u{21e7}M)".to_owned(), open, h, false).child(mark(t, "chip-model", &v.runtime));
    for (i, (w, first)) in v.summary(with_access).into_iter().enumerate() {
        if i > 0 {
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
    let mut parts = vec![Part::Note("Effort".to_owned()), Part::Row(row_of("chip-effort-default", "Auto", current.is_none(), std::rc::Rc::new(|s: &mut App| s.choose(|c| c.effort = None))).description("Claude Code's choice"))];
    for e in [Effort::Low, Effort::Medium, Effort::High] {
        parts.push(Part::Row(row_of(&format!("chip-effort-{}", e.flag()), effort_words(e), current == Some(e), std::rc::Rc::new(move |s: &mut App| s.choose(|c| c.effort = Some(e)))).description(effort_line(e))));
    }
    parts
}

fn access_section(s: &App) -> Vec<Part> {
    let Some(sub) = s.subject() else { return Vec::new() };
    let (mode, chosen) = s.access_in(&sub);
    let mut parts = vec![Part::Note("Access".to_owned()), Part::Row(row_of("chip-access-as-settings", "As in Settings", !chosen, std::rc::Rc::new(|s: &mut App| s.choose(|c| c.access = None))).description(access_words(s.settings_access())))];
    for m in [PermissionMode::Ask, PermissionMode::Follow, PermissionMode::Full] {
        parts.push(Part::Row(row_of(&format!("chip-access-{}", access_key(m)), access_words(m), chosen && mode == m, std::rc::Rc::new(move |s: &mut App| s.choose(|c| c.access = Some(m)))).description(access_line(m))));
    }
    parts
}

/// B's two named pills: "✳ Opus 5.5" and "Effort: High".
fn named_pills(s: &App, t: &Theme, layer: &mut Vec<El>, v: &Values) -> Vec<El> {
    let h = t.control.sm;
    let open = s.composer.chip_open;
    let model = pill(t, "chip-model", format!("Model: {}", v.model), "The model for this thread's next message (\u{2318}\u{21e7}M)".to_owned(), open == Some(Chip::Model), h, true)
        .child(mark(t, "chip-model", &v.runtime))
        .child(text(v.model.clone()).font(t.ty.xs).color(t.ink()).truncate().min_w(0.0).a11y_hidden())
        .child(chevron(t));
    let mut out = vec![menu_parts(t, layer, "chip-model-menu", "Model", model, open == Some(Chip::Model), 290.0, model_section(s).into_iter().skip(1).collect())];
    if s.effort_supported() {
        let words = v.effort.unwrap_or("Auto");
        let f = pill(t, "chip-effort", format!("Effort: {words}"), "How hard the agent thinks on this thread's next message (\u{2318}\u{21e7}E)".to_owned(), open == Some(Chip::Effort), h, true)
            .child(text("Effort:").font(t.ty.xs).color(t.ink_muted()).a11y_hidden())
            .child(text(words).font(t.ty.xs).color(t.ink()).a11y_hidden())
            .child(chevron(t));
        out.push(menu_parts(t, layer, "chip-effort-menu", "Effort", f, open == Some(Chip::Effort), 260.0, effort_section(s).into_iter().skip(1).collect()));
    }
    out
}

/// The `+` is today's; the context ring and the send mode are not in the footer (the ring moves to the strip, the send mode is the keys).
pub fn tools(s: &App, t: &Theme, layer: &mut Vec<El>) -> Vec<El> {
    let Some(v) = values(s) else { return Vec::new() };
    match look() {
        Look::A => vec![summary_chip(s, t, layer, &v, false, 28.0)],
        Look::C => vec![summary_chip(s, t, layer, &v, true, t.control.sm)],
        Look::B => vec![row().key("thread-choices").gap(t.space.at(1.0)).center_y().children(named_pills(s, t, layer, &v))],
        Look::Today => Vec::new(),
    }
}

/// The Access pill of the strip (A: only when it is not Settings' default; B: always), opening today's Access menu.
fn access_pill(s: &App, t: &Theme, layer: &mut Vec<El>, v: &Values, named: bool) -> El {
    let open = s.composer.chip_open == Some(Chip::Access);
    let words = access_short(v.access);
    let mut f = pill(t, "chip-access", format!("Access: {words}"), format!("What the agent may do without asking ({}) (\u{2318}\u{21e7}A)", access_words(v.access)), open, 28.0, named).h(28.0);
    if named {
        f = f.child(text("Access:").font(t.ty.xs).color(t.ink_muted()).a11y_hidden());
    }
    f = f.child(text(words).font(t.ty.xs).color(if v.access_chosen { t.ink() } else { t.ink_muted() }).truncate().min_w(0.0).a11y_hidden()).child(chevron(t));
    menu_parts(t, layer, "chip-access-menu", "Access", f, open, 380.0, access_section(s))
}

fn muted(t: &Theme, key: &str, words: String) -> El {
    text(words).key(key.to_owned()).font(t.ty.xs).color(t.ink_muted()).truncate().min_w(0.0)
}

/// The keys while the agent works, in the Return verbs.
fn keys_hint(s: &App) -> String {
    use crate::keymap::role_verb as v;
    let r = s.send_keys();
    format!("Return {} \u{b7} \u{2325}Return {} \u{b7} \u{21e7}\u{2318}Return {}", v(r[0]), v(r[1]), v(neko_protocol::SendMode::Interrupt))
}

/// Under the box of an open thread. A and B: the place at the left (text), Access and the context at the right; C: the one quiet line,
/// which becomes the keys while the agent works. `ring` is the context in words (over half full).
pub fn thread_strip(s: &App, t: &Theme, layer: &mut Vec<El>, ring: Option<El>) -> Option<El> {
    let v = values(s)?;
    let task = s.open_task()?;
    let working = s.open_is_running();
    let place = task.folder.as_deref().and_then(|f| crate::pane_view::folder_words(s, f).or_else(|| Some(crate::task_view::show_path(f, "", s.home.as_deref()))));
    let branch = s.pane_root().and_then(|r| s.pane.overview.get(&r).and_then(|o| o.branch.clone()));
    let words = [place, branch].into_iter().flatten().collect::<Vec<_>>().join(" \u{b7} ");
    let mut r = row().key("composer-strip").w_full().px(t.space.at(3.0)).pt(t.space.at(1.5)).gap(t.space.at(2.0)).center_y().min_h(28.0);
    let left = if working && look() != Look::B { keys_hint(s) } else { words };
    r = r.child(muted(t, "composer-strip-place", left).grow(1.0).shrink());
    match look() {
        Look::A if v.access_chosen => r = r.child(access_pill(s, t, layer, &v, false)),
        Look::B => r = r.child(access_pill(s, t, layer, &v, true)),
        _ => {}
    }
    Some(r.children(ring))
}

/// Under the box of New thread, in place of the chips row (project, place, branch) of today. The three open today's menus; in A and B
/// they are ghost chips, in C quiet words in one line. `project`, `place` and `branch` are the built pieces.
pub fn new_strip(s: &App, t: &Theme, layer: &mut Vec<El>, pieces: Vec<El>, line: Option<El>) -> El {
    let mut r = row().key("composer-strip").w_full().px(t.space.at(look_inset())).gap(t.space.at(if look() == Look::C { 0.5 } else { 1.0 })).center_y().min_h(28.0);
    if look() == Look::C {
        let n = pieces.len();
        for (i, p) in pieces.into_iter().enumerate() {
            r = r.child(p);
            if i + 1 < n {
                r = r.child(text("\u{b7}").font(t.ty.xs).color(t.ink_faint()).a11y_hidden());
            }
        }
        r = r.children(line);
    } else {
        r = r.children(pieces).children(line);
    }
    r = r.child(el().grow(1.0));
    if let Some(v) = values(s) {
        match look() {
            Look::A if v.access_chosen => r = r.child(access_pill(s, t, layer, &v, false)),
            Look::B => r = r.child(access_pill(s, t, layer, &v, true)),
            _ => {}
        }
    }
    r
}

fn look_inset() -> f32 {
    if look() == Look::C { 3.0 } else { 0.0 }
}

/// A's attached drawer: the card of what waits sits just above the box, inset at each side, its bottom tucked behind the box.
pub fn drawer(card: El, t: &Theme) -> El {
    match look() {
        Look::A | Look::B => col().key("composer-drawer").w_full().px(t.space.at(5.0)).mb(-10.0).pb(10.0).child(card),
        _ => card,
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
