//! The Bot API calls Neko makes: `getMe`, `getUpdates` (long polling), `sendMessage`, `editMessageText`, `answerCallbackQuery`. Shapes
//! are those of Telegram's public Bot API documentation (https://core.telegram.org/bots/api).

use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};

use serde_json::{Value, json};

/// Where the real Bot API is.
pub const DEFAULT_BASE: &str = "https://api.telegram.org";

/// Why a call did not give an answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApiError {
    /// curl could not reach Telegram (no network, a timeout, or it was stopped). Worth trying again.
    Unreachable(String),
    /// Telegram answered no: its code, its words, and how long to wait when it said so (HTTP 429).
    Refused { code: i64, description: String, retry_after: Option<u64> },
    /// What came back was not the Bot API's JSON.
    Unreadable,
}

impl ApiError {
    /// Plain words for the person.
    pub fn words(&self) -> String {
        match self {
            ApiError::Unreachable(_) => "Telegram cannot be reached right now. Neko will keep trying.".to_owned(),
            ApiError::Refused { code: 401, .. } | ApiError::Refused { code: 404, .. } => "Telegram did not accept that token. Copy it again from @BotFather.".to_owned(),
            ApiError::Refused { code: 409, .. } => "Another program is already reading this bot's messages. A bot can have only one.".to_owned(),
            ApiError::Refused { description, .. } => format!("Telegram said: {description}"),
            ApiError::Unreadable => "Telegram sent something Neko could not read.".to_owned(),
        }
    }

    /// The token is no good (or the bot was deleted): no reason to try again until it changes.
    pub fn token_refused(&self) -> bool {
        matches!(self, ApiError::Refused { code: 401 | 404, .. })
    }
}

/// A bot's token has this shape: `123456:ABC-def_GHI`. Checked before it goes anywhere near a URL or a config.
pub fn valid_token(token: &str) -> bool {
    let Some((id, secret)) = token.split_once(':') else { return false };
    !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) && secret.len() >= 8 && token.len() <= 120 && secret.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Who the bot is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Me {
    pub id: i64,
    pub username: String,
    pub first_name: String,
}

/// What an update is, as far as Neko reads it. Anything else is `Other`, and only its id is kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Update {
    Message { update_id: i64, message_id: i64, chat_id: i64, private: bool, from_id: i64, first_name: String, text: Option<String>, reply_to: Option<i64> },
    Callback { update_id: i64, id: String, from_id: i64, chat_id: i64, message_id: i64, data: String },
    Other { update_id: i64 },
}

impl Update {
    pub fn id(&self) -> i64 {
        match self {
            Update::Message { update_id, .. } | Update::Callback { update_id, .. } | Update::Other { update_id } => *update_id,
        }
    }

    /// One `getUpdates` item.
    pub fn parse(v: &Value) -> Option<Update> {
        let update_id = v.get("update_id")?.as_i64()?;
        if let Some(m) = v.get("message") {
            let chat = m.get("chat")?;
            return Some(Update::Message {
                update_id,
                message_id: m.get("message_id")?.as_i64()?,
                chat_id: chat.get("id")?.as_i64()?,
                private: chat.get("type").and_then(Value::as_str) == Some("private"),
                from_id: m.get("from").and_then(|f| f.get("id")).and_then(Value::as_i64).unwrap_or(0),
                first_name: m.get("from").and_then(|f| f.get("first_name")).and_then(Value::as_str).unwrap_or("").to_owned(),
                text: m.get("text").and_then(Value::as_str).map(str::to_owned),
                reply_to: m.get("reply_to_message").and_then(|r| r.get("message_id")).and_then(Value::as_i64),
            });
        }
        if let Some(c) = v.get("callback_query") {
            let m = c.get("message");
            return Some(Update::Callback {
                update_id,
                id: c.get("id")?.as_str()?.to_owned(),
                from_id: c.get("from").and_then(|f| f.get("id")).and_then(Value::as_i64).unwrap_or(0),
                chat_id: m.and_then(|m| m.get("chat")).and_then(|c| c.get("id")).and_then(Value::as_i64).unwrap_or(0),
                message_id: m.and_then(|m| m.get("message_id")).and_then(Value::as_i64).unwrap_or(0),
                data: c.get("data").and_then(Value::as_str).unwrap_or("").to_owned(),
            });
        }
        Some(Update::Other { update_id })
    }
}

/// The inline buttons under a message: rows of (label, data).
pub type Rows = Vec<Vec<(String, String)>>;

fn markup(rows: &Rows) -> Value {
    json!({"inline_keyboard": rows.iter().map(|r| r.iter().map(|(t, d)| json!({"text": t, "callback_data": d})).collect::<Vec<_>>()).collect::<Vec<_>>()})
}

/// A bot, reached over curl.
pub struct Api {
    base: String,
    token: String,
}

/// A value for a curl config file's double-quoted string.
fn quoted(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

impl Api {
    /// `base` is Telegram's address, or a fake's (`http://127.0.0.1:port`, debug builds only). An invalid token is refused here, in
    /// words, before it can reach a config.
    pub fn new(base: &str, token: &str) -> Result<Api, String> {
        if !valid_token(token) {
            return Err("That does not look like a bot token. It is a number, a colon and some letters, like 123456:ABC-def.".to_owned());
        }
        if !(base.starts_with("https://") || base.starts_with("http://127.0.0.1:")) || base.contains(['"', '\\', '\n', ' ']) {
            return Err("Neko will only talk to Telegram over https.".to_owned());
        }
        Ok(Api { base: base.trim_end_matches('/').to_owned(), token: token.to_owned() })
    }

    /// One call. `pid` receives curl's process id while it runs (and 0 after), so another thread can stop a long poll.
    pub fn call(&self, method: &str, params: &Value, timeout_secs: u64, pid: Option<&AtomicU32>) -> Result<Value, ApiError> {
        let body = params.to_string();
        let https = self.base.starts_with("https://");
        let mut config = String::new();
        config.push_str(&format!("url = {}\n", quoted(&format!("{}/bot{}/{method}", self.base, self.token))));
        config.push_str("request = \"POST\"\nheader = \"Content-Type: application/json\"\n");
        config.push_str(&format!("data-raw = {}\n", quoted(&body)));
        config.push_str(&format!("max-time = {timeout_secs}\nconnect-timeout = 10\nsilent\nshow-error\n"));
        if https {
            config.push_str("proto = \"=https\"\n");
        }
        let curl = if std::path::Path::new("/usr/bin/curl").exists() { "/usr/bin/curl" } else { "curl" };
        let mut child = Command::new(curl)
            .args(["--config", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| ApiError::Unreachable(format!("curl would not start: {e}")))?;
        if let Some(p) = pid {
            p.store(child.id(), Ordering::SeqCst);
        }
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(config.as_bytes());
        }
        let out = child.wait_with_output();
        if let Some(p) = pid {
            p.store(0, Ordering::SeqCst);
        }
        let out = out.map_err(|e| ApiError::Unreachable(e.to_string()))?;
        if out.stdout.is_empty() && !out.status.success() {
            return Err(ApiError::Unreachable(format!("curl exited with {}", out.status.code().map_or_else(|| "a signal".to_owned(), |c| c.to_string()))));
        }
        let v: Value = serde_json::from_slice(&out.stdout).map_err(|_| ApiError::Unreadable)?;
        if v.get("ok").and_then(Value::as_bool) == Some(true) {
            return Ok(v.get("result").cloned().unwrap_or(Value::Null));
        }
        Err(ApiError::Refused {
            code: v.get("error_code").and_then(Value::as_i64).unwrap_or(0),
            description: v.get("description").and_then(Value::as_str).unwrap_or("").to_owned(),
            retry_after: v.get("parameters").and_then(|p| p.get("retry_after")).and_then(Value::as_u64),
        })
    }

    pub fn get_me(&self) -> Result<Me, ApiError> {
        let v = self.call("getMe", &json!({}), 20, None)?;
        Ok(Me { id: v.get("id").and_then(Value::as_i64).unwrap_or(0), username: v.get("username").and_then(Value::as_str).unwrap_or("").to_owned(), first_name: v.get("first_name").and_then(Value::as_str).unwrap_or("").to_owned() })
    }

    /// Long polling: waits up to `wait_secs` for an update from `offset` on. Only messages and button presses are asked for.
    pub fn get_updates(&self, offset: i64, wait_secs: u64, pid: Option<&AtomicU32>) -> Result<Vec<Update>, ApiError> {
        let v = self.call("getUpdates", &json!({"offset": offset, "timeout": wait_secs, "allowed_updates": ["message", "callback_query"]}), wait_secs + 15, pid)?;
        Ok(v.as_array().map(|a| a.iter().filter_map(Update::parse).collect()).unwrap_or_default())
    }

    /// Sends text (no formatting, so nothing in it can be read as markup) with optional buttons. Returns the message's id.
    pub fn send_message(&self, chat: i64, text: &str, rows: &Rows) -> Result<i64, ApiError> {
        let mut p = json!({"chat_id": chat, "text": text, "disable_web_page_preview": true});
        if !rows.is_empty() {
            p["reply_markup"] = markup(rows);
        }
        let v = self.call("sendMessage", &p, 30, None)?;
        v.get("message_id").and_then(Value::as_i64).ok_or(ApiError::Unreadable)
    }

    /// Changes a message's text, and its buttons (none: they go).
    pub fn edit_message(&self, chat: i64, message: i64, text: &str, rows: &Rows) -> Result<(), ApiError> {
        let p = json!({"chat_id": chat, "message_id": message, "text": text, "reply_markup": markup(rows)});
        self.call("editMessageText", &p, 30, None).map(|_| ())
    }

    /// Answers a button press: Telegram stops showing the button as loading, with a few words on top.
    pub fn answer_callback(&self, id: &str, text: &str) -> Result<(), ApiError> {
        self.call("answerCallbackQuery", &json!({"callback_query_id": id, "text": text}), 20, None).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_has_a_shape_and_nothing_else_gets_near_a_config() {
        assert!(valid_token("123456:ABC-def_GHI123"));
        for bad in ["", "abc", "123456", "123456:", "12x:ABC-def_GHI123", "123456:ab\"cd-efgh", "123456:ab cd-efgh", "123456:abc\nurl=x"] {
            assert!(!valid_token(bad), "{bad:?}");
        }
        assert!(Api::new("https://api.telegram.org", "nope").is_err());
        assert!(Api::new("http://example.com", "123456:ABC-def_GHI123").is_err(), "plain http is only for a fake on this Mac");
        assert!(Api::new("http://127.0.0.1:9", "123456:ABC-def_GHI123").is_ok());
    }

    #[test]
    fn the_shapes_of_telegrams_documentation_are_read() {
        let msg = json!({"update_id": 10, "message": {"message_id": 5, "from": {"id": 1001, "is_bot": false, "first_name": "Asha"}, "chat": {"id": 1001, "first_name": "Asha", "type": "private"}, "date": 1, "text": "hello", "reply_to_message": {"message_id": 3}}});
        assert_eq!(Update::parse(&msg), Some(Update::Message { update_id: 10, message_id: 5, chat_id: 1001, private: true, from_id: 1001, first_name: "Asha".into(), text: Some("hello".into()), reply_to: Some(3) }));
        let cb = json!({"update_id": 11, "callback_query": {"id": "99", "from": {"id": 1001, "is_bot": false, "first_name": "Asha"}, "message": {"message_id": 5, "chat": {"id": 1001, "type": "private"}}, "chat_instance": "1", "data": "a"}});
        assert_eq!(Update::parse(&cb), Some(Update::Callback { update_id: 11, id: "99".into(), from_id: 1001, chat_id: 1001, message_id: 5, data: "a".into() }));
        assert_eq!(Update::parse(&json!({"update_id": 12, "edited_message": {}})), Some(Update::Other { update_id: 12 }));
        assert_eq!(Update::parse(&json!({"nope": 1})), None);
    }

    #[test]
    fn the_config_quotes_what_it_must() {
        assert_eq!(quoted(r#"{"a":"b\\c"}"#), r#""{\"a\":\"b\\\\c\"}""#);
    }

    #[test]
    fn errors_have_words_that_name_no_token() {
        let e = ApiError::Refused { code: 401, description: "Unauthorized".into(), retry_after: None };
        assert!(e.token_refused() && e.words().contains("did not accept that token"));
        assert!(!ApiError::Unreachable("x".into()).token_refused());
    }
}
