//! The browser plugin on the wire (docs/knowledge/browser.md, protocol 33): whether it is on, what a screen shows of a cat's browser,
//! and the words around Take over. The shapes only; the daemon's `browser.rs` fills them.

use serde::{Deserialize, Serialize};

use crate::TaskId;

/// The plugin as Settings shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserInfo {
    /// The switch. Off until the person turns it on.
    pub on: bool,
    /// The browser Neko would use ("Google Chrome"), or None when this Mac has none.
    pub chrome: Option<String>,
    /// What to say when there is none (or why the plugin cannot run): plain words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    /// How many cats have a profile on disk now: what Remove would delete.
    pub profiles: u32,
}

/// Where a cat's browser stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BrowserState {
    /// The plugin is off.
    Off,
    /// No browser is open for this cat: it opens when a run needs it (or when the person takes over).
    Idle,
    /// It is open, and the cat's runs use it.
    Open,
    /// The person has it, in a window of their own, to sign in.
    Taken,
}

/// What the Browser tab shows for a thread: its cat's browser.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserShot {
    pub task: TaskId,
    pub state: BrowserState,
    /// The cat whose browser it is (its name), when the thread has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cat: Option<String>,
    /// The address and title of the page now, when a browser is open.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub url: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// The latest picture, base64 PNG, with the time it was taken. None before the first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub png: Option<String>,
    pub at_ms: i64,
    /// A plain sentence when something is wrong or worth saying ("No Chrome was found on this Mac.").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notice: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shot_without_a_picture_is_small_on_the_wire() {
        let s = BrowserShot { task: TaskId("task_1".into()), state: BrowserState::Idle, cat: None, url: String::new(), title: String::new(), png: None, at_ms: 5, notice: None };
        assert_eq!(serde_json::to_string(&s).unwrap(), r#"{"task":"task_1","state":"idle","at_ms":5}"#);
        assert_eq!(serde_json::from_str::<BrowserShot>(r#"{"task":"task_1","state":"idle","at_ms":5}"#).unwrap(), s);
    }
}
