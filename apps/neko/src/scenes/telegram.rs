//! Telegram's scenes (docs/knowledge/channels.md): its card in Settings ▸ Plugins as the person meets it, from the switch off to a
//! paired chat. Placeholder data only: Asha, a bot called neko_test_bot, a code made of letters nobody uses.

use neko_protocol::{ChannelInfo, ChannelState};

use super::with_workspaces;
use crate::state::App;

fn info(on: bool, state: ChannelState) -> ChannelInfo {
    ChannelInfo { channel: "telegram".to_owned(), on, state, bot: None, owner: None, code: None, problem: None, dropped: 0 }
}

fn settings(s: &mut App, i: ChannelInfo) {
    with_workspaces(s);
    s.telegram.info = Some(i);
    s.settings_open = true;
    s.settings_page = crate::plugins::SETTINGS_PAGE;
    s.plugin_ui.view = crate::plugins::View::Detail(crate::plugins::Which::Telegram);
    s.tasks_loaded = true;
    // Searching for it leaves only its card on the page, so the picture shows all of it.
    s.settings_query = rune::TextEdit::new("telegram");
    s.settings_follow_search();
}

/// As it ships: the switch is off.
pub fn settings_off(s: &mut App) {
    settings(s, info(false, ChannelState::Off));
}

/// Switched on: it asks for the bot's token, and says how to get one.
pub fn settings_needs_token(s: &mut App) {
    settings(s, info(true, ChannelState::NeedsToken));
}

/// The token was accepted: the one-time code to send to the bot.
pub fn settings_pairing(s: &mut App) {
    let mut i = info(true, ChannelState::Pairing);
    i.bot = Some("@neko_test_bot".to_owned());
    i.code = Some("K7QM-4TWE".to_owned());
    i.dropped = 2;
    settings(s, i);
}

/// Paired with one chat.
pub fn settings_paired(s: &mut App) {
    let mut i = info(true, ChannelState::Paired);
    i.bot = Some("@neko_test_bot".to_owned());
    i.owner = Some("Asha".to_owned());
    settings(s, i);
}

/// Paired, and Telegram cannot be reached right now.
pub fn settings_problem(s: &mut App) {
    let mut i = info(true, ChannelState::Paired);
    i.bot = Some("@neko_test_bot".to_owned());
    i.owner = Some("Asha".to_owned());
    i.problem = Some("Telegram cannot be reached right now. Neko will keep trying.".to_owned());
    settings(s, i);
}

/// Remove pressed: the card says what goes.
pub fn settings_remove(s: &mut App) {
    settings_paired(s);
    s.telegram.confirm_remove = true;
}
