//! Recipes and house rules (docs/knowledge/recipes.md): how a thread's work is run, and the sentences added to every run.
//!
//! A recipe is read when a run starts and when it ends. **Build, then review**: a run the person started that ended well with changed
//! files owes one more run in the same thread, started when the run lets go of its slot (after queued words and a check follow-up, which
//! come first), whose message is the fixed review prompt. **Plan, build, review**: the thread's first run is in plan mode; the plan's
//! approval is Claude Code's own `ExitPlanMode` answer, after which the same run builds, and the review follows as above. The review
//! pass is an ordinary run: Undo, Proof, Needs you and the checks work as for any other, and a review pass is never reviewed.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use neko_core::Place;
use neko_protocol::recipes::{REVIEW_PROMPT, Recipe};
use neko_protocol::{ErrorCode, Reply, Request, RunId, Task, TaskId, Tone};

use crate::server::{Shared, lock};

/// Which run next is a review pass (in memory: it lasts from the start of that run to its beginning). Which threads *owe* one is a
/// settings row (`review_owed:<thread>`), so a daemon that stops between the build run and its review starts it at the next start.
#[derive(Default)]
pub struct Owing {
    reviewing: Mutex<HashSet<TaskId>>,
}

/// The recipe a thread runs with (Just build for a thread that chose none).
pub fn recipe_of(shared: &Shared, task: &TaskId) -> Recipe {
    lock(&shared.core).store.get_task(task).ok().flatten().and_then(|t| t.choices.recipe).unwrap_or_default()
}

/// Whether this run is one the person's words (or Neko's own start of a thread they made) began: only those are reviewed. A wake, a
/// kitten, a round's run, a crew thread its Cattain started, and a run Neko started with words it wrote (a check's, the review's) are not.
pub fn is_build_run(task: &Task, words: Option<&str>, wake: bool, shown: bool) -> bool {
    shown && !wake && task.subagent.is_none() && !crate::runs::started_by_neko(task, words, false)
}

/// At a run's start: whether it is the review pass (the mark is taken).
pub fn take_review_mark(shared: &Shared, task: &TaskId) -> bool {
    lock(&shared.runs.owing.reviewing).remove(task)
}

/// Whether a thread's first run is a plan: its recipe says so, the run is a build run, and no run came before it.
pub fn plans_first(shared: &Shared, task: &Task, build_run: bool, first_run: bool) -> bool {
    build_run && first_run && recipe_of(shared, &task.id).plans()
}

/// A run ended well with changed files and the thread's recipe reviews: the review is owed. Called inside the run's own finish, so the
/// thread rests ("Waiting") instead of showing Done for a moment. Returns whether one is owed.
pub fn owe(shared: &Shared, task: &Task, owner: &TaskId, place: &Place, run: &RunId) -> bool {
    if !recipe_of(shared, &task.id).reviews() || shared.stopping.load(std::sync::atomic::Ordering::SeqCst) {
        return false;
    }
    if !crate::checks::run_changed(shared, owner, place, run) {
        return false;
    }
    lock(&shared.core).store.set_review_owed(&task.id.0, true).is_ok()
}

/// A run starts: nothing is owed from before.
pub fn clear(shared: &Shared, task: &TaskId) {
    let _ = lock(&shared.core).store.set_review_owed(&task.0, false);
}

/// When a run has been released: starts the review it owes, if any. True when a run started.
pub fn after_run(shared: &Arc<Shared>, task: &TaskId) -> bool {
    if shared.stopping.load(std::sync::atomic::Ordering::SeqCst) {
        return false;
    }
    if !lock(&shared.core).store.set_review_owed(&task.0, false).unwrap_or(false) {
        return false;
    }
    let Some(t) = lock(&shared.core).store.get_task(task).ok().flatten() else { return false };
    let mut core = lock(&shared.core);
    if let Ok(outs) = neko_core::conductor::standalone_notice(&mut core, &t, Tone::Info, "Review pass: a second look at what changed.".to_owned(), None, None) {
        drop(core);
        crate::runs::push(shared, task, outs, None);
    }
    lock(&shared.runs.owing.reviewing).insert(task.clone());
    match crate::runs::start_shown(shared, t, REVIEW_PROMPT.to_owned()) {
        Ok(_) => true,
        Err(_) => {
            // Nothing started (a run began meanwhile): the mark must not leak onto that run's successor.
            lock(&shared.runs.owing.reviewing).remove(task);
            let still = lock(&shared.runs.active).contains_key(task);
            if !still {
                let mut core = lock(&shared.core);
                let now = core.now();
                if let Ok((t, rev)) = core.store.set_task_status(task, neko_protocol::TaskStatus::Done, now) {
                    drop(core);
                    shared.broadcast(&neko_protocol::ServerMessage::Event { revision: rev, change: neko_protocol::Change::TaskUpdated { task: t } });
                }
            }
            false
        }
    }
}

/// At the daemon's start: a thread that was owed its review pass when the last daemon stopped gets it now. A thread that is not
/// resting any more (the person wrote to it, it was removed) is not owed one.
pub fn resume(shared: &Arc<Shared>) {
    // Bound first: the lock must not be held while a review starts.
    let owed = lock(&shared.core).store.reviews_owed().unwrap_or_default();
    for task in owed {
        let task = TaskId(task);
        let resting = lock(&shared.core).store.get_task(&task).ok().flatten().is_some_and(|t| t.status == neko_protocol::TaskStatus::Waiting);
        if resting {
            // `after_run` takes the mark and starts the run.
            let _ = lock(&shared.core).store.set_review_owed(&task.0, true);
            after_run(shared, &task);
        } else {
            clear(shared, &task);
        }
    }
}

/// What the run is told besides the person's words: the house rules (on unless the person switched them off), then the rest.
pub fn instructions(shared: &Shared, rest: Option<String>) -> Option<String> {
    let rules = lock(&shared.core).store.house_rules().unwrap_or_default();
    match (rules.for_run().map(str::to_owned), rest) {
        (Some(r), Some(rest)) if !rest.is_empty() => Some(format!("{r}\n\n{rest}")),
        (Some(r), _) => Some(r),
        (None, rest) => rest,
    }
}

/// The requests about recipes and house rules. None: not one of them.
pub fn quick(shared: &Arc<Shared>, request: &Request) -> Option<Reply> {
    match request {
        Request::GetProjectRecipe { workspace } => Some(project(shared, workspace)),
        Request::SetProjectRecipe { workspace, recipe } => {
            if !matches!(lock(&shared.core).store.get_workspace(workspace), Ok(Some(_))) {
                return Some(Reply::error(ErrorCode::NotFound, "There is no such project."));
            }
            if let Err(e) = lock(&shared.core).store.set_project_recipe(workspace, recipe.unwrap_or_default()) {
                return Some(Reply::error(ErrorCode::Internal, e.to_string()));
            }
            Some(project(shared, workspace))
        }
        Request::GetHouseRules => Some(rules(shared)),
        Request::SetHouseRules { on, text } => {
            if text.as_deref().is_some_and(|t| t.chars().count() > neko_protocol::recipes::HOUSE_RULES_MAX) {
                return Some(Reply::error(ErrorCode::BadRequest, format!("House rules may be {} characters at most.", neko_protocol::recipes::HOUSE_RULES_MAX)));
            }
            if let Err(e) = lock(&shared.core).store.set_house_rules(*on, text.as_deref()) {
                return Some(Reply::error(ErrorCode::Internal, e.to_string()));
            }
            Some(rules(shared))
        }
        _ => None,
    }
}

fn project(shared: &Shared, workspace: &str) -> Reply {
    match lock(&shared.core).store.project_recipe(workspace) {
        Ok(recipe) => Reply::ProjectRecipe { workspace: workspace.to_owned(), recipe },
        Err(e) => Reply::error(ErrorCode::Internal, e.to_string()),
    }
}

fn rules(shared: &Shared) -> Reply {
    match lock(&shared.core).store.house_rules() {
        Ok(rules) => Reply::HouseRules { rules },
        Err(e) => Reply::error(ErrorCode::Internal, e.to_string()),
    }
}

/// The default recipe of a thread a person makes in `workspace`: the project's, none when it is Just build.
pub fn default_for_new(shared: &Shared, workspace: &str) -> Option<Recipe> {
    Some(lock(&shared.core).store.project_recipe(workspace).unwrap_or_default()).filter(|r| *r != Recipe::JustBuild)
}
