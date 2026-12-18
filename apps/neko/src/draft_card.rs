//! The Outbox's draft card (docs/knowledge/outbox.md): "miso wants to send this", the exact fields, and Send, Edit and Skip. Drawn once
//! and used twice, in Needs you and inline in the thread where the step waits, with the same keys and the same requests.
//!
//! What it never does: no key sends it (not ⌘↩, not Return on the card, not Escape), no notification button sends it, and the one
//! request that does (`answer_draft`) is made only here, by the person's own press. Edit turns each field into a box; Send sends what
//! the boxes hold, exactly. Also here: the list of what Neko sent (the sent ledger), at the end of Needs you.

use neko_protocol::outbox::{self, Draft, SentEntry};
use neko_protocol::{Permission, PermissionId, Request, TaskId};
use rune::{El, TextEdit, col, el, row, text};
use rune_ui_style::{ButtonVariant, Size, weight};

use crate::needs_view::answer;
use crate::state::{App, Asked, need_key};
use crate::ui::agent::slab;
use crate::ui::base::Theme;
use crate::ui::button::Button;
use crate::ui::textarea::Textarea;

/// The item id of a draft (the same as any request's).
pub use crate::ask_card::perm_item;

/// The most a field's words are shown before they scroll, in points.
const FIELD_MAX: f32 = 120.0;

/// The width of a short field's label, so its words line up with the others'.
const LABEL_W: f32 = 64.0;

/// Whether the person is editing this draft's fields.
fn editing(s: &App, item: &str) -> bool {
    s.ask_ui.get(item).is_some_and(|u| u.draft_edit)
}

/// "Sent". Words for an answered draft in the transcript's quiet line.
pub fn answered_words(state: neko_protocol::PermissionState) -> &'static str {
    match state {
        neko_protocol::PermissionState::Allowed | neko_protocol::PermissionState::AlwaysAllowed => "Sent",
        neko_protocol::PermissionState::Denied => "Skipped",
        _ => "Expired, not sent",
    }
}

/// When an old draft expires, in the person's clock: "Expires at 18:30 if you do not answer. Nothing is sent then."
pub fn expiry_words(d: &Draft, now_ms: i64, offset_s: i64) -> Option<String> {
    let at = d.expires_ms?;
    let when = if (at - now_ms) > 20 * 3_600_000 { crate::clock::added(at, now_ms, offset_s).replace("today at ", "") } else { crate::clock::time_of_day(at, offset_s) };
    Some(format!("Neko started this one by itself, so it expires at {when} if you do not answer. Nothing is sent then."))
}

/// "2 more drafts from miso wait behind this one."
pub fn behind_words(d: &Draft, who: &str) -> Option<String> {
    (d.behind > 0).then(|| {
        let more = if d.behind == 1 { "1 more draft".to_owned() } else { format!("{} more drafts", d.behind) };
        let from = if who.is_empty() || who == "Claude" { String::new() } else { format!(" from {who}") };
        format!("{more}{from} wait behind this one. They come one at a time.")
    })
}

/// A field's words on the slab, as they will be sent: the label over them, the words wrapped and selectable, scrolling past a height.
fn field_block(t: &Theme, key: &str, f: &outbox::Field) -> El {
    let label = text(f.label.clone()).font(weight(t.ty.xs, t.ty.medium)).color(t.ink_faint()).a11y_hidden();
    let words = if f.value.is_empty() { "(empty)".to_owned() } else { f.value.clone() };
    let ink = if f.value.is_empty() { t.ink_faint() } else { t.ink() };
    let style = if f.text { t.ty.md } else { crate::ui::agent::mono(t, t.ty.sm) };
    let body = col().py(t.space.at(2.5)).px(t.space.at(3.0)).child(text(words.clone()).font(style).color(ink).wrap().min_w(0.0).selectable(true));
    let mut slab = slab(t, format!("{key}-field-{}", f.key)).role("group").label(format!("{}: {}", f.label, words.lines().next().unwrap_or_default())).child(body);
    if f.long {
        slab = slab.max_h(FIELD_MAX).scroll(rune::ScrollSpec { stick_bottom: false });
    }
    if f.long {
        return col().w_full().gap(t.space.at(1.0)).child(label).child(slab);
    }
    // A short field is one line: its label, then its words.
    row().w_full().gap(t.space.at(2.0)).center_y().child(row().w(LABEL_W).child(label)).child(row().grow(1.0).min_w(0.0).child(slab))
}

/// The editable form of a field: a box with its words in it.
fn field_box(s: &App, t: &Theme, item: &str, key: &str, f: &outbox::Field) -> El {
    let edit = s.ask_ui.get(item).and_then(|u| u.draft_fields.get(&f.key)).cloned().unwrap_or_else(|| TextEdit::new(&f.value));
    let (id, fk) = (item.to_owned(), f.key.clone());
    let rows = if f.long { (2, 5) } else { (1, 2) };
    let area = Textarea::new(format!("{key}-edit-{}", f.key), &edit, move |s: &mut App| s.draft_field_mut(&id, &fk)).name(format!("{} to send", f.label)).rows(rows.0, rows.1).mono(!f.text).build(t);
    let label = text(f.label.clone()).font(weight(t.ty.xs, t.ty.medium)).color(t.ink_faint()).a11y_hidden();
    if f.long {
        return col().w_full().gap(t.space.at(1.0)).child(label).child(area);
    }
    row().w_full().gap(t.space.at(2.0)).center_y().child(row().w(LABEL_W).child(label)).child(row().grow(1.0).min_w(0.0).child(area))
}

/// The card's answers and fields: Send, Edit and Skip first (so they never scroll out of sight), then the exact fields, then the
/// quiet lines (what waits behind, when it expires, why it is held). `open` goes at the end of the controls (Needs you's "Open thread").
pub fn answers(s: &App, t: &Theme, item: &str, p: &Permission, d: &Draft, who: &str, open: Option<El>, inline: bool) -> El {
    let key = need_key(item);
    let on = editing(s, item);
    let mut c = col().key(format!("{key}-ask")).w_full().gap(t.space.at(3.0));
    let (a, b, e) = (item.to_owned(), item.to_owned(), item.to_owned());
    let (pa, pb) = (p.id.clone(), p.id.clone());
    let (ta, tb) = (p.task.clone(), p.task.clone());
    let (da, de) = (d.clone(), d.clone());
    // Sending puts words in front of other people and cannot be taken back: Return on the card presses nothing, and no key anywhere
    // sends. The person's own press on Send does.
    let mut controls = row().key(format!("{key}-answers")).w_full().gap(t.space.at(2.0)).center_y().flex_wrap();
    controls = controls.child(answer(t, format!("{key}-send"), "Send", ButtonVariant::Default, true, move |s: &mut App| s.send_draft(&a, &pa, &ta, &da)));
    controls = controls.child(crate::ask_card::selected_button(t, format!("{key}-edit"), "Edit", on, move |s: &mut App| s.draft_toggle_edit(&e, &de)));
    controls = controls.child(answer(t, format!("{key}-skip"), "Skip", ButtonVariant::Ghost, true, move |s: &mut App| s.skip_draft(&b, &pb, &tb)));
    controls = controls.child(el().grow(1.0));
    if let Some(o) = open {
        controls = controls.child(o);
    }
    c = c.child(controls);
    let mut fields = col().key(format!("{key}-fields")).w_full().gap(t.space.at(2.5));
    for f in outbox::fields(&d.input) {
        fields = fields.child(if on { field_box(s, t, item, &key, &f) } else { field_block(t, &key, &f) });
    }
    c = c.child(fields);
    let quiet = |k: &str, words: String| text(words).key(format!("{key}-{k}")).font(t.ty.sm).color(t.ink_faint()).wrap().min_w(0.0);
    if let Some(w) = behind_words(d, who) {
        c = c.child(quiet("behind", w));
    }
    if let Some(w) = expiry_words(d, s.now_ms, s.utc_offset_s) {
        c = c.child(quiet("expires", w));
    }
    // Why it is held is said in Needs you; in the thread, beside the buttons, it would only push them away.
    if !p.why.is_empty() && !inline {
        c = c.child(quiet("why", p.why.clone()));
    }
    c
}

/// The lead of the card: "miso wants to send this", and what it sends with.
pub fn leader(who: &str) -> String {
    let who = if who.is_empty() { "Claude" } else { who };
    format!("{who} wants to send this")
}

/// The second line: "with Email", or "with acme-outbox · send_message" for a plugin from a folder.
pub fn under(d: &Draft) -> String {
    format!("with {}", neko_protocol::outbox::via(&d.plugin, &d.tool))
}

/// The card in the thread where the step waits.
pub fn inline(s: &App, t: &Theme, p: &Permission, d: &Draft, who: &str, pager: Option<El>, frame: crate::ask_card::Frame) -> El {
    let item = perm_item(&p.id);
    let key = format!("perm-{}", p.id.0);
    let lead = leader(who);
    let body = answers(s, t, &item, p, d, who, None, true);
    let head = crate::ask_card::DrawerHead { icon: &crate::icons::PLANE, kind: "Draft to send".to_owned(), red: false, title: lead.clone(), under: Some(under(d)) };
    crate::ask_card::paged_card(t, frame, &key, &lead, Some(&under(d)), format!("{lead}: {}", outbox::lead(&d.input, 80)), body, pager, &head)
}

/// A draft's own words for Needs you's row: what it sends, in a line.
pub fn what(p: &Permission) -> String {
    p.draft.as_ref().map_or_else(|| p.title.clone(), |d| outbox::lead(&d.input, 140))
}

// ---- The screen's side ------------------------------------------------------------------------------------------------------------

impl App {
    /// A box of a draft's own fields.
    pub fn draft_field_mut(&mut self, item: &str, key: &str) -> &mut TextEdit {
        self.ask_ui_mut(item).draft_fields.entry(key.to_owned()).or_default()
    }

    /// Edit: each field becomes a box holding its words. Pressed again, the edits are dropped and the draft is as it was made.
    pub fn draft_toggle_edit(&mut self, item: &str, d: &Draft) {
        let ui = self.ask_ui_mut(item);
        ui.draft_edit = !ui.draft_edit;
        ui.draft_fields.clear();
        if ui.draft_edit {
            for f in outbox::fields(&d.input) {
                let mut edit = TextEdit::new(&f.value);
                edit.focused = ui.draft_fields.is_empty();
                ui.draft_fields.insert(f.key, edit);
            }
        }
    }

    /// The input the person would send now: the draft's own, with what the boxes hold in place of the fields they changed.
    pub fn draft_input(&self, item: &str, d: &Draft) -> serde_json::Value {
        let Some(ui) = self.ask_ui.get(item).filter(|u| u.draft_edit) else { return d.input.clone() };
        let changed: Vec<(String, String)> = outbox::fields(&d.input).into_iter().filter_map(|f| ui.draft_fields.get(&f.key).filter(|e| e.text != f.value).map(|e| (f.key, e.text.clone()))).collect();
        outbox::rebuild(&d.input, &changed)
    }

    /// Send: exactly what the card shows now (the boxes' words when edited). The card goes at once, as an answered request does.
    pub fn send_draft(&mut self, item: &str, permission: &PermissionId, task: &TaskId, d: &Draft) {
        let input = self.draft_input(item, d);
        let edited = (input != d.input).then_some(input);
        self.answer_draft(item, permission, task, true, edited);
    }

    /// Skip: nothing is sent, and the agent is told so.
    pub fn skip_draft(&mut self, item: &str, permission: &PermissionId, task: &TaskId) {
        self.answer_draft(item, permission, task, false, None);
    }

    fn answer_draft(&mut self, item: &str, permission: &PermissionId, task: &TaskId, send: bool, input: Option<serde_json::Value>) {
        if let Some(id) = self.send(Request::AnswerDraft { permission: permission.clone(), send, input }) {
            self.asked.insert(id, Asked::Answer { item: item.to_owned(), task: task.clone(), from_notification: false });
            self.ask_ui.remove(item);
            self.answered(item);
        }
    }

    /// "Sent from Neko" at the end of Needs you: opens the list (asking the daemon for it) or folds it.
    pub fn toggle_sent(&mut self) {
        self.sent_open = !self.sent_open;
        if self.sent_open {
            self.send(Request::ListLedger { limit: Some(50) });
        }
    }
}

// ---- What Neko sent -----------------------------------------------------------------------------------------------------------------

/// "14:05, today", for a row of the ledger.
fn when(s: &App, at_ms: i64) -> String {
    crate::clock::added(at_ms, s.now_ms, s.utc_offset_s)
}

/// One line of the ledger: when, who and where, what, and whether the person changed it.
fn sent_row(s: &App, t: &Theme, i: usize, e: &SentEntry) -> El {
    let key = format!("sent-{i}");
    let who = if e.cat_name.is_empty() { e.title.clone() } else { format!("{} \u{b7} {}", e.cat_name, e.title) };
    let head = row()
        .w_full()
        .gap(t.space.at(2.0))
        .center_y()
        .child(text(when(s, e.at_ms)).key(format!("{key}-when")).font(rune_ui_style::tabular(t.ty.sm)).color(t.ink_faint()).a11y_hidden())
        .child(text(neko_protocol::outbox::via(&e.plugin, &e.tool)).key(format!("{key}-via")).font(t.ty.sm).color(t.ink_muted()).truncate().min_w(0.0).shrink().a11y_hidden())
        .child(el().grow(1.0))
        .child(text(if e.edited { "Edited by you" } else { "As drafted" }).key(format!("{key}-edited")).font(t.ty.sm).color(t.ink_faint()).a11y_hidden());
    let mut c = col()
        .key(key.clone())
        .role("listitem")
        .label(format!("Sent {}: {}", when(s, e.at_ms), e.what))
        .w_full()
        .gap(t.space.at(1.0))
        .py(t.space.at(2.5))
        .child(head)
        .child(text(e.what.clone()).key(format!("{key}-what")).font(t.ty.base).color(t.ink()).wrap().min_w(0.0).selectable(true));
    if !who.is_empty() {
        c = c.child(text(who).key(format!("{key}-who")).font(t.ty.sm).color(t.ink_faint()).truncate().min_w(0.0).a11y_hidden());
    }
    c
}

/// The end of Needs you: a quiet "Sent from Neko" that opens the list of everything Neko sent for the person, newest first. Nothing at
/// all while nothing has been sent (the list is asked for when the page opens): a heading over an empty list is a thing to open for
/// nothing.
pub fn sent_section(s: &App, t: &Theme) -> Option<El> {
    if s.sent.is_empty() {
        return None;
    }
    let open = s.sent_open;
    let label = if open { "Hide what Neko sent" } else { "Sent from Neko" };
    let toggle = Button::<App>::new("sent-toggle", label).variant(ButtonVariant::Ghost).size(Size::Sm).selected(open).on_press(|s: &mut App| s.toggle_sent()).build(t);
    let mut c = col().key("sent").w_full().gap(t.space.at(2.0)).child(row().w_full().child(toggle));
    if open {
        let mut list = col().key("sent-list").role("list").label("What Neko sent").w_full();
        for (i, e) in s.sent.iter().enumerate() {
            list = list.child(sent_row(s, t, i, e));
        }
        c = c.child(list);
    }
    Some(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(behind: u32, expires: Option<i64>) -> Draft {
        Draft { plugin: "acme-outbox".into(), tool: "send_message".into(), input: serde_json::json!({"to": "asha", "text": "Hello"}), expires_ms: expires, behind }
    }

    #[test]
    fn the_card_says_who_wants_to_send_what_with() {
        assert_eq!(leader("miso"), "miso wants to send this");
        assert_eq!(leader("Claude"), "Claude wants to send this");
        assert_eq!(leader(""), "Claude wants to send this");
        assert_eq!(under(&draft(0, None)), "with acme-outbox \u{b7} send_message");
        let mut email = draft(0, None);
        (email.plugin, email.tool) = ("neko".into(), "email_send".into());
        assert_eq!(under(&email), "with Email", "Neko's own server and a tool id are never in the words");
    }

    #[test]
    fn what_waits_behind_and_when_it_expires_are_said_in_words() {
        assert_eq!(behind_words(&draft(0, None), "miso"), None);
        assert_eq!(behind_words(&draft(1, None), "miso").unwrap(), "1 more draft from miso wait behind this one. They come one at a time.");
        assert!(behind_words(&draft(3, None), "Claude").unwrap().starts_with("3 more drafts wait"));
        assert_eq!(expiry_words(&draft(0, None), 0, 0), None);
        let now = 1_795_687_200_000; // 2026-11-26 10:00 UTC
        let said = expiry_words(&draft(0, Some(now + 8 * 3_600_000)), now, 0).unwrap();
        assert!(said.contains("expires at 18:00 if you do not answer. Nothing is sent then."), "{said}");
    }

    #[test]
    fn an_answered_draft_says_sent_skipped_or_expired() {
        use neko_protocol::PermissionState::*;
        assert_eq!([answered_words(Allowed), answered_words(Denied), answered_words(Expired)], ["Sent", "Skipped", "Expired, not sent"]);
    }
}
