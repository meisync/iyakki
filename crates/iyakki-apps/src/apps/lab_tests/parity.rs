//! F-SDK-7424: LAB parity. The usual screen (`iyakki-tile-lab`, a pixel screen) and the SDK app (`iyakki-app-lab` over `CoreLabPort`) are driven through ONE adapter
//! ([`Screen`]) from ONE fake rig (the `FakePic`, `FakeVis` and `FakeFrames` of `lab_tests.rs`, built by `world` and `rig`). A test says what a person does in the words
//! of the adapter (type a prompt, press Generate, wait, save), runs it on both and compares what the two did to the world: the request the picture backend got,
//! the audit lines, the file that was saved, the sentence said to the person, and the controls both screens offer at three sizes. Where the two intentionally differ
//! (the usual screen's compare and clipboard pictures, the SDK app's Material list) a test says so rather than comparing.
//!
//! To remove: delete this file and the `mod parity;` line of `lab_tests.rs`; `CoreLabPort::with_rig` goes back to private.

use super::*;
use crate::apps::lab_sdk::CoreLabPort;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Phase, UiEvent};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::look::Look;

/// What a person does at a LAB screen, whichever screen it is.
trait Screen {
    fn name(&self) -> &'static str;
    /// Type this into the picture box.
    fn type_prompt(&mut self, text: &str);
    /// Go: what Generate and Ctrl+Enter do (the SDK app's Generate button is dim while there is no model, so a person cannot press it; the keys and `go` still say why).
    fn generate(&mut self);
    /// Wait until the job ends.
    fn finish(&mut self);
    /// How many pictures this session has made.
    fn pictures(&mut self) -> usize;
    /// Press Save picture.
    fn save(&mut self);
    /// The sentence the screen says to the person (a status line or a message), if any.
    fn said(&mut self) -> Option<(String, bool)>;
    /// The names of the controls drawn at this size.
    fn controls(&mut self, w: u32, h: u32) -> Vec<String>;
}

// ---- the usual screen

struct Usual<'a> {
    w: &'a World,
    app: LabApp,
}

impl Screen for Usual<'_> {
    fn name(&self) -> &'static str {
        "the usual screen"
    }
    fn type_prompt(&mut self, text: &str) {
        type_prompt(&mut self.app, &self.w.cx, text);
    }
    fn generate(&mut self) {
        // the usual screen has the same Ctrl+Enter as the SDK app has `go`
        self.app.handle(&Event::Key(Key::Ctrl('\n')), &self.w.cx);
    }
    fn finish(&mut self) {
        if self.app.is_busy() {
            pump(&mut self.app, &self.w.cx);
        }
    }
    fn pictures(&mut self) -> usize {
        self.app.history.len()
    }
    fn save(&mut self) {
        click(&mut self.app, &self.w.cx, "Save picture");
    }
    fn said(&mut self) -> Option<(String, bool)> {
        self.app.status_text().map(|(t, ok)| (t.to_string(), ok))
    }
    fn controls(&mut self, w: u32, h: u32) -> Vec<String> {
        draw(&mut self.app, &self.w.cx, w, h).hits.iter().map(|x| x.label.clone()).collect()
    }
}

// ---- the SDK app

struct Sdk {
    host: Host<iyakki_app_lab::LabApp>,
}

impl Sdk {
    fn new(w: &World, w_px: u32, h_px: u32) -> Sdk {
        let port = CoreLabPort::with_rig(&w.cx, rig(w, true));
        let app = iyakki_app_lab::LabApp::new(Box::new(port));
        let host = Host::new(app, Look::default(), Arrangement::single(w_px, h_px), Box::new(MemDock::knowing(&["lab"])), Box::new(MemWallpaper::default()));
        Sdk { host }
    }

    fn tap(&mut self, name: &str) {
        let l = self.host.record();
        let (x, y) = l.ops.iter().find_map(|o| if let iyakki_ui_sdk::list::Op::Hit(r, hit) = o { (hit.name == name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).unwrap_or_else(|| panic!("no control named {name}: {:?}", l.a11y().into_iter().map(|n| n.name).collect::<Vec<_>>()));
        self.host.mouse(x, y, Phase::Down, 0);
        self.host.mouse(x, y, Phase::Up, 60);
    }
}

impl Screen for Sdk {
    fn name(&self) -> &'static str {
        "the SDK app"
    }
    fn type_prompt(&mut self, text: &str) {
        self.host.app.set_prompt(text);
    }
    fn generate(&mut self) {
        self.host.app.go();
    }
    fn finish(&mut self) {
        let t = Instant::now();
        while self.host.app.is_busy() && t.elapsed().as_secs() < 8 {
            self.host.event(&UiEvent::Tick);
            std::thread::sleep(std::time::Duration::from_millis(4));
        }
        assert!(!self.host.app.is_busy(), "the job did not finish");
    }
    fn pictures(&mut self) -> usize {
        self.host.app.pictures().len()
    }
    fn save(&mut self) {
        self.host.resize(1280.0, 720.0);
        self.tap("Save picture");
    }
    fn said(&mut self) -> Option<(String, bool)> {
        self.host.app.message().cloned()
    }
    fn controls(&mut self, w: u32, h: u32) -> Vec<String> {
        self.host.resize(w as f32, h as f32);
        self.host.record().a11y().into_iter().map(|n| n.name).collect()
    }
}

/// The audit lines of a lab action in a session, in order (the part after the user).
fn lab_audit(cx: &AppCx) -> Vec<String> {
    // the saved file's folder is the test's own (it differs by test), so the line is compared up to the path
    let mut v: Vec<String> = cx.audit.recent(500).iter().filter(|l| l.contains("lab.")).map(|l| l.split("lab.").nth(1).map(|s| format!("lab.{s}")).unwrap_or_default()).map(|l| l.split(" /").next().unwrap_or("").to_string()).collect();
    v.reverse();
    v.sort();
    v
}

fn saved_files(w: &World) -> Vec<Vec<u8>> {
    let mut v: Vec<Vec<u8>> = std::fs::read_dir(w.home.join("Pictures")).map(|d| d.flatten().filter_map(|e| std::fs::read(e.path()).ok()).collect()).unwrap_or_default();
    v.sort();
    v
}

/// Drive one screen through "type, Generate, wait, Save" and report what the world saw.
struct Seen {
    request: PictureRequest,
    pictures: usize,
    saved: Vec<Vec<u8>>,
    audit: Vec<String>,
    said: Option<(String, bool)>,
}

fn run_picture(w: &World, s: &mut dyn Screen) -> Seen {
    s.type_prompt("a red kite over a beach");
    s.generate();
    s.finish();
    let pictures = s.pictures();
    s.save();
    let calls = w.pic.calls.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
    assert_eq!(calls.len(), 1, "{}: one call to the picture backend", s.name());
    Seen { request: calls[0].clone(), pictures, saved: saved_files(w), audit: lab_audit(&w.cx), said: s.said() }
}

#[test]
fn both_screens_make_a_picture_the_same_way_the_backend_gets_the_same_request_the_same_file_is_saved_and_the_same_audit_lines_are_written() {
    let (wu, ws) = (world("lab-par-usual", true), world("lab-par-sdk", true));
    let usual = run_picture(&wu, &mut Usual { w: &wu, app: app(&wu) });
    let sdk = run_picture(&ws, &mut Sdk::new(&ws, 1280, 720));
    // the request: everything but the seed (a fresh random one each time)
    let key = |r: &PictureRequest| (r.provider.clone(), r.model.clone(), r.prompt.clone(), r.negative.clone(), r.width, r.height, r.steps);
    assert_eq!(key(&usual.request), key(&sdk.request), "the same model, prompt, size and steps");
    assert!(usual.request.seed > 0 && sdk.request.seed > 0);
    assert_eq!((usual.pictures, sdk.pictures), (1, 1));
    // the saved file is what the server sent: the fake draws the same picture for the same model and size
    assert_eq!(usual.saved.len(), 1);
    assert_eq!(usual.saved, sdk.saved, "the same bytes land in Pictures");
    assert_eq!(usual.audit, sdk.audit, "the same audit lines");
    assert!(usual.audit.iter().any(|l| l.starts_with("lab.picture")) && usual.audit.iter().any(|l| l.starts_with("lab.picture.save")), "{:?}", usual.audit);
    for s in [&usual.said, &sdk.said] {
        let (t, ok) = s.clone().expect("a sentence after Save");
        assert!(ok && t.contains("Saved"), "{t}");
    }
}

#[test]
fn both_screens_refuse_a_picture_with_no_model_in_words_and_send_nothing() {
    let (wu, ws) = (world("lab-par-none-usual", false), world("lab-par-none-sdk", false));
    let mut said = Vec::new();
    for (w, mut s) in [(&wu, Box::new(Usual { w: &wu, app: app(&wu) }) as Box<dyn Screen + '_>), (&ws, Box::new(Sdk::new(&ws, 1280, 720)) as Box<dyn Screen + '_>)] {
        s.type_prompt("a fox");
        s.generate();
        s.finish();
        assert!(w.pic.calls.lock().unwrap_or_else(std::sync::PoisonError::into_inner).is_empty(), "{}: nothing was sent", s.name());
        assert_eq!(s.pictures(), 0, "{}", s.name());
        let (t, ok) = s.said().unwrap_or_else(|| panic!("{} said nothing", s.name()));
        assert!(!ok, "{}: {t}", s.name());
        said.push(t);
    }
    for t in &said {
        assert!(t.contains("model") && t.contains("Settings") || t.contains("No picture model"), "a sentence that says what to do: {t}");
    }
    assert!(lab_audit(&wu.cx).is_empty() && lab_audit(&ws.cx).is_empty(), "no call, no audit line");
}

#[test]
fn both_screens_offer_the_same_main_controls_at_three_sizes() {
    let (wu, ws) = (world("lab-par-size-usual", true), world("lab-par-size-sdk", true));
    let mut usual = Usual { w: &wu, app: app(&wu) };
    let mut sdk = Sdk::new(&ws, 1280, 720);
    for s in [&mut usual as &mut dyn Screen, &mut sdk as &mut dyn Screen] {
        s.type_prompt("a lighthouse");
        s.generate();
        s.finish();
    }
    // the sizes of the usual layouts: phone, small screen, desk
    for (w, h) in [(360u32, 740u32), (800, 480), (1280, 720)] {
        let (a, b) = (usual.controls(w, h), sdk.controls(w, h));
        for want in ["Generate", "Save picture"] {
            assert!(a.iter().any(|n| n == want), "{} at {w}x{h} lacks {want}: {a:?}", usual.name());
            assert!(b.iter().any(|n| n == want), "{} at {w}x{h} lacks {want}: {b:?}", sdk.name());
        }
    }
}
