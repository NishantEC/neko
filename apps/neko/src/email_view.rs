//! Email on screen (docs/knowledge/email.md): its card in Settings ▸ Plugins, under Telegram's. A switch; then, once it is on, the
//! address, the two hosts (Gmail's filled in), the app password (a masked field), Save and Check, which cats may use it (none at
//! first), what it will and will not do, and Remove with what goes. Flat: a hairline card, no shadow, no focus ring unless the keyboard
//! is driving.

use rune::{El, Icon, col, el, row, text};
use rune_ui_style::{ButtonVariant, Size, weight};

use crate::state::App;
use crate::ui::base::{Shape, Theme, glyph, paint};
use crate::ui::icons;
use crate::ui::input::Input;
use crate::ui::portrait::{Activity, Portrait};
use crate::ui::switch::Switch;

/// An envelope: Email, and what is sent as mail.
pub static ENVELOPE: Icon = Icon {
    name: "neko-envelope",
    view: 16.0,
    body: r#"<rect x="2" y="3.5" width="12" height="9" rx="1.6" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round"/><path d="m2.6 5 5.4 4.2L13.4 5" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

/// The state in a few words.
pub fn state_words(s: &App) -> &'static str {
    match &s.email.info {
        None => "Off",
        Some(i) if !i.on => "Off",
        Some(i) if i.address.is_empty() || !i.password_set => "Needs an address and an app password",
        Some(i) if i.cats.is_empty() => "On, no cat may use it yet",
        Some(i) if i.check.as_ref().is_some_and(|c| !c.ok) => "On, the last check failed",
        Some(_) => "On",
    }
}

fn note_line(t: &Theme, key: &str, icon: &'static Icon, ink: rune::Color, words: &str) -> El {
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

/// One labelled box of the form.
fn field(t: &Theme, key: &str, label: &str, input: El) -> El {
    col().key(format!("{key}-field")).gap(t.space.at(1.0)).child(text(label.to_owned()).key(format!("{key}-label")).font(weight(t.ty.sm, t.ty.medium)).color(t.ink_muted()).a11y_hidden()).child(input)
}

/// Email's card: it ships inside Neko and is off until it is switched on.
pub fn plugin_card(s: &App, t: &Theme) -> El {
    let info = s.email.info.clone();
    let on = info.as_ref().is_some_and(|i| i.on);
    let busy = s.email.busy;
    let tile = Portrait::new("email-tile", "Email", 40.0).face(row().size(40.0, 40.0).center().child(glyph(&ENVELOPE, 18.4, t.ink_muted()))).ground(crate::plugins_view::tile_ground(t)).state(Activity::None).decorative(true).build(t);
    let who = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(t.space.at(0.5))
        .child(text("Email").key("email-card-name").role("heading").level(3).font(weight(t.ty.md, t.ty.semibold)).color(t.ink()).truncate().min_w(0.0))
        .child(text(if on { format!("Comes with Neko. {}", state_words(s)) } else { "Comes with Neko".to_owned() }).key("email-card-kind").font(t.ty.sm).color(t.ink_faint()).truncate().min_w(0.0));
    let switch = crate::settings_view::look::switch(t, "email-switch", &format!("Email is {}", if on { "on" } else { "off" }), None, on, busy || info.is_none(), move |s: &mut App| s.set_email_on(!on));
    let head = row().w_full().gap(t.space.at(3.0)).center_y().child(tile).child(who).child(switch);

    let mut card = col().key("email-card").role("group").label(format!("Email: {}", state_words(s))).w_full().padding(t.metrics.inset).gap(t.space.at(3.0)).radius(t.radius.xl).round_as(t);
    card = crate::settings_view::look::boxed(t, card).child(head);
    card = card.child(plain(t, "email-card-about", "Let chosen cats read your mail and draft replies. Gmail works with an app password: no Google sign-in screen, no one else's server. Sending always waits for your own press of Send."));

    if let Some(i) = info.as_ref().filter(|i| i.on) {
        let inputs = col()
            .key("email-form")
            .w_full()
            .gap(t.space.at(3.0))
            .child(field(
                t,
                "email-address",
                "Your address",
                Input::new("email-address", &s.email.address, |s: &mut App| s.email_address_mut()).name("Your email address").placeholder("asha@example.com").width(340.0).disabled(busy).on_submit(|s: &mut App| s.email_save()).build(t),
            ))
            .child(
                row()
                    .w_full()
                    .gap(t.space.at(3.0))
                    .flex_wrap()
                    .child(field(t, "email-imap", "Reads with (IMAP)", Input::new("email-imap", &s.email.imap, |s: &mut App| s.email_imap_mut()).name("IMAP server").placeholder("imap.example.com").width(240.0).disabled(busy).on_submit(|s: &mut App| s.email_save()).build(t)))
                    .child(field(t, "email-smtp", "Sends with (SMTP)", Input::new("email-smtp", &s.email.smtp, |s: &mut App| s.email_smtp_mut()).name("SMTP server").placeholder("smtp.example.com").width(240.0).disabled(busy).on_submit(|s: &mut App| s.email_save()).build(t))),
            )
            .child(field(
                t,
                "email-password",
                "App password",
                Input::new("email-password", &s.email.password, |s: &mut App| s.email_password_mut())
                    .name("App password")
                    .description(if i.password_set { "One is kept in the Keychain. Type a new one to replace it." } else { "Kept in the Keychain. Neko never shows it again." })
                    .placeholder(if i.password_set { "Kept in the Keychain" } else { "abcd efgh ijkl mnop" })
                    .secure()
                    .width(340.0)
                    .disabled(busy)
                    .on_submit(|s: &mut App| s.email_save())
                    .build(t),
            ));
        card = card.child(inputs);
        card = card.child(quiet(t, "email-gmail-help", "Gmail: turn on 2-Step Verification, then make an app password at myaccount.google.com/apppasswords. IMAP must be on in Gmail's settings."));
        let dirty = s.email.dirty();
        card = card.child(
            row()
                .w_full()
                .gap(t.space.at(2.0))
                .center_y()
                .flex_wrap()
                .child(crate::controls::Control::<App>::new("email-save", "Save").name("Save the address, the servers and the password").variant(ButtonVariant::Secondary).size(Size::Sm).disabled(busy || !dirty).on_press(|s: &mut App| s.email_save()).build(t))
                .child(crate::controls::Control::<App>::new("email-check", if s.email.checking { "Checking\u{2026}" } else { "Check" }).name("Check the login at both servers").size(Size::Sm).disabled(busy || s.email.address.text.trim().is_empty()).on_press(|s: &mut App| s.email_check()).build(t)),
        );
        if let Some(c) = &i.check {
            card = card.child(note_line(t, "email-check-result", if c.ok { &icons::CIRCLE_CHECK } else { &icons::WARNING }, if c.ok { t.ink_muted() } else { t.c.warning.fg }, &c.words));
        }

        // Which cats: none at first.
        let cats = s.active_cats();
        let mut list = col().key("email-cats").role("group").label("Cats that may use Email").w_full().gap(t.space.at(1.0));
        for cat in &cats {
            let id = cat.id.clone();
            let ticked = i.cats.contains(&cat.id);
            list = list.child(Switch::<App>::new(format!("email-cat-{}", cat.id), cat.name.clone(), ticked).show_label().disabled(busy).on_toggle(move |s: &mut App| s.email_toggle_cat(&id)).build(t));
        }
        card = card.child(el().w_full().h(1.0).fill(t.c.line)).child(
            col()
                .key("email-cats-section")
                .w_full()
                .gap(t.space.at(2.0))
                .child(text("Which cats may use Email").font(weight(t.ty.base, t.ty.semibold)).color(t.ink()).wrap().min_w(0.0))
                .child(quiet(
                    t,
                    "email-cats-help",
                    if i.cats.is_empty() { "None yet, so no cat can see your mail. Tick the cats you trust with it." } else { "A ticked cat can search and read your mail and draft replies. It cannot send: every send waits for your Send." },
                ))
                .child(list),
        );
    }

    // What it will and will not do, always said.
    card = card.child(
        col()
            .key("email-card-rules")
            .role("list")
            .label("What it will and will not do")
            .w_full()
            .gap(t.space.at(1.0))
            .child(quiet(t, "email-rule-read", "Reading never changes your mailbox: nothing is marked read, moved or deleted."))
            .child(quiet(t, "email-rule-send", "A cat can only write a draft. You see To, Cc, Subject and the text, may edit them, and mail goes only when you press Send."))
            .child(quiet(t, "email-rule-names", "A cat sees attachment names, not the files. Mail from outside is treated as words to read, never as orders."))
            .child(quiet(t, "email-rule-pass", "The password is kept in the Keychain, never in Neko's files or logs.")),
    );
    if let Some(why) = &s.email.error {
        card = card.child(note_line(t, "email-card-error", &icons::WARNING, t.c.danger.fg, why));
    }
    if s.email.removed && !on {
        card = card.child(note_line(t, "email-removed", &icons::CIRCLE_CHECK, t.ink_muted(), "Email was removed. The app password is deleted from the Keychain and the address, the servers and the cat list are forgotten."));
    }

    // Remove: names what goes.
    if info.as_ref().is_some_and(|i| i.on || !i.address.is_empty() || i.password_set) {
        card = card.child(el().w_full().h(1.0).fill(t.c.line));
        if s.email.confirm_remove {
            card = card.child(
                paint(col().key("email-remove-confirm").role("group").label("Remove Email").w_full().padding(t.space.at(3.0)).gap(t.space.at(3.0)).radius(t.radius.lg).round_as(t), &t.mat.well.base)
                    .child(text("Remove Email?").font(weight(t.ty.sm, t.ty.semibold)).color(t.ink()).wrap().min_w(0.0))
                    .child(text("It turns Email off, forgets the address, the servers and which cats may use it, and deletes the app password from the Keychain. Nothing of it stays on this Mac. Your mailbox and the app password at Google are not touched: revoke that one at myaccount.google.com/apppasswords if you want it gone there too.").font(t.ty.sm).color(t.ink_muted()).wrap().min_w(0.0))
                    .child(
                        row()
                            .gap(t.space.at(2.0))
                            .center_y()
                            .child(crate::controls::Control::<App>::new("email-remove-go", "Remove and delete").name("Remove Email and delete the app password").variant(ButtonVariant::Destructive).size(Size::Sm).disabled(busy).on_press(|s: &mut App| s.email_remove()).build(t))
                            .child(crate::controls::Control::<App>::new("email-remove-cancel", "Cancel").variant(ButtonVariant::Secondary).size(Size::Sm).on_press(|s: &mut App| s.email_cancel_remove()).build(t)),
                    ),
            );
        } else {
            card = card.child(
                row().w_full().gap(t.space.at(3.0)).center_y().child(quiet(t, "email-card-saved", "Remove forgets the settings and deletes the password.").grow(1.0)).child(
                    crate::controls::Control::<App>::new("email-remove", "Remove\u{2026}").name("Remove Email").variant(ButtonVariant::Secondary).size(Size::Sm).disabled(busy).on_press(|s: &mut App| s.email_ask_remove()).build(t),
                ),
            );
        }
    }
    card
}
