# The store (S1, 2026-11-26)

`crates/neko-core`. (Version 27 is what a chat channel keeps (`channels.md`); version 26 is the Outbox's draft cards and sent ledger; version 25 is the switch of each bundled plugin (the browser); version 24 is CLOWDER.md and Claude Code's own cards; version 23 is a thread's own choices (model, effort, access); version 22 is a run's commit count; version 21 is the permission gate; version 20 is timers and watches; version 19 is a cat's clowder; version 18 is a cat made by asking; version 17 is cats; version 16 is questions going up; version 15 is kittens' place, order and drafts; version 14 is search; version 13 is pin, settle and archive.) (The right pane, protocol 15, changed nothing here: the pane's open state is the app's prefs, its overview is derived from checkpoints.) SQLite through `rusqlite` with the `bundled` feature, at `<data>/neko.sqlite3`.

## Records

- Version 33 (approvals in words; protocol 44) adds `permissions.always_words` and `permissions.never` (what the card said about "Always allow" and why none was offered, kept as asked; NULL for an older row, read back from its rule) and `permissions.rule_removed_ms` (when the person took an "always" rule away; such a row no longer applies: `permissions.md`).
- Version 32 (snooze; protocol 43) adds `tasks.snoozed_until_ms` (when a snoozed thread comes back; NULL: not snoozed) and `tasks.snooze_back` (1 from the moment it came back until the person opens it: the row's "Back from snooze"). Nothing that exists is either. The setting "Settle threads a day after they're done" is one more row in `settings` (`settle_after_done`, `yes` or `no`), read as off when absent, so it needs no migration. The wake time is worked out by the daemon with the scheduler's clock and handed in (`threads.md`, "Snooze").
- Version 31 (project servers; protocol 40) adds `plugins.project` (a workspace id, NULL for every plugin that is not from a project's `.mcp.json`: `plugins.md`).

- `workspaces (id, name, created_ms, folder, removed_ms, position)`. General is id `default` with no folder, made at first open.
  Version 4 (workspaces) adds the folder (unique, links resolved), when it was removed and its place in the sidebar. Its
  migration renames the default row General and makes one workspace per folder tasks were made in (its id from its oldest
  task's, so no clock or randomness is needed), moving those tasks into it; tasks with no folder stay in General.
  See `workspaces.md`.
- `tasks (id, workspace_id, words, title, status, created_ms)`. `words` are the person's words exactly as sent (whitespace and
  all). `title` is the first line with words, spaces collapsed, cut at a word before 80 characters. `status` is the newest run's: `new`, `working`, `needs_you`, `done`,
  `failed`, `stopped`, `interrupted`.
- Version 2 (S1) adds where a task works, `runs`, `usage`, `parts`, `permissions` and `settings`: see `transcript.md`.
- Version 5 (undo) adds `checkpoints (id, task_id, run_id, kind, place, work, shadow, ref, commit_id, tree, head, files, bytes,
  took_ms, made_ms, state)`: one row per checkpoint (`start`, `end`, `before_undo`, `before_redo`; kept in the `repo` or a
  `shadow` repository; `kept` or `removed`), and on `runs` where its undo stands: `undo_state`, `undo_why`, `undo_files`,
  `undo_added`, `undo_removed`, `undo_committed`. Removing a task removes its rows. See `undo.md`.
- Version 6 (cats) adds `cats (id, name, name_key, face, purpose, rules, previous_rules, rules_saved_ms, workspace_id, created_ms,
  retired_ms)` (`name_key` is the name without case, unique), `cat_id` on `tasks`, and `cat_id` and `rules_hash` on `runs`. Its
  migration makes the starter cats when there are tasks and gives each task one, oldest first, by the least-busy rule. (A store with
  no cats got the starters at open until version 37; a new store has none now, and version 37 retires the starters nobody used.) See `cats.md`.
- Version 7 (rounds) adds `rounds (id, name, words, cat_id, workspace_id, schedule, enabled, anchor_ms, cursor_ms, fail_streak,
  brake_note, created_ms, changed_ms)` (`schedule` is the protocol's JSON; `cursor_ms` is the last due time dealt with),
  `round_runs (id, round_id, due_ms, at_ms, kind, task_id, reason, ended)` (the last 50 per round; removed with the round), and on
  `tasks` `round_id`, `round_due_ms`, `round_name`. The pause is `settings.rounds_paused`. A due time's task, history line and
  cursor are one transaction. See `rounds.md`.
- Version 8 (plugins) adds `plugins (id, name, name_key, kind, folder, manifest, digest, approved_digest, approved_manifest, approved_ms,
  declined_digest, enabled, access_mode, access_cats, last_check, problem, created_ms, changed_ms, manifest_ms)` (`manifest` is the
  manifest's JSON; `digest` its SHA-256; the approved columns are what the person approved, kept when the manifest changes so the
  difference can be shown; `access_cats` is a JSON list of cat ids; `manifest_ms` is when the manifest became what it is, which is how
  long a plugin has waited) and `plugin_values (plugin_id, key, value, secret)` (a secret's row holds no value: it says the secret is set,
  and the secret is in the Keychain; removed with its plugin). Approval is worked out from the digests, never stored. Its events
  (`plugin_added`, `plugin_approved`, …, `plugin_setting`) carry names, digests and keys, never a value. See `plugins.md`.
- Version 9 (threads) adds `last_read_ms`, `activity_ms` and `latest_line` on `tasks`. Its migration reads every task as read as of its last run (or its creation) and fills `latest_line` from the newest agent words. `thread_status`, `needs_you` and `failure_line` are never stored: `Store::derived` works them out each time a task is read (`threads.md`). Events `task_read` and `task_unread` record a change of `last_read_ms`; a part of the agent's words updates `latest_line` and `activity_ms` in its own transaction.
- Version 10 (kittens) adds to `tasks` the columns `parent_id`, `sub_number` and `root_id` (all null for a thread; indexed where set) and
  `wakes (id, task_id, subagent_id, status, summary, files, branch, state, created_ms, delivered_ms)`: one row per report of a kitten
  that ended, `pending` until it was put in front of the thread's agent, then `delivered`, or `discarded` when the thread was stopped.
  A report is stored once (a kitten that ended with none gets one at the next start). `own_mcp` is a `settings` row. Events:
  `task_created` carries the kitten's number; `wake_created`, `wake_delivered`, `wake_discarded`. See `subagents.md`.
- Version 12 (steer, queue, interrupt; protocol 16) adds `queued (id, task_id, words, kind, at_ms)`: the messages waiting above a thread's composer, `kind` `queued`, `steered` or `interrupting` (`composer.md`), in the order of the table's rowid. A thread's rows go with it (`remove_task`); a stop settles them (steered rows are dropped, an interrupt that never went through becomes `queued`). Events: `queued`, `queued_changed`, `queued_left` (with the reason: read, sent, sent now, discarded, run ended, daemon stopped). `Settings.queue_first` is a `settings` row (`queue_first`, `yes`/`no`).
- Version 11 (new thread) adds `tasks.in_folder` and `tasks.from_branch` (work in the project's own folder with no worktree; the local branch a worktree starts from). `cat_id` was already nullable: no data changes and old tasks keep their cat, but nothing assigns one to a new task any more (`cats.md`, `threads.md`).
- Version 29 (core loop, deep slice 2; protocol 36, additive) adds `runs.undo_extra` (JSON: how many generated files a run added, `generated`, and its newest commit, `head`: short id and subject; NULL for a run recorded before). `undo_files`, `undo_added` and `undo_removed` count only what `git status` would show, generated files apart.
- Version 30 (core loop, deep slice 5; protocol 38, additive) adds `tasks.neko_acted` (0 or 1): 1 while the newest thing in the thread is Neko's own commit, landing or undo, set with its note line and cleared by any status change or new agent words, so the row says what Neko did last even after a stopped, failed or interrupted run. Nothing that exists has it set.
- Version 28 (Email, Lane B2; protocol 36) adds `email_settings`, one row: the address, the IMAP and SMTP hosts (Gmail's by default), the ids of the cats that may use Email (none at first) and the last check. The app password is never here: it is in the Keychain. The switch is `bundled_plugins`. See `email.md`.
- Version 27 (channels, Lane C; protocol 35) adds `channels` (a channel's bot, its one paired chat, how far its updates were read, its morning cursor) and `channel_messages` (each message sent about a Needs you item, so a button or a reply finds it; its words are kept only while it is open). The bot's token is never here: it is in the Keychain. Version 26 is a step that changes nothing, kept for the Outbox. See `channels.md`.
- Version 25 (the browser plugin, Lane D; protocol 33) adds `bundled_plugins` (`name`, `enabled`, `changed_ms`): the switch of a plugin that ships inside Neko. No row is made until the person turns one on, so every bundled plugin is off. Only `browser` has one. See `browser.md`.
- Version 24 (roast fix batch 6: the owner's words, Needs you one truth; protocol 31) renames a cat's CREW.md to CLOWDER.md in `cattain_files`, `cattain_file_history` and `cattain_proposals` and in a transcript's `rules_changed` parts (the file on disk is renamed the next time Neko looks at the cat's folder; a CREW.md found beside CLOWDER.md becomes the cat's proposal and goes), and adds `permissions.person` (JSON: the plan or the questions of Claude Code's own `ExitPlanMode` or `AskUserQuestion`, for its card; NULL for every other request).
- Version 26 (the Outbox, `outbox.md`; protocol 34) adds `permissions.draft` (JSON: the plugin, the tool, the exact input and when an old draft expires, for a draft card; NULL for every other request) and the `sent` ledger: a row for each thing Neko sent because the person pressed Send (id, when, the thread and its title, the cat's name, the plugin, the tool, a line saying what, the input as sent, whether it was edited and what the cat drafted). Triggers refuse any change or delete of a ledger row: it is written by Neko and never altered.
- Version 23 (a thread's own model, effort and access, S15a; protocol 30) adds `tasks.model`, `tasks.effort` (`low`, `medium`, `high`) and `tasks.access` (`ask`, `follow`, `full`), all NULL: the CLI's own model and effort, and Settings' mode. Every thread that exists has made no choice. `set_choices` writes the three at once and logs `task_choices`. A kitten's `access` is set when `start_subagent` names one. See `composer.md`, "The chips".
- Version 22 (a run's commit count, roast fix batch 8; protocol 29; S15a's is 23) adds `runs.undo_commits` (how many commits a run made on its branch; NULL for a run recorded before). The merge card and the Land row store nothing of their own: the card is a part (`kitten_merge`, JSON), the row is derived from git.
- Version 21 (the permission gate; protocol 27) adds `cats.away` (the mode for runs Neko starts by itself, none: the default) and
  `cats.may_start_in` (a JSON list of workspace ids, `[]`), the table `cattain_proposals (cat_id, name, content, asked_ms)` (a
  cat's proposed RULES.md or CLOWDER.md, one per file) and `cattain_file_history (seq, cat_id, name, content, by, at_ms)` (every
  version of those files that was in use). Events: `cat_away`, `cat_projects`, `cattain_proposal`, `cattain_proposal_applied`,
  `cattain_proposal_discarded`, `cattain_proposal_dropped`. Permissions are unchanged: an "always" rule that names several programs
  is stored as one `rule` with the rules apart by new lines, and a thread's rules are read with its kittens'.
- Version 20 (timers and watches; protocol 25) adds the table `waits` (a row per timer or watch: `task_id`, `kind` `timer`, `files` or
  `command`, `note`, `at_ms`, `until_ms`, `paths` as JSON, `root` (the folder they are read against), `command`, `every_ms`, `state`
  (`active`, `fired`, `ended`, `stopped`, `skipped`), `created_ms`, `ended_ms`, `end_reason`, `checked_ms`, `last_exit`, `fired_ms`),
  to `wakes` `title` and `at_ms` (a wake's own title and time, for a timer, a watch or a round; `kind` may now be `timer`, `watch` or
  `round`, `subagent_id` then the thread itself and `about` the wait or round), and `rounds.standing`; a round of nobody's has an empty
  `cat_id`. Nothing that exists waits, and every round is its cat's and starts threads. Events: `wait_set`, `wait_fired`, `wait_stopped`,
  `wait_ended`, `wait_skipped`, `timer_wake_created`, `watch_wake_created`, `round_wake_created`, and `part_moved` (steered words moved to
  where the agent read them, `composer.md`). See `waits.md`.
- Version 19 (a cat runs its clowder; protocol 23) adds `tasks.started_by` (the cat whose agent started the thread with `start_crew_thread`), and to `wakes` `kind` (`subagent`, the default, or `crew`: a clowder thread's turn end or request, waking its cat; `subagent_id` is then the clowder thread) and `about` (the permission a `needs_you` clowder wake is about, so each request wakes its cat once). Every thread that exists was started by the person or a round, and every wake is a kitten's. Events: `crew_wake_created` beside `wake_created`. See `cats.md`, "The clowder".
- Version 18 (a cat made by asking; protocol 22) adds `cats.made_in`: the thread whose agent made the cat with Neko's `make_cattain`. None of the cats that exist has one. Events: `cat_added` carries `made_in` for such a cat; `cattain_file_seeded` is its first RULES.md (no previous version). "Agents may make cats" was a `settings` row, `cattains_by_hand` (`yes`/`no`; absent read as on), ignored since version 37. See `cats.md`, "Made by asking".
- Version 17 (cats; protocol 21) adds `cats.thread_id`, `cats.model`, `cats.access` and `tasks.cattain`, and `cattain_files (cat_id, name, content, previous, changed_ms)`: what Neko last saw of each of a cat's four files and the version before it (the files themselves are on disk in `<data>/cattains/<id>/`). The migration writes each cat's rules to its RULES.md (with their previous version) and its CLOWDER.md, and empty NOTES.md and DIGEST.md; it makes no thread (`cats.md`). Events: `cattain_file_saved`, `cattain_file_restored`, `cattain_file_changed` (the cat wrote it), `cat_model`, `cat_access`. The folders and files are made when the store opens (`Core::ensure_cattains`), so `Core` knows its data folder (the store's own).
- Version 16 (questions go up; protocol 20) adds `runs.ask` (JSON `{to, text, chain, unanswered}`: the question a run put with Neko's tools) and, on `wakes`, `run_id` (the kitten's run a report is about: a kitten resumed with an answer reports again, once per run), `question` and `question_chain`. The migration gives every report already made the id of its kitten's newest run, so none is made twice. Event: `run_asked`. A kitten's question (`SubagentOf.question`) is derived on read, not stored.
- Version 15 (kittens' place, order and drafts; protocol 19) adds `tasks.sub_placement` (`own_copy`, else null), `sub_after` (the sibling's number), `sub_draft` (0 no, 1 a draft, 2 a discarded one) and `sub_branch` (the branch the copy will have). Every kitten that exists works in its parent's folder as before. Events: `draft_started`, `draft_discarded`, `draft_edited`. A discarded draft is stopped and leaves no report (`ended_without_wake` skips it).
- Version 13 (pin, settle, archive; protocol 17) adds `tasks.pinned_ms`, `settled_ms` and `archived_ms` (null: not; else when). Nothing that exists is any of them. Events: `task_pinned`, `task_unpinned`, `task_settled`, `task_unsettled`, `task_archived`, `task_unarchived`. A run starting clears `settled_ms` and `archived_ms` and a run's end or the agent's words clear `settled_ms`, in the same transaction (`records.rs`); `Store::auto_settle` is the week's housekeeping (`shelf.rs`). An archived task is left out of `needs::derive` and its `needs_you` flag is false.
- Version 14 (search; protocol 18) adds two FTS5 tables, `find_titles(title, words)` (a task's title and its first words) and `find_words(text)` (the text of every `person` and `agent` part), each row numbered with the rowid of the row it indexes, filled by the migration from what exists and kept by triggers on `tasks` and `parts` in the same transaction as the change (insert, update, delete; `json_extract` reads the part's `text`). And the index `tasks_by_activity`. Tool output, thinking and notices are not indexed. Both SQLite's FTS5 and JSON are in the bundled build. A reader that only reads opens the file with `Store::open_reader`. See `search.md`.
- The Briefing (protocol 10) adds **no table and no migration**: where the person last read it, the morning switch and time and the morning's cursor are `settings` rows (`briefing_read_ms`, `briefing_morning_on`, `briefing_morning_at`, `briefing_morning_cursor_ms`). The store stayed at version 7 for it (plugins made the eighth migration). See `briefing.md`.
- `events (seq, at_ms, workspace_id, subject, kind, data)`. One row per change, in the same transaction as the change.
  `seq` is the revision the daemon pushes. Triggers refuse `UPDATE` and `DELETE` on it.

Ids are `task_` and 26 base-32 characters: 48 bits of time, 80 random bits (the ULID layout). They sort by time.

## Rules

- One row per entity, never one big JSON row. The earlier project rewrote megabytes on every tick that way.
- A write touches only the rows it changes.
- No clock and no randomness inside logic. `Core` is handed a `Clock` and an `Ids`; tests use `FixedClock` and `SequentialIds`.
- WAL, `synchronous=NORMAL`, `foreign_keys=ON`, `busy_timeout` 5 s, `journal_size_limit` 8 MB. The daemon checkpoints
  (`TRUNCATE`) at a clean shutdown.
- Migrations: `user_version` counts the migrations run; each runs in its own transaction. A migration is SQL, or SQL then a
  step in code (version 4 reads folders on disk). `Store::open_at` stops at an older version, so a test can build a store as an
  older Neko left it. A store from a newer Neko (a higher
  version) is refused, not touched.
- Two connections on one file see each other's writes (tested).

## Tests

`crates/neko-core/tests/workspaces.rs`: the migration from version 3, adding, renaming, removing, a missing folder, locating,
reordering, the tidy rule on real repositories. `crates/neko-core/tests/store.rs`: create and list, refusals, reopen, migration and the newer-version refusal, the migration to
version 5 with a run from version 4, the append-only log, two connections. `crates/neko-core/tests/cats.rs`: the migration to
version 6 from a version-5 store made in the test. `crates/neko-core/tests/rounds.rs`: the scheduler's logic with time handed in, and the migration to version 7 from a version-6 store made in the test. `crates/neko-core/tests/plugins.rs`: the migration to version 8 from a version-7 store made in the test, and the rest of plugins' logic (`plugins.md`). `crates/neko-core/tests/threads.rs`: unread, the latest line, the status, the flag and the migration to version 9 from a version-8 store made in the test. `crates/neko-core/tests/subagents.rs`: kittens' numbering, reports and the migration to version 10 from a version-9 store made in the test (`subagents.md`). `crates/neko-core/tests/threads.rs` also holds the migration to version 11 from a version-10 store made in the test. `crates/neko-core/tests/briefing.rs`: the Briefing's logic, and a store made before it (no briefing rows) opening with its defaults.

Version 34 (usage you can read at a glance: `usage.md`): `usage.cache_write_tokens` (what a run wrote to the prompt cache; NULL for a run recorded before) and the table `limits` (the newest report of each limit window Claude Code gave).

Version 35 (side questions and forks: `side-and-fork.md`; protocol 51): the table `forks`, one row for each forked thread until it is gone: the thread and run it was made from, the conversation its first run forks (`session`; NULL for a fork that began from a summary), the summary or note put before the person's first words (`context`), whether it began from a summary, and when; and the table `side_usage`, one row for each side question that reported usage (its thread, when, the tokens by kind, the cost and the pricing), so the Usage page counts it.

Version 36 (recipes: `recipes.md`; protocol 52): `tasks.recipe`, a thread's recipe (`just_build`, `build_review`, `plan_build_review`; NULL is Just build). A project's recipe for new threads and the house rules are rows of `settings` (`recipe:<project>`, `house_rules`, `house_rules_text`): no table.
Version 37 (the new model of cats: `cats.md`; protocol 56): no table changes. The starter cats (miso, mochi, tofu) of an older store that nobody used are retired: unchanged since they were made, with no clowder thread, no word or run in their own thread, no round and no file written or proposed. A starter with any work stays as it is. A new store makes no cats at all. The `settings` row `cattains_by_hand` ("Threads may make cats") is no longer read or written; a stored value is ignored.

Version 38 (stress test, 2026-12-13): two indexes, no table changes. `parts_by_run (run_id, kind, seq)`: the Briefing reads each finished run's final words by its run, and a restart closes a cut-off run's open parts by it. `parts_by_kind (kind, seq)`: Needs you reads the suggestion cards (`cat_suggestion`) and kittens' merge cards (`kitten_merge`) by kind on every change. Without them each was a scan of every part: the Briefing of a store with 2,000 threads took 4.9 s in a debug build. `crates/neko-core/tests/store.rs` checks the plans.

Version 39 (Claude accounts, 2026-12-16; protocol 57): `accounts` (id, name, unique lowercase name, `runtime` (`claude`; the runtime the account logs in to), the runtime's config folder or NULL, created; the `default` row is seeded and has no folder, meaning Claude Code's own `~/.claude`), `tasks.account` (NULL until a thread's first run pins one; every thread that already ran is pinned to `default`), `runs.account` (the account each run used, so a later run on another account starts a session of its own instead of `--resume`; every run that already ran is `default`) and `limits` rebuilt with the key `(account, kind)`, the old rows moved to `default`. A cat's and a project's own account are `settings` rows (`account:cat:<id>`, `account:project:<id>`). See [accounts](accounts.md).

Version 40 (Codex, 2026-12-17; protocol 58): one `accounts` row, `codex-default` (runtime `codex`, no folder, meaning Codex's own `~/.codex`), added next to `default`; an account the person had already named "codex" is renamed first so the unique name is free. No new column: `accounts.runtime` (version 39) already says which CLI an account signs in to, and a thread's runtime follows from its account. See [codex](codex.md).

Version 41 (Gemini CLI, 2026-12-17; protocol 59): one `accounts` row, `gemini-default` (runtime `gemini`, no folder, meaning Gemini CLI's own `~/.gemini`), added next to `default` and `codex-default`; an account the person had already named "gemini" is renamed first so the unique name is free. No new column. See [gemini](gemini.md).
