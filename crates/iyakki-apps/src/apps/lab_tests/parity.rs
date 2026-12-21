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
        let mut sdk = Sdk { host };
        sdk.on_home();
        sdk
    }

    /// Start the vision model on the local Lemonade (`home`). The list starts with the servers on the network (Lane labfix, owner 2026-12-17), and `gpu` here is another
    /// computer that asks for a Yes first; the tests that are not about that ask start where a person who chose the local model does (the same as `app` for the usual screen).
    fn on_home(&mut self) {
        // a world with no models has nothing to choose, and its test says so in words (the refusal tests), so the refusal here is not an error
        let _ = self.host.app.run_tool("lab_model_set", &serde_json::json!({ "kind": "vision", "model": "\u{b7} on home" }).to_string());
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

/// F-SDK-7424 (a parity test of what both screens already do, so it was not red first: it either passes or shows a real difference): a question about a picture FILE.
/// Both screens send the vision model the same model, question and shrunk picture, show the same answer, and write the same audit lines. The camera, the screen and the
/// clipboard pictures and the video frames are not compared here (the usual screen's video tab has its own sampler). To remove: delete this test.
#[test]
fn both_screens_ask_a_vision_model_about_a_picture_file_with_the_same_request_answer_and_audit_lines() {
    let (wu, ws) = (world("lab-par-vis-usual", true), world("lab-par-vis-sdk", true));
    let question = "What is in the picture?";
    // the usual screen
    let mut a = app(&wu);
    a.switch(Tab::Vision);
    open_file(&mut a, &wu, &write_png(&wu, "red.png", 64, 64));
    a.question.set(question);
    a.handle(&Event::Key(Key::Ctrl('\n')), &wu.cx);
    pump(&mut a, &wu.cx);
    let usual_answer = a.answers[0].text.clone();
    // the SDK app, asked as the chat tool asks
    let mut sdk = Sdk::new(&ws, 1280, 720);
    let path = write_png(&ws, "red.png", 64, 64);
    sdk.host.app.run_tool("lab_picture_ask", &serde_json::json!({ "question": question, "source": path }).to_string()).unwrap();
    sdk.finish();
    let sdk_answer = sdk.host.app.answer().expect("an answer").text.clone();
    let (cu, cs) = (wu.vis.calls.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone(), ws.vis.calls.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone());
    assert_eq!((cu.len(), cs.len()), (1, 1), "one call to the vision backend each");
    assert_eq!((&cu[0].provider, &cu[0].model, &cu[0].question), (&cs[0].provider, &cs[0].model, &cs[0].question), "the same model and question");
    assert_eq!((cu[0].images.len(), cs[0].images.len()), (1, 1));
    assert_eq!(cu[0].images[0], cs[0].images[0], "the same shrunk picture goes to the model");
    assert!(usual_answer.starts_with("A red square.") && usual_answer == sdk_answer, "{usual_answer} / {sdk_answer}");
    assert_eq!(lab_audit(&wu.cx), lab_audit(&ws.cx), "the same audit lines");
    assert!(lab_audit(&wu.cx).iter().any(|l| l.starts_with("lab.vision")), "{:?}", lab_audit(&wu.cx));
}

fn vis_calls(w: &World) -> Vec<VisionRequest> {
    w.vis.calls.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
}

/// F-SDK-7424, video: both screens take the same frames of a video file (evenly, four), put the same question over the same frames to the vision model, answer once
/// per frame, and write the same audit lines. The usual screen is driven by its button, the SDK app by its chat tool `lab_video_ask`.
#[test]
fn both_screens_ask_about_the_frames_of_a_video_with_the_same_request_and_audit_lines() {
    let (wu, ws) = (world("lab-par-video-usual", true), world("lab-par-video-sdk", true));
    let mut a = app(&wu);
    a.switch(Tab::Video);
    a.vpath.set(&video_file(&wu));
    a.question.set("What happens?");
    a.nframes = 4;
    click(&mut a, &wu.cx, "Take frames and ask");
    pump(&mut a, &wu.cx);
    let mut sdk = Sdk::new(&ws, 1280, 720);
    sdk.host.app.run_tool("lab_video_ask", &serde_json::json!({ "question": "What happens?", "path": video_file(&ws), "every": "frames:4" }).to_string()).unwrap();
    sdk.finish();
    let (cu, cs) = (vis_calls(&wu), vis_calls(&ws));
    // A difference kept on purpose and written here (KI-4080): the usual screen sends ONE request with all the frames and a question that names their times, the
    // SDK app sends one request per frame with the plain question and shows one answer per frame.
    assert_eq!((cu.len(), cs.len()), (1, 4), "the usual screen asks once over four frames, the SDK app once per frame");
    assert_eq!(cu[0].images.len(), 4);
    let sdk_images: Vec<Vec<u8>> = cs.iter().flat_map(|r| r.images.clone()).collect();
    assert_eq!(cu[0].images, sdk_images, "the same four frames in the same order reach the model");
    assert!(cs.iter().all(|r| r.question == "What happens?" && r.images.len() == 1) && cu[0].question.ends_with("What happens?"));
    assert!(cs.iter().all(|r| (&r.provider, &r.model) == (&cu[0].provider, &cu[0].model)));
    let out = sdk.host.app.video_out().expect("the video answers");
    assert_eq!(out.frames, a.frames.len());
    assert!(out.answers.iter().all(|(_, t)| t.starts_with("A red square.")) && a.answers[0].text.starts_with("A red square."));
    for w in [&wu, &ws] {
        assert!(lab_audit(&w.cx).iter().any(|l| l.starts_with("lab.video")), "{:?}", lab_audit(&w.cx));
    }
}

/// F-SDK-7424, no ffmpeg: both refuse a video in words that name what is missing and send nothing.
#[test]
fn both_screens_refuse_a_video_without_ffmpeg_in_words_and_send_nothing() {
    let (wu, ws) = (world("lab-par-noff-usual", true), world("lab-par-noff-sdk", true));
    let mut a = LabApp::with_rig(&wu.cx, rig(&wu, false));
    a.switch(Tab::Video);
    a.vpath.set(&video_file(&wu));
    a.question.set("What happens?");
    a.handle(&Event::Key(Key::Ctrl('\n')), &wu.cx);
    pump(&mut a, &wu.cx);
    let usual = a.status_text().map(|(t, _)| t.to_string()).unwrap_or_default();
    let mut sdk = Sdk { host: Host::new(iyakki_app_lab::LabApp::new(Box::new(CoreLabPort::with_rig(&ws.cx, rig(&ws, false)))), Look::default(), Arrangement::single(1280, 720), Box::new(MemDock::knowing(&["lab"])), Box::new(MemWallpaper::default())) };
    sdk.on_home();
    let said = sdk.host.app.run_tool("lab_video_ask", &serde_json::json!({ "question": "What happens?", "path": video_file(&ws) }).to_string()).err().unwrap_or_else(|| sdk.host.app.message().map(|m| m.0.clone()).unwrap_or_default());
    assert!(usual.contains("ffmpeg") && said.contains("ffmpeg"), "{usual} / {said}");
    assert!(vis_calls(&wu).is_empty() && vis_calls(&ws).is_empty(), "nothing was sent");
}

/// F-SDK-7424, the remote-model question: a vision model on another computer is asked about once; before the yes nothing leaves, after it exactly one request goes.
#[test]
fn both_screens_ask_before_a_picture_goes_to_a_model_on_another_computer_and_send_nothing_before_the_yes() {
    let (wu, ws) = (world("lab-par-remote-usual", true), world("lab-par-remote-sdk", true));
    let mut a = app(&wu);
    a.switch(Tab::Vision);
    open_file(&mut a, &wu, &write_png(&wu, "red.png", 64, 64));
    a.question.set("What is this?");
    choose(&mut a, &wu.cx, "Model", "Phi-4-Multimodal-GGUF \u{b7} on gpu");
    click(&mut a, &wu.cx, "Ask");
    assert!(matches!(a.modal, Some(Modal::Consent { .. })) && vis_calls(&wu).is_empty(), "the usual screen asks first");
    let mut sdk = Sdk::new(&ws, 1280, 720);
    let path = write_png(&ws, "red.png", 64, 64);
    sdk.host.app.run_tool("lab_model_set", &serde_json::json!({ "kind": "vision", "model": "on gpu" }).to_string()).unwrap();
    sdk.host.app.run_tool("lab_picture_ask", &serde_json::json!({ "question": "What is this?", "source": path }).to_string()).unwrap();
    assert!(vis_calls(&ws).is_empty(), "the SDK app sends nothing before the yes");
    a.handle(&Event::Tab(T_YES), &wu.cx);
    pump(&mut a, &wu.cx);
    sdk.host.event(&UiEvent::Key(iyakki_ui_sdk::event::UiKey::Char('y')));
    sdk.finish();
    let (cu, cs) = (vis_calls(&wu), vis_calls(&ws));
    assert_eq!((cu.len(), cs.len()), (1, 1), "one request each after the yes");
    assert_eq!((&cu[0].provider, &cu[0].model), (&cs[0].provider, &cs[0].model), "the same remote model");
}

/// F-SDK-7424, the camera: the camera is used only after a yes, and a no is final, on both screens.
#[test]
fn both_screens_use_the_camera_only_after_a_yes() {
    let (wu, ws) = (world("lab-par-cam-usual", true), world("lab-par-cam-sdk", true));
    let mut a = app(&wu);
    a.switch(Tab::Vision);
    click(&mut a, &wu.cx, "Camera");
    assert_eq!(wu.camera_calls.load(Ordering::SeqCst), 0, "no picture before the yes");
    a.handle(&Event::Key(Key::Char('y')), &wu.cx);
    pump(&mut a, &wu.cx);
    let mut sdk = Sdk::new(&ws, 1280, 720);
    let said = sdk.host.app.run_tool("lab_picture_ask", &serde_json::json!({ "question": "What is this?", "source": "camera" }).to_string()).unwrap();
    assert!(said.contains("asked"), "{said}");
    assert_eq!(ws.camera_calls.load(Ordering::SeqCst), 0, "no picture before the yes");
    // Allow only lets the app use the camera; the shot is taken when the person asks (the usual screen takes it at the yes): kept as a difference
    sdk.tap("Allow");
    sdk.host.app.run_tool("lab_picture_ask", &serde_json::json!({ "question": "What is this?", "source": "camera" }).to_string()).unwrap();
    sdk.finish();
    assert_eq!((wu.camera_calls.load(Ordering::SeqCst), ws.camera_calls.load(Ordering::SeqCst)), (1, 1), "one shot each after the yes");
}

/// F-SDK-7424, the screen. KI-39803 (Lane labfix, owner 2026-12-17): the SDK app parked the screen as a picture source, so the two screens differ on purpose and this test
/// says so instead of comparing. The usual screen still looks at the screen only after a yes and sends that picture to the vision model; the SDK app refuses the source in
/// words that name the three that work, offers no Screen control, sends nothing and writes no `lab.screen` line. To compare them again, un-park the SDK source and restore
/// the two-sided assertions from the history of this test.
#[test]
fn the_screen_is_a_source_on_the_usual_screen_after_a_yes_and_parked_in_the_sdk_app() {
    let (wu, ws) = (world("lab-par-screen-usual", true), world("lab-par-screen-sdk", true));
    let mut a = app(&wu);
    a.switch(Tab::Vision);
    a.question.set("What is on the screen?");
    click(&mut a, &wu.cx, "Screenshot");
    assert!(matches!(a.modal, Some(Modal::Source(Src::Screen))) && vis_calls(&wu).is_empty(), "the usual screen asks first");
    a.handle(&Event::Key(Key::Char('y')), &wu.cx);
    pump(&mut a, &wu.cx);
    a.handle(&Event::Key(Key::Ctrl('\n')), &wu.cx);
    pump(&mut a, &wu.cx);
    assert_eq!(vis_calls(&wu).len(), 1, "the usual screen sent the screen after the yes");
    assert!(lab_audit(&wu.cx).iter().any(|l| l.starts_with("lab.screen")), "{:?}", lab_audit(&wu.cx));
    let mut sdk = Sdk::new(&ws, 1280, 720);
    let said = sdk.host.app.run_tool("lab_picture_ask", &serde_json::json!({ "question": "What is on the screen?", "source": "screen" }).to_string()).unwrap_err();
    assert_eq!(said, iyakki_app_lab::SCREEN_PARKED_WORDS, "the SDK app says the screen is parked");
    assert!(!sdk.controls(1280, 720).iter().any(|n| n.contains("Screen")), "no Screen control is offered");
    assert!(vis_calls(&ws).is_empty() && !lab_audit(&ws.cx).iter().any(|l| l.starts_with("lab.screen")), "nothing was sent and nothing was audited");
}

/// F-SDK-7424, the clipboard picture: with no picture on the clipboard both say so in words and send nothing; with one, the same picture goes to the model with the same
/// audit lines.
#[test]
fn both_screens_take_a_clipboard_picture_say_when_there_is_none_and_send_the_same_picture() {
    let _clip = iyakki_testkit::process_lock(iyakki_testkit::names::CLIPBOARD); // the clipboard is one per process
    let (wu, ws) = (world("lab-par-clip-usual", true), world("lab-par-clip-sdk", true));
    let ask = serde_json::json!({ "question": "What is this?", "source": "clipboard" }).to_string();
    let mut a = app(&wu);
    a.switch(Tab::Vision);
    a.question.set("What is this?");
    let mut sdk = Sdk::new(&ws, 1280, 720);
    // nothing on the clipboard: the SDK app asks first, and after the Allow it says what to do (it lists the pictures now, KI-39804)
    crate::ui::clipboard::clear();
    click(&mut a, &wu.cx, "Clipboard picture");
    let usual = a.status_text().map(|(t, _)| t.to_string()).unwrap_or_default();
    sdk.host.app.run_tool("lab_picture_ask", &ask).unwrap();
    sdk.tap("Allow");
    let said = sdk.host.app.message().map(|m| m.0.clone()).unwrap_or_default();
    assert!(usual.contains("no picture") && said.contains("no picture"), "{usual} / {said}");
    assert!(vis_calls(&wu).is_empty() && vis_calls(&ws).is_empty(), "nothing was sent");
    // a picture on the clipboard: the SDK app takes the newest of its list when the tool names it (`clipboard:1`), after the person's Allow
    crate::ui::clipboard::copy_image(30, 20, vec![180; 30 * 20 * 4]);
    click(&mut a, &wu.cx, "Clipboard picture");
    pump(&mut a, &wu.cx);
    a.handle(&Event::Key(Key::Ctrl('\n')), &wu.cx);
    pump(&mut a, &wu.cx);
    let ask1 = serde_json::json!({ "question": "What is this?", "source": "clipboard:1" }).to_string();
    sdk.host.app.run_tool("lab_picture_ask", &ask1).unwrap();
    sdk.tap("Allow");
    // the Allow chose the newest picture; the next plain ask goes
    sdk.host.app.run_tool("lab_picture_ask", &ask).unwrap();
    sdk.finish();
    let (cu, cs) = (vis_calls(&wu), vis_calls(&ws));
    assert_eq!((cu.len(), cs.len()), (1, 1), "one request each");
    assert_eq!(cu[0].images, cs[0].images, "the same shrunk clipboard picture reaches the model");
    // A difference kept on purpose (KI-39804): the SDK app lists the clipboard's pictures and audits the one the person picked.
    let mut sdk_lines = lab_audit(&ws.cx);
    assert!(sdk_lines.contains(&"lab.clipboard.pick picture 1".to_string()), "{sdk_lines:?}");
    sdk_lines.retain(|l| !l.starts_with("lab.clipboard.pick"));
    assert_eq!(lab_audit(&wu.cx), sdk_lines, "the same audit lines, but for the pick");
}
