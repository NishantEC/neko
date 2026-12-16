//! The SQLite store (docs/knowledge/store.md): one row per entity, and an append-only event row for every change.
//!
//! The earlier project kept everything in one JSON row and rewrote megabytes on every tick. Here a write touches only the rows it
//! changes, in one transaction with the event that records it. The event log is append-only: triggers refuse an update or delete.

use std::path::Path;

use neko_protocol::{SubagentOf, Task, TaskId, TaskRound, TaskStatus};
use rusqlite::{Connection, OptionalExtension, params};

use crate::title::short_title;

/// The id of General, the built-in workspace with no folder (`neko_protocol::GENERAL`).
pub const DEFAULT_WORKSPACE: &str = neko_protocol::GENERAL;

/// One migration: SQL, or SQL then a step that needs code (reading folders on disk).
enum Migration {
    Sql(&'static str),
    Then(&'static str, fn(&rusqlite::Transaction<'_>) -> rusqlite::Result<()>),
}

/// Each migration, in order: the store's `user_version` is how many have run.
const MIGRATIONS: &[Migration] = &[
    // 1: workspaces, tasks and the event log.
    Migration::Sql("CREATE TABLE workspaces (
        id TEXT PRIMARY KEY,
        name TEXT NOT NULL,
        created_ms INTEGER NOT NULL
    );
    CREATE TABLE tasks (
        id TEXT PRIMARY KEY,
        workspace_id TEXT NOT NULL REFERENCES workspaces(id),
        words TEXT NOT NULL,
        title TEXT NOT NULL,
        status TEXT NOT NULL,
        created_ms INTEGER NOT NULL
    );
    CREATE INDEX tasks_by_workspace ON tasks(workspace_id, created_ms DESC);
    CREATE TABLE events (
        seq INTEGER PRIMARY KEY AUTOINCREMENT,
        at_ms INTEGER NOT NULL,
        workspace_id TEXT NOT NULL,
        subject TEXT NOT NULL,
        kind TEXT NOT NULL,
        data TEXT NOT NULL
    );
    CREATE TRIGGER events_no_update BEFORE UPDATE ON events BEGIN SELECT RAISE(ABORT, 'events are append-only'); END;
    CREATE TRIGGER events_no_delete BEFORE DELETE ON events BEGIN SELECT RAISE(ABORT, 'events are append-only'); END;"),
    // 2: tasks run (S1). Where a task works, its runs, the transcript's parts, permission requests, each run's usage, settings.
    Migration::Sql("ALTER TABLE tasks ADD COLUMN folder TEXT;
    ALTER TABLE tasks ADD COLUMN workdir TEXT;
    ALTER TABLE tasks ADD COLUMN branch TEXT;
    ALTER TABLE tasks ADD COLUMN base_commit TEXT;
    ALTER TABLE tasks ADD COLUMN repo TEXT;
    ALTER TABLE tasks ADD COLUMN plain INTEGER NOT NULL DEFAULT 0;
    CREATE TABLE runs (
        id TEXT PRIMARY KEY,
        task_id TEXT NOT NULL REFERENCES tasks(id),
        runtime TEXT NOT NULL,
        model TEXT,
        status TEXT NOT NULL,
        started_ms INTEGER NOT NULL,
        ended_ms INTEGER,
        session TEXT,
        workdir TEXT NOT NULL,
        branch TEXT,
        reason TEXT,
        files INTEGER,
        added INTEGER,
        removed INTEGER
    );
    CREATE INDEX runs_by_task ON runs(task_id, started_ms);
    CREATE INDEX runs_by_status ON runs(status);
    CREATE TABLE usage (
        run_id TEXT PRIMARY KEY REFERENCES runs(id),
        input_tokens INTEGER NOT NULL,
        output_tokens INTEGER NOT NULL,
        cached_tokens INTEGER NOT NULL,
        cost_usd REAL,
        model TEXT,
        pricing TEXT NOT NULL,
        reported_by TEXT NOT NULL
    );
    CREATE TABLE parts (
        id TEXT PRIMARY KEY,
        task_id TEXT NOT NULL REFERENCES tasks(id),
        run_id TEXT,
        seq INTEGER NOT NULL,
        kind TEXT NOT NULL,
        body TEXT NOT NULL,
        at_ms INTEGER NOT NULL,
        ended_ms INTEGER
    );
    CREATE UNIQUE INDEX parts_by_task ON parts(task_id, seq);
    CREATE TABLE permissions (
        id TEXT PRIMARY KEY,
        task_id TEXT NOT NULL REFERENCES tasks(id),
        run_id TEXT NOT NULL,
        tool TEXT NOT NULL,
        title TEXT NOT NULL,
        why TEXT NOT NULL,
        detail TEXT NOT NULL,
        destructive INTEGER NOT NULL,
        rule TEXT NOT NULL,
        state TEXT NOT NULL,
        asked_ms INTEGER NOT NULL,
        answered_ms INTEGER
    );
    CREATE INDEX permissions_by_task ON permissions(task_id, asked_ms);
    CREATE TABLE settings (
        key TEXT PRIMARY KEY,
        value TEXT NOT NULL
    );"),
    // 3: how full the conversation's context was at a run's last call, and the model's window, as reported.
    Migration::Sql("ALTER TABLE usage ADD COLUMN context_tokens INTEGER;
    ALTER TABLE usage ADD COLUMN context_window INTEGER;"),
    // 4: workspaces (docs/knowledge/workspaces.md). The default row becomes General; each folder tasks were made in becomes a
    // workspace of its own, and those tasks move into it.
    Migration::Then(
        "ALTER TABLE workspaces ADD COLUMN folder TEXT;
        ALTER TABLE workspaces ADD COLUMN removed_ms INTEGER;
        ALTER TABLE workspaces ADD COLUMN position INTEGER NOT NULL DEFAULT 0;
        UPDATE workspaces SET name = 'General', position = 0 WHERE id = 'default';
        CREATE UNIQUE INDEX workspaces_by_folder ON workspaces(folder) WHERE folder IS NOT NULL;",
        crate::workspaces::migrate_task_folders,
    ),
    // 5: undo (docs/knowledge/undo.md). A row per checkpoint, and where each run's undo stands.
    Migration::Sql("CREATE TABLE checkpoints (
        id TEXT PRIMARY KEY,
        task_id TEXT NOT NULL REFERENCES tasks(id),
        run_id TEXT NOT NULL REFERENCES runs(id),
        kind TEXT NOT NULL,
        place TEXT NOT NULL,
        work TEXT NOT NULL,
        shadow TEXT,
        ref TEXT NOT NULL,
        commit_id TEXT NOT NULL,
        tree TEXT NOT NULL,
        head TEXT,
        files INTEGER NOT NULL,
        bytes INTEGER NOT NULL,
        took_ms INTEGER NOT NULL,
        made_ms INTEGER NOT NULL,
        state TEXT NOT NULL
    );
    CREATE INDEX checkpoints_by_task ON checkpoints(task_id, made_ms);
    CREATE INDEX checkpoints_by_run ON checkpoints(run_id, kind);
    ALTER TABLE runs ADD COLUMN undo_state TEXT;
    ALTER TABLE runs ADD COLUMN undo_why TEXT;
    ALTER TABLE runs ADD COLUMN undo_files INTEGER;
    ALTER TABLE runs ADD COLUMN undo_added INTEGER;
    ALTER TABLE runs ADD COLUMN undo_removed INTEGER;
    ALTER TABLE runs ADD COLUMN undo_committed INTEGER;"),
    // 6: cats (docs/knowledge/cats.md). A row per cat; every task has one; a run records its cat and the version of its rules.
    // Existing tasks go to the three starter cats by the rule new tasks follow, oldest first.
    Migration::Then(
        "CREATE TABLE cats (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            name_key TEXT NOT NULL,
            face TEXT NOT NULL,
            purpose TEXT,
            rules TEXT NOT NULL DEFAULT '',
            previous_rules TEXT,
            rules_saved_ms INTEGER,
            workspace_id TEXT,
            created_ms INTEGER NOT NULL,
            retired_ms INTEGER
        );
        CREATE UNIQUE INDEX cats_by_name ON cats(name_key);
        ALTER TABLE tasks ADD COLUMN cat_id TEXT;
        CREATE INDEX tasks_by_cat ON tasks(cat_id, status);
        ALTER TABLE runs ADD COLUMN cat_id TEXT;
        ALTER TABLE runs ADD COLUMN rules_hash TEXT;",
        crate::cats::migrate_tasks,
    ),
    // 7: rounds (docs/knowledge/rounds.md). A row per round with where its schedule has got to (`cursor_ms`: the last due time dealt
    // with), a bounded history per round, and on a task the round that made it and the time it was due. Removing a round removes
    // its history, never its tasks.
    Migration::Sql("CREATE TABLE rounds (
        id TEXT PRIMARY KEY,
        name TEXT NOT NULL,
        words TEXT NOT NULL,
        cat_id TEXT NOT NULL,
        workspace_id TEXT NOT NULL,
        schedule TEXT NOT NULL,
        enabled INTEGER NOT NULL,
        anchor_ms INTEGER NOT NULL,
        cursor_ms INTEGER NOT NULL,
        fail_streak INTEGER NOT NULL DEFAULT 0,
        brake_note TEXT,
        created_ms INTEGER NOT NULL,
        changed_ms INTEGER NOT NULL
    );
    CREATE TABLE round_runs (
        id TEXT PRIMARY KEY,
        round_id TEXT NOT NULL REFERENCES rounds(id) ON DELETE CASCADE,
        due_ms INTEGER,
        at_ms INTEGER NOT NULL,
        kind TEXT NOT NULL,
        task_id TEXT,
        reason TEXT,
        ended TEXT
    );
    CREATE INDEX round_runs_by_round ON round_runs(round_id, at_ms DESC);
    CREATE INDEX round_runs_open ON round_runs(ended) WHERE ended IS NULL;
    ALTER TABLE tasks ADD COLUMN round_id TEXT;
    ALTER TABLE tasks ADD COLUMN round_due_ms INTEGER;
    ALTER TABLE tasks ADD COLUMN round_name TEXT;
    CREATE INDEX tasks_by_round ON tasks(round_id) WHERE round_id IS NOT NULL;"),
    // 8: plugins (docs/knowledge/plugins.md). A row per plugin with its manifest, the digest of it and the manifest and digest the
    // person approved (`approved_*`), or declined; and a row per setting the person set. A secret's row says only that it is set: the
    // secret itself is in the Keychain, never here. Removing a plugin removes its settings.
    Migration::Sql("CREATE TABLE plugins (
        id TEXT PRIMARY KEY,
        name TEXT NOT NULL,
        name_key TEXT NOT NULL,
        kind TEXT NOT NULL,
        folder TEXT,
        manifest TEXT NOT NULL,
        digest TEXT NOT NULL,
        approved_digest TEXT,
        approved_manifest TEXT,
        approved_ms INTEGER,
        declined_digest TEXT,
        enabled INTEGER NOT NULL DEFAULT 1,
        access_mode TEXT NOT NULL DEFAULT 'all',
        access_cats TEXT NOT NULL DEFAULT '[]',
        last_check TEXT,
        problem TEXT,
        created_ms INTEGER NOT NULL,
        changed_ms INTEGER NOT NULL,
        manifest_ms INTEGER NOT NULL
    );
    CREATE UNIQUE INDEX plugins_by_name ON plugins(name_key);
    CREATE TABLE plugin_values (
        plugin_id TEXT NOT NULL REFERENCES plugins(id) ON DELETE CASCADE,
        key TEXT NOT NULL,
        value TEXT,
        secret INTEGER NOT NULL DEFAULT 0,
        PRIMARY KEY (plugin_id, key)
    );"),
    // 9: threads (docs/knowledge/threads.md). When the person last opened a task, when it last had activity of its own, and the last
    // line of its newest agent words. Everything that exists is read, as of its last activity.
    Migration::Then(
        "ALTER TABLE tasks ADD COLUMN last_read_ms INTEGER NOT NULL DEFAULT 0;
        ALTER TABLE tasks ADD COLUMN activity_ms INTEGER NOT NULL DEFAULT 0;
        ALTER TABLE tasks ADD COLUMN latest_line TEXT NOT NULL DEFAULT '';
        UPDATE tasks SET activity_ms = MAX(created_ms, COALESCE((SELECT MAX(COALESCE(ended_ms, started_ms)) FROM runs WHERE runs.task_id = tasks.id), 0));
        UPDATE tasks SET last_read_ms = activity_ms;",
        migrate_latest_lines,
    ),
    // 10: subagents (docs/knowledge/subagents.md). A task may belong to another: its parent, its number ("1", "1.2") and the thread at
    // the top. And the reports that wake a thread: one row per subagent that ended, `pending` until the thread read it.
    Migration::Sql("ALTER TABLE tasks ADD COLUMN parent_id TEXT;
    ALTER TABLE tasks ADD COLUMN sub_number TEXT;
    ALTER TABLE tasks ADD COLUMN root_id TEXT;
    CREATE INDEX tasks_by_parent ON tasks(parent_id) WHERE parent_id IS NOT NULL;
    CREATE INDEX tasks_by_root ON tasks(root_id) WHERE root_id IS NOT NULL;
    CREATE TABLE wakes (
        id TEXT PRIMARY KEY,
        task_id TEXT NOT NULL,
        subagent_id TEXT NOT NULL,
        status TEXT NOT NULL,
        summary TEXT NOT NULL,
        files TEXT NOT NULL,
        branch TEXT,
        state TEXT NOT NULL,
        created_ms INTEGER NOT NULL,
        delivered_ms INTEGER
    );
    CREATE INDEX wakes_by_task ON wakes(task_id, state);
    CREATE INDEX wakes_by_subagent ON wakes(subagent_id);"),
    // 11: new thread (docs/knowledge/threads.md). A thread needs no cat: `cat_id` was already nullable, and every task made before keeps
    // the one it was given as history. What the person chose for where it works: the project's own folder instead of a worktree, and
    // the branch a worktree starts from.
    Migration::Sql("ALTER TABLE tasks ADD COLUMN in_folder INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE tasks ADD COLUMN from_branch TEXT;"),
    // 12: steer, queue, interrupt (docs/knowledge/composer.md). The messages waiting above a thread's composer: queued (held for the
    // next run), steered (written into the running agent, not read yet) and interrupting (a new turn starts with them).
    Migration::Sql("CREATE TABLE queued (
        id TEXT PRIMARY KEY,
        task_id TEXT NOT NULL,
        words TEXT NOT NULL,
        kind TEXT NOT NULL,
        at_ms INTEGER NOT NULL
    );
    CREATE INDEX queued_by_task ON queued(task_id);"),
    // 13: pin, settle, archive (docs/knowledge/threads.md). When the person pinned a thread, when it was settled (by them or after a
    // week idle) and when it was archived; empty for a thread that is none of these. Nothing that exists is any of them.
    Migration::Sql("ALTER TABLE tasks ADD COLUMN pinned_ms INTEGER;
    ALTER TABLE tasks ADD COLUMN settled_ms INTEGER;
    ALTER TABLE tasks ADD COLUMN archived_ms INTEGER;"),
    // 14: search (docs/knowledge/search.md). Two FTS5 tables, each row numbered with the rowid of the row it indexes (a task's title; the
    // words of a part of the person or the agent), kept by triggers in the same transaction as the change, and filled here from what
    // exists. `tasks_by_activity` serves the recent threads and the filters that need no words.
    Migration::Sql("CREATE VIRTUAL TABLE find_titles USING fts5(title, words, tokenize = 'unicode61 remove_diacritics 2', prefix = '2 3');
    CREATE VIRTUAL TABLE find_words USING fts5(text, tokenize = 'unicode61 remove_diacritics 2', prefix = '2 3');
    INSERT INTO find_titles (rowid, title, words) SELECT rowid, title, words FROM tasks;
    INSERT INTO find_words (rowid, text) SELECT rowid, COALESCE(json_extract(body, '$.text'), '') FROM parts WHERE kind IN ('person', 'agent');
    CREATE TRIGGER find_titles_insert AFTER INSERT ON tasks BEGIN
        INSERT INTO find_titles (rowid, title, words) VALUES (new.rowid, new.title, new.words);
    END;
    CREATE TRIGGER find_titles_update AFTER UPDATE OF title, words ON tasks BEGIN
        DELETE FROM find_titles WHERE rowid = old.rowid;
        INSERT INTO find_titles (rowid, title, words) VALUES (new.rowid, new.title, new.words);
    END;
    CREATE TRIGGER find_titles_delete AFTER DELETE ON tasks BEGIN
        DELETE FROM find_titles WHERE rowid = old.rowid;
    END;
    CREATE TRIGGER find_words_insert AFTER INSERT ON parts WHEN new.kind IN ('person', 'agent') BEGIN
        INSERT INTO find_words (rowid, text) VALUES (new.rowid, COALESCE(json_extract(new.body, '$.text'), ''));
    END;
    CREATE TRIGGER find_words_update AFTER UPDATE OF body ON parts WHEN new.kind IN ('person', 'agent') BEGIN
        DELETE FROM find_words WHERE rowid = old.rowid;
        INSERT INTO find_words (rowid, text) VALUES (new.rowid, COALESCE(json_extract(new.body, '$.text'), ''));
    END;
    CREATE TRIGGER find_words_delete AFTER DELETE ON parts WHEN old.kind IN ('person', 'agent') BEGIN
        DELETE FROM find_words WHERE rowid = old.rowid;
    END;
    CREATE INDEX tasks_by_activity ON tasks(activity_ms DESC);"),
    // 15: own copy, stacking, drafts (docs/knowledge/subagents.md). Where a subagent works ('own_copy', else shared), the sibling it
    // follows, whether it is a draft (1) or a discarded one (2), and the branch its copy works on. Every subagent that exists works
    // in its parent's folder, as before.
    Migration::Sql("ALTER TABLE tasks ADD COLUMN sub_placement TEXT;
    ALTER TABLE tasks ADD COLUMN sub_after TEXT;
    ALTER TABLE tasks ADD COLUMN sub_draft INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE tasks ADD COLUMN sub_branch TEXT;"),
    // 16: questions go up (docs/knowledge/subagents.md). The question a run asked with Neko's tools (JSON: to, text, chain), and for each
    // report the run it reports on (a kitten resumed with an answer reports again), the question it carries and the kittens that
    // question came up from. A report already made
    // is the one for its kitten's newest run, so none is made twice.
    Migration::Sql("ALTER TABLE runs ADD COLUMN ask TEXT;
    ALTER TABLE wakes ADD COLUMN run_id TEXT;
    ALTER TABLE wakes ADD COLUMN question TEXT;
    ALTER TABLE wakes ADD COLUMN question_chain TEXT;
    UPDATE wakes SET run_id = (SELECT r.id FROM runs r WHERE r.task_id = wakes.subagent_id ORDER BY r.started_ms DESC, r.id DESC LIMIT 1);"),
    // 17: Cattains (docs/knowledge/cats.md). Every cat gets its own thread (made the first time it is opened), a model and
    // an access mode; a task says whether it is a cat's own thread. A Cattain's four files are kept on disk in its folder; here is
    // what Neko last saw of each and the one version before it. The rules move to RULES.md with their previous version, and to
    // CREW.md too, so the threads that carried them (a round's, an older thread's, all now its crew) read the same words as before.
    Migration::Sql("ALTER TABLE cats ADD COLUMN thread_id TEXT;
    ALTER TABLE cats ADD COLUMN model TEXT;
    ALTER TABLE cats ADD COLUMN access TEXT;
    ALTER TABLE tasks ADD COLUMN cattain INTEGER NOT NULL DEFAULT 0;
    CREATE TABLE cattain_files (
        cat_id TEXT NOT NULL REFERENCES cats(id),
        name TEXT NOT NULL,
        content TEXT NOT NULL,
        previous TEXT,
        changed_ms INTEGER,
        PRIMARY KEY (cat_id, name)
    );
    INSERT INTO cattain_files (cat_id, name, content, previous, changed_ms) SELECT id, 'RULES.md', rules, previous_rules, rules_saved_ms FROM cats;
    INSERT INTO cattain_files (cat_id, name, content) SELECT id, 'CREW.md', rules FROM cats;
    INSERT INTO cattain_files (cat_id, name, content) SELECT id, 'NOTES.md', '' FROM cats;
    INSERT INTO cattain_files (cat_id, name, content) SELECT id, 'DIGEST.md', '' FROM cats;"),
    // 18: a Cattain made by asking (docs/knowledge/cats.md). The thread whose agent made it with Neko's `make_cattain`; every cat that
    // exists was made by hand or is a starter, so none has one.
    Migration::Sql("ALTER TABLE cats ADD COLUMN made_in TEXT;"),
    // 19: a Cattain runs its crew (docs/knowledge/cats.md, "The crew"). The Cattain whose agent started a thread with Neko's
    // `start_crew_thread`, and for each wake whether it is a kitten's report or a crew thread's turn end (`crew`), and the request it is
    // about (a crew thread's permission waiting on the person), so each wakes its Cattain once. Every thread that exists was started by
    // the person or a round, and every wake is a kitten's.
    Migration::Sql("ALTER TABLE tasks ADD COLUMN started_by TEXT;
    ALTER TABLE wakes ADD COLUMN kind TEXT NOT NULL DEFAULT 'subagent';
    ALTER TABLE wakes ADD COLUMN about TEXT;"),
    // 20: timers and watches (docs/knowledge/waits.md). A row per timer or watch a thread's agent set: what it waits on, where its paths
    // are read from (`root`, the thread's folder then), its state (`active` until it fires, ends, is stopped or is skipped while
    // automatic work is paused) and, for a command, when it last ran and how. A wake may now come from one of them or from a standing
    // round, with a title and a time of its own. A round may belong to nobody (`cat_id` empty) and may be standing. Nothing that exists
    // waits on any of them, and every round that exists is its cat's and starts threads.
    Migration::Sql("CREATE TABLE waits (
        id TEXT PRIMARY KEY,
        task_id TEXT NOT NULL,
        kind TEXT NOT NULL,
        note TEXT NOT NULL,
        at_ms INTEGER,
        until_ms INTEGER,
        paths TEXT,
        root TEXT,
        command TEXT,
        every_ms INTEGER,
        state TEXT NOT NULL,
        created_ms INTEGER NOT NULL,
        ended_ms INTEGER,
        end_reason TEXT,
        checked_ms INTEGER,
        last_exit INTEGER,
        fired_ms INTEGER
    );
    CREATE INDEX waits_by_task ON waits(task_id, state);
    CREATE INDEX waits_active ON waits(state) WHERE state = 'active';
    ALTER TABLE wakes ADD COLUMN title TEXT;
    ALTER TABLE wakes ADD COLUMN at_ms INTEGER;
    ALTER TABLE rounds ADD COLUMN standing INTEGER NOT NULL DEFAULT 0;"),
    // 21: the permission gate (docs/knowledge/permissions.md, docs/knowledge/cats.md). A cat's mode for the runs Neko starts by itself
    // (`away`, none: "Ask before risky steps") and the projects besides its own it may start crew threads in (`may_start_in`, a JSON
    // list); a Cattain's edit of its RULES.md or CREW.md waits as a proposal (one per file, the newest); and every version of those
    // files is kept (`cattain_file_history`, who wrote it). No cat has either setting; no proposal waits; the history starts now.
    Migration::Sql("ALTER TABLE cats ADD COLUMN away TEXT;
    ALTER TABLE cats ADD COLUMN may_start_in TEXT NOT NULL DEFAULT '[]';
    CREATE TABLE cattain_proposals (
        cat_id TEXT NOT NULL,
        name TEXT NOT NULL,
        content TEXT NOT NULL,
        asked_ms INTEGER NOT NULL,
        PRIMARY KEY (cat_id, name)
    );
    CREATE TABLE cattain_file_history (
        seq INTEGER PRIMARY KEY AUTOINCREMENT,
        cat_id TEXT NOT NULL,
        name TEXT NOT NULL,
        content TEXT NOT NULL,
        by TEXT NOT NULL,
        at_ms INTEGER NOT NULL
    );
    CREATE INDEX cattain_file_history_by_file ON cattain_file_history(cat_id, name, seq);"),
    // 22 (roast fix batch 8): how many commits a run made on its branch
    // (`undo_commits`; NULL for a run recorded before, whose commits were not counted).
    Migration::Sql("ALTER TABLE runs ADD COLUMN undo_commits INTEGER;"),
    // 23 (S15a, protocol 30; batch 6, in parallel, takes 24): a thread's own model, effort and access, set from the composer's chips. NULL: the CLI's own model and
    // effort, and Settings' mode. Every thread that exists has made no choice.
    Migration::Sql("ALTER TABLE tasks ADD COLUMN model TEXT;
    ALTER TABLE tasks ADD COLUMN effort TEXT;
    ALTER TABLE tasks ADD COLUMN access TEXT;"),
    // 24: the owner's words (docs/knowledge/cats.md, "Glossary"): the threads a cat runs are its clowder, so CREW.md is CLOWDER.md. Its
    // current words, previous version, history and proposal keep their rows under the new name, and a transcript's "rules changed" line
    // names it. The file on disk is renamed the next time Neko looks at the cat's folder (`Core::sync_cattain`). And Needs you, one truth
    // (docs/knowledge/needs-you.md): a request of Claude Code's own `AskUserQuestion` or `ExitPlanMode` keeps what it puts to the person
    // (`person`, JSON) for its card; no request that exists has one.
    Migration::Sql("ALTER TABLE permissions ADD COLUMN person TEXT;
    UPDATE cattain_files SET name = 'CLOWDER.md' WHERE name = 'CREW.md';
    UPDATE cattain_file_history SET name = 'CLOWDER.md' WHERE name = 'CREW.md';
    UPDATE cattain_proposals SET name = 'CLOWDER.md' WHERE name = 'CREW.md';
    UPDATE parts SET body = replace(body, '\"file\":\"CREW.md\"', '\"file\":\"CLOWDER.md\"') WHERE kind = 'rules_changed';"),
    // 25 (Lane D, the browser plugin; Lane A's plugin host takes no store number): the switch of each bundled plugin (docs/knowledge/browser.md). A bundled plugin
    // is off until a row says it is on; no row is made until the person turns one on.
    Migration::Sql("CREATE TABLE bundled_plugins (
        name TEXT PRIMARY KEY,
        enabled INTEGER NOT NULL,
        changed_ms INTEGER NOT NULL
    );"),
    // 26: the Outbox (docs/knowledge/outbox.md). A draft card is a request that keeps what it would send (`draft`, JSON); no request that
    // exists has one. And the sent ledger: one row for each thing Neko sent because the person pressed Send, written by Neko (never
    // the model) and never changed or removed.
    Migration::Sql("ALTER TABLE permissions ADD COLUMN draft TEXT;
    CREATE TABLE sent (
        id TEXT PRIMARY KEY,
        at_ms INTEGER NOT NULL,
        task_id TEXT NOT NULL,
        title TEXT NOT NULL,
        cat_name TEXT NOT NULL,
        plugin TEXT NOT NULL,
        tool TEXT NOT NULL,
        what TEXT NOT NULL,
        input TEXT NOT NULL,
        edited INTEGER NOT NULL,
        original TEXT,
        permission_id TEXT NOT NULL
    );
    CREATE INDEX sent_at ON sent (at_ms);
    CREATE TRIGGER sent_no_update BEFORE UPDATE ON sent BEGIN SELECT RAISE(ABORT, 'the sent ledger is never changed'); END;
    CREATE TRIGGER sent_no_delete BEFORE DELETE ON sent BEGIN SELECT RAISE(ABORT, 'the sent ledger is never changed'); END;"),
    // 27 (Lane C, channels, docs/knowledge/channels.md): what a chat channel keeps. `channels`: its bot's address, the one chat that is
    // paired (its id and the first name Telegram gave), how far its updates were read and when the last morning briefing went out. The
    // bot's token is never here: it is in the Keychain. `channel_messages`: each message sent to the chat about one Needs you item, so a
    // button press or a reply finds its item, and an answer in the app can close the message. `text` is kept only while open.
    Migration::Sql("CREATE TABLE channels (
        name TEXT PRIMARY KEY,
        bot TEXT,
        owner_id INTEGER,
        owner_label TEXT,
        paired_ms INTEGER,
        update_offset INTEGER NOT NULL DEFAULT 0,
        morning_ms INTEGER NOT NULL DEFAULT 0
    );
    CREATE TABLE channel_messages (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        channel TEXT NOT NULL,
        message_id INTEGER NOT NULL,
        need_id TEXT NOT NULL,
        task TEXT NOT NULL,
        run TEXT NOT NULL DEFAULT '',
        kind TEXT NOT NULL,
        text TEXT NOT NULL DEFAULT '',
        sent_ms INTEGER NOT NULL,
        closed INTEGER NOT NULL DEFAULT 0
    );
    CREATE INDEX channel_messages_message ON channel_messages(channel, message_id);
    CREATE INDEX channel_messages_need ON channel_messages(channel, need_id);"),
    // 28 (Lane B2, Email, docs/knowledge/email.md): what the Email plugin keeps. One row: the address and the two hosts, which cats may
    // use it (a JSON list of cat ids; none at first) and the last check. The app password is never here: it is in the Keychain.
    Migration::Sql("CREATE TABLE email_settings (
        id INTEGER PRIMARY KEY CHECK (id = 1),
        address TEXT NOT NULL DEFAULT '',
        imap_host TEXT NOT NULL DEFAULT 'imap.gmail.com',
        smtp_host TEXT NOT NULL DEFAULT 'smtp.gmail.com',
        cats TEXT NOT NULL DEFAULT '[]',
        check_ok INTEGER,
        check_words TEXT NOT NULL DEFAULT '',
        check_ms INTEGER NOT NULL DEFAULT 0
    );"),
    // 29 (core loop, deep slice 2; protocol 36, additive): what a run's undo says beyond its counts, as JSON (`undo_extra`): how many
    // generated files it added (`generated`) and its newest commit (`head`: short id and subject). NULL for a run recorded before.
    Migration::Sql("ALTER TABLE runs ADD COLUMN undo_extra TEXT;"),
    // The row after something Neko did itself (docs/knowledge/threads.md): 1 while the newest thing in the thread is Neko's own commit, landing
    // or undo, newer than the last run's state. A run's status or new agent words put it back to 0.
    Migration::Sql("ALTER TABLE tasks ADD COLUMN neko_acted INTEGER NOT NULL DEFAULT 0;"),
    // 31 (project MCP servers, docs/knowledge/plugins.md): a plugin may come from a project's `.mcp.json`. `project` is that
    // workspace's id (NULL for every other plugin); such a plugin goes only to runs in that project.
    Migration::Sql("ALTER TABLE plugins ADD COLUMN project TEXT;"),
    // 32 (snooze, docs/knowledge/threads.md): `snoozed_until_ms` is when a snoozed thread comes back (NULL: not snoozed), `snooze_back` is
    // 1 from the moment it came back until the person opens it (the row's "Back from snooze"). Nothing that exists is either.
    Migration::Sql("ALTER TABLE tasks ADD COLUMN snoozed_until_ms INTEGER;
    ALTER TABLE tasks ADD COLUMN snooze_back INTEGER NOT NULL DEFAULT 0;"),
    // 33 (approvals in words, docs/knowledge/permissions.md; protocol 44): what an answer said in words, kept as it was asked (`always_words`,
    // `never`: NULL for a row from before, read back from its rule), and when the person took an "always" rule away
    // (`rule_removed_ms`: a removed rule no longer applies).
    Migration::Sql("ALTER TABLE permissions ADD COLUMN always_words TEXT;
    ALTER TABLE permissions ADD COLUMN never TEXT;
    ALTER TABLE permissions ADD COLUMN rule_removed_ms INTEGER;"),
    // 34 (usage you can read at a glance, docs/knowledge/usage.md; protocol 46): `usage.cache_write_tokens`
    // is what a run wrote to the prompt cache (`input_tokens` counts it too; NULL for a run recorded before). `limits` is the newest
    // report of each limit window Claude Code gave (`five_hour`, `seven_day`, ...): the share used when it said one, its status, when it
    // resets (epoch ms) and when Claude Code said it.
    Migration::Sql("ALTER TABLE usage ADD COLUMN cache_write_tokens INTEGER;
    CREATE TABLE limits (
        kind TEXT PRIMARY KEY,
        utilization REAL,
        status TEXT NOT NULL,
        resets_at_ms INTEGER,
        seen_ms INTEGER NOT NULL
    );"),
    // 35 (side questions and forks, docs/knowledge/side-and-fork.md; protocol 51): `forks` holds what a forked thread keeps until its first run: the
    // thread and run it was made from, the conversation that run forks (`session`), the summary or note put before the person's first words
    // (`context`), and whether it began from a summary. `side_usage` holds what each side question used, as Claude Code reported it, under the
    // thread it was asked in (a side question has no run of its own).
    Migration::Sql("CREATE TABLE forks (
        task_id TEXT PRIMARY KEY,
        source_id TEXT NOT NULL,
        run_id TEXT,
        session TEXT,
        context TEXT,
        summary INTEGER NOT NULL DEFAULT 0,
        made_ms INTEGER NOT NULL
    );
    CREATE TABLE side_usage (
        id TEXT PRIMARY KEY,
        task_id TEXT NOT NULL,
        at_ms INTEGER NOT NULL,
        input_tokens INTEGER NOT NULL,
        output_tokens INTEGER NOT NULL,
        cached_tokens INTEGER NOT NULL,
        cache_write_tokens INTEGER,
        cost_usd REAL,
        pricing TEXT NOT NULL
    );"),
    // 36 (recipes, docs/knowledge/recipes.md; protocol 52): a thread's recipe (`just_build`, `build_review`, `plan_build_review`); NULL is Just build.
    Migration::Sql("ALTER TABLE tasks ADD COLUMN recipe TEXT;"),
    // 37 (the new model of cats, docs/knowledge/cats.md; protocol 56): a new store has no starter cats, and the starters (miso, mochi,
    // tofu) of an older store that nobody used are retired: no clowder thread, no word or run in their own thread, no round, no file
    // written, nothing set on them. A starter with any work stays as it is.
    Migration::Then("", crate::cats::retire_unused_starters),
    // 38 (stress test, 2026-12-13): indexes for the queries over every part. The Briefing reads each finished run's final words by its
    // run, and Needs you reads the suggestion and merge cards by their kind on every change: without these each was a scan of every
    // part (4.9 s for the Briefing of 2,000 threads in a debug build).
    Migration::Sql("CREATE INDEX parts_by_run ON parts(run_id, kind, seq);
    CREATE INDEX parts_by_kind ON parts(kind, seq);"),
    // 39 (accounts, docs/knowledge/accounts.md; protocol 57): `accounts` (a name, the runtime it belongs to (only `claude` today), and the runtime's configuration folder each; the default account,
    // `default`, has no folder: Claude Code's own `~/.claude`), `tasks.account` and `runs.account` (the account a thread's runs use, and the one each run used: NULL until its first run
    // pins one; every thread that has run is pinned to the default account) and `limits` kept for each account. A cat's and a project's
    // account are `settings` rows (`account:cat:<id>`, `account:project:<id>`).
    Migration::Sql("CREATE TABLE accounts (
        id TEXT PRIMARY KEY,
        name TEXT NOT NULL,
        name_key TEXT NOT NULL UNIQUE,
        runtime TEXT NOT NULL DEFAULT 'claude',
        folder TEXT,
        created_ms INTEGER NOT NULL
    );
    INSERT INTO accounts (id, name, name_key, folder, created_ms) VALUES ('default', 'Default', 'default', NULL, 0);
    ALTER TABLE tasks ADD COLUMN account TEXT;
    ALTER TABLE runs ADD COLUMN account TEXT;
    UPDATE runs SET account = 'default';
    UPDATE tasks SET account = 'default' WHERE id IN (SELECT task_id FROM runs);
    CREATE TABLE limits_by_account (
        account TEXT NOT NULL DEFAULT 'default',
        kind TEXT NOT NULL,
        utilization REAL,
        status TEXT NOT NULL,
        resets_at_ms INTEGER,
        seen_ms INTEGER NOT NULL,
        PRIMARY KEY (account, kind)
    );
    INSERT INTO limits_by_account (account, kind, utilization, status, resets_at_ms, seen_ms) SELECT 'default', kind, utilization, status, resets_at_ms, seen_ms FROM limits;
    DROP TABLE limits;
    ALTER TABLE limits_by_account RENAME TO limits;"),
    // 40 (Codex as the second runtime, docs/knowledge/codex.md; protocol 58): the account every Neko has for Codex, `codex-default`: Codex's own
    // `~/.codex`, no folder, `runtime = 'codex'`. A thread is on Codex when its account is a Codex one. Nothing else changes: `runs.runtime`
    // already records which runtime made each run.
    Migration::Sql("UPDATE accounts SET name = name || ' (Claude)', name_key = name_key || ' (claude)' WHERE name_key = 'codex';
    INSERT OR IGNORE INTO accounts (id, name, name_key, runtime, folder, created_ms) VALUES ('codex-default', 'Codex', 'codex', 'codex', NULL, 0);"),
    // 41 (Gemini CLI as the third runtime, docs/knowledge/gemini.md; protocol 59): the account every Neko has for Gemini, `gemini-default`: Gemini CLI's own
    // `~/.gemini`, no folder, `runtime = 'gemini'`. The same shape as 40, nothing else changes.
    Migration::Sql("UPDATE accounts SET name = name || ' (Claude)', name_key = name_key || ' (claude)' WHERE name_key = 'gemini';
    INSERT OR IGNORE INTO accounts (id, name, name_key, runtime, folder, created_ms) VALUES ('gemini-default', 'Gemini', 'gemini', 'gemini', NULL, 0);"),
];

/// Migration 9's step: each task's `latest_line` from its newest agent words.
fn migrate_latest_lines(tx: &rusqlite::Transaction<'_>) -> rusqlite::Result<()> {
    let ids: Vec<String> = {
        let mut st = tx.prepare("SELECT id FROM tasks")?;
        st.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?
    };
    for id in ids {
        let body: Option<String> = tx.query_row("SELECT body FROM parts WHERE task_id = ?1 AND kind = 'agent' ORDER BY seq DESC LIMIT 1", [&id], |r| r.get(0)).optional()?;
        let Some(body) = body else { continue };
        if let Ok(neko_protocol::PartBody::Agent { text, .. }) = serde_json::from_str::<neko_protocol::PartBody>(&body) {
            tx.execute("UPDATE tasks SET latest_line = ?2 WHERE id = ?1", params![id, crate::thread::latest_line(&text)])?;
        }
    }
    Ok(())
}

/// The schema version this build writes.
pub const SCHEMA_VERSION: i64 = MIGRATIONS.len() as i64;

#[derive(Debug)]
pub enum StoreError {
    Sqlite(rusqlite::Error),
    /// The store was made by a newer Neko; this one will not touch it.
    Newer { found: i64, known: i64 },
    /// A file the store keeps beside it (a Cattain's folder) could not be made or read.
    Files(String),
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StoreError::Sqlite(e) => write!(f, "{e}"),
            StoreError::Newer { found, known } => write!(f, "the store is at version {found}, made by a newer Neko (this one knows {known})"),
            StoreError::Files(e) => f.write_str(e),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<rusqlite::Error> for StoreError {
    fn from(e: rusqlite::Error) -> Self {
        StoreError::Sqlite(e)
    }
}

/// One connection to the store.
pub struct Store {
    pub(crate) conn: Connection,
    /// The folder the store file is in (what the store keeps beside itself: kept plugin copies live there).
    pub(crate) data_dir: Option<std::path::PathBuf>,
    /// Safe mode (docs/knowledge/plugins.md): every plugin reads as off and none can be turned on. Never stored: it lasts a session.
    pub safe_mode: bool,
}

/// A status as stored: its protocol name ("new").
pub(crate) fn status_name<T: serde::Serialize>(s: T) -> String {
    serde_json::to_value(s).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default()
}

pub(crate) fn status_of<T: serde::de::DeserializeOwned>(name: &str) -> rusqlite::Result<T> {
    serde_json::from_value(serde_json::Value::String(name.to_owned())).map_err(|e| rusqlite::Error::FromSqlConversionFailure(4, rusqlite::types::Type::Text, Box::new(e)))
}

/// A task as stored. What the daemon derives (`thread_status`, `needs_you`, `failure_line`) is filled by [`Store::derived`].
pub(crate) fn task_of(row: &rusqlite::Row<'_>) -> rusqlite::Result<Task> {
    Ok(Task {
        id: TaskId(row.get(0)?),
        workspace: row.get(1)?,
        words: row.get(2)?,
        title: row.get(3)?,
        status: status_of(&row.get::<_, String>(4)?)?,
        created_ms: row.get(5)?,
        folder: row.get(6)?,
        cat: row.get::<_, Option<String>>(7)?.filter(|c| !c.is_empty()),
        in_folder: row.get::<_, i64>(17)? != 0,
        from_branch: row.get(18)?,
        round: row.get::<_, Option<String>>(8)?.map(|id| -> rusqlite::Result<TaskRound> {
            Ok(TaskRound { id, name: row.get::<_, Option<String>>(10)?.unwrap_or_default(), due_ms: row.get(9)? })
        }).transpose()?,
        last_read_ms: row.get(11)?,
        activity_ms: row.get(12)?,
        latest_line: row.get(13)?,
        failure_line: String::new(),
        thread_status: neko_protocol::ThreadStatus::Idle,
        needs_you: false,
        pinned: row.get::<_, Option<i64>>(19)?.is_some(),
        settled: row.get::<_, Option<i64>>(20)?.is_some(),
        archived: row.get::<_, Option<i64>>(21)?.is_some(),
        snoozed_until_ms: row.get(32)?,
        back_from_snooze: row.get::<_, i64>(33)? != 0,
        cattain: row.get::<_, i64>(26)? != 0,
        started_by: row.get::<_, Option<String>>(27)?.filter(|c| !c.is_empty()),
        waits: Vec::new(),
        neko_acted: row.get::<_, i64>(31)? != 0,
        choices: neko_protocol::Choices {
            model: row.get::<_, Option<String>>(28)?.filter(|m| !m.is_empty()),
            effort: row.get::<_, Option<String>>(29)?.and_then(|e| status_of(&e).ok()),
            access: row.get::<_, Option<String>>(30)?.and_then(|a| status_of(&a).ok()),
            recipe: row.get::<_, Option<String>>(34)?.and_then(|a| status_of(&a).ok()),
            account: row.get::<_, Option<String>>(35)?.filter(|a| !a.is_empty()),
        },
        subagent: match (row.get::<_, Option<String>>(14)?, row.get::<_, Option<String>>(15)?, row.get::<_, Option<String>>(16)?) {
            (Some(parent), Some(number), Some(root)) => {
                let draft = row.get::<_, i64>(23)?;
                Some(SubagentOf {
                    placement: if row.get::<_, Option<String>>(22)?.as_deref() == Some("own_copy") { neko_protocol::SubPlace::OwnCopy } else { neko_protocol::SubPlace::Shared },
                    after: row.get(24)?,
                    draft: draft == 1,
                    discarded: draft == 2,
                    branch: row.get(25)?,
                    ..SubagentOf::new(TaskId(parent), number, TaskId(root))
                })
            }
            _ => None,
        },
    })
}

/// What a new task row writes (the rest of the columns begin empty).
const INSERT_COLUMNS: &str = "id, workspace_id, words, title, status, created_ms, folder, cat_id, round_id, round_due_ms, round_name, last_read_ms, activity_ms, latest_line, parent_id, sub_number, root_id, in_folder, from_branch, sub_placement, sub_draft, sub_after, sub_branch, cattain, started_by";
/// What a task is read from, in the order [`task_of`] takes it.
pub(crate) const TASK_COLUMNS: &str = "id, workspace_id, words, title, status, created_ms, folder, cat_id, round_id, round_due_ms, round_name, last_read_ms, activity_ms, latest_line, parent_id, sub_number, root_id, in_folder, from_branch, pinned_ms, settled_ms, archived_ms, sub_placement, sub_draft, sub_after, sub_branch, cattain, started_by, model, effort, access, neko_acted, snoozed_until_ms, snooze_back, recipe, account";

/// Writes a new task and its `task_created` event inside `tx`. Returns the event's sequence number.
pub(crate) fn insert_task(tx: &rusqlite::Transaction<'_>, task: &Task) -> Result<u64, StoreError> {
    tx.execute(
        &format!("INSERT INTO tasks ({INSERT_COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25)"),
        params![
            task.id.0,
            task.workspace,
            task.words,
            task.title,
            status_name(task.status),
            task.created_ms,
            task.folder,
            task.cat,
            task.round.as_ref().map(|r| &r.id),
            task.round.as_ref().and_then(|r| r.due_ms),
            task.round.as_ref().map(|r| &r.name),
            task.last_read_ms,
            task.activity_ms,
            task.latest_line,
            task.subagent.as_ref().map(|s| &s.parent.0),
            task.subagent.as_ref().map(|s| &s.number),
            task.subagent.as_ref().map(|s| &s.root.0),
            task.in_folder as i64,
            task.from_branch,
            task.subagent.as_ref().filter(|s| s.placement == neko_protocol::SubPlace::OwnCopy).map(|_| "own_copy"),
            task.subagent.as_ref().map_or(0, |s| if s.draft { 1 } else if s.discarded { 2 } else { 0 }),
            task.subagent.as_ref().and_then(|s| s.after.clone()),
            task.subagent.as_ref().and_then(|s| s.branch.clone()),
            task.cattain as i64,
            task.started_by
        ],
    )?;
    let data = serde_json::json!({ "title": task.title, "cat": task.cat, "round": task.round.as_ref().map(|r| &r.id), "subagent": task.subagent.as_ref().map(|s| &s.number) }).to_string();
    tx.execute("INSERT INTO events (at_ms, workspace_id, subject, kind, data) VALUES (?1, ?2, ?3, 'task_created', ?4)", params![task.created_ms, task.workspace, task.id.0, data])?;
    Ok(tx.last_insert_rowid() as u64)
}

impl Store {
    /// Opens the store at `path` (made if missing), in WAL mode, and runs any migration it lacks.
    pub fn open(path: &Path) -> Result<Store, StoreError> {
        Self::open_at(path, SCHEMA_VERSION)
    }

    /// [`Store::open`], migrating no further than `version`: tests build a store as an older Neko left it, then open it.
    pub fn open_at(path: &Path, version: i64) -> Result<Store, StoreError> {
        let conn = Connection::open(path)?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.pragma_update(None, "journal_size_limit", 8 * 1024 * 1024)?;
        let data_dir = path.parent().map(std::path::Path::to_path_buf).filter(|p| !p.as_os_str().is_empty());
        let mut store = Store { conn, data_dir, safe_mode: false };
        store.migrate(version.min(SCHEMA_VERSION))?;
        Ok(store)
    }

    /// The schema version on disk.
    pub fn version(&self) -> Result<i64, StoreError> {
        Ok(self.conn.query_row("PRAGMA user_version", [], |r| r.get(0))?)
    }

    fn migrate(&mut self, upto: i64) -> Result<(), StoreError> {
        let found = self.version()?;
        if found > SCHEMA_VERSION {
            return Err(StoreError::Newer { found, known: SCHEMA_VERSION });
        }
        for (i, m) in MIGRATIONS.iter().enumerate().take(upto.max(0) as usize).skip(found as usize) {
            let tx = self.conn.transaction()?;
            match m {
                Migration::Sql(sql) => tx.execute_batch(sql)?,
                Migration::Then(sql, then) => {
                    tx.execute_batch(sql)?;
                    then(&tx)?;
                }
            }
            tx.pragma_update(None, "user_version", (i + 1) as i64)?;
            tx.commit()?;
        }
        Ok(())
    }

    /// Makes General if it is not there yet.
    pub fn ensure_default_workspace(&self, now_ms: i64) -> Result<(), StoreError> {
        self.conn.execute("INSERT OR IGNORE INTO workspaces (id, name, created_ms, position) VALUES (?1, 'General', ?2, 0)", params![DEFAULT_WORKSPACE, now_ms])?;
        Ok(())
    }

    /// Stores a task (for `cat` when it has one) and its `task_created` event in one transaction. Returns the task and the event's
    /// sequence number.
    pub fn create_task(&mut self, id: &TaskId, workspace: &str, words: &str, folder: Option<&str>, cat: Option<&str>, how: &crate::workplace::Placement, now_ms: i64) -> Result<(Task, u64), StoreError> {
        let task = Task { id: id.clone(), workspace: workspace.to_owned(), words: words.to_owned(), title: short_title(words), created_ms: now_ms, status: TaskStatus::New, folder: folder.map(str::to_owned), cat: cat.map(str::to_owned), in_folder: how.in_folder, from_branch: how.from_branch.clone(), round: None, last_read_ms: now_ms, activity_ms: now_ms, latest_line: String::new(), failure_line: String::new(), thread_status: neko_protocol::ThreadStatus::Idle, needs_you: false, subagent: None, pinned: false, settled: false, archived: false, snoozed_until_ms: None, back_from_snooze: false, cattain: false, started_by: None, waits: Vec::new(), neko_acted: false, choices: Default::default() };
        let tx = self.conn.transaction()?;
        let seq = insert_task(&tx, &task)?;
        tx.commit()?;
        Ok((task, seq))
    }

    /// The workspace's tasks, newest first.
    pub fn list_tasks(&self, workspace: &str) -> Result<Vec<Task>, StoreError> {
        let mut st = self.conn.prepare_cached(&format!("SELECT {TASK_COLUMNS} FROM tasks WHERE workspace_id = ?1 ORDER BY created_ms DESC, id DESC"))?;
        let rows = st.query_map([workspace], task_of)?;
        let tasks: Vec<Task> = rows.collect::<Result<_, _>>()?;
        tasks.into_iter().map(|t| self.derived(t)).collect()
    }

    /// Every task of every workspace, newest first.
    pub fn all_tasks(&self) -> Result<Vec<Task>, StoreError> {
        let mut st = self.conn.prepare_cached(&format!("SELECT {TASK_COLUMNS} FROM tasks ORDER BY created_ms DESC, id DESC"))?;
        let rows = st.query_map([], task_of)?;
        let tasks: Vec<Task> = rows.collect::<Result<_, _>>()?;
        tasks.into_iter().map(|t| self.derived(t)).collect()
    }

    pub fn get_task(&self, id: &TaskId) -> Result<Option<Task>, StoreError> {
        let mut st = self.conn.prepare_cached(&format!("SELECT {TASK_COLUMNS} FROM tasks WHERE id = ?1"))?;
        let task = st.query_row([&id.0], task_of).optional()?;
        task.map(|t| self.derived(t)).transpose()
    }

    /// What the daemon works out about a task, from what is stored (`thread.rs` has the rules): its status as a thread, whether
    /// something waits for the person, and why it failed. Only a failed task costs a read (its newest error notice).
    pub(crate) fn derived(&self, mut t: Task) -> Result<Task, StoreError> {
        let mut actionable = false;
        if t.status == TaskStatus::Failed
            && let Some(n) = self.newest_error_notice(&t.id)?
        {
            // An account problem is Neko's one item in Needs you, not each thread's (docs/knowledge/needs-you.md).
            actionable = crate::needs::failure_of(&n).is_some_and(|k| !k.is_account() || k == neko_protocol::FailureKind::UsageLimit);
            t.failure_line = crate::thread::failure_line(n.body.text());
        }
        t.thread_status = crate::thread::thread_status(t.status, t.last_read_ms, t.activity_ms);
        let subagent_asks = t.subagent.is_none() && self.conn.query_row("SELECT 1 FROM permissions p JOIN tasks s ON s.id = p.task_id WHERE s.root_id = ?1 AND p.state = 'pending' LIMIT 1", [&t.id.0], |_| Ok(())).optional()?.is_some();
        // Kittens written down as drafts wait for the person's Start (version 31): the thread needs them.
        let drafts_wait = t.subagent.is_none() && self.drafts_waiting(&t.id)? > 0;
        let subagent_asks = subagent_asks || drafts_wait;
        t.needs_you = !t.archived && !t.snoozed() && crate::thread::needs_you(t.status, actionable, subagent_asks);
        // The timers and watches it waits on (docs/knowledge/waits.md); a kitten sets none.
        if t.subagent.is_none() {
            t.waits = self.waits_of(&t.id)?;
        }
        // A kitten that ended with a question says it, and who has it now (docs/knowledge/subagents.md, "Questions go up").
        if t.status == TaskStatus::Asked && t.subagent.is_some() {
            let q = self.kitten_question(&t)?;
            if let Some(s) = t.subagent.as_mut() {
                s.question = q;
            }
        }
        Ok(t)
    }

    /// How many kittens of a thread, at any depth, are drafts that wait for the person's Start (not discarded).
    pub fn drafts_waiting(&self, thread: &TaskId) -> Result<u32, StoreError> {
        Ok(self.conn.query_row("SELECT COUNT(*) FROM tasks WHERE root_id = ?1 AND sub_draft = 1", [&thread.0], |r| r.get::<_, i64>(0))? as u32)
    }

    /// The sequence number of the last event (0 for none).
    pub fn revision(&self) -> Result<u64, StoreError> {
        Ok(self.conn.query_row("SELECT COALESCE(MAX(seq), 0) FROM events", [], |r| r.get::<_, i64>(0))? as u64)
    }

    /// The events after `after`, oldest first, as (seq, kind, subject).
    pub fn events_since(&self, after: u64) -> Result<Vec<(u64, String, String)>, StoreError> {
        let mut st = self.conn.prepare("SELECT seq, kind, subject FROM events WHERE seq > ?1 ORDER BY seq")?;
        let rows = st.query_map([after as i64], |r| Ok((r.get::<_, i64>(0)? as u64, r.get(1)?, r.get(2)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Moves the write-ahead log into the main file, so a clean shutdown leaves one file behind.
    pub fn checkpoint(&self) -> Result<(), StoreError> {
        self.conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
        Ok(())
    }

    /// The raw connection, for tests that check what is on disk.
    pub fn connection(&self) -> &Connection {
        &self.conn
    }
}
