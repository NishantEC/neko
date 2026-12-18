//! Settings ▸ Shortcuts: every command Neko answers to by a key, with its key and when it works (the key table, `keymap.rs`), and a
//! way to change any key (docs/knowledge/app-shell.md, "Shortcuts"). A row's Edit takes the next chord pressed; Escape cancels and
//! Backspace clears. A key another command has is said under the row, with Replace or Cancel; the system's keys cannot be taken.
//! The three keys that send while Claude works (Return, ⌥Return, ⌘Return) have their jobs given out here too.

use neko_protocol::SendMode;
use rune::{El, col, el, row, text};

use super::look::{self, Group, Row, footnote};
use super::Found;
use crate::keymap::{self, Command, GROUPS, SEND_SLOTS};
use crate::state::{App, Confirm};
use crate::ui::base::{ButtonVariant, Size, Theme};
use crate::ui::button::Button;
use crate::ui::input::Input;
use crate::ui::kbd::Kbd;
use crate::ui::segmented_control::SegmentedControl;

/// The three jobs, in the order the control lists them.
const ROLES: [SendMode; 3] = keymap::ROLE_ORDER;
const ROLE_NAMES: [&str; 3] = ["Steer", "Queue", "Interrupt"];
/// The three keys as caps.
const SEND_CAPS: [&str; 3] = ["↩", "⌥ ↩", "⌘ ↩"];

/// The width of the key and when columns, and of the actions' (points).
const KEY_W: f32 = 112.0;
const WHEN_W: f32 = 132.0;
const ACT_W: f32 = 116.0;

/// Whether a row shows for what the page's filter says: every word in its name, group, key, when or other words.
fn shown(s: &App, cmd: &Command, words: &[String]) -> bool {
    if words.is_empty() {
        return true;
    }
    let keys = cmd.shown.map(str::to_owned).or_else(|| if cmd.fixed() { cmd.default.map(keymap::glyphs) } else { s.keymap.label(cmd.id) }).unwrap_or_default();
    let hay = format!("{} {} {} {} {}", cmd.name, cmd.group, cmd.when, cmd.keywords, keys).to_lowercase();
    words.iter().all(|w| hay.contains(w.as_str()))
}

/// A key's caps, or "None".
fn caps(t: &Theme, key: String, chord: Option<String>) -> El {
    match chord {
        Some(c) => Kbd::new(key, keymap::glyphs(&c)).build(t),
        None => text("None").key(key).font(t.ty.sm).color(t.ink_faint()).a11y_hidden(),
    }
}

/// One command's row.
fn line(s: &App, t: &Theme, cmd: &Command, narrow: bool) -> El {
    let key = format!("shortcut-{}", cmd.id);
    let changed = s.keymap.changed(cmd.id);
    let recording = s.keys_ui.recording.as_deref() == Some(cmd.id);
    let clash = s.keys_ui.clash.as_ref().filter(|c| c.id == cmd.id);
    let chord = if cmd.fixed() { cmd.default.map(str::to_owned) } else { s.keymap.chord(cmd.id) };

    // The key cell: the keys, "None", the prompt while it waits, or the chord that clashes.
    let cell: El = if recording {
        text("Press the new key").key(format!("{key}-prompt")).font(t.ty.sm).color(t.c.accent.fg).wrap().min_w(0.0)
    } else if let Some(c) = clash {
        caps(t, format!("{key}-keys"), Some(c.chord.clone()))
    } else if let Some(shown) = cmd.shown {
        text(shown).key(format!("{key}-keys")).font(t.ty.sm).color(t.ink_muted()).a11y_hidden()
    } else {
        caps(t, format!("{key}-keys"), chord.clone())
    };

    // The actions.
    let mut acts = row().gap(t.space.at(3.0)).center_y().justify_end();
    if cmd.fixed() {
        acts = acts.child(text("Fixed").key(format!("{key}-fixed")).font(t.ty.sm).color(t.ink_faint()).a11y_hidden());
    } else if let Some(c) = clash {
        let _ = c;
        acts = acts
            .child(Button::<App>::new(format!("{key}-replace"), "Replace").variant(ButtonVariant::Secondary).size(Size::Sm).on_press(|s: &mut App| s.replace_clash()).build(t))
            .child(Button::<App>::new(format!("{key}-cancel"), "Cancel").variant(ButtonVariant::Ghost).size(Size::Sm).on_press(|s: &mut App| s.stop_recording()).build(t));
    } else if recording {
        acts = acts.child(Button::<App>::new(format!("{key}-cancel"), "Cancel").variant(ButtonVariant::Ghost).size(Size::Sm).on_press(|s: &mut App| s.stop_recording()).build(t));
    } else {
        let id = cmd.id;
        acts = acts.child(Button::<App>::new(format!("{key}-edit"), "Edit").name(format!("Edit the key for {}", cmd.name)).variant(ButtonVariant::Ghost).size(Size::Sm).on_press(move |s: &mut App| s.start_recording(id)).build(t));
        if changed {
            acts = acts.child(Button::<App>::new(format!("{key}-reset"), "Reset").name(format!("Put the key for {} back", cmd.name)).variant(ButtonVariant::Ghost).size(Size::Sm).on_press(move |s: &mut App| s.reset_key(id)).build(t));
        }
    }

    // A dot before a changed row's name, so a change is seen at a glance.
    let mark = if changed { el().key(format!("{key}-changed")).w(6.0).h(6.0).radius(3.0).fill(t.c.accent.fg).a11y_hidden() } else { el().w(6.0).h(6.0).a11y_hidden() };
    let name = text(cmd.name).font(t.ty.base).color(t.ink()).wrap().grow(1.0).shrink().min_w(0.0).a11y_hidden();
    let when = text(cmd.when).key(format!("{key}-when")).font(t.ty.sm).color(t.ink_faint()).wrap().min_w(0.0).a11y_hidden();

    let spoken = match (&chord, cmd.shown) {
        (_, Some(shown)) => shown.to_owned(),
        (Some(c), None) => keymap::spoken(c),
        (None, None) => "no key".to_owned(),
    };
    let said = format!("{}: {}. {}{}", cmd.name, spoken, cmd.when, if changed { ". Changed" } else { "" });
    let mut top = row().w_full().gap(t.space.at(3.0)).center_y().child(mark).child(name);
    top = top.child(col().w(KEY_W).child(cell));
    if !narrow {
        top = top.child(col().w(WHEN_W).child(when.clone()));
    }
    top = top.child(col().w(ACT_W).child(acts));

    let mut r = col().key(key.clone()).role("listitem").label(said).w_full().min_h(t.metrics.row).py(t.space.at(1.0)).child(top);
    if narrow {
        r = r.child(row().w_full().pl(t.space.at(3.0) + 6.0).child(when));
    }
    // Why a key was not taken, or what it clashes with, under the row.
    if let Some(c) = clash {
        let names: Vec<&str> = c.with.iter().map(|(_, n)| n.as_str()).collect();
        r = r.child(row().w_full().pl(t.space.at(3.0) + 6.0).child(text(format!("Also used by {}.", names.join(" and "))).key(format!("{key}-clash")).role("status").font(t.ty.sm).color(t.c.danger.fg).wrap().min_w(0.0)));
    }
    if let Some((id, words)) = &s.keys_ui.note
        && id == cmd.id
    {
        r = r.child(row().w_full().pl(t.space.at(3.0) + 6.0).child(text(words.clone()).key(format!("{key}-note")).role("status").font(t.ty.sm).color(t.c.danger.fg).wrap().min_w(0.0)));
    }
    r
}

/// "While Claude works": which of Return, ⌥Return and ⌘Return steers, queues or interrupts.
fn send_keys(s: &App, t: &Theme, f: &Found) -> El {
    let roles = s.send_keys();
    let mut list = col().key("send-keys").role("list").label("Send keys while Claude works").w_full().gap(t.space.at(1.0));
    for (slot, name) in SEND_SLOTS.iter().enumerate() {
        let at = ROLES.iter().position(|r| *r == roles[slot]).unwrap_or(0);
        let control = SegmentedControl::<App>::new(format!("send-role-{slot}"), format!("What {name} does while Claude works"), &ROLE_NAMES, at)
            .size(Size::Sm)
            .on_change(move |s: &mut App, i| s.set_send_role(slot, ROLES[i.min(2)]))
            .build(t);
        list = list.child(
            row()
                .key(format!("send-key-{slot}"))
                .role("listitem")
                .w_full()
                .min_h(t.metrics.row)
                .gap(t.space.at(4.0))
                .center_y()
                .child(row().grow(1.0).child(Kbd::new(format!("send-key-{slot}-cap"), SEND_CAPS[slot]).build(t)).a11y_hidden())
                .child(control),
        );
    }
    let intro = format!("Words typed while Claude works reach it by the key you press. {} {}", keymap::ROLES_MEANING, keymap::SEND_AT_REST);
    let mut head = Row::new("send-keys-intro", &crate::ui::icons::KEY_RETURN, "What each key does").desc(intro);
    if s.keymap.send_changed() {
        head = head.aside(Button::<App>::new("send-keys-reset", "Reset").name("Put the send keys back").variant(ButtonVariant::Ghost).size(Size::Sm).on_press(|s: &mut App| s.reset_send_roles()).build(t));
    }
    let foot = col()
        .w_full()
        .gap(t.space.at(1.0))
        .child(footnote(t, "send-keys-preview", crate::composer::keys_line_of(roles)))
        .child(footnote(t, "send-keys-interrupt", "Interrupt is always on \u{21e7}\u{2318}Return too."));
    let g = Group::new("settings-send-keys", "Send keys while Claude works").row(head.build(t)).row(list.px(look::PAD_X).py(look::PAD_Y)).foot(foot);
    f.lit(t, "settings-send-keys", g.build(t))
}

pub fn page(s: &App, t: &Theme, f: &Found) -> El {
    let about = footnote(t, "settings-shortcuts", "Every key Neko answers, and when it works. Edit a row, then press the new key: Escape cancels, Delete clears it.").px(look::PAD_X);
    let words: Vec<String> = s.keys_ui.filter.text.split_whitespace().map(str::to_lowercase).collect();
    let narrow = s.width.is_some_and(|w| w < 1000.0);

    let filter = Input::search("shortcuts-filter", &s.keys_ui.filter, |s: &mut App| &mut s.keys_ui.filter).name("Filter shortcuts").placeholder("Filter shortcuts").size(Size::Sm).build(t);
    let reset_all = Button::<App>::new("shortcuts-reset-all", "Reset all").variant(ButtonVariant::Secondary).size(Size::Sm).disabled(!s.keymap.any_changed()).on_press(|s: &mut App| s.confirm = Some(Confirm::ResetKeys)).build(t);
    let mut body = vec![about, row().w_full().gap(t.space.at(3.0)).center_y().child(col().grow(1.0).min_w(0.0).child(filter)).child(reset_all)];

    const SEND_WORDS: &str = "while claude works steer queue interrupt return option command send keys";
    if words.iter().all(|w| SEND_WORDS.contains(w.as_str())) {
        body.push(send_keys(s, t, f));
    }

    let all = keymap::commands();
    let mut any = false;
    let mut header = !narrow;
    for g in GROUPS {
        let rows: Vec<&Command> = all.iter().filter(|c| c.group == g && shown(s, c, &words)).collect();
        if rows.is_empty() {
            continue;
        }
        any = true;
        // One column header over the tables, on the box's own padding.
        if std::mem::take(&mut header) {
            body.push(
                row()
                    .w_full()
                    .gap(t.space.at(3.0))
                    .px(look::PAD_X)
                    .child(el().w(6.0))
                    .child(text("Command").font(t.ty.xs).color(t.ink_faint()).grow(1.0).a11y_hidden())
                    .child(text("Key").font(t.ty.xs).color(t.ink_faint()).w(KEY_W).a11y_hidden())
                    .child(text("When").font(t.ty.xs).color(t.ink_faint()).w(WHEN_W).a11y_hidden())
                    .child(el().w(ACT_W)),
            );
        }
        let slug = g.to_lowercase().replace(' ', "-");
        let mut group = Group::new(format!("shortcuts-{slug}"), g).table();
        for cmd in rows {
            group = group.row(f.lit_row(t, &format!("shortcut-{}", cmd.id), line(s, t, cmd, narrow).px(look::PAD_X)));
        }
        body.push(group.build(t));
    }
    if !any && !words.is_empty() {
        body.push(text(format!("No shortcut matches \u{201c}{}\u{201d}", s.keys_ui.filter.text.trim())).key("shortcuts-none").role("status").font(t.ty.sm).color(t.ink_faint()).px(look::PAD_X));
    }
    look::groups(t, body)
}
