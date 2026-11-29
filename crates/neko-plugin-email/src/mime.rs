//! Reading a message (its headers, its text, a list of its attachments) and writing one. Small on purpose: UTF-8 and the Latin
//! charsets are read properly, any other charset is read as well as UTF-8 allows, and a message is never rendered, only turned into text.

use crate::net::MailError;

// ---- base64 and quoted-printable ---------------------------------------------------------------------------------------------------

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn b64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (u32::from(c[0]) << 16) | (u32::from(*c.get(1).unwrap_or(&0)) << 8) | u32::from(*c.get(2).unwrap_or(&0));
        out.push(B64[(n >> 18) as usize & 63] as char);
        out.push(B64[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 { B64[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if c.len() > 2 { B64[n as usize & 63] as char } else { '=' });
    }
    out
}

/// Decodes base64, skipping whitespace and anything that is not in the alphabet.
pub fn b64_decode(s: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0u32);
    for &b in s {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            _ => continue,
        };
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    out
}

fn hex(b: u8) -> Option<u8> {
    (b as char).to_digit(16).map(|d| d as u8)
}

/// Quoted-printable. In a header (`word`), `_` is a space.
pub fn qp_decode(s: &[u8], word: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        match s[i] {
            b'=' if i + 2 < s.len() && hex(s[i + 1]).is_some() && hex(s[i + 2]).is_some() => {
                out.push(hex(s[i + 1]).unwrap_or(0) * 16 + hex(s[i + 2]).unwrap_or(0));
                i += 3;
            }
            b'=' if s[i + 1..].starts_with(b"\r\n") => i += 3,
            b'=' if s[i + 1..].starts_with(b"\n") => i += 2,
            b'_' if word => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    out
}

fn charset_text(charset: &str, bytes: &[u8]) -> String {
    match charset.trim().trim_matches('"').to_ascii_lowercase().as_str() {
        "iso-8859-1" | "latin1" | "iso8859-1" | "windows-1252" | "cp1252" => bytes.iter().map(|&b| b as char).collect(),
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}

/// RFC 2047 words (`=?utf-8?B?...?=`) in a header, decoded.
pub fn decode_words(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    let mut last_was_word = false;
    while let Some(start) = rest.find("=?") {
        let (before, tail) = rest.split_at(start);
        let parsed = (|| {
            let body = &tail[2..];
            let (charset, r) = body.split_once('?')?;
            let (enc, r) = r.split_once('?')?;
            let end = r.find("?=")?;
            let data = &r[..end];
            let bytes = match enc {
                "B" | "b" => b64_decode(data.as_bytes()),
                "Q" | "q" => qp_decode(data.as_bytes(), true),
                _ => return None,
            };
            Some((charset_text(charset.split('*').next().unwrap_or(charset), &bytes), 2 + charset.len() + 1 + enc.len() + 1 + end + 2))
        })();
        match parsed {
            Some((text, used)) => {
                // White space between two encoded words is not part of the text.
                if !(last_was_word && before.trim().is_empty()) {
                    out.push_str(before);
                }
                out.push_str(&text);
                rest = &tail[used..];
                last_was_word = true;
            }
            None => {
                out.push_str(before);
                out.push_str("=?");
                rest = &tail[2..];
                last_was_word = false;
            }
        }
    }
    out.push_str(rest);
    out
}

// ---- Reading ---------------------------------------------------------------------------------------------------------------------

/// An attachment: named and described, never downloaded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attachment {
    pub name: String,
    pub mime: String,
    pub bytes: usize,
}

/// A message, read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Parsed {
    /// Lower-cased name and the value with its folding undone and its encoded words decoded.
    pub headers: Vec<(String, String)>,
    pub text: String,
    pub attachments: Vec<Attachment>,
}

impl Parsed {
    pub fn header(&self, name: &str) -> &str {
        self.headers.iter().find(|(k, _)| k == name).map_or("", |(_, v)| v.as_str())
    }
}

/// Splits a message into its header block and its body, at the first empty line.
pub fn split(raw: &[u8]) -> (String, &[u8]) {
    let mut i = 0;
    while i < raw.len() {
        if raw[i..].starts_with(b"\r\n\r\n") {
            return (String::from_utf8_lossy(&raw[..i]).into_owned(), &raw[i + 4..]);
        }
        if raw[i..].starts_with(b"\n\n") {
            return (String::from_utf8_lossy(&raw[..i]).into_owned(), &raw[i + 2..]);
        }
        i += 1;
    }
    (String::from_utf8_lossy(raw).into_owned(), &[])
}

/// Header lines with folded continuations joined; names lower-cased, values as sent (not decoded).
pub fn headers_of(block: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for line in block.lines() {
        if line.starts_with([' ', '\t']) {
            if let Some((_, v)) = out.last_mut() {
                v.push(' ');
                v.push_str(line.trim());
            }
        } else if let Some((k, v)) = line.split_once(':') {
            out.push((k.trim().to_ascii_lowercase(), v.trim().to_owned()));
        }
    }
    out
}

fn raw_header<'a>(h: &'a [(String, String)], name: &str) -> &'a str {
    h.iter().find(|(k, _)| k == name).map_or("", |(_, v)| v.as_str())
}

/// A parameter of a structured header: `boundary` in `multipart/mixed; boundary="x"`.
pub fn param(value: &str, name: &str) -> Option<String> {
    for part in value.split(';').skip(1) {
        if let Some((k, v)) = part.split_once('=')
            && k.trim().eq_ignore_ascii_case(name)
        {
            return Some(v.trim().trim_matches('"').to_owned());
        }
    }
    None
}

fn decode_body(h: &[(String, String)], body: &[u8]) -> Vec<u8> {
    match raw_header(h, "content-transfer-encoding").trim().to_ascii_lowercase().as_str() {
        "base64" => b64_decode(body),
        "quoted-printable" => qp_decode(body, false),
        _ => body.to_vec(),
    }
}

fn parts_of<'a>(body: &'a [u8], boundary: &str) -> Vec<&'a [u8]> {
    let text = body;
    let marker = format!("--{boundary}");
    let m = marker.as_bytes();
    let mut starts = Vec::new();
    let mut i = 0;
    while i + m.len() <= text.len() {
        if (i == 0 || text[i - 1] == b'\n') && text[i..].starts_with(m) {
            starts.push(i);
            i += m.len();
        } else {
            i += 1;
        }
    }
    let mut parts = Vec::new();
    for w in starts.windows(2) {
        let after_marker = w[0] + m.len();
        // Skip the rest of the marker line.
        let line_end = text[after_marker..].iter().position(|&b| b == b'\n').map_or(text.len(), |p| after_marker + p + 1);
        if line_end <= w[1] {
            parts.push(&text[line_end..w[1]]);
        }
    }
    if let Some(&last) = starts.last() {
        let after = last + m.len();
        if !text[after..].starts_with(b"--") {
            let line_end = text[after..].iter().position(|&b| b == b'\n').map_or(text.len(), |p| after + p + 1);
            parts.push(&text[line_end.min(text.len())..]);
        }
    }
    parts
}

fn walk(raw: &[u8], depth: usize, plain: &mut Vec<String>, html: &mut Vec<String>, atts: &mut Vec<Attachment>) {
    let (block, body) = split(raw);
    let h = headers_of(&block);
    let ctype = raw_header(&h, "content-type");
    let mime = ctype.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    let mime = if mime.is_empty() { "text/plain".to_owned() } else { mime };
    if mime.starts_with("multipart/") && depth < 8 {
        if let Some(b) = param(ctype, "boundary") {
            for part in parts_of(body, &b) {
                walk(part, depth + 1, plain, html, atts);
            }
            return;
        }
    }
    let disposition = raw_header(&h, "content-disposition");
    let name = param(disposition, "filename").or_else(|| param(ctype, "name")).map(|n| decode_words(&n));
    let is_attachment = disposition.trim().to_ascii_lowercase().starts_with("attachment") || (name.is_some() && !mime.starts_with("text/")) || (!mime.starts_with("text/") && !mime.starts_with("multipart/"));
    let decoded = decode_body(&h, body);
    if is_attachment {
        atts.push(Attachment { name: name.unwrap_or_else(|| "(no name)".to_owned()), mime, bytes: decoded.len() });
        return;
    }
    let text = charset_text(&param(ctype, "charset").unwrap_or_else(|| "utf-8".into()), &decoded);
    if mime == "text/html" {
        html.push(text);
    } else if mime.starts_with("text/") {
        plain.push(text);
    }
}

/// Reads a whole message.
pub fn parse(raw: &[u8]) -> Parsed {
    let (block, _) = split(raw);
    let headers: Vec<(String, String)> = headers_of(&block).into_iter().map(|(k, v)| (k, decode_words(&v))).collect();
    let (mut plain, mut html, mut attachments) = (Vec::new(), Vec::new(), Vec::new());
    walk(raw, 0, &mut plain, &mut html, &mut attachments);
    let text = if !plain.is_empty() {
        plain.join("\n").replace("\r\n", "\n")
    } else {
        html_to_text(&html.join("\n"))
    };
    Parsed { headers, text: text.trim().to_owned(), attachments }
}

/// Reads only a header block (what a search result needs).
pub fn parse_headers(raw: &[u8]) -> Vec<(String, String)> {
    let (block, _) = split(raw);
    headers_of(&block).into_iter().map(|(k, v)| (k, decode_words(&v))).collect()
}

/// A page's text, roughly: tags gone, line breaks where blocks end, the common entities decoded.
pub fn html_to_text(html: &str) -> String {
    let mut s = html.to_owned();
    for tag in ["script", "style", "head"] {
        let lower = s.to_ascii_lowercase();
        if let (Some(a), Some(b)) = (lower.find(&format!("<{tag}")), lower.find(&format!("</{tag}>"))) {
            if a < b {
                s.replace_range(a..b + tag.len() + 3, "");
            }
        }
    }
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    let mut tag = String::new();
    for c in s.chars() {
        match (in_tag, c) {
            (false, '<') => {
                in_tag = true;
                tag.clear();
            }
            (true, '>') => {
                in_tag = false;
                let t = tag.trim_start_matches('/').split_whitespace().next().unwrap_or("").to_ascii_lowercase();
                if matches!(t.as_str(), "br" | "p" | "div" | "tr" | "li" | "h1" | "h2" | "h3" | "table") {
                    out.push('\n');
                }
            }
            (true, c) => tag.push(c),
            (false, c) => out.push(c),
        }
    }
    let out = out.replace("&nbsp;", " ").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'").replace("&amp;", "&");
    let mut lines: Vec<&str> = Vec::new();
    for l in out.lines().map(str::trim) {
        if !(l.is_empty() && lines.last().is_some_and(|p| p.is_empty())) {
            lines.push(l);
        }
    }
    lines.join("\n").trim().to_owned()
}

// ---- Writing ---------------------------------------------------------------------------------------------------------------------

/// One address of a list: the bare address for the envelope, and the form the header carries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Addr {
    pub addr: String,
    pub header: String,
}

fn valid_addr(a: &str) -> bool {
    let Some((local, domain)) = a.split_once('@') else { return false };
    !local.is_empty() && !domain.is_empty() && !domain.contains('@') && a.len() <= 254 && a.chars().all(|c| c.is_ascii() && !c.is_ascii_control() && !c.is_whitespace() && !"<>\"(),;:\\[]".contains(c))
}

fn display_name(name: &str) -> String {
    let name = name.trim().trim_matches('"').trim();
    if name.is_empty() {
        return String::new();
    }
    if !name.is_ascii() {
        return format!("=?UTF-8?B?{}?=", b64_encode(name.as_bytes()));
    }
    if name.chars().any(|c| "()<>[]:;@\\,.\"".contains(c)) {
        return format!("\"{}\"", name.replace('\\', "\\\\").replace('"', "\\\""));
    }
    name.to_owned()
}

/// A list of addresses as people write them (`Asha <asha@example.com>, lee@example.com`), checked: a line break, a control character
/// or anything that is not an address is refused, so what is typed can never add a header.
pub fn addresses(list: &str) -> Result<Vec<Addr>, MailError> {
    if list.contains(['\r', '\n', '\0']) {
        return Err(MailError::Bad("An address cannot hold a line break.".into()));
    }
    let mut parts = Vec::new();
    let (mut cur, mut quoted, mut angle) = (String::new(), false, false);
    for c in list.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                cur.push(c);
            }
            '<' if !quoted => {
                angle = true;
                cur.push(c);
            }
            '>' if !quoted => {
                angle = false;
                cur.push(c);
            }
            ',' | ';' if !quoted && !angle => parts.push(std::mem::take(&mut cur)),
            c => cur.push(c),
        }
    }
    parts.push(cur);
    let mut out = Vec::new();
    for p in parts.iter().map(|p| p.trim()).filter(|p| !p.is_empty()) {
        let (name, addr) = match (p.rfind('<'), p.rfind('>')) {
            (Some(a), Some(b)) if a < b => (&p[..a], p[a + 1..b].trim()),
            _ => ("", p),
        };
        if !valid_addr(addr) {
            return Err(MailError::Bad(format!("\u{201c}{}\u{201d} is not an email address.", p.chars().take(60).collect::<String>())));
        }
        let name = display_name(name);
        let header = if name.is_empty() { addr.to_owned() } else { format!("{name} <{addr}>") };
        out.push(Addr { addr: addr.to_owned(), header });
    }
    Ok(out)
}

/// What goes into a message.
pub struct Outgoing<'a> {
    /// The sender's address.
    pub from: &'a str,
    pub to: &'a [Addr],
    pub cc: &'a [Addr],
    pub subject: &'a str,
    pub text: &'a str,
    pub in_reply_to: Option<&'a str>,
    pub references: Option<&'a str>,
    pub message_id: &'a str,
    /// Seconds since 1970, UTC.
    pub date_secs: i64,
}

fn header_value_ok(v: &str) -> bool {
    !v.contains(['\r', '\n', '\0'])
}

fn encode_subject(s: &str) -> String {
    if s.is_ascii() {
        return s.to_owned();
    }
    // Encoded words of at most 45 bytes of text each, cut on a character boundary.
    let mut words = Vec::new();
    let mut cur = String::new();
    for c in s.chars() {
        if cur.len() + c.len_utf8() > 45 {
            words.push(std::mem::take(&mut cur));
        }
        cur.push(c);
    }
    if !cur.is_empty() {
        words.push(cur);
    }
    words.iter().map(|w| format!("=?UTF-8?B?{}?=", b64_encode(w.as_bytes()))).collect::<Vec<_>>().join("\r\n ")
}

/// `Mon, 30 Nov 2026 10:00:00 +0000`.
pub fn rfc2822(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    const DAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    format!("{}, {d} {} {y} {:02}:{:02}:{:02} +0000", DAYS[days.rem_euclid(7) as usize], MONTHS[(m - 1) as usize], rem / 3600, rem % 3600 / 60, rem % 60)
}

/// The message as it goes over SMTP: CRLF line ends, the words as 7-bit text when they are plain and as base64 when they are not.
pub fn compose(m: &Outgoing<'_>) -> Result<Vec<u8>, MailError> {
    let bad = |what: &str| MailError::Bad(format!("The {what} cannot hold a line break."));
    if !header_value_ok(m.subject) {
        return Err(bad("subject"));
    }
    for v in [m.in_reply_to, m.references].into_iter().flatten() {
        if !header_value_ok(v) {
            return Err(bad("reply reference"));
        }
    }
    if m.to.is_empty() {
        return Err(MailError::Bad("Say who it goes to.".into()));
    }
    let list = |a: &[Addr]| a.iter().map(|x| x.header.clone()).collect::<Vec<_>>().join(", ");
    let mut h = String::new();
    h.push_str(&format!("From: {}\r\n", m.from));
    h.push_str(&format!("To: {}\r\n", list(m.to)));
    if !m.cc.is_empty() {
        h.push_str(&format!("Cc: {}\r\n", list(m.cc)));
    }
    h.push_str(&format!("Subject: {}\r\n", encode_subject(m.subject)));
    h.push_str(&format!("Date: {}\r\nMessage-ID: {}\r\n", rfc2822(m.date_secs), m.message_id));
    if let Some(r) = m.in_reply_to.filter(|r| !r.is_empty()) {
        h.push_str(&format!("In-Reply-To: {r}\r\n"));
    }
    if let Some(r) = m.references.filter(|r| !r.is_empty()) {
        h.push_str(&format!("References: {r}\r\n"));
    }
    h.push_str("MIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\n");
    let body = m.text.replace("\r\n", "\n").replace('\r', "\n");
    let crlf = body.replace('\n', "\r\n");
    let plain = body.is_ascii() && body.lines().all(|l| l.len() <= 900) && !body.contains('\0');
    let mut out = h.into_bytes();
    if plain {
        out.extend_from_slice(b"Content-Transfer-Encoding: 7bit\r\n\r\n");
        out.extend_from_slice(crlf.as_bytes());
    } else {
        out.extend_from_slice(b"Content-Transfer-Encoding: base64\r\n\r\n");
        let enc = b64_encode(crlf.as_bytes());
        for chunk in enc.as_bytes().chunks(76) {
            out.extend_from_slice(chunk);
            out.extend_from_slice(b"\r\n");
        }
    }
    if !out.ends_with(b"\r\n") {
        out.extend_from_slice(b"\r\n");
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_and_quoted_printable_round_trip() {
        for s in ["", "a", "ab", "abc", "caf\u{e9} \u{2615}"] {
            assert_eq!(b64_decode(b64_encode(s.as_bytes()).as_bytes()), s.as_bytes());
        }
        assert_eq!(qp_decode(b"caf=C3=A9 =\r\nmore", false), "caf\u{e9} more".as_bytes());
        assert_eq!(qp_decode(b"a_b", true), b"a b");
    }

    #[test]
    fn encoded_words_are_decoded() {
        assert_eq!(decode_words("=?UTF-8?B?Y2Fmw6k=?="), "caf\u{e9}");
        assert_eq!(decode_words("=?utf-8?Q?Lunch_=E2=98=95?= on Friday"), "Lunch \u{2615} on Friday");
        assert_eq!(decode_words("=?UTF-8?B?YQ==?= =?UTF-8?B?Yg==?="), "ab", "white space between two words is not text");
        assert_eq!(decode_words("plain =? not a word"), "plain =? not a word");
    }

    #[test]
    fn a_multipart_message_gives_its_text_and_names_its_attachments() {
        let raw = b"From: Asha <asha@example.com>\r\nSubject: =?UTF-8?Q?Caf=C3=A9?=\r\nContent-Type: multipart/mixed; boundary=\"XX\"\r\n\r\npreamble\r\n--XX\r\nContent-Type: multipart/alternative; boundary=YY\r\n\r\n--YY\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\nSee you at the caf=C3=A9.\r\n--YY\r\nContent-Type: text/html\r\n\r\n<p>See you</p>\r\n--YY--\r\n--XX\r\nContent-Type: application/pdf; name=\"invoice.pdf\"\r\nContent-Disposition: attachment; filename=\"invoice.pdf\"\r\nContent-Transfer-Encoding: base64\r\n\r\nSGVsbG8gUERG\r\n--XX--\r\n";
        let p = parse(raw);
        assert_eq!(p.header("subject"), "Caf\u{e9}");
        assert_eq!(p.text, "See you at the caf\u{e9}.");
        assert_eq!(p.attachments, vec![Attachment { name: "invoice.pdf".into(), mime: "application/pdf".into(), bytes: 9 }]);
    }

    #[test]
    fn html_only_mail_becomes_text() {
        let p = parse(b"Content-Type: text/html\r\n\r\n<html><head><style>p{}</style></head><body><p>Hello &amp; welcome</p><br>Bye</body></html>");
        assert_eq!(p.text, "Hello & welcome\n\nBye");
    }

    #[test]
    fn addresses_are_checked_and_cannot_add_a_header() {
        let a = addresses("Asha <asha@example.com>, lee@example.com; \"Doe, Jo\" <jo@example.com>").unwrap();
        assert_eq!(a.iter().map(|x| x.addr.as_str()).collect::<Vec<_>>(), ["asha@example.com", "lee@example.com", "jo@example.com"]);
        assert_eq!(a[2].header, "\"Doe, Jo\" <jo@example.com>");
        assert!(addresses("asha@example.com\r\nBcc: spy@example.com").is_err());
        assert!(addresses("not an address").is_err());
        assert!(addresses("asha@lee@example.com").is_err());
        assert!(addresses("").unwrap().is_empty());
    }

    #[test]
    fn a_message_is_composed_with_crlf_and_the_right_encoding() {
        let to = addresses("asha@example.com").unwrap();
        let cc = addresses("lee@example.com").unwrap();
        let m = Outgoing { from: "me@example.com", to: &to, cc: &cc, subject: "Lunch", text: "Hi\nBye", in_reply_to: Some("<a@x>"), references: None, message_id: "<id@example.com>", date_secs: 0 };
        let raw = String::from_utf8(compose(&m).unwrap()).unwrap();
        assert!(raw.contains("To: asha@example.com\r\nCc: lee@example.com\r\nSubject: Lunch\r\nDate: Thu, 1 Jan 1970 00:00:00 +0000\r\n"), "{raw}");
        assert!(raw.contains("In-Reply-To: <a@x>\r\n") && raw.ends_with("\r\n\r\nHi\r\nBye\r\n"), "{raw}");
        let m = Outgoing { subject: "Caf\u{e9} \u{2615}", text: "Caf\u{e9}", ..m };
        let p = parse(&compose(&m).unwrap());
        assert_eq!((p.header("subject"), p.text.as_str()), ("Caf\u{e9} \u{2615}", "Caf\u{e9}"));
        assert!(compose(&Outgoing { subject: "a\r\nBcc: x@example.com", ..m }).is_err());
    }

    #[test]
    fn the_date_is_right() {
        assert_eq!(rfc2822(1_795_000_000), "Wed, 18 Nov 2026 11:06:40 +0000");
        assert_eq!(rfc2822(951_782_400), "Tue, 29 Feb 2000 00:00:00 +0000");
    }
}
