//! Types moved out of `iyakki_agent::screencap` (F-SPLIT-03, scripted by dist/split/move_types.py); the agent re-exports them.



/// One picture of the screen: RGBA, opaque.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Frame {
    pub w: u32,
    pub h: u32,
    /// Carried as one base64 string on the wire: a JSON list of numbers made a 2560x1600 picture about 60 MB of text and the
    /// developer screenshot of the Lenovo timed out while it crossed the UI socket.
    #[serde(with = "rgba_b64")]
    pub rgba: Vec<u8>,
}

mod rgba_b64 {
    pub fn serialize<S: serde::Serializer>(b: &[u8], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&crate::b64::base64_encode(b))
    }

    pub fn deserialize<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
        use serde::Deserialize;
        let t = String::deserialize(d)?;
        crate::b64::b64_decode(&t).ok_or_else(|| serde::de::Error::custom("the picture is not base64"))
    }
}

// ---- merged from iyakki-agent (F-SPLIT-03) ----
// `screen_capture`: the assistant takes a picture of the person's current IYAKKI screen.
//
// Apps cannot draw the whole screen themselves, only the shell can. So the tool puts a request in [`ScreenCapture`] and waits;
// the shell, which owns the last frame it drew, answers on its next drawing (the same hand-over as `browserjobs`). The person
// is asked **every time** (an inline approval in the chat, `Risk::Ask`), with one extra choice, "Allow for 5 minutes", which
// skips the question for that long. Nothing is blanked out automatically, so the question says the picture may show private
// information. Every capture is an audit entry `screen.capture`. The tool exists only while a shell with a screen is running.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};


pub const ASK: &str = "Let the assistant take a picture of your IYAKKI screen? It may show private information.";
pub const GRANT_SECS: u64 = 300;


#[derive(Default)]
struct State {
    next: u64,
    waiting: VecDeque<(u64, String)>,
    done: HashMap<u64, Result<Frame, String>>,
    grants: HashMap<String, Instant>,
}

pub struct ScreenCapture {
    st: Mutex<State>,
    cv: Condvar,
    present: AtomicBool,
    pub wait_ms: AtomicU64,
}

impl Default for ScreenCapture {
    fn default() -> Self {
        Self::new()
    }
}

impl ScreenCapture {
    pub fn new() -> ScreenCapture {
        ScreenCapture { st: Mutex::new(State::default()), cv: Condvar::new(), present: AtomicBool::new(false), wait_ms: AtomicU64::new(10_000) }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.st.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A shell with a screen is running (window, framebuffer or web front end): the tool is offered.
    pub fn set_present(&self, on: bool) {
        self.present.store(on, Ordering::SeqCst);
        if !on {
            let mut g = self.lock();
            let ids: Vec<u64> = g.waiting.drain(..).map(|(i, _)| i).collect();
            for i in ids {
                g.done.insert(i, Err("the screen went away".into()));
            }
            self.cv.notify_all();
        }
    }

    /// How long a capture waits for the shell to answer (tests shorten it).
    pub fn set_wait_ms(&self, ms: u64) {
        self.wait_ms.store(ms, Ordering::SeqCst);
    }

    pub fn present(&self) -> bool {
        self.present.load(Ordering::SeqCst)
    }

    /// The person chose "Allow for 5 minutes".
    pub fn grant(&self, user: &str, secs: u64) {
        self.lock().grants.insert(user.to_string(), Instant::now() + Duration::from_secs(secs));
    }

    pub fn granted(&self, user: &str) -> bool {
        let mut g = self.lock();
        match g.grants.get(user) {
            Some(t) if *t > Instant::now() => true,
            Some(_) => {
                g.grants.remove(user);
                false
            }
            None => false,
        }
    }

    pub fn revoke(&self, user: &str) {
        self.lock().grants.remove(user);
    }

    /// The screen part of ending a session or locking the screen (D-SESSION-END): the person's grant goes. Returns whether there was one.
    pub fn end_capture(&self, user: &str) -> bool {
        let had = self.granted(user);
        self.revoke(user);
        had
    }

    /// The tool side: ask for a picture and wait for the shell.
    pub fn request(&self, user: &str, timeout: Duration) -> Result<Frame, String> {
        if !self.present() {
            return Err("there is no screen to capture here (no IYAKKI window or display is running)".into());
        }
        let id = {
            let mut g = self.lock();
            g.next += 1;
            let id = g.next;
            g.waiting.push_back((id, user.to_string()));
            id
        };
        let deadline = Instant::now() + timeout;
        let mut g = self.lock();
        loop {
            if let Some(r) = g.done.remove(&id) {
                return r;
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                g.waiting.retain(|(i, _)| *i != id);
                g.done.remove(&id);
                return Err("the screen did not answer in time (the display may be busy); try again".into());
            }
            g = self.cv.wait_timeout(g, left).unwrap_or_else(|e| e.into_inner()).0;
        }
    }

    /// The shell side: is a picture wanted for this person? (cheap; called on every drawing)
    pub fn wanted(&self, user: &str) -> bool {
        let g = self.lock();
        !g.waiting.is_empty() && g.waiting.iter().any(|(_, u)| u == user)
    }

    /// [`ScreenCapture::serve`] with the frame already drawn (the caller asked `wanted` first), the form the trait object and the socket carry.
    pub fn serve_frame(&self, user: &str, frame: Option<Frame>) -> usize {
        self.serve(user, || frame)
    }

    /// The shell side: answer every waiting request of this person with the frame it just drew.
    pub fn serve(&self, user: &str, frame: impl FnOnce() -> Option<Frame>) -> usize {
        let ids: Vec<u64> = {
            let mut g = self.lock();
            let mine: Vec<u64> = g.waiting.iter().filter(|(_, u)| u == user).map(|(i, _)| *i).collect();
            g.waiting.retain(|(_, u)| u != user);
            mine
        };
        if ids.is_empty() {
            return 0;
        }
        let f = frame();
        let mut g = self.lock();
        for i in &ids {
            g.done.insert(*i, f.clone().ok_or_else(|| "the screen could not be read".to_string()));
        }
        self.cv.notify_all();
        ids.len()
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn a_request_waits_for_the_shell_and_gets_its_frame() {
        let s = Arc::new(ScreenCapture::new());
        assert!(s.request("amy", Duration::from_millis(50)).unwrap_err().contains("no screen"), "not offered without a shell");
        s.set_present(true);
        let t = {
            let s = s.clone();
            std::thread::spawn(move || s.request("amy", Duration::from_secs(5)))
        };
        let mut served = 0;
        for _ in 0..200 {
            if s.wanted("amy") {
                assert!(!s.wanted("bob"), "only the person's own request");
                served = s.serve("amy", || Some(Frame { w: 2, h: 1, rgba: vec![1, 2, 3, 255, 4, 5, 6, 255] }));
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(served, 1);
        let f = t.join().unwrap().unwrap();
        assert_eq!((f.w, f.h, f.rgba.len()), (2, 1, 8));
        assert!(!s.wanted("amy"));
    }

    #[test]
    fn nobody_answering_is_a_clear_error_and_a_frame_failure_too() {
        let s = ScreenCapture::new();
        s.set_present(true);
        assert!(s.request("amy", Duration::from_millis(60)).unwrap_err().contains("did not answer"));
        assert!(!s.wanted("amy"), "the abandoned request is gone");
        let s = Arc::new(s);
        let t = {
            let s = s.clone();
            std::thread::spawn(move || s.request("amy", Duration::from_secs(5)))
        };
        while !s.wanted("amy") {
            std::thread::sleep(Duration::from_millis(2));
        }
        s.serve("amy", || None);
        assert!(t.join().unwrap().unwrap_err().contains("could not be read"));
    }

    #[test]
    fn the_five_minute_grant_expires_and_can_be_revoked() {
        let s = ScreenCapture::new();
        assert!(!s.granted("amy"));
        s.grant("amy", 300);
        assert!(s.granted("amy") && !s.granted("bob"));
        s.revoke("amy");
        assert!(!s.granted("amy"));
        s.grant("amy", 0);
        std::thread::sleep(Duration::from_millis(5));
        assert!(!s.granted("amy"));
    }

    #[test]
    fn a_big_screen_frame_crosses_the_socket_as_a_compact_string_and_back_unchanged() {
        let (w, h) = (2560u32, 1600u32);
        let rgba: Vec<u8> = (0..(w * h * 4) as usize).map(|i| (i * 7 % 251) as u8).collect();
        let f = Frame { w, h, rgba };
        let t = Instant::now();
        let json = serde_json::to_string(&Some(f.clone())).unwrap();
        let back: Option<Frame> = serde_json::from_str(&json).unwrap();
        let took = t.elapsed();
        assert!(json.len() < f.rgba.len() * 3 / 2, "the picture is {} bytes of text for {} bytes of pixels", json.len(), f.rgba.len());
        assert_eq!(back.unwrap().rgba, f.rgba);
        // the limit guards against a slow (quadratic) encoding. A lean debug build on a busy host needs several seconds for 16 MB (7.7 s seen on a loaded build host,
        // 2026-12-04), so the 2 s of an optimised build is 30 s here; a quadratic encoder would still take minutes. Remove the split if the test profile is optimised.
        let limit = if cfg!(debug_assertions) { Duration::from_secs(30) } else { Duration::from_secs(2) };
        assert!(took < limit, "a 2560x1600 frame took {took:?} to encode and decode (limit {limit:?})");
    }
}
