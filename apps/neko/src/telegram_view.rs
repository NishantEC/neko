//! Telegram on screen (docs/knowledge/channels.md): its card in Settings ▸ Plugins, under the Browser's. A switch; then, as far as it
//! has got, the bot token (a masked field), the one-time code to send to the bot, or whom it is paired with; Unpair; Remove with what
//! goes. Flat: a hairline card, no shadow, no focus ring unless the keyboard is driving.

use std::rc::Rc;

use neko_protocol::{ChannelInfo, ChannelState};
use rune::{El, Tx, col, el, row, text};
use rune_ui_style::{ButtonVariant, Size, weight};

use crate::state::App;
use crate::ui::agent::{PressTx, icon_button, mono};
use crate::ui::base::{Shape, Theme, glyph, paint};
use crate::ui::icons;
use crate::ui::input::Input;
use crate::ui::portrait::{Activity, Portrait};
use crate::ui::switch::Switch;

/// The state in a few words.
pub fn state_words(info: Option<&ChannelInfo>) -> &'static str {
    match info.map(|i| i.state) {
        None | Some(ChannelState::Off) => "Off",
        Some(ChannelState::NeedsToken) => "Needs a bot token",
        Some(ChannelState::Pairing) => "Waiting for the code",
        Some(ChannelState::Paired) => "Paired",
    }
}

fn note_line(t: &Theme, key: &str, icon: &'static rune::Icon, ink: rune::Color, words: &str) -> El {
    row()
        .key(key.to_owned())
        .role("status")
        .label(words.to_owned())
        .w_full()
        .gap(t.metrics.gap)
        .items_start()
        .child(row().size(t.control.icon, t.ty.sm.line_height.max(t.control.icon)).center().child(glyph(icon, t.control.icon, ink)))
        .child(text(words.to_owned()).font(t.ty.sm).color(ink).wrap().min_w(0.0).shrink().a11y_hidden())
}

fn quiet(t: &Theme, key: &str, words: impl Into<String>) -> El {
    text(words.into()).key(key.to_owned()).font(t.ty.sm).color(t.ink_faint()).wrap().min_w(0.0)
}

fn plain(t: &Theme, key: &str, words: impl Into<String>) -> El {
    text(words.into()).key(key.to_owned()).font(t.ty.base).color(t.ink_muted()).wrap().min_w(0.0)
}

/// The code to send, in monospace, with Copy.
fn code_line(t: &Theme, code: &str) -> El {
    let w = code.to_owned();
    let press: PressTx<App> = Rc::new(move |_: &mut App, tx: &mut Tx| tx.copy(w.clone()));
    paint(row().key("telegram-code-line").w_full().h(t.control.md).pl(t.space.at(3.0)).pr(t.space.at(1.0)).gap(t.space.at(2.0)).center_y().radius(t.radius.md).round_as(t), &t.mat.well.base)
        .child(text(code.to_owned()).key("telegram-code").label(format!("Pairing code {code}")).font(weight(mono(t, t.ty.md), t.ty.semibold)).color(t.ink()).selectable(true).grow(1.0).min_w(0.0))
        .child(icon_button(t, "telegram-code-copy", "Copy the code", &icons::COPY, None, false, Some(press)))
}

/// Telegram's card: it ships inside Neko and is off until it is switched on.
pub fn plugin_card(s: &App, t: &Theme) -> El {
    let info = s.telegram.info.clone();
    let on = info.as_ref().is_some_and(|i| i.on);
    let busy = s.telegram.busy;
    let state = info.as_ref().map(|i| i.state);
    let tile = Portrait::new("telegram-tile", "Telegram", 40.0).face(row().size(40.0, 40.0).center().child(glyph(&crate::icons::PLANE, 18.4, t.ink_muted()))).ground(crate::plugins_view::tile_ground(t)).state(Activity::None).decorative(true).build(t);
    let who = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(t.space.at(0.5))
        .child(text("Telegram").key("telegram-card-name").role("heading").level(3).font(weight(t.ty.md, t.ty.semibold)).color(t.ink()).truncate().min_w(0.0))
        .child(text(if on { format!("Comes with Neko. {}", state_words(info.as_ref())) } else { "Comes with Neko".to_owned() }).key("telegram-card-kind").font(t.ty.sm).color(t.ink_faint()).truncate().min_w(0.0));
    let switch = Switch::<App>::new("telegram-switch", format!("Telegram is {}", if on { "on" } else { "off" }), on).disabled(busy || info.is_none() || s.plugin_ui.safe).on_toggle(move |s: &mut App| s.set_telegram_on(!on)).build(t);
    let head = row().w_full().gap(t.space.at(3.0)).center_y().child(tile).child(who).child(switch);

    let mut card = col().key("telegram-card").role("group").label(format!("Telegram: {}", state_words(info.as_ref()))).w_full().padding(t.metrics.inset).gap(t.space.at(3.0)).radius(t.radius.xl).round_as(t);
    card = paint(card, &t.mat.slab.base).child(head);
    card = card.child(plain(t, "telegram-card-about", "Get what is waiting for you in Telegram, and answer from your phone: Allow or Deny a request, pick an answer, approve a plan, or reply to a message to send words into a thread."));

    match (state, info.as_ref()) {
        (Some(ChannelState::NeedsToken), _) => {
            let empty = s.telegram.token.text.trim().is_empty();
            let input = Input::new("telegram-token", &s.telegram.token, |s: &mut App| s.telegram_token_mut())
                .name("Bot token")
                .description("Kept in the Keychain. Neko never shows it again.")
                .placeholder("123456:ABC-DEF…")
                .secure()
                .width(340.0)
                .on_submit(|s: &mut App| s.telegram_connect())
                .build(t);
            let connect = crate::controls::Control::<App>::new("telegram-connect", "Connect").name("Connect Telegram with this token").size(Size::Sm).disabled(empty || busy).on_press(|s: &mut App| s.telegram_connect()).build(t);
            card = card
                .child(plain(t, "telegram-steps", "1. In Telegram, message @BotFather and send /newbot. It makes a bot of your own and gives you a token.\n2. Paste the token here."))
                .child(row().gap(t.space.at(2.0)).center_y().flex_wrap().child(input).child(connect));
        }
        (Some(ChannelState::Pairing), Some(i)) => {
            let bot = i.bot.clone().unwrap_or_else(|| "your bot".to_owned());
            card = card.child(plain(t, "telegram-pair-words", format!("Open {bot} in Telegram and send it this code. It works once, for ten minutes. The chat that sends it becomes the only chat Neko listens to.")));
            if let Some(code) = &i.code {
                card = card.child(code_line(t, code));
            }
            card = card.child(
                row().w_full().gap(t.space.at(2.0)).center_y().child(crate::controls::Control::<App>::new("telegram-new-code", "New code").variant(ButtonVariant::Secondary).size(Size::Sm).disabled(busy).on_press(|s: &mut App| s.telegram_new_code()).build(t)),
            );
        }
        (Some(ChannelState::Paired), Some(i)) => {
            let owner = i.owner.clone().unwrap_or_else(|| "your chat".to_owned());
            let bot = i.bot.clone().map(|b| format!(" through {b}")).unwrap_or_default();
            card = card.child(
                row()
                    .key("telegram-paired")
                    .role("status")
                    .label(format!("Paired with {owner}{bot}"))
                    .w_full()
                    .gap(t.space.at(2.0))
                    .center_y()
                    .child(glyph(&icons::CIRCLE_CHECK, t.control.icon, t.ink_muted()))
                    .child(text(format!("Paired with {owner}{bot}")).font(weight(t.ty.base, t.ty.medium)).color(t.ink()).wrap().min_w(0.0).a11y_hidden()),
            );
            card = card.child(
                row().w_full().gap(t.space.at(2.0)).center_y().child(crate::controls::Control::<App>::new("telegram-unpair", "Unpair").name("Unpair this chat").variant(ButtonVariant::Secondary).size(Size::Sm).disabled(busy).on_press(|s: &mut App| s.telegram_unpair()).build(t)),
            );
        }
        _ => {}
    }

    // What it will and will not do, always said.
    card = card.child(
        col()
            .key("telegram-card-rules")
            .role("list")
            .label("What it will and will not do")
            .w_full()
            .gap(t.space.at(1.0))
            .child(quiet(t, "telegram-rule-owner", "Only the chat you pair counts. Messages from anyone else are dropped."))
            .child(quiet(t, "telegram-rule-open", "A request that deletes, a plugin's approval and anything that sends for you say Open Neko to answer this."))
            .child(quiet(t, "telegram-rule-sleep", "Neko reads Telegram only while this Mac is awake. While it sleeps nothing is sent; what waits goes when it wakes."))
            .child(quiet(t, "telegram-rule-net", "No public address: Neko asks Telegram for messages. Turn it off and it stops.")),
    );
    if let Some(i) = info.as_ref().filter(|i| i.on) {
        if i.dropped > 0 {
            let n = i.dropped;
            card = card.child(quiet(t, "telegram-dropped", format!("{} from other chats {} ignored since Neko started.", neko_protocol::words::plural(n as usize, "message", "messages"), if n == 1 { "was" } else { "were" })));
        }
        if let Some(why) = &i.problem {
            card = card.child(note_line(t, "telegram-card-problem", &icons::WARNING, t.c.warning.fg, why));
        }
    }
    if let Some(why) = &s.telegram.error {
        card = card.child(note_line(t, "telegram-card-error", &icons::WARNING, t.c.danger.fg, why));
    }

    // Remove: names what goes.
    if info.as_ref().is_some_and(|i| i.on || i.bot.is_some()) {
        card = card.child(el().w_full().h(1.0).fill(t.c.line));
        if s.telegram.confirm_remove {
            card = card.child(
                paint(col().key("telegram-remove-confirm").role("group").label("Remove Telegram").w_full().padding(t.space.at(3.0)).gap(t.space.at(3.0)).radius(t.radius.lg).round_as(t), &t.mat.well.base)
                    .child(text("Remove Telegram?").font(weight(t.ty.sm, t.ty.semibold)).color(t.ink()).wrap().min_w(0.0))
                    .child(text("It turns Telegram off, forgets the chat you paired, and deletes the bot token from the Keychain. Nothing of it stays on this Mac. The bot itself stays in Telegram: delete it with @BotFather if you want it gone. This cannot be undone.").key("telegram-remove-words").font(t.ty.sm).color(t.ink_muted()).wrap().min_w(0.0))
                    .child(
                        row()
                            .gap(t.space.at(2.0))
                            .center_y()
                            .child(crate::controls::Control::<App>::new("telegram-remove-go", "Remove and delete").name("Remove Telegram and delete the token").variant(ButtonVariant::Destructive).size(Size::Sm).disabled(busy).on_press(|s: &mut App| s.telegram_remove()).build(t))
                            .child(crate::controls::Control::<App>::new("telegram-remove-cancel", "Cancel").variant(ButtonVariant::Secondary).size(Size::Sm).on_press(|s: &mut App| s.telegram_cancel_remove()).build(t)),
                    ),
            );
        } else {
            card = card.child(
                row().w_full().gap(t.space.at(3.0)).center_y().child(quiet(t, "telegram-card-saved", "Remove forgets the chat and the token.").grow(1.0)).child(
                    crate::controls::Control::<App>::new("telegram-remove", "Remove…").name("Remove Telegram").variant(ButtonVariant::Secondary).size(Size::Sm).disabled(busy).on_press(|s: &mut App| s.telegram_ask_remove()).build(t),
                ),
            );
        }
    }
    card
}
