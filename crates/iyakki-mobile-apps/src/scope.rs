//! What a phone may ask of a computer in the Mobile view. The computer keeps one set per device and checks it for every call
//! ([`crate::serve`]); the phone is told its set only so it can say no at once instead of after a round trip.

/// One permission of a device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// Read the person's work: runs, workspaces, an agent's conversation.
    WorkRead,
    /// Write a message to an agent, and keep the inbox's own pins and snoozes.
    WorkAnswer,
    /// Pause, resume or stop a run.
    WorkControl,
    /// Answer an approval card (allow or deny what an agent asks to do on the computer).
    WorkApprove,
}

impl Scope {
    pub const ALL: [Scope; 4] = [Scope::WorkRead, Scope::WorkAnswer, Scope::WorkControl, Scope::WorkApprove];

    /// The word kept in the device list and sent on the wire.
    pub fn word(self) -> &'static str {
        match self {
            Scope::WorkRead => "work.read",
            Scope::WorkAnswer => "work.answer",
            Scope::WorkControl => "work.control",
            Scope::WorkApprove => "work.approve",
        }
    }

    /// What the person is told the phone lacks.
    pub fn lacking(self) -> &'static str {
        match self {
            Scope::WorkRead => "This phone may not read your work on this computer.",
            Scope::WorkAnswer => "This phone may not write to agents on this computer.",
            Scope::WorkControl => "This phone may not pause or stop work on this computer.",
            Scope::WorkApprove => "This phone may not answer approval cards. Answer on the computer, or allow it there for this phone.",
        }
    }

    fn bit(self) -> u8 {
        1 << (self as u8)
    }
}

/// The scopes of one device.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct ScopeSet(u8);

impl ScopeSet {
    /// Nothing: a device nobody gave the Mobile view.
    pub fn none() -> ScopeSet {
        ScopeSet(0)
    }

    /// What a phone gets when the person switches the Mobile view on for it and chooses nothing else: it reads the work and writes to
    /// agents. Pausing, stopping and approval cards stay on the computer until the person allows them for this device.
    pub fn phone_default() -> ScopeSet {
        ScopeSet::none().with(Scope::WorkRead).with(Scope::WorkAnswer)
    }

    pub fn with(self, s: Scope) -> ScopeSet {
        ScopeSet(self.0 | s.bit())
    }

    pub fn has(self, s: Scope) -> bool {
        self.0 & s.bit() != 0
    }

    /// `work.read work.answer`.
    pub fn text(self) -> String {
        Scope::ALL.iter().filter(|s| self.has(**s)).map(|s| s.word()).collect::<Vec<_>>().join(" ")
    }

    /// Read the words back; a word this version does not know gives nothing (never more than was written).
    pub fn parse(text: &str) -> ScopeSet {
        text.split_whitespace().filter_map(|w| Scope::ALL.iter().copied().find(|s| s.word() == w)).fold(ScopeSet::none(), ScopeSet::with)
    }
}

/// The calls of the agent inbox port, by name, with the scope each needs. A name that is not here does not exist for a phone (keeping a
/// saved start and starting a run from one are not here: a phone reads the saved starts and no more).
pub const AGENTS_CALLS: [(&str, Scope); 13] = [
    ("agents.agents", Scope::WorkRead),
    ("agents.workspaces", Scope::WorkRead),
    ("agents.talk", Scope::WorkRead),
    ("agents.prefs", Scope::WorkRead),
    // the AI IDE's subtask level (F-IDE-150), the search of conversations (F-IDE-139) and the saved starts (F-IDE-141), read only
    ("agents.subtasks", Scope::WorkRead),
    ("agents.search_talk", Scope::WorkRead),
    ("agents.templates", Scope::WorkRead),
    ("agents.set_prefs", Scope::WorkAnswer),
    ("agents.tell", Scope::WorkAnswer),
    ("agents.tell_subtask", Scope::WorkAnswer),
    ("agents.pause", Scope::WorkControl),
    ("agents.resume", Scope::WorkControl),
    ("agents.answer", Scope::WorkApprove),
];
/// Stopping a run cannot be undone: it needs the control scope like pause, and is listed apart so the list above stays the reversible ones.
pub const AGENTS_CANCEL: (&str, Scope) = ("agents.cancel", Scope::WorkControl);

/// The one call that needs no scope of its own: the device asks which scopes the computer holds for it (the answer is the scope words). It
/// is answered only for a device that holds at least one (the session refuses every call of a device the Mobile view is off for).
pub const SCOPES_CALL: &str = "mobile.scopes";

/// The summary of what waits for the person (F-MOB-120): titles and a digest, read scope. The phone's notices and its live feed ask it.
pub const WAITING_CALL: &str = "mobile.waiting";

/// The counts of the person's background work for the phone's home screen (F-MOB-14), read scope: running, queued, waiting, blocked, failed, the cost.
pub const WORK_DIGEST_CALL: &str = "mobile.work_digest";

/// The computer's fleet role for the phone's labels (F-MOB-194), read scope: `master`, `slave` or `none`.
pub const FLEET_ROLE_CALL: &str = "mobile.fleet_role";

/// The scope the call `name` needs, or `None` for a call that does not exist.
pub fn needed(name: &str) -> Option<Scope> {
    if name == WAITING_CALL || name == WORK_DIGEST_CALL || name == FLEET_ROLE_CALL {
        return Some(Scope::WorkRead);
    }
    if let Some((_, s)) = crate::browse::BROWSE_CALLS.iter().chain(crate::features::FEATURE_CALLS.iter()).find(|(n, _)| *n == name) {
        return Some(*s);
    }
    AGENTS_CALLS.iter().chain(std::iter::once(&AGENTS_CANCEL)).find(|(n, _)| *n == name).map(|(_, s)| *s)
}
