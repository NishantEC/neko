//! The approval card in plain words (ADR 0003): what a plugin can touch, do, spend and send, and the files its digest covers. Made
//! here, from the manifest alone, so the app, the daemon's "Needs you" item, the notification and the tests read exactly the same
//! words, and a later `neko plugin check` prints the same card. The golden tests in `tests/plugins.rs` pin the text for three
//! manifests.

use serde::{Deserialize, Serialize};

use super::{Manifest, Mode, SendMode};

/// One block of the card: a heading and its lines.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardSection {
    pub title: String,
    pub lines: Vec<String>,
}

/// One line before it is written out: a label and what it says. A line with no label is a sentence.
struct Line {
    label: &'static str,
    value: String,
}

fn say(label: &'static str, value: impl Into<String>) -> Line {
    Line { label, value: value.into() }
}

fn sentence(value: &str) -> Line {
    Line { label: "", value: value.to_owned() }
}

fn effect(mode: Mode) -> &'static str {
    match mode {
        Mode::On => "allowed",
        Mode::Ask => "asks you each time",
        Mode::Off => "not allowed",
    }
}

fn dollars(n: u32) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    format!("${out}")
}

fn list(items: &[String]) -> String {
    items.join(", ")
}

/// The headings, in the order the card has them.
pub const TOUCH: &str = "What it can touch";
pub const DO: &str = "What it can do";
pub const SPEND: &str = "What it can spend";
pub const SEND: &str = "What it can send";
pub const FILES: &str = "Its files";
pub const NOT_STATED: &str = "What it can do, spend and send";
pub const OWN_WORDS: &str = "In its own words";
pub const NOTE: &str = "What Neko cannot promise yet";

impl Manifest {
    fn secret_labels(&self) -> Vec<String> {
        let g = self.grants();
        g.secrets.iter().map(|k| self.settings.iter().find(|f| &f.key == k).map_or_else(|| k.clone(), |f| f.label.clone())).collect()
    }

    fn sections(&self) -> Vec<(&'static str, Vec<Line>)> {
        let v2 = self.is_v2();
        let g = self.grants();
        let mut out = Vec::new();

        // What it can touch.
        let mut touch = Vec::new();
        let net = if g.net.iter().any(|h| h == "*") {
            if v2 { "any address on the internet".to_owned() } else { "any address on the internet (it did not say which)".to_owned() }
        } else if g.net.is_empty() {
            "none".to_owned()
        } else {
            list(&g.net)
        };
        touch.push(say("Internet", net));
        let fs = if g.fs.iter().any(|f| f == "*") {
            if v2 { "any folder you can open".to_owned() } else { "any folder you can open (it did not say which)".to_owned() }
        } else if g.fs.is_empty() {
            "none".to_owned()
        } else {
            list(&g.fs)
        };
        touch.push(say("Folders", fs));
        if !g.exec.is_empty() {
            touch.push(say("Programs", list(&g.exec)));
        }
        if !g.secrets.is_empty() {
            touch.push(say("Secrets", format!("{} (kept in the Keychain)", list(&self.secret_labels()))));
        }
        for (on, label, what) in [(g.notify, "Mac notifications", "may show them"), (g.needs_you, "Needs you", "may add items"), (g.thread_say, "Threads", "may write messages into them"), (g.runs_start, "Runs", "may start them by itself")] {
            if on {
                touch.push(say(label, what));
            }
        }
        out.push((TOUCH, touch));

        // What it can do, spend and send.
        if v2 {
            let e = g.effects;
            out.push((DO, vec![say("Reading", effect(e.read)), say("Changing things", effect(e.write)), say("Drafting", effect(e.draft)), say("Deleting", effect(e.delete))]));
            let b = self.budget();
            let mut spend = vec![say("Spending money", effect(e.spend))];
            let mut asks = if b.usd_per_month > 0 { format!("up to {} a month", dollars(b.usd_per_month)) } else { "no money".to_owned() };
            if let Some(n) = b.calls_per_day {
                asks.push_str(&format!(", {n} calls a day"));
            }
            spend.push(say("Asks for", asks));
            if b.usd_per_month > 0 {
                spend.push(sentence("You set the real limit when you approve; Neko holds the lower one. Prices are the plugin's own estimates, so the provider's dashboard is the truth."));
            }
            out.push((SPEND, spend));
            let sending = match (e.send == SendMode::Outbox, g.send_tools.is_empty()) {
                (false, _) => "never".to_owned(),
                (true, true) => "only as drafts you answer yourself".to_owned(),
                (true, false) => format!("only as drafts you answer yourself ({})", g.send_tools.join(", ")),
            };
            out.push((SEND, vec![say("Sending", sending)]));
        } else {
            // One short block: a format 1 plugin said none of it, and three headings of "not stated" would only push the buttons away.
            out.push((NOT_STATED, vec![say("Not stated", "each of its tools asks before it runs, as any tool does, unless you chose Full access")]));
        }

        // Its files.
        let mut files = Vec::new();
        if self.files.is_empty() {
            files.push(sentence(if v2 {
                "None listed. Neko sees a change to this manifest, not to the program it runs."
            } else {
                "Neko sees a change to this manifest, not to the files its program runs."
            }));
        } else {
            for f in &self.files {
                let short: String = f.sha256.chars().take(8).collect();
                files.push(Line { label: "", value: if short.is_empty() { f.path.clone() } else { format!("{}  {short}", f.path) } });
            }
            files.push(sentence("Neko looks at these again before every run. If one changes, the plugin stops until you approve it again."));
        }
        if v2 {
            out.push((FILES, files));
        }

        if let Some(l) = &self.limitations {
            out.push((OWN_WORDS, vec![sentence(l)]));
        }
        out.push((
            NOTE,
            vec![sentence(if v2 {
                "An MCP server runs as you, started by Claude Code, and Neko cannot fence it yet. The lists above are what the plugin says it uses, not a limit Neko enforces yet; its tools ask like any other tool."
            } else {
                "This plugin is in the older format and did not say what it touches, so Neko shows the most it could mean. An MCP server runs as you and Neko cannot fence it yet. Neko sees a change to this manifest, not to the files its program runs."
            })],
        ));
        out
    }

    /// The label and value of every line that says what the plugin may touch, do, spend or send, in card order. What the card shows
    /// and what a change is compared on.
    pub fn permission_pairs(&self) -> Vec<(String, String)> {
        self.sections().into_iter().filter(|(t, _)| matches!(*t, TOUCH | DO | SPEND | SEND | NOT_STATED)).flat_map(|(_, lines)| lines).filter(|l| !l.label.is_empty()).map(|l| (l.label.to_owned(), l.value)).collect()
    }

    /// The card, section by section.
    pub fn card(&self) -> Vec<CardSection> {
        self.sections()
            .into_iter()
            .map(|(title, lines)| CardSection { title: title.to_owned(), lines: lines.into_iter().map(|l| if l.label.is_empty() { l.value } else { format!("{}: {}", l.label, l.value) }).collect() })
            .collect()
    }

    /// The whole card as plain text: what runs, then each section. What the golden tests pin.
    pub fn card_text(&self, dir: Option<&str>) -> String {
        let mut out = format!("{} {} ({})\n{}: {}\n", self.name, self.version, if self.is_v2() { "format 2" } else { "format 1" }, if self.mcp.is_remote() { "Connects to" } else { "Runs" }, self.command_line(dir));
        if let Some(d) = &self.description {
            out.push_str(&format!("{d}\n"));
        }
        for s in self.card() {
            out.push_str(&format!("\n{}\n", s.title));
            for l in s.lines {
                out.push_str(&format!("  {l}\n"));
            }
        }
        out
    }
}
