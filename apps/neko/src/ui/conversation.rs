//! rune-ui registry: conversation 0.11.0 Copied into your app by `rune-ui add conversation`; yours to change.
//!
//! The scroll area a chat lives in. It stays pinned to the newest content while the reader is at the bottom (Rune's
//! `ScrollSpec::stick_bottom`), lets go as soon as they scroll up, and then shows a raised "Jump to latest" pill over its bottom edge that
//! scrolls back down. The messages sit in a reading column (720 points at most) centred in the area. With no messages it shows an empty
//! state. The app keeps whether the area is at its bottom (`on_at_bottom` reports it, only when it changes).
//!
//! A long conversation draws only what is near the viewport: `rows(count, estimate, key, build)` hands Rune's virtual rows one row
//! for each turn (the elements of one turn, or of a few that belong together), each built only while it is near the viewport and its
//! height measured once seen. The newest turns show at once, the area keeps following the bottom while words stream in, and
//! `Tx::scroll_into_view` reaches any row by its key. A row says where it is in the set (`position_in_set`), so a screen reader
//! knows how many there are though only the near ones exist. `grouped(rows)` is the same rows all built, laid out exactly as `rows`
//! lays them, for a conversation that is short.
//!
//! ```ignore
//! Conversation::new("chat", s.at_bottom).children(messages).empty("Ask anything", "Answers, tool calls and files appear here.")
//!     .on_at_bottom(|s: &mut App, at| s.at_bottom = at).build(t)
//! ```

use std::borrow::Cow;
use std::rc::Rc;

use rune::{El, GrowthSpec, Tx, col, el, row, text};
use rune_ui_style::weight;

use super::base::{Shape, Theme, glyph, hit_area, paint_state};
use super::icons;

/// Between turns, in grid steps: 20 points at the default spacing (Message's `TURN_GAP`; nothing in a conversation sits further apart).
pub const TURN_GAP: f32 = 5.0;

/// What a report of being at the bottom does.
pub type Report<S> = Rc<dyn Fn(&mut S, bool)>;

/// A row's key, from the state and the row's place.
pub type RowKey<S> = Rc<dyn for<'a> Fn(&'a S, usize) -> Cow<'a, str>>;

/// The elements of the row at a place: none when it has nothing to show (it then takes no room and adds no gap).
pub type RowBuild<S> = Rc<dyn Fn(&S, usize) -> Vec<El>>;

/// What the conversation is made of.
enum Body<S: 'static> {
    /// Turns one after another with the turn gap between them, all built.
    Plain(Vec<El>),
    /// Rows (a key and their elements), all built, laid out as `Rows` lays them.
    Grouped(Vec<(String, Vec<El>)>),
    /// Rows built when they come near the viewport.
    Rows { count: usize, estimate: f32, key: RowKey<S>, build: RowBuild<S>, overscan: Option<(f32, f32)> },
}

/// One row: its elements a turn gap apart, half a gap above and below (two rows then stand a whole gap apart, and Rune measures a
/// row's height with its padding, which a stack gap would not give it). No elements, no room.
fn padded(t: &Theme, key: String, els: Vec<El>, at: usize, total: usize) -> El {
    if els.is_empty() {
        return el().key(key).h(0.0).w_full().a11y_hidden();
    }
    col().key(key).w_full().py(t.space.at(TURN_GAP / 2.0)).gap(t.space.at(TURN_GAP)).position_in_set(at + 1, total).children(els)
}

pub struct Conversation<S: 'static> {
    key: String,
    at_bottom: bool,
    body: Body<S>,
    empty: Option<(String, String)>,
    height: Option<f32>,
    column: f32,
    report: Option<Report<S>>,
    live: bool,
}

impl<S: 'static> Conversation<S> {
    /// `at_bottom`: what the area last reported (true until it says otherwise).
    pub fn new(key: impl Into<String>, at_bottom: bool) -> Conversation<S> {
        Conversation { key: key.into(), at_bottom, body: Body::Plain(Vec::new()), empty: None, height: None, column: 720.0, report: None, live: true }
    }

    /// Whether new content is read out as it arrives (the `log` role's polite live region; on by default). Turn it off while an
    /// agent streams, where every token would be spoken, and announce the turn once it ends (`Tx::announce`).
    pub fn live(mut self, on: bool) -> Self {
        self.live = on;
        self
    }

    pub fn child(mut self, e: El) -> Self {
        if let Body::Plain(v) = &mut self.body {
            v.push(e);
        }
        self
    }

    pub fn children(mut self, es: impl IntoIterator<Item = El>) -> Self {
        if let Body::Plain(v) = &mut self.body {
            v.extend(es);
        }
        self
    }

    /// The conversation as rows, each a key and the elements of one turn (or a few that belong together), all built now. The rows
    /// are padded and spaced as `rows` pads and spaces its own, so a conversation that grows from `grouped` to `rows` looks the same.
    pub fn grouped(mut self, rows: impl IntoIterator<Item = (String, Vec<El>)>) -> Self {
        self.body = Body::Grouped(rows.into_iter().collect());
        self
    }

    /// A long conversation: `count` rows, row `i` keyed `key(s, i)` and built by `build(s, i)` only while it is near the viewport
    /// (Rune's `virtual_rows`; `estimate` is a row's height in points until it has been seen). Keys are unique and stay with their
    /// row. A row with nothing to show returns no elements. A row's elements keep their own keys, but only while the row is built:
    /// to reach one that is far away, scroll to its row's key (`Tx::scroll_into_view`).
    pub fn rows(
        mut self,
        count: usize,
        estimate: f32,
        key: impl for<'a> Fn(&'a S, usize) -> Cow<'a, str> + 'static,
        build: impl Fn(&S, usize) -> Vec<El> + 'static,
    ) -> Self {
        self.body = Body::Rows { count, estimate, key: Rc::new(key), build: Rc::new(build), overscan: None };
        self
    }

    /// How far a `rows` list keeps rows built beyond the viewport, in viewports (Rune's `virtual_overscan`).
    pub fn overscan(mut self, overscan: f32, edge: f32) -> Self {
        if let Body::Rows { overscan: o, .. } = &mut self.body {
            *o = Some((overscan, edge));
        }
        self
    }

    /// What shows while there are no messages: a title and a line under it.
    pub fn empty(mut self, title: impl Into<String>, description: impl Into<String>) -> Self {
        self.empty = Some((title.into(), description.into()));
        self
    }

    /// A fixed height (otherwise it fills what holds it).
    pub fn height(mut self, h: f32) -> Self {
        self.height = Some(h);
        self
    }

    /// The reading column's widest (720).
    pub fn column(mut self, w: f32) -> Self {
        self.column = w;
        self
    }

    /// Whether the area shows its bottom: once after it is first laid out, then whenever that changes.
    pub fn on_at_bottom(mut self, f: impl Fn(&mut S, bool) + 'static) -> Self {
        self.report = Some(Rc::new(f));
        self
    }

    pub fn build(self, t: &Theme) -> El {
        let scroll_key = format!("{}-scroll", self.key);
        let empty = match &self.body {
            Body::Plain(v) => v.is_empty(),
            Body::Grouped(v) => v.is_empty(),
            Body::Rows { count, .. } => *count == 0,
        };
        let content = if empty {
            let (title, words) = self.empty.clone().unwrap_or_else(|| ("No messages yet".to_owned(), String::new()));
            let mut e = col().key(format!("{}-empty", self.key)).role("status").label(title.clone()).w_full().min_h(240.0).gap(t.space.at(2.0)).center().px(t.metrics.inset)
                .child(glyph(&icons::SPARKLE, t.control.icon_lg + 4.0, t.ink_faint()))
                .child(text(title).font(weight(t.ty.lg, t.ty.medium)).color(t.ink()).a11y_hidden());
            if !words.is_empty() {
                e = e.child(text(words).font(t.ty.base).color(t.ink_muted()).wrap().max_w(360.0).a11y_hidden());
            }
            e
        } else {
            let content = col().key(format!("{}-content", self.key)).w_full().max_w(self.column).px(t.metrics.inset);
            // Rows carry the gap themselves (half above, half below), so the list has none of its own and its top and bottom
            // padding is the page's less that half.
            let edge = t.space.at(6.0 - TURN_GAP / 2.0);
            match self.body {
                Body::Plain(v) => content.py(t.space.at(6.0)).gap(t.space.at(TURN_GAP)).children(v),
                Body::Grouped(rows) => {
                    let total = rows.len();
                    content.py(edge).children(rows.into_iter().enumerate().map(|(i, (key, els))| padded(t, key, els, i, total)))
                }
                Body::Rows { count, estimate, key, build, overscan } => {
                    // The theme is not 'static: a row is padded with what it measured.
                    let (half, gap) = (t.space.at(TURN_GAP / 2.0), t.space.at(TURN_GAP));
                    let at_key = key.clone();
                    let mut list = content.py(edge).growth(GrowthSpec::default()).virtual_rows(
                        count,
                        estimate,
                        move |s: &S, i| key(s, i),
                        move |s: &S, i| {
                            let els = build(s, i);
                            let key = at_key(s, i).into_owned();
                            if els.is_empty() {
                                return el().key(key).h(0.0).w_full().a11y_hidden();
                            }
                            col().key(key).w_full().py(half).gap(gap).position_in_set(i + 1, count).children(els)
                        },
                    );
                    if let Some((o, e)) = overscan {
                        list = list.virtual_overscan(o, e);
                    }
                    list
                }
            }
        };
        let mut scroll = col().key(scroll_key.clone()).role("log").label("Conversation").w_full().h_full().items_center().scroll(rune::ScrollSpec { stick_bottom: true }).scroll_edge_fade(24.0).child(content);
        if !self.live {
            scroll = scroll.live_region(rune::LiveRegion::Off);
        }
        if let Some(f) = self.report {
            scroll = scroll.on_at_bottom(move |s: &mut S, at: bool| f(s, at));
        }
        let mut frame = el().key(self.key.clone()).w_full().child(scroll);
        frame = match self.height {
            Some(h) => frame.h(h),
            None => frame.h_full(),
        };
        if !self.at_bottom && !empty {
            let h = t.control.sm;
            let (target, again) = (scroll_key.clone(), scroll_key.clone());
            let face = paint_state(row().key(format!("{}-jump", self.key)).role("button").label("Jump to latest").focusable(true).h(h).pl(t.space.at(2.5)).pr(t.space.at(3.0)).gap(t.space.at(1.5)).center().radius(h / 2.0), &t.mat.raised, Default::default())
                .child(glyph(&icons::ARROW_DOWN, t.control.icon_sm, t.ink_muted()))
                .child(text("Jump to latest").font(weight(t.ty.sm, t.ty.medium)).color(t.ink()).a11y_hidden())
                .on_press_tx(move |_: &mut S, tx: &mut Tx| tx.scroll_to_bottom(target.clone()));
            let hit = hit_area::<S>(&format!("{}-jump", self.key), face, 0.0, t.control.slop(h), None).on_press_tx(move |_: &mut S, tx: &mut Tx| tx.scroll_to_bottom(again.clone()));
            frame = frame.child(row().pin(Some(0.0), None, Some(0.0), Some(t.space.at(4.0))).justify_center().child(hit));
        }
        frame.round_as(t)
    }
}
