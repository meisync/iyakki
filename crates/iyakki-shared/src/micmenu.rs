//! The three choices of the top-bar microphone menu (Dictate, Read aloud, My IYAKKI): their names, shared by the shell, the apps and the agent.

/// What the menu offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MicAction {
    /// Speak into a text (the Dictate page of the Voice tile).
    Dictate,
    /// Read the selected or copied text aloud (the Read aloud page of the Voice tile).
    Read,
    /// Start the My IYAKKI listening session now.
    MyIyakki,
}

impl MicAction {
    /// The word the tool and the audit line use.
    pub fn name(self) -> &'static str {
        match self {
            MicAction::Dictate => "dictate",
            MicAction::Read => "read",
            MicAction::MyIyakki => "my_iyakki",
        }
    }
    /// The words of the menu entry.
    pub fn label(self) -> &'static str {
        match self {
            MicAction::Dictate => "Dictate",
            MicAction::Read => "Read aloud",
            MicAction::MyIyakki => "My IYAKKI",
        }
    }
    pub fn parse(s: &str) -> Option<MicAction> {
        [MicAction::Dictate, MicAction::Read, MicAction::MyIyakki].into_iter().find(|a| a.name() == s.trim())
    }
}
