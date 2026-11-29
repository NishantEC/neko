//! A mail server's address, the secured connection to it, and what can go wrong, each with plain words for the person.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

/// How long a connection may take to open, and a read or a write to answer.
pub const CONNECT_WITHIN: Duration = Duration::from_secs(15);
pub const READ_WITHIN: Duration = Duration::from_secs(25);

/// How a connection is secured.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Security {
    /// TLS from the first byte (IMAP 993, SMTP 465).
    Tls,
    /// Plain, then `STARTTLS` before anything private is said (IMAP 143, SMTP 587).
    StartTls,
    /// No TLS at all. Only the fake server of tests and the QA rig is ever reached this way (a debug daemon, `allow_plain`).
    Plain,
}

/// A server to connect to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Server {
    pub host: String,
    pub port: u16,
    pub security: Security,
    /// Where to connect instead of `host:port` (the fake server of tests and the rig). Never set in a release build.
    pub via: Option<String>,
}

/// What went wrong, so a screen can say it plainly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MailError {
    /// What was typed is not a usable server address, address or message.
    Bad(String),
    /// The server could not be reached (no such host, a refused connection, a timeout).
    Unreachable { host: String },
    /// The secure connection failed (a certificate that is not valid, a server that does not speak TLS).
    Tls { host: String },
    /// The server did not accept the login. `detail` is the server's own sentence (never the password).
    Login { host: String, detail: String },
    /// The server said no to a step, in its own words.
    Refused(String),
    /// The server's answer was not what mail servers say, or it hung up.
    Protocol(String),
}

impl MailError {
    /// A sentence for the person: what failed, and what to look at.
    pub fn words(&self) -> String {
        match self {
            MailError::Bad(w) => w.clone(),
            MailError::Unreachable { host } => format!("Neko could not reach {host}. Check the address, and that this Mac is online."),
            MailError::Tls { host } => format!("Neko could not make a secure connection to {host}. Its certificate was not accepted, or it does not use TLS on that port."),
            MailError::Login { host, detail } => {
                let gmail = host.ends_with("gmail.com") || host.ends_with("googlemail.com");
                let hint = if gmail {
                    " Gmail needs an app password, not your usual password: Google Account, Security, 2-Step Verification, App passwords. IMAP must be turned on in Gmail's settings too."
                } else {
                    " Check the address and the password. Many hosts need an app password rather than the usual one."
                };
                let said = detail.trim();
                if said.is_empty() { format!("{host} did not accept the login.{hint}") } else { format!("{host} did not accept the login (it said: {said}).{hint}") }
            }
            MailError::Refused(w) => format!("The mail server said no: {}", w.trim()),
            MailError::Protocol(w) => format!("The mail server answered in a way Neko could not read ({w})."),
        }
    }
}

impl std::fmt::Display for MailError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.words())
    }
}

impl std::error::Error for MailError {}

impl Server {
    /// A server from what the person typed: `imap.example.com`, or with a port, `imap.example.com:993`. The port decides how it is
    /// secured: 993 and 465 are TLS from the start, 143 and 587 use STARTTLS, another port is TLS unless `allow_plain` (a debug
    /// daemon's fake server) says it is plain.
    pub fn parse(spec: &str, default_port: u16, allow_plain: bool) -> Result<Server, MailError> {
        let spec = spec.trim();
        let bad = || MailError::Bad("Type the mail server's address, such as imap.example.com.".to_owned());
        if spec.is_empty() || spec.contains(['/', ' ', '@', '\\', '\r', '\n', '\0']) {
            return Err(bad());
        }
        let (host, port) = match spec.rsplit_once(':') {
            Some((h, p)) => (h, p.parse::<u16>().map_err(|_| bad())?),
            None => (spec, default_port),
        };
        if host.is_empty() || port == 0 {
            return Err(bad());
        }
        let security = match port {
            993 | 465 => Security::Tls,
            143 | 587 => Security::StartTls,
            _ if allow_plain => Security::Plain,
            _ => Security::Tls,
        };
        Ok(Server { host: host.to_ascii_lowercase(), port, security, via: None })
    }

    fn target(&self) -> String {
        self.via.clone().unwrap_or_else(|| format!("{}:{}", self.host, self.port))
    }
}

/// A connection, plain or secured.
pub enum Stream {
    Plain(TcpStream),
    Tls(Box<native_tls::TlsStream<TcpStream>>),
}

impl Read for Stream {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Stream::Plain(s) => s.read(buf),
            Stream::Tls(s) => s.read(buf),
        }
    }
}

impl Write for Stream {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self {
            Stream::Plain(s) => s.write(buf),
            Stream::Tls(s) => s.write(buf),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Stream::Plain(s) => s.flush(),
            Stream::Tls(s) => s.flush(),
        }
    }
}

fn tcp(server: &Server) -> Result<TcpStream, MailError> {
    let unreachable = || MailError::Unreachable { host: server.host.clone() };
    let addrs = server.target().to_socket_addrs().map_err(|_| unreachable())?;
    let mut last = None;
    for a in addrs {
        match TcpStream::connect_timeout(&a, CONNECT_WITHIN) {
            Ok(s) => {
                let _ = s.set_read_timeout(Some(READ_WITHIN));
                let _ = s.set_write_timeout(Some(READ_WITHIN));
                let _ = s.set_nodelay(true);
                return Ok(s);
            }
            Err(e) => last = Some(e),
        }
    }
    let _ = last;
    Err(unreachable())
}

/// Makes the TLS session over an open connection, checking the server's certificate against its name.
pub fn upgrade(tcp: TcpStream, host: &str) -> Result<Stream, MailError> {
    let tls = || MailError::Tls { host: host.to_owned() };
    let connector = native_tls::TlsConnector::new().map_err(|_| tls())?;
    let s = connector.connect(host, tcp).map_err(|_| tls())?;
    Ok(Stream::Tls(Box::new(s)))
}

/// Opens a connection: secured from the start for `Tls`, plain for `StartTls` (the caller asks for `STARTTLS` and calls
/// [`upgrade`]) and for `Plain`.
pub fn open(server: &Server) -> Result<Stream, MailError> {
    let t = tcp(server)?;
    match server.security {
        Security::Tls => upgrade(t, &server.host),
        Security::StartTls | Security::Plain => Ok(Stream::Plain(t)),
    }
}

/// The plain TCP connection under a `Plain` or `StartTls` stream, to hand to [`upgrade`].
pub fn into_tcp(s: Stream) -> Option<TcpStream> {
    match s {
        Stream::Plain(t) => Some(t),
        Stream::Tls(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_port_decides_how_it_is_secured() {
        let s = Server::parse("IMAP.Example.com", 993, false).unwrap();
        assert_eq!((s.host.as_str(), s.port, s.security), ("imap.example.com", 993, Security::Tls));
        assert_eq!(Server::parse("smtp.example.com:587", 465, false).unwrap().security, Security::StartTls);
        assert_eq!(Server::parse("mail.example.com:2525", 465, false).unwrap().security, Security::Tls, "never plain unless a debug daemon says so");
        assert_eq!(Server::parse("127.0.0.1:1143", 993, true).unwrap().security, Security::Plain);
    }

    #[test]
    fn what_is_not_a_server_is_refused_in_words() {
        for bad in ["", "  ", "imap example.com", "https://imap.example.com", "asha@example.com", "host:notaport", ":993", "host:0"] {
            assert!(matches!(Server::parse(bad, 993, false), Err(MailError::Bad(_))), "{bad}");
        }
    }

    #[test]
    fn a_login_failure_says_what_to_look_at_and_never_the_password() {
        let w = MailError::Login { host: "imap.gmail.com".into(), detail: "Invalid credentials".into() }.words();
        assert!(w.contains("app password") && w.contains("Invalid credentials"));
        let w = MailError::Login { host: "mail.example.com".into(), detail: String::new() }.words();
        assert!(w.contains("did not accept the login"));
    }
}
