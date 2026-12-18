//! The Model menu (docs/knowledge/composer.md, "The Model menu"): the chip in the pill and the menu it opens above it. Provider tabs
//! (Claude, Codex, Gemini) on top; under them a rail of this provider's accounts, each a letter in a circle with a ring of the week's
//! limit used; beside it the account's name, its session and week in one line, the models one line each with your cost a run, and the
//! effort as a pill-and-dots slider under a hairline; "Compare in Usage" at the foot. A tab whose CLI is missing or not signed in says so
//! in place of models. Every behaviour of the old menu is kept: the rows and their keys, the hover sentences, the account choice and its
//! rules, the runtime switching.

use neko_protocol::accounts::{CLAUDE, CODEX, GEMINI};
use rune::{Align, El, LineCap, Shape, canvas, col, el, row, text};
use rune_ui_style::{tabular, weight};

use super::*;
use crate::ui::base::{Shape as _, paint, paint_state, resolve, states};
use crate::ui::popup::Row;

/// The menu's width, and the pill's inside it (12 points of margin each side).
const WIDTH: f32 = 370.0;
const PILL_W: f32 = WIDTH - 24.0;
/// The rail's column, and the circle in it with its ring around.
const RAIL_W: f32 = 52.0;
const RING: f32 = 36.0;
const DISC: f32 = 30.0;

/// The providers, in the order of the tabs.
const TABS: [(&str, &str); 3] = [(CLAUDE, "Claude"), (CODEX, "Codex"), (GEMINI, "Gemini")];

impl App {
    /// A limit window as Claude Code last said it for an account, unless it has reset since.
    pub fn limit_window(&self, account: &str, kind: &str) -> Option<&neko_protocol::LimitWindow> {
        crate::usage::live(&self.limits, self.now_ms).into_iter().find(|w| w.account == account && w.kind == kind)
    }

    /// The share of a window used, 0 to 1, when it is known.
    pub fn limit_share(&self, account: &str, kind: &str) -> Option<f32> {
        self.limit_window(account, kind).and_then(|w| w.utilization).map(|u| u.clamp(0.0, 1.0) as f32)
    }

    /// The provider tab the menu shows: the one the person looked at, else the thread's own runtime.
    fn browsed(&self) -> String {
        self.composer.model_tab.clone().unwrap_or_else(|| self.chip_runtime())
    }

    fn runtime_info(&self, runtime: &str) -> Option<&neko_protocol::RuntimeInfo> {
        self.runtimes.as_ref().and_then(|(list, _)| list.iter().find(|r| r.id == runtime))
    }
}

/// One account on the rail.
struct Circle {
    id: String,
    /// "Default", "Work": an account that is a runtime's own reads "Default" within its tab.
    name: String,
    signed_in: Option<bool>,
}

impl Circle {
    fn letter(&self) -> String {
        self.name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_else(|| "?".to_owned())
    }
}

/// This provider's accounts for the rail. With none listed yet (the daemon has not said), the thread's own account on this provider.
fn circles(s: &App, runtime: &str) -> Vec<Circle> {
    let listed: Vec<Circle> = s
        .accounts
        .list
        .iter()
        .filter(|a| a.runtime == runtime && s.account_offered(a))
        .map(|a| Circle { id: a.id.clone(), name: if a.is_default() { "Default".to_owned() } else { a.name.clone() }, signed_in: a.signed_in })
        .collect();
    if !listed.is_empty() || runtime != s.chip_runtime() {
        return listed;
    }
    let id = s.subject().map(|sub| s.chip_account(&sub).0).unwrap_or_else(|| neko_protocol::accounts::DEFAULT.to_owned());
    vec![Circle { name: if id == neko_protocol::accounts::DEFAULT { "Default".to_owned() } else { s.account_name(&id) }, id, signed_in: None }]
}

/// The account the rail marks on a tab: the thread's own on its provider, else the first one that is signed in (what a choice there
/// would run on).
fn marked(s: &App, runtime: &str, rail: &[Circle]) -> Option<String> {
    if runtime == s.chip_runtime()
        && let Some(sub) = s.subject()
    {
        return Some(s.chip_account(&sub).0);
    }
    rail.iter().find(|c| c.signed_in != Some(false)).or(rail.first()).map(|c| c.id.clone())
}

/// What a tab can show.
enum Avail {
    Ready,
    /// Installed, not signed in: the account to sign in.
    SignIn(String),
    /// Not installed (or not supported by this Neko yet): the line that installs it.
    Missing(String),
}

fn default_account(runtime: &str) -> &'static str {
    match runtime {
        CODEX => neko_protocol::accounts::CODEX_DEFAULT,
        GEMINI => neko_protocol::accounts::GEMINI_DEFAULT,
        _ => neko_protocol::accounts::DEFAULT,
    }
}

fn avail(s: &App, runtime: &str, rail: &[Circle]) -> Avail {
    let info = s.runtime_info(runtime);
    match info {
        None if runtime == CLAUDE => return Avail::Ready,
        None => return Avail::Missing(String::new()),
        Some(r) if !r.found || !r.supported => return Avail::Missing(r.install.clone()),
        _ => {}
    }
    let signed = if rail.is_empty() { info.is_none_or(|r| r.signed_in != Some(false)) } else { rail.iter().any(|c| c.signed_in != Some(false)) };
    if signed { Avail::Ready } else { Avail::SignIn(rail.first().map_or_else(|| default_account(runtime).to_owned(), |c| c.id.clone())) }
}

// ---- the chip ---------------------------------------------------------------------------------------------------------------

/// The ring colour of a share: the House teal, amber from 80%, red from 95%.
fn heat(t: &Theme, share: f32, text: bool) -> rune::Color {
    // A ring is a graphic: the tone's solid colour, as the context ring has it. Words in the same tone take its contrast ink.
    match (share >= 0.95, share >= 0.8, text) {
        (true, _, true) => t.c.danger.fg,
        (true, _, false) => t.c.danger.solid,
        (_, true, true) => t.c.warning.fg,
        (_, true, false) => t.c.warning.solid,
        _ => t.c.accent.fg,
    }
}

/// A ring `d` points across: a faint track and, over it, the share as an arc from twelve o'clock, clockwise (`Shape::trimmed`).
fn ring(t: &Theme, share: f32, d: f32, w: f32, track: bool) -> El {
    let (c, r) = (d / 2.0, d / 2.0 - w / 2.0);
    let path = format!("M{c} {} A{r} {r} 0 1 1 {c} {} A{r} {r} 0 1 1 {c} {}", w / 2.0, d - w / 2.0, w / 2.0);
    let mut out = row().size(d, d).a11y_hidden();
    if track {
        out = out.child(canvas(Shape::new().stroke_svg(&path, w, LineCap::Round, rune_ui_style::mix(t.c.floating.bg, t.ink(), 0.16))).absolute(0.0, 0.0).size(d, d));
    }
    if share > 0.0 {
        out = out.child(canvas(Shape::new().stroke_svg(&path, w, LineCap::Round, heat(t, share, false)).trimmed(0.0, share.min(1.0))).absolute(0.0, 0.0).size(d, d));
    }
    out
}

/// "✳ Sonnet High ◔": the provider's mark, the model, the effort when one is chosen, and a small ring of the week used when it is
/// known. Its menu opens above it; ⌘⇧M opens it, ⌘⇧E opens it with the effort slider in focus.
pub fn model_chip(s: &App, t: &Theme, layer: &mut Vec<El>, v: &Values) -> El {
    let open = s.model_menu_open();
    let mut label = format!("Model: {}", v.model);
    if let Some(e) = v.effort {
        label = format!("{label}, effort {e}");
    }
    if let Some(sub) = s.subject().filter(|_| s.accounts_many()) {
        label = format!("{label}, account {}", s.account_name(&s.chip_account(&sub).0));
    }
    if let Some(w) = v.week {
        label = format!("{label}, week {:.0}% used", w * 100.0);
    }
    let mut f = chip_face(t, "chip-model", label, "The model and how hard it thinks (\u{2318}\u{21e7}M, effort \u{2318}\u{21e7}E)".to_owned(), open).child(mark(t, "chip-model", &v.runtime)).child(chip_words(t, v.model.clone(), open));
    if let Some(e) = v.effort {
        f = f.child(text(e.to_owned()).font(t.ty.sm).color(t.ink_faint()).truncate().min_w(0.0).a11y_hidden());
    }
    if let Some(w) = v.week {
        f = f.child(ring(t, w, 12.0, 1.5, true));
    }
    let f = f.child(chevron(t));
    let body = menu_body(s, t);
    pop_open(t, layer, "chip-model-menu", "Model", Chip::Model, open, Align::End, f, WIDTH, 0.0, body)
}

// ---- the menu -----------------------------------------------------------------------------------------------------------------

fn menu_body(s: &App, t: &Theme) -> Vec<El> {
    let Some(sub) = s.subject() else { return Vec::new() };
    let tab = s.browsed();
    let rail = circles(s, &tab);
    let mut out = vec![tabs(s, t, &tab)];
    match avail(s, &tab, &rail) {
        Avail::SignIn(account) => out.push(sign_in_body(s, t, &tab, &account)),
        Avail::Missing(install) => out.push(missing_body(s, t, &tab, &install)),
        Avail::Ready => {
            let marked = marked(s, &tab, &rail);
            let here = tab == s.chip_runtime();
            out.push(row().w_full().child(rail_column(s, t, &tab, &rail, marked.as_deref())).child(el().w(1.0).fill(t.c.line).a11y_hidden()).child(middle(s, t, &sub.choices, &tab, &rail, marked.as_deref(), here)));
            if s.runtime_info(&tab).is_some_and(|r| r.effort) {
                out.push(hairline(t));
                out.push(effort_block(s, t, &sub.choices, &tab));
            }
            if tab == CLAUDE {
                out.push(hairline(t));
                out.push(compare_row(t));
            }
        }
    }
    out
}

fn hairline(t: &Theme) -> El {
    el().h(1.0).mx(6.0).fill(t.c.line).a11y_hidden()
}

/// Claude / Codex / Gemini, each with its mark; the one shown is washed.
fn tabs(s: &App, t: &Theme, tab: &str) -> El {
    let mut line = row().key("chip-tabs").role("tablist").label("Provider").w_full().gap(2.0).px(2.0).pt(2.0).pb(4.0);
    for (rt, name) in TABS {
        let on = rt == tab;
        let mut cell = row().key(format!("chip-tab-{rt}")).role("tab").label(name.to_owned()).description(crate::chips::provider_line(rt)).focus_selected(on).focusable(true).grow(1.0).h(30.0).gap(6.0).center().radius(8.0).round_as(t);
        cell = if on { cell.fill(t.c.selected) } else { cell.hover(t.c.hover).focus_highlight(t.c.hover) };
        // A runtime that is not here is faint but still a tab: it says how to get it.
        let there = s.runtime_offered(rt);
        let ink = if on { t.ink() } else if there { t.ink_muted() } else { t.ink_faint() };
        cell = cell.child(row().size(14.0, 14.0).center().child(crate::provider_mark::mark(t, rt, 14.0))).child(text(name.to_owned()).font(weight(t.ty.sm, t.ty.medium)).color(ink).a11y_hidden());
        let pick = rt.to_owned();
        line = line.child(cell.on_press(move |s: &mut App| s.composer.model_tab = Some(pick.clone())));
    }
    col().w_full().px(4.0).pt(4.0).child(line).child(el().h(1.0).fill(t.c.line).a11y_hidden())
}

/// The rail: each account a letter in a circle, the chosen one filled with ink, with a ring of its week around it; "+" under them.
fn rail_column(s: &App, t: &Theme, tab: &str, rail: &[Circle], marked: Option<&str>) -> El {
    let mut c = col().key("chip-model-rail").w(RAIL_W).items_center().gap(4.0).py(8.0);
    for a in rail {
        let on = marked == Some(a.id.as_str());
        let week = s.limit_share(&a.id, "seven_day");
        let letter = text(a.letter()).font(weight(t.ty.sm, t.ty.semibold)).color(if on { t.c.primary.fg } else { t.ink_muted() }).a11y_hidden();
        let disc = if on { paint(row().size(DISC, DISC).radius(DISC / 2.0).center(), &resolve(&t.mat.ink, Default::default()).shadow_none()) } else { row().size(DISC, DISC).radius(DISC / 2.0).center().fill(t.ink().alpha(0.06)) };
        let mut face = row().key(format!("chip-account-{}", a.id)).role("button").label(circle_label(a, week)).focusable(true).size(RING, RING).center().radius(RING / 2.0).round_as(t).focus_highlight(t.c.hover);
        if let Some(w) = week {
            face = face.child(ring(t, w, RING, 2.0, true).absolute(0.0, 0.0));
        }
        face = face.child(disc.child(letter));
        if a.signed_in == Some(false) {
            face = face.opacity(0.45);
        }
        let pick = a.id.clone();
        c = c.child(face.on_press(move |s: &mut App| s.choose_account(&pick)));
    }
    let plus = paint_state(row().size(DISC, DISC).radius(DISC / 2.0).center(), &t.mat.outline, states(None, false, false)).child(glyph(&crate::ui::icons::PLUS, 12.0, t.ink_faint()));
    let runtime = tab.to_owned();
    c.child(row().key("chip-account-add").role("button").label(format!("Add a {} account", provider_name(tab))).focusable(true).size(RING, RING).center().radius(RING / 2.0).round_as(t).focus_highlight(t.c.hover).child(plus).on_press(move |s: &mut App| {
        s.composer.chip_open = None;
        s.open_add_account();
        s.set_form_runtime(&runtime);
    }))
}

fn provider_name(runtime: &str) -> &'static str {
    TABS.iter().find(|(r, _)| *r == runtime).map_or("Claude", |(_, n)| n)
}

fn circle_label(a: &Circle, week: Option<f32>) -> String {
    let mut l = format!("{} account", a.name);
    if a.signed_in == Some(false) {
        l.push_str(", not signed in");
    }
    if let Some(w) = week {
        l.push_str(&format!(", {:.0}% of the week used", w * 100.0));
    }
        l
}

/// Beside the rail: the account's name, its session and week in one line, the models, and a note about switching.
fn middle(s: &App, t: &Theme, choices: &Choices, tab: &str, rail: &[Circle], marked: Option<&str>, here: bool) -> El {
    let who = rail.iter().find(|c| Some(c.id.as_str()) == marked);
    let mut c = col().key("chip-model-mid").grow(1.0).shrink().min_w(0.0).padding(4.0);
    if let Some(a) = who {
        c = c.child(row().px(8.0).pt(8.0).pb(4.0).child(text(format!("{} account", a.name)).key("chip-model-account-name").font(weight(t.ty.sm, t.ty.medium)).color(t.ink_faint())));
        if let Some(line) = usage_line(s, t, &a.id) {
            c = c.child(line);
        }
        c = c.child(el().h(1.0).mx(6.0).my(4.0).fill(t.c.line).a11y_hidden());
    }
    let (rows, _) = split(s, choices, tab, here, marked);
    for r in &rows {
        c = c.child(model_row(t, r, s.composer.chip_open != Some(Chip::Effort)));
    }
    if s.account_started() {
        c = c.child(row().w_full().px(8.0).pt(4.0).pb(6.0).child(text("Switching here goes on from a summary of the thread.").key("chip-model-summary").font(t.ty.xs).color(t.ink_faint()).wrap().min_w(0.0).grow(1.0).shrink()));
    }
    c
}

/// "◔ Session 12% · 17:10   ◔ Week 34% · Mon": a window that is not known is left out; with neither, no line.
fn usage_line(s: &App, t: &Theme, account: &str) -> Option<El> {
    let mut line = row().key("chip-model-usage").w_full().gap(14.0).px(8.0).pb(6.0).center_y();
    let mut any = false;
    for (kind, name, week) in [("five_hour", "Session", false), ("seven_day", "Week", true)] {
        let Some(w) = s.limit_window(account, kind) else { continue };
        let Some(share) = w.utilization.map(|u| u.clamp(0.0, 1.0) as f32) else { continue };
        any = true;
        let ink = if share >= 0.8 { heat(t, share, true) } else { t.ink() };
        let mut part = row().gap(5.0).center_y().child(ring(t, share, 12.0, 1.5, true)).child(text(name).font(t.ty.sm).color(t.ink_faint())).child(text(format!("{:.0}%", share * 100.0)).font(weight(tabular(t.ty.sm), t.ty.medium)).color(ink));
        if let Some(at) = w.resets_at_ms {
            part = part.child(text(format!("\u{b7} {}", reset_words(s, at, week))).font(tabular(t.ty.sm)).color(t.ink_faint()));
        }
        line = line.child(part);
    }
    any.then_some(line)
}

/// When a window resets, short: a time today ("17:10"), "tomorrow 09:00", and for the week the day ("Mon").
pub fn reset_words(s: &App, at_ms: i64, week: bool) -> String {
    let day = |m: i64| (m / 1000 + s.utc_offset_s).div_euclid(86_400);
    if week && day(at_ms) > day(s.now_ms) {
        return crate::clock::weekday_short(at_ms, s.utc_offset_s).to_owned();
    }
    crate::accounts::until_words(at_ms, s.now_ms, s.utc_offset_s)
}

/// A model row: the check at the left (room kept when it is not there), the name, and your cost a run quietly at the right.
fn model_row(t: &Theme, r: &Row<App>, focus: bool) -> El {
    let on = r.checked == Some(true);
    let mut e = row().key(r.key.clone().unwrap_or_default()).role("menuitemcheckbox").label(r.label.clone()).checked(on).min_h(30.0).px(8.0).py(5.0).gap(8.0).center_y().radius(8.0).round_as(t);
    if let Some(h) = &r.hint {
        e = e.description(h.clone()).help(h.clone());
    }
    let check = row().size(14.0, 18.0).center();
    e = e.child(if on { check.child(glyph(&crate::ui::icons::CHECK, 14.0, t.ink())) } else { check });
    e = e.child(text(r.label.clone()).font(t.ty.base).color(t.ink()).truncate().min_w(0.0).grow(1.0).a11y_hidden());
    if let Some(w) = &r.trailing {
        e = e.child(text(w.clone()).font(tabular(t.ty.sm)).color(t.ink_faint()).a11y_hidden());
    }
    e = e.focusable(true).hover(t.c.hover).focus_highlight(t.c.hover).focus_selected(on);
    if on && focus {
        e = e.autofocus();
    }
    match r.press.clone() {
        Some(p) => e.on_press(move |s: &mut App| p(s)),
        None => e,
    }
}

/// The model rows and the Compare row, from the same rows the menu always had (Default, the models, their costs, Compare). On a tab
/// that is not the thread's, nothing is ticked and choosing a row first puts the thread on that provider's account.
fn split(s: &App, choices: &Choices, tab: &str, here: bool, marked: Option<&str>) -> (Vec<Row<App>>, Option<Row<App>>) {
    let current = choices.model.clone().filter(|_| here);
    let parts = if tab == CLAUDE { model_parts(current.as_deref(), &s.model_costs) } else { other_model_parts(current.as_deref(), &s.runtime_info(tab).map(|r| r.models.clone()).unwrap_or_default(), tab) };
    let (mut rows, mut compare, mut after_rule) = (Vec::new(), None, false);
    for p in parts {
        match p {
            Part::Row(r) if after_rule => compare = Some(r),
            Part::Row(r) => rows.push(r),
            Part::Rule => after_rule = true,
        }
    }
    if !here {
        let account = marked.map(str::to_owned);
        for r in &mut rows {
            r.checked = Some(false);
            if let (Some(inner), Some(account)) = (r.press.clone(), account.clone()) {
                r.press = Some(std::rc::Rc::new(move |s: &mut App| {
                    s.choose_account(&account);
                    inner(s);
                }));
            }
        }
    }
    (rows, compare)
}

fn compare_row(t: &Theme) -> El {
    let hint = COST_FOOTNOTE.join(" ");
    let e = row().key("chip-model-compare").role("menuitem").label("Compare in Usage").description(hint.clone()).help(hint).w_full().min_h(30.0).px(8.0).gap(8.0).center_y().radius(8.0).round_as(t);
    let e = e.child(glyph(&crate::ui::icons::ARROW_RIGHT, 14.0, t.ink_muted())).child(text("Compare in Usage").font(t.ty.sm).color(t.ink_muted()).a11y_hidden());
    col().w_full().padding(4.0).child(e.focusable(true).hover(t.c.hover).focus_highlight(t.c.hover).on_press(|s: &mut App| s.compare_models()))
}

// ---- the effort -------------------------------------------------------------------------------------------------------------

/// "EFFORT", the level and its sentence, the slider, and the stops' names under it.
fn effort_block(s: &App, t: &Theme, choices: &Choices, tab: &str) -> El {
    let shown = s.composer.effort_sent.unwrap_or(choices.effort);
    let at = effort_stop(shown);
    let runtime_name = s.runtime_info(tab).map_or_else(|| provider_name(tab).to_owned(), |r| r.name.clone());
    let (level, sentence) = match shown {
        Some(e) => (EFFORT_STOPS[at].1, effort_line(e).to_owned()),
        None => ("Auto", effort_auto_line(&runtime_name)),
    };
    let slider = slider::EffortSlider::new("chip-effort-slider", "Effort", EFFORT_STOPS.iter().map(|(_, n)| (*n).to_owned()).collect(), at, PILL_W)
        .autofocus(s.composer.chip_open == Some(Chip::Effort))
        .on_change(|s: &mut App, to| s.choose_effort(EFFORT_STOPS[to].0))
        .build(t);
    col()
        .key("chip-effort-block")
        .w_full()
        .px(12.0)
        .pt(8.0)
        .pb(10.0)
        .child(text("EFFORT").font(weight(t.ty.xs, t.ty.medium)).color(t.ink_faint()).a11y_hidden())
        .child(row().gap(8.0).mt(2.0).mb(8.0).child(text(level).font(weight(t.ty.base, t.ty.semibold)).color(t.ink()).a11y_hidden()).child(text(sentence).font(t.ty.sm).color(t.ink_faint()).truncate().min_w(0.0).shrink().a11y_hidden()))
        .child(slider)
}

// ---- a tab that cannot show models --------------------------------------------------------------------------------------------

fn centred(t: &Theme, title: String, said: String) -> El {
    col().w_full().items_center().gap(2.0).px(12.0).pt(22.0).pb(20.0).child(text(title).font(weight(t.ty.base, t.ty.medium)).color(t.ink()).wrap().min_w(0.0)).child(text(said).font(t.ty.sm).color(t.ink_faint()).wrap().min_w(0.0).mb(10.0))
}

fn sign_in_body(s: &App, t: &Theme, tab: &str, account: &str) -> El {
    let name = s.runtime_info(tab).map_or_else(|| provider_name(tab).to_owned(), |r| r.name.clone());
    let pick = account.to_owned();
    centred(t, format!("{name} is not signed in"), "Sign in once in Neko's terminal; its models show here after.".to_owned()).key("chip-signin").child(
        paint(row().key(format!("chip-signin-{tab}")).role("button").label(format!("Sign in to {name}")).focusable(true).h(26.0).px(10.0).center().radius(7.0).round_as(t), &resolve(&t.mat.ink, Default::default()).shadow_none())
            .child(text("Sign in\u{2026}").font(weight(t.ty.sm, t.ty.medium)).color(t.c.primary.fg).a11y_hidden())
            .on_press(move |s: &mut App| s.sign_in_from_menu(&pick)),
    )
}

fn missing_body(s: &App, t: &Theme, tab: &str, install: &str) -> El {
    let name = s.runtime_info(tab).map_or_else(|| provider_name(tab).to_owned(), |r| r.name.clone());
    let said = if install.is_empty() { "It is not available in this Neko yet.".to_owned() } else { format!("Install it with {install}, then sign in here.") };
    centred(t, format!("{name} is not installed"), said).key("chip-missing")
}
