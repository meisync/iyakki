//! Switching between mini PCs from one master (F-FLEET-19 to 22; docs/development/MULTI-MACHINE-SWITCH-PLAN.md): the pure half. Tiles of
//! damage rectangles, the framebuffer the master reassembles them into, the small preview, the master's input router (which chords belong to
//! the master and are never forwarded), and the link monitor that turns silence into words. No socket and no file here: the hub
//! (`fleet_hub/display.rs`) carries these over the paired, sealed channel, and the picture and the input go in and out through the two small
//! traits [`ScreenSource`] and [`InputSink`], which the core gives the host (a test gives [`FakeScreen`]).
//!
//! * A **tile** is at most `TILE_BYTES` of RGBA pixels, so a batch of tiles fits one sealed message of the fleet channel.
//! * What is typed never leaves a trace: [`InputEvent`] has no `Debug` text of its content, [`summary`] lists kinds and no count, and the
//!   host blanks the secret rectangles of its screen in every preview.

use std::sync::Mutex;

use serde::{Deserialize, Serialize};

pub use iyakki_shared::fleetdisplay::{check_events, summary, InputEvent, InputRouter, MasterAction, Rect, Routed, MASTER_CHORDS, MAX_EVENTS, MAX_TEXT};

/// The most RGBA bytes in one tile.
pub const TILE_BYTES: usize = 16 * 1024;
/// The most bytes of packed tiles in one batch (sealed and hex coded it must stay below the 256 KiB message limit of the channel).
pub const BATCH_BYTES: usize = 48 * 1024;
/// Tiles a host keeps for a viewer that has not acknowledged them; past it the queue is cut and a full frame follows.
pub const MAX_QUEUE_TILES: usize = 4096;
/// Seconds without an answer after which a view is reported as lost.
pub const LINK_TIMEOUT_SECS: u64 = 6;
/// Seconds without a pull after which the host stops serving a view nobody looks at.
pub const IDLE_SECS: u64 = 30;
/// The largest screen side accepted (pixels).
pub const MAX_SIDE: u32 = 8192;

pub fn encode(b: &[u8]) -> String {
    iyakki_shared::b64::base64_encode(b)
}

pub fn decode(s: &str) -> Option<Vec<u8>> {
    iyakki_shared::b64::b64_decode(s)
}


/// The most tiles in one batch, whatever their size (a batch of tiny tiles must not become thousands of them).
pub const MAX_BATCH_TILES: usize = 96;

/// How the pixels of a tile are packed: as they are, or as runs of one colour.
pub const ENC_RAW: u8 = 0;
pub const ENC_RUNS: u8 = 1;

/// One piece of a picture: `rect` of the screen, its pixels in base 64. `enc` says how they are packed ([`ENC_RAW`]: RGBA as it is, the only
/// form before 2026-12-06 and the default when the field is missing; [`ENC_RUNS`]: runs of one colour, see [`runs_encode`]). The host picks
/// whichever is smaller, so a flat part of a screen is a few bytes and a photograph costs what it did. Both computers run the same build.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tile {
    pub seq: u64,
    pub rect: Rect,
    pub rgba: String,
    #[serde(default, skip_serializing_if = "is_raw")]
    pub enc: u8,
}

fn is_raw(enc: &u8) -> bool {
    *enc == ENC_RAW
}

/// RGBA pixels as runs: `count` (1 to 255) and the four bytes of the colour, again and again. No dictionary and no table: a flat area of a
/// screen is mostly one colour, and that is what makes a screen cheap to send.
pub fn runs_encode(rgba: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(rgba.len() / 8);
    let mut px = rgba.chunks_exact(4);
    let Some(mut cur) = px.next() else { return out };
    let mut n = 1u8;
    for p in px {
        if p == cur && n < u8::MAX {
            n += 1;
        } else {
            out.push(n);
            out.extend_from_slice(cur);
            cur = p;
            n = 1;
        }
    }
    out.push(n);
    out.extend_from_slice(cur);
    out
}

/// The pixels of [`runs_encode`], or `None` when the data is not runs or does not make exactly `want` bytes (never more memory than `want`).
pub fn runs_decode(data: &[u8], want: usize) -> Option<Vec<u8>> {
    if data.len() % 5 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(want);
    for run in data.chunks_exact(5) {
        let n = run[0] as usize;
        if n == 0 || out.len() + n * 4 > want {
            return None;
        }
        for _ in 0..n {
            out.extend_from_slice(&run[1..5]);
        }
    }
    (out.len() == want).then_some(out)
}

impl Tile {
    /// A tile of `rect` with these pixels, packed the smaller way.
    pub fn pack(seq: u64, rect: Rect, rgba: &[u8]) -> Tile {
        let runs = runs_encode(rgba);
        if !rgba.is_empty() && runs.len() < rgba.len() {
            Tile { seq, rect, rgba: encode(&runs), enc: ENC_RUNS }
        } else {
            Tile { seq, rect, rgba: encode(rgba), enc: ENC_RAW }
        }
    }

    /// The RGBA pixels of the tile, or why they cannot be had.
    pub fn pixels(&self) -> Result<Vec<u8>, String> {
        let data = decode(&self.rgba).ok_or("a tile is not valid picture data")?;
        let want = (self.rect.w as usize) * (self.rect.h as usize) * 4;
        match self.enc {
            ENC_RAW if data.len() == want => Ok(data),
            ENC_RAW => Err("a tile has the wrong size".into()),
            ENC_RUNS => runs_decode(&data, want).ok_or_else(|| "a tile has the wrong size".to_string()),
            _ => Err("a tile is packed in a way this system does not know".into()),
        }
    }

    /// The bytes of the tile that travel (before the sealing of the message).
    pub fn wire_bytes(&self) -> usize {
        self.rgba.len() * 3 / 4
    }
}

/// What one pull returns.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrameBatch {
    pub w: u32,
    pub h: u32,
    pub tiles: Vec<Tile>,
    /// More tiles wait: pull again at once.
    pub more: bool,
    /// The queue fell behind and was cut: the tiles that follow are a whole new frame.
    pub resync: bool,
    /// The shown machine has a protected field in focus (the master draws a lock; nothing typed is kept).
    pub secret_focus: bool,
}

/// Cut a rectangle into tiles of at most `TILE_BYTES`.
pub fn split_rect(r: Rect) -> Vec<Rect> {
    if r.w == 0 || r.h == 0 {
        return vec![];
    }
    let tw = r.w.min(128);
    let th = ((TILE_BYTES as u32) / (4 * tw)).max(1);
    let mut out = vec![];
    let mut y = r.y;
    while y < r.y + r.h {
        let h = th.min(r.y + r.h - y);
        let mut x = r.x;
        while x < r.x + r.w {
            let w = tw.min(r.x + r.w - x);
            out.push(Rect { x, y, w, h });
            x += w;
        }
        y += h;
    }
    out
}

/// Black out `rects` of an RGBA picture (`w` x `h`); a rectangle that sticks out is clipped.
pub fn blank(rgba: &mut [u8], w: u32, h: u32, rects: &[Rect]) {
    for r in rects {
        for y in r.y.min(h)..(r.y.saturating_add(r.h)).min(h) {
            for x in r.x.min(w)..(r.x.saturating_add(r.w)).min(w) {
                let a = ((y as usize) * (w as usize) + x as usize) * 4;
                if let Some(p) = rgba.get_mut(a..a + 4) {
                    p.copy_from_slice(&[0, 0, 0, 255]);
                }
            }
        }
    }
}

/// The picture the master holds of a shown machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Framebuffer {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

impl Framebuffer {
    pub fn new(w: u32, h: u32) -> Framebuffer {
        let (w, h) = (w.min(MAX_SIDE), h.min(MAX_SIDE));
        Framebuffer { w, h, rgba: vec![0; (w as usize) * (h as usize) * 4] }
    }

    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let a = ((y as usize) * (self.w as usize) + x as usize) * 4;
        self.rgba.get(a..a + 4).map(|p| [p[0], p[1], p[2], p[3]]).unwrap_or([0; 4])
    }

    /// Put one tile in its place. A tile outside the picture or with the wrong number of bytes changes nothing.
    pub fn apply(&mut self, t: &Tile) -> Result<(), String> {
        let r = t.rect;
        if r.w == 0 || r.h == 0 || r.x.checked_add(r.w).is_none_or(|e| e > self.w) || r.y.checked_add(r.h).is_none_or(|e| e > self.h) {
            return Err("a tile lies outside the picture".into());
        }
        let data = t.pixels()?;
        for row in 0..r.h as usize {
            let dst = (((r.y as usize) + row) * (self.w as usize) + r.x as usize) * 4;
            let src = row * (r.w as usize) * 4;
            self.rgba[dst..dst + (r.w as usize) * 4].copy_from_slice(&data[src..src + (r.w as usize) * 4]);
        }
        Ok(())
    }

    /// A smaller picture (nearest pixel), never larger than this one.
    pub fn downscale(&self, w: u32, h: u32) -> Framebuffer {
        if self.w == 0 || self.h == 0 {
            return Framebuffer::new(0, 0);
        }
        let (w, h) = (w.clamp(1, self.w), h.clamp(1, self.h));
        let mut out = Framebuffer::new(w, h);
        for y in 0..h {
            for x in 0..w {
                let p = self.pixel((u64::from(x) * u64::from(self.w) / u64::from(w)) as u32, (u64::from(y) * u64::from(self.h) / u64::from(h)) as u32);
                let a = ((y as usize) * (w as usize) + x as usize) * 4;
                out.rgba[a..a + 4].copy_from_slice(&p);
            }
        }
        out
    }
}

// ---------------------------------------------------------------------------------------------- the host's queue

/// The tiles a host owes one viewer, numbered; a tile is dropped when the viewer acknowledges it.
#[derive(Debug, Default)]
pub struct TileQueue {
    tiles: Vec<Tile>,
    next: u64,
    resync: bool,
}

impl TileQueue {
    pub fn len(&self) -> usize {
        self.tiles.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tiles.is_empty()
    }

    /// Whether the queue was cut and a full frame is owed (the host pushes it, then this is false again).
    pub fn needs_full(&self) -> bool {
        self.resync && self.tiles.is_empty()
    }

    /// Queue every tile of the screen.
    pub fn push_full(&mut self, w: u32, h: u32, read: &mut dyn FnMut(Rect) -> Vec<u8>) {
        self.tiles.clear();
        self.push_rect(Rect { x: 0, y: 0, w, h }, read);
    }

    /// Queue the tiles of one damaged rectangle. Past the limit the queue is cut: the viewer is told to expect a new frame.
    pub fn push_rect(&mut self, r: Rect, read: &mut dyn FnMut(Rect) -> Vec<u8>) {
        for t in split_rect(r) {
            if self.tiles.len() >= MAX_QUEUE_TILES {
                self.tiles.clear();
                self.resync = true;
                return;
            }
            self.next += 1;
            self.tiles.push(Tile::pack(self.next, t, &read(t)));
        }
    }

    /// What the viewer gets: tiles after `after` (those up to it are acknowledged and dropped), up to the batch size.
    pub fn batch(&mut self, after: u64) -> FrameBatch {
        self.tiles.retain(|t| t.seq > after);
        let mut taken = 0usize;
        let mut out = vec![];
        for t in &self.tiles {
            // what travels counts (a flat tile is a few bytes), and never more than so many tiles
            let n = t.wire_bytes();
            if !out.is_empty() && (taken + n > BATCH_BYTES || out.len() >= MAX_BATCH_TILES) {
                break;
            }
            taken += n;
            out.push(t.clone());
        }
        let more = out.len() < self.tiles.len();
        let resync = std::mem::take(&mut self.resync);
        FrameBatch { tiles: out, more, resync, ..Default::default() }
    }
}

// ---------------------------------------------------------------------------------------------- what the host reads and writes

/// The screen of the host session as the core gives it (the real one reads the session frames of `iyakki-ui`; a test gives [`FakeScreen`]).
pub trait ScreenSource: Send + Sync {
    fn size(&self) -> (u32, u32);
    /// Rectangles that changed since the last call (empty when nothing did).
    fn take_damage(&self) -> Vec<Rect>;
    /// RGBA pixels of one rectangle.
    fn read(&self, r: Rect) -> Vec<u8>;
    /// Rectangles of protected fields (a password box): they are blank in every preview.
    fn secret_rects(&self) -> Vec<Rect>;
    /// A protected field has the focus.
    fn secret_focus(&self) -> bool;
    /// The whole screen as last read was queued for the viewer: only what changes after it is damage (a source that keeps its own damage list
    /// needs nothing here).
    fn mark_sent(&self) {}
    /// No viewer is shown this screen any more: a source that costs something while it is watched may stop (F-FLEET-32).
    fn rest(&self) {}
    /// The role `display-host` was given up: whatever the source set up to be watched is ended (a later look starts it anew).
    fn stop(&self) {}
}

/// The keyboard and the mouse of the host session as the core gives them.
pub trait InputSink: Send + Sync {
    fn apply(&self, ev: &InputEvent) -> Result<(), String>;
    /// The view ended: nothing the viewer held (a modifier, a mouse button) stays held on this computer. Called by the hub whenever a view
    /// ends, also when the viewer's link died before it could let go.
    fn release_all(&self) {}
}

/// A screen and an input sink for tests, with what was applied kept for the test to read (the secret text only inside the test).
pub struct FakeScreen {
    inner: Mutex<FakeInner>,
}

struct FakeInner {
    w: u32,
    h: u32,
    rgba: Vec<u8>,
    damage: Vec<Rect>,
    secret: Vec<Rect>,
    secret_focus: bool,
    applied: Vec<InputEvent>,
}

impl FakeScreen {
    pub fn new(w: u32, h: u32) -> FakeScreen {
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                rgba.extend_from_slice(&[(x % 251) as u8, (y % 241) as u8, ((x + y) % 239) as u8, 255]);
            }
        }
        FakeScreen { inner: Mutex::new(FakeInner { w, h, rgba, damage: vec![], secret: vec![], secret_focus: false, applied: vec![] }) }
    }

    fn g(&self) -> std::sync::MutexGuard<'_, FakeInner> {
        self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn picture(&self) -> Vec<u8> {
        self.g().rgba.clone()
    }

    /// Paint a rectangle one colour and report it as damage.
    pub fn paint(&self, r: Rect, c: [u8; 4]) {
        let mut g = self.g();
        let w = g.w;
        for y in r.y..r.y + r.h {
            for x in r.x..r.x + r.w {
                let a = ((y * w + x) * 4) as usize;
                g.rgba[a..a + 4].copy_from_slice(&c);
            }
        }
        g.damage.push(r);
    }

    pub fn set_secret(&self, rects: Vec<Rect>, focus: bool) {
        let mut g = self.g();
        g.secret = rects;
        g.secret_focus = focus;
    }

    pub fn applied(&self) -> Vec<InputEvent> {
        self.g().applied.clone()
    }
}

impl ScreenSource for FakeScreen {
    fn size(&self) -> (u32, u32) {
        let g = self.g();
        (g.w, g.h)
    }
    fn take_damage(&self) -> Vec<Rect> {
        std::mem::take(&mut self.g().damage)
    }
    fn read(&self, r: Rect) -> Vec<u8> {
        let g = self.g();
        let mut out = Vec::with_capacity((r.w * r.h * 4) as usize);
        for y in r.y..r.y + r.h {
            let a = ((y * g.w + r.x) * 4) as usize;
            out.extend_from_slice(&g.rgba[a..a + (r.w * 4) as usize]);
        }
        out
    }
    fn secret_rects(&self) -> Vec<Rect> {
        self.g().secret.clone()
    }
    fn secret_focus(&self) -> bool {
        self.g().secret_focus
    }
}

impl InputSink for FakeScreen {
    fn apply(&self, ev: &InputEvent) -> Result<(), String> {
        self.g().applied.push(ev.clone());
        Ok(())
    }
}

// ---------------------------------------------------------------------------------------------- the link, in words

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkState {
    Connecting,
    /// The person at the other computer has not approved this view yet.
    Waiting,
    Live,
    /// The link failed or went quiet; the reason is a sentence.
    Lost(String),
    Closed,
}

/// What the master knows about one view: when the last frame came and what went wrong. A silent link is never left looking alive.
#[derive(Debug)]
pub struct LinkMonitor {
    name: String,
    opened: Option<u64>,
    last_ok: Option<u64>,
    failure: Option<String>,
    waiting: bool,
    closed: bool,
}

impl LinkMonitor {
    pub fn new(name: &str) -> LinkMonitor {
        LinkMonitor { name: name.into(), opened: None, last_ok: None, failure: None, waiting: false, closed: false }
    }

    pub fn opened(&mut self, now: u64) {
        self.opened = Some(now);
        self.closed = false;
        self.waiting = false;
        self.failure = None;
    }

    pub fn got_frame(&mut self, now: u64) {
        self.last_ok = Some(now);
        self.failure = None;
        self.waiting = false;
        self.closed = false;
    }

    pub fn failed(&mut self, why: &str, _now: u64) {
        self.failure = Some(why.to_string());
    }

    pub fn waiting_for_approval(&mut self, _now: u64) {
        self.waiting = true;
        self.failure = None;
    }

    pub fn closed(&mut self) {
        self.closed = true;
    }

    pub fn state(&self, now: u64) -> LinkState {
        if self.closed {
            return LinkState::Closed;
        }
        if let Some(f) = &self.failure {
            return LinkState::Lost(f.clone());
        }
        if self.waiting {
            return LinkState::Waiting;
        }
        match (self.opened, self.last_ok) {
            (None, None) => LinkState::Connecting,
            (_, Some(t)) if now.saturating_sub(t) > LINK_TIMEOUT_SECS => LinkState::Lost(format!("{} is not answering (nothing for {} seconds)", self.name, now.saturating_sub(t))),
            (Some(o), None) if now.saturating_sub(o) > LINK_TIMEOUT_SECS => LinkState::Lost(format!("{} is not answering (nothing for {} seconds)", self.name, now.saturating_sub(o))),
            (_, Some(_)) => LinkState::Live,
            (Some(_), None) => LinkState::Connecting,
        }
    }

    /// The sentence the person reads.
    pub fn words(&self, now: u64) -> String {
        match self.state(now) {
            LinkState::Connecting => format!("Connecting to {}.", self.name),
            LinkState::Waiting => format!("{} is waiting for the person at that computer to approve this view.", self.name),
            LinkState::Live => format!("Showing {}.", self.name),
            LinkState::Lost(why) => format!("{why}. The picture is the last one received and is marked old; press try again."),
            LinkState::Closed => format!("The view of {} is closed.", self.name),
        }
    }
}

#[cfg(test)]
#[path = "fleet_display_tests.rs"]
mod tests;
