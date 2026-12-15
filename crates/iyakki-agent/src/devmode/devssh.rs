//! ssh for a computer paired with the OS DEV preset (D-OSDEV-NO-CARDS-1211): the pairing's own public key becomes the ONLY authorized key and
//! Dropbear (already in the image, the same server the diagnostics boot option uses) listens on one private address, key login only, no root.
//! It runs only while developer mode is on and the pairing exists: revoking, switching developer mode off, the timer and sign-out stop it and
//! delete the key file. The key is never invented here and no private key is ever read.
//!
//! The key belongs to the account (KI-8481): it is written to `<home of that account>/.ssh/authorized_keys` (the home the account's commands run in,
//! `shellexec::identity`), and Dropbear runs without a shared `-D` folder, so it looks only in the home of the user who logs in: no other account finds
//! the key. A file that is already there is never overwritten and never removed (ours starts with a marker line). Root never gets ssh.
//!
//! The service start is a [`SshRunner`] so tests put a fake in; [`DropbearRunner`] is the real one (unproven on a device, KI-8480).

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use super::{is_local_ip, DevKey, DevMode};

/// Who ssh is open for now (`ssh.json`).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct SshOpen {
    pub computer: String,
    pub account: String,
    pub since: i64,
}

/// Where a login for an account lands: the system user, its home, and the numbers to give the key file to (None: this process is not root).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SshTarget {
    pub user: String,
    pub home: PathBuf,
    pub uid: Option<u32>,
    pub gid: Option<u32>,
}

/// Starts and stops the ssh server (the key file is already in place).
pub trait SshRunner: Send + Sync {
    fn start(&self, target: &SshTarget) -> Result<(), String>;
    fn stop(&self);
}

/// How an account is turned into a login target (the real one reads `/etc/passwd`; tests give their own).
pub type Homes = std::sync::Arc<dyn Fn(&str) -> Result<SshTarget, String> + Send + Sync>;

/// The line that starts every key file this module writes; only a file that starts with it is ever replaced or removed.
pub const MARKER: &str = "# iyakki developer mode: ssh key of a computer paired with OS DEV (removed when the pairing, developer mode or the sign-in ends)";

/// The real [`Homes`]: the identity the account's commands run as. Root and an account that is root on this device are refused.
pub fn real_homes(account: &str) -> Result<SshTarget, String> {
    if account == "root" || !iyakki_sec::policy::valid_username(account) {
        return Err("ssh is never opened for root or for a name that is not an account".into());
    }
    let passwd = std::fs::read_to_string("/etc/passwd").unwrap_or_default();
    let home = crate::scope::user_home(account);
    // SAFETY: geteuid has no arguments and cannot fail.
    let euid = unsafe { libc::geteuid() };
    let owner = {
        use std::os::unix::fs::MetadataExt;
        std::fs::metadata(&home).ok().map(|m| (m.uid(), m.gid()))
    };
    let id = super::shellexec::identity_with_owner(account, false, &passwd, euid, &home, owner)?;
    Ok(SshTarget { user: id.user, home: id.home, uid: id.uid, gid: id.gid })
}

/// The OpenSSH line of an ed25519 public key given as 64 hex characters: `ssh-ed25519 <base64 of the key blob>`.
pub fn authorized_line(key_hex: &str) -> Result<String, String> {
    if key_hex.len() != 64 || !key_hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("that is not an ed25519 public key".into());
    }
    let raw: Vec<u8> = (0..32).map(|i| u8::from_str_radix(&key_hex[2 * i..2 * i + 2], 16).unwrap_or(0)).collect();
    let mut blob = Vec::new();
    for part in [b"ssh-ed25519".as_slice(), raw.as_slice()] {
        blob.extend_from_slice(&(part.len() as u32).to_be_bytes());
        blob.extend_from_slice(part);
    }
    Ok(format!("ssh-ed25519 {}", b64(&blob)))
}

pub(super) fn b64(b: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= c.len() {
                out.push(A[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// The Dropbear command line: key login only (`-s`; `-g` and `-B` absent), no root (`-w`), no forwarding (`-j`, `-k`), logs on stderr (`-E`),
/// host keys on demand (`-R`), listening on one private or link-local address only (the same address rule as the developer port). No `-D`: the keys
/// are the logging-in user's own `~/.ssh/authorized_keys`.
pub fn dropbear_args(bind: &str) -> Result<Vec<String>, String> {
    if bind.is_empty() || !is_local_ip(bind) {
        return Err(format!("{bind:?} is not a private address: ssh listens on the local network only"));
    }
    let mut v: Vec<String> = ["-s", "-w", "-j", "-k", "-E", "-R"].iter().map(|s| s.to_string()).collect();
    v.extend(["-p".into(), format!("{bind}:22")]);
    Ok(v)
}

/// The real runner: `dropbear` as a child of this process, on the first private IPv4 address `ip` reports.
#[derive(Default)]
pub struct DropbearRunner {
    child: Mutex<Option<std::process::Child>>,
}

fn lan_address() -> Option<String> {
    let out = std::process::Command::new("ip").args(["-4", "-o", "addr", "show", "scope", "global"]).output().ok()?;
    String::from_utf8_lossy(&out.stdout).lines().find_map(|l| {
        let mut it = l.split_whitespace();
        it.position(|t| t == "inet")?;
        let a = it.next()?.split('/').next()?.to_string();
        is_local_ip(&a).then_some(a)
    })
}

impl SshRunner for DropbearRunner {
    fn start(&self, _t: &SshTarget) -> Result<(), String> {
        let bind = lan_address().ok_or("no private network address to listen on")?;
        let args = dropbear_args(&bind)?;
        let mut g = self.child.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(mut c) = g.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        let c = std::process::Command::new("dropbear").args(&args).stdin(std::process::Stdio::null()).spawn().map_err(|e| format!("no sshd could be started (dropbear: {e})"))?;
        *g = Some(c);
        Ok(())
    }
    fn stop(&self) {
        if let Some(mut c) = self.child.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

fn real() -> &'static DropbearRunner {
    static R: std::sync::OnceLock<DropbearRunner> = std::sync::OnceLock::new();
    R.get_or_init(DropbearRunner::default)
}

fn key_file(t: &SshTarget) -> PathBuf {
    t.home.join(".ssh").join("authorized_keys")
}

fn ours(path: &Path) -> bool {
    std::fs::read_to_string(path).is_ok_and(|s| s.starts_with(MARKER))
}

impl DevMode {
    /// Use this runner for ssh (tests; the default is the real Dropbear one).
    pub fn with_ssh(mut self, r: std::sync::Arc<dyn SshRunner>) -> DevMode {
        self.ssh = Some(r);
        self
    }

    /// Use this to find the login target of an account (tests; the default reads the passwd file).
    pub fn with_ssh_homes(mut self, h: Homes) -> DevMode {
        self.ssh_homes = Some(h);
        self
    }

    fn ssh_run(&self) -> &dyn SshRunner {
        match &self.ssh {
            Some(r) => &**r,
            None => real(),
        }
    }

    fn ssh_target(&self, account: &str) -> Result<SshTarget, String> {
        match &self.ssh_homes {
            Some(h) => h(account),
            None => real_homes(account),
        }
    }

    /// Who ssh is open for, if it is (and the key file is still there).
    pub fn ssh_status(&self) -> Option<SshOpen> {
        let s: SshOpen = self.read("ssh.json");
        if s.computer.is_empty() {
            return None;
        }
        let t = self.ssh_target(&s.account).ok()?;
        ours(&key_file(&t)).then_some(s)
    }

    /// Write the one key file of `k` in its account's home: the folder 0700, the file 0600, given to the account when this process is root.
    /// A key file that is not ours is refused and left alone.
    fn ssh_write_key(&self, k: &DevKey, t: &SshTarget) -> Result<(), String> {
        use std::os::unix::fs::PermissionsExt;
        let line = authorized_line(&k.key)?;
        let dir = t.home.join(".ssh");
        let file = key_file(t);
        if file.symlink_metadata().is_ok() && !ours(&file) {
            return Err(format!("{} already has an authorized_keys file that developer mode did not write; it is left as it is", t.user));
        }
        if dir.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink()) {
            return Err("the .ssh folder is a link".into());
        }
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
        super::write_private(&file, format!("{MARKER}\n{line}\n").as_bytes())?;
        if let (Some(u), Some(g)) = (t.uid, t.gid) {
            let _ = std::os::unix::fs::chown(&dir, Some(u), Some(g));
            let _ = std::os::unix::fs::chown(&file, Some(u), Some(g));
        }
        Ok(())
    }

    fn ssh_remove_key(&self, account: &str) {
        if let Ok(t) = self.ssh_target(account) {
            let f = key_file(&t);
            if ours(&f) {
                let _ = std::fs::remove_file(f);
            }
        }
    }

    /// Open ssh for the key of a computer just paired with OS DEV (or back after a restart, `why`): write the one key, start the server, audit. A failure
    /// is told in the log and leaves no key file; the pairing and its trust do not depend on it.
    pub(super) fn ssh_open_for(&self, k: &DevKey, why: &str) {
        let started = self.ssh_target(&k.account).and_then(|t| {
            self.ssh_write_key(k, &t)?;
            self.ssh_run().start(&t).inspect_err(|_| self.ssh_remove_key(&k.account))
        });
        match started {
            Ok(()) => {
                let _ = self.write("ssh.json", &SshOpen { computer: k.name.clone(), account: k.account.clone(), since: self.now() });
                self.log(&k.name, &k.account, "devmode.ssh.on", &format!("{}: ssh opened for its pairing key{why} (key login only, no root) while developer mode is on", k.name), true);
            }
            Err(e) => self.log(&k.name, &k.account, "devmode.ssh.on", &format!("{}: ssh could not be opened: {e}", k.name), false),
        }
    }

    /// Stop ssh and delete the key file (idempotent). `why` goes to the audit log when ssh was open.
    pub(super) fn ssh_close(&self, why: &str) {
        let was = self.ssh_status();
        let rec: SshOpen = self.read("ssh.json");
        self.ssh_run().stop();
        if !rec.account.is_empty() {
            self.ssh_remove_key(&rec.account);
        }
        let _ = std::fs::remove_file(self.dir.join("ssh.json"));
        if let Some(s) = was {
            self.log("system", &s.account, "devmode.ssh.off", &format!("{}: ssh closed ({why})", s.computer), true);
        }
    }

    /// Close ssh when it is open for `computer` (trust switched off, so its key and server go with it at once).
    pub(super) fn ssh_close_for(&self, computer: &str, why: &str) {
        let s: SshOpen = self.read("ssh.json");
        if s.computer == computer {
            self.ssh_close(why);
        }
    }

    /// Close ssh when what it stands on is gone: developer mode off, or the pairing of that computer removed.
    pub(super) fn ssh_reconcile(&self) {
        let s: SshOpen = self.read("ssh.json");
        if !s.computer.is_empty() && (!self.state().enabled || !self.keys().iter().any(|k| k.name == s.computer)) {
            self.ssh_close("developer mode is off or the computer is no longer paired");
        }
    }

    /// The device started (or the watcher did): if ssh was open and developer mode is on and the pairing is still there with the same key and the key file
    /// is still the one we wrote, start the server again; otherwise close it and take the key away.
    pub fn ssh_resume(&self) {
        let s: SshOpen = self.read("ssh.json");
        if s.computer.is_empty() {
            return;
        }
        let key = self.keys().into_iter().find(|k| k.name == s.computer && k.account == s.account);
        let (Some(k), true) = (key, self.is_on()) else {
            self.ssh_close("developer mode is off or the computer is no longer paired");
            return;
        };
        let intact = self.ssh_target(&k.account).ok().is_some_and(|t| std::fs::read_to_string(key_file(&t)).is_ok_and(|f| f.starts_with(MARKER) && authorized_line(&k.key).is_ok_and(|l| f.lines().any(|x| x == l)) && f.lines().filter(|x| !x.starts_with('#')).count() == 1));
        if !intact {
            self.ssh_close("its key file was changed while the device was off");
            return;
        }
        let lifetime = self.trusted_lifetime(&k.name).unwrap_or("none");
        self.ssh_open_for(&k, &format!(" (again after a restart, lifetime {lifetime})"));
    }
}
