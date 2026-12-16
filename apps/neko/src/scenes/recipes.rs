//! The recipe scenes (docs/knowledge/recipes.md): the Recipe chip's menu on New thread and on a thread before its first run, the
//! Project page's default, the Overview's line, and Settings ▸ Agents & models ▸ House rules. Placeholder data only.

use neko_protocol::recipes::{HOUSE_RULES, HouseRules, Recipe};
use neko_protocol::{PermissionMode, TaskStatus};
use rune::TextEdit;

use crate::state::App;

/// New thread with the Recipe chip's menu open (Build, then review is the project's default, so it is ticked).
pub fn menu_new_thread(s: &mut App) {
    super::new_thread_folder(s);
    s.runtimes = Some(super::agents(true, PermissionMode::Follow));
    s.recipes.project.insert("ws_acme".into(), Recipe::BuildReview);
    s.composer.chip_open = Some(crate::chips::Chip::Recipe);
}

/// New thread with Plan, build, review chosen, the menu closed (the chip says it among the others).
pub fn chip_new_thread(s: &mut App) {
    super::new_thread_chips(s);
    s.new_thread.choices.recipe = Some(Recipe::PlanBuildReview);
}

/// A thread that has not run yet, with Build, then review: the chip is there, the menu open.
pub fn menu_thread(s: &mut App) {
    super::task_open(s);
    s.runtimes = Some(super::agents(true, PermissionMode::Follow));
    if let Some(t) = s.open.clone().and_then(|id| s.tasks.iter_mut().find(|t| t.id == id)) {
        t.status = TaskStatus::New;
        t.choices.recipe = Some(Recipe::BuildReview);
    }
    s.composer.chip_open = Some(crate::chips::Chip::Recipe);
}

/// The Project page, with Plan, build, review as the default for new threads.
pub fn project(s: &mut App) {
    super::projects::project_page(s);
    s.recipes.project.insert("ws_acme".into(), Recipe::PlanBuildReview);
}

/// The Overview names the recipe a thread ran in.
pub fn overview(s: &mut App) {
    super::pane_overview(s);
    if let Some(t) = s.open.clone().and_then(|id| s.tasks.iter_mut().find(|t| t.id == id)) {
        t.choices.recipe = Some(Recipe::BuildReview);
    }
}

/// Settings ▸ Agents & models: the house rules, on, Neko's own text.
pub fn house_rules(s: &mut App) {
    super::settings_agents(s);
    s.recipes.rules = Some(HouseRules::default());
    s.recipes.edit = TextEdit::new(HOUSE_RULES);
}

/// The same, edited and not yet saved.
pub fn house_rules_edited(s: &mut App) {
    house_rules(s);
    s.recipes.rules = Some(HouseRules { on: true, text: HOUSE_RULES.into(), edited: false });
    s.recipes.edit = TextEdit::new("Answer in plain words. Say what you changed and why at the end.");
}

/// A thread with every chip chosen as wide as they get and its pane open: the chips show short values so none is cut off.
pub fn chips_widest_pane(s: &mut App) {
    super::task_done(s);
    s.runtimes = Some(super::agents(true, PermissionMode::Follow));
    if let Some(t) = s.open.clone().and_then(|id| s.tasks.iter_mut().find(|t| t.id == id)) {
        t.choices = neko_protocol::Choices { model: Some("sonnet".into()), effort: Some(neko_protocol::Effort::Medium), access: Some(PermissionMode::Ask), recipe: Some(Recipe::PlanBuildReview), account: None };
    }
    if let Some(root) = s.pane_root() {
        s.pane.choice = Some(true);
        s.pane.tab.insert(root, crate::pane::Tab::Overview);
    }
}
