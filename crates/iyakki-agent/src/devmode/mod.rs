//! Developer mode: install, run and watch apps on this device from a developer's own computer (`iyakki dev ...`, like `adb`).
//!
//! * Off by default. Only an administrator turns it on (Settings → Developer mode, or [`set_enabled`] from the IYAKKI menu), with an
//!   optional automatic switch-off after N hours. While it is off every request is refused.
//! * A computer pairs once: the device shows a short code and its key fingerprint, the computer proves it knows the code (see
//!   [`auth`]) and its ed25519 key is kept with a name and the account it acts as. Keys are listed and revoked in Settings.
//! * Every request is signed with the paired key and travels over the device's TLS (the certificate of the web front end).
//! * What it installs goes through the STORE's own review and install ([`ops`]), labelled **Developer (local)**, never promoted;
//!   driver packs and kernel modules are refused; the account's role decides personal or shared installs as in the STORE.
//! * Every action is written to the device's activity log here (who, what, when, result) and to the system audit log.
//!
//! The listener is `iyakki_remote::devserver`; the computer's side is [`client`] and [`cli`]. See docs/DEVELOPER-MODE.md.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use iyakki_sec::policy::Policy;
use serde::{Deserialize, Serialize};
pub use iyakki_shared::devmode_types::{State, DevKey, FwWant, Activity, Pairing};

pub mod api;
pub mod apiscopes;
pub mod webclient;
pub mod api_diag;
pub mod diag;
pub mod kube;
pub mod kubeappr;
pub mod kubebuild;
pub mod kubecheck;
pub mod kubedev;
pub mod kubeload;
pub mod kubeprompt;
pub mod kubeprompttools;
pub mod kubepull;
pub mod kubereal;
pub mod kubetools;
pub mod kubew;
pub use iyakki_shared::devmode_state as state;
pub mod app;
pub mod appcards;
pub mod auth;
pub mod bootcount;
pub mod bootmount;
pub mod centre;
mod centre_facet;
pub mod facet;
pub mod cli;
pub mod cli_devices;
pub mod cli_discover;
pub mod pairings;
pub mod cli_diag;
pub mod cli_steps;
pub mod cli_kubew;
pub mod cli_work;
pub mod workread;
pub mod cli_follow;
pub mod cli_webruns;
pub mod config;
pub mod contract;
pub mod relay;
pub mod relay_link;
pub mod cli_adb;
pub mod cli_ssh;
#[cfg(test)]
mod cli_ssh_tests;
pub mod debug;
pub mod files;
pub mod grants;
pub mod restartgrant;
pub mod trusted;
pub mod devssh;
pub mod layertools;
pub mod trustedtools;
pub mod handsoff;
pub mod handsoff_facet;
pub mod handsofftools;
pub mod strategytools;
pub mod toolboxmap;
pub mod bgtools;
pub mod setup;
pub mod cli_setup;
pub mod setuptools;
pub mod wstools;
pub mod restarttools;
pub mod input;
pub mod client;
pub mod ops;
pub mod scopes;
pub mod shellexec;
pub mod ttyclient;
pub mod tunnel;
pub mod sessions;
pub mod update;
pub mod update_layers;
pub mod pack_layers;
pub mod patch;
pub mod cli_patch;
pub mod cli_push_apps;
pub mod cli_loop;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_adb;
#[cfg(test)]
mod tests_devtools;
#[cfg(test)]
mod tty_tests;
#[cfg(test)]
mod tests_restart;
#[cfg(test)]
mod tests_trusted;
#[cfg(test)]
mod tests_provider_http;
#[cfg(test)]
mod tests_devtrust;
#[cfg(test)]
mod tests_devkeep;
#[cfg(test)]
mod devssh_tests;
#[cfg(test)]
mod tests_appcards;
#[cfg(test)]
mod handsoff_tests;
#[cfg(test)]
mod toolboxmap_tests;
#[cfg(test)]
mod bgtools_tests;
#[cfg(test)]
mod setup_tests;
#[cfg(test)]
mod setuptools_tests;
#[cfg(test)]
mod wstools_tests;
#[cfg(test)]
mod strategytools_tests;
#[cfg(test)]
mod handsoff_port_tests;
#[cfg(test)]
mod tests_update;
#[cfg(test)]
mod tests_update_layers;
#[cfg(test)]
mod tests_centre;
#[cfg(test)]
mod tests_bootcount;
#[cfg(all(test, target_os = "linux"))]
mod tests_realfat;
#[cfg(test)]
mod tests_update_safety;
#[cfg(test)]
mod tests_update_faults;
#[cfg(test)]
mod tests_update_nogrub;
#[cfg(test)]
mod tests_patch;
#[cfg(test)]
mod tests_layerver;
#[cfg(test)]
mod tests_layerflags;
#[cfg(test)]
mod tests_livecore;
#[cfg(test)]
mod tests_diag;
#[cfg(test)]
mod tests_kubew;
#[cfg(test)]
mod tests_work;
#[cfg(test)]
mod tests_work_change;
#[cfg(test)]
mod tests_kubebuild;
#[cfg(test)]
mod tests_kubeload;
#[cfg(test)]
mod tests_kubepull;
#[cfg(test)]
mod tests_fw;
#[cfg(test)]
mod tests_pairing;
pub mod findbykey;
#[cfg(test)]
mod findbykey_tests;
#[cfg(test)]
mod tests_relay;

/// The "user" a developer screenshot is asked for: the shell answers it with whatever it is drawing (`*` is never in an account name).
pub use iyakki_shared::devmode::SCREEN_ANY;
/// The port the device listens on while developer mode is on.
pub use iyakki_shared::devmode_types::DEFAULT_PORT;
/// The `source` of what developer mode installs: `developer:<key name>`.
pub const SOURCE_PREFIX: &str = "developer:";
/// A pairing code is good for this long, and for this many wrong tries.
pub const PAIR_SECS: i64 = 300;
pub const PAIR_TRIES: u32 = 5;
pub const MAX_KEYS: usize = 32;
/// The longest automatic switch-off (30 days); 0 means "stays on until switched off".
pub const MAX_AUTO_OFF_HOURS: u32 = 24 * 30;
const ACTIVITY_CAP: u64 = 512 * 1024;
const APP_LOG_CAP: u64 = 256 * 1024;






/// `fwallow.json`: the addresses paired computers connected from, and what the person chose on the Developer mode page.
#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq, Eq)]
struct FwState {
    #[serde(default)]
    pair_until: i64,
    #[serde(default)]
    extra: Vec<String>,
    #[serde(default)]
    network_wide: bool,
    #[serde(default)]
    key_addrs: std::collections::BTreeMap<String, String>,
}

/// How long "Allow a computer to pair" lasts at most.
pub const FW_PAIR_SECS: i64 = 600;

/// A private, link-local or unique-local address (never a public one).
pub fn is_local_ip(s: &str) -> bool {
    match s.parse::<std::net::IpAddr>().map(|a| a.to_canonical()) {
        Ok(std::net::IpAddr::V4(a)) => a.is_private() || a.is_link_local(),
        Ok(std::net::IpAddr::V6(a)) => (a.segments()[0] & 0xfe00) == 0xfc00 || (a.segments()[0] & 0xffc0) == 0xfe80,
        Err(_) => false,
    }
}




#[derive(Serialize, Deserialize, Default)]
struct SecretClass {
    #[serde(default)]
    on: bool,
}

/// What the status and the Developer page say on a developer/test image (never on a release image).
pub const DEV_IMAGE_TRUST_NOTE: &str = "this image trusts newly paired computers by default";

/// Developer mode of the device whose data folder is given (files in `<data>/devmode`).
#[derive(Clone)]
pub struct DevMode {
    dir: PathBuf,
    data: PathBuf,
    clock: Arc<dyn Fn() -> i64 + Send + Sync>,
    /// What `iyakki dev work` reads (the core puts the real one in when it starts the listener; None: no fleet work here).
    work: Arc<Mutex<Option<Arc<dyn workread::WorkRead>>>>,
    /// What `iyakki dev work` changes (F-DEV-21; the core puts the real one in beside the reader; None: no fleet work here).
    work_act: Arc<Mutex<Option<Arc<dyn workread::WorkAct>>>>,
    /// The ssh server start (D-OSDEV-NO-CARDS-1211); None: the real Dropbear one.
    ssh: Option<Arc<dyn devssh::SshRunner>>,
    /// How an account becomes an ssh login target (None: the passwd file).
    ssh_homes: Option<devssh::Homes>,
    /// Whether this is a developer/test image (None: read `/etc/iyakki-release`); on one a new pairing is OS DEV by default (F-DEV-34).
    dev_image: Option<bool>,
}

/// Changes to the paired keys and to an open pairing happen one at a time in this process (the listener's threads and the Settings
/// page): a revoke can never be undone by a request that was being served at the same moment, and parallel guesses of a code all count.
fn keys_lock() -> std::sync::MutexGuard<'static, ()> {
    static L: Mutex<()> = Mutex::new(());
    L.lock().unwrap_or_else(|e| e.into_inner())
}

fn write_private(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp).and_then(|mut f| f.write_all(bytes)).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

fn append_capped(path: &Path, line: &str, cap: u64) {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if std::fs::metadata(path).is_ok_and(|m| m.len() > cap) {
        let _ = std::fs::rename(path, path.with_extension("1"));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).mode(0o600).open(path) {
        let _ = f.write_all(line.as_bytes());
    }
}

pub use iyakki_shared::devmode::stamp;

fn clean(s: &str, n: usize) -> String {
    s.chars().map(|c| if c.is_control() { ' ' } else { c }).take(n).collect()
}

/// A key or computer name: letters, digits, `-`, `_`, `.`, up to 40.
pub fn valid_name(n: &str) -> bool {
    !n.is_empty() && n.len() <= 40 && n.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
}

impl DevMode {
    pub fn open(data_dir: &Path) -> DevMode {
        DevMode { dir: data_dir.join("devmode"), data: data_dir.to_path_buf(), clock: Arc::new(crate::clock::now_unix), work: Arc::new(Mutex::new(None)), work_act: Arc::new(Mutex::new(None)), ssh: None, ssh_homes: None, dev_image: None }
    }

    /// Put the reader of the fleet's work in (the routes of `iyakki dev work` answer from it).
    pub fn set_work_reader(&self, r: Arc<dyn workread::WorkRead>) {
        *self.work.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
    }

    /// Put the changer of the fleet's work in (the change routes of `iyakki dev work` act through it).
    pub fn set_work_actor(&self, a: Arc<dyn workread::WorkAct>) {
        *self.work_act.lock().unwrap_or_else(|e| e.into_inner()) = Some(a);
    }

    /// The changer of the fleet's work, when the core put one in.
    pub fn work_actor(&self) -> Option<Arc<dyn workread::WorkAct>> {
        self.work_act.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// The reader of the fleet's work, when the core put one in.
    pub fn work_reader(&self) -> Option<Arc<dyn workread::WorkRead>> {
        self.work.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Say whether this is a developer/test image (tests; the core leaves it to the image's release file).
    pub fn with_dev_image(mut self, dev: bool) -> DevMode {
        self.dev_image = Some(dev);
        self
    }

    /// A developer/test image (`IMAGE_PROFILE=dev`): a newly paired computer is trusted by default (F-DEV-34). Release images: false.
    pub fn dev_image(&self) -> bool {
        self.dev_image.unwrap_or_else(iyakki_shared::relinfo::machine_is_dev_image)
    }

    /// The dev-image switch "no cards for secret-class actions" (F-DEV-35, owner 2026-12-14): off by default, a dev image only. The file is
    /// never honoured on a release image: the image profile is checked on every read.
    pub fn secret_class_on(&self) -> bool {
        self.dev_image() && self.read::<SecretClass>("secretclass.json").on
    }

    /// Switch it (administrators only; a person's tap on the device). A release image refuses. One audit line.
    pub fn set_secret_class(&self, policy: &Policy, user: &str, on: bool) -> Result<bool, String> {
        Self::need_admin(policy)?;
        if !self.dev_image() {
            return Err("this switch exists on developer images only".into());
        }
        self.write("secretclass.json", &SecretClass { on })?;
        self.log(user, user, if on { "devmode.secret_class.on" } else { "devmode.secret_class.off" }, if on { "dev image: cards for secret-class actions (vault, secrets, passwords, accounts, licences, disks, namespace delete, update keys) are answered by a full-trust computer, each use audited" } else { "dev image: secret-class actions ask a person again" }, true);
        Ok(on)
    }

    pub fn with_clock(mut self, clock: Arc<dyn Fn() -> i64 + Send + Sync>) -> DevMode {
        self.clock = clock;
        self
    }

    pub fn now(&self) -> i64 {
        (self.clock)()
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn data_dir(&self) -> &Path {
        &self.data
    }

    /// A state file of this folder. One that cannot be read is moved aside (`<file>.corrupt-<time>`, with a line for the audit log)
    /// and the defaults are used: the next write must not silently replace what was there (paired keys, the Wi-Fi grant, ...).
    fn read<T: for<'a> Deserialize<'a> + Default>(&self, f: &str) -> T {
        let p = self.dir.join(f);
        let Ok(b) = std::fs::read(&p) else { return T::default() };
        serde_json::from_slice(&b).unwrap_or_else(|e| {
            let moved = iyakki_schema::move_aside(&p, iyakki_schema::now_secs());
            iyakki_schema::report(format!("developer mode {}: damaged ({e}); {} and started with the defaults", p.display(), moved.map(|m| format!("moved to {}", m.display())).unwrap_or_else(|| "could not be moved aside".into())));
            T::default()
        })
    }

    /// Writes whole and atomically; refuses to replace a file that a newer release marked with a newer `schema`.
    fn write<T: Serialize>(&self, f: &str, v: &T) -> Result<(), String> {
        let p = self.dir.join(f);
        const SPEC: iyakki_schema::Spec = iyakki_schema::Spec { name: "developer mode state", current: 0, migrations: &[] };
        if let Some(n) = iyakki_schema::on_disk_is_newer(&SPEC, &p) {
            return Err(iyakki_schema::newer_message(&SPEC, n));
        }
        write_private(&p, &serde_json::to_vec_pretty(v).unwrap_or_default())
    }

    // ---------------------------------------------------------------------------------------- on and off

    /// The saved state, as written (see [`DevMode::is_on`] for whether it is on now).
    pub fn state(&self) -> State {
        self.read("state.json")
    }

    /// On right now. When the automatic switch-off time has passed it is switched off here (and that is logged).
    pub fn is_on(&self) -> bool {
        let st = self.state();
        if !st.enabled {
            return false;
        }
        if st.until > 0 && self.now() >= st.until {
            // a restart grant kept "until I switch it off" is not ended by the timer: the connection stays (hand-off only)
            if self.restart_persist_valid() || self.trusted_kept_valid() {
                let _ = self.write("state.json", &State { until: 0, ..st });
                self.log("system", "", "devmode.timer.kept", "the automatic switch-off was skipped: a restart grant is kept until it is switched off by hand", true);
                return true;
            }
            let _ = self.write("state.json", &State { enabled: false, ..st });
            self.cancel_pairing();
            sessions::end_all(&self.data);
            self.shell_forget_all();
            self.fw_clear();
            self.ssh_close("developer mode switched off automatically");
            self.log("system", "", "devmode.off", &format!("switched off automatically by its timer: the time was up (until {}); the port is closed and every grant ended with it", stamp(st.until)), true);
            return false;
        }
        true
    }

    fn need_admin(policy: &Policy) -> Result<(), String> {
        if policy.manage_settings { Ok(()) } else { Err("Only an administrator can change developer mode.".into()) }
    }

    /// Switch on (administrators). `hours` > 0 switches it off by itself after that long.
    pub fn enable(&self, policy: &Policy, user: &str, hours: u32) -> Result<State, String> {
        Self::need_admin(policy)?;
        if hours > MAX_AUTO_OFF_HOURS {
            return Err(format!("the automatic switch-off can be at most {MAX_AUTO_OFF_HOURS} hours away"));
        }
        let now = self.now();
        let old = self.state();
        // a kept restart grant needs the connection to stay: a switch-off time is not set while it is in force
        let hours = if old.enabled && (self.restart_persist_valid() || self.trusted_kept_valid()) { 0 } else { hours };
        let st = State { enabled: true, by: user.into(), since: now, until: if hours == 0 { 0 } else { now + hours as i64 * 3600 }, port: old.port };
        self.write("state.json", &st)?;
        self.log(user, user, "devmode.on", &if hours == 0 { "until switched off".to_string() } else { format!("for {hours} h, until {}", stamp(st.until)) }, true);
        Ok(st)
    }

    /// Push the automatic switch-off `hours` further away (administrators, on the device): from the time it would have switched off, or
    /// from now when that has passed. Refused while it is off and when it has no switch-off time ("until switched off"). The result never
    /// goes beyond [`MAX_AUTO_OFF_HOURS`] from now.
    pub fn extend(&self, policy: &Policy, user: &str, hours: u32) -> Result<State, String> {
        Self::need_admin(policy)?;
        if !self.is_on() {
            return Err("developer mode is off: switch it on first".into());
        }
        let st = self.state();
        if st.until == 0 {
            return Err("developer mode has no switch-off time (it stays on until switched off): nothing to extend".into());
        }
        let now = self.now();
        let until = (st.until.max(now) + hours as i64 * 3600).min(now + MAX_AUTO_OFF_HOURS as i64 * 3600);
        let st = State { until, ..st };
        self.write("state.json", &st)?;
        self.log(user, user, "devmode.extend", &format!("switch-off moved {hours} h further"), true);
        Ok(st)
    }

    /// Switch off (administrators). Also closes an open pairing.
    pub fn disable(&self, policy: &Policy, user: &str) -> Result<(), String> {
        Self::need_admin(policy)?;
        let st = self.state();
        self.write("state.json", &State { enabled: false, ..st })?;
        self.cancel_pairing();
        sessions::end_all(&self.data);
        self.shell_forget_all();
        self.fw_clear();
        self.ssh_close("developer mode switched off");
        self.log(user, user, "devmode.off", "switched off", true);
        Ok(())
    }

    /// Change the port the device listens on (administrators; takes effect within a few seconds).
    pub fn set_port(&self, policy: &Policy, user: &str, port: u16) -> Result<(), String> {
        Self::need_admin(policy)?;
        if port != 0 && port < 1024 {
            return Err("pick a port of 1024 or above".into());
        }
        let st = self.state();
        self.write("state.json", &State { port, ..st })?;
        self.log(user, user, "devmode.port", &format!("{}", if port == 0 { DEFAULT_PORT } else { port }), true);
        Ok(())
    }

    /// The top-bar word for the access the paired computers hold: `DEV`, `APP DEV`, `OS DEV` or `DEV · custom`, plus ` · pairing` while a
    /// code is open (owner 2026-12-08; the rule is `iyakki_shared::devmode::access`).
    pub fn access_sign(&self) -> String {
        let keys: Vec<Vec<String>> = self.keys().into_iter().map(|k| k.scopes).collect();
        let sign = iyakki_shared::devmode::access::top_label(&keys, self.pairing().is_some());
        let sign = if self.dev_image() { format!("{sign} · new computers trusted") } else { sign };
        if self.secret_class_on() { format!("{sign} · secrets without cards") } else { sign }
    }

    /// "On · 3 h left" / "On until switched off" / "Off".
    pub fn status_text(&self) -> String {
        if !self.is_on() {
            return "Off".into();
        }
        let st = self.state();
        let base = if st.until == 0 {
            format!("On (since {}, by {}) until switched off", stamp(st.since), st.by)
        } else {
            let left = (st.until - self.now()).max(0);
            format!("On (by {}), switches off in {} h {} min", st.by, left / 3600, (left % 3600) / 60)
        };
        let base = format!("{base} · {}", self.access_sign());
        let base = if self.dev_image() { format!("{base} · {DEV_IMAGE_TRUST_NOTE}") } else { base };
        match self.trusted_status_line() {
            Some(t) => format!("{base} · DEV · {t}"),
            None => base,
        }
    }

    // ---------------------------------------------------------------------------------------- pairing

    /// Open a pairing (administrators, developer mode on): a new code, good for five minutes and five tries.
    pub fn start_pairing(&self, policy: &Policy, user: &str) -> Result<Pairing, String> {
        self.start_pairing_as(policy, user, user)
    }

    /// Open a pairing whose computer will act as `account` (an existing account of this device; its role decides what it may do).
    pub fn start_pairing_as(&self, policy: &Policy, user: &str, account: &str) -> Result<Pairing, String> {
        Self::need_admin(policy)?;
        if !iyakki_sec::policy::valid_username(account) {
            return Err(format!("{account:?} is not an account name"));
        }
        if !self.is_on() {
            return Err("Switch developer mode on first.".into());
        }
        if self.keys().len() >= MAX_KEYS {
            return Err(format!("{MAX_KEYS} computers are paired already: revoke one first"));
        }
        let p = Pairing { code: auth::new_code()?, expires: self.now() + PAIR_SECS, account: account.into(), tries: 0, by: Some(user.into()), scopes: scopes::default_scopes(), os_dev: self.dev_image(), lifetime: iyakki_shared::devmode_types::default_lifetime() };
        self.fw_consume_pair();
        self.write("pairing.json", &p)?;
        self.log(user, account, "devmode.pair.open", &format!("a pairing code is on the screen (the computer will act as {account})"), true);
        Ok(p)
    }

    /// The pairing that is open, if any.
    pub fn pairing(&self) -> Option<Pairing> {
        let p: Option<Pairing> = std::fs::read(self.dir.join("pairing.json")).ok().and_then(|b| serde_json::from_slice(&b).ok());
        p.filter(|p| p.expires > self.now() && p.tries < PAIR_TRIES)
    }

    pub fn cancel_pairing(&self) {
        let _ = std::fs::remove_file(self.dir.join("pairing.json"));
        self.fw_consume_pair();
    }

    /// The firewall request of a pairing is used up when that pairing ends (completed, cancelled) or a new one opens.
    fn fw_consume_pair(&self) {
        let f = self.fw_state();
        if f.pair_until != 0 {
            let _ = self.write("fwallow.json", &FwState { pair_until: 0, ..f });
        }
    }

    /// A computer sent its key and its proof of the code. `fp` is this device's certificate fingerprint. On success the key is kept and
    /// the device's answer (for the computer to check) is returned; a wrong proof uses up one of the five tries.
    pub fn complete_pairing(&self, fp: &str, name: &str, key_hex: &str, proof: &str) -> Result<(DevKey, String), String> {
        let _one_at_a_time = keys_lock();
        if !self.is_on() {
            return Err("developer mode is off on this device".into());
        }
        let Some(mut p) = self.pairing() else {
            self.log("?", "", "devmode.pair", &format!("refused {name:?}: no pairing code is open"), false);
            return Err("no pairing code is open on the device: choose Pair a computer in Settings, Developer mode".into());
        };
        let name = name.trim();
        if !valid_name(name) {
            return Err("the computer's name: letters, digits, - _ . (at most 40)".into());
        }
        let key_hex = key_hex.to_ascii_lowercase();
        if !auth::valid_key_hex(&key_hex) {
            return Err("that is not an ed25519 public key".into());
        }
        let pk = auth::pair_key(&p.code, fp)?;
        let want = auth::pair_proof(&pk, fp, &key_hex, name);
        if !auth::same(want.as_bytes(), proof.to_ascii_lowercase().as_bytes()) {
            p.tries += 1;
            let left = PAIR_TRIES.saturating_sub(p.tries);
            if left == 0 {
                self.cancel_pairing();
            } else {
                let _ = self.write("pairing.json", &p);
            }
            self.log("?", "", "devmode.pair", &format!("refused {name:?}: wrong code ({left} tries left)"), false);
            return Err(if left == 0 { "wrong code: that was the last try, open a new pairing on the device".into() } else { format!("wrong code ({left} tries left)") });
        }
        let mut keys = self.keys();
        let replaced = keys.iter().any(|k| k.name == name);
        keys.retain(|k| k.key != key_hex && k.name != name);
        // D-OSDEV-ALL-DIAG-1211: an OS DEV pairing holds every scope the engine knows (every diagnostic one included), whatever the panel ticked
        let scopes = if p.os_dev { scopes::Scope::ALL.iter().map(|s| s.id().to_string()).collect() } else { p.scopes.clone() };
        let k = DevKey { name: name.into(), key: key_hex.clone(), account: p.account.clone(), added: self.now(), added_by: p.by.clone().unwrap_or_else(|| p.account.clone()), last_used: 0, scopes };
        keys.push(k.clone());
        self.write("keys.json", &keys)?;
        self.cancel_pairing();
        if replaced {
            // pairing again under the same name is a new key: the old computer's trusted switch ends with the old pairing, and a restart
            // grant that the new scopes no longer allow is told in the log instead of vanishing quietly
            if self.trusted_forget_locked(name) {
                self.log("system", "", "devmode.trusted.off", &format!("{name}: paired again, the trusted-computer switch ended with the old pairing"), true);
            }
            if !k.has(scopes::Scope::Power) && self.restart_load_has(name) {
                self.log("system", "", "devmode.restart.grant_ended", &format!("{name}: paired again without the power scope, so its restart grant no longer applies (grant the power scope and tick it again)"), true);
            }
        }
        self.log(name, &k.account, "devmode.pair", &format!("paired key {} with scopes: {}", k.short(), k.scope_text()), true);
        if p.os_dev {
            // D-OSDEV-NO-CARDS-1211: the OS DEV box was ticked by an administrator at the screen before this code was typed
            self.trusted_os_dev_locked(&k, &p.lifetime);
            if self.dev_image() && p.lifetime != iyakki_shared::devmode_types::LIFETIME_NONE {
                self.log(&k.added_by, &k.account, "devmode.trusted.on", &format!("{}: dev image default, full trust", k.name), true);
            }
            self.ssh_open_for(&k, "");
        }
        Ok((k, auth::pair_answer(&pk, fp, &key_hex)))
    }

    // ---------------------------------------------------------------------------------------- keys

    pub fn keys(&self) -> Vec<DevKey> {
        self.read("keys.json")
    }

    pub fn find_key(&self, key_hex: &str) -> Option<DevKey> {
        self.keys().into_iter().find(|k| k.key == key_hex)
    }

    /// Note that a key was used (at most once a minute, so `logs --follow` does not rewrite the file every second).
    pub fn touch_key(&self, key_hex: &str) {
        let _one_at_a_time = keys_lock();
        let mut keys = self.keys();
        let now = self.now();
        if let Some(k) = keys.iter_mut().find(|k| k.key == key_hex && now - k.last_used >= 60) {
            k.last_used = now;
            let _ = self.write("keys.json", &keys);
        }
    }

    // ---------------------------------------------------------------------------------------- the firewall

    /// What the firewall needs from developer mode right now (the firewall side is `iyakki_fw::devrules`).
    pub fn fw_want(&self) -> FwWant {
        let on = self.is_on();
        let st = self.state();
        let f = self.fw_state();
        let keys = self.keys();
        let mut peers: Vec<String> = f.key_addrs.iter().filter(|(k, _)| keys.iter().any(|x| &x.key == *k)).map(|(_, a)| a.clone()).collect();
        // a computer the person kept trusted may get a new address from the router: its whole /24 is allowed (KI-28700)
        let kept: Vec<String> = self.trusted_kept_names();
        let mut wide: Vec<String> = f.key_addrs.iter().filter(|(k, _)| keys.iter().any(|x| &x.key == *k && kept.contains(&x.name))).map(|(_, a)| a.clone()).filter(|a| is_local_ip(a)).collect();
        wide.sort();
        wide.dedup();
        peers.extend(f.extra.iter().cloned());
        peers.retain(|p| is_local_ip(p));
        peers.sort();
        peers.dedup();
        // the pairing request only counts while the pairing it was made for is open (a pairing that completed or ran out consumes it)
        let pair_until = if f.pair_until > self.now() && self.pairing().is_some() { f.pair_until } else { 0 };
        FwWant { on, until: st.until, port: st.port(), peers, pair_until, network_wide: f.network_wide, ssh: on && self.ssh_status().is_some(), wide }
    }

    fn fw_state(&self) -> FwState {
        self.read("fwallow.json")
    }

    /// Developer mode went off (or the device started): nothing the firewall was asked for survives.
    pub fn fw_clear(&self) {
        let f = self.fw_state();
        let _ = self.write("fwallow.json", &FwState { key_addrs: f.key_addrs, ..Default::default() });
    }

    /// The device started: a pairing request from before does not count (the other choices stay while developer mode is on).
    pub fn fw_start_reset(&self) {
        let f = self.fw_state();
        if f.pair_until != 0 {
            let _ = self.write("fwallow.json", &FwState { pair_until: 0, ..f });
        }
        if !self.is_on() {
            self.fw_clear();
        }
    }

    /// Remember the address a paired computer connected from (private addresses only; it is what the firewall rule is made for).
    pub fn note_key_addr(&self, key_hex: &str, addr: &str) {
        if !is_local_ip(addr) {
            return;
        }
        let mut f = self.fw_state();
        if f.key_addrs.get(key_hex).map(String::as_str) != Some(addr) {
            let old = f.key_addrs.insert(key_hex.to_string(), addr.to_string());
            let _ = self.write("fwallow.json", &f);
            let name = self.find_key(key_hex).map_or_else(|| "?".to_string(), |k| k.name);
            self.log("system", "", "devmode.addr.changed", &format!("{name} now connects from {addr}{}", old.map_or(" (first sight)".to_string(), |o| format!(" (was {o}); the firewall rule follows within seconds"))), true);
        }
    }

    /// "Allow a computer to pair": for ten minutes (or until the first pairing) the firewall lets the local network reach the developer port.
    pub fn allow_pairing_through_firewall(&self, policy: &Policy, user: &str) -> Result<i64, String> {
        Self::need_admin(policy)?;
        if !self.is_on() {
            return Err("Switch developer mode on first.".into());
        }
        if self.pairing().is_none() {
            return Err("Open a pairing first (the code on the screen), then allow the computer.".into());
        }
        let until = self.now() + crate::devmode::FW_PAIR_SECS;
        let f = self.fw_state();
        self.write("fwallow.json", &FwState { pair_until: until, ..f })?;
        self.log(user, user, "devmode.firewall.request", "the firewall may let the local network reach the developer port for ten minutes or until a computer has paired", true);
        Ok(until)
    }

    /// "Allow" on the hint: a computer at this private address may reach the developer port while developer mode is on.
    pub fn allow_peer(&self, policy: &Policy, user: &str, addr: &str) -> Result<(), String> {
        Self::need_admin(policy)?;
        if !is_local_ip(addr) {
            return Err(format!("{addr} is not an address of the local network: the firewall is never opened to the internet for developer mode"));
        }
        let mut f = self.fw_state();
        if !f.extra.iter().any(|a| a == addr) && f.extra.len() < 8 {
            f.extra.push(addr.to_string());
        }
        self.write("fwallow.json", &f)?;
        self.log(user, user, "devmode.firewall.request", &format!("the firewall may let {addr} reach the developer port while developer mode is on"), true);
        Ok(())
    }

    /// Opt-in "Allow paired computers on this network": the rule covers the whole /24 of each paired computer (only paired keys can act).
    pub fn set_network_wide(&self, policy: &Policy, user: &str, on: bool) -> Result<(), String> {
        Self::need_admin(policy)?;
        let f = self.fw_state();
        self.write("fwallow.json", &FwState { network_wide: on, ..f })?;
        self.log(user, user, "devmode.firewall.network", if on { "whole network of the paired computers" } else { "only the address of each paired computer" }, true);
        Ok(())
    }

    pub fn network_wide(&self) -> bool {
        self.fw_state().network_wide
    }

    /// Take a computer's key away (administrators): by name or by key. Its next request is refused.
    pub fn revoke(&self, policy: &Policy, user: &str, name_or_key: &str) -> Result<DevKey, String> {
        Self::need_admin(policy)?;
        let forever_before;
        let k = {
            let _one_at_a_time = keys_lock();
            let mut keys = self.keys();
            let pos = keys.iter().position(|k| k.name == name_or_key || k.key == name_or_key.to_ascii_lowercase()).ok_or_else(|| format!("no paired computer called {name_or_key}"))?;
            let k = keys.remove(pos);
            forever_before = self.trusted_lifetime(&k.name) == Some("forever");
            self.write("keys.json", &keys)?;
            k
        };
        self.log(user, user, "devmode.revoke", &format!("{} ({}){}", k.name, k.short(), if forever_before { ", its forever full trust and ssh ended with it (lifetime forever)" } else { "" }), true);
        sessions::end_computer(&self.data, &k.name);
        self.shell_forget(&k.name);
        // the grants kept under this name go too, or a new computer paired under the same name would inherit them
        self.api_forget(&k.name);
        self.core_forget(&k.name);
        // a developer namespace of this computer is deleted after an approval on the screen, and meanwhile nobody uses it
        self.kube_on_unpair(&k);
        self.ssh_reconcile();
        Ok(k)
    }

    // ---------------------------------------------------------------------------------------- activity

    /// Record one action (who, what, result). Never holds a secret.
    pub fn log(&self, who: &str, account: &str, action: &str, detail: &str, ok: bool) {
        let a = Activity { time: self.now(), who: clean(who, 40), account: clean(account, 40), action: clean(action, 40), detail: clean(detail, 300), ok };
        append_capped(&self.dir.join("activity.log"), &format!("{}\n", serde_json::to_string(&a).unwrap_or_default()), ACTIVITY_CAP);
    }

    /// The newest `n` lines that are changes of developer access (`devmode.*`: on and off and why, the port, grants and their end, keys and
    /// scopes, pairing windows, firewall changes, addresses, refusals with their reason word), newest first. The same file as [`DevMode::activity`]
    /// (`activity.log`, on the data volume, at most 2 x 512 KB); an app install or a log read is not among them.
    pub fn access_log(&self, n: usize) -> Vec<Activity> {
        self.activity(ACTIVITY_CAP as usize / 40).into_iter().filter(|a| a.action.starts_with("devmode.")).take(n).collect()
    }

    /// The developer port was opened or closed by the watcher, and why (a reason from a fixed list of words, never a secret).
    pub fn note_listener(&self, open: bool, why: &str) {
        self.log("system", "", if open { "devmode.port.open" } else { "devmode.port.closed" }, why, true);
    }

    /// The process started: what developer mode looked like at that moment (the first line after a restart).
    pub fn note_boot(&self) {
        let st = self.state();
        let until = if st.until == 0 { "no switch-off time".to_string() } else { format!("until {}", stamp(st.until)) };
        let on = if st.enabled { "on" } else { "off" };
        self.log("system", "", "devmode.boot", &format!("started: developer mode {on}, {until}, {} paired, {} trusted, {} restart grant(s), clock {}", self.keys().len(), self.trusted_load().grants.len(), self.restart_load().grants.len(), stamp(self.now())), true);
    }

    /// The wall clock stepped by `secs` against the monotonic one (a suspend, a time server setting a clock that had no battery): a step of
    /// two minutes or more is logged, because every timer of developer mode and every signature check reads this clock.
    pub fn note_clock_step(&self, secs: i64) {
        if secs.abs() >= auth::SKEW_SECS {
            self.log("system", "", "devmode.clock.step", &format!("the clock moved {secs} s at once (suspend or time server); switch-off times and request signatures follow it"), true);
        }
    }

    /// The newest `n` actions, newest first.
    pub fn activity(&self, n: usize) -> Vec<Activity> {
        let mut v: Vec<Activity> = Vec::new();
        for f in [self.dir.join("activity.log"), self.dir.join("activity.1")] {
            let text = std::fs::read_to_string(&f).unwrap_or_default();
            v.extend(text.lines().rev().filter_map(|l| serde_json::from_str(l).ok()));
            if v.len() >= n {
                break;
            }
        }
        v.truncate(n);
        v
    }

    // ---------------------------------------------------------------------------------------- app logs

    fn app_log_path(&self, app: &str) -> Option<PathBuf> {
        crate::skills::valid_skill_name(app).then(|| self.dir.join("logs").join(format!("{app}.log")))
    }

    /// Add a line to an app's log (installs, removals, the page's console when it runs on the screen).
    pub fn app_log(&self, app: &str, line: &str) {
        if let Some(p) = self.app_log_path(app) {
            append_capped(&p, &format!("{} {}\n", stamp(self.now()), clean(line, 2000)), APP_LOG_CAP);
        }
    }

    /// The log of an app from byte `since` on, at most 64 KiB, and where to continue. A log that was rotated starts again at 0.
    pub fn read_app_log(&self, app: &str, since: u64) -> (String, u64) {
        let Some(p) = self.app_log_path(app) else { return (String::new(), 0) };
        let Ok(b) = std::fs::read(&p) else { return (String::new(), 0) };
        let len = b.len() as u64;
        let from = if since > len { 0 } else { since };
        let to = (from + 64 * 1024).min(len);
        (String::from_utf8_lossy(&b[from as usize..to as usize]).into_owned(), to)
    }
}

// -------------------------------------------------------------------------------------------- hand-offs to the shell

#[derive(Default)]
struct Handoff {
    open: HashMap<PathBuf, Vec<String>>,
    reload: HashMap<(PathBuf, String), u64>,
}

fn handoff() -> &'static Mutex<Handoff> {
    static H: OnceLock<Mutex<Handoff>> = OnceLock::new();
    H.get_or_init(Default::default)
}

/// `iyakki dev run <id>`: ask the shell of this data folder to open the app on its screen.
pub fn request_open(data_dir: &Path, name: &str) {
    if let Ok(mut h) = handoff().lock() {
        let q = h.open.entry(data_dir.to_path_buf()).or_default();
        q.retain(|n| n != name);
        q.push(name.to_string());
        q.truncate(8);
    }
}

/// The shell side: the apps it was asked to open.
pub fn take_open(data_dir: &Path) -> Vec<String> {
    handoff().lock().ok().and_then(|mut h| h.open.remove(data_dir)).unwrap_or_default()
}

/// A new build of `name` was installed: an open copy of it reloads (live reload of `iyakki dev push --watch`).
pub fn bump_reload(data_dir: &Path, name: &str) {
    if let Ok(mut h) = handoff().lock() {
        *h.reload.entry((data_dir.to_path_buf(), name.to_string())).or_default() += 1;
    }
}

/// A number that changes each time a new build of `name` is installed.
pub fn reload_stamp(data_dir: &Path, name: &str) -> u64 {
    handoff().lock().ok().and_then(|h| h.reload.get(&(data_dir.to_path_buf(), name.to_string())).copied()).unwrap_or(0)
}

// -------------------------------------------------------------------------------------------- for the IYAKKI menu and the top bar

/// The folder of the device's TLS certificate (shared with the web front end).
pub fn tls_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("tls")
}

/// The SHA-256 fingerprint of the device's certificate (`AB:CD:...`), as computers see it; None until the listener first started.
pub fn cert_fingerprint(data_dir: &Path) -> Option<String> {
    let pem = std::fs::read_to_string(tls_dir(data_dir).join("cert.pem")).ok()?;
    let b64: String = pem.split("-----BEGIN CERTIFICATE-----").nth(1)?.split("-----END CERTIFICATE-----").next()?.chars().filter(|c| !c.is_whitespace()).collect();
    crate::models::b64_decode(&b64).filter(|d| !d.is_empty()).map(|d| auth::fingerprint(&d))
}

/// Is developer mode on for this data folder? (cheap: one small file)
pub fn is_on(data_dir: &Path) -> bool {
    DevMode::open(data_dir).is_on()
}

/// Switch developer mode on or off from anywhere (the IYAKKI menu): administrators only, logged. `hours` is the automatic switch-off
/// when turning on (0: never). Returns the new status in words.
pub fn set_enabled(data_dir: &Path, policy: &Policy, user: &str, on: bool, hours: u32) -> Result<String, String> {
    let d = DevMode::open(data_dir);
    if on {
        d.enable(policy, user, hours)?;
    } else {
        d.disable(policy, user)?;
    }
    Ok(d.status_text())
}

/// A short sign for the top bar while developer mode is on ("DEV" or "DEV · pairing"), None when it is off.
pub fn indicator(data_dir: &Path) -> Option<String> {
    let d = DevMode::open(data_dir);
    d.is_on().then(|| d.access_sign())
}
