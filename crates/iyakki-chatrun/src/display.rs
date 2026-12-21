//! Which part of the framebuffer the monitor really shows.
//!
//! On DRM fbdev emulation the buffer can stay at the firmware's size (a MacBookPro14,1: 2880x1800 from EFI) while the display
//! engine scans out the panel's native mode (2560x1600) from the top-left corner of it. `FBIOGET_VSCREENINFO` may still say
//! 2880x1800, so a shell laid out for the buffer has its right and bottom parts (Back, the clock) off screen. The active
//! mode is therefore read from `/sys/class/drm`, and the shell lays itself out for that visible rectangle only.

use std::path::Path;

pub use iyakki_core_local::dispdev::handover;
pub use iyakki_core_local::dispdev::kms;
pub use iyakki_core_local::dispdev::outputs;

static DRIVEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The shell opened its screen at this size (width, height): what Settings shows as "Screen in use".
pub fn set_driven(w: u32, h: u32) {
    DRIVEN.store((u64::from(w) << 32) | u64::from(h), std::sync::atomic::Ordering::Relaxed);
}

/// The size of the screen the shell is drawing on, once it has opened one.
pub fn driven() -> Option<(u32, u32)> {
    let v = DRIVEN.load(std::sync::atomic::Ordering::Relaxed);
    (v != 0).then_some(((v >> 32) as u32, v as u32))
}

thread_local! {
    static DRM_DIR: std::cell::RefCell<Option<std::path::PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// Where the kernel's connectors are: `/sys/class/drm`, or a fake folder a test of this thread named.
pub fn drm_dir() -> std::path::PathBuf {
    DRM_DIR.with(|d| d.borrow().clone()).unwrap_or_else(|| iyakki_core_local::LocalScreenFacts::system().drm_dir().to_path_buf())
}

#[cfg(any(test, feature = "testing"))]
pub fn set_drm_dir_for_tests(p: Option<std::path::PathBuf>) {
    DRM_DIR.with(|d| *d.borrow_mut() = p);
}

/// How each connected display looks to the kernel and whether its list of sizes matches what it can do, as text. `sys_drm` is
/// `/sys/class/drm` (a fake folder in tests). The app asks here instead of reading the kernel itself.
pub fn status_text(sys_drm: &Path) -> String {
    iyakki_core_api::device_types::devctl::drmmodes::status_text(sys_drm)
}

/// "Look again": ask the kernel to read the connected displays again, in the background, and paint everything again when a display's
/// list of modes became right (the framebuffer and the KMS paths both notice the new modes by themselves). Returns how the displays
/// look now, in one line. `sys_drm` is `/sys/class/drm` (a fake folder in tests).
pub fn look_again(sys_drm: &Path) -> String {
    iyakki_core_api::device_types::devctl::drmmodes::set_logger(|l| log::info!("{l}"));
    iyakki_core_api::device_types::devctl::drmmodes::look_again(sys_drm, crate::splash::request_repaint)
}

/// One display connector as sysfs describes it (the core's type, `iyakki_core_api::screenfacts`).
pub use iyakki_core_api::screenfacts::Connector;

/// The size to lay the shell out for, and why: moved to the core (F-SDK-1381, `iyakki_core_local::screenview`); the name stays here.
pub use iyakki_core_local::screenview::Visible;

/// Parse "2560x1600", "2560x1600p-60" or "U:2880x1800p-0" (the first `WxH` found).
pub use iyakki_core_api::screenfacts::parse_mode;

/// Read every `<drm>/card*-*` connector directory (the core's reader). Unreadable things are simply left out; never fails.
pub fn read_connectors(drm: &Path) -> Vec<Connector> {
    iyakki_core_local::screenfacts::read_connectors(drm)
}

/// The visible size from the connectors, and the framebuffer helper (moved to the core, F-SDK-1381; the names stay here).
pub use iyakki_core_local::screenview::{visible_size, visible_with};

/// [`visible_size`] with the real sysfs.
pub fn visible_now(buffer: (u32, u32), fb_var: (u32, u32)) -> Visible {
    visible_with(&iyakki_core_local::LocalScreenFacts::system(), buffer, fb_var)
}

/// What identifies the displays right now (connected connectors and their preferred mode), to notice a hot-plug or a mode change.
pub fn signature(drm: &Path) -> String {
    iyakki_core_api::screenfacts::signature_of(&read_connectors(drm))
}

pub use iyakki_core_local::screenview::clear_outside;

#[cfg(test)]
#[path = "display_tests.rs"]
mod tests;
