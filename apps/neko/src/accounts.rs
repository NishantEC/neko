//! Claude accounts in the window (docs/knowledge/accounts.md): the list the daemon keeps, Settings ▸ Accounts' form and its sign-in
//! terminal, the Account chip's choice, and the out-of-limit card's Continue. The daemon owns every fact (which account is signed in,
//! which is out, which thread is on which); the window asks, shows, and sends the person's presses. Nothing here reads a folder or a
//! credential. The drawing is `accounts_view.rs`.

use std::collections::HashMap;

use neko_protocol::accounts::{Account, AccountScope};
use neko_protocol::{ErrorCode, Reply, Request, TaskId, TerminalId, TerminalInfo};
use rune::{TextEdit, Tx};

use crate::state::App;
use crate::ui::toast::ToastSpec;

/// What a request of ours was for, by its id.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Pending {
    List,
    Add,
    Rename,
    Remove,
    SignIn(String),
    Continue(TaskId),
    /// A choice or a setting: nothing to do with the answer but say a refusal.
    Quiet,
}

/// The form under "Add account…".
#[derive(Default)]
pub struct Form {
    pub name: TextEdit,
    pub folder: TextEdit,
    /// The runtime the account signs in to: `claude` (also when empty), `codex` or `gemini`.
    pub runtime: String,
}

/// A sign-in running in a terminal of Neko's own.
pub struct SignIn {
    pub account: String,
    /// None while the daemon opens it.
    pub terminal: Option<TerminalId>,
    /// The terminal ended and the status was asked for again.
    pub ended: bool,
}

#[derive(Default)]
pub struct State {
    /// The accounts as the daemon last said, the default one first.
    pub list: Vec<Account>,
    pub loaded: bool,
    pending: HashMap<u64, Pending>,
    pub form: Option<Form>,
    /// The account being renamed, and its field.
    pub rename: Option<(String, TextEdit)>,
    /// Remove was pressed on this account: the card asks first.
    pub confirm_remove: Option<String>,
    pub signin: Option<SignIn>,
    /// A refusal, in the daemon's words, under the list.
    pub notice: Option<String>,
}

/// "17:05", "tomorrow 09:00", else the date, for when an account is back.
pub fn until_words(ms: i64, now_ms: i64, offset_s: i64) -> String {
    let day = |m: i64| (m / 1000 + offset_s).div_euclid(86_400);
    let at = crate::clock::time_of_day(ms, offset_s);
    match day(ms) - day(now_ms) {
        ..=0 => at,
        1 => format!("tomorrow {at}"),
        _ => crate::clock::added(ms, now_ms, offset_s),
    }
}

/// The reset in Claude Code's own words ("at 17:05") as the card says it ("17:05").
pub fn plain_resets(words: &str) -> String {
    words.trim().strip_prefix("at ").unwrap_or(words.trim()).to_owned()
}

impl App {
    /// More than one account: the Account chip, the per-account bars and the per-account choices only show then.
    pub fn accounts_many(&self) -> bool {
        self.accounts.list.iter().filter(|a| self.account_offered(a)).count() > 1
    }

    /// Whether a runtime other than Claude Code (Codex, Gemini) is installed and supported, so providers are worth showing: with none, Neko
    /// looks as it always did.
    pub fn providers_offered(&self) -> bool {
        self.runtimes.as_ref().is_some_and(|(list, _)| list.iter().any(|r| r.id != neko_protocol::accounts::CLAUDE && r.found && r.supported))
    }

    /// Whether this runtime is installed and supported (Claude Code always counts: it is the one Neko is made for).
    pub fn runtime_offered(&self, runtime: &str) -> bool {
        runtime == neko_protocol::accounts::CLAUDE || self.runtimes.as_ref().is_some_and(|(list, _)| list.iter().any(|r| r.id == runtime && r.found && r.supported))
    }

    /// The runtimes a new account may be for, in the order of the Provider menu: Claude Code, then each other one that is here.
    pub fn providers(&self) -> Vec<&'static str> {
        [neko_protocol::accounts::CLAUDE, neko_protocol::accounts::CODEX, neko_protocol::accounts::GEMINI].into_iter().filter(|r| self.runtime_offered(r)).collect()
    }

    /// An account is listed in the chip unless it is a runtime's own and that runtime is not here; one the person added themselves always is.
    pub fn account_offered(&self, a: &Account) -> bool {
        self.runtime_offered(&a.runtime) || !a.is_default()
    }

    /// The runtime an account belongs to (`claude` for one the window does not know).
    pub fn account_runtime(&self, id: &str) -> String {
        self.account_named(id).map_or_else(|| neko_protocol::accounts::CLAUDE.to_owned(), |a| a.runtime.clone())
    }

    pub fn account_named(&self, id: &str) -> Option<&Account> {
        self.accounts.list.iter().find(|a| a.id == id)
    }

    /// An account's name for a card or a bar; an id the window does not know (yet) is shown as it is.
    pub fn account_name(&self, id: &str) -> String {
        if id == neko_protocol::accounts::DEFAULT && self.providers_offered() {
            // Beside another provider the default account is Claude's, and says so.
            return "Claude".to_owned();
        }
        self.account_named(id).map_or_else(|| if id == neko_protocol::accounts::DEFAULT { neko_protocol::accounts::DEFAULT_NAME.to_owned() } else { id.to_owned() }, |a| a.name.clone())
    }

    /// The account a thread's next run uses, as the daemon will resolve it: its own, else its cat's, else its project's, else Default.
    pub fn account_of(&self, task: Option<&neko_protocol::Task>, new_choice: Option<&str>, cat: Option<&str>, workspace: Option<&str>) -> String {
        if let Some(own) = task.and_then(|t| t.choices.account.as_deref()).or(new_choice) {
            return own.to_owned();
        }
        if let Some(c) = cat
            && let Some(a) = self.accounts.list.iter().find(|a| a.cats.iter().any(|x| x == c))
        {
            return a.id.clone();
        }
        if let Some(w) = workspace
            && let Some(a) = self.accounts.list.iter().find(|a| a.projects.iter().any(|x| x == w))
        {
            return a.id.clone();
        }
        neko_protocol::accounts::DEFAULT.to_owned()
    }

    /// How many of the window's requests about accounts wait for an answer (for the tests).
    pub fn accounts_waiting(&self) -> usize {
        self.accounts.pending.len()
    }

    fn accounts_send(&mut self, r: Request, what: Pending) {
        if let Some(id) = self.send(r) {
            self.accounts.pending.insert(id, what);
        }
    }

    /// The list, from the daemon's cache or (`fresh`) asking the CLI again whether each account is signed in.
    pub fn accounts_ask(&mut self, fresh: bool) {
        self.accounts_send(Request::ListAccounts { fresh }, Pending::List);
    }

    /// The daemon says something about the accounts changed (a sign-in, a limit, a thread's account).
    pub fn accounts_changed(&mut self, accounts: Vec<Account>) {
        self.accounts.list = accounts;
        self.accounts.loaded = true;
    }

    /// Settings ▸ Accounts is opened: the status is asked again, so "signed in" is what the CLI says now.
    pub fn accounts_page_opened(&mut self) {
        self.accounts_ask(true);
    }

    /// "Add account…": Settings opens on its page with the form.
    pub fn open_add_account(&mut self) {
        self.open_settings();
        self.set_settings_page(crate::settings_view::Page::Accounts);
        let mut f = Form::default();
        f.name.focused = true;
        self.accounts.form = Some(f);
        self.accounts.notice = None;
    }

    /// The form's runtime: which CLI the new account signs in to.
    pub fn set_form_runtime(&mut self, runtime: &str) {
        if let Some(f) = &mut self.accounts.form {
            f.runtime = runtime.to_owned();
        }
    }

    pub fn cancel_add_account(&mut self) {
        self.accounts.form = None;
    }

    /// The folder the form proposes for the name typed (the daemon makes it; `~` is the person's home).
    pub fn proposed_folder(&self) -> String {
        let name = self.accounts.form.as_ref().map(|f| f.name.text.as_str()).unwrap_or_default();
        let clean = neko_protocol::accounts::clean_name(name).unwrap_or_else(|| "name".to_owned());
        let runtime = self.accounts.form.as_ref().map(|f| f.runtime.as_str()).filter(|r| !r.is_empty()).unwrap_or(neko_protocol::accounts::CLAUDE);
        neko_protocol::accounts::proposed_folder_for(runtime, &clean, "~")
    }

    pub fn submit_add_account(&mut self) {
        let Some(f) = &self.accounts.form else { return };
        let name = f.name.text.trim().to_owned();
        if neko_protocol::accounts::clean_name(&name).is_none() {
            self.accounts.notice = Some("Give the account a name, such as Work or Personal.".to_owned());
            return;
        }
        let folder = Some(f.folder.text.trim().to_owned()).filter(|x| !x.is_empty());
        self.accounts.notice = None;
        let runtime = Some(f.runtime.clone()).filter(|r| !r.is_empty() && r != neko_protocol::accounts::CLAUDE);
        self.accounts_send(Request::AddAccount { name, folder, runtime }, Pending::Add);
    }

    pub fn start_rename_account(&mut self, id: &str) {
        let name = self.account_name(id);
        let mut e = TextEdit::new(&name);
        e.focused = true;
        self.accounts.rename = Some((id.to_owned(), e));
    }

    pub fn submit_rename_account(&mut self) {
        let Some((id, e)) = self.accounts.rename.take() else { return };
        let name = e.text.trim().to_owned();
        if name.is_empty() || self.account_named(&id).is_some_and(|a| a.name == name) {
            return;
        }
        self.accounts_send(Request::RenameAccount { account: id, name }, Pending::Rename);
    }

    pub fn remove_account(&mut self, id: &str) {
        if self.accounts.confirm_remove.as_deref() != Some(id) {
            self.accounts.confirm_remove = Some(id.to_owned());
            return;
        }
        self.accounts.confirm_remove = None;
        self.accounts_send(Request::RemoveAccount { account: id.to_owned() }, Pending::Remove);
    }

    /// Sign in: the daemon opens a terminal running `claude auth login` for the account's folder; it is drawn on the page.
    pub fn start_sign_in(&mut self, id: &str) {
        let (cols, rows) = self.grid_size();
        self.accounts.signin = Some(SignIn { account: id.to_owned(), terminal: None, ended: false });
        self.accounts.notice = None;
        self.accounts_send(Request::SignInAccount { account: id.to_owned(), cols: Some(cols), rows: Some(rows) }, Pending::SignIn(id.to_owned()));
    }

    /// Closes the sign-in's terminal (ending it if it still runs) and asks the status again.
    pub fn close_sign_in(&mut self) {
        if let Some(SignIn { terminal: Some(t), .. }) = self.accounts.signin.take() {
            self.accounts_send(Request::CloseTerminal { terminal: t.clone() }, Pending::Quiet);
            self.term.screens.remove(&t);
        }
        self.accounts.signin = None;
        self.accounts_ask(true);
    }

    /// The Account chip's choice, at any time: a thread is given the account (a thread that has started goes on there from its next message,
    /// from a summary: the daemon's run start does that); New thread keeps it for the first message.
    pub fn choose_account(&mut self, id: &str) {
        self.composer.chip_open = None;
        match self.open_task().map(|t| t.id.clone()) {
            Some(task) => self.accounts_send(Request::SetAccount { task, account: id.to_owned() }, Pending::Quiet),
            None => self.new_thread.choices.account = Some(id.to_owned()),
        }
    }

    /// A project's or a cat's own account, from Settings ▸ Accounts: the next one in the list, and Default after the last.
    pub fn cycle_account_default(&mut self, scope: AccountScope, id: &str) {
        let now = self.accounts.list.iter().find(|a| match scope {
            AccountScope::Cat => a.cats.iter().any(|c| c == id),
            AccountScope::Project => a.projects.iter().any(|p| p == id),
        });
        let at = now.and_then(|n| self.accounts.list.iter().position(|a| a.id == n.id)).unwrap_or(0);
        let next = self.accounts.list.get((at + 1) % self.accounts.list.len().max(1)).map(|a| a.id.clone());
        let account = next.filter(|n| n != neko_protocol::accounts::DEFAULT);
        self.accounts_send(Request::SetAccountDefault { scope, id: id.to_owned(), account }, Pending::Quiet);
    }

    /// The out-of-limit card's Continue: the same thread goes on at once on `account`. Only this press asks for it.
    pub fn continue_on_account(&mut self, task: &TaskId, account: &str) {
        self.accounts_send(Request::ContinueOnAccount { task: task.clone(), account: account.to_owned() }, Pending::Continue(task.clone()));
    }

    /// Wait: nothing is done to the thread. The card goes from the list until the limit changes or the thread is written to.
    pub fn wait_out_limit(&mut self, item: &str) {
        self.needs_hidden.insert(item.to_owned());
    }

    /// Each frame: while Settings ▸ Accounts shows a sign-in, its terminal is kept current, and when it has ended the status is asked.
    pub fn accounts_tick(&mut self, t: f64, tx: &mut Tx) -> bool {
        if !self.settings_open || self.settings_page != crate::settings_view::Page::Accounts || self.conn.is_none() {
            return false;
        }
        let Some(id) = self.accounts.signin.as_ref().and_then(|s| s.terminal.clone()) else { return false };
        self.drive_terminal(&id, t, tx);
        let alive = self.terminal_info(&id).is_none_or(|i| i.alive);
        if !alive && self.accounts.signin.as_ref().is_some_and(|s| !s.ended) {
            if let Some(s) = self.accounts.signin.as_mut() {
                s.ended = true;
            }
            self.accounts_ask(true);
            return true;
        }
        false
    }

    /// A reply to one of our requests (and no other). Returns whether it was one.
    pub fn accounts_reply(&mut self, id: u64, reply: &Reply) -> bool {
        let Some(what) = self.accounts.pending.remove(&id) else { return false };
        match (what, reply) {
            (_, Reply::Accounts { accounts }) => {
                self.accounts.list = accounts.clone();
                self.accounts.loaded = true;
            }
            (Pending::Add, Reply::Account { account }) => {
                self.accounts.form = None;
                self.accounts.notice = None;
                self.upsert_account(account.clone());
                // A new account is signed in at once: the person did add it to use it.
                self.start_sign_in(&account.id);
            }
            (_, Reply::Account { account }) => self.upsert_account(account.clone()),
            (Pending::SignIn(account), Reply::Terminal { terminal }) => {
                self.remember_sign_in_terminal(terminal.clone());
                if let Some(s) = self.accounts.signin.as_mut().filter(|s| s.account == account) {
                    s.terminal = Some(terminal.id.clone());
                }
            }
            (Pending::Continue(_), Reply::Task { task }) => {
                // The same thread, now running on the account: it is in view, because the person pressed the button to go on.
                let id = task.id.clone();
                self.upsert(task.clone());
                self.open_task_id(&id);
            }
            (Pending::Remove, Reply::Ok) => self.accounts_ask(false),
            (_, Reply::Error { code, message }) => {
                let sign_in_failed = self.accounts.signin.as_ref().is_some_and(|s| s.terminal.is_none());
                if sign_in_failed {
                    self.accounts.signin = None;
                }
                if matches!(code, ErrorCode::Refused | ErrorCode::InvalidName | ErrorCode::InvalidFolder | ErrorCode::NotFound | ErrorCode::Internal | ErrorCode::Busy) {
                    self.accounts.notice = Some(message.clone());
                    self.toasts.push(ToastSpec::new("Could not do that").description(message.clone()));
                }
            }
            _ => {}
        }
        true
    }

    fn upsert_account(&mut self, a: Account) {
        match self.accounts.list.iter_mut().find(|x| x.id == a.id) {
            Some(slot) => *slot = a,
            None => self.accounts.list.push(a),
        }
    }

    /// The sign-in's terminal belongs to no thread: it is listed under the empty thread so the grid and the keys find it.
    fn remember_sign_in_terminal(&mut self, info: TerminalInfo) {
        let list = self.term.lists.entry(TaskId(String::new())).or_default();
        if !list.iter().any(|i| i.id == info.id) {
            list.push(info);
        }
    }

    /// The link is gone: nothing asked is answered, and the sign-in's terminal ended with the daemon.
    pub fn accounts_link_lost(&mut self) {
        self.accounts.pending.clear();
        self.accounts.signin = None;
    }
}
