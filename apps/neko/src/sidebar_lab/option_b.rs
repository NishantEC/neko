//! Option B of the Sidebar lab (see the brief in `mod.rs` and the private options.md). A placeholder until it is built: the lab's
//! plain sidebar ([`super::placeholder`]).

use rune::El;

use super::Lab;
use crate::state::App;
use crate::ui::base::Theme;

/// The whole sidebar for option B: the floating card (and anything beside it), fed by `lab`'s data.
pub fn view(s: &App, t: &Theme, lab: &Lab, lights: f32, layer: &mut Vec<El>) -> El {
    super::placeholder::view(s, t, lab, lights, layer, "B")
}
