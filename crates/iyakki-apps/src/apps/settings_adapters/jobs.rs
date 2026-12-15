//! One blocking engine call per job, started with one call and read with a polled one (the second batch of Settings adapters). The engines the old
//! pages call (a backup, an installation, an update, a test of a tunnel) block until they are done; the old page ran each on a thread of its own.
//! The adapter does the same in one place: [`Worker::start`] runs the call on one named thread, [`Worker::busy`] says what is running, and
//! [`Worker::take`] hands the result over once. A panic in the call ends as a sentence, never as a job that stays running for ever.

use std::sync::{Arc, Mutex};

enum Slot<T> {
    Idle,
    Running(String),
    Done(Result<T, String>),
}

/// The state of one job slot, shared with the thread that runs the job.
pub(crate) struct Worker<T: Send + 'static> {
    slot: Arc<Mutex<Slot<T>>>,
}

impl<T: Send + 'static> Default for Worker<T> {
    fn default() -> Self {
        Worker { slot: Arc::new(Mutex::new(Slot::Idle)) }
    }
}

fn lock<T>(m: &Mutex<Slot<T>>) -> std::sync::MutexGuard<'_, Slot<T>> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl<T: Send + 'static> Worker<T> {
    /// What is running now, in words (None: nothing).
    pub(crate) fn busy(&self) -> Option<String> {
        match &*lock(&self.slot) {
            Slot::Running(w) => Some(w.clone()),
            _ => None,
        }
    }

    /// Run `job` on its own thread; refused while another one runs.
    pub(crate) fn start(&self, words: &str, job: impl FnOnce() -> T + Send + 'static) -> Result<(), String> {
        {
            let mut s = lock(&self.slot);
            if let Slot::Running(w) = &*s {
                return Err(format!("Wait until \u{201C}{w}\u{201D} has finished."));
            }
            *s = Slot::Running(words.to_string());
        }
        let slot = self.slot.clone();
        let started = crate::tab::spawn_named("iyakki-settings-job", None, move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job)).map_err(|_| "The work stopped unexpectedly. Nothing more was done.".to_string());
            *lock(&slot) = Slot::Done(r);
        });
        if started.is_err() {
            *lock(&self.slot) = Slot::Idle;
            return Err("The work could not be started.".into());
        }
        Ok(())
    }

    /// The result of the job that ended, once.
    pub(crate) fn take(&self) -> Option<Result<T, String>> {
        let mut s = lock(&self.slot);
        match std::mem::replace(&mut *s, Slot::Idle) {
            Slot::Done(r) => Some(r),
            other => {
                *s = other;
                None
            }
        }
    }
}
