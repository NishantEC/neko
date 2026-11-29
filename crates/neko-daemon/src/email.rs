//! The Email plugin in the daemon (docs/knowledge/email.md): the settings and the app password, the Check, which cats may use it, the
//! tools a run is given (`email_search`, `email_read`, `email_draft_reply`, `email_send`, served through Neko's own MCP server) and
//! what Remove deletes.
//!
//! - **Off until the person turns it on** (`bundled_plugins`, name `email`): off, a run is offered no email tool, a call to one says so
//!   and no connection is made.
//! - **The app password is in the Keychain** (`dev.neko.plugins`, account `email/app_password`), never in the store, an event, a log, a
//!   reply, argv or a tool answer. It is read when a login is made and goes only into the TLS session.
//! - **Per cat**: only the cats the person ticked may use it; a thread with no cat never. A kitten uses its thread's cat.
//! - **Reading** is `EXAMINE` and `BODY.PEEK` (nothing is marked read, moved or deleted).
//! - **Sending is never automatic.** `email_send` is held by the Outbox (`neko_core::outbox`, rule `neko` / `email_send`, whenever the
//!   plugin is on): the cat's call becomes a draft card, and only the person's Send lets it run. As a second lock this module refuses
//!   the call unless the run's book says the person pressed Send for that very tool call.
//!
//! Tests and the QA rig set `NEKO_EMAIL_FAKE` on a debug daemon: a fake IMAP and SMTP server in this process
//! (`neko_plugin_email::fake`) takes the place of every mail server, whatever hosts are typed. A release build never reads it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use neko_core::secrets;
use neko_plugin_email::fake::{self, FakeMail};
use neko_plugin_email::imap::{self, Imap, Query};
use neko_plugin_email::mime::{self, Outgoing};
use neko_plugin_email::smtp::{self, Mail};
use neko_plugin_email::tools as mail_tools;
use neko_plugin_email::{MailError, Server};
use neko_protocol::email::{EMAIL, EmailInfo};
use neko_protocol::{Change, ErrorCode, Reply, Request, ServerMessage, TaskId};
use serde_json::{Value, json};

use crate::runs::McpRun;
use crate::server::{Shared, lock};

/// The most people one message may go to (To and Cc together): Neko never mass-mails.
const MOST_RECIPIENTS: usize = 20;

fn account() -> String {
    secrets::account(EMAIL, "app_password")
}

fn fakes() -> &'static Mutex<HashMap<PathBuf, Arc<FakeMail>>> {
    static F: OnceLock<Mutex<HashMap<PathBuf, Arc<FakeMail>>>> = OnceLock::new();
    F.get_or_init(|| Mutex::new(HashMap::new()))
}

/// The fake mail server of a debug daemon (`NEKO_EMAIL_FAKE`), started on first use; None in a release build and when unset.
fn fake_for(data: &Path) -> Option<Arc<FakeMail>> {
    let v = neko_core::dev::var("NEKO_EMAIL_FAKE")?;
    let mut map = lock(fakes());
    if let Some(f) = map.get(data) {
        return Some(f.clone());
    }
    let (user, password) = v.split_once(':').map_or((fake::USER.to_owned(), fake::PASSWORD.to_owned()), |(u, p)| (u.to_owned(), p.to_owned()));
    let f = Arc::new(FakeMail::start(fake::Options { user, password, log: Some(data.join("email-fake.log")), sent_dir: Some(data.join("email-fake-sent")) }).ok()?);
    let _ = std::fs::write(data.join("email-fake.addr"), format!("imap={}\nsmtp={}\n", f.imap_addr(), f.smtp_addr()));
    map.insert(data.to_path_buf(), f.clone());
    Some(f)
}

fn on(shared: &Shared) -> bool {
    lock(&shared.core).store.bundled_on(EMAIL).unwrap_or(false)
}

fn now_ms(shared: &Shared) -> i64 {
    lock(&shared.core).now()
}

fn error(code: ErrorCode, words: impl Into<String>) -> Reply {
    Reply::error(code, words)
}

fn internal(e: impl std::fmt::Display) -> Reply {
    error(ErrorCode::Internal, format!("Neko could not keep that: {e}"))
}

/// The plugin as Settings shows it.
pub fn info(shared: &Shared) -> EmailInfo {
    let s = lock(&shared.core).store.email_settings().unwrap_or_default();
    let on = on(shared);
    let password_set = crate::plugins::keychain_get(shared, account()).ok().flatten().is_some_and(|p| !p.is_empty());
    EmailInfo { on, address: s.address, imap_host: s.imap_host, smtp_host: s.smtp_host, password_set, cats: s.cats, check: s.check }
}

/// Tells every screen how the plugin stands now.
fn changed(shared: &Shared) {
    let email = info(shared);
    let revision = lock(&shared.core).store.revision().unwrap_or(0);
    shared.broadcast(&ServerMessage::Event { revision, change: Change::EmailChanged { email } });
}

fn reply(shared: &Shared) -> Reply {
    Reply::Email { email: info(shared) }
}

pub fn is_slow(r: &Request) -> bool {
    matches!(r, Request::GetEmail | Request::SetEmailOn { .. } | Request::SaveEmail { .. } | Request::CheckEmail | Request::SetEmailCats { .. } | Request::RemoveEmail)
}

/// Answers an Email request on a thread of its own (the Keychain and the network are slow) and sends the reply to its connection.
pub fn spawn_request(shared: &Arc<Shared>, conn: u64, reply_id: u64, request: Request) {
    let s = shared.clone();
    let spawned = std::thread::Builder::new().name("neko-email-request".into()).spawn(move || {
        let reply = handle(&s, request);
        s.send_to(conn, &ServerMessage::Reply { id: reply_id, reply });
    });
    if spawned.is_err() {
        shared.send_to(conn, &ServerMessage::Reply { id: reply_id, reply: error(ErrorCode::Internal, "Neko could not start to answer that.") });
    }
}

/// One Email request.
pub fn handle(shared: &Arc<Shared>, request: Request) -> Reply {
    match request {
        Request::GetEmail => reply(shared),
        Request::SetEmailOn { on } => {
            let done = {
                let core = lock(&shared.core);
                let now = core.now();
                core.store.set_bundled_on(EMAIL, on, now)
            };
            if let Err(e) = done {
                return internal(e);
            }
            changed(shared);
            reply(shared)
        }
        Request::SaveEmail { address, imap_host, smtp_host, password } => save(shared, &address, &imap_host, &smtp_host, password),
        Request::CheckEmail => check(shared),
        Request::SetEmailCats { cats } => {
            let done = {
                let core = lock(&shared.core);
                // Only cats that exist, each once.
                let known: Vec<String> = core.store.list_cats().unwrap_or_default().into_iter().map(|c| c.id).collect();
                let mut keep: Vec<String> = Vec::new();
                for c in cats {
                    if known.contains(&c) && !keep.contains(&c) {
                        keep.push(c);
                    }
                }
                core.store.set_email_cats(&keep)
            };
            if let Err(e) = done {
                return internal(e);
            }
            changed(shared);
            reply(shared)
        }
        Request::RemoveEmail => remove(shared),
        _ => error(ErrorCode::BadRequest, "That is not an Email request."),
    }
}

fn is_gmail(host: &str) -> bool {
    let h = host.trim().to_ascii_lowercase();
    h.ends_with("gmail.com") || h.ends_with("googlemail.com")
}

fn save(shared: &Arc<Shared>, address: &str, imap_host: &str, smtp_host: &str, password: Option<String>) -> Reply {
    let address = address.trim();
    if !address.is_empty() && !matches!(mime::addresses(address).as_deref(), Ok([one]) if one.addr == address) {
        return error(ErrorCode::BadRequest, "That is not an email address. Type one address, such as asha@example.com.");
    }
    let allow_plain = fake_for(&shared.runs.data_dir).is_some();
    for (spec, port) in [(imap_host, 993), (smtp_host, 465)] {
        if let Err(e) = Server::parse(spec, port, allow_plain) {
            return error(ErrorCode::BadRequest, e.words());
        }
    }
    if let Some(p) = password.as_deref().map(str::trim).filter(|p| !p.is_empty()) {
        // Google shows an app password in four groups with spaces; the spaces are not part of it.
        let p = if is_gmail(imap_host) || is_gmail(smtp_host) { p.split_whitespace().collect::<String>() } else { p.to_owned() };
        if p.contains(['\r', '\n', '\0']) {
            return error(ErrorCode::BadRequest, "The password cannot hold a line break.");
        }
        if let Err(e) = crate::plugins::keychain_set(shared, account(), p) {
            return error(ErrorCode::Internal, e);
        }
    }
    let done = lock(&shared.core).store.save_email(address, imap_host.trim(), smtp_host.trim());
    if let Err(e) = done {
        return internal(e);
    }
    changed(shared);
    reply(shared)
}

/// The two servers, from the settings. A debug daemon with `NEKO_EMAIL_FAKE` sends both to the fake, whatever was typed.
fn servers(shared: &Shared, imap_host: &str, smtp_host: &str) -> Result<(Server, Server), MailError> {
    let fake = fake_for(&shared.runs.data_dir);
    let mut imap = Server::parse(imap_host, 993, fake.is_some())?;
    let mut smtp = Server::parse(smtp_host, 465, fake.is_some())?;
    if let Some(f) = &fake {
        imap.via = Some(f.imap_addr());
        smtp.via = Some(f.smtp_addr());
        imap.security = neko_plugin_email::Security::Plain;
        smtp.security = neko_plugin_email::Security::Plain;
    }
    Ok((imap, smtp))
}

/// What a tool needs to log in: both servers, the address and the password from the Keychain.
struct Login {
    imap: Server,
    smtp: Server,
    address: String,
    password: String,
}

fn login_of(shared: &Shared) -> Result<Login, String> {
    let s = lock(&shared.core).store.email_settings().map_err(|e| e.to_string())?;
    if s.address.is_empty() {
        return Err("Email has no address yet. Tell the person to open Settings, Plugins, Email and type theirs.".into());
    }
    let password = crate::plugins::keychain_get(shared, account()).map_err(|e| format!("Neko could not read the app password from the Keychain: {e}"))?.filter(|p| !p.is_empty());
    let Some(password) = password else { return Err("Email has no app password yet. Tell the person to open Settings, Plugins, Email and paste one.".into()) };
    let (imap, smtp) = servers(shared, &s.imap_host, &s.smtp_host).map_err(|e| e.words())?;
    Ok(Login { imap, smtp, address: s.address, password })
}

/// The Check: both logins, in words.
fn check(shared: &Arc<Shared>) -> Reply {
    let words = match login_of(shared) {
        Err(why) => {
            let s = lock(&shared.core).store.email_settings().unwrap_or_default();
            let why = if s.address.is_empty() { "Type your address first, then Check.".to_owned() } else if why.contains("no app password") { "Paste the app password first, then Check.".to_owned() } else { why };
            (false, why)
        }
        Ok(l) => {
            let i = Imap::connect(&l.imap).and_then(|mut i| i.login(&l.address, &l.password).map(|()| i.logout()));
            let s = smtp::check(&l.smtp, &l.address, &l.password);
            match (i, s) {
                (Ok(()), Ok(())) => (true, format!("Both logins work: reading at {} and sending at {}.", l.imap.host, l.smtp.host)),
                (Err(a), Ok(())) => (false, format!("Sending works, but reading does not. {}", a.words())),
                (Ok(()), Err(b)) => (false, format!("Reading works, but sending does not. {}", b.words())),
                (Err(a), Err(b)) => (false, if a == b { a.words() } else { format!("Reading: {} Sending: {}", a.words(), b.words()) }),
            }
        }
    };
    let now = now_ms(shared);
    if let Err(e) = lock(&shared.core).store.set_email_check(words.0, &words.1, now) {
        return internal(e);
    }
    changed(shared);
    reply(shared)
}

fn remove(shared: &Arc<Shared>) -> Reply {
    if let Err(e) = crate::plugins::keychain_delete(shared, account()) {
        return error(ErrorCode::Internal, format!("Email was kept, because its app password could not be removed from the Keychain. {e}"));
    }
    {
        let core = lock(&shared.core);
        let now = core.now();
        if let Err(e) = core.store.forget_email().and_then(|()| core.store.set_bundled_on(EMAIL, false, now)) {
            return internal(e);
        }
    }
    changed(shared);
    reply(shared)
}

// ---- What a run is handed ------------------------------------------------------------------------------------------------------------

/// The Outbox's rule for Email: `email_send` of Neko's own server is held, whenever the plugin is on. (Whether the cat may use Email is
/// the tool list's and the call's business; the hold does not depend on it, so a send can never slip through a mismatch.)
pub fn outbox_rule(shared: &Shared) -> Option<neko_core::outbox::Rule> {
    on(shared).then(|| neko_core::outbox::Rule { server: neko_core::subagents::SERVER.to_owned(), tools: vec![mail_tools::SEND.to_owned()] })
}

/// The cat a task belongs to: its own, or (a kitten) its thread's. None for a thread with no cat.
fn cat_of(shared: &Shared, task: &TaskId) -> Option<String> {
    let core = lock(&shared.core);
    let t = core.store.get_task(task).ok().flatten()?;
    let root = t.subagent.as_ref().and_then(|s| core.store.get_task(&s.root).ok().flatten()).unwrap_or(t);
    root.cat.filter(|c| !c.is_empty())
}

fn allowed(shared: &Shared, task: &TaskId) -> bool {
    if !on(shared) {
        return false;
    }
    // The cat is looked up first: the core's lock is not held twice.
    let cat = cat_of(shared, task);
    let settings = lock(&shared.core).store.email_settings();
    settings.is_ok_and(|s| s.allows(cat.as_deref()))
}

/// `{"on": …}` for the run's MCP server: whether to list the email tools (the plugin is on and this run's cat may use it).
pub fn offered(shared: &Shared, run: &McpRun) -> Value {
    json!({"on": allowed(shared, &run.task)})
}

fn answer(text: impl Into<String>, error: bool) -> Value {
    json!({"text": text.into(), "error": error})
}

fn text<'a>(args: &'a Value, k: &str) -> Option<&'a str> {
    args[k].as_str().map(str::trim).filter(|v| !v.is_empty())
}

fn uid_of(args: &Value) -> Option<u32> {
    args["uid"].as_u64().and_then(|u| u32::try_from(u).ok()).or_else(|| args["uid"].as_str().and_then(|s| s.trim().parse().ok()))
}

fn message_id(address: &str) -> String {
    static N: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let n = N.fetch_add(1, Ordering::SeqCst);
    format!("<neko.{nanos:x}.{n:x}@{}>", address.rsplit('@').next().unwrap_or("example.com"))
}

/// One tool call. `tool_use` is Claude Code's id for the call, which `email_send` needs to be the one the person pressed Send for.
pub fn tool(shared: &Arc<Shared>, run: &McpRun, name: &str, args: &Value, tool_use: Option<&str>) -> Value {
    if !on(shared) {
        return answer("Email is off. Tell the person it is in Settings, under Plugins: they turn it on there.", true);
    }
    if !allowed(shared, &run.task) {
        return answer("This cat may not use Email. Tell the person: in Settings, under Plugins, Email, they choose which cats may.", true);
    }
    let login = match login_of(shared) {
        Ok(l) => l,
        Err(why) => return answer(why, true),
    };
    let folder = text(args, "folder").unwrap_or("INBOX");
    let said = match name {
        "email_search" => {
            let q = Query { from: text(args, "from").map(str::to_owned), subject: text(args, "subject").map(str::to_owned), since: text(args, "since").map(str::to_owned), limit: args["limit"].as_u64().map_or(10, |n| n as usize) };
            imap::open(&login.imap, &login.address, &login.password, folder).and_then(|mut i| {
                let found = i.search(&q);
                i.logout();
                found
            }).map(|found| mail_tools::list_text(folder, &found))
        }
        "email_read" => match uid_of(args) {
            None => Err(MailError::Bad("Give the uid of the message, from email_search.".into())),
            Some(uid) => imap::open(&login.imap, &login.address, &login.password, folder).and_then(|mut i| {
                let m = i.read(uid);
                i.logout();
                m
            }).map(|m| mail_tools::read_text(folder, &m)),
        },
        "email_draft_reply" => match (uid_of(args), text(args, "text")) {
            (Some(uid), Some(words)) => imap::open(&login.imap, &login.address, &login.password, folder).and_then(|mut i| {
                let m = i.read(uid);
                i.logout();
                m
            }).map(|m| {
                let fields = mail_tools::reply_fields(&m.parsed, &login.address, words, args["reply_all"].as_bool().unwrap_or(false));
                format!("A draft reply. Nothing was sent and nothing was saved. To send it, call email_send with these fields (you may change the words first); the person will see a draft card and decide.\n\n{}", serde_json::to_string_pretty(&fields).unwrap_or_default())
            }),
            _ => Err(MailError::Bad("Give the uid of the message and the words of your reply.".into())),
        },
        "email_send" => send(shared, run, &login, args, tool_use),
        other => return answer(format!("Neko has no email tool called {other}."), true),
    };
    match said {
        Ok(t) => answer(t, false),
        Err(e) => answer(e.words(), true),
    }
}

/// `email_send`, after the person pressed Send. Refused unless the run's book says they did, for this very call.
fn send(shared: &Arc<Shared>, run: &McpRun, login: &Login, args: &Value, tool_use: Option<&str>) -> Result<String, MailError> {
    let pressed = tool_use.is_some_and(|t| lock(&run.book).was_sent_by_person(t));
    if !pressed {
        return Err(MailError::Refused("Neko does not send mail by a cat's say-so. The person sends it with Send on the draft card, and this call did not come from that.".into()));
    }
    let input = mail_tools::normalize_send(args);
    let field = |k: &str| input[k].as_str().unwrap_or("");
    let to = mime::addresses(field("to"))?;
    let cc = mime::addresses(field("cc"))?;
    if to.is_empty() {
        return Err(MailError::Bad("Say who it goes to.".into()));
    }
    if to.len() + cc.len() > MOST_RECIPIENTS {
        return Err(MailError::Bad(format!("That is more than {MOST_RECIPIENTS} people. Neko never sends one message to so many.")));
    }
    let subject = if field("subject").trim().is_empty() { "(no subject)" } else { field("subject") };
    let id = message_id(&login.address);
    let date = now_ms(shared) / 1000;
    let optional = |k: &str| Some(field(k)).filter(|v| !v.trim().is_empty());
    let data = mime::compose(&Outgoing { from: &login.address, to: &to, cc: &cc, subject, text: field("text"), in_reply_to: optional("in_reply_to"), references: optional("references"), message_id: &id, date_secs: date })?;
    let rcpts: Vec<String> = to.iter().chain(cc.iter()).map(|a| a.addr.clone()).collect();
    smtp::send(&login.smtp, &login.address, &login.password, &Mail { from: &login.address, to: &rcpts, data: &data })?;
    Ok(format!("Sent to {}.", rcpts.join(", ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tool_names_the_plugin_offers_are_the_ones_the_policy_knows() {
        use neko_core::claude::stream::action;
        use neko_core::runtime::Action;
        for name in neko_plugin_email::tools::NAMES {
            let a = action(&format!("mcp__neko__{name}"), &json!({"uid": 1}), "/w");
            if *name == mail_tools::SEND {
                assert!(matches!(a, Action::Mcp { ref server, ref tool, .. } if server == "neko" && tool == "email_send"), "{name} is a step the Outbox can hold");
            } else {
                assert!(matches!(a, Action::Internal { .. }), "{name} only reads for a cat the person ticked");
            }
        }
        let rule = neko_core::outbox::Rule { server: "neko".into(), tools: vec!["email_send".into()] };
        assert!(rule.holds("neko", "email_send") && !rule.holds("neko", "email_read"));
        assert_eq!(neko_core::outbox::matcher(&[rule]), "mcp__neko__email_send");
    }
}
