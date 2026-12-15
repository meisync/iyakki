//! The state of an agent on its tile: ONE of seven words, worked out from what the port says (the row, the install job, the sign-in job and where the login
//! is kept), and the ONE primary button that state allows. Nothing here draws or touches a port; the page and the tests read it.
//!
//! The rule that fixes the old page (KI-8760): a row that says "installed" and "ready" while its sign-in is unknown (or still being looked up) is not a
//! third state. An agent whose sign-in cannot be read is *Sign in needed* when no login is kept for it, and *Ready* when one is (or an API key from the vault
//! is used); a lookup in progress is *Checking*, and a job that has just ended stays *Checking* until the row shows its result, so the tile moves to its next
//! state by itself and never sits between two.

use crate::ports::{AgentRow, JobState, JobView};
use iyakki_ui_sdk::cards::Tone;

/// What the tile says, exactly one of these.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AgentState {
    Checking,
    NotInstalled,
    Installing(Option<u8>),
    SignInNeeded,
    SigningIn(Option<u8>),
    Ready,
    /// Something is wrong; `retry` says which job failed (the button is then "Try again").
    Problem { why: String, retry: Option<Retry> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Retry {
    Install,
    SignIn,
}

/// The one button of a tile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Primary {
    Install,
    SignIn,
    CancelInstall,
    CancelSignIn,
    Open,
    Test,
    TryInstall,
    TrySignIn,
    Details,
}

impl Primary {
    /// The short word on the button.
    pub fn label(self) -> &'static str {
        match self {
            Primary::Install => "Install",
            Primary::SignIn => "Sign in",
            Primary::CancelInstall | Primary::CancelSignIn => "Cancel",
            Primary::Open => "Open",
            Primary::Test => "Test",
            Primary::TryInstall | Primary::TrySignIn => "Try again",
            Primary::Details => "Details",
        }
    }
}

impl AgentState {
    /// The one plain word of the chip.
    pub fn word(&self) -> &'static str {
        match self {
            AgentState::Checking => "Checking",
            AgentState::NotInstalled => "Not installed",
            AgentState::Installing(_) => "Installing",
            AgentState::SignInNeeded => "Sign in needed",
            AgentState::SigningIn(_) => "Signing in",
            AgentState::Ready => "Ready",
            AgentState::Problem { .. } => "Problem",
        }
    }

    /// Ready is green, not installed and checking are grey, sign in needed is amber, installing and signing in are blue, a problem is red.
    pub fn tone(&self) -> Tone {
        match self {
            AgentState::Ready => Tone::Ok,
            AgentState::Checking | AgentState::NotInstalled => Tone::Neutral,
            AgentState::SignInNeeded => Tone::Warn,
            AgentState::Installing(_) | AgentState::SigningIn(_) => Tone::Accent,
            AgentState::Problem { .. } => Tone::Err,
        }
    }

    /// The state in a sentence for the chat tool (one of: not installed, installed and not signed in, ready, checking, installing, signing in, problem and why).
    pub fn sentence(&self) -> String {
        match self {
            AgentState::Checking => "checking".into(),
            AgentState::NotInstalled => "not installed".into(),
            AgentState::Installing(_) => "installing".into(),
            AgentState::SignInNeeded => "installed, not signed in".into(),
            AgentState::SigningIn(_) => "signing in".into(),
            AgentState::Ready => "ready".into(),
            AgentState::Problem { why, .. } => format!("problem: {why}"),
        }
    }

    /// The fraction of a running job (0 to 1) when it reports one.
    pub fn progress(&self) -> Option<f32> {
        match self {
            AgentState::Installing(p) | AgentState::SigningIn(p) => p.map(|p| f32::from(p.min(100)) / 100.0),
            _ => None,
        }
    }

    /// The button this state allows. `can_install`: the agent can be installed from here; `can_chat`: a chat can start with it now. A checking tile has none.
    pub fn primary(&self, can_install: bool, can_chat: bool) -> Option<Primary> {
        match self {
            AgentState::Checking => None,
            AgentState::NotInstalled if can_install => Some(Primary::Install),
            AgentState::NotInstalled => Some(Primary::Details),
            AgentState::Installing(_) => Some(Primary::CancelInstall),
            AgentState::SignInNeeded => Some(Primary::SignIn),
            AgentState::SigningIn(_) => Some(Primary::CancelSignIn),
            AgentState::Ready if can_chat => Some(Primary::Open),
            AgentState::Ready => Some(Primary::Test),
            AgentState::Problem { retry: Some(Retry::Install), .. } => Some(Primary::TryInstall),
            AgentState::Problem { retry: Some(Retry::SignIn), .. } => Some(Primary::TrySignIn),
            AgentState::Problem { .. } => Some(Primary::Details),
        }
    }

    /// Sign in and Install belong to one state each: these say which controls the dialog shows.
    pub fn shows_install(&self) -> bool {
        matches!(self, AgentState::NotInstalled | AgentState::Problem { retry: Some(Retry::Install), .. })
    }

    pub fn shows_sign_in(&self) -> bool {
        matches!(self, AgentState::SignInNeeded | AgentState::Problem { retry: Some(Retry::SignIn), .. })
    }

    pub fn shows_sign_out(&self) -> bool {
        matches!(self, AgentState::Ready)
    }
}

/// What the port said about the sign-in of a row, in one of three kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignInKind {
    /// The row has no vendor sign-in (a custom command, an agent that is not installed).
    None,
    Out,
    /// A lookup is still running.
    Looking,
    /// The program has no way to say.
    Unknown,
    In,
}

pub fn signin_kind(r: &AgentRow) -> SignInKind {
    let Some(s) = &r.signin else { return SignInKind::None };
    let t = s.text.to_lowercase();
    if s.signed_out {
        SignInKind::Out
    } else if t.contains("checking") {
        SignInKind::Looking
    } else if t.contains("cannot be checked") || t.contains("not checked") {
        SignInKind::Unknown
    } else {
        SignInKind::In
    }
}

/// Whether the words of `login_storage` for this agent say no login is kept ("Claude Code login: none").
pub fn no_login_kept(words: Option<&str>) -> bool {
    words.is_some_and(|w| w.trim_end_matches('.').ends_with("none"))
}

/// The one state of an agent. `stored`: the words of where its login is kept (None: not known). `settling`: a job ended a moment ago and the row may not show
/// its result yet.
pub fn state_of(r: &AgentRow, install: Option<&JobView>, login: Option<&JobView>, stored: Option<&str>, settling: bool) -> AgentState {
    if let Some(v) = install.filter(|v| v.state == JobState::Running) {
        return AgentState::Installing(v.percent);
    }
    if let Some(v) = login.filter(|v| v.state == JobState::Running) {
        return AgentState::SigningIn(v.percent);
    }
    if let Some(JobState::Failed(why)) = install.map(|v| &v.state) {
        return AgentState::Problem { why: format!("Install failed: {why}"), retry: Some(Retry::Install) };
    }
    if let Some(JobState::Failed(why)) = login.map(|v| &v.state) {
        return AgentState::Problem { why: format!("Sign-in failed: {why}"), retry: Some(Retry::SignIn) };
    }
    if !r.checked {
        return AgentState::Checking;
    }
    if r.custom {
        return if r.ready { AgentState::Ready } else { AgentState::Problem { why: if r.fix.is_empty() { "The command does not answer.".into() } else { r.fix.clone() }, retry: None } };
    }
    if !r.installed {
        return if settling { AgentState::Checking } else { AgentState::NotInstalled };
    }
    match signin_kind(r) {
        SignInKind::Out => return if settling { AgentState::Checking } else { AgentState::SignInNeeded },
        SignInKind::Looking => return AgentState::Checking,
        SignInKind::Unknown if !r.key => {
            // the program cannot say: a login kept for it means ready, none kept means it needs one
            if no_login_kept(stored) {
                return if settling { AgentState::Checking } else { AgentState::SignInNeeded };
            }
        }
        _ => {}
    }
    if r.ready {
        AgentState::Ready
    } else {
        AgentState::Problem { why: if r.fix.is_empty() { "It needs attention.".into() } else { r.fix.clone() }, retry: None }
    }
}

/// The icon of an agent kind.
pub fn icon_of(r: &AgentRow) -> &'static str {
    if r.custom {
        "cli"
    } else if r.copilot {
        "git"
    } else {
        "chat"
    }
}

/// The name of a control of one tile or dialog: `<label> <card>` ("Sign in Claude Code").
pub fn control_name(label: &str, card: &str) -> String {
    format!("{label} {card}")
}

/// The squares of the page: how many columns at this width (two to four, one when two do not fit).
pub fn columns(m: &iyakki_ui_sdk::size::Metrics, width: f32) -> usize {
    iyakki_ui_sdk::statustile::status_cols(m, width)
}
