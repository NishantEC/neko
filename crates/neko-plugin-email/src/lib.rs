//! Neko's Email plugin, the part that talks mail (docs/knowledge/email.md): IMAP to read, SMTP to send, both over TLS, with a login
//! made of an address and an app password (Gmail) or whatever another host asks. No Google OAuth, no API.
//!
//! - `net`: a server's address and how it is secured, the TLS stream (the system's own TLS through `native-tls`: Security.framework on
//!   a Mac), and the errors, each with plain words.
//! - `imap`: the little of IMAP Neko needs, read-only: `EXAMINE`, `UID SEARCH`, `UID FETCH` with `BODY.PEEK`, so nothing is marked read.
//! - `smtp`: one message sent with `AUTH`, after the person pressed Send.
//! - `mime`: reading a message (headers, text, a list of attachments) and writing one.
//! - `tools`: the four tools a cat is given, and their words.
//! - `fake`: a fake IMAP and SMTP server on 127.0.0.1, plain, for tests and the QA rig. No test and no scenario logs in to a real account.
//!
//! The password is never in argv, a log, an error or a tool answer: it goes over the socket only, inside the TLS session.

pub mod fake;
pub mod imap;
pub mod mime;
pub mod net;
pub mod smtp;
pub mod tools;

pub use net::{MailError, Security, Server};
