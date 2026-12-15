//! The approval mode of a chat, live: one cell the chat (or a task) owns and every run it starts reads at each decision.
//!
//! The person can change the mode while a run is going (the chip and Ctrl+Q / Ctrl+Shift+A stay enabled). The cell is read:
//! * by the built-in loop before it asks for a tool approval, and again every tenth of a second while a card waits
//!   (a switch to Auto-approve safe approves a waiting card that Auto would have run; always-ask calls stay waiting);
//! * by the external-agent bridge for every permission prompt and every IYAKKI tool call, and while its card waits;
//! * by Autopilot at every step boundary (switched off: the current step finishes, then the loop stops with a summary).
//!
//! Session grants (`crate::grants`) are separate and unaffected.

use std::sync::atomic::{AtomicU32, AtomicU8, Ordering};
use std::sync::Arc;

/// The three modes the person sees on the chip.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Mode {
    /// Ask first: every call that is not safe asks.
    Ask,
    /// Auto-approve safe: only the always-ask list asks.
    Auto,
    /// Autopilot: Auto approvals, and the plan loop runs to the end.
    Autopilot,
    /// Hands-off (fully automatic): everything Auto runs, and the cards Auto still asks that the workspace has set aside are answered too
    /// (`toolpolicy::hands_off_answers`): teardown and delete in the workspace's own namespace, the secrets it preselected, file verbs inside
    /// the workspace. Every other always-ask call still asks. Only where the computer is a trusted dev computer; each answer is audited by name.
    HandsOff,
    /// D-IDE-STRATEGY-1, Accept edits: edits and file work inside the workspace run without a card, everything else asks as in Ask first.
    AcceptEdits,
    /// D-IDE-STRATEGY-1, Plan: read-only until the person accepts the plan; anything that changes something is refused with a sentence.
    Plan,
}

impl Mode {
    fn from_u8(v: u8) -> Mode {
        match v {
            1 => Mode::Auto,
            2 => Mode::Autopilot,
            3 => Mode::HandsOff,
            4 => Mode::AcceptEdits,
            5 => Mode::Plan,
            _ => Mode::Ask,
        }
    }
    fn as_u8(self) -> u8 {
        match self {
            Mode::Ask => 0,
            Mode::Auto => 1,
            Mode::Autopilot => 2,
            Mode::HandsOff => 3,
            Mode::AcceptEdits => 4,
            Mode::Plan => 5,
        }
    }
    /// What the person reads.
    pub fn label(self) -> &'static str {
        match self {
            Mode::Ask => "Ask first",
            Mode::Auto => "Auto-approve safe",
            Mode::Autopilot => "Autopilot",
            Mode::HandsOff => "Hands-off",
            Mode::AcceptEdits => "Accept edits",
            Mode::Plan => "Plan",
        }
    }
    /// The stable id kept in the audit log.
    pub fn name(self) -> &'static str {
        match self {
            Mode::Ask => "ask",
            Mode::Auto => "auto",
            Mode::Autopilot => "autopilot",
            Mode::HandsOff => "handsoff",
            Mode::AcceptEdits => "accept-edits",
            Mode::Plan => "plan",
        }
    }
    /// Calls that are not on the always-ask list run without a card.
    pub fn auto(self) -> bool {
        !matches!(self, Mode::Ask | Mode::AcceptEdits | Mode::Plan)
    }
}

/// The live cell. Cheap to read (one atomic load); shared as `Arc<LiveMode>` through `crate::agent::RunLimits::live`.
#[derive(Debug)]
pub struct LiveMode {
    mode: AtomicU8,
    changes: AtomicU32,
}

/// Cells compare by identity: two run limits are equal when they share one cell.
impl PartialEq for LiveMode {
    fn eq(&self, o: &LiveMode) -> bool {
        std::ptr::eq(self, o)
    }
}
impl Eq for LiveMode {}

impl LiveMode {
    pub fn new(m: Mode) -> Arc<LiveMode> {
        Arc::new(LiveMode { mode: AtomicU8::new(m.as_u8()), changes: AtomicU32::new(0) })
    }
    pub fn get(&self) -> Mode {
        Mode::from_u8(self.mode.load(Ordering::SeqCst))
    }
    /// Change the mode; true when it really changed (then [`LiveMode::changes`] counts it).
    pub fn set(&self, m: Mode) -> bool {
        let old = self.mode.swap(m.as_u8(), Ordering::SeqCst);
        if old != m.as_u8() {
            self.changes.fetch_add(1, Ordering::SeqCst);
            return true;
        }
        false
    }
    pub fn auto(&self) -> bool {
        self.get().auto()
    }
    pub fn autopilot(&self) -> bool {
        self.get() == Mode::Autopilot
    }
    pub fn hands_off(&self) -> bool {
        self.get() == Mode::HandsOff
    }
    /// How many times the mode changed since the cell was made.
    pub fn changes(&self) -> u32 {
        self.changes.load(Ordering::SeqCst)
    }
}

/// The timeline line of a waiting card that a switch to Auto-approve safe (or Autopilot) approved.
pub fn switched_note(tool: &str, m: Mode) -> String {
    format!("{tool}: approved by switching to {}", match m {
        Mode::Autopilot => "Autopilot",
        Mode::HandsOff => "Hands-off",
        Mode::AcceptEdits => "Accept edits",
        Mode::Plan => "Plan",
        _ => "Auto-approve safe",
    })
}

/// The `by` of a decision made by a mode switch (audited as `agent.tool <name>:approved:mode-switch`).
pub const BY_SWITCH: &str = "mode-switch";

/// What changes now and what changes next when the mode is switched during a run (the chip's hover text while a run is going;
/// docs/USER-GUIDE.md repeats it).
pub const DURING_RUN: &str = "Changes apply to this run now: Auto-approve safe approves a waiting card it would have run (always-ask items keep waiting); Ask first makes the next risky call ask (a running tool keeps running); Autopilot on lets this turn finish, then works through the plan; Autopilot off finishes the current step, then stops with a summary (jobs keep running).";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cell_reads_what_was_last_set_and_counts_real_changes() {
        let m = LiveMode::new(Mode::Ask);
        assert!(!m.auto() && !m.autopilot());
        assert!(m.set(Mode::Auto) && m.auto() && !m.autopilot());
        assert!(!m.set(Mode::Auto), "the same mode is not a change");
        assert!(m.set(Mode::Autopilot) && m.auto() && m.autopilot());
        assert_eq!(m.changes(), 2);
        assert_eq!([Mode::Ask.name(), Mode::Auto.name(), Mode::Autopilot.name(), Mode::HandsOff.name()], ["ask", "auto", "autopilot", "handsoff"]);
        assert_eq!(Mode::Auto.label(), "Auto-approve safe");
        assert!(switched_note("write_file", Mode::Auto).contains("approved by switching to Auto-approve safe"));
    }

    #[test]
    fn hands_off_is_its_own_mode_that_runs_everything_auto_runs_and_is_read_apart() {
        let m = LiveMode::new(Mode::Ask);
        assert!(!m.hands_off());
        assert!(m.set(Mode::HandsOff) && m.auto() && m.hands_off() && !m.autopilot());
        assert_eq!((Mode::HandsOff.label(), Mode::HandsOff.name()), ("Hands-off", "handsoff"));
        assert!(Mode::HandsOff.auto());
        assert!(switched_note("write_file", Mode::HandsOff).contains("Hands-off"));
        assert!(m.set(Mode::Auto) && !m.hands_off(), "going back to Auto leaves it");
    }
}
