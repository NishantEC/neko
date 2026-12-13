//! Option E of the Sidebar lab: a placeholder until it is built (see options.md and the owner's brief).

use rune::El;

use super::Lab;
use crate::state::App;
use crate::ui::base::Theme;

/// The whole sidebar for this option.
pub fn view(s: &App, t: &Theme, lab: &Lab, lights: f32, layer: &mut Vec<El>) -> El {
    super::placeholder::view(s, t, lab, lights, layer, "E")
}
