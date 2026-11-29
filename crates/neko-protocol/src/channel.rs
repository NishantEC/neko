//! A chat channel on the wire (docs/knowledge/channels.md, protocol 35): whether it is on, whether it has its bot, and whom it is
//! paired with. The shapes only; the daemon's `channels` module fills them. The bot's token is never in a reply: it goes up once in
//! `set_channel_token` and into the Keychain.

use serde::{Deserialize, Serialize};

/// The channel Neko ships first.
pub const TELEGRAM: &str = "telegram";

/// How far a channel has got.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChannelState {
    /// The plugin is off: nothing is polled and nothing is sent.
    Off,
    /// On, and waiting for the bot's token.
    NeedsToken,
    /// On, with a bot, and waiting for the person to send the one-time code to it.
    Pairing,
    /// On, and the paired chat is the only one that counts.
    Paired,
}

/// A channel as Settings shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelInfo {
    /// `telegram`.
    pub channel: String,
    pub on: bool,
    pub state: ChannelState,
    /// The bot's address ("@neko_test_bot"), once its token was accepted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot: Option<String>,
    /// Whom it is paired with, as Telegram names them (their first name), while paired.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    /// The one-time code to send to the bot, while pairing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// A plain sentence when something is wrong (Telegram cannot be reached, the token was refused).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    /// How many messages from other chats were dropped since the daemon started.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub dropped: u32,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_off_channel_is_small_on_the_wire() {
        let c = ChannelInfo { channel: TELEGRAM.into(), on: false, state: ChannelState::Off, bot: None, owner: None, code: None, problem: None, dropped: 0 };
        assert_eq!(serde_json::to_string(&c).unwrap(), r#"{"channel":"telegram","on":false,"state":"off"}"#);
        assert_eq!(serde_json::from_str::<ChannelInfo>(r#"{"channel":"telegram","on":false,"state":"off"}"#).unwrap(), c);
    }
}
