//! What attachments and the `@` and `/` menus look like (docs/knowledge/composer.md, "Attachments, @ and /"): the `+` button, the chips
//! above the box, the menu over it, and the pictures under a sent message.

use neko_protocol::attach::Attached;
use rune::{Align, El, Side, Spring, SpringPair, Transition, Vec2, col, el, row, text};
use rune_ui_style::Radius;

use crate::attach::{Draft, Insert, Item, Thumb, chip_name, image_number, size_words, transcript_thumb};
use crate::state::App;
use crate::ui::agent::{PressTx, icon_button};
use crate::ui::base::{Shape, Theme, glyph, paint, paint_state, states};
use crate::ui::icons;
use crate::ui::prompt_input::Kind;

/// The menu's width: room for a name and two lines of description.
pub const MENU_W: f32 = 460.0;

/// The box's own key: menus and previews are placed against it.
const BOX: &str = "reply";
const THUMB_CHIP: f32 = 22.0;
const PREVIEW: f32 = 168.0;

/// The `+` at the left of the toolbar: the Mac's file panel (⌘U).
pub fn plus(t: &Theme) -> El {
    let press: PressTx<App> = std::rc::Rc::new(|s: &mut App, _: &mut rune::Tx| s.attach_pick());
    icon_button(t, "reply-attach", "Attach files or pictures (⌘U)", &icons::PLUS, None, false, Some(press))
}

fn thumb_el(th: &Thumb, w: f32, h: f32) -> El {
    el().size(w, h).pixels(&th.px)
}

/// A size that keeps the picture's shape inside a square.
fn fit(th: &Thumb, side: f32) -> (f32, f32) {
    let (w, h) = (th.w.max(1) as f32, th.h.max(1) as f32);
    let k = side / w.max(h);
    (w * k, h * k)
}

/// One chip: a small picture (or an icon), "Image #1" or the file's name, and a ✕. Its name for assistive technology is "Image 1,
/// screenshot.png"; the ✕'s is "Image 1, screenshot.png, remove".
pub fn chip(t: &Theme, drafts: &[Draft], d: &Draft) -> El {
    let name = chip_name(drafts, d);
    let shown = match image_number(drafts, d.id) {
        Some(n) => format!("Image #{n}"),
        None => d.name.clone(),
    };
    let id = d.id;
    let h = t.control.sm + 2.0;
    let element = matches!(&d.src, crate::attach::Src::Element(_));
    // An element pointed at keeps its mark; its crop of the page is the hover preview.
    let lead = match (&d.thumb, d.image, element) {
        (_, _, true) => glyph(&crate::icons::POINT, t.control.icon, t.ink_muted()),
        (Some(th), _, _) => thumb_el(th, THUMB_CHIP, THUMB_CHIP).radius(t.radius.sm).round_as(t).clip_rounded(t.radius.sm),
        (None, true, _) => glyph(&icons::IMAGE, t.control.icon, t.ink_muted()),
        (None, false, _) => glyph(&icons::FILE, t.control.icon, t.ink_muted()),
    };
    let help = match &d.src {
        crate::attach::Src::Element(p) => format!("{} · {}", p.el.selector, p.url),
        _ => format!("{} · {}", d.name, size_words(d.size)),
    };
    let remove: PressTx<App> = std::rc::Rc::new(move |s: &mut App, _: &mut rune::Tx| s.remove_draft(id));
    let x = icon_button(t, &format!("attach-remove-{id}"), &format!("{name}, remove"), &icons::CLOSE, None, false, Some(remove));
    let face = row().key(format!("attach-chip-{id}")).role("group").label(name.clone()).help(help).h(h).pl(t.space.at(1.5)).pr(t.space.at(0.5)).gap(t.space.at(1.5)).center_y().radius(h / 2.0).round_as(t);
    paint_state(face, &t.mat.chip, states(None, false, false))
        .on_hover_change(move |s: &mut App, over: bool, _: &mut rune::Tx| {
            if over {
                s.attach.hover = Some(id);
            } else if s.attach.hover == Some(id) {
                s.attach.hover = None;
            }
        })
        .child(lead)
        .child(text(shown).font(t.ty.sm).color(t.ink()).truncate().max_w(180.0).min_w(0.0).a11y_hidden())
        .child(x)
}

/// The chips of the open thread's unsent message, and the larger picture of the one the pointer is on.
pub fn chips(s: &App, t: &Theme, layer: &mut Vec<El>) -> Vec<El> {
    let drafts = s.drafts();
    let mut out: Vec<El> = drafts.iter().map(|d| chip(t, drafts, d)).collect();
    if let Some(d) = s.attach.hover.and_then(|id| drafts.iter().find(|d| d.id == id))
        && let Some(th) = &d.thumb
    {
        let (w, h) = fit(th, PREVIEW);
        let pad = t.space.at(1.0);
        let card = paint(col().key("attach-preview").role("img").label(format!("Preview of {}", d.name)).padding(pad).radius(t.radius.md).round_as(t), &t.mat.floating.base).child(thumb_el(th, w, h).radius(t.radius.sm).round_as(t).clip_rounded(t.radius.sm));
        layer.push(card.anchored_fit(format!("attach-chip-{}", d.id), Side::Top, Align::Start, t.space.at(1.5)));
    }
    out.shrink_to_fit();
    out
}

fn section_icon(kind: &str) -> &'static rune::Icon {
    match kind {
        "file" => &icons::FILE_CODE,
        "thread" => &crate::icons::LIST,
        "skill" => &icons::SPARKLE,
        _ => &icons::SLASH,
    }
}

/// The open menu over the box: a listbox tied to the input, rows under their section's name, the highlighted one filled. A press picks.
pub fn menu(s: &App, t: &Theme, layer: &mut Vec<El>) {
    let Some(open) = s.attach_open() else { return };
    let (name, key) = match open.kind {
        Kind::Mention => ("Mention", "reply-mentions"),
        Kind::Command => ("Commands", "reply-commands"),
    };
    let inset = 4.0;
    let radius = Radius::inner(t.radius.lg, inset);
    let highlight = s.attach_highlight(open.items.len());
    let mut rows = col().key(format!("{key}-list")).role("listbox").label(name).w_full().gap(1.0).focus_group();
    if let Some(note) = &open.note {
        rows = rows.child(row().key(format!("{key}-note")).role("note").label(note.clone()).min_h(t.metrics.row).px(t.metrics.pad_md - inset).center_y().child(text(note.clone()).font(t.ty.sm).color(t.ink_muted()).wrap().min_w(0.0).a11y_hidden()));
    }
    let mut last: Option<&str> = None;
    for (i, item) in open.items.iter().enumerate() {
        if last != Some(item.section) {
            last = Some(item.section);
            rows = rows.child(row().key(format!("{key}-section-{}", item.section.to_lowercase())).role("none").px(t.metrics.pad_md - inset).pt(t.space.at(if i == 0 { 0.5 } else { 1.5 })).pb(t.space.at(0.5)).child(text(item.section.to_owned()).font(t.ty.xs).color(t.ink_faint()).a11y_hidden()));
        }
        rows = rows.child(option(s, t, key, (i, open.items.len()), item, i == highlight, radius, inset));
    }
    let panel = paint(col().key(key).w(MENU_W).padding(inset).radius(t.radius.lg).round_as(t), &t.mat.floating.base).child(rows);
    let from = Vec2 { x: 0.0, y: 1.0 };
    let placed = panel.anchored_fit((if s.open_task().is_some() { BOX } else { "composer" }).to_owned(), Side::Top, Align::Start, t.space.at(1.5));
    layer.push(if t.reduced_motion { placed } else { placed.transition(Transition::scale_anchor(0.97, from).springs(SpringPair::new(Spring::new(0.14, 0.0), Spring::new(0.09, 0.0)))) });
    let _ = s;
}

fn option(_s: &App, t: &Theme, key: &str, (i, n): (usize, usize), item: &Item, on: bool, radius: f32, inset: f32) -> El {
    let said = match &item.insert {
        Insert::Words(w) => w.trim_end().to_owned(),
        Insert::Pill(..) => item.label.clone(),
    };
    let name = match &item.detail {
        Some(d) => format!("{said}, {d}"),
        None => said.clone(),
    };
    let mut r = row().key(format!("{key}-{i}")).role("option").label(name).position_in_set(i + 1, n).focusable(true).tab_index(-1).preserve_focus_on_press(true).focus_selected(on).min_h(t.metrics.row).px(t.metrics.pad_md - inset).gap(t.metrics.gap).center_y().radius(radius).round_as(t);
    r = if on { r.fill(t.c.selected) } else { r.hover(t.c.hover) };
    // The name is never cut: it wraps if it must. The description sits under it, wrapped, two lines at most (a long one ends in an
    // ellipsis only after the second line, never in the middle of the first).
    let mut words = col().grow(1.0).min_w(0.0).py(t.space.at(0.5)).child(text(said).key(format!("{key}-{i}-name")).font(t.ty.base).color(t.ink()).wrap().min_w(0.0).a11y_hidden());
    if let Some(d) = &item.detail {
        words = words.child(text(d.clone()).key(format!("{key}-{i}-detail")).font(t.ty.sm).color(t.ink_faint()).wrap().max_lines(2).min_w(0.0).a11y_hidden());
    }
    r = r.child(glyph(section_icon(item.kind), t.control.icon, t.ink_muted())).child(words);
    r.on_press(move |s: &mut App| s.attach_pick_row(i))
}

/// The pictures and files a sent message ended with, under its words.
pub fn sent(t: &Theme, key: &str, list: &[Attached]) -> El {
    let mut r = row().key(format!("{key}-attachments")).gap(t.space.at(2.0)).flex_wrap().w_full();
    for (i, a) in list.iter().enumerate() {
        let name = a.name();
        let label = format!("{}, {name}", a.label.replace('#', ""));
        let tile = if a.image && let Some(th) = transcript_thumb(&a.path) {
            let (w, h) = fit(&th, 132.0);
            el().key(format!("{key}-attachment-{i}")).role("img").label(label).size(w, h).radius(t.radius.md).round_as(t).clip_rounded(t.radius.md).border(1.0, t.c.line).pixels(&th.px)
        } else {
            let h = t.control.sm + 2.0;
            let chip = row().key(format!("{key}-attachment-{i}")).role("group").label(label).h(h).px(t.space.at(2.0)).gap(t.space.at(1.5)).center_y().radius(h / 2.0).round_as(t);
            paint_state(chip, &t.mat.chip, states(None, false, false))
                .child(glyph(if a.image { &icons::IMAGE } else { &icons::FILE }, t.control.icon, t.ink_muted()))
                .child(text(if a.image { a.label.clone() } else { name }).font(t.ty.sm).color(t.ink()).truncate().max_w(220.0).min_w(0.0).a11y_hidden())
        };
        r = r.child(tile);
    }
    r
}
