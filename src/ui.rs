//! Xilem-owned views and a direct, windowless Masonry host.

mod driver;
pub(crate) mod icons;
mod views;

pub use driver::{ContentTargetLayout, PreviewDriver, PreviewScene, retarget_unchanged_panel};
#[cfg(feature = "experimental-panel-pull")]
pub(crate) use driver::{number_popout_targets, retarget_unchanged_bar};
pub use views::{UiState, calendar_view, panel_view};
pub(crate) use views::{popout_fits, popout_size, popout_targets};

/// Bundled font bytes, explicitly registered without system font discovery.
pub const MONO_REGULAR: &[u8] = include_bytes!("../assets/fonts/DejaVuSansMono.ttf");
/// Bold companion with the same provenance as the regular face.
pub const MONO_BOLD: &[u8] = include_bytes!("../assets/fonts/DejaVuSansMono-Bold.ttf");
/// Lom's own icons, at private code points that no text font uses.
pub const ICONS: &[u8] = include_bytes!("../assets/fonts/LomIcons.ttf");
