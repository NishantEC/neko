//! Claude accounts (docs/knowledge/accounts.md, protocol 57): each one a name and a configuration folder, the folder Claude Code reads
//! when a run's environment says `CLAUDE_CONFIG_DIR`. Neko never reads, copies or stores what is in it: it only sets that variable
//! (and never `HOME`), and asks the CLI itself whether the account is signed in.
//!
//! The one-account-per-folder idea, and signing in with `CLAUDE_CONFIG_DIR=<dir> claude auth login`, are how T3 Code (MIT) does it. Its
//! code and text were not taken. This is written fresh, so no licence text or NOTICE line is needed.

use serde::{Deserialize, Serialize};

/// The id of the account every Neko has: Claude Code's own folder (`~/.claude`), with no `CLAUDE_CONFIG_DIR` set.
pub const DEFAULT: &str = "default";
/// The runtime every account has today. An account belongs to one agent runtime (`runtime`, a runtime id as in `Runtimes`); a card only offers
/// accounts of the same one, because a conversation cannot go from one runtime to another by `--resume` and each has its own login.
pub const CLAUDE: &str = "claude";
/// The second runtime (docs/knowledge/codex.md): OpenAI's Codex CLI.
pub const CODEX: &str = "codex";
/// The account every Neko has for Codex (store 40): Codex's own `~/.codex`, with no `CODEX_HOME` set, as `default` is for Claude Code.
pub const CODEX_DEFAULT: &str = "codex-default";
/// What the Codex account is called until the person renames it.
pub const CODEX_DEFAULT_NAME: &str = "Codex";
/// The third runtime (docs/knowledge/gemini.md): Google's Gemini CLI.
pub const GEMINI: &str = "gemini";
/// The account every Neko has for Gemini (store 41): Gemini CLI's own `~/.gemini`, with no `GEMINI_CLI_HOME` set.
pub const GEMINI_DEFAULT: &str = "gemini-default";
/// What the Gemini account is called until the person renames it.
pub const GEMINI_DEFAULT_NAME: &str = "Gemini";

/// Whether `id` is the built-in account of a runtime other than Claude Code (`codex-default`, `gemini-default`).
pub fn is_other_default(id: &str) -> bool {
    id == CODEX_DEFAULT || id == GEMINI_DEFAULT
}

/// The account that is a runtime's own login (no folder): `default` for Claude Code, `codex-default` for Codex. None for a runtime Neko does not know.
pub fn default_of(runtime: &str) -> Option<&'static str> {
    match runtime {
        CLAUDE => Some(DEFAULT),
        CODEX => Some(CODEX_DEFAULT),
        GEMINI => Some(GEMINI_DEFAULT),
        _ => None,
    }
}

/// The name a runtime goes by in a "Continued on ..." line and on the Provider menu.
pub fn runtime_words(runtime: &str) -> &'static str {
    match runtime {
        CODEX => "Codex",
        GEMINI => "Gemini",
        _ => "Claude",
    }
}

fn claude() -> String {
    CLAUDE.to_owned()
}

fn is_claude(r: &String) -> bool {
    r == CLAUDE
}

/// What the default account is called until the person renames it.
pub const DEFAULT_NAME: &str = "Default";
/// The longest an account's name may be, in characters.
pub const MAX_NAME: usize = 40;
/// The most accounts there may be.
pub const MAX_ACCOUNTS: usize = 8;

/// One account of an agent runtime (only Claude Code has them today), as Settings, the Account chip, Usage and the out-of-limit card read it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    pub id: String,
    pub name: String,
    /// The runtime this account logs in to (`claude`). Not hard-coded into the rest of the model: the folder, the status and the sign-in
    /// are the runtime's own, and a limit card offers only accounts of the same runtime.
    #[serde(default = "claude", skip_serializing_if = "is_claude")]
    pub runtime: String,
    /// The runtime's own configuration location, as an absolute path (for Claude Code the folder `CLAUDE_CONFIG_DIR` names). None for the
    /// default account: the runtime's own default place (Claude Code's `~/.claude`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// What `claude auth status` said for this folder, the last time Neko asked: true, false, or None when it could not say (not
    /// asked yet, or the CLI gave no answer).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signed_in: Option<bool>,
    /// How it is signed in, in a few words ("Claude subscription (max)"), when the CLI said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub login: Option<String>,
    /// How many threads are on it (those whose first run has started).
    #[serde(default)]
    pub threads: u32,
    /// Until when it is known to be out of its usage limit (epoch milliseconds): a window Claude Code reported `rejected` that has not
    /// reset. None when it is not known to be out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub out_until_ms: Option<i64>,
    pub created_ms: i64,
    /// The projects (workspace ids) whose new threads use this account unless a cat or the thread says otherwise.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub projects: Vec<String>,
    /// The cats (ids) whose threads use this account unless the thread says otherwise.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cats: Vec<String>,
}

impl Account {
    /// A runtime's own account: its own login place, no folder of Neko's (`default`, `codex-default`, `gemini-default`).
    pub fn is_default(&self) -> bool {
        self.id == DEFAULT || is_other_default(&self.id)
    }

    /// Whether both accounts log in to the same agent runtime.
    pub fn same_runtime(&self, other: &Account) -> bool {
        self.runtime == other.runtime
    }

    /// Whether another thread may be offered this account for a Continue: signed in, and not known to be out at `now_ms`.
    pub fn can_take_over(&self, now_ms: i64) -> bool {
        self.signed_in == Some(true) && self.out_until_ms.is_none_or(|u| u <= now_ms)
    }
}

/// What a card offers: one other account to go on with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountChoice {
    pub id: String,
    pub name: String,
}

/// What an account setting is set on besides a thread: a cat or a project.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountScope {
    Cat,
    Project,
}

/// A name as a folder's last part: lower case letters and digits, one dash between words. "Work (2)" is `work-2`.
pub fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let out = out.trim_end_matches('-').to_owned();
    if out.is_empty() { "account".to_owned() } else { out }
}

/// The folder Add account proposes: `<home>/.claude-<slug>`.
pub fn proposed_folder(name: &str, home: &str) -> String {
    proposed_folder_for(CLAUDE, name, home)
}

/// The same for a runtime: `<home>/.claude-<slug>`, `<home>/.codex-<slug>` or `<home>/.gemini-<slug>`.
pub fn proposed_folder_for(runtime: &str, name: &str, home: &str) -> String {
    let dot = match runtime {
        CODEX => ".codex",
        GEMINI => ".gemini",
        _ => ".claude",
    };
    format!("{}/{dot}-{}", home.trim_end_matches('/'), slug(name))
}

/// A name the person typed, cleaned: spaces collapsed, at most [`MAX_NAME`] characters. None when nothing is left.
pub fn clean_name(name: &str) -> Option<String> {
    let one = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let cut: String = one.chars().take(MAX_NAME).collect();
    let cut = cut.trim().to_owned();
    (!cut.is_empty() && !cut.chars().any(char::is_control)).then_some(cut)
}

/// "Work is out until 17:05." for the card. `until` is the reset's time as the screen words it ("17:05", "tomorrow 09:00"); none says only that
/// the account is out.
pub fn out_words(name: &str, until: Option<&str>) -> String {
    match until {
        Some(u) => format!("{name} is out until {u}."),
        None => format!("{name} is out of its usage limit."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slug_is_lower_case_words_with_dashes() {
        assert_eq!(slug("Work"), "work");
        assert_eq!(slug("  My Work (2) "), "my-work-2");
        assert_eq!(slug("???"), "account");
        assert_eq!(proposed_folder("Personal", "/Users/example/"), "/Users/example/.claude-personal");
    }

    #[test]
    fn an_account_with_no_runtime_on_the_wire_is_claude_and_claude_is_not_written() {
        let a: Account = serde_json::from_str(r#"{"id":"x","name":"X","created_ms":1}"#).unwrap();
        assert_eq!(a.runtime, CLAUDE);
        assert!(!serde_json::to_string(&a).unwrap().contains("runtime"));
        let b = Account { runtime: "other".into(), ..a };
        assert!(serde_json::to_string(&b).unwrap().contains("\"runtime\":\"other\""));
    }

    #[test]
    fn a_name_is_cleaned_and_cut() {
        assert_eq!(clean_name("  Work   account "), Some("Work account".to_owned()));
        assert_eq!(clean_name("   "), None);
        assert_eq!(clean_name(&"x".repeat(60)).map(|n| n.chars().count()), Some(MAX_NAME));
    }

    #[test]
    fn only_a_signed_in_account_that_is_not_out_takes_over() {
        let mut a = Account { id: "acct_1".into(), name: "Personal".into(), runtime: "claude".into(), folder: None, signed_in: Some(true), login: None, threads: 0, out_until_ms: None, created_ms: 0, projects: Vec::new(), cats: Vec::new() };
        assert!(a.can_take_over(10));
        a.out_until_ms = Some(100);
        assert!(!a.can_take_over(10));
        assert!(a.can_take_over(100));
        a.signed_in = None;
        assert!(!a.can_take_over(200));
    }
}
