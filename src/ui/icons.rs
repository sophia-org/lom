//! Code points of the bundled icon font, drawn by `tools/build_icon_font.py`.
//! An icon is text, so colour, size, layout and redraw tracking need no other path.

/// Processor use.
pub(crate) const CPU: char = '\u{e000}';
/// Memory use.
pub(crate) const MEMORY: char = '\u{e001}';
/// Swap use.
pub(crate) const SWAP: char = '\u{e002}';
/// Battery charge, from empty to full in quarters.
pub(crate) const BATTERY: [char; 5] = ['\u{e003}', '\u{e004}', '\u{e005}', '\u{e006}', '\u{e007}'];
/// The battery is charging.
pub(crate) const CHARGING: char = '\u{e008}';
/// External power, without charging.
pub(crate) const PLUGGED: char = '\u{e009}';
/// Sound is muted.
pub(crate) const MUTED: char = '\u{e00a}';
/// Sound below half.
pub(crate) const QUIET: char = '\u{e00b}';
/// Sound at half or above.
pub(crate) const LOUD: char = '\u{e00c}';
/// The control center.
pub(crate) const CONTROLS: char = '\u{e00d}';
/// Connected by wire.
pub(crate) const WIRED: char = '\u{e00e}';
/// Connected by Wi-Fi.
pub(crate) const WIFI: char = '\u{e00f}';
/// Connected in a way the host could not name.
pub(crate) const CONNECTED: char = '\u{e010}';
/// Not connected.
pub(crate) const DISCONNECTED: char = '\u{e011}';
