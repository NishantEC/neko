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

/// The one sentence under the title: what to do, never the command itself (it has its own line, copyable) and never what the title
/// said. The daemon's longer `next` stays for the places that have no command line of their own.
pub fn sentence(failure: FailureKind) -> &'static str {
    match failure {
        FailureKind::NotInstalled => "Paste this line in Terminal to install it, then check again.",
        _ => "Run this line in Terminal to sign in, then check again.",
    }
}

/// The band, or None when Claude Code is ready. House style: a title, one sentence, the line to copy, then the buttons, stacked so
/// that no column is squeezed beside another at any width.
pub fn band(s: &App, t: &Theme) -> Option<El> {
    let (failure, a) = s.needs.iter().find_map(|i| match &i.need {
        Need::Account { failure: f @ (FailureKind::NotInstalled | FailureKind::NotSignedIn), text, next, command, .. } => Some((*f, Account { text, next: next.as_deref(), command: command.as_deref() })),
        _ => None,
    })?;
    let say = sentence(failure);
    let mut card = col().gap(t.space.at(3.0)).child(
        col()
            .gap(t.space.at(0.5))
            .child(text(a.text.to_owned()).key("account-band-text").font(weight(t.ty.base, t.ty.semibold)).color(t.ink()).wrap().min_w(0.0))
            .child(text(say).key("account-band-next").font(t.ty.sm).color(t.ink_muted()).wrap().min_w(0.0)),
    );
    if let Some(c) = a.command {
        let line = c.to_owned();
        let press: PressTx<App> = std::rc::Rc::new(move |_: &mut App, tx: &mut Tx| tx.copy(line.clone()));
        card = card.child(
            row()
                .w_full()
                .gap(t.space.at(1.5))
                .center_y()
                .child(text(c.to_owned()).key("account-band-command").font(mono(t, weight(t.ty.sm, t.ty.regular))).color(t.ink()).wrap().min_w(0.0).grow(1.0))
                .child(icon_button(t, "account-band-copy", "Copy the command", &icons::COPY, None, false, Some(press))),
        );
    }
    let actions = row()
        .gap(t.space.at(2.0))
        .center_y()
        .child(Button::<App>::new("account-band-check", "Check again").variant(ButtonVariant::Secondary).size(Size::Sm).on_press(|s: &mut App| s.check_account_again()).build(t))
        .child(Button::<App>::new("account-band-terminal", "Open Terminal").variant(ButtonVariant::Ghost).size(Size::Sm).on_press(|s: &mut App| s.effects.push(Effect::OpenTerminal)).build(t));
    let label = [Some(a.text), Some(say), a.command].into_iter().flatten().collect::<Vec<_>>().join(" ");
    Some(crate::view::well(t, col().key("account-band").role("group").label(label).w_full().px(t.space.at(4.0)).py(t.space.at(3.5)).radius(t.radius.lg).round_as(t)).child(card.child(actions)))
}

impl App {
    /// "Check again": the daemon looks at Claude Code afresh (a Settings read does it while the account is in trouble) and Needs you
    /// follows; the band goes by itself when it is fixed.
    pub fn check_account_again(&mut self) {
        self.send(neko_protocol::Request::ListRuntimes);
        self.toasts.push(crate::ui::toast::ToastSpec::new("Looking for Claude Code again"));
    }
}
