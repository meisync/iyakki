//! DOCTOR on the UI SDK, the shell's side: the app's `DoctorPort` over the same readers the usual DOCTOR screen uses (`doctor_port.rs`: the machine's facts, the
//! judging rules of `iyakki_shared::doctor`, the redacted support bundle of `iyakki_shared::diagshare`, the audit log, developer mode and the clipboard). The app
//! is the crate `iyakki-app-doctor`; the tile that carries it is `sdk_apps::DoctorTile`, the person's choice under the id `doctor` (`display_sdk_apps_set` with app
//! `doctor`); the usual screen (`doctor.rs` over `iyakki-tile-doctor`) stays the default.
//!
//! The slow reads (a connection to each local model server, the audit log) run on a thread of their own, as in the usual screen; the app asks for their answer on
//! every tick. The "Manual tests" tab is the app's own (`manual_tab.rs` of `iyakki-app-doctor`) over [`CoreManual`], which runs the usual tab's state (`ManualTab` of
//! `doctor_manual.rs`: the checklists, the evidence files in the person's home through the core's file handles, export and import) as it is, so the two
//! screens keep the same answers.

use std::any::Any;
use std::sync::mpsc::{channel, Receiver, TryRecvError};

use iyakki_tile_api::doctor::{self as api, Dest, Finding};
use iyakki_shared::manualtest as mt;
use iyakki_ui_sdk::doctor::DoctorPort;
use iyakki_ui_sdk::manual::{Checklists, ManualPort, Scenario, State as MState, Step, Verdict};

use super::doctor_manual::ManualTab;

use super::doctor_port::{Bridge, CxPort, Parts, State};
use super::AppCx;

pub struct CoreDoctorPort {
    cx: AppCx,
    parts: Parts,
    st: State,
    slow: Option<Receiver<Box<dyn Any + Send>>>,
    /// The findings of the last reading, given when the slow thread could not run or was lost.
    last: Vec<Finding>,
    /// No thread could be made for the slow reads: the next ask gives the cheap findings as the whole answer.
    no_thread: bool,
    manual: CoreManual,
}

impl CoreDoctorPort {
    pub fn new(cx: &AppCx) -> CoreDoctorPort {
        CoreDoctorPort { cx: cx.clone(), parts: Parts::real(), st: State::default(), slow: None, last: Vec::new(), no_thread: false, manual: CoreManual::new(cx) }
    }

    /// The same port over other readers (a test replaces each one).
    pub fn with_parts(cx: &AppCx, parts: Parts) -> CoreDoctorPort {
        CoreDoctorPort { cx: cx.clone(), parts, st: State::default(), slow: None, last: Vec::new(), no_thread: false, manual: CoreManual::new(cx) }
    }
}

impl CoreDoctorPort {
    /// F-SDK-7504: keep the outcome of this run for the Check-ups page (`iyakki_shared::checkups`, under the person's home folder, under this computer's
    /// name). A run whose slow reads ended is a pass or a fail by its problems (warnings and notes do not fail a run); `could_not_run` says why the reads did
    /// not end. A write that fails changes nothing the person sees (the page then says there is no run).
    fn record_run(&self, found: &[Finding], could_not_run: Option<&str>) {
        use super::doctor_port::DoctorPort as Shell;
        use iyakki_shared::checkups as ck;
        let (state, detail) = match could_not_run {
            Some(why) => (ck::State::CouldNotRun, why.to_string()),
            None => {
                let problems: Vec<String> = found.iter().filter(|f| f.severity == api::Severity::Problem).map(|f| f.text.clone()).collect();
                ck::doctor_outcome(&problems)
            }
        };
        let home = CxPort(&self.cx).home();
        let _ = ck::Store::new(&ck::folder(&home)).record_doctor(&crate::hostname::current("iyakki"), iyakki_clock::now_unix(), state, &detail);
    }
}

macro_rules! bridge {
    ($s:expr, $port:expr) => {
        Bridge { port: $port, parts: &$s.parts, st: &$s.st }
    };
}

impl DoctorPort for CoreDoctorPort {
    fn admin(&mut self) -> bool {
        use super::doctor_port::DoctorPort as Shell;
        CxPort(&self.cx).admin()
    }

    fn gather(&mut self) -> Vec<Finding> {
        use api::DoctorPort as Tile;
        let port = CxPort(&self.cx);
        let found = bridge!(self, &port).gather();
        self.last = found.clone();
        found
    }

    fn slow_start(&mut self) {
        use api::DoctorPort as Tile;
        let port = CxPort(&self.cx);
        let job = bridge!(self, &port).slow_job();
        let (tx, rx) = channel();
        let spawned = crate::tab::spawn_named("iyakki-doctor", None, move || {
            let _ = tx.send(job());
        });
        self.no_thread = spawned.is_err();
        self.slow = if spawned.is_ok() { Some(rx) } else { None };
    }

    fn slow_answer(&mut self) -> Option<Vec<Finding>> {
        use api::DoctorPort as Tile;
        let Some(rx) = &self.slow else {
            // no thread could be made: the cheap findings are all there will be
            if std::mem::take(&mut self.no_thread) {
                self.record_run(&self.last, Some("the slow reads could not be started"));
                return Some(self.last.clone());
            }
            return None;
        };
        match rx.try_recv() {
            Ok(out) => {
                self.slow = None;
                let port = CxPort(&self.cx);
                let found = bridge!(self, &port).finish_slow(out);
                self.last = found.clone();
                self.record_run(&found, None);
                Some(found)
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.slow = None;
                self.record_run(&self.last, Some("the slow reads were lost"));
                Some(self.last.clone())
            }
        }
    }

    fn build_share(&mut self) -> String {
        use api::DoctorPort as Tile;
        let port = CxPort(&self.cx);
        bridge!(self, &port).build_share()
    }

    fn share_dests(&mut self) -> Vec<Dest> {
        use api::DoctorPort as Tile;
        let port = CxPort(&self.cx);
        bridge!(self, &port).share_dests()
    }

    fn save_share(&mut self, dest: usize) -> Result<String, String> {
        use api::DoctorPort as Tile;
        let port = CxPort(&self.cx);
        let b = bridge!(self, &port);
        let dests = b.share_dests();
        let d = dests.get(dest).ok_or_else(|| "that place is not there any more".to_string())?;
        b.save_share(&d.dir).map(|p| p.display().to_string())
    }

    fn extend_devmode(&mut self, hours: u32) -> Result<String, String> {
        use api::DoctorPort as Tile;
        let port = CxPort(&self.cx);
        let b = bridge!(self, &port);
        let until = b.extend_devmode(hours)?;
        Ok(format!("Developer mode now switches off at {}.", b.stamp(until)))
    }

    fn audit(&mut self, action: &str, subject: &str) {
        use super::doctor_port::DoctorPort as Shell;
        CxPort(&self.cx).audit(action, subject);
    }

    fn copy(&mut self, text: &str) {
        crate::ui::clipboard::copy(text);
    }

    fn manual(&mut self) -> Option<&mut dyn ManualPort> {
        Some(&mut self.manual)
    }
}

/// The Manual tests tab's port: the usual tab's own state machine, read and written through the core's file handles with the person's scope and the audit log.
pub struct CoreManual {
    cx: AppCx,
    tab: Option<ManualTab>,
    now: std::sync::Arc<dyn Fn() -> i64 + Send + Sync>,
}

impl CoreManual {
    pub fn new(cx: &AppCx) -> CoreManual {
        CoreManual { cx: cx.clone(), tab: None, now: std::sync::Arc::new(iyakki_clock::now_unix) }
    }

    fn sdk_verdict(v: mt::Verdict) -> Verdict {
        match v {
            mt::Verdict::Pass => Verdict::Pass,
            mt::Verdict::Fail => Verdict::Fail,
            mt::Verdict::CannotTest => Verdict::CannotTest,
            mt::Verdict::Skip => Verdict::Skip,
        }
    }

    fn mt_verdict(v: Verdict) -> mt::Verdict {
        match v {
            Verdict::Pass => mt::Verdict::Pass,
            Verdict::Fail => mt::Verdict::Fail,
            Verdict::CannotTest => mt::Verdict::CannotTest,
            Verdict::Skip => mt::Verdict::Skip,
        }
    }

    /// The sentence the usual tab said for the last action: `Ok` when it was good news.
    fn said(tab: &mut ManualTab, otherwise: &str) -> Result<String, String> {
        match tab.msg.take() {
            Some((m, true)) => Ok(m),
            Some((m, false)) => Err(m),
            None => Ok(otherwise.to_string()),
        }
    }

    fn tab(&mut self) -> &mut ManualTab {
        let cx = self.cx.clone();
        let now = self.now.clone();
        self.tab.get_or_insert_with(|| ManualTab::open(&super::doctor_port::CxPort(&cx), now))
    }
}

/// A step of the usual tab as the SDK tab's step (F-SDK-905: the same text, expectation and example picture name, so both tabs show the same picture on the
/// same step; `the_sdk_tab_names_the_same_picture_as_the_usual_tab` keeps them equal).
pub(crate) fn sdk_step(st: &mt::Step, writes: bool) -> Step {
    Step { text: st.text.clone(), expect: st.expect.clone(), writes, shot: st.shot.clone() }
}

/// The bytes of an example picture (the runner's PNG or a JPEG) as pixels for the SDK tab: no larger than 480 by 270, so it is under the SDK's image limit. Bytes
/// that cannot be read give none, and the tab says the picture is not on this computer.
pub(crate) fn shot_image(bytes: &[u8]) -> Option<iyakki_ui_sdk::canvas::Image> {
    let flat = iyakki_picdecode::lesson::flat_within(bytes, 480.0, 270).ok()?;
    let img = iyakki_ui_sdk::canvas::Image { format: iyakki_ui_sdk::canvas::ImageFormat::Rgba, width: flat.width, height: flat.height, seq: 1, data: std::sync::Arc::new(flat.rgba) };
    img.check().ok()?;
    Some(img)
}

impl ManualPort for CoreManual {
    /// F-SDK-905: the example picture a step names, read through the same port call the usual tab uses (the runner's PNGs next to the checklist).
    fn shot(&mut self, scenario: usize, step: usize) -> Option<iyakki_ui_sdk::canvas::Image> {
        use super::doctor_port::DoctorPort as Shell;
        let cx = self.cx.clone();
        let tab = self.tab();
        let sc = tab.scenarios.get(scenario)?;
        let st = sc.steps.get(step).filter(|s| !s.shot.is_empty())?;
        let bytes = super::doctor_port::CxPort(&cx).manual_shot(sc.source, &st.shot)?;
        shot_image(&bytes)
    }

    fn load(&mut self) -> Checklists {
        let cx = self.cx.clone();
        let reopen = self.tab.is_some();
        let tab = self.tab();
        if reopen {
            tab.reload(&super::doctor_port::CxPort(&cx));
        }
        let scenarios = tab
            .scenarios
            .iter()
            .enumerate()
            .map(|(i, sc)| Scenario {
                id: sc.id.clone(),
                title: sc.title.clone(),
                area: sc.area.clone(),
                machines: sc.machines_text(),
                here: sc.applies_to(&tab.hardware),
                needs_person: sc.needs_person,
                source: sc.source.label().to_string(),
                prereq: sc.prereq.clone(),
                steps: sc.steps.iter().enumerate().map(|(k, st)| sdk_step(st, !sc.targets(k).is_empty())).collect(),
                verdicts: tab.verdicts[i].iter().map(|v| v.map(CoreManual::sdk_verdict)).collect(),
                state: match tab.state(i) {
                    mt::State::NotStarted => MState::NotStarted,
                    mt::State::InProgress => MState::InProgress,
                    mt::State::Pass => MState::Pass,
                    mt::State::Fail => MState::Fail,
                    mt::State::CannotTest => MState::CannotTest,
                },
                note: tab.notes[i].clone(),
            })
            .collect();
        Checklists { scenarios, problems: tab.problems.clone(), machine: tab.who.machine.clone(), kinds: mt::PICK_KINDS.iter().map(|k| (k.to_string(), mt::kind_label(k).to_string())).collect() }
    }

    fn pick_machine(&mut self, kind: &str) -> Result<String, String> {
        let cx = self.cx.clone();
        let i = mt::PICK_KINDS.iter().position(|k| *k == kind).ok_or_else(|| format!("`{kind}` is not one of the computers on the list: {}", mt::PICK_KINDS.join(", ")))?;
        let tab = self.tab();
        tab.msg = None;
        tab.pick(i, &super::doctor_port::CxPort(&cx));
        CoreManual::said(tab, "Done.")
    }

    fn record(&mut self, scenario: usize, step: usize, verdict: Verdict, note: &str) -> Result<String, String> {
        let cx = self.cx.clone();
        let tab = self.tab();
        if scenario >= tab.scenarios.len() || step >= tab.scenarios[scenario].steps.len() {
            return Err("There is no such step.".into());
        }
        tab.msg = None;
        tab.notes[scenario] = note.chars().take(mt::MAX_NOTE).collect();
        if tab.record_step(scenario, step, CoreManual::mt_verdict(verdict), &super::doctor_port::CxPort(&cx)) {
            Ok(format!("Step {} {}.", step + 1, verdict.label().to_lowercase()))
        } else {
            CoreManual::said(tab, "The answer could not be saved.").and(Err("The answer could not be saved.".into()))
        }
    }

    fn export(&mut self) -> Result<String, String> {
        let cx = self.cx.clone();
        let tab = self.tab();
        tab.msg = None;
        tab.export(&super::doctor_port::CxPort(&cx));
        CoreManual::said(tab, "Done.")
    }

    fn import(&mut self) -> Result<String, String> {
        let cx = self.cx.clone();
        let tab = self.tab();
        tab.msg = None;
        tab.import(&super::doctor_port::CxPort(&cx));
        CoreManual::said(tab, "Done.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::sdk_apps::DoctorTile;
    use crate::apps::App;

    #[test]
    fn the_port_reads_the_judged_findings_starts_the_slow_reads_and_answers_them_once() {
        let cx = crate::apps::tests::cx_with_admin_store("doctor-sdk-port");
        let mut p = CoreDoctorPort::new(&cx);
        let first = p.gather();
        assert!(first.windows(2).all(|w| w[0].severity <= w[1].severity), "worst first");
        p.slow_start();
        let all = iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || p.slow_answer().ok_or_else(|| "the slow reads came back".to_string()));
        assert!(all.len() >= first.len(), "the slow reads only add findings");
        assert!(p.slow_answer().is_none(), "once");
        // F-SDK-7504: the finished run is kept for the Check-ups page, under this computer's name
        use crate::apps::doctor_port::DoctorPort as _;
        let home = crate::apps::doctor_port::CxPort(&cx).home();
        let kept = iyakki_shared::checkups::Store::new(&iyakki_shared::checkups::folder(&home)).read();
        let run = kept.doctor.get(&crate::hostname::current("iyakki")).expect("the run is kept under this computer's name");
        let problems = all.iter().filter(|f| f.severity == api::Severity::Problem).count();
        assert_eq!(run.state == iyakki_shared::checkups::State::Fail, problems > 0, "a run fails exactly when it found a problem");
        assert!(p.build_share().contains("==="), "the bundle has its sections");
        assert!(!p.share_dests().is_empty() && p.save_share(99).is_err(), "the home folder is a place and a place that is not there is refused");
    }

    /// F-SDK-905: the parity of the two tabs: the step the SDK tab shows names the very picture the usual tab names, and the pixels are what the one decoder makes of
    /// the same bytes; a file that is not a picture is none (the tab says so), never a crash.
    #[test]
    fn the_sdk_tab_names_the_same_picture_as_the_usual_tab() {
        let old = mt::Step { text: "Open it".into(), expect: "It opens".into(), clause: "A.b".into(), shot: "shots/login.png".into(), runner_did: String::new() };
        let new = sdk_step(&old, true);
        assert_eq!((new.text.as_str(), new.expect.as_str(), new.shot.as_str(), new.writes), ("Open it", "It opens", "shots/login.png", true));
        assert_eq!(sdk_step(&mt::Step::default(), false).shot, "", "a step with no picture names none");
        let png = crate::apps::chatpic::fixtures::png(8, 6, [200, 30, 30]);
        let img = shot_image(&png).expect("a PNG is read");
        assert_eq!((img.width, img.height), (8, 6));
        assert_eq!(&img.data[..4], &[200, 30, 30, 255], "the first pixel is the colour of the file");
        assert!(shot_image(b"not a picture").is_none() && shot_image(&[]).is_none());
        // a big picture is cut down to the SDK's size
        let big = shot_image(&crate::apps::chatpic::fixtures::png(1920, 1080, [1, 2, 3])).expect("a large PNG is read");
        assert!(big.width <= 480 && big.height <= 270, "{}x{}", big.width, big.height);
    }

    #[test]
    fn the_manual_port_lists_the_computers_refuses_an_answer_before_the_pick_and_keeps_the_pick_through_the_core() {
        let cx = crate::apps::tests::cx_with_admin_store("doctor-sdk-manual");
        let mut p = CoreDoctorPort::new(&cx);
        let m = p.manual().expect("the shell hands the app the checklists port");
        let c = m.load();
        assert!(c.machine.is_empty(), "the computer is never guessed from the hardware");
        // every computer of the list is on the pick (the ARM boards too, KI-10601), none twice
        assert_eq!(c.kinds.len(), mt::PICK_KINDS.len());
        for k in ["raspberry-pi", "kv260", "jetson"] {
            assert!(c.kinds.iter().any(|(id, _)| id == k), "{k} is on the list");
        }
        assert_eq!(c.kinds.iter().map(|(k, _)| k.as_str()).collect::<std::collections::BTreeSet<_>>().len(), c.kinds.len());
        assert!(c.kinds.iter().any(|(k, w)| k == "lenovo" && w == "Lenovo"));
        assert_eq!(m.record(9999, 0, Verdict::Pass, "").unwrap_err(), "There is no such step.");
        assert!(m.pick_machine("toaster").is_err());
        assert!(m.pick_machine("lenovo").is_ok(), "the pick is written through the core's file handles");
        assert_eq!(m.load().machine, "lenovo");
        assert!(m.import().is_err(), "nothing to merge in a fresh home folder");
    }

    #[test]
    fn the_tile_opens_the_doctor_app_and_names_it_like_the_usual_screen() {
        let t = DoctorTile::new();
        assert_eq!((t.title(), t.help().is_empty()), ("Doctor", false));
    }
}
