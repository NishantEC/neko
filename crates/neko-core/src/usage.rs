//! Usage you can read at a glance (docs/knowledge/usage.md): what the runs used by kind, project, thread and kitten, and the limit
//! windows Claude Code reported. Everything is read from what the daemon stored from the CLI's own stream; nothing is estimated.

use std::collections::HashMap;

use neko_protocol::usage::model_key;
use neko_protocol::{KittenUsage, LimitWindow, ModelUsage, ProjectUsage, TaskId, ThreadTotals, ThreadUsage, UsageReport, UsageSum};
use rusqlite::params;

use crate::runtime::LimitReport;
use crate::store::{Store, StoreError};

/// What one run's `usage` row says, split into the four kinds. `input_tokens` is stored with the cache write counted in it, so the
/// fresh input is what is left; a run recorded before Neko kept the write separately counts it all as input.
fn sum_of(input: i64, output: i64, read: i64, write: Option<i64>, cost: Option<f64>, pricing: &str) -> UsageSum {
    let write = write.unwrap_or(0).max(0).min(input.max(0));
    UsageSum {
        runs: 1,
        input_tokens: (input.max(0) - write) as u64,
        output_tokens: output.max(0) as u64,
        cache_read_tokens: read.max(0) as u64,
        cache_write_tokens: write as u64,
        cost_usd: cost,
        api_equivalent: cost.is_some() && pricing != "charged",
    }
}

const ROWS: &str = "SELECT t.id, t.title, t.sub_number, t.root_id, COALESCE(rt.title, t.title), COALESCE(rt.workspace_id, t.workspace_id), COALESCE(w.name, ''), \
    u.input_tokens, u.output_tokens, u.cached_tokens, u.cache_write_tokens, u.cost_usd, u.pricing, u.model \
    FROM usage u JOIN runs r ON r.id = u.run_id JOIN tasks t ON t.id = r.task_id \
    LEFT JOIN tasks rt ON rt.id = t.root_id LEFT JOIN workspaces w ON w.id = COALESCE(rt.workspace_id, t.workspace_id)";

/// A side question's usage row with its thread and project, the columns `ROWS` has after the ids.
const SIDE_ROWS: &str = "SELECT t.id, t.title, t.workspace_id, COALESCE(w.name, ''), s.input_tokens, s.output_tokens, s.cached_tokens, s.cache_write_tokens, s.cost_usd, s.pricing \
    FROM side_usage s JOIN tasks t ON t.id = s.task_id LEFT JOIN workspaces w ON w.id = t.workspace_id";

impl Store {
    /// What the runs that started at or after `from_ms` used, split by project, thread and kitten, with the limits as last reported.
    pub fn usage_report(&self, from_ms: i64) -> Result<UsageReport, StoreError> {
        let mut st = self.conn.prepare_cached(&format!("{ROWS} WHERE r.started_ms >= ?1"))?;
        let mut rows = st.query([from_ms])?;
        let mut report = UsageReport { from_ms, ..Default::default() };
        let mut by_model: HashMap<String, ModelUsage> = HashMap::new();
        let mut side_rows: Vec<(String, String, String, String, String, UsageSum)> = Vec::new();
        // workspace -> (name, thread -> usage)
        let mut projects: HashMap<String, (String, HashMap<String, ThreadUsage>)> = HashMap::new();
        while let Some(r) = rows.next()? {
            let (task, title, number, root): (String, String, Option<String>, Option<String>) = (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?);
            let (thread_title, workspace, ws_name): (String, String, String) = (r.get(4)?, r.get(5)?, r.get(6)?);
            let sum = sum_of(r.get(7)?, r.get(8)?, r.get(9)?, r.get(10)?, r.get(11)?, &r.get::<_, String>(12)?);
            report.total.add(&sum);
            let m = by_model.entry(model_key(&r.get::<_, Option<String>>(13)?.unwrap_or_default())).or_default();
            m.sum.add(&sum);
            m.costed_runs += u32::from(sum.cost_usd.is_some());
            let thread = root.clone().unwrap_or_else(|| task.clone());
            let entry = projects.entry(workspace).or_insert_with(|| (ws_name, HashMap::new()));
            let t = entry.1.entry(thread.clone()).or_insert_with(|| ThreadUsage { task: TaskId(thread.clone()), title: thread_title, own: UsageSum::default(), kittens: Vec::new(), side: UsageSum::default() });
            if root.is_some() {
                report.kittens.add(&sum);
                match t.kittens.iter_mut().find(|k| k.task.0 == task) {
                    Some(k) => k.sum.add(&sum),
                    None => t.kittens.push(KittenUsage { task: TaskId(task), title, number, sum }),
                }
            } else {
                t.own.add(&sum);
            }
        }
        drop(rows);
        drop(st);
        // Side questions (`side-and-fork.md`): no run of their own, so each is under the thread it was asked in.
        let mut side = self.conn.prepare_cached(&format!("{SIDE_ROWS} WHERE s.at_ms >= ?1"))?;
        let mut rows = side.query([from_ms])?;
        while let Some(r) = rows.next()? {
            let (thread, title, workspace, ws_name): (String, String, String, String) = (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?);
            let sum = sum_of(r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, &r.get::<_, String>(9)?);
            side_rows.push((thread, title, workspace, ws_name, String::new(), sum));
        }
        for (thread, title, workspace, ws_name, _, sum) in side_rows {
            report.total.add(&sum);
            report.side.add(&sum);
            let entry = projects.entry(workspace).or_insert_with(|| (ws_name, HashMap::new()));
            let t = entry.1.entry(thread.clone()).or_insert_with(|| ThreadUsage { task: TaskId(thread.clone()), title, own: UsageSum::default(), kittens: Vec::new(), side: UsageSum::default() });
            t.side.add(&sum);
        }
        for (workspace, (name, threads)) in projects {
            let mut threads: Vec<ThreadUsage> = threads.into_values().collect();
            for t in &mut threads {
                t.kittens.sort_by(|a, b| b.sum.total_tokens().cmp(&a.sum.total_tokens()).then(a.number.cmp(&b.number)).then(a.task.0.cmp(&b.task.0)));
            }
            threads.sort_by(|a, b| b.whole().total_tokens().cmp(&a.whole().total_tokens()).then(a.task.0.cmp(&b.task.0)));
            report.projects.push(ProjectUsage { workspace, name, threads });
        }
        report.projects.sort_by(|a, b| b.whole().total_tokens().cmp(&a.whole().total_tokens()).then(a.workspace.cmp(&b.workspace)));
        report.limits = self.limits()?;
        report.by_model = ranked(by_model);
        Ok(report)
    }

    /// What each model's runs that started at or after `from_ms` used and cost, as Claude Code reported: the Model chip's menu and the
    /// Usage page's split. Runs of removed threads are not here (their rows went with them); side questions have no model.
    pub fn model_costs(&self, from_ms: i64) -> Result<Vec<ModelUsage>, StoreError> {
        let mut st = self.conn.prepare_cached(&format!("{ROWS} WHERE r.started_ms >= ?1"))?;
        let mut rows = st.query([from_ms])?;
        let mut by_model: HashMap<String, ModelUsage> = HashMap::new();
        while let Some(r) = rows.next()? {
            let sum = sum_of(r.get(7)?, r.get(8)?, r.get(9)?, r.get(10)?, r.get(11)?, &r.get::<_, String>(12)?);
            let m = by_model.entry(model_key(&r.get::<_, Option<String>>(13)?.unwrap_or_default())).or_default();
            m.sum.add(&sum);
            m.costed_runs += u32::from(sum.cost_usd.is_some());
        }
        Ok(ranked(by_model))
    }

    /// A thread's use with its kittens', since it began.
    pub fn thread_totals(&self, thread: &TaskId) -> Result<ThreadTotals, StoreError> {
        let mut st = self.conn.prepare_cached(&format!("{ROWS} WHERE t.id = ?1 OR t.root_id = ?1"))?;
        let mut rows = st.query(params![thread.0])?;
        let mut totals = ThreadTotals { task: thread.clone(), sum: UsageSum::default(), kittens: UsageSum::default(), side: UsageSum::default() };
        while let Some(r) = rows.next()? {
            let kitten = r.get::<_, Option<String>>(3)?.is_some();
            let sum = sum_of(r.get(7)?, r.get(8)?, r.get(9)?, r.get(10)?, r.get(11)?, &r.get::<_, String>(12)?);
            totals.sum.add(&sum);
            if kitten {
                totals.kittens.add(&sum);
            }
        }
        drop(rows);
        drop(st);
        let mut side = self.conn.prepare_cached(&format!("{SIDE_ROWS} WHERE s.task_id = ?1"))?;
        let mut rows = side.query(params![thread.0])?;
        while let Some(r) = rows.next()? {
            let sum = sum_of(r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, &r.get::<_, String>(9)?);
            totals.sum.add(&sum);
            totals.side.add(&sum);
        }
        Ok(totals)
    }

    /// Keeps what a side question used, under its thread: the figures Claude Code reported, as a run's are kept (`input_tokens` counts
    /// the cache write too).
    #[allow(clippy::too_many_arguments)]
    pub fn record_side_usage(&mut self, id: &str, task: &TaskId, at_ms: i64, input: u64, output: u64, cached: u64, write: Option<u64>, cost: Option<f64>, pricing: neko_protocol::Pricing) -> Result<(), StoreError> {
        self.conn.execute(
            "INSERT OR REPLACE INTO side_usage (id, task_id, at_ms, input_tokens, output_tokens, cached_tokens, cache_write_tokens, cost_usd, pricing) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![id, task.0, at_ms, input as i64, output as i64, cached as i64, write.map(|w| w as i64), cost, crate::store::status_name(pricing)],
        )?;
        Ok(())
    }

    /// The newest report of each limit window of every account, the default account first and the short window first in each.
    pub fn limits(&self) -> Result<Vec<LimitWindow>, StoreError> {
        let mut st = self.conn.prepare_cached("SELECT account, kind, utilization, status, resets_at_ms, seen_ms FROM limits")?;
        let rows = st.query_map([], |r| Ok(LimitWindow { account: r.get(0)?, kind: r.get(1)?, utilization: r.get(2)?, status: r.get(3)?, resets_at_ms: r.get(4)?, seen_ms: r.get(5)? }))?;
        let mut windows = rows.collect::<Result<Vec<_>, _>>()?;
        let kind_rank = |k: &str| match k {
            "five_hour" => 0,
            "seven_day" => 1,
            "seven_day_opus" => 2,
            "seven_day_sonnet" => 3,
            "seven_day_overage_included" => 4,
            _ => 5,
        };
        windows.sort_by(|a, b| (a.account != neko_protocol::accounts::DEFAULT, &a.account, kind_rank(&a.kind)).cmp(&(b.account != neko_protocol::accounts::DEFAULT, &b.account, kind_rank(&b.kind))));
        Ok(windows)
    }

    /// [`Store::record_limits_for`] for the default account.
    pub fn record_limits(&mut self, reports: &[LimitReport], now_ms: i64) -> Result<Option<u64>, StoreError> {
        self.record_limits_for(neko_protocol::accounts::DEFAULT, reports, now_ms)
    }

    /// Keeps what a limit event said for `account`. A window not named is left as it was. Fields the event left out keep their earlier
    /// value, unless the reset time moved: then it is a new window and the old share no longer says anything. Returns the store's
    /// revision when a window changed (the screens are told), None when it only said the same again.
    pub fn record_limits_for(&mut self, account: &str, reports: &[LimitReport], now_ms: i64) -> Result<Option<u64>, StoreError> {
        let before: Vec<LimitWindow> = self.limits()?.into_iter().filter(|w| w.account == account).collect();
        let tx = self.conn.transaction()?;
        let mut changed = false;
        for rep in reports {
            let old = before.iter().find(|w| w.kind == rep.kind);
            // "Allowed", with no share and no reset time, says nothing worth keeping about a window nobody knows yet.
            if old.is_none() && rep.utilization.is_none() && rep.resets_at.is_none() && rep.status.as_deref().is_none_or(|st| st == "allowed") {
                continue;
            }
            let resets = rep.resets_at.map(|s| s * 1000).or(old.and_then(|o| o.resets_at_ms));
            let same_window = rep.resets_at.is_none() || old.is_some_and(|o| o.resets_at_ms == resets);
            let utilization = rep.utilization.or(old.filter(|_| same_window).and_then(|o| o.utilization));
            let status = rep.status.clone().or(old.map(|o| o.status.clone())).unwrap_or_default();
            if old.is_some_and(|o| o.utilization == utilization && o.status == status && o.resets_at_ms == resets) {
                tx.execute("UPDATE limits SET seen_ms = ?3 WHERE account = ?1 AND kind = ?2", params![account, rep.kind, now_ms])?;
                continue;
            }
            changed = true;
            tx.execute(
                "INSERT INTO limits (account, kind, utilization, status, resets_at_ms, seen_ms) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT(account, kind) DO UPDATE SET utilization = ?3, status = ?4, resets_at_ms = ?5, seen_ms = ?6",
                params![account, rep.kind, utilization, status, resets, now_ms],
            )?;
        }
        let seq = if changed { Some(crate::records::log_event(&tx, now_ms, "limits", "limits_changed", serde_json::json!({ "account": account }))?) } else { None };
        tx.commit()?;
        Ok(seq)
    }
}

/// The groups with their keys filled in, biggest first (ties by name).
fn ranked(groups: HashMap<String, ModelUsage>) -> Vec<ModelUsage> {
    let mut v: Vec<ModelUsage> = groups.into_iter().map(|(k, mut m)| { m.model = k; m }).collect();
    v.sort_by(|a, b| b.sum.total_tokens().cmp(&a.sum.total_tokens()).then(a.model.cmp(&b.model)));
    v
}
