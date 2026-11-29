//! Chat channels in the daemon (docs/knowledge/channels.md): Telegram, as a bundled plugin that is off until the person turns it on, gives
//! a bot token and pairs one chat.
//!
//! - **Off until turned on** (`bundled_plugins`, name `telegram`): off, nothing is polled, nothing is sent, no process is started.
//! - **The token is in the Keychain** (`dev.neko.plugins`, account `telegram/bot_token`), never in the store, an event, a log or a
//!   reply. It is held in memory while the daemon runs and used by `curl` over its standard input only (`neko-plugin-telegram`).
//! - **One owner**: a one-time code (`neko_core::channel::Pairing`) sent to the bot makes that chat the owner. Any other sender is
//!   dropped, counted and logged (never its words).
//! - **Two threads**, started with the daemon and idle while the channel is off: the poller (long polling, `getUpdates`) and the sender
//!   (a card for each Needs you item, the morning Briefing, an edit when an item is answered somewhere else).
//! - A card answered in the chat is the same request the app sends (`server::call`), so it is the same record.
//!
//! Tests and the QA rig set `NEKO_TELEGRAM_FAKE` on a debug daemon: an in-process fake Bot API (`neko_plugin_telegram::fake`) takes the
//! place of Telegram, and its address is written to `<data>/telegram-fake.addr`. A release build never reads it.

mod telegram;

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use neko_core::channel::{self, Pairing};
use neko_core::secrets;
use neko_plugin_telegram::api::DEFAULT_BASE;
use neko_plugin_telegram::fake::FakeBot;
use neko_plugin_telegram::Api;
use neko_protocol::channel::{ChannelInfo, ChannelState, TELEGRAM};
use neko_protocol::{Change, ErrorCode, Reply, Request, ServerMessage};

use crate::server::{Shared, lock};

/// The channel's name in the store, the Keychain and the protocol.
pub const NAME: &str = TELEGRAM;

/// The token the in-process fake accepts when `NEKO_TELEGRAM_FAKE` is just `1`. A placeholder.
pub const FAKE_TOKEN: &str = "123456:ABC-placeholder-token";

#[derive(Default)]
struct State {
    /// The bot's token, once read from the Keychain (or given). `loaded` says whether the Keychain was asked.
    token: Option<String>,
    loaded: bool,
    /// Telegram said the token is no good: nothing is polled until a new one is given.
    refused: bool,
    pairing: Option<Pairing>,
    dropped: u32,
    problem: Option<String>,
    /// Bumped when the channel is turned on or off, given a token, paired, unpaired or removed: both threads look again.
    generation: u64,
    /// The sender has something to look at.
    kick: bool,
}

pub struct Hub {
    st: Mutex<State>,
    cv: Condvar,
    /// The process id of the curl of a long poll in flight, so turning the channel off does not wait for it.
    poll_pid: Arc<AtomicU32>,
    fake: Mutex<Option<FakeBot>>,
}

impl Hub {
    pub fn new() -> Hub {
        Hub { st: Mutex::new(State::default()), cv: Condvar::new(), poll_pid: Arc::new(AtomicU32::new(0)), fake: Mutex::new(None) }
    }

    /// The sender looks at Needs you and the Briefing now.
    pub fn poke(&self) {
        lock(&self.st).kick = true;
        self.cv.notify_all();
    }

    /// Both threads look again, and a poll in flight ends.
    pub(crate) fn bump(&self) {
        {
            let mut st = lock(&self.st);
            st.generation += 1;
            st.kick = true;
        }
        self.kill_poll();
        self.cv.notify_all();
    }

    /// Ends the long poll in flight: curl is ours, by its id.
    fn kill_poll(&self) {
        let pid = self.poll_pid.load(Ordering::SeqCst);
        if pid > 0 {
            // SAFETY: `pid` is the id of the curl this daemon started for the poll; SIGTERM asks it to end.
            unsafe { libc::kill(pid as libc::pid_t, libc::SIGTERM) };
        }
    }

    fn generation(&self) -> u64 {
        lock(&self.st).generation
    }

    /// Waits up to `dur`, ending early when the channel changes (a new generation) or the sender is poked (`kick`, when `for_sender`).
    fn nap(&self, shared: &Shared, dur: Duration, generation: u64, for_sender: bool) {
        let st = lock(&self.st);
        let _ = self.cv.wait_timeout_while(st, dur, |s| !shared.stopping.load(Ordering::SeqCst) && s.generation == generation && !(for_sender && s.kick)).unwrap_or_else(std::sync::PoisonError::into_inner);
    }
}

/// Starts the two threads. They idle until the channel is on and has a token.
pub fn spawn(shared: Arc<Shared>) -> std::io::Result<()> {
    let a = shared.clone();
    std::thread::Builder::new().name("neko-telegram-poll".into()).spawn(move || telegram::poller(&a))?;
    std::thread::Builder::new().name("neko-telegram-send".into()).spawn(move || telegram::sender(&shared))?;
    Ok(())
}

/// The daemon is stopping: a poll in flight ends and both threads leave.
pub fn stopping(shared: &Shared) {
    shared.channels.kill_poll();
    shared.channels.cv.notify_all();
}

fn account() -> String {
    secrets::account(NAME, "bot_token")
}

pub(crate) fn is_on(shared: &Shared) -> bool {
    lock(&shared.core).store.bundled_on(NAME).unwrap_or(false)
}

/// The bot's token: from memory, else from the Keychain (once). None when there is none.
pub(crate) fn token(shared: &Shared) -> Option<String> {
    {
        let st = lock(&shared.channels.st);
        if st.loaded {
            return st.token.clone();
        }
    }
    let read = crate::plugins::keychain_get(shared, account());
    let mut st = lock(&shared.channels.st);
    match read {
        Ok(t) => {
            st.token = t;
            st.loaded = true;
        }
        Err(e) => {
            // Not loaded: asked again next time.
            st.problem = Some(e);
        }
    }
    st.token.clone()
}

/// Where the Bot API is: Telegram's, or in a debug build a fake (`NEKO_TELEGRAM_API` names one; `NEKO_TELEGRAM_FAKE` starts one here).
pub(crate) fn base(shared: &Shared) -> String {
    if let Some(v) = neko_core::dev::var("NEKO_TELEGRAM_API") {
        return v;
    }
    if let Some(v) = neko_core::dev::var("NEKO_TELEGRAM_FAKE") {
        let mut fake = lock(&shared.channels.fake);
        if fake.is_none() {
            let data = &shared.runs.data_dir;
            let accepted = if v.contains(':') { v.as_str() } else { FAKE_TOKEN };
            if let Ok(f) = FakeBot::start(accepted, Some(data.join("telegram-fake.log"))) {
                let _ = std::fs::write(data.join("telegram-fake.addr"), f.addr());
                *fake = Some(f);
            }
        }
        if let Some(f) = fake.as_ref() {
            return f.addr();
        }
    }
    DEFAULT_BASE.to_owned()
}

/// The bot, when the channel is on, has a token and Telegram has not refused it.
pub(crate) fn api(shared: &Shared) -> Option<Api> {
    if !is_on(shared) || lock(&shared.channels.st).refused {
        return None;
    }
    let token = token(shared)?;
    Api::new(&base(shared), &token).ok()
}

pub(crate) fn now_ms(shared: &Shared) -> i64 {
    lock(&shared.core).now()
}

/// The channel as Settings shows it. While pairing, a live code is made when there is none.
pub(crate) fn info(shared: &Shared) -> ChannelInfo {
    let on = is_on(shared);
    if !on {
        return ChannelInfo { channel: NAME.to_owned(), on, state: ChannelState::Off, bot: None, owner: None, code: None, problem: None, dropped: lock(&shared.channels.st).dropped };
    }
    let has_token = token(shared).is_some();
    let now = now_ms(shared);
    let row = lock(&shared.core).store.channel_row(NAME).unwrap_or_default();
    let mut st = lock(&shared.channels.st);
    let (state, code) = if !has_token {
        (ChannelState::NeedsToken, None)
    } else if row.owner_id.is_none() {
        let live = st.pairing.as_ref().is_some_and(|p| now - p.made_ms <= channel::CODE_TTL_MS && p.wrong < channel::CODE_TRIES);
        if !live {
            st.pairing = Some(Pairing::new(channel::new_code(), now));
        }
        (ChannelState::Pairing, st.pairing.as_ref().map(|p| p.code.clone()))
    } else {
        (ChannelState::Paired, None)
    };
    ChannelInfo {
        channel: NAME.to_owned(),
        on,
        state,
        bot: if has_token { row.bot } else { None },
        owner: if state == ChannelState::Paired { row.owner_label } else { None },
        code,
        problem: st.problem.clone(),
        dropped: st.dropped,
    }
}

/// Tells every screen how the channel stands now.
pub(crate) fn changed(shared: &Shared) {
    let channel = info(shared);
    let revision = lock(&shared.core).store.revision().unwrap_or(0);
    shared.broadcast(&ServerMessage::Event { revision, change: Change::ChannelChanged { channel } });
}

fn error(code: ErrorCode, words: impl Into<String>) -> Reply {
    Reply::error(code, words)
}

fn internal(e: impl std::fmt::Display) -> Reply {
    error(ErrorCode::Internal, format!("Neko could not keep that: {e}"))
}

pub fn is_slow(r: &Request) -> bool {
    matches!(r, Request::GetChannel { .. } | Request::SetChannelOn { .. } | Request::SetChannelToken { .. } | Request::NewPairingCode { .. } | Request::UnpairChannel { .. } | Request::RemoveChannel { .. })
}

/// Answers a channel request on a thread of its own and sends the reply to its connection.
pub fn spawn_request(shared: &Arc<Shared>, conn: u64, reply_id: u64, request: Request) {
    let s = shared.clone();
    let spawned = std::thread::Builder::new().name("neko-channel-request".into()).spawn(move || {
        let reply = handle(&s, request);
        s.send_to(conn, &ServerMessage::Reply { id: reply_id, reply });
    });
    if spawned.is_err() {
        shared.send_to(conn, &ServerMessage::Reply { id: reply_id, reply: error(ErrorCode::Internal, "Neko could not start to answer that.") });
    }
}

/// One channel request.
pub fn handle(shared: &Arc<Shared>, request: Request) -> Reply {
    type Handler = fn(&Arc<Shared>, Request) -> Reply;
    let (channel, reply): (String, Handler) = match &request {
        Request::GetChannel { channel } => (channel.clone(), |s, _| Reply::Channel { channel: info(s) }),
        Request::SetChannelOn { channel, .. } => (channel.clone(), set_on),
        Request::SetChannelToken { channel, .. } => (channel.clone(), set_token),
        Request::NewPairingCode { channel } => (channel.clone(), new_code),
        Request::UnpairChannel { channel } => (channel.clone(), unpair),
        Request::RemoveChannel { channel } => (channel.clone(), remove),
        _ => return error(ErrorCode::BadRequest, "That is not a channel request."),
    };
    if channel != NAME {
        return error(ErrorCode::NotFound, "There is no such channel.");
    }
    reply(shared, request)
}

fn set_on(shared: &Arc<Shared>, request: Request) -> Reply {
    let Request::SetChannelOn { on, .. } = request else { return error(ErrorCode::BadRequest, "Not a switch.") };
    {
        let core = lock(&shared.core);
        let now = core.now();
        if let Err(e) = core.store.set_bundled_on(NAME, on, now) {
            return internal(e);
        }
    }
    {
        let mut st = lock(&shared.channels.st);
        st.problem = None;
        st.pairing = None;
        if on {
            st.refused = false;
        }
    }
    shared.channels.bump();
    changed(shared);
    Reply::Channel { channel: info(shared) }
}

fn set_token(shared: &Arc<Shared>, request: Request) -> Reply {
    let Request::SetChannelToken { token, .. } = request else { return error(ErrorCode::BadRequest, "Not a token.") };
    if !is_on(shared) {
        return error(ErrorCode::Refused, "Turn Telegram on first.");
    }
    let token = token.trim().to_owned();
    let api = match Api::new(&base(shared), &token) {
        Ok(a) => a,
        Err(words) => return error(ErrorCode::BadRequest, words),
    };
    let me = match api.get_me() {
        Ok(me) => me,
        Err(e) => return error(ErrorCode::Refused, e.words()),
    };
    if let Err(e) = crate::plugins::keychain_set(shared, account(), token.clone()) {
        return error(ErrorCode::Internal, e);
    }
    {
        let core = lock(&shared.core);
        // A new token may be another bot: the pairing is made again.
        let done = core.store.set_channel_bot(NAME, Some(&format!("@{}", me.username))).and_then(|()| core.store.clear_channel_owner(NAME));
        if let Err(e) = done {
            return internal(e);
        }
    }
    {
        let mut st = lock(&shared.channels.st);
        st.token = Some(token);
        st.loaded = true;
        st.refused = false;
        st.problem = None;
        st.pairing = None;
    }
    shared.channels.bump();
    changed(shared);
    Reply::Channel { channel: info(shared) }
}

fn new_code(shared: &Arc<Shared>, _request: Request) -> Reply {
    if is_on(shared) && token(shared).is_some() && lock(&shared.core).store.channel_row(NAME).map_or(true, |r| r.owner_id.is_none()) {
        lock(&shared.channels.st).pairing = Some(Pairing::new(channel::new_code(), now_ms(shared)));
        changed(shared);
    }
    Reply::Channel { channel: info(shared) }
}

fn unpair(shared: &Arc<Shared>, _request: Request) -> Reply {
    let owner = lock(&shared.core).store.channel_row(NAME).ok().and_then(|r| r.owner_id);
    if let Err(e) = lock(&shared.core).store.clear_channel_owner(NAME) {
        return internal(e);
    }
    lock(&shared.channels.st).pairing = None;
    shared.channels.bump();
    // Best effort: a courtesy to the chat that was paired. Nothing waits on it.
    if let (Some(chat), Some(api)) = (owner, api(shared)) {
        let _ = api.send_message(chat, "Unpaired. Neko will not send anything here until you pair this bot again.", &vec![]);
    }
    changed(shared);
    Reply::Channel { channel: info(shared) }
}

fn remove(shared: &Arc<Shared>, _request: Request) -> Reply {
    shared.channels.kill_poll();
    if let Err(e) = crate::plugins::keychain_delete(shared, account()) {
        return error(ErrorCode::Internal, format!("Telegram was kept, because its token could not be removed from the Keychain. {e}"));
    }
    {
        let core = lock(&shared.core);
        let now = core.now();
        if let Err(e) = core.store.forget_channel(NAME).and_then(|()| core.store.set_bundled_on(NAME, false, now)) {
            return internal(e);
        }
    }
    {
        let mut st = lock(&shared.channels.st);
        *st = State { loaded: true, generation: st.generation, dropped: 0, ..State::default() };
    }
    shared.channels.bump();
    changed(shared);
    Reply::Channel { channel: info(shared) }
}
