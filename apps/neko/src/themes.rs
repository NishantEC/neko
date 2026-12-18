//! The colour themes (Settings ▸ Appearance ▸ Theme): a family is one theme file with a light variant and a dark variant, so
//! Mode decides which shows (docs/knowledge/design.md, "Themes"). House is the default; the others are the published palettes of
//! Catppuccin, Gruvbox, Rosé Pine, Solarized, Tokyo Night and Nord, and Neutral. Every file is House's own structure with the
//! family's colours (`scripts/make-theme.py`), so the one theme builder (`view::theme_in`) reads them all.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use rune::Color;

use crate::ui::base::Theme;

/// A theme family.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Family {
    #[default]
    House,
    Catppuccin,
    Gruvbox,
    RosePine,
    Solarized,
    TokyoNight,
    Nord,
    Neutral,
}

impl Family {
    /// In the order the gallery shows them.
    pub const ALL: [Family; 8] = [Family::House, Family::Catppuccin, Family::Gruvbox, Family::RosePine, Family::Solarized, Family::TokyoNight, Family::Nord, Family::Neutral];

    /// The word kept in the prefs, used in keys and scene names.
    pub fn key(self) -> &'static str {
        match self {
            Family::House => "house",
            Family::Catppuccin => "catppuccin",
            Family::Gruvbox => "gruvbox",
            Family::RosePine => "rose-pine",
            Family::Solarized => "solarized",
            Family::TokyoNight => "tokyo-night",
            Family::Nord => "nord",
            Family::Neutral => "neutral",
        }
    }

    /// An unknown or missing word is House.
    pub fn from_key(k: &str) -> Family {
        Family::ALL.into_iter().find(|f| f.key() == k).unwrap_or_default()
    }

    pub fn title(self) -> &'static str {
        match self {
            Family::House => "House",
            Family::Catppuccin => "Catppuccin",
            Family::Gruvbox => "Gruvbox",
            Family::RosePine => "Rosé Pine",
            Family::Solarized => "Solarized",
            Family::TokyoNight => "Tokyo Night",
            Family::Nord => "Nord",
            Family::Neutral => "Neutral",
        }
    }

    /// What the family calls its light and its dark variant.
    pub fn variants(self) -> (&'static str, &'static str) {
        match self {
            Family::House | Family::Gruvbox | Family::Solarized | Family::Neutral => ("Light", "Dark"),
            Family::Catppuccin => ("Latte", "Mocha"),
            Family::RosePine => ("Dawn", "Main"),
            Family::TokyoNight => ("Day", "Night"),
            Family::Nord => ("Snow Storm", "Polar Night"),
        }
    }

    /// The variant shown in a look: its own name.
    pub fn variant(self, dark: bool) -> &'static str {
        let (l, d) = self.variants();
        if dark { d } else { l }
    }

    /// The theme file.
    pub fn json(self) -> &'static str {
        match self {
            Family::House => include_str!("../themes/neko.json"),
            Family::Catppuccin => include_str!("../themes/catppuccin.json"),
            Family::Gruvbox => include_str!("../themes/gruvbox.json"),
            Family::RosePine => include_str!("../themes/rose-pine.json"),
            Family::Solarized => include_str!("../themes/solarized.json"),
            Family::TokyoNight => include_str!("../themes/tokyo-night.json"),
            Family::Nord => include_str!("../themes/nord.json"),
            Family::Neutral => include_str!("../themes/neutral.json"),
        }
    }

    /// The scene names' word for a variant ("gruvbox-dark", "rose-pine-dawn", "nord-snow-storm").
    pub fn scene_word(self, dark: bool) -> String {
        format!("{}-{}", self.key(), self.variant(dark).to_lowercase().replace(' ', "-"))
    }
}

thread_local! {
    /// The light and the dark theme of each family at the default text size, for the pictures (they show a family, whichever is chosen).
    static PREVIEWS: RefCell<HashMap<Family, (Rc<Theme>, Rc<Theme>)>> = RefCell::new(HashMap::new());
    /// The family's blue in each look (the unread dot's colour).
    static BLUES: RefCell<HashMap<Family, (Color, Color)>> = RefCell::new(HashMap::new());
}

/// The family's two themes, built once.
pub fn previews(f: Family) -> (Rc<Theme>, Rc<Theme>) {
    PREVIEWS.with(|c| c.borrow_mut().entry(f).or_insert_with(|| (Rc::new(crate::view::theme_in(f, false, false, crate::appearance::TextSize::Default)), Rc::new(crate::view::theme_in(f, true, false, crate::appearance::TextSize::Default)))).clone())
}

/// The family's blue (its `blue` ramp: step 500 in light, 400 in dark, which House's unread dot has always been).
pub fn blue(f: Family, dark: bool) -> Color {
    let (l, d) = BLUES.with(|c| {
        *c.borrow_mut().entry(f).or_insert_with(|| {
            let file = rune_ui_style::tokens::ThemeFile::parse(f.json()).expect("the theme file is valid (tested)");
            let step = |s: &str| file.ramps.get("blue").and_then(|r| r.get(s)).copied().expect("the theme file has a blue ramp");
            (step("500"), step("400"))
        })
    });
    if dark { d } else { l }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_family_reads_back_from_its_key_and_an_unknown_key_is_house() {
        for f in Family::ALL {
            assert_eq!(Family::from_key(f.key()), f);
        }
        assert_eq!(Family::from_key("glass"), Family::House);
        assert_eq!(Family::from_key(""), Family::House);
    }
}
