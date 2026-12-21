//! Work that never makes the UI thread wait (owner, 2026-12-20: pressing Create story in TALES held the mouse until the model answered).
//!
//! A press must not call a port that can take long (a model, a file, the network, a build) on the thread that draws and reads the mouse. An app
//! starts a [`Job`] instead: the closure runs on a worker of a bounded [`Pool`] (never one thread per press), the app asks [`Job::poll`] in its
//! heartbeat, which only takes what lies in a mailbox and returns at once, and draws [`progress_row`] while the job runs: a bar, a status line
//! with the seconds (`Writing the story... 12 s`) and a Cancel button.
//!
//! ```text
//! press:      self.job.start("Writing the story", move |ctl| { ctl.progress(None, "Asking the model"); slow_call() });
//! event(Tick): match self.job.poll() { JobState::Done(_) | JobState::Failed(_) => { let r = self.job.take(); ... } _ => {} }
//! view:       if let Some(v) = self.job.view() { progress_row(c, th, m, r, &v, Some(A_CANCEL)); }
//! Cancel:     self.job.cancel();          // the state is Cancelled at once; the closure sees `ctl.cancelled()`; a late result is dropped
//! ```
//!
//! A port that is not built for two threads is LENT to the job and comes home with the result ([`Lender`]): while it is away the app has no
//! port to call, so nothing can wait on it. The clock is given ([`Clock`]), so a test moves the time itself. On wasm32 there are no threads:
//! the closure runs when the job is started and the first poll has the result (a tile's door to the core is its own matter).
//!
//! The mailbox is a trait ([`Mailbox`], newest wins) so the frame-request mailbox of the background readers (`bgport.rs`) can stand in for
//! [`Latest`]. How to remove: delete `jobs.rs`, `jobs_tests.rs` and the two lines in `lib.rs`.
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};

fn lk<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

// ------------------------------------------------------------------------------------------------------------------------------- clock

/// The time a job reads, in milliseconds from any fixed start.
pub trait Clock: Send + Sync {
    fn now_ms(&self) -> u64;
}

/// The machine's steady clock (on wasm32, where it cannot be read, always 0: a job there is over when it is started).
#[derive(Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    #[cfg(not(target_arch = "wasm32"))]
    fn now_ms(&self) -> u64 {
        static START: OnceLock<std::time::Instant> = OnceLock::new();
        START.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64
    }
    #[cfg(target_arch = "wasm32")]
    fn now_ms(&self) -> u64 {
        0
    }
}

/// A clock a test (or a host that only knows the heartbeat's time) sets by hand.
#[derive(Default)]
pub struct ManualClock(AtomicU64);

impl ManualClock {
    pub fn new(ms: u64) -> Arc<ManualClock> {
        Arc::new(ManualClock(AtomicU64::new(ms)))
    }
    pub fn set(&self, ms: u64) {
        self.0.store(ms, Ordering::SeqCst);
    }
    pub fn advance(&self, ms: u64) {
        self.0.fetch_add(ms, Ordering::SeqCst);
    }
}

impl Clock for ManualClock {
    fn now_ms(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }
}

// ----------------------------------------------------------------------------------------------------------------------------- mailbox

/// Where a worker leaves what the UI thread takes: nothing is queued, a newer thing replaces an older one, and taking never waits for work.
pub trait Mailbox<T>: Send + Sync {
    fn put(&self, v: T);
    fn take(&self) -> Option<T>;
}

/// The plain mailbox: one slot.
pub struct Latest<T>(Mutex<Option<T>>);

impl<T> Default for Latest<T> {
    fn default() -> Latest<T> {
        Latest(Mutex::new(None))
    }
}

impl<T: Send> Mailbox<T> for Latest<T> {
    fn put(&self, v: T) {
        *lk(&self.0) = Some(v);
    }
    fn take(&self) -> Option<T> {
        lk(&self.0).take()
    }
}

// -------------------------------------------------------------------------------------------------------------------------------- pool

type Task = Box<dyn FnOnce() + Send + 'static>;

// on wasm32 there are no workers: the line, the wake and the counts are unused there
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
struct PoolShared {
    queue: Mutex<VecDeque<Task>>,
    wake: Condvar,
    idle: AtomicUsize,
    threads: AtomicUsize,
    max: usize,
}

/// A fixed number of worker threads at most; work beyond that waits in line. A thread is started only when work arrives and none is free.
pub struct Pool {
    sh: Arc<PoolShared>,
}

/// The workers of the pool every job uses unless it is given another.
pub const SHARED_WORKERS: usize = 4;

#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
static WORKER_START: OnceLock<fn()> = OnceLock::new();

/// What every worker thread of every pool runs once when it starts (the shell marks the thread as a background one, so its calls to the core
/// never hold the connection the UI thread needs). Set once; a second call is ignored.
pub fn set_worker_start(f: fn()) {
    let _ = WORKER_START.set(f);
}

impl Pool {
    pub fn new(max: usize) -> Arc<Pool> {
        Arc::new(Pool { sh: Arc::new(PoolShared { queue: Mutex::default(), wake: Condvar::new(), idle: AtomicUsize::new(0), threads: AtomicUsize::new(0), max: max.max(1) }) })
    }

    /// The pool of the process.
    pub fn shared() -> Arc<Pool> {
        static P: OnceLock<Arc<Pool>> = OnceLock::new();
        P.get_or_init(|| Pool::new(SHARED_WORKERS)).clone()
    }

    /// How many worker threads exist now (never more than the pool's size).
    pub fn threads(&self) -> usize {
        self.sh.threads.load(Ordering::SeqCst)
    }

    /// How much work waits for a free worker.
    pub fn waiting(&self) -> usize {
        lk(&self.sh.queue).len()
    }

    #[cfg(target_arch = "wasm32")]
    pub fn submit(&self, task: Task) {
        task();
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn submit(&self, task: Task) {
        let sh = &self.sh;
        let mut q = lk(&sh.queue);
        q.push_back(task);
        let need = q.len() > sh.idle.load(Ordering::SeqCst) && sh.threads.load(Ordering::SeqCst) < sh.max;
        if need {
            sh.threads.fetch_add(1, Ordering::SeqCst);
            let s2 = sh.clone();
            if std::thread::Builder::new().name("ui-job".into()).spawn(move || Pool::work(s2)).is_err() {
                // no thread to be had: the work stays in line for the workers there are; with none at all it is done here, late but done
                if sh.threads.fetch_sub(1, Ordering::SeqCst) == 1 {
                    if let Some(t) = q.pop_back() {
                        drop(q);
                        t();
                        return;
                    }
                }
            }
        }
        drop(q);
        sh.wake.notify_one();
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn work(sh: Arc<PoolShared>) {
        if let Some(f) = WORKER_START.get() {
            f();
        }
        loop {
            let task = {
                let mut q = lk(&sh.queue);
                loop {
                    if let Some(t) = q.pop_front() {
                        break Some(t);
                    }
                    sh.idle.fetch_add(1, Ordering::SeqCst);
                    let (g, timed_out) = sh.wake.wait_timeout(q, std::time::Duration::from_secs(30)).unwrap_or_else(std::sync::PoisonError::into_inner);
                    q = g;
                    sh.idle.fetch_sub(1, Ordering::SeqCst);
                    if timed_out.timed_out() && q.is_empty() {
                        // nothing to do for a while: the thread ends, the next work starts one again
                        sh.threads.fetch_sub(1, Ordering::SeqCst);
                        break None;
                    }
                }
            };
            match task {
                Some(t) => {
                    // a closure that panics must not take the worker with it (its job says so itself)
                    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(t));
                }
                None => return,
            }
        }
    }
}

// --------------------------------------------------------------------------------------------------------------------------------- job

/// What a job is doing.
#[derive(Clone, Debug, PartialEq)]
pub enum JobState<T> {
    Idle,
    Running {
        started_ms: u64,
        /// 0..1 when the work knows how far it is; `None` draws a bar that moves on its own.
        progress: Option<f32>,
        message: String,
    },
    Done(T),
    Failed(String),
    Cancelled,
}

/// What the closure of a job is given: it says how far it is and asks whether it was cancelled.
#[derive(Clone)]
pub struct JobCtl {
    cancel: Arc<AtomicBool>,
    note: Arc<Latest<(Option<f32>, String)>>,
}

impl JobCtl {
    /// The person pressed Cancel (or the job's owner is gone): stop at the next good place.
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }
    /// Say how far the work is (`None`: unknown) and what it is doing now. Only the newest is kept.
    pub fn progress(&self, fraction: Option<f32>, message: &str) {
        self.note.put((fraction.map(|f| f.clamp(0.0, 1.0)), message.to_string()));
    }
    /// A control that is never cancelled and whose notes nobody reads (for calling the same closure inline).
    pub fn detached() -> JobCtl {
        JobCtl { cancel: Arc::new(AtomicBool::new(false)), note: Arc::new(Latest::default()) }
    }
}

/// What the progress row draws: a running job at one moment.
#[derive(Clone, Debug, PartialEq)]
pub struct JobView {
    pub message: String,
    pub progress: Option<f32>,
    pub elapsed_ms: u64,
}

impl JobView {
    /// `Writing the story... 12 s`
    pub fn line(&self) -> String {
        format!("{}... {} s", self.message.trim_end_matches(['.', ' ']), self.elapsed_ms / 1000)
    }
    /// What a screen reader says: no dots, the unit in words.
    pub fn name(&self) -> String {
        let s = self.elapsed_ms / 1000;
        let pct = self.progress.map(|p| format!(", {} percent", (p * 100.0).round() as u32)).unwrap_or_default();
        format!("In progress: {}, {} second{}{}", self.message.trim_end_matches(['.', ' ']), s, if s == 1 { "" } else { "s" }, pct)
    }
}

/// One piece of background work and its state, owned by the app (the UI thread). See the module text.
pub struct Job<T: Send + 'static> {
    state: JobState<T>,
    cancel: Arc<AtomicBool>,
    out: Arc<dyn Mailbox<Result<T, String>>>,
    note: Arc<Latest<(Option<f32>, String)>>,
    clock: Arc<dyn Clock>,
    pool: Arc<Pool>,
}

impl<T: Send + 'static> Default for Job<T> {
    fn default() -> Job<T> {
        Job::new()
    }
}

/// What a job says when its closure panicked.
pub const STOPPED_UNEXPECTEDLY: &str = "The work stopped unexpectedly. Try again.";

impl<T: Send + 'static> Job<T> {
    /// A job on the shared pool and the machine's clock.
    pub fn new() -> Job<T> {
        Job::with(Arc::new(SystemClock), Pool::shared())
    }

    pub fn with(clock: Arc<dyn Clock>, pool: Arc<Pool>) -> Job<T> {
        Job { state: JobState::Idle, cancel: Arc::new(AtomicBool::new(false)), out: Arc::new(Latest::default()), note: Arc::new(Latest::default()), clock, pool }
    }

    /// Start the work. A job that is still running is cancelled first and its result will never be seen. Returns at once.
    pub fn start<F>(&mut self, message: &str, f: F)
    where
        F: FnOnce(&JobCtl) -> Result<T, String> + Send + 'static,
    {
        self.start_into(message, Arc::new(Latest::default()), f);
    }

    /// [`Job::start`] with the mailbox the result is left in (the swap point for another mailbox).
    pub fn start_into<F>(&mut self, message: &str, out: Arc<dyn Mailbox<Result<T, String>>>, f: F)
    where
        F: FnOnce(&JobCtl) -> Result<T, String> + Send + 'static,
    {
        self.cancel.store(true, Ordering::SeqCst);
        self.cancel = Arc::new(AtomicBool::new(false));
        self.out = out;
        self.note = Arc::new(Latest::default());
        self.state = JobState::Running { started_ms: self.clock.now_ms(), progress: None, message: message.to_string() };
        let ctl = JobCtl { cancel: self.cancel.clone(), note: self.note.clone() };
        let out = self.out.clone();
        self.pool.submit(Box::new(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&ctl))).unwrap_or_else(|_| Err(STOPPED_UNEXPECTEDLY.to_string()));
            out.put(r);
        }));
    }

    /// Take what the worker left, without waiting: call it in the heartbeat. The state after it.
    pub fn poll(&mut self) -> &JobState<T> {
        if let JobState::Running { progress, message, .. } = &mut self.state {
            if let Some((p, m)) = self.note.take() {
                *progress = p;
                if !m.is_empty() {
                    *message = m;
                }
            }
            if let Some(r) = self.out.take() {
                self.state = match r {
                    Ok(v) => JobState::Done(v),
                    Err(e) => JobState::Failed(e),
                };
            }
        }
        &self.state
    }

    /// [`Job::poll`], answering only: is it still running?
    pub fn poll_is_running(&mut self) -> bool {
        matches!(self.poll(), JobState::Running { .. })
    }

    pub fn state(&self) -> &JobState<T> {
        &self.state
    }

    pub fn is_running(&self) -> bool {
        matches!(self.state, JobState::Running { .. })
    }

    /// The person cancels: the state is `Cancelled` now, the closure is told, and whatever it still returns is dropped.
    pub fn cancel(&mut self) {
        if self.is_running() {
            self.cancel.store(true, Ordering::SeqCst);
            self.out = Arc::new(Latest::default());
            self.state = JobState::Cancelled;
        }
    }

    /// The result of a job that is over (`Done` or `Failed`), once; the job is `Idle` after it. `None` while it runs, is idle or was cancelled.
    pub fn take(&mut self) -> Option<Result<T, String>> {
        match std::mem::replace(&mut self.state, JobState::Idle) {
            JobState::Done(v) => Some(Ok(v)),
            JobState::Failed(e) => Some(Err(e)),
            JobState::Cancelled => None,
            other => {
                self.state = other;
                None
            }
        }
    }

    /// How long the job has run (0 when it is not running).
    pub fn elapsed_ms(&self) -> u64 {
        match &self.state {
            JobState::Running { started_ms, .. } => self.clock.now_ms().saturating_sub(*started_ms),
            _ => 0,
        }
    }

    /// What to draw while the job runs (`None` otherwise).
    pub fn view(&self) -> Option<JobView> {
        match &self.state {
            JobState::Running { progress, message, .. } => Some(JobView { message: message.clone(), progress: *progress, elapsed_ms: self.elapsed_ms() }),
            _ => None,
        }
    }
}

impl<T: Send + 'static> Drop for Job<T> {
    fn drop(&mut self) {
        // the owner is gone (the app was closed): the closure is told; its result falls with the mailbox
        self.cancel.store(true, Ordering::SeqCst);
    }
}

// ------------------------------------------------------------------------------------------------------------------------------ lender

/// A port that is lent to a job and comes home with the result. While it is away [`Lender::home`] gives nothing, so the UI thread cannot wait
/// on it; a cancelled job's port still comes home (its result does not). `P` is the port's type with `Send`, for example `dyn TalesPort + Send`.
pub struct Lender<P: ?Sized + Send + 'static, R: Send + 'static> {
    port: Option<Box<P>>,
    back: Arc<Latest<Box<P>>>,
    pub job: Job<R>,
}

impl<P: ?Sized + Send + 'static, R: Send + 'static> Lender<P, R> {
    pub fn new(port: Box<P>) -> Lender<P, R> {
        Lender::with(port, Job::new())
    }

    pub fn with(port: Box<P>, job: Job<R>) -> Lender<P, R> {
        Lender { port: Some(port), back: Arc::new(Latest::default()), job }
    }

    /// The port, when it is not lent.
    pub fn home(&mut self) -> Option<&mut P> {
        self.port.as_deref_mut()
    }

    /// The port for a read, when it is not lent.
    pub fn home_ref(&self) -> Option<&P> {
        self.port.as_deref()
    }

    pub fn is_away(&self) -> bool {
        self.port.is_none()
    }

    /// Lend the port to `f` on a worker. `false` (and nothing started) when the port is still away.
    pub fn lend<F>(&mut self, message: &str, f: F) -> bool
    where
        F: FnOnce(&mut P, &JobCtl) -> Result<R, String> + Send + 'static,
    {
        let Some(mut port) = self.port.take() else { return false };
        let back = self.back.clone();
        self.job.start(message, move |ctl| {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&mut port, ctl))).unwrap_or_else(|_| Err(STOPPED_UNEXPECTEDLY.to_string()));
            back.put(port);
            r
        });
        true
    }

    /// Call it in the heartbeat: the port is taken home when it is back, and the job's state is brought up to date. Never waits.
    pub fn poll(&mut self) -> &JobState<R> {
        if self.port.is_none() {
            self.port = self.back.take();
        }
        // the result is shown only with the port home, so the app can use the port in what it does next
        if self.port.is_some() {
            self.job.poll();
        } else if let JobState::Running { .. } = self.job.state() {
            // progress notes are read while the port is away
            if let Some((p, m)) = self.job.note.take() {
                if let JobState::Running { progress, message, .. } = &mut self.job.state {
                    *progress = p;
                    if !m.is_empty() {
                        *message = m;
                    }
                }
            }
        }
        self.job.state()
    }
}

// ------------------------------------------------------------------------------------------------------------------------------ widget

#[cfg(feature = "uikit")]
mod row {
    use super::JobView;
    use crate::canvas::{fit, Canvas, Hit, Role, TextStyle};
    use crate::geom::Rect;
    use crate::size::{Metrics, TypeRole};
    use crate::tokens::{Radius, Space};
    use crate::widgets::{button, button_width};
    use iyakki_uikit::theme::Theme;

    /// The height [`progress_row`] takes at this text size (with or without a Cancel button).
    pub fn progress_row_height(m: &Metrics, cancel: bool) -> f32 {
        let text = m.leading(m.size(TypeRole::Body));
        let bar = m.gap(Space::Xs).max(4.0);
        let h = text + m.gap(Space::Xs) + bar;
        if cancel { h.max(m.min_target()) } else { h }
    }

    /// The row of a running job: the status line with the seconds, a bar under it (filled as far as the work says, or a piece that slides when
    /// it does not know) and a Cancel button at the end when `cancel` names its action. One region carries the words for a screen reader.
    /// Returns the rectangle used.
    pub fn progress_row(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, v: &JobView, cancel: Option<u32>) -> Rect {
        let h = progress_row_height(m, cancel.is_some());
        let size = m.size(TypeRole::Body);
        let gap = m.gap(Space::Sm);
        let mut text_w = r.w;
        if let Some(a) = cancel {
            let bw = button_width(c, m, "Cancel").min(r.w / 2.0);
            let bh = m.min_target().min(h);
            button(c, th, m, Rect::new(r.x + r.w - bw, r.y + (h - bh) / 2.0, bw, bh), "Cancel", a, false);
            text_w = (r.w - bw - gap).max(0.0);
        }
        let line = v.line();
        let area = Rect::new(r.x, r.y, text_w, h);
        let shown = fit(c, size, &line, TextStyle::Regular, text_w);
        c.text(r.x, r.y, size, th.text, &shown, TextStyle::Regular);
        let bar_h = m.gap(Space::Xs).max(4.0);
        let track = Rect::new(r.x, r.y + h - bar_h, text_w, bar_h);
        let rad = m.tokens.radius_for(Radius::Sm, bar_h);
        c.rrect(track, rad, th.well);
        let fill = match v.progress {
            Some(p) => Rect::new(track.x, track.y, track.w * p.clamp(0.0, 1.0), bar_h),
            None => {
                // a third of the track that crosses it every 1.6 s, placed by the job's own time (no clock is read here)
                let t = (v.elapsed_ms % 1600) as f32 / 1600.0;
                let w = track.w / 3.0;
                Rect::new(track.x + (track.w - w) * t, track.y, w, bar_h)
            }
        };
        if fill.w > 0.0 {
            c.rrect(fill, rad, th.accent);
        }
        c.hit(area, Hit { action: 0, name: v.name(), role: Role::Text, ..Hit::default() });
        Rect::new(r.x, r.y, r.w, h)
    }
}

#[cfg(feature = "uikit")]
pub use row::{progress_row, progress_row_height};
