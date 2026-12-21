//! Create story never makes the UI thread wait (owner, 2026-12-20: the mouse was held until the model answered).
//!
//! The app was given its port as a plain box and asked it on the thread that draws: the rights, "is a model set up" and "start writing" ran inside
//! the press. A port that can go to another thread (`TalesApp::background`) is now LENT to a job for those three calls
//! (`iyakki_ui_sdk::jobs::Lender`): the press returns at once, the story page shows `Asking the model for the story... 3 s` with Cancel, and the
//! heartbeat takes the answer when the port is home. While the port is away [`PortSlot`] answers every call itself, at once, with "busy"
//! ([`Away`]), so nothing in the app can wait on it; the app takes only Cancel, Back, Esc and scrolling meanwhile. A port that cannot change
//! threads (the wasm tile's door, the in-memory port of the tests) is used as before (`TalesApp::new`).
//! HOW TO REMOVE: delete this file and `bg_tests.rs`, make `TalesApp::port` a `Box<dyn TalesPort>` again and drop the `is_away` branches.
use iyakki_ui_sdk::jobs::{Job, JobState, Lender};
use iyakki_ui_sdk::tales::{Consent, ReadState, Story, StoryEntry, StoryOptions, TalesPort, Writing};

/// What the person reads when something is asked of the port while it is away.
pub const STARTING: &str = "Tales is still asking the model for the story. Try again in a moment.";
/// The status line while the three calls run.
pub const ASKING: &str = "Asking the model for the story";
pub(crate) const NOT_ENABLED: &str = "Tales is not enabled for your account.";

/// How the start ended.
#[derive(Debug, PartialEq)]
pub enum Started {
    /// The model writes: the page follows it.
    Writing,
    /// The account may not, or the options were refused: the sentence.
    Refused(String),
    /// No writing model is set up: the sentence (also kept as the banner).
    NotReady(String),
    /// Cancelled before the model was asked.
    Stopped,
}

type Lent = Lender<dyn TalesPort + Send, Started>;

/// The answers of a port that is away: each at once, none of them a wait.
#[derive(Default)]
pub(crate) struct Away;

impl TalesPort for Away {
    fn allowed(&mut self) -> bool {
        true
    }
    fn library(&mut self) -> Vec<StoryEntry> {
        Vec::new()
    }
    fn open(&mut self, _id: &str) -> Result<(StoryEntry, Story), String> {
        Err(STARTING.into())
    }
    fn set_favourite(&mut self, _id: &str, _on: bool) -> Result<(), String> {
        Err(STARTING.into())
    }
    fn delete(&mut self, _id: &str) -> Result<(), String> {
        Err(STARTING.into())
    }
    fn save(&mut self, _story: &Story, _opts: &StoryOptions) -> Result<StoryEntry, String> {
        Err(STARTING.into())
    }
    fn pdf(&mut self, _id: &str) -> Result<String, String> {
        Err(STARTING.into())
    }
    fn write_ready(&mut self) -> Result<(), String> {
        Ok(())
    }
    fn write_start(&mut self, _opts: &StoryOptions) -> Result<(), String> {
        Err(STARTING.into())
    }
    fn write_state(&mut self) -> Writing {
        Writing::Idle
    }
    fn write_stop(&mut self) {}
    fn sound_output(&mut self) -> Result<(), String> {
        Err(STARTING.into())
    }
    fn consent(&mut self) -> Option<Consent> {
        None
    }
    fn allow_server(&mut self, _server: &str) -> Result<(), String> {
        Err(STARTING.into())
    }
    fn read_start(&mut self, _text: &str, _from: usize) -> Result<usize, String> {
        Err(STARTING.into())
    }
    fn read_state(&mut self) -> ReadState {
        ReadState::idle()
    }
    fn read_pause(&mut self) {}
    fn read_resume(&mut self) {}
    fn read_stop(&mut self) {}
}

/// The app's port: its own box, or one that can be lent to a job. It reads as the port (`self.port.library()`); while a lent port is away the
/// calls go to [`Away`].
pub(crate) struct PortSlot {
    fg: Option<Box<dyn TalesPort>>,
    bg: Option<Lent>,
    away: Away,
}

impl PortSlot {
    pub(crate) fn plain(port: Box<dyn TalesPort>) -> PortSlot {
        PortSlot { fg: Some(port), bg: None, away: Away }
    }
    pub(crate) fn lendable(port: Box<dyn TalesPort + Send>, job: Job<Started>) -> PortSlot {
        PortSlot { fg: None, bg: Some(Lender::with(port, job)), away: Away }
    }
    /// The port is with a job now.
    pub(crate) fn is_away(&self) -> bool {
        self.bg.as_ref().is_some_and(|l| l.is_away())
    }
    pub(crate) fn lender(&mut self) -> Option<&mut Lent> {
        self.bg.as_mut()
    }
    pub(crate) fn lender_ref(&self) -> Option<&Lent> {
        self.bg.as_ref()
    }
}

impl std::ops::Deref for PortSlot {
    type Target = dyn TalesPort;
    fn deref(&self) -> &(dyn TalesPort + 'static) {
        if let Some(p) = &self.fg {
            return &**p;
        }
        match self.bg.as_ref().and_then(|l| l.home_ref()) {
            Some(p) => p,
            None => &self.away,
        }
    }
}

impl std::ops::DerefMut for PortSlot {
    fn deref_mut(&mut self) -> &mut (dyn TalesPort + 'static) {
        if let Some(p) = &mut self.fg {
            return &mut **p;
        }
        match self.bg.as_mut().and_then(|l| l.home()) {
            Some(p) => p,
            None => &mut self.away,
        }
    }
}

/// The three calls of a start, in the order the press made them. Runs on a worker with the lent port.
pub(crate) fn start_on(p: &mut (dyn TalesPort + Send), opts: &StoryOptions, cancelled: &dyn Fn() -> bool) -> Started {
    p.read_stop();
    if !p.allowed() {
        return Started::Refused(NOT_ENABLED.into());
    }
    if let Err(e) = p.write_ready() {
        return Started::NotReady(e);
    }
    if cancelled() {
        return Started::Stopped;
    }
    match p.write_start(opts) {
        Ok(()) => Started::Writing,
        Err(e) => Started::Refused(e),
    }
}

/// Whether the job of a lender is over with the port home: what the heartbeat acts on.
pub(crate) fn settled(l: &mut Lent) -> Option<Option<Result<Started, String>>> {
    l.poll();
    if l.is_away() {
        return None;
    }
    match l.job.state() {
        JobState::Cancelled => {
            l.job.take();
            Some(None)
        }
        JobState::Done(_) | JobState::Failed(_) => Some(l.job.take()),
        _ => None,
    }
}
