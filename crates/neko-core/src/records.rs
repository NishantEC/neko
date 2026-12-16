//! The rows a running task writes (docs/knowledge/transcript.md): runs, the parts of a transcript, permission requests, each run's
//! usage, where a task works, and the settings. Every change appends one event row in the same transaction, as tasks do.

use neko_protocol::{
    Changes, Part, PartBody, PartId, Permission, PermissionId, PermissionMode, PermissionState, Pricing, Run, RunId, RunStatus, Settings, Task, TaskId, TaskStatus, Usage, UsageTotal,
};
use rusqlite::{OptionalExtension, Transaction, params};

use crate::store::{Store, StoreError, status_name, status_of};

/// Where a task works, once its first run has prepared it.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Place {
    /// The folder the agent runs in.
    pub workdir: String,
    /// Its branch, in a worktree.
    pub branch: Option<String>,
    /// The commit the branch started from.
    pub base_commit: Option<String>,
    /// The repository the worktree belongs to.
    pub repo: Option<String>,
    /// A chosen folder that is not a repository: edits there ask first.
    pub plain: bool,
}

/// Appends one event row in `tx` (the same transaction as the change it records).
pub(crate) fn log_event(tx: &Transaction<'_>, now_ms: i64, subject: &str, kind: &str, data: serde_json::Value) -> Result<u64, StoreError> {
    log(tx, now_ms, subject, kind, data)
}

fn log(tx: &Transaction<'_>, now_ms: i64, subject: &str, kind: &str, data: serde_json::Value) -> Result<u64, StoreError> {
    tx.execute(
        "INSERT INTO events (at_ms, workspace_id, subject, kind, data) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![now_ms, crate::DEFAULT_WORKSPACE, subject, kind, data.to_string()],
    )?;
    Ok(tx.last_insert_rowid() as u64)
}

const RUN_COLUMNS: &str = "r.id, r.task_id, r.runtime, r.model, r.status, r.started_ms, r.ended_ms, r.session, r.workdir, r.branch, r.reason, r.files, r.added, r.removed, \
    u.input_tokens, u.output_tokens, u.cached_tokens, u.cost_usd, u.model, u.pricing, u.reported_by, u.context_tokens, u.context_window, \
    r.undo_state, r.undo_why, r.undo_files, r.undo_added, r.undo_removed, r.undo_committed, r.undo_commits, r.cat_id, r.rules_hash, r.ask, r.undo_extra, u.cache_write_tokens";

fn run_of(row: &rusqlite::Row<'_>) -> rusqlite::Result<Run> {
    let changes = match (row.get::<_, Option<u32>>(11)?, row.get::<_, Option<u32>>(12)?, row.get::<_, Option<u32>>(13)?) {
        (Some(files), Some(added), Some(removed)) => Some(Changes { files, added, removed, generated: 0 }),
        _ => None,
    };
    let usage = match row.get::<_, Option<i64>>(14)? {
        Some(input) => Some(Usage {
            input_tokens: input as u64,
            output_tokens: row.get::<_, i64>(15)? as u64,
            cached_tokens: row.get::<_, i64>(16)? as u64,
            cost_usd: row.get(17)?,
            model: row.get(18)?,
            pricing: status_of::<Pricing>(&row.get::<_, String>(19)?)?,
            reported_by: row.get(20)?,
            context_tokens: row.get::<_, Option<i64>>(21)?.map(|n| n as u64),
            context_window: row.get::<_, Option<i64>>(22)?.map(|n| n as u64),
            cache_write_tokens: row.get::<_, Option<i64>>(34)?.map(|n| n as u64),
        }),
        None => None,
    };
    Ok(Run {
        id: RunId(row.get(0)?),
        task: TaskId(row.get(1)?),
        runtime: row.get(2)?,
        model: row.get(3)?,
        status: status_of(&row.get::<_, String>(4)?)?,
        started_ms: row.get(5)?,
        ended_ms: row.get(6)?,
        session: row.get(7)?,
        workdir: row.get(8)?,
        branch: row.get(9)?,
        reason: row.get(10)?,
        usage,
        changes,
        undo: crate::history::undo_of(row, 23, row.get::<_, Option<String>>(33)?.as_deref())?,
        cat: row.get(30)?,
        rules_hash: row.get(31)?,
        ask: row.get::<_, Option<String>>(32)?.and_then(|a| serde_json::from_str(&a).ok()),
    })
}

fn part_of(row: &rusqlite::Row<'_>) -> rusqlite::Result<Part> {
    let body: String = row.get(4)?;
    Ok(Part {
        id: PartId(row.get(0)?),
        task: TaskId(row.get(1)?),
        run: row.get::<_, Option<String>>(2)?.map(RunId),
        seq: row.get::<_, i64>(3)? as u64,
        body: serde_json::from_str(&body).map_err(|e| rusqlite::Error::FromSqlConversionFailure(4, rusqlite::types::Type::Text, Box::new(e)))?,
        at_ms: row.get(5)?,
        ended_ms: row.get(6)?,
    })
}

/// The agent's words in a part are what a row's second line shows and what makes a thread unread: the task keeps the last line of
/// the newest of them and the time of the newest (in the part's own transaction, so a restart loses none).
fn note_words(tx: &Transaction<'_>, p: &Part, now_ms: i64) -> rusqlite::Result<()> {
    if let PartBody::Agent { text, .. } = &p.body {
        let line = crate::thread::latest_line(text);
        if !line.is_empty() {
            // New words bring a settled thread back.
            tx.execute("UPDATE tasks SET latest_line = ?2, activity_ms = MAX(activity_ms, ?3), settled_ms = NULL, neko_acted = 0 WHERE id = ?1", params![p.task.0, line, now_ms])?;
            crate::snooze::wake_early(tx, &p.task.0, now_ms)?;
        }
    }
    Ok(())
}

const PART_COLUMNS: &str = "id, task_id, run_id, seq, body, at_ms, ended_ms";

fn kind_of(b: &PartBody) -> &'static str {
    match b {
        PartBody::Person { .. } => "person",
        PartBody::Agent { .. } => "agent",
        PartBody::Thinking { .. } => "thinking",
        PartBody::Tool { .. } => "tool",
        PartBody::Permission { .. } => "permission",
        PartBody::Notice { .. } => "notice",
        PartBody::RulesChanged { .. } => "rules_changed",
        PartBody::Subagent { .. } => "subagent",
        PartBody::Wake { .. } => "wake",
        PartBody::ToSubagent { .. } => "to_subagent",
        PartBody::CattainMade { .. } => "cattain_made",
        PartBody::CatSuggestion { .. } => "cat_suggestion",
        PartBody::CrewWake { .. } => "crew_wake",
        PartBody::EventWake { .. } => "event_wake",
        PartBody::Brief { .. } => "brief",
        PartBody::KittenMerge { .. } => "kitten_merge",
        PartBody::Landed { .. } => "landed",
        PartBody::Checks { .. } => "checks",
        PartBody::PullRequest { .. } => "pull_request",
        PartBody::Forked { .. } => "forked",
        PartBody::Edited { .. } => "edited",
    }
}

fn permission_of(row: &rusqlite::Row<'_>) -> rusqlite::Result<Permission> {
    // An "always" rule saved for a whole program that has verbs (`command:git`) would let a push through: it is retired on load, it
    // no longer applies, and the thread's line says why (docs/knowledge/permissions.md, "Rules by verb").
    let state: PermissionState = status_of(&row.get::<_, String>(8)?)?;
    let rule: String = row.get::<_, Option<String>>(11)?.unwrap_or_default();
    let retired = state == PermissionState::AlwaysAllowed && crate::policy::is_legacy_rule(&rule);
    Ok(Permission {
        id: PermissionId(row.get(0)?),
        task: TaskId(row.get(1)?),
        run: RunId(row.get(2)?),
        tool: row.get(3)?,
        title: row.get(4)?,
        why: row.get(5)?,
        detail: row.get(6)?,
        destructive: row.get::<_, i64>(7)? != 0,
        state,
        asked_ms: row.get(9)?,
        answered_ms: row.get(10)?,
        always: match row.get::<_, Option<String>>(14)? {
            Some(w) => w,
            None => crate::policy::rule_words(&rule),
        },
        person: row.get::<_, Option<String>>(12)?.and_then(|j| serde_json::from_str(&j).ok()),
        draft: row.get::<_, Option<String>>(13)?.and_then(|j| serde_json::from_str(&j).ok()),
        never: if retired { "This rule covered every command of the program, a push included, so Neko retired it. Answer Always again for a narrower one.".to_owned() } else { row.get::<_, Option<String>>(15)?.unwrap_or_default() },
        removed: retired || row.get::<_, Option<i64>>(16)?.is_some(),
    })
}

/// A rule's identity: its lines, in order of the alphabet, so the same rule answered twice reads as one.
fn rule_key(rule: &str) -> String {
    let mut lines: Vec<&str> = rule.split('\n').collect();
    lines.sort_unstable();
    lines.dedup();
    lines.join("\n")
}

const PERMISSION_COLUMNS: &str = "id, task_id, run_id, tool, title, why, detail, destructive, state, asked_ms, answered_ms";

impl Store {
    /// The newest error notice of a task: why its last attempt failed.
    pub fn newest_error_notice(&self, task: &TaskId) -> Result<Option<Part>, StoreError> {
        let mut st = self.conn.prepare_cached(&format!("SELECT {PART_COLUMNS} FROM parts WHERE task_id = ?1 AND kind = 'notice' ORDER BY seq DESC"))?;
        let mut rows = st.query_map([&task.0], part_of)?;
        while let Some(p) = rows.next().transpose()? {
            if matches!(p.body, PartBody::Notice { tone: neko_protocol::Tone::Error, .. }) {
                return Ok(Some(p));
            }
        }
        Ok(None)
    }

    /// The person opened the task (`read`), or asked for it to be unread again: it is read as of `now_ms`, or one tick before its
    /// last activity. Returns the task whole with its event.
    pub fn set_read(&mut self, id: &TaskId, read: bool, now_ms: i64) -> Result<(Task, u64), StoreError> {
        let tx = self.conn.transaction()?;
        if read {
            tx.execute("UPDATE tasks SET last_read_ms = MAX(last_read_ms, ?2), snooze_back = 0 WHERE id = ?1", params![id.0, now_ms])?;
        } else {
            tx.execute("UPDATE tasks SET last_read_ms = MAX(activity_ms - 1, 0) WHERE id = ?1", [&id.0])?;
        }
        let seq = log(&tx, now_ms, &id.0, if read { "task_read" } else { "task_unread" }, serde_json::json!({}))?;
        tx.commit()?;
        let task = self.get_task(id)?.ok_or(StoreError::Sqlite(rusqlite::Error::QueryReturnedNoRows))?;
        Ok((task, seq))
    }

    /// A task's status, with its event.
    pub fn set_task_status(&mut self, id: &TaskId, status: TaskStatus, now_ms: i64) -> Result<(Task, u64), StoreError> {
        let tx = self.conn.transaction()?;
        tx.execute("UPDATE tasks SET status = ?2, neko_acted = 0 WHERE id = ?1", params![id.0, status_name(status)])?;
        // A run that ended, a question or a request is something that happened in the thread; a stop is the person's own doing, and
        // a run starting is too.
        if matches!(status, TaskStatus::Done | TaskStatus::Failed | TaskStatus::Asked | TaskStatus::NeedsYou | TaskStatus::Interrupted) {
            tx.execute("UPDATE tasks SET activity_ms = MAX(activity_ms, ?2), settled_ms = NULL WHERE id = ?1", params![id.0, now_ms])?;
            crate::snooze::wake_early(&tx, &id.0, now_ms)?;
            // A kitten that reported, asked or failed is news for the thread it belongs to.
            crate::snooze::wake_root_early(&tx, &id.0, now_ms)?;
        }
        // A run starting (the person's message, a wake, a round) brings a settled thread back and wakes an archived one.
        if status == TaskStatus::Working {
            tx.execute("UPDATE tasks SET settled_ms = NULL, archived_ms = NULL WHERE id = ?1", [&id.0])?;
            crate::snooze::wake_early(&tx, &id.0, now_ms)?;
        }
        let seq = log(&tx, now_ms, &id.0, "task_status", serde_json::json!({ "status": status_name(status) }))?;
        tx.commit()?;
        let task = self.get_task(id)?.ok_or(StoreError::Sqlite(rusqlite::Error::QueryReturnedNoRows))?;
        Ok((task, seq))
    }

    /// A task's status, written only while `run` is the task's newest run: what one run's end decides never overwrites a run that
    /// started after it (docs/knowledge/runtimes.md, "When a run ends"). None: a newer run is there, and nothing was written.
    pub fn set_task_status_for_run(&mut self, id: &TaskId, run: &RunId, status: TaskStatus, now_ms: i64) -> Result<Option<(Task, u64)>, StoreError> {
        let newest: Option<String> = self.conn.query_row("SELECT id FROM runs WHERE task_id = ?1 ORDER BY started_ms DESC, id DESC LIMIT 1", [&id.0], |r| r.get(0)).optional()?;
        if newest.as_deref() != Some(run.0.as_str()) {
            return Ok(None);
        }
        self.set_task_status(id, status, now_ms).map(Some)
    }

    /// What Neko itself did last, as the row's second line ("Committed a1cfcc7", "Landed in main", "Undone"): written as the thread's
    /// latest line and counted as activity. The agent's next words replace it.
    pub fn set_note_line(&mut self, id: &TaskId, line: &str, now_ms: i64) -> Result<(Task, u64), StoreError> {
        let tx = self.conn.transaction()?;
        let line = crate::thread::latest_line(line);
        tx.execute("UPDATE tasks SET latest_line = ?2, activity_ms = MAX(activity_ms, ?3), neko_acted = 1 WHERE id = ?1", params![id.0, line, now_ms])?;
        let seq = log(&tx, now_ms, &id.0, "task_note_line", serde_json::json!({ "line": line }))?;
        tx.commit()?;
        let task = self.get_task(id)?.ok_or(StoreError::Sqlite(rusqlite::Error::QueryReturnedNoRows))?;
        Ok((task, seq))
    }

    /// A thread's own model, effort and access (protocol 30), all three at once. An empty model is none. Logged as `task_choices`.
    pub fn set_choices(&mut self, id: &TaskId, c: &neko_protocol::Choices, now_ms: i64) -> Result<(Task, u64), StoreError> {
        let tx = self.conn.transaction()?;
        let model = c.model.as_deref().map(str::trim).filter(|m| !m.is_empty());
        tx.execute("UPDATE tasks SET model = ?2, effort = ?3, access = ?4, recipe = ?5, account = ?6 WHERE id = ?1", params![id.0, model, c.effort.map(status_name), c.access.map(status_name), c.recipe.map(status_name), c.account.as_deref().filter(|a| !a.is_empty())])?;
        let seq = log(&tx, now_ms, &id.0, "task_choices", serde_json::json!({ "model": model, "effort": c.effort.map(status_name), "access": c.access.map(status_name), "recipe": c.recipe.map(status_name) }))?;
        tx.commit()?;
        let task = self.get_task(id)?.ok_or(StoreError::Sqlite(rusqlite::Error::QueryReturnedNoRows))?;
        Ok((task, seq))
    }

    /// Where the task works, if a run has prepared it.
    pub fn place(&self, id: &TaskId) -> Result<Option<Place>, StoreError> {
        let row = self
            .conn
            .query_row("SELECT workdir, branch, base_commit, repo, plain FROM tasks WHERE id = ?1", [&id.0], |r| {
                Ok(r.get::<_, Option<String>>(0)?.map(|workdir| -> rusqlite::Result<Place> {
                    Ok(Place { workdir, branch: r.get(1)?, base_commit: r.get(2)?, repo: r.get(3)?, plain: r.get::<_, i64>(4)? != 0 })
                }))
            })
            .optional()?;
        Ok(row.flatten().transpose()?)
    }

    pub fn set_place(&mut self, id: &TaskId, p: &Place, now_ms: i64) -> Result<u64, StoreError> {
        let tx = self.conn.transaction()?;
        tx.execute(
            "UPDATE tasks SET workdir = ?2, branch = ?3, base_commit = ?4, repo = ?5, plain = ?6 WHERE id = ?1",
            params![id.0, p.workdir, p.branch, p.base_commit, p.repo, p.plain as i64],
        )?;
        let seq = log(&tx, now_ms, &id.0, "task_place", serde_json::json!({ "branch": p.branch }))?;
        tx.commit()?;
        Ok(seq)
    }

    /// Stores a new run.
    pub fn insert_run(&mut self, r: &Run, now_ms: i64) -> Result<u64, StoreError> {
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO runs (id, task_id, runtime, model, status, started_ms, ended_ms, session, workdir, branch, reason, cat_id, rules_hash) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![r.id.0, r.task.0, r.runtime, r.model, status_name(r.status), r.started_ms, r.ended_ms, r.session, r.workdir, r.branch, r.reason, r.cat, r.rules_hash],
        )?;
        let seq = log(&tx, now_ms, &r.id.0, "run_started", serde_json::json!({ "task": r.task.0, "runtime": r.runtime }))?;
        tx.commit()?;
        Ok(seq)
    }

    /// Writes a run's changing fields: model, status, end, session, reason, changes and usage.
    pub fn update_run(&mut self, r: &Run, now_ms: i64) -> Result<u64, StoreError> {
        let tx = self.conn.transaction()?;
        let (files, added, removed) = r.changes.map_or((None, None, None), |c| (Some(c.files), Some(c.added), Some(c.removed)));
        tx.execute(
            "UPDATE runs SET model = ?2, status = ?3, ended_ms = ?4, session = ?5, reason = ?6, files = ?7, added = ?8, removed = ?9, ask = ?10 WHERE id = ?1",
            params![r.id.0, r.model, status_name(r.status), r.ended_ms, r.session, r.reason, files, added, removed, r.ask.as_ref().and_then(|a| serde_json::to_string(a).ok())],
        )?;
        if let Some(u) = &r.usage {
            tx.execute(
                "INSERT INTO usage (run_id, input_tokens, output_tokens, cached_tokens, cost_usd, model, pricing, reported_by, context_tokens, context_window, cache_write_tokens) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
                 ON CONFLICT(run_id) DO UPDATE SET input_tokens = ?2, output_tokens = ?3, cached_tokens = ?4, cost_usd = ?5, model = ?6, pricing = ?7, reported_by = ?8, context_tokens = ?9, context_window = ?10, cache_write_tokens = ?11",
                params![
                    r.id.0,
                    u.input_tokens as i64,
                    u.output_tokens as i64,
                    u.cached_tokens as i64,
                    u.cost_usd,
                    u.model,
                    status_name(u.pricing),
                    u.reported_by,
                    u.context_tokens.map(|n| n as i64),
                    u.context_window.map(|n| n as i64),
                    u.cache_write_tokens.map(|n| n as i64)
                ],
            )?;
        }
        let seq = log(&tx, now_ms, &r.id.0, "run_changed", serde_json::json!({ "status": status_name(r.status) }))?;
        tx.commit()?;
        Ok(seq)
    }

    pub fn get_run(&self, id: &RunId) -> Result<Option<Run>, StoreError> {
        let mut st = self.conn.prepare_cached(&format!("SELECT {RUN_COLUMNS} FROM runs r LEFT JOIN usage u ON u.run_id = r.id WHERE r.id = ?1"))?;
        Ok(st.query_row([&id.0], run_of).optional()?)
    }

    /// A task's runs, oldest first.
    pub fn runs_of(&self, task: &TaskId) -> Result<Vec<Run>, StoreError> {
        let mut st = self.conn.prepare_cached(&format!("SELECT {RUN_COLUMNS} FROM runs r LEFT JOIN usage u ON u.run_id = r.id WHERE r.task_id = ?1 ORDER BY r.started_ms, r.id"))?;
        let rows = st.query_map([&task.0], run_of)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// The next place in a task's transcript.
    pub fn next_part_seq(&self, task: &TaskId) -> Result<u64, StoreError> {
        Ok(self.conn.query_row("SELECT COALESCE(MAX(seq), 0) + 1 FROM parts WHERE task_id = ?1", [&task.0], |r| r.get::<_, i64>(0))? as u64)
    }

    /// Moves a part to the end of its task's transcript, at `now_ms`: words the person steered into a running agent go where the agent
    /// read them (docs/knowledge/composer.md). Returns it as it now is, with its event's number.
    pub fn move_part_to_end(&mut self, id: &PartId, now_ms: i64) -> Result<Option<(Part, u64)>, StoreError> {
        let tx = self.conn.transaction()?;
        let task: Option<String> = tx.query_row("SELECT task_id FROM parts WHERE id = ?1", [&id.0], |r| r.get(0)).optional()?;
        let Some(task) = task else { return Ok(None) };
        let next: i64 = tx.query_row("SELECT COALESCE(MAX(seq), 0) + 1 FROM parts WHERE task_id = ?1", [&task], |r| r.get(0))?;
        tx.execute("UPDATE parts SET seq = ?2, at_ms = ?3, ended_ms = ?3 WHERE id = ?1", params![id.0, next, now_ms])?;
        let seq = log(&tx, now_ms, &id.0, "part_moved", serde_json::json!({ "task": task, "seq": next }))?;
        let part = tx.query_row(&format!("SELECT {PART_COLUMNS} FROM parts WHERE id = ?1"), [&id.0], part_of)?;
        tx.commit()?;
        Ok(Some((part, seq)))
    }

    pub fn insert_part(&mut self, p: &Part, now_ms: i64) -> Result<u64, StoreError> {
        let tx = self.conn.transaction()?;
        tx.execute(
            &format!("INSERT INTO parts ({PART_COLUMNS}, kind) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)"),
            params![p.id.0, p.task.0, p.run.as_ref().map(|r| &r.0), p.seq as i64, serde_json::to_string(&p.body).unwrap_or_default(), p.at_ms, p.ended_ms, kind_of(&p.body)],
        )?;
        note_words(&tx, p, now_ms)?;
        let seq = log(&tx, now_ms, &p.id.0, "part_added", serde_json::json!({ "task": p.task.0, "kind": kind_of(&p.body) }))?;
        tx.commit()?;
        Ok(seq)
    }

    /// Rewrites a part whole (its words grew, it ended, its tool finished). One row, one event.
    pub fn update_part(&mut self, p: &Part, now_ms: i64) -> Result<u64, StoreError> {
        let tx = self.conn.transaction()?;
        tx.execute("UPDATE parts SET body = ?2, ended_ms = ?3 WHERE id = ?1", params![p.id.0, serde_json::to_string(&p.body).unwrap_or_default(), p.ended_ms])?;
        note_words(&tx, p, now_ms)?;
        let seq = log(&tx, now_ms, &p.id.0, "part_changed", serde_json::json!({ "bytes": p.body.text().len() }))?;
        tx.commit()?;
        Ok(seq)
    }

    /// A task's transcript, in order.
    pub fn parts_of(&self, task: &TaskId) -> Result<Vec<Part>, StoreError> {
        let mut st = self.conn.prepare_cached(&format!("SELECT {PART_COLUMNS} FROM parts WHERE task_id = ?1 ORDER BY seq"))?;
        let rows = st.query_map([&task.0], part_of)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Every merge card (protocol 29), oldest first: the few parts of kind `kitten_merge`.
    pub fn merge_cards(&self) -> Result<Vec<Part>, StoreError> {
        let mut st = self.conn.prepare_cached(&format!("SELECT {PART_COLUMNS} FROM parts WHERE kind = 'kitten_merge' ORDER BY seq"))?;
        let rows = st.query_map([], part_of)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Every card in which an agent suggested a cat (protocol 56), oldest first: the few parts of kind `cat_suggestion`.
    pub fn cat_suggestions(&self) -> Result<Vec<Part>, StoreError> {
        let mut st = self.conn.prepare_cached(&format!("SELECT {PART_COLUMNS} FROM parts WHERE kind = 'cat_suggestion' ORDER BY seq"))?;
        let rows = st.query_map([], part_of)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Stores a permission request with the rule an "always" answer would allow.
    pub fn insert_permission(&mut self, p: &Permission, rule: &str, now_ms: i64) -> Result<u64, StoreError> {
        let tx = self.conn.transaction()?;
        tx.execute(
            &format!("INSERT INTO permissions ({PERMISSION_COLUMNS}, rule, person, draft, always_words, never) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)"),
            params![p.id.0, p.task.0, p.run.0, p.tool, p.title, p.why, p.detail, p.destructive as i64, status_name(p.state), p.asked_ms, p.answered_ms, rule, p.person.as_ref().and_then(|a| serde_json::to_string(a).ok()), p.draft.as_ref().and_then(|d| serde_json::to_string(d).ok()), Some(p.always.as_str()), Some(p.never.as_str())],
        )?;
        let seq = log(&tx, now_ms, &p.id.0, "permission_asked", serde_json::json!({ "task": p.task.0, "tool": p.tool }))?;
        tx.commit()?;
        Ok(seq)
    }

    /// Moves a pending request to `state`. Refused (None) when it is no longer pending: a request is answered once.
    pub fn settle_permission(&mut self, id: &PermissionId, state: PermissionState, now_ms: i64) -> Result<Option<(Permission, u64)>, StoreError> {
        let tx = self.conn.transaction()?;
        let changed = tx.execute("UPDATE permissions SET state = ?2, answered_ms = ?3 WHERE id = ?1 AND state = 'pending'", params![id.0, status_name(state), now_ms])?;
        if changed == 0 {
            return Ok(None);
        }
        let seq = log(&tx, now_ms, &id.0, "permission_settled", serde_json::json!({ "state": status_name(state) }))?;
        tx.commit()?;
        Ok(self.get_permission(id)?.map(|p| (p, seq)))
    }

    /// Writes one row of the sent ledger (docs/knowledge/outbox.md). Returns the log's sequence number.
    pub fn insert_sent(&mut self, e: &neko_protocol::outbox::SentEntry, permission: &PermissionId) -> Result<u64, StoreError> {
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO sent (id, at_ms, task_id, title, cat_name, plugin, tool, what, input, edited, original, permission_id) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![e.id, e.at_ms, e.task.0, e.title, e.cat_name, e.plugin, e.tool, e.what, e.input.to_string(), e.edited as i64, e.original.as_ref().map(ToString::to_string), permission.0],
        )?;
        let seq = log(&tx, e.at_ms, &e.id, "sent", serde_json::json!({ "task": e.task.0, "plugin": e.plugin, "tool": e.tool, "edited": e.edited }))?;
        tx.commit()?;
        Ok(seq)
    }

    /// The sent ledger, newest first.
    pub fn ledger(&self, limit: usize) -> Result<Vec<neko_protocol::outbox::SentEntry>, StoreError> {
        let mut st = self.conn.prepare_cached("SELECT id, at_ms, task_id, title, cat_name, plugin, tool, what, input, edited, original FROM sent ORDER BY at_ms DESC, id DESC LIMIT ?1")?;
        let rows = st.query_map([limit as i64], |r| {
            Ok(neko_protocol::outbox::SentEntry {
                id: r.get(0)?,
                at_ms: r.get(1)?,
                task: TaskId(r.get(2)?),
                title: r.get(3)?,
                cat_name: r.get(4)?,
                plugin: r.get(5)?,
                tool: r.get(6)?,
                what: r.get(7)?,
                input: serde_json::from_str(&r.get::<_, String>(8)?).unwrap_or(serde_json::Value::Null),
                edited: r.get::<_, i64>(9)? != 0,
                original: r.get::<_, Option<String>>(10)?.and_then(|j| serde_json::from_str(&j).ok()),
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn get_permission(&self, id: &PermissionId) -> Result<Option<Permission>, StoreError> {
        let mut st = self.conn.prepare_cached(&format!("SELECT {PERMISSION_COLUMNS}, rule, person, draft, always_words, never, rule_removed_ms FROM permissions WHERE id = ?1"))?;
        Ok(st.query_row([&id.0], permission_of).optional()?)
    }

    pub fn permissions_of(&self, task: &TaskId) -> Result<Vec<Permission>, StoreError> {
        let mut st = self.conn.prepare_cached(&format!("SELECT {PERMISSION_COLUMNS}, rule, person, draft, always_words, never, rule_removed_ms FROM permissions WHERE task_id = ?1 ORDER BY asked_ms, id"))?;
        let rows = st.query_map([&task.0], permission_of)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// The run's requests still waiting.
    pub fn pending_of_run(&self, run: &RunId) -> Result<Vec<Permission>, StoreError> {
        let mut st = self.conn.prepare_cached(&format!("SELECT {PERMISSION_COLUMNS}, rule, person, draft, always_words, never, rule_removed_ms FROM permissions WHERE run_id = ?1 AND state = 'pending' ORDER BY asked_ms"))?;
        let rows = st.query_map([&run.0], permission_of)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Every request still waiting, in any task, oldest first ("Needs you").
    pub fn pending_permissions(&self) -> Result<Vec<Permission>, StoreError> {
        let mut st = self.conn.prepare_cached(&format!("SELECT {PERMISSION_COLUMNS}, rule, person, draft, always_words, never, rule_removed_ms FROM permissions WHERE state = 'pending' ORDER BY asked_ms, id"))?;
        let rows = st.query_map([], permission_of)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// The rules the person answered "Always allow" for in this thread: its own and its kittens', wherever the task is in it.
    pub fn always_rules(&self, task: &TaskId) -> Result<Vec<String>, StoreError> {
        // A thread and its kittens share them: the root thread's, and every kitten's under it (docs/knowledge/permissions.md).
        let root: String = self.conn.query_row("SELECT COALESCE(root_id, id) FROM tasks WHERE id = ?1", [&task.0], |r| r.get(0)).optional()?.unwrap_or_else(|| task.0.clone());
        let mut st = self.conn.prepare_cached(
            "SELECT p.rule FROM permissions p JOIN tasks t ON t.id = p.task_id WHERE (t.id = ?1 OR t.root_id = ?1) AND p.state = 'always_allowed' AND p.rule_removed_ms IS NULL AND p.rule IS NOT NULL AND p.rule != ''",
        )?;
        let rows = st.query_map([&root], |r| r.get::<_, String>(0))?;
        // A rule saved before rules had verbs is retired (see `permission_of`).
        Ok(rows.collect::<Result<Vec<_>, _>>()?.into_iter().filter(|r| !crate::policy::is_legacy_rule(r)).collect())
    }

    /// The answers that made a rule still standing in a thread and its kittens, oldest first (the thread's Overview lists them).
    pub fn rules_of(&self, task: &TaskId) -> Result<Vec<Permission>, StoreError> {
        let root: String = self.conn.query_row("SELECT COALESCE(root_id, id) FROM tasks WHERE id = ?1", [&task.0], |r| r.get(0)).optional()?.unwrap_or_else(|| task.0.clone());
        let cols = PERMISSION_COLUMNS.split(", ").map(|c| format!("p.{c}")).collect::<Vec<_>>().join(", ");
        let mut st = self.conn.prepare_cached(&format!(
            "SELECT {cols}, p.rule, p.person, p.draft, p.always_words, p.never, p.rule_removed_ms FROM permissions p JOIN tasks t ON t.id = p.task_id WHERE (t.id = ?1 OR t.root_id = ?1) AND p.state = 'always_allowed' AND p.rule_removed_ms IS NULL AND p.rule IS NOT NULL AND p.rule != '' ORDER BY p.answered_ms, p.id"
        ))?;
        let rows = st.query_map([&root], |r| Ok((permission_of(r)?, r.get::<_, String>(11)?)))?;
        // Two answers that made the same rule are one rule: the oldest stands for it.
        let mut seen = std::collections::HashSet::new();
        Ok(rows.collect::<Result<Vec<_>, _>>()?.into_iter().filter(|(p, rule)| !p.removed && seen.insert(rule_key(rule))).map(|(p, _)| p).collect())
    }

    /// Takes away the rule an "always" answer made, and every other answer in the thread that made the same rule: from the next
    /// request on it asks again. Empty when that answer made none (or its rule is gone already).
    pub fn remove_rule(&mut self, id: &PermissionId, now_ms: i64) -> Result<Vec<(Permission, u64)>, StoreError> {
        let Some(first) = self.get_permission(id)? else { return Ok(Vec::new()) };
        let key = self.conn.query_row("SELECT rule FROM permissions WHERE id = ?1", [&id.0], |r| r.get::<_, Option<String>>(0))?.map(|r| rule_key(&r));
        let mut ids: Vec<PermissionId> = vec![id.clone()];
        if let Some(key) = key {
            let root: String = self.conn.query_row("SELECT COALESCE(root_id, id) FROM tasks WHERE id = ?1", [&first.task.0], |r| r.get(0)).optional()?.unwrap_or_else(|| first.task.0.clone());
            let mut st = self.conn.prepare_cached("SELECT p.id, p.rule FROM permissions p JOIN tasks t ON t.id = p.task_id WHERE (t.id = ?1 OR t.root_id = ?1) AND p.state = 'always_allowed' AND p.rule_removed_ms IS NULL AND p.id != ?2")?;
            let same: Vec<PermissionId> = st
                .query_map(params![root, id.0], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?)))?
                .collect::<Result<Vec<_>, _>>()?
                .into_iter()
                .filter(|(_, r)| r.as_deref().map(rule_key).as_ref() == Some(&key))
                .map(|(i, _)| PermissionId(i))
                .collect();
            ids.extend(same);
        }
        let mut out = Vec::new();
        for pid in ids {
            let tx = self.conn.transaction()?;
            let changed = tx.execute("UPDATE permissions SET rule_removed_ms = ?2 WHERE id = ?1 AND state = 'always_allowed' AND rule_removed_ms IS NULL", params![pid.0, now_ms])?;
            if changed == 0 {
                continue;
            }
            let seq = log(&tx, now_ms, &pid.0, "rule_removed", serde_json::json!({}))?;
            tx.commit()?;
            if let Some(p) = self.get_permission(&pid)? {
                out.push((p, seq));
            }
        }
        Ok(out)
    }

    /// The settings, with their defaults for what was never set.
    pub fn settings(&self) -> Result<Settings, StoreError> {
        let get = |k: &str| self.conn.query_row("SELECT value FROM settings WHERE key = ?1", [k], |r| r.get::<_, String>(0)).optional();
        let runtime = get("runtime")?.unwrap_or_else(|| "claude".to_owned());
        let permission_mode = get("permission_mode")?.and_then(|m| status_of::<PermissionMode>(&m).ok()).unwrap_or_default();
        let own_mcp = get("own_mcp")?.is_some_and(|v| v == "yes");
        let queue_first = get("queue_first")?.is_some_and(|v| v == "yes");
        let ask_first_subagent = get("ask_first_subagent")?.is_some_and(|v| v == "yes");
        let mac_may_sleep = get("mac_may_sleep")?.is_some_and(|v| v == "yes");
        let resume_after_restart = get("resume_after_restart")?.is_some_and(|v| v == "yes");
        let settle_after_done = get("settle_after_done")?.is_some_and(|v| v == "yes");
        Ok(Settings { runtime, permission_mode, own_mcp, queue_first, ask_first_subagent, mac_may_sleep, resume_after_restart, settle_after_done })
    }

    pub fn set_settings(&mut self, s: &Settings, now_ms: i64) -> Result<u64, StoreError> {
        let tx = self.conn.transaction()?;
        for (k, v) in [("runtime", s.runtime.clone()), ("permission_mode", status_name(s.permission_mode)), ("own_mcp", if s.own_mcp { "yes" } else { "no" }.to_owned()), ("queue_first", if s.queue_first { "yes" } else { "no" }.to_owned()), ("ask_first_subagent", if s.ask_first_subagent { "yes" } else { "no" }.to_owned()), ("mac_may_sleep", if s.mac_may_sleep { "yes" } else { "no" }.to_owned()), ("resume_after_restart", if s.resume_after_restart { "yes" } else { "no" }.to_owned()), ("settle_after_done", if s.settle_after_done { "yes" } else { "no" }.to_owned())] {
            tx.execute("INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = ?2", params![k, v])?;
        }
        let seq = log(&tx, now_ms, "settings", "settings_changed", serde_json::json!({ "runtime": s.runtime, "permission_mode": status_name(s.permission_mode), "own_mcp": s.own_mcp, "queue_first": s.queue_first, "ask_first_subagent": s.ask_first_subagent, "mac_may_sleep": s.mac_may_sleep, "resume_after_restart": s.resume_after_restart, "settle_after_done": s.settle_after_done }))?;
        tx.commit()?;
        Ok(seq)
    }

    /// What the runs started since `from_ms` used, as reported.
    pub fn day_usage(&self, from_ms: i64) -> Result<UsageTotal, StoreError> {
        let mut st = self.conn.prepare_cached("SELECT u.input_tokens, u.output_tokens, u.cost_usd, u.pricing FROM usage u JOIN runs r ON r.id = u.run_id WHERE r.started_ms >= ?1")?;
        let mut total = UsageTotal::default();
        let mut rows = st.query([from_ms])?;
        while let Some(r) = rows.next()? {
            total.runs += 1;
            total.input_tokens += r.get::<_, i64>(0)? as u64;
            total.output_tokens += r.get::<_, i64>(1)? as u64;
            if let Some(c) = r.get::<_, Option<f64>>(2)? {
                total.cost_usd = Some(total.cost_usd.unwrap_or(0.0) + c);
                if r.get::<_, String>(3)? != "charged" {
                    total.api_equivalent = true;
                }
            }
        }
        Ok(total)
    }

    /// After a daemon restart: every run still marked running was cut off. It becomes interrupted, its task too, its pending
    /// requests expire and its open parts close, keeping every word written. Returns the tasks touched.
    pub fn interrupt_leftovers(&mut self, now_ms: i64) -> Result<Vec<TaskId>, StoreError> {
        let mut st = self.conn.prepare("SELECT id, task_id FROM runs WHERE status = 'running'")?;
        let left: Vec<(String, String)> = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
        drop(st);
        let mut tasks = Vec::new();
        for (run, task) in left {
            let tx = self.conn.transaction()?;
            tx.execute(
                "UPDATE runs SET status = 'interrupted', ended_ms = COALESCE(ended_ms, ?2), reason = COALESCE(reason, 'Neko stopped while this was running.') WHERE id = ?1",
                params![run, now_ms],
            )?;
            tx.execute("UPDATE tasks SET status = 'interrupted', activity_ms = MAX(activity_ms, ?2) WHERE id = ?1", params![task, now_ms])?;
            tx.execute("UPDATE permissions SET state = 'expired', answered_ms = ?2 WHERE run_id = ?1 AND state = 'pending'", params![run, now_ms])?;
            let open: Vec<(String, String)> = {
                let mut q = tx.prepare("SELECT id, body FROM parts WHERE run_id = ?1 AND ended_ms IS NULL")?;
                q.query_map([&run], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?
            };
            for (id, body) in open {
                let Ok(mut b) = serde_json::from_str::<PartBody>(&body) else { continue };
                match &mut b {
                    PartBody::Agent { done, .. } | PartBody::Thinking { done, .. } => *done = true,
                    PartBody::Tool { state, .. } if *state == neko_protocol::ToolState::Running => *state = neko_protocol::ToolState::Failed,
                    _ => {}
                }
                tx.execute("UPDATE parts SET body = ?2, ended_ms = ?3 WHERE id = ?1", params![id, serde_json::to_string(&b).unwrap_or_default(), now_ms])?;
            }
            log(&tx, now_ms, &run, "run_interrupted", serde_json::json!({ "task": task }))?;
            tx.commit()?;
            tasks.push(TaskId(task));
        }
        Ok(tasks)
    }

    /// Runs still marked running.
    pub fn running_runs(&self) -> Result<Vec<RunId>, StoreError> {
        let mut st = self.conn.prepare("SELECT id FROM runs WHERE status = ?1")?;
        let rows = st.query_map([status_name(RunStatus::Running)], |r| Ok(RunId(r.get(0)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
}
