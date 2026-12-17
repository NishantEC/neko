//! The composer: a round bar that grows into a box, with the agent's live state joined on top of it as a drawer
//! (docs/knowledge/composer.md). New thread draws it under a centred headline, with the place words as one context line and the cats as
//! "Ask" chips; in a thread the place, the branch and the access are in the `+` menu. Lives under `chips` to reach its menus.

use std::cell::Cell;
use std::rc::Rc;

use rune::{TextEdit, col, el, row, text};
use rune_ui_style::Radius;

use super::*;
use crate::ui::base::{hit_area, paint, recipes, resolve};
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
        _ => "Auto".to_owned(),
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

fn pill(t: &Theme, key: &str, label: String, help: String, open: bool, h: f32) -> El {
    let f = row().key(key.to_owned()).role("button").label(label).help(help).expanded(open).focusable(true).h(h).px(t.space.at(2.0)).gap(t.space.at(1.0)).center_y().radius(Radius::fit(t.radius.md, h)).round_as(t);
    let mat = if open { &t.mat.outline } else { &t.mat.ghost };
    paint_state(f, mat, states(None, false, false))
}

fn mark(t: &Theme, key: &str, runtime: &str) -> El {
    row().key(format!("{key}-mark")).size(t.control.icon_sm, t.control.icon_sm).mr(t.space.at(0.5)).center().child(crate::provider_mark::mark(t, runtime, t.control.icon_sm))
}

fn chevron(t: &Theme) -> El {
    glyph(&crate::ui::icons::CHEVRON_DOWN, t.control.icon_sm, t.ink_faint())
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

/// "✳ Opus · High" as one chip, the model first ink and the effort second. Its popover holds the Account (or provider, with more than
/// one: the model list is the provider's), the Model and the Effort; ⌘⇧M and ⌘⇧E open it.
fn summary_chip(s: &App, t: &Theme, layer: &mut Vec<El>, v: &Values) -> El {
    let open = matches!(s.composer.chip_open, Some(Chip::Model | Chip::Effort | Chip::Account));
    let mut label = format!("Model and effort: {}", v.line());
    if let Some(sub) = s.subject().filter(|_| s.accounts_many()) {
        label = format!("{label}, account {}", s.account_name(&s.chip_account(&sub).0));
    }
    let mut f = pill(t, "chip-model", label, "The model and the effort for the next message (\u{2318}\u{21e7}M, \u{2318}\u{21e7}E)".to_owned(), open, t.control.sm).child(mark(t, "chip-model", &v.runtime));
    for (i, (w, first)) in v.summary().into_iter().enumerate() {
        if i > 0 {
            f = f.child(text("\u{b7}").font(t.ty.sm).color(t.ink_faint()).a11y_hidden());
        }
        f = f.child(text(w).font(t.ty.sm).color(if first { t.ink() } else { t.ink_muted() }).truncate().min_w(0.0).a11y_hidden());
    }
    f = f.child(chevron(t));
    let mut parts = Vec::new();
    if s.accounts_many() {
        parts.extend(account_section(s));
        parts.push(Part::Rule);
    }
    parts.extend(model_section(s));
    if s.effort_supported() {
        parts.push(Part::Rule);
        parts.extend(effort_section(s));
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

fn recipe_section(s: &App) -> Vec<Part> {
    let shown = s.recipe_shown();
    let mut parts = vec![Part::Note("Workflow".to_owned())];
    for r in neko_protocol::recipes::Recipe::ALL {
        parts.push(Part::Row(row_of(&format!("chip-recipe-{}", r.key()), r.name(), shown == r, Rc::new(move |s: &mut App| s.choose_recipe(r))).description(r.sentence())));
    }
    parts
}

/// The Claude account (or provider) the thread's next message runs on; on a thread that has started, the next message goes on there
/// from a summary.
fn account_section(s: &App) -> Vec<Part> {
    let Some(sub) = s.subject() else { return Vec::new() };
    let (id, _) = s.chip_account(&sub);
    let mut parts = vec![Part::Note(if s.providers_offered() { "Provider" } else { "Account" }.to_owned())];
    for a in s.accounts.list.iter().filter(|a| s.account_offered(a)) {
        let pick = a.id.clone();
        let name = s.account_name(&a.id);
        let name = if s.providers_offered() { name } else { format!("{name} account") };
        let mut r = row_of(&format!("chip-account-{}", a.id), &name, a.id == id, Rc::new(move |s: &mut App| s.choose_account(&pick)));
        if a.signed_in == Some(false) {
            r = r.description("Not signed in");
        } else if s.providers_offered() {
            r = r.description(provider_line(&a.runtime));
        }
        parts.push(Part::Row(r));
    }
    if s.account_started() {
        parts.push(Part::Rule);
        parts.push(Part::Note("The next message goes on in this thread on that\naccount, from a summary of what was done so far.".to_owned()));
    }
    parts
}

/// What the agent may do without asking. A thread in a cat's clowder cannot be given more than its cat: the wider rows are faint, with
/// the reason, and the daemon refuses them too.
fn access_section(s: &App) -> Vec<Part> {
    let Some(sub) = s.subject() else { return Vec::new() };
    let (mode, chosen) = s.access_in(&sub);
    let settings = s.settings_access();
    let limit = s.limit_of(&sub);
    // "As in Settings" says what then applies: Settings' mode, or, when the thread's cat has less, the cat's.
    let applies = match &limit {
        Some((cap, who)) if cap.rank() < settings.rank() => format!("{} ({who}\u{2019}s limit)", access_words(*cap)),
        _ => access_words(settings).to_owned(),
    };
    let mut parts = vec![Part::Note("Access".to_owned()), Part::Row(row_of("chip-access-as-settings", "As in Settings", !chosen, Rc::new(|s: &mut App| s.choose(|c| c.access = None))).description(applies))];
    for m in [PermissionMode::Ask, PermissionMode::Follow, PermissionMode::Full] {
        let wider = limit.as_ref().filter(|(cap, _)| m.rank() > cap.rank());
        let mut r = row_of(&format!("chip-access-{}", access_key(m)), access_words(m), chosen && mode == m && sub.choices.access == Some(m), Rc::new(move |s: &mut App| s.choose(|c| c.access = Some(m)))).description(access_line(m));
        if let Some((cap, who)) = wider {
            r = r.disabled(true).description(format!("{who} has \u{201c}{}\u{201d}", access_words(*cap)));
        }
        parts.push(Part::Row(r));
    }
    parts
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

// ---- the footer and the `+` ---------------------------------------------------------------------------------------------------

/// The `+` of the bar: attach, and where the thread works, how its work is run (the Workflow, before a first run) and what it may do.
/// ⌘⇧A and ⌘⇧R open it; ⌘U is attach.
pub fn plus_menu(s: &App, t: &Theme, layer: &mut Vec<El>) -> El {
    let open = matches!(s.composer.chip_open, Some(Chip::Access | Chip::Recipe));
    let mut label = "Attach files, and settings".to_owned();
    if s.recipe_chip_shown() {
        label = format!("{label}: workflow {}", s.recipe_shown().name());
    }
    let trigger = row().key("reply-attach").role("button").label(label).help("Attach files or pictures (\u{2318}U), how the work is run (\u{2318}\u{21e7}R) and what the agent may do (\u{2318}\u{21e7}A)").expanded(open).focusable(true).size(36.0, 36.0).center().radius(18.0);
    let trigger = paint_state(trigger, if open { &t.mat.outline } else { &t.mat.ghost }, states(None, false, false)).child(glyph(&crate::ui::icons::PLUS, t.control.icon, t.ink_muted()));
    let mut attach = DropdownMenuItem::new("Attach files or pictures").key("plus-attach").on_select(|s: &mut App| s.attach_pick());
    attach.checked = None;
    let mut parts = vec![Part::Row(attach), Part::Rule];
    let place = place_words(s);
    if !place.is_empty() {
        parts.push(Part::Note(place));
        parts.push(Part::Rule);
    }
    if s.recipe_chip_shown() {
        parts.extend(recipe_section(s));
        parts.push(Part::Rule);
    }
    parts.extend(access_section(s));
    menu_parts(t, layer, "chip-access-menu", "Add or change", trigger, open, 360.0, parts)
}

/// The footer's chips after the `+`: the model, with the send mode before it while words wait for a working agent, and the context
/// ring when there is one.
pub fn tools(s: &App, t: &Theme, layer: &mut Vec<El>, ring: Option<El>) -> Vec<El> {
    let mut out = Vec::new();
    out.extend(crate::composer::mode_chip(s, t, layer));
    out.extend(ring);
    if let Some(v) = values(s) {
        out.push(summary_chip(s, t, layer, &v));
    }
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
    /// Something is joined to the top edge (the drawer): the top corners are square.
    pub attached: bool,
    /// About how many characters fit on a line, to know when the words wrap.
    pub per_line: usize,
}

/// The box: one row, at least 48 high, half-round; the text grows it into a rounded box when it wraps. `+`, the words, the model chip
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
    let r = t.radius.xl;
    let mut band = col().key("composer-drawer").w_full().role("group").label("What the agent is doing").corners([r, r, 0.0, 0.0]).round_as(t);
    band = field_paint(t, band);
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

/// The box with the drawer joined to it, when there is something to show.
pub fn compose(s: &App, t: &Theme, well: El) -> El {
    match drawer_band(s, t) {
        Some(band) => col().key("composer-stack").w_full().child(band).child(divider(t)).child(well),
        None => well,
    }
}

/// Whether the drawer is joined to the box's top edge.
pub fn attached(s: &App) -> bool {
    s.open_is_running() || drawer_request(s).is_some() || s.book().is_some_and(|b| !b.queued.is_empty())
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

/// The soft warm glow behind the box: the identity colour, faint, fading out.
fn glow(t: &Theme) -> El {
    let c = t.c.accent.fg;
    el().key("new-thread-glow").absolute(-140.0, -150.0).size(920.0, 440.0).a11y_hidden().radial_gradient([0.5, 0.5], [460.0, 220.0], [(0.0, c.alpha(0.13)), (0.55, c.alpha(0.05)), (1.0, c.alpha(0.0))])
}

/// The page's content: the headline, the box with the glow, the context line (the project, where it works and the branch as quiet
/// words that still open their menus) and the cats. `boxed` is the composer built for New thread, `pieces` the pickers, `line` the one
/// line of words when there are no pickers.
pub fn new_page(s: &App, t: &Theme, band: Option<El>, boxed: El, pieces: Vec<El>, line: Option<El>) -> Vec<El> {
    let headline = text(crate::new_thread_view::headline(s)).key("new-thread-headline").role("heading").level(1).font(rune_ui_style::weight(t.ty.xl, t.ty.semibold)).color(t.ink()).wrap().min_w(0.0).align(rune::Align::Center);
    let centre = col().key("new-thread-pill").w_full().child(glow(t)).child(boxed);
    let mut context = row().key("composer-strip").w_full().px(t.space.at(3.0)).gap(t.space.at(0.5)).center_y().min_h(28.0).justify_center();
    let n = pieces.len();
    for (i, p) in pieces.into_iter().enumerate() {
        context = context.child(p);
        if i + 1 < n {
            context = context.child(text("\u{b7}").font(t.ty.xs).color(t.ink_faint()).a11y_hidden());
        }
    }
    let stack = col().w_full().gap(t.space.at(1.5)).children(band).child(centre).child(context.children(line));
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
