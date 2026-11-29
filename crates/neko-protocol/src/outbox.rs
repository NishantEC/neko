//! The Outbox (docs/knowledge/outbox.md, protocol 34): what a draft card is made of, and the ledger of what was sent.
//!
//! A plugin's step that sends, posts, messages or pays does not run on its own. Neko holds the call, shows the exact fields as a draft
//! card, and the person's own tap on Send (with the fields as they edited them) lets the tool run with exactly that input, or Skip
//! stops it. The pure parts, shared by the daemon and the screen, are here: the fields of an input, putting edits back into it, and
//! the lines a card and the ledger say.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// The longest a draft's input may be, as compact JSON, in bytes. A longer one is refused with words (nothing is sent) rather than
/// shown cut: a card that does not show everything is not an approval.
pub const MAX_INPUT_BYTES: usize = 200_000;

/// The draft of one outbound step, on a [`crate::Permission`] (`draft`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Draft {
    /// The plugin's name (its server in Claude Code).
    pub plugin: String,
    /// The tool's own name (`send_message`).
    pub tool: String,
    /// Exactly what the tool would be called with. What the person sends is this with their edits.
    pub input: Value,
    /// When an old card made by a run Neko started by itself (a round, a wake, a kitten of one) expires and is skipped, so nothing
    /// stale goes out later (ms since the epoch). None: a card from a run the person started waits for them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_ms: Option<i64>,
    /// How many more drafts of the same cat wait behind this one. Filled in by Needs you's list; one draft shows at a time per cat.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub behind: u32,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// One thing Neko sent for the person, written by Neko when Send was pressed (never by the model).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SentEntry {
    /// `sent_` then 26 letters and digits.
    pub id: String,
    /// When Send was pressed (ms since the epoch).
    pub at_ms: i64,
    pub task: crate::TaskId,
    /// The thread's title then, and the cat that drafted it (both empty when it has none).
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub cat_name: String,
    pub plugin: String,
    pub tool: String,
    /// What was sent: the first line of the words, or the fields in a line.
    pub what: String,
    /// The input the tool was called with.
    pub input: Value,
    /// The person changed the draft before sending it.
    pub edited: bool,
    /// What the cat drafted, when the person edited it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original: Option<Value>,
}

/// One field of a draft's input, as a card shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    /// The input's own key (`text`, `to`); `input` when the input is not an object.
    pub key: String,
    /// "Reply to" for `reply_to`.
    pub label: String,
    /// What the box holds: the words as they are, or other values as compact (nested ones, indented) JSON.
    pub value: String,
    /// Shown in a taller box: words that run on, hold a line break, or a nested value.
    pub long: bool,
    /// The value is a string (so an edit is a string too); otherwise an edit is read as JSON when it parses.
    pub text: bool,
}

/// "reply_to" as "Reply to".
pub fn label_of(key: &str) -> String {
    let words = key.replace(['_', '-'], " ");
    let mut c = words.chars();
    c.next().map_or_else(String::new, |f| f.to_uppercase().collect::<String>() + c.as_str())
}

/// The fields of an input, in its own order. An input that is not an object is one field called `input`.
pub fn fields(input: &Value) -> Vec<Field> {
    let one = |key: &str, v: &Value| {
        let (value, text) = match v {
            Value::String(s) => (s.clone(), true),
            Value::Object(_) | Value::Array(_) => (serde_json::to_string_pretty(v).unwrap_or_default(), false),
            other => (other.to_string(), false),
        };
        let long = value.contains('\n') || value.chars().count() > 70 || matches!(v, Value::Object(_) | Value::Array(_));
        Field { key: key.to_owned(), label: label_of(key), value, long, text }
    };
    match input {
        // Who it goes to first, then the words, then the rest (a JSON object keeps its keys in alphabetical order).
        Value::Object(m) => {
            const FIRST: [&str; 10] = ["to", "cc", "recipient", "channel", "chat_id", "reply_to", "subject", "text", "body", "message"];
            let rank = |k: &str| FIRST.iter().position(|f| *f == k).unwrap_or(FIRST.len());
            let mut all: Vec<Field> = m.iter().map(|(k, v)| one(k, v)).collect();
            all.sort_by_key(|f| rank(&f.key));
            all
        }
        other => vec![one("input", other)],
    }
}

/// The input with each edit put in: `edits` are (key, what the box now holds) for the fields that changed. A string stays a string;
/// another kind of value is read as JSON when it parses (so `3` stays a number) and kept as the words when it does not. A key the input
/// does not have is ignored: an edit can change what is there, never add a field the cat did not draft.
pub fn rebuild(original: &Value, edits: &[(String, String)]) -> Value {
    match original {
        Value::Object(m) => {
            let mut out = Map::new();
            for (k, v) in m {
                let edited = edits.iter().find(|(key, _)| key == k).map(|(_, text)| text);
                out.insert(k.clone(), edited.map_or_else(|| v.clone(), |t| read_like(v, t)));
            }
            Value::Object(out)
        }
        other => edits.iter().find(|(key, _)| key == "input").map_or_else(|| other.clone(), |(_, t)| read_like(other, t)),
    }
}

fn read_like(was: &Value, typed: &str) -> Value {
    if was.is_string() {
        return Value::String(typed.to_owned());
    }
    serde_json::from_str::<Value>(typed).unwrap_or_else(|_| Value::String(typed.to_owned()))
}

/// What a draft is about, in one short line: its words (the first of `text`, `body`, `message`, `content`, `status`, `subject`,
/// `tweet`) cut to `max` characters, or its fields as `key: value` when it has none of those.
pub fn lead(input: &Value, max: usize) -> String {
    const WORDS: [&str; 7] = ["text", "body", "message", "content", "status", "subject", "tweet"];
    let first = |s: &str| s.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("").to_owned();
    let line = match input {
        Value::String(s) => first(s),
        Value::Object(m) => WORDS
            .iter()
            .find_map(|k| m.get(*k).and_then(Value::as_str).map(first).filter(|l| !l.is_empty()))
            .unwrap_or_else(|| fields(input).iter().map(|f| format!("{}: {}", f.key, f.value.split_whitespace().collect::<Vec<_>>().join(" "))).collect::<Vec<_>>().join(", ")),
        other => other.to_string(),
    };
    cut(&line, max)
}

fn cut(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_owned();
    }
    let mut t: String = s.chars().take(max.saturating_sub(1)).collect();
    t.push('\u{2026}');
    t
}

/// The name a person knows a bundled plugin by, when its tool is served through Neko's own server (`neko`): `email_send` is Email's,
/// `browser_*` the Browser's. None for any other plugin, whose own name and tool are shown. Neko's own server and a tool id are plumbing
/// and never appear in words for people.
pub fn bundled_name(plugin: &str, tool: &str) -> Option<&'static str> {
    if plugin != "neko" {
        return None;
    }
    if tool.starts_with("email_") {
        Some("Email")
    } else if tool.starts_with("browser_") {
        Some("Browser")
    } else {
        None
    }
}

/// What a card says it sends with: "Email", or "acme-outbox \u{b7} send_message" for a plugin from a folder.
pub fn via(plugin: &str, tool: &str) -> String {
    bundled_name(plugin, tool).map_or_else(|| format!("{plugin} \u{b7} {tool}"), str::to_owned)
}

/// The notice a card is made with: "Send with Email", or "Send with acme-outbox: send_message".
pub fn title(plugin: &str, tool: &str) -> String {
    bundled_name(plugin, tool).map_or_else(|| format!("Send with {plugin}: {tool}"), |n| format!("Send with {n}"))
}

/// Why Neko holds the step, in the card's words.
pub fn why(plugin: &str, tool: &str) -> String {
    format!("{} sends for you. Neko holds every send until you press Send, in every mode.", bundled_name(plugin, tool).unwrap_or(plugin))
}

/// What the agent reads when the person pressed Skip.
pub const SKIPPED: &str = "The person chose not to send this in Neko. Nothing was sent. Do not send it another way; say what you would have sent instead.";
/// What the agent reads when the card expired.
pub const EXPIRED: &str = "This draft waited too long and was skipped. Nothing was sent. Draft it again only if the person asks.";
/// What the agent reads when the person pressed Send.
pub const SENT: &str = "The person pressed Send in Neko, so this ran with the text as they left it.";

#[cfg(test)]
mod tests {
    #[test]
    fn a_bundled_tool_is_named_by_its_plugin_and_never_by_neko_or_its_id() {
        assert_eq!(via("neko", "email_send"), "Email");
        assert_eq!(via("neko", "browser_click"), "Browser");
        assert_eq!(title("neko", "email_send"), "Send with Email");
        assert!(why("neko", "email_send").starts_with("Email sends for you."));
        // A plugin from a folder keeps its own name and tool; so does another tool of the same name on another server.
        assert_eq!(via("acme-outbox", "send_message"), "acme-outbox \u{b7} send_message");
        assert_eq!(title("acme-outbox", "send_message"), "Send with acme-outbox: send_message");
        assert_eq!(via("acme", "email_send"), "acme \u{b7} email_send");
    }

    use super::*;
    use serde_json::json;

    #[test]
    fn fields_put_who_and_the_words_first_and_say_what_is_long() {
        let f = fields(&json!({"to": "lee", "text": "Hi", "count": 3, "extra": {"a": 1}, "note": "one\ntwo"}));
        let keys: Vec<&str> = f.iter().map(|f| f.key.as_str()).collect();
        assert_eq!(keys, ["to", "text", "count", "extra", "note"], "who, the words, then the rest in order");
        assert!(f[0].text && !f[0].long);
        assert!(!f[2].text && f[2].value == "3");
        assert!(f[3].long && !f[3].text, "{f:?}");
        assert!(f[4].long);
        assert_eq!(f[0].label, "To");
    }

    #[test]
    fn an_edit_changes_only_what_it_names_and_keeps_each_kind() {
        let original = json!({"to": "lee", "text": "Hi", "count": 3});
        let out = rebuild(&original, &[("text".into(), "Hello".into()), ("count".into(), "5".into()), ("nope".into(), "x".into())]);
        assert_eq!(out, json!({"to": "lee", "text": "Hello", "count": 5}));
        let words = rebuild(&original, &[("count".into(), "five".into())]);
        assert_eq!(words["count"], json!("five"), "words that are not JSON stay words");
        assert_eq!(rebuild(&original, &[]), original, "no edit, no change");
        assert_eq!(rebuild(&json!("hi"), &[("input".into(), "bye".into())]), json!("bye"));
    }

    #[test]
    fn a_lead_is_the_words_or_the_fields() {
        assert_eq!(lead(&json!({"to": "lee", "text": "\nHello there\nmore"}), 40), "Hello there");
        assert_eq!(lead(&json!({"to": "lee", "n": 2}), 40), "to: lee, n: 2");
        assert_eq!(lead(&json!({"text": "abcdefghij"}), 5), "abcd\u{2026}");
    }
}
