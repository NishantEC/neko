//! The composer's chips (docs/knowledge/composer.md, "The chips"; protocol 30): Model (with the effort inside its menu), Workflow and Access
//! for the thread in view.
//!
//! Each is quiet text with a small chevron, flat, no outline until it is open; each opens a small menu. ⌘⇧M opens the Model menu, ⌘⇧E
//! the same menu with its effort slider in focus, ⌘⇧A the Access menu.
//! A choice sticks to its thread and reaches its next run; a thread with no choice has Settings' access and the CLI's own model and
//! effort. Effort is shown only when the installed Claude Code lists an effort flag (the daemon reads its help). A thread in a cat's
//! clowder cannot be given more access than its cat: the wider rows are faint, with the reason, and the daemon refuses them too
//! (`escalation_denied`).

use neko_protocol::cats::MODELS;
use neko_protocol::{Choices, Effort, PermissionMode, Request, Task};
use rune::El;

use crate::state::{App, Asked};
use crate::ui::base::{Shape, Theme, glyph, paint_state, states};
use crate::ui::dropdown_menu::DropdownMenuItem;

#[path = "pill_composer.rs"]
pub mod pill;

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

/// What an effort level does, under its name in the Model menu (a level that is not chosen is "Auto": the CLI decides).
pub fn effort_line(e: Effort) -> &'static str {
    match e {
        Effort::Low => "Quick answers, light thinking.",
        Effort::Medium => "Thinks before bigger changes.",
        Effort::High => "Thinks longest; uses your limit faster.",
    }
}

/// The sentence for Auto: no level chosen, so the runtime decides for each message.
pub fn effort_auto_line(runtime_name: &str) -> String {
    format!("{runtime_name} decides for each message.")
}

/// The effort's names in the order of the slider's stops: Auto first, then each level.
pub const EFFORT_STOPS: [(Option<Effort>, &str); 4] = [(None, "Auto"), (Some(Effort::Low), "Low"), (Some(Effort::Medium), "Medium"), (Some(Effort::High), "High")];

/// The stop an effort choice sits at.
pub fn effort_stop(e: Option<Effort>) -> usize {
    EFFORT_STOPS.iter().position(|(x, _)| *x == e).unwrap_or(0)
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
        let was = self.composer.chip_open;
        let was_model = matches!(was, Some(Chip::Model | Chip::Account | Chip::Effort));
        // Model, Effort and Account are one menu: the chip closes it, whichever way it was opened; ⌘⇧E on an open Model menu moves to
        // its slider.
        self.composer.chip_open = match (was, chip) {
            (Some(open), c) if open == c => None,
            (Some(Chip::Model | Chip::Account | Chip::Effort), Chip::Model | Chip::Account) => None,
            (_, c) => Some(c),
        };
        if !was_model && self.model_menu_open() {
            self.composer.model_tab = None;
            self.composer.effort_sent = None;
            self.ask_model_costs();
        }
        true
    }

    /// The Model menu is open, however it was opened (its chip, ⌘⇧M, or ⌘⇧E with the slider in focus).
    pub fn model_menu_open(&self) -> bool {
        matches!(self.composer.chip_open, Some(Chip::Model | Chip::Account | Chip::Effort))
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
        self.choose_keeping_menu(change);
    }

    /// The same, with the menu left open: the effort slider changes a choice as the thumb moves.
    pub fn choose_keeping_menu(&mut self, change: impl FnOnce(&mut Choices)) {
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

    /// The effort slider chose a stop: sent when it differs from the last one sent (a drag passes over the same stop many frames), and
    /// shown at once, before the daemon says it.
    pub fn choose_effort(&mut self, effort: Option<Effort>) {
        let shown = self.composer.effort_sent.or_else(|| self.chip_choices().map(|c| c.effort));
        if shown == Some(effort) {
            return;
        }
        self.composer.effort_sent = Some(effort);
        self.choose_keeping_menu(|c| c.effort = effort);
    }

    /// "Sign in…" in the Model menu: Settings opens on Accounts with the sign-in terminal for this runtime's account.
    pub fn sign_in_from_menu(&mut self, account: &str) {
        self.composer.chip_open = None;
        self.open_settings();
        self.set_settings_page(crate::settings_view::Page::Accounts);
        self.start_sign_in(account);
    }

    /// The daemon refused a choice (`escalation_denied`, or a name it cannot use): said under the composer, in its words.
    pub fn choice_refused(&mut self, words: String) {
        self.say(words.clone(), false);
        self.notice = Some(words);
    }
}

type Pick = std::rc::Rc<dyn Fn(&mut App)>;

/// What the Model menu's rows come from: rows, and the rule before the footer.
enum Part {
    Row(DropdownMenuItem<App>),
    Rule,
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
    let mut parts = vec![Part::Row(row_of("chip-model-default", "Default", current.is_none(), std::rc::Rc::new(|s: &mut App| s.choose(|c| c.model = None))).hint(format!("{}'s choice", neko_protocol::accounts::runtime_words(runtime))))];
    for m in models {
        let pick = m.id.clone();
        let mut r = row_of(&format!("chip-model-{}", m.id), &m.name, current == Some(m.id.as_str()), std::rc::Rc::new(move |s: &mut App| s.choose(|c| c.model = Some(pick.clone()))));
        if !m.line.is_empty() {
            r = r.hint(m.line.clone());
        }
        parts.push(Part::Row(r));
    }
    parts
}

/// The Model menu: Default, then each model on one line, its sentence and measured cost said on hover and its average cost a run
/// quietly at the right when there are enough runs to say; then Compare, whose hover says what the costs are.
fn model_parts(current: Option<&str>, costs: &[neko_protocol::ModelUsage]) -> Vec<Part> {
    let mut parts = vec![Part::Row(row_of("chip-model-default", "Default", current.is_none(), std::rc::Rc::new(|s: &mut App| s.choose(|c| c.model = None))).hint("Claude Code's choice"))];
    for (id, words) in MODELS {
        let pick = (*id).to_owned();
        let used = costs_of(costs, id);
        let mut r = row_of(&format!("chip-model-{id}"), words, current == Some(*id), std::rc::Rc::new(move |s: &mut App| s.choose(|c| c.model = Some(pick.clone()))));
        r = r.hint(format!("{} {}.", model_line(id).unwrap_or_default(), model_cost_line(used)).trim().to_owned());
        if let Some(short) = model_cost_short(used) {
            r = r.trailing(short);
        }
        parts.push(Part::Row(r));
    }
    parts.push(Part::Rule);
    let mut compare = DropdownMenuItem::new("Compare in Usage").key("chip-model-compare").icon(&crate::ui::icons::ARROW_RIGHT).hint(COST_FOOTNOTE.join(" ")).on_select(|s: &mut App| s.compare_models());
    compare.checked = None;
    parts.push(Part::Row(compare));
    parts
}

/// A model's average cost a run in a few characters for the menu's right edge ("$0.42"), or nothing under three costed runs.
pub fn model_cost_short(m: Option<&neko_protocol::ModelUsage>) -> Option<String> {
    let avg = m.and_then(|m| m.average_cost())?;
    Some(if avg < 0.005 { "<$0.01".to_owned() } else { format!("${avg:.2}") })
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
                out.extend(r.hint.clone());
                out.extend(r.trailing.clone());
            }
            Part::Rule => {}
        }
    }
    out.join("\n")
}

fn row_of(key: &str, label: &str, checked: bool, pick: Pick) -> DropdownMenuItem<App> {
    DropdownMenuItem::new(label.to_owned()).key(key.to_owned()).checked(checked).on_select(move |s: &mut App| pick(s))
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
        assert!(said.contains("Costs are what Claude Code reported, API-equivalent; a subscription isn't charged per run."), "the footnote, said on Compare's hover: {said}");
        assert!(said.lines().any(|l| l == "$0.04"), "Sonnet's average a run at the row's right: {said}");
        assert!(!said.lines().any(|l| l == "$0.40"), "Opus has too few runs to show a figure: {said}");
        assert!(said.contains("Compare in Usage"), "{said}");
        for price_list in ["per 1M", "$/MTok", "/MTok", "per million", "1M tokens"] {
            assert!(!said.contains(price_list), "a list price ({price_list}) is never shown: {said}");
        }
        // Every dollar figure on the menu is one of the measured averages.
        let dollars = said.matches('$').count();
        assert_eq!(dollars, 2, "only the one measured average, at the row's right and in its hover: {said}");
    }

    #[test]
    fn the_access_words_are_the_ones_settings_uses() {
        assert_eq!(access_words(PermissionMode::Ask), "Ask before risky steps");
        assert_eq!(access_words(PermissionMode::Follow), "Follow Claude Code's own rules");
        assert_eq!(access_words(PermissionMode::Full), "Full access");
    }
}
