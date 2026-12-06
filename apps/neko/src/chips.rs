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

/// Which chip's menu is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chip {
    Model,
    Effort,
    Access,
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

    /// Whether the installed Claude Code takes an effort flag (its help lists one).
    pub fn effort_supported(&self) -> bool {
        self.runtimes.as_ref().is_some_and(|(list, s)| list.iter().find(|r| r.id == s.runtime).is_some_and(|r| r.effort))
    }

    /// The access Settings gives a thread that chose none.
    fn settings_access(&self) -> PermissionMode {
        self.runtimes.as_ref().map(|(_, s)| s.permission_mode).unwrap_or_default()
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
        if !self.chips_shown() || (chip == Chip::Effort && !self.effort_supported()) || (chip == Chip::Recipe && !self.recipe_chip_shown()) {
            return false;
        }
        self.composer.mode_open = false;
        self.composer.chip_open = if self.composer.chip_open == Some(chip) { None } else { Some(chip) };
        true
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
    let h = t.control.sm;
    let f = row().key(key.to_owned()).role("button").label(format!("{name}: {value}")).help(help).expanded(open).focusable(true).h(h).px(t.space.at(2.0)).gap(t.space.at(1.0)).center_y().radius(Radius::fit(t.radius.md, h)).round_as(t);
    let mat = if open { &t.mat.outline } else { &t.mat.ghost };
    paint_state(f, mat, states(None, false, false))
        .child(text(shown.to_owned()).font(t.ty.sm).color(if chosen { t.ink() } else { t.ink_muted() }).truncate().max_w(190.0).min_w(0.0).a11y_hidden())
        .child(glyph(&crate::ui::icons::CHEVRON_DOWN, t.control.icon_sm, t.ink_faint()))
}

type Pick = std::rc::Rc<dyn Fn(&mut App)>;

fn menu(t: &Theme, layer: &mut Vec<El>, key: &str, name: &str, trigger: El, open: bool, width: f32, rows: Vec<DropdownMenuItem<App>>) -> El {
    let mut m = DropdownMenu::new(key).trigger(trigger.on_press(open_press(key))).open(open).min_width(width).on_close(|s: &mut App| s.composer.chip_open = None).label(name.to_owned());
    for r in rows {
        m = m.item(r);
    }
    menu_named(m, t, layer, name, open)
}

fn open_press(key: &str) -> impl Fn(&mut App) + 'static {
    let chip = match key {
        "chip-model-menu" => Chip::Model,
        "chip-effort-menu" => Chip::Effort,
        "chip-recipe-menu" => Chip::Recipe,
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
        (Some(m), _) => model_words(m),
        (None, Some(m)) => model_words(&m),
        _ => "Default model".to_owned(),
    });
    if s.effort_supported() {
        v.push(subject.choices.effort.map_or("Default effort", effort_words).to_owned());
    }
    v.push(access_short(s.access_in(subject).0).to_owned());
    v
}

/// The room the content area has beside the sidebar and the pane (the composer's width before its own padding).
fn room(s: &App) -> f32 {
    s.width.map_or(f32::MAX, |w| w - if s.sidebar_shown() { crate::sidebar::outer_width() + 1.0 } else { 0.0 } - if s.pane_visible() && !s.pane_is_sheet() { s.pane_width_shown() + 1.0 } else { 0.0 })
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
        let face_r = face(t, "chip-recipe", "Recipe", shown.name(), if compact { shown.short() } else { shown.name() }, chosen, help, open == Some(Chip::Recipe));
        let rows: Vec<DropdownMenuItem<App>> = neko_protocol::recipes::Recipe::ALL
            .iter()
            .map(|r| {
                let r = *r;
                row_of(&format!("chip-recipe-{}", r.key()), r.name(), shown == r, std::rc::Rc::new(move |s: &mut App| s.choose_recipe(r))).description(r.sentence())
            })
            .collect();
        group = group.child(menu(t, layer, "chip-recipe-menu", "Recipe", face_r, open == Some(Chip::Recipe), 560.0, rows));
    }

    // Model.
    let own_default = subject.cat.filter(|_| subject.own).and_then(|c| c.model.clone());
    let (model_shown, model_chosen) = match (&subject.choices.model, own_default) {
        (Some(m), _) => (model_words(m), true),
        (None, Some(m)) => (model_words(&m), false),
        _ => ("Default model".to_owned(), false),
    };
    let help = "The model for this thread's next message (⌘⇧M)".to_owned();
    let face_m = face(t, "chip-model", "Model", &model_shown, if compact && !model_chosen && model_shown == "Default model" { "Model" } else { &model_shown }, model_chosen, help, open == Some(Chip::Model));
    let current = subject.choices.model.clone();
    let mut rows = vec![row_of("chip-model-default", "Default", current.is_none(), std::rc::Rc::new(|s: &mut App| s.choose(|c| c.model = None))).description("Claude Code's choice")];
    for (id, words) in MODELS {
        let pick = (*id).to_owned();
        let mut r = row_of(&format!("chip-model-{id}"), words, current.as_deref() == Some(*id), std::rc::Rc::new(move |s: &mut App| s.choose(|c| c.model = Some(pick.clone()))));
        if let Some(line) = model_line(id) {
            r = r.description(line);
        }
        rows.push(r);
    }
    group = group.child(menu(t, layer, "chip-model-menu", "Model", face_m, open == Some(Chip::Model), 200.0, rows));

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

    #[test]
    fn the_access_words_are_the_ones_settings_uses() {
        assert_eq!(access_words(PermissionMode::Ask), "Ask before risky steps");
        assert_eq!(access_words(PermissionMode::Follow), "Follow Claude Code's own rules");
        assert_eq!(access_words(PermissionMode::Full), "Full access");
    }
}
