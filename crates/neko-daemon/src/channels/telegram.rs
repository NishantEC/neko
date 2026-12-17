//! Telegram's two threads (docs/knowledge/channels.md): the poller reads what the chat says, the sender says what needs the person.
//!
//! Only the paired chat counts. Before a pairing, only the one-time code from the right private chat does anything. Every other
//! message and button press is dropped, counted and logged without its words.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use neko_core::channel::{self, Action, Sent};
use neko_plugin_telegram::api::Rows;
use neko_plugin_telegram::{Api, ApiError, Update};
use neko_protocol::schedule::{Schedule, SystemZone, local_parts, parse_at};
use neko_protocol::{ErrorCode, NeedsItem, Reply, Request, SendFate, Need};

use super::{NAME, api, changed, info, now_ms};
use crate::server::{Shared, lock};

/// A closed message's last line, and the longest text Telegram takes with room to spare.
const TEXT_MAX: usize = 3900;

fn owner(shared: &Shared) -> Option<i64> {
    lock(&shared.core).store.channel_row(NAME).ok().and_then(|r| r.owner_id)
}

fn set_problem(shared: &Shared, problem: Option<String>) {
    let differs = {
        let mut st = lock(&shared.channels.st);
        let differs = st.problem != problem;
        st.problem = problem;
        differs
    };
    if differs {
        changed(shared);
    }
}

// ---- The poller ---------------------------------------------------------------------------------------------------------------------

pub(super) fn poller(shared: &Arc<Shared>) {
    let h = &shared.channels;
    let wait = neko_core::dev::number("NEKO_TELEGRAM_POLL_SECS", 25u64);
    loop {
        if shared.stopping.load(Ordering::SeqCst) {
            return;
        }
        let generation = h.generation();
        let Some(bot) = api(shared) else {
            h.nap(shared, Duration::from_secs(2), generation, false);
            continue;
        };
        let offset = lock(&shared.core).store.channel_row(NAME).map_or(0, |r| r.offset);
        match bot.get_updates(offset, wait, Some(&h.poll_pid)) {
            Ok(updates) => {
                // Turned off, or given another token, while the poll was out: what came is not acted on.
                if h.generation() != generation || shared.stopping.load(Ordering::SeqCst) {
                    continue;
                }
                set_problem(shared, None);
                for u in &updates {
                    handle_update(shared, &bot, u);
                    let _ = lock(&shared.core).store.set_channel_offset(NAME, u.id() + 1);
                }
            }
            Err(e) => {
                if h.generation() != generation || shared.stopping.load(Ordering::SeqCst) {
                    continue;
                }
                if e.token_refused() {
                    lock(&h.st).refused = true;
                    set_problem(shared, Some(e.words()));
                    continue;
                }
                set_problem(shared, Some(e.words()));
                let pause = match &e {
                    ApiError::Refused { retry_after: Some(s), .. } => (*s).min(60),
                    _ => 5,
                };
                h.nap(shared, Duration::from_secs(pause), generation, false);
            }
        }
    }
}

fn handle_update(shared: &Arc<Shared>, bot: &Api, u: &Update) {
    let row = lock(&shared.core).store.channel_row(NAME).unwrap_or_default();
    match u {
        Update::Message { chat_id, private, from_id, first_name, text, reply_to, .. } => match row.owner_id {
            Some(o) if o == *chat_id && *private && from_id == chat_id => owner_message(shared, bot, *chat_id, text.as_deref(), *reply_to),
            Some(_) => dropped(shared),
            None => pairing_attempt(shared, bot, *chat_id, *private, first_name, text.as_deref()),
        },
        Update::Callback { id, from_id, chat_id, message_id, data, .. } => match row.owner_id {
            Some(o) if o == *chat_id && from_id == chat_id => owner_press(shared, bot, id, *message_id, data),
            _ => dropped(shared),
        },
        Update::Other { .. } => {}
    }
}

/// Any message or press that is not the owner's. Its words are never kept or logged.
fn dropped(shared: &Arc<Shared>) {
    let n = {
        let mut st = lock(&shared.channels.st);
        st.dropped = st.dropped.saturating_add(1);
        st.dropped
    };
    eprintln!("neko-daemon: telegram: dropped a message from a chat that is not paired ({n} so far)");
    if n <= 10 || n % 10 == 0 {
        changed(shared);
    }
}

fn pairing_attempt(shared: &Arc<Shared>, bot: &Api, chat: i64, private: bool, first_name: &str, text: Option<&str>) {
    let Some(text) = text.filter(|_| private) else { return dropped(shared) };
    // A live code exists whenever the card has been shown; make sure one does.
    let _ = info(shared);
    let now = now_ms(shared);
    let verdict = lock(&shared.channels.st).pairing.as_mut().map(|p| p.check(text, now));
    match verdict {
        Some(channel::Verdict::Paired) => {
            let label = if first_name.is_empty() { "your chat" } else { first_name };
            if lock(&shared.core).store.set_channel_owner(NAME, chat, label, now).is_err() {
                return;
            }
            {
                let mut st = lock(&shared.channels.st);
                st.pairing = None;
                st.problem = None;
            }
            let _ = bot.send_message(chat, "Paired. I will send you what lands in your inbox here. Tap a button to answer, or reply to a message to answer it or to send words into its thread. For anything else, open Neko.", &vec![]);
            changed(shared);
            shared.channels.poke();
        }
        Some(channel::Verdict::Spent | channel::Verdict::Expired) => {
            lock(&shared.channels.st).pairing = None;
            dropped(shared);
            changed(shared);
        }
        _ => dropped(shared),
    }
}

fn say(bot: &Api, chat: i64, text: &str) {
    if let Err(e) = bot.send_message(chat, &channel::cut(text, TEXT_MAX), &vec![]) {
        eprintln!("neko-daemon: telegram: a reply was not sent ({})", e.words());
    }
}

const HELP: &str = "Reply to one of my messages to answer it, or to send words into its thread. Tap Allow or Deny under a request. Open Neko for anything else.";

fn owner_message(shared: &Arc<Shared>, bot: &Api, chat: i64, text: Option<&str>, reply_to: Option<i64>) {
    let Some(text) = text.map(str::trim).filter(|t| !t.is_empty()) else { return say(bot, chat, "I read words only. Reply to one of my messages with some.") };
    if text.starts_with('/') {
        return say(bot, chat, HELP);
    }
    let Some(mid) = reply_to else { return say(bot, chat, HELP) };
    let Some(sent) = lock(&shared.core).store.channel_message(NAME, mid).ok().flatten() else {
        return say(bot, chat, "I do not know which thread that message was about. Reply to one of my messages about a thread.");
    };
    let item = if sent.closed { None } else { shared.needs_snapshot().into_iter().find(|i| i.id == sent.need_id) };
    match channel::reply(item.as_ref(), &sent, text) {
        Err(words) => say(bot, chat, &words),
        Ok(action) => match perform(shared, &action) {
            Ok(said) => {
                if !sent.closed && item.is_some() {
                    close(shared, bot, &sent, &format!("{said} (from Telegram)"));
                }
                say(bot, chat, &said);
            }
            Err((_, words)) => say(bot, chat, &words),
        },
    }
}

fn owner_press(shared: &Arc<Shared>, bot: &Api, callback: &str, message: i64, data: &str) {
    let toast = |words: &str| {
        let _ = bot.answer_callback(callback, words);
    };
    let Some(sent) = lock(&shared.core).store.channel_message(NAME, message).ok().flatten() else { return toast("I do not know that message.") };
    if sent.closed {
        return toast("That was already answered.");
    }
    let Some(item) = shared.needs_snapshot().into_iter().find(|i| i.id == sent.need_id) else {
        close(shared, bot, &sent, "No longer waiting.");
        return toast("That was already answered.");
    };
    let Some(action) = channel::press(&item, data) else { return toast(channel::OPEN_NEKO) };
    match perform(shared, &action) {
        Ok(said) => {
            close(shared, bot, &sent, &format!("{said} (from Telegram)"));
            toast(&said);
        }
        Err((ErrorCode::AlreadyAnswered, _)) => {
            close(shared, bot, &sent, "No longer waiting.");
            toast("That was already answered.");
        }
        Err((_, words)) => toast(&channel::cut(&words, 190)),
    }
}

/// The same request the app sends, so the answer is the same record. Words for the person either way.
fn perform(shared: &Arc<Shared>, action: &Action) -> Result<String, (ErrorCode, String)> {
    let request = match action {
        Action::Permission { permission, decision, answers, note } => Request::AnswerPermission { permission: permission.clone(), decision: *decision, answers: answers.clone(), note: note.clone() },
        Action::FollowUp { task, words, answering } => Request::FollowUp { task: task.clone(), words: words.clone(), answering: answering.clone(), mode: None },
    };
    match crate::server::call(shared, request) {
        Reply::Error { code, message } => Err((code, message)),
        Reply::Sent { fate: SendFate::Queued { .. } } => Ok("Queued: it goes in when the cat's work ends.".to_owned()),
        Reply::Sent { fate: SendFate::Steered { .. } } => Ok("Sent to the cat while it works.".to_owned()),
        Reply::Sent { fate: SendFate::Started { .. } } if matches!(action, Action::FollowUp { answering: None, .. }) => Ok("Sent. The cat is on it.".to_owned()),
        _ => Ok(action.said()),
    }
}

/// A message is done with: its buttons go, its words end with `status`, and it is not looked at again.
fn close(shared: &Shared, bot: &Api, sent: &Sent, status: &str) {
    if let Some(chat) = owner(shared) {
        let text = channel::cut(&format!("{}\n\n{status}", sent.text), TEXT_MAX);
        if let Err(e) = bot.edit_message(chat, sent.message_id, &text, &vec![]) {
            // A message the chat deleted, or one too old to change: it is closed here all the same.
            eprintln!("neko-daemon: telegram: a message was not changed ({})", e.words());
        }
    }
    let _ = lock(&shared.core).store.close_channel_message(sent.id);
}

// ---- The sender ---------------------------------------------------------------------------------------------------------------------

pub(super) fn sender(shared: &Arc<Shared>) {
    let h = &shared.channels;
    loop {
        {
            // At least every thirty seconds: a send that failed is tried again, and the morning is looked at.
            let st = lock(&h.st);
            let _ = h.cv.wait_timeout_while(st, Duration::from_secs(30), |s| !shared.stopping.load(Ordering::SeqCst) && !s.kick).unwrap_or_else(std::sync::PoisonError::into_inner);
        }
        if shared.stopping.load(Ordering::SeqCst) {
            return;
        }
        lock(&h.st).kick = false;
        let Some(bot) = api(shared) else { continue };
        let Some(chat) = owner(shared) else { continue };
        match sync_needs(shared, &bot, chat).and_then(|()| morning(shared, &bot, chat)) {
            Ok(()) => set_problem(shared, None),
            Err(e) if e.token_refused() => {
                lock(&h.st).refused = true;
                set_problem(shared, Some(e.words()));
            }
            Err(e) => set_problem(shared, Some(e.words())),
        }
    }
}

fn rows_of(card: &channel::Card) -> Rows {
    card.rows.iter().map(|r| r.iter().map(|b| (b.label.clone(), b.data.clone())).collect()).collect()
}

fn run_of(item: &NeedsItem) -> String {
    match &item.need {
        Need::Permission { permission } => permission.run.0.clone(),
        Need::Question { run, .. } => run.0.clone(),
        _ => String::new(),
    }
}

/// A card for each item not yet sent (at most [`channel::MAX_CARDS`] a pass), and an edit for each message whose item is gone.
fn sync_needs(shared: &Arc<Shared>, bot: &Api, chat: i64) -> Result<(), ApiError> {
    let items = shared.needs_snapshot();
    let (open, sent_ids) = {
        let core = lock(&shared.core);
        (core.store.open_channel_messages(NAME).unwrap_or_default(), core.store.sent_need_ids(NAME).unwrap_or_default())
    };
    for m in open.iter().filter(|m| !items.iter().any(|i| i.id == m.need_id)) {
        close(shared, bot, m, "No longer waiting.");
    }
    // A suggestion (a cat an agent suggested) is not urgent: it stays in the window, never a message.
    let mut fresh: Vec<&NeedsItem> = items.iter().filter(|i| !sent_ids.contains(&i.id) && !i.is_low()).collect();
    fresh.sort_by_key(|i| i.since_ms);
    for item in fresh.iter().take(channel::MAX_CARDS) {
        let card = channel::card(item);
        let text = channel::cut(&card.text, TEXT_MAX);
        let mid = bot.send_message(chat, &text, &rows_of(&card))?;
        let now = now_ms(shared);
        let _ = lock(&shared.core).store.add_channel_message(NAME, mid, &item.id, &item.task.0, &run_of(item), card.kind, &text, now);
    }
    let rest = &fresh[fresh.len().min(channel::MAX_CARDS)..];
    if !rest.is_empty() {
        let words = if rest.len() == 1 { "1 more thing in your inbox.".to_owned() } else { format!("{} more things in your inbox.", rest.len()) };
        bot.send_message(chat, &format!("{words} Open Neko to see {}.", if rest.len() == 1 { "it" } else { "them" }), &vec![])?;
        let now = now_ms(shared);
        let core = lock(&shared.core);
        for item in rest {
            let _ = core.store.add_channel_message(NAME, 0, &item.id, &item.task.0, "", "notice", "", now);
        }
    }
    Ok(())
}

/// The morning Briefing, as one message, once a day at the Briefing's own morning time and only when there is news. It has its own
/// cursor (it is not the app's notification, which waits for a screen): the person is away when this is the one that matters.
fn morning(shared: &Arc<Shared>, bot: &Api, chat: i64) -> Result<(), ApiError> {
    let (settings, row) = {
        let core = lock(&shared.core);
        (core.store.briefing_settings().ok(), core.store.channel_row(NAME).unwrap_or_default())
    };
    let Some(settings) = settings.filter(|s| s.morning_on) else { return Ok(()) };
    let Some(_) = parse_at(&settings.morning_at) else { return Ok(()) };
    let now = now_ms(shared);
    let latest = if neko_core::dev::var("NEKO_TELEGRAM_MORNING_NOW").is_some() && row.morning_ms < now {
        now
    } else {
        let daily = Schedule::Daily { at: settings.morning_at.clone() };
        const LOOK_BACK_MS: i64 = 2 * 24 * 3_600_000;
        match daily.due_between(0, row.morning_ms.max(now - LOOK_BACK_MS), now, &SystemZone, 10).last() {
            Some(&l) => l,
            None => return Ok(()),
        }
    };
    let record = |at: i64| {
        let _ = lock(&shared.core).store.set_channel_morning(NAME, at);
    };
    // A morning the Mac slept through is passed over, so a wake never sends yesterday's.
    if local_parts(&SystemZone, latest).day_number != local_parts(&SystemZone, now).day_number {
        record(latest);
        return Ok(());
    }
    let briefing = lock(&shared.core).briefing(None, None, crate::rounds::env(shared));
    let Ok(b) = briefing else { return Ok(()) };
    if !b.counts().news {
        record(latest);
        return Ok(());
    }
    let text = channel::briefing_text(&b);
    let mid = bot.send_message(chat, &text, &vec![])?;
    record(latest);
    let core = lock(&shared.core);
    let _ = core.store.add_channel_message(NAME, mid, &format!("briefing:{latest}"), "", "", "briefing", "", now);
    // A Briefing has no item to wait for: it is closed at once, and only remembered so a reply to it is understood.
    if let Ok(Some(m)) = core.store.channel_message(NAME, mid) {
        let _ = core.store.close_channel_message(m.id);
    }
    Ok(())
}
