//! The CHECK-UP port: what an SDK app needs of the computer's guided hardware self-test, and nothing else. The app never reads the machine, plays a sound,
//! opens the microphone or the camera itself (the core rule): it is handed a [`CheckupPort`], and the port is the core's. The data types are the facade's own
//! (`StepId`, `StepResult`, `Check`, `Outcome`, `Said` ...), so the SDK app and the older CHECK-UP tile share one model.
//!
//! The older tile's port lends out a tone's keep-alive handle, a recording and a camera job for a thread; this one is plain calls an app can make from
//! `event` and `view` without threads: the tone is *started* and *stopped*, the microphone and the camera are *started*, *polled* on every tick and
//! *stopped*, so the same port works behind a tile's single `call` door and in a browser. The capture steps start only when the person presses their button
//! (the app never calls `mic_start` or `camera_start` by itself) and nothing is kept: a recording is measured and dropped, one camera picture is shown and
//! dropped.
//!
//! [`MemCheckup`] is the in-memory port for tests and the browser preview. Clones share one state, so a test keeps a handle, hands the other to the app and
//! reads every call (`calls()`), every audit line (`audit()`), the report that was kept (`report()`) and the sign (`sign()`).

use std::cell::RefCell;
use std::rc::Rc;

pub use iyakki_tile_api::checkup::{bits, summary, CamHeard, Check, Fix, FixAction, MicHeard, MicStart, Outcome, Said, StepId, StepResult, MIC_SECS};

/// Polls after which the preview machine ends a recording or delivers a picture.
const AUTO_POLLS: u32 = 45;

/// How a recording stands.
#[derive(Clone, Debug, PartialEq)]
pub struct MicPoll {
    /// Loudness of the last moment, 0 to 1.
    pub level: f32,
    /// How far the recording is, 0 to 1.
    pub progress: f32,
    /// The recording ended (the time is up, it was full, or the program died): what it heard. `None` while it goes on.
    pub finished: Option<MicHeard>,
}

/// One camera picture: what was found and the pixels (straight RGBA), if any.
#[derive(Clone, Debug, PartialEq)]
pub struct CameraShot {
    pub heard: CamHeard,
    pub picture: Option<(u32, u32, Vec<u8>)>,
}

/// What the CHECK-UP app asks of the rest of the system. The port knows who is signed in; the app never names a person.
pub trait CheckupPort {
    /// Read the machine again (a plugged-in microphone or a joined network counts) and say how many touch screens it lists.
    fn refresh(&mut self) -> usize;
    /// The verdict on one step, from the machine's last reading.
    fn verdict(&mut self, check: &Check) -> StepResult;
    /// Start the test tone (it plays through the system mixer); a refusal is a sentence.
    fn tone_start(&mut self) -> Result<(), String>;
    /// Stop the tone (a no-op when it ended).
    fn tone_stop(&mut self);
    /// Start the microphone the Voice app uses (only on the person's press): its name, or why not.
    fn mic_start(&mut self) -> Result<String, MicStart>;
    /// Where the recording stands; `None` when none runs.
    fn mic_poll(&mut self) -> Option<MicPoll>;
    /// Stop the recording and drop what it heard.
    fn mic_stop(&mut self);
    /// Start taking one camera picture (only on the person's press).
    fn camera_start(&mut self) -> Result<(), String>;
    /// The picture, once it arrived; `None` while it is taken or when none is.
    fn camera_poll(&mut self) -> Option<CameraShot>;
    /// Stop taking the picture and drop it.
    fn camera_stop(&mut self);
    /// The newest results: kept for Share diagnostics, and a finished check-up leaves a signed file.
    fn keep_report(&mut self, results: &[StepResult]);
    /// Tell the shell's sign what is capturing (`bits` of [`bits`], 0 for nothing).
    fn sign(&mut self, bits: u8);
    /// The words of the sign for those bits ("Camera on").
    fn sign_text(&mut self, bits: u8) -> String;
    /// The person clicked the sign: stop everything that captures (asked once per click).
    fn stop_asked(&mut self) -> bool;
    /// One audit line of the signed-in person.
    fn audit(&mut self, action: &str, subject: &str);
}

#[derive(Default)]
struct Mem {
    touchscreens: usize,
    results: Vec<(StepId, StepResult)>,
    calls: Vec<String>,
    audit: Vec<(String, String)>,
    report: Vec<StepResult>,
    sign: u8,
    stop: bool,
    tone: Option<String>,
    tone_on: bool,
    mic: Option<Result<String, MicStart>>,
    mic_running: Option<f32>,
    mic_heard: Option<MicHeard>,
    camera: Option<Result<(), String>>,
    camera_shot: Option<CameraShot>,
    camera_running: bool,
    /// The preview: a recording ends and a picture arrives on their own after some polls.
    auto: bool,
    polls: u32,
}

/// The in-memory port.
#[derive(Clone)]
pub struct MemCheckup(Rc<RefCell<Mem>>);

fn result(id: StepId, outcome: Outcome, note: &str, advice: &str, fix: Option<Fix>) -> StepResult {
    StepResult { id, outcome, note: note.into(), advice: advice.into(), fix, doctor: None }
}

impl MemCheckup {
    /// The demo machine for the browser preview: the recording and the camera answer on their own after a moment, so every step can be tried.
    pub fn preview() -> MemCheckup {
        let m = MemCheckup::demo();
        m.s().auto = true;
        m
    }

    /// A machine where every machine step passes except the network (no way out, with a fix button), with one touch screen, a microphone and a camera.
    pub fn demo() -> MemCheckup {
        let m = MemCheckup(Rc::new(RefCell::new(Mem { touchscreens: 1, mic: Some(Ok("Built-in microphone".into())), camera: Some(Ok(())), ..Mem::default() })));
        m.set_result(StepId::Monitor, result(StepId::Monitor, Outcome::Pass, "One screen: the built-in display, 1280x720.", "", None));
        m.set_result(
            StepId::Network,
            result(StepId::Network, Outcome::Fail, "The adapter has no link.", "Plug in the cable or join a Wi-Fi network.", Some(Fix { label: "Open the network page", action: FixAction::Settings("tab:network") })),
        );
        m.set_result(StepId::Wifi, result(StepId::Wifi, Outcome::Pass, "Wi-Fi adapter found and switched on.", "", None));
        m.set_result(StepId::Bluetooth, result(StepId::Bluetooth, Outcome::Skipped, "No Bluetooth adapter on this computer.", "", None));
        m.set_result(StepId::Power, result(StepId::Power, Outcome::Pass, "Battery at 80 percent, on the charger.", "", None));
        m.set_result(StepId::Gpu, result(StepId::Gpu, Outcome::Skipped, "No graphics card a model could use.", "", None));
        m.set_result(StepId::Usb, result(StepId::Usb, Outcome::Pass, "2 USB devices, both with a driver.", "", None));
        m
    }

    /// A machine with no touch screen, no microphone and no camera.
    pub fn bare() -> MemCheckup {
        let m = MemCheckup::demo();
        m.s().touchscreens = 0;
        m.s().mic = Some(Err(MicStart::NoMic("No microphone was found.".into())));
        m.s().camera = Some(Err("No camera was found.".into()));
        m
    }

    fn s(&self) -> std::cell::RefMut<'_, Mem> {
        self.0.borrow_mut()
    }

    pub fn set_result(&self, id: StepId, r: StepResult) {
        let mut s = self.s();
        s.results.retain(|(i, _)| *i != id);
        s.results.push((id, r));
    }
    pub fn set_touchscreens(&self, n: usize) {
        self.s().touchscreens = n;
    }
    /// The tone cannot be played (the sentence).
    pub fn set_tone_error(&self, why: Option<&str>) {
        self.s().tone = why.map(str::to_string);
    }
    pub fn set_mic(&self, m: Result<&str, MicStart>) {
        self.s().mic = Some(m.map(str::to_string));
    }
    pub fn set_camera(&self, c: Result<(), &str>) {
        self.s().camera = Some(c.map_err(str::to_string));
    }
    /// What the recording will have heard when it ends (`mic_poll` then says finished).
    pub fn finish_mic(&self, heard: MicHeard) {
        self.s().mic_heard = Some(heard);
    }
    /// The level the recording shows while it runs.
    pub fn set_level(&self, level: f32) {
        self.s().mic_running = Some(level);
    }
    /// The picture the camera will deliver on the next poll.
    pub fn deliver_shot(&self, shot: CameraShot) {
        self.s().camera_shot = Some(shot);
    }
    /// The person clicks the sign.
    pub fn click_sign(&self) {
        self.s().stop = true;
    }
    pub fn calls(&self) -> Vec<String> {
        self.0.borrow().calls.clone()
    }
    pub fn audit(&self) -> Vec<(String, String)> {
        self.0.borrow().audit.clone()
    }
    pub fn report(&self) -> Vec<StepResult> {
        self.0.borrow().report.clone()
    }
    pub fn sign_bits(&self) -> u8 {
        self.0.borrow().sign
    }
    pub fn tone_playing(&self) -> bool {
        self.0.borrow().tone_on
    }
    pub fn recording(&self) -> bool {
        self.0.borrow().mic_running.is_some() || self.0.borrow().mic_heard.is_some()
    }
}

impl CheckupPort for MemCheckup {
    fn refresh(&mut self) -> usize {
        let mut s = self.s();
        s.calls.push("refresh".into());
        s.touchscreens
    }
    fn verdict(&mut self, check: &Check) -> StepResult {
        let mut s = self.s();
        s.calls.push(format!("verdict {check:?}"));
        match check {
            Check::Machine(id) => s.results.iter().find(|(i, _)| i == id).map(|(_, r)| r.clone()).unwrap_or_else(|| StepResult::pending(*id)),
            Check::Skipped(id) => result(*id, Outcome::Skipped, "Skipped.", "", None),
            Check::Display(Said::Yes) => result(StepId::Display, Outcome::Pass, "You saw the four bars.", "", None),
            Check::Display(_) => result(StepId::Display, Outcome::Fail, "You did not see all the bars.", "Check the cable and the brightness.", None),
            Check::Touch(Said::No) => result(StepId::Touch, Outcome::Skipped, "No touch screen is listed.", "", None),
            Check::Touch(Said::Yes) => result(StepId::Touch, Outcome::Pass, "The touch screen answered.", "", None),
            Check::Touch(Said::Skip) => result(StepId::Touch, Outcome::Skipped, "Skipped.", "", None),
            Check::Keyboard { keys, said } => match (said, keys) {
                (Said::Skip, _) => result(StepId::Keyboard, Outcome::Skipped, "Skipped.", "", None),
                (_, k) if *k >= 3 => result(StepId::Keyboard, Outcome::Pass, &format!("{k} different keys arrived."), "", None),
                _ => result(StepId::Keyboard, Outcome::Fail, "Fewer than three keys arrived.", "Try another keyboard.", None),
            },
            Check::Pointer { clicked: true, .. } => result(StepId::Pointer, Outcome::Pass, "The click arrived.", "", None),
            Check::Pointer { .. } => result(StepId::Pointer, Outcome::Fail, "No click arrived.", "Try another mouse or the touch pad.", None),
            Check::Speaker { played: Err(e), .. } => result(StepId::Speaker, Outcome::Fail, e, "Open the sound settings.", None),
            Check::Speaker { said: Said::Yes, .. } => result(StepId::Speaker, Outcome::Pass, "You heard the tone.", "", None),
            Check::Speaker { .. } => result(StepId::Speaker, Outcome::Fail, "You did not hear the tone.", "Check the volume and the output.", None),
            Check::Microphone { heard: MicHeard::Samples(p), name } if p.iter().any(|v| v.abs() > 500) => result(StepId::Microphone, Outcome::Pass, &format!("{name} heard sound."), "", None),
            Check::Microphone { heard: MicHeard::Samples(_), name } => result(StepId::Microphone, Outcome::Fail, &format!("{name} heard only silence."), "Check the microphone switch.", None),
            Check::Microphone { heard: MicHeard::NoMic(w) | MicHeard::Failed(w), .. } => result(StepId::Microphone, Outcome::Fail, w, "", None),
            Check::Camera(CamHeard::Picture { name, width, height, .. }) => result(StepId::Camera, Outcome::Pass, &format!("{name} gave a {width}x{height} picture."), "", None),
            Check::Camera(CamHeard::NoCamera(w)) => result(StepId::Camera, Outcome::Skipped, w, "", None),
            Check::Camera(CamHeard::Failed { why, .. }) => result(StepId::Camera, Outcome::Fail, why, "", None),
        }
    }
    fn tone_start(&mut self) -> Result<(), String> {
        let mut s = self.s();
        s.calls.push("tone_start".into());
        if let Some(e) = s.tone.clone() {
            return Err(e);
        }
        s.tone_on = true;
        Ok(())
    }
    fn tone_stop(&mut self) {
        let mut s = self.s();
        s.calls.push("tone_stop".into());
        s.tone_on = false;
    }
    fn mic_start(&mut self) -> Result<String, MicStart> {
        let mut s = self.s();
        s.calls.push("mic_start".into());
        s.polls = 0;
        let r = s.mic.clone().unwrap_or(Err(MicStart::NoMic("No microphone was found.".into())));
        if r.is_ok() {
            s.mic_running = Some(0.0);
        }
        r
    }
    fn mic_poll(&mut self) -> Option<MicPoll> {
        let mut s = self.s();
        s.mic_running?;
        s.polls += 1;
        if s.auto && s.polls > AUTO_POLLS && s.mic_heard.is_none() {
            s.mic_heard = Some(MicHeard::Samples(vec![1200, -1100, 900, -1000]));
        }
        if let Some(h) = s.mic_heard.take() {
            s.mic_running = None;
            return Some(MicPoll { level: 0.0, progress: 1.0, finished: Some(h) });
        }
        Some(MicPoll { level: s.mic_running.unwrap_or(0.0), progress: 0.5, finished: None })
    }
    fn mic_stop(&mut self) {
        let mut s = self.s();
        s.calls.push("mic_stop".into());
        s.mic_running = None;
        s.mic_heard = None;
    }
    fn camera_start(&mut self) -> Result<(), String> {
        let mut s = self.s();
        s.calls.push("camera_start".into());
        s.polls = 0;
        let r = s.camera.clone().unwrap_or(Err("No camera was found.".into()));
        s.camera_running = r.is_ok();
        r
    }
    fn camera_poll(&mut self) -> Option<CameraShot> {
        let mut s = self.s();
        if !s.camera_running {
            return None;
        }
        s.polls += 1;
        if s.auto && s.polls > AUTO_POLLS && s.camera_shot.is_none() {
            s.camera_shot = Some(CameraShot { heard: CamHeard::Picture { name: "Demo camera".into(), width: 4, height: 4, spread: 90 }, picture: Some((4, 4, (0..64u8).map(|i| i.wrapping_mul(4)).collect())) });
        }
        let shot = s.camera_shot.take()?;
        s.camera_running = false;
        Some(shot)
    }
    fn camera_stop(&mut self) {
        let mut s = self.s();
        s.calls.push("camera_stop".into());
        s.camera_running = false;
        s.camera_shot = None;
    }
    fn keep_report(&mut self, results: &[StepResult]) {
        self.s().report = results.to_vec();
    }
    fn sign(&mut self, bits: u8) {
        self.s().sign = bits;
    }
    fn sign_text(&mut self, bits: u8) -> String {
        match bits {
            bits::MICROPHONE => "Microphone on".into(),
            bits::CAMERA => "Camera on".into(),
            0 => String::new(),
            _ => "Camera and microphone on".into(),
        }
    }
    fn stop_asked(&mut self) -> bool {
        std::mem::take(&mut self.s().stop)
    }
    fn audit(&mut self, action: &str, subject: &str) {
        self.s().audit.push((action.to_string(), subject.to_string()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_memory_machine_answers_machine_steps_and_keeps_the_report_and_the_sign() {
        let mut m = MemCheckup::demo();
        assert_eq!(m.refresh(), 1);
        assert_eq!(m.verdict(&Check::Machine(StepId::Network)).outcome, Outcome::Fail);
        assert!(m.verdict(&Check::Machine(StepId::Network)).fix.is_some());
        assert_eq!(m.verdict(&Check::Machine(StepId::Wifi)).outcome, Outcome::Pass);
        m.keep_report(&[StepResult::pending(StepId::Display)]);
        assert_eq!(m.report().len(), 1);
        m.sign(bits::CAMERA);
        assert_eq!((m.sign_bits(), m.sign_text(bits::CAMERA)), (bits::CAMERA, "Camera on".to_string()));
    }

    #[test]
    fn the_recording_and_the_camera_are_polled_and_a_stop_drops_them() {
        let mut m = MemCheckup::demo();
        assert!(m.mic_poll().is_none(), "nothing runs until the person presses the button");
        assert_eq!(m.mic_start().unwrap(), "Built-in microphone");
        m.set_level(0.4);
        assert_eq!(m.mic_poll().unwrap().finished, None);
        m.finish_mic(MicHeard::Samples(vec![1000, -1000]));
        assert!(m.mic_poll().unwrap().finished.is_some());
        assert!(m.mic_poll().is_none(), "once");
        assert!(m.camera_poll().is_none());
        m.camera_start().unwrap();
        m.deliver_shot(CameraShot { heard: CamHeard::NoCamera("x".into()), picture: None });
        assert!(m.camera_poll().is_some() && m.camera_poll().is_none());
        m.click_sign();
        assert!(m.stop_asked() && !m.stop_asked(), "a click is asked once");
    }
}
