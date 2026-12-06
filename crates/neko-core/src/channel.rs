//! What a chat channel keeps and says (docs/knowledge/channels.md). Nothing here touches a network or a clock of its own: the daemon's
//! `channels` module hands in the time and does the sending.
//!
//! - **The store**: one row for the channel (its bot, the one paired chat, how far its updates were read) and one row for each
//!   message sent about a Needs you item, so a button press or a reply finds its item and an answer in the app can close the message.
//! - **The words**: [`card`] makes the message for a Needs you item, with its buttons or the plain line "Open Neko to answer this."
//!   when the item is not for a chat to answer; [`press`] and [`reply`] turn what the person did in the chat into the same request the
//!   app sends; [`briefing_text`] is the morning Briefing as one message.
//! - **The pairing code** ([`Pairing`]): one code, ten minutes, five wrong tries.
//!
//! What may be answered from a chat, in this slice: a permission request that is not destructive (Allow once, Deny), a plan (Approve,
//! Keep planning), one question with options, a run's question, and a reply to a thread. Everything else, a destructive request, a
//! plugin's approval, a failure, an Outbox draft, says "Open Neko to answer this." and has no button.

use std::collections::HashSet;

use neko_protocol::status::need_leader;
use neko_protocol::{Briefing, Decision, Need, NeedsItem, PermissionId, PersonAsk, QuestionAnswer, RunId, TaskId};
use rusqlite::{OptionalExtension, params};

use crate::store::{Store, StoreError};

/// The words under a message that is not for a chat to answer.
pub const OPEN_NEKO: &str = "Open Neko to answer this.";

/// How long a pairing code lasts, and how many wrong tries end it.
pub const CODE_TTL_MS: i64 = 10 * 60_000;
pub const CODE_TRIES: u8 = 5;

/// The most cards one pass sends: the rest are said in one line, so a chat paired with a long list is not flooded.
pub const MAX_CARDS: usize = 5;

/// A channel's row.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Row {
    pub bot: Option<String>,
    pub owner_id: Option<i64>,
    pub owner_label: Option<String>,
    pub paired_ms: Option<i64>,
    pub offset: i64,
    pub morning_ms: i64,
}

/// A message sent to the chat about one Needs you item (or the Briefing).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sent {
    pub id: i64,
    pub message_id: i64,
    pub need_id: String,
    pub task: String,
    pub run: String,
    /// `permission`, `plan`, `ask`, `question`, `notice` or `briefing`.
    pub kind: String,
    /// What the message said, kept while it is open so it can be edited when it closes. Empty once closed.
    pub text: String,
    pub sent_ms: i64,
    pub closed: bool,
}

impl Store {
    /// The channel's row (all empty when it was never used).
    pub fn channel_row(&self, name: &str) -> Result<Row, StoreError> {
        let row = self
            .conn
            .query_row("SELECT bot, owner_id, owner_label, paired_ms, update_offset, morning_ms FROM channels WHERE name = ?1", [name], |r| {
                Ok(Row { bot: r.get(0)?, owner_id: r.get(1)?, owner_label: r.get(2)?, paired_ms: r.get(3)?, offset: r.get(4)?, morning_ms: r.get(5)? })
            })
            .optional()?;
        Ok(row.unwrap_or_default())
    }

    fn channel_touch(&self, name: &str) -> Result<(), StoreError> {
        self.conn.execute("INSERT OR IGNORE INTO channels (name) VALUES (?1)", [name])?;
        Ok(())
    }

    pub fn set_channel_bot(&self, name: &str, bot: Option<&str>) -> Result<(), StoreError> {
        self.channel_touch(name)?;
        self.conn.execute("UPDATE channels SET bot = ?2 WHERE name = ?1", params![name, bot])?;
        Ok(())
    }

    /// The one chat that counts: its id, the first name Telegram gave, and when it was paired. The morning cursor starts there, so a
    /// briefing from before the pairing is not sent.
    pub fn set_channel_owner(&self, name: &str, owner_id: i64, label: &str, now_ms: i64) -> Result<(), StoreError> {
        self.channel_touch(name)?;
        self.conn.execute("UPDATE channels SET owner_id = ?2, owner_label = ?3, paired_ms = ?4, morning_ms = ?4 WHERE name = ?1", params![name, owner_id, label, now_ms])?;
        Ok(())
    }

    /// Forgets the paired chat and every message sent to it. The bot stays.
    pub fn clear_channel_owner(&self, name: &str) -> Result<(), StoreError> {
        self.conn.execute("UPDATE channels SET owner_id = NULL, owner_label = NULL, paired_ms = NULL, morning_ms = 0 WHERE name = ?1", [name])?;
        self.conn.execute("DELETE FROM channel_messages WHERE channel = ?1", [name])?;
        Ok(())
    }

    pub fn set_channel_offset(&self, name: &str, offset: i64) -> Result<(), StoreError> {
        self.channel_touch(name)?;
        self.conn.execute("UPDATE channels SET update_offset = ?2 WHERE name = ?1", params![name, offset])?;
        Ok(())
    }

    pub fn set_channel_morning(&self, name: &str, at_ms: i64) -> Result<(), StoreError> {
        self.conn.execute("UPDATE channels SET morning_ms = ?2 WHERE name = ?1", params![name, at_ms])?;
        Ok(())
    }

    /// Removes the channel from the store altogether: its row and its messages.
    pub fn forget_channel(&self, name: &str) -> Result<(), StoreError> {
        self.conn.execute("DELETE FROM channel_messages WHERE channel = ?1", [name])?;
        self.conn.execute("DELETE FROM channels WHERE name = ?1", [name])?;
        Ok(())
    }

    /// Notes a message sent. `message_id` is 0 for an item that was passed over (too many at once): it is never sent, and never again
    /// looked at.
    #[allow(clippy::too_many_arguments)]
    pub fn add_channel_message(&self, name: &str, message_id: i64, need_id: &str, task: &str, run: &str, kind: &str, text: &str, now_ms: i64) -> Result<(), StoreError> {
        let closed = i64::from(message_id == 0);
        self.conn.execute(
            "INSERT INTO channel_messages (channel, message_id, need_id, task, run, kind, text, sent_ms, closed) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![name, message_id, need_id, task, run, kind, if closed == 1 { "" } else { text }, now_ms, closed],
        )?;
        // A month on, a closed message is not looked for any more.
        self.conn.execute("DELETE FROM channel_messages WHERE channel = ?1 AND closed = 1 AND sent_ms < ?2", params![name, now_ms - 30 * 24 * 3_600_000])?;
        Ok(())
    }

    fn sent_of(r: &rusqlite::Row<'_>) -> rusqlite::Result<Sent> {
        Ok(Sent { id: r.get(0)?, message_id: r.get(1)?, need_id: r.get(2)?, task: r.get(3)?, run: r.get(4)?, kind: r.get(5)?, text: r.get(6)?, sent_ms: r.get(7)?, closed: r.get::<_, i64>(8)? != 0 })
    }

    /// The message the chat's `message_id` is (a button's message, or the one a reply answers).
    pub fn channel_message(&self, name: &str, message_id: i64) -> Result<Option<Sent>, StoreError> {
        Ok(self
            .conn
            .query_row("SELECT id, message_id, need_id, task, run, kind, text, sent_ms, closed FROM channel_messages WHERE channel = ?1 AND message_id = ?2 ORDER BY id DESC LIMIT 1", params![name, message_id], Self::sent_of)
            .optional()?)
    }

    /// Messages whose item still waited when they were last looked at, oldest first.
    pub fn open_channel_messages(&self, name: &str) -> Result<Vec<Sent>, StoreError> {
        let mut st = self.conn.prepare("SELECT id, message_id, need_id, task, run, kind, text, sent_ms, closed FROM channel_messages WHERE channel = ?1 AND closed = 0 ORDER BY id")?;
        let rows = st.query_map([name], Self::sent_of)?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// The items already sent about (open or closed): none is sent twice.
    pub fn sent_need_ids(&self, name: &str) -> Result<HashSet<String>, StoreError> {
        let mut st = self.conn.prepare("SELECT need_id FROM channel_messages WHERE channel = ?1")?;
        let rows = st.query_map([name], |r| r.get::<_, String>(0))?.collect::<Result<HashSet<_>, _>>()?;
        Ok(rows)
    }

    /// Closes a message: it is not open any more, and its words are not kept.
    pub fn close_channel_message(&self, id: i64) -> Result<(), StoreError> {
        self.conn.execute("UPDATE channel_messages SET closed = 1, text = '' WHERE id = ?1", [id])?;
        Ok(())
    }
}

// ---- The words ---------------------------------------------------------------------------------------------------------------------

/// One button under a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Button {
    pub label: String,
    /// What comes back when it is pressed: at most a few bytes, resolved against the message's item ([`press`]).
    pub data: String,
}

/// A message about one item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub kind: &'static str,
    pub text: String,
    /// One row of buttons each.
    pub rows: Vec<Vec<Button>>,
}

fn button(label: &str, data: &str) -> Button {
    Button { label: label.to_owned(), data: data.to_owned() }
}

/// `text` cut at a word to at most `max` characters, with an ellipsis.
pub fn cut(text: &str, max: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let head: String = text.chars().take(max.saturating_sub(1)).collect();
    let head = head.rsplit_once(char::is_whitespace).map_or(head.as_str(), |(h, _)| h);
    format!("{}…", head.trim_end())
}

fn head(item: &NeedsItem) -> String {
    let mut s = if item.title.is_empty() { "Neko".to_owned() } else { item.title.clone() };
    if !item.cat_name.is_empty() {
        s.push_str(" · ");
        s.push_str(&item.cat_name);
    }
    s
}

/// The message for one item: what waits, and what can be answered from a chat.
pub fn card(item: &NeedsItem) -> Card {
    let lead = format!("{}\n{}", head(item), need_leader(item));
    match &item.need {
        // An Outbox draft (a step that sends, posts or pays): only the person's own press on Send in the window lets it go. The chat
        // is told it waits, never what it would send, and has no button.
        Need::Permission { permission: p } if p.draft.is_some() => Card { kind: "notice", text: format!("{lead}\n\n{OPEN_NEKO}"), rows: vec![] },
        Need::Permission { permission: p } => match &p.person {
            Some(PersonAsk::Plan { plan }) => Card {
                kind: "plan",
                text: format!("{lead}\n\n{}\n\nReply to this message to send it back with a note.", cut(plan, 2800)),
                rows: vec![vec![button("Approve", "p"), button("Keep planning", "k")]],
            },
            Some(PersonAsk::Questions { questions }) => match questions.as_slice() {
                [q] if !q.multi && !q.options.is_empty() && q.options.len() <= 8 => Card {
                    kind: "ask",
                    text: format!("{lead}\n\n{}\n\nPick one, or reply to this message with your own answer.", cut(&q.question, 1200)),
                    rows: q.options.iter().enumerate().map(|(i, o)| vec![button(&cut(&o.label, 60), &format!("o{i}"))]).collect(),
                },
                _ => Card { kind: "notice", text: format!("{lead}\n\n{OPEN_NEKO}"), rows: vec![] },
            },
            None if p.destructive => Card { kind: "notice", text: format!("{lead}\n{}\n\nThis one deletes or overwrites. {OPEN_NEKO}", cut(&p.detail, 300)), rows: vec![] },
            None => {
                let detail = if p.detail.is_empty() || lead.contains(p.detail.as_str()) { String::new() } else { format!("\n{}", cut(&p.detail, 300)) };
                Card { kind: "permission", text: format!("{lead}{detail}"), rows: vec![vec![button("Allow once", "a"), button("Deny", "d")]] }
            }
        },
        Need::Question { question, options, .. } => {
            let rows: Vec<Vec<Button>> = options.iter().take(8).enumerate().map(|(i, o)| vec![button(&cut(o, 60), &format!("o{i}"))]).collect();
            let how = if rows.is_empty() { "Reply to this message to answer." } else { "Pick one, or reply to this message with your own answer." };
            Card { kind: "question", text: format!("{lead}\n\n{}\n\n{how}", cut(question, 1200)), rows }
        }
        Need::Failure { text, next, .. } => {
            let next = next.as_deref().filter(|n| !n.is_empty()).map(|n| format!("\n{}", cut(n, 300))).unwrap_or_default();
            Card { kind: "notice", text: format!("{lead}\n{}{next}\n\n{OPEN_NEKO}", cut(text, 600)), rows: vec![] }
        }
        // A plugin's approval, a cat's proposal, kittens to start, a conflict, the account, an Outbox draft: never from a chat.
        _ => Card { kind: "notice", text: format!("{lead}\n\n{OPEN_NEKO}"), rows: vec![] },
    }
}

/// What the person did in the chat, as the request the app would have sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// `answer_permission`.
    Permission { permission: PermissionId, decision: Decision, answers: Vec<QuestionAnswer>, note: Option<String> },
    /// `follow_up`; `answering` names the run whose question it answers.
    FollowUp { task: TaskId, words: String, answering: Option<RunId> },
}

impl Action {
    /// What to tell the person it did, in a few words.
    pub fn said(&self) -> String {
        match self {
            Action::Permission { decision: Decision::Deny, note: Some(_), .. } => "Sent back to keep planning.".to_owned(),
            Action::Permission { decision: Decision::Deny, .. } => "Denied.".to_owned(),
            Action::Permission { answers, .. } if !answers.is_empty() => "Answered.".to_owned(),
            Action::Permission { .. } => "Allowed once.".to_owned(),
            Action::FollowUp { answering: Some(_), .. } => "Answered.".to_owned(),
            Action::FollowUp { .. } => "Sent to the thread.".to_owned(),
        }
    }
}

/// A button pressed on the message of `item`. None when the button means nothing for it (a stale or made-up one).
pub fn press(item: &NeedsItem, data: &str) -> Option<Action> {
    match (&item.need, data) {
        (Need::Permission { permission: p }, _) if p.destructive || p.draft.is_some() => None,
        (Need::Permission { permission: p }, "a") if p.person.is_none() => Some(Action::Permission { permission: p.id.clone(), decision: Decision::AllowOnce, answers: vec![], note: None }),
        (Need::Permission { permission: p }, "d") if p.person.is_none() => Some(Action::Permission { permission: p.id.clone(), decision: Decision::Deny, answers: vec![], note: None }),
        (Need::Permission { permission: p }, "p") if matches!(p.person, Some(PersonAsk::Plan { .. })) => Some(Action::Permission { permission: p.id.clone(), decision: Decision::AllowOnce, answers: vec![], note: None }),
        (Need::Permission { permission: p }, "k") if matches!(p.person, Some(PersonAsk::Plan { .. })) => {
            Some(Action::Permission { permission: p.id.clone(), decision: Decision::Deny, answers: vec![], note: Some("Keep planning.".to_owned()) })
        }
        (Need::Permission { permission: p }, d) if d.starts_with('o') => {
            let i: usize = d[1..].parse().ok()?;
            let Some(PersonAsk::Questions { questions }) = &p.person else { return None };
            let [q] = questions.as_slice() else { return None };
            let label = q.options.get(i)?.label.clone();
            Some(Action::Permission { permission: p.id.clone(), decision: Decision::AllowOnce, answers: vec![QuestionAnswer { question: q.question.clone(), answer: label }], note: None })
        }
        (Need::Question { run, options, .. }, d) if d.starts_with('o') => {
            let i: usize = d[1..].parse().ok()?;
            Some(Action::FollowUp { task: item.task.clone(), words: options.get(i)?.clone(), answering: Some(run.clone()) })
        }
        _ => None,
    }
}

/// The person's words, sent as a reply to a message of `sent`'s kind about `item` (None once the item no longer waits). A message that
/// waits on a pick or on Allow and Deny takes no words but a plan and a question do; a thread's words go into the thread.
pub fn reply(item: Option<&NeedsItem>, sent: &Sent, words: &str) -> Result<Action, String> {
    let words = words.trim();
    if words.is_empty() {
        return Err("Send some words to reply with.".to_owned());
    }
    if sent.task.is_empty() {
        return Err("Reply to a message about one thread, and your words go into it.".to_owned());
    }
    let task = TaskId(sent.task.clone());
    let plain = || Action::FollowUp { task: task.clone(), words: words.to_owned(), answering: None };
    let Some(item) = item else { return Ok(plain()) };
    Ok(match &item.need {
        Need::Permission { permission: p } if p.draft.is_some() => return Err(OPEN_NEKO.to_owned()),
        Need::Permission { permission: p } => match &p.person {
            Some(PersonAsk::Plan { .. }) => Action::Permission { permission: p.id.clone(), decision: Decision::Deny, answers: vec![], note: Some(words.to_owned()) },
            Some(PersonAsk::Questions { questions }) => match questions.as_slice() {
                [q] if !q.multi => Action::Permission { permission: p.id.clone(), decision: Decision::AllowOnce, answers: vec![QuestionAnswer { question: q.question.clone(), answer: words.to_owned() }], note: None },
                _ => return Err(OPEN_NEKO.to_owned()),
            },
            None => return Err("That is waiting for Allow once or Deny.".to_owned()),
        },
        Need::Question { run, .. } => Action::FollowUp { task, words: words.to_owned(), answering: Some(run.clone()) },
        _ => plain(),
    })
}

/// The morning Briefing as one message. Plain text, a few lines, at most about three thousand characters.
pub fn briefing_text(b: &Briefing) -> String {
    let c = b.counts();
    let mut out = format!("Good morning. {}.", capital(&c.headline()));
    let title = |t: &str, cat: &str| if cat.is_empty() { t.to_owned() } else { format!("{t} · {cat}") };
    if !b.needs.is_empty() {
        out.push_str("\n\nNeeds you");
        for n in b.needs.iter().take(5) {
            out.push_str(&format!("\n- {}: {}", title(&n.title, &n.cat_name), need_leader(n)));
        }
        if b.needs.len() > 5 {
            out.push_str(&format!("\n- and {} more", b.needs.len() - 5));
        }
    }
    if !b.finished.is_empty() {
        out.push_str("\n\nFinished");
        for t in b.finished.iter().take(5) {
            match t.answer.as_deref().filter(|a| !a.is_empty()) {
                Some(a) => out.push_str(&format!("\n- {}: {}", title(&t.title, &t.cat_name), cut(a, 140))),
                None => out.push_str(&format!("\n- {}", title(&t.title, &t.cat_name))),
            }
        }
        let more = b.finished.len().saturating_sub(5) as u32 + b.finished_more();
        if more > 0 {
            out.push_str(&format!("\n- and {more} more"));
        }
    }
    if !b.working.is_empty() {
        out.push_str(&format!("\n\n{} still working.", b.working.len()));
    }
    out.push_str("\n\nOpen Neko for the rest.");
    cut(&out, 3500)
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
}

// ---- Pairing ------------------------------------------------------------------------------------------------------------------------

/// The letters a code is made of: no 0, 1, I, L or O, so it is read out and typed without doubt.
const ALPHABET: &[u8] = b"23456789ABCDEFGHJKMNPQRSTUVWXYZ";

/// A code from eight random bytes, as `ABCD-EFGH`.
pub fn code_from(random: [u8; 8]) -> String {
    let c = |b: u8| ALPHABET[usize::from(b) % ALPHABET.len()] as char;
    format!("{}{}{}{}-{}{}{}{}", c(random[0]), c(random[1]), c(random[2]), c(random[3]), c(random[4]), c(random[5]), c(random[6]), c(random[7]))
}

/// A fresh code, from the system's random source.
pub fn new_code() -> String {
    use std::io::Read;
    // The QA rig reads no screen for the code: a debug daemon may be told which one to make (`crate::dev`; a release build never is).
    if let Some(c) = crate::dev::var("NEKO_TELEGRAM_CODE") {
        return c;
    }
    let mut random = [0u8; 8];
    if std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut random)).is_err() {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        random = (nanos as u64 ^ (u64::from(std::process::id()) << 32)).to_be_bytes();
    }
    code_from(random)
}

/// What a message to a bot that has no owner yet came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// The code was right: this chat is the owner.
    Paired,
    /// Words that are not the code. Nothing is said back about the code.
    Wrong,
    /// Too many wrong tries: this code is spent.
    Spent,
    /// The code ran out of time.
    Expired,
}

/// The one pairing code that is live.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pairing {
    pub code: String,
    pub made_ms: i64,
    pub wrong: u8,
}

impl Pairing {
    pub fn new(code: String, now_ms: i64) -> Pairing {
        Pairing { code, made_ms: now_ms, wrong: 0 }
    }

    /// Whether `text` is the code, case and dashes and spaces aside, with or without Telegram's `/start `.
    pub fn check(&mut self, text: &str, now_ms: i64) -> Verdict {
        if now_ms - self.made_ms > CODE_TTL_MS {
            return Verdict::Expired;
        }
        if self.wrong >= CODE_TRIES {
            return Verdict::Spent;
        }
        let squash = |s: &str| s.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_uppercase();
        let said = text.trim();
        let said = said.strip_prefix("/start").map_or(said, str::trim);
        if !squash(said).is_empty() && squash(said) == squash(&self.code) {
            return Verdict::Paired;
        }
        self.wrong += 1;
        if self.wrong >= CODE_TRIES { Verdict::Spent } else { Verdict::Wrong }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use neko_protocol::{AskOption, AskQuestion, Permission, PermissionState};

    fn perm(person: Option<PersonAsk>, destructive: bool) -> NeedsItem {
        NeedsItem {
            id: "perm:perm_1".into(),
            task: TaskId("task_1".into()),
            workspace: "w".into(),
            title: "Fix login".into(),
            cat: "cat_miso".into(),
            cat_name: "miso".into(),
            since_ms: 1,
            need: Need::Permission {
                permission: Permission {
                    id: PermissionId("perm_1".into()),
                    task: TaskId("task_1".into()),
                    run: RunId("run_1".into()),
                    tool: "Bash".into(),
                    title: "Run a command".into(),
                    why: String::new(),
                    detail: "cargo test".into(),
                    destructive,
                    person,
                    draft: None,
                    always: String::new(),
                    never: String::new(),
                    removed: false,
                    state: PermissionState::Pending,
                    asked_ms: 1,
                    answered_ms: None,
                },
            },
            subagent: None,
        }
    }

    #[test]
    fn a_request_has_allow_once_and_deny_and_a_destructive_one_has_none() {
        let c = card(&perm(None, false));
        assert_eq!(c.kind, "permission");
        assert!(c.text.starts_with("Fix login · miso\nWants to run cargo test"), "{}", c.text);
        assert_eq!(c.rows[0].iter().map(|b| b.label.as_str()).collect::<Vec<_>>(), ["Allow once", "Deny"]);
        let d = card(&perm(None, true));
        assert!(d.rows.is_empty() && d.text.ends_with(OPEN_NEKO), "{}", d.text);
        assert_eq!(press(&perm(None, true), "a"), None, "a destructive request is never answered from a chat, whatever comes back");
    }

    #[test]
    fn a_button_is_the_same_answer_the_app_gives() {
        let item = perm(None, false);
        assert_eq!(press(&item, "a"), Some(Action::Permission { permission: PermissionId("perm_1".into()), decision: Decision::AllowOnce, answers: vec![], note: None }));
        assert!(matches!(press(&item, "d"), Some(Action::Permission { decision: Decision::Deny, .. })));
        assert_eq!(press(&item, "p"), None, "a plan's button means nothing on a plain request");
        assert_eq!(press(&item, "o0"), None);
    }

    #[test]
    fn a_plan_is_approved_or_sent_back_with_a_note_and_a_question_takes_a_pick_or_words() {
        let plan = perm(Some(PersonAsk::Plan { plan: "1. Fix it".into() }), false);
        assert_eq!(card(&plan).kind, "plan");
        assert!(matches!(press(&plan, "p"), Some(Action::Permission { decision: Decision::AllowOnce, note: None, .. })));
        assert!(matches!(press(&plan, "k"), Some(Action::Permission { decision: Decision::Deny, note: Some(n), .. }) if n == "Keep planning."));
        let sent = Sent { id: 1, message_id: 7, need_id: plan.id.clone(), task: "task_1".into(), run: "run_1".into(), kind: "plan".into(), text: String::new(), sent_ms: 1, closed: false };
        assert!(matches!(reply(Some(&plan), &sent, "Use a smaller change"), Ok(Action::Permission { decision: Decision::Deny, note: Some(n), .. }) if n == "Use a smaller change"));
        let ask = perm(Some(PersonAsk::Questions { questions: vec![AskQuestion { question: "Which branch?".into(), header: String::new(), options: vec![AskOption { label: "main".into(), description: String::new() }, AskOption { label: "dev".into(), description: String::new() }], multi: false }] }), false);
        let c = card(&ask);
        assert_eq!((c.kind, c.rows.len()), ("ask", 2));
        assert!(matches!(press(&ask, "o1"), Some(Action::Permission { answers, .. }) if answers == [QuestionAnswer { question: "Which branch?".into(), answer: "dev".into() }]));
        assert_eq!(press(&ask, "o2"), None);
        let two = perm(Some(PersonAsk::Questions { questions: vec![AskQuestion { question: "a".into(), header: String::new(), options: vec![], multi: false }, AskQuestion { question: "b".into(), header: String::new(), options: vec![], multi: false }] }), false);
        assert!(card(&two).rows.is_empty() && card(&two).text.ends_with(OPEN_NEKO));
    }

    #[test]
    fn an_outbox_draft_is_never_answerable_from_a_chat() {
        let mut item = perm(None, false);
        let Need::Permission { permission } = &mut item.need else { panic!() };
        permission.draft = Some(neko_protocol::outbox::Draft { plugin: "acme-outbox".into(), tool: "send_message".into(), input: serde_json::json!({"to": "lee@example.com", "body": "secret words"}), expires_ms: None, behind: 0 });
        let c = card(&item);
        assert!(c.rows.is_empty() && c.text.ends_with(OPEN_NEKO), "{}", c.text);
        assert!(!c.text.contains("secret words") && !c.text.contains("lee@example.com"), "what it would send stays in the window");
        for d in ["a", "d", "p", "k", "o0"] {
            assert_eq!(press(&item, d), None, "{d}");
        }
        let sent = Sent { id: 1, message_id: 7, need_id: item.id.clone(), task: "task_1".into(), run: "run_1".into(), kind: "notice".into(), text: String::new(), sent_ms: 1, closed: false };
        assert_eq!(reply(Some(&item), &sent, "yes send it"), Err(OPEN_NEKO.to_owned()));
    }

    #[test]
    fn a_runs_question_is_answered_with_a_pick_or_words_and_anything_else_says_open_neko() {
        let q = NeedsItem { id: "question:run_1".into(), need: Need::Question { run: RunId("run_1".into()), question: "Which one?".into(), kitten: None, via: vec![], unanswered: false, options: vec!["Blue".into(), "Red".into()] }, ..perm(None, false) };
        assert_eq!(card(&q).rows.len(), 2);
        assert_eq!(press(&q, "o1"), Some(Action::FollowUp { task: TaskId("task_1".into()), words: "Red".into(), answering: Some(RunId("run_1".into())) }));
        let sent = Sent { id: 1, message_id: 7, need_id: q.id.clone(), task: "task_1".into(), run: "run_1".into(), kind: "question".into(), text: String::new(), sent_ms: 1, closed: false };
        assert_eq!(reply(Some(&q), &sent, " Green "), Ok(Action::FollowUp { task: TaskId("task_1".into()), words: "Green".into(), answering: Some(RunId("run_1".into())) }));
        assert_eq!(reply(None, &sent, "Thanks"), Ok(Action::FollowUp { task: TaskId("task_1".into()), words: "Thanks".into(), answering: None }), "after it was answered, a reply is a plain message to the thread");
        assert!(reply(Some(&perm(None, false)), &sent, "x").is_err(), "a request waits for Allow once or Deny");
        assert!(reply(Some(&q), &sent, "  ").is_err());
        let f = NeedsItem { id: "failure:p".into(), need: Need::Failure { failure: neko_protocol::FailureKind::Crashed, text: "It stopped.".into(), next: None, command: None }, ..perm(None, false) };
        assert!(card(&f).text.ends_with(OPEN_NEKO) && card(&f).rows.is_empty());
    }

    #[test]
    fn a_code_pairs_once_expires_and_is_spent_by_wrong_tries() {
        let code = code_from([0, 1, 2, 3, 4, 5, 6, 7]);
        assert_eq!(code.len(), 9);
        assert!(code.chars().all(|c| c == '-' || ALPHABET.contains(&(c as u8))));
        let mut p = Pairing::new(code.clone(), 0);
        assert_eq!(p.check("hello", 1), Verdict::Wrong);
        assert_eq!(p.check(&format!("/start {}", code.to_lowercase().replace('-', " ")), 2), Verdict::Paired, "case, dashes and spaces do not matter");
        let mut p = Pairing::new(code.clone(), 0);
        for _ in 0..4 {
            assert_eq!(p.check("nope", 1), Verdict::Wrong);
        }
        assert_eq!(p.check("nope", 1), Verdict::Spent);
        assert_eq!(p.check(&code, 1), Verdict::Spent, "a spent code stays spent, even when it is then said right");
        let mut p = Pairing::new(code.clone(), 0);
        assert_eq!(p.check(&code, CODE_TTL_MS + 1), Verdict::Expired);
        assert_eq!(Pairing::new(code, 0).check("", 1), Verdict::Wrong, "an empty message is not the code");
    }

    #[test]
    fn long_words_are_cut_at_a_word() {
        assert_eq!(cut("one two three four", 10), "one two…");
        assert_eq!(cut("short", 10), "short");
    }

    #[test]
    fn the_store_keeps_the_owner_the_messages_and_forgets_them() {
        let dir = std::env::temp_dir().join(format!("neko-channel-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let s = Store::open(&dir.join("neko.sqlite3")).unwrap();
        assert_eq!(s.channel_row("telegram").unwrap(), Row::default());
        s.set_channel_bot("telegram", Some("@neko_test_bot")).unwrap();
        s.set_channel_owner("telegram", 1001, "Asha", 50).unwrap();
        s.set_channel_offset("telegram", 9).unwrap();
        let r = s.channel_row("telegram").unwrap();
        assert_eq!((r.owner_id, r.owner_label.as_deref(), r.offset, r.morning_ms), (Some(1001), Some("Asha"), 9, 50));
        s.add_channel_message("telegram", 7, "perm:1", "task_1", "run_1", "permission", "words", 60).unwrap();
        s.add_channel_message("telegram", 0, "perm:2", "task_2", "", "permission", "words", 61).unwrap();
        assert_eq!(s.sent_need_ids("telegram").unwrap().len(), 2, "a passed-over item is not looked at again");
        assert_eq!(s.open_channel_messages("telegram").unwrap().len(), 1);
        let m = s.channel_message("telegram", 7).unwrap().unwrap();
        assert_eq!((m.need_id.as_str(), m.text.as_str(), m.closed), ("perm:1", "words", false));
        s.close_channel_message(m.id).unwrap();
        let m = s.channel_message("telegram", 7).unwrap().unwrap();
        assert!(m.closed && m.text.is_empty(), "a closed message keeps none of its words");
        s.clear_channel_owner("telegram").unwrap();
        let r = s.channel_row("telegram").unwrap();
        assert_eq!((r.owner_id, r.bot.as_deref()), (None, Some("@neko_test_bot")), "unpairing keeps the bot and forgets the chat");
        assert!(s.sent_need_ids("telegram").unwrap().is_empty());
        s.set_channel_owner("telegram", 1001, "Asha", 70).unwrap();
        s.forget_channel("telegram").unwrap();
        assert_eq!(s.channel_row("telegram").unwrap(), Row::default());
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
