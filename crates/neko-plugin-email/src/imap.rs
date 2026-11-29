//! The little of IMAP Neko needs, and only to read. A folder is opened with `EXAMINE` (read-only) and a message is fetched with
//! `BODY.PEEK`, so reading mail with Neko never marks it read, moves it or deletes it. There is no command here that changes a mailbox.

use std::io::{BufRead, BufReader, Write};

use crate::mime;
use crate::net::{self, MailError, Security, Server, Stream};

/// How much of a message is fetched to read it (attachments past this are not seen, and the text says so).
pub const READ_BYTES: usize = 1_048_576;
/// The most a search lists.
pub const MOST: usize = 30;

/// One line of a response, with the literals that were in it taken out (marked `\u{1}` in `text`).
struct Line {
    text: String,
    literals: Vec<Vec<u8>>,
}

struct Reply {
    untagged: Vec<Line>,
    /// What follows `OK`, `NO` or `BAD` on the tagged line.
    status: String,
    ok: bool,
}

pub struct Imap {
    r: BufReader<Stream>,
    host: String,
    tag: u32,
}

/// What a search looks for. Every part is optional; none at all is every message.
#[derive(Clone, Debug, Default)]
pub struct Query {
    pub from: Option<String>,
    pub subject: Option<String>,
    /// `2026-11-01`.
    pub since: Option<String>,
    pub limit: usize,
}

/// A message in a list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    pub uid: u32,
    pub from: String,
    pub to: String,
    pub subject: String,
    pub date: String,
    pub message_id: String,
    pub unread: bool,
}

/// A message, read.
#[derive(Clone, Debug)]
pub struct Message {
    pub uid: u32,
    pub parsed: mime::Parsed,
    /// The fetch stopped at [`READ_BYTES`]: later parts, attachments among them, were not seen.
    pub cut: bool,
}

fn quote(s: &str) -> Result<String, MailError> {
    if s.contains(['\r', '\n', '\0']) {
        return Err(MailError::Bad("That cannot hold a line break.".into()));
    }
    Ok(format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"")))
}

/// `2026-11-01` as IMAP writes a date: `1-Nov-2026`.
fn imap_date(iso: &str) -> Result<String, MailError> {
    let bad = || MailError::Bad(format!("\u{201c}{}\u{201d} is not a date. Write it as 2026-11-01.", iso.chars().take(20).collect::<String>()));
    let parts: Vec<&str> = iso.trim().split('-').collect();
    let [y, m, d] = parts[..] else { return Err(bad()) };
    let (y, m, d) = (y.parse::<u32>().map_err(|_| bad())?, m.parse::<usize>().map_err(|_| bad())?, d.parse::<u32>().map_err(|_| bad())?);
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    if !(1970..=2200).contains(&y) || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return Err(bad());
    }
    Ok(format!("{d}-{}-{y}", MONTHS[m - 1]))
}

impl Imap {
    /// Connects and reads the greeting. Not logged in yet.
    pub fn connect(server: &Server) -> Result<Imap, MailError> {
        let stream = net::open(server)?;
        let mut me = Imap { r: BufReader::new(stream), host: server.host.clone(), tag: 0 };
        let greeting = me.line()?;
        if !greeting.text.starts_with("* OK") && !greeting.text.starts_with("* PREAUTH") {
            return Err(MailError::Protocol("no greeting".into()));
        }
        if server.security == Security::StartTls {
            let ok = me.command("STARTTLS")?;
            if !ok.ok {
                return Err(MailError::Tls { host: server.host.clone() });
            }
            let Imap { r, host, tag } = me;
            let tcp = net::into_tcp(r.into_inner()).ok_or(MailError::Protocol("already secured".into()))?;
            let stream = net::upgrade(tcp, &host)?;
            me = Imap { r: BufReader::new(stream), host, tag };
        }
        Ok(me)
    }

    fn line(&mut self) -> Result<Line, MailError> {
        let gone = |_| MailError::Protocol("the server hung up".into());
        let mut text = String::new();
        let mut literals = Vec::new();
        loop {
            let mut buf = Vec::new();
            if self.r.read_until(b'\n', &mut buf).map_err(gone)? == 0 {
                return Err(MailError::Protocol("the server hung up".into()));
            }
            while buf.last().is_some_and(|b| *b == b'\n' || *b == b'\r') {
                buf.pop();
            }
            let piece = String::from_utf8_lossy(&buf).into_owned();
            // A literal: `... {123}` and then 123 bytes, and the line goes on after them.
            if let Some(n) = piece.strip_suffix('}').and_then(|p| p.rsplit_once('{')).and_then(|(head, n)| n.parse::<usize>().ok().map(|n| (head.len(), n))) {
                let (head_len, n) = n;
                if n > 64 * 1024 * 1024 {
                    return Err(MailError::Protocol("a part that is too large".into()));
                }
                text.push_str(&piece[..head_len]);
                text.push('\u{1}');
                let mut data = vec![0u8; n];
                std::io::Read::read_exact(&mut self.r, &mut data).map_err(gone)?;
                literals.push(data);
                continue;
            }
            text.push_str(&piece);
            return Ok(Line { text, literals });
        }
    }

    fn command(&mut self, cmd: &str) -> Result<Reply, MailError> {
        self.tag += 1;
        let tag = format!("N{:03}", self.tag);
        let sent = self.r.get_mut().write_all(format!("{tag} {cmd}\r\n").as_bytes()).and_then(|()| self.r.get_mut().flush());
        sent.map_err(|_| MailError::Protocol("the server hung up".into()))?;
        let mut untagged = Vec::new();
        loop {
            let line = self.line()?;
            if let Some(rest) = line.text.strip_prefix(&format!("{tag} ")) {
                let (word, status) = rest.split_once(' ').unwrap_or((rest, ""));
                return Ok(Reply { untagged, status: status.to_owned(), ok: word.eq_ignore_ascii_case("OK") });
            }
            if line.text.starts_with("* BYE") {
                return Err(MailError::Protocol("the server ended the session".into()));
            }
            if line.text.starts_with("* ") {
                untagged.push(line);
            }
        }
    }

    /// Logs in. The password is written to the socket here and nowhere else.
    pub fn login(&mut self, user: &str, password: &str) -> Result<(), MailError> {
        let cmd = format!("LOGIN {} {}", quote(user)?, quote(password)?);
        let r = self.command(&cmd)?;
        if r.ok {
            Ok(())
        } else {
            // The server's sentence, without its response code in brackets.
            let detail = match r.status.split_once(']') {
                Some((_, rest)) if r.status.starts_with('[') => rest.trim().to_owned(),
                _ => r.status.clone(),
            };
            Err(MailError::Login { host: self.host.clone(), detail })
        }
    }

    /// Opens a folder for reading only.
    pub fn examine(&mut self, folder: &str) -> Result<(), MailError> {
        let r = self.command(&format!("EXAMINE {}", quote(folder)?))?;
        if r.ok { Ok(()) } else { Err(MailError::Refused(format!("there is no folder called {folder}. ({})", r.status.trim()))) }
    }

    /// Newest first.
    pub fn search(&mut self, q: &Query) -> Result<Vec<Summary>, MailError> {
        let mut crit = Vec::new();
        let mut utf8 = false;
        for (key, v) in [("FROM", &q.from), ("SUBJECT", &q.subject)] {
            if let Some(v) = v.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
                utf8 |= !v.is_ascii();
                crit.push(format!("{key} {}", quote(v)?));
            }
        }
        if let Some(s) = q.since.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            crit.push(format!("SINCE {}", imap_date(s)?));
        }
        if crit.is_empty() {
            crit.push("ALL".to_owned());
        }
        let r = self.command(&format!("UID SEARCH {}{}", if utf8 { "CHARSET UTF-8 " } else { "" }, crit.join(" ")))?;
        if !r.ok {
            return Err(MailError::Refused(r.status));
        }
        let mut uids: Vec<u32> = r.untagged.iter().filter_map(|l| l.text.strip_prefix("* SEARCH")).flat_map(|n| n.split_whitespace().filter_map(|x| x.parse().ok()).collect::<Vec<u32>>()).collect();
        uids.sort_unstable_by(|a, b| b.cmp(a));
        uids.truncate(q.limit.clamp(1, MOST));
        if uids.is_empty() {
            return Ok(Vec::new());
        }
        let set = uids.iter().map(u32::to_string).collect::<Vec<_>>().join(",");
        let r = self.command(&format!("UID FETCH {set} (FLAGS BODY.PEEK[HEADER.FIELDS (FROM TO SUBJECT DATE MESSAGE-ID)])"))?;
        if !r.ok {
            return Err(MailError::Refused(r.status));
        }
        let mut out: Vec<Summary> = r
            .untagged
            .iter()
            .filter_map(|l| {
                let uid = number_after(&l.text, "UID ")?;
                let h = mime::parse_headers(l.literals.first()?);
                let get = |k: &str| h.iter().find(|(n, _)| n == k).map_or(String::new(), |(_, v)| v.clone());
                let unread = !l.text.split("FLAGS (").nth(1).and_then(|f| f.split(')').next()).is_some_and(|f| f.contains("\\Seen"));
                Some(Summary { uid, from: get("from"), to: get("to"), subject: get("subject"), date: get("date"), message_id: get("message-id"), unread })
            })
            .collect();
        out.sort_unstable_by(|a, b| b.uid.cmp(&a.uid));
        Ok(out)
    }

    /// One message, read.
    pub fn read(&mut self, uid: u32) -> Result<Message, MailError> {
        let r = self.command(&format!("UID FETCH {uid} (BODY.PEEK[]<0.{READ_BYTES}>)"))?;
        if !r.ok {
            return Err(MailError::Refused(r.status));
        }
        let raw = r.untagged.iter().find(|l| number_after(&l.text, "UID ") == Some(uid) || l.text.contains("FETCH")).and_then(|l| l.literals.first()).ok_or_else(|| MailError::Refused(format!("there is no message {uid} in this folder.")))?;
        Ok(Message { uid, parsed: mime::parse(raw), cut: raw.len() >= READ_BYTES })
    }

    pub fn logout(mut self) {
        let _ = self.command("LOGOUT");
    }
}

fn number_after(text: &str, key: &str) -> Option<u32> {
    let rest = text.split(key).nth(1)?;
    rest.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()
}

/// Connects, logs in and opens `folder` for reading: the common start of a tool.
pub fn open(server: &Server, user: &str, password: &str, folder: &str) -> Result<Imap, MailError> {
    let mut i = Imap::connect(server)?;
    i.login(user, password)?;
    i.examine(folder)?;
    Ok(i)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_and_quoting() {
        assert_eq!(imap_date("2026-11-01").unwrap(), "1-Nov-2026");
        assert!(imap_date("yesterday").is_err() && imap_date("2026-13-01").is_err());
        assert_eq!(quote("a\"b\\c").unwrap(), "\"a\\\"b\\\\c\"");
        assert!(quote("a\r\nb").is_err());
        assert_eq!(number_after("* 3 FETCH (UID 42 FLAGS ())", "UID "), Some(42));
    }
}
