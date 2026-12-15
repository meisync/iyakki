//! DISKS on the UI SDK, the shell's side: the Disks app's `DisksPort` over the core's drive engine (`cx.os.disk_engine()`: listing, mount, eject, the partition
//! manager with its safety rules, unlocking), the signed-in person (rights, owner ids, home folder), the audit log and the assistant's waiting requests (the
//! password box and the reviewed format or resize). The app is the crate `iyakki-app-disks`; the tile that carries it is `sdk_apps::DisksSdkTile`, the person's
//! choice under the id `disks` (the older screen `disks_tile.rs` over `iyakki-tile-disks` stays the default until the two are the same,
//! docs/development/SDK-MIGRATION-DISKS-PDF-NOTES.md). The port starts a scan and a job on a short thread and the app takes the answers on its heartbeat
//! (`scan_poll`, `job_poll`), as the older tile did with its own slots.

use std::sync::{Arc, Mutex};

use iyakki_core_api::diskmodel::DiskEngine;
use iyakki_ui_sdk::disks::{opened_text, Actor, CryptKind, Disk, DisksPort, FormatRequest, Job, MountOpts, MountPlan, Mounted, PartOp, Plan, Snapshot};

use super::AppCx;

type Slot<T> = Arc<Mutex<Option<T>>>;

/// The owner when the account has no passwd entry: the user IYAKKI itself runs as.
#[cfg(not(any(test, feature = "testing")))]
fn process_owner() -> (u32, u32) {
    crate::host().self_owner()
}

/// The drives of the signed-in person. The `AppCx` is a clone of the shell's: the port reads the session's person from it.
pub struct CoreDisksPort {
    cx: AppCx,
    engine: Arc<dyn DiskEngine>,
    who: Actor,
    scan: Option<Slot<(Snapshot, u64)>>,
    job: Option<Slot<Result<String, String>>>,
    /// Run the engine's work on the calling thread (tests).
    inline: bool,
    /// F-SDK-9581: Files at a folder of the person's home, asked of the shell once.
    open_request: Option<(String, String)>,
}

impl CoreDisksPort {
    pub fn new(cx: &AppCx) -> CoreDisksPort {
        CoreDisksPort::build(cx, false)
    }

    /// The same, working on the calling thread (the Files app's drive list reads only when the engine's fingerprint changed, so a scan is rare and short).
    pub(crate) fn new_inline(cx: &AppCx) -> CoreDisksPort {
        CoreDisksPort::build(cx, true)
    }

    fn build(cx: &AppCx, inline: bool) -> CoreDisksPort {
        // the shell's tests (and the monkey) never see a real drive: they get the made-up machine
        #[cfg(any(test, feature = "testing"))]
        let engine: Arc<dyn DiskEngine> = iyakki_disksx::disks_fake::machine_engine();
        #[cfg(not(any(test, feature = "testing")))]
        let engine: Arc<dyn DiskEngine> = cx.os.disk_engine();
        CoreDisksPort::with_engine(cx, engine, inline)
    }

    pub fn with_engine(cx: &AppCx, engine: Arc<dyn DiskEngine>, inline: bool) -> CoreDisksPort {
        // the drives go into the signed-in person's own home, owned by that account (its passwd entry; the IYAKKI process's own user when the account has none)
        let user = cx.session.user.clone();
        #[cfg(any(test, feature = "testing"))]
        let (home, uid, gid) = (format!("/home/{user}"), 1000, 1000);
        #[cfg(not(any(test, feature = "testing")))]
        let (home, (uid, gid)) = (cx.agent.scope_home_root(&user, std::path::Path::new("/var/lib/iyakki")).display().to_string(), cx.agent.disks_account_owner(&user, "/etc/passwd").unwrap_or_else(process_owner));
        // exFAT, NTFS, resizing and the unlock helpers use the programs the person installed (the tests never start one)
        #[cfg(not(any(test, feature = "testing")))]
        engine.use_programs(&cx.clis().bin_dir().to_string_lossy());
        let who = Actor { user, role: cx.session.role, uid, gid, home };
        CoreDisksPort { cx: cx.clone(), engine, who, scan: None, job: None, inline, open_request: None }
    }

    fn audit_sink(&self) -> impl Fn(&str, &str) + Send + 'static {
        let (audit, user) = (self.cx.audit.clone(), self.cx.session.user.clone());
        move |a: &str, d: &str| audit.record(&user, a, d)
    }
}

/// What a finished unlock says: where it opened (always read-only first), and the engine's notes.
fn unlocked_text(m: &Mounted) -> String {
    opened_text(&Mounted { target: m.target.clone(), read_only: true, notes: m.notes.clone() }, true)
}

impl DisksPort for CoreDisksPort {
    fn who(&mut self) -> Actor {
        self.who.clone()
    }

    fn fingerprint(&mut self) -> u64 {
        self.engine.fingerprint()
    }

    fn scan_start(&mut self) {
        if self.scan.is_some() {
            return;
        }
        let slot: Slot<(Snapshot, u64)> = Arc::new(Mutex::new(None));
        let (e, s2) = (self.engine.clone(), slot.clone());
        let work = move || {
            let fp = e.fingerprint();
            let snap = e.scan();
            if let Ok(mut g) = s2.lock() {
                *g = Some((snap, fp));
            }
        };
        if self.inline {
            work();
        } else {
            crate::tab::spawn(work);
        }
        self.scan = Some(slot);
    }

    fn scan_poll(&mut self) -> Option<(Snapshot, u64)> {
        let done = self.scan.as_ref()?.lock().ok().and_then(|mut g| g.take())?;
        self.scan = None;
        Some(done)
    }

    fn forget(&mut self) {
        self.engine.forget();
    }

    fn plan_mount(&mut self, snap: &Snapshot, part: &str, opts: &MountOpts) -> Result<MountPlan, String> {
        self.engine.plan_mount(snap, &self.who, part, opts)
    }

    fn plan_unlock(&mut self, snap: &Snapshot, part: &str) -> Result<CryptKind, String> {
        self.engine.plan_unlock(snap, &self.who, part)
    }

    fn refusal(&mut self, d: &Disk) -> Option<String> {
        self.engine.refusal(&self.who, d)
    }

    fn plan_partition(&mut self, disk: &str, op: &PartOp) -> Result<Plan, String> {
        self.engine.plan_partition(&self.who, disk, op)
    }

    fn job_start(&mut self, _what: &str, job: Job) -> Result<(), String> {
        if self.job.is_some() {
            return Err("Wait for the current job to finish.".into());
        }
        let slot: Slot<Result<String, String>> = Arc::new(Mutex::new(None));
        let (e, s2, audit, who) = (self.engine.clone(), slot.clone(), self.audit_sink(), self.who.clone());
        let work = move || {
            let a: &dyn Fn(&str, &str) = &audit;
            let r = match job {
                Job::Mount { part, opts } => e.mount(&who, &part, &opts, a).map(|m| opened_text(&m, true)),
                Job::Unmount { part } => e.unmount(&who, &part, a),
                Job::Eject { disk } => e.eject(&who, &disk, a),
                Job::Unlock { part, secret } => {
                    let r = e.unlock(&who, &part, &secret, a);
                    drop(secret);
                    r.map(|m| unlocked_text(&m))
                }
                Job::Lock { part } => e.lock(&who, &part, a),
                Job::AllowWriting { part } => e.allow_writing(&who, &part, a).map(|m| format!("Open for writing at {}. Lock it when you are done.", m.target)),
                Job::Apply { disk, op, confirm } => e.apply_partition(&who, &disk, &op, &confirm, a),
            };
            if let Ok(mut g) = s2.lock() {
                *g = Some(r);
            }
        };
        if self.inline {
            work();
        } else {
            crate::tab::spawn(work);
        }
        self.job = Some(slot);
        Ok(())
    }

    fn job_poll(&mut self) -> Option<Result<String, String>> {
        let done = self.job.as_ref()?.lock().ok().and_then(|mut g| g.take())?;
        self.job = None;
        Some(done)
    }

    fn take_unlock_request(&mut self) -> Option<String> {
        self.cx.agent.disksunlocktools_take_request(self.cx.data_dir(), &self.cx.session.user)
    }

    fn take_format_request(&mut self) -> Option<FormatRequest> {
        self.engine.take_format_request(self.cx.data_dir(), &self.cx.session.user)
    }

    fn copy_text(&mut self, text: &str) {
        crate::ui::clipboard::copy(text);
    }

    fn open_in_files(&mut self, folder: &str) -> Result<(), String> {
        // only a folder inside the person's own home can be shown by the Files app (its first place is the person's files); anything else is said, nothing is asked of the shell
        let home = self.who.home.trim_end_matches('/');
        let rel = folder.strip_prefix(home).and_then(|r| r.strip_prefix('/')).map(|r| r.trim_matches('/'));
        match rel {
            Some(r) if !r.is_empty() && !r.split('/').any(|c| c.is_empty() || c == "." || c == "..") => {
                self.open_request = Some(("files".to_string(), format!("folder:{r}")));
                Ok(())
            }
            _ => Err("That folder is outside your own files, so Files does not show it from here.".into()),
        }
    }

    fn take_open_request(&mut self) -> Option<(String, String)> {
        self.open_request.take()
    }

    fn announce(&mut self, text: &str) {
        crate::ui::clipboard::toast(text);
    }
}
