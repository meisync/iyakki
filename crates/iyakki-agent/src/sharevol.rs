//! Share a folder of a developer volume claim, read-only (F-SHARE-15): a result folder of a build (a WASM tile, a binary, logs) can be
//! opened from another computer with a browser, with no pod and no copy.
//!
//! It is the in-house shared-folder server ([`crate::sharedsite`]) over the folder the core finds behind the claim (the way `kube load`
//! and `kube pull` find it), with these rules on top:
//!
//! * only a developer namespace of the core's record (made for a paired computer, not waiting for its deletion) and only a folder of the
//!   claim that is a real folder (no link on the way, nothing outside the volume);
//! * read-only always (no uploads, no new folders, no hidden files), a secret link or this machine only, one hour by default and at most
//!   a week, at most [`MAX_SHARES`] at once;
//! * it runs only while no pod mounts the claim for writing: the claim is looked at when the share starts and again every
//!   [`CHECK_EVERY`] seconds by [`VolShares::tick`]; a writer, a deleted claim or a deleted namespace switches the share off at once
//!   and the audit log says why;
//! * the person asks for it on the device (the chat tool's card, or Settings) and every start is audited with the namespace, the claim
//!   and the folder (never the secret address).
//!
//! A start is not remembered: after a restart or a sign-out nothing is shared until it is asked for again.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use iyakki_sec::policy::Policy;
use iyakki_shared::kubeprompt::KubeShareInfo;

use crate::devmode::kubedev::KubeRunner;
use crate::devmode::kubeprompt::namespaces;
use crate::devmode::kubepull::folder_in;
use crate::devmode::DevMode;
use crate::sharedfolder::{lan_addresses, random_hex, Access, Mode, ShareCfg, FIRST_PORT};
use crate::sharedsite::{self, Env, Running};

pub const MAX_SHARES: usize = 4;
/// How often a running share is looked at again.
pub const CHECK_EVERY: i64 = 15;
pub const DEFAULT_HOURS: u32 = 1;
pub const MAX_HOURS: u32 = 168;
const LAST_PORT: u16 = 8180;

/// What a start asks for.
#[derive(Clone, Debug, Default)]
pub struct Req {
    pub namespace: String,
    pub claim: String,
    pub folder: String,
    /// Empty: named after the claim and folder.
    pub name: String,
    /// This machine only (127.0.0.1) instead of a secret link on the network.
    pub local_only: bool,
    /// 0: [`DEFAULT_HOURS`].
    pub hours: u32,
}

struct Entry {
    info: KubeShareInfo,
    run: Running,
    checked: i64,
}

pub struct VolShares {
    env: Env,
    lan: Arc<dyn Fn() -> Vec<String> + Send + Sync>,
    inner: Mutex<Vec<Entry>>,
}

fn registry() -> &'static Mutex<Vec<(PathBuf, Arc<VolShares>)>> {
    static R: OnceLock<Mutex<Vec<(PathBuf, Arc<VolShares>)>>> = OnceLock::new();
    R.get_or_init(|| Mutex::new(Vec::new()))
}

/// The set of this device's data folder if one was made (nothing was shared otherwise).
pub fn existing(data_dir: &Path) -> Option<Arc<VolShares>> {
    registry().lock().unwrap_or_else(std::sync::PoisonError::into_inner).iter().find(|(d, _)| d == data_dir).map(|(_, v)| v.clone())
}

/// The one set of this device's data folder (made on first use).
pub fn for_data(data_dir: &Path, audit: Arc<dyn Fn(&str, &str) + Send + Sync>) -> Arc<VolShares> {
    let mut r = registry().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((_, v)) = r.iter().find(|(d, _)| d == data_dir) {
        return v.clone();
    }
    let v = Arc::new(VolShares::new(Env::real(crate::sharedfolder::deny_list(data_dir), audit), Arc::new(lan_addresses)));
    r.push((data_dir.to_path_buf(), v.clone()));
    v
}

impl VolShares {
    pub fn new(env: Env, lan: Arc<dyn Fn() -> Vec<String> + Send + Sync>) -> VolShares {
        VolShares { env, lan, inner: Mutex::new(Vec::new()) }
    }

    fn audit(&self, ev: &str, detail: &str) {
        (self.env.audit)(ev, detail);
    }

    fn pick_port(&self, used: &[u16], local: bool) -> Result<u16, String> {
        (FIRST_PORT..=LAST_PORT)
            .find(|p| !used.contains(p) && std::net::TcpListener::bind((if local { "127.0.0.1" } else { "0.0.0.0" }, *p)).is_ok())
            .ok_or_else(|| "No free port between 8081 and 8180.".to_string())
    }

    /// The folder to serve, if every rule holds right now.
    fn guard(dm: &DevMode, runner: &dyn KubeRunner, ns: &str, claim: &str, folder: &str) -> Result<PathBuf, String> {
        if !namespaces(dm).iter().any(|n| n == ns) {
            return Err(format!("{ns} is not a developer namespace in use on this device (it may have been deleted)"));
        }
        let dir = runner.pvc_dir_ro(ns, claim).map_err(|e| e.text())?;
        folder_in(&dir, folder)
    }

    /// Start one. The caller has the person's yes (the card); this checks the rules, the person's right and serves.
    pub fn start(&self, dm: &DevMode, runner: &dyn KubeRunner, policy: &Policy, user: &str, r: &Req) -> Result<KubeShareInfo, String> {
        if !policy.manage_settings {
            return Err("Only an administrator shares a folder of a developer volume.".into());
        }
        if !runner.installed() {
            return Err("no dev cluster is installed on this device (Settings, Linux / dev cluster)".into());
        }
        for (what, v) in [("namespace", &r.namespace), ("claim", &r.claim)] {
            if !crate::devmode::kubedev::dns_label(v) {
                return Err(format!("the {what} name is lowercase letters, digits and -"));
            }
        }
        if r.hours > MAX_HOURS {
            return Err(format!("a share lasts at most {MAX_HOURS} hours (a week)"));
        }
        let dir = Self::guard(dm, runner, &r.namespace, &r.claim, &r.folder)?;
        let mut list = self.inner.lock().map_err(|_| "busy".to_string())?;
        list.retain(|e| e.run.alive());
        if list.len() >= MAX_SHARES {
            return Err(format!("at most {MAX_SHARES} volume shares run at once: stop one first"));
        }
        let name = if r.name.trim().is_empty() { format!("{}-{}", r.claim, r.folder.trim_matches('/').replace('/', "-")) } else { r.name.trim().to_string() };
        if !crate::sharedfolder::valid_name(&name) {
            return Err("The name may have letters, digits, spaces, - _ . and at most 40 characters.".into());
        }
        let hours = if r.hours == 0 { DEFAULT_HOURS } else { r.hours };
        let now = (self.env.clock)();
        let used: Vec<u16> = list.iter().map(|e| e.run.addr.port()).collect();
        let port = self.pick_port(&used, r.local_only)?;
        let token = random_hex(16);
        let cfg = ShareCfg {
            id: random_hex(4),
            name: name.clone(),
            folder: dir.to_string_lossy().into_owned(),
            mode: Mode::Files,
            access: if r.local_only { Access::Local } else { Access::Token },
            upload: false,
            mkdir: false,
            overwrite: false,
            show_hidden: false,
            max_upload_mb: 1,
            bind: if r.local_only { "127.0.0.1".into() } else { "all".into() },
            port,
            token: if r.local_only { String::new() } else { token.clone() },
            expiry_secs: hours as u64 * 3600,
            expires_at: now + hours as i64 * 3600,
            keep_running: false,
            owner: user.to_string(),
            ..Default::default()
        };
        let id = cfg.id.clone();
        let run = sharedsite::start(cfg.clone(), self.env.clone())?;
        let path = if r.local_only { "/".to_string() } else { format!("/s/{token}/") };
        let hosts = if r.local_only { vec!["127.0.0.1".to_string()] } else { (self.lan)() };
        let hosts = if hosts.is_empty() { vec!["127.0.0.1".to_string()] } else { hosts };
        let info = KubeShareInfo {
            id,
            name,
            namespace: r.namespace.clone(),
            claim: r.claim.clone(),
            folder: r.folder.clone(),
            access: if r.local_only { "this machine".into() } else { "link".into() },
            urls: hosts.into_iter().map(|h| format!("http://{h}:{port}{path}")).collect(),
            until: cfg.expires_at,
            clients: 0,
            requests: 0,
        };
        self.audit("share.volume_start", &format!("user={user} namespace={} claim={} folder={} access={} hours={hours}", info.namespace, info.claim, info.folder, info.access));
        dm.log(user, user, "devmode.kube.share", &format!("started: {}/{}/{} read-only ({}, {hours} h)", info.namespace, info.claim, info.folder, info.access), true);
        list.push(Entry { info: info.clone(), run, checked: now });
        Ok(info)
    }

    /// The running server of one share (the tests ask it for pages without a socket).
    pub fn site_of(&self, id: &str) -> Option<Arc<sharedsite::Site>> {
        self.inner.lock().ok()?.iter().find(|e| e.info.id == id).map(|e| e.run.site.clone())
    }

    pub fn list(&self) -> Vec<KubeShareInfo> {
        let Ok(mut list) = self.inner.lock() else { return Vec::new() };
        list.retain(|e| e.run.alive());
        list.iter()
            .map(|e| {
                let mut i = e.info.clone();
                i.clients = e.run.site.clients_served();
                i.requests = e.run.site.requests.load(std::sync::atomic::Ordering::Relaxed);
                i
            })
            .collect()
    }

    fn stop_where(&self, why: &str, f: &dyn Fn(&KubeShareInfo) -> bool) -> usize {
        let Ok(mut list) = self.inner.lock() else { return 0 };
        let mut n = 0;
        let mut keep = Vec::new();
        for mut e in list.drain(..) {
            if f(&e.info) {
                e.run.stop();
                self.audit("share.volume_stop", &format!("namespace={} claim={} folder={}: {why}", e.info.namespace, e.info.claim, e.info.folder));
                n += 1;
            } else {
                keep.push(e);
            }
        }
        *list = keep;
        n
    }

    /// Switch one off (the person's choice).
    pub fn stop(&self, id: &str) -> bool {
        self.stop_where("stopped by the person", &|i| i.id == id) > 0
    }

    /// The namespace was deleted: everything shared from it ends.
    pub fn stop_namespace(&self, ns: &str) -> usize {
        self.stop_where("the namespace was deleted", &|i| i.namespace == ns)
    }

    pub fn stop_all(&self) -> usize {
        self.stop_where("stopped", &|_| true)
    }

    /// Is anything shared now?
    pub fn any_running(&self) -> bool {
        self.inner.lock().is_ok_and(|l| l.iter().any(|e| e.run.alive()))
    }

    /// Make the next [`VolShares::tick`] look at every share (after a namespace was deleted).
    pub fn recheck_now(&self) {
        if let Ok(mut l) = self.inner.lock() {
            l.iter_mut().for_each(|e| e.checked = i64::MIN / 2);
        }
    }

    /// Look at the running shares again (call about once a second): what has ended is dropped, and a share whose claim is now written by
    /// a pod, whose claim or namespace is gone, is switched off. Returns the lines of what was switched off.
    pub fn tick(&self, dm: &DevMode, runner: &dyn KubeRunner) -> Vec<String> {
        let now = (self.env.clock)();
        // the cluster is asked without the lock held: a slow kubectl must not block a listing
        let due: Vec<(String, String, String, String)> = {
            let Ok(mut list) = self.inner.lock() else { return Vec::new() };
            list.retain(|e| e.run.alive() && { let x = e.run.site.expires_at.load(std::sync::atomic::Ordering::Relaxed); x == 0 || now < x });
            list.iter_mut().filter(|e| now - e.checked >= CHECK_EVERY).map(|e| {
                e.checked = now;
                (e.info.id.clone(), e.info.namespace.clone(), e.info.claim.clone(), e.info.folder.clone())
            }).collect()
        };
        let mut said = Vec::new();
        for (id, ns, claim, folder) in due {
            if let Err(why) = Self::guard(dm, runner, &ns, &claim, &folder) {
                self.stop_where(&why.chars().take(120).collect::<String>(), &|i| i.id == id);
                dm.log("system", "", "devmode.kube.share", &format!("switched off: {ns}/{claim}/{folder}: {why}"), true);
                said.push(format!("{ns}/{claim}/{folder}: {why}"));
            }
        }
        said
    }
}
