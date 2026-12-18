//! Settings ▸ Appearance: the window's mode, its colour theme, the text size and the width of a thread's messages. They are this Mac's own view
//! preferences, kept in the app's prefs (as the sidebar's grouping is), never in the daemon (docs/knowledge/app-shell.md,
//! "Appearance").

use std::cell::Cell;

use crate::state::App;
use crate::themes::Family;

/// The prefs keys.
pub const MODE_KEY: &str = "appearance-mode";
pub const THEME_KEY: &str = "appearance-theme";
pub const TEXT_KEY: &str = "appearance-text-size";
pub const WIDTH_KEY: &str = "appearance-conversation-width";

/// Which look the window has: the Mac's own, or one forced.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    System,
    Light,
    Dark,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::System, Mode::Light, Mode::Dark];

    pub fn key(self) -> &'static str {
        match self {
            Mode::System => "system",
            Mode::Light => "light",
            Mode::Dark => "dark",
        }
    }

    pub fn from_key(k: &str) -> Mode {
        Mode::ALL.into_iter().find(|m| m.key() == k).unwrap_or_default()
    }

    pub fn title(self) -> &'static str {
        match self {
            Mode::System => "System",
            Mode::Light => "Light",
            Mode::Dark => "Dark",
        }
    }

    /// The appearance this forces: None follows the Mac.
    pub fn forced(self) -> Option<bool> {
        match self {
            Mode::System => None,
            Mode::Light => Some(false),
            Mode::Dark => Some(true),
        }
    }
}

/// How large the words are: every text style of the theme scales, controls keep their heights.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextSize {
    Small,
    #[default]
    Default,
    Large,
    Larger,
}

impl TextSize {
    pub const ALL: [TextSize; 4] = [TextSize::Small, TextSize::Default, TextSize::Large, TextSize::Larger];

    pub fn title(self) -> &'static str {
        match self {
            TextSize::Small => "Small",
            TextSize::Default => "Default",
            TextSize::Large => "Large",
            TextSize::Larger => "Larger",
        }
    }

    /// In percent of the theme's own sizes.
    pub fn percent(self) -> u32 {
        match self {
            TextSize::Small => 90,
            TextSize::Default => 100,
            TextSize::Large => 115,
            TextSize::Larger => 130,
        }
    }

    pub fn key(self) -> String {
        self.percent().to_string()
    }

    pub fn from_key(k: &str) -> TextSize {
        TextSize::ALL.into_iter().find(|s| s.key() == k).unwrap_or_default()
    }
}

/// How wide a thread's messages may run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Width {
    #[default]
    Comfortable,
    Wide,
    Full,
}

impl Width {
    pub const ALL: [Width; 3] = [Width::Comfortable, Width::Wide, Width::Full];

    pub fn key(self) -> &'static str {
        match self {
            Width::Comfortable => "comfortable",
            Width::Wide => "wide",
            Width::Full => "full",
        }
    }

    pub fn from_key(k: &str) -> Width {
        Width::ALL.into_iter().find(|w| w.key() == k).unwrap_or_default()
    }

    pub fn title(self) -> &'static str {
        match self {
            Width::Comfortable => "Comfortable",
            Width::Wide => "Wide",
            Width::Full => "Full",
        }
    }

    /// What multiplies the thread's column and the measure of its prose; Full has no end (the pane's width less its padding).
    pub fn factor(self) -> Option<f32> {
        match self {
            Width::Comfortable => Some(1.0),
            Width::Wide => Some(1.3),
            Width::Full => None,
        }
    }
}

/// The widest "no end" a column is given: the pane's own width ends it long before.
const UNBOUNDED: f32 = 10_000.0;

thread_local! {
    /// The conversation width of the last view built: the thread's rows are built later than the view that made their list.
    static WIDTH_NOW: Cell<Width> = const { Cell::new(Width::Comfortable) };
    /// The text size of the last view built, for the tests.
    static TEXT_NOW: Cell<TextSize> = const { Cell::new(TextSize::Default) };
    /// The colour theme of the last view built: a row built later than its view (`view::theme_now`) and the unread dot read it.
    static FAMILY_NOW: Cell<Family> = const { Cell::new(Family::House) };
    /// Whether the Mac's Increase Contrast was on at the last view (Settings ▸ Appearance says so).
    static CONTRAST_NOW: Cell<bool> = const { Cell::new(false) };
}

/// Called by the view each frame.
pub fn remember(width: Width, text: TextSize, contrast: bool, family: Family) {
    FAMILY_NOW.with(|c| c.set(family));
    WIDTH_NOW.with(|c| c.set(width));
    TEXT_NOW.with(|c| c.set(text));
    CONTRAST_NOW.with(|c| c.set(contrast));
}

/// Whether the Mac's Increase Contrast was on at the last view built.
pub fn increased_contrast_now() -> bool {
    CONTRAST_NOW.with(Cell::get)
}

/// The colour theme of the last view built.
pub fn family_now() -> Family {
    FAMILY_NOW.with(Cell::get)
}

/// The text size of the last view built.
pub fn text_now() -> TextSize {
    TEXT_NOW.with(Cell::get)
}

/// The conversation width of the last view built.
pub fn width_now() -> Width {
    WIDTH_NOW.with(Cell::get)
}

/// A thread's reading column (`view::COLUMN` at Comfortable): code, cards, steps and the composer use its whole width.
pub fn column() -> f32 {
    match width_now().factor() {
        Some(k) => (crate::view::COLUMN * k).round(),
        None => UNBOUNDED,
    }
}

/// The measure of a thread's prose (`view::MEASURE` at Comfortable).
pub fn measure() -> f32 {
    match width_now().factor() {
        Some(k) => (crate::view::MEASURE * k).round(),
        None => UNBOUNDED,
    }
}

/// What the prefs hold: the four choices, the defaults for what is missing or unknown.
pub fn load(prefs: &rune::prefs::Prefs) -> (Mode, TextSize, Width, Family) {
    (
        Mode::from_key(&prefs.get::<String>(MODE_KEY).unwrap_or_default()),
        TextSize::from_key(&prefs.get::<String>(TEXT_KEY).unwrap_or_default()),
        Width::from_key(&prefs.get::<String>(WIDTH_KEY).unwrap_or_default()),
        Family::from_key(&prefs.get::<String>(THEME_KEY).unwrap_or_default()),
    )
}

/// Keeps the four choices in `prefs`.
pub fn store(prefs: &mut rune::prefs::Prefs, mode: Mode, text: TextSize, width: Width, family: Family) -> Result<(), rune::prefs::PrefsError> {
    prefs.set(MODE_KEY, mode.key())?;
    prefs.set(TEXT_KEY, &text.key())?;
    prefs.set(WIDTH_KEY, width.key())?;
    prefs.set(THEME_KEY, family.key())
}

/// Keeps what is chosen now in the app's own prefs, on a thread of its own (the same way the sidebar's grouping is kept).
fn save(mode: Mode, text: TextSize, width: Width, family: Family) {
    let _ = std::thread::Builder::new().name("neko-prefs".into()).spawn(move || {
        let _ = store(&mut rune::prefs::Prefs::open(crate::PREFS_ID), mode, text, width, family);
    });
}

impl App {
    /// Settings ▸ Appearance ▸ Mode: the window takes the look at once (the next poll tells the window, `lib.rs`).
    pub fn set_mode(&mut self, mode: Mode) {
        if self.mode == mode {
            return;
        }
        self.mode = mode;
        self.lab_fx.push(crate::sidebar_lab::LabFx::Scheme(mode.forced()));
        if self.persist {
            save(mode, self.text_size, self.conversation_width, self.theme_family);
        }
    }

    /// Settings ▸ Appearance ▸ Theme: the whole window takes the family's colours in its next frame, the light variant in Light and the
    /// dark one in Dark (Mode decides which).
    pub fn set_theme_family(&mut self, family: Family) {
        if self.theme_family == family {
            return;
        }
        self.theme_family = family;
        if self.persist {
            save(self.mode, self.text_size, self.conversation_width, family);
        }
    }

    pub fn set_text_size(&mut self, size: TextSize) {
        self.text_size = size;
        if self.persist {
            save(self.mode, size, self.conversation_width, self.theme_family);
        }
    }

    pub fn set_conversation_width(&mut self, width: Width) {
        self.conversation_width = width;
        if self.persist {
            save(self.mode, self.text_size, width, self.theme_family);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_choice_reads_back_from_its_key_and_an_unknown_key_is_the_default() {
        for m in Mode::ALL {
            assert_eq!(Mode::from_key(m.key()), m);
        }
        for s in TextSize::ALL {
            assert_eq!(TextSize::from_key(&s.key()), s);
        }
        for w in Width::ALL {
            assert_eq!(Width::from_key(w.key()), w);
        }
        assert_eq!((Mode::from_key("x"), TextSize::from_key("x"), Width::from_key("x")), (Mode::System, TextSize::Default, Width::Comfortable));
        assert_eq!(Family::from_key("x"), Family::House);
    }
}
