//! A button whose name says more than its words, or that is on or off, with the name and state on the drawn control itself.
//!
//! rune-ui's Button (0.8) puts its name on the face and wraps the face in its 40 point hit area (role `none`); a `.label(..)` or
//! `.checked(..)` added after `build` lands on that wrapper, so assistive technology read "Stop" and an unnamed box round it, or a
//! checkbox holding a button. rune-ui's Button 0.9 has `.name()` and `.toggle()` for this (upstream branch `roast-r1-b5`, not
//! released yet); until Neko takes it, this draws the same face from the copy's own parts (`ui::base`: the recipe, the states, the
//! hit area) so it looks exactly like a Button. Swap each use for `Button::name` / `Button::toggle` once rune-ui ships them.

use rune::{El, Icon, row, text};

use crate::ui::base::{ButtonVariant, Parts, Press, Shape, Size, SizeExt, Theme, glyph, hit_area, paint, paint_state, press, recipes, states};
use crate::ui::kbd::modifier;

/// A key's glyph and spoken name: rune-ui's modifiers (⌘ ⌥ ⇧ ⌃ ↩) and the delete key (⌫, Neko's own glyph).
fn key_glyph(c: char) -> Option<(&'static Icon, &'static str)> {
    if c == '⌫' { Some((&crate::icons::KEY_DELETE, "Delete")) } else { modifier(c) }
}

/// A chord as it is spoken: "⌘⌫" is "Command Delete".
pub fn spoken(keys: &str) -> String {
    keys.chars().filter(|c| !c.is_whitespace()).map(|c| key_glyph(c).map_or_else(|| c.to_string(), |(_, n)| n.to_owned())).collect::<Vec<_>>().join(" ")
}

/// A chord as small raised caps, one key each, in rune-ui's Kbd look (a glyph for ⌘ ⌥ ⇧ ⌃ ↩ ⌫, the letter for any other key). Out of the accessibility tree: the control says the chord as its description.
pub fn keycaps(t: &Theme, key: &str, keys: &str) -> El {
    let mut r = row().key(key.to_owned()).gap(t.space.at(0.75)).center_y().a11y_hidden();
    for c in keys.chars().filter(|c| !c.is_whitespace()) {
        let cap = row().h(18.0).min_w(18.0).px(t.space.at(1.0)).center().radius(t.radius.sm).round_as(t);
        let recipe = t.mat.raised.base.clone().shadow_none().shadow(rune::Shadow { y: 1.0, color: t.c.line, ..rune::Shadow::default() });
        // A modifier or ↩ or ⌫ is a glyph; any other key (J in ⌘J) is its letter in the same cap.
        let face = match key_glyph(c) {
            Some((icon, _)) => glyph(icon, t.control.icon_sm, t.ink_muted()),
            None => text(c.to_uppercase().to_string()).font(t.ty.xs).color(t.ink_muted()).a11y_hidden(),
        };
        r = r.child(paint(cap, &recipe).child(face));
    }
    r
}

pub struct Control<S: 'static> {
    key: String,
    words: String,
    name: Option<String>,
    variant: ButtonVariant,
    size: Size,
    icon: Option<&'static Icon>,
    keys: Option<String>,
    checked: Option<bool>,
    disabled: bool,
    recipe: Option<Box<dyn Fn(Parts) -> Parts>>,
    press: Option<Press<S>>,
}

impl<S: 'static> Control<S> {
    /// A Default (ink) button showing `words`, named by them until [`Control::name`] says more.
    pub fn new(key: impl Into<String>, words: impl Into<String>) -> Control<S> {
        Control { key: key.into(), words: words.into(), name: None, variant: ButtonVariant::Default, size: Size::Md, icon: None, keys: None, checked: None, disabled: false, recipe: None, press: None }
    }

    /// What assistive technology reads: "Allow cargo test once" on a button that shows "Allow once".
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    pub fn variant(mut self, v: ButtonVariant) -> Self {
        self.variant = v;
        self
    }

    pub fn size(mut self, s: Size) -> Self {
        self.size = s;
        self
    }

    pub fn icon(mut self, i: &'static Icon) -> Self {
        self.icon = Some(i);
        self
    }

    /// A key equivalent drawn as caps after the words ("⌘↩"), and spoken as the control's description ("Command Return").
    pub fn keys(mut self, keys: impl Into<String>) -> Self {
        self.keys = Some(keys.into());
        self
    }

    /// On or off: a toggle button (`checked`), the look left to the variant.
    pub fn toggle(mut self, on: bool) -> Self {
        self.checked = Some(on);
        self
    }

    pub fn disabled(mut self, on: bool) -> Self {
        self.disabled = on;
        self
    }

    /// Changes the parts before painting, as Button's `recipe` does (the red words of a destructive Allow once).
    pub fn recipe(mut self, f: impl Fn(Parts) -> Parts + 'static) -> Self {
        self.recipe = Some(Box::new(f));
        self
    }

    pub fn on_press(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.press = Some(press(f));
        self
    }

    pub fn build(self, t: &Theme) -> El {
        let h = self.size.height(t);
        let mut parts = recipes::button(t, self.variant);
        if let Some(f) = &self.recipe {
            parts = f(parts);
        }
        let st = states(None, self.disabled, false);
        let ink = parts.label.resolve(st);
        let strong = !matches!(self.variant, ButtonVariant::Ghost | ButtonVariant::Link);
        let live = st.live();
        let name = self.name.clone().unwrap_or_else(|| self.words.clone());
        let pad = self.size.pad(t);
        let mut face = row()
            .key(self.key.clone())
            .role(if self.variant == ButtonVariant::Link { "link" } else { "button" })
            .label(name)
            .focusable(live)
            .h(h)
            .gap(if self.size == Size::Sm { t.metrics.gap - 2.0 } else { t.metrics.gap })
            .center()
            .radius(self.size.radius(t))
            .round_as(t)
            .pl(if self.icon.is_some() { pad - 2.0 } else { pad })
            .pr(if self.keys.is_some() { pad - 4.0 } else { pad });
        if let Some(on) = self.checked {
            face = face.checked(on);
        }
        if let Some(k) = &self.keys {
            face = face.description(spoken(k));
        }
        face = paint_state(face, &parts.root, st);
        if let Some(i) = self.icon {
            face = face.child(glyph(i, self.size.icon(t), parts.icon.resolve(st)));
        }
        face = face.child(text(self.words.clone()).font(self.size.text(t, if strong { t.ty.medium } else { t.ty.regular })).color(ink).truncate().min_w(0.0).a11y_hidden());
        if let Some(k) = &self.keys {
            face = face.child(keycaps(t, &format!("{}-keys", self.key), k));
        }
        if !live {
            face = face.disabled(true);
        }
        let press = self.press.filter(|_| live);
        if let Some(f) = press.clone() {
            face = face.on_press(move |s: &mut S| f(s));
        }
        hit_area(&self.key, face, 0.0, t.control.slop(h), press)
    }
}
