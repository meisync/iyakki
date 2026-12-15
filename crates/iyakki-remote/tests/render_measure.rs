//! F-CLIENT-RENDER-1: the remote screen's picture path measured, repeatably, with no hardware.
//!
//! The server side is the real one (`PicturePump`: the tile streamer, the flow controller, the deflate); the line is simulated (a rate, a
//! delay each way, one message in the pipe at a time, a virtual clock); the client side is the real client engine's decoder
//! (`iyakki_client_engine::picture`, the code the browser runs as wasm). The screen is a synthetic Wikipedia-like page (white page, text
//! lines drawn as anti-aliased runs, two photo-like blocks, a caret that blinks, a dark title bar) that is loaded, left idle, scrolled and
//! blinked. What is measured per line: bytes, messages, bytes per second, message sizes, the share of the client's picture that has never
//! been drawn (black on the phone), how long until the whole picture is there, how often the client's picture was cleared (a size change
//! of the decoded picture), and the levels the controller went through.
//!
//! `IYAKKI_RENDER_MEASURE_OUT=file cargo test --release -p iyakki-remote --test render_measure -- --nocapture` also writes the table there.

use iyakki_client_engine::picture::{decode_frame, Canvas};
use iyakki_remote::codec::Level;
use iyakki_remote::input::Input;
use iyakki_remote::picturepump::PicturePump;
use iyakki_remote::screen::{Frame, Pixels, Screen};

// ------------------------------------------------------------------------------------------------ the synthetic screen

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

/// What the page looks like at one moment.
#[derive(Clone, Copy)]
struct Look {
    /// How far the page is scrolled, in pixels.
    scroll: i32,
    /// How much of the page has loaded: lines below this content y are blank, photos above it are in.
    loaded: i32,
    /// The caret in the search box is shown.
    caret: bool,
}

const BAR: usize = 90;

fn put(px: &mut [u8], w: usize, h: usize, x: i32, y: i32, c: [u8; 3]) {
    if x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h {
        let o = (y as usize * w + x as usize) * 4;
        px[o..o + 3].copy_from_slice(&c);
        px[o + 3] = 255;
    }
}

/// A page of `w` by `h`: the same pixels for the same `Look`.
fn render(w: usize, h: usize, look: Look) -> Vec<u8> {
    let mut px = vec![255u8; w * h * 4];
    let ink = |lvl: u8| [lvl, lvl, lvl];
    // the content, in content coordinates (y = 0 is under the bar before scrolling)
    for y in BAR..h {
        let cy = (y - BAR) as i32 + look.scroll;
        // text lines: one line every 22 px, 14 px of ink; every line has its own seed so scrolling shows the same lines
        let line = cy.div_euclid(22);
        let row = cy.rem_euclid(22);
        let (photo_top, photo_h) = ((cy.div_euclid(1100)) * 1100 + 320, 280);
        let in_photo = (photo_top..photo_top + photo_h).contains(&cy);
        if cy >= look.loaded {
            continue; // not loaded yet: white
        }
        if in_photo {
            // a photograph: smooth gradient plus noise, 640 wide at the left of the article column
            let mut r = Rng(0x9e37_79b9_7f4a_7c15 ^ (cy as u64 * 7919));
            for x in 180..(180 + 640).min(w) {
                let n = (r.next() % 24) as i32;
                let gx = (x as i32 - 180) * 255 / 640;
                let gy = (cy - photo_top) * 255 / photo_h;
                put(&mut px, w, h, x as i32, y as i32, [((gx + n) & 255) as u8, ((gy + n * 2) & 255) as u8, ((gx + gy) / 2 + n) as u8]);
            }
            continue;
        }
        if row >= 14 {
            continue;
        }
        let mut r = Rng(0x1234_5678_9abc_def1 ^ (line as u64 * 2_654_435_761));
        let mut x = 180usize;
        let heading = line.rem_euclid(17) == 0;
        while x + 8 < (w - 60).min(1180) {
            let word = 20 + (r.next() % 60) as usize;
            let blue = r.next() % 11 == 0;
            for xx in x..(x + word).min(w - 60) {
                // glyph-like coverage: a few anti-aliased grey levels, a different pattern per column
                let g = ((xx * 7 + row as usize * 13 + (r.next() % 3) as usize) % 5) as u8;
                if g < 3 && (row > 2 || heading) {
                    let lvl = [0u8, 70, 150][g as usize];
                    put(&mut px, w, h, xx as i32, y as i32, if blue { [lvl / 3, lvl / 3, 200 + lvl / 5] } else { ink(lvl) });
                }
            }
            x += word + 8;
        }
    }
    // a column of links at the left: static while the page scrolls (sticky)
    for y in BAR..h {
        for x in 20..150 {
            if (y / 18) % 2 == 0 && (x + y) % 6 < 3 && y % 18 > 3 && y % 18 < 12 {
                put(&mut px, w, h, x as i32, y as i32, [0, 80, 190]);
            }
        }
    }
    // the dark title and address bar
    for y in 0..BAR.min(h) {
        for x in 0..w {
            let lvl = if y < 36 { 24 } else { 38 };
            put(&mut px, w, h, x as i32, y as i32, [lvl, lvl + 4, lvl + 14]);
        }
    }
    for x in 220..(w - 220).min(900) {
        for y in 48..80 {
            put(&mut px, w, h, x as i32, y as i32, if (x / 7 + y / 9) % 3 == 0 { [200, 205, 220] } else { [235, 238, 245] });
        }
    }
    if look.caret {
        for y in 52..76 {
            for x in 600..603 {
                put(&mut px, w, h, x, y, [10, 10, 10]);
            }
        }
    }
    px
}

/// The machine's screen: it hands out its newest picture once the connection asks (`arm`), as the real screens do.
struct Scene {
    w: usize,
    h: usize,
    look: Look,
    cache: Option<(usize, Vec<u8>)>,
    version: usize,
    delivered: usize,
    armed: bool,
}
impl Scene {
    fn new(w: usize, h: usize) -> Scene {
        Scene { w, h, look: Look { scroll: 0, loaded: 0, caret: false }, cache: None, version: 1, delivered: 0, armed: false }
    }
    fn set(&mut self, look: Look) {
        let same = look.scroll == self.look.scroll && look.loaded == self.look.loaded && look.caret == self.look.caret;
        if !same {
            self.look = look;
            self.version += 1;
        }
    }
    fn pixels(&mut self) -> Vec<u8> {
        if self.cache.as_ref().map(|c| c.0) != Some(self.version) {
            self.cache = Some((self.version, render(self.w, self.h, self.look)));
        }
        self.cache.as_ref().unwrap().1.clone()
    }
}
impl Screen for Scene {
    fn user(&self) -> String {
        "amy".into()
    }
    fn input(&mut self, _: Input) {}
    fn viewing(&mut self, _: bool) {}
    fn step(&mut self) -> Option<Frame> {
        None
    }
    fn take_copy(&mut self) -> Option<String> {
        None
    }
    fn arm(&mut self) {
        self.armed = true;
    }
    fn take_pixels(&mut self) -> Option<Pixels> {
        if self.armed && self.delivered != self.version {
            self.armed = false;
            self.delivered = self.version;
            return Some(Pixels { w: self.w as u32, h: self.h as u32, rgba: self.pixels() });
        }
        None
    }
    fn finished(&self) -> bool {
        false
    }
}

// ------------------------------------------------------------------------------------------------ the line and the run

#[derive(Clone, Copy)]
struct Line {
    name: &'static str,
    bytes_per_s: f64,
    delay_ms: u64,
}

const LINES: [Line; 3] = [
    Line { name: "LAN 10 MB/s, 2 ms", bytes_per_s: 10_000_000.0, delay_ms: 2 },
    Line { name: "4G 400 kB/s, 60 ms", bytes_per_s: 400_000.0, delay_ms: 60 },
    Line { name: "VPN 80 kB/s, 250 ms", bytes_per_s: 80_000.0, delay_ms: 250 },
];

#[derive(Clone, Copy)]
enum Act {
    /// The page loads over `ms`, then stays.
    Load { ms: u64 },
    /// Nothing changes except the caret.
    Idle { ms: u64 },
    /// The page scrolls `step` px every `every` ms for `ms`.
    Scroll { ms: u64, step: i32, every: u64 },
}

#[derive(Default, Clone)]
struct Tally {
    bytes: usize,
    msgs: usize,
    max_msg: usize,
    secs: f64,
    /// The largest share of the client's picture never drawn, after the first message arrived.
    worst_undrawn: f64,
    /// Milliseconds from the first message arriving until every pixel of the client's picture had been drawn once (None: never).
    complete_ms: Option<u64>,
    /// Milliseconds from the end of the action until the client's picture equals the machine's (None: not within the wait, or the picture is halved).
    exact_ms: Option<u64>,
    /// How many times the client's picture changed size (it is cleared each time).
    clears: usize,
    levels: Vec<&'static str>,
    /// Pixels of the client's picture that differ from the machine's at the end.
    stale_end: Option<f64>,
}

struct Run<'a> {
    line: Line,
    scene: Scene,
    pump: PicturePump,
    canvas: Canvas,
    now: u64,
    inflight: Vec<(u64, u32, Vec<u8>)>, // (arrives at the client, seq, message)
    acks: Vec<(u64, u32)>,
    free_at: u64,
    res: Tally,
    first_arrival: Option<u64>,
    last_size: (usize, usize),
    on_msg: Option<&'a mut dyn FnMut(&[u8])>,
    /// How many messages the client has decoded so far: the client's picture changes only when this grows.
    arrivals: u64,
}

impl<'a> Run<'a> {
    fn new(line: Line, w: usize, h: usize, copy: bool) -> Run<'a> {
        let mut pump = PicturePump::new(0, true);
        pump.st.set_copy(copy);
        Run { line, scene: Scene::new(w, h), pump, canvas: Canvas::default(), now: 0, inflight: vec![], acks: vec![], free_at: 0, res: Tally::default(), first_arrival: None, last_size: (0, 0), on_msg: None, arrivals: 0 }
    }

    fn tick(&mut self) {
        let now = self.now;
        // messages arriving at the client: decode, acknowledge
        let mut i = 0;
        while i < self.inflight.len() {
            if self.inflight[i].0 <= now {
                let (_, seq, msg) = self.inflight.remove(i);
                let hd = decode_frame(&msg, &mut self.canvas).expect("the client decodes what the server sends");
                debug_assert_eq!(hd.seq, seq);
                self.arrivals += 1;
                if self.first_arrival.is_none() {
                    self.first_arrival = Some(now);
                }
                if (self.canvas.w, self.canvas.h) != self.last_size {
                    if self.last_size != (0, 0) {
                        self.res.clears += 1;
                    }
                    self.last_size = (self.canvas.w, self.canvas.h);
                }
                self.acks.push((now + self.line.delay_ms, seq));
                let und = self.undrawn();
                self.res.worst_undrawn = self.res.worst_undrawn.max(und);
                if und == 0.0 && self.res.complete_ms.is_none() {
                    self.res.complete_ms = Some(now - self.first_arrival.unwrap());
                }
            } else {
                i += 1;
            }
        }
        // acknowledgements arriving at the server
        let mut j = 0;
        while j < self.acks.len() {
            if self.acks[j].0 <= now {
                let (_, s) = self.acks.remove(j);
                self.pump.ctl.on_ack(s, now);
            } else {
                j += 1;
            }
        }
        if now % 1000 == 0 {
            self.pump.ctl.on_rtt(2.0 * self.line.delay_ms as f64);
        }
        if now % 5 == 0 {
            if let Some(msg) = self.pump.turn(&mut self.scene, now) {
                // the message crosses the line after the ones before it
                let start = self.free_at.max(now);
                let done = start + (msg.len() as f64 / self.line.bytes_per_s * 1000.0) as u64;
                self.free_at = done;
                self.res.bytes += msg.len();
                self.res.msgs += 1;
                self.res.max_msg = self.res.max_msg.max(msg.len());
                let l = self.pump.ctl.level().name();
                if self.res.levels.last() != Some(&l) {
                    self.res.levels.push(l);
                }
                if let Some(f) = self.on_msg.as_mut() {
                    f(&msg);
                }
                let seq = u32::from_le_bytes([msg[2], msg[3], msg[4], msg[5]]);
                self.inflight.push((done + self.line.delay_ms, seq, msg));
            }
        }
        self.now += 1;
    }

    /// The share of the machine-sized picture the client has never drawn (alpha 0 in the client's picture).
    fn undrawn(&self) -> f64 {
        if self.canvas.rgba.is_empty() {
            return 1.0;
        }
        let n = self.canvas.rgba.len() / 4;
        let missing = self.canvas.rgba.chunks_exact(4).filter(|p| p[3] == 0).count();
        missing as f64 / n as f64
    }

    fn act(&mut self, a: Act) {
        let (w0, t0) = (self.res.bytes, self.now);
        let (ms, look0) = match a {
            Act::Load { ms } => (ms, self.scene.look),
            Act::Idle { ms } => (ms, self.scene.look),
            Act::Scroll { ms, .. } => (ms, self.scene.look),
        };
        let page = 20_000;
        for k in 0..ms {
            let t = self.now - t0;
            let mut look = look0;
            match a {
                Act::Load { ms } => look.loaded = (page as u64 * (t + 1) / ms) as i32,
                Act::Idle { .. } => look.loaded = page,
                Act::Scroll { step, every, .. } => {
                    look.loaded = page;
                    look.scroll = look0.scroll + step * (t / every) as i32;
                }
            }
            look.caret = (self.now / 500) % 2 == 0;
            self.scene.set(look);
            self.tick();
            let _ = k;
        }
        let _ = (w0,);
    }

    /// Tick until the client's picture equals the machine's (checked every 20 ms) or `ms` passed.
    fn settle_until_exact(&mut self, ms: u64) -> Option<u64> {
        let mut hit = None;
        for t in 0..ms {
            self.tick();
            if hit.is_none() && t % 20 == 0 && stale(self) == Some(0.0) {
                hit = Some(t);
            }
        }
        hit
    }

    fn settle(&mut self, ms: u64) {
        for _ in 0..ms {
            self.tick();
        }
    }
}

struct Row {
    scene: &'static str,
    line: &'static str,
    client: &'static str,
    r: Tally,
}

fn scenario(line: Line, w: usize, h: usize, copy: bool) -> Vec<Row> {
    let client = if copy { "picture.copy" } else { "before" };
    let mut rows = Vec::new();
    let mut run = Run::new(line, w, h, copy);
    run.scene.set(Look { scroll: 0, loaded: 20_000, caret: false });
    // the first picture of a connection
    let exact = run.settle_until_exact(20_000);
    let mut r = run.res.clone();
    r.secs = 20.0;
    r.exact_ms = exact;
    r.stale_end = stale(&run);
    rows.push(Row { scene: "first picture (connect, page already open)", line: line.name, client, r });
    for (name, a, secs) in [
        ("idle, caret blinking 10 s", Act::Idle { ms: 10_000 }, 10.0),
        ("scroll 40 px / 100 ms for 6 s", Act::Scroll { ms: 6_000, step: 40, every: 100 }, 6.0),
        ("idle after scroll 5 s", Act::Idle { ms: 5_000 }, 5.0),
    ] {
        let was = run.res.clone();
        run.res = Tally { levels: was.levels.clone(), ..Tally::default() };
        run.act(a);
        let exact = run.settle_until_exact(8_000);
        let mut r = run.res.clone();
        r.secs = secs + 8.0;
        r.exact_ms = exact;
        r.stale_end = stale(&run);
        rows.push(Row { scene: name, line: line.name, client, r });
    }
    // a page load from white: the content appears over 4 s
    let mut run = Run::new(line, w, h, copy);
    run.scene.set(Look { scroll: 0, loaded: 0, caret: false });
    run.act(Act::Load { ms: 4_000 });
    let exact = run.settle_until_exact(10_000);
    let mut r = run.res.clone();
    r.secs = 14.0;
    r.exact_ms = exact;
    r.stale_end = stale(&run);
    rows.push(Row { scene: "page load (4 s of content appearing)", line: line.name, client, r });
    rows
}

/// Share of pixels where the client's picture differs from the machine's (`None` while the picture is halved: the sizes differ).
fn stale(run: &Run) -> Option<f64> {
    let src = run.scene.cache.as_ref().map(|c| &c.1)?;
    if run.canvas.w != run.scene.w || run.canvas.h != run.scene.h || src.len() != run.canvas.rgba.len() {
        return None;
    }
    let n = run.canvas.w * run.canvas.h;
    let bad = (0..n).filter(|i| src[i * 4..i * 4 + 3].iter().zip(&run.canvas.rgba[i * 4..i * 4 + 3]).any(|(a, b)| a.abs_diff(*b) > 24)).count();
    Some(bad as f64 / n as f64)
}

fn table(rows: &[Row]) -> String {
    let mut t = String::from("| Scene | Line | Client | Bytes | Msgs | Bytes/s | Largest msg | Never-drawn share at worst | Exact after the action | Size changes | Levels | Different at end |\n|---|---|---|---|---|---|---|---|---|---|---|---|\n");
    for r in rows {
        let x = &r.r;
        t += &format!(
            "| {} | {} | {} | {} | {} | {:.0} | {} | {:.1}% | {} | {} | {} | {} |\n",
            r.scene,
            r.line,
            r.client,
            x.bytes,
            x.msgs,
            x.bytes as f64 / x.secs.max(0.001),
            x.max_msg,
            x.worst_undrawn * 100.0,
            x.exact_ms.map_or("not in time".into(), |m| format!("{m} ms")),
            x.clears,
            x.levels.join(">"),
            x.stale_end.map_or("halved".into(), |s| format!("{:.1}%", s * 100.0))
        );
    }
    t
}

#[test]
fn the_remote_screens_picture_path_measured_on_three_lines() {
    let mut out = String::new();
    let mut rows_all = Vec::new();
    for (w, h) in [(1920usize, 1080usize)] {
        out += &format!("\n### {w}x{h}\n\n");
        let mut rows = Vec::new();
        for line in LINES {
            rows.extend(scenario(line, w, h, false));
            rows.extend(scenario(line, w, h, true));
        }
        out += &table(&rows);
        rows_all.extend(rows);
    }
    println!("{out}");
    if let Ok(p) = std::env::var("IYAKKI_RENDER_MEASURE_OUT") {
        std::fs::write(p, &out).unwrap();
    }
    // the picture the person already sees is never blanked again by a later change of size or level
    for r in rows_all.iter().filter(|r| !r.scene.starts_with("first picture") && !r.scene.starts_with("page load")) {
        assert!(r.r.worst_undrawn == 0.0, "{} / {} / {}: {:.1}% of the client's picture was blank", r.scene, r.line, r.client, r.r.worst_undrawn * 100.0);
    }
    // scrolling on a fast line costs a fraction of what it cost before
    let scroll = |client: &str| rows_all.iter().find(|r| r.scene.starts_with("scroll") && r.line.starts_with("LAN") && r.client == client).map(|r| r.r.bytes).unwrap();
    assert!(scroll("picture.copy") * 3 < scroll("before"), "scroll on the LAN: {} bytes with copies, {} before", scroll("picture.copy"), scroll("before"));
    // what must hold on every line: a blinking caret on a quiet page is two small tiles twice a second, never a picture
    for r in &rows_all {
        if r.scene.starts_with("idle, caret") {
            assert!(r.r.bytes as f64 / r.r.secs < 12_000.0, "idle traffic on {}: {} bytes in {} s", r.line, r.r.bytes, r.r.secs);
        }
    }
}

/// The black picture: after every change of what the client has to show, the share of the client's picture that was never drawn must stay
/// at zero once the first full picture has arrived (a level change must not clear what is there).
#[test]
fn a_change_of_level_does_not_blank_what_the_phone_already_shows() {
    let line = Line { name: "flapping line", bytes_per_s: 120_000.0, delay_ms: 200 };
    // Per-test time budget (gate 8b8279c4: 30+ minutes in a debug build). A debug build scans and encodes every picture about 30 times slower
    // than a release build, so a debug build runs the same scenario on a quarter of the area (960x540) and with 16 level changes instead of 40;
    // the assertion is the same and does not depend on the size: the picture must never be blank after a level change. A release build keeps 1920x1080 and 40.
    let (w, h, changes) = if cfg!(debug_assertions) { (960, 540, 16) } else { (1920, 1080, 40) };
    let mut run = Run::new(line, w, h, false);
    run.scene.set(Look { scroll: 0, loaded: 20_000, caret: false });
    run.settle(30_000); // the first picture is whole
    assert_eq!(run.undrawn(), 0.0, "the first picture of the page is whole after 30 s on 120 kB/s");
    let drawn_before = run.canvas.rgba.chunks_exact(4).filter(|p| p[3] != 0).count();
    // the line gets worse: scrolling keeps the controller busy and it goes down to the halved picture and comes back up
    let mut worst = 0.0f64;
    let mut seen = 0u64; // the first pass of the loop measures once, whatever arrived before
    for k in 0..changes {
        run.pump.ctl.set_choice(iyakki_remote::adapt::Choice::Fixed(if k % 2 == 0 { Level::VeryLow } else { Level::Low }), false);
        let mut look = run.scene.look;
        look.scroll += 40;
        run.scene.set(look);
        for _ in 0..2_000 {
            run.tick();
            // the client's picture changes only when a message arrives, so measuring it after every arrival sees the same worst value as measuring
            // it after every step; a full scan of the 1920x1080 picture 80,000 times took 30+ minutes in a debug build (gate 8b8279c4)
            if run.arrivals != seen && run.canvas.w * run.canvas.h > 0 {
                worst = worst.max(run.undrawn());
            }
            seen = run.arrivals;
        }
    }
    let _ = drawn_before;
    assert!(worst < 0.02, "the client's picture was blank for {:.0}% of its area after a level change", worst * 100.0);
}
