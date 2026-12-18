//! The effort slider of the Model menu: a pill with a dot at every stop, the part up to the chosen stop filled with ink, and a round
//! thumb that sits inside the pill at the chosen stop, with the stops' names under it (docs/knowledge/composer.md, "The Model menu").
//!
//! This is **Neko's own control**, built from Rune's primitives. rune-ui's `slider` (registry 0.5.0) is a 6 point track with a 16 point
//! thumb and no stops; the chosen design needs a 28 point pill, a dot at each stop and labels, so it is not a style of that one. It
//! behaves as that one does: a press jumps to the stop, a drag follows the pointer and snaps, Left and Right move a stop (Home and End
//! the ends), and it reports its value, minimum and maximum to assistive technology as a slider.

use std::rc::Rc;

use rune::{Drag, El, Key, KeyEvent, Phase, Tx, col, el, row, text};

use crate::ui::base::{State, States, Theme, paint, resolve};

/// The pill's height and its thumb's size, and how far the first and last stop's centres are from the pill's ends.
const H: f32 = 28.0;
const THUMB: f32 = 22.0;
const PAD: f32 = H / 2.0;
const DOT: f32 = 6.0;

/// Where a stop's centre is, from the pill's left edge.
pub fn stop_x(width: f32, stops: usize, at: usize) -> f32 {
    let n = stops.max(2) - 1;
    PAD + (width - 2.0 * PAD) * (at.min(n) as f32 / n as f32)
}

/// The stop nearest an x inside the pill (what a press or a drag at that place chooses).
pub fn stop_at(width: f32, stops: usize, x: f32) -> usize {
    let n = stops.max(2) - 1;
    let frac = ((x - PAD) / (width - 2.0 * PAD).max(1.0)).clamp(0.0, 1.0);
    (frac * n as f32).round() as usize
}

/// How far the ink reaches: to the thumb's centre and the pill's own radius past it, so the ink wraps the thumb.
pub fn fill_width(width: f32, stops: usize, at: usize) -> f32 {
    (stop_x(width, stops, at) + PAD).min(width)
}

/// The slider and its labels. `labels` are the stops' names, `at` the chosen one; `change` hears the stop a press, a drag or a key
/// chose (only when it differs from `at`).
pub struct EffortSlider<S: 'static> {
    key: String,
    name: String,
    labels: Vec<String>,
    at: usize,
    width: f32,
    focus: bool,
    change: Option<Rc<dyn Fn(&mut S, usize)>>,
}

impl<S: 'static> EffortSlider<S> {
    pub fn new(key: impl Into<String>, name: impl Into<String>, labels: Vec<String>, at: usize, width: f32) -> Self {
        let at = at.min(labels.len().saturating_sub(1));
        EffortSlider { key: key.into(), name: name.into(), labels, at, width, focus: false, change: None }
    }

    /// The slider takes the keyboard when it is built (⌘⇧E opens the menu with it).
    pub fn autofocus(mut self, on: bool) -> Self {
        self.focus = on;
        self
    }

    pub fn on_change(mut self, f: impl Fn(&mut S, usize) + 'static) -> Self {
        self.change = Some(Rc::new(f));
        self
    }

    pub fn build(self, t: &Theme) -> El {
        let (w, n, at) = (self.width, self.labels.len().max(2), self.at);
        let on_ink = t.c.primary.fg.alpha(0.55);
        let on_well = t.ink_faint().alpha(0.5);
        let well = paint(row().w(w).h(H).radius(H / 2.0), &resolve(&t.mat.well, States::default()));
        let fill = paint(el().absolute(0.0, 0.0).w(fill_width(w, n, at)).h(H).radius(H / 2.0), &resolve(&t.mat.ink, States::default()).shadow_none()).a11y_hidden();
        let mut pill = well.child(fill);
        for i in (0..n).filter(|i| *i != at) {
            let dot = el().absolute(stop_x(w, n, i) - DOT / 2.0, (H - DOT) / 2.0).size(DOT, DOT).radius(DOT / 2.0).fill(if i < at { on_ink } else { on_well }).a11y_hidden();
            pill = pill.child(dot);
        }
        // A white disc on the ink in either theme (Rune's own thumb material is a dark grey on the dark theme's ink).
        let disc = el().absolute(stop_x(w, n, at) - THUMB / 2.0, (H - THUMB) / 2.0).size(THUMB, THUMB).radius(THUMB / 2.0);
        let thumb = if t.dark { disc.fill(rune::Color::WHITE) } else { paint(disc, &t.mat.thumb.base) }.a11y_hidden();
        pill = pill.child(thumb);
        pill = pill.key(self.key.clone()).role("slider").label(self.name.clone()).range_value(at as f64, 0.0, (n - 1) as f64).focusable(true);
        if let Some(word) = self.labels.get(at) {
            pill = pill.description(word.clone());
        }
        // Focus rings the whole pill, as rune-ui's slider does.
        let ring = t.mat.ghost.state(State::FocusVisible);
        if let Some((rw, ro, rc)) = ring.ring_of() {
            pill = pill.focus_ring(rw, ro, rc);
        }
        if self.focus {
            pill = pill.autofocus();
        }
        if let Some(f) = self.change.clone() {
            let g = f.clone();
            pill = pill.on_drag(move |s: &mut S, d: &mut Drag, tx: &mut Tx| {
                tx.instant();
                if matches!(d.phase, Phase::Down | Phase::Move) {
                    let to = stop_at(d.w.max(1.0), n, d.x);
                    if to != at {
                        g(s, to);
                    }
                }
            });
            let k = f.clone();
            pill = pill.on_key(move |s: &mut S, e: &KeyEvent, _| {
                let to = match e.key {
                    Key::Right => (at + 1).min(n - 1),
                    Key::Left => at.saturating_sub(1),
                    Key::Home => 0,
                    Key::End => n - 1,
                    _ => return false,
                };
                if to != at {
                    k(s, to);
                }
                true
            });
        }
        col().w(w).child(pill).child(self.labels_row(t))
    }

    /// The names under the pill: each centred on its stop, the first starting at the first stop and the last ending at the last,
    /// as the design has them. The chosen one is ink, the rest faint; each is pressable like the stop above it.
    fn labels_row(&self, t: &Theme) -> El {
        let (w, n) = (self.width, self.labels.len().max(2));
        let cell = 76.0;
        let mut line = row().w(w).h(16.0).mt(5.0);
        for (i, name) in self.labels.iter().enumerate() {
            let on = i == self.at;
            let words = text(name.clone()).font(if on { rune_ui_style::weight(t.ty.sm, t.ty.medium) } else { t.ty.sm }).color(if on { t.ink() } else { t.ink_faint() }).a11y_hidden();
            let x = stop_x(w, n, i);
            let (left, cell_row) = if i == 0 {
                (x, row().w(cell).h(16.0).justify_start())
            } else if i == n - 1 {
                (x - cell, row().w(cell).h(16.0).justify_end())
            } else {
                (x - cell / 2.0, row().w(cell).h(16.0).justify_center())
            };
            // A mouse shortcut: the slider above is what assistive technology and the keys use, so the names are not stops of their own.
            let mut c = cell_row.key(format!("{}-label-{i}", self.key)).absolute(left, 0.0).child(words).a11y_hidden();
            if let Some(f) = self.change.clone() {
                c = c.on_press(move |s: &mut S| f(s, i));
            }
            line = line.child(c);
        }
        line
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stops_are_spread_between_the_pills_two_end_radii_and_a_press_snaps_to_the_nearest() {
        let w = 346.0;
        assert_eq!(stop_x(w, 4, 0), 14.0);
        assert_eq!(stop_x(w, 4, 3), w - 14.0);
        assert_eq!(stop_x(w, 4, 1), 120.0);
        for i in 0..4 {
            assert_eq!(stop_at(w, 4, stop_x(w, 4, i)), i, "a press on a stop chooses it");
        }
        assert_eq!(stop_at(w, 4, -20.0), 0, "left of the pill is the first stop");
        assert_eq!(stop_at(w, 4, w + 20.0), 3, "right of it the last");
        assert_eq!(stop_at(w, 4, 60.0), 0, "before the halfway point it stays");
        assert_eq!(stop_at(w, 4, 75.0), 1, "past it, it goes to the next");
    }

    #[test]
    fn the_ink_reaches_past_the_thumb_so_it_wraps_it_and_fills_the_pill_at_the_last_stop() {
        let w = 346.0;
        assert_eq!(fill_width(w, 4, 0), 28.0, "at the first stop the ink is a round end");
        assert_eq!(fill_width(w, 4, 3), w);
    }
}
