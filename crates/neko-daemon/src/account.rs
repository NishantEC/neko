//! Claude Code's account, once for Neko (docs/knowledge/needs-you.md, "The account"): while it is not installed or not signed in,
//! Needs you has one item for it (with the line to run in Terminal) and a send is held: refused before any run starts, so no thread
//! fails for it, and the screen keeps the words. Detection is the runtime's own (`claude --version`, `claude auth status`), cached;
//! a held send looks again at once, so a send right after signing in goes ahead.

use std::sync::Mutex;
use std::time::Duration;

use neko_protocol::{ErrorCode, FailureKind, NeedsItem, Reply};

use crate::server::{Shared, lock};

/// How old a detection Needs you reads may be.
const FRESH: Duration = Duration::from_secs(60);

/// Since when the account has been in its present trouble, so its item keeps one `since_ms` while it lasts.
static SINCE: Mutex<Option<(FailureKind, i64)>> = Mutex::new(None);

/// What is wrong with the account, by the runtime's detection no older than `fresh`: not installed, or not signed in. None when it is
/// fine, or when the CLI cannot say without spending anything.
fn trouble(shared: &Shared, fresh: Duration) -> Option<(FailureKind, String, String, &'static str)> {
    let runtime = shared.runs.runtimes.first()?;
    let d = shared.runs.detections(fresh).remove(runtime.id()).unwrap_or_default();
    let name = runtime.name();
    if !d.found {
        return Some((FailureKind::NotInstalled, format!("{name} is not installed on this Mac."), format!("Install it with `{}`, sign in, then send again.", runtime.install_line()), runtime.install_line()));
    }
    if d.signed_in == Some(false) {
        return Some((FailureKind::NotSignedIn, format!("{name} is not signed in."), format!("Run `{}` in Terminal, then send again.", runtime.sign_in_line()), runtime.sign_in_line()));
    }
    None
}

/// When detection last found the account fixed after it had found it in trouble (ms): what failed threads said of signing in before
/// then is history. A detection that always found it fine proves nothing: the CLI's own check can say signed in while a run is
/// refused for it.
static RECOVERED: Mutex<Option<i64>> = Mutex::new(None);

/// Needs you's item for the account, when it is in trouble (none, else), and when it was last seen to recover (ms).
pub fn needs(shared: &Shared, now_ms: i64) -> (Vec<NeedsItem>, Option<i64>) {
    let Some((kind, text, next, command)) = trouble(shared, FRESH) else {
        if lock(&SINCE).take().is_some() {
            *lock(&RECOVERED) = Some(now_ms);
        }
        return (Vec::new(), *lock(&RECOVERED));
    };
    let since = {
        let mut s = lock(&SINCE);
        match *s {
            Some((k, at)) if k == kind => at,
            _ => {
                *s = Some((kind, now_ms));
                now_ms
            }
        }
    };
    (vec![neko_core::needs::account_item(kind, text, Some(next), Some(command.to_owned()), None, since)], None)
}

/// The reply to a send while the account is in trouble (looked at again first: the person may just have signed in); None to go
/// ahead. Every screen is told again, so the item shows or goes at once.
pub fn hold(shared: &Shared) -> Option<Reply> {
    trouble(shared, FRESH)?;
    let fresh = trouble(shared, Duration::ZERO);
    shared.needs_changed();
    let (_, text, next, _) = fresh?;
    Some(Reply::error(ErrorCode::Account, format!("{text} {next} Nothing was sent; your words are kept.")))
}

/// "Check again" on the band: while the account is in trouble, detection is read afresh (not from a minute ago) and every screen is
/// told, so a fix made just now shows at once. Nothing when it is fine.
pub fn recheck(shared: &Shared) {
    if trouble(shared, FRESH).is_some() {
        let _ = trouble(shared, Duration::ZERO);
        shared.needs_changed();
    }
}
