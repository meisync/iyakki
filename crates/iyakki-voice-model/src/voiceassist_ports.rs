//! Moved from `iyakki_shared::voiceassist_ports` into the voice leaf crate (alpha.11 AP1); the old path re-exports it.



/// What the screen asks of the worker.
#[derive(serde::Serialize, serde::Deserialize)]
pub enum Cmd {
    Tap,
    Stop,
    /// A tap or a key on the approval card.
    Approve(String, bool),
    /// A tap or a key on "did you say ...".
    Confirm(bool),
    /// The waker's text for a piece of work that ended: asked of the agent and answered aloud when the assistant is free.
    Wake(String),
    /// A message the person typed (My IYAKKI, KI-48321): asked of the agent like a heard request, answered aloud, no microphone.
    Typed(String),
    Quit,
}

/// The settings the worker follows (read about four times a second, so a change from the chat tool or Settings acts at once).
#[derive(Clone, Copy, Debug)]
pub struct Live {
    pub muted: bool,
    pub follow_ms: u64,
    pub pause_ms: u64,
    pub spoken_approvals: bool,
    pub confirm_voice: crate::voice::ConfirmVoice,
    /// Seconds of idle after which a session ends by itself (0 = never).
    pub idle_s: u64,
}
