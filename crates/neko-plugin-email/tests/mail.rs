//! The IMAP and SMTP clients against the fake server (plain, on 127.0.0.1). No real account, no real mail.

use neko_plugin_email::fake::{FakeMail, Options, PASSWORD, USER};
use neko_plugin_email::imap::{self, Query};
use neko_plugin_email::mime::{self, Outgoing};
use neko_plugin_email::smtp::{self, Mail};
use neko_plugin_email::{MailError, Security, Server};

fn server(addr: &str) -> Server {
    Server { host: "mail.example.com".into(), port: 0, security: Security::Plain, via: Some(addr.to_owned()) }
}

fn temp(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("neko-email-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn a_search_lists_newest_first_and_filters() {
    let dir = temp("search");
    let fake = FakeMail::start(Options { log: Some(dir.join("log")), ..Options::default() }).unwrap();
    let mut i = imap::open(&server(&fake.imap_addr()), USER, PASSWORD, "INBOX").unwrap();
    let all = i.search(&Query { limit: 10, ..Query::default() }).unwrap();
    assert_eq!(all.iter().map(|m| m.uid).collect::<Vec<_>>(), [103, 102, 101]);
    assert_eq!(all[2].subject, "Lunch on Friday?");
    assert_eq!(all[0].subject, "Caf\u{e9} menu for December", "encoded words are decoded");
    assert!(all[2].unread && !all[1].unread, "unread comes from the flags");
    let asha = i.search(&Query { from: Some("asha".into()), limit: 10, ..Query::default() }).unwrap();
    assert_eq!(asha.iter().map(|m| m.uid).collect::<Vec<_>>(), [101]);
    let inv = i.search(&Query { subject: Some("invoice".into()), limit: 10, ..Query::default() }).unwrap();
    assert_eq!(inv.iter().map(|m| m.uid).collect::<Vec<_>>(), [102]);
    let since = i.search(&Query { since: Some("2026-11-28".into()), limit: 10, ..Query::default() }).unwrap();
    assert_eq!(since.iter().map(|m| m.uid).collect::<Vec<_>>(), [103, 102]);
    let one = i.search(&Query { limit: 1, ..Query::default() }).unwrap();
    assert_eq!(one.len(), 1);
    assert!(i.search(&Query { since: Some("soon".into()), limit: 1, ..Query::default() }).is_err());
    i.logout();
    let log = std::fs::read_to_string(dir.join("log")).unwrap();
    assert!(log.contains("imap login ok") && log.contains("imap examine INBOX"));
    assert!(!log.contains("WRITE-ATTEMPT"), "reading changes nothing: {log}");
    assert!(!log.contains(PASSWORD), "the password is never logged");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_message_is_read_with_its_attachments_listed() {
    let fake = FakeMail::start(Options::default()).unwrap();
    let mut i = imap::open(&server(&fake.imap_addr()), USER, PASSWORD, "INBOX").unwrap();
    let m = i.read(102).unwrap();
    assert_eq!(m.parsed.header("subject"), "Invoice 1042");
    assert!(m.parsed.text.contains("Total: \u{20ac}120."), "{}", m.parsed.text);
    assert_eq!((m.parsed.attachments.len(), m.parsed.attachments[0].name.as_str()), (1, "invoice-1042.pdf"));
    assert!(!m.cut);
    assert!(i.read(999).is_err(), "no such message");
}

#[test]
fn a_login_that_fails_says_so_and_a_folder_that_is_not_there_is_named() {
    let fake = FakeMail::start(Options::default()).unwrap();
    let e = imap::open(&server(&fake.imap_addr()), USER, "wrong", "INBOX").err().unwrap();
    assert!(matches!(e, MailError::Login { .. }), "{e:?}");
    assert!(e.words().contains("did not accept the login") && !e.words().contains("wrong"));
    let e = imap::open(&server(&fake.imap_addr()), USER, PASSWORD, "Nowhere").err().unwrap();
    assert!(e.words().contains("Nowhere"), "{}", e.words());
    let e = smtp::check(&server(&fake.smtp_addr()), USER, "wrong").unwrap_err();
    assert!(matches!(e, MailError::Login { .. }), "{e:?}");
    smtp::check(&server(&fake.smtp_addr()), USER, PASSWORD).unwrap();
}

#[test]
fn nothing_listens_means_unreachable() {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap().to_string();
    drop(l);
    let e = imap::open(&server(&addr), USER, PASSWORD, "INBOX").err().unwrap();
    assert!(matches!(e, MailError::Unreachable { .. }), "{e:?}");
}

#[test]
fn a_message_is_delivered_exactly_as_composed() {
    let dir = temp("send");
    let fake = FakeMail::start(Options { sent_dir: Some(dir.join("sent")), log: Some(dir.join("log")), ..Options::default() }).unwrap();
    let to = mime::addresses("Lee <lee@example.com>").unwrap();
    let cc = mime::addresses("mochi@example.com").unwrap();
    // A line that is a single dot would end the message early if it were not stuffed.
    let text = "Hello Lee.\n.\nSee you at the caf\u{e9}.\n";
    let data = mime::compose(&Outgoing { from: USER, to: &to, cc: &cc, subject: "Plans", text, in_reply_to: None, references: None, message_id: "<id1@example.com>", date_secs: 1_795_000_000 }).unwrap();
    let rcpts = vec!["lee@example.com".to_owned(), "mochi@example.com".to_owned()];
    smtp::send(&server(&fake.smtp_addr()), USER, PASSWORD, &Mail { from: USER, to: &rcpts, data: &data }).unwrap();
    let got = fake.delivered();
    assert_eq!(got.len(), 1);
    assert_eq!((got[0].from.as_str(), got[0].to.clone()), (USER, rcpts));
    let p = mime::parse(&got[0].data);
    assert_eq!((p.header("subject"), p.header("to"), p.header("cc")), ("Plans", "Lee <lee@example.com>", "mochi@example.com"));
    assert_eq!(p.text, text.trim());
    assert_eq!(std::fs::read(dir.join("sent/001.eml")).unwrap(), got[0].data);
    let log = std::fs::read_to_string(dir.join("log")).unwrap();
    assert!(!log.contains(PASSWORD));
    // A wrong password delivers nothing.
    assert!(smtp::send(&server(&fake.smtp_addr()), USER, "wrong", &Mail { from: USER, to: &["x@example.com".to_owned()], data: &data }).is_err());
    assert_eq!(fake.delivered().len(), 1);
    let _ = std::fs::remove_dir_all(dir);
}
