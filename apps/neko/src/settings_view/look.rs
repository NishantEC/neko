//! Settings' look, "Mac inset with icons" (docs/knowledge/design.md, "The settings box and row"): a page is a column of groups. A group
//! is a section name above a box; the box holds rows, a hairline between them; an optional footnote stands under it. A row is a small
//! icon tile, the name over a quiet description, and the control at the right; a row that needs room (a list, a card, a form) puts its
//! content under its text instead. Every page is built from these and nothing else, so one change here changes them all.

use rune::{Color, El, Icon, col, el, row, text};
use rune_ui_style::weight;

use crate::state::App;
use crate::ui::base::{Delta, Material, Recipe, Shape, State, Theme, glyph, hit_area, paint_state, press, states};

/// The widest a page's column grows.
pub const PAGE: f32 = 600.0;
/// The box's corner radius.
pub const BOX_RADIUS: f32 = 10.0;
/// The least a row is tall, its padding, and the gap between its parts.
pub const ROW_MIN: f32 = 44.0;
pub const PAD_X: f32 = 12.0;
pub const PAD_Y: f32 = 8.0;
pub const GAP: f32 = 10.0;
/// The icon tile, its corner radius and the glyph in it.
pub const TILE: f32 = 24.0;
pub const TILE_RADIUS: f32 = 6.0;
pub const TILE_ICON: f32 = 15.0;
/// Where a row's text starts inside the box: a stacked row's content and a hairline start here.
pub const TEXT_INSET: f32 = PAD_X + TILE + GAP;
/// The room between a row's text and its control.
pub const CONTROL_GAP: f32 = 14.0;
/// A group's section name and footnote are this far from the box, and a group from the next.
pub const LABEL_GAP: f32 = 6.0;
pub const GROUP_GAP: f32 = 20.0;
/// The page's name stands this far above the first group.
pub const TITLE_GAP: f32 = 14.0;

/// What the box and the icon tiles are filled with: the ink at a few hundredths, so the fill follows the theme.
pub fn fill(t: &Theme) -> Color {
    t.ink().alpha(0.045)
}

/// A page's name: one quiet line, level 2, on the box's text inset.
pub fn title(t: &Theme, words: &str) -> El {
    text(words.to_owned()).key("settings-page-title").role("heading").level(2).font(weight(t.ty.base, t.ty.semibold)).color(t.ink()).pl(PAD_X)
}

/// A surface of Settings that is its own box (a plugin's detail card): the box's fill and corners.
pub fn boxed(t: &Theme, e: El) -> El {
    e.radius(BOX_RADIUS).round_as(t).fill(fill(t))
}

/// A line under a box: the facts that sit after its rows, in the small step and the faint ink.
pub fn footnote(t: &Theme, key: &str, words: impl Into<String>) -> El {
    text(words.into()).key(key.to_owned()).font(t.ty.xs).color(t.ink_faint()).wrap().min_w(0.0)
}

/// A page's groups, one column 20 apart.
pub fn groups(t: &Theme, children: Vec<El>) -> El {
    let _ = t;
    let mut c = col().w_full().gap(GROUP_GAP);
    for g in children {
        c = c.child(g);
    }
    c
}

/// A section name above a box of rows.
pub struct Group {
    key: String,
    name: Option<String>,
    rows: Vec<El>,
    foot: Option<El>,
    /// Where the hairlines start (the text's inset, or the box's own padding for a table of plain rows) and what the box is to
    /// assistive technology.
    line_from: f32,
    as_list: bool,
}

impl Group {
    pub fn new(key: impl Into<String>, name: impl Into<String>) -> Group {
        Group { key: key.into(), name: Some(name.into()), rows: Vec::new(), foot: None, line_from: TEXT_INSET, as_list: false }
    }

    /// A group with no name above it (the page's name says it).
    pub fn bare(key: impl Into<String>, label: impl Into<String>) -> Group {
        let mut g = Group::new(key, label);
        g.name = None;
        g.rows = Vec::new();
        g
    }

    pub fn row(mut self, r: El) -> Group {
        self.rows.push(r);
        self
    }

    pub fn rows(mut self, rows: impl IntoIterator<Item = El>) -> Group {
        self.rows.extend(rows);
        self
    }

    /// A table of plain rows (no icon tile): the hairlines start at the box's padding, and the box is a list.
    pub fn table(mut self) -> Group {
        self.line_from = PAD_X;
        self.as_list = true;
        self
    }

    pub fn foot(mut self, e: El) -> Group {
        self.foot = Some(e);
        self
    }

    /// Whether anything is in the box.
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    pub fn build(self, t: &Theme) -> El {
        let label = self.name.clone().unwrap_or_else(|| self.key.clone());
        let mut c = col().key(self.key.clone()).w_full().gap(LABEL_GAP);
        if let Some(n) = &self.name {
            c = c.child(text(n.clone()).key(format!("{}-name", self.key)).role("heading").level(3).font(weight(t.ty.xs, t.ty.semibold)).color(t.ink_faint()).pl(PAD_X).truncate().min_w(0.0));
        }
        let mut b = col().key(format!("{}-box", self.key)).role(if self.as_list { "list" } else { "group" }).label(label).w_full().radius(BOX_RADIUS).round_as(t).fill(fill(t));
        for (i, r) in self.rows.into_iter().enumerate() {
            // A hairline between rows, never above the first: it starts at the text and ends 12 from the right.
            if i > 0 {
                b = b.child(hairline(t, &format!("{}-line-{i}", self.key), self.line_from));
            }
            b = b.child(r);
        }
        c = c.child(b);
        if let Some(f) = self.foot {
            c = c.child(f.px(PAD_X));
        }
        c
    }
}

fn hairline(t: &Theme, key: &str, from: f32) -> El {
    row().key(key.to_owned()).w_full().pl(from).pr(PAD_X).child(el().key(format!("{key}-rule")).grow(1.0).h(1.0).fill(t.c.line)).a11y_hidden()
}

/// The icon tile: a small rounded square on the box's own tint, the glyph in the second ink.
pub fn tile(t: &Theme, icon: &'static Icon) -> El {
    row().size(TILE, TILE).shrink().center().radius(TILE_RADIUS).round_as(t).fill(fill(t)).child(glyph(icon, TILE_ICON, t.ink_muted()))
}

/// One row of a box.
pub struct Row {
    key: String,
    icon: Option<&'static Icon>,
    lead: Option<El>,
    name: String,
    desc: Option<String>,
    extra: Vec<El>,
    control: Option<El>,
    /// The control carries the row's name and description to assistive technology, so the words are not read twice.
    named: bool,
    below: Vec<El>,
    wrap_name: bool,
}

impl Row {
    pub fn new(key: impl Into<String>, icon: &'static Icon, name: impl Into<String>) -> Row {
        Row { key: key.into(), icon: Some(icon), lead: None, name: name.into(), desc: None, extra: Vec::new(), control: None, named: false, below: Vec::new(), wrap_name: false }
    }

    /// A row led by something of its own (a cat's face, a provider's mark), 24 points square, in place of the icon tile.
    pub fn led(key: impl Into<String>, lead: El, name: impl Into<String>) -> Row {
        Row { key: key.into(), icon: None, lead: Some(lead), name: name.into(), desc: None, extra: Vec::new(), control: None, named: false, below: Vec::new(), wrap_name: false }
    }

    pub fn desc(mut self, d: impl Into<String>) -> Row {
        self.desc = Some(d.into());
        self
    }

    /// A line under the description (facts, a warning), already built.
    pub fn line(mut self, e: El) -> Row {
        self.extra.push(e);
        self
    }

    /// The control at the right. It is named for the row (its own label and help say the name and description).
    pub fn control(mut self, e: El) -> Row {
        self.control = Some(e);
        self.named = true;
        self
    }

    /// Something at the right that does not carry the row's name: a value, a badge, buttons.
    pub fn aside(mut self, e: El) -> Row {
        self.control = Some(e);
        self.named = false;
        self
    }

    /// Content under the text, at the text's inset: a list, a card's body, a form.
    pub fn below(mut self, e: El) -> Row {
        self.below.push(e);
        self
    }

    pub fn wrap_name(mut self) -> Row {
        self.wrap_name = true;
        self
    }

    pub fn build(self, t: &Theme) -> El {
        let lead = match (self.lead, self.icon) {
            (Some(l), _) => row().size(TILE, TILE).shrink().center().child(l),
            (None, Some(i)) => tile(t, i),
            (None, None) => el().size(TILE, TILE),
        };
        let mut name = text(self.name.clone()).font(t.ty.sm).color(t.ink());
        name = if self.wrap_name { name.wrap().min_w(0.0) } else { name.truncate().min_w(0.0) };
        let mut words = col().grow(1.0).shrink().min_w(0.0).gap(1.0).child(if self.named { name.a11y_hidden() } else { name });
        if let Some(d) = &self.desc {
            let d = text(d.clone()).key(format!("{}-desc", self.key)).font(t.ty.xs).color(t.ink_faint()).wrap().min_w(0.0);
            words = words.child(if self.named { d.a11y_hidden() } else { d });
        }
        for e in self.extra {
            words = words.child(e);
        }
        let mut top = row().w_full().gap(GAP).center_y().child(lead).child(words);
        if let Some(c) = self.control {
            top = top.child(row().shrink().ml(CONTROL_GAP - GAP).center_y().child(c));
        }
        let mut r = col().key(self.key).w_full().min_h(ROW_MIN).px(PAD_X).py(PAD_Y).justify_center().gap(PAD_Y).child(top);
        if !self.below.is_empty() {
            let mut under = col().w_full().pl(TILE + GAP).gap(PAD_Y);
            for e in self.below {
                under = under.child(e);
            }
            r = r.child(under);
        }
        r
    }
}

/// A value the person reads and cannot change, quiet at the right.
pub fn value(t: &Theme, key: &str, words: impl Into<String>) -> El {
    text(words.into()).key(key.to_owned()).font(t.ty.sm).color(t.ink_faint()).truncate().min_w(0.0)
}

/// "Name ›": a link at the right of a row that opens another page of Settings, named "Settings ▸ Name" to assistive technology.
pub fn page_row_link(t: &Theme, key: &str, label: &str, page: super::Page) -> El {
    use crate::ui::base::States;
    let ink = t.c.accent.fg;
    let face = row().key(key.to_owned()).role("link").label(format!("Settings \u{25b8} {}", page.title())).focusable(true).gap(2.0).px(4.0).h(t.control.sm).radius(t.radius.sm).round_as(t).center_y();
    paint_state(face, &t.mat.row, States::default())
        .child(text(label.to_owned()).font(t.ty.sm).color(ink).a11y_hidden())
        .child(glyph(&crate::ui::icons::CHEVRON_RIGHT, 12.0, ink))
        .on_press(move |s: &mut App| {
            s.confirm = None;
            s.open_settings();
            s.set_settings_page(page);
        })
}

/// The small switch of a row: a 28 by 17 track (the identity colour on, the ink's own tint off) and a white disc, the whole row's
/// name and help on it. rune-ui's Switch is 36 by 22; a compact size is an upstream ask (docs/knowledge/rune-ui-in-neko.md).
pub fn switch(t: &Theme, key: &str, label: &str, help: Option<&str>, on: bool, disabled: bool, on_toggle: impl Fn(&mut App) + 'static) -> El {
    const W: f32 = 28.0;
    const H: f32 = 17.0;
    const PAD: f32 = 2.0;
    let d = H - 2.0 * PAD;
    let live = !disabled;
    let thumb = el().size(d, d).radius(d / 2.0).fill(Color::WHITE).box_shadow(rune::Shadow { y: 0.5, blur: 1.5, color: Color::BLACK.alpha(0.28), ..rune::Shadow::default() }).a11y_hidden();
    let track_fill = if on { t.identity().solid } else { t.ink().alpha(if t.dark { 0.22 } else { 0.16 }) };
    let track = row().size(W, H).padding(PAD).center_y().radius(H / 2.0).fill(track_fill).child(thumb).a11y_hidden();
    let track = if on { track.justify_end() } else { track.justify_start() };
    let mut e = row().key(key.to_owned()).role("switch").label(label.to_owned()).checked(on).focusable(live).center_y().radius(H / 2.0).child(track);
    if let Some(h) = help {
        e = e.description(h.to_owned());
    }
    let line = Material::new(Recipe::new()).on(State::FocusVisible, t.mat.ghost.focus.clone()).on(State::Disabled, Delta::new().opacity(t.control.disabled));
    e = paint_state(e, &line, states(None, disabled, false));
    if !live {
        e = e.disabled(true);
    }
    let p = live.then(|| press(on_toggle));
    if let Some(f) = p.clone() {
        e = e.on_press(move |s: &mut App| f(s));
    }
    hit_area(key, e, t.control.slop(W), t.control.slop(H), p)
}
