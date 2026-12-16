//! Claude accounts (docs/knowledge/accounts.md): each a name and a configuration folder. A run on an account has `CLAUDE_CONFIG_DIR` set to
//! its folder and nothing else changed (never `HOME`). Neko never reads, copies or stores what is inside a folder, and never switches
//! account by itself: a thread stays on the account its first run used, and only the person's press moves work to another (Continue on
//! the out-of-limit card, `fork.rs`).
//!
//! Whether an account is signed in is what the CLI itself says (`claude auth status --json` with the folder in its environment), kept for a
//! minute. It spends nothing and reads no credential; Neko keeps only whether it is signed in and how.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use neko_core::accounts::AccountError;
use neko_protocol::accounts::{self, Account, AccountChoice, AccountScope, DEFAULT};
use neko_protocol::{Change, ErrorCode, Need, NeedsItem, Reply, Request, ServerMessage, Task, TaskId};

use crate::server::{Shared, lock};

/// How old what the CLI said about an account may be.
const FRESH: Duration = Duration::from_secs(60);

type Status = (Option<bool>, Option<String>);

/// What the CLI last said of each account: its id and folder, when, and the answer.
static STATUS: Mutex<Vec<(String, Instant, Status)>> = Mutex::new(Vec::new());

/// The accounts as `list` last built them, for what must not wait on the CLI (a list of Needs you asked by a screen).
static LAST: Mutex<Vec<Account>> = Mutex::new(Vec::new());

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

fn key_of(a: &Account) -> String {
    format!("{}\u{0}{}", a.id, a.folder.as_deref().unwrap_or(""))
}

fn forget(a: &Account) {
    let k = key_of(a);
    lock(&STATUS).retain(|(key, _, _)| *key != k);
}

/// The runtime an account logs in to (`claude`, `codex`, `gemini`), or the first one Neko has when it is none Neko knows.
fn runtime_of(shared: &Shared, runtime: &str) -> Option<Arc<dyn neko_core::runtime::Runtime>> {
    shared.runs.runtimes.iter().find(|r| r.id() == runtime).or_else(|| shared.runs.runtimes.first()).cloned()
}

/// How a login is worded: "Claude subscription (Max)", "ChatGPT subscription".
fn vendor(runtime: &str) -> &'static str {
    match runtime {
        accounts::CODEX => "ChatGPT",
        accounts::GEMINI => "Google",
        _ => "Claude",
    }
}

/// Whether an account is signed in and how, from the CLI, no older than `max_age`. The default account is detection's (Claude Code's own
/// folder); another is the CLI asked with its folder. Never called with a lock held: it may run the CLI.
fn status_of(shared: &Shared, a: &Account, max_age: Duration) -> Status {
    let Some(runtime) = runtime_of(shared, &a.runtime) else { return (None, None) };
    let Some(folder) = a.folder.as_deref().filter(|_| !a.is_default()) else {
        let d = shared.runs.detections(max_age).remove(runtime.id()).unwrap_or_default();
        return (if d.found { d.signed_in } else { None }, d.login.map(|l| l.words(vendor(&a.runtime))));
    };
    let key = key_of(a);
    if let Some((_, at, s)) = lock(&STATUS).iter().find(|(k, _, _)| *k == key)
        && at.elapsed() < max_age
    {
        return s.clone();
    }
    let (signed_in, login) = runtime.account_status(Path::new(folder));
    let s: Status = (signed_in, login.map(|l| l.words(vendor(&a.runtime))));
    let mut cache = lock(&STATUS);
    cache.retain(|(k, _, _)| *k != key);
    cache.push((key, Instant::now(), s.clone()));
    s
}

/// The accounts, the default one first, with what the CLI said about each (no older than `max_age`), the threads on each and who is out of a
/// limit now. The store is read first and released; the CLI is asked after.
pub fn list(shared: &Shared, max_age: Duration) -> Vec<Account> {
    let (mut rows, now) = {
        let core = lock(&shared.core);
        let now = core.now();
        let mut rows = core.store.accounts().unwrap_or_default();
        for a in &mut rows {
            a.out_until_ms = core.store.account_out_until(&a.id, now).ok().flatten();
        }
        (rows, now)
    };
    let _ = now;
    for a in &mut rows {
        let (signed_in, login) = status_of(shared, a, max_age);
        a.signed_in = signed_in;
        a.login = login;
    }
    *lock(&LAST) = rows.clone();
    rows
}

/// Tells every screen the accounts changed (and Needs you looks again: an account that can take over came or went).
pub fn changed(shared: &Shared) {
    let accounts = list(shared, FRESH);
    let revision = lock(&shared.core).store.revision().unwrap_or(0);
    shared.broadcast(&ServerMessage::Event { revision, change: Change::AccountsChanged { accounts } });
    shared.needs_changed();
}

/// The accounts as `list` last built them, without asking the CLI anything.
pub fn last() -> Vec<Account> {
    lock(&LAST).clone()
}

/// A sign-in terminal ended (or a screen asked again): the CLI is asked afresh and every screen told.
pub fn refresh(shared: &Shared) {
    for a in lock(&shared.core).store.accounts().unwrap_or_default() {
        forget(&a);
    }
    changed(shared);
}

fn refused(code: ErrorCode, words: impl Into<String>) -> Reply {
    Reply::error(code, words)
}

fn failed(e: AccountError) -> Reply {
    match e {
        AccountError::Name(w) => refused(ErrorCode::InvalidName, w),
        AccountError::Refused(w) => refused(ErrorCode::Refused, w),
        AccountError::Store(w) => refused(ErrorCode::Internal, w),
    }
}

/// The account `id` as it is now, with the CLI asked afresh.
fn fresh_one(shared: &Shared, id: &str) -> Option<Account> {
    let mut a = lock(&shared.core).store.account(id).ok().flatten()?;
    forget(&a);
    let (signed_in, login) = status_of(shared, &a, Duration::ZERO);
    a.signed_in = signed_in;
    a.login = login;
    Some(a)
}

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").filter(|h| !h.is_empty()).map(PathBuf::from)
}

/// `~/…` as an absolute path.
fn expand(folder: &str) -> Option<PathBuf> {
    let f = folder.trim();
    if f == "~" {
        return home();
    }
    match f.strip_prefix("~/") {
        Some(rest) => home().map(|h| h.join(rest)),
        None => Some(PathBuf::from(f)),
    }
}

/// Answers the requests about accounts that need no terminal.
pub fn handle(shared: &Arc<Shared>, conn: u64, request: Request) -> Reply {
    match request {
        Request::ListAccounts { fresh } => {
            if fresh {
                for a in lock(&shared.core).store.accounts().unwrap_or_default() {
                    forget(&a);
                }
            }
            Reply::Accounts { accounts: list(shared, FRESH) }
        }
        Request::AddAccount { name, folder, runtime } => add(shared, &name, folder.as_deref(), runtime.as_deref().unwrap_or(accounts::CLAUDE)),
        Request::RenameAccount { account, name } => {
            let made = {
                let mut core = lock(&shared.core);
                let now = core.now();
                core.store.rename_account(&account, &name, now)
            };
            match made {
                Ok(_) => {
                    changed(shared);
                    fresh_one(shared, &account).map_or_else(|| refused(ErrorCode::NotFound, "There is no such account."), |account| Reply::Account { account })
                }
                Err(e) => failed(e),
            }
        }
        Request::RemoveAccount { account } => {
            let gone = {
                let mut core = lock(&shared.core);
                let now = core.now();
                core.store.remove_account(&account, now)
            };
            match gone {
                Ok(_) => {
                    changed(shared);
                    Reply::Ok
                }
                Err(e) => failed(e),
            }
        }
        Request::SetAccount { task, account } => set_for_thread(shared, &task, &account),
        Request::SetAccountDefault { scope, id, account } => set_default(shared, scope, &id, account.as_deref()),
        Request::SignInAccount { account, cols, rows } => sign_in(shared, conn, &account, cols, rows),
        Request::ContinueOnAccount { task, account } => continue_on(shared, &task, &account),
        _ => refused(ErrorCode::Internal, "Not an account request."),
    }
}

fn add(shared: &Arc<Shared>, name: &str, folder: Option<&str>, runtime: &str) -> Reply {
    if accounts::default_of(runtime).is_none() || !shared.runs.runtimes.iter().any(|r| r.id() == runtime) {
        return refused(ErrorCode::Refused, format!("Neko cannot run {runtime} yet."));
    }
    let Some(clean) = accounts::clean_name(name) else { return refused(ErrorCode::InvalidName, "Give the account a name, such as Work or Personal.") };
    let Some(home) = home() else { return refused(ErrorCode::Refused, "Neko cannot find your home folder to put the account's folder in.") };
    let chosen = match folder.map(str::trim).filter(|f| !f.is_empty()) {
        Some(f) => match expand(f) {
            Some(p) => p,
            None => return refused(ErrorCode::InvalidFolder, "That folder cannot be used."),
        },
        None => PathBuf::from(accounts::proposed_folder_for(runtime, &clean, &home.to_string_lossy())),
    };
    if !chosen.is_absolute() {
        return refused(ErrorCode::InvalidFolder, match runtime {
            accounts::CODEX => "Give the folder as a full path, such as ~/.codex-work.",
            accounts::GEMINI => "Give the folder as a full path, such as ~/.gemini-work.",
            _ => "Give the folder as a full path, such as ~/.claude-work.",
        });
    }
    // The runtime's own folder is its default account's; the home folder itself is no account's.
    if chosen == home.join(".claude") || chosen == home.join(".codex") || chosen == home.join(".gemini") || chosen == home || chosen == Path::new("/") {
        return refused(ErrorCode::Refused, "That folder is an agent's own, which is its default account. Choose another folder.");
    }
    if chosen.exists() && !chosen.is_dir() {
        return refused(ErrorCode::InvalidFolder, "That path is a file, not a folder.");
    }
    if !chosen.exists()
        && let Err(e) = make_private(&chosen)
    {
        return refused(ErrorCode::InvalidFolder, format!("Neko could not make that folder: {e}"));
    }
    let made = {
        let mut core = lock(&shared.core);
        let now = core.now();
        let id = core.new_id("acct");
        core.store.add_account_for(&id, runtime, &clean, &chosen.to_string_lossy(), now).map(|(a, _)| a)
    };
    match made {
        Ok(a) => {
            changed(shared);
            Reply::Account { account: fresh_one(shared, &a.id).unwrap_or(a) }
        }
        Err(e) => failed(e),
    }
}

/// Makes a folder only its owner can enter (a configuration folder holds a login).
fn make_private(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(path)
}

/// The account a thread's first run will use is chosen before the run: afterwards the thread stays where it is.
pub fn set_for_thread(shared: &Arc<Shared>, task: &TaskId, account: &str) -> Reply {
    let (t, known) = {
        let core = lock(&shared.core);
        (core.store.get_task(task).ok().flatten(), core.store.account(account).ok().flatten().is_some())
    };
    let Some(t) = t else { return refused(ErrorCode::NotFound, "There is no such thread.") };
    if !known {
        return refused(ErrorCode::NotFound, "There is no such account.");
    }
    if t.subagent.is_some() {
        return refused(ErrorCode::Refused, "A kitten works on its thread's account.");
    }
    if t.choices.account.as_deref() == Some(account) {
        return Reply::Task { task: t };
    }
    let mut core = lock(&shared.core);
    let now = core.now();
    // The thread's runtime now: its pinned account's, else the one a run would use. A model belongs to one runtime: going to the other one
    // drops it (the Provider menu then offers that runtime's own), so a Claude alias is never sent to Codex nor the other way.
    let before = core.store.resolve_account(&t).ok().and_then(|id| core.store.account(&id).ok().flatten()).map(|a| a.runtime);
    let after = core.store.account(account).ok().flatten().map(|a| a.runtime);
    let changed_runtime = before != after;
    match core.store.set_task_account(task, account, now).and_then(|(t, rev)| {
        if changed_runtime && t.choices.model.is_some() {
            let c = neko_protocol::Choices { model: None, ..t.choices.clone() };
            core.store.set_choices(task, &c, now)
        } else {
            Ok((t, rev))
        }
    }) {
        Ok((task, revision)) => {
            drop(core);
            shared.broadcast(&ServerMessage::Event { revision, change: Change::TaskUpdated { task: task.clone() } });
            changed(shared);
            Reply::Task { task }
        }
        Err(e) => refused(ErrorCode::Internal, e.to_string()),
    }
}

/// What a Continue tells the new session to do first: the summary above it holds what was asked and which files changed.
const CONTINUE_WORDS: &str = "Carry on where the last run stopped. It ran out of its usage limit partway through the last ask; the summary above says what was asked and which files changed.";

/// The out-of-limit card's **Continue on <account>** (docs/knowledge/accounts.md): the same thread goes on with the person's press, on
/// the account chosen. It sets the thread's account and starts a run at once; the run start path sees the conversation lives in another
/// account's folder and starts a session of its own, told what was done so far (`handoff`). Nothing here is ever asked by Neko itself.
pub fn continue_on(shared: &Arc<Shared>, task_id: &TaskId, account_id: &str) -> Reply {
    let Some(source) = lock(&shared.core).store.get_task(task_id).ok().flatten() else {
        return Reply::error(ErrorCode::NotFound, "There is no such thread.");
    };
    if source.subagent.is_some() {
        return refused(ErrorCode::Refused, "A kitten works on its thread's account. Continue its thread.");
    }
    let from = resolve(shared, &source);
    if from == account_id {
        return refused(ErrorCode::Refused, "This thread is on that account already.");
    }
    // The CLI is asked (it may take a moment) before anything is locked.
    let accounts = list(shared, Duration::from_secs(60));
    let Some(target) = accounts.iter().find(|a| a.id == account_id).cloned() else { return refused(ErrorCode::NotFound, "There is no such account.") };
    let now = lock(&shared.core).now();
    if accounts.iter().find(|a| a.id == from).is_some_and(|a| a.runtime != target.runtime) {
        return refused(ErrorCode::Refused, format!("{} belongs to another agent, and a conversation cannot go there.", target.name));
    }
    if target.signed_in != Some(true) {
        return refused(ErrorCode::Refused, format!("{} is not signed in. Sign it in under Settings \u{25b8} Accounts first.", target.name));
    }
    if target.out_until_ms.is_some_and(|u| u > now) {
        return refused(ErrorCode::Refused, format!("{} is out of its usage limit too.", target.name));
    }
    if lock(&shared.runs.active).contains_key(task_id) {
        return Reply::error(ErrorCode::Busy, "Neko is already working on this thread.");
    }
    if lock(&shared.core).store.runs_of(task_id).unwrap_or_default().is_empty() {
        return refused(ErrorCode::Refused, "This thread has not run yet: choose the account on its Account chip.");
    }
    match set_for_thread(shared, task_id, account_id) {
        Reply::Task { task } => match crate::runs::start_shown(shared, task.clone(), CONTINUE_WORDS.to_owned()) {
            Ok(_) => Reply::Task { task: lock(&shared.core).store.get_task(task_id).ok().flatten().unwrap_or(task) },
            Err(r) => r,
        },
        other => other,
    }
}

fn set_default(shared: &Arc<Shared>, scope: AccountScope, id: &str, account: Option<&str>) -> Reply {
    {
        let mut core = lock(&shared.core);
        if let Some(a) = account.filter(|a| *a != DEFAULT)
            && core.store.account(a).ok().flatten().is_none()
        {
            return refused(ErrorCode::NotFound, "There is no such account.");
        }
        if let Err(e) = core.store.set_account_default(scope, id, account) {
            return refused(ErrorCode::Internal, e.to_string());
        }
    }
    changed(shared);
    Reply::Ok
}

/// Sign-in: `claude auth login` with the account's folder in a terminal of Neko's own, so the person completes the browser sign-in
/// themselves. Nothing typed or shown in it is read, kept or sent anywhere.
fn sign_in(shared: &Arc<Shared>, conn: u64, account: &str, cols: Option<u16>, rows: Option<u16>) -> Reply {
    let Some(a) = lock(&shared.core).store.account(account).ok().flatten() else { return refused(ErrorCode::NotFound, "There is no such account.") };
    let Some(runtime) = runtime_of(shared, &a.runtime) else { return refused(ErrorCode::Refused, "That agent is not installed on this Mac.") };
    let Some(folder) = a.folder.as_deref().map(PathBuf::from) else {
        // The agent's own folder: the person signs in as they always did, in Terminal.
        return refused(ErrorCode::Refused, format!("The {} account is {}'s own. Run `{}` in Terminal to sign it in.", a.name, runtime.name(), runtime.sign_in_line()));
    };
    if !folder.exists() {
        let _ = make_private(&folder);
    }
    let Some(cmd) = runtime.sign_in_command(&folder) else { return refused(ErrorCode::Refused, format!("{} is not installed on this Mac.", runtime.name())) };
    forget(&a);
    crate::terminals::open_sign_in(shared, conn, &a, &cmd, cols.unwrap_or(neko_protocol::terminal::DEFAULT_COLS), rows.unwrap_or(neko_protocol::terminal::DEFAULT_ROWS))
}

/// The account a run of `task` would use now, without pinning it.
pub fn resolve(shared: &Shared, task: &Task) -> String {
    lock(&shared.core).store.resolve_account(task).unwrap_or_else(|_| DEFAULT.to_owned())
}

/// The account a run of `task` uses, pinned on its thread the first time: the thread's own choice, else its cat's, its project's, else the
/// default one. Returns its id and its configuration folder (None for the default account: Claude Code's own, with no variable set).
pub fn pin_for_run(shared: &Arc<Shared>, task: &Task) -> (String, Option<PathBuf>) {
    let (id, folder, pinned) = {
        let mut core = lock(&shared.core);
        // A kitten started on another runtime or account than its thread has one of its own (`start_subagent {runtime}`): it is pinned on the kitten.
        let own = task.subagent.is_some() && core.store.get_task(&task.id).ok().flatten().is_some_and(|t| t.choices.account.is_some());
        let root = match &task.subagent {
            Some(s) if !own => core.store.get_task(&s.root).ok().flatten().unwrap_or_else(|| task.clone()),
            _ => core.store.get_task(&task.id).ok().flatten().unwrap_or_else(|| task.clone()),
        };
        let id = core.store.resolve_account(&root).unwrap_or_else(|_| DEFAULT.to_owned());
        let mut pinned = None;
        if root.choices.account.as_deref() != Some(id.as_str()) {
            let now = core.now();
            if let Ok((t, revision)) = core.store.set_task_account(&root.id, &id, now) {
                pinned = Some((t, revision));
            }
        }
        let folder = core.store.account(&id).ok().flatten().and_then(|a| a.folder).map(PathBuf::from);
        (id, folder, pinned)
    };
    if let Some((t, revision)) = pinned {
        shared.broadcast(&ServerMessage::Event { revision, change: Change::TaskUpdated { task: t } });
        let s = shared.clone();
        let _ = std::thread::Builder::new().name("neko-accounts-changed".into()).spawn(move || changed(&s));
    }
    (id, folder)
}

/// A thread's next run on another account than the one its conversation lives in: what the new session is told.
pub struct Handoff {
    /// The name of the account the thread goes on in.
    pub to: String,
    /// The no-model summary put before the run's words (`forks::handoff`).
    pub context: String,
}

/// Whether the run about to start, on `account`, must start a session of its own: `resume` is the session it would resume, and the
/// account whose run made it is read from the run. The same run-start path will carry a switch of runtime (Claude to another agent):
/// the test is the same, the account (and then the runtime) of the conversation differs from the one the run is for.
pub fn handoff(shared: &Arc<Shared>, task: &Task, resume: Option<&str>, runtime: &str, account: &str) -> Option<Handoff> {
    let resume = resume?;
    let (runs, parts, from_name, to_name) = {
        let core = lock(&shared.core);
        // The conversation lives in its runtime's own session files and its account's folder: a run on another runtime or another account
        // starts a session of its own, from a summary.
        let (from_runtime, from) = core.store.origin_of_session(&task.id, resume).ok().flatten().unwrap_or_else(|| (accounts::CLAUDE.to_owned(), DEFAULT.to_owned()));
        if from == account && from_runtime == runtime {
            return None;
        }
        // Another runtime is said by its name ("Codex"), with the account's when it is not that runtime's own; the same runtime, by the account's name.
        let name = |rt: &str, id: &str| {
            let a = core.store.account(id).ok().flatten();
            match (from_runtime == runtime, a) {
                (true, Some(a)) => a.name,
                (false, Some(a)) if a.is_default() => accounts::runtime_words(rt).to_owned(),
                (false, Some(a)) => format!("{} ({})", accounts::runtime_words(rt), a.name),
                (_, None) => id.to_owned(),
            }
        };
        let (from_name, to_name) = (name(&from_runtime, &from), name(runtime, account));
        (core.store.runs_of(&task.id).unwrap_or_default(), core.store.parts_of(&task.id).unwrap_or_default(), from_name, to_name)
    };
    let last = runs.last()?;
    let mut files: Vec<String> = Vec::new();
    for r in &runs {
        if let Ok(s) = crate::undo::summary(shared, &task.id, Some(r.id.clone()), neko_protocol::DiffSource::Run) {
            for f in s.files {
                if !files.contains(&f.path) {
                    files.push(f.path);
                }
            }
        }
    }
    let context = neko_core::forks::handoff(task, &parts, &runs, &last.id, &files, &from_name, &to_name);
    Some(Handoff { to: to_name, context })
}

/// The runtime `task`'s next run is on: its account's (a Codex account is a thread on Codex), else Settings' runtime.
pub fn runtime_for(shared: &Shared, task: &Task) -> String {
    let core = lock(&shared.core);
    let account = core.store.resolve_account(task).ok().and_then(|id| core.store.account(&id).ok().flatten());
    account.map(|a| a.runtime).or_else(|| core.store.settings().ok().map(|s| s.runtime)).unwrap_or_else(|| accounts::CLAUDE.to_owned())
}

/// The folder `task`'s runs use, for what resumes its conversation without a run of its own (a side question). None: Claude Code's own.
pub fn config_dir_of(shared: &Shared, task: &Task) -> Option<PathBuf> {
    let core = lock(&shared.core);
    let id = core.store.resolve_account(task).ok()?;
    core.store.account(&id).ok().flatten().and_then(|a| a.folder).map(PathBuf::from)
}

/// Whether the CLI says this account is signed out (it must say so: unknown is not signed out). Asked at a run's start for an account other
/// than the default one, which has the band for it.
pub fn signed_out(shared: &Shared, id: &str) -> Option<String> {
    let a = lock(&shared.core).store.account(id).ok().flatten()?;
    if a.is_default() {
        return None;
    }
    (status_of(shared, &a, FRESH).0 == Some(false)).then_some(a.name)
}

/// The cards of Needs you that name an account get the other accounts that can take over: signed in, and not known to be out.
fn enrich(items: &mut [NeedsItem], accounts: &[Account], now_ms: i64) {
    for i in items.iter_mut() {
        if let Need::Limit { account, options, .. } = &mut i.need {
            // Only accounts of the same runtime: a conversation and a login do not cross runtimes.
            let runtime = accounts.iter().find(|a| a.id == *account).map_or(neko_protocol::accounts::CLAUDE, |a| a.runtime.as_str());
            *options = accounts.iter().filter(|a| a.id != *account && a.runtime == runtime && a.can_take_over(now_ms)).map(|a| AccountChoice { id: a.id.clone(), name: a.name.clone() }).collect();
        }
    }
}

/// Drops the cards of a limit that has already reset: the thread only needs a follow-up then (it is a failed thread like any other).
fn drop_reset(items: &mut Vec<NeedsItem>, now_ms: i64) {
    items.retain(|i| !matches!(&i.need, Need::Limit { resets_ms: Some(r), .. } if *r <= now_ms));
}

/// Both steps for a list of Needs you.
pub fn finish_needs(items: &mut Vec<NeedsItem>, accounts: &[Account]) {
    let now = now_ms();
    drop_reset(items, now);
    enrich(items, accounts, now);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(id: &str, runtime: &str) -> Account {
        Account { id: id.into(), name: id.into(), runtime: runtime.into(), folder: None, signed_in: Some(true), login: None, threads: 0, out_until_ms: None, created_ms: 0, projects: vec![], cats: vec![] }
    }

    #[test]
    fn a_limit_card_offers_only_accounts_of_the_same_runtime() {
        let mut items = vec![NeedsItem {
            id: "limit:p".into(),
            task: TaskId("t".into()),
            workspace: String::new(),
            title: String::new(),
            cat: String::new(),
            cat_name: String::new(),
            since_ms: 0,
            need: Need::Limit { account: "a".into(), account_name: "a".into(), resets: None, resets_ms: None, options: vec![] },
            subagent: None,
        }];
        enrich(&mut items, &[account("a", "claude"), account("b", "claude"), account("c", "codex")], 10);
        let Need::Limit { options, .. } = &items[0].need else { panic!() };
        assert_eq!(options.iter().map(|o| o.id.as_str()).collect::<Vec<_>>(), ["b"], "the codex account is not offered to a claude thread");
    }
}
