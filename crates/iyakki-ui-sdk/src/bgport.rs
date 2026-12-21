//! Ports that never make the UI thread wait (the lag of the Stereo, Cameras and Radio apps, 2026-12-20).
//!
//! A view calls its port inside `tick()`, on the thread that draws and reads the mouse. A picture is a few megabytes handed over in 40 KB pieces,
//! one round trip each, and a call also waits for any lock the core holds, so one slow call froze the screen. [`BgStereo`] and [`BgCameras`] wrap
//! the real port (which must be `Send`): a worker thread asks for the pictures (and the wizard's status) at its own pace and keeps ONLY the newest
//! result in a mailbox; `frame()` on the wrapper takes what is there and returns at once. Nothing is queued (an older picture is dropped for a newer
//! one), the quick reads are tried without waiting (the last answer is given while the worker is mid-call), and the worker ends when the wrapper is
//! dropped or when nobody has asked for a picture for a moment (a hidden or closed view). What a person presses (mark, calibrate, snapshot) still
//! goes straight to the port, so the answer is exact. The port trait is the same, so an app only wraps its port.
use crate::cameras::*;
use crate::canvas::{Image, ImageFormat};
use crate::stereo::*;
use crate::stereo::Mark;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};
use std::time::{Duration, Instant};

/// How long the worker goes on after the last ask for a picture.
const KEEP_ASKING: Duration = Duration::from_millis(2000);
/// The pause between two rounds of the worker.
const ROUND: Duration = Duration::from_millis(50);

fn lk<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The port, if nobody is using it right now.
fn try_port<T: ?Sized>(m: &Mutex<Box<T>>) -> Option<MutexGuard<'_, Box<T>>> {
    match m.try_lock() {
        Ok(g) => Some(g),
        Err(TryLockError::Poisoned(p)) => Some(p.into_inner()),
        Err(TryLockError::WouldBlock) => None,
    }
}

fn nap(stop: &AtomicBool, d: Duration) {
    let end = Instant::now() + d;
    while !stop.load(Ordering::SeqCst) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(5).min(d));
    }
}

// ------------------------------------------------------------------------------------------------------------------------------- stereo

#[derive(Default)]
struct StereoWant {
    frame: Option<(String, Instant)>,
    status: Option<(String, Instant)>,
}

#[derive(Default)]
struct StereoOut {
    frame: Option<Frame>,
    frame_err: Option<String>,
    status: Option<(String, StereoResult<CalRun>)>,
    marks: BTreeMap<String, Vec<Mark>>,
    calib: BTreeMap<String, Calib>,
}

struct StereoShared {
    port: Mutex<Box<dyn StereoPort + Send>>,
    stop: AtomicBool,
    running: AtomicBool,
    want: Mutex<StereoWant>,
    out: Mutex<StereoOut>,
}

/// A [`StereoPort`] whose `frame` and `guided_status` come from a worker thread (see the module text).
pub struct BgStereo {
    sh: Arc<StereoShared>,
}

impl BgStereo {
    pub fn new(port: Box<dyn StereoPort + Send>) -> BgStereo {
        BgStereo { sh: Arc::new(StereoShared { port: Mutex::new(port), stop: AtomicBool::new(false), running: AtomicBool::new(false), want: Mutex::default(), out: Mutex::default() }) }
    }

    fn wake(&self) {
        if self.sh.running.swap(true, Ordering::SeqCst) {
            return;
        }
        let sh = self.sh.clone();
        let spawned = std::thread::Builder::new().name("stereo-reader".into()).spawn(move || Self::work(sh));
        if spawned.is_err() {
            self.sh.running.store(false, Ordering::SeqCst);
        }
    }

    fn work(sh: Arc<StereoShared>) {
        let mut after = 0u64;
        let mut last_pair = String::new();
        while !sh.stop.load(Ordering::SeqCst) {
            let (frame, status) = {
                let w = lk(&sh.want);
                (w.frame.clone().filter(|f| f.1.elapsed() < KEEP_ASKING), w.status.clone().filter(|f| f.1.elapsed() < KEEP_ASKING))
            };
            if frame.is_none() && status.is_none() {
                // nobody asks (the view is hidden or closed): the worker ends; the next ask starts it again
                break;
            }
            if let Some((pair, _)) = frame {
                if pair != last_pair {
                    after = 0;
                    last_pair = pair.clone();
                }
                let r = lk(&sh.port).frame(&pair, after);
                let mut out = lk(&sh.out);
                match r {
                    Ok(Some(f)) => {
                        after = f.seq;
                        out.frame = Some(f);
                        out.frame_err = None;
                    }
                    Ok(None) => out.frame_err = None,
                    Err(e) => out.frame_err = Some(e),
                }
            }
            if let Some((pair, _)) = status {
                let r = lk(&sh.port).guided_status(&pair);
                lk(&sh.out).status = Some((pair, r));
            }
            nap(&sh.stop, ROUND * 4);
        }
        sh.running.store(false, Ordering::SeqCst);
    }
}

#[cfg(test)]
impl BgStereo {
    /// Whether the worker thread is alive (a test waits for it to end).
    fn worker_running(&self) -> bool {
        self.sh.running.load(Ordering::SeqCst)
    }
    fn running_flag(&self) -> Arc<StereoShared> {
        self.sh.clone()
    }
}

impl Drop for BgStereo {
    fn drop(&mut self) {
        self.sh.stop.store(true, Ordering::SeqCst);
    }
}

impl StereoPort for BgStereo {
    fn pairs(&mut self) -> StereoResult<Vec<Pair>> {
        lk(&self.sh.port).pairs()
    }
    fn calibration(&mut self, pair: &str) -> StereoResult<Calib> {
        if let Some(mut p) = try_port(&self.sh.port) {
            let r = p.calibration(pair);
            if let Ok(c) = &r {
                lk(&self.sh.out).calib.insert(pair.to_string(), c.clone());
            }
            return r;
        }
        lk(&self.sh.out).calib.get(pair).cloned().ok_or_else(|| "the calibration is being read".to_string())
    }
    fn set_calibration(&mut self, pair: &str, c: &Calib) -> StereoResult<Calib> {
        lk(&self.sh.port).set_calibration(pair, c)
    }
    fn reset_calibration(&mut self, pair: &str) -> StereoResult<Calib> {
        lk(&self.sh.port).reset_calibration(pair)
    }
    fn calibrate_with_known(&mut self, pair: &str, bbox: [f32; 4], known_mm: f32) -> StereoResult<Calib> {
        lk(&self.sh.port).calibrate_with_known(pair, bbox, known_mm)
    }
    fn frame(&mut self, pair: &str, after: u64) -> StereoResult<Option<Frame>> {
        lk(&self.sh.want).frame = Some((pair.to_string(), Instant::now()));
        self.wake();
        let mut out = lk(&self.sh.out);
        if let Some(e) = out.frame_err.clone() {
            return Err(e);
        }
        Ok(out.frame.take().filter(|f| f.seq > after))
    }
    fn distance_in(&mut self, pair: &str, bbox: [f32; 4]) -> StereoResult<Reading> {
        lk(&self.sh.port).distance_in(pair, bbox)
    }
    fn mark(&mut self, pair: &str, label: &str, bbox: [f32; 4]) -> StereoResult<Mark> {
        lk(&self.sh.port).mark(pair, label, bbox)
    }
    fn auto_mark(&mut self, pair: &str) -> StereoResult<Vec<Mark>> {
        lk(&self.sh.port).auto_mark(pair)
    }
    fn unmark(&mut self, pair: &str, id: u32) -> StereoResult<()> {
        lk(&self.sh.port).unmark(pair, id)
    }
    fn marks(&mut self, pair: &str) -> Vec<Mark> {
        if let Some(mut p) = try_port(&self.sh.port) {
            let m = p.marks(pair);
            lk(&self.sh.out).marks.insert(pair.to_string(), m.clone());
            return m;
        }
        lk(&self.sh.out).marks.get(pair).cloned().unwrap_or_default()
    }
    fn lines(&mut self, pair: &str) -> StereoResult<Vec<PicLine>> {
        lk(&self.sh.port).lines(pair)
    }
    fn ground_map(&mut self, pair: &str) -> StereoResult<GroundMap> {
        lk(&self.sh.port).ground_map(pair)
    }
    fn guided_start(&mut self, pair: &str, board: &CalBoard) -> StereoResult<CalRun> {
        lk(&self.sh.port).guided_start(pair, board)
    }
    fn guided_decide(&mut self, pair: &str, call: &str, yes: bool) -> StereoResult<CalRun> {
        lk(&self.sh.port).guided_decide(pair, call, yes)
    }
    fn guided_status(&mut self, pair: &str) -> StereoResult<CalRun> {
        lk(&self.sh.want).status = Some((pair.to_string(), Instant::now()));
        self.wake();
        match &lk(&self.sh.out).status {
            Some((p, r)) if p == pair => r.clone(),
            _ => Ok(CalRun::default()),
        }
    }
    fn guided_stop(&mut self, pair: &str) -> StereoResult<CalRun> {
        lk(&self.sh.port).guided_stop(pair)
    }
    fn guided_print(&mut self, board: &CalBoard, letter: bool) -> StereoResult<String> {
        lk(&self.sh.port).guided_print(board, letter)
    }
}

// ------------------------------------------------------------------------------------------------------------------------------ cameras

#[derive(Default)]
struct CamWant {
    cams: BTreeMap<String, (Instant, ImageFormat)>,
}

#[derive(Default)]
struct CamOut {
    frames: BTreeMap<String, Image>,
    errors: BTreeMap<String, String>,
    state: Option<ViewState>,
    overlays: BTreeMap<String, Overlay>,
}

struct CamShared {
    port: Mutex<Box<dyn CameraPort + Send>>,
    stop: AtomicBool,
    running: AtomicBool,
    want: Mutex<CamWant>,
    out: Mutex<CamOut>,
}

/// A [`CameraPort`] whose `frame` comes from a worker thread (see the module text); the quick reads (`state`, `overlay`, `events`) are tried
/// without waiting for a picture in flight.
pub struct BgCameras {
    sh: Arc<CamShared>,
}

impl BgCameras {
    pub fn new(port: Box<dyn CameraPort + Send>) -> BgCameras {
        BgCameras { sh: Arc::new(CamShared { port: Mutex::new(port), stop: AtomicBool::new(false), running: AtomicBool::new(false), want: Mutex::default(), out: Mutex::default() }) }
    }

    fn wake(&self) {
        if self.sh.running.swap(true, Ordering::SeqCst) {
            return;
        }
        let sh = self.sh.clone();
        let spawned = std::thread::Builder::new().name("cameras-reader".into()).spawn(move || Self::work(sh));
        if spawned.is_err() {
            self.sh.running.store(false, Ordering::SeqCst);
        }
    }

    fn work(sh: Arc<CamShared>) {
        let mut after: BTreeMap<String, u64> = BTreeMap::new();
        while !sh.stop.load(Ordering::SeqCst) {
            let wanted: Vec<(String, ImageFormat)> = {
                let mut w = lk(&sh.want);
                w.cams.retain(|_, v| v.0.elapsed() < KEEP_ASKING);
                w.cams.iter().map(|(k, v)| (k.clone(), v.1)).collect()
            };
            if wanted.is_empty() {
                break;
            }
            for (cam, fmt) in wanted {
                let a = after.get(&cam).copied().unwrap_or(0);
                let r = lk(&sh.port).frame(&cam, a, fmt);
                let mut out = lk(&sh.out);
                match r {
                    Ok(Some(img)) => {
                        after.insert(cam.clone(), img.seq);
                        out.frames.insert(cam.clone(), img);
                        out.errors.remove(&cam);
                    }
                    Ok(None) => {
                        out.errors.remove(&cam);
                    }
                    Err(e) => {
                        out.errors.insert(cam, e);
                    }
                }
            }
            nap(&sh.stop, ROUND);
        }
        sh.running.store(false, Ordering::SeqCst);
        // a late ask between the last check and the flag starts a new worker at its next call
    }
}

impl Drop for BgCameras {
    fn drop(&mut self) {
        self.sh.stop.store(true, Ordering::SeqCst);
    }
}

impl CameraPort for BgCameras {
    fn list(&mut self) -> CamResult<Vec<CamInfo>> {
        lk(&self.sh.port).list()
    }
    fn open(&mut self, cameras: &[String], large: bool, label: &str) -> CamResult<Vec<CamInfo>> {
        lk(&self.sh.port).open(cameras, large, label)
    }
    fn decide(&mut self, call: &str, approve: bool) -> CamResult<()> {
        lk(&self.sh.port).decide(call, approve)
    }
    fn decide_remember(&mut self, call: &str) -> CamResult<()> {
        lk(&self.sh.port).decide_remember(call)
    }
    fn decide_scope(&mut self, call: &str, scope: CamGrantScope) -> CamResult<()> {
        lk(&self.sh.port).decide_scope(call, scope)
    }
    fn offers_choices(&mut self) -> bool {
        lk(&self.sh.port).offers_choices()
    }
    fn grants(&mut self) -> CamResult<Vec<CamGrant>> {
        lk(&self.sh.port).grants()
    }
    fn remove_grant(&mut self, app: &str) -> CamResult<()> {
        lk(&self.sh.port).remove_grant(app)
    }
    fn saved_view(&mut self) -> Vec<String> {
        lk(&self.sh.port).saved_view()
    }
    fn save_view(&mut self, ids: &[String]) -> CamResult<()> {
        lk(&self.sh.port).save_view(ids)
    }
    fn state(&mut self) -> CamResult<ViewState> {
        if let Some(mut p) = try_port(&self.sh.port) {
            let r = p.state();
            if let Ok(s) = &r {
                lk(&self.sh.out).state = Some(s.clone());
            }
            return r;
        }
        match lk(&self.sh.out).state.clone() {
            Some(s) => Ok(s),
            None => lk(&self.sh.port).state(),
        }
    }
    fn set_visible(&mut self, visible: bool) -> CamResult<()> {
        lk(&self.sh.port).set_visible(visible)
    }
    fn frame(&mut self, camera: &str, after: u64, format: ImageFormat) -> CamResult<Option<Image>> {
        lk(&self.sh.want).cams.insert(camera.to_string(), (Instant::now(), format));
        self.wake();
        let mut out = lk(&self.sh.out);
        if let Some(e) = out.errors.get(camera).cloned() {
            return Err(e);
        }
        if out.frames.get(camera).is_some_and(|f| f.seq > after) {
            return Ok(out.frames.remove(camera));
        }
        Ok(None)
    }
    fn overlay(&mut self, camera: &str) -> CamResult<Overlay> {
        if let Some(mut p) = try_port(&self.sh.port) {
            let r = p.overlay(camera);
            if let Ok(o) = &r {
                lk(&self.sh.out).overlays.insert(camera.to_string(), o.clone());
            }
            return r;
        }
        Ok(lk(&self.sh.out).overlays.get(camera).cloned().unwrap_or_default())
    }
    fn snapshot(&mut self, camera: &str) -> CamResult<String> {
        lk(&self.sh.port).snapshot(camera)
    }
    fn ptz(&mut self, camera: &str, cmd: Ptz) -> CamResult<Option<String>> {
        lk(&self.sh.port).ptz(camera, cmd)
    }
    fn events(&mut self) -> Vec<CamEvent> {
        match try_port(&self.sh.port) {
            Some(mut p) => p.events(),
            None => Vec::new(),
        }
    }
    fn close(&mut self) {
        lk(&self.sh.port).close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_testkit::sync::Counter;
    use iyakki_testkit::wait::{wait_until, BUDGET};
    use std::sync::atomic::AtomicU64;

    /// A port whose picture comes only when the test lets it (`go`): the real socket and core at 1920 x 1080, taking as long as the test wants,
    /// with nothing slept. `done` counts the pictures it has made; `calls` the times it was asked.
    struct GatedStereo {
        go: Arc<Counter>,
        done: Arc<Counter>,
        calls: Arc<AtomicU64>,
    }
    impl StereoPort for GatedStereo {
        fn frame(&mut self, _pair: &str, after: u64) -> StereoResult<Option<Frame>> {
            let seq = self.calls.fetch_add(1, Ordering::SeqCst) + 1;
            self.go.wait_at_least(seq, "the test lets a picture through", BUDGET);
            let img = |v: u8| Image { format: ImageFormat::Rgba, width: 1, height: 1, seq, data: Arc::new(vec![v; 4]) };
            self.done.bump();
            if seq <= after {
                return Ok(None);
            }
            Ok(Some(Frame { seq, left: img(1), right: img(2), depth: img(3), near_mm: 300.0, far_mm: 5000.0 }))
        }
        fn marks(&mut self, _pair: &str) -> Vec<Mark> {
            Vec::new()
        }
    }

    fn gated() -> (Arc<Counter>, Arc<Counter>, Arc<AtomicU64>, BgStereo) {
        let (go, done, calls) = (Arc::new(Counter::new()), Arc::new(Counter::new()), Arc::new(AtomicU64::new(0)));
        let p = BgStereo::new(Box::new(GatedStereo { go: go.clone(), done: done.clone(), calls: calls.clone() }));
        (go, done, calls, p)
    }

    #[test]
    fn a_stalled_stereo_port_never_makes_the_tick_wait_and_the_newest_picture_wins() {
        let (go, done, _calls, mut p) = gated();
        // the port is stuck in its first call: every tick still returns at once
        let mut worst = Duration::ZERO;
        for _ in 0..50 {
            let t = Instant::now();
            assert_eq!(p.frame("stereo:video0", 0), Ok(None));
            let _ = p.marks("stereo:video0");
            worst = worst.max(t.elapsed());
        }
        assert!(worst < Duration::from_millis(20), "a tick waited {worst:?} on a port that is stuck");
        // two pictures are made while nobody takes them: only the newest is kept
        go.bump();
        go.bump();
        done.wait_at_least(2, "two pictures made", BUDGET);
        let mut got = None;
        wait_until(BUDGET, || {
            got = p.frame("stereo:video0", 0).unwrap();
            got.is_some()
        });
        assert_eq!(got.unwrap().seq, 2, "the older picture was dropped for the newer");
        assert_eq!(p.frame("stereo:video0", 2), Ok(None), "nothing newer: nothing again");
        for _ in 0..8 {
            go.bump();
        }
    }

    #[test]
    fn the_stereo_worker_ends_when_nobody_asks_and_starts_again_and_ends_with_the_wrapper() {
        let (go, done, calls, mut p) = gated();
        for _ in 0..50 {
            go.bump();
        }
        let _ = p.frame("stereo:video0", 0);
        done.wait_at_least(2, "the worker fetches while it is asked", BUDGET);
        // nobody asks any more: the worker ends by itself, and a hidden view costs nothing
        wait_until(BUDGET, || !p.worker_running());
        let seen = calls.load(Ordering::SeqCst);
        // asked again: it starts again
        let _ = p.frame("stereo:video0", 0);
        wait_until(BUDGET, || calls.load(Ordering::SeqCst) > seen);
        let flag = p.running_flag();
        drop(p);
        wait_until(BUDGET, || !flag.running.load(Ordering::SeqCst));
    }

    struct GatedCams {
        go: Arc<Counter>,
        calls: Arc<AtomicU64>,
    }
    impl CameraPort for GatedCams {
        fn frame(&mut self, _camera: &str, _after: u64, _format: ImageFormat) -> CamResult<Option<Image>> {
            let seq = self.calls.fetch_add(1, Ordering::SeqCst) + 1;
            self.go.wait_at_least(seq, "the test lets a picture through", BUDGET);
            Ok(Some(Image { format: ImageFormat::Rgba, width: 1, height: 1, seq, data: Arc::new(vec![9; 4]) }))
        }
        fn events(&mut self) -> Vec<CamEvent> {
            Vec::new()
        }
    }

    #[test]
    fn a_stalled_cameras_port_never_makes_the_tick_wait_and_the_newest_picture_wins() {
        let (go, calls) = (Arc::new(Counter::new()), Arc::new(AtomicU64::new(0)));
        let mut p = BgCameras::new(Box::new(GatedCams { go: go.clone(), calls: calls.clone() }));
        let mut worst = Duration::ZERO;
        for _ in 0..50 {
            let t = Instant::now();
            assert!(matches!(p.frame("usb:video0", 0, ImageFormat::Rgba), Ok(None)));
            let _ = p.events();
            worst = worst.max(t.elapsed());
        }
        assert!(worst < Duration::from_millis(20), "a tick waited {worst:?}");
        go.bump();
        let mut seqs: Vec<u64> = Vec::new();
        wait_until(BUDGET, || {
            let after = seqs.last().copied().unwrap_or(0);
            if let Ok(Some(i)) = p.frame("usb:video0", after, ImageFormat::Rgba) {
                seqs.push(i.seq);
            }
            !seqs.is_empty()
        });
        go.bump();
        wait_until(BUDGET, || {
            let after = seqs.last().copied().unwrap_or(0);
            if let Ok(Some(i)) = p.frame("usb:video0", after, ImageFormat::Rgba) {
                seqs.push(i.seq);
            }
            seqs.len() >= 2
        });
        assert!(seqs.windows(2).all(|w| w[0] < w[1]), "{seqs:?}");
        for _ in 0..8 {
            go.bump();
        }
    }
}
