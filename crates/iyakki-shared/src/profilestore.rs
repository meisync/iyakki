//! Types moved out of `iyakki_agent::profilestore` (F-SPLIT-03, scripted by dist/split/move_types.py); the agent re-exports them.



/// The vault secret that holds the profile key.
pub const VAULT_SECRET: &str = "browser-profile";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Not protected: plain files (the default).
    Off,
    /// Protected, closed (nobody signed in, or the browser data was sealed).
    Sealed,
    /// Protected, decrypted copy in RAM while the person is signed in.
    Open,
    /// A migration stopped half way: the sealed file and plain files both exist.
    NeedsFinish,
}

impl Status {
    /// The short text shown in Settings and by `iyakki dev state` (never a key, path or name).
    pub fn text(self) -> &'static str {
        match self {
            Status::Off => "off: browser data is plain files",
            Status::Sealed => "protected: sealed",
            Status::Open => "protected: open while signed in",
            Status::NeedsFinish => "protection was interrupted; press Protect again",
        }
    }
}

/// What happened at sign-in (for one audit line and one toast).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum SignIn {
    /// Protection is off for this person: nothing was done.
    Off,
    Opened { from_backup: bool },
    /// Protected but not opened (the key is not available, or the file is damaged): the reason, without paths or keys.
    Locked(String),
}

// ---------------------------------------------------------------- the default for new accounts (F-VAULT-21)

/// The one plain line said at account creation, at the Settings -> Browser row and at the first Browser use.
pub const BROWSER_DATA_WARNING: &str = "Browser data is protected by your login password: if you forget your password, the browser's cookies and sessions are lost and you sign in to every site again.";

/// What the person chose for their browser data. Absent: nothing was chosen (an account from before the default).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    /// Protected: a new account starts like this, or the person switched protection on.
    Protected,
    /// Plain files: the person switched protection off, so the default and the offer leave it alone.
    Plain,
}

/// The small file that records the choice: `<data>/web-profile/<user>.choice`.
pub fn choice_file(data: &std::path::Path, user: &str) -> std::path::PathBuf {
    data.join("web-profile").join(format!("{}.choice", crate::webengine::safe_name(user)))
}

fn warned_file(data: &std::path::Path, user: &str) -> std::path::PathBuf {
    data.join("web-profile").join(format!("{}.warned", crate::webengine::safe_name(user)))
}

pub fn choice(data: &std::path::Path, user: &str) -> Option<Choice> {
    match std::fs::read_to_string(choice_file(data, user)).ok()?.trim() {
        "protected" => Some(Choice::Protected),
        "plain" => Some(Choice::Plain),
        _ => None,
    }
}

pub fn set_choice(data: &std::path::Path, user: &str, c: Choice) {
    let _ = std::fs::create_dir_all(data.join("web-profile"));
    let _ = std::fs::write(choice_file(data, user), match c {
        Choice::Protected => "protected",
        Choice::Plain => "plain",
    });
}

/// True while the person may be offered protection: it is off and they never chose.
pub fn offer_pending(data: &std::path::Path, user: &str, st: Status) -> bool {
    st == Status::Off && choice(data, user).is_none()
}

/// The warning for the first Browser use of a protected profile: given once, then `None`.
pub fn first_use_notice(data: &std::path::Path, user: &str) -> Option<&'static str> {
    if choice(data, user) != Some(Choice::Protected) || warned_file(data, user).exists() {
        return None;
    }
    std::fs::write(warned_file(data, user), "1").ok()?;
    Some(BROWSER_DATA_WARNING)
}

/// The words of the Settings row (what it does, the warning, the offer).
pub fn row_help(st: Status, offer: bool) -> String {
    let mut h = format!("Encrypts cookies and site data with a key in your vault, opened by your login password; open only while you are signed in. New accounts start protected; you can switch it off here. Now: {}. {BROWSER_DATA_WARNING}", st.text());
    if offer {
        h.push_str(" Recommended: Switch it on (press P).");
    }
    h
}
