//! Sending one message over SMTP, with `AUTH`. Called only after the person pressed Send on the draft card (docs/knowledge/email.md);
//! nothing else in Neko reaches this.

use std::io::{BufRead, BufReader, Write};

use crate::mime::b64_encode;
use crate::net::{self, MailError, Security, Server, Stream};

/// What a message needs to go: the envelope and the bytes `mime::compose` made.
pub struct Mail<'a> {
    /// The sender's bare address.
    pub from: &'a str,
    /// Every recipient's bare address (To and Cc).
    pub to: &'a [String],
    pub data: &'a [u8],
}

struct Smtp {
    r: BufReader<Stream>,
    host: String,
}

fn hung_up() -> MailError {
    MailError::Protocol("the server hung up".into())
}

impl Smtp {
    /// One reply: its code and its lines' text.
    fn reply(&mut self) -> Result<(u16, Vec<String>), MailError> {
        let mut lines = Vec::new();
        loop {
            let mut l = String::new();
            if self.r.read_line(&mut l).map_err(|_| hung_up())? == 0 {
                return Err(hung_up());
            }
            let l = l.trim_end().to_owned();
            let code = l.get(..3).and_then(|c| c.parse::<u16>().ok()).ok_or_else(|| MailError::Protocol("not an SMTP reply".into()))?;
            let more = l.as_bytes().get(3) == Some(&b'-');
            lines.push(l.get(4..).unwrap_or("").to_owned());
            if !more {
                return Ok((code, lines));
            }
        }
    }

    fn send(&mut self, line: &str) -> Result<(), MailError> {
        let w = self.r.get_mut();
        w.write_all(line.as_bytes()).and_then(|()| w.write_all(b"\r\n")).and_then(|()| w.flush()).map_err(|_| hung_up())
    }

    /// Sends a command and wants a reply that starts with `ok`.
    fn expect(&mut self, line: &str, ok: u16) -> Result<Vec<String>, MailError> {
        self.send(line)?;
        let (code, lines) = self.reply()?;
        if code == ok { Ok(lines) } else { Err(MailError::Refused(format!("{code} {}", lines.join(" ")))) }
    }
}

fn start(server: &Server) -> Result<(Smtp, Vec<String>), MailError> {
    let mut s = Smtp { r: BufReader::new(net::open(server)?), host: server.host.clone() };
    let (code, _) = s.reply()?;
    if code != 220 {
        return Err(MailError::Protocol(format!("greeting {code}")));
    }
    let mut caps = s.expect("EHLO neko.local", 250)?;
    if server.security == Security::StartTls {
        s.expect("STARTTLS", 220).map_err(|_| MailError::Tls { host: server.host.clone() })?;
        let Smtp { r, host } = s;
        let tcp = net::into_tcp(r.into_inner()).ok_or(MailError::Protocol("already secured".into()))?;
        s = Smtp { r: BufReader::new(net::upgrade(tcp, &host)?), host };
        caps = s.expect("EHLO neko.local", 250)?;
    }
    Ok((s, caps))
}

fn login(s: &mut Smtp, caps: &[String], user: &str, password: &str) -> Result<(), MailError> {
    if user.contains(['\r', '\n', '\0']) || password.contains(['\r', '\n', '\0']) {
        return Err(MailError::Bad("The address and the password cannot hold a line break.".into()));
    }
    let auth: Vec<String> = caps.iter().filter(|c| c.to_ascii_uppercase().starts_with("AUTH")).map(|c| c.to_ascii_uppercase()).collect();
    let host = s.host.clone();
    let plain = auth.iter().any(|a| a.split_whitespace().any(|w| w == "PLAIN")) || auth.is_empty();
    let (code, lines) = if plain {
        s.send(&format!("AUTH PLAIN {}", b64_encode(format!("\0{user}\0{password}").as_bytes())))?;
        s.reply()?
    } else {
        s.send("AUTH LOGIN")?;
        let (c, l) = s.reply()?;
        if c != 334 {
            (c, l)
        } else {
            s.send(&b64_encode(user.as_bytes()))?;
            let (c, l) = s.reply()?;
            if c != 334 {
                (c, l)
            } else {
                s.send(&b64_encode(password.as_bytes()))?;
                s.reply()?
            }
        }
    };
    if code == 235 { Ok(()) } else { Err(MailError::Login { host, detail: lines.join(" ") }) }
}

/// Connects and logs in, then ends the session: the Check button.
pub fn check(server: &Server, user: &str, password: &str) -> Result<(), MailError> {
    let (mut s, caps) = start(server)?;
    login(&mut s, &caps, user, password)?;
    let _ = s.expect("QUIT", 221);
    Ok(())
}

/// Sends one message.
pub fn send(server: &Server, user: &str, password: &str, mail: &Mail<'_>) -> Result<(), MailError> {
    if mail.to.is_empty() {
        return Err(MailError::Bad("Say who it goes to.".into()));
    }
    let (mut s, caps) = start(server)?;
    login(&mut s, &caps, user, password)?;
    s.expect(&format!("MAIL FROM:<{}>", mail.from), 250)?;
    for r in mail.to {
        s.expect(&format!("RCPT TO:<{r}>"), 250).or_else(|e| if matches!(e, MailError::Refused(_)) { s.reply_after_rcpt_error(e) } else { Err(e) })?;
    }
    s.send("DATA")?;
    let (code, lines) = s.reply()?;
    if code != 354 {
        return Err(MailError::Refused(format!("{code} {}", lines.join(" "))));
    }
    // Dot-stuffing: a line that starts with a dot gets another.
    let mut body = Vec::with_capacity(mail.data.len() + 16);
    let mut at_line_start = true;
    for &b in mail.data {
        if at_line_start && b == b'.' {
            body.push(b'.');
        }
        body.push(b);
        at_line_start = b == b'\n';
    }
    if !body.ends_with(b"\r\n") {
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(b".\r\n");
    let w = s.r.get_mut();
    w.write_all(&body).and_then(|()| w.flush()).map_err(|_| hung_up())?;
    let (code, lines) = s.reply()?;
    if code != 250 {
        return Err(MailError::Refused(format!("{code} {}", lines.join(" "))));
    }
    let _ = s.expect("QUIT", 221);
    Ok(())
}

impl Smtp {
    /// A recipient the server refused: the message is not sent, and the session is ended politely.
    fn reply_after_rcpt_error(&mut self, e: MailError) -> Result<Vec<String>, MailError> {
        let _ = self.send("QUIT");
        Err(e)
    }
}
