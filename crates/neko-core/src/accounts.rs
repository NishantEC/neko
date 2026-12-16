//! What the store keeps about Claude accounts (docs/knowledge/accounts.md): a row each with a name and a configuration folder, the
//! account a thread's runs use, and the account a cat's or a project's new threads use (`settings` rows). Whether an account is signed
//! in is never stored: it is what the CLI itself says (`claude auth status`), asked by the daemon.
//!
//! Neko never reads, copies or stores what is inside an account's folder. The only thing it does with the folder is set
//! `CLAUDE_CONFIG_DIR` in a run's environment (never `HOME`).

use neko_protocol::accounts::{self, Account, DEFAULT};
use neko_protocol::{Task, TaskId};
use rusqlite::{OptionalExtension, params};

use crate::store::{Store, StoreError};

/// Why an account could not be added, renamed or removed, in words for the person.
#[derive(Debug, PartialEq, Eq)]
pub enum AccountError {
    Name(String),
    Refused(String),
    Store(String),
}

impl From<StoreError> for AccountError {
    fn from(e: StoreError) -> Self {
        AccountError::Store(e.to_string())
    }
}

impl From<rusqlite::Error> for AccountError {
    fn from(e: rusqlite::Error) -> Self {
        AccountError::Store(e.to_string())
    }
}

fn name_key(name: &str) -> String {
    name.to_lowercase()
}

impl Store {
    fn account_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Account> {
        Ok(Account { id: r.get(0)?, name: r.get(1)?, runtime: r.get(4)?, folder: r.get(2)?, signed_in: None, login: None, threads: 0, out_until_ms: None, created_ms: r.get(3)?, projects: Vec::new(), cats: Vec::new() })
    }

    /// Every account, the default one first, then in the order they were added. Nothing about sign-in or limits: the daemon fills those.
    pub fn accounts(&self) -> Result<Vec<Account>, StoreError> {
        let mut st = self.conn.prepare_cached("SELECT id, name, folder, created_ms, runtime FROM accounts ORDER BY id != 'default', id != 'codex-default', id != 'gemini-default', created_ms, id")?;
        let rows = st.query_map([], Self::account_row)?;
        let mut v = rows.collect::<Result<Vec<_>, _>>()?;
        for a in &mut v {
            a.threads = self.conn.query_row("SELECT COUNT(*) FROM tasks WHERE account = ?1 AND parent_id IS NULL", [&a.id], |r| r.get::<_, i64>(0))? as u32;
        }
        let mut st = self.conn.prepare_cached("SELECT key, value FROM settings WHERE key LIKE 'account:cat:%' OR key LIKE 'account:project:%' ORDER BY key")?;
        let set: Vec<(String, String)> = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
        for (key, account) in set {
            let Some(a) = v.iter_mut().find(|a| a.id == account) else { continue };
            if let Some(cat) = key.strip_prefix("account:cat:") {
                a.cats.push(cat.to_owned());
            } else if let Some(ws) = key.strip_prefix("account:project:") {
                a.projects.push(ws.to_owned());
            }
        }
        Ok(v)
    }

    pub fn account(&self, id: &str) -> Result<Option<Account>, StoreError> {
        Ok(self.accounts()?.into_iter().find(|a| a.id == id))
    }

    /// Adds an account. `folder` is the configuration folder, already made absolute. The name is cleaned and must be new (without regard
    /// to case); the folder must not be another account's or Claude Code's own.
    pub fn add_account(&mut self, id: &str, name: &str, folder: &str, now_ms: i64) -> Result<(Account, u64), AccountError> {
        self.add_account_for(id, accounts::CLAUDE, name, folder, now_ms)
    }

    /// Adds an account of a runtime (`claude`, `codex` or `gemini`).
    pub fn add_account_for(&mut self, id: &str, runtime: &str, name: &str, folder: &str, now_ms: i64) -> Result<(Account, u64), AccountError> {
        let name = accounts::clean_name(name).ok_or_else(|| AccountError::Name("Give the account a name, such as Work or Personal.".to_owned()))?;
        if self.accounts()?.iter().filter(|a| !accounts::is_other_default(&a.id)).count() >= accounts::MAX_ACCOUNTS {
            return Err(AccountError::Refused(format!("Neko keeps at most {} accounts.", accounts::MAX_ACCOUNTS)));
        }
        if self.conn.query_row("SELECT 1 FROM accounts WHERE name_key = ?1", [name_key(&name)], |_| Ok(())).optional()?.is_some() {
            return Err(AccountError::Name(format!("There is already an account called {name}.")));
        }
        if self.conn.query_row("SELECT 1 FROM accounts WHERE folder = ?1", [folder], |_| Ok(())).optional()?.is_some() {
            return Err(AccountError::Refused("Another account already uses that folder.".to_owned()));
        }
        let tx = self.conn.transaction()?;
        tx.execute("INSERT INTO accounts (id, name, name_key, runtime, folder, created_ms) VALUES (?1, ?2, ?3, ?4, ?5, ?6)", params![id, name, name_key(&name), runtime, folder, now_ms])?;
        let seq = crate::records::log_event(&tx, now_ms, id, "account_added", serde_json::json!({ "name": name }))?;
        tx.commit()?;
        let a = self.account(id)?.ok_or_else(|| AccountError::Store("the account was not kept".to_owned()))?;
        Ok((a, seq))
    }

    pub fn rename_account(&mut self, id: &str, name: &str, now_ms: i64) -> Result<(Account, u64), AccountError> {
        let name = accounts::clean_name(name).ok_or_else(|| AccountError::Name("Give the account a name, such as Work or Personal.".to_owned()))?;
        if self.account(id)?.is_none() {
            return Err(AccountError::Refused("There is no such account.".to_owned()));
        }
        if self.conn.query_row("SELECT 1 FROM accounts WHERE name_key = ?1 AND id != ?2", params![name_key(&name), id], |_| Ok(())).optional()?.is_some() {
            return Err(AccountError::Name(format!("There is already an account called {name}.")));
        }
        let tx = self.conn.transaction()?;
        tx.execute("UPDATE accounts SET name = ?2, name_key = ?3 WHERE id = ?1", params![id, name, name_key(&name)])?;
        let seq = crate::records::log_event(&tx, now_ms, id, "account_renamed", serde_json::json!({ "name": name }))?;
        tx.commit()?;
        let a = self.account(id)?.ok_or_else(|| AccountError::Store("the account was not kept".to_owned()))?;
        Ok((a, seq))
    }

    /// Takes an account off the list; its folder is never touched. The default account stays, and so does one that threads are on (a
    /// thread's session lives in its account's folder, so it cannot move).
    pub fn remove_account(&mut self, id: &str, now_ms: i64) -> Result<u64, AccountError> {
        if id == DEFAULT {
            return Err(AccountError::Refused("The default account is Claude Code's own and stays.".to_owned()));
        }
        if id == accounts::CODEX_DEFAULT {
            return Err(AccountError::Refused("The Codex account is Codex's own and stays.".to_owned()));
        }
        if id == accounts::GEMINI_DEFAULT {
            return Err(AccountError::Refused("The Gemini account is Gemini's own and stays.".to_owned()));
        }
        let Some(a) = self.account(id)? else { return Err(AccountError::Refused("There is no such account.".to_owned())) };
        if a.threads > 0 {
            let n = if a.threads == 1 { "One thread is".to_owned() } else { format!("{} threads are", a.threads) };
            return Err(AccountError::Refused(format!("{n} on {}: a thread's conversation lives in its account's folder, so it cannot move. Remove the account when no thread uses it.", a.name)));
        }
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM accounts WHERE id = ?1", [id])?;
        tx.execute("DELETE FROM limits WHERE account = ?1", [id])?;
        tx.execute("DELETE FROM settings WHERE key LIKE 'account:%' AND value = ?1", [id])?;
        let seq = crate::records::log_event(&tx, now_ms, id, "account_removed", serde_json::json!({}))?;
        tx.commit()?;
        Ok(seq)
    }

    /// The account a thread's runs use, pinned: set by the person before its first run, or by its first run (from its cat, its project
    /// or the default). Logged as `task_choices`, like the thread's other choices.
    pub fn set_task_account(&mut self, task: &TaskId, account: &str, now_ms: i64) -> Result<(Task, u64), StoreError> {
        let tx = self.conn.transaction()?;
        tx.execute("UPDATE tasks SET account = ?2 WHERE id = ?1", params![task.0, account])?;
        let seq = crate::records::log_event(&tx, now_ms, &task.0, "task_account", serde_json::json!({ "account": account }))?;
        tx.commit()?;
        let t = self.get_task(task)?.ok_or(StoreError::Sqlite(rusqlite::Error::QueryReturnedNoRows))?;
        Ok((t, seq))
    }

    /// The account a run used, written when it starts (a run from before accounts used the default one).
    pub fn set_run_account(&mut self, run: &neko_protocol::RunId, account: &str) -> Result<(), StoreError> {
        self.conn.execute("UPDATE runs SET account = ?2 WHERE id = ?1", params![run.0, account])?;
        Ok(())
    }

    /// The account the run that holds `session` used: the conversation lives in that account's folder, so a run on another account
    /// cannot resume it (docs/knowledge/accounts.md, "Continuing on another account").
    pub fn account_of_session(&self, task: &TaskId, session: &str) -> Result<Option<String>, StoreError> {
        let a: Option<Option<String>> = self.conn.query_row("SELECT account FROM runs WHERE task_id = ?1 AND session = ?2 ORDER BY started_ms DESC LIMIT 1", params![task.0, session], |r| r.get(0)).optional()?;
        Ok(a.flatten())
    }

    /// The runtime and the account the run that holds `session` used: a conversation lives in that runtime's own session files and in that
    /// account's folder, so a run on another runtime or account cannot resume it (docs/knowledge/codex.md, accounts.md).
    pub fn origin_of_session(&self, task: &TaskId, session: &str) -> Result<Option<(String, String)>, StoreError> {
        let row: Option<(String, Option<String>)> = self.conn.query_row("SELECT runtime, account FROM runs WHERE task_id = ?1 AND session = ?2 ORDER BY started_ms DESC LIMIT 1", params![task.0, session], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
        Ok(row.map(|(runtime, account)| {
            let account = account.unwrap_or_else(|| accounts::default_of(&runtime).unwrap_or(DEFAULT).to_owned());
            (runtime, account)
        }))
    }

    fn account_key(scope: accounts::AccountScope, id: &str) -> String {
        match scope {
            accounts::AccountScope::Cat => format!("account:cat:{id}"),
            accounts::AccountScope::Project => format!("account:project:{id}"),
        }
    }

    /// The account a cat's or a project's new threads use; None: not set.
    pub fn account_default_of(&self, scope: accounts::AccountScope, id: &str) -> Result<Option<String>, StoreError> {
        Ok(self.conn.query_row("SELECT value FROM settings WHERE key = ?1", [Self::account_key(scope, id)], |r| r.get(0)).optional()?)
    }

    pub fn set_account_default(&mut self, scope: accounts::AccountScope, id: &str, account: Option<&str>) -> Result<(), StoreError> {
        let key = Self::account_key(scope, id);
        match account.filter(|a| *a != DEFAULT) {
            Some(a) => {
                self.conn.execute("INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = ?2", params![key, a])?;
            }
            None => {
                self.conn.execute("DELETE FROM settings WHERE key = ?1", [key])?;
            }
        }
        Ok(())
    }

    /// The account a thread's next run uses: its own choice, else its cat's, else its project's, else the default one. A kitten has
    /// its thread's. An id that is no longer an account (removed) reads as the default.
    pub fn resolve_account(&self, task: &Task) -> Result<String, StoreError> {
        // A kitten that was started on another runtime or account than its thread (`start_subagent {runtime}`) keeps its own.
        if task.subagent.is_some()
            && let Some(own) = task.choices.account.as_deref()
            && self.conn.query_row("SELECT 1 FROM accounts WHERE id = ?1", [own], |_| Ok(())).optional()?.is_some()
        {
            return Ok(own.to_owned());
        }
        let root;
        let task = match &task.subagent {
            Some(s) if s.root != task.id => {
                root = self.get_task(&s.root)?;
                root.as_ref().unwrap_or(task)
            }
            _ => task,
        };
        let known = |id: &str| -> Result<bool, StoreError> { Ok(self.conn.query_row("SELECT 1 FROM accounts WHERE id = ?1", [id], |_| Ok(())).optional()?.is_some()) };
        let mut candidates: Vec<String> = Vec::new();
        candidates.extend(task.choices.account.clone());
        if let Some(cat) = task.cat.as_deref() {
            candidates.extend(self.account_default_of(accounts::AccountScope::Cat, cat)?);
        }
        candidates.extend(self.account_default_of(accounts::AccountScope::Project, &task.workspace)?);
        for c in candidates {
            if known(&c)? {
                return Ok(c);
            }
        }
        Ok(DEFAULT.to_owned())
    }

    /// Until when `account` is known to be out of its usage limit at `now_ms`: the latest reset among its windows Claude Code reported
    /// `rejected` that have not reset yet. None when it is not known to be out.
    pub fn account_out_until(&self, account: &str, now_ms: i64) -> Result<Option<i64>, StoreError> {
        Ok(self.limits()?.into_iter().filter(|w| w.account == account && w.status == "rejected").filter_map(|w| w.resets_at_ms).filter(|r| *r > now_ms).max())
    }
}

