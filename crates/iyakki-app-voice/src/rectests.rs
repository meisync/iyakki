//! The voice recorder tests that the older tile's list had and the extra tests of this app did not (F-SDK-3605): stop at once keeps nothing and says so, the end of
//! a playing recording is said, a play while recording is refused by the port in words, leaving the page while recording keeps what was said and stops the playing,
//! and a rename to a name with a slash keeps the box open and says why. Written first (test first, owner rule 2026-12-01); the first two were red before the code
//! in recorder.rs and recpage.rs was changed. Everything runs over the in-memory recorder: no microphone is opened and nothing is saved to a folder.

use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Phase, UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::Op;
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::recorder::MemRecorder;

use super::*;

/// The app on the recorder page over `r` (the page is opened the way the Read aloud page opens it).
struct T {
    h: Host<VoiceApp>,
    ms: u64,
}

impl T {
    fn open(r: &MemRecorder) -> T {
        let app = VoiceApp::new(Box::new(MemVoice::demo())).with_recorder(Box::new(r.clone()));
        let mut t = T { h: Host::new(app, Look::default(), Arrangement::single(800, 700), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default())), ms: 0 };
        t.h.app.open_recorder().unwrap();
        t.beats(1);
        t
    }
    fn beats(&mut self, n: usize) {
        for _ in 0..n {
            self.ms += 10;
            self.h.tick(self.ms);
            self.h.record();
        }
    }
    fn press(&mut self, k: UiKey) {
        self.h.event(&UiEvent::Key(k));
    }
    fn says(&mut self, part: &str) -> bool {
        self.h.record().texts().iter().any(|t| t.contains(part))
    }
    fn tap(&mut self, name: &str) {
        let l = self.h.record();
        let (x, y) = l
            .ops
            .iter()
            .find_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None })
            .unwrap_or_else(|| panic!("no control named {name}: {:?}", l.a11y().into_iter().map(|n| n.name).collect::<Vec<_>>()));
        self.h.mouse(x, y, Phase::Down, 0);
        self.h.mouse(x, y, Phase::Up, 60);
    }
    fn rp(&self) -> &RecPage {
        self.h.app.recorder_page().expect("the recorder page is open")
    }
}

#[test]
fn the_end_of_a_playing_recording_is_said() {
    let r = MemRecorder::new();
    let mut t = T::open(&r);
    t.tap("Recording Idea");
    t.tap("Play");
    assert_eq!(t.rp().playing(), Some("Idea"));
    r.finish_play();
    t.beats(1);
    assert!(t.rp().playing().is_none());
    assert!(t.says("Finished playing Idea."));
}

#[test]
fn playing_while_recording_is_refused_by_the_port_in_words() {
    let r = MemRecorder::new();
    let mut t = T::open(&r);
    t.tap("Start recording");
    assert!(t.rp().is_recording());
    t.press(UiKey::Enter);
    assert!(t.rp().playing().is_none(), "nothing plays while the microphone records");
    assert!(t.says("Stop recording before you play."));
    assert!(t.rp().is_recording(), "the recording goes on");
}

#[test]
fn leaving_while_recording_keeps_what_was_said_and_stops_the_playing() {
    let r = MemRecorder::new();
    let mut t = T::open(&r);
    t.tap("Start recording");
    r.elapse(4);
    t.press(UiKey::Esc);
    assert_eq!(t.rp().names().len(), 3, "the first Esc stops and keeps the recording");
    assert!(t.h.app.recorder_page().is_some(), "the first Esc only stops");
    t.tap("Recording Idea");
    t.tap("Play");
    assert_eq!(t.rp().playing(), Some("Idea"));
    t.press(UiKey::Esc);
    assert!(t.h.app.recorder_page().is_none(), "the second Esc goes back");
    assert!(r.asked().last().is_some_and(|a| a == "stop play"), "{:?}", r.asked());
}

#[test]
fn a_name_with_a_slash_keeps_the_rename_box_open_and_says_why() {
    let r = MemRecorder::new();
    let mut t = T::open(&r);
    t.tap("Recording Idea");
    t.tap("Rename");
    assert!(t.rp().in_dialog());
    for _ in 0..30 {
        t.press(UiKey::Backspace);
    }
    t.h.event(&UiEvent::Text("a/b".into()));
    t.press(UiKey::Enter);
    t.beats(100); // the card fades in on the host clock now: let it finish before reading its words
    assert!(t.rp().in_dialog(), "the box stays open for a bad name");
    assert!(t.says("cannot hold a slash"));
    assert!(r.names().contains(&"Idea".to_string()), "nothing was renamed");
}

/// F-SDK-811a: the recorder page's dialog (its draw helper has no `cx`) is ticked with the host clock: the first frame is partway in, a later one whole.
#[test]
fn the_delete_card_of_the_recorder_page_fades_in_with_the_host_clock() {
    let r = MemRecorder::new();
    let mut t = T::open(&r);
    t.h.set_look(Look { motion: iyakki_ui_sdk::look::Motion::Full, ..Look::default() });
    t.tap("Recording Idea");
    t.tap("Delete");
    assert!(t.rp().in_dialog());
    t.ms += 1000;
    t.h.tick(t.ms);
    let first = t.h.record();
    t.ms += 10_000;
    t.h.tick(t.ms);
    let later = t.h.record();
    assert!(first != later, "the first frame of the card was drawn whole: it was never ticked");
}

/// F-SDK-811a: with reduced motion the recorder page's delete card is whole in the first frame and the same later.
#[test]
fn with_reduced_motion_the_delete_card_of_the_recorder_page_is_whole_in_the_first_frame() {
    let r = MemRecorder::new();
    let mut t = T::open(&r);
    t.h.set_look(Look { motion: iyakki_ui_sdk::look::Motion::Reduced, ..Look::default() });
    t.tap("Recording Idea");
    t.tap("Delete");
    assert!(t.rp().in_dialog());
    t.ms += 1000;
    t.h.tick(t.ms);
    let first = t.h.record();
    t.ms += 10_000;
    t.h.tick(t.ms);
    let later = t.h.record();
    assert!(first == later, "the card was still moving under reduced motion");
}
