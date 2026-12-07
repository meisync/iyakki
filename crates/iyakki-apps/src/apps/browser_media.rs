//! Camera and microphone for pages in the full web engine, the screen feed and the permission box. The policy and the stored choices live in
//! `iyakki_chatrun::apps::browser_media` (F-SDK-1483) and are re-exported here.

use std::path::PathBuf;

use iyakki_webview::proto::media_kind::{CAMERA, SCREEN};

pub use iyakki_chatrun::apps::browser_media::*;
use crate::gfx::{Face, Gfx};
use crate::ui::{Event, MUTED, R, TEXT};
#[cfg(test)]
use crate::ui::Key;
#[cfg(test)]
use iyakki_webview::proto::media_kind::{DEVICE_LIST, MICROPHONE};

// ------------------------------------------------------------------------------------------------ screen share frames

/// The file a granted screen share is fed from: the shell writes its own screen into it (about 4 times a second, only while a share is
/// on) and the engine side reads it. 32-byte header, then `h` rows of `stride` bytes of RGBA:
/// `"IYSC"`, `u32 version (1)`, `u32 width`, `u32 height`, `u32 stride`, `u32 format (0 = RGBA)`, `u64 seq`, all little-endian.
/// `seq` is odd while a picture is being written and even when it is complete: a reader takes a picture only when it reads the same
/// even `seq` before and after copying. (docs/development/BROWSER-MEDIA-DEVICES.md, "Screen share")
pub struct ScreenFeed {
    file: std::fs::File,
    path: PathBuf,
    seq: u64,
}

pub const FEED_HEADER: usize = 32;

impl ScreenFeed {
    pub fn create(path: PathBuf) -> std::io::Result<ScreenFeed> {
        use std::os::unix::fs::OpenOptionsExt;
        let file = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(true).mode(0o600).open(&path)?;
        Ok(ScreenFeed { file, path, seq: 0 })
    }

    pub fn path(&self) -> &std::path::Path {
        &self.path
    }

    /// Write one picture (`rgba` is `w * h * 4` bytes). A wrong size is refused.
    pub fn write(&mut self, w: u32, h: u32, rgba: &[u8]) -> std::io::Result<()> {
        use std::os::unix::fs::FileExt;
        if w == 0 || h == 0 || rgba.len() != w as usize * h as usize * 4 {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "picture size does not match"));
        }
        let mut head = [0u8; FEED_HEADER];
        head[0..4].copy_from_slice(b"IYSC");
        head[4..8].copy_from_slice(&1u32.to_le_bytes());
        head[8..12].copy_from_slice(&w.to_le_bytes());
        head[12..16].copy_from_slice(&h.to_le_bytes());
        head[16..20].copy_from_slice(&(w * 4).to_le_bytes());
        self.seq += 1;
        head[24..32].copy_from_slice(&self.seq.to_le_bytes()); // odd: being written
        self.file.write_all_at(&head, 0)?;
        self.file.write_all_at(rgba, FEED_HEADER as u64)?;
        self.seq += 1;
        self.file.write_all_at(&self.seq.to_le_bytes(), 24)?; // even: complete
        Ok(())
    }
}

impl Drop for ScreenFeed {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Read the header of a feed file: `(width, height, seq)`; `None` when it is not a feed file.
pub fn read_feed_header(path: &std::path::Path) -> Option<(u32, u32, u64)> {
    let b = std::fs::read(path).ok()?;
    if b.len() < FEED_HEADER || &b[0..4] != b"IYSC" {
        return None;
    }
    let u = |o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap());
    Some((u(8), u(12), u64::from_le_bytes(b[24..32].try_into().unwrap())))
}

/// Where the shell should write its screen now (`Some` only while a screen share is on).
static FEED_PATH: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

pub fn set_feed_path(p: Option<PathBuf>) {
    if let Ok(mut g) = FEED_PATH.lock() {
        *g = p;
    }
}

pub fn feed_path() -> Option<PathBuf> {
    FEED_PATH.lock().ok().and_then(|g| g.clone())
}

/// A fresh file name for this process's share: in /dev/shm where it exists, else the temp folder.
pub fn new_feed_path() -> PathBuf {
    let dir = crate::host().shared_memory_dir();
    dir.join(format!("iyakki-screen-{}-{}.raw", std::process::id(), FEED_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)))
}

static FEED: std::sync::Mutex<Option<(ScreenFeed, std::time::Instant)>> = std::sync::Mutex::new(None);

/// Called after every picture the shell puts on its screen: while a screen share is on (`set_feed_path`), writes the screen into the feed
/// file at most 4 times a second; when none is on, closes the feed (and removes the file). Cheap when idle: one lock.
pub fn feed_screen(w: u32, h: u32, rgba: &[u8]) {
    let want = feed_path();
    let Ok(mut g) = FEED.lock() else { return };
    match (want, g.as_mut()) {
        (None, _) => *g = None,
        (Some(p), cur) if cur.as_ref().map_or(true, |(f, _)| f.path() != p) => {
            *g = ScreenFeed::create(p).ok().map(|f| (f, std::time::Instant::now() - std::time::Duration::from_secs(1)));
        }
        _ => {}
    }
    if let Some((f, last)) = g.as_mut() {
        if last.elapsed() >= std::time::Duration::from_millis(250) && f.write(w, h, rgba).is_ok() {
            *last = std::time::Instant::now();
        }
    }
}

static FEED_COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// A question on the screen: one kind of one request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    pub id: u32,
    /// Everything the request wants.
    pub kinds: u8,
    /// The one kind this question is about.
    pub asking: u8,
    /// The kinds already answered "this time only" in this request.
    pub granted: u8,
    pub origin: String,
    pub host: String,
}

impl Ask {
    pub fn new(id: u32, kinds: u8, asking: u8, granted: u8, origin: &str) -> Ask {
        Ask { id, kinds, asking, granted, origin: origin.to_string(), host: secure_host(origin).unwrap_or_default() }
    }

    pub fn is_screen(&self) -> bool {
        self.asking == SCREEN
    }

    pub fn question(&self) -> String {
        if self.is_screen() {
            format!("Allow {} to share your screen?", self.host)
        } else {
            format!("Allow {} to use your {}?", self.host, kinds_words(self.asking))
        }
    }
}

/// Draw the question over `area`; the buttons send the `Event::Tab(TAB_*)` ids.
/// `device` is the line of the chooser for the kind asked (`Some` for a camera or microphone question); `device_open` is whether its list is open.
pub fn render(g: &mut Gfx, area: R, s: f32, ask: &Ask, device: Option<&str>, device_open: bool) {
    let mic = device;
    let mic_open = device_open;
    let accent = if ask.is_screen() { iyakki_uikit::legacy_ink::SHARE_RED } else { iyakki_uikit::legacy_ink::SHARE_ORANGE };
    // the microphone question has one more row: which microphone (the same choice as the Voice tile)
    let extra = if mic.is_some() { 48.0 * s } else { 0.0 };
    let p = crate::fx::modal(g, area, s, 640.0 * s, 250.0 * s + extra, accent, ask.is_screen());
    for (i, l) in g.wrap(18.0 * s, &ask.question(), Face::Bold, p.w - 48.0 * s).into_iter().take(2).enumerate() {
        g.text(p.x + 24.0 * s, p.y + 24.0 * s + i as f32 * 26.0 * s, 18.0 * s, TEXT, &l, Face::Bold);
    }
    let note = if ask.is_screen() {
        "The page will see everything on this screen, in every tile, until you stop it. It is asked every time: nothing is remembered except Block."
    } else {
        "The page can then see and hear through it until you leave the site or block it. You can change this later in Settings."
    };
    for (i, l) in g.wrap(14.0 * s, note, Face::Sans, p.w - 48.0 * s).into_iter().take(3).enumerate() {
        g.text(p.x + 24.0 * s, p.y + 82.0 * s + i as f32 * 20.0 * s, 14.0 * s, MUTED, &l, Face::Sans);
    }
    if let Some(label) = mic {
        let y = p.y + 150.0 * s;
        let (lab, tab, what) = if ask.asking == CAMERA { ("Camera  (C)", TAB_CAM, "camera") } else { ("Microphone  (M)", TAB_MIC, "microphone") };
        g.text(p.x + 24.0 * s, y + 6.0 * s, 14.0 * s, MUTED, lab, Face::Sans);
        let lx = p.x + 24.0 * s + g.text_width(14.0 * s, lab, Face::Sans) + 12.0 * s;
        let w = (p.x + p.w - 24.0 * s - lx).max(120.0 * s);
        super::widgets::select_box(g, lx, y, w, s, label, mic_open, accent, Event::Tab(tab), what);
    }
    let grey = iyakki_uikit::legacy_ink::MUTE_GREY;
    let (mut x, y) = (p.x + 24.0 * s, p.y + p.h - 90.0 * s);
    if ask.is_screen() {
        g.button(x, y, 14.0 * s, "1  Share this time only", accent, Event::Tab(TAB_ONCE));
        let y = y + 40.0 * s;
        let mut x = p.x + 24.0 * s;
        x += g.button(x, y, 14.0 * s, "4  Block this site", crate::ui::ERR, Event::Tab(TAB_BLOCK)) + 10.0 * s;
        g.button(x, y, 14.0 * s, "Not now (Esc)", grey, Event::Tab(TAB_NOT_NOW));
        return;
    }
    x += g.button(x, y, 14.0 * s, "1  Allow once", accent, Event::Tab(TAB_ONCE)) + 10.0 * s;
    g.button(x, y, 14.0 * s, "2  Allow while this site is open", accent, Event::Tab(TAB_WHILE_OPEN));
    let y = y + 40.0 * s;
    let mut x = p.x + 24.0 * s;
    x += g.button(x, y, 14.0 * s, "3  Always allow this site", grey, Event::Tab(TAB_ALWAYS)) + 10.0 * s;
    x += g.button(x, y, 14.0 * s, "4  Block this site", crate::ui::ERR, Event::Tab(TAB_BLOCK)) + 10.0 * s;
    g.button(x, y, 14.0 * s, "Not now (Esc)", grey, Event::Tab(TAB_NOT_NOW));
}

#[cfg(test)]
mod tests {
    use super::*;

    const MEET: &str = "https://meet.example/room";

    #[test]
    fn a_site_remembers_its_devices_only_when_always_allowed_and_forgetting_the_site_forgets_them() {
        let mut m = MediaPerms::default();
        m.set_site_device("meet.example", CAMERA, "USB Cam: x");
        assert_eq!(m.site_device("meet.example", CAMERA), "", "a site that is not allowed always remembers nothing");
        m.apply(MEET, CAMERA, Answer::Always);
        m.apply(MEET, MICROPHONE, Answer::Once);
        m.set_site_device("meet.example", CAMERA, "USB Cam: x");
        m.set_site_device("meet.example", MICROPHONE, "plughw:1,0");
        assert_eq!(m.site_device("MEET.example", CAMERA), "USB Cam: x", "host names are case-insensitive");
        assert_eq!(m.site_device("meet.example", MICROPHONE), "", "a microphone that was allowed only once is not remembered");
        assert_eq!(m.site_device("meet.example", SCREEN), "");
        let back = MediaPerms::from_json(&m.to_json().to_string());
        assert_eq!(back.site_device("meet.example", CAMERA), "USB Cam: x", "saved and reloaded");
        // a device name with control characters or a huge one is refused
        let mut n = MediaPerms::default();
        n.apply(MEET, CAMERA, Answer::Always);
        n.set_site_device("meet.example", CAMERA, "bad\u{7}name");
        n.set_site_device("meet.example", CAMERA, &"x".repeat(500));
        assert_eq!(n.site_device("meet.example", CAMERA), "");
        // a block takes the allow, and the device with it, when the file is read again
        m.apply(MEET, CAMERA, Answer::Block);
        assert_eq!(MediaPerms::from_json(&m.to_json().to_string()).site_device("meet.example", CAMERA), "");
        m.apply(MEET, CAMERA, Answer::Always);
        m.set_site_device("meet.example", CAMERA, "USB Cam: x");
        m.revoke("meet.example");
        assert_eq!(m.site_device("meet.example", CAMERA), "");
    }

    #[test]
    fn insecure_and_background_requests_are_denied_without_a_question() {
        let m = MediaPerms::default();
        assert!(matches!(m.decide("http://meet.example/", MICROPHONE, true, 0), Decision::Deny(_)));
        assert!(matches!(m.decide("file:///tmp/a.html", CAMERA, true, 0), Decision::Deny(_)));
        assert!(matches!(m.decide("about:blank", CAMERA, true, 0), Decision::Deny(_)));
        assert!(matches!(m.decide(MEET, CAMERA, false, 0), Decision::Deny(_)), "a background tab never gets a device");
        assert!(matches!(m.decide(MEET, SCREEN, false, 0), Decision::Deny(_)));
        assert_eq!(m.decide("http://localhost:8080/", CAMERA, true, 0), Decision::Ask(CAMERA), "the machine itself counts as secure");
        assert!(matches!(m.decide(MEET, 0, true, 0), Decision::Deny(_)));
    }

    #[test]
    fn each_kind_is_asked_by_itself_in_a_fixed_order() {
        let m = MediaPerms::default();
        let all = MICROPHONE | CAMERA | SCREEN;
        assert_eq!(m.decide(MEET, all, true, 0), Decision::Ask(MICROPHONE));
        assert_eq!(m.decide(MEET, all, true, MICROPHONE), Decision::Ask(CAMERA));
        assert_eq!(m.decide(MEET, all, true, MICROPHONE | CAMERA), Decision::Ask(SCREEN));
        assert_eq!(m.decide(MEET, all, true, all), Decision::Allow);
        assert_eq!(m.decide(MEET, CAMERA | MICROPHONE, true, MICROPHONE | CAMERA), Decision::Allow);
    }

    #[test]
    fn answers_are_remembered_as_the_person_chose() {
        let mut m = MediaPerms::default();
        assert!(m.apply(MEET, CAMERA, Answer::Once));
        assert_eq!(m.decide(MEET, CAMERA, true, 0), Decision::Ask(CAMERA), "once does not remember");
        assert!(m.apply(MEET, CAMERA, Answer::WhileOpen));
        assert_eq!(m.decide(MEET, CAMERA, true, 0), Decision::Allow);
        assert_eq!(m.decide(MEET, CAMERA | MICROPHONE, true, 0), Decision::Ask(MICROPHONE), "only the device that was allowed");
        assert_eq!(m.decide(MEET, DEVICE_LIST, true, 0), Decision::Allow, "names are shown to a site that has a device");
        m.page_moved("other.example");
        assert_eq!(m.decide(MEET, CAMERA, true, 0), Decision::Ask(CAMERA), "leaving the site ends 'while open'");
        assert!(matches!(m.decide(MEET, DEVICE_LIST, true, 0), Decision::Deny(_)));
        assert!(m.apply(MEET, MICROPHONE, Answer::Always));
        m.page_moved("other.example");
        assert_eq!(m.decide(MEET, MICROPHONE, true, 0), Decision::Allow);
        assert!(!m.apply(MEET, MICROPHONE, Answer::Block));
        assert!(matches!(m.decide(MEET, MICROPHONE, true, 0), Decision::Deny("blocked by the person")));
        assert!(matches!(m.decide(MEET, CAMERA | MICROPHONE, true, 0), Decision::Deny(_)));
        assert!(!m.apply(MEET, CAMERA, Answer::NotNow));
        assert_eq!(m.decide(MEET, CAMERA, true, 0), Decision::Ask(CAMERA), "not now remembers nothing");
        m.revoke("MEET.example");
        assert_eq!(m.decide(MEET, MICROPHONE, true, 0), Decision::Ask(MICROPHONE), "removing a site in Settings makes it ask again");
        assert!(m.list().is_empty());
    }

    #[test]
    fn a_screen_share_is_asked_every_time_and_only_block_is_remembered() {
        let mut m = MediaPerms::default();
        assert_eq!(m.decide(MEET, SCREEN, true, 0), Decision::Ask(SCREEN));
        // even if somebody offered 'always' or 'while open', nothing is kept
        assert!(m.apply(MEET, SCREEN, Answer::Always));
        assert!(m.apply(MEET, SCREEN, Answer::WhileOpen));
        assert!(m.apply(MEET, SCREEN, Answer::Once));
        assert_eq!(m.decide(MEET, SCREEN, true, 0), Decision::Ask(SCREEN));
        assert!(m.list().is_empty());
        // a camera allowed for ever does not make the screen allowed
        m.apply(MEET, CAMERA, Answer::Always);
        assert_eq!(m.decide(MEET, CAMERA | SCREEN, true, 0), Decision::Ask(SCREEN));
        // and the screen's own block is remembered, apart from the camera's allow
        assert!(!m.apply(MEET, SCREEN, Answer::Block));
        assert!(matches!(m.decide(MEET, SCREEN, true, 0), Decision::Deny("blocked by the person")));
        assert_eq!(m.decide(MEET, CAMERA, true, 0), Decision::Allow);
        assert_eq!(m.list(), vec![("meet.example".to_string(), "camera allowed, screen blocked".to_string())]);
        // a file that claims a remembered screen allow is read as no allow
        let back = MediaPerms::from_json(r#"{"sites":{"x.example":{"allow":7,"block":0}}}"#);
        assert_eq!(back.decide("https://x.example/", SCREEN, true, 0), Decision::Ask(SCREEN));
        assert_eq!(back.list(), vec![("x.example".to_string(), "camera and microphone allowed".to_string())]);
    }

    #[test]
    fn the_store_round_trips_ignores_junk_and_drops_session_allowances() {
        let mut m = MediaPerms::default();
        m.apply(MEET, CAMERA, Answer::Always);
        m.apply("https://b.example/", MICROPHONE, Answer::Block);
        m.apply("https://c.example/", CAMERA, Answer::WhileOpen);
        let back = MediaPerms::from_json(&m.to_json().to_string());
        assert_eq!(back.list(), vec![("b.example".to_string(), "microphone blocked".to_string()), ("meet.example".to_string(), "camera allowed".to_string())]);
        assert_eq!(back.decide("https://c.example/", CAMERA, true, 0), Decision::Ask(CAMERA), "session allowances are not saved");
        let junk = MediaPerms::from_json(r#"{"sites":{"bad host!":{"allow":3},"ok.example":{"allow":3,"block":1},"":{"allow":1}}}"#);
        assert_eq!(junk.list(), vec![("ok.example".to_string(), "camera allowed, microphone blocked".to_string())], "a bit that is both allowed and blocked is blocked");
        assert_eq!(MediaPerms::from_json("not json"), MediaPerms::default());
    }

    #[test]
    fn the_screen_feed_writes_a_complete_picture_with_an_even_sequence_and_removes_its_file() {
        let path = new_feed_path();
        let mut f = ScreenFeed::create(path.clone()).unwrap();
        let px: Vec<u8> = (0..4 * 3 * 4).map(|i| i as u8).collect();
        f.write(4, 3, &px).unwrap();
        assert_eq!(read_feed_header(&path), Some((4, 3, 2)));
        f.write(4, 3, &px).unwrap();
        assert_eq!(read_feed_header(&path), Some((4, 3, 4)), "two writes per picture: odd while writing, even when done");
        let raw = std::fs::read(&path).unwrap();
        assert_eq!(&raw[FEED_HEADER..], &px[..]);
        assert!(f.write(4, 3, &px[1..]).is_err() && f.write(0, 3, &[]).is_err());
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&path).unwrap().permissions()) & 0o777, 0o600);
        drop(f);
        assert!(!path.exists());
    }

    /// Compile one of the helper's check programs (dist/webview/wpe-helper/*-check.c) with the host's C compiler.
    fn compile_check(tag: &str, file: &str) -> Option<(std::path::PathBuf, std::path::PathBuf)> {
        let cc = ["cc", "gcc", "clang"].iter().find(|c| std::process::Command::new(c).arg("--version").output().is_ok_and(|o| o.status.success()))?;
        let dir = std::env::temp_dir().join(format!("iyakki-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dist/webview/wpe-helper").join(file);
        let exe = dir.join("check");
        let out = std::process::Command::new(cc).args(["-std=gnu11", "-Wall", "-Wextra", "-Werror", "-o"]).arg(&exe).arg(&src).output().unwrap();
        assert!(out.status.success(), "{file} does not compile: {}", String::from_utf8_lossy(&out.stderr));
        Some((dir, exe))
    }

    #[test]
    fn the_helpers_feed_reader_reads_what_the_shells_writer_wrote_and_refuses_half_pictures_and_other_files() {
        let (dir, exe) = compile_check("feedc", "feed-check.c").expect("a C compiler");
        let path = dir.join("feed.raw");
        let run = |after: u64| String::from_utf8_lossy(&std::process::Command::new(&exe).arg(&path).arg(after.to_string()).output().unwrap().stdout).trim().to_string();
        assert_eq!(run(0), "none", "no file yet");
        let mut f = ScreenFeed::create(path.clone()).unwrap();
        assert_eq!(run(0), "none", "an empty file is no picture");
        let px: Vec<u8> = (0..5 * 3 * 4).map(|i| (i * 7) as u8).collect();
        let sum: u32 = px.iter().map(|b| *b as u32).sum();
        f.write(5, 3, &px).unwrap();
        assert_eq!(run(0), format!("ok 5 3 2 {sum}"), "the first complete picture, seq 2");
        assert_eq!(run(2), "none", "the same picture is not taken twice");
        f.write(5, 3, &px).unwrap();
        assert_eq!(run(2), format!("ok 5 3 4 {sum}"));
        // a picture that is being written (odd seq) is never taken: patch the seq of a copy
        let mut raw = std::fs::read(&path).unwrap();
        raw[24..32].copy_from_slice(&5u64.to_le_bytes());
        std::fs::write(&path, &raw).unwrap();
        assert_eq!(run(0), "none", "odd seq: a half-written picture");
        // not a feed file, a wrong version, a size that does not fit the file, a stride that is not width*4, a huge size
        let mut bad = std::fs::read(&path).unwrap();
        bad[24..32].copy_from_slice(&6u64.to_le_bytes());
        let put = |name: &str, f: &dyn Fn(&mut Vec<u8>)| {
            let mut b = bad.clone();
            f(&mut b);
            std::fs::write(&path, &b).unwrap();
            assert_eq!(run(0), "none", "{name}");
        };
        put("magic", &|b| b[0] = b'X');
        put("version", &|b| b[4] = 2);
        put("format", &|b| b[20] = 1);
        put("stride", &|b| b[16] = 9);
        put("cut short", &|b| b.truncate(40));
        put("huge", &|b| b[8..12].copy_from_slice(&100_000u32.to_le_bytes()));
        put("zero", &|b| b[8..12].copy_from_slice(&0u32.to_le_bytes()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_portals_object_paths_follow_the_specification_and_a_start_needs_a_feed() {
        let (dir, exe) = compile_check("portalc", "portal-check.c").expect("a C compiler");
        let run = |args: &[&str]| String::from_utf8_lossy(&std::process::Command::new(&exe).args(args).output().unwrap().stdout).trim().to_string();
        assert_eq!(run(&["request", ":1.42", "tok_1"]), "/org/freedesktop/portal/desktop/request/1_42/tok_1");
        assert_eq!(run(&["session", ":1.7", "iyakki_session"]), "/org/freedesktop/portal/desktop/session/1_7/iyakki_session");
        for (sender, token) in [("1.42", "t"), (":1.42", "a/b"), (":1.42", ""), (":1.4/2", "t"), (":", "t"), (":1.42", &"x".repeat(65)[..])] {
            assert_eq!(run(&["request", sender, token]), "refused", "{sender} {token}");
        }
        assert_eq!(run(&["start", "/dev/shm/iyakki-screen-1-0.raw"]), "may");
        assert_eq!(run(&["start", ""]), "may not", "without a feed from the shell the portal says ended");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn keys_buttons_words_and_the_indicator() {
        for (k, a) in [('1', Answer::Once), ('2', Answer::WhileOpen), ('3', Answer::Always), ('4', Answer::Block)] {
            assert_eq!(answer_for_key(&Key::Char(k), false), Some(a));
        }
        assert_eq!(answer_for_key(&Key::Esc, false), Some(Answer::NotNow));
        assert_eq!(answer_for_key(&Key::Char('y'), false), None);
        assert_eq!([Key::Char('1'), Key::Char('2'), Key::Char('3'), Key::Char('4'), Key::Esc].map(|k| answer_for_key(&k, true)), [Some(Answer::Once), None, None, Some(Answer::Block), Some(Answer::NotNow)], "no 'while open' or 'always' for the screen");
        assert_eq!([TAB_ONCE, TAB_WHILE_OPEN, TAB_ALWAYS, TAB_BLOCK, TAB_NOT_NOW].map(answer_for_tab), [Some(Answer::Once), Some(Answer::WhileOpen), Some(Answer::Always), Some(Answer::Block), Some(Answer::NotNow)]);
        assert_eq!(kinds_words(CAMERA | MICROPHONE | SCREEN), "camera, microphone and screen");
        assert_eq!(kinds_words(SCREEN), "screen");
        let ask = Ask::new(4, CAMERA | MICROPHONE, CAMERA, 0, MEET);
        assert_eq!(ask.question(), "Allow meet.example to use your camera?");
        let mut g = Gfx::new(1000, 700);
        render(&mut g, R::new(0.0, 0.0, 1000.0, 700.0), 1.0, &ask, None, false);
        for t in [TAB_ONCE, TAB_WHILE_OPEN, TAB_ALWAYS, TAB_BLOCK, TAB_NOT_NOW] {
            assert!(g.hits.iter().any(|h| h.ev == Event::Tab(t)), "button {t}");
        }
        let shot = Ask::new(5, SCREEN, SCREEN, 0, MEET);
        assert_eq!(shot.question(), "Allow meet.example to share your screen?");
        let mut g = Gfx::new(1000, 700);
        render(&mut g, R::new(0.0, 0.0, 1000.0, 700.0), 1.0, &shot, None, false);
        assert!(g.hits.iter().any(|h| h.ev == Event::Tab(TAB_ONCE)) && g.hits.iter().any(|h| h.ev == Event::Tab(TAB_BLOCK)) && g.hits.iter().any(|h| h.ev == Event::Tab(TAB_NOT_NOW)));
        assert!(!g.hits.iter().any(|h| h.ev == Event::Tab(TAB_ALWAYS) || h.ev == Event::Tab(TAB_WHILE_OPEN)), "the screen offers neither 'always' nor 'while open'");
        assert_eq!(indicator(CAMERA).as_deref(), Some("Camera on"));
        assert_eq!(indicator(CAMERA | MICROPHONE).as_deref(), Some("Camera + microphone on"));
        assert_eq!(indicator(SCREEN).as_deref(), Some("Screen on"));
        assert_eq!(indicator(MICROPHONE | SCREEN).as_deref(), Some("Microphone + screen on"));
        assert_eq!(indicator(0), None);
    }
}
