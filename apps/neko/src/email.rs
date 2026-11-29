//! Email in the window (docs/knowledge/email.md): what the daemon last said about the plugin, the switch, the address, the two hosts and
//! the app password being typed, Check, which cats may use it, and Remove. The drawing is `email_view.rs`.
//!
//! The password is typed into a masked field, sent once with `save_email` and dropped here at once; no reply carries it back and the
//! window never draws it. Check saves what is typed first (so it tests what the person sees), then asks the daemon to log in.

use std::collections::HashMap;

use neko_protocol::{EmailInfo, Reply, Request};
use rune::TextEdit;

use crate::state::App;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pending {
    /// The card (a switch, Save, a cat, Remove): it is busy until the daemon answers.
    Card,
    /// Save, and then Check as soon as it is kept.
    SaveThenCheck,
    /// The login test itself.
    Check,
    /// Asked again: changes nothing on the card.
    Info,
}

#[derive(Default)]
pub struct State {
    /// The plugin: None until the daemon says.
    pub info: Option<EmailInfo>,
    pending: HashMap<u64, Pending>,
    pub address: TextEdit,
    pub imap: TextEdit,
    pub smtp: TextEdit,
    /// The masked field for the app password.
    pub password: TextEdit,
    /// The boxes were filled from what the daemon keeps (once, and again after Remove).
    filled: bool,
    pub busy: bool,
    /// The login test is running.
    pub checking: bool,
    /// A refusal in words (that is not an address), shown on the card.
    pub error: Option<String>,
    /// Remove was pressed: the card asks once more, saying what goes.
    pub confirm_remove: bool,
    /// Remove was done: the card says what was deleted, until it is turned on again.
    pub removed: bool,
    /// The switch was just turned on: the address box takes the keyboard when it shows.
    want_focus: bool,
}

impl State {
    pub fn on(&self) -> bool {
        self.info.as_ref().is_some_and(|i| i.on)
    }

    /// What is typed differs from what the daemon keeps (a password typed counts).
    pub fn dirty(&self) -> bool {
        let Some(i) = &self.info else { return false };
        self.address.text.trim() != i.address || self.imap.text.trim() != i.imap_host || self.smtp.text.trim() != i.smtp_host || !self.password.text.is_empty()
    }
}

impl App {
    pub fn email_ask_info(&mut self) {
        if let Some(id) = self.send(Request::GetEmail) {
            self.email.pending.insert(id, Pending::Info);
        }
    }

    fn email_ask(&mut self, r: Request, what: Pending) {
        if let Some(id) = self.send(r) {
            self.email.pending.insert(id, what);
            self.email.busy = true;
            self.email.checking = what == Pending::Check;
            self.email.error = None;
        }
    }

    /// The switch on the card.
    pub fn set_email_on(&mut self, on: bool) {
        self.email.want_focus = on;
        self.email.confirm_remove = false;
        if on {
            self.email.removed = false;
        }
        self.email_ask(Request::SetEmailOn { on }, Pending::Card);
    }

    fn email_save_request(&mut self) -> Request {
        let word = |e: &TextEdit| e.text.trim().to_owned();
        let password = std::mem::take(&mut self.email.password).text.clone();
        Request::SaveEmail { address: word(&self.email.address), imap_host: word(&self.email.imap), smtp_host: word(&self.email.smtp), password: Some(password).filter(|p| !p.trim().is_empty()) }
    }

    /// Save: the typed address and hosts, and the password when one was typed. The password goes to the daemon once and is dropped here.
    pub fn email_save(&mut self) {
        let r = self.email_save_request();
        self.email_ask(r, Pending::Card);
    }

    /// Check: saves what is typed, then tests both logins.
    pub fn email_check(&mut self) {
        let r = if self.email.dirty() { self.email_save_request() } else { Request::CheckEmail };
        let what = if matches!(r, Request::CheckEmail) { Pending::Check } else { Pending::SaveThenCheck };
        self.email_ask(r, what);
        self.email.checking = true;
    }

    /// A cat's tick: exactly the ticked cats are sent.
    pub fn email_toggle_cat(&mut self, cat: &str) {
        let Some(info) = &self.email.info else { return };
        let mut cats = info.cats.clone();
        if let Some(i) = cats.iter().position(|c| c == cat) {
            cats.remove(i);
        } else {
            cats.push(cat.to_owned());
        }
        self.email_ask(Request::SetEmailCats { cats }, Pending::Card);
    }

    pub fn email_ask_remove(&mut self) {
        self.email.confirm_remove = true;
    }

    pub fn email_cancel_remove(&mut self) {
        self.email.confirm_remove = false;
    }

    /// The confirmed removal: off, the settings forgotten, the app password deleted from the Keychain.
    pub fn email_remove(&mut self) {
        self.email.password = TextEdit::default();
        self.email_ask(Request::RemoveEmail, Pending::Card);
    }

    pub fn email_address_mut(&mut self) -> &mut TextEdit {
        &mut self.email.address
    }

    pub fn email_imap_mut(&mut self) -> &mut TextEdit {
        &mut self.email.imap
    }

    pub fn email_smtp_mut(&mut self) -> &mut TextEdit {
        &mut self.email.smtp
    }

    pub fn email_password_mut(&mut self) -> &mut TextEdit {
        &mut self.email.password
    }

    /// The daemon pushed the plugin (a check finished, a cat was ticked on another screen).
    pub fn email_changed(&mut self, info: EmailInfo) {
        self.email_take(info);
    }

    fn email_take(&mut self, info: EmailInfo) {
        // The boxes show what is kept, once; after that what is typed is the person's until Save.
        let forgotten = info.address.is_empty() && !info.on && !info.password_set;
        if !self.email.filled || (forgotten && !self.email.dirty()) {
            self.email.address = TextEdit::new(info.address.clone());
            self.email.imap = TextEdit::new(info.imap_host.clone());
            self.email.smtp = TextEdit::new(info.smtp_host.clone());
            self.email.filled = true;
        }
        if self.email.want_focus && info.on {
            self.focus_next = Some("email-address-input".to_owned());
            self.email.want_focus = false;
        }
        if !info.on {
            self.email.confirm_remove = false;
        }
        self.email.info = Some(info);
    }

    /// A reply to one of our requests (and no other). Returns whether it was one.
    pub fn email_reply(&mut self, id: u64, reply: &Reply) -> bool {
        let Some(what) = self.email.pending.remove(&id) else { return false };
        match reply {
            Reply::Email { email } => {
                let was_remove = self.email.confirm_remove && !email.on && email.address.is_empty() && !email.password_set;
                self.email_take(email.clone());
                if what == Pending::SaveThenCheck {
                    // Kept; now the login test.
                    self.email_ask(Request::CheckEmail, Pending::Check);
                    self.email.checking = true;
                    return true;
                }
                if what != Pending::Info {
                    self.email.busy = false;
                    self.email.checking = false;
                    self.email.error = None;
                    self.email.confirm_remove = false;
                    if was_remove {
                        self.email.removed = true;
                    }
                }
            }
            Reply::Error { message, .. } => {
                if what != Pending::Info {
                    self.email.busy = false;
                    self.email.checking = false;
                    self.email.error = Some(message.clone());
                }
            }
            _ => {}
        }
        true
    }

    /// The link is gone: nothing asked will be answered, and the typed password is not kept.
    pub fn email_link_lost(&mut self) {
        self.email.pending.clear();
        self.email.busy = false;
        self.email.checking = false;
        self.email.password = TextEdit::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use neko_protocol::email::{EmailCheck, GMAIL_IMAP, GMAIL_SMTP};

    fn info(on: bool) -> EmailInfo {
        EmailInfo { on, address: String::new(), imap_host: GMAIL_IMAP.into(), smtp_host: GMAIL_SMTP.into(), password_set: false, cats: vec![], check: None }
    }

    #[test]
    fn the_boxes_start_with_gmail_filled_in_and_a_typed_password_is_dropped_when_sent() {
        let mut a = App::default();
        a.email_changed(info(true));
        assert_eq!((a.email.imap.text.as_str(), a.email.smtp.text.as_str()), (GMAIL_IMAP, GMAIL_SMTP));
        a.email.address = TextEdit::new("asha@example.com");
        a.email.password = TextEdit::new("abcd efgh");
        assert!(a.email.dirty());
        match a.email_save_request() {
            Request::SaveEmail { address, password, .. } => assert_eq!((address.as_str(), password.as_deref()), ("asha@example.com", Some("abcd efgh"))),
            r => panic!("{r:?}"),
        }
        assert!(a.email.password.text.is_empty(), "the password is not kept here once it is sent");
    }

    #[test]
    fn a_push_does_not_overwrite_what_is_being_typed() {
        let mut a = App::default();
        a.email_changed(info(true));
        a.email.address = TextEdit::new("asha@exam");
        let mut pushed = info(true);
        pushed.check = Some(EmailCheck { ok: true, words: "Both logins work.".into(), at_ms: 1 });
        a.email_changed(pushed);
        assert_eq!(a.email.address.text, "asha@exam");
        assert!(a.email.info.as_ref().unwrap().check.is_some());
    }

    #[test]
    fn a_refusal_shows_on_the_card_and_frees_it() {
        let mut a = App::default();
        a.email.busy = true;
        a.email.pending.insert(7, Pending::Card);
        let refused = Reply::Error { code: neko_protocol::ErrorCode::BadRequest, message: "That is not an email address.".into() };
        assert!(a.email_reply(7, &refused));
        assert!(!a.email.busy);
        assert_eq!(a.email.error.as_deref(), Some("That is not an email address."));
        assert!(!a.email_reply(8, &refused), "not ours");
    }
}
