//! The account band (docs/knowledge/needs-you.md, "The account"): while Claude Code is not installed or not signed in, one band above
//! the composer, on every thread and on New thread, says so with what to do: Open Terminal and the line to copy. Sends stay possible;
//! a refused one keeps its words in the box and says the daemon's message under it. The usage limit has no band: it is one item in
//! Needs you ("Resets at 15:00" when it is known).

use neko_protocol::{FailureKind, Need};
use rune::{El, Tx, col, row, text};
use rune_ui_style::{ButtonVariant, Size, weight};

use crate::state::{App, Effect};
use crate::ui::agent::{PressTx, icon_button, mono};
use crate::ui::base::{Shape, Theme};
use crate::ui::button::Button;
use crate::ui::icons;

/// What the band says: the account item for an agent that is not installed or not signed in (`text`, what to `next`, the `command`).
pub struct Account<'a> {
    pub text: &'a str,
    pub next: Option<&'a str>,
    pub command: Option<&'a str>,
}

/// The account problem the band is for, when Needs you has one. A usage limit is not one: it has no band.
pub fn account(s: &App) -> Option<Account<'_>> {
    s.needs.iter().find_map(|i| match &i.need {
        Need::Account { failure: FailureKind::NotInstalled | FailureKind::NotSignedIn, text, next, command, .. } => Some(Account { text, next: next.as_deref(), command: command.as_deref() }),
        _ => None,
    })
}

/// The band, or None when Claude Code is ready.
pub fn band(s: &App, t: &Theme) -> Option<El> {
    let a = account(s)?;
    let mut words = col().grow(1.0).min_w(0.0).gap(t.space.at(0.5)).child(text(a.text.to_owned()).key("account-band-text").font(weight(t.ty.sm, t.ty.medium)).color(t.ink()).wrap().min_w(0.0));
    if let Some(n) = a.next {
        words = words.child(text(n.to_owned()).key("account-band-next").font(t.ty.sm).color(t.ink_muted()).wrap().min_w(0.0));
    }
    let mut actions = row().gap(t.space.at(1.5)).center_y();
    if let Some(c) = a.command {
        let line = c.to_owned();
        let press: PressTx<App> = std::rc::Rc::new(move |_: &mut App, tx: &mut Tx| tx.copy(line.clone()));
        actions = actions.child(text(c.to_owned()).key("account-band-command").font(mono(t, weight(t.ty.sm, t.ty.regular))).color(t.ink_muted()).truncate().min_w(0.0)).child(icon_button(t, "account-band-copy", "Copy the command", &icons::COPY, None, false, Some(press)));
    }
    actions = actions.child(Button::<App>::new("account-band-terminal", "Open Terminal").variant(ButtonVariant::Secondary).size(Size::Sm).on_press(|s: &mut App| s.effects.push(Effect::OpenTerminal)).build(t));
    let label = [Some(a.text), a.next, a.command].into_iter().flatten().collect::<Vec<_>>().join(" ");
    Some(
        crate::view::well(t, row().key("account-band").role("group").label(label).w_full().gap(t.space.at(3.0)).px(t.space.at(3.5)).py(t.space.at(2.5)).center_y().flex_wrap().radius(t.radius.lg).round_as(t))
            .child(words)
            .child(actions),
    )
}
