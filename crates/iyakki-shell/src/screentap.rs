//! The read-only tap of this program's OWN screen (F-FLEET-32; docs/development/MULTI-MACHINE-SWITCH-PLAN.md section 7): what a master of the
//! pair group sees when the person at this computer let it look.
//!
//! WHAT: after the display loop (`backend.rs`, `backend_kms.rs`) has put a picture on the machine's screen, [`present`] copies exactly that picture
//! into the picture file the core named (`iyakki_websession::frame`, mode 0600, the core's own folder), with the rectangles of the protected fields
//! beside it. [`pump`] hands the shell what the master's person typed and clicked. Nothing else: no second shell, no second session, no sign-in.
//! * It is the finished frame of the real screen, so it holds what the machine's own display holds and nothing more: the sign-in screen when nobody
//!   is signed in, a locked screen as locked, a password box as the dots the shell draws.
//! * Bounded: at most [`MAX_FPS`] pictures a second, and only while the core renews the lease ([`LEASE`]): a core that went away, or a master
//!   that stopped looking, costs nothing after it. A small preview asks for 1 picture a second.
//! * Input is taken only while the lease runs (a master is shown this computer) and is handled as input from another computer
//!   (`Shell::handle_remote`): it never answers a hard-ask card. What was typed is held only until the next beat of the display loop, is dropped
//!   when the lease ends, and is in no log line.
//!
//! WHO STARTS IT: the program's web worker (`iyakki-ui-bin::websessions`), when the core's broker sent `Op::Mirror` and the core vouched for
//! the token. The core side is `iyakki-remote::fleet_screen::HostScreen`.
//!
//! HOW TO REMOVE: delete this file, its tests, the `pub mod` line, the two calls in each backend and `Shell::handle_remote` /
//! `Shell::protected_fields`; the core then says "no picture to show right now".

use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use iyakki_websession::frame::{FrameWriter, Note};
use iyakki_websession::RawInput;

use crate::shell::Shell;
use crate::ui::Event;

/// The most pictures a second the tap writes, whatever is asked.
pub const MAX_FPS: u8 = 15;
/// How long one "somebody looks" of the core lasts.
pub const LEASE: Duration = Duration::from_secs(3);
/// The most events waiting for the next beat (a flood is cut, never grown without end).
pub const MAX_EVENTS: usize = 1024;

/// One tap: the file it writes and the lease the core holds.
pub struct ScreenTap {
    writer: FrameWriter,
    fps: u8,
    until: Option<Instant>,
    last: Option<Instant>,
    force: bool,
    events: VecDeque<Event>,
    written: u64,
    /// The file holds a picture (it is emptied [`KEEP_IDLE`] after the last look, so a mirror nobody watches holds no memory).
    holds: bool,
}

/// How long after the last look the picture stays in the file.
pub const KEEP_IDLE: Duration = Duration::from_secs(10);

impl ScreenTap {
    /// Make the picture file of `session` in the core's folder `dir`.
    pub fn create(dir: &Path, session: &str) -> std::io::Result<ScreenTap> {
        Ok(ScreenTap { writer: FrameWriter::create(dir, session)?, fps: 0, until: None, last: None, force: false, events: VecDeque::new(), written: 0, holds: false })
    }

    /// The core says somebody looks, at `fps` pictures a second (cut to [`MAX_FPS`]) for [`LEASE`]; `0` ends it now. The next beat draws a
    /// fresh picture even when nothing changed, so a viewer never starts from an old one.
    pub fn set_rate(&mut self, fps: u8, now: Instant) {
        if fps == 0 {
            self.until = None;
            self.fps = 0;
            self.force = false;
            self.events.clear();
            return;
        }
        self.fps = fps.min(MAX_FPS);
        self.until = Some(now + LEASE);
        self.force = true;
    }

    /// Somebody looks now.
    pub fn wanted(&mut self, now: Instant) -> bool {
        let on = self.until.is_some_and(|t| now < t);
        if !on {
            // the lease ran out: what was typed and not yet handled is not kept
            self.events.clear();
            self.force = false;
        }
        on
    }

    /// One thing the master's person did. Taken only while somebody looks; `false` when it was dropped.
    pub fn push_input(&mut self, raw: &RawInput, now: Instant) -> bool {
        if !self.wanted(now) || self.events.len() >= MAX_EVENTS {
            return false;
        }
        match crate::webinput::to_event(raw) {
            Some(e) => {
                self.events.push_back(e);
                true
            }
            None => false,
        }
    }

    pub fn has_input(&self) -> bool {
        !self.events.is_empty()
    }

    /// What waits for the shell, oldest first. Nothing is kept here afterwards.
    pub fn take_events(&mut self, now: Instant) -> Vec<Event> {
        if !self.wanted(now) {
            return vec![];
        }
        self.events.drain(..).collect()
    }

    /// The core asked for a fresh picture: the display loop draws one on this beat.
    pub fn take_force(&mut self, now: Instant) -> bool {
        self.wanted(now) && std::mem::take(&mut self.force)
    }

    /// Whether a picture offered now would be written (somebody looks and the last one is old enough).
    pub fn due(&mut self, now: Instant) -> bool {
        if !self.wanted(now) || self.fps == 0 {
            return false;
        }
        let gap = Duration::from_millis(1000 / u64::from(self.fps.max(1)));
        self.last.is_none_or(|t| now.saturating_duration_since(t) >= gap)
    }

    /// The picture the display loop just showed. Written when [`ScreenTap::due`]; `note` is asked only then. Returns the picture's number.
    pub fn feed(&mut self, now: Instant, w: u32, h: u32, rgba: &[u8], note: impl FnOnce() -> Note) -> std::io::Result<Option<u64>> {
        if !self.due(now) {
            // nobody has looked for a while: the old picture is not kept lying in the file
            if self.holds && !self.wanted(now) && self.last.is_none_or(|t| now.saturating_duration_since(t) >= KEEP_IDLE) {
                self.writer.clear()?;
                self.holds = false;
            }
            return Ok(None);
        }
        let seq = self.writer.write_noted(w, h, rgba, &note())?;
        self.last = Some(now);
        self.written += 1;
        self.holds = true;
        Ok(Some(seq))
    }

    /// How many pictures were written (for the tests and the log line).
    pub fn written(&self) -> u64 {
        self.written
    }
}

// The one tap of this program: the display loop and the web worker are two threads of it.
static TAP: Mutex<Option<ScreenTap>> = Mutex::new(None);

fn tap() -> MutexGuard<'static, Option<ScreenTap>> {
    TAP.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Start mirroring into the picture file of `session` (the web worker calls this after the core vouched for the session). An earlier tap ends.
pub fn attach(dir: &Path, session: &str) -> std::io::Result<()> {
    let t = ScreenTap::create(dir, session)?;
    *tap() = Some(t);
    Ok(())
}

/// Stop mirroring; the picture file is removed.
pub fn detach() {
    *tap() = None;
}

pub fn attached() -> bool {
    tap().is_some()
}

pub fn set_rate(fps: u8) {
    if let Some(t) = tap().as_mut() {
        t.set_rate(fps, Instant::now());
    }
}

/// One piece of the master's input for the shell on the screen; `false` when nobody looks (it is dropped).
pub fn push_input(raw: &RawInput) -> bool {
    tap().as_mut().is_some_and(|t| t.push_input(raw, Instant::now()))
}

/// Input waits for the shell (the display loop then wakes sooner and, with several displays, points the pointer at the mirrored one).
pub fn has_input() -> bool {
    tap().as_ref().is_some_and(ScreenTap::has_input)
}

/// Somebody looks: the display loop keeps its beat short so typing feels direct.
pub fn live() -> bool {
    tap().as_mut().is_some_and(|t| t.wanted(Instant::now()))
}

/// The display loop's step before it draws: the master's input reaches the shell, as input from another computer. `true` when the shell has
/// something new to draw (or the core asked for a fresh picture).
pub fn pump(shell: &mut Shell) -> bool {
    let (events, force, watched) = {
        let mut g = tap();
        let Some(t) = g.as_mut() else {
            drop(g);
            shell.set_watched(false);
            return false;
        };
        let now = Instant::now();
        (t.take_events(now), t.take_force(now), t.wanted(now))
    };
    // the sign on this screen while another computer looks at it (F-FLEET-32)
    shell.set_watched(watched);
    let mut dirty = force;
    for ev in &events {
        shell.handle_remote(ev);
        dirty |= shell.take_stale();
    }
    dirty
}

/// The display loop's step after it showed a picture (`rgba` is exactly what went to the machine's own screen, without the pointer).
pub fn present(shell: &Shell, w: u32, h: u32, rgba: &[u8]) {
    let mut g = tap();
    let Some(t) = g.as_mut() else { return };
    let note = || {
        let (protected, protected_focus) = shell.protected_fields();
        Note { protected, protected_focus }
    };
    if let Err(e) = t.feed(Instant::now(), w, h, rgba, note) {
        // said once, then the tap ends: the core reports "no picture", never a frozen one
        log::warn!("shell: the picture for the paired computer could not be written ({e}); the mirror ends");
        *g = None;
    }
}
