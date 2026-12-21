//! Handing the display from one UI program to the next without a mode change (F-SPLIT-60, KI-50700).
//!
//! A restart of the UI program used to run the BOOT display sequence again: the old program switched every CRTC off and dropped the card, the kernel put its
//! own framebuffer back, the new program drew the boot screen on `/dev/fb0` (with a pan), then opened the card and set the mode again. Four display changes
//! for one restart, and on an AMD laptop one of them froze the machine. The quiet way:
//!
//! - the UI program writes a small report ([`Report`]) when it opens the card and when its first frame is on the screen, and a marker ([`UP_FILE`]) that the
//!   display is up for this boot;
//! - the supervisor in the core keeps a duplicate of the program's card handle (the same open file: the mastership and the framebuffers live on it), so the
//!   last picture stays on the screen when the program ends or crashes;
//! - the next program is started with `--quiet-start` (and the kept handle, `--drm-fd`): no boot screen, no `/dev/fb0`, no pan, no console mode call, and it
//!   takes over the CRTCs as they are (same mode: no mode set, the first frame is a page flip), then removes the old program's buffers.
//!
//! This module is the part both sides share: the report file and the start mode of the program. No device is touched here.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

/// The UI program's report for the supervisor (memory: gone with a restart of the device).
pub const STATUS_FILE: &str = "/run/iyakki/ui/display";
/// Exists once a UI program has put its first frame on the screen in this boot: every later start of the program is a quiet one.
pub const UP_FILE: &str = "/run/iyakki/ui/display-up";

/// What the running UI program says about its display.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Report {
    pub pid: u32,
    /// Counts the times this program opened a card (a new open is a new handle to keep).
    pub generation: u32,
    /// The program's descriptor of the card it drives, `None` when it draws on the framebuffer device.
    pub drm_fd: Option<i32>,
    pub card: String,
    /// The program's first frame is on the screen.
    pub first_frame: bool,
}

impl Report {
    pub fn to_text(&self) -> String {
        format!("pid={}\ngeneration={}\ndrm_fd={}\ncard={}\nfirst_frame={}\n", self.pid, self.generation, self.drm_fd.map_or("none".to_string(), |f| f.to_string()), self.card, if self.first_frame { 1 } else { 0 })
    }

    /// `None` for a damaged or half-written text: a report is all or nothing.
    pub fn parse(text: &str) -> Option<Report> {
        let mut r = Report::default();
        let mut seen = 0;
        for line in text.lines() {
            let (k, v) = line.split_once('=')?;
            match k {
                "pid" => r.pid = v.parse().ok()?,
                "generation" => r.generation = v.parse().ok()?,
                "drm_fd" => r.drm_fd = if v == "none" { None } else { Some(v.parse().ok()?) },
                "card" => r.card = v.to_string(),
                "first_frame" => r.first_frame = v == "1",
                _ => continue,
            }
            seen += 1;
        }
        (seen == 5 && r.pid != 0).then_some(r)
    }
}

/// Write the report whole (a temporary file, then a rename): the supervisor never reads half of one.
pub fn write(path: &Path, r: &Report) -> std::io::Result<()> {
    let tmp = PathBuf::from(format!("{}.tmp", path.display()));
    std::fs::write(&tmp, r.to_text())?;
    std::fs::rename(&tmp, path)
}

pub fn read(path: &Path) -> Option<Report> {
    Report::parse(&std::fs::read_to_string(path).ok()?)
}

// ------------------------------------------------------------------------------------------------ the program's side

static QUIET: AtomicBool = AtomicBool::new(false);
static QUIET_PAN: AtomicBool = AtomicBool::new(false);
static ADOPT: Mutex<Option<(i32, String)>> = Mutex::new(None);
static MINE: Mutex<Option<Report>> = Mutex::new(None);

/// The program was started while the display is already up (`--quiet-start`): no boot screen, no pan, no console mode call, no mode set.
pub fn set_quiet(on: bool) {
    QUIET.store(on, Ordering::SeqCst);
    QUIET_PAN.store(on, Ordering::SeqCst);
}

pub fn quiet() -> bool {
    QUIET.load(Ordering::SeqCst)
}

/// True once per quiet start: the first whole frame on the framebuffer device skips its pan (the screen already shows that framebuffer). A later
/// whole frame (a screen that really changed) pans as always.
pub fn take_quiet_pan() -> bool {
    QUIET_PAN.swap(false, Ordering::SeqCst)
}

/// The card handle the supervisor kept and handed to this program (`--drm-fd N --drm-card PATH`).
pub fn set_adopt(fd: i32, card: &str) {
    *ADOPT.lock().unwrap_or_else(PoisonError::into_inner) = Some((fd, card.to_string()));
}

/// Taken once, by the display loop that opens the card.
pub fn take_adopt() -> Option<(i32, String)> {
    ADOPT.lock().unwrap_or_else(PoisonError::into_inner).take()
}

/// The report after this program opened a card (`fd`) or the framebuffer device (`None`): a new generation, the first frame kept once shown.
pub fn opened(before: Option<&Report>, pid: u32, fd: Option<i32>, card: &str) -> Report {
    Report { pid, generation: before.map_or(0, |b| b.generation) + 1, drm_fd: fd, card: card.to_string(), first_frame: before.is_some_and(|b| b.first_frame) }
}

fn publish(dir_of: &Path, r: &Report) {
    // only on a machine whose core made the folder (never in a test or a window on a development computer)
    if dir_of.parent().is_some_and(Path::is_dir) {
        let _ = write(dir_of, r);
    }
}

/// The display loop says: the card is open on `fd` (or the framebuffer device is used). Written for the supervisor.
pub fn note_open(fd: Option<i32>, card: &str) {
    let mut m = MINE.lock().unwrap_or_else(PoisonError::into_inner);
    let r = opened(m.as_ref(), std::process::id(), fd, card);
    publish(Path::new(STATUS_FILE), &r);
    *m = Some(r);
}

/// The display loop says: this program's first frame is on the screen. Also leaves the marker that makes every later start a quiet one.
pub fn note_first_frame() {
    let mut m = MINE.lock().unwrap_or_else(PoisonError::into_inner);
    let mut r = m.clone().unwrap_or_else(|| opened(None, std::process::id(), None, ""));
    if r.first_frame {
        return;
    }
    r.first_frame = true;
    publish(Path::new(STATUS_FILE), &r);
    let up = Path::new(UP_FILE);
    if up.parent().is_some_and(Path::is_dir) {
        let _ = std::fs::write(up, b"1\n");
    }
    *m = Some(r);
}

#[cfg(test)]
#[path = "handover_tests.rs"]
mod tests;
