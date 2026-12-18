//! Recipes and house rules, drawn (docs/knowledge/recipes.md): the Project page's "Recipe for new threads", the thread Overview's line
//! on the recipe it ran in, and Settings ▸ Agents & models ▸ House rules (the exact text, a switch, a plain text area, Reset).

use neko_protocol::TaskId;
use neko_protocol::recipes::{HOUSE_RULES, Recipe};
use neko_protocol::Workspace;
use rune::{El, row, text};
use rune_ui_style::{ButtonVariant, Size};

use crate::pane_view::section;
use crate::state::App;
use crate::ui::base::Theme;
use crate::ui::button::Button;
use crate::ui::radio_group::RadioGroup;
use crate::ui::textarea::Textarea;

/// The Project page's section: three recipes, each with its sentence; the choice is the default of the project's next new thread.
pub fn project_section(s: &App, t: &Theme, w: &Workspace) -> El {
    let key = "project-recipe";
    let current = s.project_recipe(&w.id);
    let options: Vec<(&str, Option<&str>)> = Recipe::ALL.iter().map(|r| (r.name(), Some(r.sentence()))).collect();
    let ws = w.id.clone();
    let radio = RadioGroup::<App>::new("project-recipe-choice", "Workflow for new threads", &options, Recipe::ALL.iter().position(|r| *r == current))
        .on_change(move |s: &mut App, i| {
            if let Some(r) = Recipe::ALL.get(i) {
                s.set_project_recipe(&ws, *r);
            }
        })
        .build(t);
    let about = text("New threads in this project start with it. A thread's own Workflow chip, under its box, chooses for that thread; schedules always just build.").key("project-recipe-about").font(t.ty.sm).color(t.ink_faint()).wrap().min_w(0.0);
    section(t, key, "Workflow for new threads", None, vec![radio, about])
}

/// The Overview's line: the recipe the thread was started with (nothing for a thread that never chose one: it just builds).
pub fn overview(s: &App, t: &Theme, root: &TaskId) -> Option<El> {
    let task = s.tasks.iter().find(|x| &x.id == root)?;
    let r = task.choices.recipe?;
    let line = row().key("pane-recipe-line").role("note").label(format!("Workflow: {}. {}", r.name(), r.sentence())).w_full().gap(t.space.at(2.0)).child(text(r.name()).font(t.ty.sm).color(t.ink()).a11y_hidden()).child(text(r.sentence()).font(t.ty.sm).color(t.ink_muted()).wrap().min_w(0.0).shrink().a11y_hidden());
    Some(section(t, "pane-recipe", "Workflow", None, vec![line]))
}

/// Settings ▸ Agents & models ▸ House rules.
pub fn house_rules(s: &App, t: &Theme) -> El {
    use crate::settings_view::look::{Group, Row, footnote};
    let about = "Neko adds these few sentences to every run's system prompt. The project's own CLAUDE.md and AGENTS.md win over them. Edit them if you like; the new text goes with the next run.";
    let mut g = Group::new("settings-house-rules", "House rules").foot(footnote(t, "settings-house-rules-words", about));
    let Some(rules) = &s.recipes.rules else {
        return g.row(Row::new("settings-house-loading-row", &crate::ui::icons::FILE_TEXT, "Reading the house rules\u{2026}").build(t).role("status")).build(t);
    };
    let on = rules.on;
    let sw = crate::settings_view::look::switch(t, "settings-house-rules-on", "Add the house rules to every run", None, on, false, move |s: &mut App| s.set_house_rules_on(!on));
    g = g.row(Row::new("settings-house-rules-on-row", &crate::ui::icons::FILE_TEXT, "Add the house rules to every run").control(sw).build(t));
    let area = Textarea::new("settings-house-rules-text", &s.recipes.edit, |s: &mut App| &mut s.recipes.edit).name("House rules text").rows(5, 12).disabled(!on).build(t);
    let mut actions = row().gap(t.space.at(2.0)).center_y();
    let dirty = s.recipes.dirty();
    actions = actions.child(Button::<App>::new("settings-house-rules-save", "Save").variant(ButtonVariant::Secondary).size(Size::Sm).disabled(!dirty).on_press(|s: &mut App| s.save_house_rules()).build(t));
    if rules.edited || s.recipes.edit.text != HOUSE_RULES {
        actions = actions.child(Button::<App>::new("settings-house-rules-reset", "Reset to Neko\u{2019}s text").variant(ButtonVariant::Ghost).size(Size::Sm).on_press(|s: &mut App| s.reset_house_rules()).build(t));
    }
    let state = if !on {
        "Off: runs get no house rules."
    } else if rules.edited {
        "On, with your own text."
    } else {
        "On, with Neko\u{2019}s text."
    };
    let mut edit = Row::new("settings-house-rules-edit-row", &crate::icons::PENCIL, "House rules text").below(area).below(actions);
    if let Some(e) = &s.recipes.error {
        edit = edit.below(text(e.clone()).key("settings-house-rules-error").role("alert").font(t.ty.xs).color(t.c.danger.fg).wrap().min_w(0.0));
    }
    edit = edit.desc(state);
    g.row(edit.build(t)).build(t)
}
