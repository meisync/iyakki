//! What the Browser tile needs of an engine ([`View`]), whoever runs the helper: the tile's own process ([`WebView`], the dev thread and the
//! old non-split build) or the core, which serves the same surface over the UI socket (`iyakki-ui-rpc`, `docs/development/WEB-ENGINE-SERVED-PLAN.md`).
//! Also the pieces both ends of that socket share: the event of a helper message ([`event_of`]) and its inverse ([`message_of`]), and a small
//! base64 for the picture and the messages. No dependencies.

use crate::client::{Event, WebView};
use crate::proto::{FromHelper, Rect, ToHelper, VERSION};

/// What the engine's own processes hold: the best state among their playback streams (F-SDK-1800: read by the process that owns the helper, told in words).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SoundEngine {
    /// No stream at all.
    #[default]
    Closed,
    /// A stream is open but not running.
    Idle,
    Running,
}

/// A program that is not the engine and holds a playback stream: its name and whether it plays, never a process id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SoundHolder {
    pub name: String,
    pub running: bool,
}

/// One look at the speaker of one page, by the process that owns the helper (F-SDK-1800).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SoundLook {
    pub engine: SoundEngine,
    pub holder: Option<SoundHolder>,
}

/// How the core reads the sound streams of a helper it owns and ends an idle program that holds the speaker (held by the session the core starts).
pub trait SoundAccess: Send + Sync {
    fn look(&self, helper: u32, playing: bool) -> SoundLook;
    /// End the idle program that holds the speaker (it is found again here, never named by the caller); false when there is none or it plays.
    fn end_holder(&self, helper: u32) -> bool;
    /// End the program that PLAYS on the speaker of this helper, the one the person was asked about ("Stop it?", F-SDK-3203): it is found again here
    /// and must still be playing and still have this name (the caller never names a process); the sentence to show, or why not.
    fn stop_playing_holder(&self, _helper: u32, _name: &str) -> Result<String, String> {
        Err("unavailable: this core does not stop another program".into())
    }
}

/// The surface of one engine session the tile uses. `send` queues a protocol message (false when the engine is gone), `poll` returns what happened
/// since the last call (frames are applied to [`View::pixels`] first and announced as `Event::Frame`).
pub trait View: Send {
    fn send(&mut self, m: ToHelper) -> bool;
    fn poll(&mut self) -> Vec<Event>;
    /// The latest picture: BGRA, premultiplied, rows of `width * 4` bytes.
    fn pixels(&self) -> &[u8];
    fn frame_size(&self) -> (u32, u32);
    /// The part of the picture that changed since the last call.
    fn take_dirty(&mut self) -> Option<Rect>;
    /// The size last asked for (after clamping).
    fn size_wanted(&self) -> (u32, u32);
    /// The helper's process id when this process started it (the sound doctor reads its streams); `None` when the core runs it.
    fn pid(&self) -> Option<u32>;
    /// The shared pixel file when this process made it (a test reads it); empty when the core owns it.
    fn shm_path(&self) -> std::path::PathBuf;
    /// Sentences about how this session was started that the person should be told (for example that ad blocking is not applied, or that the page
    /// draws in software). Empty when there is nothing to say. Read once after the start.
    fn notes(&self) -> Vec<String> {
        Vec::new()
    }
    /// How the picture reaches this end: `local` (this process runs the helper), `fast` (a memory file passed over the socket) or `slow` (base64 in
    /// the calls; the fallback, said loudly when it is used).
    fn frame_path(&self) -> &'static str {
        "local"
    }
    /// The page's sound streams as the process that owns the helper reads them (F-SDK-1800); `None` when this end owns the helper itself (it reads them
    /// with [`View::pid`]) or the core cannot say.
    fn sound_look(&mut self, _playing: bool) -> Option<SoundLook> {
        None
    }
    /// Ask the process that owns the helper to end the idle program that holds the speaker; false when nothing was ended.
    fn sound_end_holder(&mut self) -> bool {
        false
    }
    /// The answer "Stop it" to the question about a program that plays on the speaker of this page: the process that owns the helper finds the program
    /// again by its name, ends it only while it still plays, and says what happened (F-SDK-3203). An error when this end owns the helper itself.
    fn sound_stop_holder(&mut self, _name: &str) -> Result<String, String> {
        Err("unavailable: the helper of this page is not the core's".into())
    }
}

/// A session with sentences about its start, a hook that sees every event and a hook that runs when it ends (the core counts open pages and
/// remembers the engine's name from these; `docs/development/WEB-ENGINE-SERVED-PLAN.md`).
pub struct Noted {
    inner: Box<dyn View>,
    notes: Vec<String>,
    on_event: Option<Box<dyn FnMut(&Event) + Send>>,
    on_end: Option<Box<dyn FnOnce() + Send>>,
    sound: Option<std::sync::Arc<dyn SoundAccess>>,
}

impl Noted {
    pub fn new(inner: Box<dyn View>, notes: Vec<String>) -> Noted {
        Noted { inner, notes, on_event: None, on_end: None, sound: None }
    }
    /// How the sound streams of the helper are read and an idle holder ended (the core's sessions have it; F-SDK-1800).
    pub fn with_sound(mut self, s: std::sync::Arc<dyn SoundAccess>) -> Noted {
        self.sound = Some(s);
        self
    }
    pub fn on_event(mut self, f: impl FnMut(&Event) + Send + 'static) -> Noted {
        self.on_event = Some(Box::new(f));
        self
    }
    pub fn on_end(mut self, f: impl FnOnce() + Send + 'static) -> Noted {
        self.on_end = Some(Box::new(f));
        self
    }
}

impl Drop for Noted {
    fn drop(&mut self) {
        if let Some(f) = self.on_end.take() {
            f();
        }
    }
}

impl View for Noted {
    fn send(&mut self, m: ToHelper) -> bool {
        self.inner.send(m)
    }
    fn poll(&mut self) -> Vec<Event> {
        let ev = self.inner.poll();
        if let Some(f) = self.on_event.as_mut() {
            for e in &ev {
                f(e);
            }
        }
        ev
    }
    fn pixels(&self) -> &[u8] {
        self.inner.pixels()
    }
    fn frame_size(&self) -> (u32, u32) {
        self.inner.frame_size()
    }
    fn take_dirty(&mut self) -> Option<Rect> {
        self.inner.take_dirty()
    }
    fn size_wanted(&self) -> (u32, u32) {
        self.inner.size_wanted()
    }
    fn pid(&self) -> Option<u32> {
        self.inner.pid()
    }
    fn shm_path(&self) -> std::path::PathBuf {
        self.inner.shm_path()
    }
    fn notes(&self) -> Vec<String> {
        let mut n = self.notes.clone();
        n.extend(self.inner.notes());
        n
    }
    fn frame_path(&self) -> &'static str {
        self.inner.frame_path()
    }
    fn sound_look(&mut self, playing: bool) -> Option<SoundLook> {
        let (s, pid) = (self.sound.as_ref()?, self.inner.pid()?);
        Some(s.look(pid, playing))
    }
    fn sound_end_holder(&mut self) -> bool {
        match (self.sound.as_ref(), self.inner.pid()) {
            (Some(s), Some(pid)) => s.end_holder(pid),
            _ => false,
        }
    }
    fn sound_stop_holder(&mut self, name: &str) -> Result<String, String> {
        match (self.sound.as_ref(), self.inner.pid()) {
            (Some(s), Some(pid)) => s.stop_playing_holder(pid, name),
            _ => Err("the core cannot read the speaker of this page".into()),
        }
    }
}

impl View for WebView {
    fn send(&mut self, m: ToHelper) -> bool {
        WebView::send(self, m)
    }
    fn poll(&mut self) -> Vec<Event> {
        WebView::poll(self)
    }
    fn pixels(&self) -> &[u8] {
        WebView::pixels(self)
    }
    fn frame_size(&self) -> (u32, u32) {
        WebView::frame_size(self)
    }
    fn take_dirty(&mut self) -> Option<Rect> {
        WebView::take_dirty(self)
    }
    fn size_wanted(&self) -> (u32, u32) {
        WebView::size_wanted(self)
    }
    fn pid(&self) -> Option<u32> {
        WebView::pid(self)
    }
    fn shm_path(&self) -> std::path::PathBuf {
        WebView::shm_path(self).to_path_buf()
    }
}

/// The event a helper message becomes (`Frame` is never an event of its own: the client turns it into the picture).
pub fn event_of(m: FromHelper) -> Option<Event> {
    Some(match m {
        FromHelper::Ready { engine, engine_version, .. } => Event::Ready { engine, version: engine_version },
        FromHelper::Frame { .. } => return None,
        FromHelper::Title(s) => Event::Title(s),
        FromHelper::Url(s) => Event::Url(s),
        FromHelper::Loading { loading, progress } => Event::Loading { loading, progress },
        FromHelper::History { can_back, can_forward } => Event::History { can_back, can_forward },
        FromHelper::Cursor(k) => Event::Cursor(k),
        FromHelper::Download { url, name } => Event::Download { url, name },
        FromHelper::Clipboard(s) => Event::Clipboard(s),
        FromHelper::ScriptResult { id, ok, json } => Event::ScriptResult { id, ok, json },
        FromHelper::Fullscreen(on) => Event::Fullscreen(on),
        FromHelper::AudioPlaying(on) => Event::AudioPlaying(on),
        FromHelper::MediaUnsupported(s) => Event::MediaUnsupported(s),
        FromHelper::DevEvent(s) => Event::DevEvent(s),
        FromHelper::PermissionRequest { id, kinds, origin } => Event::PermissionRequest { id, kinds, origin },
        FromHelper::CaptureState(k) => Event::CaptureState(k),
        FromHelper::ResponseHeaders { url, status, headers } => Event::ResponseHeaders { url, status, headers },
        FromHelper::NavigationBlocked(s) => Event::NavigationBlocked(s),
        FromHelper::KeySystem(s) => Event::KeySystem(s),
        FromHelper::PageMeta { manifest_url, manifest, icon } => Event::PageMeta { manifest_url, manifest, icon },
        FromHelper::PageAccess(s) => Event::PageAccess(s),
        FromHelper::Crashed(s) => Event::Crashed(s),
        FromHelper::Log(s) => Event::Log(s),
    })
}

/// The helper message an event travels as over the socket (the inverse of [`event_of`]). `Frame` (the picture has its own part of the answer) and
/// `Exited` (told once, as its own field) have none.
pub fn message_of(e: &Event) -> Option<FromHelper> {
    Some(match e.clone() {
        Event::Ready { engine, version } => FromHelper::Ready { version: VERSION, engine, engine_version: version },
        Event::Frame | Event::Exited(_) => return None,
        Event::Title(s) => FromHelper::Title(s),
        Event::Url(s) => FromHelper::Url(s),
        Event::Loading { loading, progress } => FromHelper::Loading { loading, progress },
        Event::History { can_back, can_forward } => FromHelper::History { can_back, can_forward },
        Event::Cursor(k) => FromHelper::Cursor(k),
        Event::Download { url, name } => FromHelper::Download { url, name },
        Event::Clipboard(s) => FromHelper::Clipboard(s),
        Event::ScriptResult { id, ok, json } => FromHelper::ScriptResult { id, ok, json },
        Event::Fullscreen(on) => FromHelper::Fullscreen(on),
        Event::AudioPlaying(on) => FromHelper::AudioPlaying(on),
        Event::MediaUnsupported(s) => FromHelper::MediaUnsupported(s),
        Event::DevEvent(s) => FromHelper::DevEvent(s),
        Event::PermissionRequest { id, kinds, origin } => FromHelper::PermissionRequest { id, kinds, origin },
        Event::CaptureState(k) => FromHelper::CaptureState(k),
        Event::ResponseHeaders { url, status, headers } => FromHelper::ResponseHeaders { url, status, headers },
        Event::NavigationBlocked(s) => FromHelper::NavigationBlocked(s),
        Event::KeySystem(s) => FromHelper::KeySystem(s),
        Event::PageMeta { manifest_url, manifest, icon } => FromHelper::PageMeta { manifest_url, manifest, icon },
        Event::PageAccess(s) => FromHelper::PageAccess(s),
        Event::Crashed(s) => FromHelper::Crashed(s),
        Event::Log(s) => FromHelper::Log(s),
    })
}

/// Cut one framed message (`FromHelper::encode`, `ToHelper::encode`) into its type byte and payload; an error says what is wrong.
pub fn unframe(framed: &[u8]) -> Result<(u8, &[u8]), String> {
    if framed.len() < 5 {
        return Err("the message is too short".into());
    }
    let n = u32::from_le_bytes([framed[0], framed[1], framed[2], framed[3]]) as usize;
    if n == 0 || n > crate::proto::MAX_MESSAGE || framed.len() != 4 + n {
        return Err("the message length does not fit".into());
    }
    Ok((framed[4], &framed[5..]))
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn b64_encode(b: &[u8]) -> String {
    let mut out = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        out.push(B64[(n >> 18) as usize & 63] as char);
        out.push(B64[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 { B64[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if c.len() > 2 { B64[n as usize & 63] as char } else { '=' });
    }
    out
}

pub fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let mut val = [255u8; 256];
    for (i, c) in B64.iter().enumerate() {
        val[*c as usize] = i as u8;
    }
    let bytes: Vec<u8> = s.bytes().filter(|b| *b != b'=').collect();
    let mut out = Vec::with_capacity(bytes.len() * 3 / 4);
    for c in bytes.chunks(4) {
        if c.len() == 1 {
            return None;
        }
        let mut n = 0u32;
        for (i, b) in c.iter().enumerate() {
            let v = val[*b as usize];
            if v == 255 {
                return None;
            }
            n |= (v as u32) << (18 - 6 * i);
        }
        out.push((n >> 16) as u8);
        if c.len() > 2 {
            out.push((n >> 8) as u8);
        }
        if c.len() > 3 {
            out.push(n as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_round_trips_every_length_and_refuses_what_is_not_base64() {
        for n in 0..40usize {
            let v: Vec<u8> = (0..n).map(|i| (i * 37 + 11) as u8).collect();
            assert_eq!(b64_decode(&b64_encode(&v)).unwrap(), v, "{n}");
        }
        assert_eq!(b64_encode(b"Man"), "TWFu");
        assert!(b64_decode("a").is_none() && b64_decode("@@@@").is_none());
    }

    #[test]
    fn every_event_but_frame_and_exit_travels_as_the_helpers_own_message_and_comes_back_equal() {
        let events = vec![
            Event::Ready { engine: "WPE".into(), version: "2.4".into() },
            Event::Title("t".into()),
            Event::Url("https://a.example/".into()),
            Event::Loading { loading: true, progress: 40 },
            Event::History { can_back: true, can_forward: false },
            Event::Cursor(2),
            Event::Download { url: "u".into(), name: "n".into() },
            Event::Clipboard("c".into()),
            Event::ScriptResult { id: 3, ok: false, json: "boom".into() },
            Event::Fullscreen(true),
            Event::AudioPlaying(true),
            Event::MediaUnsupported("video".into()),
            Event::DevEvent("d".into()),
            Event::PermissionRequest { id: 1, kinds: 3, origin: "https://o.example".into() },
            Event::CaptureState(2),
            Event::ResponseHeaders { url: "u".into(), status: 200, headers: "A: b".into() },
            Event::NavigationBlocked("u".into()),
            Event::KeySystem("k".into()),
            Event::PageMeta { manifest_url: "m".into(), manifest: "{}".into(), icon: "i".into() },
            Event::PageAccess("[]".into()),
            Event::Crashed("x".into()),
            Event::Log("l".into()),
        ];
        for e in events {
            let m = message_of(&e).unwrap_or_else(|| panic!("{e:?}"));
            let framed = m.encode();
            let (ty, payload) = unframe(&framed).unwrap();
            let back = FromHelper::decode(ty, payload).unwrap();
            assert_eq!(event_of(back), Some(e));
        }
        assert!(message_of(&Event::Frame).is_none() && message_of(&Event::Exited("x".into())).is_none());
        assert!(unframe(&[1, 0, 0, 0]).is_err() && unframe(&[9, 0, 0, 0, 1]).is_err());
    }

    struct Dummy;
    impl View for Dummy {
        fn send(&mut self, _: ToHelper) -> bool {
            true
        }
        fn poll(&mut self) -> Vec<Event> {
            vec![Event::Ready { engine: "dummy".into(), version: "9".into() }, Event::Frame]
        }
        fn pixels(&self) -> &[u8] {
            &[]
        }
        fn frame_size(&self) -> (u32, u32) {
            (0, 0)
        }
        fn take_dirty(&mut self) -> Option<Rect> {
            None
        }
        fn size_wanted(&self) -> (u32, u32) {
            (1, 1)
        }
        fn pid(&self) -> Option<u32> {
            None
        }
        fn shm_path(&self) -> std::path::PathBuf {
            std::path::PathBuf::new()
        }
    }

    struct FakeSound(std::sync::Mutex<Vec<String>>);
    impl SoundAccess for FakeSound {
        fn look(&self, helper: u32, playing: bool) -> SoundLook {
            self.0.lock().unwrap().push(format!("look {helper} {playing}"));
            SoundLook { engine: SoundEngine::Idle, holder: Some(SoundHolder { name: "aplay".into(), running: false }) }
        }
        fn end_holder(&self, helper: u32) -> bool {
            self.0.lock().unwrap().push(format!("end {helper}"));
            true
        }
        fn stop_playing_holder(&self, helper: u32, name: &str) -> Result<String, String> {
            self.0.lock().unwrap().push(format!("stop {helper} {name}"));
            if name == "mpv" { Ok("mpv was ended.".into()) } else { Err("that program is not playing any more".into()) }
        }
    }

    struct Helper42;
    impl View for Helper42 {
        fn send(&mut self, _: ToHelper) -> bool {
            true
        }
        fn poll(&mut self) -> Vec<Event> {
            Vec::new()
        }
        fn pixels(&self) -> &[u8] {
            &[]
        }
        fn frame_size(&self) -> (u32, u32) {
            (0, 0)
        }
        fn take_dirty(&mut self) -> Option<Rect> {
            None
        }
        fn size_wanted(&self) -> (u32, u32) {
            (1, 1)
        }
        fn pid(&self) -> Option<u32> {
            Some(42)
        }
        fn shm_path(&self) -> std::path::PathBuf {
            std::path::PathBuf::new()
        }
    }

    #[test]
    fn the_answer_stop_it_goes_to_the_core_by_the_programs_name_and_never_by_a_process_id() {
        let log = std::sync::Arc::new(FakeSound(std::sync::Mutex::new(Vec::new())));
        let mut v = Noted::new(Box::new(Helper42), Vec::new()).with_sound(log.clone());
        assert_eq!(v.sound_stop_holder("mpv"), Ok("mpv was ended.".to_string()));
        assert!(v.sound_stop_holder("aplay").is_err(), "a program that stopped playing is not ended");
        assert_eq!(*log.0.lock().unwrap(), vec!["stop 42 mpv".to_string(), "stop 42 aplay".to_string()], "the core used the helper it owns");
        let mut plain = Noted::new(Box::new(Helper42), Vec::new());
        assert!(plain.sound_stop_holder("mpv").is_err(), "no sound access, no stop");
    }

    #[test]
    fn a_sound_look_is_the_cores_reading_of_the_helper_it_owns_and_a_view_without_that_says_nothing() {
        let rec = std::sync::Arc::new(FakeSound(Default::default()));
        let mut v = Noted::new(Box::new(Helper42), Vec::new()).with_sound(rec.clone());
        let look = v.sound_look(true).expect("the core can read its helper");
        assert_eq!((look.engine, look.holder.as_ref().map(|h| (h.name.as_str(), h.running))), (SoundEngine::Idle, Some(("aplay", false))));
        assert!(v.sound_end_holder());
        assert_eq!(*rec.0.lock().unwrap(), vec!["look 42 true".to_string(), "end 42".to_string()], "the helper is the core's own process id, never the caller's");
        // no access, or a helper this process does not own (the program's end): nothing is said and nothing is ended
        let mut plain = Noted::new(Box::new(Helper42), Vec::new());
        assert!(plain.sound_look(true).is_none() && !plain.sound_end_holder());
        let mut dummy = Noted::new(Box::new(Dummy), Vec::new()).with_sound(rec.clone());
        assert!(dummy.sound_look(true).is_none() && !dummy.sound_end_holder(), "a view with no pid of its own is not read");
        assert_eq!(rec.0.lock().unwrap().len(), 2, "and the core's reader was not asked");
    }

    #[test]
    fn a_noted_view_carries_its_sentences_sees_every_event_and_tells_when_it_ends() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::{Arc, Mutex};
        assert!(Dummy.notes().is_empty() && Dummy.frame_path() == "local", "the defaults say nothing");
        let seen = Arc::new(Mutex::new(Vec::new()));
        let ended = Arc::new(AtomicUsize::new(0));
        let (s2, e2) = (seen.clone(), ended.clone());
        let mut v = Noted::new(Box::new(Dummy), vec!["Ad blocking is on.".into()]).on_event(move |e| s2.lock().unwrap().push(format!("{e:?}"))).on_end(move || {
            e2.fetch_add(1, Ordering::SeqCst);
        });
        assert_eq!(v.notes(), vec!["Ad blocking is on.".to_string()]);
        assert_eq!(v.poll().len(), 2);
        assert!(seen.lock().unwrap().iter().any(|e| e.contains("dummy") && e.contains('9')));
        assert_eq!(ended.load(Ordering::SeqCst), 0);
        drop(v);
        assert_eq!(ended.load(Ordering::SeqCst), 1, "the end hook runs once, when the view is dropped");
    }
}
