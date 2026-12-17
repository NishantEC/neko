//! Recipes and house rules on scenes (docs/knowledge/recipes.md): the Recipe chip on New thread and in a thread before its first run,
//! its menu and key, the project's default, the Overview's line and Settings ▸ Agents & models ▸ House rules. What the daemon does with
//! them is checked against a real daemon in `crates/neko-daemon/tests/recipes.rs`.

mod support;
use neko_app::state::App;
use neko_protocol::recipes::Recipe;
use rune::{Key, Mods, Runtime};
use support::*;

fn scene(name: &str) -> fn(&mut App) {
    scenes().iter().find(|s| s.0 == name).unwrap_or_else(|| panic!("no scene {name}")).1
}

fn has_key(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key))
}

fn label_of(rt: &Runtime<App>, key: &str) -> String {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.label).unwrap_or_default()
}

#[test]
fn new_thread_has_a_workflow_in_its_plus_menu_that_names_the_projects_default_and_its_menu_has_three_recipes() {
    let mut rt = runtime((1200.0, 800.0), false, scene("new-thread-chips"));
    assert_eq!(label_of(&rt, "reply-attach"), "Attach files, and settings: workflow Just build");
    click(&mut rt, "reply-attach");
    settle(&mut rt);
    for r in Recipe::ALL {
        assert!(has_key(&rt, &format!("chip-recipe-{}", r.key())), "{}", r.name());
        let said: Vec<String> = rt.elements().into_iter().flat_map(|e| [e.label, e.text]).flatten().collect();
        assert!(said.iter().any(|w| w.contains(r.sentence())), "{} with its sentence: {said:?}", r.name());
    }
    // A choice is New thread's own, kept for the first message.
    rt.update(|s, _| s.choose_recipe(Recipe::BuildReview));
    settle(&mut rt);
    assert_eq!(rt.state.new_thread.choices.recipe, Some(Recipe::BuildReview));
    assert_eq!(label_of(&rt, "reply-attach"), "Attach files, and settings: workflow Build, then review");
    // With nothing chosen the chip shows the project's default.
    let mut rt = runtime((1200.0, 800.0), false, scene("recipe-menu-new-thread"));
    rt.update(|s, _| s.composer.chip_open = None);
    settle(&mut rt);
    assert_eq!(label_of(&rt, "reply-attach"), "Attach files, and settings: workflow Build, then review");
}

#[test]
fn the_key_opens_the_recipe_menu() {
    let mut rt = runtime((1200.0, 800.0), false, scene("new-thread-chips"));
    press(&mut rt, Key::Command('r'), Mods { cmd: true, shift: true, ..Mods::default() });
    settle(&mut rt);
    assert!(has_key(&rt, "chip-recipe-just-build"));
}

#[test]
fn a_thread_shows_the_workflow_before_its_first_run_and_a_finished_one_with_no_recipe_does_not() {
    let rt = runtime((1200.0, 800.0), false, scene("recipe-menu-thread"));
    assert_eq!(label_of(&rt, "reply-attach"), "Attach files, and settings: workflow Build, then review");
    assert!(has_key(&rt, "chip-recipe-plan-build-review"));
    let rt = runtime((1200.0, 800.0), false, scene("composer-idle"));
    assert!(!label_of(&rt, "reply-attach").contains("workflow"), "a thread that has run, with no workflow: the + says none");
    assert!(!has_key(&rt, "chip-recipe-just-build"));
    assert!(has_key(&rt, "chip-model"));
}

#[test]
fn the_project_page_offers_the_default_and_the_overview_names_the_recipe() {
    let rt = runtime((1200.0, 800.0), false, scene("recipe-project"));
    assert!(has_key(&rt, "project-recipe"));
    assert!(has_key(&rt, "project-recipe-choice"));
    let rt = runtime((1200.0, 800.0), false, scene("recipe-overview"));
    assert!(label_of(&rt, "pane-recipe-line").starts_with("Workflow: Build, then review."));
}

#[test]
fn settings_show_the_house_rules_text_with_a_switch_and_save_and_reset_follow_the_edit() {
    let rt = runtime((1200.0, 1400.0), false, scene("recipe-house-rules"));
    assert!(has_key(&rt, "settings-house-rules-on") && has_key(&rt, "settings-house-rules-text"));
    assert!(!rt.state.recipes.dirty(), "Neko's text as it stands");
    let rt = runtime((1200.0, 1400.0), false, scene("recipe-house-rules-edited"));
    assert!(rt.state.recipes.dirty(), "an edit not yet saved");
    assert!(has_key(&rt, "settings-house-rules-save") && has_key(&rt, "settings-house-rules-reset"));
}
