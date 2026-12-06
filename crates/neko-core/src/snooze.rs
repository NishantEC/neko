//! Snooze (docs/knowledge/threads.md): the person sends a thread away until a time. It leaves the list and Needs you, and comes back
//! unread, on top, with a quiet "Back from snooze" mark: at its time, or sooner when something new happens in it (the agent's words, a
//! run's end, a request, a question, a kitten's report or request, a run starting). Opening it clears the mark.
//!
//! The rules are here: the store does not know what time is "tomorrow morning"; the daemon turns the person's choice into an instant
//! (`neko_protocol::snooze`) with its own clock and hands the instant in.

use neko_protocol::{Task, TaskId, ThreadStatus};
use rusqlite::{params, Transaction};

use crate::records::log_event;
use crate::store::{Store, StoreError};

/// Why this cannot be snoozed now, in the words a person reads; None when it can. A thread that works is refused, unless the work
/// is waiting on the person (a request): putting that off is what snooze is for.
pub fn refusal(t: &Task) -> Option<&'static str> {
    if !t.is_thread() {
        return Some("A kitten is not a thread of its own.");
    }
    if t.cattain {
        return Some("A cat's own thread stays where it is.");
    }
    if t.archived {
        return Some("It is archived. Restore it first.");
    }
    if t.thread_status == ThreadStatus::Working && !t.needs_you {
        return Some("It is working. Snooze it when it stops.");
    }
    None
}

/// Something new happened in the thread (or, for a status, in one of its kittens): a snooze ends now and the thread is unread and on
/// top. Written in the transaction of the change itself, so a restart loses none.
pub(crate) fn wake_early(tx: &Transaction<'_>, id: &str, now_ms: i64) -> rusqlite::Result<()> {
    tx.execute(
        "UPDATE tasks SET snoozed_until_ms = NULL, snooze_back = 1, activity_ms = MAX(activity_ms, ?2) WHERE snoozed_until_ms IS NOT NULL AND id = ?1",
        params![id, now_ms],
    )?;
    Ok(())
}

/// The same for the thread a kitten belongs to.
pub(crate) fn wake_root_early(tx: &Transaction<'_>, id: &str, now_ms: i64) -> rusqlite::Result<()> {
    tx.execute(
        "UPDATE tasks SET snoozed_until_ms = NULL, snooze_back = 1, activity_ms = MAX(activity_ms, ?2)
         WHERE snoozed_until_ms IS NOT NULL AND id = (SELECT root_id FROM tasks WHERE id = ?1)",
        params![id, now_ms],
    )?;
    Ok(())
}

impl Store {
    /// Snoozes a thread until `until_ms`, or ends its snooze (`None`; the thread goes back as it was, not marked). Returns the task
    /// whole with its event. The caller has checked [`refusal`]. A snoozed thread is no longer settled; a pin stays.
    pub fn set_snooze(&mut self, id: &TaskId, until_ms: Option<i64>, now_ms: i64) -> Result<(Task, u64), StoreError> {
        let tx = self.conn.transaction()?;
        tx.execute("UPDATE tasks SET snoozed_until_ms = ?2, snooze_back = 0, settled_ms = CASE WHEN ?2 IS NULL THEN settled_ms ELSE NULL END WHERE id = ?1", params![id.0, until_ms])?;
        let seq = log_event(&tx, now_ms, &id.0, if until_ms.is_some() { "task_snoozed" } else { "task_unsnoozed" }, serde_json::json!({ "until_ms": until_ms }))?;
        tx.commit()?;
        let task = self.get_task(id)?.ok_or(StoreError::Sqlite(rusqlite::Error::QueryReturnedNoRows))?;
        Ok((task, seq))
    }

    /// The housekeeping: every thread whose time has come is back, unread and on top. Returns them (each with its event) and the
    /// time of the next one still snoozed (None when none is).
    pub fn wake_snoozed(&mut self, now_ms: i64, stamp_ms: i64) -> Result<(Vec<(Task, u64)>, Option<i64>), StoreError> {
        let due: Vec<String> = {
            let mut st = self.conn.prepare_cached("SELECT id FROM tasks WHERE snoozed_until_ms IS NOT NULL AND snoozed_until_ms <= ?1 ORDER BY snoozed_until_ms, id")?;
            st.query_map([now_ms], |r| r.get(0))?.collect::<Result<_, _>>()?
        };
        let mut woken = Vec::new();
        for id in due {
            let tx = self.conn.transaction()?;
            tx.execute("UPDATE tasks SET snoozed_until_ms = NULL, snooze_back = 1, activity_ms = MAX(activity_ms, ?2) WHERE id = ?1", params![id, stamp_ms])?;
            let seq = log_event(&tx, stamp_ms, &id, "task_snooze_ended", serde_json::json!({}))?;
            tx.commit()?;
            if let Some(t) = self.get_task(&TaskId(id))? {
                woken.push((t, seq));
            }
        }
        let next: Option<i64> = self.conn.query_row("SELECT MIN(snoozed_until_ms) FROM tasks WHERE snoozed_until_ms IS NOT NULL", [], |r| r.get(0))?;
        Ok((woken, next))
    }
}
