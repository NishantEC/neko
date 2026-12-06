//! The account band's scenes (docs/knowledge/needs-you.md, "The account"): Claude Code not signed in, over a thread and over New
//! thread. Placeholder data only.

use neko_protocol::{FailureKind, Need, NeedsItem};

use crate::state::App;

/// The one item Needs you has while Claude Code is not signed in (it belongs to no thread).
pub fn account_item(s: &App) -> NeedsItem {
    NeedsItem {
        id: "account:not_signed_in".into(),
        task: neko_protocol::TaskId(String::new()),
        workspace: String::new(),
        title: "Claude Code".into(),
        cat: String::new(),
        cat_name: String::new(),
        since_ms: s.now_ms - 5 * 60_000,
        need: Need::Account {
            failure: FailureKind::NotSignedIn,
            text: "Claude Code is not signed in.".into(),
            next: Some("Run `claude auth login` in Terminal, then send again. Nothing was sent; your words are kept.".into()),
            command: Some("claude auth login".into()),
            resets: None,
        },
        subagent: None,
    }
}

/// A thread, with the account band above its composer.
pub fn task_account_band(s: &mut App) {
    super::task_open(s);
    s.needs = vec![account_item(s)];
}

/// New thread, with the account band above its composer.
pub fn new_thread_account_band(s: &mut App) {
    s.needs = vec![account_item(s)];
}

/// The item Needs you has while Claude Code is not installed, as the daemon words it.
pub fn not_installed_item(s: &App) -> NeedsItem {
    let mut i = account_item(s);
    i.id = "account:not_installed".into();
    i.need = Need::Account {
        failure: FailureKind::NotInstalled,
        text: "Claude Code is not installed on this Mac.".into(),
        next: Some("Install it with `curl -fsSL https://claude.ai/install.sh | bash`, sign in, then send again.".into()),
        command: Some("curl -fsSL https://claude.ai/install.sh | bash".into()),
        resets: None,
    };
    i
}

/// New thread, Claude Code not installed, a send just refused: the band says it once and the words stay in the box.
pub fn new_thread_not_installed(s: &mut App) {
    s.needs = vec![not_installed_item(s)];
    s.draft = rune::TextEdit::new("Say hello");
    s.notice = Some("Claude Code is not installed on this Mac. Install it with `curl -fsSL https://claude.ai/install.sh | bash`, sign in, then send again. Nothing was sent; your words are kept.".into());
}
