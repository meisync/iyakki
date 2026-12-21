//! The colours that are data of the look, in one place beside the themes (F-SDK-810): the accent each app ships as its identity in the launcher and
//! the dock, and the grounds the SDK judges text against on a wallpaper. An app never writes a colour of its own: it names one of these (or, better,
//! reads `cx.colors()`), and `UiCx::accent` moves it for contrast or replaces it where the skin owns the accent (the Material family). A new app
//! accent is a line here, not a literal in the app (the `hardcoded_colours` ratchet counts the apps, not this file).

use crate::geom::Color;

/// Radio: a lime. It was the cyan of the old tile, which is also the AI IDE's accent; with the old tile gone the two headers looked alike
/// (`design_tests::each_apps_header_carries_its_own_accent`), so the SDK Radio wears its own.
pub const RADIO: Color = [190, 235, 80, 255];
/// Chat: a soft blue.
pub const CHAT: Color = [79, 140, 255, 255];
/// Files: a soft violet (its header carries an accent no other app's does: `design_tests::each_apps_header_carries_its_own_accent`).
pub const FILES: Color = [190, 150, 240, 255];
/// STEREO: its own accent, so its header line does not look like CAMERAS or RADIO (`design_tests::each_apps_header_carries_its_own_accent`).
pub const STEREO: Color = [235, 130, 190, 255];
/// Calendar: a pale sky blue.
pub const CALENDAR: Color = [110, 190, 255, 255];
/// Run log: amber.
pub const RUNLOG: Color = [255, 196, 94, 255];
/// Firewall: a rose red.
pub const FIREWALL: Color = [222, 64, 100, 255];
/// Runs: a deep blue.
pub const RUNS: Color = [40, 110, 220, 255];
/// Flows: a violet.
pub const FLOWS: Color = [138, 128, 255, 255];
/// Linux window: a soft green.
pub const LINUXWIN: Color = [120, 200, 150, 255];
/// Machines: a warm coral (its header looked like Settings' blue before: `design_tests::each_apps_header_carries_its_own_accent`).
pub const MACHINES: Color = [240, 130, 100, 255];

/// What text drawn straight on a light wallpaper is judged against (a representative colour of the light wallpapers).
pub const PAPER_LIGHT: Color = [235, 240, 248, 255];
/// The same for the dark wallpapers.
pub const PAPER_DARK: Color = [24, 22, 48, 255];
/// The two plain inks the SDK falls back to when the theme's own text does not read on a wallpaper.
pub const BLACK: Color = [0, 0, 0, 255];
pub const WHITE: Color = [255, 255, 255, 255];
