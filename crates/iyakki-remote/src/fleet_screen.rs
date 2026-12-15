//! The real host side of the Machines switcher (F-FLEET-20 and F-FLEET-21; docs/development/MULTI-MACHINE-SWITCH-PLAN.md): the two traits the
//! fleet hub serves a master from, over one session of the program `iyakki-ui`.
//!
//! * [`SessionScreen`] is the [`ScreenSource`]: it reads the picture file the program draws the session into (`iyakki_websession::frame`) and
//!   reports what changed as one rectangle (the first look and a new size are the whole screen). No picture, or a file that goes away, is an
//!   empty screen, never a panic or a frozen last picture.
//! * [`SessionInput`] is the [`InputSink`]: the master's events become the session's `Op::Input` messages (the browser's own key names, which the
//!   program maps), sent through the broker as the session's own account, so the broker's rules (a session of another account, a closed one, a full
//!   queue) hold and are said in words. What was typed is in no log line, no `Debug` text and no error.
//! * [`attach`] gives both to a hub (`Hub::display_attach`) and tells the program somebody looks.
//!
//! What the session does NOT tell the core yet: where its protected fields are. [`SessionScreen::with_secrets`] takes the probe the core builds
//! when the program reports them; without it no rectangle is claimed secret (the plan row says so).
//!
//! * [`HostScreen`] and [`HostInput`] (F-FLEET-32) are the two traits over this computer's OWN screen: what the program shows on the machine's
//!   display, mirrored into a picture file by the program while an approved master looks. [`attach_host`] gives them to a hub at core start.
//!
//! HOW TO REMOVE: delete this file, its tests and the `pub mod` line; the hub then has only `FakeScreen`.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use iyakki_agent::fleet_display::{InputEvent, InputSink, Rect, ScreenSource};
use iyakki_agent::fleet_hub::Hub;
use iyakki_websession::frame::{FrameReader, Note};
use iyakki_websession::{Broker, Op, RawInput, SendError, MIRROR_ACCOUNT};

/// What the core knows about protected fields of the session: the rectangles and whether one has the focus.
pub type SecretProbe = Arc<dyn Fn() -> (Vec<Rect>, bool) + Send + Sync>;

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Default)]
struct Snap {
    w: u32,
    h: u32,
    /// The number of the picture `current` holds (0: none).
    seq: u64,
    /// What the file held when it was last looked at.
    current: Vec<u8>,
    /// The protected fields of that picture, as the program wrote them beside it.
    note: Note,
    /// What the viewer was last told about.
    reported: Vec<u8>,
    reported_size: (u32, u32),
}

/// One picture file, read with a memory of the last picture: the file is read again only when the program drew a new one (its number changed),
/// so cutting a screen into hundreds of tiles reads it once, not once per tile.
struct Picture {
    reader: FrameReader,
    /// Where the file is: a program that ended removes it, and the open handle would still show its last picture.
    path: std::path::PathBuf,
    snap: Mutex<Snap>,
}

impl Picture {
    fn open(dir: &std::path::Path, session: &str) -> Result<Picture, String> {
        let reader = FrameReader::open(dir, session).map_err(|e| format!("the picture of the session could not be opened: {e}"))?;
        let path = iyakki_websession::frame::session_path(dir, session)?;
        Ok(Picture { reader, path, snap: Mutex::default() })
    }

    /// The number of the picture in the file now (`None`: no picture, or the file is gone).
    fn seq_now(&self) -> Option<u64> {
        std::fs::symlink_metadata(&self.path).ok()?;
        self.reader.head().ok().map(|h| h.seq)
    }

    /// Look at the file now; `false` when there is no picture (the program has not drawn yet or is gone).
    fn refresh(&self, s: &mut Snap) -> bool {
        let none = |s: &mut Snap| {
            s.w = 0;
            s.h = 0;
            s.seq = 0;
            s.current.clear();
            s.note = Note::default();
            false
        };
        // a file that was taken away is a program that is gone: no picture, never a frozen last one
        if std::fs::symlink_metadata(&self.path).is_err() {
            return none(s);
        }
        match self.reader.head() {
            // the picture already held: nothing to read
            Ok(h) if h.seq == s.seq && (h.w, h.h) == (s.w, s.h) && !s.current.is_empty() => return true,
            Ok(_) => {}
            // the program is writing the next picture this very moment: the one held is at most one picture old
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock && !s.current.is_empty() => return true,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(_) => return none(s),
        }
        for _ in 0..3 {
            match self.reader.read_all() {
                Ok((head, rgba)) => match self.reader.note(head.seq) {
                    Ok(Some(note)) => {
                        s.w = head.w;
                        s.h = head.h;
                        s.seq = head.seq;
                        s.current = rgba;
                        s.note = note;
                        return true;
                    }
                    // drawn over while it was read: read the newer one
                    Ok(None) => continue,
                    Err(_) => return none(s),
                },
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock && !s.current.is_empty() => return true,
                Err(_) => return none(s),
            }
        }
        !s.current.is_empty()
    }

    fn size(&self) -> (u32, u32) {
        let mut s = lock(&self.snap);
        self.refresh(&mut s);
        (s.w, s.h)
    }

    fn take_damage(&self) -> Vec<Rect> {
        let mut s = lock(&self.snap);
        if !self.refresh(&mut s) {
            s.reported.clear();
            s.reported_size = (0, 0);
            return vec![];
        }
        let size = (s.w, s.h);
        let out = if s.reported_size != size || s.reported.len() != s.current.len() {
            vec![Rect { x: 0, y: 0, w: size.0, h: size.1 }]
        } else {
            changed_parts(&s.reported, &s.current, size.0 as usize, size.1 as usize)
        };
        s.reported = s.current.clone();
        s.reported_size = size;
        out
    }

    /// The pixels of one rectangle of the picture last looked at (`size` and `take_damage` look; this does not, so the tiles of one answer are
    /// all cut from the same picture).
    fn read(&self, r: Rect) -> Vec<u8> {
        let s = lock(&self.snap);
        if s.current.is_empty() {
            return vec![];
        }
        let (x0, y0) = (r.x.min(s.w), r.y.min(s.h));
        let (x1, y1) = (r.x.saturating_add(r.w).min(s.w), r.y.saturating_add(r.h).min(s.h));
        let mut out = Vec::with_capacity(((x1 - x0) * (y1 - y0) * 4) as usize);
        for y in y0..y1 {
            let a = ((y as usize) * (s.w as usize) + x0 as usize) * 4;
            out.extend_from_slice(&s.current[a..a + ((x1 - x0) as usize) * 4]);
        }
        out
    }

    /// The whole picture last looked at was queued for the viewer: only what changes after it is damage.
    fn mark_sent(&self) {
        let mut s = lock(&self.snap);
        s.reported = s.current.clone();
        s.reported_size = (s.w, s.h);
    }

    fn note(&self) -> (Vec<Rect>, bool) {
        let s = lock(&self.snap);
        (s.note.protected.iter().map(|&(x, y, w, h)| Rect { x, y, w, h }).collect(), s.note.protected_focus)
    }
}

/// The cells the screen is looked at in for damage: the size of one full tile of the frame link (`fleet_display::split_rect`).
const CELL_W: usize = 128;
const CELL_H: usize = 32;

/// What changed between two pictures of one size, as rectangles: the screen is looked at in cells of one tile, neighbouring changed cells of a
/// row of cells are one run, and each run is cut down to the pixels that really differ. One small change is one small rectangle (as the single
/// bounding rectangle was), but two changes far apart, or a thin thing that moves across the screen, no longer cost everything between them.
pub(crate) fn changed_parts(old: &[u8], new: &[u8], w: usize, h: usize) -> Vec<Rect> {
    if old.len() != new.len() || new.len() != w * h * 4 {
        return vec![Rect { x: 0, y: 0, w: w as u32, h: h as u32 }];
    }
    // the bytes of the pixels x0..x1 of row y
    let span = |y: usize, x0: usize, x1: usize| (y * w + x0) * 4..(y * w + x1) * 4;
    let mut out = vec![];
    let mut y = 0;
    while y < h {
        let band = CELL_H.min(h - y);
        // the runs of changed cells of this band
        let mut runs: Vec<(usize, usize)> = vec![];
        let mut x = 0;
        while x < w {
            let cw = CELL_W.min(w - x);
            let differs = (y..y + band).any(|r| old[span(r, x, x + cw)] != new[span(r, x, x + cw)]);
            if differs {
                match runs.last_mut() {
                    Some(last) if last.1 == x => last.1 = x + cw,
                    _ => runs.push((x, x + cw)),
                }
            }
            x += cw;
        }
        for (x0, x1) in runs {
            // cut the run down to the pixels that differ
            let (mut top, mut bottom, mut left, mut right) = (usize::MAX, 0usize, usize::MAX, 0usize);
            for r in y..y + band {
                let (a, b) = (&old[span(r, x0, x1)], &new[span(r, x0, x1)]);
                if a == b {
                    continue;
                }
                let first = a.chunks_exact(4).zip(b.chunks_exact(4)).position(|(p, q)| p != q).unwrap_or(0);
                let last = a.chunks_exact(4).zip(b.chunks_exact(4)).rposition(|(p, q)| p != q).unwrap_or(first);
                top = top.min(r);
                bottom = bottom.max(r + 1);
                left = left.min(x0 + first);
                right = right.max(x0 + last + 1);
            }
            if bottom > top && right > left {
                out.push(Rect { x: left as u32, y: top as u32, w: (right - left) as u32, h: (bottom - top) as u32 });
            }
        }
        y += band;
    }
    out
}

/// The host's screen as the picture file of one session.
pub struct SessionScreen {
    pic: Picture,
    secrets: Option<SecretProbe>,
}

impl SessionScreen {
    /// Open the picture of `session`. The core's broker names the folder; `account` must own the session (the broker refuses a stranger's id).
    pub fn open(broker: &Broker, session: &str, account: &str) -> Result<SessionScreen, String> {
        if !broker.list().iter().any(|(who, short, _)| who == account && short == Broker::short(session)) {
            return Err("that session is not this account's, or is over".into());
        }
        Ok(SessionScreen { pic: Picture::open(broker.frame_dir(), session)?, secrets: None })
    }

    pub fn with_secrets(mut self, probe: SecretProbe) -> SessionScreen {
        self.secrets = Some(probe);
        self
    }
}

impl ScreenSource for SessionScreen {
    fn size(&self) -> (u32, u32) {
        self.pic.size()
    }

    fn take_damage(&self) -> Vec<Rect> {
        self.pic.take_damage()
    }

    fn read(&self, r: Rect) -> Vec<u8> {
        // a look first: this source is also read without a `size` before it (the older callers and tests do)
        self.pic.size();
        self.pic.read(r)
    }

    fn mark_sent(&self) {
        self.pic.mark_sent();
    }

    /// The probe the core gave, else what the program wrote beside the picture.
    fn secret_rects(&self) -> Vec<Rect> {
        self.secrets.as_ref().map(|p| p().0).unwrap_or_else(|| self.pic.note().0)
    }

    fn secret_focus(&self) -> bool {
        self.secrets.as_ref().map(|p| p().1).unwrap_or_else(|| self.pic.note().1)
    }
}

// ---------------------------------------------------------------------------------------------- the host's own screen (F-FLEET-32)

/// Pictures a second while a master is shown this computer, and for the small preview of its switcher.
pub const LIVE_FPS: u8 = 15;
pub const PREVIEW_FPS: u8 = 1;
/// How often the core tells the program that somebody still looks (the program's lease is 3 seconds).
const RENEW: Duration = Duration::from_millis(1000);
/// After this long without a look the program has stopped writing: the picture in the file is old and a fresh one is waited for.
const PROGRAM_LEASE: Duration = Duration::from_secs(3);
/// After a wait for a fresh picture found none, the next looks say "no picture" at once for this long (a master that pulls ten times a second
/// must not hold the hub ten times as long).
const AFTER_MISS: Duration = Duration::from_secs(2);

struct Mirror {
    session: String,
    pic: Option<Picture>,
}

#[derive(Default)]
struct HostState {
    mirror: Option<Mirror>,
    /// When the program was last told that somebody looks, and at which rate.
    told: Option<(Instant, u8)>,
    /// When a master last pulled (the live rate holds for the program's lease after it).
    live_at: Option<Instant>,
    missed_at: Option<Instant>,
}

/// What the screen and the input of the host share: the broker and the mirror session of the moment.
struct HostShared {
    broker: Arc<Broker>,
    st: Mutex<HostState>,
    /// How long a look waits for the program's first or fresh picture.
    fresh_wait: Duration,
}

/// This computer's OWN screen for the fleet's display host: what the program `iyakki-ui` shows on the machine's display (the sign-in screen when
/// nobody is signed in, a locked screen as locked, the person's apps after sign-in), mirrored by the program into a picture file while a master
/// looks (`iyakki-shell::screentap`). Nothing is signed in for it and nothing is drawn for it alone.
///
/// The mirror session is opened when somebody first looks and again by itself after the program restarted; the program is told the rate
/// ([`LIVE_FPS`] while a master pulls, [`PREVIEW_FPS`] for a preview) about once a second and stops by itself when the telling stops. A look that
/// finds an old picture waits for a fresh one (bounded); a program that is not there or does not draw is "no picture", never a frozen one.
pub struct HostScreen {
    sh: Arc<HostShared>,
}

impl HostShared {
    fn session(&self) -> Option<String> {
        lock(&self.st).mirror.as_ref().map(|m| m.session.clone())
    }

    /// Somebody looks (`live`: a master pulls the screen; else a preview or the first open). Makes sure a mirror runs, tells the program, and
    /// waits for a fresh picture when the one in the file is old. `false`: there is no picture to show right now.
    fn look(&self, live: bool) -> bool {
        let mut st = lock(&self.st);
        let now = Instant::now();
        if live {
            st.live_at = Some(now);
        }
        if st.missed_at.is_some_and(|t| now.saturating_duration_since(t) < AFTER_MISS) {
            return false;
        }
        // the mirror session: none yet, or the program went away and took it along
        let mut fresh_needed = false;
        if st.mirror.as_ref().is_none_or(|m| !self.broker.is_live(&m.session)) {
            st.mirror = None;
            st.told = None;
            match self.broker.open_mirror() {
                Ok(session) => {
                    st.mirror = Some(Mirror { session, pic: None });
                    fresh_needed = true;
                }
                // the screen program is not running (the broker wrote the audit line): nothing to wait for
                Err(_) => return false,
            }
        }
        let fps = if st.live_at.is_some_and(|t| now.saturating_duration_since(t) < PROGRAM_LEASE) { LIVE_FPS } else { PREVIEW_FPS };
        let idle = st.told.is_none_or(|(t, _)| now.saturating_duration_since(t) >= PROGRAM_LEASE);
        if st.told.is_none_or(|(t, f)| f != fps || now.saturating_duration_since(t) >= RENEW) {
            let session = st.mirror.as_ref().map(|m| m.session.clone()).unwrap_or_default();
            if self.broker.send(&session, MIRROR_ACCOUNT, Op::MirrorRate(fps)).is_err() {
                st.mirror = None;
                st.told = None;
                return false;
            }
            st.told = Some((now, fps));
        }
        fresh_needed |= idle;
        let Some(m) = st.mirror.as_mut() else { return false };
        if !fresh_needed {
            if m.pic.is_none() {
                m.pic = Picture::open(self.broker.frame_dir(), &m.session).ok();
            }
            return m.pic.is_some();
        }
        // the picture in the file (if any) is from before this look: wait for the one the program draws now
        let old = m.pic.as_ref().and_then(Picture::seq_now);
        let deadline = now + self.fresh_wait;
        loop {
            if m.pic.is_none() {
                m.pic = Picture::open(self.broker.frame_dir(), &m.session).ok();
            }
            if let Some(seq) = m.pic.as_ref().and_then(Picture::seq_now) {
                if old != Some(seq) {
                    return true;
                }
            }
            if Instant::now() >= deadline {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        // nothing fresh came: said as "no picture", and the old one is not served
        if let Some(p) = m.pic.take() {
            drop(p);
        }
        st.told = None;
        st.missed_at = Some(Instant::now());
        false
    }

    fn with_pic<R: Default>(&self, f: impl FnOnce(&Picture) -> R) -> R {
        let st = lock(&self.st);
        st.mirror.as_ref().and_then(|m| m.pic.as_ref()).map(f).unwrap_or_default()
    }
}

impl HostScreen {
    pub fn new(broker: Arc<Broker>) -> HostScreen {
        HostScreen { sh: Arc::new(HostShared { broker, st: Mutex::default(), fresh_wait: Duration::from_millis(1500) }) }
    }

    /// How long a look waits for the program's first or fresh picture (tests shorten it).
    pub fn with_fresh_wait(broker: Arc<Broker>, wait: Duration) -> HostScreen {
        HostScreen { sh: Arc::new(HostShared { broker, st: Mutex::default(), fresh_wait: wait }) }
    }

    /// The input sink that types into the same mirror.
    pub fn input(&self) -> HostInput {
        HostInput { sh: self.sh.clone(), keys: Mutex::default() }
    }

    /// The mirror session of the moment (tests and the status line).
    pub fn session(&self) -> Option<String> {
        self.sh.session()
    }

    /// End the mirror now (the role was given up, or the core stops): the program removes the picture file. A later look opens a new one.
    pub fn close(&self) {
        let mut st = lock(&self.sh.st);
        if let Some(m) = st.mirror.take() {
            self.sh.broker.close(&m.session, MIRROR_ACCOUNT);
        }
        st.told = None;
        st.live_at = None;
        st.missed_at = None;
    }
}

impl ScreenSource for HostScreen {
    fn size(&self) -> (u32, u32) {
        if !self.sh.look(false) {
            return (0, 0);
        }
        self.sh.with_pic(Picture::size)
    }

    fn take_damage(&self) -> Vec<Rect> {
        if !self.sh.look(true) {
            return vec![];
        }
        self.sh.with_pic(Picture::take_damage)
    }

    fn read(&self, r: Rect) -> Vec<u8> {
        self.sh.with_pic(|p| p.read(r))
    }

    fn mark_sent(&self) {
        self.sh.with_pic(Picture::mark_sent)
    }

    fn secret_rects(&self) -> Vec<Rect> {
        self.sh.with_pic(|p| p.note().0)
    }

    fn secret_focus(&self) -> bool {
        self.sh.with_pic(|p| p.note().1)
    }

    /// No master is shown this computer any more: the program is told nothing further, so its lease runs out and it stops writing (and
    /// empties the file a little later). The session itself stays, so what the viewer's last message let go (a mouse button) still reaches
    /// the screen, and the next look finds the mirror at once but waits for a fresh picture.
    fn rest(&self) {
        let mut st = lock(&self.sh.st);
        st.told = None;
        st.live_at = None;
        st.missed_at = None;
    }

    /// The role was given up: the mirror session ends and the program removes its picture file.
    fn stop(&self) {
        self.close();
    }


}

/// The master's keyboard, mouse, wheel and touch as input of this computer's own screen (the mirror session). The program takes it only while
/// somebody looks and handles it as input from another computer: it never answers a hard-ask card. What was typed is in no log line, no `Debug`
/// text and no error, and is not queued for a program that is not there.
pub struct HostInput {
    sh: Arc<HostShared>,
    keys: Mutex<Keys>,
}

impl InputSink for HostInput {
    fn apply(&self, ev: &InputEvent) -> Result<(), String> {
        let Some(session) = self.sh.session().filter(|s| self.sh.broker.is_open(s)) else {
            return Err("this computer's screen is not being shown right now (its screen program is not drawing): nothing was typed".into());
        };
        if !self.sh.broker.ui_running() {
            return Err("this computer's screen program stopped answering: nothing was typed".into());
        }
        let out = translate(&mut lock(&self.keys), ev);
        out.into_iter().try_for_each(|i| {
            self.sh.broker.send(&session, MIRROR_ACCOUNT, Op::Input(i)).map_err(|e| match e {
                SendError::Unknown | SendError::Closed(_) => "this computer's screen is no longer being shown: nothing was typed".to_string(),
                // the broker's own words never carry what was typed
                other => other.to_string(),
            })
        })
    }

    /// The view ended: the modifiers the master held are forgotten and a mouse button it held is let go where it was.
    fn release_all(&self) {
        let was = std::mem::take(&mut *lock(&self.keys));
        if was.buttons & 1 != 0 {
            if let (Some((x, y)), Some(session)) = (was.at, self.sh.session()) {
                let _ = self.sh.broker.send(&session, MIRROR_ACCOUNT, Op::Input(RawInput::MouseUp(x, y)));
            }
        }
    }
}

/// Give `hub` this computer's own screen and input (F-FLEET-32). Nothing is opened yet: the mirror starts when an approved master first looks,
/// so a computer nobody views pays nothing. The core calls this once at start (`iyakki_core::fleetboot`).
pub fn attach_host(hub: &Hub, broker: Arc<Broker>) -> Arc<HostScreen> {
    let screen = Arc::new(HostScreen::new(broker));
    hub.display_attach(screen.clone(), Arc::new(screen.input()));
    screen
}

// ---------------------------------------------------------------------------------------------- input

fn is_shift(c: &str) -> bool {
    matches!(c, "ShiftLeft" | "ShiftRight")
}
fn is_ctrl(c: &str) -> bool {
    matches!(c, "ControlLeft" | "ControlRight")
}
fn is_alt(c: &str) -> bool {
    matches!(c, "AltLeft" | "AltRight")
}

/// The browser's `key` for a physical key `code` (US layout), or `None` for a modifier or a key this table does not know.
pub fn key_name(code: &str, shift: bool) -> Option<String> {
    if let Some(l) = code.strip_prefix("Key").filter(|l| l.len() == 1 && l.as_bytes()[0].is_ascii_uppercase()) {
        return Some(if shift { l.to_string() } else { l.to_lowercase() });
    }
    if let Some(d) = code.strip_prefix("Digit").filter(|d| d.len() == 1 && d.as_bytes()[0].is_ascii_digit()) {
        let n = (d.as_bytes()[0] - b'0') as usize;
        return Some(if shift { ")!@#$%^&*(".chars().nth(n)?.to_string() } else { d.to_string() });
    }
    let pair = |a: &str, b: &str| Some((if shift { b } else { a }).to_string());
    match code {
        "Space" => Some(" ".into()),
        "Enter" | "Tab" | "Backspace" | "Delete" | "Escape" | "Insert" | "Home" | "End" | "PageUp" | "PageDown" | "ArrowLeft" | "ArrowRight" | "ArrowUp" | "ArrowDown" => Some(code.into()),
        "Minus" => pair("-", "_"),
        "Equal" => pair("=", "+"),
        "BracketLeft" => pair("[", "{"),
        "BracketRight" => pair("]", "}"),
        "Backslash" => pair("\\", "|"),
        "Semicolon" => pair(";", ":"),
        "Quote" => pair("'", "\""),
        "Comma" => pair(",", "<"),
        "Period" => pair(".", ">"),
        "Slash" => pair("/", "?"),
        "Backquote" => pair("`", "~"),
        c if c.strip_prefix('F').and_then(|n| n.parse::<u8>().ok()).is_some_and(|n| (1..=12).contains(&n)) => Some(c.into()),
        _ => None,
    }
}

#[derive(Default)]
struct Keys {
    ctrl: bool,
    alt: bool,
    shift: bool,
    buttons: u8,
    at: Option<(i32, i32)>,
}

/// The master's keyboard and mouse as the session's own input.
pub struct SessionInput {
    broker: Arc<Broker>,
    session: String,
    account: String,
    keys: Mutex<Keys>,
}

impl SessionInput {
    pub fn new(broker: Arc<Broker>, session: &str, account: &str) -> SessionInput {
        SessionInput { broker, session: session.to_string(), account: account.to_string(), keys: Mutex::default() }
    }

    fn send(&self, i: RawInput) -> Result<(), String> {
        self.broker.send(&self.session, &self.account, Op::Input(i)).map_err(|e| match e {
            SendError::Unknown => "the session of this computer's screen is no longer there".to_string(),
            // the broker's own words never carry what was typed
            other => other.to_string(),
        })
    }
}

/// One event of the master as the browser-style input the program maps (`iyakki_shell::webinput`): a key once when it goes down with the
/// modifiers held around it, text one key per character, pointer moves and button edges, the wheel. A finger of the master's touch screen
/// arrives as the pointer with its first button (`buttons` bit 1) and so taps and drags like the mouse.
fn translate(k: &mut Keys, ev: &InputEvent) -> Vec<RawInput> {
    let mut out = vec![];
    match ev {
        InputEvent::Key { code, down } => {
            if is_shift(code) {
                k.shift = *down;
            } else if is_ctrl(code) {
                k.ctrl = *down;
            } else if is_alt(code) {
                k.alt = *down;
            } else if *down {
                // the browser sends a key once, when it goes down: the key-up has nothing to say to the session
                if let Some(key) = key_name(code, k.shift) {
                    out.push(RawInput::Key { key, code: Some(code.clone()), ctrl: k.ctrl, alt: k.alt, shift: k.shift });
                }
            }
        }
        InputEvent::Text(t) => {
            for c in t.chars() {
                out.push(RawInput::Key { key: c.to_string(), code: None, ctrl: false, alt: false, shift: false });
            }
        }
        InputEvent::Pointer { x, y, buttons } => {
            let (x, y) = (*x, *y);
            if k.at != Some((x, y)) {
                out.push(RawInput::MouseMove(x, y));
                k.at = Some((x, y));
            }
            let (was, now) = (k.buttons, *buttons);
            if now & 1 != 0 && was & 1 == 0 {
                out.push(RawInput::MouseDown(x, y));
            }
            if now & 1 == 0 && was & 1 != 0 {
                out.push(RawInput::MouseUp(x, y));
            }
            if now & 2 != 0 && was & 2 == 0 {
                out.push(RawInput::MouseRight(x, y));
            }
            k.buttons = now;
        }
        InputEvent::Wheel { dy, .. } => {
            if *dy != 0 {
                out.push(RawInput::Scroll(*dy));
            }
        }
    }
    out
}

impl InputSink for SessionInput {
    fn apply(&self, ev: &InputEvent) -> Result<(), String> {
        let out = translate(&mut lock(&self.keys), ev);
        out.into_iter().try_for_each(|i| self.send(i))
    }
}

// ---------------------------------------------------------------------------------------------- attaching

/// What [`attach`] keeps so the core can stop the session's drawing when the role ends.
pub struct Attached {
    broker: Arc<Broker>,
    session: String,
    account: String,
}

impl Attached {
    /// Nobody looks any more: the program may stop drawing for the master.
    pub fn detach(&self) {
        let _ = self.broker.send(&self.session, &self.account, Op::Viewing(false));
    }
}

/// Give `hub` the picture and the input of one session and tell the program somebody looks (so it draws and reports frames).
pub fn attach(hub: &Hub, broker: Arc<Broker>, session: &str, account: &str) -> Result<Attached, String> {
    let screen = SessionScreen::open(&broker, session, account)?;
    let sink = SessionInput::new(broker.clone(), session, account);
    broker.send(session, account, Op::Viewing(true)).map_err(|e| e.to_string())?;
    let _ = broker.send(session, account, Op::Full);
    hub.display_attach(Arc::new(screen), Arc::new(sink));
    Ok(Attached { broker, session: session.to_string(), account: account.to_string() })
}
