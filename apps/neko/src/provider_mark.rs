//! The providers' marks (docs/knowledge/design.md, "Provider marks"): Claude's, OpenAI's for Codex and Gemini's, drawn wherever
//! Neko names the agent that does the work, as T3 Code does: the Provider and Model chips, a thread row's right edge, a kitten's
//! row and its line in the pane's Kittens, Settings ▸ Agent CLIs and ▸ Accounts, and the "Continued on Codex" line.
//!
//! The marks are `.svg` files in `apps/neko/assets/providers/` (where they come from and their licences: the README there and
//! NOTICE), each on a square view box, read in at build time. They are their makers' trademarks, used only to name the provider.
//! Claude's and Gemini's draw in their own colours; OpenAI's is drawn in the ink it is given (`currentColor`), as T3 draws it
//! black in light and white in dark.

use rune::{Color, El, Icon};

use crate::state::App;
use crate::ui::base::{Theme, glyph};

/// Claude's mark, in Claude's orange.
pub static CLAUDE: Icon = Icon { name: "provider-claude", view: 257.0, body: include_str!("../assets/providers/claude.svg") };
/// OpenAI's mark, for Codex, in the ink it is drawn with.
pub static OPENAI: Icon = Icon { name: "provider-openai", view: 411.0, body: include_str!("../assets/providers/openai.svg") };
/// Gemini's four-pointed spark, in Gemini's colours.
pub static GEMINI: Icon = Icon { name: "provider-gemini", view: 24.0, body: include_str!("../assets/providers/gemini.svg") };

/// The mark of a runtime id (`claude`, `codex`, `gemini`); Claude's for any other (Neko's own runs never show one).
pub fn icon(runtime: &str) -> &'static Icon {
    match runtime {
        neko_protocol::accounts::CODEX => &OPENAI,
        neko_protocol::accounts::GEMINI => &GEMINI,
        _ => &CLAUDE,
    }
}

/// Whether Neko has a mark for a runtime id: Claude, Codex and Gemini.
pub fn known(runtime: &str) -> bool {
    matches!(runtime, neko_protocol::accounts::CLAUDE | neko_protocol::accounts::CODEX | neko_protocol::accounts::GEMINI)
}

/// A runtime's mark at `size` points, hidden from VoiceOver (the words beside it name the provider). `ink` colours the marks that
/// take it (OpenAI's); the others keep their own colours.
pub fn mark_in(runtime: &str, size: f32, ink: Color) -> El {
    glyph(icon(runtime), size, ink)
}

/// A runtime's mark at `size` points in the first ink.
pub fn mark(t: &Theme, runtime: &str, size: f32) -> El {
    mark_in(runtime, size, t.ink())
}

/// A runtime's mark with a small dot at its lower right for a live state (T3 Code's lineage: the mark, and a blue dot while the
/// subagent works). `dot` is the state's colour; `under` is the surface, drawn as a thin ring round the dot so it stands off the mark.
pub fn with_dot(t: &Theme, key: &str, runtime: &str, size: f32, dot: Option<Color>, under: Color) -> El {
    let mut m = rune::el().key(key.to_owned()).size(size, size).a11y_hidden().child(mark(t, runtime, size));
    if let Some(c) = dot {
        let d = (size * 0.4).round();
        let ring = 1.5;
        m = m.child(rune::el().key(format!("{key}-dot")).absolute(size - d - ring + 1.0, size - d - ring + 1.0).size(d + ring * 2.0, d + ring * 2.0).radius(d / 2.0 + ring).fill(under).center().child(rune::el().size(d, d).radius(d / 2.0).fill(c)));
    }
    m
}

/// A runtime's name in words ("Claude", "Codex", "Gemini"), for the sidebar's drawing, which never names the protocol itself
/// (`tests/sidebar_lab.rs`, "the lab's code has no way to the daemon").
pub fn words(runtime: &str) -> &'static str {
    neko_protocol::accounts::runtime_words(runtime)
}

/// The runtime named by the words after "Continued on " ("Codex", "Gemini", "Claude"), the words `runtime_words` gives.
pub fn runtime_named(words: &str) -> Option<&'static str> {
    [neko_protocol::accounts::CLAUDE, neko_protocol::accounts::CODEX, neko_protocol::accounts::GEMINI].into_iter().find(|r| neko_protocol::accounts::runtime_words(r) == words.trim())
}

impl App {
    /// The provider a thread (or a kitten) works on, for its mark: the runtime of its newest run when the window has its runs (Neko's
    /// own commits aside), else the runtime of the account it is on, else the one Settings gives new threads.
    pub fn provider_of(&self, task: &neko_protocol::Task) -> String {
        if let Some(r) = self.books.get(&task.id).and_then(|b| b.runs.iter().rev().find(|r| r.runtime != "neko")) {
            return r.runtime.clone();
        }
        if let Some(a) = &task.choices.account {
            return self.account_runtime(a);
        }
        self.runtimes.as_ref().map_or_else(|| neko_protocol::accounts::CLAUDE.to_owned(), |(_, s)| s.runtime.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_runtime_has_its_own_mark_read_from_an_svg_file() {
        assert!(std::ptr::eq(icon("claude"), &CLAUDE));
        assert!(std::ptr::eq(icon("codex"), &OPENAI));
        assert!(std::ptr::eq(icon("gemini"), &GEMINI));
        for i in [&CLAUDE, &OPENAI, &GEMINI] {
            assert!(i.body.starts_with("<svg xmlns=\"http://www.w3.org/2000/svg\"") || i.body.starts_with("<svg viewBox="), "{} is a whole SVG file", i.name);
            assert!(i.body.contains(&format!("viewBox=\"0 0 {v} {v}\"", v = i.view)), "{} is drawn on its square view box", i.name);
        }
        // OpenAI's mark takes the ink (black in light, white in dark); Claude's and Gemini's keep their own colours.
        assert!(OPENAI.body.contains("currentColor"));
        assert!(CLAUDE.body.contains("#d97757") && !CLAUDE.body.contains("currentColor"));
        assert!(GEMINI.body.contains("#3186FF"));
    }

    #[test]
    fn the_continued_on_line_names_a_runtime_by_its_words() {
        assert_eq!(runtime_named("Codex"), Some("codex"));
        assert_eq!(runtime_named("Gemini"), Some("gemini"));
        assert_eq!(runtime_named("Claude"), Some("claude"));
        assert_eq!(runtime_named("Somewhere"), None);
    }
}
