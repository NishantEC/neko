//! Recipes and house rules (docs/knowledge/recipes.md, protocol 52): how a thread's run goes, and the few plain sentences Neko adds
//! to every run's system prompt. The words are written here once so the daemon, the screens and the tests say the same thing.

use serde::{Deserialize, Serialize};

/// How a thread's work is run. A thread with none chosen runs as [`Recipe::JustBuild`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Recipe {
    /// The agent works on it and stops.
    #[default]
    JustBuild,
    /// After a run that changed files, a second run in the same thread reviews the change and fixes what it finds.
    BuildReview,
    /// The first run is in plan mode and waits for the plan's approval; the same run then builds, and the review pass follows.
    PlanBuildReview,
}

impl Recipe {
    pub const ALL: [Recipe; 3] = [Recipe::JustBuild, Recipe::BuildReview, Recipe::PlanBuildReview];

    /// The recipe's name, as the chip and its menu say it.
    pub fn name(self) -> &'static str {
        match self {
            Recipe::JustBuild => "Just build",
            Recipe::BuildReview => "Build, then review",
            Recipe::PlanBuildReview => "Plan, build, review",
        }
    }

    /// The name in a few letters, for a chip with little room (the full name is its tooltip and accessible name).
    pub fn short(self) -> &'static str {
        match self {
            Recipe::JustBuild => "Build",
            Recipe::BuildReview => "Build+review",
            Recipe::PlanBuildReview => "Plan+review",
        }
    }

    /// The one sentence under the name.
    pub fn sentence(self) -> &'static str {
        match self {
            Recipe::JustBuild => "Claude works on it and stops.",
            Recipe::BuildReview => "After Claude finishes, a second pass reviews the change and fixes what it finds.",
            Recipe::PlanBuildReview => "Claude plans first and waits for your yes, then builds and reviews.",
        }
    }

    /// A short word for a key or an id.
    pub fn key(self) -> &'static str {
        match self {
            Recipe::JustBuild => "just-build",
            Recipe::BuildReview => "build-review",
            Recipe::PlanBuildReview => "plan-build-review",
        }
    }

    /// Whether a run that ends with changes is followed by a review pass.
    pub fn reviews(self) -> bool {
        self != Recipe::JustBuild
    }

    /// Whether the thread's first run is a plan the person approves.
    pub fn plans(self) -> bool {
        self == Recipe::PlanBuildReview
    }
}

/// The message of the review pass, fixed. A review that finds nothing says [`REVIEWED_CLEAN`].
pub const REVIEW_PROMPT: &str = "Review pass. Read the diff of what you just changed (git diff, including new files). List any problems you find: bugs, missed cases, unclear names, leftovers and anything that does not do what was asked. Then fix them. If you find nothing to fix, change nothing and say exactly \"Reviewed: nothing to fix\". Otherwise end with what you fixed and why.";

/// What a review that found nothing says.
pub const REVIEWED_CLEAN: &str = "Reviewed: nothing to fix";

/// Neko's house rules: eight plain sentences added to every run's system prompt.
pub const HOUSE_RULES: &str = "House rules from Neko, for every run: at the end, say what you changed and why. Do not commit unless you are asked to. Do not push. Prefer small diffs. If you changed code, run the project's tests and report the result honestly, including a failure. When you are truly unsure, ask with ask_person instead of guessing. Never print secrets such as keys, tokens or passwords. The project's CLAUDE.md and AGENTS.md take precedence over these rules.";

/// The longest house-rules text the person may keep.
pub const HOUSE_RULES_MAX: usize = 4000;

/// Settings ▸ Agents & models ▸ House rules, as the daemon holds it (answers `get_house_rules` and `set_house_rules`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HouseRules {
    /// Added to every run. On unless the person switched it off.
    pub on: bool,
    /// The text a run gets: the person's own when they edited it, else Neko's.
    pub text: String,
    /// The person's own text is in use (so "Reset to Neko's text" has something to do).
    #[serde(default)]
    pub edited: bool,
}

impl Default for HouseRules {
    fn default() -> Self {
        HouseRules { on: true, text: HOUSE_RULES.to_owned(), edited: false }
    }
}

impl HouseRules {
    /// The text to hand a run, none when the rules are off or empty.
    pub fn for_run(&self) -> Option<&str> {
        Some(self.text.trim()).filter(|t| self.on && !t.is_empty())
    }
}
