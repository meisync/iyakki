//! The core's own early-boot indicator and the hand-over to the UI program (F-SDK-1480, F-SDK-1362).
//!
//! An image whose core does not link the shell cannot run the animated boot screen (it needs the input layer, 8,000 lines of the shell). Instead:
//!
//! * the core keeps a small status file ([`STATUS_FILE`]: phase, percent, stage), writes a log line per stage, and (unless `iyakki.earlyfb=off`) puts a
//!   still picture on the screen the kernel started with: the boot menu's background and a progress bar, written with [`paint`] through a plain
//!   mapping of the framebuffer ([`open`]) that is never closed (the last close of a firmware screen is what hung a kernel, see `backend::keep_open`);
//! * the supervised program `iyakki-ui` shows the animated boot screen (the same drawing, [`crate::draw`]) from the moment it starts until the core says
//!   ready and its own environment is built ([`handover`]), then lets go of the display and draws the sign-in screen.
//!
//! The pure parts (the status text, the pixel packing, the picture, the hand-over rule) are tested here; the screen and the files are thin.

use std::path::Path;
use std::time::Duration;

/// Where the core tells the program how far boot has come (a file in memory, rewritten whole).
pub const STATUS_FILE: &str = "/run/iyakki/boot-status";

/// How long the program keeps the boot screen up while waiting for the core before it gives the screen to the shell anyway.
pub const HANDOVER_LIMIT: Duration = Duration::from_secs(40);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// The core is still starting the machine.
    Booting,
    /// The core has finished its boot work and serves the UI socket.
    Ready,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BootStatus {
    pub phase: Phase,
    pub percent: u32,
    pub stage: String,
}

impl BootStatus {
    /// The file text: three `key=value` lines (a line break in the stage is a space).
    pub fn render(&self) -> String {
        let phase = if self.phase == Phase::Ready { "ready" } else { "booting" };
        format!("phase={phase}\npercent={}\nstage={}\n", self.percent.min(100), self.stage.replace(['\n', '\r'], " "))
    }

    /// Read the file text back. A text without a known phase is not a status (never trusted half).
    pub fn parse(text: &str) -> Option<BootStatus> {
        let (mut phase, mut percent, mut stage) = (None, 0u32, String::new());
        for l in text.lines() {
            match l.split_once('=') {
                Some(("phase", "booting")) => phase = Some(Phase::Booting),
                Some(("phase", "ready")) => phase = Some(Phase::Ready),
                Some(("percent", v)) => percent = v.trim().parse::<u32>().ok()?.min(100),
                Some(("stage", v)) => stage = v.to_string(),
                _ => {}
            }
        }
        Some(BootStatus { phase: phase?, percent, stage })
    }
}

/// Write the status (a temporary file next to it, then a rename: a reader never sees half of it).
pub fn write_status(path: &Path, s: &BootStatus) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, s.render())?;
    std::fs::rename(&tmp, path)
}

/// The status in `path`; `None` when there is none or it is damaged.
pub fn read_status(path: &Path) -> Option<BootStatus> {
    BootStatus::parse(&std::fs::read_to_string(path).ok()?)
}

/// What the program does with the boot screen it is showing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handover {
    /// Keep showing it.
    Keep,
    /// The core is ready and the program has its environment: let go of the display.
    Finish,
    /// The core did not say ready within [`HANDOVER_LIMIT`]: let go anyway and say so (never a screen that waits forever).
    GiveUp,
}

/// The rule of "the program shows the boot screen until the core says ready": it ends when the program has its environment AND the core is ready; a
/// core that wrote no status file (an older one) is not waited for once the environment is there; a core that stays "booting" is waited for
/// [`HANDOVER_LIMIT`] and then no longer.
pub fn handover(status: Option<&BootStatus>, env_ready: bool, waited: Duration) -> Handover {
    if !env_ready {
        return if waited >= HANDOVER_LIMIT { Handover::GiveUp } else { Handover::Keep };
    }
    match status {
        None => Handover::Finish,
        Some(s) if s.phase == Phase::Ready => Handover::Finish,
        Some(_) if waited >= HANDOVER_LIMIT => Handover::GiveUp,
        Some(_) => Handover::Keep,
    }
}

/// Feed the program's boot screen from the status file once: the percent and the stage the core reported (a missing file changes nothing).
pub fn follow_status(path: &Path) -> Option<BootStatus> {
    let s = read_status(path)?;
    crate::progress(s.percent, &s.stage);
    Some(s)
}

// ---------------------------------------------------------------- the still picture

/// How a framebuffer stores a pixel (from the kernel's two read-only queries).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FbFormat {
    pub width: u32,
    pub height: u32,
    /// Bytes per row.
    pub stride: usize,
    pub bpp: u32,
    /// (offset, length) in bits of each colour.
    pub red: (u32, u32),
    pub green: (u32, u32),
    pub blue: (u32, u32),
}

impl FbFormat {
    /// The memory the picture needs.
    pub fn len(&self) -> usize {
        self.stride * self.height as usize
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// 32 and 16 bits per pixel are drawn; anything else is refused with the reason (never a guess that scrambles the screen).
    pub fn check(&self) -> Result<(), String> {
        if self.width == 0 || self.height == 0 {
            return Err("the screen has no size".into());
        }
        if self.bpp != 32 && self.bpp != 16 {
            return Err(format!("{} bits per pixel is not drawn by the early indicator", self.bpp));
        }
        if self.stride < self.width as usize * (self.bpp as usize / 8) {
            return Err("a row is shorter than the picture".into());
        }
        for (name, c) in [("red", self.red), ("green", self.green), ("blue", self.blue)] {
            if c.1 == 0 || c.1 > 8 || c.0 + c.1 > self.bpp {
                return Err(format!("the {name} field ({} bits at {}) does not fit {} bits per pixel", c.1, c.0, self.bpp));
            }
        }
        Ok(())
    }

    /// One pixel of this format.
    pub fn pack(&self, rgb: [u8; 3]) -> u32 {
        let field = |v: u8, (off, len): (u32, u32)| (u32::from(v) >> (8 - len)) << off;
        field(rgb[0], self.red) | field(rgb[1], self.green) | field(rgb[2], self.blue)
    }

    fn put(&self, mem: &mut [u8], x: u32, y: u32, px: u32) {
        let bytes = (self.bpp / 8) as usize;
        let at = y as usize * self.stride + x as usize * bytes;
        if let Some(dst) = mem.get_mut(at..at + bytes) {
            dst.copy_from_slice(&px.to_le_bytes()[..bytes]);
        }
    }
}

/// The whole still picture: the boot menu's background (the same file GRUB shows), nothing else.
pub fn paint_background(mem: &mut [u8], f: &FbFormat) -> Result<(), String> {
    f.check()?;
    let pm = crate::grub_background(f.width, f.height);
    for y in 0..f.height {
        for x in 0..f.width {
            if let Some(p) = pm.pixel(x, y) {
                // the picture has no transparency (the colour fill underneath is opaque)
                let c = p.demultiply();
                f.put(mem, x, y, f.pack([c.red(), c.green(), c.blue()]));
            }
        }
    }
    Ok(())
}

/// The progress bar at `percent`: the filled part in the text colour, the rest in the dim one (the same rectangle the animated screen uses).
pub fn paint_bar(mem: &mut [u8], f: &FbFormat, percent: u32) -> Result<(), String> {
    f.check()?;
    let (x, y, w, h) = crate::progress_bar_rect(f.width, f.height);
    let (x0, y0, x1, y1) = (x.max(0.0) as u32, y.max(0.0) as u32, ((x + w).max(0.0) as u32).min(f.width), ((y + h).max(0.0) as u32).min(f.height));
    let split = x0 + ((x1.saturating_sub(x0)) as u64 * u64::from(percent.min(100)) / 100) as u32;
    let (on, off) = (f.pack([iyakki_uikit::ui::TEXT[0], iyakki_uikit::ui::TEXT[1], iyakki_uikit::ui::TEXT[2]]), f.pack([iyakki_uikit::ui::DIM[0] / 3, iyakki_uikit::ui::DIM[1] / 3, iyakki_uikit::ui::DIM[2] / 3]));
    for yy in y0..y1 {
        for xx in x0..x1 {
            f.put(mem, xx, yy, if xx < split { on } else { off });
        }
    }
    Ok(())
}

/// Whether the early picture is wanted: `iyakki.earlyfb=off` (or the older `iyakki.bootscreen=off`) leaves the screen alone.
pub fn wanted(cmdline: &str) -> bool {
    let word = |k: &str| cmdline.split_whitespace().filter_map(|w| w.strip_prefix(k)).last();
    word("iyakki.earlyfb=") != Some("off") && word("iyakki.bootscreen=") != Some("off")
}

// ---------------------------------------------------------------- the indicator the core runs

/// What the core's early-boot thread did, for the log and for the tests.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndicatorReport {
    /// Status files written (one per change of percent or stage).
    pub status_writes: u32,
    /// Whether a screen was found and painted.
    pub painted: bool,
    /// Why the screen was not painted (or `None`).
    pub screen_note: Option<String>,
}

/// The core's early-boot indicator, run on a thread of its own until `stop()` is true: the status file follows [`crate::progress`] (every change is one
/// write, never a busy loop), a log line is written per stage, and (with `with_screen`) the still picture goes on the screen the kernel started with.
/// A screen that cannot be used is said once and the status goes on: never silent, never a reason to stop booting.
pub fn run_indicator(status_path: &Path, dev: &Path, sys: &Path, with_screen: bool, stop: &dyn Fn() -> bool) -> IndicatorReport {
    let mut report = IndicatorReport { status_writes: 0, painted: false, screen_note: None };
    let mut last = None::<(u32, String)>;
    #[cfg(target_os = "linux")]
    let (mut told, started) = (0u64, std::time::Instant::now());
    #[cfg(target_os = "linux")]
    let mut screen: Option<Screen> = None;
    #[cfg(target_os = "linux")]
    let mut give_up_screen = !with_screen;
    #[cfg(not(target_os = "linux"))]
    let _ = (dev, sys, with_screen);
    loop {
        let now = crate::current();
        if last.as_ref() != Some(&now) {
            let status = BootStatus { phase: Phase::Booting, percent: now.0, stage: now.1.clone() };
            match write_status(status_path, &status) {
                Ok(()) => report.status_writes += 1,
                Err(e) => {
                    if report.status_writes == 0 && report.screen_note.is_none() {
                        crate::note(&format!("the boot status file {} could not be written: {e}", status_path.display()));
                    }
                }
            }
            crate::note(&format!("boot {}%: {}", now.0, now.1));
            #[cfg(target_os = "linux")]
            if let Some(sc) = screen.as_mut() {
                let f = sc.format;
                if let Err(e) = paint_bar(sc.memory(), &f, now.0) {
                    crate::note(&format!("the progress bar could not be drawn: {e}"));
                }
            }
            last = Some(now);
        }
        if stop() {
            break;
        }
        #[cfg(target_os = "linux")]
        if screen.is_none() && !give_up_screen {
            if let Some(path) = crate::find_framebuffer(dev) {
                match Screen::open(&path) {
                    Ok(mut sc) => {
                        let f = sc.format;
                        let drawn = paint_background(sc.memory(), &f).and_then(|()| paint_bar(sc.memory(), &f, last.as_ref().map_or(0, |l| l.0)));
                        match drawn {
                            Ok(()) => {
                                crate::note(&format!("early picture on {} ({}x{}, {} bpp), {} ms after the request", path.display(), f.width, f.height, f.bpp, started.elapsed().as_millis()));
                                report.painted = true;
                                screen = Some(sc);
                            }
                            Err(e) => {
                                report.screen_note = Some(e.clone());
                                crate::note(&format!("no early picture: {e}"));
                                give_up_screen = true;
                            }
                        }
                    }
                    Err(e) => {
                        report.screen_note = Some(e.clone());
                        crate::note(&format!("no early picture: {e}"));
                        give_up_screen = true;
                    }
                }
            } else {
                let made = crate::make_missing_nodes(&sys.join("class/graphics"), dev);
                if !made.is_empty() {
                    crate::note(&format!("the kernel has {} but /dev had no node; made it", made.join(", ")));
                    continue;
                }
                let s = started.elapsed().as_secs();
                if s >= 1 && s > told && (s == 1 || s % 5 == 0) {
                    told = s;
                    crate::note(&format!("still no framebuffer after {s} s. {}", crate::graphics_summary(sys)));
                }
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    #[cfg(target_os = "linux")]
    if let Some(sc) = screen {
        // never unmapped and never closed (see the module text): the program that follows opens the screen itself
        std::mem::forget(sc);
    }
    report
}

// ---------------------------------------------------------------- the screen

/// The mapped screen. Never closed or unmapped: it is leaked on purpose when dropped (see the module text).
#[cfg(target_os = "linux")]
pub struct Screen {
    pub format: FbFormat,
    mem: *mut u8,
    len: usize,
    _file: std::mem::ManuallyDrop<std::fs::File>,
}

// SAFETY: the mapping is only touched through `&mut Screen`, from one thread at a time.
#[cfg(target_os = "linux")]
unsafe impl Send for Screen {}

#[cfg(target_os = "linux")]
impl Screen {
    /// Map `/dev/fbN`: two read-only queries and a shared writable mapping, nothing else (no mode is set, no console is switched).
    pub fn open(path: &Path) -> Result<Screen, String> {
        use std::os::fd::AsRawFd;
        #[repr(C)]
        #[derive(Default)]
        struct Bitfield {
            offset: u32,
            length: u32,
            msb_right: u32,
        }
        #[repr(C)]
        #[derive(Default)]
        struct Var {
            xres: u32,
            yres: u32,
            xres_virtual: u32,
            yres_virtual: u32,
            xoffset: u32,
            yoffset: u32,
            bits_per_pixel: u32,
            grayscale: u32,
            red: Bitfield,
            green: Bitfield,
            blue: Bitfield,
            transp: Bitfield,
            rest: [u32; 20],
        }
        #[repr(C)]
        #[derive(Default)]
        struct Fix {
            id: [u8; 16],
            smem_start: libc::c_ulong,
            smem_len: u32,
            typ: u32,
            type_aux: u32,
            visual: u32,
            pans: [u16; 3],
            line_length: u32,
            rest: [u32; 12],
        }
        let file = std::fs::OpenOptions::new().read(true).write(true).open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let (mut var, mut fix) = (Var::default(), Fix::default());
        // SAFETY: the two read-only ioctls fill structs that are at least as large as the kernel's (160 and 80 bytes) and start with its fields.
        unsafe {
            if libc::ioctl(file.as_raw_fd(), 0x4600 as _, &mut var as *mut Var) < 0 || libc::ioctl(file.as_raw_fd(), 0x4602 as _, &mut fix as *mut Fix) < 0 {
                return Err(format!("{}: not a framebuffer ({})", path.display(), std::io::Error::last_os_error()));
            }
        }
        let format = FbFormat { width: var.xres, height: var.yres, stride: fix.line_length as usize, bpp: var.bits_per_pixel, red: (var.red.offset, var.red.length), green: (var.green.offset, var.green.length), blue: (var.blue.offset, var.blue.length) };
        format.check().map_err(|e| format!("{}: {e}", path.display()))?;
        let len = (fix.smem_len as usize).max(format.len());
        // SAFETY: a shared writable mapping of the device for the length it reports.
        let map = unsafe { libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, file.as_raw_fd(), 0) };
        if map == libc::MAP_FAILED {
            return Err(format!("{}: mmap failed ({})", path.display(), std::io::Error::last_os_error()));
        }
        Ok(Screen { format, mem: map.cast(), len, _file: std::mem::ManuallyDrop::new(file) })
    }

    pub fn memory(&mut self) -> &mut [u8] {
        // SAFETY: the mapping is `len` bytes long, ours, and never unmapped.
        unsafe { std::slice::from_raw_parts_mut(self.mem, self.len) }
    }
}

/// The boot screen's progress is process-wide: the tests that set it take turns.
#[cfg(test)]
pub(crate) static PROGRESS_TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    use super::PROGRESS_TURN as PROGRESS;

    fn xrgb(w: u32, h: u32) -> FbFormat {
        FbFormat { width: w, height: h, stride: w as usize * 4, bpp: 32, red: (16, 8), green: (8, 8), blue: (0, 8) }
    }

    #[test]
    fn the_status_text_round_trips_and_a_damaged_one_is_not_trusted() {
        let s = BootStatus { phase: Phase::Booting, percent: 42, stage: "Mounting the data disk (3/9)".into() };
        assert_eq!(BootStatus::parse(&s.render()), Some(s));
        let r = BootStatus { phase: Phase::Ready, percent: 100, stage: "line\nbreak".into() };
        assert_eq!(BootStatus::parse(&r.render()).unwrap().stage, "line break");
        assert_eq!(BootStatus::parse("percent=5\n"), None, "no phase: not a status");
        assert_eq!(BootStatus::parse("phase=booting\npercent=lots\n"), None);
        assert_eq!(BootStatus::parse("phase=booting\npercent=900\n").unwrap().percent, 100);
        assert_eq!(BootStatus::parse(""), None);
    }

    #[test]
    fn the_status_file_is_written_whole_and_read_back() {
        let dir = std::env::temp_dir().join(format!("iyakki-early-{}", std::process::id()));
        let path = dir.join("run/boot-status");
        assert!(read_status(&path).is_none(), "no file, no status");
        write_status(&path, &BootStatus { phase: Phase::Ready, percent: 100, stage: "done".into() }).unwrap();
        assert_eq!(read_status(&path).unwrap().phase, Phase::Ready);
        assert!(!path.with_extension("tmp").exists(), "the temporary file is renamed away");
        std::fs::write(&path, "garbage").unwrap();
        assert!(read_status(&path).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_program_shows_the_boot_screen_until_the_core_says_ready() {
        let booting = BootStatus { phase: Phase::Booting, percent: 60, stage: "x".into() };
        let ready = BootStatus { phase: Phase::Ready, percent: 100, stage: "y".into() };
        let s = Duration::from_secs;
        // no environment yet: keep, whatever the core says
        assert_eq!(handover(Some(&ready), false, s(1)), Handover::Keep);
        assert_eq!(handover(None, false, s(1)), Handover::Keep);
        // environment there, core still booting: keep
        assert_eq!(handover(Some(&booting), true, s(1)), Handover::Keep);
        // both: finish
        assert_eq!(handover(Some(&ready), true, s(1)), Handover::Finish);
        // an older core writes no file: not waited for
        assert_eq!(handover(None, true, s(1)), Handover::Finish);
        // never an endless wait, and the reason differs from a normal finish
        assert_eq!(handover(Some(&booting), true, HANDOVER_LIMIT), Handover::GiveUp);
        assert_eq!(handover(None, false, HANDOVER_LIMIT), Handover::GiveUp);
    }

    #[test]
    fn the_status_feeds_the_programs_boot_screen() {
        let _turn = PROGRESS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let dir = std::env::temp_dir().join(format!("iyakki-early-follow-{}", std::process::id()));
        let path = dir.join("boot-status");
        assert!(follow_status(&path).is_none(), "nothing to follow yet");
        write_status(&path, &BootStatus { phase: Phase::Booting, percent: 37, stage: "Loading drivers".into() }).unwrap();
        let s = follow_status(&path).unwrap();
        assert_eq!(s.percent, 37);
        let (p, stage) = crate::current();
        assert!(p >= 37 && stage == "Loading drivers");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pixels_are_packed_as_the_screen_wants_them() {
        let f = xrgb(4, 2);
        assert_eq!(f.pack([0x12, 0x34, 0x56]), 0x0012_3456);
        let bgr = FbFormat { red: (0, 8), blue: (16, 8), ..f };
        assert_eq!(bgr.pack([0x12, 0x34, 0x56]), 0x0056_3412);
        let rgb565 = FbFormat { bpp: 16, stride: 8, red: (11, 5), green: (5, 6), blue: (0, 5), ..f };
        assert_eq!(rgb565.pack([255, 255, 255]), 0xFFFF);
        assert_eq!(rgb565.pack([255, 0, 0]), 0xF800);
    }

    #[test]
    fn a_format_that_would_scramble_the_screen_is_refused_with_the_reason() {
        let f = xrgb(8, 8);
        assert!(f.check().is_ok());
        assert!(FbFormat { bpp: 24, ..f }.check().unwrap_err().contains("24 bits"));
        assert!(FbFormat { stride: 8, ..f }.check().unwrap_err().contains("row"));
        assert!(FbFormat { red: (28, 8), ..f }.check().unwrap_err().contains("red"));
        assert!(FbFormat { width: 0, ..f }.check().is_err());
        let mut mem = vec![0u8; f.len()];
        assert!(paint_bar(&mut mem, &FbFormat { bpp: 8, ..f }, 10).is_err());
    }

    #[test]
    fn the_picture_is_the_boot_menus_background_and_the_bar_grows_with_the_percent() {
        let f = xrgb(320, 200);
        let mut mem = vec![0u8; f.len()];
        paint_background(&mut mem, &f).unwrap();
        assert!(mem.iter().any(|b| *b != 0), "the background was drawn");
        let mut empty = mem.clone();
        paint_bar(&mut empty, &f, 0).unwrap();
        let mut half = mem.clone();
        paint_bar(&mut half, &f, 50).unwrap();
        let mut full = mem.clone();
        paint_bar(&mut full, &f, 100).unwrap();
        let lit = |m: &[u8], base: &[u8]| m.iter().zip(base).filter(|(a, b)| a != b).count();
        assert_ne!(empty, full);
        assert!(lit(&half, &empty) > 0 && lit(&full, &half) > 0, "more percent lights more of the bar");
        let on = f.pack([iyakki_uikit::ui::TEXT[0], iyakki_uikit::ui::TEXT[1], iyakki_uikit::ui::TEXT[2]]).to_le_bytes();
        assert!(full.chunks(4).any(|p| p == on), "the filled part uses the text colour");
    }

    #[test]
    fn a_short_buffer_is_clipped_not_overrun() {
        let f = xrgb(64, 64);
        let mut mem = vec![0u8; f.len() / 2];
        paint_background(&mut mem, &f).unwrap();
        paint_bar(&mut mem, &f, 100).unwrap();
    }

    #[test]
    fn the_indicator_follows_the_progress_in_the_status_file_and_stops_when_told() {
        let _turn = PROGRESS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let dir = std::env::temp_dir().join(format!("iyakki-early-ind-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("dev")).unwrap();
        let path = dir.join("run/boot-status");
        crate::progress(55, "Loading the indicator test");
        let polls = std::cell::Cell::new(0u32);
        let stop = || {
            polls.set(polls.get() + 1);
            polls.get() >= 3
        };
        let r = run_indicator(&path, &dir.join("dev"), &dir.join("sys"), false, &stop);
        assert!(r.status_writes >= 1 && !r.painted, "status only: {r:?}");
        let s = read_status(&path).unwrap();
        assert_eq!(s.phase, Phase::Booting);
        assert!(s.percent >= 55 && s.stage == "Loading the indicator test");
        // one write per change, not one per poll
        assert_eq!(r.status_writes, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_cmdline_switches_the_early_picture_off() {
        assert!(wanted("quiet iyakki.ui=process"));
        assert!(!wanted("iyakki.earlyfb=off"));
        assert!(!wanted("iyakki.bootscreen=off"));
        assert!(wanted("iyakki.earlyfb=on"));
    }
    // F-SDK-1481 (test-phase 2026-12-08)
    #[test]
    fn a_status_file_that_cannot_be_written_never_stops_the_boot_and_each_change_is_one_write() {
        let _turn = PROGRESS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let dir = std::env::temp_dir().join(format!("iyakki-early-blocked-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("dev")).unwrap();
        // a plain file where the status file's folder should be: every write fails
        std::fs::write(dir.join("run"), "in the way").unwrap();
        let polls = std::cell::Cell::new(0u32);
        let stop = || {
            polls.set(polls.get() + 1);
            polls.get() >= 3
        };
        let r = run_indicator(&dir.join("run/boot-status"), &dir.join("dev"), &dir.join("sys"), false, &stop);
        assert_eq!(r.status_writes, 0, "nothing could be written and it is not counted: {r:?}");
        assert!(!r.painted);
        assert!(polls.get() >= 3, "the loop still ran until it was told to stop");
        // two changes while it runs are two writes, and the file ends with the last one
        std::fs::remove_file(dir.join("run")).unwrap();
        let path = dir.join("run/boot-status");
        let polls = std::cell::Cell::new(0u32);
        crate::progress(61, "First stage of the change test");
        let stop = || {
            polls.set(polls.get() + 1);
            if polls.get() == 2 {
                crate::progress(88, "Second stage of the change test");
            }
            polls.get() >= 4
        };
        let r = run_indicator(&path, &dir.join("dev"), &dir.join("sys"), false, &stop);
        assert_eq!(r.status_writes, 2, "{r:?}");
        let s = read_status(&path).unwrap();
        assert!(s.percent >= 88 && s.stage == "Second stage of the change test", "{s:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_last_cmdline_word_wins_and_the_status_is_clamped_and_one_line_per_key() {
        assert!(wanted("iyakki.earlyfb=off iyakki.earlyfb=on"), "the last word is the one that counts");
        assert!(!wanted("iyakki.earlyfb=on iyakki.earlyfb=off"));
        assert!(!wanted("iyakki.earlyfb=on iyakki.bootscreen=off"), "the older word still switches it off");
        assert!(wanted("xiyakki.earlyfb=off"), "a word that merely ends the same is not the word");
        let text = BootStatus { phase: Phase::Booting, percent: 4000, stage: "a\r\nb".into() }.render();
        assert_eq!(text, "phase=booting\npercent=100\nstage=a  b\n");
        assert_eq!(text.lines().count(), 3, "a line break in the stage cannot add a key");
        assert_eq!(BootStatus::parse("phase=ready\nphase=booting\n").unwrap().phase, Phase::Booting, "the last phase line wins");
        assert_eq!(BootStatus::parse("phase=sleeping\npercent=3\n"), None, "an unknown phase is not a status");
    }

}
