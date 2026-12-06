//! Recipes and house rules, the app's side (docs/knowledge/recipes.md): what a project's default is, the house rules as the daemon holds
//! them, and the choice the Recipe chip makes. Nothing here runs anything; every press is a request.

use std::collections::HashMap;

use neko_protocol::recipes::{HOUSE_RULES, HouseRules, Recipe};
use neko_protocol::{Reply, Request};
use rune::TextEdit;

use crate::state::{App, Asked};

/// What the app knows: each project's recipe for new threads, and the house rules with the text area's own state.
#[derive(Default)]
pub struct Recipes {
    pub project: HashMap<String, Recipe>,
    /// The house rules as the daemon last said (none until asked).
    pub rules: Option<HouseRules>,
    /// The text area under Settings ▸ Agents & models ▸ House rules.
    pub edit: TextEdit,
    /// Why the last change was refused, under the text area.
    pub error: Option<String>,
}

impl Recipes {
    /// The text differs from what the daemon holds.
    pub fn dirty(&self) -> bool {
        self.rules.as_ref().is_some_and(|r| r.text != self.edit.text)
    }
}

impl App {
    /// Asks for a project's recipe for new threads (its page opened, or New thread's project chosen).
    pub fn ask_project_recipe(&mut self, ws: &str) {
        if ws == neko_protocol::GENERAL {
            return;
        }
        if let Some(id) = self.send(Request::GetProjectRecipe { workspace: ws.to_owned() }) {
            self.asked.insert(id, Asked::Recipe);
        }
    }

    /// The Project page's choice.
    pub fn set_project_recipe(&mut self, ws: &str, recipe: Recipe) {
        if let Some(id) = self.send(Request::SetProjectRecipe { workspace: ws.to_owned(), recipe: Some(recipe) }) {
            self.asked.insert(id, Asked::Recipe);
        }
    }

    /// The project's recipe for new threads, Just build until the daemon says otherwise.
    pub fn project_recipe(&self, ws: &str) -> Recipe {
        self.recipes.project.get(ws).copied().unwrap_or_default()
    }

    /// The recipe the Recipe chip shows: the open thread's own, or New thread's choice, else the project's default.
    pub fn recipe_shown(&self) -> Recipe {
        match self.open_task() {
            Some(t) => t.choices.recipe.unwrap_or_default(),
            None => self.new_thread.choices.recipe.unwrap_or_else(|| self.project_recipe(&self.workspace)),
        }
    }

    /// Asks for the house rules (Settings opened).
    pub fn ask_house_rules(&mut self) {
        if let Some(id) = self.send(Request::GetHouseRules) {
            self.asked.insert(id, Asked::Recipe);
        }
    }

    fn house_request(&mut self, on: bool, text: Option<String>) {
        self.recipes.error = None;
        if let Some(id) = self.send(Request::SetHouseRules { on, text }) {
            self.asked.insert(id, Asked::Recipe);
        }
    }

    /// The switch: on or off, the text as it stands (the person's own, if they edited it).
    pub fn set_house_rules_on(&mut self, on: bool) {
        let text = self.recipes.rules.as_ref().filter(|r| r.edited).map(|r| r.text.clone());
        self.house_request(on, text);
    }

    /// Save: the text area's words are the rules from the next run on. Neko's own text, typed back, is Neko's text again.
    pub fn save_house_rules(&mut self) {
        let on = self.recipes.rules.as_ref().is_none_or(|r| r.on);
        let text = self.recipes.edit.text.clone();
        self.house_request(on, Some(text));
    }

    /// "Reset to Neko's text".
    pub fn reset_house_rules(&mut self) {
        let on = self.recipes.rules.as_ref().is_none_or(|r| r.on);
        self.house_request(on, None);
        self.recipes.edit = TextEdit::new(HOUSE_RULES);
    }

    /// Replies about recipes and house rules. True when it was one.
    pub(crate) fn recipes_reply(&mut self, asked: &Option<Asked>, reply: &Reply) -> bool {
        match (asked, reply) {
            (_, Reply::ProjectRecipe { workspace, recipe }) => {
                self.recipes.project.insert(workspace.clone(), *recipe);
                true
            }
            (_, Reply::HouseRules { rules }) => {
                // The text area follows the daemon unless the person is in the middle of typing something else.
                if !self.recipes.dirty() || self.recipes.rules.is_none() {
                    self.recipes.edit = TextEdit::new(&rules.text);
                }
                self.recipes.rules = Some(rules.clone());
                true
            }
            (Some(Asked::Recipe), Reply::Error { message, .. }) => {
                self.recipes.error = Some(message.clone());
                true
            }
            _ => false,
        }
    }

    /// The Recipe chip's choice: kept for New thread's first message, or sent for the open thread's next run.
    pub fn choose_recipe(&mut self, recipe: Recipe) {
        self.choose(move |c| c.recipe = Some(recipe));
    }
}
