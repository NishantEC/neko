//! What editing a message looks like (docs/knowledge/composer.md, "Editing a message you sent"): the pencil in a message's corner, the
//! editor that takes the bubble's place, and "‹ 2 of 3 ›" under a message that was edited.

use neko_protocol::RunId;
use neko_protocol::edits::Edit;
use rune::{El, Key, KeyEvent, Tx, col, row, text};
use rune_ui_style::{ButtonVariant, Size};

use crate::attach::transcript_thumb;
use crate::state::App;
use crate::ui::agent::{PressTx, icon_button};
use crate::ui::base::{Shape, Theme, glyph, paint, paint_state, states};
use crate::ui::button::Button;
use crate::ui::icons;
use crate::ui::textarea::Textarea;


/// The pencil in a message's corner. Pressing it opens the editor; where the message cannot be edited the pencil is dimmed and says why
/// (its tooltip and its name): "Only your last message can be edited".
pub fn pencil(t: &Theme, key: &str, run: &RunId, rule: &Edit) -> El {
    let name = format!("{key}-edit");
    match rule {
        Edit::Yes => {
            let run = run.clone();
            let press: PressTx<App> = std::rc::Rc::new(move |s: &mut App, _: &mut Tx| s.edit_begin(run.clone()));
            icon_button(t, &name, "Edit message", &crate::icons::PENCIL, None, false, Some(press))
        }
        Edit::Wait(why) | Edit::No(why) => icon_button::<App>(t, &name, why, &crate::icons::PENCIL, None, true, None),
    }
}

/// "‹ 2 of 3 ›" under a message that was edited: which version is in view, and a button each way. Stepping changes what is read, never the
/// files or the conversation.
pub fn switcher(s: &App, t: &Theme, key: &str, task: &neko_protocol::TaskId, chain: &[RunId]) -> El {
    let at = s.version_shown(task, chain);
    let words = format!("{} of {}", at + 1, chain.len());
    let step = |name: &str, label: &str, icon: &'static rune::Icon, by: isize, off: bool| {
        let (task, chain) = (task.clone(), chain.to_vec());
        let press: PressTx<App> = std::rc::Rc::new(move |s: &mut App, _: &mut Tx| s.version_step(&task, &chain, by));
        icon_button(t, &format!("{key}-{name}"), label, icon, None, off, if off { None } else { Some(press) })
    };
    row()
        .key(format!("{key}-versions"))
        .role("group")
        .label(format!("Version {} of {}", at + 1, chain.len()))
        .help(if at + 1 == chain.len() { "The version in use. Earlier versions are read-only.".to_owned() } else { "An earlier version, read-only. The newest is the one the conversation continues from.".to_owned() })
        .w_full()
        .justify_end()
        .center_y()
        .child(step("prev", "Earlier version", &icons::CHEVRON_LEFT, -1, at == 0))
        .child(text(words).key(format!("{key}-versions-count")).font(t.ty.sm).color(t.ink_muted()).a11y_hidden())
        .child(step("next", "Later version", &icons::CHEVRON_RIGHT, 1, at + 1 == chain.len()))
}

/// A note under an earlier version: this is not the one in use.
pub fn old_note(t: &Theme, key: &str) -> El {
    let words = "An earlier version. Read only: the conversation continues from the newest.";
    col().key(format!("{key}-old")).role("note").label(words).w_full().min_w(0.0).items_end().child(text(words).font(t.ty.xs).color(t.ink_faint()).wrap().min_w(0.0).a11y_hidden())
}

/// The editor that takes a message's place while it is open: its words in a box, its attachments with a ✕ each, Save and Cancel.
pub fn editor(s: &App, t: &Theme, key: &str) -> Option<El> {
    let e = s.editing()?;
    let mut card = paint(col().key("edit-message").role("group").label("Edit message").w_full().max_w(crate::appearance::column()).px(t.space.at(3.0)).py(t.space.at(2.5)).gap(t.space.at(2.0)).radius(t.radius.lg).round_as(t), &t.mat.well.base);
    card = card.child(Textarea::new("edit-input", &e.input, |s: &mut App| s.edit_input_mut()).name("Edit message").rows(2, 10).build(t));
    if !e.kept.is_empty() {
        let mut chips = row().key("edit-attachments").gap(t.space.at(2.0)).flex_wrap().w_full();
        for (i, a) in e.kept.iter().enumerate() {
            let name = a.name();
            let h = t.control.sm + 2.0;
            let lead = match (a.image, a.image.then(|| transcript_thumb(&a.path)).flatten()) {
                (true, Some(th)) => rune::el().size(22.0, 22.0).radius(t.radius.sm).round_as(t).clip_rounded(t.radius.sm).pixels(&th.px),
                (true, None) => glyph(&icons::IMAGE, t.control.icon, t.ink_muted()),
                _ => glyph(&icons::FILE, t.control.icon, t.ink_muted()),
            };
            let remove: PressTx<App> = std::rc::Rc::new(move |s: &mut App, _: &mut Tx| s.edit_drop_attachment(i));
            let x = icon_button(t, &format!("edit-attachment-{i}-remove"), &format!("{name}, remove"), &icons::CLOSE, None, false, Some(remove));
            let face = row().key(format!("edit-attachment-{i}")).role("group").label(format!("{}, {name}", a.label.replace('#', ""))).h(h).pl(t.space.at(1.5)).pr(t.space.at(0.5)).gap(t.space.at(1.5)).center_y().radius(h / 2.0).round_as(t);
            chips = chips.child(paint_state(face, &t.mat.chip, states(None, false, false)).child(lead).child(text(if a.image { a.label.clone() } else { name }).font(t.ty.sm).color(t.ink()).truncate().max_w(180.0).min_w(0.0).a11y_hidden()).child(x));
        }
        card = card.child(chips);
    }
    card = card.child(text("Saving puts back the files this message changed and carries on from the conversation before it. The old version stays, read only.").key("edit-note").font(t.ty.xs).color(t.ink_faint()).wrap().min_w(0.0));
    if let Some(why) = &e.error {
        card = card.child(col().key("edit-error").role("alert").label(why.clone()).w_full().min_w(0.0).child(text(why.clone()).font(t.ty.sm).color(t.c.danger.fg).wrap().min_w(0.0).a11y_hidden()));
    }
    let actions = row()
        .key("edit-actions")
        .w_full()
        .justify_end()
        .gap(t.space.at(2.0))
        .center_y()
        .child(Button::new("edit-cancel", "Cancel").variant(ButtonVariant::Ghost).size(Size::Sm).on_press(|s: &mut App| s.edit_cancel()).build(t))
        .child(Button::new("edit-save", if e.saving { "Saving…" } else { "Save" }).variant(ButtonVariant::Default).size(Size::Sm).disabled(!s.edit_can_save()).on_press(|s: &mut App| s.edit_save()).build(t));
    // ⌘Return saves, from the box; Escape cancels (`lib.rs` too, for when the box has no focus).
    Some(col().key(format!("{key}-editing")).w_full().max_w(crate::appearance::column()).on_key_preview(edit_keys).child(card.child(actions)))
}

fn edit_keys(s: &mut App, k: &KeyEvent, _: &mut Tx) -> bool {
    let m = k.mods;
    match k.key {
        Key::Enter if m.cmd && !(m.shift || m.alt || m.ctrl) => {
            s.edit_save();
            true
        }
        Key::Escape if !(m.cmd || m.shift || m.alt || m.ctrl) => s.edit_escape(),
        _ => false,
    }
}
