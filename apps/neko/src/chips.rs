//! The composer's three chips (docs/knowledge/composer.md, "The chips"; protocol 30): Model, Effort and Access for the thread in view.
//!
//! Each is quiet text with a small chevron, flat, no outline until it is open; each opens a small menu. ⌘⇧M, ⌘⇧E and ⌘⇧A open them.
//! A choice sticks to its thread and reaches its next run; a thread with no choice has Settings' access and the CLI's own model and
//! effort. Effort is shown only when the installed Claude Code lists an effort flag (the daemon reads its help). A thread in a cat's
//! clowder cannot be given more access than its cat: the wider rows are faint, with the reason, and the daemon refuses them too
//! (`escalation_denied`).

use neko_protocol::cats::MODELS;
use neko_protocol::{Choices, Effort, PermissionMode, Request, Task};
use rune::{El, row, text};
use rune_ui_style::Radius;

use crate::state::{App, Asked};
use crate::ui::base::{Shape, Theme, glyph, paint_state, states};
use crate::ui::dropdown_menu::{DropdownMenu, DropdownMenuItem};
use crate::view::menu_named;

#[path = "composer_options.rs"]
pub mod options;

/// Which chip's menu is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chip {
    Model,
    Effort,
    Access,
    /// Which Claude account the thread runs on (`accounts.rs`): only with more than one account.
    Account,
    /// How the thread's work is run (`recipes.rs`, docs/knowledge/recipes.md).
    Recipe,
}

/// The words for an access mode, as Settings and `permissions.md` have them.
pub fn access_words(m: PermissionMode) -> &'static str {
    match m {
        PermissionMode::Follow => "Follow Claude Code's own rules",
        PermissionMode::Ask => "Ask before risky steps",
        PermissionMode::Full => "Full access",
    }
}

/// The access chip's own, shorter, words (the menu has the full ones).
fn access_short(m: PermissionMode) -> &'static str {
    match m {
        PermissionMode::Follow => "Claude Code's rules",
        PermissionMode::Ask => "Ask before risky steps",
        PermissionMode::Full => "Full access",
    }
}

/// The access chip's shortest words, for a narrow toolbar.
fn access_tiny(m: PermissionMode) -> &'static str {
    match m {
        PermissionMode::Follow => "Rules",
        PermissionMode::Ask => "Ask",
        PermissionMode::Full => "Full",
    }
}

fn access_key(m: PermissionMode) -> &'static str {
    match m {
        PermissionMode::Follow => "follow",
        PermissionMode::Ask => "ask",
        PermissionMode::Full => "full",
    }
}

fn effort_words(e: Effort) -> &'static str {
    match e {
        Effort::Low => "Low",
        Effort::Medium => "Medium",
        Effort::High => "High",
    }
}

/// One plain sentence for each menu item, what choosing it does (under its name).
pub fn model_line(id: &str) -> Option<&'static str> {
    Some(match id {
        "opus" => "The most capable, and the slowest.",
        "sonnet" => "Strong at most work, and quick.",
        "haiku" => "The fastest, for small and simple jobs.",
        _ => return None,
    })
}

pub fn effort_line(e: Effort) -> &'static str {
    match e {
        Effort::Low => "Quick answers with little thinking.",
        Effort::Medium => "A balance of thinking and speed.",
        Effort::High => "Thinks the longest, best for hard problems.",
    }
}

pub fn access_line(m: PermissionMode) -> &'static str {
    match m {
        PermissionMode::Ask => "Asks you first before anything that could do harm.",
        PermissionMode::Follow => "Goes by the rules in Claude Code's own settings.",
        PermissionMode::Full => "Goes ahead with every step without asking you.",
    }
}

/// A model's words: its alias's name ("Sonnet"), else the name as the CLI takes it.
pub fn model_words(model: &str) -> String {
    MODELS.iter().find(|(id, _)| *id == model).map_or_else(|| model.to_owned(), |(_, w)| (*w).to_owned())
}

/// What the chips are about: a thread in view, or the thread New thread is about to start. Both have choices, and both have the same
/// limit: a thread in a cat's clowder never has more access than its cat.
struct Subject<'a> {
    choices: &'a Choices,
    /// The cat whose clowder the thread is in (or will be in), or whose own thread it is.
    cat: Option<&'a neko_protocol::Cat>,
    /// It is the cat's own thread: its Profile gives the access and the model when the person chose none.
    own: bool,
    /// It is in a cat's clowder (a thread of its own, or one New thread will start there).
    in_clowder: bool,
}

impl App {
    pub(crate) fn on_new_thread(&self) -> bool {
        self.open_task().is_none() && !self.settings_open && !self.needs_open && !self.rounds_open && !self.briefing_open && !self.usage_open
    }

    /// Whether there is a composer to put chips in: an open thread (a kitten is read, not written to) or New thread.
    pub fn chips_shown(&self) -> bool {
        self.on_new_thread() || (self.open_task().is_some_and(|t| t.subagent.is_none()) && !self.settings_open && !self.needs_open && !self.rounds_open && !self.briefing_open && !self.usage_open)
    }

    /// Whether the Recipe chip is there: on New thread, and in a thread before its first run (or one that has a recipe, so it can be
    /// changed for the next run). Never for a kitten.
    pub fn recipe_chip_shown(&self) -> bool {
        if !self.chips_shown() {
            return false;
        }
        match self.open_task() {
            Some(t) => t.status == neko_protocol::TaskStatus::New || t.choices.recipe.is_some_and(|r| r != neko_protocol::recipes::Recipe::JustBuild),
            None => true,
        }
    }

    /// The runtime the chips are about: the one its account belongs to, else Settings' choice for new threads.
    pub fn chip_runtime(&self) -> String {
        match self.subject() {
            Some(sub) => self.account_runtime(&self.chip_account(&sub).0),
            None => self.runtimes.as_ref().map_or_else(|| neko_protocol::accounts::CLAUDE.to_owned(), |(_, s)| s.runtime.clone()),
        }
    }

    /// Whether the installed CLI of the thread's runtime takes an effort flag (its help lists one).
    pub fn effort_supported(&self) -> bool {
        let runtime = self.chip_runtime();
        self.runtimes.as_ref().is_some_and(|(list, _)| list.iter().find(|r| r.id == runtime).is_some_and(|r| r.effort))
    }

    /// The models the thread's runtime lists beside Default, when it is not Claude (Claude's are the three aliases).
    fn other_models(&self) -> Option<Vec<neko_protocol::ModelChoice>> {
        let runtime = self.chip_runtime();
        if runtime == neko_protocol::accounts::CLAUDE {
            return None;
        }
        let list = self.runtimes.as_ref()?.0.iter().find(|r| r.id == runtime)?;
        Some(list.models.clone())
    }

    /// The access Settings gives a thread that chose none.
    fn settings_access(&self) -> PermissionMode {
        self.runtimes.as_ref().map(|(_, s)| s.permission_mode).unwrap_or_default()
    }

    /// A model's name for the chip: Claude's alias words, else the name the runtime's own list gives it, else the id as it is.
    fn model_name(&self, model: &str) -> String {
        if let Some((list, _)) = &self.runtimes
            && let Some(m) = list.iter().flat_map(|r| r.models.iter()).find(|m| m.id == model)
        {
            return m.name.clone();
        }
        model_words(model)
    }

    fn subject(&self) -> Option<Subject<'_>> {
        if let Some(t) = self.open_task() {
            if t.subagent.is_some() || !self.chips_shown() {
                return None;
            }
            let cat = t.cat.as_deref().and_then(|c| self.cat(c));
            return Some(Subject { choices: &t.choices, cat, own: t.cattain, in_clowder: t.crew_of().is_some() });
        }
        if !self.on_new_thread() {
            return None;
        }
        let cat = self.new_thread.crew.as_deref().and_then(|c| self.cat(c)).filter(|c| c.is_active());
        Some(Subject { choices: &self.new_thread.choices, cat, own: false, in_clowder: cat.is_some() })
    }

    /// The choices the chips show now: the open thread's, or New thread's own.
    pub fn chip_choices(&self) -> Option<Choices> {
        self.subject().map(|s| s.choices.clone())
    }

    fn access_in(&self, s: &Subject) -> (PermissionMode, bool) {
        let settings = self.settings_access();
        let base = match (s.choices.access, s.cat) {
            (Some(a), _) => a,
            (None, Some(c)) if s.own => c.access.unwrap_or(settings),
            _ => settings,
        };
        let shown = match s.cat {
            Some(c) if s.in_clowder => base.narrower(c.access.unwrap_or(settings)),
            _ => base,
        };
        (shown, s.choices.access.is_some())
    }

    /// The account the subject runs on (or will), and whether the person chose it for the thread: its own, else its cat's, else its
    /// project's, else Default.
    fn chip_account(&self, s: &Subject) -> (String, bool) {
        let task = self.open_task();
        let workspace = match task {
            Some(t) => Some(t.workspace.as_str()),
            None => Some(self.workspace.as_str()),
        };
        let own = s.choices.account.as_deref();
        (self.account_of(task, own, s.cat.map(|c| c.id.as_str()), workspace), own.is_some())
    }

    /// Whether the open thread has started: a different account then takes it on from a summary, in the same thread.
    pub(crate) fn account_started(&self) -> bool {
        self.open_task().is_some_and(|t| t.status != neko_protocol::TaskStatus::New)
    }

    /// The access this thread's next run has, and whether the person chose it for the thread: its own choice, else (a cat's own thread)
    /// the cat's, else Settings'; a thread in a cat's clowder never more than its cat.
    pub fn access_of(&self, t: &Task) -> (PermissionMode, bool) {
        let cat = t.cat.as_deref().and_then(|c| self.cat(c));
        self.access_in(&Subject { choices: &t.choices, cat, own: t.cattain, in_clowder: t.crew_of().is_some() })
    }

    /// The widest access the subject may be given: its cat's, for a thread in a clowder; no limit otherwise.
    fn limit_of(&self, s: &Subject) -> Option<(PermissionMode, String)> {
        let c = s.cat.filter(|_| s.in_clowder)?;
        Some((c.access.unwrap_or_else(|| self.settings_access()), c.name.clone()))
    }

    /// Opens (or closes) a chip's menu. False when there is nothing to open (no composer, or no effort flag).
    pub fn open_chip(&mut self, chip: Chip) -> bool {
        if !self.chips_shown() || (chip == Chip::Effort && !self.effort_supported()) || (chip == Chip::Recipe && !self.recipe_chip_shown()) || (chip == Chip::Account && !self.accounts_many()) {
            return false;
        }
        self.composer.mode_open = false;
        self.composer.chip_open = if self.composer.chip_open == Some(chip) { None } else { Some(chip) };
        if self.composer.chip_open == Some(Chip::Model) {
            self.ask_model_costs();
        }
        true
    }

    /// The last 30 days' cost of each model, asked each time the Model menu opens (a run may have ended since).
    pub fn ask_model_costs(&mut self) {
        let from_ms = self.now_ms - COST_DAYS * 86_400_000;
        self.send(Request::GetModelCosts { from_ms });
    }

    /// "Compare in Usage": the page, on the same 30 days the menu's figures are from; its Tokens card has the split by model.
    pub fn compare_models(&mut self) {
        self.composer.chip_open = None;
        if self.usage_range != crate::usage::Range::Month {
            self.usage_range = crate::usage::Range::Month;
            self.usage = None;
        }
        self.open_usage();
    }

    /// Changes one of the choices: all three go to the daemon, which keeps them for the thread's next run. On New thread they are
    /// kept here and go with the thread's first message.
    pub fn choose(&mut self, change: impl FnOnce(&mut Choices)) {
        self.composer.chip_open = None;
        let Some(task) = self.open_task() else {
            change(&mut self.new_thread.choices);
            return;
        };
        let mut c = task.choices.clone();
        change(&mut c);
        let id = task.id.clone();
        if let Some(req) = self.send(Request::SetChoices { task: id, model: c.model, effort: c.effort, access: c.access, recipe: c.recipe }) {
            self.asked.insert(req, Asked::Choices);
        }
    }

    /// The daemon refused a choice (`escalation_denied`, or a name it cannot use): said under the composer, in its words.
    pub fn choice_refused(&mut self, words: String) {
        self.say(words.clone(), false);
        self.notice = Some(words);
    }
}

/// One chip's face: quiet text and a small chevron; flat until the pointer is on it, a hairline while its menu is open.
fn face(t: &Theme, key: &str, name: &str, value: &str, shown: &str, chosen: bool, help: String, open: bool) -> El {
    face_marked(t, key, name, value, shown, chosen, help, open, None)
}

/// A chip's face with the provider's mark before its words, as T3 Code's model chip ("✳ Opus 5.5 High"); `runtime` names the
/// provider (docs/knowledge/design.md, "Provider marks").
#[allow(clippy::too_many_arguments)]
fn face_marked(t: &Theme, key: &str, name: &str, value: &str, shown: &str, chosen: bool, help: String, open: bool, runtime: Option<&str>) -> El {
    let h = t.control.sm;
    let f = row().key(key.to_owned()).role("button").label(format!("{name}: {value}")).help(help).expanded(open).focusable(true).h(h).px(t.space.at(2.0)).gap(t.space.at(1.0)).center_y().radius(Radius::fit(t.radius.md, h)).round_as(t);
    let mat = if open { &t.mat.outline } else { &t.mat.ghost };
    let mut f = paint_state(f, mat, states(None, false, false));
    if let Some(r) = runtime {
        // The mark, then a little more air than the chevron gets: T3's "✳ Opus" reads as one name.
        f = f.child(row().key(format!("{key}-mark")).size(t.control.icon_sm, t.control.icon_sm).mr(t.space.at(0.5)).center().child(crate::provider_mark::mark(t, r, t.control.icon_sm)));
    }
    f.child(text(shown.to_owned()).font(t.ty.sm).color(if chosen { t.ink() } else { t.ink_muted() }).truncate().max_w(190.0).min_w(0.0).a11y_hidden())
        .child(glyph(&crate::ui::icons::CHEVRON_DOWN, t.control.icon_sm, t.ink_faint()))
}

type Pick = std::rc::Rc<dyn Fn(&mut App)>;

fn menu(t: &Theme, layer: &mut Vec<El>, key: &str, name: &str, trigger: El, open: bool, width: f32, rows: Vec<DropdownMenuItem<App>>) -> El {
    menu_parts(t, layer, key, name, trigger, open, width, rows.into_iter().map(Part::Row).collect())
}

/// What a menu is made of: rows, and the quiet lines and rule between them.
enum Part {
    Row(DropdownMenuItem<App>),
    Note(String),
    Rule,
}

#[allow(clippy::too_many_arguments)]
fn menu_parts(t: &Theme, layer: &mut Vec<El>, key: &str, name: &str, trigger: El, open: bool, width: f32, parts: Vec<Part>) -> El {
    let mut m = DropdownMenu::new(key).trigger(trigger.on_press(open_press(key))).open(open).min_width(width).on_close(|s: &mut App| s.composer.chip_open = None);
    // The Model menu has no heading of its own: its rows and notes need the room (a menu is only as tall as the window leaves).
    if key != "chip-model-menu" {
        m = m.label(name.to_owned());
    }
    for p in parts {
        m = match p {
            Part::Row(r) => m.item(r),
            Part::Note(n) => m.label(n),
            Part::Rule => m.separator(),
        };
    }
    menu_named(m, t, layer, name, open)
}

/// How far back the Model menu's costs reach.
pub const COST_DAYS: i64 = 30;

/// The footnote under the Model menu: what the costs are (two lines, each short enough for the menu).
pub const COST_FOOTNOTE: [&str; 2] = ["Costs are what Claude Code reported, API-equivalent;", "a subscription isn't charged per run."];

/// The quiet second line of a model: your own average cost per run over the last 30 days, never a list price. Under three runs (or
/// three that reported a cost) it says so instead of a figure.
pub fn model_cost_line(m: Option<&neko_protocol::ModelUsage>) -> String {
    let Some((m, avg)) = m.and_then(|m| m.average_cost().map(|a| (m, a))) else {
        return "Not enough runs to say yet".to_owned();
    };
    let each = if avg < 0.005 { "Under $0.01".to_owned() } else { format!("About ${avg:.2}") };
    format!("{each} a run \u{b7} {}, last {COST_DAYS} days", neko_protocol::words::plural(m.sum.runs as usize, "run", "runs"))
}

/// A provider in a few words, for the Provider menu and Settings: its name and who makes it.
pub fn provider_line(runtime: &str) -> &'static str {
    match runtime {
        neko_protocol::accounts::CODEX => "Codex, from OpenAI",
        neko_protocol::accounts::GEMINI => "Gemini, from Google",
        _ => "Claude Code, from Anthropic",
    }
}

/// The family's runs in the costs the daemon sent, by the model's alias (`opus`).
fn costs_of<'a>(costs: &'a [neko_protocol::ModelUsage], id: &str) -> Option<&'a neko_protocol::ModelUsage> {
    costs.iter().find(|m| m.model == id)
}

/// The Model menu of a runtime that is not Claude: Default, then the models the CLI lists, each with its own sentence. No costs here:
/// Codex reports none, and Usage's comparison is Claude's.
fn other_model_parts(current: Option<&str>, models: &[neko_protocol::ModelChoice], runtime: &str) -> Vec<Part> {
    let mut parts = vec![Part::Row(row_of("chip-model-default", "Default", current.is_none(), std::rc::Rc::new(|s: &mut App| s.choose(|c| c.model = None))).description(format!("{}'s choice", neko_protocol::accounts::runtime_words(runtime))))];
    for m in models {
        let pick = m.id.clone();
        let mut r = row_of(&format!("chip-model-{}", m.id), &m.name, current == Some(m.id.as_str()), std::rc::Rc::new(move |s: &mut App| s.choose(|c| c.model = Some(pick.clone()))));
        if !m.line.is_empty() {
            r = r.description(m.line.clone());
        }
        parts.push(Part::Row(r));
    }
    parts
}

/// The Model menu: Default, then each model with its sentence and its measured cost under it, then Compare and the footnote.
fn model_parts(current: Option<&str>, costs: &[neko_protocol::ModelUsage]) -> Vec<Part> {
    let mut parts = vec![Part::Row(row_of("chip-model-default", "Default", current.is_none(), std::rc::Rc::new(|s: &mut App| s.choose(|c| c.model = None))).description("Claude Code's choice"))];
    for (id, words) in MODELS {
        let pick = (*id).to_owned();
        let mut r = row_of(&format!("chip-model-{id}"), words, current == Some(*id), std::rc::Rc::new(move |s: &mut App| s.choose(|c| c.model = Some(pick.clone()))));
        if let Some(line) = model_line(id) {
            r = r.description(line);
        }
        parts.push(Part::Row(r));
        parts.push(Part::Note(model_cost_line(costs_of(costs, id))));
    }
    parts.push(Part::Rule);
    let mut compare = DropdownMenuItem::new("Compare in Usage").key("chip-model-compare").on_select(|s: &mut App| s.compare_models());
    compare.checked = None;
    parts.push(Part::Row(compare));
    // One note of two short lines: as two notes each took the gap of a row between them.
    parts.push(Part::Note(COST_FOOTNOTE.join("\n")));
    parts
}

/// A model's name for the chip: Claude's alias words, else the name the runtime's own list gives it, else the id as it is.
fn self_name(s: &App, model: &str) -> String {
    s.model_name(model)
}

/// Every word the Model menu shows, for the tests.
#[cfg(test)]
fn model_menu_text(current: Option<&str>, costs: &[neko_protocol::ModelUsage]) -> String {
    let mut out = Vec::new();
    for p in model_parts(current, costs) {
        match p {
            Part::Row(r) => {
                out.push(r.label.clone());
                out.extend(r.description.clone());
            }
            Part::Note(n) => out.push(n),
            Part::Rule => {}
        }
    }
    out.join("\n")
}

fn open_press(key: &str) -> impl Fn(&mut App) + 'static {
    let chip = match key {
        "chip-model-menu" => Chip::Model,
        "chip-effort-menu" => Chip::Effort,
        "chip-recipe-menu" => Chip::Recipe,
        "chip-account-menu" => Chip::Account,
        _ => Chip::Access,
    };
    move |s: &mut App| {
        s.open_chip(chip);
    }
}

fn row_of(key: &str, label: &str, checked: bool, pick: Pick) -> DropdownMenuItem<App> {
    DropdownMenuItem::new(label.to_owned()).key(key.to_owned()).checked(checked).on_select(move |s: &mut App| pick(s))
}

/// The words each chip shows in full, in order: Recipe (where it is), Model, Effort (where the CLI has it), Access.
fn full_values(s: &App, subject: &Subject) -> Vec<String> {
    let mut v = Vec::new();
    if s.recipe_chip_shown() {
        v.push(s.recipe_shown().name().to_owned());
    }
    let own_default = subject.cat.filter(|_| subject.own).and_then(|c| c.model.clone());
    v.push(match (&subject.choices.model, own_default) {
        (Some(m), _) => s.model_name(m),
        (None, Some(m)) => s.model_name(&m),
        _ => "Default model".to_owned(),
    });
    if s.effort_supported() {
        v.push(subject.choices.effort.map_or("Default effort", effort_words).to_owned());
    }
    if s.accounts_many() {
        v.push(s.account_name(&s.chip_account(subject).0));
    }
    v.push(access_short(s.access_in(subject).0).to_owned());
    v
}

/// The room the content area has beside the sidebar, the card's insets and the pane (the composer's width before its own padding).
fn room(s: &App) -> f32 {
    s.width.map_or(f32::MAX, |w| w - s.frame_width() - if s.pane_visible() && !s.pane_is_sheet() { s.pane_width_shown() + 1.0 } else { 0.0 })
}

/// Whether the chips must show short values ("Opus", "High", "Ask", "Build+review") so that none is ever cut off: the full words
/// need more than the room the toolbar has (an estimate from the characters, with the `+`, the ring, the send mode and Send counted).
fn compact(s: &App, subject: &Subject) -> bool {
    let chips: f32 = full_values(s, subject).iter().map(|w| 40.0 + 7.4 * w.chars().count() as f32).sum();
    let others = 40.0 + 60.0 + 90.0 + 56.0 + 64.0;
    chips + others > room(s)
}

/// The three chips of the open thread, in one row for the composer's toolbar. None where the thread has no composer.
pub fn chips(s: &App, t: &Theme, layer: &mut Vec<El>) -> Option<El> {
    let subject = s.subject()?;
    let open = s.composer.chip_open;
    let mut group = row().key("thread-choices").gap(t.space.at(0.5)).center_y();
    let compact = compact(s, &subject);

    // Recipe: how the work is run, before the model it runs on.
    if s.recipe_chip_shown() {
        let shown = s.recipe_shown();
        let chosen = subject.choices.recipe.is_some();
        let help = format!("How this thread's work is run: {} (\u{2318}\u{21e7}R)", shown.sentence());
        let face_r = face(t, "chip-recipe", "Workflow", shown.name(), if compact { shown.short() } else { shown.name() }, chosen, help, open == Some(Chip::Recipe));
        let rows: Vec<DropdownMenuItem<App>> = neko_protocol::recipes::Recipe::ALL
            .iter()
            .map(|r| {
                let r = *r;
                row_of(&format!("chip-recipe-{}", r.key()), r.name(), shown == r, std::rc::Rc::new(move |s: &mut App| s.choose_recipe(r))).description(r.sentence())
            })
            .collect();
        group = group.child(menu(t, layer, "chip-recipe-menu", "Workflow", face_r, open == Some(Chip::Recipe), 560.0, rows));
    }

    // Model.
    let own_default = subject.cat.filter(|_| subject.own).and_then(|c| c.model.clone());
    let (model_shown, model_chosen) = match (&subject.choices.model, own_default) {
        (Some(m), _) => (self_name(s, m), true),
        (None, Some(m)) => (self_name(s, &m), false),
        _ => ("Default model".to_owned(), false),
    };
    let help = "The model for this thread's next message (⌘⇧M)".to_owned();
    let runtime = s.chip_runtime();
    let face_m = face_marked(t, "chip-model", "Model", &model_shown, if compact && !model_chosen && model_shown == "Default model" { "Model" } else { &model_shown }, model_chosen, help, open == Some(Chip::Model), Some(&runtime));
    let current = subject.choices.model.clone();
    let parts = match s.other_models() {
        Some(models) => other_model_parts(current.as_deref(), &models, &s.chip_runtime()),
        None => model_parts(current.as_deref(), &s.model_costs),
    };
    group = group.child(menu_parts(t, layer, "chip-model-menu", "Model", face_m, open == Some(Chip::Model), 290.0, parts));

    // Account, only with more than one: changed at any time; on a thread that has started, the next message goes on there from a summary.
    if s.accounts_many() {
        let (id, chosen) = s.chip_account(&subject);
        let name = s.account_name(&id);
        let started = s.account_started();
        let help = if s.providers_offered() { "The provider and account this thread's next message runs on" } else { "The Claude account this thread's next message runs on" }.to_owned();
        let account_runtime = s.account_runtime(&id);
        let face_a = face_marked(t, "chip-account", "Account", &name, &name, chosen, help, open == Some(Chip::Account), s.providers_offered().then_some(account_runtime.as_str()));
        let mut rows = Vec::new();
        for a in s.accounts.list.iter().filter(|a| s.account_offered(a)) {
            let pick = a.id.clone();
            let mut r = row_of(&format!("chip-account-{}", a.id), &s.account_name(&a.id), a.id == id, std::rc::Rc::new(move |s: &mut App| s.choose_account(&pick)));
            if a.signed_in == Some(false) {
                r = r.description("Not signed in");
            } else if s.providers_offered() {
                r = r.description(provider_line(&a.runtime));
            }
            rows.push(r);
        }
        let mut parts: Vec<Part> = rows.into_iter().map(Part::Row).collect();
        if started {
            parts.push(Part::Rule);
            parts.push(Part::Note("The next message goes on in this thread on that\naccount, from a summary of what was done so far.".to_owned()));
        }
        group = group.child(menu_parts(t, layer, "chip-account-menu", if s.providers_offered() { "Provider" } else { "Account" }, face_a, open == Some(Chip::Account), 300.0, parts));
    }

    // Effort, only where Claude Code has the flag.
    if s.effort_supported() {
        let shown = subject.choices.effort.map_or("Default effort", effort_words);
        let help = "How hard the agent thinks on this thread's next message (⌘⇧E)".to_owned();
        let face_e = face(t, "chip-effort", "Effort", shown, if compact && subject.choices.effort.is_none() { "Effort" } else { shown }, subject.choices.effort.is_some(), help, open == Some(Chip::Effort));
        let current = subject.choices.effort;
        let mut rows = vec![row_of("chip-effort-default", "Default", current.is_none(), std::rc::Rc::new(|s: &mut App| s.choose(|c| c.effort = None))).description("Claude Code's choice")];
        for e in [Effort::Low, Effort::Medium, Effort::High] {
            rows.push(row_of(&format!("chip-effort-{}", e.flag()), effort_words(e), current == Some(e), std::rc::Rc::new(move |s: &mut App| s.choose(|c| c.effort = Some(e)))).description(effort_line(e)));
        }
        group = group.child(menu(t, layer, "chip-effort-menu", "Effort", face_e, open == Some(Chip::Effort), 200.0, rows));
    }

    // Access.
    let (mode, chosen) = s.access_in(&subject);
    let settings = s.settings_access();
    let limit = s.limit_of(&subject);
    let help = format!("What the agent may do without asking, on this thread ({}) (⌘⇧A)", access_words(mode));
    let face_a = face(t, "chip-access", "Access", access_short(mode), if compact { access_tiny(mode) } else { access_short(mode) }, chosen, help, open == Some(Chip::Access));
    // "As in Settings" says what then applies: Settings' mode, or, when the thread's cat has less, the cat's (the chip, the tick and
    // the run's real mode agree).
    let applies = match &limit {
        Some((cap, who)) if cap.rank() < settings.rank() => format!("{} ({who}\u{2019}s limit)", access_words(*cap)),
        _ => access_words(settings).to_owned(),
    };
    let mut rows = vec![row_of("chip-access-as-settings", "As in Settings", !chosen, std::rc::Rc::new(|s: &mut App| s.choose(|c| c.access = None))).description(applies)];
    for m in [PermissionMode::Ask, PermissionMode::Follow, PermissionMode::Full] {
        let wider = limit.as_ref().filter(|(cap, _)| m.rank() > cap.rank());
        let mut r = row_of(&format!("chip-access-{}", access_key(m)), access_words(m), chosen && subject.choices.access == Some(m), std::rc::Rc::new(move |s: &mut App| s.choose(|c| c.access = Some(m))));
        r = r.description(access_line(m));
        if let Some((cap, who)) = wider {
            r = r.disabled(true).description(format!("{who} has \u{201c}{}\u{201d}", access_words(*cap)));
        }
        rows.push(r);
    }
    group = group.child(menu(t, layer, "chip-access-menu", "Access", face_a, open == Some(Chip::Access), 380.0, rows));
    Some(group)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn models_have_their_names_and_an_unknown_one_keeps_its_own() {
        assert_eq!(model_words("sonnet"), "Sonnet");
        assert_eq!(model_words("claude-opus-4-1"), "claude-opus-4-1");
    }

    #[test]
    fn every_menu_item_says_in_a_short_sentence_what_it_does() {
        let mut lines: Vec<&str> = MODELS.iter().map(|(id, _)| model_line(id).unwrap()).collect();
        lines.extend([Effort::Low, Effort::Medium, Effort::High].map(effort_line));
        lines.extend([PermissionMode::Ask, PermissionMode::Follow, PermissionMode::Full].map(access_line));
        for l in lines {
            assert!(l.split_whitespace().count() < 12 && l.ends_with('.'), "{l}");
        }
    }

    fn usage(model: &str, runs: u32, costed: u32, cost: Option<f64>) -> neko_protocol::ModelUsage {
        neko_protocol::ModelUsage { model: model.into(), sum: neko_protocol::UsageSum { runs, cost_usd: cost, api_equivalent: cost.is_some(), ..Default::default() }, costed_runs: costed }
    }

    #[test]
    fn a_models_line_is_your_average_with_the_run_count_or_says_there_are_too_few() {
        assert_eq!(model_cost_line(Some(&usage("sonnet", 23, 23, Some(0.92)))), "About $0.04 a run \u{b7} 23 runs, last 30 days");
        assert_eq!(model_cost_line(Some(&usage("opus", 3, 3, Some(1.5)))), "About $0.50 a run \u{b7} 3 runs, last 30 days");
        assert_eq!(model_cost_line(Some(&usage("opus", 2, 2, Some(1.5)))), "Not enough runs to say yet", "under three runs");
        assert_eq!(model_cost_line(None), "Not enough runs to say yet", "no run on this model");
        assert_eq!(model_cost_line(Some(&usage("haiku", 9, 2, Some(0.01)))), "Not enough runs to say yet", "nine runs, but only two said what they cost");
        assert_eq!(model_cost_line(Some(&usage("haiku", 9, 0, None))), "Not enough runs to say yet", "a cost nobody reported is not made up");
        assert_eq!(model_cost_line(Some(&usage("haiku", 10, 10, Some(0.01)))), "Under $0.01 a run \u{b7} 10 runs, last 30 days");
    }

    #[test]
    fn the_menu_has_the_sentences_the_costs_the_footnote_and_no_list_price() {
        let costs = [usage("sonnet", 23, 23, Some(0.92)), usage("opus", 2, 2, Some(0.8))];
        let said = model_menu_text(Some("sonnet"), &costs);
        for (id, _) in MODELS {
            assert!(said.contains(model_line(id).unwrap()), "{id}'s sentence stays: {said}");
        }
        assert!(said.contains("About $0.04 a run \u{b7} 23 runs, last 30 days"), "{said}");
        assert_eq!(said.matches("Not enough runs to say yet").count(), 2, "Opus (two runs) and Haiku (none): {said}");
        assert!(said.contains("Costs are what Claude Code reported, API-equivalent;\na subscription isn't charged per run."), "{said}");
        assert!(said.contains("Compare in Usage"), "{said}");
        for price_list in ["per 1M", "$/MTok", "/MTok", "per million", "1M tokens"] {
            assert!(!said.contains(price_list), "a list price ({price_list}) is never shown: {said}");
        }
        // Every dollar figure on the menu is one of the measured averages.
        let dollars = said.matches('$').count();
        assert_eq!(dollars, 1, "only the one measured average: {said}");
    }

    #[test]
    fn the_access_words_are_the_ones_settings_uses() {
        assert_eq!(access_words(PermissionMode::Ask), "Ask before risky steps");
        assert_eq!(access_words(PermissionMode::Follow), "Follow Claude Code's own rules");
        assert_eq!(access_words(PermissionMode::Full), "Full access");
    }
}
