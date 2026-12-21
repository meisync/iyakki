//! The plain data of developer mode (pairings, keys, grants, state), moved out of `iyakki_agent::devmode` for F-SPLIT-03; the agent re-exports it.

use serde::{Deserialize, Serialize};
use crate::devmode::scopes::Scope;
pub use crate::devmode::stamp;

pub const DEFAULT_PORT: u16 = 7979;

/// What a freshly paired computer gets.
pub fn default_scopes() -> Vec<String> {
    vec![Scope::Install.id().to_string()]
}


#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq, Eq)]
pub struct State {
    pub enabled: bool,
    /// Who switched it on, and when.
    pub by: String,
    pub since: i64,
    /// When it switches itself off (0: never).
    pub until: i64,
    /// 0 means [`DEFAULT_PORT`].
    #[serde(default)]
    pub port: u16,
}

impl State {
    pub fn port(&self) -> u16 {
        if self.port == 0 { DEFAULT_PORT } else { self.port }
    }
}

/// A developer computer allowed to act on this device.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct DevKey {
    pub name: String,
    /// ed25519 public key, hex.
    pub key: String,
    /// The account of this device whose role it acts with.
    pub account: String,
    pub added: i64,
    pub added_by: String,
    #[serde(default)]
    pub last_used: i64,
    /// What this computer may do (see [`scopes`]); keys paired before scopes existed hold only `install`.
    #[serde(default = "default_scopes")]
    pub scopes: Vec<String>,
}

/// The line under the OS DEV box of the Pair panel, shown BEFORE the pairing is completed: the full-trust words, then what pairing does here.
pub fn os_dev_pair_note() -> String {
    format!("OS DEV: this computer will never ask for approval, because it becomes a Trusted dev computer (the box below, ticked by default; untick it to keep approvals). {} On pairing, ssh will be opened for this computer's key only (key login, no password, no root) while developer mode is on. Forever survives sign-out and restart (an exception to the last words above), and developer mode's automatic switch-off does not end it; only revoking the pairing or switching full trust off does.", trusted::FULL_TRUST_WARNING)
}

impl DevKey {
    /// `ab12 cd34 …`: the first 16 hex characters, for lists.
    pub fn short(&self) -> String {
        self.key.chars().take(16).collect::<Vec<_>>().chunks(4).map(|c| c.iter().collect::<String>()).collect::<Vec<_>>().join(" ")
    }
}

/// What the firewall is asked for (see `iyakki_fw::devrules::Want`, which the caller fills from this).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct FwWant {
    /// ssh is open for an OS DEV computer: the firewall allows TCP 22 from the local networks (D-OSDEV-NO-CARDS-1211).
    #[serde(default)]
    pub ssh: bool,
    pub on: bool,
    pub until: i64,
    pub port: u16,
    pub peers: Vec<String>,
    pub pair_until: i64,
    pub network_wide: bool,
    /// Peers whose whole /24 is allowed (a computer kept trusted: its address may change with a DHCP renewal).
    #[serde(default)]
    pub wide: Vec<String>,
}

/// An open pairing: the code shown on the screen.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Pairing {
    pub code: String,
    pub expires: i64,
    /// The account the new key will act as (the administrator who opened the pairing).
    pub account: String,
    pub tries: u32,
    /// The administrator who opened it.
    #[serde(default)]
    pub by: Option<String>,
    /// The scopes the computer that pairs will get (shown on the pairing card; the administrator can change them while it is open).
    #[serde(default = "default_scopes")]
    pub scopes: Vec<String>,
    /// The OS DEV box of the Pair panel was ticked (D-OSDEV-NO-CARDS-1211): the computer that pairs holds full trust at once and gets ssh opened for its key.
    #[serde(default)]
    pub os_dev: bool,
    /// How long the full trust of an OS DEV pairing lasts (D-OSDEV-TRUST-FOREVER-1211): `session`, `4h` or `forever` (the default).
    #[serde(default = "default_lifetime")]
    pub lifetime: String,
}

/// The lifetimes of an OS DEV pairing: until developer mode is off or sign-out, four hours, or until a person revokes it.
pub const LIFETIMES: [&str; 3] = ["session", "4h", "forever"];
pub const LIFETIME_FOREVER: &str = "forever";
/// The "Trusted dev computer" box of an OS DEV pairing is unticked (D-DEVPAIR-TRUST-1212): every scope and ssh, but no full trust.
pub const LIFETIME_NONE: &str = "none";

/// A lifetime the engine takes: one of the three, or `none` (the trusted box unticked).
pub fn lifetime_valid(l: &str) -> bool {
    LIFETIMES.contains(&l) || l == LIFETIME_NONE
}

pub fn default_lifetime() -> String {
    LIFETIME_FOREVER.into()
}

/// The words of a lifetime, as the Pair panel shows them.
pub fn lifetime_words(l: &str) -> &'static str {
    match l {
        "session" => "until developer mode is off or I sign out",
        "4h" => "4 hours",
        "none" => "not at all: every approval still asks",
        _ => "forever (until I revoke it)",
    }
}

/// One line of the activity log.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Activity {
    pub time: i64,
    /// The key's name, the administrator, or "?" for a refused stranger.
    pub who: String,
    pub account: String,
    pub action: String,
    pub detail: String,
    pub ok: bool,
}

impl Activity {
    pub fn line(&self) -> String {
        format!("{} {} {}{} {} {}", stamp(self.time), if self.ok { "ok " } else { "NO " }, self.who, if self.account.is_empty() { String::new() } else { format!(" ({})", self.account) }, self.action, self.detail)
    }
}

impl DevKey {
    /// Does this computer hold the scope (`shell` includes `power`)?
    pub fn has(&self, s: Scope) -> bool {
        self.scopes.iter().any(|x| x == s.id()) || (s == Scope::Power && self.scopes.iter().any(|x| x == Scope::Shell.id()))
    }

    pub fn scope_list(&self) -> Vec<Scope> {
        Scope::ALL.into_iter().filter(|s| self.scopes.iter().any(|x| x == s.id())).collect()
    }

    /// `install, debug, files`
    pub fn scope_text(&self) -> String {
        self.scope_list().iter().map(|s| s.id()).collect::<Vec<_>>().join(", ")
    }
}
pub mod grants {
    use super::*;

    fn shell_kind() -> String {
        "shell".into()
    }


    #[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
    pub struct ShellGrant {
        #[serde(default = "shell_kind")]
        pub kind: String,
        pub computer: String,
        pub account: String,
        pub as_root: bool,
        /// For one session: ends when the first session of this grant closes.
        pub once: bool,
        pub expires: i64,
        pub by: String,
        pub since: i64,
    }

    /// A computer whose shell requests the administrator chose to approve automatically for a while.
    #[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
    pub struct AutoShell {
        pub computer: String,
        pub until: i64,
        pub by: String,
    }

}

pub mod trusted {
    use super::*;

    /// What the switch covers.
    #[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
    #[serde(rename_all = "lowercase")]
    pub enum TrustLevel {
        /// Every approval card (shell, patch, restart/switch-off) and the one approval to make the computer's own cluster namespace
        /// (`kube`: F-K8S-32; reading a Secret back and deleting a namespace are never covered).
        #[default]
        Everything,
        /// The patch approval only ("Patches without asking").
        Patches,
        /// "App development trusted" (D-DEV-TRUST-1): the cards of app development only (install, remove, open, push a tile app, its grants,
        /// clear-data, reset, logs, the developer's own namespace). Includes the patch approval; nothing else.
        App,
    }

    impl TrustLevel {
        pub fn covers(self, kind: &str) -> bool {
            match self {
                TrustLevel::Everything => matches!(kind, "shell" | "patch" | "power" | "kube" | "card" | "app" | "setup"),
                TrustLevel::App => matches!(kind, "patch" | "kube" | "app"),
                TrustLevel::Patches => kind == "patch",
            }
        }

        /// The level as the core's card decision sees it (`Patches` answers no card).
        pub fn dev_level(self) -> iyakki_core_api::devtrust::DevLevel {
            match self {
                TrustLevel::Everything => iyakki_core_api::devtrust::DevLevel::Os,
                TrustLevel::App => iyakki_core_api::devtrust::DevLevel::App,
                TrustLevel::Patches => iyakki_core_api::devtrust::DevLevel::Default,
            }
        }

        /// Does switching this level on show the warning card first? Only full trust does (the app level has a one-line note instead).
        pub fn needs_warning(self) -> bool {
            self == TrustLevel::Everything
        }
    }

    /// Title of the warning card shown before full trust takes effect.
    pub const FULL_TRUST_TITLE: &str = "Turn on full trust?";
    /// The warning card (person-only, like the switch): plain words, no way to skip it.
    pub const FULL_TRUST_WARNING: &str = "This lets a connected computer answer every question this computer would ask you, so it can change settings, install and remove software and act on your files without you being asked. Use full trust only on a dedicated development or test machine. Do not turn it on for a computer that holds valuable, sensitive or personal data (your own accounts, vault secrets, private files, other people's data). Every answer is written to the audit log. You can switch it off at any time. If you chose Keep until I switch it off, it stays on after sign-out and restart until you switch it off; a switch with a time ends at that time and at sign-out.";
    pub const FULL_TRUST_ON: &str = "Turn on full trust";
    pub const FULL_TRUST_OFF: &str = "Keep it off";
    /// The one-line reminder under the switch while full trust is on.
    pub const FULL_TRUST_LINE: &str = "full trust: dedicated machine only, no valuable, sensitive or personal data";
    /// The one-line note of the app level (no warning card).
    pub const APP_TRUST_LINE: &str = "lets a connected computer manage the apps it installs";

    /// The pending warning card of one computer. Full trust takes effect only when a PERSON presses [`FULL_TRUST_ON`]; "Keep it off", a
    /// dismissal, or any answer that came from a paired computer leaves it off.
    #[derive(Default, Debug)]
    pub struct TrustWarning {
        pending: Option<String>,
    }

    impl TrustWarning {
        /// A request to switch `level` on for `computer`. `None`: the level needs no card, go ahead. `Some(card text)`: show it and wait.
        pub fn request(&mut self, level: TrustLevel, computer: &str) -> Option<&'static str> {
            if !level.needs_warning() {
                return None;
            }
            self.pending = Some(computer.to_string());
            Some(FULL_TRUST_WARNING)
        }

        /// The answer. Returns the computer to switch on, only for a person's press of "Turn on full trust".
        pub fn answer(&mut self, turn_on: bool, from_paired_computer: bool) -> Option<String> {
            let computer = self.pending.take()?;
            (turn_on && !from_paired_computer).then_some(computer)
        }

        pub fn is_pending(&self) -> bool {
            self.pending.is_some()
        }
    }

    /// How long it lasts.
    #[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
    pub enum TrustFor {
        /// Until the administrator switches it off (and developer mode stays on).
        Kept,
        /// 1 to 24 hours from now (the page offers 4 and 12).
        Hours(u32),
    }

    /// A switch as shown.
    #[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
    pub struct TrustedView {
        pub computer: String,
        pub by: String,
        pub level: TrustLevel,
        /// 0: until switched off by hand.
        pub until: i64,
    }

    impl TrustedView {
        pub fn kept(&self) -> bool {
            self.until == 0
        }
    }

    /// The trust level the core's own list gives the paired computer `computer` (exact name, case and spaces as listed; a name that is not
    /// listed, or is empty: `Default`, which answers nothing). The list is the core's; a name is never trusted for what it says about itself.
    pub fn level_of(list: &[TrustedView], computer: &str) -> iyakki_core_api::devtrust::DevLevel {
        if computer.is_empty() {
            return iyakki_core_api::devtrust::DevLevel::Default;
        }
        list.iter().filter(|t| t.computer == computer).map(|t| t.level.dev_level()).max().unwrap_or_default()
    }

}

pub mod restartgrant {
    use serde::{Deserialize, Serialize};

    /// A grant as shown: with the moment it ends (0: when developer mode is switched off).
    #[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
    pub struct RestartView {
        pub computer: String,
        pub by: String,
        pub until: i64,
        pub awaiting_start: bool,
        /// Kept until switched off by hand (`until` is 0 then).
        pub persist: bool,
    }

}

pub mod sessions {
    use serde::{Deserialize, Serialize};

    /// The wire form of a session: the scope as text, checked against the scope ids on the way in.
    #[derive(Deserialize)]
    struct SessionWire {
        id: u64,
        computer: String,
        account: String,
        scope: String,
        what: String,
        started: i64,
    }

    impl TryFrom<SessionWire> for SessionInfo {
        type Error = String;
        fn try_from(w: SessionWire) -> Result<SessionInfo, String> {
            let scope = crate::devmode::scopes::Scope::ALL.into_iter().map(|x| x.id()).find(|id| *id == w.scope).ok_or_else(|| format!("{:?} is not a developer-mode scope", w.scope))?;
            Ok(SessionInfo { id: w.id, computer: w.computer, account: w.account, scope, what: w.what, started: w.started })
        }
    }

    impl<'de> Deserialize<'de> for SessionInfo {
        fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<SessionInfo, D::Error> {
            SessionInfo::try_from(SessionWire::deserialize(d)?).map_err(serde::de::Error::custom)
        }
    }

    #[derive(Serialize, Clone, Debug, PartialEq, Eq)]
    pub struct SessionInfo {
        pub id: u64,
        pub computer: String,
        pub account: String,
        /// The scope it runs under (`shell`, `forward`, `debug`...). Over the UI socket it comes back as one of the scope ids, never any other text.
        pub scope: &'static str,
        /// `shell`, `forward 6443`, `dmesg --follow`...
        pub what: String,
        pub started: i64,
    }

}

pub mod pairings {
    

    /// "3 minutes ago", "5 days ago", "never".
    pub fn ago(now: i64, t: i64) -> String {
        if t <= 0 {
            return "never".into();
        }
        let s = (now - t).max(0);
        let (n, unit) = match s {
            0..=59 => return "just now".into(),
            60..=3599 => (s / 60, "minute"),
            3600..=86399 => (s / 3600, "hour"),
            _ => (s / 86400, "day"),
        };
        format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" })
    }


    use super::sessions::SessionInfo;

    /// A pairing as the person sees it.
    #[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq)]
    pub struct Pairing {
        pub name: String,
        pub account: String,
        pub key_short: String,
        pub added: i64,
        pub last_used: i64,
        pub scopes: Vec<String>,
        pub api_scopes: Vec<String>,
        pub core_scopes: Vec<String>,
        /// Until when its shell requests are approved without asking (a person's grant), if they are.
        pub shell_auto_until: Option<i64>,
        pub restart_grant: bool,
        /// The sessions it has open now (shell windows, forwarded ports, followed logs).
        pub sessions: Vec<SessionInfo>,
    }

    impl Pairing {
        /// How many of its sessions are shell windows.
        pub fn shell_windows(&self) -> usize {
            self.sessions.iter().filter(|s| s.scope == "shell").count()
        }

        /// The list of what removing it takes away (scopes, grants, open windows), without a sentence around it.
        pub fn takes_away(&self) -> String {
            let mut parts = vec![format!("its access scopes ({})", if self.scopes.is_empty() { "none".to_string() } else { self.scopes.join(", ") })];
            if !self.api_scopes.is_empty() {
                parts.push(format!("its web service scopes ({})", self.api_scopes.join(", ")));
            }
            if !self.core_scopes.is_empty() {
                parts.push(format!("its core contract scopes ({})", self.core_scopes.join(", ")));
            }
            if self.shell_auto_until.is_some() {
                parts.push("the shell approval you gave it".to_string());
            }
            if self.restart_grant {
                parts.push("its permission to restart without asking".to_string());
            }
            let shells = self.shell_windows();
            let others = self.sessions.len() - shells;
            parts.push(match (shells, others) {
                (0, 0) => "no open session (none is open now)".to_string(),
                (s, 0) => format!("its {s} open shell window{} (closed at once)", if s == 1 { "" } else { "s" }),
                (0, o) => format!("its {o} open session{} (ended at once)", if o == 1 { "" } else { "s" }),
                (s, o) => format!("its {s} open shell window{} and {o} other session{} (closed at once)", if s == 1 { "" } else { "s" }, if o == 1 { "" } else { "s" }),
            });
            parts.join(", ")
        }

        /// The question asked before removing: what goes and what stays.
        pub fn removal_text(&self) -> String {
            format!("Removing {} takes away {}. Its next request is refused; to use it again it must pair again with a new code. Apps it installed stay.", self.name, self.takes_away())
        }
    }

}

#[cfg(test)]
#[path = "devmode_trust_tests.rs"]
mod trust_tests;
