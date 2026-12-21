//! The SHELL GRANT: running commands is the most dangerous power a paired computer can ask for, so holding the `shell` scope only
//! lets it ASK. Each time, the computer files a request ([`DevMode::shell_request`]), the administrator sees it on the device's
//! screen (Settings → Developer mode, and a sign in the top bar) and approves it for N minutes or for one session
//! ([`DevMode::shell_approve`]), or denies it. While a grant is valid the top bar shows `SHELL ACCESS by <computer>`. Requests wait
//! two minutes. A grant never outlives its time, a revoke, a scope change or developer mode being switched off.

use iyakki_sec::policy::Policy;
use serde::{Deserialize, Serialize};

use super::{DevKey, DevMode};
pub use iyakki_shared::devmode_types::grants::{ShellGrant, AutoShell};

/// How long a request waits for the person at the screen.
pub const REQUEST_SECS: i64 = 120;
/// The longest a computer may ask for, and the longest a "once" grant lasts.
pub use iyakki_shared::devmode::grants::{kube_card_kind, ShellRequest, MAX_MINUTES};
pub const ONCE_MAX_SECS: i64 = 3600;

fn kind_text(kind: &str) -> &'static str {
    match kind {
        "power" => "restart or switch off the device",
        "patch" => "patch the running system (iyakki dev patch)",
        "setup" => "install or repair Store software (iyakki dev setup)",
        _ => "run commands",
    }
}

fn word_of(kind: &str) -> &'static str {
    match kind {
        "power" => "POWER",
        "patch" => "PATCH",
        "setup" => "SETUP",
        _ => "SHELL",
    }
}

/// The approval word that goes in the audit line (never arguments).
fn kind_word(kind: &str) -> &'static str {
    match kind {
        "power" => "restart or switch off",
        "patch" => "patch",
        "setup" => "install or repair software",
        _ => "run commands",
    }
}


#[derive(Serialize, Deserialize, Default, Clone, Debug)]
struct ShellState {
    pending: Vec<ShellRequest>,
    grants: Vec<ShellGrant>,
    /// Computers whose last request was denied, and when (so the waiting computer hears it).
    denied: Vec<(String, i64)>,
}

/// Where a computer's request stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShellStatus {
    None,
    Pending,
    Denied,
    Granted(ShellGrant),
}

impl DevMode {
    fn shell_read(&self) -> ShellState {
        let mut st: ShellState = self.read("shell.json");
        let now = self.now();
        st.pending.retain(|r| now - r.at < REQUEST_SECS);
        st.grants.retain(|g| g.expires > now);
        st.denied.retain(|(_, t)| now - *t < REQUEST_SECS);
        st
    }

    fn shell_write(&self, st: &ShellState) -> Result<(), String> {
        self.write("shell.json", st)
    }

    /// A computer asks to run commands. Its `shell` scope has been checked by the caller.
    pub fn shell_request(&self, k: &DevKey, as_root: bool, minutes: u32, why: &str) -> Result<ShellStatus, String> {
        self.grant_request(k, "shell", as_root, minutes, why)
    }

    /// Ask for a grant of `kind` (`shell`, or `power` for a computer that may only restart or switch off the device).
    pub fn grant_request(&self, k: &DevKey, kind: &str, as_root: bool, minutes: u32, why: &str) -> Result<ShellStatus, String> {
        if !matches!(kind, "shell" | "power" | "patch" | "setup") {
            return Err("kind: shell, power, patch or setup".into());
        }
        let _one_at_a_time = super::keys_lock();
        let mut st = self.shell_read();
        // one grant per computer AND kind: a patch approval must not stand in for a shell grant (or replace it, see shell_approve)
        if let Some(g) = st.grants.iter().find(|g| g.computer == k.name && g.kind == kind) {
            return Ok(ShellStatus::Granted(g.clone()));
        }
        // a computer switched to "trusted dev computer" (or "patches without asking" for the patch card) gets the approval without a
        // card, if it holds the scope the approval needs. A request to run as root is answered too (KI-21301, owner rule: no privacy blocker
        // for OS dev test): the grant says "as root" and the audit line says so; a computer that is not trusted still gets its card.
        let need = match kind {
            "power" => super::scopes::Scope::Power,
            "patch" => super::scopes::Scope::Update,
            "setup" => super::scopes::Scope::Config,
            _ => super::scopes::Scope::Shell,
        };
        if k.has(need) && self.trusted_for(&k.name, kind).is_some() {
            let root = kind == "shell" && as_root;
            let now = self.now();
            let by = self.trusted_for(&k.name, kind).map(|t| t.by).unwrap_or_default();
            let g = ShellGrant { kind: kind.into(), computer: k.name.clone(), account: k.account.clone(), as_root: root, once: false, expires: now + minutes.clamp(1, MAX_MINUTES) as i64 * 60, by: format!("trusted computer switch of {by}"), since: now };
            st.denied.retain(|(c, _)| c != &k.name);
            st.pending.retain(|r| !(r.computer == k.name && r.kind == kind));
            st.grants.retain(|x| !(x.computer == k.name && x.kind == kind));
            st.grants.push(g.clone());
            self.shell_write(&st)?;
            if kind == "patch" {
                self.patch_trust(&k.name);
            }
            self.trusted_note_use_locked(&k.name, kind, &if root { format!("{} as root", kind_word(kind)) } else { kind_word(kind).to_string() });
            return Ok(ShellStatus::Granted(g));
        }
        // a computer the administrator chose to trust for a while gets a plain shell grant without a card; never as root, never for
        // power or patching (those keep their own approvals)
        if kind == "shell" && !(as_root && k.account == "root") && k.has(super::scopes::Scope::Shell) && self.shell_auto_active(&k.name) {
            let now = self.now();
            let g = ShellGrant { kind: "shell".into(), computer: k.name.clone(), account: k.account.clone(), as_root: false, once: false, expires: now + minutes.clamp(1, MAX_MINUTES) as i64 * 60, by: "automatic approval".into(), since: now };
            st.denied.retain(|(c, _)| c != &k.name);
            st.pending.retain(|r| r.computer != k.name);
            st.grants.push(g.clone());
            self.shell_write(&st)?;
            self.log(&k.name, &k.account, "dev.shell.auto", &format!("shell grant for {} min given by the automatic approval", minutes.clamp(1, MAX_MINUTES)), true);
            return Ok(ShellStatus::Granted(g));
        }
        st.denied.retain(|(c, _)| c != &k.name);
        st.pending.retain(|r| r.computer != k.name);
        if st.pending.len() >= 8 {
            return Err("too many shell requests are waiting on the device's screen".into());
        }
        let why: String = why.chars().map(|c| if c.is_control() { ' ' } else { c }).take(120).collect();
        st.pending.push(ShellRequest { kind: kind.to_string(), computer: k.name.clone(), account: k.account.clone(), as_root: as_root && k.account == "root", minutes: minutes.clamp(1, MAX_MINUTES), why: why.clone(), at: self.now() });
        self.shell_write(&st)?;
        self.log(&k.name, &k.account, "dev.shell.request", &format!("asks to {} for {} min{}{}", kind_text(kind), minutes.clamp(1, MAX_MINUTES), if as_root && k.account == "root" { " as root" } else { "" }, if why.is_empty() { String::new() } else { format!(": {why}") }), true);
        Ok(ShellStatus::Pending)
    }

    /// The computer gave up waiting (KI-28402): its waiting request of this kind leaves the card, the banner and `shell.json` at once. Only the
    /// computer's own request of that kind; a grant already given is not touched. Returns whether something was removed.
    /// A grant given for one use is spent: remove it (a grant for minutes stands until its time).
    pub fn grant_used_once(&self, computer: &str, kind: &str) {
        let _one_at_a_time = super::keys_lock();
        let mut st = self.shell_read();
        st.grants.retain(|g| !(g.computer == computer && g.kind == kind && g.once));
        let _ = self.shell_write(&st);
    }

    pub fn grant_cancel(&self, computer: &str, kind: &str) -> bool {
        let _one_at_a_time = super::keys_lock();
        let mut st = self.shell_read();
        let before = st.pending.len();
        st.pending.retain(|r| !(r.computer == computer && r.kind == kind));
        let gone = st.pending.len() != before;
        if gone && self.shell_write(&st).is_ok() {
            self.log(computer, "", "dev.shell.cancel", &format!("gave up waiting for the approval to {}", kind_text(kind)), true);
        }
        gone
    }

    /// The status of `computer` for one kind of approval (`shell`, `power`, `patch`): a grant of another kind does not count.
    pub fn shell_status_kind(&self, computer: &str, kind: &str) -> ShellStatus {
        let st = self.shell_read();
        if let Some(g) = st.grants.iter().find(|g| g.computer == computer && g.kind == kind) {
            return ShellStatus::Granted(g.clone());
        }
        if st.pending.iter().any(|r| r.computer == computer && r.kind == kind) {
            return ShellStatus::Pending;
        }
        if st.denied.iter().any(|(c, _)| c == computer) {
            return ShellStatus::Denied;
        }
        ShellStatus::None
    }

    /// The valid grant of `computer` of one kind, if any.
    pub fn shell_grant_kind(&self, computer: &str, kind: &str) -> Option<ShellGrant> {
        match self.shell_status_kind(computer, kind) {
            ShellStatus::Granted(g) => Some(g),
            _ => None,
        }
    }

    /// The status of `computer` whatever the kind (the bar, power): the first grant, else a pending request, else a denial.
    pub fn shell_status(&self, computer: &str) -> ShellStatus {
        let st = self.shell_read();
        if let Some(g) = st.grants.iter().find(|g| g.computer == computer) {
            return ShellStatus::Granted(g.clone());
        }
        if st.pending.iter().any(|r| r.computer == computer) {
            return ShellStatus::Pending;
        }
        if st.denied.iter().any(|(c, _)| c == computer) {
            return ShellStatus::Denied;
        }
        ShellStatus::None
    }

    /// The valid grant of a computer, if any.
    pub fn shell_grant(&self, computer: &str) -> Option<ShellGrant> {
        match self.shell_status(computer) {
            ShellStatus::Granted(g) => Some(g),
            _ => None,
        }
    }

    /// Requests waiting for the person at the screen.
    pub fn shell_pending(&self) -> Vec<ShellRequest> {
        let mut v = self.shell_read().pending;
        // the namespace approvals of F-K8S-32 show on the same DEV card (kind `kube`: Approve once or Deny, never an automatic grant)
        v.extend(self.kube_pending().into_iter().map(|a| ShellRequest { kind: kube_card_kind(&a.kind).into(), computer: a.computer, account: String::new(), as_root: false, minutes: 0, why: a.text, at: a.at }));
        v
    }
    /// The namespace approval that is the OLDEST request of this computer (the card shows the oldest), if a namespace approval is it.
    /// A decision of the card goes to it and never opens a shell session.
    fn kube_first_for(&self, computer: &str) -> Option<u64> {
        let kube = self.kube_pending().into_iter().filter(|a| a.computer == computer).min_by_key(|a| a.at)?;
        let shell_at = self.shell_read().pending.iter().filter(|r| r.computer == computer).map(|r| r.at).min();
        if shell_at.is_none_or(|t| kube.at <= t) { Some(kube.id) } else { None }
    }

    /// Grants in force now.
    pub fn shell_grants(&self) -> Vec<ShellGrant> {
        self.shell_read().grants
    }

    /// Approve the waiting request of `computer` (administrators): for `minutes` (1 to 720), or 0 for one session.
    pub fn shell_approve(&self, policy: &Policy, user: &str, computer: &str, minutes: u32) -> Result<ShellGrant, String> {
        Self::need_admin(policy)?;
        if let Some(id) = self.kube_first_for(computer) {
            // a namespace approval: answered once, nothing is stored as a grant (the value returned is only the card's answer)
            let a = self.kube_decide(policy, user, id, true)?;
            let now = self.now();
            return Ok(ShellGrant { kind: kube_card_kind(&a.kind).into(), computer: computer.into(), account: String::new(), as_root: false, once: true, expires: now, by: user.into(), since: now });
        }
        let _one_at_a_time = super::keys_lock();
        let mut st = self.shell_read();
        let pos = st.pending.iter().position(|r| r.computer == computer).ok_or_else(|| format!("{computer} has no request waiting (it may have timed out: ask again from the computer)"))?;
        let r = st.pending.remove(pos);
        let key = self.keys().into_iter().find(|k| k.name == computer).ok_or("that computer is no longer paired")?;
        let need = match r.kind.as_str() {
            "power" => super::scopes::Scope::Power,
            "patch" => super::scopes::Scope::Update,
            "setup" => super::scopes::Scope::Config,
            _ => super::scopes::Scope::Shell,
        };
        if !key.has(need) {
            return Err(format!("{computer} does not hold the {} scope any more", need.id()));
        }
        let now = self.now();
        let once = minutes == 0;
        let secs = if once { ONCE_MAX_SECS } else { minutes.min(MAX_MINUTES) as i64 * 60 };
        let g = ShellGrant { kind: r.kind.clone(), computer: computer.into(), account: r.account, as_root: r.as_root, once, expires: now + secs, by: user.into(), since: now };
        // a computer may hold one grant of each kind at a time: approving a patch keeps a shell grant (a patch of a system path needs both)
        st.grants.retain(|x| !(x.computer == computer && x.kind == g.kind));
        st.grants.push(g.clone());
        self.shell_write(&st)?;
        if g.kind == "patch" {
            // the first approval is remembered for this computer: later patches need no card (wide paths and free steps still do)
            self.patch_trust(computer);
        }
        self.log(user, user, "devmode.shell.grant", &format!("{computer} may {} {}{}", kind_text(&g.kind), if once { "for one session".to_string() } else { format!("for {} min", secs / 60) }, if g.as_root { " as root" } else { "" }), true);
        Ok(g)
    }

    pub fn shell_deny(&self, policy: &Policy, user: &str, computer: &str) -> Result<(), String> {
        Self::need_admin(policy)?;
        if let Some(id) = self.kube_first_for(computer) {
            self.kube_decide(policy, user, id, false)?;
            return Ok(());
        }
        let _one_at_a_time = super::keys_lock();
        let mut st = self.shell_read();
        st.pending.retain(|r| r.computer != computer);
        st.denied.retain(|(c, _)| c != computer);
        st.denied.push((computer.into(), self.now()));
        self.shell_write(&st)?;
        self.log(user, user, "devmode.shell.deny", &format!("{computer} was refused shell access"), true);
        Ok(())
    }

    /// End a grant early and close the computer's shell sessions (administrators).
    pub fn shell_end(&self, policy: &Policy, user: &str, computer: &str) -> Result<(), String> {
        Self::need_admin(policy)?;
        self.shell_drop(computer);
        super::sessions::end_scope(&self.data, computer, super::scopes::Scope::Shell);
        self.log(user, user, "devmode.shell.end", &format!("{computer}: shell access ended"), true);
        Ok(())
    }

    fn shell_drop(&self, computer: &str) {
        let _one_at_a_time = super::keys_lock();
        let mut st = self.shell_read();
        st.grants.retain(|g| g.computer != computer);
        st.pending.retain(|r| r.computer != computer);
        let _ = self.shell_write(&st);
    }

    /// Drop the grants of one kind of `computer` (and nothing else: a shell grant of the same computer stays).
    fn shell_drop_kind(&self, computer: &str, kind: &str) {
        let _one_at_a_time = super::keys_lock();
        let mut st = self.shell_read();
        st.grants.retain(|g| !(g.computer == computer && g.kind == kind));
        let _ = self.shell_write(&st);
    }

    /// A shell session of `computer` closed: a one-session grant ends with it.
    pub fn shell_session_closed(&self, computer: &str) {
        if self.shell_grant_kind(computer, "shell").is_some_and(|g| g.once) {
            self.shell_drop(computer);
            self.log("system", "", "devmode.shell.end", &format!("{computer}: the one-session grant ended with its session"), true);
        }
    }

    pub(super) fn shell_forget(&self, computer: &str) {
        self.shell_drop(computer);
        self.patch_untrust(computer);
        self.auto_forget(computer);
        self.restart_forget(computer);
        if self.trusted_forget(computer) {
            self.log("system", "", "devmode.trusted.off", &format!("{computer}: the trusted-computer switch ended with its pairing"), true);
        }
    }

    pub(super) fn shell_forget_all(&self) {
        let _one_at_a_time = super::keys_lock();
        // never lose a standing grant quietly: the people who set them can read why they are gone (the usual reason is developer mode's
        // own automatic switch-off or a double tap on its switch)
        let (r, t) = (self.restart_load().grants.len(), self.trusted_load().grants.len());
        if r + t > 0 {
            self.log("system", "", "devmode.grants.ended", &format!("developer mode went off, so {r} restart grant(s) and {t} trusted-computer switch(es) ended with it; switch them on again after developer mode is back on"), true);
        }
        let _ = std::fs::remove_file(self.dir().join("shell-auto.json"));
        let _ = std::fs::remove_file(self.dir().join("shell.json"));
        let _ = std::fs::remove_file(self.dir().join("patch-trust.json"));
        self.restart_forget_all();
        self.trusted_forget_all();
    }

    /// `SHELL ACCESS by laptop` while a grant is in force (for the top bar), `SHELL REQUEST from laptop` while one waits.
    pub fn shell_banner(&self) -> Option<String> {
        if let Some(t) = self.trusted_banner() {
            return Some(t);
        }
        let st = self.shell_read();
        if let Some(g) = st.grants.first() {
            let word = word_of(&g.kind);
            return Some(if st.grants.len() > 1 { format!("{word} ACCESS by {} computers", st.grants.len()) } else { format!("{word} ACCESS by {}", g.computer) });
        }
        st.pending.first().map(|r| format!("{} REQUEST from {}", word_of(&r.kind), r.computer))
    }
}


/// The longest the automatic approval may be switched on for, and what the card offers.
pub const AUTO_MAX_HOURS: u32 = 24;
pub use iyakki_shared::devmode::grants::AUTO_DEFAULT_HOURS;

impl DevMode {
    /// The computers whose shell requests are approved automatically right now.
    pub fn shell_auto_list(&self) -> Vec<AutoShell> {
        let now = self.now();
        self.read::<Vec<AutoShell>>("shell-auto.json").into_iter().filter(|a| a.until > now).collect()
    }

    /// Is `computer` trusted for shell requests right now? Developer mode must be on; the paired key must still hold `shell`.
    pub fn shell_auto_active(&self, computer: &str) -> bool {
        self.is_on() && self.shell_auto_list().iter().any(|a| a.computer == computer)
    }

    /// Approve this computer's shell requests by themselves for `hours` (1 to 24). Administrators, at the device. A plain shell only:
    /// never as root, never power or patching. It ends by itself, when the computer is revoked or developer mode goes off.
    pub fn shell_auto_on(&self, policy: &Policy, user: &str, computer: &str, hours: u32) -> Result<AutoShell, String> {
        Self::need_admin(policy)?;
        let _one_at_a_time = super::keys_lock();
        let key = self.keys().into_iter().find(|k| k.name == computer).ok_or("that computer is not paired")?;
        if !key.has(super::scopes::Scope::Shell) {
            return Err(format!("{computer} does not hold the shell scope"));
        }
        let a = AutoShell { computer: computer.into(), until: self.now() + hours.clamp(1, AUTO_MAX_HOURS) as i64 * 3600, by: user.into() };
        let mut v = self.shell_auto_list();
        v.retain(|x| x.computer != computer);
        v.push(a.clone());
        self.write("shell-auto.json", &v)?;
        self.log(user, user, "devmode.shell.auto_on", &format!("{computer}: shell requests are approved automatically for {} h", hours.clamp(1, AUTO_MAX_HOURS)), true);
        Ok(a)
    }

    /// Back to asking each time.
    pub fn shell_auto_off(&self, policy: &Policy, user: &str, computer: &str) -> Result<(), String> {
        Self::need_admin(policy)?;
        self.auto_forget(computer);
        self.log(user, user, "devmode.shell.auto_off", &format!("{computer}: shell requests need approval again"), true);
        Ok(())
    }

    fn auto_forget(&self, computer: &str) {
        let _one_at_a_time = super::keys_lock();
        let mut v = self.shell_auto_list();
        v.retain(|x| x.computer != computer);
        let _ = self.write("shell-auto.json", &v);
    }
}

impl DevMode {
    /// A one-time power grant is used up by the action it was given for.
    pub fn power_used(&self, computer: &str) {
        // a one-time power approval ends with the restart or switch-off it was for. (It used to call shell_session_closed, which only
        // looks at shell grants: a power grant was never used up, so the computer could restart the device again without asking until
        // the grant ran out.)
        if self.shell_grant_kind(computer, "power").is_some_and(|g| g.once) {
            self.shell_drop_kind(computer, "power");
            self.log("system", "", "devmode.shell.end", &format!("{computer}: the one-time power approval was used up"), true);
        }
        self.shell_session_closed(computer);
    }
}

impl DevMode {
    /// The denial was reported to the computer: forget it.
    pub fn shell_clear_denied(&self, computer: &str) {
        let _one_at_a_time = super::keys_lock();
        let mut st = self.shell_read();
        st.denied.retain(|(c, _)| c != computer);
        let _ = self.shell_write(&st);
    }
}

impl DevMode {
    /// Has an administrator approved patching for this computer once (the approval card is shown the first time only)?
    pub fn patch_trusted(&self, computer: &str) -> bool {
        self.read::<Vec<String>>("patch-trust.json").iter().any(|c| c == computer)
    }

    /// Called with the lock held (from the approval).
    fn patch_trust(&self, computer: &str) {
        let mut v: Vec<String> = self.read("patch-trust.json");
        if !v.iter().any(|c| c == computer) {
            v.push(computer.into());
            let _ = self.write("patch-trust.json", &v);
        }
    }

    /// Revoking a computer (or switching developer mode off) forgets the approval: a new computer with the same name must be approved again.
    fn patch_untrust(&self, computer: &str) {
        let _one_at_a_time = super::keys_lock();
        let mut v: Vec<String> = self.read("patch-trust.json");
        v.retain(|c| c != computer);
        let _ = self.write("patch-trust.json", &v);
    }
}
