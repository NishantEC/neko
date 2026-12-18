//! Settings ▸ Appearance: the window's mode (System, Light, Dark, each a small picture of Neko), the colour theme (a gallery of
//! families, each a picture split light | dark), the text size with a live line, how wide
//! a thread's messages run, and what the Mac says about contrast and motion, read-only (docs/knowledge/app-shell.md, "Appearance").
//! These are this Mac's own view preferences, kept in the app's prefs (`crate::appearance`), never in the daemon.

use rune::{Color, El, col, el, row, text};
use rune_ui_style::weight;

use super::look::{self, Group, Row, footnote};
use super::Found;
use crate::appearance::{Mode, TextSize, Width};
use crate::themes::{self, Family};
use crate::state::App;
use crate::ui::base::{Shape, Size, States, Theme, glyph, paint_state};
use crate::ui::segmented_control::SegmentedControl;

/// The sample line under the text size: it is drawn in the live theme, so it grows as the choice is made.
pub const SAMPLE: &str = "Miso finished the tests: 42 passed, and the gate took 4 minutes.";
/// System Settings ▸ Accessibility ▸ Display.
pub const SYSTEM_DISPLAY: &str = "x-apple.systempreferences:com.apple.Accessibility-Settings.extension?Display";

/// A mode or theme picture's height.
const PICTURE_H: f32 = 98.0;
/// Theme tiles in a row (the Mode tiles are three too).
const TILES_PER_ROW: usize = 3;

/// A colour of the picture in each look; System (and a theme's tile) takes both, split across the picture.
struct Pair {
    light: Color,
    dark: Color,
}

impl Pair {
    fn paint(&self, e: El, mode: Mode) -> El {
        match mode {
            Mode::Light => e.fill(self.light),
            Mode::Dark => e.fill(self.dark),
            // Light on the left, dark on the right, the edge a little off the vertical.
            Mode::System => e.fill(self.light).linear_gradient(1.66, [(0.0, self.light), (0.498, self.light), (0.502, self.dark), (1.0, self.dark)]),
        }
    }
}

/// Neko drawn small in `mode`, in the colours of `l` (the light theme) and `d` (the dark one): the window's ground, a pane card with
/// an accent dot and three lines, and a pill. System (a theme's tile) splits it, light | dark.
fn picture(key: &str, l: &Theme, d: &Theme, mode: Mode) -> El {
    let ground = Pair { light: crate::view::ground(l), dark: crate::view::ground(d) };
    let card = Pair { light: crate::sidebar::panel_bg(l), dark: crate::sidebar::panel_bg(d) };
    let pill = Pair { light: crate::view::raised_fill(l), dark: crate::view::raised_fill(d) };
    let line = Pair { light: l.ink().alpha(0.16), dark: d.ink().alpha(0.2) };
    let dot = Pair { light: l.identity().solid, dark: d.identity().solid };
    let mut lines = col().w_full().gap(4.0);
    for w in [0.66, 1.0, 0.66] {
        lines = lines.child(row().w_full().child(line.paint(el().h(5.0).w(88.0 * w).radius(2.5), mode)));
    }
    let head = row().w_full().gap(5.0).items_center().child(dot.paint(el().size(7.0, 7.0).radius(3.5), mode)).child(line.paint(el().h(5.0).w(34.0).radius(2.5), mode));
    let pane = col().key(format!("{key}-pane")).w(130.0).h(PICTURE_H - 18.0).mt(18.0).padding(8.0).gap(8.0).child(head).child(lines).child(row().w_full().justify_center().child(pill.paint(el().w(82.0).h(10.0).radius(5.0), mode)));
    let pane = card.paint(pane.radius(6.0), mode);
    let inner = row().w_full().h_full().justify_center().child(pane);
    ground.paint(col().key(format!("{key}-picture")).w_full().h(PICTURE_H).clip_rounded(7.0).child(inner), mode)
}

/// One tile of a choice: its picture over its name, a ring of the accent when chosen (2 points; a hairline otherwise).
fn tile(t: &Theme, key: String, title: &str, label: String, chosen: bool, pic: El, lit: bool, on_press: impl Fn(&mut App) + 'static) -> El {
    let ring = if chosen { t.identity().solid } else { t.c.line };
    // The ring is a frame of its own round the picture, so the picture's clip never covers it.
    let frame = col().key(format!("{key}-frame")).w_full().padding(2.0).radius(11.0).round_as(t).border(if chosen { 2.0 } else { 1.0 }, ring).child(pic);
    let name = text(title.to_owned()).font(weight(t.ty.xs, if chosen { t.ty.medium } else { t.ty.regular })).color(if chosen { t.ink() } else { t.ink_muted() }).a11y_hidden();
    let mut face = col().key(key).role("radio").label(label).checked(chosen).focusable(true).grow(1.0).min_w(0.0).gap(6.0).items_center().radius(10.0).round_as(t).child(frame).child(name);
    if lit {
        // A search found it: the same tint that marks a found row.
        face = face.fill(t.identity().bg);
    }
    paint_state(face, &t.mat.ghost, States::default()).on_press(on_press)
}

/// One tile of the mode choice: Neko in that look (in the chosen theme's colours).
fn mode_tile(t: &Theme, family: Family, mode: Mode, chosen: bool) -> El {
    let key = format!("settings-mode-{}", mode.key());
    let (l, d) = themes::previews(family);
    let pic = picture(&key, &l, &d, mode);
    tile(t, key, mode.title(), mode.title().to_owned(), chosen, pic, false, move |s: &mut App| s.set_mode(mode))
}

fn modes(s: &App, t: &Theme, f: &Found) -> El {
    let mut tiles = row().key("settings-mode").role("radiogroup").label("Mode").w_full().gap(8.0).focus_group();
    for m in Mode::ALL {
        tiles = tiles.child(mode_tile(t, s.theme_family, m, m == s.mode));
    }
    let tray = col().key("settings-mode-row").w_full().padding(look::PAD_X).child(tiles);
    f.lit(t, "settings-mode", Group::new("settings-mode-group", "Mode").row(tray).build(t))
}

/// One tile of the theme choice: the family's light look beside its dark one.
fn theme_tile(t: &Theme, family: Family, chosen: bool, lit: bool) -> El {
    let key = format!("settings-theme-{}", family.key());
    let (l, d) = themes::previews(family);
    let pic = picture(&key, &l, &d, Mode::System);
    let (light, dark) = family.variants();
    tile(t, key, family.title(), format!("{}, {light} and {dark}", family.title()), chosen, pic, lit, move |s: &mut App| s.set_theme_family(family))
}

/// The colour themes, three to a row; Mode decides which look of the chosen one shows.
fn themes_group(s: &App, t: &Theme, f: &Found) -> El {
    let mut grid = col().key("settings-theme-grid").role("radiogroup").label("Theme").w_full().gap(12.0).focus_group();
    for chunk in Family::ALL.chunks(TILES_PER_ROW) {
        let mut line = row().key(format!("settings-theme-line-{}", chunk[0].key())).w_full().gap(8.0);
        for fam in chunk {
            line = line.child(theme_tile(t, *fam, *fam == s.theme_family, f.is_lit(&format!("settings-theme-{}", fam.key()))));
        }
        // An unfinished row keeps its tiles the width of the rest.
        for _ in chunk.len()..TILES_PER_ROW {
            line = line.child(col().grow(1.0).min_w(0.0));
        }
        grid = grid.child(line);
    }
    let tray = col().key("settings-theme-row").w_full().padding(look::PAD_X).child(grid);
    let foot = footnote(t, "settings-theme-words", "Each theme has a light and a dark look; Mode above picks which one shows.");
    f.lit(t, "settings-theme", Group::new("settings-theme-group", "Theme").row(tray).foot(foot).build(t))
}

fn text_group(s: &App, t: &Theme, f: &Found) -> El {
    let names = TextSize::ALL.map(TextSize::title);
    let at = TextSize::ALL.iter().position(|x| *x == s.text_size).unwrap_or(1);
    let help = "Controls keep their size; words grow.";
    let size = SegmentedControl::<App>::new("settings-text-size", "Text size", &names, at)
        .size(Size::Sm)
        .on_change(|s: &mut App, i| s.set_text_size(TextSize::ALL[i.min(3)]))
        .build(t)
        .description(help);
    let sample = text(SAMPLE).key("settings-text-sample").font(t.ty.base).color(t.ink()).wrap().min_w(0.0);
    let widths = Width::ALL.map(Width::title);
    let wat = Width::ALL.iter().position(|x| *x == s.conversation_width).unwrap_or(0);
    let whelp = "How wide a thread's messages may run.";
    let width = SegmentedControl::<App>::new("settings-conversation-width", "Conversation width", &widths, wat)
        .size(Size::Sm)
        .on_change(|s: &mut App, i| s.set_conversation_width(Width::ALL[i.min(2)]))
        .build(t)
        .description(whelp);
    Group::new("settings-text-group", "Text")
        .row(f.lit_row(t, "settings-text-size", Row::new("settings-text-size-row", &crate::icons::TEXT_SIZE, "Text size").desc(help).control(size).below(sample).build(t)))
        .row(f.lit_row(t, "settings-conversation-width", Row::new("settings-conversation-width-row", &crate::icons::WIDTH, "Conversation width").desc(whelp).control(width).build(t)))
        .build(t)
}

/// A value the Mac reports, with an arrow that opens the pane in System Settings that changes it.
fn macos_value(t: &Theme, key: &str, name: &str, on: bool) -> El {
    let ink = t.ink_faint();
    let face = row().key(key.to_owned()).role("link").label(format!("{name}: {}. Open System Settings, Accessibility, Display", if on { "On" } else { "Off" })).focusable(true).gap(3.0).px(4.0).h(t.control.sm).radius(t.radius.sm).round_as(t).center_y();
    paint_state(face, &t.mat.row, States::default())
        .child(text(if on { "On" } else { "Off" }).key(format!("{key}-value")).font(t.ty.sm).color(ink).a11y_hidden())
        .child(glyph(&crate::icons::ARROW_OUT, 12.0, ink))
        .on_press_tx(|_: &mut App, tx: &mut rune::Tx| {
            let _ = tx.open_url_then(SYSTEM_DISPLAY, |_: &mut App, _, _| {});
        })
}

fn from_macos(t: &Theme, f: &Found) -> El {
    let contrast = crate::appearance::increased_contrast_now();
    let motion = t.reduced_motion;
    let foot = footnote(t, "settings-from-macos-words", "Changed in System Settings \u{25b8} Accessibility \u{25b8} Display.");
    f.lit(
        t,
        "settings-from-macos",
        Group::new("settings-from-macos-group", "From macOS")
            .row(f.lit_row(
                t,
                "settings-increase-contrast",
                Row::new("settings-increase-contrast-row", &crate::icons::CONTRAST, "Increase contrast").desc("Lines and quiet words get darker.").aside(macos_value(t, "settings-increase-contrast", "Increase contrast", contrast)).build(t),
            ))
            .row(f.lit_row(
                t,
                "settings-reduce-motion",
                Row::new("settings-reduce-motion-row", &crate::icons::MOTION, "Reduce motion").desc("Neko fades instead of sliding.").aside(macos_value(t, "settings-reduce-motion", "Reduce motion", motion)).build(t),
            ))
            .foot(foot)
            .build(t),
    )
}

pub fn page(s: &App, t: &Theme, f: &Found) -> El {
    look::groups(t, vec![modes(s, t, f), themes_group(s, t, f), text_group(s, t, f), from_macos(t, f)])
}
