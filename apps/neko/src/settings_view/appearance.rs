//! Settings ▸ Appearance: the window's mode (System, Light, Dark, each a small picture of Neko), the text size with a live line, how wide
//! a thread's messages run, and what the Mac says about contrast and motion, read-only (docs/knowledge/app-shell.md, "Appearance").
//! These are this Mac's own view preferences, kept in the app's prefs (`crate::appearance`), never in the daemon.

use rune::{Color, El, col, el, row, text};
use rune_ui_style::weight;

use super::look::{self, Group, Row, footnote};
use super::Found;
use crate::appearance::{Mode, TextSize, Width};
use crate::state::App;
use crate::ui::base::{Shape, Size, States, Theme, glyph, paint_state};
use crate::ui::segmented_control::SegmentedControl;

/// The sample line under the text size: it is drawn in the live theme, so it grows as the choice is made.
pub const SAMPLE: &str = "Miso finished the tests: 42 passed, and the gate took 4 minutes.";
/// System Settings ▸ Accessibility ▸ Display.
pub const SYSTEM_DISPLAY: &str = "x-apple.systempreferences:com.apple.Accessibility-Settings.extension?Display";

/// A mode picture's height.
const PICTURE_H: f32 = 98.0;

thread_local! {
    /// The theme in each mode, for the pictures (they show Neko in a mode, whichever the window is in).
    static MODES: (std::rc::Rc<Theme>, std::rc::Rc<Theme>) = (std::rc::Rc::new(crate::view::theme(false, false)), std::rc::Rc::new(crate::view::theme(true, false)));
}

/// A colour of the picture in each mode; System takes both, split across the picture.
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

/// Neko in `mode`, drawn small: the window's ground, a pane card with three lines, and a pill.
fn picture(t: &Theme, key: &str, mode: Mode) -> El {
    let (l, d) = MODES.with(|m| (m.0.clone(), m.1.clone()));
    let ground = Pair { light: crate::view::ground(&l), dark: crate::view::ground(&d) };
    let card = Pair { light: crate::sidebar::panel_bg(&l), dark: crate::sidebar::panel_bg(&d) };
    let pill = Pair { light: crate::view::raised_fill(&l), dark: crate::view::raised_fill(&d) };
    let line = Pair { light: l.ink().alpha(0.16), dark: d.ink().alpha(0.2) };
    let mut lines = col().w_full().gap(4.0);
    for w in [0.66, 1.0, 0.66] {
        lines = lines.child(row().w_full().child(line.paint(el().h(5.0).w(88.0 * w).radius(2.5), mode)));
    }
    let pane = col().key(format!("{key}-pane")).w(130.0).h(PICTURE_H - 18.0).mt(18.0).padding(8.0).gap(14.0).child(lines).child(row().w_full().justify_center().child(pill.paint(el().w(82.0).h(10.0).radius(5.0), mode)));
    let pane = card.paint(pane.radius(6.0), mode);
    let inner = row().w_full().h_full().justify_center().child(pane);
    let _ = t;
    ground.paint(col().key(format!("{key}-picture")).w_full().h(PICTURE_H).clip_rounded(7.0).child(inner), mode)
}

/// One tile of the mode choice: its picture over its name, a teal ring when chosen.
fn mode_tile(t: &Theme, mode: Mode, chosen: bool) -> El {
    let key = format!("settings-mode-{}", mode.key());
    let ring = if chosen { t.identity().solid } else { t.c.line };
    let pic = picture(t, &key, mode);
    // The ring is a frame of its own round the picture, so the picture's clip never covers it: 2 points teal when chosen, else a hairline.
    let frame = col().key(format!("{key}-frame")).w_full().padding(2.0).radius(11.0).round_as(t).border(if chosen { 2.0 } else { 1.0 }, ring).child(pic);
    let name = text(mode.title()).font(weight(t.ty.xs, if chosen { t.ty.medium } else { t.ty.regular })).color(if chosen { t.ink() } else { t.ink_muted() }).a11y_hidden();
    let face = col().key(key).role("radio").label(mode.title()).checked(chosen).focusable(true).grow(1.0).min_w(0.0).gap(6.0).items_center().radius(10.0).round_as(t).child(frame).child(name);
    paint_state(face, &t.mat.ghost, States::default()).on_press(move |s: &mut App| s.set_mode(mode))
}

fn modes(s: &App, t: &Theme, f: &Found) -> El {
    let mut tiles = row().key("settings-mode").role("radiogroup").label("Mode").w_full().gap(8.0).focus_group();
    for m in Mode::ALL {
        tiles = tiles.child(mode_tile(t, m, m == s.mode));
    }
    let tray = col().key("settings-mode-row").w_full().padding(look::PAD_X).child(tiles);
    f.lit(t, "settings-mode", Group::new("settings-mode-group", "Mode").row(tray).build(t))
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
    look::groups(t, vec![modes(s, t, f), text_group(s, t, f), from_macos(t, f)])
}
