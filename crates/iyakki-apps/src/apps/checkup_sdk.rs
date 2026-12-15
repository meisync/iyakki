//! CHECK-UP on the UI SDK, the shell's side: the app's `CheckupPort` over the same readers the usual CHECK-UP screen uses (`checkup_port.rs`: the machine's
//! inventory, the pure verdict rules of `iyakki_shared::checkup`, the tone through the mixer, the microphone the Voice app uses, one camera picture, the sign, the
//! report kept for Share diagnostics and the audit log). The app is the crate `iyakki-app-checkup`; the tile that carries it is `sdk_apps::CheckupTile`, the
//! person's choice under the id `checkup` (`display_sdk_apps_set` with app `checkup`); the usual screen (`checkup.rs` over `iyakki-tile-checkup`) stays the default.
//!
//! The older tile's port lends a recording and a camera job to the tile; the SDK port keeps them itself and answers the app's polls: a recording is measured and
//! dropped, a camera picture is taken on a thread of its own and handed over once. Nothing starts without the app asking, and the app asks only on the person's press.

use std::any::Any;
use std::cell::RefCell;
use std::sync::mpsc::{channel, Receiver};

use iyakki_shared::checkup::Inventory;
use iyakki_tile_api::checkup::{self as t, CheckupPort as Tile};
use iyakki_ui_sdk::checkup::{CameraShot, CheckupPort, MicPoll};

use super::checkup_port::{Bridge, CxPort, Parts};
use super::AppCx;

/// What a finished recording said. When the sound stays in the core the screen program has only the level meter: the loudest level stands in
/// for the sound (a sample of that height), and the recording is let go; otherwise the samples are judged as before (KI-10402).
fn heard_from(cap: Box<dyn t::MicCapture>, peak: f32) -> t::MicHeard {
    if cap.keeps_sound() {
        return match cap.stop() {
            Ok(pcm) => t::MicHeard::Samples(pcm),
            Err(e) => t::MicHeard::Failed(e),
        };
    }
    let _ = cap.stop();
    t::MicHeard::Samples(vec![(peak.clamp(0.0, 1.0) * i16::MAX as f32) as i16])
}

pub struct CoreCheckupPort {
    cx: AppCx,
    parts: Parts,
    /// The machine's last reading; the app asks the port to judge steps and never sees it.
    inv: RefCell<Inventory>,
    tone: Option<Box<dyn Any + Send>>,
    mic: Option<Box<dyn t::MicCapture>>,
    /// The loudest level seen while recording (0 to 1): a recording that stays in the core is judged by it (KI-10402).
    mic_peak: f32,
    camera: Option<Receiver<t::Shot>>,
}

macro_rules! bridge {
    ($s:expr, $port:ident, $b:ident) => {
        let $port = CxPort(&$s.cx);
        let $b = Bridge { port: &$port, parts: &$s.parts, inv: &$s.inv };
    };
}

impl CoreCheckupPort {
    pub fn new(cx: &AppCx) -> CoreCheckupPort {
        CoreCheckupPort::with_parts(cx, Parts::real())
    }

    /// The same port over other readers (a test replaces each one).
    pub fn with_parts(cx: &AppCx, parts: Parts) -> CoreCheckupPort {
        CoreCheckupPort { cx: cx.clone(), parts, inv: RefCell::new(Inventory::default()), tone: None, mic: None, mic_peak: 0.0, camera: None }
    }
}

impl Drop for CoreCheckupPort {
    fn drop(&mut self) {
        // the app is closed: a recording or a camera picture in progress is dropped and the sign goes out
        if self.mic.is_some() || self.camera.is_some() {
            self.mic = None;
            self.camera = None;
            (self.parts.sign)(0);
        }
    }
}

impl CheckupPort for CoreCheckupPort {
    fn refresh(&mut self) -> usize {
        bridge!(self, port, b);
        b.refresh()
    }

    fn verdict(&mut self, check: &t::Check) -> t::StepResult {
        bridge!(self, port, b);
        b.verdict(check)
    }

    fn tone_start(&mut self) -> Result<(), String> {
        bridge!(self, port, b);
        let hold = b.play_tone()?;
        self.tone = Some(hold);
        Ok(())
    }

    fn tone_stop(&mut self) {
        self.tone = None;
    }

    fn mic_start(&mut self) -> Result<String, t::MicStart> {
        bridge!(self, port, b);
        let l = b.start_mic()?;
        self.mic = Some(l.capture);
        self.mic_peak = 0.0;
        Ok(l.name)
    }

    fn mic_poll(&mut self) -> Option<MicPoll> {
        let cap = self.mic.as_mut()?;
        let (level, elapsed) = (cap.level(), cap.elapsed());
        self.mic_peak = self.mic_peak.max(level);
        let progress = (elapsed.as_secs_f32() / t::MIC_SECS.as_secs_f32()).min(1.0);
        let done = elapsed >= t::MIC_SECS || cap.is_full() || !cap.is_alive();
        if !done {
            return Some(MicPoll { level, progress, finished: None });
        }
        let cap = self.mic.take()?;
        let heard = heard_from(cap, self.mic_peak);
        Some(MicPoll { level, progress: 1.0, finished: Some(heard) })
    }

    fn mic_stop(&mut self) {
        if let Some(cap) = self.mic.take() {
            // the sound is dropped unread
            let _ = cap.stop();
        }
    }

    fn camera_start(&mut self) -> Result<(), String> {
        bridge!(self, port, b);
        let job = b.camera_job();
        let (tx, rx) = channel();
        crate::tab::spawn_named("iyakki-checkup-camera", None, move || {
                let _ = tx.send(job());
            })
            .map_err(|e| e.to_string())?;
        self.camera = Some(rx);
        Ok(())
    }

    fn camera_poll(&mut self) -> Option<CameraShot> {
        let shot = self.camera.as_ref()?.try_recv().ok()?;
        self.camera = None;
        Some(CameraShot { heard: shot.heard, picture: shot.picture })
    }

    fn camera_stop(&mut self) {
        self.camera = None;
    }

    fn keep_report(&mut self, results: &[t::StepResult]) {
        bridge!(self, port, b);
        b.keep_report(results)
    }

    fn sign(&mut self, bits: u8) {
        (self.parts.sign)(bits)
    }

    fn sign_text(&mut self, bits: u8) -> String {
        bridge!(self, port, b);
        b.sign_text(bits)
    }

    fn stop_asked(&mut self) -> bool {
        (self.parts.stop_asked)()
    }

    fn audit(&mut self, action: &str, subject: &str) {
        bridge!(self, port, b);
        b.audit(action, subject)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::sdk_apps::CheckupTile;
    use crate::apps::App;

    #[test]
    fn the_port_reads_the_machine_judges_steps_and_has_nothing_running_until_asked() {
        let cx = crate::apps::tests::cx_with_admin_store("checkup-sdk-port");
        let mut p = CoreCheckupPort::new(&cx);
        let _ = p.refresh();
        assert!(p.mic_poll().is_none() && p.camera_poll().is_none(), "nothing starts by itself");
        let r = p.verdict(&t::Check::Display(t::Said::Yes));
        assert_eq!((r.id, r.outcome), (t::StepId::Display, t::Outcome::Pass));
        assert_eq!(p.verdict(&t::Check::Skipped(t::StepId::Camera)).outcome, t::Outcome::Skipped);
        p.tone_stop();
        p.mic_stop();
        p.camera_stop();
        assert_eq!(p.sign_text(0), "");
    }

    struct CoreOnly;
    impl t::MicCapture for CoreOnly {
        fn level(&self) -> f32 {
            0.0
        }
        fn elapsed(&self) -> std::time::Duration {
            std::time::Duration::ZERO
        }
        fn is_full(&self) -> bool {
            false
        }
        fn is_alive(&mut self) -> bool {
            true
        }
        fn stop(self: Box<Self>) -> Result<Vec<i16>, String> {
            Err("The sound stays in the core".into())
        }
        fn keeps_sound(&self) -> bool {
            false
        }
    }

    #[test]
    fn a_recording_that_stays_in_the_core_is_judged_by_its_loudest_level_not_failed() {
        // KI-10402: the old code turned the core's answer into `Failed` although the microphone worked
        match heard_from(Box::new(CoreOnly), 0.4) {
            t::MicHeard::Samples(p) => assert!(p.iter().any(|v| v.abs() > 500), "a loud level is heard as sound"),
            other => panic!("expected samples, got {other:?}"),
        }
        match heard_from(Box::new(CoreOnly), 0.0) {
            t::MicHeard::Samples(p) => assert!(p.iter().all(|v| v.abs() <= 500), "silence stays silence"),
            other => panic!("expected samples, got {other:?}"),
        }
    }

    #[test]
    fn the_tile_opens_the_checkup_app_and_names_it_like_the_usual_screen() {
        let t = CheckupTile::new();
        assert_eq!((t.title(), t.help().is_empty()), ("Check-up", false));
    }
}
