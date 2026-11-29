//! The Email plugin on the wire (docs/knowledge/email.md, protocol 37): whether it is on, whose address it uses, the two hosts, whether
//! a password is kept, which cats may use it and how the last check went. The password is never in a reply: it goes up once in
//! `save_email` and into the Keychain.

use serde::{Deserialize, Serialize};

/// The plugin's name in the store, the Keychain and the protocol.
pub const EMAIL: &str = "email";

/// Gmail's servers, filled in until the person types others.
pub const GMAIL_IMAP: &str = "imap.gmail.com";
pub const GMAIL_SMTP: &str = "smtp.gmail.com";

/// How the last "Check" went.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmailCheck {
    pub ok: bool,
    /// What worked, or what failed and what to look at, in a sentence for the person.
    pub words: String,
    pub at_ms: i64,
}

/// The Email plugin as Settings shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmailInfo {
    pub on: bool,
    /// The address the person logs in with and sends from. Empty until typed.
    pub address: String,
    pub imap_host: String,
    pub smtp_host: String,
    /// A password is in the Keychain (its value is never sent).
    pub password_set: bool,
    /// The cats (their ids) that may use Email. Empty at first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cats: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check: Option<EmailCheck>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_off_plugin_is_small_on_the_wire_and_has_no_password() {
        let e = EmailInfo { on: false, address: String::new(), imap_host: GMAIL_IMAP.into(), smtp_host: GMAIL_SMTP.into(), password_set: false, cats: vec![], check: None };
        let text = serde_json::to_string(&e).unwrap();
        assert_eq!(text, r#"{"on":false,"address":"","imap_host":"imap.gmail.com","smtp_host":"smtp.gmail.com","password_set":false}"#);
        assert_eq!(serde_json::from_str::<EmailInfo>(&text).unwrap(), e);
        assert!(!text.contains("password\""), "a reply has no field that could hold the password");
    }
}
