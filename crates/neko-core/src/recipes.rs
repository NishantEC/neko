//! What the store keeps about recipes and house rules (docs/knowledge/recipes.md). Both live in the `settings` table: a project's recipe
//! for new threads under `recipe:<project>`, the house rules under `house_rules` and `house_rules_text`. No table, no migration.

use neko_protocol::recipes::{HOUSE_RULES, HouseRules, Recipe};
use rusqlite::OptionalExtension;

use crate::store::{Store, StoreError};

impl Store {
    fn recipe_key(workspace: &str) -> String {
        format!("recipe:{workspace}")
    }

    /// A project's recipe for new threads: Just build until the person chose another.
    pub fn project_recipe(&self, workspace: &str) -> Result<Recipe, StoreError> {
        let v: Option<String> = self.conn.query_row("SELECT value FROM settings WHERE key = ?1", [Self::recipe_key(workspace)], |r| r.get(0)).optional()?;
        Ok(v.and_then(|v| serde_json::from_str(&format!("\"{v}\"")).ok()).unwrap_or_default())
    }

    pub fn set_project_recipe(&mut self, workspace: &str, recipe: Recipe) -> Result<(), StoreError> {
        let word = serde_json::to_string(&recipe).unwrap_or_default().trim_matches('"').to_owned();
        self.conn.execute("INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = ?2", rusqlite::params![Self::recipe_key(workspace), word])?;
        Ok(())
    }

    /// The house rules: on, with Neko's text, until the person changed them.
    pub fn house_rules(&self) -> Result<HouseRules, StoreError> {
        let get = |k: &str| -> Result<Option<String>, StoreError> { Ok(self.conn.query_row("SELECT value FROM settings WHERE key = ?1", [k], |r| r.get(0)).optional()?) };
        let on = get("house_rules")?.is_none_or(|v| v != "no");
        let own = get("house_rules_text")?;
        Ok(match own {
            Some(text) => HouseRules { on, text, edited: true },
            None => HouseRules { on, text: HOUSE_RULES.to_owned(), edited: false },
        })
    }

    /// Switches the house rules and stores their text; a text of none (or Neko's own text) puts Neko's back.
    pub fn set_house_rules(&mut self, on: bool, text: Option<&str>) -> Result<(), StoreError> {
        let tx = self.conn.transaction()?;
        tx.execute("INSERT INTO settings (key, value) VALUES ('house_rules', ?1) ON CONFLICT(key) DO UPDATE SET value = ?1", [if on { "yes" } else { "no" }])?;
        match text.map(str::trim).filter(|t| *t != HOUSE_RULES) {
            Some(t) => {
                tx.execute("INSERT INTO settings (key, value) VALUES ('house_rules_text', ?1) ON CONFLICT(key) DO UPDATE SET value = ?1", [t])?;
            }
            None => {
                tx.execute("DELETE FROM settings WHERE key = 'house_rules_text'", [])?;
            }
        }
        tx.commit()?;
        Ok(())
    }
}
