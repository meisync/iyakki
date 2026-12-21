//! The TRUSTED DEV COMPUTER switch (owner decision 2026-11-16: "a dev machine should have all permissions that can be approved; waiting
//! for a human wastes time"). FOR DEV AND TEST MACHINES ONLY.
//!
//! One switch per paired computer, set by an administrator ON THE DEVICE (Settings, Developer mode, or the chat tool
//! `trusted_computer`, which is a hard ask: the person taps the card on the device; a remote request never switches it on). While it is on,
//! every approval card that this computer's requests would raise is answered yes by itself:
//!
//! | approval | kind | what it opens |
//! |---|---|---|
//! | run commands | `shell` | a shell grant; a request to run as root is answered too and audited as root (KI-21301) |
//! | patch / push-apps | `patch` | the files `iyakki dev patch`, `patch apply` and `push-apps` may change (apps program, tile apps, layers) |
//! | restart / switch off | `power` | `/v1/dev/power/*` |
//!
//! The update, forward, files, config and log routes have no approval card of their own: the scope list decides them, and the mode never
//! adds a scope. Not covered, because they are not approvals: the `input:password` scope, the vault and keys, anything the scopes list does
//! not grant to the computer. A request to run as root is answered as well and audited as root (KI-21301, owner rule 2026-12-15).
//!
//! Two levels share the one store: [`TrustLevel::Everything`] (the switch above) and [`TrustLevel::Patches`] ("Patches without asking":
//! only the `patch` approval, nothing else). Off by default.
//!
//! * **Time.** `Kept` (the default offered: "keep until I switch it off"; clears developer mode's automatic switch-off like the kept restart
//!   grant, because the computer can only reach the device while developer mode is on) or 4 h / 12 h from now. A timed grant also ends with
//!   developer mode and at sign-out. A Kept grant carries `kept` in the store: sign-out, restart and the switch-off timer do not end it (KI-28700,
//!   owner 2026-12-16: it used to end at sign-out, which brought the 4 h timer back and closed the port a few hours later).
//! * **Ends.** Switching it off, removing the computer (its pairing; also pairing again under the same name), developer mode switched off
//!   by hand (forgets it) and expiry (logged). Each approval still checks the scope the computer holds, so losing a scope ends that part.
//! * **Audit.** Switching on and off, every auto-approval (scope and approval word only, never arguments) and expiry go to the developer-mode
//!   activity log. The top bar shows `DEV · TRUSTED COMPUTER <name>` ([`DevMode::trusted_banner`]).
//!
//! Stored in `devmode/trusted-computer.json`, a versioned store; unknown fields of a newer release are kept.

use iyakki_sec::policy::Policy;
use serde::{Deserialize, Serialize};

use super::scopes::Scope;
use super::{DevKey, DevMode, State};
pub use iyakki_shared::devmode_types::trusted::{TrustLevel, TrustFor, TrustedView};

pub const FILE: &str = "trusted-computer.json";

pub const TRUSTED_SPEC: iyakki_schema::Spec = iyakki_schema::Spec { name: "developer mode trusted computer", current: 1, migrations: &[iyakki_schema::Migration { to: 1, what: "stamp the first layout", run: |_| {} }] };




#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
pub struct Trusted {
    pub computer: String,
    pub by: String,
    pub since: i64,
    /// 0: kept until switched off.
    #[serde(default)]
    pub expires: i64,
    #[serde(default)]
    pub level: TrustLevel,
    #[serde(default)]
    pub uses: u32,
    /// An OS DEV pairing's "forever" lifetime (D-OSDEV-TRUST-FOREVER-1211): sign-out, restart and the automatic switch-off do not end it;
    /// only revoking the pairing, switching the trust off, or developer mode switched off by hand does.
    #[serde(default)]
    pub forever: bool,
    /// Set with "Keep until I switch it off" (KI-28700): sign-out, restart and the switch-off timer do not end it; only the person does.
    #[serde(default)]
    pub kept: bool,
    #[serde(flatten)]
    extra: iyakki_schema::Extra,
}

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
pub(super) struct TrustedFile {
    #[serde(default)]
    schema: u32,
    #[serde(default)]
    pub(super) grants: Vec<Trusted>,
    #[serde(flatten)]
    extra: iyakki_schema::Extra,
}



pub const MAX_HOURS: u32 = 24;

impl DevMode {
    pub(super) fn trusted_load(&self) -> TrustedFile {
        iyakki_schema::load_typed::<TrustedFile>(&TRUSTED_SPEC, &self.dir().join(FILE), iyakki_schema::now_secs()).1
    }

    fn trusted_save(&self, f: &TrustedFile) -> Result<(), String> {
        iyakki_schema::save_typed(&TRUSTED_SPEC, &self.dir().join(FILE), f, 0o600)
    }

    fn trusted_live(&self, f: TrustedFile) -> Vec<Trusted> {
        let now = self.now();
        let keys = self.keys();
        f.grants.into_iter().filter(|g| (g.expires == 0 || g.expires > now) && keys.iter().any(|k| k.name == g.computer)).collect()
    }

    /// The switches in force: developer mode on, the computer still paired, not expired.
    pub fn trusted_list(&self) -> Vec<TrustedView> {
        if !self.is_on() {
            return Vec::new();
        }
        self.trusted_live(self.trusted_load()).into_iter().map(|g| TrustedView { computer: g.computer, by: g.by, level: g.level, until: g.expires }).collect()
    }

    /// The switch of `computer` when it covers the approval `kind` (`shell`, `patch`, `power`).
    pub fn trusted_for(&self, computer: &str, kind: &str) -> Option<TrustedView> {
        self.trusted_list().into_iter().find(|t| t.computer == computer && t.level.covers(kind))
    }

    /// `forever`, `4h` (timed) or `session` (kept until developer mode is off or sign-out) for the grant of `computer`, if it holds one.
    pub fn trusted_lifetime(&self, computer: &str) -> Option<&'static str> {
        if !self.is_on() {
            return None;
        }
        self.trusted_live(self.trusted_load()).into_iter().find(|g| g.computer == computer).map(|g| if g.forever { "forever" } else if g.kept { "kept" } else if g.expires != 0 { "4h" } else { "session" })
    }

    pub fn trusted_active(&self, computer: &str) -> bool {
        self.trusted_list().iter().any(|t| t.computer == computer)
    }

    /// A kept switch is in force: developer mode must not switch itself off. Never calls [`DevMode::is_on`] (which asks this).
    pub(super) fn trusted_kept_valid(&self) -> bool {
        if !self.state().enabled {
            return false;
        }
        self.trusted_live(self.trusted_load()).iter().any(|g| g.expires == 0)
    }

    /// Switch on (administrators, developer mode on, the computer paired). The caller is the hard ask: the device's own screen or the
    /// chat card. Replaces an earlier setting of the same computer.
    pub fn trusted_on(&self, policy: &Policy, user: &str, computer: &str, level: TrustLevel, choice: TrustFor) -> Result<TrustedView, String> {
        Self::need_admin(policy)?;
        if !self.is_on() {
            return Err("Developer mode is off: switch it on first; the trusted-computer switch lasts as long as it does.".into());
        }
        if let TrustFor::Hours(h) = choice {
            if h == 0 || h > MAX_HOURS {
                return Err(format!("the time is 1 to {MAX_HOURS} hours"));
            }
        }
        let _one_at_a_time = super::keys_lock();
        let key = self.keys().into_iter().find(|k| k.name == computer).ok_or("that computer is not paired")?;
        if level != TrustLevel::Patches && !key.has(Scope::Shell) && !key.has(Scope::Power) && !key.has(Scope::Update) {
            return Err(format!("{computer} holds no scope that an approval could open (shell, power or update)"));
        }
        let now = self.now();
        let expires = match choice {
            TrustFor::Kept => 0,
            TrustFor::Hours(h) => now + h as i64 * 3600,
        };
        let mut f = self.trusted_load();
        let had = f.grants.iter().find(|g| g.computer == computer).cloned();
        f.grants.retain(|g| g.computer != computer);
        f.grants.push(Trusted { computer: computer.into(), by: user.into(), since: now, expires, level, uses: had.map_or(0, |g| g.uses), kept: choice == TrustFor::Kept, ..Default::default() });
        // the connection must stay for a kept switch: the time first, so a failure leaves no kept switch
        let st = self.state();
        if choice == TrustFor::Kept && st.until != 0 {
            self.write("state.json", &State { until: 0, ..st })?;
        }
        self.trusted_save(&f)?;
        if choice != TrustFor::Kept {
            self.trusted_timer_back();
        }
        let what = match choice {
            TrustFor::Kept => "until you switch it off (developer mode stays on until you switch it off)".to_string(),
            TrustFor::Hours(h) => format!("for {h} h"),
        };
        let word = match level {
            TrustLevel::Patches => "patches",
            TrustLevel::App => "the cards of app development",
            TrustLevel::Everything => "every approval",
        };
        self.log(user, user, "devmode.trusted.on", &format!("{computer}: {word} answered yes by itself {what}"), true);
        Ok(TrustedView { computer: computer.into(), by: user.into(), level, until: expires })
    }

    /// The OS DEV preset (D-OSDEV-NO-CARDS-1211): the computer that just paired holds full trust until the person switches it off, from the first moment.
    /// The caller holds the keys lock and an administrator ticked the box at the screen. The never-list is the same as a hand-made full trust. One audit
    /// line names the computer and the preset, never a key or a code.
    pub(super) fn trusted_os_dev_locked(&self, k: &DevKey, lifetime: &str) {
        if !k.has(Scope::Shell) && !k.has(Scope::Power) && !k.has(Scope::Update) {
            self.log(&k.name, &k.account, "devmode.trusted.on", &format!("{}: OS DEV preset, full trust not given: no scope an approval could open", k.name), false);
            return;
        }
        if lifetime == iyakki_shared::devmode_types::LIFETIME_NONE {
            // D-DEVPAIR-TRUST-1212: the person unticked "Trusted dev computer" on the Pair panel: every scope and ssh, approvals still ask
            self.log(&k.added_by, &k.account, "devmode.trusted.on", &format!("{}: OS DEV preset, the Trusted dev computer box was unticked: approvals still ask", k.name), false);
            return;
        }
        let now = self.now();
        let lifetime = if iyakki_shared::devmode_types::LIFETIMES.contains(&lifetime) { lifetime } else { "forever" };
        let mut f = self.trusted_load();
        f.grants.retain(|g| g.computer != k.name);
        let expires = if lifetime == "4h" { now + 4 * 3600 } else { 0 };
        f.grants.push(Trusted { computer: k.name.clone(), by: k.added_by.clone(), since: now, expires, level: TrustLevel::Everything, forever: lifetime == "forever", ..Default::default() });
        let st = self.state();
        if expires == 0 && st.until != 0 {
            let _ = self.write("state.json", &State { until: 0, ..st });
        }
        match self.trusted_save(&f) {
            Ok(()) => {
                let what = match lifetime {
                    "forever" => "full trust forever: it survives sign-out and restart and developer mode's automatic switch-off, and ends only when you revoke the pairing or switch full trust off",
                    "4h" => "full trust for 4 h (it also ends at sign-out and with developer mode)",
                    _ => "full trust until you switch it off or sign out (developer mode stays on until you switch it off)",
                };
                self.log(&k.added_by, &k.account, "devmode.trusted.on", &format!("{}: OS DEV preset, {what} (lifetime {lifetime})", k.name), true)
            }
            Err(e) => self.log(&k.added_by, &k.account, "devmode.trusted.on", &format!("{}: OS DEV preset, full trust could not be saved: {e}", k.name), false),
        }
    }

    pub fn trusted_off(&self, policy: &Policy, user: &str, computer: &str) -> Result<(), String> {
        Self::need_admin(policy)?;
        let lifetime = self.trusted_lifetime(computer);
        if self.trusted_forget(computer) {
            self.log(user, user, "devmode.trusted.off", &format!("{computer}: approvals are asked again{}", lifetime.map_or(String::new(), |l| format!(" (lifetime {l} ended)"))), true);
            self.ssh_close_for(computer, "full trust switched off");
        }
        Ok(())
    }

    /// The person signed out: the full-trust and app-trust switches end with the session (D-DEV-TRUST-1). "Patches without asking" is not one of them.
    /// Returns how many ended; each one is logged by name.
    pub fn trusted_end_at_sign_out(&self, user: &str) -> usize {
        // a forever grant (and the ssh of its computer) is not an end of this sign-out
        let forever: Vec<String> = self.trusted_load().grants.into_iter().filter(|g| g.forever || g.kept).map(|g| g.computer).collect();
        match self.ssh_status() {
            Some(s) if forever.contains(&s.computer) => {}
            _ => self.ssh_close("sign-out"),
        }
        let _one_at_a_time = super::keys_lock();
        let mut f = self.trusted_load();
        let (end, keep): (Vec<_>, Vec<_>) = f.grants.drain(..).partition(|g| g.level != TrustLevel::Patches && !g.forever && !g.kept);
        if end.is_empty() {
            f.grants = keep;
            return 0;
        }
        f.grants = keep;
        let _ = self.trusted_save(&f);
        for g in &end {
            self.log(user, user, "devmode.trusted.off", &format!("{}: the trusted-computer switch ended at sign-out", g.computer), true);
        }
        self.trusted_timer_back();
        end.len()
    }

    /// Removes the switch of `computer` (pairing removed, switched off). True when there was one.
    pub(super) fn trusted_forget(&self, computer: &str) -> bool {
        let _one_at_a_time = super::keys_lock();
        self.trusted_forget_locked(computer)
    }

    /// The same with the keys lock already held.
    pub(super) fn trusted_forget_locked(&self, computer: &str) -> bool {
        let mut f = self.trusted_load();
        let n = f.grants.len();
        f.grants.retain(|g| g.computer != computer);
        if f.grants.len() == n {
            return false;
        }
        let _ = self.trusted_save(&f);
        self.trusted_timer_back();
        true
    }

    /// Called with the keys lock held (developer mode switched off).
    pub(super) fn trusted_forget_all(&self) {
        let _ = std::fs::remove_file(self.dir().join(FILE));
    }

    /// No kept switch (and no kept restart grant) is left while developer mode is on: the default switch-off time comes back.
    fn trusted_timer_back(&self) {
        if !self.trusted_kept_valid() && !self.restart_persist_valid() {
            self.restart_restore_timer();
        }
    }

    /// An approval of `kind` was answered by the switch: one audit line (names only: the scope and the approval word, never arguments).
    pub fn trusted_note_use(&self, computer: &str, kind: &str, word: &str) {
        let _one_at_a_time = super::keys_lock();
        self.trusted_note_use_locked(computer, kind, word);
    }

    /// The same with the keys lock already held.
    pub(super) fn trusted_note_use_locked(&self, computer: &str, kind: &str, word: &str) {
        let mut f = self.trusted_load();
        if let Some(g) = f.grants.iter_mut().find(|g| g.computer == computer) {
            g.uses = g.uses.saturating_add(1);
            let _ = self.trusted_save(&f);
        }
        self.log(computer, "", "dev.trusted.auto", &format!("{kind} approval answered yes by the trusted-computer switch ({word})"), true);
    }

    /// The top-bar line: `TRUSTED COMPUTER laptop` (the bar shows `DEV · TRUSTED COMPUTER laptop`); only the patch level says `PATCHES
    /// WITHOUT ASKING`. Expired switches are swept (and logged) here.
    /// The top-bar banner: the trusted computers, and `· SECRET CARDS OFF` while the dev-image secret-class switch is on (F-DEV-35).
    pub fn trusted_banner(&self) -> Option<String> {
        let b = self.trusted_banner_base()?;
        Some(if self.secret_class_on() { format!("{b} · NO CARDS FOR SECRET-CLASS ACTIONS") } else { b })
    }

    fn trusted_banner_base(&self) -> Option<String> {
        if !self.state().enabled {
            return None;
        }
        self.trusted_sweep();
        let l = self.trusted_list();
        let forever: Vec<String> = self.trusted_load().grants.into_iter().filter(|g| g.forever).map(|g| g.computer).collect();
        let names = |lv: TrustLevel| l.iter().filter(|t| t.level == lv).map(|t| if forever.contains(&t.computer) { format!("{} (forever)", t.computer) } else { t.computer.clone() }).collect::<Vec<_>>();
        let (all, patch, app) = (names(TrustLevel::Everything), names(TrustLevel::Patches), names(TrustLevel::App));
        if !all.is_empty() {
            Some(format!("TRUSTED COMPUTER {}", all.join(", ")))
        } else if !app.is_empty() {
            Some(format!("APP TRUSTED {}", app.join(", ")))
        } else if !patch.is_empty() {
            Some(format!("PATCHES WITHOUT ASKING {}", patch.join(", ")))
        } else {
            None
        }
    }

    fn trusted_sweep(&self) {
        let now = self.now();
        let f = self.trusted_load();
        if !f.grants.iter().any(|g| g.expires != 0 && g.expires <= now) {
            return;
        }
        let _one_at_a_time = super::keys_lock();
        let mut f = self.trusted_load();
        let gone: Vec<String> = f.grants.iter().filter(|g| g.expires != 0 && g.expires <= now).map(|g| g.computer.clone()).collect();
        f.grants.retain(|g| g.expires == 0 || g.expires > now);
        let _ = self.trusted_save(&f);
        for c in gone {
            self.log("system", "", "devmode.trusted.expired", &format!("{c}: the trusted-computer time is over; approvals are asked again"), true);
        }
    }

    /// The soonest moment a timed trusted-computer switch ends (0: none ends by itself: kept switches, or none). The doctor warns before it.
    pub fn soonest_grant_end(&self) -> i64 {
        if !self.is_on() {
            return 0;
        }
        self.trusted_live(self.trusted_load()).into_iter().map(|g| g.expires).filter(|e| *e > 0).min().unwrap_or(0)
    }

    /// The computers whose full or app trust is kept until switched off (no time, in force): the ones whose address the firewall follows.
    pub(super) fn trusted_kept_names(&self) -> Vec<String> {
        if !self.state().enabled {
            return Vec::new();
        }
        self.trusted_live(self.trusted_load()).into_iter().filter(|g| g.expires == 0 && g.level != TrustLevel::Patches).map(|g| g.computer).collect()
    }

    /// One line for the status text of the device.
    pub fn trusted_status_line(&self) -> Option<String> {
        let l = self.trusted_list();
        if l.is_empty() {
            return None;
        }
        Some(l.iter().map(|t| format!("{} {}", match t.level { TrustLevel::Patches => "patches without asking:", TrustLevel::App => "APP TRUSTED:", TrustLevel::Everything => "TRUSTED COMPUTER:" }, if t.kept() { format!("{} (until switched off{})", t.computer, if self.trusted_lifetime(&t.computer) == Some("forever") { ", forever" } else { "" }) } else { format!("{} (until {})", t.computer, super::stamp(t.until)) })).collect::<Vec<_>>().join("; "))
    }
}
