//! F-SDK-9966: the core's network share of ONE folder. WHAT: [`FolderShares`] starts and stops shares of single folders of a person's home over the in-house SSH/SFTP server, each with its
//! own listener, its own port and its own jail ([`iyakki_sshfs::sftp_fs::folder_jail`]): the share shows the folder as `/` and nothing above, beside or behind a link, no hidden name, and nothing
//! can be changed unless the person ticked changes. A card in words comes at every start (protocol, folder, address, who can change files); nothing opens before the yes. The share ends on Stop, when
//! the folder (or its drive) is gone, when the server stops, and at sign-out; every step is an audit line by names. WHY: the SFTP server of Remote access serves a whole account; a folder share
//! needs a narrow one. HOW: only the person who started a share can log in, and only with a public key of their own (`sftp::user_keys`): there is no password login on a folder share, so no
//! password is handled here. The peer must be on the local network (the server's own check) and the firewall port is opened for the local networks only while shared. DLNA is the second protocol of the same switch ([`DlnaFolderLauncher`]: the in-house media server of F-MEDIA-02 started for ONE folder, read only, no sign-in, local network only).
//! HOW to remove: delete this file, `foldershare_tests.rs`, their `mod` lines, the `shares` field and the `net_share_*` lines of `impl Files for AgentCore`, and `folder_jail` in the sshfs crate.

use std::net::{IpAddr, SocketAddr, TcpListener};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use iyakki_core_api::files::{check_net_share, NetShareAsk, NetShareInfo, NetShareRequest, MAX_NET_SHARES_ASKED, MAX_NET_SHARES_RUNNING};

use crate::sftp_session::Session;
use crate::ssh_server::{self, Gate, Server};

/// The firewall door of the shares: a port is opened for the local networks while a share runs and closed when it ends. Several shares run at once, each with its own port.
pub trait SharePorts: Send + Sync {
    fn open(&self, port: u16) -> Result<(), String>;
    fn close(&self, port: u16);
    /// A range of ports at once (the passive ports of an FTPS share), first and last included. The default opens them one by one.
    fn open_range(&self, lo: u16, hi: u16) -> Result<(), String> {
        for p in lo..=hi {
            if let Err(e) = self.open(p) {
                for q in lo..p {
                    self.close(q);
                }
                return Err(e);
            }
        }
        Ok(())
    }
    fn close_range(&self, lo: u16, hi: u16) {
        for p in lo..=hi {
            self.close(p);
        }
    }
}

/// What the launcher is asked to serve.
pub struct LaunchSpec {
    /// The one person who may log in.
    pub owner: String,
    /// The real, canonical folder.
    pub folder: PathBuf,
    pub writable: bool,
    pub port: u16,
    /// The share's own random password (FTPS only; empty for the others). Never the account's.
    pub password: String,
}

/// A running server of one share.
pub trait LiveShare: Send {
    /// Who is connected now, as `account from address`.
    fn connected(&self) -> Vec<String>;
    /// False once the server has stopped (by itself or by `stop`).
    fn alive(&self) -> bool;
    /// Stop serving and release the port. Safe to call twice.
    fn stop(&mut self);
    /// Why the server stopped by itself, in words, when it did for a reason of its own (too many wrong passwords).
    fn stopped_because(&self) -> Option<String> {
        None
    }
}

/// Starts servers (the real one opens a socket; a test's opens nothing).
pub trait ShareLauncher: Send + Sync {
    /// The name or address the others connect to.
    fn host(&self) -> String;
    /// A port that is free now (offered on the card; the start binds it again).
    fn pick_port(&self) -> Result<u16, String>;
    fn start(&self, spec: &LaunchSpec) -> Result<Box<dyn LiveShare>, String>;
    /// What the card shows about the server's identity (the certificate fingerprint of an FTPS share), or why the server cannot start now. `Ok(None)` for servers with no certificate.
    fn identity(&self) -> Result<Option<String>, String> {
        Ok(None)
    }
}

/// The home folder of a person, and whether the person has a public key set up, and the audit sink (`user`, `event`, `detail`): names only, never a key or a password.
pub type HomeOf = Arc<dyn Fn(&str) -> PathBuf + Send + Sync>;
pub type HasKey = Arc<dyn Fn(&str) -> bool + Send + Sync>;
pub type AuditTo = Arc<dyn Fn(&str, &str, &str) + Send + Sync>;

struct Asked {
    protocol: &'static str,
    call: String,
    user: String,
    folder: String,
    writable: bool,
    port: u16,
}

struct Running {
    protocol: &'static str,
    id: String,
    user: String,
    folder: String,
    real: PathBuf,
    writable: bool,
    address: String,
    password: String,
    live: Box<dyn LiveShare>,
}

#[derive(Default)]
struct State {
    n: u64,
    asked: Vec<Asked>,
    running: Vec<Running>,
    /// Shares that ended since the person last looked: said once.
    ended: Vec<(String, NetShareInfo)>,
}

pub struct FolderShares {
    launcher: Arc<dyn ShareLauncher>,
    /// The media server launcher (DLNA); `None` on a core that has none.
    dlna: Option<Arc<dyn ShareLauncher>>,
    /// The FTPS server launcher (F-SDK-9986); `None` on a core that has none.
    ftps: Option<Arc<dyn ShareLauncher>>,
    home_of: HomeOf,
    has_key: HasKey,
    audit: AuditTo,
    state: Mutex<State>,
}

/// The manager of one machine: the real SFTP launcher, the firewall of the shares, the person's home and keys and the audit log of the browser state. Made once per core.
pub fn folder_shares_for(services: &Arc<crate::services::Services>) -> Arc<FolderShares> {
    let dir = services.dir().to_path_buf();
    let (svc, d2, d3) = (services.clone(), dir.clone(), dir.clone());
    let audit_svc = services.clone();
    // the server's own audit lines (a refused address, a gone folder) are written under the person who started the share
    let server_audit: AuditTo = Arc::new(move |user: &str, event: &str, detail: &str| audit_svc.browser.audit(user, event, detail));
    // ONE firewall object for both launchers: each applies the whole set of open ports, so two of them would replace each other's rules
    let fw = Arc::new(ShareFirewall::new());
    let launcher = Arc::new(SftpFolderLauncher::new(&dir, fw.clone(), server_audit.clone()));
    let dlna = Arc::new(DlnaFolderLauncher::new(&dir, fw.clone(), server_audit.clone()));
    let notice_svc = services.clone();
    let notice: FtpsNotice = Arc::new(move |user: &str, title: &str, body: &str| {
        let _ = notice_svc.notify_once(user, crate::inbox::Kind::Warning, title, body, None);
    });
    let ftps = Arc::new(FtpsFolderLauncher::new(fw, server_audit).with_cert_file(&dir.join("ftps-share.pem")).with_notice(notice));
    FolderShares::registered_with_ftps(
        launcher,
        Some(dlna),
        Some(ftps),
        Arc::new(move |user: &str| crate::scope::home_root_for_writes(user, &d2)),
        Arc::new(move |user: &str| !crate::sftp::user_keys(&d3, user).is_empty()),
        Arc::new(move |user: &str, event: &str, detail: &str| svc.browser.audit(user, event, detail)),
    )
}

/// The managers made in this process, so a sign-out reaches every one (`on_logout`).
static REGISTRY: Mutex<Vec<Weak<FolderShares>>> = Mutex::new(Vec::new());

/// Sign-out: this person's shares stop and their waiting cards are dropped, in every manager of this process.
pub fn on_logout(user: &str) {
    let all: Vec<Arc<FolderShares>> = REGISTRY.lock().unwrap_or_else(std::sync::PoisonError::into_inner).iter().filter_map(Weak::upgrade).collect();
    for m in all {
        m.end_user(user);
    }
}

fn lk<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl FolderShares {
    pub fn new(launcher: Arc<dyn ShareLauncher>, home_of: HomeOf, has_key: HasKey, audit: AuditTo) -> FolderShares {
        FolderShares { launcher, dlna: None, ftps: None, home_of, has_key, audit, state: Mutex::new(State::default()) }
    }

    /// Add the media server launcher: the DLNA protocol of the same switch.
    pub fn with_dlna(mut self, dlna: Arc<dyn ShareLauncher>) -> FolderShares {
        self.dlna = Some(dlna);
        self
    }

    /// Add the FTPS launcher: the third protocol of the same switch (F-SDK-9986).
    pub fn with_ftps(mut self, ftps: Arc<dyn ShareLauncher>) -> FolderShares {
        self.ftps = Some(ftps);
        self
    }

    /// The same, made into the `Arc` that sign-out can reach.
    pub fn registered(launcher: Arc<dyn ShareLauncher>, dlna: Option<Arc<dyn ShareLauncher>>, home_of: HomeOf, has_key: HasKey, audit: AuditTo) -> Arc<FolderShares> {
        FolderShares::registered_with_ftps(launcher, dlna, None, home_of, has_key, audit)
    }

    /// [`FolderShares::registered`] with the FTPS launcher too.
    pub fn registered_with_ftps(launcher: Arc<dyn ShareLauncher>, dlna: Option<Arc<dyn ShareLauncher>>, ftps: Option<Arc<dyn ShareLauncher>>, home_of: HomeOf, has_key: HasKey, audit: AuditTo) -> Arc<FolderShares> {
        let mut m = FolderShares::new(launcher, home_of, has_key, audit);
        m.dlna = dlna;
        m.ftps = ftps;
        let m = Arc::new(m);
        let mut g = lk(&REGISTRY);
        g.retain(|w| w.strong_count() > 0);
        g.push(Arc::downgrade(&m));
        m
    }

    fn log(&self, user: &str, event: &str, detail: &str) {
        (self.audit)(user, event, detail);
    }

    fn launcher_for(&self, protocol: &str) -> &Arc<dyn ShareLauncher> {
        match (protocol, &self.dlna, &self.ftps) {
            ("dlna", Some(d), _) => d,
            ("ftps", _, Some(f)) => f,
            _ => &self.launcher,
        }
    }

    /// The real folder of `folder` below `user`'s home: a folder, reached through no link, inside the home.
    fn real_folder(&self, user: &str, folder: &str) -> Result<PathBuf, String> {
        let home = std::fs::canonicalize((self.home_of)(user)).map_err(|_| "your home folder cannot be found".to_string())?;
        let mut p = home.clone();
        for name in folder.split('/') {
            p.push(name);
            let m = std::fs::symlink_metadata(&p).map_err(|_| format!("{folder} is not a folder you can share"))?;
            if m.file_type().is_symlink() {
                return Err("a folder reached through a link cannot be shared".into());
            }
        }
        let real = std::fs::canonicalize(&p).map_err(|_| format!("{folder} is not a folder you can share"))?;
        if !real.starts_with(&home) || real == home || !real.is_dir() {
            return Err(format!("{folder} is not a folder you can share"));
        }
        Ok(real)
    }

    /// Ask to share `req.folder`: the card in words. Nothing opens.
    pub fn ask(&self, user: &str, app: &str, req: &NetShareRequest) -> Result<NetShareAsk, String> {
        let refuse = |why: String| {
            self.log(user, "net_share.refused", &format!("{app} {} {}", req.folder, why));
            Err(why)
        };
        if let Err(e) = check_net_share(req) {
            return refuse(e);
        }
        let dlna = req.protocol == "dlna";
        let ftps = req.protocol == "ftps";
        if dlna && self.dlna.is_none() {
            return refuse("this computer has no media server for a folder share: share with SFTP".into());
        }
        if ftps && self.ftps.is_none() {
            return refuse("this computer has no FTPS server for a folder share: share with SFTP".into());
        }
        if !dlna && !ftps && !(self.has_key)(user) {
            return refuse("a folder share logs in with a public key of yours and none is set up: add one first (Settings, Remote access)".into());
        }
        let launcher = self.launcher_for(&req.protocol);
        // an FTPS share has a certificate whose fingerprint the card shows; it also needs the account sign-in to check passwords
        let fingerprint = match launcher.identity() {
            Ok(f) => f,
            Err(e) => return refuse(e),
        };
        if let Err(e) = self.real_folder(user, &req.folder) {
            return refuse(e);
        }
        let mut st = lk(&self.state);
        self.sweep(&mut st);
        if st.asked.iter().filter(|a| a.user == user).count() >= MAX_NET_SHARES_ASKED {
            drop(st);
            return refuse(format!("{MAX_NET_SHARES_ASKED} share cards are already waiting for your answer"));
        }
        let port = match launcher.pick_port() {
            Ok(p) => p,
            Err(e) => {
                drop(st);
                return refuse(e);
            }
        };
        st.n += 1;
        let call = format!("s{}", st.n);
        let address = format!("{}:{port}", launcher.host());
        let who = if req.writable {
            "Everyone who logs in with your key can read AND CHANGE the files in this folder (nothing outside it)."
        } else {
            "The share is read only: nobody can change files."
        };
        let protocol = if dlna {
            "dlna"
        } else if ftps {
            "ftps"
        } else {
            "sftp"
        };
        let card = if ftps {
            let access = if req.writable {
                "Anyone who has the share's password can read AND CHANGE the files in this folder (nothing outside it)."
            } else {
                "The share is read only: nobody can change files."
            };
            format!(
                "Share the folder \"{}\" over FTPS (FTP with encryption) at {address}? {access} The share gets a password of its own, made when you say yes and shown on the card of the running share (it is not your account password and ends with the share). Log in with your account name and that password, from this local network; the connection is encrypted and your FTP program may ask you to trust the certificate: its fingerprint is {}. Stop ends it; it also ends when the folder or its drive goes away, and when you sign out.",
                req.folder,
                fingerprint.as_deref().unwrap_or("not shown")
            )
        } else if dlna {
            format!(
                "Show the folder \"{}\" to the players on your local network (DLNA) at {address}? Every TV, phone or media player on this local network can see and play the audio and video files in it, and there is no sign-in on a media share. The share is read only: nobody can change files. Stop ends it; it also ends when the folder or its drive goes away, and when you sign out.",
                req.folder
            )
        } else {
            format!(
                "Share the folder \"{}\" over SFTP at {address}? {who} Only you can log in, with your public key, from this local network. Stop ends it; it also ends when the folder or its drive goes away, and when you sign out.",
                req.folder
            )
        };
        st.asked.push(Asked { protocol, call: call.clone(), user: user.to_string(), folder: req.folder.clone(), writable: req.writable, port });
        drop(st);
        self.log(user, "net_share.asked", &format!("{app} {protocol} {} {}", req.folder, if req.writable { "changes allowed" } else { "read only" }));
        Ok(NetShareAsk { call, card })
    }

    /// The person's answer: yes starts the share; no drops the card.
    pub fn answer(&self, user: &str, call: &str, approve: bool) -> Result<Option<NetShareInfo>, String> {
        let mut st = lk(&self.state);
        self.sweep(&mut st);
        let i = st.asked.iter().position(|a| a.call == call && a.user == user).ok_or("there is no such question waiting")?;
        let a = st.asked.remove(i);
        if !approve {
            drop(st);
            self.log(user, "net_share.denied", &format!("{} {}", a.protocol, a.folder));
            return Ok(None);
        }
        if st.running.iter().filter(|r| r.user == user).count() >= MAX_NET_SHARES_RUNNING {
            return Err(format!("at most {MAX_NET_SHARES_RUNNING} folders can be shared at once: stop one first"));
        }
        // the folder may have changed since the card: look again
        let real = self.real_folder(user, &a.folder)?;
        let password = if a.protocol == "ftps" { new_share_password() } else { String::new() };
        let live = self.launcher_for(a.protocol).start(&LaunchSpec { owner: user.to_string(), folder: real.clone(), writable: a.writable, port: a.port, password: password.clone() }).map_err(|e| format!("the share could not start: {e}"))?;
        st.n += 1;
        let id = format!("n{}", st.n);
        let address = format!("{}:{}", self.launcher_for(a.protocol).host(), a.port);
        let info = NetShareInfo { id: id.clone(), protocol: a.protocol.into(), folder: a.folder.clone(), address: address.clone(), writable: a.writable, connected: Vec::new(), running: true, note: String::new(), password: password.clone() };
        st.running.push(Running { protocol: a.protocol, id, user: user.to_string(), folder: a.folder.clone(), real, writable: a.writable, address, password, live });
        drop(st);
        self.log(user, "net_share.started", &format!("{} {} {} at {}", a.protocol, a.folder, if a.writable { "changes allowed" } else { "read only" }, info.address));
        Ok(Some(info))
    }

    /// The person's shares: those that run and, once, those that ended.
    pub fn list(&self, user: &str) -> Result<Vec<NetShareInfo>, String> {
        let mut st = lk(&self.state);
        self.sweep(&mut st);
        let mut out: Vec<NetShareInfo> = st
            .running
            .iter()
            .filter(|r| r.user == user)
            .map(|r| NetShareInfo { id: r.id.clone(), protocol: r.protocol.into(), folder: r.folder.clone(), address: r.address.clone(), writable: r.writable, connected: r.live.connected(), running: true, note: String::new(), password: r.password.clone() })
            .collect();
        let (mine, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut st.ended).into_iter().partition(|(u, _)| u == user);
        st.ended = rest;
        out.extend(mine.into_iter().map(|(_, i)| i));
        Ok(out)
    }

    /// Stop one share of this person.
    pub fn stop(&self, user: &str, id: &str) -> Result<String, String> {
        let mut st = lk(&self.state);
        self.sweep(&mut st);
        let i = st.running.iter().position(|r| r.id == id && r.user == user).ok_or("that folder is not shared")?;
        let mut r = st.running.remove(i);
        r.live.stop();
        drop(st);
        self.log(user, "net_share.stopped", &format!("{} {}", r.protocol, r.folder));
        Ok(format!("Stopped sharing {}.", r.folder))
    }

    /// The person signed out: their shares stop and their cards are dropped.
    pub fn end_user(&self, user: &str) {
        let mut st = lk(&self.state);
        st.asked.retain(|a| a.user != user);
        st.ended.retain(|(u, _)| u != user);
        let (mine, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut st.running).into_iter().partition(|r| r.user == user);
        st.running = rest;
        drop(st);
        for mut r in mine {
            r.live.stop();
            self.log(user, "net_share.signed_out", &format!("{} {}", r.protocol, r.folder));
        }
    }

    /// End every share whose folder is gone or whose server stopped; say it once.
    fn sweep(&self, st: &mut State) {
        let mut i = 0;
        while i < st.running.len() {
            let gone = !st.running[i].real.is_dir();
            if gone || !st.running[i].live.alive() {
                let mut r = st.running.remove(i);
                r.live.stop();
                let note = if gone {
                    format!("The share of {} stopped because its folder is gone (a drive may have been unplugged).", r.folder)
                } else if let Some(why) = r.live.stopped_because() {
                    format!("The share of {} stopped: {why}", r.folder)
                } else {
                    format!("The share of {} stopped because its server ended.", r.folder)
                };
                self.log(&r.user, "net_share.ended", &format!("{} {}: {}", r.protocol, r.folder, if gone { "folder gone" } else { "server ended" }));
                st.ended.push((r.user.clone(), NetShareInfo { id: r.id, protocol: r.protocol.into(), folder: r.folder, address: r.address, writable: r.writable, connected: Vec::new(), running: false, note, password: String::new() }));
            } else {
                i += 1;
            }
        }
    }
}

// ------------------------------------------------------------------ the real FTPS server (F-SDK-9986)

/// How many passive data ports an FTPS share holds (one transfer at a time per port).
pub const FTPS_PASSIVE_PORTS: u16 = 8;

/// Passive ports already given to a running or starting FTPS share in this process: two shares never get the same window.
static PASSIVE_TAKEN: Mutex<Vec<u16>> = Mutex::new(Vec::new());

/// The inbox: called with the account, a short title and the sentence (never a password). The real one is `Services::notify_once`.
pub type FtpsNotice = Arc<dyn Fn(&str, &str, &str) + Send + Sync>;

/// A new share password: 20 letters and digits (about 119 bits), from the system's random source. Never the account's.
fn new_share_password() -> String {
    use argon2::password_hash::rand_core::{OsRng, RngCore};
    const ALPHABET: &[u8] = b"abcdefghijkmnpqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut out = String::with_capacity(20);
    let mut b = [0u8; 1];
    while out.len() < 20 {
        OsRng.fill_bytes(&mut b);
        // 256 = 4 * 56 + 32: values from 224 up are dropped so every letter is equally likely
        if (b[0] as usize) < ALPHABET.len() * 4 {
            out.push(ALPHABET[b[0] as usize % ALPHABET.len()] as char);
        }
    }
    out
}

/// Compare two secrets without stopping at the first different byte.
fn ct_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let mut d = usize::from(a.len() != b.len());
    for i in 0..a.len().max(b.len()) {
        d |= usize::from(a.get(i).copied().unwrap_or(0) ^ b.get(i).copied().unwrap_or(1));
    }
    d == 0
}

/// H3: wrong share passwords counted ONCE per account for the whole process, whatever share or address they came to. Every fifth wrong one in a row locks the account's FTPS logins:
/// 30 seconds, then 60, 120 ... never more than an hour; a right login clears it. Nothing here touches the sign-in of the screen.
pub struct AccountFails {
    map: Mutex<std::collections::HashMap<String, FailState>>,
    limit: bool,
}

#[derive(Default, Clone, Copy)]
struct FailState {
    streak: u32,
    strikes: u32,
    until: i64,
}

const FAILS_PER_LOCK: u32 = 5;
const FIRST_LOCK_SECS: i64 = 30;
const MAX_LOCK_SECS: i64 = 3600;

impl Default for AccountFails {
    fn default() -> AccountFails {
        AccountFails { map: Mutex::new(std::collections::HashMap::new()), limit: true }
    }
}

static GLOBAL_FAILS: std::sync::OnceLock<Arc<AccountFails>> = std::sync::OnceLock::new();

impl AccountFails {
    /// The one counter of this process.
    pub fn global() -> Arc<AccountFails> {
        GLOBAL_FAILS.get_or_init(|| Arc::new(AccountFails::default())).clone()
    }

    /// A counter that never locks (a test about something else).
    pub fn unlimited_for_tests() -> AccountFails {
        AccountFails { map: Mutex::new(std::collections::HashMap::new()), limit: false }
    }

    pub fn blocked(&self, account: &str, now: i64) -> bool {
        lk(&self.map).get(account).is_some_and(|s| s.until > now)
    }

    /// Count one wrong password; `Some(time)` when this one locked the account until `time`.
    pub fn failed(&self, account: &str, now: i64) -> Option<i64> {
        if !self.limit {
            return None;
        }
        let mut g = lk(&self.map);
        if g.len() > 1024 && !g.contains_key(account) {
            g.retain(|_, s| s.until > now);
        }
        let s = g.entry(account.to_string()).or_default();
        s.streak += 1;
        if s.streak % FAILS_PER_LOCK != 0 {
            return None;
        }
        s.strikes = s.strikes.saturating_add(1);
        let secs = (FIRST_LOCK_SECS << (s.strikes - 1).min(7)).min(MAX_LOCK_SECS);
        s.until = now + secs;
        Some(s.until)
    }

    /// A right login: the account starts clean.
    pub fn cleared(&self, account: &str) {
        lk(&self.map).remove(account);
    }
}

/// How many wrong passwords one share takes before it stops by itself.
const MAX_WRONG_PER_SHARE: u32 = 20;

/// Takes the login of the person who started the share and the folder jail for the one folder. The password is the SHARE's own random one (never the account's): KI-6151 and H3 (security review 2026-12-09).
/// Three counters, none of which reaches the screen sign-in: one per source address (10 wrong tries, then 5 minutes blocked), one per account for the whole process ([`AccountFails`], growing lockout) and
/// one for this share (`MAX_WRONG_PER_SHARE`, then the share stops and the person is told).
pub(crate) struct FtpsGate {
    owner: String,
    folder: PathBuf,
    writable: bool,
    secret: String,
    limiter: Mutex<crate::sftp::Limiter>,
    fails: Arc<AccountFails>,
    audit: AuditTo,
    notice: Option<FtpsNotice>,
    wrong: std::sync::atomic::AtomicU32,
    max_wrong: u32,
    tripped: std::sync::atomic::AtomicBool,
}

impl FtpsGate {
    pub(crate) fn new(owner: &str, folder: &Path, writable: bool, secret: String, audit: AuditTo, fails: Arc<AccountFails>, notice: Option<FtpsNotice>) -> FtpsGate {
        FtpsGate {
            owner: owner.to_string(),
            folder: folder.to_path_buf(),
            writable,
            secret,
            limiter: Mutex::new(crate::sftp::Limiter::default()),
            fails,
            audit,
            notice,
            wrong: std::sync::atomic::AtomicU32::new(0),
            max_wrong: MAX_WRONG_PER_SHARE,
            tripped: std::sync::atomic::AtomicBool::new(false),
        }
    }

    pub(crate) fn with_max_wrong(mut self, n: u32) -> FtpsGate {
        self.max_wrong = n;
        self
    }

    /// True once the share has taken too many wrong passwords: it takes no login any more and the server ends.
    pub(crate) fn tripped(&self) -> bool {
        self.tripped.load(Ordering::SeqCst)
    }

    fn tell(&self, title: &str, body: &str) {
        if let Some(n) = &self.notice {
            n(&self.owner, title, body);
        }
    }
}

impl iyakki_sshfs::ftps_server::FtpGate for FtpsGate {
    fn login(&self, user: &str, password: &str, peer: IpAddr) -> Option<iyakki_sshfs::sftp_fs::Jail> {
        let now = crate::clock::now_unix();
        if self.tripped() || lk(&self.limiter).blocked(peer, now) || self.fails.blocked(&self.owner, now) {
            return None;
        }
        // only the person who started the share, and only with the password of THIS share
        if user != self.owner || !ct_eq(password, &self.secret) {
            lk(&self.limiter).failed(peer, now);
            let locked = if user == self.owner { self.fails.failed(&self.owner, now) } else { None };
            let n = self.wrong.fetch_add(1, Ordering::SeqCst) + 1;
            if n == 1 {
                self.tell("Wrong password on your shared folder", "Someone on the local network tried a wrong password on the FTPS share of your folder. Nothing was opened. If it was not you, stop the share.");
            }
            if locked.is_some() {
                self.tell("Shared folder logins locked for a while", "Several wrong passwords were tried on your FTPS shares, so logins to them are locked for a short time (longer if it goes on).");
            }
            if n >= self.max_wrong && !self.tripped.swap(true, Ordering::SeqCst) {
                (self.audit)(&self.owner, "ftps.share_tripped", &format!("{n} wrong passwords"));
                self.tell("Shared folder stopped", "Too many wrong passwords were tried, so the FTPS share of your folder stopped. Start it again for a new password.");
            }
            return None;
        }
        self.fails.cleared(&self.owner);
        iyakki_sshfs::sftp_fs::folder_jail(&self.folder, self.writable).ok()
    }
    fn audit(&self, event: &str, detail: &str) {
        (self.audit)(&self.owner, event, detail);
    }
    fn stop_wanted(&self) -> bool {
        self.tripped()
    }
}

/// The real FTPS launcher: the in-house server of [`iyakki_sshfs::ftps_server`] for ONE folder. The certificate is self-signed, made once and kept in one private file (mode 0600) of the core's data folder, so the fingerprint on the card survives a restart (KI-6150); its fingerprint is on the
/// card; the control port and the passive range are in the firewall for the local networks only while the share runs (owner decision D-SDK-9986).
pub struct FtpsFolderLauncher {
    fw: Arc<dyn SharePorts>,
    audit: AuditTo,
    host: Option<String>,
    loopback: bool,
    fails: Arc<AccountFails>,
    notice: Option<FtpsNotice>,
    max_wrong: u32,
    cert_file: Option<PathBuf>,
    tls: Mutex<Option<(Arc<rustls::ServerConfig>, String)>>,
}

impl FtpsFolderLauncher {
    pub fn new(fw: Arc<dyn SharePorts>, audit: AuditTo) -> FtpsFolderLauncher {
        FtpsFolderLauncher { fw, audit, host: None, loopback: false, fails: AccountFails::global(), notice: None, max_wrong: MAX_WRONG_PER_SHARE, cert_file: None, tls: Mutex::new(None) }
    }

    /// Say this host name or address on the card (tests).
    pub fn with_host(mut self, host: &str) -> FtpsFolderLauncher {
        self.host = Some(host.to_string());
        self
    }

    /// Tell the person in the inbox about wrong passwords (the real one: `Services::notify_once`).
    pub fn with_notice(mut self, f: FtpsNotice) -> FtpsFolderLauncher {
        self.notice = Some(f);
        self
    }

    /// Count wrong passwords in counters of this launcher only, not the process's (tests: shares of the same account name in parallel tests).
    pub fn with_private_counters(mut self) -> FtpsFolderLauncher {
        self.fails = Arc::new(AccountFails::default());
        self
    }

    /// Stop a share after this many wrong passwords (tests).
    pub fn with_max_wrong_for_tests(mut self, n: u32) -> FtpsFolderLauncher {
        self.max_wrong = n;
        self
    }

    /// Keep the certificate and its key in this private file (mode 0600), so the fingerprint survives a restart of the core.
    pub fn with_cert_file(mut self, path: &Path) -> FtpsFolderLauncher {
        self.cert_file = Some(path.to_path_buf());
        self
    }

    /// Tests: listen on loopback with ports no other test uses.
    pub fn on_loopback_for_tests(mut self) -> FtpsFolderLauncher {
        self.loopback = true;
        self
    }

    /// The first IPv4 address of the local network (an FTP passive answer carries IPv4 only).
    fn lan_v4(&self) -> Option<std::net::Ipv4Addr> {
        if self.loopback {
            return Some(std::net::Ipv4Addr::LOCALHOST);
        }
        match &self.host {
            Some(h) => h.parse().ok(),
            None => crate::sharedfolder::lan_addresses().iter().find_map(|a| a.parse::<std::net::Ipv4Addr>().ok()),
        }
    }

    fn tls(&self) -> Result<(Arc<rustls::ServerConfig>, String), String> {
        let mut g = lk(&self.tls);
        if let Some(t) = &*g {
            return Ok(t.clone());
        }
        let mut names = vec!["localhost".to_string(), "iyakki".to_string()];
        let host = self.host();
        if !names.contains(&host) {
            names.push(host);
        }
        let (der, key) = match self.kept_cert() {
            Some(k) => k,
            None => {
                let made = rcgen::generate_simple_self_signed(names).map_err(|e| format!("could not make a certificate: {e}"))?;
                if let Some(path) = &self.cert_file {
                    // a file that cannot be written only means the next run makes another certificate
                    let _ = write_private_file(path, format!("{}{}", made.cert.pem(), made.key_pair.serialize_pem()).as_bytes());
                }
                (made.cert.der().clone(), rustls::pki_types::PrivatePkcs8KeyDer::from(made.key_pair.serialize_der()).into())
            }
        };
        let fp = iyakki_sshfs::rf_ftp::cert_fingerprint(der.as_ref());
        let cfg = iyakki_tlsprov::server_config_builder("ftps-share").with_no_client_auth().with_single_cert(vec![der], key).map_err(|e| format!("certificate and key do not fit: {e}"))?;
        let t = (Arc::new(cfg), fp);
        *g = Some(t.clone());
        Ok(t)
    }

    /// The certificate and key of the private file, when it holds a pair that fits.
    fn kept_cert(&self) -> Option<(rustls::pki_types::CertificateDer<'static>, rustls::pki_types::PrivateKeyDer<'static>)> {
        use rustls::pki_types::pem::PemObject;
        let pem = std::fs::read(self.cert_file.as_ref()?).ok()?;
        let cert = rustls::pki_types::CertificateDer::from_pem_slice(&pem).ok()?;
        let key = rustls::pki_types::PrivateKeyDer::from_pem_slice(&pem).ok()?;
        Some((cert, key))
    }

    /// A free window of [`FTPS_PASSIVE_PORTS`] ports, taken for this share until it ends.
    fn take_window(&self) -> Result<(u16, u16), String> {
        let (from, to, ip) = if self.loopback { (29_000u16, 29_400u16, "127.0.0.1") } else { (2400u16, 2700u16, "0.0.0.0") };
        let mut taken = lk(&PASSIVE_TAKEN);
        let mut lo = from;
        while lo + FTPS_PASSIVE_PORTS <= to {
            let ports: Vec<u16> = (lo..lo + FTPS_PASSIVE_PORTS).collect();
            let free = ports.iter().all(|p| !taken.contains(p) && TcpListener::bind((ip, *p)).is_ok());
            if free {
                taken.extend(&ports);
                return Ok((lo, lo + FTPS_PASSIVE_PORTS - 1));
            }
            lo += 1;
        }
        Err("no free ports were found for the share's file transfers".into())
    }
}

/// Write a file only its owner can read: a new file is made private before any byte goes in, then moved over the old one.
fn write_private_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let tmp = path.with_extension("tmp");
    let _ = std::fs::remove_file(&tmp);
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    std::fs::rename(&tmp, path)
}

fn release_window(lo: u16, hi: u16) {
    lk(&PASSIVE_TAKEN).retain(|p| *p < lo || *p > hi);
}

impl ShareLauncher for FtpsFolderLauncher {
    fn host(&self) -> String {
        self.host.clone().or_else(|| self.lan_v4().map(|a| a.to_string())).unwrap_or_else(|| "this-computer.local".into())
    }

    fn pick_port(&self) -> Result<u16, String> {
        if self.loopback {
            return TcpListener::bind(("127.0.0.1", 0)).and_then(|l| l.local_addr()).map(|a| a.port()).map_err(|e| e.to_string());
        }
        for p in 2200..2400u16 {
            if crate::sftp::valid_port(p).is_ok() && TcpListener::bind(("0.0.0.0", p)).is_ok() {
                return Ok(p);
            }
        }
        Err("no free port was found for the share".into())
    }

    fn identity(&self) -> Result<Option<String>, String> {
        Ok(Some(self.tls()?.1))
    }

    fn start(&self, spec: &LaunchSpec) -> Result<Box<dyn LiveShare>, String> {
        if spec.password.is_empty() {
            return Err("an FTPS share needs its own password".into());
        }
        let (tls, _fp) = self.tls()?;
        let advertise = self.lan_v4().ok_or("this computer has no IPv4 address on the local network for an FTPS share")?;
        let bind_ip: IpAddr = if self.loopback { IpAddr::from([127, 0, 0, 1]) } else { IpAddr::from([0, 0, 0, 0]) };
        let listener = TcpListener::bind((bind_ip, spec.port)).map_err(|e| format!("cannot listen on port {}: {e}", spec.port))?;
        let (lo, hi) = self.take_window()?;
        // the local networks only, until the share stops: the control port and the passive range
        if let Err(e) = self.fw.open(spec.port) {
            release_window(lo, hi);
            return Err(format!("the firewall would not open the port: {e}"));
        }
        if let Err(e) = self.fw.open_range(lo, hi) {
            self.fw.close(spec.port);
            release_window(lo, hi);
            return Err(format!("the firewall would not open the ports: {e}"));
        }
        let gate = Arc::new(FtpsGate::new(&spec.owner, &spec.folder, spec.writable, spec.password.clone(), self.audit.clone(), self.fails.clone(), self.notice.clone()).with_max_wrong(self.max_wrong));
        let (fw, port, folder) = (self.fw.clone(), spec.port, spec.folder.clone());
        let cfg = iyakki_sshfs::ftps_server::FtpsConfig {
            tls,
            passive: (lo, hi),
            bind: bind_ip,
            advertise,
            writable: spec.writable,
            max_connections: MAX_CONNECTIONS,
            login_deadline: std::time::Duration::from_secs(30),
            max_per_address: 2,
            keep_going: Some(Arc::new(move || folder.is_dir())),
            on_end: Some(Box::new(move || {
                fw.close_range(lo, hi);
                fw.close(port);
                release_window(lo, hi);
            })),
        };
        match iyakki_sshfs::ftps_server::FtpsServer::start(listener, cfg, gate.clone()) {
            Ok(server) => Ok(Box::new(FtpsLive { server, gate })),
            Err(e) => {
                self.fw.close_range(lo, hi);
                self.fw.close(spec.port);
                release_window(lo, hi);
                Err(e)
            }
        }
    }
}

struct FtpsLive {
    server: iyakki_sshfs::ftps_server::FtpsServer,
    gate: Arc<FtpsGate>,
}

impl LiveShare for FtpsLive {
    fn connected(&self) -> Vec<String> {
        self.server.connected()
    }
    fn alive(&self) -> bool {
        self.server.alive()
    }
    fn stop(&mut self) {
        self.server.stop();
    }
    fn stopped_because(&self) -> Option<String> {
        self.gate.tripped().then(|| "too many wrong passwords were tried (the person was told). Start it again for a new password.".to_string())
    }
}

// ------------------------------------------------------------------ the real server

/// Logs in the person who started the share, with a public key of theirs, and gives the jail of the one folder.
struct FolderGate {
    owner: String,
    dir: PathBuf,
    folder: PathBuf,
    writable: bool,
    audit: Arc<dyn Fn(&str, &str) + Send + Sync>,
}

impl Gate for FolderGate {
    fn key_ok(&self, user: &str, blob: &[u8], _peer: IpAddr) -> bool {
        user == self.owner && crate::sftp::user_keys(&self.dir, user).iter().any(|(b, _)| b.as_slice() == blob)
    }
    fn password_ok(&self, _user: &str, _password: &str, _peer: IpAddr) -> bool {
        false
    }
    fn session(&self, user: &str, peer: IpAddr) -> Option<Session> {
        if user != self.owner {
            return None;
        }
        let jail = iyakki_sshfs::sftp_fs::folder_jail(&self.folder, self.writable).ok()?;
        let (audit, who) = (self.audit.clone(), format!("{user}@{peer}"));
        Some(Session::new(jail, Box::new(move |e, d| audit(e, &format!("{d} by {who}")))))
    }
    fn audit(&self, event: &str, detail: &str) {
        (self.audit)(event, detail);
    }
}

/// The real launcher: one listener and one thread per share.
pub struct SftpFolderLauncher {
    data: PathBuf,
    fw: Arc<dyn SharePorts>,
    audit: AuditTo,
    host: Option<String>,
}

impl SftpFolderLauncher {
    pub fn new(data: &Path, fw: Arc<dyn SharePorts>, audit: AuditTo) -> SftpFolderLauncher {
        SftpFolderLauncher { data: data.to_path_buf(), fw, audit, host: None }
    }

    /// Say this host name or address on the card (tests; otherwise the first address of the local network).
    pub fn with_host(mut self, host: &str) -> SftpFolderLauncher {
        self.host = Some(host.to_string());
        self
    }
}

impl ShareLauncher for SftpFolderLauncher {
    fn host(&self) -> String {
        self.host.clone().unwrap_or_else(|| crate::sharedfolder::lan_addresses().into_iter().next().unwrap_or_else(|| "this-computer.local".into()))
    }

    fn pick_port(&self) -> Result<u16, String> {
        // a free port from the share range, found by binding and letting go: the start binds it again
        for p in 2200..2400u16 {
            if crate::sftp::valid_port(p).is_ok() && TcpListener::bind(("0.0.0.0", p)).is_ok() {
                return Ok(p);
            }
        }
        Err("no free port was found for the share".into())
    }

    fn start(&self, spec: &LaunchSpec) -> Result<Box<dyn LiveShare>, String> {
        let key = crate::sftp::host_key(&self.data)?;
        let ec = Arc::new(crate::sftp::host_key_ec(&self.data)?);
        let rsa = crate::sftp::host_key_rsa_slot(&self.data, crate::rsakey::DEFAULT_BITS);
        let listener = TcpListener::bind(("0.0.0.0", spec.port)).map_err(|e| format!("cannot listen on port {}: {e}", spec.port))?;
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        // the local networks only, until the share stops (no expiry: Stop, the folder, the drive and the sign-out end it)
        self.fw.open(spec.port).map_err(|e| format!("the firewall would not open the port: {e}"))?;
        let stop = Arc::new(AtomicBool::new(false));
        let alive = Arc::new(AtomicBool::new(true));
        let people: Arc<Mutex<Vec<(u64, String)>>> = Arc::new(Mutex::new(Vec::new()));
        let (to, who) = (self.audit.clone(), spec.owner.clone());
        let gate = Arc::new(FolderGate { owner: spec.owner.clone(), dir: self.data.clone(), folder: spec.folder.clone(), writable: spec.writable, audit: Arc::new(move |e: &str, d: &str| to(&who, e, d)) });
        let (stop2, alive2, people2, fw2) = (stop.clone(), alive.clone(), people.clone(), self.fw.clone());
        let (folder, port) = (spec.folder.clone(), spec.port);
        let thread = std::thread::spawn(move || {
            accept_loop(listener, key, ec, rsa, gate, stop2, people2, &folder);
            alive2.store(false, Ordering::SeqCst);
            fw2.close(port);
        });
        Ok(Box::new(RealLive { stop, alive, people, thread: Some(thread) }))
    }
}

struct RealLive {
    stop: Arc<AtomicBool>,
    alive: Arc<AtomicBool>,
    people: Arc<Mutex<Vec<(u64, String)>>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl LiveShare for RealLive {
    fn connected(&self) -> Vec<String> {
        lk(&self.people).iter().map(|(_, w)| w.clone()).collect()
    }
    fn alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }
    fn stop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        self.alive.store(false, Ordering::SeqCst);
    }
}

impl Drop for RealLive {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The most connections one share takes at once.
const MAX_CONNECTIONS: usize = 4;

#[allow(clippy::too_many_arguments)]
fn accept_loop(listener: TcpListener, key: crate::sshkey::KeyPair, ec: Arc<crate::sshalg::EcHostKey>, rsa: crate::sftp::RsaSlot, gate: Arc<FolderGate>, stop: Arc<AtomicBool>, people: Arc<Mutex<Vec<(u64, String)>>>, folder: &Path) {
    let mut n: u64 = 0;
    let mut last_look = std::time::Instant::now();
    while !stop.load(Ordering::SeqCst) {
        // the folder (or its drive) went away: the share closes itself
        if last_look.elapsed() >= Duration::from_secs(1) {
            last_look = std::time::Instant::now();
            if !folder.is_dir() {
                gate.audit("net_share.folder_gone", "the shared folder is gone; the server stops");
                stop.store(true, Ordering::SeqCst);
                break;
            }
        }
        match listener.accept() {
            Ok((s, peer)) => {
                if !ssh_server::peer_allowed(&peer) {
                    gate.audit("net_share.refused_address", &peer.ip().to_string());
                    continue;
                }
                if lk(&people).len() >= MAX_CONNECTIONS {
                    continue;
                }
                let _ = s.set_nonblocking(false);
                if ssh_server::prepare(&s).is_err() {
                    continue;
                }
                n += 1;
                lk(&people).push((n, format!("{} from {}", gate.owner, peer.ip())));
                let (key, ec, gate, stop, people, id) = (key.clone(), ec.clone(), gate.clone(), stop.clone(), people.clone(), n);
                let rsa_key = lk(&rsa).clone();
                std::thread::spawn(move || {
                    let srv = Server { host_key: &key, ec_host: Some(&*ec), rsa_host: rsa_key.as_deref(), gate: &*gate, peer: peer.ip() };
                    let _ = ssh_server::serve(s, &srv, stop);
                    lk(&people).retain(|(i, _)| *i != id);
                });
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(100)),
            Err(_) => std::thread::sleep(Duration::from_millis(200)),
        }
    }
}

/// The real media launcher: the in-house UPnP/DLNA server (F-MEDIA-02) started for ONE folder, read only, answering the local network only; its port is the firewall's while it runs. Players find it by
/// SSDP on UDP 1900 (the "Media server" firewall preset); one that cannot may be given the address on the card.
pub struct DlnaFolderLauncher {
    data: PathBuf,
    fw: Arc<dyn SharePorts>,
    audit: AuditTo,
    host: Option<String>,
    loopback: bool,
}

impl DlnaFolderLauncher {
    pub fn new(data: &Path, fw: Arc<dyn SharePorts>, audit: AuditTo) -> DlnaFolderLauncher {
        DlnaFolderLauncher { data: data.to_path_buf(), fw, audit, host: None, loopback: false }
    }

    /// Say this host name or address on the card (tests).
    pub fn with_host(mut self, host: &str) -> DlnaFolderLauncher {
        self.host = Some(host.to_string());
        self
    }

    /// Tests: listen on loopback with any free ports, no multicast.
    pub fn on_loopback_for_tests(mut self) -> DlnaFolderLauncher {
        self.loopback = true;
        self
    }
}

impl ShareLauncher for DlnaFolderLauncher {
    fn host(&self) -> String {
        self.host.clone().unwrap_or_else(|| crate::sharedfolder::lan_addresses().into_iter().next().unwrap_or_else(|| "this-computer.local".into()))
    }

    fn pick_port(&self) -> Result<u16, String> {
        if self.loopback {
            return TcpListener::bind(("127.0.0.1", 0)).and_then(|l| l.local_addr()).map(|a| a.port()).map_err(|e| e.to_string());
        }
        match crate::upnp_serve::media_port() {
            0 => Err("no free port was found for the media share".into()),
            p => Ok(p),
        }
    }

    fn start(&self, spec: &LaunchSpec) -> Result<Box<dyn LiveShare>, String> {
        let (to, who) = (self.audit.clone(), spec.owner.clone());
        let name = format!("IYAKKI ({}): {}", spec.owner, spec.folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
        let mut cfg = crate::upnp_serve::folder_cfg(&self.data, &spec.owner, &name, spec.folder.clone(), spec.port, Arc::new(move |e: &str, d: &str| to(&who, e, d)))?;
        if self.loopback {
            cfg.http_bind = SocketAddr::from(([127, 0, 0, 1], spec.port));
            cfg.ssdp_bind = SocketAddr::from(([127, 0, 0, 1], 0));
            cfg.multicast = false;
            cfg.allow_loopback = true;
            cfg.lan = None;
        }
        let run = crate::upnp_serve::start(cfg)?;
        if let Err(e) = self.fw.open(spec.port) {
            run.stop();
            return Err(format!("the firewall would not open the port: {e}"));
        }
        Ok(Box::new(DlnaLive { run: Some(run), fw: self.fw.clone(), port: spec.port }))
    }
}

struct DlnaLive {
    run: Option<crate::upnp_serve::Running>,
    fw: Arc<dyn SharePorts>,
    port: u16,
}

impl LiveShare for DlnaLive {
    fn connected(&self) -> Vec<String> {
        // the players that follow the server's changes and those that fetched in the last minutes, one line for each address
        let Some(r) = self.run.as_ref() else { return Vec::new() };
        let mut out: Vec<String> = Vec::new();
        for ip in r.subscription_list().iter().map(|s| s.peer.to_string()).chain(r.recent_peers().iter().map(|a| a.to_string())) {
            let line = format!("player at {ip}");
            if !out.contains(&line) {
                out.push(line);
            }
        }
        out
    }
    fn alive(&self) -> bool {
        self.run.is_some()
    }
    fn stop(&mut self) {
        if let Some(r) = self.run.take() {
            r.stop();
            self.fw.close(self.port);
        }
    }
}

impl Drop for DlnaLive {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The real firewall of the shares: the same local-network rules as the SFTP server, under a comment of their own (so the two never replace each other), one set of rules per open port and per open range
/// (the passive ports of an FTPS share are a range, one rule for the whole range).
pub struct ShareFirewall {
    open: Mutex<(Vec<u16>, Vec<(u16, u16)>)>,
}

impl ShareFirewall {
    pub fn new() -> ShareFirewall {
        ShareFirewall { open: Mutex::new((Vec::new(), Vec::new())) }
    }
}

impl Default for ShareFirewall {
    fn default() -> Self {
        ShareFirewall::new()
    }
}

/// The firewall comment of the folder shares.
pub const SHARE_RULE_COMMENT: &str = "IYAKKI folder share";

impl SharePorts for ShareFirewall {
    fn open(&self, port: u16) -> Result<(), String> {
        let mut g = lk(&self.open);
        if !g.0.contains(&port) {
            g.0.push(port);
        }
        apply(&g.0, &g.1)
    }
    fn close(&self, port: u16) {
        let mut g = lk(&self.open);
        g.0.retain(|p| *p != port);
        let _ = apply(&g.0, &g.1);
    }
    fn open_range(&self, lo: u16, hi: u16) -> Result<(), String> {
        let mut g = lk(&self.open);
        if !g.1.contains(&(lo, hi)) {
            g.1.push((lo, hi));
        }
        apply(&g.0, &g.1)
    }
    fn close_range(&self, lo: u16, hi: u16) {
        let mut g = lk(&self.open);
        g.1.retain(|r| *r != (lo, hi));
        let _ = apply(&g.0, &g.1);
    }
}

/// The rules for `ports` and `ranges` (the earlier ones of ours replaced); empty lists remove them.
fn apply(ports: &[u16], ranges: &[(u16, u16)]) -> Result<(), String> {
    let mut e = iyakki_fw::service::engine();
    let mut c = e.config().clone();
    c.rules.retain(|r| r.comment != SHARE_RULE_COMMENT);
    let specs: Vec<String> = ports.iter().map(|p| p.to_string()).chain(ranges.iter().map(|(lo, hi)| format!("{lo}-{hi}"))).collect();
    for spec in specs {
        for net in crate::sftp::LOCAL_NETWORKS {
            let mut r = iyakki_fw::model::Rule::new(iyakki_fw::model::Kind::Cidr, net);
            r.proto = iyakki_fw::model::Proto::Tcp;
            r.ports = spec.clone();
            r.comment = SHARE_RULE_COMMENT.to_string();
            c.add(r);
        }
    }
    if c == *e.config() {
        return Ok(());
    }
    e.propose(c, "share")?;
    let _ = e.keep("share");
    Ok(())
}
