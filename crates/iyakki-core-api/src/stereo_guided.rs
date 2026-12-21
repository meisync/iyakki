//! The guided calibration session of the core (F-STEREO-11): ONE start and ONE card, then the core itself watches the live pictures of the
//! camera view the person already allowed, feeds both eyes to [`iyakki_stereo::guide::Guide`] (which says why a picture is refused and what
//! to change), keeps each good pair in memory, and at the target count works the lenses and the pair out with
//! [`iyakki_stereo::session::calibrate_session`]. The result is kept for the person and that camera (F-STEREO-10, through the
//! [`CalibrationStore`]) and said in words with [`iyakki_stereo::guide::result_words`]. The pictures are never written anywhere and are dropped
//! when the run ends. Stop ends a run at once and keeps nothing.
//!
//! Who drives a run: in the real core a thread of the core takes a step about every 50 ms ([`StereoCore::with_runner`]); without it (tests,
//! the fake core) every [`Stereo::guided_status`] call takes one step, so a test decides each picture.
use super::*;
use iyakki_stereo::guide::Guide;
use iyakki_stereo::session::{PairInput, PairOutcome};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// The longest a run may wait for good pictures before the core stops it by itself.
const RUN_LIMIT: std::time::Duration = std::time::Duration::from_secs(30 * 60);
const STEP: std::time::Duration = std::time::Duration::from_millis(50);
/// While the camera cannot be read (the Stereo app was closed, the camera was taken away) the run looks once a second, not every step, and
/// it ends after this long: a closed app must not leave a thread working for half an hour.
const PAUSE_STEP: std::time::Duration = std::time::Duration::from_millis(if cfg!(test) { 50 } else { 1000 });
const PAUSE_LIMIT: std::time::Duration = std::time::Duration::from_secs(if cfg!(test) { 1 } else { 10 });

pub(super) fn real_clock() -> ClockFn {
    let t0 = std::time::Instant::now();
    Arc::new(move || t0.elapsed())
}

static CALLS: AtomicU64 = AtomicU64::new(1);

pub(super) struct Run {
    board: GuidedBoard,
    spec: iyakki_stereo::calib::BoardSpec,
    phase: GuidedPhase,
    call: Option<String>,
    card: String,
    /// Taken out while a step works on a picture (`None`: a step is busy).
    guide: Option<Guide>,
    kept: Vec<PairInput>,
    last_seq: u64,
    line: String,
    hints: Vec<String>,
    refused: Option<String>,
    result: Option<String>,
    take_more: bool,
    baseline_mm: Option<f32>,
    focal_px: Option<f32>,
    error_px: Option<f32>,
    eye: Option<(u32, u32)>,
    /// The live line of the last picture: how wide the board was seen against the width it needs, or that none was seen.
    seen: Option<String>,
    taken: u32,
    /// What the run waits for now (None: it is looking at every new picture), when the wait ends, and the times the countdowns and the hint
    /// are counted from (the clock of the core).
    wait: Option<Wait>,
    last_good_at: Duration,
    board_seen_at: Duration,
    /// A good pose held still: kept when the clock reaches the second field.
    pending: Option<(PairInput, Duration)>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum WaitKind {
    /// No board in any eye: the core looks again after the pause.
    NoBoard,
    /// A board seen but the picture refused (for example in one eye only).
    Refused,
    /// A board seen but moving.
    Moving,
    /// Good and still: the picture is kept when the hold is over.
    Hold,
}

#[derive(Clone, Copy, Debug)]
struct Wait {
    kind: WaitKind,
    until: Option<Duration>,
}

/// Whole seconds left until `until`, rounded up; `None` when nothing is counted or it is over.
fn left_s(until: Option<Duration>, now: Duration) -> Option<u32> {
    let d = until?.checked_sub(now)?;
    let s = (d.as_millis() as u64).div_ceil(1000) as u32;
    (s > 0).then_some(s)
}

/// The gentle hint after this long without a board.
const NO_BOARD_HINT_AFTER: Duration = Duration::from_secs(20);
const NO_BOARD_HINT: &str = "No board for a while: come closer so the board fills a third to a half of the picture, add light on it, hold it flat, and tilt it so no lamp or window glares off the paper";

impl Run {
    fn status(&self, pair: &str, now: Duration) -> GuidedStatus {
        let running = self.phase == GuidedPhase::Running;
        let seconds_to_next = if running { self.wait.and_then(|w| left_s(w.until, now)) } else { None };
        let waiting_reason = self.wait.filter(|_| running).map(|w| {
            let n = seconds_to_next.map(|n| format!(" in {n} s"));
            match w.kind {
                WaitKind::NoBoard => format!("Waiting for the board{}", n.map(|n| format!(": looking again{n}")).unwrap_or_default()),
                WaitKind::Refused => format!("Picture refused, move the board and try again{}", n.unwrap_or_default()),
                WaitKind::Moving => "Board seen, hold still".to_string(),
                WaitKind::Hold => format!("Board seen, hold still{}", n.map(|n| format!(": picture{n}")).unwrap_or_default()),
            }
        });
        let no_board_long = running && now.saturating_sub(self.board_seen_at) >= NO_BOARD_HINT_AFTER;
        GuidedStatus {
            pair: pair.to_string(),
            phase: self.phase,
            call: if self.phase == GuidedPhase::Asking { self.call.clone() } else { None },
            card: self.card.clone(),
            board: Some(self.board.clone()),
            taken: self.taken,
            target: self.board.pairs,
            line: self.line.clone(),
            hints: self.hints.clone(),
            refused: self.refused.clone(),
            result: self.result.clone(),
            take_more: self.take_more,
            baseline_mm: self.baseline_mm,
            focal_px: self.focal_px,
            error_px: self.error_px,
            eye: self.eye,
            mode: self.eye.map(|(w, h)| mode_words(w, h)),
            seen: if running { self.seen.clone() } else { None },
            waiting_reason,
            seconds_to_next,
            since_good_s: running.then(|| now.saturating_sub(self.last_good_at).as_secs() as u32),
            waiting_hint: no_board_long.then(|| NO_BOARD_HINT.to_string()),
        }
    }

    fn live(&self) -> bool {
        matches!(self.phase, GuidedPhase::Asking | GuidedPhase::Running | GuidedPhase::Calibrating)
    }

    /// The number of the picture being looked for, `1` to the target.
    fn next_no(&self) -> u32 {
        (self.taken + 1).min(self.board.pairs)
    }
}

/// The picture size the session works on, in words, with a warning when the eyes are small for a board (the owner's Lenovo got 400 x 300).
fn mode_words(w: u32, h: u32) -> String {
    if w < 640 {
        format!("each eye {w} x {h} pixels (small: a board is hard to find; the camera's largest side-by-side size gives sharper corners)")
    } else {
        format!("each eye {w} x {h} pixels")
    }
}

fn idle(pair: &str) -> GuidedStatus {
    GuidedStatus { pair: pair.to_string(), line: "No calibration runs. Start one with the printed board in front of the camera.".into(), ..GuidedStatus::default() }
}

/// The pieces of the core a step needs (all shared, so the core's own thread can hold them).
#[derive(Clone)]
pub(super) struct Parts {
    source: Arc<dyn PairSource>,
    audit: AuditFn,
    st: Arc<Mutex<BTreeMap<(String, String), PairState>>>,
    guided: Arc<Mutex<BTreeMap<(String, String), Run>>>,
    store: Option<Arc<dyn CalibrationStore>>,
    loaded: Arc<Mutex<std::collections::BTreeSet<String>>>,
    clock: ClockFn,
    look_every: Duration,
    hold: Duration,
}

#[cfg(test)]
pub(super) fn gray_eye_for_tests(rgba: &[u8], w: usize, h: usize) -> iyakki_stereo::Image {
    gray_eye(rgba, w, h)
}

fn gray_eye(rgba: &[u8], w: usize, h: usize) -> iyakki_stereo::Image {
    iyakki_stereo::Image::gray_from_fn(w, h, |x, y| {
        let i = (y * w + x) * 4;
        ((rgba[i] as u32 * 77 + rgba[i + 1] as u32 * 150 + rgba[i + 2] as u32 * 29) >> 8) as u8
    })
}

impl Parts {
    /// Read the person's kept calibrations once (only where nothing newer is set).
    pub(super) fn ensure_loaded(&self, user: &str) {
        let Some(store) = &self.store else { return };
        if !lk(&self.loaded).insert(user.to_string()) {
            return;
        }
        let kept = store.load(user);
        let mut all = lk(&self.st);
        for (pair, cal) in kept {
            let ps = all.entry((user.to_string(), pair)).or_default();
            if ps.cal.is_none() {
                ps.cal = Some(cal);
                ps.cal_version += 1;
            }
        }
    }

    /// Write the person's calibrations to the store; a failure is said in the audit, the calibration stays for this run of the core.
    pub(super) fn persist(&self, user: &str) {
        let Some(store) = &self.store else { return };
        self.ensure_loaded(user);
        let mine: BTreeMap<String, StereoCalibration> = lk(&self.st).iter().filter(|(k, _)| k.0 == user).filter_map(|(k, p)| p.cal.clone().map(|c| (k.1.clone(), c))).collect();
        if let Err(e) = store.save(user, &mine) {
            (self.audit)(user, "stereo.calibrate", &format!("could not keep the calibration: {e}"));
        }
    }

    fn phase(&self, key: &(String, String)) -> GuidedPhase {
        lk(&self.guided).get(key).map(|r| r.phase).unwrap_or_default()
    }

    /// One step of a running calibration: look at the newest pair (if it is new), let the guide judge it, keep it when it is good, and at the
    /// target count calibrate and keep the result.
    pub(super) fn step(&self, user: &str, pair: &str) {
        let key = (user.to_string(), pair.to_string());
        let (mut guide, last_seq) = {
            let mut g = lk(&self.guided);
            let Some(run) = g.get_mut(&key) else { return };
            if run.phase != GuidedPhase::Running {
                return;
            }
            let now = (self.clock)();
            if let Some((_, ready)) = &run.pending {
                if now < *ready {
                    return;
                }
                // the pose was held long enough: the picture is kept now
                let Some((pic, _)) = run.pending.take() else { return };
                run.kept.push(pic);
                run.taken = run.kept.len() as u32;
                run.last_good_at = now;
                run.wait = None;
                let next = run.hints.first().cloned().unwrap_or_else(|| "move the board to a new place, distance or tilt".into());
                run.line = format!("Picture {} of {} taken - {next}", run.taken, run.board.pairs);
                if run.kept.len() < run.board.pairs as usize {
                    return;
                }
                return self.calibrate(user, pair, &key, g);
            }
            if run.wait.and_then(|w| w.until).is_some_and(|u| now < u) {
                return;
            }
            let Some(guide) = run.guide.take() else { return };
            (guide, run.last_seq)
        };
        let pic = self.source.latest_full_after(user, pair, last_seq);
        let put_back = |guide: Guide, line: Option<String>| {
            let mut g = lk(&self.guided);
            if let Some(run) = g.get_mut(&key) {
                if run.phase == GuidedPhase::Running {
                    run.guide = Some(guide);
                    if let Some(l) = line {
                        run.line = format!("Picture {} of {} - {l}", run.next_no(), run.board.pairs);
                    }
                }
            }
        };
        let pic = match pic {
            Err(e) => return put_back(guide, Some(format!("paused: {e}"))),
            Ok(None) => return put_back(guide, (last_seq == 0).then(|| "waiting for a picture from the camera".to_string())),
            Ok(Some(p)) if p.seq <= last_seq => return put_back(guide, None),
            Ok(Some(p)) => p,
        };
        if pic.width == 0 || pic.height == 0 || pic.left.len() != pic.width * pic.height * 4 || pic.right.len() != pic.left.len() {
            return put_back(guide, Some("the two eyes are not the same size".into()));
        }
        let (l, r) = (gray_eye(&pic.left, pic.width, pic.height), gray_eye(&pic.right, pic.width, pic.height));
        let v = guide.feed(&l, &r);
        let enough = guide.enough();
        let mut g = lk(&self.guided);
        let Some(run) = g.get_mut(&key) else { return };
        if run.phase != GuidedPhase::Running {
            // stopped while this picture was looked at: nothing more is kept
            return;
        }
        run.guide = Some(guide);
        run.last_seq = pic.seq;
        let now = (self.clock)();
        run.eye = Some((pic.width as u32, pic.height as u32));
        run.seen = Some(v.seen_words(pic.width, pic.height));
        run.hints = v.hints.clone();
        run.refused = v.refused.clone();
        if v.refused.is_none() || v.board_px.is_some() {
            run.board_seen_at = now;
        }
        run.wait = None;
        if v.take && !self.hold.is_zero() {
            // held still before it is kept: the countdown is the wait
            let pic = PairInput { name: format!("pair{:02}", run.kept.len() + 1), left: l, right: r };
            run.pending = Some((pic, now + self.hold));
            run.wait = Some(Wait { kind: WaitKind::Hold, until: Some(now + self.hold) });
            run.line = format!("Picture {} of {} - hold still", run.next_no(), run.board.pairs);
            return;
        }
        if v.take {
            run.kept.push(PairInput { name: format!("pair{:02}", run.kept.len() + 1), left: l, right: r });
            run.taken = run.kept.len() as u32;
            run.last_good_at = now;
            let next = v.hints.first().cloned().unwrap_or_else(|| "move the board to a new place, distance or tilt".into());
            run.line = format!("Picture {} of {} taken - {next}", run.taken, run.board.pairs);
        } else {
            if v.refused.is_some() {
                let kind = if v.board_px.is_some() { WaitKind::Refused } else { WaitKind::NoBoard };
                run.wait = Some(Wait { kind, until: (!self.look_every.is_zero()).then(|| now + self.look_every) });
            } else if v.hints.iter().any(|h| h == "hold still") {
                run.wait = Some(Wait { kind: WaitKind::Moving, until: None });
            }
            let why = v.hints.first().cloned().or(v.refused.clone()).unwrap_or_else(|| "hold still".into());
            run.line = format!("Picture {} of {} - {why}", run.next_no(), run.board.pairs);
        }
        if !enough {
            return;
        }
        self.calibrate(user, pair, &key, g)
    }

    /// All pictures are kept: work out the calibration and keep it (`g` is the lock on the runs, given up while it is worked out).
    fn calibrate(&self, user: &str, pair: &str, key: &(String, String), mut g: std::sync::MutexGuard<'_, BTreeMap<(String, String), Run>>) {
        let Some(run) = g.get_mut(key) else { return };
        run.phase = GuidedPhase::Calibrating;
        run.wait = None;
        run.line = format!("All {} pictures taken - working out the calibration", run.board.pairs);
        let kept = std::mem::take(&mut run.kept);
        let spec = run.spec;
        drop(g);
        let out = iyakki_stereo::session::calibrate_session_auto(&kept, spec.square_m, None);
        let taken = kept.len();
        drop(kept);
        let mut g = lk(&self.guided);
        let Some(run) = g.get_mut(key) else { return };
        if run.phase != GuidedPhase::Calibrating {
            return;
        }
        run.guide = None;
        match out {
            Ok(rep) => {
                let (words, more) = iyakki_stereo::guide::result_words(&rep, taken);
                let used = rep.pairs.iter().filter(|p| p.outcome == PairOutcome::Used).count();
                let cal = StereoCalibration {
                    focal_px: Some(rep.calib.left.fx as f32),
                    focal_width: rep.w as u32,
                    fov_deg: None,
                    baseline_mm: rep.baseline_mm as f32,
                    calibrated: true,
                    note: format!("calibrated with the printed board: error {:.2} px over {used} pairs", rep.rms_stereo),
                };
                run.phase = GuidedPhase::Done;
                run.result = Some(words);
                run.take_more = more;
                run.baseline_mm = Some(cal.baseline_mm);
                run.focal_px = cal.focal_px;
                run.error_px = Some(rep.rms_stereo as f32);
                run.line = format!("Calibrated: baseline {:.1} mm, error {:.2} px - kept for this camera", rep.baseline_mm, rep.rms_stereo);
                drop(g);
                {
                    let mut all = lk(&self.st);
                    let ps = all.entry(key.clone()).or_default();
                    ps.cal = Some(cal);
                    ps.cal_version += 1;
                }
                self.persist(user);
                (self.audit)(user, "stereo.guided", &format!("{pair}: done, baseline {:.1} mm, error {:.2} px, {used} of {taken} pairs used", rep.baseline_mm, rep.rms_stereo));
            }
            Err(e) => {
                run.phase = GuidedPhase::Failed;
                run.result = Some(format!("The calibration could not be worked out: {e}. Take more pictures at other tilts, distances and places in the picture."));
                run.take_more = true;
                run.line = "Calibration failed - take more pictures".into();
                drop(g);
                (self.audit)(user, "stereo.guided", &format!("{pair}: failed: {e}"));
            }
        }
    }
}

impl StereoCore {
    pub(super) fn parts(&self) -> Parts {
        Parts { source: self.source.clone(), audit: self.audit.clone(), st: self.st.clone(), guided: self.guided.clone(), store: self.store.clone(), loaded: self.loaded.clone(), clock: self.clock.clone(), look_every: self.look_every, hold: self.hold }
    }

    pub(super) fn g_start(&self, user: &str, pair: &str, board: &GuidedBoard) -> Result<GuidedStatus, String> {
        let key = Self::key(user, pair)?;
        let spec = run_board_spec(board)?;
        let mut g = lk(&self.guided);
        if let Some(run) = g.get(&key).filter(|r| r.live()) {
            return Ok(run.status(pair, (self.clock)()));
        }
        let call = format!("guided-{}", CALLS.fetch_add(1, Ordering::SeqCst));
        let card = format!(
            "Calibrate the stereo camera {pair}? The core watches the live pictures of the camera view you already allowed and takes {} pictures of the printed board by itself (squares of 25 mm; the number of squares across and down is found by itself), then works out both lenses and keeps the calibration for this camera. The pictures stay in memory and are thrown away after; nothing is saved as a picture. Stop ends it at any time.",
            board.pairs
        );
        let run = Run {
            board: board.clone(),
            spec,
            phase: GuidedPhase::Asking,
            call: Some(call),
            card,
            guide: None,
            kept: Vec::new(),
            last_seq: 0,
            line: "Answer the card to start the calibration".into(),
            hints: Vec::new(),
            refused: None,
            result: None,
            take_more: false,
            baseline_mm: None,
            focal_px: None,
            error_px: None,
            eye: None,
            seen: None,
            taken: 0,
            wait: None,
            last_good_at: Duration::ZERO,
            board_seen_at: Duration::ZERO,
            pending: None,
        };
        let s = run.status(pair, (self.clock)());
        g.insert(key, run);
        drop(g);
        (self.audit)(user, "stereo.guided", &format!("{pair}: asked"));
        Ok(s)
    }

    pub(super) fn g_decide(&self, user: &str, pair: &str, call: &str, yes: bool) -> Result<GuidedStatus, String> {
        let key = Self::key(user, pair)?;
        let mut g = lk(&self.guided);
        let run = g.get_mut(&key).filter(|r| r.phase == GuidedPhase::Asking && r.call.as_deref() == Some(call)).ok_or("there is no such calibration card to answer")?;
        run.call = None;
        if !yes {
            run.phase = GuidedPhase::Idle;
            run.line = "No calibration: you said no on the card.".into();
            let s = run.status(pair, (self.clock)());
            drop(g);
            (self.audit)(user, "stereo.guided", &format!("{pair}: no"));
            return Ok(s);
        }
        run.phase = GuidedPhase::Running;
        run.guide = Some(Guide::auto(run.spec.square_m, run.board.pairs as usize));
        run.line = format!("Picture 1 of {} - waiting for a picture from the camera", run.board.pairs);
        let now = (self.clock)();
        (run.last_good_at, run.board_seen_at) = (now, now);
        let s = run.status(pair, now);
        drop(g);
        (self.audit)(user, "stereo.guided", &format!("{pair}: yes"));
        if self.runner {
            let (parts, u, p) = (self.parts(), user.to_string(), pair.to_string());
            let spawned = std::thread::Builder::new().name("stereo-guided".into()).spawn(move || {
                let t0 = std::time::Instant::now();
                let key = (u.clone(), p.clone());
                let mut paused_since: Option<std::time::Instant> = None;
                loop {
                    parts.step(&u, &p);
                    let paused = lk(&parts.guided).get(&key).is_some_and(|r| r.phase == GuidedPhase::Running && r.line.contains("paused:"));
                    paused_since = if paused { Some(paused_since.unwrap_or_else(std::time::Instant::now)) } else { None };
                    if paused_since.is_some_and(|t| t.elapsed() > PAUSE_LIMIT) {
                        if let Some(run) = lk(&parts.guided).get_mut(&key) {
                            run.phase = GuidedPhase::Stopped;
                            run.kept.clear();
                            run.pending = None;
                            run.guide = None;
                            run.line = format!("Stopped: the camera could not be read for {} s (is the Stereo app still open?) - start again with the board in view", PAUSE_LIMIT.as_secs());
                        }
                        (parts.audit)(&u, "stereo.guided", &format!("{p}: stopped, the camera could not be read"));
                        break;
                    }
                    if paused_since.is_some() {
                        std::thread::sleep(PAUSE_STEP);
                        continue;
                    }
                    match parts.phase(&key) {
                        GuidedPhase::Running if t0.elapsed() > RUN_LIMIT => {
                            if let Some(run) = lk(&parts.guided).get_mut(&key) {
                                run.phase = GuidedPhase::Stopped;
                                run.kept.clear();
                                run.pending = None;
                                run.guide = None;
                                run.line = format!("Stopped after 30 minutes at {} of {} pictures - start again with the board in view", run.taken, run.board.pairs);
                            }
                            (parts.audit)(&u, "stereo.guided", &format!("{p}: stopped after 30 minutes"));
                            break;
                        }
                        GuidedPhase::Running | GuidedPhase::Calibrating => std::thread::sleep(STEP),
                        _ => break,
                    }
                }
            });
            if let Err(e) = spawned {
                if let Some(run) = lk(&self.guided).get_mut(&(user.to_string(), pair.to_string())) {
                    run.phase = GuidedPhase::Failed;
                    run.result = Some(format!("the calibration could not start: {e}"));
                }
                return Err(format!("the calibration could not start: {e}"));
            }
        }
        Ok(s)
    }

    pub(super) fn g_status(&self, user: &str, pair: &str) -> Result<GuidedStatus, String> {
        let key = Self::key(user, pair)?;
        if !self.runner {
            self.parts().step(user, pair);
        }
        Ok(lk(&self.guided).get(&key).map(|r| r.status(pair, (self.clock)())).unwrap_or_else(|| idle(pair)))
    }

    pub(super) fn g_stop(&self, user: &str, pair: &str) -> Result<GuidedStatus, String> {
        let key = Self::key(user, pair)?;
        let mut g = lk(&self.guided);
        let run = g.get_mut(&key).filter(|r| r.live()).ok_or("no calibration of yours runs on this camera")?;
        run.phase = GuidedPhase::Stopped;
        run.call = None;
        run.kept.clear();
        run.pending = None;
        run.guide = None;
        run.line = format!("Stopped at {} of {} pictures - nothing was kept", run.taken, run.board.pairs);
        let (s, taken, n) = (run.status(pair, (self.clock)()), run.taken, run.board.pairs);
        drop(g);
        (self.audit)(user, "stereo.guided", &format!("{pair}: stopped at {taken} of {n}"));
        Ok(s)
    }

    pub(super) fn g_print(&self, user: &str, board: &GuidedBoard, letter: bool) -> Result<String, String> {
        if user.is_empty() {
            return Err("nobody is signed in".into());
        }
        let svg = guided_board_svg(board, letter)?;
        let files = self.files.as_ref().ok_or("this core cannot save files: the board file can be made with the stereo-calib tool on another computer")?;
        let name = format!(
            "stereo-board-{}x{}-{}mm-{}.svg",
            board.inner_cols.min(board.inner_rows) + 1,
            board.inner_cols.max(board.inner_rows) + 1,
            board.square_mm.round() as u32,
            if letter { "letter" } else { "a4" }
        );
        let at = files(user, &name, svg.as_bytes())?;
        (self.audit)(user, "stereo.guided", &format!("board saved: {name}"));
        Ok(format!("Saved {at}. {}", guided_instructions(board, letter)))
    }
}
