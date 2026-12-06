//! Making a thread of an imported session (docs/knowledge/import.md): one transaction, the session's file untouched.

use std::path::Path;

use neko_protocol::{Part, PartBody, PartId, Pricing, RunId, Task, TaskId, TaskStatus, Tone, Workspace};

use crate::import::{Session, Step, Tokens, tool_body};

/// What an import made.
pub struct Brought {
    pub task: Task,
    /// The event that says it was made.
    pub revision: u64,
    /// The person's messages brought in.
    pub turns: u32,
}

struct RunRow {
    id: String,
    model: Option<String>,
    started: i64,
    ended: i64,
    tokens: Option<Tokens>,
}

/// The one line a run's card says about Undo.
const WHY_NO_UNDO: &str = "it was run in Claude Code, before Neko kept checkpoints";

impl crate::Core {
    /// Makes one thread of `session` in `workspace`, in one transaction: the person's words, a run for each message with the agent's
    /// words and steps, and its usage, marked as imported with `mark`. `listed_in` is the folder the session was kept for: a follow-up
    /// works there and resumes the session, where Claude Code can find it (not in a copy of its own).
    pub fn import_session(&mut self, workspace: &Workspace, listed_in: &str, session: &Session, mark: &(String, String)) -> Result<Brought, crate::StoreError> {
        let now = self.clock.now_ms();
        let folder = workspace.folder.clone();
        let workdir = if Path::new(listed_in).is_dir() { listed_in.to_owned() } else { folder.clone().unwrap_or_else(|| listed_in.to_owned()) };
        let first = session.turns.iter().find_map(|t| t.words.clone()).unwrap_or_else(|| "Claude Code session".to_owned());
        let created = session.started_ms.unwrap_or(now);
        let activity = session.ended_ms.unwrap_or(created).max(created);
        let id = TaskId(format!("task_{}", self.ids.next_id(now)));
        let latest = session
            .turns
            .iter()
            .rev()
            .flat_map(|t| t.steps.iter().rev())
            .find_map(|s| if let Step::Said { text, .. } = s { Some(crate::thread::latest_line(text)) } else { None })
            .unwrap_or_default();
        let task = Task {
            id: id.clone(),
            workspace: workspace.id.clone(),
            words: first.clone(),
            title: neko_protocol::title::short_title(&first),
            created_ms: created,
            status: TaskStatus::Done,
            folder,
            cat: None,
            in_folder: true,
            from_branch: None,
            round: None,
            last_read_ms: now.max(activity),
            activity_ms: activity,
            latest_line: latest,
            failure_line: String::new(),
            thread_status: neko_protocol::ThreadStatus::Idle,
            needs_you: false,
            subagent: None,
            pinned: false,
            settled: false,
            archived: false,
            snoozed_until_ms: None,
            back_from_snooze: false,
            cattain: false,
            started_by: None,
            waits: Vec::new(),
            neko_acted: false,
            choices: Default::default(),
        };
        // The transcript, built first so the transaction holds only writes.
        let mut parts: Vec<(String, Option<String>, i64, &'static str, String, i64)> = Vec::new();
        let mut add = |ids: &mut Box<dyn crate::clock::Ids>, run: Option<&RunId>, body: PartBody, at: i64, kind: &'static str| {
            let seq = parts.len() as i64 + 1;
            let part = Part { id: PartId(format!("part_{}", ids.next_id(now))), task: id.clone(), run: run.cloned(), seq: seq as u64, body, at_ms: at, ended_ms: Some(at) };
            parts.push((part.id.0.clone(), part.run.as_ref().map(|r| r.0.clone()), seq, kind, serde_json::to_string(&part.body).unwrap_or_default(), at));
        };
        add(&mut self.ids, None, PartBody::Notice { tone: Tone::Info, text: mark.0.clone(), next: Some(mark.1.clone()), failure: None, busy: None }, created, "notice");
        let mut runs: Vec<RunRow> = Vec::new();
        let mut turns = 0u32;
        for t in &session.turns {
            let run = RunId(format!("run_{}", self.ids.next_id(now)));
            if let Some(words) = &t.words {
                turns += 1;
                // The first message is the thread's own words (`tasks.words`), which the window draws first: not a part, as in a thread Neko ran.
                if turns > 1 || t.words.as_deref() != Some(first.as_str()) {
                    add(&mut self.ids, None, PartBody::Person { text: words.clone() }, t.at_ms, "person");
                }
            }
            for step in &t.steps {
                match step {
                    Step::Said { text, at_ms } => add(&mut self.ids, Some(&run), PartBody::Agent { text: text.clone(), done: true }, *at_ms, "agent"),
                    Step::Tool { at_ms, .. } => {
                        if let Some(body) = tool_body(step, &workdir) {
                            add(&mut self.ids, Some(&run), body, *at_ms, "tool");
                        }
                    }
                }
            }
            runs.push(RunRow { id: run.0, model: t.model.clone(), started: t.at_ms, ended: t.ended_ms.max(t.at_ms), tokens: t.tokens });
        }
        let tx = self.store.conn.transaction()?;
        crate::store::insert_task(&tx, &task)?;
        tx.execute("UPDATE tasks SET workdir = ?2, plain = 1 WHERE id = ?1", rusqlite::params![task.id.0, workdir])?;
        for r in &runs {
            tx.execute(
                "INSERT INTO runs (id, task_id, runtime, model, status, started_ms, ended_ms, session, workdir, undo_state, undo_why) VALUES (?1, ?2, 'claude', ?3, 'done', ?4, ?5, ?6, ?7, 'unavailable', ?8)",
                rusqlite::params![r.id, task.id.0, r.model, r.started, r.ended, session.id, workdir, WHY_NO_UNDO],
            )?;
            if let Some(k) = r.tokens {
                tx.execute(
                    "INSERT INTO usage (run_id, input_tokens, output_tokens, cached_tokens, cost_usd, model, pricing, reported_by, context_tokens, context_window, cache_write_tokens) VALUES (?1, ?2, ?3, ?4, NULL, ?5, ?6, 'Claude Code (imported)', ?7, NULL, ?8)",
                    rusqlite::params![r.id, (k.input + k.cache_write) as i64, k.output as i64, k.cache_read as i64, r.model, crate::store::status_name(Pricing::Unknown), (k.context > 0).then_some(k.context as i64), k.cache_write as i64],
                )?;
            }
        }
        {
            let mut st = tx.prepare_cached("INSERT INTO parts (id, task_id, run_id, seq, kind, body, at_ms, ended_ms) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)")?;
            for (pid, run, seq, kind, body, at) in &parts {
                st.execute(rusqlite::params![pid, task.id.0, run, seq, kind, body, at])?;
            }
        }
        tx.execute("INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = ?2", rusqlite::params![format!("imported:{}", session.id), task.id.0])?;
        tx.execute(
            "INSERT INTO events (at_ms, workspace_id, subject, kind, data) VALUES (?1, ?2, ?3, 'task_imported', ?4)",
            rusqlite::params![now, workspace.id, task.id.0, serde_json::json!({ "turns": turns, "parts": parts.len(), "unreadable": session.unreadable }).to_string()],
        )?;
        let revision = tx.last_insert_rowid() as u64;
        tx.commit()?;
        let task = self.store.get_task(&task.id)?.unwrap_or(task);
        Ok(Brought { task, revision, turns })
    }
}
