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

/// One element of the page the person can point at (protocol 54, docs/knowledge/browser.md, "Point at an element").
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PickElement {
    /// A CSS selector that matches this element and no other on the page, for `browser_click` and `browser_type`.
    pub selector: String,
    /// What the chip and the hover label say: the tag and its id or first class (`button.save`, `a#signin`, `h1`).
    pub short: String,
    pub tag: String,
    /// What the element shows, trimmed and cut (never a field's value; empty for a field).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// Its ARIA role, written or implied (`button`, `link`, `heading`), when it has one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub role: String,
    /// Its accessible name, when it has one (never a field's value).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// Its box in the page's visible area, in CSS pixels from the top left.
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// A frozen look at the page for picking (protocol 54): the picture, the page's visible size, and every element in view with its box, so
/// the screen finds what is under the pointer itself and nothing is asked of the browser while the pointer moves.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BrowserPick {
    pub task: TaskId,
    pub url: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// The page's visible size in CSS pixels: what `x`, `y`, `w` and `h` are measured in.
    pub width: f64,
    pub height: f64,
    /// The picture of the same moment, base64 PNG (its size is at most the visible size; the screen scales between the two).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub png: Option<String>,
    /// Elements in document order (outer before inner), at most [`PICK_MAX`].
    pub elements: Vec<PickElement>,
}

/// The most elements one pick carries.
pub const PICK_MAX: usize = 800;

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
