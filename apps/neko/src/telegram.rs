//! Telegram in the window (docs/knowledge/channels.md): what the daemon last said about the channel, the switch, the bot token being
//! typed, the one-time code, Unpair and Remove. The drawing is `telegram_view.rs`.
//!
//! The token is typed into a masked field, sent once with `set_channel_token` and dropped here at once; no reply carries it back and
//! the window never draws it. The daemon pushes `channel_changed` when the chat pairs, so the card turns to "Paired" by itself.

use std::collections::HashMap;

use neko_protocol::channel::TELEGRAM;
use neko_protocol::{ChannelInfo, ChannelState, Reply, Request};
use rune::TextEdit;

use crate::state::App;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pending {
    /// The channel (a switch, a token, a new code, Unpair, Remove): the card is busy until it answers.
    Card,
    /// The channel asked again: changes nothing on the card.
    Info,
}

#[derive(Default)]
pub struct State {
    /// The channel: None until the daemon says.
    pub info: Option<ChannelInfo>,
    pending: HashMap<u64, Pending>,
    /// The masked field for the bot's token.
    pub token: TextEdit,
    /// A request of the card is on its way.
    pub busy: bool,
    /// A refusal in words (the token was not accepted), shown on the card.
    pub error: Option<String>,
    /// Remove was pressed: the card asks once more, saying what goes.
    pub confirm_remove: bool,
    /// The switch was just turned on: the token field takes the keyboard when it shows.
    want_focus: bool,
}

impl State {
    pub fn on(&self) -> bool {
        self.info.as_ref().is_some_and(|i| i.on)
    }
}

impl App {
    pub fn telegram_ask_info(&mut self) {
        if let Some(id) = self.send(Request::GetChannel { channel: TELEGRAM.to_owned() }) {
            self.telegram.pending.insert(id, Pending::Info);
        }
    }

    fn telegram_ask(&mut self, r: Request) {
        if let Some(id) = self.send(r) {
            self.telegram.pending.insert(id, Pending::Card);
            self.telegram.busy = true;
            self.telegram.error = None;
        }
    }

    /// The switch on the card.
    pub fn set_telegram_on(&mut self, on: bool) {
        self.telegram.want_focus = on;
        self.telegram.confirm_remove = false;
        self.telegram_ask(Request::SetChannelOn { channel: TELEGRAM.to_owned(), on });
    }

    /// Connect: the typed token goes to the daemon once and is dropped here at once.
    pub fn telegram_connect(&mut self) {
        let words = std::mem::take(&mut self.telegram.token).text.trim().to_owned();
        if words.is_empty() {
            return;
        }
        self.telegram_ask(Request::SetChannelToken { channel: TELEGRAM.to_owned(), token: words });
    }

    pub fn telegram_new_code(&mut self) {
        self.telegram_ask(Request::NewPairingCode { channel: TELEGRAM.to_owned() });
    }

    pub fn telegram_unpair(&mut self) {
        self.telegram_ask(Request::UnpairChannel { channel: TELEGRAM.to_owned() });
    }

    pub fn telegram_ask_remove(&mut self) {
        self.telegram.confirm_remove = true;
    }

    pub fn telegram_cancel_remove(&mut self) {
        self.telegram.confirm_remove = false;
    }

    /// The confirmed removal: the daemon turns it off, unpairs, forgets its messages and deletes the token from the Keychain.
    pub fn telegram_remove(&mut self) {
        self.telegram.token = TextEdit::default();
        self.telegram_ask(Request::RemoveChannel { channel: TELEGRAM.to_owned() });
    }

    /// The masked field of the token.
    pub fn telegram_token_mut(&mut self) -> &mut TextEdit {
        &mut self.telegram.token
    }

    /// The daemon pushed the channel (paired, unpaired, a problem, a code made).
    pub fn telegram_changed(&mut self, info: ChannelInfo) {
        if info.channel == TELEGRAM {
            self.telegram_take(info);
        }
    }

    fn telegram_take(&mut self, info: ChannelInfo) {
        if info.state != ChannelState::NeedsToken {
            self.telegram.token = TextEdit::default();
        }
        if self.telegram.want_focus && info.state == ChannelState::NeedsToken {
            self.focus_next = Some("telegram-token-input".to_owned());
            self.telegram.want_focus = false;
        }
        if !info.on {
            self.telegram.confirm_remove = false;
        }
        self.telegram.info = Some(info);
    }

    /// A reply to one of our requests (and no other). Returns whether it was one.
    pub fn telegram_reply(&mut self, id: u64, reply: &Reply) -> bool {
        let Some(what) = self.telegram.pending.remove(&id) else { return false };
        match reply {
            Reply::Channel { channel } => {
                self.telegram_take(channel.clone());
                if what == Pending::Card {
                    self.telegram.busy = false;
                    self.telegram.error = None;
                    self.telegram.confirm_remove = false;
                }
            }
            Reply::Error { message, .. } => {
                if what == Pending::Card {
                    self.telegram.busy = false;
                    self.telegram.error = Some(message.clone());
                }
            }
            _ => {}
        }
        true
    }

    /// The link is gone: nothing asked will be answered, and what was typed is not kept.
    pub fn telegram_link_lost(&mut self) {
        self.telegram.pending.clear();
        self.telegram.busy = false;
        self.telegram.token = TextEdit::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(on: bool, state: ChannelState) -> ChannelInfo {
        ChannelInfo { channel: TELEGRAM.to_owned(), on, state, bot: None, owner: None, code: None, problem: None, dropped: 0 }
    }

    #[test]
    fn a_push_updates_the_card_and_drops_a_typed_token_once_it_is_not_needed() {
        let mut a = App::default();
        a.telegram.token = TextEdit::new("123456:ABC");
        a.telegram_changed(info(true, ChannelState::NeedsToken));
        assert_eq!(a.telegram.token.text, "123456:ABC", "still waiting for it");
        a.telegram_changed(info(true, ChannelState::Pairing));
        assert!(a.telegram.token.text.is_empty(), "the token is not kept once the daemon has it");
        assert!(a.telegram.on());
    }

    #[test]
    fn a_refusal_shows_on_the_card_and_frees_it() {
        let mut a = App::default();
        a.telegram.busy = true;
        a.telegram.pending.insert(7, Pending::Card);
        let refused = Reply::Error { code: neko_protocol::ErrorCode::Refused, message: "Telegram did not accept that token.".into() };
        assert!(a.telegram_reply(7, &refused));
        assert!(!a.telegram.busy);
        assert_eq!(a.telegram.error.as_deref(), Some("Telegram did not accept that token."));
        assert!(!a.telegram_reply(8, &refused), "not ours");
    }
}
