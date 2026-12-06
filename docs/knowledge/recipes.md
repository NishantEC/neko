# Recipes and house rules (2026-12-06, protocol 52, store 36)

A **recipe** is how a thread's work is run. **House rules** are a few plain sentences Neko adds to every run's system prompt. Behaviour
from Pogon (its New task chip and its house rules); no code from Pogon's runner, the words are Neko's own (nothing needed `NOTICE`).
The daemon's side is `crates/neko-daemon/src/recipes.rs` (with hooks in `runs.rs`), the words are `neko_protocol::recipes`, the store's
keys `neko_core::recipes`, the app's `apps/neko/src/recipes.rs`, `recipes_view.rs` and the Recipe chip in `chips.rs`.

## The three recipes

| Recipe | The sentence | What happens |
| --- | --- | --- |
| **Just build** (default) | Claude works on it and stops. | Today's behaviour. |
| **Build, then review** | After Claude finishes, a second pass reviews the change and fixes what it finds. | A run the person started that ended well **with changed files** (the same test as checks: the tree against the run's start checkpoint) owes one more run in the same thread. It starts when the run lets go of its slot, after queued words and a check follow-up (those come first), and its message is the fixed `REVIEW_PROMPT`: read the diff, list problems, fix them, say "Reviewed: nothing to fix" if none. A quiet note says "Review pass: a second look at what changed." The prompt is never shown as the person's words. |
| **Plan, build, review** | Claude plans first and waits for your yes, then builds and reviews. | The thread's **first** run is in plan mode (the `/plan` path). Approving the plan is Claude Code's own `ExitPlanMode` answer (Needs you's plan card); the same run then builds, and the review follows as above. A later message in the thread is an ordinary build. |

The review pass is an ordinary run: Undo, Proof (the checks run after it as after any run, and the 3-try limit is `checks.md`'s alone),
Needs you and Stop all work. **A review pass is never reviewed**, nor is a run Neko started with words it wrote (a check's follow-up),
a wake, a kitten, a round's run or a crew thread's. The thread rests as Waiting, not Done, between the build run and its review.
A run that failed, was stopped, asked something, changed nothing or whose checks gave up owes no review. Queued words pre-empt an owed
review (the queued run decides afresh). **The owed review survives a restart:** it is a settings row, `review_owed:<thread>`, written when
the build run ends and taken when the review starts; at the daemon's start a thread that is still resting with the row gets its review
(`recipes::resume`, after `checks::resume`); one that is not resting any more loses the row.

## Where a recipe is chosen

- **The Recipe chip** (⌘⇧R, `chip-recipe` in `keymap.rs`) first among the composer's chips: on New thread, and in a thread before its first
  run (or one that has a recipe other than Just build, so it can be changed for the next run). Its menu lists the three, each with its
  sentence. On New thread it shows the project's default until one is chosen.
- **A thread's own** is `Task.choices.recipe` (column `tasks.recipe`), sent with `set_choices` (none leaves it as it was: a recipe is
  never cleared) or with `create_task`'s `choices`. A thread made with none gets its project's default; a chosen Just build stays.
- **A project's default for new threads**: the Project page's "Recipe for new threads" (a radio group), `get_project_recipe` and
  `set_project_recipe`, kept in the `settings` table as `recipe:<project>`. Just build until chosen.
- **Rounds** always just build: a round's thread is made with no recipe and never takes the project's default (no per-round recipe yet).
- **Narrow rows.** When the full chip words would not fit the room beside the sidebar and the pane (`chips::compact`), the chips show
  short values: "Build+review", "Model", "Effort", "Ask" / "Rules" / "Full", and a chosen model or effort as it is ("Sonnet", "High").
  The full name stays in the chip's accessible name ("Recipe: Plan, build, review") and its tooltip, and no chip is ever cut off
  (`apps/neko/tests/composer_layout.rs`, at 760, 1024 and 1280, pane open and closed).
- **The Overview** shows "Recipe" with the name and sentence for a thread that has one.

## House rules

Eight sentences (`neko_protocol::recipes::HOUSE_RULES`): say what you changed and why at the end; do not commit unless asked; do not
push; prefer small diffs; run the project's tests if you changed code and report the result honestly; ask with `ask_person` when truly
unsure; never print secrets; the project's CLAUDE.md and AGENTS.md take precedence. They go to **every** run (a thread's, a kitten's, a
review pass) in the one `--append-system-prompt` argument, first, before the cat's block and the kitten lines. Side questions (read-only
forks) do not get them.

Settings ▸ Agents & models ▸ House rules shows the exact text in a plain text area, with a switch (on by default), Save and "Reset to
Neko's text". `get_house_rules` and `set_house_rules {on, text?}` (a text of none, or Neko's own text, is Neko's again); kept in the
`settings` table (`house_rules`, `house_rules_text`), at most 4,000 characters. An empty text adds nothing. The change reaches the next run.

## Tests and QA

`crates/neko-daemon/tests/recipes.rs` (the sequences against the fake CLI: one review after changes and none after none, plan then
approval then build then review, project default, rounds, the `--append-system-prompt` argument with the switch and an edited text),
`apps/neko/tests/recipes.rs` (chip, menu, key, Project page, Overview, Settings), the rig scenario `recipes`, scenes `recipe-*`.
The fake CLI answers a review prompt as `review` ("Reviewed: nothing to fix"; `NEKO_FAKE_REVIEW_FIX` makes it fix a file) and has
`[fake:plan:edit]`.

## Not here yet

- A recipe for a round, and "Build, review, PR" (Pogon's recipes also open a pull request: `pull-requests.md` has the PR card by hand).
- The review pass has not been tried with the real CLI (no paid calls here); the prompt is the part to read there.
- "Edit automations" (Pogon's name): the recipes' words are fixed; only the house rules are editable.
