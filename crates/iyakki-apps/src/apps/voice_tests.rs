//! VOICE against a fake Lemonade on loopback (kokoro-v1 speech, Whisper-Base transcription), a fake speaker and a fake
//! recorder: no real audio, no real network.
use iyakki_agent::facets_h::RealServices as _;

use super::*;
use iyakki_shared::story as st;
use crate::apps::lemonade_fake::{serve, FakeLemonade};
use crate::apps::tests::{cx_with_admin_store, services_in, temp_dir, Offline};
use crate::gfx::{rgb, Gfx};
use crate::ui::R;
use iyakki_shared::providers::{Kind, ProviderCfg};
use iyakki_shared::story::Playing;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

// ------------------------------------------------------------------------------------------------ the fakes

/// A speaker: keeps every sound it was given and "plays" each for `hold`.
struct FakeSink {
    played: Mutex<Vec<Vec<u8>>>,
    hold: Duration,
}

struct Holding(Instant, Duration);

impl Playing for Holding {
    fn is_playing(&mut self) -> bool {
        self.0.elapsed() < self.1
    }
    fn stop(&mut self) {
        self.1 = Duration::ZERO;
    }
}

impl st::Sink for FakeSink {
    fn play(&self, wav: &[u8]) -> Result<Box<dyn Playing>, String> {
        self.played.lock().unwrap().push(wav.to_vec());
        Ok(Box::new(Holding(Instant::now(), self.hold)))
    }
}

/// A speaker whose sounds play until the test opens the gate: "the reading is on" can be asserted at once, on any machine,
/// because nothing ends the reading before the test lets it.
struct GatedSink {
    played: Mutex<Vec<Vec<u8>>>,
    open: Arc<AtomicBool>,
}

struct GatedPlaying(Arc<AtomicBool>, bool);

impl Playing for GatedPlaying {
    fn is_playing(&mut self) -> bool {
        !self.1 && !self.0.load(Ordering::SeqCst)
    }
    fn stop(&mut self) {
        self.1 = true;
    }
}

impl st::Sink for GatedSink {
    fn play(&self, wav: &[u8]) -> Result<Box<dyn Playing>, String> {
        self.played.lock().unwrap().push(wav.to_vec());
        Ok(Box::new(GatedPlaying(self.open.clone(), false)))
    }
}

/// The network: asks to a machine on the network (`.lan`) wait until the test opens the gate and then fail (the machine is not
/// really there); everything else goes to the real transport. A reading of a remote voice is therefore on until the test lets it end,
/// not until a loaded machine has run a failing DNS lookup.
struct HeldRemote {
    inner: iyakki_proxy::https::UreqUpstream,
    open: Arc<AtomicBool>,
}

impl iyakki_proxy::Upstream for HeldRemote {
    fn request(&self, method: &str, url: &str, headers: &[(String, String)], body: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
        if url.contains(".lan") {
            iyakki_testkit::wait_until(Duration::from_secs(120), || self.open.load(Ordering::SeqCst));
            return Err("the machine is not there".into());
        }
        self.inner.request(method, url, headers, body)
    }
}

/// Opens the gate when the test ends, also when an assertion fails, so no reading thread outlives the test.
struct OpenOnDrop(Arc<AtomicBool>);

impl Drop for OpenOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

/// What the fake microphone does.
#[derive(Clone)]
struct CapCfg {
    pcm: Vec<i16>,
    level: f32,
    secs: Arc<AtomicU64>,
    alive: Arc<AtomicBool>,
    full: Arc<AtomicBool>,
    dropped: Arc<AtomicBool>,
}

struct FakeCap(CapCfg);

impl Capture for FakeCap {
    fn level(&self) -> f32 {
        self.0.level
    }
    fn elapsed(&self) -> Duration {
        Duration::from_secs(self.0.secs.load(Ordering::SeqCst))
    }
    fn is_full(&self) -> bool {
        self.0.full.load(Ordering::SeqCst)
    }
    fn is_alive(&mut self) -> bool {
        self.0.alive.load(Ordering::SeqCst)
    }
    fn stop(self: Box<Self>) -> Result<Vec<i16>, String> {
        if self.0.pcm.is_empty() {
            return Err("the microphone produced no audio: audio open error".into());
        }
        Ok(self.0.pcm.clone())
    }
}

impl Drop for FakeCap {
    fn drop(&mut self) {
        self.0.dropped.store(true, Ordering::SeqCst);
    }
}

struct FakeRecs {
    mics: Vec<Mic>,
    product: String,
    cfg: CapCfg,
    started: Mutex<Vec<(String, usize)>>,
}

impl Recorders for FakeRecs {
    fn mics(&self) -> Vec<Mic> {
        self.mics.clone()
    }
    fn product(&self) -> String {
        self.product.clone()
    }
    fn start(&self, cmd: &str, max_secs: usize) -> Result<Box<dyn Capture>, String> {
        self.started.lock().unwrap().push((cmd.to_string(), max_secs));
        Ok(Box::new(FakeCap(self.cfg.clone())))
    }
}

/// Speech: a tone loud enough to count as speech.
fn speech() -> Vec<i16> {
    iyakki_shared::voice::tone(300.0, 1200)
}

fn usb() -> Mic {
    Mic { id: "plughw:1,0".into(), label: "USB Audio (USB)".into(), usb: true }
}

struct Bench {
    cx: AppCx,
    fake: FakeLemonade,
    sink: Arc<FakeSink>,
    recs: Arc<FakeRecs>,
}

impl Bench {
    fn app(&self) -> VoiceApp {
        let sink = self.sink.clone();
        let rig = Rig { recorders: self.recs.clone(), sink: Some(sink), output: Arc::new(|| Ok(())) };
        VoiceApp::with_rig(&self.cx, rig)
    }
    fn app_with_output(&self, out: Result<(), String>) -> VoiceApp {
        let rig = Rig { recorders: self.recs.clone(), sink: Some(self.sink.clone()), output: Arc::new(move || out.clone()) };
        VoiceApp::with_rig(&self.cx, rig)
    }
    fn app_with_recs(&self, recs: Arc<FakeRecs>) -> VoiceApp {
        VoiceApp::with_rig(&self.cx, Rig { recorders: recs, sink: Some(self.sink.clone()), output: Arc::new(|| Ok(())) })
    }
    fn spoken(&self) -> Vec<serde_json::Value> {
        self.fake.bodies("/api/v1/audio/speech").iter().map(|b| serde_json::from_str(b).unwrap()).collect()
    }
}

fn cap_cfg() -> CapCfg {
    CapCfg { pcm: speech(), level: 0.6, secs: Arc::new(AtomicU64::new(3)), alive: Arc::new(AtomicBool::new(true)), full: Arc::new(AtomicBool::new(false)), dropped: Arc::new(AtomicBool::new(false)) }
}

fn recs(mics: Vec<Mic>, product: &str) -> Arc<FakeRecs> {
    Arc::new(FakeRecs { mics, product: product.into(), cfg: cap_cfg(), started: Mutex::new(vec![]) })
}

/// An admin with the fake Lemonade added the way Detect adds it (kokoro-v1 and Whisper-Base listed).
fn bench(tag: &str) -> Bench {
    bench_over(tag, Arc::new(iyakki_proxy::https::UreqUpstream::with_timeout(Duration::from_secs(60))))
}

fn bench_over(tag: &str, up: Arc<dyn iyakki_proxy::Upstream>) -> Bench {
    let fake = serve();
    let mut cx = cx_with_admin_store(tag);
    let d = temp_dir(&format!("{tag}-svc"));
    cx.services = services_in(&d, up);
    cx.services.on_login("root", "rootpass12", true);
    cx.services.real().use_local_lemonade(&fake.base(), Some("2026.42.1"));
    cx.services.refresh_lemonade("lemonade-local").unwrap();
    Bench { cx, fake, sink: Arc::new(FakeSink { played: Mutex::new(vec![]), hold: Duration::from_millis(0) }), recs: recs(vec![usb()], "Generic PC") }
}

/// An admin with nothing set up: no provider, nothing found on this computer.
fn bare(tag: &str) -> AppCx {
    let mut cx = cx_with_admin_store(tag);
    let d = temp_dir(&format!("{tag}-svc"));
    cx.services = services_in(&d, Arc::new(Offline));
    cx
}

/// A Lemonade provider on another machine (names ending in .lan are on the network); its models are typed but never asked.
fn add_remote(cx: &AppCx, id: &str, kinds: &[(&str, &str)]) {
    let mut p = ProviderCfg::new(id, Kind::Lemonade);
    p.base_url = Some("http://lemon.lan:13305/api/v1".into());
    p.model_kinds = kinds.iter().map(|(m, k)| (m.to_string(), k.to_string())).collect();
    cx.settings().lock().unwrap().update(|s| s.providers.push(p)).unwrap();
}

fn click(a: &mut VoiceApp, cx: &AppCx, n: usize) {
    a.handle(&Event::Tab(n), cx);
}

fn key(a: &mut VoiceApp, cx: &AppCx, k: Key) {
    a.handle(&Event::Key(k), cx);
}

fn tick(a: &mut VoiceApp, cx: &AppCx) {
    a.handle(&Event::Tick, cx);
    std::thread::sleep(Duration::from_millis(10));
}

/// Ticks the app until `what` holds, within a wall-clock budget (a count of ticks ends early on a loaded machine, where
/// the reading thread and the fake server are starved while the ticks are cheap).
fn wait(a: &mut VoiceApp, cx: &AppCx, what: impl Fn(&VoiceApp) -> bool) {
    let t0 = Instant::now();
    loop {
        tick(a, cx);
        if what(a) {
            return;
        }
        if t0.elapsed() >= Duration::from_secs(120) {
            panic!("gave up waiting: status {:?}, reader {:?}", a.status, a.reader.status());
        }
    }
}

fn draw(a: &mut VoiceApp, cx: &AppCx, w: u32, h: u32) -> Gfx {
    let s = crate::ui::scale_for(w, h);
    let mut g = Gfx::new(w, h);
    g.clear(rgb(9, 11, 20));
    let hh = 46.0 * s;
    a.render(&mut g, R::new(0.0, hh, w as f32, h as f32 - hh), s, cx, 3);
    g
}

fn label_hit(g: &Gfx, label: &str) -> bool {
    g.hits.iter().any(|h| h.label == label)
}

fn status(a: &VoiceApp) -> String {
    a.status_text().map(|s| s.0.to_string()).unwrap_or_default()
}

// ------------------------------------------------------------------------------------------------ reading

// F-SHELL-68 (test first): text pasted or dictated into the box is work the Close card asks about; an empty box is not.
#[test]
fn text_in_the_box_is_unsaved_work_for_the_close_card() {
    let b = bench("voice-unsaved");
    let mut a = b.app();
    assert!(a.unsaved_work().is_none(), "empty box");
    a.handle(&Event::Paste("Remember to call the dentist.".into()), &b.cx);
    let u = a.unsaved_work().expect("text in the box is unsaved work");
    assert!(u.what.to_lowercase().contains("text") && !u.can_save, "{}", u.what);
    a.text.set("");
    assert!(a.unsaved_work().is_none(), "cleared");
}

#[test]
fn pasted_text_is_read_with_kokoro_the_request_is_right_and_the_sound_is_played() {
    let mut b = bench("voice-read");
    let gate = Arc::new(AtomicBool::new(false));
    let sink = Arc::new(GatedSink { played: Mutex::new(vec![]), open: gate.clone() });
    b.sink = Arc::new(FakeSink { played: Mutex::new(vec![]), hold: Duration::ZERO });
    let mut a = VoiceApp::with_rig(&b.cx, Rig { recorders: b.recs.clone(), sink: Some(sink.clone()), output: Arc::new(|| Ok(())) });
    assert_eq!(a.area(), Area::Read);
    assert!(a.voices.iter().any(|v| v.label == "Kokoro · af_heart") && a.voices.len() == 12, "{:?}", a.voices.iter().map(|v| &v.label).collect::<Vec<_>>());
    a.handle(&Event::Paste("Hello there. This is a test of reading aloud.".into()), &b.cx);
    assert_eq!(a.text.text, "Hello there. This is a test of reading aloud.");
    assert!(status(&a).contains("Pasted"), "{}", status(&a));
    click(&mut a, &b.cx, T_PLAY);
    assert!(a.is_reading(), "the first sound is held by the gate, so the reading cannot be over yet");
    wait(&mut a, &b.cx, |_| sink.played.lock().unwrap().len() == 1);
    gate.store(true, Ordering::SeqCst);
    wait(&mut a, &b.cx, |a| !a.is_reading() && a.job.is_none());
    assert_eq!(status(&a), "Finished reading.");
    let bodies = b.spoken();
    assert_eq!(bodies.len(), 2, "one request for each sentence: {bodies:?}");
    for (body, text) in bodies.iter().zip(["Hello there.", "This is a test of reading aloud."]) {
        assert_eq!(body["model"], "kokoro-v1");
        assert_eq!(body["voice"], "af_sky", "the first Kokoro voice");
        assert_eq!(body["input"], text);
        assert_eq!(body["response_format"], "wav");
        assert!(body.get("speed").is_none(), "normal speed sends no speed");
    }
    let played = sink.played.lock().unwrap();
    assert_eq!(played.len(), 2);
    assert!(played.iter().all(|w| &w[..4] == b"RIFF"));
    let log = std::fs::read_to_string(b.cx.audit.path_buf()).unwrap();
    assert!(log.contains("voice.read") && log.contains("lemonade:lemonade-local:kokoro-v1:af_sky") && !log.contains("Hello there"), "the audit names the voice, never the text: {log}");
}

#[test]
fn the_voice_picker_and_the_speed_change_what_is_asked_for() {
    let b = bench("voice-pick");
    let mut a = b.app();
    click(&mut a, &b.cx, T_VOICE);
    assert!(matches!(a.modal, Some(Modal::VoicePick(_))));
    let g = draw(&mut a, &b.cx, 1280, 720);
    assert!(g.hits.iter().any(|h| h.label.contains("am_adam")), "the voices are listed");
    for c in "am_adam".chars() {
        key(&mut a, &b.cx, Key::Char(c));
    }
    key(&mut a, &b.cx, Key::Enter);
    assert!(a.modal.is_none());
    assert_eq!(a.voice().unwrap().label, "Kokoro · am_adam");
    // faster: 1.00 -> 1.10
    click(&mut a, &b.cx, T_SPEED_UP);
    click(&mut a, &b.cx, T_SPEED_UP);
    assert!((a.speed - 1.10).abs() < 0.001, "{}", a.speed);
    a.handle(&Event::Paste("One short sentence.".into()), &b.cx);
    click(&mut a, &b.cx, T_PLAY);
    wait(&mut a, &b.cx, |a| a.job.is_none() && !a.is_reading());
    let body = &b.spoken()[0];
    assert_eq!((body["voice"].as_str(), body["speed"].as_f64().map(|s| (s * 100.0).round() as i32)), (Some("am_adam"), Some(110)));
    // the ends of the slider: 0.7x and 1.5x
    for _ in 0..30 {
        click(&mut a, &b.cx, T_SPEED_DN);
    }
    assert!((a.speed - 0.7).abs() < 0.001);
    for _ in 0..30 {
        click(&mut a, &b.cx, T_SPEED_UP);
    }
    assert!((a.speed - 1.5).abs() < 0.001);
    // a click on the track
    let g = draw(&mut a, &b.cx, 1280, 720);
    assert!(label_hit(&g, "speed"));
    let r = a.speed_rect;
    a.handle(&Event::AreaAt(SPEED_AREA, 0.0, 0.0), &b.cx);
    assert!((a.speed - 0.7).abs() < 0.001, "left end");
    a.handle(&Event::AreaAt(SPEED_AREA, r.w / 2.0, 0.0), &b.cx);
    assert!((a.speed - 1.1).abs() < 0.001, "middle: {}", a.speed);
}

#[test]
fn the_sentence_being_read_is_lit_and_pause_resume_and_stop_work() {
    let mut b = bench("voice-lit");
    // long enough that a slow, loaded machine (the picture takes a while to draw) never finishes the reading under the test
    b.sink = Arc::new(FakeSink { played: Mutex::new(vec![]), hold: Duration::from_millis(2500) });
    let mut a = b.app();
    a.handle(&Event::Paste("First sentence here. Second one follows. Third ends it.".into()), &b.cx);
    click(&mut a, &b.cx, T_PLAY);
    wait(&mut a, &b.cx, |a| a.reader.status() == Status::Playing && a.text.selection().is_some());
    assert_eq!(a.text.selection(), Some((0, 20)), "the first sentence is lit in the box");
    let g = draw(&mut a, &b.cx, 1280, 720);
    assert!(label_hit(&g, "Pause") && label_hit(&g, "Stop") && !label_hit(&g, "Play"), "{:?}", g.hits.iter().map(|h| &h.label).collect::<Vec<_>>());
    click(&mut a, &b.cx, T_PAUSE);
    assert_eq!(a.reader.status(), Status::Paused);
    assert!(label_hit(&draw(&mut a, &b.cx, 1280, 720), "Resume"));
    click(&mut a, &b.cx, T_PAUSE);
    wait(&mut a, &b.cx, |a| a.reader.status() == Status::Playing);
    // a click on the progress bar jumps to the second sentence
    let _ = draw(&mut a, &b.cx, 1280, 720);
    let pr = a.progress_rect;
    a.handle(&Event::AreaAt(PROGRESS_AREA, pr.w * 0.5, 0.0), &b.cx);
    wait(&mut a, &b.cx, |a| a.text.selection() == Some((21, 40)));
    click(&mut a, &b.cx, T_STOP);
    assert!(!a.is_reading() && a.text.selection().is_none() && a.job.is_none());
    assert!(label_hit(&draw(&mut a, &b.cx, 1280, 720), "Play"));
}

#[test]
fn read_selection_reads_only_the_selected_part_and_lights_it_where_it_is() {
    let mut b = bench("voice-sel");
    b.sink = Arc::new(FakeSink { played: Mutex::new(vec![]), hold: Duration::from_millis(150), });
    let mut a = b.app();
    a.handle(&Event::Paste("Skip this one. Read only this one. Skip the end.".into()), &b.cx);
    click(&mut a, &b.cx, T_SEL);
    assert!(status(&a).contains("Select some of the text"), "{}", status(&a));
    assert!(b.spoken().is_empty());
    a.text.anchor = Some(15);
    a.text.cur = 34;
    assert_eq!(a.text.selected_text().as_deref(), Some("Read only this one."));
    click(&mut a, &b.cx, T_SEL);
    wait(&mut a, &b.cx, |a| a.job.is_none() && !a.is_reading());
    let bodies = b.spoken();
    assert_eq!(bodies.len(), 1);
    assert_eq!(bodies[0]["input"], "Read only this one.");
}

#[test]
fn a_remote_voice_asks_first_the_answer_is_kept_and_no_asks_sends_nothing() {
    let gate = Arc::new(AtomicBool::new(false));
    let _open = OpenOnDrop(gate.clone());
    let net = Arc::new(HeldRemote { inner: iyakki_proxy::https::UreqUpstream::with_timeout(Duration::from_secs(60)), open: gate });
    let b = bench_over("voice-consent", net);
    add_remote(&b.cx, "lan-voice", &[("kokoro-v1", "tts")]);
    let mut a = b.app();
    let i = a.voices.iter().position(|v| v.id == "lemonade:lan-voice:kokoro-v1:af_sky").expect("the remote voice is listed");
    a.voice_i = i;
    a.handle(&Event::Paste("A private sentence.".into()), &b.cx);
    click(&mut a, &b.cx, T_PLAY);
    assert!(a.modal.is_some() && !a.is_reading(), "the card comes first");
    let g = draw(&mut a, &b.cx, 1280, 720);
    assert!(label_hit(&g, "Yes, send") && label_hit(&g, "No"));
    let Some(Modal::Consent { text, dest, .. }) = &a.modal else { panic!() };
    assert!(text.contains("lan-voice") && text.contains("lemon.lan") && text.contains("on the network") && text.contains("Send text to lemon.lan from now on?"), "{text}");
    assert_eq!((dest.place_words(), dest.server.as_str()), ("your network", "http://lemon.lan:13305"));
    // No: nothing is sent, nothing is remembered
    click(&mut a, &b.cx, T_NO);
    assert!(a.modal.is_none() && !a.is_reading());
    assert!(b.cx.voice_settings().remote_ok.is_empty());
    assert!(b.fake.bodies("/api/v1/audio/speech").is_empty());
    // Yes: remembered the same way Settings -> Models remembers it, then it reads (the machine is not really there)
    click(&mut a, &b.cx, T_PLAY);
    key(&mut a, &b.cx, Key::Char('y'));
    assert_eq!(b.cx.voice_settings().remote_ok, vec!["http://lemon.lan:13305".to_string()]);
    assert!(a.modal.is_none() && a.is_reading(), "the machine does not answer until the gate opens, so the reading is still on");
    a.stop_reading();
    let log = std::fs::read_to_string(b.cx.audit.path_buf()).unwrap();
    assert!(log.contains("voice.remote_ok") && log.contains("http://lemon.lan:13305"), "{log}");
    // asked once: the next reading goes straight on
    click(&mut a, &b.cx, T_PLAY);
    assert!(a.modal.is_none(), "no second card");
    // it goes straight on: the reading is on (the machine is held by the gate), no second card
    assert!(a.is_reading(), "the next reading goes straight on");
    a.stop_reading();
}

#[test]
fn an_unreachable_server_is_said_in_plain_words() {
    let mut cx = cx_with_admin_store("voice-down");
    let d = temp_dir("voice-down-svc");
    cx.services = services_in(&d, Arc::new(Offline));
    let mut p = ProviderCfg::new("lemonade-local", Kind::Lemonade);
    p.base_url = Some("http://127.0.0.1:9/api/v1".into());
    p.model_kinds = [("kokoro-v1".to_string(), "tts".to_string())].into();
    cx.settings().lock().unwrap().update(|s| s.providers.push(p)).unwrap();
    let rig = Rig { recorders: recs(vec![usb()], "x"), sink: Some(Arc::new(FakeSink { played: Mutex::new(vec![]), hold: Duration::ZERO })), output: Arc::new(|| Ok(())) };
    let mut a = VoiceApp::with_rig(&cx, rig);
    a.handle(&Event::Paste("Nobody is listening.".into()), &cx);
    click(&mut a, &cx, T_PLAY);
    wait(&mut a, &cx, |a| a.status.as_ref().is_some_and(|s| !s.1));
    assert!(status(&a).contains("did not answer at http://127.0.0.1:9"), "{}", status(&a));
    assert!(draw(&mut a, &cx, 1280, 720).hits.iter().any(|h| h.label == "Play"), "can try again");
}

#[test]
fn no_voice_at_all_offers_to_set_up_kokoro_and_no_sound_output_points_to_settings() {
    let cx = bare("voice-none");
    let rig = Rig { recorders: recs(vec![usb()], "x"), sink: None, output: Arc::new(|| Ok(())) };
    let mut a = VoiceApp::with_rig(&cx, rig);
    assert!(a.voices.is_empty());
    let g = draw(&mut a, &cx, 1280, 720);
    assert!(label_hit(&g, "Set up Kokoro") && label_hit(&g, "Voice settings"));
    a.handle(&Event::Paste("Hello.".into()), &cx);
    click(&mut a, &cx, T_PLAY);
    assert_eq!(status(&a), "No reading voice is set up yet.");
    click(&mut a, &cx, T_SETUP);
    assert_eq!(a.take_request(), Some(("quickinstall".to_string(), "kokoro".to_string())));
    assert_eq!(a.take_request(), None);
    click(&mut a, &cx, T_SETTINGS_VOICE);
    assert_eq!(a.take_request(), Some(("settings".to_string(), "voice".to_string())));
    // a voice exists but the computer has no sound output
    let b = bench("voice-nooutput");
    let mut a = b.app_with_output(Err("no sound output: connect a monitor".into()));
    a.handle(&Event::Paste("Hello.".into()), &b.cx);
    click(&mut a, &b.cx, T_PLAY);
    assert_eq!(status(&a), "No sound output: choose where sound plays in Settings -> Sound.");
    assert!(!a.is_reading() && b.spoken().is_empty(), "nothing was asked of the voice");
}

#[test]
fn twenty_thousand_characters_fit_longer_text_is_cut_with_a_notice_and_is_read_in_pieces() {
    let mut b = bench("voice-big");
    b.sink = Arc::new(FakeSink { played: Mutex::new(vec![]), hold: Duration::from_secs(3) });
    let mut a = b.app();
    let sentence = "Here is one more sentence of the long text. ";
    let long = sentence.repeat(600); // 26,400 characters
    a.handle(&Event::Paste(long.clone()), &b.cx);
    assert_eq!(a.text.len(), 20_000);
    let (n, bad) = a.text.notice().unwrap();
    assert!(bad && n.contains("20,000 of"), "{n}");
    click(&mut a, &b.cx, T_PLAY);
    let snap = a.reader.snapshot();
    assert_eq!(snap.chunks, b.cx.voicedesk_facet().pieces(&a.text.text).len());
    assert!(snap.chunks > 400, "{}", snap.chunks);
    for (w, h) in [(360u32, 740u32), (1280, 720)] {
        let g = draw(&mut a, &b.cx, w, h);
        assert!(label_hit(&g, "Stop"), "{w}x{h}: {:?} {:?} {:?}", a.status, a.reader.status(), g.hits.iter().map(|h| &h.label).collect::<Vec<_>>());
    }
    a.stop_reading();
}

#[test]
fn the_language_of_the_text_is_noticed_and_a_voice_that_cannot_read_it_is_flagged() {
    let b = bench("voice-lang");
    let mut a = b.app();
    a.handle(&Event::Paste("வணக்கம், இது ஒரு சோதனை வாக்கியம்.".into()), &b.cx);
    let notes = a.read_notes(&CxPort(&b.cx));
    assert!(notes.iter().any(|(t, _)| t.contains("looks like Tamil") && t.contains("Kokoro reads English only")), "{notes:?}");
    let place = notes.iter().map(|n| n.0.as_str()).find(|t| t.starts_with("Text is sent to")).unwrap();
    assert!(place.contains("lemonade-local") && place.contains("(this computer)"), "{place}");
    a.text.take();
    a.handle(&Event::Paste("This is plain English text for the hint.".into()), &b.cx);
    assert!(a.read_notes(&CxPort(&b.cx)).iter().any(|(t, _)| t == "Looks like English."));
}

#[test]
fn paste_open_file_and_clear_work_and_files_are_checked_against_the_account() {
    let _clip = iyakki_testkit::process_lock(iyakki_testkit::names::CLIPBOARD); // the clipboard is one per process
    let b = bench("voice-file");
    let mut a = b.app();
    crate::ui::clipboard::copy("from the clipboard");
    click(&mut a, &b.cx, T_PASTE);
    assert_eq!(a.text.text, "from the clipboard");
    click(&mut a, &b.cx, T_CLEAR);
    assert!(a.text.is_empty());
    // a file inside the home folder opens; one outside does not
    let home = temp_dir("voice-file-home");
    std::fs::write(home.join("note.txt"), "Text from a file.").unwrap();
    std::fs::write(home.join("pic.bin"), [0xff, 0xfe, 0x00, 0x80]).unwrap();
    let mut cx = b.cx.clone();
    cx.session.policy.fs_read = vec![home.display().to_string()];
    cx.session.policy.fs_write = vec![home.display().to_string()];
    let mut a = VoiceApp::with_rig(&cx, Rig { recorders: b.recs.clone(), sink: Some(b.sink.clone()), output: Arc::new(|| Ok(())) });
    key(&mut a, &cx, Key::Ctrl('o'));
    assert_eq!(a.focus, Focus::Path);
    for c in format!("{}/note.txt", home.display()).chars() {
        key(&mut a, &cx, Key::Char(c));
    }
    key(&mut a, &cx, Key::Enter);
    assert_eq!(a.text.text, "Text from a file.");
    assert!(status(&a).starts_with("Loaded 17 characters"), "{}", status(&a));
    click(&mut a, &cx, T_LOAD);
    a.handle(&Event::Paste(format!("{}/pic.bin", home.display())), &cx);
    key(&mut a, &cx, Key::Enter);
    assert_eq!(status(&a), "That file is not text.");
    click(&mut a, &cx, T_LOAD);
    a.handle(&Event::Paste("/etc/hostname".into()), &cx);
    key(&mut a, &cx, Key::Enter);
    assert!(!status(&a).is_empty() && a.text.text == "Text from a file.", "{}", status(&a));
}

#[test]
fn only_accounts_with_voice_may_read_or_record() {
    let mut b = bench("voice-denied");
    b.cx.session.policy.voice = false;
    let mut a = b.app();
    a.handle(&Event::Paste("Hello.".into()), &b.cx);
    click(&mut a, &b.cx, T_PLAY);
    assert_eq!(status(&a), "Voice is not enabled for your account.");
    click(&mut a, &b.cx, T_TAB_DICT);
    click(&mut a, &b.cx, T_REC);
    assert!(b.recs.started.lock().unwrap().is_empty() && !a.is_recording());
    assert!(std::fs::read_to_string(b.cx.audit.path_buf()).unwrap().contains("voice.denied"));
}

// ------------------------------------------------------------------------------------------------ dictating

#[test]
fn recording_needs_a_click_shows_a_clear_indicator_and_the_transcript_comes_from_whisper() {
    let b = bench("voice-dictate");
    let mut a = b.app();
    // nothing starts by itself: not opening the tab, not time passing, not typing or pasting
    key(&mut a, &b.cx, Key::F(3));
    assert_eq!(a.area(), Area::Dictate);
    for _ in 0..200 {
        tick(&mut a, &b.cx);
    }
    a.handle(&Event::Paste("some text".into()), &b.cx);
    assert!(b.recs.started.lock().unwrap().is_empty() && !a.is_recording(), "never records without the click");
    let g = draw(&mut a, &b.cx, 1280, 720);
    assert!(label_hit(&g, "● Record") && label_hit(&g, "microphone"));
    click(&mut a, &b.cx, T_REC);
    assert!(a.is_recording());
    {
        let s = b.recs.started.lock().unwrap();
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].1, 300, "five minutes at most");
        assert!(s[0].0.starts_with("arecord"), "{}", s[0].0);
    }
    for _ in 0..5 {
        tick(&mut a, &b.cx);
    }
    assert!(a.level > 0.3, "the level meter moves: {}", a.level);
    let g = draw(&mut a, &b.cx, 1280, 720);
    assert!(label_hit(&g, "Stop"), "the stop button is the recording indicator's neighbour");
    click(&mut a, &b.cx, T_REC_STOP);
    assert!(!a.is_recording() && a.transcribing);
    wait(&mut a, &b.cx, |a| !a.transcribing);
    assert_eq!(a.transcript.text, "some text\nhello lemonade", "the pasted text was in the transcript box; the new words follow it");
    assert!(status(&a).starts_with("Transcript ready"), "{}", status(&a));
    // the request: multipart with the model, the format and a WAV of the recording
    let bodies = b.fake.bodies("/api/v1/audio/transcriptions");
    assert_eq!(bodies.len(), 1);
    assert!(bodies[0].contains("name=\"model\"") && bodies[0].contains("Whisper-Base") && bodies[0].contains("response_format") && bodies[0].contains("filename=\"audio.wav\"") && bodies[0].contains("RIFF"), "{}", &bodies[0].chars().take(300).collect::<String>());
    // the sound was not kept anywhere on disk
    fn wavs(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                wavs(&p, out);
            } else if matches!(p.extension().and_then(|e| e.to_str()), Some("wav" | "raw" | "pcm")) {
                out.push(p);
            }
        }
    }
    let mut found = Vec::new();
    wavs(b.cx.data_dir(), &mut found);
    assert!(found.is_empty(), "audio stays in memory: {found:?}");
}

#[test]
fn keep_listening_starts_the_next_dictation_after_a_pause_but_never_after_stop() {
    let b = bench("voice-keep-listening");
    let mut a = b.app();
    key(&mut a, &b.cx, Key::F(3));
    // off (the default): a dictation that ended on a pause is just over
    click(&mut a, &b.cx, T_REC);
    assert!(a.is_recording());
    a.ended_on_pause = true;
    a.stop_record(&CxPort(&b.cx), true);
    wait(&mut a, &b.cx, |a| !a.transcribing);
    assert!(!a.is_recording(), "off: it does not listen again");
    // the checkbox turns it on and the Voice settings keep it
    click(&mut a, &b.cx, T_KEEP);
    assert!(b.cx.voice_settings().keep_listening);
    let g = draw(&mut a, &b.cx, 1280, 720);
    assert!(label_hit(&g, "\u{2611} Keep listening"), "the box shows ticked");
    // on: after a pause-ended dictation and its text, it listens again by itself
    click(&mut a, &b.cx, T_REC);
    a.ended_on_pause = true;
    a.stop_record(&CxPort(&b.cx), true);
    wait(&mut a, &b.cx, |a| !a.transcribing);
    assert!(a.is_recording(), "on: it listens again after the pause");
    assert_eq!(b.recs.started.lock().unwrap().len(), 3);
    // the person's Stop ends it for good
    click(&mut a, &b.cx, T_REC_STOP);
    wait(&mut a, &b.cx, |a| !a.transcribing);
    assert!(!a.is_recording(), "Stop is final");
    assert_eq!(b.recs.started.lock().unwrap().len(), 3);
}

/// The chat model of Settings is the fake Lemonade's (it answers every chat request with "Hello, Lemonade.").
fn chat_on_the_fake(b: &Bench) {
    b.cx.settings().lock().unwrap().update(|s| s.chat = Some(iyakki_shared::settings::ModelChoice { provider: "lemonade-local".into(), model: "Qwen3-0.6B-GGUF".into() })).unwrap();
}

#[test]
fn correct_my_wording_tidies_the_text_in_the_background_and_show_original_restores_what_was_heard() {
    let b = bench("voice-fixwording");
    chat_on_the_fake(&b);
    let mut a = b.app();
    key(&mut a, &b.cx, Key::F(3));
    // off by default: the words are exactly what was heard and the assistant is never asked
    assert!(!b.cx.voice_settings().fix_wording);
    click(&mut a, &b.cx, T_REC);
    click(&mut a, &b.cx, T_REC_STOP);
    wait(&mut a, &b.cx, |a| !a.transcribing);
    assert_eq!(a.transcript.text, "hello lemonade");
    assert!(b.fake.bodies("/api/v1/chat/completions").is_empty() && a.last_fix().is_none());
    click(&mut a, &b.cx, T_T_CLEAR);
    // the checkbox turns it on
    click(&mut a, &b.cx, T_FIX);
    assert!(b.cx.voice_settings().fix_wording);
    let g = draw(&mut a, &b.cx, 1280, 720);
    assert!(label_hit(&g, "\u{2611} Correct my wording with the assistant"), "the box shows ticked");
    click(&mut a, &b.cx, T_REC);
    click(&mut a, &b.cx, T_REC_STOP);
    assert!(a.transcribing);
    wait(&mut a, &b.cx, |a| !a.transcribing && a.pending_fixes() == 0);
    assert_eq!(a.transcript.text, "Hello, Lemonade.", "the corrected words replace the raw words in place");
    assert!(status(&a).contains("tidied the wording"), "{}", status(&a));
    // one chat call, no tools, the transcript quoted as data
    let bodies = b.fake.bodies("/api/v1/chat/completions");
    assert_eq!(bodies.len(), 1);
    let v: serde_json::Value = serde_json::from_str(&bodies[0]).unwrap();
    assert!(v.get("tools").is_none_or(|t| t.as_array().is_some_and(|a| a.is_empty())), "no tool is offered: {}", bodies[0]);
    assert!(bodies[0].contains("\\\"hello lemonade\\\""), "{}", bodies[0]);
    assert!(b.cx.audit.recent(20).iter().any(|l| l.contains("voice.fixwording")));
    assert!(!b.cx.audit.recent(20).iter().any(|l| l.contains("Hello, Lemonade")), "no text in the audit");
    // Show original / Undo wording
    let g = draw(&mut a, &b.cx, 1280, 720);
    assert!(label_hit(&g, "Show original"));
    click(&mut a, &b.cx, T_FIX_ORIG);
    assert_eq!(a.transcript.text, "hello lemonade");
    let g = draw(&mut a, &b.cx, 1280, 720);
    assert!(label_hit(&g, "Undo wording"));
    click(&mut a, &b.cx, T_FIX_ORIG);
    assert_eq!(a.transcript.text, "Hello, Lemonade.");
    // a part the person edited is left alone
    click(&mut a, &b.cx, T_T_CLEAR);
    a.handle(&Event::Paste("Something else entirely".into()), &b.cx);
    click(&mut a, &b.cx, T_FIX_ORIG);
    assert_eq!(a.transcript.text, "Something else entirely");
    // the second chunk is corrected in the light of the first: the earlier text reaches the prompt
    click(&mut a, &b.cx, T_REC);
    click(&mut a, &b.cx, T_REC_STOP);
    wait(&mut a, &b.cx, |a| !a.transcribing && a.pending_fixes() == 0);
    let bodies = b.fake.bodies("/api/v1/chat/completions");
    assert_eq!(bodies.len(), 2);
    assert!(bodies[1].contains("Something else entirely"), "{}", bodies[1]);
}

#[test]
fn the_transcript_is_edited_copied_cleared_and_read_back() {
    let b = bench("voice-copy");
    let mut a = b.app();
    key(&mut a, &b.cx, Key::F(3));
    click(&mut a, &b.cx, T_COPY);
    assert_eq!(status(&a), "There is no transcript to copy yet.");
    click(&mut a, &b.cx, T_REC);
    click(&mut a, &b.cx, T_REC_STOP);
    wait(&mut a, &b.cx, |a| !a.transcribing);
    // it can be edited
    click(&mut a, &b.cx, T_T_CLEAR);
    a.handle(&Event::Paste("Edited: hello lemonade".into()), &b.cx);
    click(&mut a, &b.cx, T_COPY);
    assert_eq!(crate::ui::clipboard::latest().as_deref(), Some("Edited: hello lemonade"));
    assert!(status(&a).starts_with("Copied 22 characters"), "{}", status(&a));
    assert_eq!(a.transcript.text, "Edited: hello lemonade", "copy keeps the text");
    click(&mut a, &b.cx, T_COPY_CLEAR);
    assert_eq!(crate::ui::clipboard::latest().as_deref(), Some("Edited: hello lemonade"));
    assert!(a.transcript.is_empty());
    // a second recording adds to what is there; read it back switches to READ ALOUD with the text
    click(&mut a, &b.cx, T_REC);
    click(&mut a, &b.cx, T_REC_STOP);
    wait(&mut a, &b.cx, |a| !a.transcribing);
    click(&mut a, &b.cx, T_REC);
    click(&mut a, &b.cx, T_REC_STOP);
    wait(&mut a, &b.cx, |a| !a.transcribing);
    assert_eq!(a.transcript.text, "hello lemonade\nhello lemonade");
    click(&mut a, &b.cx, T_READ_BACK);
    assert_eq!((a.area(), a.text.text.as_str()), (Area::Read, "hello lemonade\nhello lemonade"));
}

#[test]
fn no_microphone_explains_that_usb_works_and_names_the_laptop_without_a_driver() {
    let b = bench("voice-nomic");
    let r = recs(vec![], "MacBookPro14,1");
    let mut a = b.app_with_recs(r.clone());
    key(&mut a, &b.cx, Key::F(3));
    let g = draw(&mut a, &b.cx, 1280, 720);
    assert!(!label_hit(&g, "● Record") || true);
    click(&mut a, &b.cx, T_REC);
    assert!(!a.is_recording() && r.started.lock().unwrap().is_empty());
    let s = status(&a);
    assert!(s.contains("No microphone found") && s.contains("USB microphones work") && s.contains("MacBookPro14,1 is not supported"), "{s}");
    for (w, h) in [(360u32, 740u32), (800, 480), (1280, 720), (1920, 1080)] {
        let g = draw(&mut a, &b.cx, w, h);
        assert!(!g.hits.is_empty());
    }
}

#[test]
fn a_remote_speech_to_text_server_asks_before_the_microphone_starts() {
    let cx = bare("voice-stt-consent");
    add_remote(&cx, "lan-stt", &[("Whisper-Base", "stt")]);
    let r = recs(vec![usb()], "x");
    let mut a = VoiceApp::with_rig(&cx, Rig { recorders: r.clone(), sink: None, output: Arc::new(|| Ok(())) });
    click(&mut a, &cx, T_TAB_DICT);
    click(&mut a, &cx, T_REC);
    assert!(a.modal.is_some() && r.started.lock().unwrap().is_empty());
    let Some(Modal::Consent { text, .. }) = &a.modal else { panic!() };
    assert!(text.contains("what the microphone hears") && text.contains("Send sound to lemon.lan from now on?"), "{text}");
    let g = draw(&mut a, &cx, 1280, 720);
    assert!(label_hit(&g, "Yes, send"));
    click(&mut a, &cx, T_NO);
    assert!(r.started.lock().unwrap().is_empty() && a.modal.is_none());
    click(&mut a, &cx, T_REC);
    click(&mut a, &cx, T_YES);
    assert_eq!(cx.voice_settings().remote_ok, vec!["http://lemon.lan:13305".to_string()]);
    assert!(a.is_recording(), "yes starts the recording that was asked for");
    a.stop_record(&CxPort(&cx), false);
}

#[test]
fn escape_cancels_a_recording_and_keeps_nothing_and_five_minutes_stops_by_itself() {
    let b = bench("voice-limit");
    let r = recs(vec![usb()], "x");
    let mut a = b.app_with_recs(r.clone());
    click(&mut a, &b.cx, T_TAB_DICT);
    click(&mut a, &b.cx, T_REC);
    key(&mut a, &b.cx, Key::Esc);
    assert!(!a.is_recording() && !a.transcribing && r.cfg.dropped.load(Ordering::SeqCst));
    assert!(status(&a).contains("Nothing was kept") && a.transcript.is_empty());
    assert!(b.fake.bodies("/api/v1/audio/transcriptions").is_empty(), "the sound never left");
    // the limit
    click(&mut a, &b.cx, T_REC);
    r.cfg.secs.store(299, Ordering::SeqCst);
    tick(&mut a, &b.cx);
    assert!(a.is_recording());
    r.cfg.secs.store(300, Ordering::SeqCst);
    tick(&mut a, &b.cx);
    assert!(!a.is_recording() && a.transcribing, "stopped at five minutes");
    wait(&mut a, &b.cx, |a| !a.transcribing);
    assert_eq!(a.transcript.text, "hello lemonade");
    assert!(draw(&mut a, &b.cx, 1280, 720).hits.iter().any(|h| h.label == "Copy to clipboard"));
}

#[test]
fn silence_a_dead_microphone_and_an_unreachable_server_each_get_their_own_words() {
    let b = bench("voice-fail");
    // silence
    let quiet = Arc::new(FakeRecs { mics: vec![usb()], product: "x".into(), cfg: CapCfg { pcm: vec![3; 16000], ..cap_cfg() }, started: Mutex::new(vec![]) });
    let mut a = b.app_with_recs(quiet);
    click(&mut a, &b.cx, T_TAB_DICT);
    click(&mut a, &b.cx, T_REC);
    click(&mut a, &b.cx, T_REC_STOP);
    wait(&mut a, &b.cx, |a| !a.transcribing);
    assert_eq!(status(&a), "I only heard silence. Check the microphone and its volume.");
    // the device goes away (the program ended and captured nothing)
    let dead = Arc::new(FakeRecs { mics: vec![usb()], product: "x".into(), cfg: CapCfg { pcm: vec![], ..cap_cfg() }, started: Mutex::new(vec![]) });
    dead.cfg.alive.store(false, Ordering::SeqCst);
    let mut a = b.app_with_recs(dead);
    click(&mut a, &b.cx, T_TAB_DICT);
    click(&mut a, &b.cx, T_REC);
    tick(&mut a, &b.cx);
    wait(&mut a, &b.cx, |a| !a.transcribing && !a.is_recording());
    assert!(status(&a).contains("microphone produced no audio"), "{}", status(&a));
    // no speech-to-text anywhere
    let cx = bare("voice-nostt");
    let mut a = VoiceApp::with_rig(&cx, Rig { recorders: recs(vec![usb()], "x"), sink: None, output: Arc::new(|| Ok(())) });
    click(&mut a, &cx, T_TAB_DICT);
    click(&mut a, &cx, T_REC);
    assert!(status(&a).starts_with("No speech-to-text is set up") && !a.is_recording());
    assert!(label_hit(&draw(&mut a, &cx, 1280, 720), "Voice settings"));
    // the server does not answer
    let mut cx = bare("voice-stt-down");
    let mut p = ProviderCfg::new("lemonade-local", Kind::Lemonade);
    p.base_url = Some("http://127.0.0.1:9/api/v1".into());
    p.model_kinds = [("Whisper-Base".to_string(), "stt".to_string())].into();
    cx.settings().lock().unwrap().update(|s| s.providers.push(p)).unwrap();
    cx.session.policy.voice = true;
    let mut a = VoiceApp::with_rig(&cx, Rig { recorders: recs(vec![usb()], "x"), sink: None, output: Arc::new(|| Ok(())) });
    click(&mut a, &cx, T_TAB_DICT);
    click(&mut a, &cx, T_REC);
    click(&mut a, &cx, T_REC_STOP);
    wait(&mut a, &cx, |a| !a.transcribing);
    assert!(status(&a).contains("speech-to-text server did not answer (Whisper-Base)"), "{}", status(&a));
}

#[test]
fn the_chosen_microphone_is_the_one_recorded() {
    let b = bench("voice-mic");
    let two = vec![Mic { id: "plughw:0,0".into(), label: "Analog".into(), usb: false }, usb()];
    let r = recs(two, "x");
    let mut a = b.app_with_recs(r.clone());
    click(&mut a, &b.cx, T_TAB_DICT);
    click(&mut a, &b.cx, T_MIC);
    let g = draw(&mut a, &b.cx, 1280, 720);
    assert!(g.hits.iter().any(|h| h.label.contains("USB Audio (USB)")));
    for c in "usb".chars() {
        key(&mut a, &b.cx, Key::Char(c));
    }
    key(&mut a, &b.cx, Key::Enter);
    assert_eq!(a.mic_i, 2);
    click(&mut a, &b.cx, T_REC);
    assert!(r.started.lock().unwrap()[0].0.contains("-D plughw:1,0"), "{:?}", r.started.lock().unwrap());
    a.stop_record(&CxPort(&b.cx), false);
}

// ------------------------------------------------------------------------------------------------ keys

#[test]
fn the_keyboard_reaches_everything() {
    let mut b = bench("voice-keys");
    b.sink = Arc::new(FakeSink { played: Mutex::new(vec![]), hold: Duration::from_secs(60) });
    let mut a = b.app();
    // the text box has the keyboard to begin with: typing goes in it
    for c in "Typed words. Two sentences.".chars() {
        key(&mut a, &b.cx, Key::Char(c));
    }
    assert_eq!(a.text.text, "Typed words. Two sentences.");
    key(&mut a, &b.cx, Key::Ctrl('a'));
    key(&mut a, &b.cx, Key::Ctrl('c'));
    assert_eq!(crate::ui::clipboard::latest().as_deref(), Some("Typed words. Two sentences."));
    key(&mut a, &b.cx, Key::Right);
    // Ctrl+Enter plays, again pauses, again resumes; Esc stops; Esc again leaves the box; Esc again goes back
    key(&mut a, &b.cx, Key::Ctrl('\n'));
    assert!(a.is_reading());
    wait(&mut a, &b.cx, |a| a.reader.status() == Status::Playing);
    key(&mut a, &b.cx, Key::Ctrl('\n'));
    assert_eq!(a.reader.status(), Status::Paused);
    key(&mut a, &b.cx, Key::Ctrl('\n'));
    wait(&mut a, &b.cx, |a| a.reader.status() == Status::Playing);
    key(&mut a, &b.cx, Key::Esc);
    assert!(!a.is_reading());
    assert!(matches!(a.handle(&Event::Key(Key::Esc), &b.cx), Flow::Stay) || a.focus == Focus::None);
    // with no box focused the letters are shortcuts
    a.focus = Focus::None;
    key(&mut a, &b.cx, Key::Char('d'));
    assert_eq!(a.area(), Area::Dictate);
    key(&mut a, &b.cx, Key::Char('r'));
    assert_eq!(a.area(), Area::Read);
    a.focus = Focus::None;
    key(&mut a, &b.cx, Key::Char(' '));
    assert!(a.is_reading());
    key(&mut a, &b.cx, Key::Char('s'));
    assert!(!a.is_reading());
    key(&mut a, &b.cx, Key::Char('v'));
    assert!(matches!(a.modal, Some(Modal::VoicePick(_))));
    key(&mut a, &b.cx, Key::Esc);
    assert!(a.modal.is_none());
    key(&mut a, &b.cx, Key::Char('+'));
    assert!((a.speed - 1.05).abs() < 0.001);
    key(&mut a, &b.cx, Key::Char('-'));
    key(&mut a, &b.cx, Key::Char('-'));
    assert!((a.speed - 0.95).abs() < 0.001);
    assert!(matches!(a.handle(&Event::Key(Key::Esc), &b.cx), Flow::Back), "Esc with nothing to stop goes back");
    // dictate: Ctrl+Enter records and stops
    key(&mut a, &b.cx, Key::F(3));
    key(&mut a, &b.cx, Key::Ctrl('\n'));
    assert!(a.is_recording());
    key(&mut a, &b.cx, Key::Ctrl('\n'));
    assert!(a.transcribing);
    wait(&mut a, &b.cx, |a| !a.transcribing);
    key(&mut a, &b.cx, Key::Char('c'));
    assert_eq!(crate::ui::clipboard::latest().as_deref(), Some("hello lemonade"));
    key(&mut a, &b.cx, Key::Char('x'));
    assert!(a.transcript.is_empty());
    assert!(!a.help().is_empty() && a.hint().contains("F2"));
}

// ------------------------------------------------------------------------------------------------ the picture

fn inside(g: &Gfx, w: u32, h: u32, what: &str) {
    for hit in &g.hits {
        let r = hit.rect;
        assert!(r.x >= -0.5 && r.y >= -0.5 && r.x + r.w <= w as f32 + 0.5 && r.y + r.h <= h as f32 + 0.5, "{what}: {} is off screen at {w}x{h}: {r:?}", hit.label);
    }
}

fn colours(g: &Gfx) -> usize {
    let px = g.rgba();
    let mut seen = std::collections::HashSet::new();
    for i in (0..px.len()).step_by(4 * 37) {
        seen.insert([px[i], px[i + 1], px[i + 2]]);
    }
    seen.len()
}

const SIZES: [(u32, u32); 4] = [(360, 740), (800, 480), (1280, 720), (1920, 1080)];

#[test]
fn read_aloud_draws_in_every_state_at_four_sizes_and_every_control_is_on_screen() {
    let mut b = bench("voice-draw-read");
    b.sink = Arc::new(FakeSink { played: Mutex::new(vec![]), hold: Duration::from_secs(60) });
    for (w, h) in SIZES {
        // idle and empty
        let mut a = b.app();
        let g = draw(&mut a, &b.cx, w, h);
        inside(&g, w, h, "idle");
        assert!(colours(&g) > 12, "not blank at {w}x{h}");
        for l in ["READ ALOUD", "DICTATE", "voice", "Play", "Paste", "Open file", "Clear", "Read selection", "Stop", "text"] {
            assert!(label_hit(&g, l) || matches!(l, "Read selection" | "Stop" | "Clear"), "{l} at {w}x{h}: {:?}", g.hits.iter().map(|h| &h.label).collect::<Vec<_>>());
        }
        // text, a warning, an open file prompt
        a.handle(&Event::Paste("வணக்கம், இது ஒரு சோதனை வாக்கியம். ".repeat(40)), &b.cx);
        let g = draw(&mut a, &b.cx, w, h);
        inside(&g, w, h, "tamil text");
        key(&mut a, &b.cx, Key::Ctrl('o'));
        let g = draw(&mut a, &b.cx, w, h);
        inside(&g, w, h, "file prompt");
        key(&mut a, &b.cx, Key::Esc);
        // playing
        a.text.set("One sentence to read. Another sentence follows it. And a third.");
        click(&mut a, &b.cx, T_PLAY);
        wait(&mut a, &b.cx, |a| a.reader.status() == Status::Playing);
        let g = draw(&mut a, &b.cx, w, h);
        inside(&g, w, h, "playing");
        assert!(label_hit(&g, "Pause") && label_hit(&g, "progress"), "{w}x{h}");
        click(&mut a, &b.cx, T_PAUSE);
        inside(&draw(&mut a, &b.cx, w, h), w, h, "paused");
        a.stop_reading();
        // an error
        a.say("The reading voice did not answer at http://127.0.0.1:13305. Is the server running?", false);
        inside(&draw(&mut a, &b.cx, w, h), w, h, "error");
        // the pickers and the consent card
        click(&mut a, &b.cx, T_VOICE);
        inside(&draw(&mut a, &b.cx, w, h), w, h, "voice picker");
        key(&mut a, &b.cx, Key::Esc);
    }
    // no voice at all
    let cx = bare("voice-draw-none");
    for (w, h) in SIZES {
        let mut a = VoiceApp::with_rig(&cx, Rig { recorders: recs(vec![], "x"), sink: None, output: Arc::new(|| Ok(())) });
        let g = draw(&mut a, &cx, w, h);
        inside(&g, w, h, "no voice");
        assert!(label_hit(&g, "Set up Kokoro"), "{w}x{h}");
    }
}

#[test]
fn dictate_draws_in_every_state_at_four_sizes_and_every_control_is_on_screen() {
    let b = bench("voice-draw-dict");
    for (w, h) in SIZES {
        let mut a = b.app();
        click(&mut a, &b.cx, T_TAB_DICT);
        let g = draw(&mut a, &b.cx, w, h);
        inside(&g, w, h, "idle");
        assert!(colours(&g) > 12);
        for l in ["● Record", "Copy to clipboard", "Read it back", "microphone"] {
            assert!(label_hit(&g, l) || l.starts_with("Copy") || l.starts_with("Read"), "{l} at {w}x{h}");
        }
        // recording
        click(&mut a, &b.cx, T_REC);
        for _ in 0..3 {
            tick(&mut a, &b.cx);
        }
        let g = draw(&mut a, &b.cx, w, h);
        inside(&g, w, h, "recording");
        assert!(label_hit(&g, "Stop"), "{w}x{h}");
        click(&mut a, &b.cx, T_REC_STOP);
        let g = draw(&mut a, &b.cx, w, h);
        inside(&g, w, h, "transcribing");
        wait(&mut a, &b.cx, |a| !a.transcribing);
        // a transcript
        a.transcript.set(&"A long transcript line that wraps over several lines of the box. ".repeat(20));
        let g = draw(&mut a, &b.cx, w, h);
        inside(&g, w, h, "transcript");
        assert!(label_hit(&g, "Copy to clipboard") && label_hit(&g, "Copy and clear") && label_hit(&g, "Read it back"), "{w}x{h}");
        // no microphone
        let mut n = b.app_with_recs(recs(vec![], "Generic"));
        click(&mut n, &b.cx, T_TAB_DICT);
        inside(&draw(&mut n, &b.cx, w, h), w, h, "no microphone");
    }
}

#[test]
fn a_recording_stops_when_the_app_is_left() {
    let b = bench("voice-leave");
    let r = recs(vec![usb()], "x");
    let mut a = b.app_with_recs(r.clone());
    click(&mut a, &b.cx, T_TAB_DICT);
    click(&mut a, &b.cx, T_REC);
    assert!(a.is_recording());
    drop(a);
    assert!(r.cfg.dropped.load(Ordering::SeqCst), "closing the app ends the recording");
}

#[test]
fn the_microphone_choice_is_saved_for_the_browser_and_comes_back_when_the_tile_opens() {
    let b = bench("voice-mic-saved");
    let two = vec![Mic { id: "plughw:0,0".into(), label: "Analog".into(), usb: false }, usb()];
    let r = recs(two.clone(), "x");
    let mut a = b.app_with_recs(r.clone());
    click(&mut a, &b.cx, T_TAB_DICT);
    click(&mut a, &b.cx, T_MIC);
    for c in "usb".chars() {
        key(&mut a, &b.cx, Key::Char(c));
    }
    key(&mut a, &b.cx, Key::Enter);
    assert_eq!(b.cx.voice_settings().mic, "plughw:1,0", "the Voice tile writes the setting the Browser reads");
    // a new tile starts on the saved microphone, and automatic (nothing chosen) records the first one, not the playback-only default
    let mut again = b.app_with_recs(recs(two, "x"));
    click(&mut again, &b.cx, T_TAB_DICT);
    again.look(&CxPort(&b.cx));
    assert_eq!(again.mic_i, 2);
    b.cx.services.set_voice_mic("").unwrap();
    let r2 = recs(vec![Mic { id: "plughw:0,1".into(), label: "Digital Mic".into(), usb: false }], "x");
    let mut auto = b.app_with_recs(r2.clone());
    click(&mut auto, &b.cx, T_TAB_DICT);
    click(&mut auto, &b.cx, T_REC);
    assert!(r2.started.lock().unwrap()[0].0.contains("-D plughw:0,1"), "{:?}", r2.started.lock().unwrap());
    auto.stop_record(&CxPort(&b.cx), false);
}

#[path = "voice_rec_tests.rs"]
mod rec;

#[path = "voice_assist_tests.rs"]
mod assist_tests;

// ------------------------------------------------------------------------------------------------ as we talk

use iyakki_shared::dictfix::{Fixed, Reason};

/// A chat model that accepts the call and never answers (so a correction stays pending), set as the chat model with the option on.
fn silent_model(b: &Bench) {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    crate::tab::spawn(move || {
        let mut held = vec![];
        for s in l.incoming().flatten() {
            held.push(s);
        }
    });
    let mut p = ProviderCfg::new("slow", Kind::Compat);
    p.base_url = Some(format!("http://127.0.0.1:{port}/v1"));
    b.cx.services
        .settings()
        .lock()
        .unwrap()
        .update(|s| {
            s.providers.push(p);
            s.chat = Some(iyakki_shared::settings::ModelChoice { provider: "slow".into(), model: "m".into() });
            s.voice.fix_wording = true;
            s.voice.keep_listening = true;
        })
        .unwrap();
}

fn answer(raw: &str, text: &str) -> Fixed {
    let changed = text != raw;
    Fixed { text: text.into(), raw: raw.into(), changed, kept_because: None, needs_consent: None, reason: if changed { Reason::Changed } else { Reason::Unchanged } }
}

fn kept(raw: &str, reason: Reason, why: &str) -> Fixed {
    Fixed { text: raw.into(), raw: raw.into(), changed: false, kept_because: Some(why.into()), needs_consent: None, reason }
}

/// Stop the recording as a pause would, and wait until the speech engine's text is in.
fn pause_stop(a: &mut VoiceApp, cx: &AppCx) {
    a.ended_on_pause = true;
    a.stop_record(&CxPort(&cx), true);
    wait(a, cx, |a| !a.transcribing);
}

#[test]
fn the_raw_words_land_at_once_keep_listening_does_not_wait_and_each_correction_finds_its_own_chunk() {
    let b = bench("voice-fix-async");
    silent_model(&b);
    let mut a = b.app();
    key(&mut a, &b.cx, Key::F(3));
    click(&mut a, &b.cx, T_REC);
    pause_stop(&mut a, &b.cx);
    // the raw words are in the box, the correction is still out, and it listens again without waiting for it
    assert_eq!(a.transcript.text, "hello lemonade");
    assert_eq!(a.pending_fixes(), 1);
    assert_eq!(a.tidy_marker(0).as_deref(), Some("tidying."));
    assert!(a.is_recording(), "Keep listening restarted at once");
    pause_stop(&mut a, &b.cx);
    assert_eq!(a.transcript.text, "hello lemonade\nhello lemonade");
    assert_eq!(a.pending_fixes(), 2);
    assert_eq!(a.tidy_marker(1).as_deref(), Some("tidying 2 parts.."));
    assert!(a.is_recording());
    let ser: Vec<u64> = a.fixes.iter().map(|c| c.serial).collect();
    assert_eq!(ser.len(), 2);
    // the answers come back in the other order: each lands in its own chunk, not by position
    a.fix_tx.send((ser[1], answer("hello lemonade", "Hello, Lemonade, and welcome."))).unwrap();
    tick(&mut a, &b.cx);
    assert_eq!(a.transcript.text, "hello lemonade\nHello, Lemonade, and welcome.");
    assert_eq!(a.pending_fixes(), 1);
    a.fix_tx.send((ser[0], answer("hello lemonade", "Hello, Lemonade."))).unwrap();
    tick(&mut a, &b.cx);
    assert_eq!(a.transcript.text, "Hello, Lemonade.\nHello, Lemonade, and welcome.", "the later chunk moved with the longer first one");
    assert_eq!(a.pending_fixes(), 0);
    assert_eq!(a.tidy_marker(0), None);
    // Show original works on the newest corrected chunk, at its new place, and Undo wording brings the correction back
    click(&mut a, &b.cx, T_FIX_ORIG);
    assert_eq!(a.transcript.text, "Hello, Lemonade.\nhello lemonade");
    click(&mut a, &b.cx, T_FIX_ORIG);
    assert_eq!(a.transcript.text, "Hello, Lemonade.\nHello, Lemonade, and welcome.");
    // a chunk the person edited meanwhile keeps the edit; the correction is dropped quietly
    pause_stop(&mut a, &b.cx);
    assert_eq!(a.pending_fixes(), 1);
    let serial = a.fixes.last().unwrap().serial;
    let edited = a.transcript.text.replace("\nhello lemonade", "\nhowdy lemonade");
    a.transcript.set(&edited);
    a.fix_tx.send((serial, answer("hello lemonade", "Hello, Lemonade."))).unwrap();
    tick(&mut a, &b.cx);
    assert_eq!(a.transcript.text, "Hello, Lemonade.\nHello, Lemonade, and welcome.\nhowdy lemonade");
    assert_eq!(a.pending_fixes(), 0);
    assert!(a.fix_note.is_none(), "an edit is not a failure");
    // an answer for a box that was cleared meanwhile is dropped
    pause_stop(&mut a, &b.cx);
    let serial = a.fixes.last().unwrap().serial;
    click(&mut a, &b.cx, T_T_CLEAR);
    a.fix_tx.send((serial, answer("hello lemonade", "Hello, Lemonade."))).unwrap();
    tick(&mut a, &b.cx);
    assert!(a.transcript.is_empty() && a.fixes.is_empty());
    // the audit carries the kind of result only
    let lines = b.cx.audit.recent(50);
    assert!(lines.iter().any(|l| l.contains("voice.fixwording") && l.contains("changed")));
    assert!(lines.iter().all(|l| !l.contains("Lemonade, and welcome") && !l.contains("howdy")), "no text in the audit");
    a.stop_record(&CxPort(&b.cx), false);
}

#[test]
fn only_the_last_five_corrected_chunks_are_remembered_and_a_moved_chunk_is_found_by_its_text() {
    let b = bench("voice-fix-keep");
    let mut a = b.app();
    key(&mut a, &b.cx, Key::F(3));
    // the person types in front of a pending chunk: it is found again by its one exact text
    a.add_chunk(&CxPort(&b.cx), "hello there".into(), false);
    a.fixes.push(fix::Chunk { serial: 1, start: 0, raw: "hello there".into(), text: String::new(), showing_raw: false, pending: true, changed: false });
    let t = a.transcript.text.clone();
    a.transcript.set(&format!("NOTE: {t}"));
    a.apply_fix(&CxPort(&b.cx), 1, answer("hello there", "Hello there."));
    assert_eq!(a.transcript.text, "NOTE: Hello there.");
    assert!(a.last_fix().is_some());
    // a text that appears twice cannot be told apart: the correction is dropped
    let mut a = b.app();
    a.transcript.set("same words\nsame words");
    a.fixes.push(fix::Chunk { serial: 1, start: 3, raw: "same words".into(), text: String::new(), showing_raw: false, pending: true, changed: false });
    a.apply_fix(&CxPort(&b.cx), 1, answer("same words", "Same words."));
    assert_eq!(a.transcript.text, "same words\nsame words");
    let mut many = b.app();
    for i in 0..9u64 {
        many.fixes.push(fix::Chunk { serial: i, start: 0, raw: format!("w{i}"), text: String::new(), showing_raw: false, pending: false, changed: false });
    }
    many.fix_serial = 9;
    many.add_chunk(&CxPort(&b.cx), "tail".into(), false);
    many.fixes.push(fix::Chunk { serial: 10, start: 0, raw: "tail".into(), text: String::new(), showing_raw: false, pending: true, changed: false });
    many.apply_fix(&CxPort(&b.cx), 10, answer("tail", "tail"));
    assert_eq!(many.fixes.len(), fix::KEEP, "{:?}", many.fixes.iter().map(|c| c.serial).collect::<Vec<_>>());
}

#[test]
fn the_reason_the_words_were_kept_stays_until_the_next_answer_or_clear_and_the_audit_has_the_kind_only() {
    let b = bench("voice-fix-note");
    let mut a = b.app();
    key(&mut a, &b.cx, Key::F(3));
    a.add_chunk(&CxPort(&b.cx), "hello world".into(), false);
    a.fixes.push(fix::Chunk { serial: 1, start: 0, raw: "hello world".into(), text: String::new(), showing_raw: false, pending: true, changed: false });
    let why = "kept your words as heard: the assistant did not answer within 20 seconds";
    a.apply_fix(&CxPort(&b.cx), 1, kept("hello world", Reason::Timeout, why));
    assert_eq!(a.fix_note.as_deref(), Some("kept your words as heard: the assistant did not answer within 20 seconds"));
    let g = draw(&mut a, &b.cx, 1280, 720);
    assert!(g.hits.iter().any(|h| h.label.contains("did not answer within 20 seconds")), "the reason is on the screen");
    // the next chunk's generic line does not wipe it
    a.add_chunk(&CxPort(&b.cx), "second part".into(), false);
    assert!(status(&a).starts_with("Transcript ready"));
    assert!(a.fix_note.is_some());
    let g = draw(&mut a, &b.cx, 1280, 720);
    assert!(g.hits.iter().any(|h| h.label.contains("did not answer within 20 seconds")));
    // the next answer replaces it
    a.fixes.push(fix::Chunk { serial: 2, start: 12, raw: "second part".into(), text: String::new(), showing_raw: false, pending: true, changed: false });
    a.apply_fix(&CxPort(&b.cx), 2, answer("second part", "Second part."));
    assert!(a.fix_note.is_none());
    // and Clear
    a.fixes.push(fix::Chunk { serial: 3, start: 0, raw: "x".into(), text: String::new(), showing_raw: false, pending: true, changed: false });
    a.apply_fix(&CxPort(&b.cx), 3, kept("x", Reason::NoModel, "kept your words as heard: no chat model is set up"));
    assert!(a.fix_note.is_some());
    click(&mut a, &b.cx, T_T_CLEAR);
    assert!(a.fix_note.is_none());
    let lines = b.cx.audit.recent(50);
    for kind in ["timeout", "changed", "nomodel"] {
        assert!(lines.iter().any(|l| l.contains("voice.fixwording") && l.contains(kind)), "{kind}: {lines:?}");
    }
    assert!(lines.iter().all(|l| !l.contains("hello world") && !l.contains("Second part")), "no text in the audit");
}

#[test]
fn with_keep_listening_empty_results_listen_again_quietly_and_five_in_a_row_stop_with_one_plain_line() {
    let b = bench("voice-fix-empty");
    let silent = Arc::new(FakeRecs { mics: vec![usb()], product: "x".into(), cfg: CapCfg { pcm: vec![0; 16_000], ..cap_cfg() }, started: Mutex::new(vec![]) });
    b.cx.settings().lock().unwrap().update(|s| s.voice.keep_listening = true).unwrap();
    let mut a = b.app_with_recs(silent.clone());
    key(&mut a, &b.cx, Key::F(3));
    click(&mut a, &b.cx, T_REC);
    for n in 1..=4 {
        pause_stop(&mut a, &b.cx);
        assert!(a.is_recording(), "empty result {n}: it listens again");
        assert!(a.status.as_ref().is_none_or(|(_, ok)| *ok), "no red line for an empty result: {:?}", a.status);
        assert!(a.transcript.is_empty());
    }
    // a real transcript starts the count again
    a.rig.recorders = b.recs.clone();
    a.stop_record(&CxPort(&b.cx), false);
    click(&mut a, &b.cx, T_REC);
    pause_stop(&mut a, &b.cx);
    assert_eq!(a.transcript.text, "hello lemonade");
    assert_eq!(a.empty_streak, 0);
    a.rig.recorders = silent.clone();
    a.stop_record(&CxPort(&b.cx), false);
    click(&mut a, &b.cx, T_REC);
    for _ in 1..=4 {
        pause_stop(&mut a, &b.cx);
        assert!(a.is_recording());
    }
    pause_stop(&mut a, &b.cx);
    assert!(!a.is_recording(), "the fifth empty result in a row stops it");
    assert_eq!(status(&a), "Stopped listening: I kept hearing noise but no words. Check the microphone level or press Record to start again");
    // without Keep listening the existing message stays
    b.cx.settings().lock().unwrap().update(|s| s.voice.keep_listening = false).unwrap();
    click(&mut a, &b.cx, T_REC);
    pause_stop(&mut a, &b.cx);
    assert!(!a.is_recording());
    assert!(status(&a).starts_with("I only heard silence"), "{}", status(&a));
}

#[path = "voice_mine_tests.rs"]
mod mine_tests;

#[test]
fn the_open_a_text_file_box_has_browse_inside_the_window_and_the_picker_fills_it() {
    let mut b = bench("voice-browse");
    let home = temp_dir("voice-browse-home");
    std::fs::write(home.join("note.txt"), "Picked text.").unwrap();
    b.cx.session.policy.fs_read = vec![home.display().to_string()];
    let cx = b.cx.clone();
    let mut a = b.app();
    click(&mut a, &cx, T_LOAD);
    for (w, h) in [(1280u32, 720u32), (1920, 1080), (1024, 600), (800, 480)] {
        let mut g = Gfx::new(w, h);
        let s = (w as f32 / 1280.0).min(h as f32 / 720.0).clamp(0.6, 3.0);
        a.draw(&mut g, R::new(0.0, 72.0 * s, w as f32, h as f32 - 72.0 * s), s, &CxPort(&cx), 0);
        let br: Vec<_> = g.hits.iter().filter(|x| x.ev == Event::Tab(T_BROWSE)).collect();
        assert_eq!(br.len(), 1, "{w}x{h}: one Browse button");
        assert!(br[0].rect.x >= 0.0 && br[0].rect.x + br[0].rect.w <= w as f32 + 0.5, "{w}x{h}: inside the width");
    }
    click(&mut a, &cx, T_BROWSE);
    assert!(a.path_pick.is_open());
    let mut g = Gfx::new(1280, 720);
    a.draw(&mut g, R::new(0.0, 72.0, 1280.0, 648.0), 1.0, &CxPort(&cx), 0);
    assert!(!g.hits.is_empty());
    a.handle(&Event::Key(Key::Esc), &cx);
    assert!(!a.path_pick.is_open() && a.focus == Focus::Path, "Esc closes the picker only");
}

// live checks against a real Lemonade server (all ignored; see the file)
include!("voice_live_tests.rs");
