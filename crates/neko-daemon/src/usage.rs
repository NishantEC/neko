//! Limit news (docs/knowledge/usage.md): what Claude Code says about the account's limit windows in a run's stream is kept, and the
//! screens are told when a window changed. The daemon asks nothing of Anthropic: it only keeps what a run's own stream said.

use neko_core::runtime::LimitReport;
use neko_protocol::{Change, ServerMessage};

use crate::server::{Shared, lock};

/// A limit event named some windows: keep them, and tell the screens when one changed.
pub fn limits_reported(shared: &Shared, account: &str, windows: &[LimitReport]) {
    if windows.is_empty() {
        return;
    }
    let mut core = lock(&shared.core);
    let now = core.now();
    match core.store.record_limits_for(account, windows, now) {
        Ok(Some(revision)) => match core.store.limits() {
            Ok(limits) => {
                shared.broadcast(&ServerMessage::Event { revision, change: Change::LimitsChanged { limits } });
                // An account that ran out, or is back: its card, and the others' buttons, change.
                drop(core);
                crate::accounts::changed(shared);
            }
            Err(e) => eprintln!("neko-daemon: limits: {e}"),
        },
        Ok(None) => {}
        Err(e) => eprintln!("neko-daemon: limits: {e}"),
    }
}
