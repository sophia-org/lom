//! KDL-configured panel components, deterministic updates and a windowless preview.

pub mod cli;
pub mod config;
#[cfg(feature = "experimental-panel-pull")]
mod hover_trial;
pub mod model;
pub mod modules;
#[cfg(feature = "experimental-panel-transfer")]
mod panel_evidence;
#[cfg(all(target_os = "linux", feature = "experimental-panel-sheet"))]
pub mod panel_sheet;
#[cfg(any(
    feature = "experimental-panel-transfer",
    all(target_os = "linux", feature = "experimental-panel-sheet")
))]
mod panel_stream;
pub mod protocol;
pub mod render;
pub mod runtime;
pub mod service;
pub mod ui;
pub mod update;
mod wake;
