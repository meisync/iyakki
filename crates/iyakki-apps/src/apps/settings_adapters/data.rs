//! The real ports of the `data` Settings area (Backup and restore, Storage, Install to disk, System update, Setup steps): the area crate's traits over the
//! backup engine (`iyakki_shared::backup`), the storage tools, the core's installer, the update centre and the store facets, through the same old port
//! objects and engine functions the classic pages use. A job that takes time (a backup, an installation, an update) is started with one call on a
//! [`Worker`](super::jobs::Worker) and read with the polled call; the panel writes the audit line of what the person did, the adapter writes none of
//! its own (the old storage ports audit what they audited before). A passphrase is a [`Secret`](p::Secret) until the one engine call that needs it:
//! it is never put into a sentence, an audit line or a `Debug` text here.
//!
//! The DISKS app is opened by the panel itself: it hands the host an `Open::App("disks", "")` request, so `open_disks` here has nothing to do (the
//! old page's channel to the shell is the host's). A Storage "use for data" whose result is only seen in the next view line is still so.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use iyakki_agent_api::{UpdateCentre, UpdateFound, UpdateTrust};
use iyakki_app_settings_data::ports::{self as p, BackupArea, BackupContents, BackupJob, BackupState, DeviceView, InstallChoices, InstallDisk, InstallState, LineTone, Pack, Preview, ScheduleView, Secret, StorageView, Trust, UpdJob, UpdState, UsbLinkView, Versions, WizField, WizOutcome, WizStep, WizValue};
use iyakki_app_settings_data::kept::{KeptRoot, KeptRootsPort};
use iyakki_core_api::installer::{confirmation_ok, make_plan_with, Choices, DiskInfo, Installer, SourceInfo, TableChoice};
use iyakki_shared::backup::{self as bk, AreaInfo, Layout};
use iyakki_shared::backup_schedule::Schedule;
use iyakki_shared::backup_share as bk_share;
use iyakki_shared::store_updatecheck as chk;
use iyakki_shared::wizardrun::{State, View};
use iyakki_shared::wizardtools::{screen, Backend};

use super::jobs::Worker;
use super::Env;
use crate::apps::settings::StorageEnv;

/// The five real ports of the area, for this person.
pub(crate) fn ports(env: &Env) -> (Box<dyn p::BackupPort>, Box<dyn p::StoragePort>, Box<dyn p::InstallPort>, Box<dyn p::UpdatesPort>, Box<dyn p::WizardPort>, Box<dyn KeptRootsPort>) {
    (Box::new(RealBackup::new(env)), Box::new(RealStorage::new(env)), Box::new(RealInstall::new(env)), Box::new(RealUpdates::new(env)), Box::new(RealWizard::new(env)), Box::new(RealKept { env: env.clone() }))
}

/// F-SDK-9905: the Kept app data page over the real roots of the signed-in person (`Roots::retained`, `Roots::delete_retained`). The core checks the typed name again
/// (`delete_retained`), and the audit line names the app only. To remove: this struct, its two impls and the sixth value of `ports`.
pub(crate) struct RealKept {
    env: Env,
}

impl p::AreaPort for RealKept {
    fn is_admin(&self) -> bool {
        self.env.admin
    }
    fn audit(&self, action: &str, detail: &str) {
        self.env.audit(action, detail);
    }
}

impl KeptRootsPort for RealKept {
    /// F-SDK-9571: the live apps' folders as the core serves them (`Files::app_data_usage`); a core that does not answer is the reason in words, never an empty list.
    fn usage(&self) -> Result<Vec<iyakki_app_settings_data::kept::AppUse>, String> {
        let rows = self.env.core.files().app_data_usage(&self.env.user)?;
        Ok(rows.into_iter().map(|r| iyakki_app_settings_data::kept::AppUse { app: r.app, used: r.used, limit: r.limit }).collect())
    }
    fn kept(&self) -> Vec<KeptRoot> {
        iyakki_approot::Roots::new(&self.env.backup.backup_home()).retained().into_iter().map(|r| KeptRoot { app: r.app, folders: r.usage.folders }).collect()
    }
    fn delete_kept(&self, app: &str, typed: &str) -> Result<String, String> {
        if !self.env.admin {
            return Err("Only an administrator deletes kept app data.".into());
        }
        match iyakki_approot::Roots::new(&self.env.backup.backup_home()).delete_retained(app, typed) {
            Ok(()) => {
                self.env.audit("appdata.kept.delete", app);
                Ok(format!("Deleted what was kept for {app}."))
            }
            Err(iyakki_approot::RootError::NoRoot) => Err(format!("Nothing is kept for {app}.")),
            Err(iyakki_approot::RootError::NotConfirmed) => Err("Type the app's name to delete its data.".into()),
            Err(e) => Err(e.to_string()),
        }
    }
}

macro_rules! area_port {
    ($t:ty) => {
        impl p::AreaPort for $t {
            fn is_admin(&self) -> bool {
                self.env.admin
            }
            fn audit(&self, action: &str, detail: &str) {
                self.env.audit(action, detail);
            }
        }
    };
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn now() -> i64 {
    iyakki_schema::now_secs() as i64
}

// ---- Backup -----------------------------------------------------------------------------------------------------------------------------

/// What a backup job brings back.
enum BackupDone {
    Made(Result<bk::Created, String>),
    /// The file read through and verified, the passphrase it needed (kept until the file is closed) and what is in it.
    Opened(Result<(PathBuf, Option<Secret>, bk::Contents), String>),
    Restored(Result<bk::RestoreReport, String>),
    Said(Result<String, String>),
}

pub(crate) struct RealBackup {
    env: Env,
    work: Worker<BackupDone>,
    progress: RefCell<Option<Arc<bk::Progress>>>,
    opened: RefCell<Option<(PathBuf, Option<Secret>)>>,
    mounter: Arc<dyn bk_share::Mounter + Send + Sync>,
}

area_port!(RealBackup);

fn area_from(a: &AreaInfo) -> BackupArea {
    BackupArea { id: a.id.clone(), label: a.label.clone(), files: a.files, bytes: a.bytes, skipped: a.skipped.first().cloned() }
}

fn file_name(p: &std::path::Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

fn pass_text(s: &Option<Secret>) -> Option<String> {
    s.as_ref().map(|s| s.expose().to_string())
}

fn check_pass(s: &Option<Secret>, required: bool) -> Result<(), String> {
    match s {
        Some(s) if s.chars() < bk::MIN_PASSPHRASE => Err(if required { format!("The passphrase needs at least {} characters: the machine's own data is never written without one.", bk::MIN_PASSPHRASE) } else { format!("The passphrase needs at least {} characters (or leave it empty for no encryption).", bk::MIN_PASSPHRASE) }),
        None if required => Err("The machine's own data is always encrypted: type the passphrase.".into()),
        _ => Ok(()),
    }
}

impl RealBackup {
    pub(crate) fn new(env: &Env) -> RealBackup {
        RealBackup { env: env.clone(), work: Worker::default(), progress: RefCell::new(None), opened: RefCell::new(None), mounter: Arc::new(bk_share::RealMounter) }
    }

    fn layout(&self) -> Layout {
        let b = &self.env.backup;
        Layout { home: b.backup_home(), data: crate::apps::settings_port::PagePort::data_dir(&**b), user: b.backup_user() }
    }

    fn data_dir(&self) -> PathBuf {
        crate::apps::settings_port::PagePort::data_dir(&*self.env.backup)
    }

    fn options(areas: Vec<String>, passphrase: Option<String>) -> Result<bk::CreateOptions, String> {
        let areas: BTreeSet<String> = areas.into_iter().collect();
        if areas.is_empty() {
            return Err("Everything is switched off: choose at least one thing to include.".into());
        }
        Ok(bk::CreateOptions { areas, passphrase, now: now(), release: env!("CARGO_PKG_VERSION").to_string() })
    }

    fn chain(c: &[String]) -> Result<Vec<PathBuf>, String> {
        let c: Vec<PathBuf> = c.iter().map(|x| x.trim()).filter(|x| !x.is_empty()).map(PathBuf::from).collect();
        if c.is_empty() || c.len() > 200 {
            return Err("Name the backups (the full file first, then each link, separated by a semicolon).".into());
        }
        Ok(c)
    }

    fn finish(&self, done: BackupDone) -> Result<(String, Option<BackupContents>), String> {
        match done {
            BackupDone::Made(Ok(c)) => Ok((format!("Backed up {} files ({}) to {}{}", c.files, bk::human(c.bytes), c.path.display(), if c.encrypted { ". Encrypted with your passphrase." } else { ". This file is NOT encrypted: keep it somewhere safe." }), None)),
            BackupDone::Opened(Ok((path, pass, c))) => {
                let summary = format!("{} files, {}, made by {} on {}", c.total_files, bk::human(c.total_bytes), c.account, iyakki_shared::release::civil_date(c.created.max(0) as u64));
                let file = file_name(&path);
                let contents = BackupContents { file: file.clone(), account: c.account.clone(), same_account: c.same_account, summary: summary.clone(), areas: c.areas.iter().map(area_from).collect() };
                *self.opened.borrow_mut() = Some((path, pass));
                Ok((format!("Verified {file}: {summary}."), Some(contents)))
            }
            BackupDone::Restored(Ok(r)) => {
                let vault = r.restored.iter().any(|a| a.id == "vault");
                Ok((format!("Restored {} thing(s). The data that was there is kept next to it as \u{201C}…before-restore-…\u{201D}.{}", r.restored.len(), if vault { " Sign out and in again to use the restored vault." } else { "" }), None))
            }
            BackupDone::Said(Ok(m)) => Ok((m, None)),
            BackupDone::Made(Err(e)) | BackupDone::Opened(Err(e)) | BackupDone::Restored(Err(e)) | BackupDone::Said(Err(e)) => Err(e),
        }
    }
}

impl p::BackupPort for RealBackup {
    fn areas(&self) -> Result<Vec<BackupArea>, String> {
        bk::preview(&self.layout(), &bk::all_areas()).map(|v| v.iter().map(area_from).collect()).map_err(|e| e.to_string())
    }
    fn all_area_ids(&self) -> Vec<String> {
        bk::AREAS.iter().map(|a| a.0.to_string()).collect()
    }
    fn may_manage_settings(&self) -> bool {
        self.env.backup.may_manage_settings()
    }
    fn default_folder(&self) -> String {
        String::new()
    }
    fn schedule(&self) -> ScheduleView {
        let s = Schedule::load(&self.data_dir(), &self.env.backup.backup_user());
        ScheduleView { every_days: s.every_days, hour: u32::from(s.hour), dest: s.dest, keep: s.keep, passphrase_file: s.passphrase_file, share: s.share, credentials_file: s.credentials_file, full_every: s.full_every, enabled: s.enabled }
    }
    fn schedule_text(&self) -> String {
        Schedule::load(&self.data_dir(), &self.env.backup.backup_user()).describe(&iyakki_clock::Zone::system_with(None), iyakki_clock::now_unix())
    }
    fn save_schedule(&self, v: &ScheduleView) -> Result<String, String> {
        let (dir, user) = (self.data_dir(), self.env.backup.backup_user());
        let mut s = Schedule::load(&dir, &user);
        s.every_days = v.every_days;
        s.hour = u8::try_from(v.hour).map_err(|_| "Hour: a whole number from 0 to 23.".to_string())?;
        s.dest = v.dest.trim().to_string();
        s.keep = v.keep;
        s.passphrase_file = v.passphrase_file.trim().to_string();
        s.share = v.share.trim().to_string();
        s.credentials_file = v.credentials_file.trim().to_string();
        s.full_every = v.full_every;
        s.enabled = true;
        s.validate()?;
        if s.share.is_empty() && !std::path::Path::new(&s.dest).is_dir() {
            return Err("The folder is not there yet: make it, or plug in the stick, then try again.".into());
        }
        s.save(&dir, &user)?;
        Ok(s.describe(&iyakki_clock::Zone::system_with(None), now()))
    }
    fn schedule_off(&self) -> Result<bool, String> {
        let (dir, user) = (self.data_dir(), self.env.backup.backup_user());
        let mut s = Schedule::load(&dir, &user);
        if !s.enabled {
            return Ok(false);
        }
        s.enabled = false;
        s.save(&dir, &user)?;
        Ok(true)
    }
    fn start(&self, job: BackupJob) -> Result<(), String> {
        if let Some(w) = self.work.busy() {
            return Err(format!("Wait until \u{201C}{w}\u{201D} has finished."));
        }
        let layout = self.layout();
        let pr = Arc::new(bk::Progress::default());
        match job {
            BackupJob::Make { dest, areas, passphrase } => {
                let dest = dest.trim().to_string();
                if dest.is_empty() {
                    return Err("Choose the folder or stick to write to (use the path box or its folder button).".into());
                }
                check_pass(&passphrase, false)?;
                let opts = Self::options(areas, pass_text(&passphrase))?;
                *self.progress.borrow_mut() = Some(pr.clone());
                self.work.start("Backing up", move || BackupDone::Made(bk::create_with_progress(&layout, std::path::Path::new(&dest), &opts, &pr).map_err(|e| e.to_string())))
            }
            BackupJob::Open { file, passphrase } => {
                let file = PathBuf::from(file.trim());
                if file.as_os_str().is_empty() {
                    return Err("Choose the backup file.".into());
                }
                self.work.start("Reading the backup", move || BackupDone::Opened(bk::inspect(&file, passphrase.as_ref().map(Secret::expose).filter(|s| !s.is_empty()), &layout).map(|c| (file, passphrase.filter(|s| !s.is_empty()), c)).map_err(|e| e.to_string())))
            }
            BackupJob::Restore { areas, other_account } => {
                let Some((path, pass)) = self.opened.borrow().clone() else { return Err("Open a backup file first.".into()) };
                let req = bk::RestoreRequest { areas: areas.into_iter().collect(), allow_other_account: other_account, now: now() };
                if req.areas.is_empty() {
                    return Err("Choose what to restore first.".into());
                }
                self.work.start("Restoring", move || BackupDone::Restored(bk::restore(&layout, &path, pass.as_ref().map(Secret::expose), &req).map_err(|e| e.to_string())))
            }
            BackupJob::Share { address, credentials_file, areas, passphrase } => {
                let spec = bk_share::ShareSpec::parse(address.trim())?;
                let creds = credentials_file.trim().to_string();
                let creds = if creds.is_empty() { None } else { Some(bk_share::parse_credentials(&std::fs::read_to_string(&creds).map_err(|e| format!("The credentials file cannot be read: {e}"))?)?) };
                check_pass(&passphrase, false)?;
                let opts = Self::options(areas, pass_text(&passphrase))?;
                let work = self.data_dir().join("backup-share-work");
                let mounter = self.mounter.clone();
                self.work.start("Backing up to the share", move || {
                    let r = (|| {
                        use std::os::unix::fs::DirBuilderExt;
                        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&work).map_err(|x| format!("no private folder for the mount: {x}"))?;
                        bk_share::create_on_share(&layout, &opts, &spec, creds.as_ref().map(|(u, p)| (u.as_str(), p.as_str())), mounter.as_ref(), &work)
                    })();
                    BackupDone::Said(r.map(|(name, bytes)| format!("Wrote {name} ({}) to {}. The share was let go again.{}", bk::human(bytes), spec.source(), if opts.passphrase.is_some() { "" } else { " It is not encrypted: anyone who can read the share can read the file." })))
                })
            }
            BackupJob::System { dest, passphrase } => {
                let proof = bk::AdminProof::of(self.may_manage_settings_now()).ok_or("Only an administrator may back up the machine's own settings and keys.")?;
                let dest = dest.trim().to_string();
                if dest.is_empty() {
                    return Err("Choose the folder or stick to write to.".into());
                }
                let passphrase = Some(passphrase);
                check_pass(&passphrase, true)?;
                let opts = bk::CreateOptions { areas: Default::default(), passphrase: pass_text(&passphrase), now: now(), release: env!("CARGO_PKG_VERSION").to_string() };
                self.work.start("Backing up the machine's data", move || {
                    BackupDone::Said(bk::create_system(&layout, std::path::Path::new(&dest), &opts, &bk::Progress::default(), proof).map(|c| format!("Wrote {} ({} files, {}), encrypted.", file_name(&c.path), c.files, bk::human(c.bytes))).map_err(|e| e.to_string()))
                })
            }
            BackupJob::Link { dest, chain, areas, passphrase } => {
                let dest = dest.trim().to_string();
                let chain = Self::chain(&chain)?;
                if dest.is_empty() {
                    return Err("Name the folder and the backups so far.".into());
                }
                check_pass(&passphrase, false)?;
                let opts = Self::options(areas, pass_text(&passphrase))?;
                let pass = pass_text(&passphrase);
                self.work.start("Adding a link", move || {
                    let r = bk::chain_state(&layout, &chain, pass.as_deref()).and_then(|base| bk::create_incremental(&layout, std::path::Path::new(&dest), &opts, &bk::Progress::default(), &base).map(|c| (base.links, c)));
                    BackupDone::Said(r.map(|(n, c)| format!("Wrote {} ({} changed files, {}). Keep it after the {n} file(s) before it, in that order.", file_name(&c.path), c.files, bk::human(c.bytes))).map_err(|e| e.to_string()))
                })
            }
            BackupJob::SystemRestore { file, passphrase } => {
                let proof = bk::AdminProof::of(self.may_manage_settings_now()).ok_or("Only an administrator may restore the machine's own settings and keys.")?;
                let file = PathBuf::from(file.trim());
                if file.as_os_str().is_empty() {
                    return Err("Choose the system backup file.".into());
                }
                let passphrase = Some(passphrase);
                check_pass(&passphrase, true)?;
                let pass = pass_text(&passphrase);
                self.work.start("Restoring the machine's data", move || {
                    BackupDone::Said(bk::restore_system(&layout, &file, pass.as_deref(), now(), false, proof).map(|r| format!("Restored {}. The old data was kept as: {}.", r.restored.iter().map(|x| x.label.clone()).collect::<Vec<_>>().join(", "), r.kept.iter().filter_map(|k| k.file_name().map(|n| n.to_string_lossy().into_owned())).collect::<Vec<_>>().join(", "))).map_err(|e| e.to_string()))
                })
            }
            BackupJob::ChainRestore { chain, areas, passphrase } => {
                let chain = Self::chain(&chain)?;
                let areas: BTreeSet<String> = areas.into_iter().collect();
                if areas.is_empty() {
                    return Err("Name the areas to bring back, separated by commas.".into());
                }
                if let Some(bad) = areas.iter().find(|a| !bk::AREAS.iter().any(|k| k.0 == a.as_str())) {
                    return Err(format!("\u{201C}{bad}\u{201D} is not a backup area."));
                }
                check_pass(&passphrase, false)?;
                let pass = pass_text(&passphrase);
                let scratch = self.data_dir().join("backup-chain-scratch");
                let req = bk::RestoreRequest { areas, allow_other_account: false, now: now() };
                self.work.start("Restoring from the chain", move || {
                    let r = std::fs::create_dir_all(&scratch).map_err(|e| e.to_string()).and_then(|()| bk::restore_chain(&layout, &chain, pass.as_deref(), &scratch, &req).map_err(|e| e.to_string()));
                    let _ = std::fs::remove_dir(&scratch);
                    BackupDone::Restored(r)
                })
            }
        }
    }
    fn stop(&self) {
        if let Some(pr) = &*self.progress.borrow() {
            pr.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }
    fn poll(&self) -> BackupState {
        if let Some(r) = self.work.take() {
            *self.progress.borrow_mut() = None;
            return BackupState::Finished(r.and_then(|d| self.finish(d)));
        }
        match self.work.busy() {
            Some(words) => {
                let (done, total) = self.progress.borrow().as_ref().map_or((0, 0), |p| (p.done.load(std::sync::atomic::Ordering::Relaxed), p.total.load(std::sync::atomic::Ordering::Relaxed)));
                BackupState::Running { words, done, total }
            }
            None => BackupState::Idle,
        }
    }
    fn close_file(&self) {
        *self.opened.borrow_mut() = None;
    }
}

impl RealBackup {
    fn may_manage_settings_now(&self) -> bool {
        self.env.backup.may_manage_settings()
    }
}

// ---- Storage ----------------------------------------------------------------------------------------------------------------------------

pub(crate) struct RealStorage {
    env: Env,
    st: StorageEnv,
    work: Worker<Result<String, String>>,
    /// How the last "use for data" ended (read once into the location line of the next view).
    note: RefCell<Option<String>>,
    devices: RefCell<Option<Vec<iyakki_core_api::device_types::storage::BlockDev>>>,
}

area_port!(RealStorage);

impl RealStorage {
    pub(crate) fn new(env: &Env) -> RealStorage {
        RealStorage::with_env(env, StorageEnv::real())
    }

    /// A test hands a made-up machine here.
    pub(crate) fn with_env(env: &Env, st: StorageEnv) -> RealStorage {
        RealStorage { env: env.clone(), st, work: Worker::default(), note: RefCell::new(None), devices: RefCell::new(None) }
    }

    fn list(&self) -> Vec<iyakki_core_api::device_types::storage::BlockDev> {
        self.devices.borrow_mut().get_or_insert_with(|| iyakki_core_api::device_types::storage::list(&self.st.roots)).clone()
    }
}

impl p::StoragePort for RealStorage {
    fn view(&self) -> StorageView {
        use iyakki_core_api::device_types::storage as st;
        if let Some(r) = self.work.take() {
            *self.note.borrow_mut() = Some(match r.and_then(|x| x) {
                Ok(m) => m,
                Err(e) => format!("The data disk was not made: {e}"),
            });
            *self.devices.borrow_mut() = None;
        }
        let data_dir = self.st.data_dir.clone();
        let (location, saved) = match st::data_location(&self.st.roots, &data_dir) {
            st::DataLocation::Disk(d) => (format!("Saved to disk ({d}). Your accounts, settings, vaults, documents and chats survive power-off."), true),
            st::DataLocation::Memory => ("Kept in RAM. Everything is forgotten at power-off. Pick a disk below to keep your data.".to_string(), false),
            st::DataLocation::Other(o) => (format!("Stored on a {o} volume."), true),
        };
        let location = match (&*self.note.borrow(), self.work.busy()) {
            (_, Some(w)) => format!("{location} {w}…"),
            (Some(n), None) => format!("{location} {n}"),
            _ => location,
        };
        let snap = self.env.storage.usb_loss_snapshot();
        let usb = snap.link.as_ref().map(|l| {
            let name = if l.name.is_empty() { "The drive".to_string() } else { l.name.clone() };
            let driver = if l.driver == "uas" { "UAS (fast)" } else if l.driver.is_empty() { "unknown driver" } else { "usb-storage (compatible)" };
            UsbLinkView { line: format!("{name} runs at {} on USB port {}{}, {driver}.", l.speed_text(), l.port, if l.behind_hub { " behind a hub" } else { "" }), warn: l.slow() || l.behind_hub, advice: st::loss::link_advice(Some(l)), compat: snap.compat }
        });
        let loss = (!snap.state.healthy()).then(|| st::loss::unavailable_text(&snap));
        let disks_allowed = self.env.storage.allows_disks();
        let home = self.env.storage.home_root(&data_dir);
        let (open_drives, close_at_signout) = if disks_allowed {
            let mine = self.env.storage.disks_media_dir(&home) + "/";
            (self.list().iter().filter_map(|d| d.mounted_at.as_ref().filter(|m| m.starts_with(&mine)).map(|m| format!("{} at {m}", d.name))).collect(), self.env.storage.disks_signout_pref(&home))
        } else {
            (Vec::new(), false)
        };
        let all = self.list();
        let devices = all
            .iter()
            .map(|d| {
                let (refusal, holds) = match st::eligibility(d, &all) {
                    Err(why) => (Some(why), None),
                    Ok(None) => (None, None),
                    Ok(Some(w)) => (None, Some(w)),
                };
                DeviceView {
                    name: d.name.clone(),
                    label: iyakki_core_api::diskmodel::drive_label(&d.name),
                    detail: if d.model.is_empty() { d.content.describe() } else { format!("{} · {}", d.model, d.content.describe()) },
                    size: d.human_size(),
                    removable: d.removable,
                    iyakki_data: d.content == st::Content::Iyakki,
                    in_use: d.mounted_at.is_some(),
                    part: d.parent.is_some(),
                    refusal,
                    holds,
                }
            })
            .collect();
        StorageView { location, saved, space: st::space(&data_dir).map(|(free, total)| format!("{} free of {}", st::human(free), st::human(total))), usb, loss, disks_allowed, open_drives, close_at_signout, virtual_disks: self.st.virtual_disks.is_some(), devices }
    }
    fn rescan(&self) {
        *self.devices.borrow_mut() = None;
    }
    fn allows_power(&self) -> bool {
        self.env.storage.allows_power()
    }
    fn set_close_at_signout(&self, on: bool) -> Result<(), String> {
        let home = self.env.storage.home_root(&self.st.data_dir);
        self.env.storage.disks_set_signout_pref(&home, on)
    }
    fn set_usb_compat(&self, on: bool) -> Result<String, String> {
        self.env.need_admin()?;
        let snap = self.env.storage.usb_loss_snapshot();
        let link = snap.link.ok_or("The drive IYAKKI runs from is not a USB drive (or its port could not be read), so there is nothing to change.")?;
        self.env.storage.set_usb_compat(on, &link.id)
    }
    fn new_virtual_disk(&self, size: &str) -> Result<String, String> {
        self.env.need_admin()?;
        let v = self.st.virtual_disks.clone().ok_or("This window makes no virtual disks.")?;
        let bytes = iyakki_core_api::device_types::storage::virt::parse_size(size).ok_or("Write a size such as 8G or 512M.")?;
        let name = v.add(bytes)?;
        *self.devices.borrow_mut() = None;
        Ok(format!("Made the virtual disk {name} ({}).", iyakki_core_api::device_types::storage::human(bytes)))
    }
    fn remove_virtual_disk(&self, name: &str) -> Result<String, String> {
        self.env.need_admin()?;
        let v = self.st.virtual_disks.clone().ok_or("This window makes no virtual disks.")?;
        v.remove(name)?;
        *self.devices.borrow_mut() = None;
        Ok(format!("Removed {name}."))
    }
    fn use_for_data(&self, name: &str) -> Result<String, String> {
        use iyakki_core_api::device_types::storage as st;
        self.env.need_admin()?;
        let all = self.list();
        let dev = all.iter().find(|d| d.name == name).ok_or_else(|| format!("{name} is not a disk of this computer."))?;
        let force = st::eligibility(dev, &all).map_err(|why| format!("Cannot use it: {why}."))?.is_some();
        let (env, dev) = (self.st.clone(), name.to_string());
        self.work.start("Preparing the data disk", move || {
            st::persist(&env.roots, env.mounter.as_ref(), &env.mke2fs, &env.scratch, &dev, force, Some(&env.data_dir)).map(|r| format!("{} is now the IYAKKI data disk ({} files copied). Reboot to start using it.", r.device, r.files_copied))
        })?;
        *self.note.borrow_mut() = None;
        Ok("Working… this takes a few seconds.".to_string())
    }
    fn restart(&self) -> Result<(), String> {
        restart(&self.env)
    }
    /// The panel asks the host to open the DISKS app (`Open::App`); there is nothing for the port to do.
    fn open_disks(&self) {}
}

/// The restart the Storage and Install pages offer: administrators whose policy lets them restart the machine.
fn restart(env: &Env) -> Result<(), String> {
    env.need_admin()?;
    if !env.storage.allows_power() {
        return Err("Your account may not restart the machine.".into());
    }
    env.host.reboot();
    Ok(())
}

// ---- Install ----------------------------------------------------------------------------------------------------------------------------

/// A disk size the way disk makers count it (powers of a thousand: a "64 GB" stick is 64.0 GB).
fn human(b: u64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let (mut v, mut i) = (b as f64, 0);
    while v >= 1000.0 && i < U.len() - 1 {
        v /= 1000.0;
        i += 1;
    }
    if i == 0 { format!("{b} B") } else { format!("{v:.1} {}", U[i]) }
}

pub(crate) struct RealInstall {
    env: Env,
    installer: Arc<dyn Installer>,
    disks: RefCell<Vec<DiskInfo>>,
    source: RefCell<Option<Result<SourceInfo, String>>>,
    table: RefCell<TableChoice>,
    work: Worker<Result<String, String>>,
    progress: Arc<Mutex<(String, u64, u64)>>,
}

area_port!(RealInstall);

impl RealInstall {
    pub(crate) fn new(env: &Env) -> RealInstall {
        RealInstall::with_installer(env, env.os.installer())
    }

    pub(crate) fn with_installer(env: &Env, installer: Arc<dyn Installer>) -> RealInstall {
        let me = RealInstall { env: env.clone(), installer, disks: RefCell::new(Vec::new()), source: RefCell::new(None), table: RefCell::new(TableChoice::Auto), work: Worker::default(), progress: Arc::default() };
        p::InstallPort::rescan(&me);
        me
    }

    fn src(&self) -> Result<SourceInfo, String> {
        match &*self.source.borrow() {
            Some(Ok(s)) => Ok(s.clone()),
            Some(Err(e)) => Err(e.clone()),
            None => Err("Nothing to copy from: this system was not started from an IYAKKI stick made with iyakki-usb --install.".into()),
        }
    }

    fn make_plan(&self, disk: &str, c: &Choices) -> Result<iyakki_core_api::installer::Plan, String> {
        make_plan_with(&self.disks.borrow(), disk, &self.src()?, c, *self.table.borrow(), self.installer.uefi())
    }
}

/// What `InstallPort::source` gives: the path only. The Install panel adds `Copying from ... (the stick this system started from)` itself;
/// the adapter used to add it too and the page read `Copying from Copying from /dev/sda (...) (...)` (KI-12401).
fn install_source_text(path: &std::path::Path) -> String {
    path.display().to_string()
}

impl p::InstallPort for RealInstall {
    fn rescan(&self) {
        let disks = self.installer.disks();
        *self.source.borrow_mut() = Some(self.installer.source(&disks));
        *self.disks.borrow_mut() = disks;
    }
    fn source(&self) -> Result<String, String> {
        self.src().map(|s| install_source_text(&s.path))
    }
    fn disks(&self) -> Vec<InstallDisk> {
        let src = self.src().ok().and_then(|s| s.path.file_name().map(|n| n.to_os_string()));
        self.disks
            .borrow()
            .iter()
            .filter(|d| src.as_deref() != Some(std::ffi::OsStr::new(&d.drive.name)))
            .map(|d| {
                let refusal = self.make_plan(&d.drive.name, &Choices::default()).err().map(|e| e.replacen(&format!("{} cannot be used: ", d.drive.path), "", 1));
                let parts = d.partitions.iter().map(|p| format!("{} {}", p.0, if p.2.is_empty() { human(p.1) } else { p.2.clone() })).collect::<Vec<_>>().join(", ");
                let detail = format!("{}{} · {}", d.drive.model, if d.serial.is_empty() { String::new() } else { format!(" · {}", d.serial) }, refusal.clone().unwrap_or_else(|| if parts.is_empty() { "empty".into() } else { parts }));
                InstallDisk { name: d.drive.name.clone(), path: d.drive.path.clone(), detail, size_text: human(d.drive.size_bytes), removable: d.drive.usb || d.drive.removable, refusal }
            })
            .collect()
    }
    fn table(&self) -> (String, String) {
        let t = *self.table.borrow();
        (t.label().to_string(), t.explain().to_string())
    }
    fn next_table(&self) {
        let t = self.table.borrow().next();
        *self.table.borrow_mut() = t;
    }
    fn plan(&self, disk: &str) -> Result<Vec<String>, String> {
        self.env.need_admin()?;
        self.make_plan(disk, &Choices::default()).map(|p| p.render().lines().map(str::to_string).collect())
    }
    fn confirm_words(&self, disk: &str) -> Option<(String, String)> {
        self.disks.borrow().iter().find(|d| d.drive.name == disk).map(|d| (d.drive.name.clone(), human(d.drive.size_bytes)))
    }
    fn start(&self, disk: &str, c: &InstallChoices, typed_name: &str, typed_size: &str) -> Result<String, String> {
        if !self.env.admin {
            return Err("Only administrators can install.".into());
        }
        let hostname = c.hostname.trim().to_string();
        let choices = Choices { zram: c.zram.trim().to_string(), swapfile: c.swapfile.trim().to_string(), hostname: (!hostname.is_empty()).then_some(hostname) };
        let plan = self.make_plan(disk, &choices)?;
        if !confirmation_ok(typed_name, typed_size, &plan.target.drive) {
            return Err(format!("Type the drive name ({}) and its size ({}) exactly as shown, or press Esc.", plan.target.drive.name, human(plan.target.drive.size_bytes)));
        }
        let (env, prog, path) = (self.installer.clone(), self.progress.clone(), plan.target.drive.path.clone());
        *lock(&prog) = ("Starting".into(), 0, 1);
        // the person's press (Install, with the drive name and size typed) goes with the job: the job thread is not inside the dispatch (KI-7210)
        let press = iyakki_core_api::guarded::gesture_ticket();
        self.work.start("Installing", move || {
            let work = move || env.execute(&plan, &mut |p| *lock(&prog) = (p.phase.label().to_string(), p.done, p.total)).map(|r| format!("IYAKKI is installed on {path}. Remove the USB stick and restart; the first start asks you to create the first account. {}", r.checks_line()).trim_end().to_string());
            match press {
                Some(t) => t.redeem(work),
                None => work(),
            }
        })?;
        Ok("The installation has started. Do not switch the computer off.".into())
    }
    fn poll(&self) -> InstallState {
        if let Some(r) = self.work.take() {
            return InstallState::Finished(r.and_then(|x| x));
        }
        match self.work.busy() {
            Some(_) => {
                let (phase, done, total) = lock(&self.progress).clone();
                InstallState::Running { phase, done, total }
            }
            None => InstallState::Idle,
        }
    }
    fn allows_power(&self) -> bool {
        self.env.storage.allows_power()
    }
    fn restart(&self) -> Result<(), String> {
        restart(&self.env)
    }
}

// ---- System update ----------------------------------------------------------------------------------------------------------------------

/// What an update job brings back.
enum UpdDone {
    Said(Result<String, String>),
}

pub(crate) struct RealUpdates {
    env: Env,
    centre: RefCell<Option<Arc<dyn UpdateCentre>>>,
    /// Folders to look in instead of the usual mount points (a test).
    roots: Option<Vec<PathBuf>>,
    boot_id: Option<String>,
    found: RefCell<Vec<UpdateFound>>,
    work: Worker<UpdDone>,
    review: Arc<Mutex<Option<iyakki_agent_api::ComponentReview>>>,
    /// Which job is running (what the finished sentence goes with).
    job: RefCell<Option<UpdJob>>,
}

area_port!(RealUpdates);

/// Where USB sticks and other drives appear when they are mounted.
fn mount_dirs() -> Vec<PathBuf> {
    let mut out = Vec::new();
    let subs = |p: &str| -> Vec<PathBuf> { std::fs::read_dir(p).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.path()).collect() };
    for base in ["/media", "/mnt"] {
        out.extend(subs(base));
    }
    for u in subs("/run/media") {
        out.extend(subs(&u.to_string_lossy()));
    }
    out.truncate(16);
    out
}

fn trust_from(t: &UpdateTrust) -> Trust {
    match t {
        UpdateTrust::Signed => Trust::Signed,
        UpdateTrust::Unsigned => Trust::Unsigned,
        UpdateTrust::Bad(_) => Trust::Bad,
    }
}

fn pack_from(f: &UpdateFound) -> Pack {
    Pack { id: f.dir.display().to_string(), version: f.version.clone(), variant: f.variant.clone(), trust: trust_from(&f.trust), dir: f.dir.display().to_string() }
}

impl RealUpdates {
    pub(crate) fn new(env: &Env) -> RealUpdates {
        RealUpdates { env: env.clone(), centre: RefCell::new(None), roots: None, boot_id: None, found: RefCell::new(Vec::new()), work: Worker::default(), review: Arc::default(), job: RefCell::new(None) }
    }

    /// A test hands another engine, places to look and boot id here.
    #[cfg(test)]
    pub(crate) fn with_centre(mut self, centre: Arc<dyn UpdateCentre>, roots: Vec<PathBuf>, boot_id: &str) -> RealUpdates {
        *self.centre.borrow_mut() = Some(centre);
        self.roots = Some(roots);
        self.boot_id = Some(boot_id.into());
        self
    }

    fn centre(&self) -> Arc<dyn UpdateCentre> {
        let data = self.env.dir.clone();
        self.centre.borrow_mut().get_or_insert_with(|| crate::agent().host_probe().update_centre(&data)).clone()
    }

    fn pack(&self, id: &str) -> Result<UpdateFound, String> {
        self.found.borrow().iter().find(|f| f.dir.display().to_string() == id).cloned().ok_or_else(|| "That update is not in the list any more: look again.".to_string())
    }

    fn save_check(&self, what: &str, f: impl FnOnce(&mut chk::CheckSettings)) -> Result<(), String> {
        let mut f = Some(f);
        self.env
            .updates
            .settings_update(&mut |s| {
                if let Some(f) = f.take() {
                    f(&mut s.update_check)
                }
            })
            .map_err(|e| e.message())?;
        self.env.audit("settings.update_check", what);
        Ok(())
    }

    fn check_settings(&self) -> chk::CheckSettings {
        self.env.updates.settings_get().update_check
    }
}

/// The versions the core served, or None when it served none (F-SDK-7498, KI-3922). A real update centre always knows the version that
/// runs; the trait's quiet default (what the UI program gets when the core does not serve the call) has both versions empty, and
/// reading its `previous: None` as "no previous version is kept" told the person something false.
/// Also the Developer page's summary uses it (F-SDK-7503), so both pages tell "not served" apart the same way.
pub(super) fn served_versions(c: &dyn UpdateCentre) -> Option<iyakki_agent_api::UpdateVersions> {
    let v = c.versions();
    (!v.running.is_empty() || !v.on_disk.is_empty()).then_some(v)
}

/// Said when the kept version cannot be read, instead of "nothing to roll back to" (F-SDK-7498).
const ROLLBACK_NOT_SERVED: &str = "The page cannot read the kept version from the core, so it cannot roll back now. Choose Retry on the page.";

impl p::UpdatesPort for RealUpdates {
    /// None: the core did not serve the versions (the page says so and offers Retry); never "there is none".
    fn versions(&self) -> Option<Versions> {
        let v = served_versions(&*self.centre())?;
        Some(Versions { on_disk: v.on_disk, running: v.running, variant: v.variant, previous: v.previous, interrupted: v.interrupted })
    }
    fn notice(&self) -> Option<String> {
        let c = self.centre();
        let v = c.versions();
        let boot_id = self.boot_id.clone().unwrap_or_else(|| crate::agent().host_probe().boot_id_now());
        c.after_boot(&v.running, &boot_id)
    }
    fn find(&self, folder: &str) -> Vec<Pack> {
        let c = self.centre();
        let mut roots = self.roots.clone().unwrap_or_else(mount_dirs);
        // signed update files opened by the person or the assistant are unpacked here (F-UPD-01)
        roots.push(crate::agent().sysupdate_staged_root(&c.data()));
        if !folder.trim().is_empty() {
            roots.insert(0, PathBuf::from(folder.trim()));
        }
        let mut found: Vec<UpdateFound> = Vec::new();
        for r in roots {
            for f in c.find_packs(&r) {
                if !found.iter().any(|x| x.dir == f.dir) {
                    found.push(f);
                }
            }
        }
        let packs = found.iter().map(pack_from).collect();
        *self.found.borrow_mut() = found;
        packs
    }
    fn preview(&self, id: &str) -> Result<Preview, String> {
        let f = self.pack(id)?;
        self.centre().preview(&f).map(|v| Preview { from: v.from, lines: v.lines, confirm: v.confirm })
    }
    fn open_file(&self, path: &str) -> Result<Pack, String> {
        if !self.env.admin {
            return Err("only an administrator can open a system update file".into());
        }
        let path = path.trim();
        if path.is_empty() {
            return Err("give the path of the update file".into());
        }
        let staged = self.centre().open_file(std::path::Path::new(path))?;
        Ok(pack_from(&staged))
    }
    fn fetch(&self, url: &str) -> Result<Pack, String> {
        if !self.env.admin {
            return Err("only an administrator can download a system update".into());
        }
        let url = url.trim();
        if !url.starts_with("https://") {
            return Err("give the https address of the update file (it ends in .tgz; its signature is the same address with .sig added)".into());
        }
        Ok(pack_from(&self.centre().fetch_file(url)?))
    }
    fn start(&self, job: UpdJob, pack: Option<&str>) -> Result<String, String> {
        self.env.need_admin()?;
        if let Some(w) = self.work.busy() {
            return Err(format!("Wait until \u{201C}{w}\u{201D} has finished."));
        }
        let user = self.env.user.clone();
        match job {
            UpdJob::Install => {
                let f = self.pack(pack.ok_or("Choose an update first.")?)?;
                let c = self.centre();
                self.work.start("Installing the update", move || UpdDone::Said(c.install(&f, true, &user)))?;
                Ok("Installing the update…".into())
            }
            UpdJob::Rollback => {
                let c = self.centre();
                // F-SDK-7498: an unserved answer is not "none kept"
                match served_versions(&*c) {
                    None => return Err(ROLLBACK_NOT_SERVED.into()),
                    Some(v) if v.previous.is_none() => {
                        return Err("No previous version is kept on this device, so there is nothing to roll back to.".into());
                    }
                    Some(_) => {}
                }
                self.work.start("Rolling back", move || UpdDone::Said(c.rollback(&user)))?;
                Ok("Rolling back…".into())
            }
            UpdJob::Check => {
                let cur = self.check_settings();
                if cur.mode == chk::Mode::Off {
                    return Err("Checking for updates is off. Switch it on first.".into());
                }
                let v = self.centre().versions();
                let (api, policy) = (self.env.store_api.clone(), self.env.policy.clone());
                self.work.start("Checking for updates", move || {
                    let rep = api.update_check_run(&policy, &user, &cur, &v.running, &v.variant);
                    // the same look at the pinned stores' system components (reads signed lists only), kept for the page's line
                    api.components_check_all();
                    UpdDone::Said(Ok(match (rep.count(), rep.errors.len()) {
                        (0, 0) => "Everything is up to date.".to_string(),
                        (0, e) => format!("Nothing new found, but {e} source(s) could not be reached."),
                        (n, 0) => format!("{n} update(s) available. Nothing was downloaded or installed."),
                        (n, e) => format!("{n} update(s) available; {e} source(s) could not be reached. Nothing was downloaded or installed."),
                    }))
                })?;
                Ok("Checking for updates…".into())
            }
            UpdJob::ComponentsReview => {
                *lock(&self.review) = None;
                let (api, slot) = (self.env.store_api.clone(), self.review.clone());
                let channel = api.components_channel();
                self.work.start("Reading the component list", move || match api.components_review(&channel) {
                    Ok(rev) => {
                        let first = rev.review.text.lines().next().unwrap_or("").to_string();
                        *lock(&slot) = Some(rev);
                        UpdDone::Said(Ok(first))
                    }
                    Err(e) => UpdDone::Said(Err(e)),
                })?;
                Ok("Reading the component list…".into())
            }
            UpdJob::ComponentsApply => {
                let review = lock(&self.review).clone().ok_or("The review is not ready yet.")?;
                let api = self.env.store_api.clone();
                self.work.start("Installing system components", move || UpdDone::Said(api.components_apply(&review, &user)))?;
                // what was reviewed is used once: a new plan needs a new review (and the two buttons go away)
                *lock(&self.review) = None;
                Ok("Installing the components…".into())
            }
        }
        .inspect(|_| *self.job.borrow_mut() = Some(job))
    }
    fn poll(&self) -> UpdState {
        if let Some(r) = self.work.take() {
            *self.job.borrow_mut() = None;
            return UpdState::Finished(r.and_then(|UpdDone::Said(r)| r));
        }
        match self.work.busy() {
            Some(words) => UpdState::Running { words, done: 0, total: 0 },
            None => UpdState::Idle,
        }
    }
    fn check_lines(&self) -> Vec<(String, LineTone)> {
        let cfg = self.check_settings();
        let api = &self.env.store_api;
        let mut out = vec![(format!("Checking for updates: {}.{}", cfg.mode.label(), if cfg.system_url.is_empty() { " Apps in your store sources are checked; no system update list is set." } else { " Your apps and the system update list are checked." }), LineTone::Plain)];
        if let Some((name, _)) = api.update_announce_stores().into_iter().find(|(_, url)| *url == cfg.system_url) {
            out.push((format!("The update list is the announcement of {name} (signed with the key you confirmed)."), LineTone::Muted));
        }
        if cfg.mode == chk::Mode::Daily {
            out.push(("This computer cannot tell a metered connection yet, so a daily check also runs on one.".into(), LineTone::Muted));
        }
        out.push((iyakki_shared::store_compapply::channel_sentence(&api.components_channel()), LineTone::Muted));
        if let Some(r) = api.components_last_result() {
            use iyakki_shared::store_compapply::{result_headline, Outcome};
            let tone = match r.outcome {
                Outcome::Applied => LineTone::Good,
                Outcome::Refused => LineTone::Warn,
                Outcome::Failed | Outcome::RolledBack => LineTone::Bad,
            };
            out.push((result_headline(&r, iyakki_clock::now_unix()), tone));
            out.extend(r.text.lines().take(6).map(|l| (l.to_string(), tone)));
        }
        for l in api.components_check_lines() {
            let newer = !l.ends_with("up to date.") && !l.contains("could not check");
            out.push((l, if newer { LineTone::Warn } else { LineTone::Muted }));
        }
        match api.update_report() {
            None => out.push(("Not checked yet. Press Check for updates.".into(), LineTone::Muted)),
            Some(r) => {
                let when = iyakki_shared::store_compapply::ago_text(iyakki_clock::now_unix().saturating_sub(r.checked_at));
                out.push((format!("Last checked {when}. {}", match r.count() { 0 => "Everything is up to date.".to_string(), n => format!("{n} update(s) available. Nothing is downloaded or installed until you do it yourself.") }), if r.count() > 0 { LineTone::Warn } else { LineTone::Good }));
                for u in r.updates.iter().take(6) {
                    let what = match u.kind {
                        chk::Kind::System => format!("System: IYAKKI {} -> {}. Get the update pack and install it from a folder or stick below.{}", u.from, u.to, if u.note.is_empty() { String::new() } else { format!(" {}", u.note) }),
                        chk::Kind::App => format!("App: {} {} -> {} ({}).{}", u.title, u.from, u.to, u.source, if u.needs_review() { format!(" Asks for new permissions: {}. Read them in the STORE before you update.", u.new_permissions.join(", ")) } else { String::new() }),
                    };
                    out.push((what, if u.needs_review() { LineTone::Warn } else { LineTone::Plain }));
                }
                for (src, why) in r.errors.iter().take(3) {
                    out.push((format!("{src}: {why}"), LineTone::Bad));
                }
            }
        }
        out
    }
    fn review_text(&self) -> Option<String> {
        lock(&self.review).as_ref().map(|r| r.review.text.clone())
    }
    fn compat_lines(&self) -> Vec<String> {
        let l = self.env.updates.compat_lines();
        let peers = l.iter().filter(|x| x.starts_with("peer ")).count();
        let dep = l.iter().find(|x| x.starts_with("deprecated names:")).cloned().unwrap_or_else(|| format!("{} deprecated name(s) announced", l.iter().filter(|x| x.starts_with("deprecated ")).count()));
        vec![format!("Compatibility: {}", l.first().cloned().unwrap_or_default()), format!("{peers} paired computer(s) shown · {dep}")]
    }
    fn next_check_mode(&self) -> Result<String, String> {
        self.env.need_admin()?;
        let mode = self.check_settings().mode.next();
        self.save_check(&format!("mode={mode:?}"), |s| s.mode = mode)?;
        Ok(format!("Checking for updates: {}.", mode.label()))
    }
    fn next_store(&self) -> Result<String, String> {
        self.env.need_admin()?;
        let cur = self.check_settings();
        let stores = self.env.store_api.update_announce_stores();
        if stores.is_empty() {
            return Err("No store with a checked key is added yet. Add your private store in the STORE (Settings) first.".into());
        }
        let at = stores.iter().position(|(_, url)| *url == cur.system_url).map_or(0, |i| (i + 1) % stores.len());
        let (name, url) = stores[at].clone();
        self.save_check(&format!("system_url={url} (store {name})"), |s| s.system_url = url.clone())?;
        Ok(format!("The update list is now {name}'s announcement{}. Press Check for updates to try it. Nothing is downloaded from it.", if stores.len() > 1 { " (use a store again for the next store)" } else { "" }))
    }
    fn next_channel(&self) -> Result<String, String> {
        use iyakki_shared::store_compapply as ca;
        self.env.need_admin()?;
        let next = ca::next_channel(&self.env.store_api.components_channel());
        self.env.store_api.components_set_channel(next)?;
        *lock(&self.review) = None;
        Ok(format!("{} Press Check for updates to look again.", ca::channel_sentence(next)))
    }
    fn set_source_url(&self, url: &str) -> Result<String, String> {
        self.env.need_admin()?;
        let url = chk::check_url(url)?;
        self.save_check("system_url", |s| s.system_url = url.clone())?;
        Ok(if url.is_empty() { "No system update list: only apps are checked.".to_string() } else { "Address saved. Press Check for updates to try it.".to_string() })
    }
    fn wizards_waiting(&self) -> Vec<String> {
        waiting_lines(&self.env)
    }
    fn github(&self) -> Option<(bool, String)> {
        self.env.store_api.components_github()
    }
    fn layers(&self, history: bool) -> Option<Vec<String>> {
        // the layer records are for administrators (the core's own `layer_versions` tool says the same)
        self.env.need_admin().ok()?;
        Some(self.env.store_api.components_layers(history)).filter(|l| !l.is_empty())
    }
    fn github_set(&self, enabled: Option<bool>, repo: &str) -> Result<String, String> {
        self.env.need_admin()?;
        self.env.store_api.components_github_set(enabled, repo)
    }
    fn review_needs_restart(&self) -> bool {
        lock(&self.review).as_ref().is_some_and(|r| r.review.restart_machine)
    }
    fn allows_power(&self) -> bool {
        self.env.storage.allows_power()
    }
    fn restart(&self) -> Result<(), String> {
        // the same door as the Storage page: administrators whose policy lets them restart; the host checks again
        restart(&self.env)
    }
}

/// One line per setup wizard that an install or update of the person's apps queued, with what it asks and runs when the app is installed.
fn waiting_lines(env: &Env) -> Vec<String> {
    env.store_api
        .pending_wizards(&env.user)
        .iter()
        .map(|w| {
            let pv = &w.pending;
            let what = if w.outline.is_empty() { String::new() } else { format!(": {}", w.outline) };
            format!("{} - {} ({}){what}", pv.app, if pv.title.is_empty() { &pv.wizard } else { &pv.title }, pv.trigger)
        })
        .collect()
}

// ---- Setup steps ------------------------------------------------------------------------------------------------------------------------

pub(crate) struct RealWizard {
    env: Env,
    /// A fake machine for the setup wizards (a test); None: this machine's store.
    be: Option<Arc<dyn Backend>>,
    work: Worker<Result<(), String>>,
}

area_port!(RealWizard);

impl RealWizard {
    pub(crate) fn new(env: &Env) -> RealWizard {
        RealWizard { env: env.clone(), be: None, work: Worker::default() }
    }

    #[cfg(test)]
    pub(crate) fn with_backend(mut self, be: Arc<dyn Backend>) -> RealWizard {
        self.be = Some(be);
        self
    }

    fn backend(&self) -> Arc<dyn Backend> {
        self.be.clone().unwrap_or_else(|| self.env.updates.wizard_backend())
    }

    fn more(&self) -> usize {
        if self.be.is_some() { self.backend().pending().len() } else { self.env.store_api.pending_wizards(&self.env.user).len() }
    }
}

impl p::WizardPort for RealWizard {
    fn open(&self) -> Result<(), String> {
        let be = self.backend();
        if screen::shown(&*be).is_some_and(|s| !matches!(s.view, View::Finished(_))) {
            return Ok(());
        }
        let first = if self.be.is_some() { be.pending().into_iter().next().map(|(app, wizard, _, _)| (app, wizard, None)) } else { self.env.store_api.pending_wizards(&self.env.user).into_iter().next().map(|w| (w.pending.app, w.pending.wizard, w.pending.from_version)) };
        let Some((app, wizard, from)) = first else { return Err("No setup is waiting.".into()) };
        screen::open(&*be, &app, &wizard, from.as_deref()).map_err(|e| format!("The setup of {app} cannot start: {e}"))
    }
    fn available(&self) -> bool {
        !waiting_lines(&self.env).is_empty() || self.be.as_ref().is_some_and(|b| !b.pending().is_empty()) || screen::shown(&*self.backend()).is_some_and(|s| !matches!(s.view, View::Finished(_)))
    }
    fn step(&self) -> Option<WizStep> {
        let shown = screen::shown(&*self.backend())?;
        let app = shown.app.clone();
        Some(match shown.view {
            View::Form { title, fields, .. } => WizStep::Form {
                app,
                title,
                fields: fields.iter().map(|f| WizField { id: f.id.clone(), label: f.label.clone(), kind: f.kind.clone(), help: f.help.clone(), required: f.required, choices: f.choices.clone(), value: if f.kind == "secret" { String::new() } else { f.value.as_ref().map(|v| v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string())).unwrap_or_default() } }).collect(),
            },
            View::Working { .. } => WizStep::Working { app, steps: shown.upcoming },
            View::Summary { title, text } => WizStep::Summary { app, title, text },
            View::Finished(State::Done) => WizStep::Finished { app, outcome: WizOutcome::Done { more: self.more() } },
            View::Finished(State::Failed(e)) => WizStep::Finished { app, outcome: WizOutcome::Failed(e) },
            View::Finished(State::Cancelled) => WizStep::Finished { app, outcome: WizOutcome::Cancelled },
            View::Finished(State::Running) => return None,
        })
    }
    fn answer(&self, values: &[(String, WizValue)]) -> Result<(), Vec<(String, String)>> {
        let map: BTreeMap<String, serde_json::Value> = values
            .iter()
            .map(|(id, v)| {
                let v = match v {
                    WizValue::Text(t) => serde_json::Value::String(t.clone()),
                    WizValue::Secret(s) => serde_json::Value::String(s.expose().to_string()),
                    WizValue::Bool(b) => serde_json::Value::Bool(*b),
                };
                (id.clone(), v)
            })
            .collect();
        screen::answer(&*self.backend(), &map)
    }
    fn cancel(&self) {
        screen::cancel(&*self.backend());
    }
    fn run_steps(&self) -> Result<(), String> {
        let be = self.backend();
        self.work.start("Running the setup steps", move || screen::run_steps(&*be).map(|_| ()))
    }
    fn poll(&self) -> Option<Result<(), String>> {
        self.work.take().map(|r| r.and_then(|x| x))
    }
    fn finish(&self) -> Result<(), String> {
        screen::finish(&*self.backend())
    }
    fn waiting(&self) -> Vec<String> {
        waiting_lines(&self.env)
    }
}

#[cfg(test)]
mod install_source_tests {
    use super::install_source_text;

    #[test]
    fn the_install_source_is_the_path_only_because_the_panel_adds_the_sentence() {
        // KI-12401: the sentence was in the adapter and in the panel, so it showed twice
        let t = install_source_text(std::path::Path::new("/dev/sda"));
        assert_eq!(t, "/dev/sda");
        assert!(!t.contains("Copying from"));
    }
}
