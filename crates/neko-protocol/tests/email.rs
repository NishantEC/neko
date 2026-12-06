//! The Email plugin's requests, replies and push on the wire (protocol 37).

use neko_protocol::email::{EmailCheck, EmailInfo};
use neko_protocol::*;

#[test]
fn email_requests_replies_and_the_push_round_trip() {
    assert_eq!(PROTOCOL_VERSION, 50);
    for r in [
        Request::GetEmail,
        Request::SetEmailOn { on: true },
        Request::SaveEmail { address: "asha@example.com".into(), imap_host: "imap.example.com".into(), smtp_host: "smtp.example.com".into(), password: Some("abcd efgh".into()) },
        Request::SaveEmail { address: "asha@example.com".into(), imap_host: "imap.example.com".into(), smtp_host: "smtp.example.com".into(), password: None },
        Request::CheckEmail,
        Request::SetEmailCats { cats: vec!["cat_mochi".into()] },
        Request::RemoveEmail,
    ] {
        let text = serde_json::to_string(&r).unwrap();
        assert_eq!(serde_json::from_str::<Request>(&text).unwrap(), r, "{text}");
    }
    let no_password = serde_json::to_string(&Request::SaveEmail { address: "a@example.com".into(), imap_host: "i".into(), smtp_host: "s".into(), password: None }).unwrap();
    assert!(!no_password.contains("password"), "{no_password}");
    let e = EmailInfo { on: true, address: "asha@example.com".into(), imap_host: "imap.gmail.com".into(), smtp_host: "smtp.gmail.com".into(), password_set: true, cats: vec!["cat_mochi".into()], check: Some(EmailCheck { ok: true, words: "Both logins work.".into(), at_ms: 5 }) };
    let reply = Reply::Email { email: e.clone() };
    assert_eq!(serde_json::from_str::<Reply>(&serde_json::to_string(&reply).unwrap()).unwrap(), reply);
    let change = Change::EmailChanged { email: e };
    assert_eq!(serde_json::from_str::<Change>(&serde_json::to_string(&change).unwrap()).unwrap(), change);
}
