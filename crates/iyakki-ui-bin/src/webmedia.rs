//! The program's half of the page's own devices (F-SDK-1441, docs/development/REMOTE-CLIENT-MODES-PLAN.md): the microphone, camera, sound state and
//! clipboard items of a person's browser tab arrive from the core as `Op::Media` messages; this module keeps them where the tiles of this process
//! look (`iyakki_shared::browsermedia`'s registry, by person), so the VOICE tile, the CAMERA tile, the scan and the shell's recording sign work for a
//! tab exactly as they do for an in-process shell.
//!
//! * the core owns the page's connection, the policy and the person's click: what arrives is checked against the limits of a message and applied to a
//!   [`BrowserMedia`] mirror that refuses to switch anything on by itself;
//! * what a tile asks of the page (show the Allow button, switch a device off, the sign's click) goes back as `Report::Media` for the core to decide
//!   and audit; nothing is done in the program on its own say;
//! * clipboard items the page sent land in the shell's clipboard (text from HTML, a picture decoded from PNG), on the session's own thread;
//! * the mirror leaves the registry with its session (a second window of the same person keeps its own).

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};

use iyakki_shared::browsermedia::{Ask, BrowserMedia, Delta, Forward, WireClip};
use iyakki_websession::MediaAsk;

/// What the mirror's tiles ask, queued for the session's thread to report to the core.
struct Queue(Mutex<Sender<MediaAsk>>);

impl Forward for Queue {
    fn ask(&self, a: Ask) {
        let m = match a {
            Ask::Request(k) => MediaAsk::Request(k.name().to_string()),
            Ask::Off(k) => MediaAsk::Off(k.name().to_string()),
            Ask::StopCapture => MediaAsk::StopCapture,
        };
        if self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).send(m).is_err() {
            // the session's thread is gone: there is no page to ask any more
            eprintln!("iyakki-ui: a tile asked something of a page whose window is gone");
        }
    }
}

/// One browser tab's page devices in the program.
pub struct SessionMedia {
    account: String,
    mirror: Option<Arc<BrowserMedia>>,
    tx: Sender<MediaAsk>,
    asks: Receiver<MediaAsk>,
}

impl SessionMedia {
    pub fn new(account: &str) -> SessionMedia {
        let (tx, asks) = channel();
        SessionMedia { account: account.to_string(), mirror: None, tx, asks }
    }

    /// A message from the core. Refused, with the reason, when it does not check or comes before the first state; nothing of it is applied then.
    pub fn on_delta(&mut self, d: Delta) -> Result<(), String> {
        d.check()?;
        if self.mirror.is_none() {
            let Some(state) = &d.state else { return Err("the page's devices sent something before saying what is allowed".into()) };
            let m = BrowserMedia::mirror(state.policy(), Arc::new(Queue(Mutex::new(self.tx.clone()))));
            iyakki_shared::browsermedia::register(&self.account, m.clone());
            self.mirror = Some(m);
        }
        let Some(m) = &self.mirror else { return Err("no mirror".into()) };
        m.apply(&d)?;
        for c in &d.clips {
            take_rich(c);
        }
        Ok(())
    }

    /// What the tiles asked of the page since the last call, oldest first.
    pub fn take_asks(&self) -> Vec<MediaAsk> {
        self.asks.try_iter().collect()
    }

    /// The mirror of this tab, if the page has said anything yet.
    pub fn mirror(&self) -> Option<Arc<BrowserMedia>> {
        self.mirror.clone()
    }
}

impl Drop for SessionMedia {
    fn drop(&mut self) {
        if let Some(m) = &self.mirror {
            iyakki_shared::browsermedia::unregister_if(&self.account, m);
        }
    }
}

/// A clipboard item the page sent, into the shell's clipboard of this thread: HTML as its text, a PNG as a picture (straight, not premultiplied, pixels).
fn take_rich(c: &WireClip) {
    use iyakki_shell::ui::clipboard;
    if !c.image {
        let text: String = BrowserMedia::html_as_text(&String::from_utf8_lossy(&c.bytes)).chars().take(clipboard::MAX_BYTES).collect();
        if !text.is_empty() {
            clipboard::remember(&text);
        }
        return;
    }
    match tiny_skia::Pixmap::decode_png(&c.bytes) {
        Ok(pm) if pm.width() <= 4096 && pm.height() <= 4096 => {
            let mut rgba = pm.data().to_vec();
            for p in rgba.chunks_exact_mut(4) {
                let a = p[3] as u32;
                if a > 0 && a < 255 {
                    for ch in &mut p[..3] {
                        *ch = ((*ch as u32 * 255 + a / 2) / a).min(255) as u8;
                    }
                }
            }
            clipboard::remember_image(pm.width(), pm.height(), rgba);
        }
        Ok(_) => eprintln!("iyakki-ui: a picture from the page's clipboard is too big and was not taken"),
        Err(e) => eprintln!("iyakki-ui: a picture from the page's clipboard could not be read ({e}); not taken"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_shared::browsermedia::{Kind, MirrorState, WireCamera};

    fn state(mic: bool, allowed: bool) -> MirrorState {
        MirrorState { mic, camera: false, clip_read: true, audio_out: false, sink: "browser".into(), allowed: [allowed; 4] }
    }

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut pm = tiny_skia::Pixmap::new(w, h).unwrap();
        pm.fill(tiny_skia::Color::from_rgba8(200, 100, 50, 255));
        pm.encode_png().unwrap()
    }

    #[test]
    fn the_tiles_of_this_process_find_the_page_of_a_person_by_name_and_only_theirs() {
        iyakki_shared::browsermedia::isolate_for_this_thread();
        let mut s = SessionMedia::new("ann");
        assert!(iyakki_shared::browsermedia::for_user("ann").is_none(), "nothing before the page says anything");
        s.on_delta(Delta { state: Some(state(true, true)), mic: vec![1, 0, 2, 0], ..Delta::default() }).unwrap();
        let m = iyakki_shared::browsermedia::for_user("ann").expect("registered under the person");
        assert!(m.is_mirror() && m.is_on(Kind::Mic));
        assert_eq!(m.take_mic(), vec![1, 0, 2, 0]);
        assert!(iyakki_shared::browsermedia::for_user("bob").is_none(), "another person's tiles find nothing of ann's page");
        drop(s);
        assert!(iyakki_shared::browsermedia::for_user("ann").is_none(), "the page's devices leave with the window");
    }

    #[test]
    fn what_a_tile_asks_comes_out_in_order_for_the_core_to_decide_and_nothing_is_switched_on_here() {
        iyakki_shared::browsermedia::isolate_for_this_thread();
        let mut s = SessionMedia::new("ann");
        s.on_delta(Delta { state: Some(state(false, true)), ..Delta::default() }).unwrap();
        let m = s.mirror().unwrap();
        assert_eq!(m.request(Kind::Camera), iyakki_shared::browsermedia::Requested::Asked);
        assert!(m.set(Kind::Mic, true).is_err());
        assert!(!m.is_on(Kind::Camera) && !m.is_on(Kind::Mic), "a source is only on after the person's click in the page");
        m.set(Kind::Mic, false).unwrap();
        assert_eq!(s.take_asks(), vec![MediaAsk::Request("camera".into())], "switching off what is off asks nothing");
        s.on_delta(Delta { state: Some(state(true, true)), ..Delta::default() }).unwrap();
        assert!(m.stop_capture());
        assert_eq!(s.take_asks(), vec![MediaAsk::StopCapture]);
        assert!(s.take_asks().is_empty());
    }

    #[test]
    fn a_message_that_does_not_check_or_comes_first_without_a_state_is_refused_and_not_applied() {
        iyakki_shared::browsermedia::isolate_for_this_thread();
        let mut s = SessionMedia::new("ann");
        let e = s.on_delta(Delta { mic: vec![1, 0], ..Delta::default() }).unwrap_err();
        assert!(e.contains("before saying"), "{e}");
        assert!(iyakki_shared::browsermedia::for_user("ann").is_none(), "a refused first message registers nothing");
        let e = s.on_delta(Delta { state: Some(state(true, true)), camera: Some(WireCamera { frames: 1, jpeg: vec![9, 9, 9, 9] }), ..Delta::default() }).unwrap_err();
        assert!(e.contains("JPEG"), "{e}");
        assert!(s.mirror().is_none());
    }

    #[test]
    fn the_page_s_policy_is_the_mirror_s_policy_so_a_tile_never_asks_for_what_the_core_forbids() {
        iyakki_shared::browsermedia::isolate_for_this_thread();
        let mut s = SessionMedia::new("ann");
        s.on_delta(Delta { state: Some(state(false, false)), ..Delta::default() }).unwrap();
        let m = s.mirror().unwrap();
        assert_eq!(m.request(Kind::Mic), iyakki_shared::browsermedia::Requested::Denied);
        assert!(s.take_asks().is_empty(), "a forbidden kind never reaches the core as a request");
    }

    #[test]
    fn clipboard_items_from_the_page_land_in_the_shell_s_clipboard_html_as_text_and_a_picture_as_pixels() {
        iyakki_shared::browsermedia::isolate_for_this_thread();
        let mut s = SessionMedia::new("ann");
        let clips = vec![WireClip { image: false, bytes: b"<p>Hello <b>page</b></p>".to_vec() }, WireClip { image: true, bytes: png(3, 2) }];
        s.on_delta(Delta { state: Some(state(false, true)), clips, ..Delta::default() }).unwrap();
        let (w, h, rgba) = iyakki_shell::ui::clipboard::latest_image().expect("the picture is in the clipboard");
        assert_eq!((w, h, rgba.len()), (3, 2, 24));
        assert_eq!(&rgba[..4], &[200, 100, 50, 255]);
        let text = iyakki_shell::ui::clipboard::latest().expect("the text is in the clipboard");
        assert!(text.contains("Hello") && text.contains("page") && !text.contains('<'), "{text}");
        assert_eq!(s.mirror().unwrap().clips().len(), 2);
    }
}
