//! The ports of the `data` Settings area (plan `docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md`, 2.2 and 2.4): what the Backup, Storage, Install,
//! System update and Setup pages ask of the machine, and an in-memory fake of each. The crate never touches the machine: the real implementation of
//! each trait is the shell adapter's. The ports carry plain values and plain sentences (the real port makes every sentence the old page composed from
//! an engine type). A job that takes time is started with one call and read with a polled call (`poll`), so the page never waits and starts no thread.
//!
//! A secret (a passphrase, a typed setup answer) travels only as a [`Secret`]: it prints as dots, is overwritten when dropped and is never part of an
//! audit line, a message or a `Debug` text.

use std::sync::{Arc, Mutex};

/// A typed secret: dots in `Debug`, overwritten when dropped.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(s: &str) -> Secret {
        Secret(s.to_string())
    }
    /// The words, for the one call that needs them.
    pub fn expose(&self) -> &str {
        &self.0
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn chars(&self) -> usize {
        self.0.chars().count()
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(****)")
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        // overwrite before the memory is given back
        let mut b = std::mem::take(&mut self.0).into_bytes();
        for x in b.iter_mut() {
            *x = 0;
        }
    }
}

/// What every page of the area asks: who the person is and the audit log.
pub trait AreaPort {
    /// The person is an administrator.
    fn is_admin(&self) -> bool;
    /// One line of the audit log (the action name and what was done; never a secret).
    fn audit(&self, action: &str, detail: &str);
}

/// A shared list of audit lines (the fakes keep them here).
pub type AuditLog = Arc<Mutex<Vec<(String, String)>>>;

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

// ---- Backup -------------------------------------------------------------------------------------------------------------------------------

/// One thing a backup holds (or a backup file holds).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackupArea {
    pub id: String,
    pub label: String,
    pub files: usize,
    pub bytes: u64,
    /// Why some files are left out, if any are.
    pub skipped: Option<String>,
}

/// A backup file that was read through and verified.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackupContents {
    pub file: String,
    pub account: String,
    pub same_account: bool,
    pub summary: String,
    pub areas: Vec<BackupArea>,
}

/// The scheduled backup, as the form shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScheduleView {
    pub every_days: u32,
    pub hour: u32,
    pub dest: String,
    pub keep: u32,
    pub passphrase_file: String,
    pub share: String,
    pub credentials_file: String,
    pub full_every: u32,
    pub enabled: bool,
}

/// One piece of work for the backup engine. Passphrases are [`Secret`]s.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BackupJob {
    Make { dest: String, areas: Vec<String>, passphrase: Option<Secret> },
    Open { file: String, passphrase: Option<Secret> },
    /// Restore areas of the opened file.
    Restore { areas: Vec<String>, other_account: bool },
    Share { address: String, credentials_file: String, areas: Vec<String>, passphrase: Option<Secret> },
    System { dest: String, passphrase: Secret },
    Link { dest: String, chain: Vec<String>, areas: Vec<String>, passphrase: Option<Secret> },
    SystemRestore { file: String, passphrase: Secret },
    ChainRestore { chain: Vec<String>, areas: Vec<String>, passphrase: Option<Secret> },
}

/// What the engine is doing.
#[derive(Clone, Debug, PartialEq)]
pub enum BackupState {
    Idle,
    /// Words, and how far a backup has come (`done` of `total`; total 0: still counting).
    Running { words: String, done: u64, total: u64 },
    /// The sentence to show, or why it failed; for a read file also what is in it.
    Finished(Result<(String, Option<BackupContents>), String>),
}

pub trait BackupPort: AreaPort {
    /// The areas a backup would take now, with sizes.
    fn areas(&self) -> Result<Vec<BackupArea>, String>;
    /// All area ids, in the order of the page.
    fn all_area_ids(&self) -> Vec<String>;
    /// This account may back up or restore the machine's own settings and keys.
    fn may_manage_settings(&self) -> bool;
    /// The folder offered first.
    fn default_folder(&self) -> String;
    fn schedule(&self) -> ScheduleView;
    /// The sentence that describes the schedule.
    fn schedule_text(&self) -> String;
    fn save_schedule(&self, s: &ScheduleView) -> Result<String, String>;
    /// Switch the schedule off; false when there was none.
    fn schedule_off(&self) -> Result<bool, String>;
    /// Start a job; refused when one runs or the input is not allowed.
    fn start(&self, job: BackupJob) -> Result<(), String>;
    /// Ask the running backup to stop (the half file is removed).
    fn stop(&self);
    /// Read the state; a finished state is returned once.
    fn poll(&self) -> BackupState;
    /// Let go of the opened backup file.
    fn close_file(&self);
    /// The passphrase length needed.
    fn min_passphrase(&self) -> usize {
        8
    }
}

#[derive(Default)]
struct BackupInner {
    areas: Vec<BackupArea>,
    /// F-SDK-7498: the core does not answer the list of areas (the reason), while set.
    areas_refused: Option<String>,
    jobs: Vec<BackupJob>,
    state: Option<BackupState>,
    running: Option<(String, u64, u64)>,
    schedule: Option<ScheduleView>,
    refuse: Option<String>,
    stopped: bool,
    closed: usize,
    manage: bool,
    admin: bool,
}

/// The in-memory backup port: the tests finish the running job by hand with [`MemBackup::finish`].
#[derive(Clone)]
pub struct MemBackup {
    inner: Arc<Mutex<BackupInner>>,
    pub audit: AuditLog,
}

impl MemBackup {
    /// F-SDK-7498: from now on the list of areas is not answered by the core (the reason is what the port says).
    pub fn refuse_areas(&self, why: &str) {
        lock(&self.inner).areas_refused = Some(why.to_string());
    }
    /// F-SDK-7498: the core answers with this list of areas (empty answers are a real answer).
    pub fn set_areas(&self, areas: Vec<BackupArea>) {
        lock(&self.inner).areas = areas;
    }
    pub fn new(admin: bool) -> MemBackup {
        let areas = ["settings", "notes", "flows", "recordings"].iter().enumerate().map(|(i, id)| BackupArea { id: id.to_string(), label: format!("Your {id}"), files: 3 + i, bytes: 1000 * (i as u64 + 1), skipped: (i == 3).then(|| "big file left out".to_string()) }).collect();
        let inner = BackupInner { areas, areas_refused: None, manage: admin, admin, schedule: Some(ScheduleView { every_days: 1, hour: 2, dest: String::new(), keep: 5, passphrase_file: String::new(), share: String::new(), credentials_file: String::new(), full_every: 0, enabled: false }), ..Default::default() };
        MemBackup { inner: Arc::new(Mutex::new(inner)), audit: Default::default() }
    }
    pub fn jobs(&self) -> Vec<BackupJob> {
        lock(&self.inner).jobs.clone()
    }
    pub fn set_running(&self, words: &str, done: u64, total: u64) {
        lock(&self.inner).running = Some((words.into(), done, total));
    }
    /// The running job ends with this result.
    pub fn finish(&self, r: Result<(String, Option<BackupContents>), String>) {
        let mut i = lock(&self.inner);
        i.running = None;
        i.state = Some(BackupState::Finished(r));
    }
    pub fn refuse(&self, why: Option<&str>) {
        lock(&self.inner).refuse = why.map(String::from);
    }
    pub fn stopped(&self) -> bool {
        lock(&self.inner).stopped
    }
    pub fn closed(&self) -> usize {
        lock(&self.inner).closed
    }
    pub fn audited(&self) -> Vec<(String, String)> {
        lock(&self.audit).clone()
    }
    pub fn schedule_text_enabled(&self) -> bool {
        self.schedule().enabled
    }
}

impl AreaPort for MemBackup {
    fn is_admin(&self) -> bool {
        lock(&self.inner).admin
    }
    fn audit(&self, a: &str, d: &str) {
        lock(&self.audit).push((a.into(), d.into()));
    }
}

impl BackupPort for MemBackup {
    fn areas(&self) -> Result<Vec<BackupArea>, String> {
        let i = lock(&self.inner);
        match &i.areas_refused {
            Some(why) => Err(why.clone()),
            None => Ok(i.areas.clone()),
        }
    }
    fn all_area_ids(&self) -> Vec<String> {
        lock(&self.inner).areas.iter().map(|a| a.id.clone()).collect()
    }
    fn may_manage_settings(&self) -> bool {
        lock(&self.inner).manage
    }
    fn default_folder(&self) -> String {
        "/media/stick".into()
    }
    fn schedule(&self) -> ScheduleView {
        lock(&self.inner).schedule.clone().expect("the fake always has a schedule")
    }
    fn schedule_text(&self) -> String {
        let s = self.schedule();
        if s.enabled {
            format!("Scheduled: every {} day(s) at {}:00 to {}.", s.every_days, s.hour, s.dest)
        } else {
            "There is no scheduled backup.".into()
        }
    }
    fn save_schedule(&self, s: &ScheduleView) -> Result<String, String> {
        if let Some(e) = lock(&self.inner).refuse.clone() {
            return Err(e);
        }
        let mut s = s.clone();
        s.enabled = true;
        lock(&self.inner).schedule = Some(s.clone());
        Ok(format!("Scheduled: every {} day(s) at {}:00.", s.every_days, s.hour))
    }
    fn schedule_off(&self) -> Result<bool, String> {
        let mut i = lock(&self.inner);
        let s = i.schedule.as_mut().ok_or("no schedule")?;
        let was = s.enabled;
        s.enabled = false;
        Ok(was)
    }
    fn start(&self, job: BackupJob) -> Result<(), String> {
        let mut i = lock(&self.inner);
        if let Some(e) = i.refuse.clone() {
            return Err(e);
        }
        if i.running.is_some() {
            return Err("A backup job is already running.".into());
        }
        i.jobs.push(job);
        i.running = Some(("Working".into(), 0, 0));
        Ok(())
    }
    fn stop(&self) {
        lock(&self.inner).stopped = true;
    }
    fn poll(&self) -> BackupState {
        let mut i = lock(&self.inner);
        if let Some(s) = i.state.take() {
            return s;
        }
        match &i.running {
            Some((w, d, t)) => BackupState::Running { words: w.clone(), done: *d, total: *t },
            None => BackupState::Idle,
        }
    }
    fn close_file(&self) {
        lock(&self.inner).closed += 1;
    }
}

// ---- Storage ------------------------------------------------------------------------------------------------------------------------------

/// How the boot drive is connected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsbLinkView {
    pub line: String,
    /// The link is slow or behind a hub: the line is shown as a warning.
    pub warn: bool,
    pub advice: String,
    pub compat: bool,
}

/// One disk or partition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceView {
    pub name: String,
    pub label: String,
    pub detail: String,
    pub size: String,
    pub removable: bool,
    pub iyakki_data: bool,
    pub in_use: bool,
    /// A partition of another entry.
    pub part: bool,
    /// Why the disk cannot be used for IYAKKI data (None: it can).
    pub refusal: Option<String>,
    /// What it holds that would be lost.
    pub holds: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StorageView {
    pub location: String,
    /// The data is on a disk (good) or in memory (a warning).
    pub saved: bool,
    pub space: Option<String>,
    pub usb: Option<UsbLinkView>,
    /// A line when the boot drive is unavailable.
    pub loss: Option<String>,
    pub disks_allowed: bool,
    pub open_drives: Vec<String>,
    pub close_at_signout: bool,
    pub virtual_disks: bool,
    pub devices: Vec<DeviceView>,
}

pub trait StoragePort: AreaPort {
    fn view(&self) -> StorageView;
    fn rescan(&self);
    fn allows_power(&self) -> bool;
    fn set_close_at_signout(&self, on: bool) -> Result<(), String>;
    fn set_usb_compat(&self, on: bool) -> Result<String, String>;
    fn new_virtual_disk(&self, size: &str) -> Result<String, String>;
    fn remove_virtual_disk(&self, name: &str) -> Result<String, String>;
    /// Erase the disk and use it for IYAKKI data.
    fn use_for_data(&self, name: &str) -> Result<String, String>;
    fn restart(&self) -> Result<(), String>;
    /// Show the DISKS app (mount, unmount, eject, partitions).
    fn open_disks(&self);
}

struct StorageInner {
    view: StorageView,
    calls: Vec<String>,
    refuse: Option<String>,
    admin: bool,
    power: bool,
}

#[derive(Clone)]
pub struct MemStorage {
    inner: Arc<Mutex<StorageInner>>,
    pub audit: AuditLog,
}

impl MemStorage {
    pub fn new(admin: bool) -> MemStorage {
        let dev = |n: &str, part: bool, refusal: Option<&str>, holds: Option<&str>| DeviceView { name: n.into(), label: format!("Drive {n}"), detail: "Fake disk".into(), size: "64.0 GB".into(), removable: !part, iyakki_data: false, in_use: false, part, refusal: refusal.map(String::from), holds: holds.map(String::from) };
        let view = StorageView {
            location: "Saved to disk (sda). Your accounts, settings, vaults, documents and chats survive power-off.".into(),
            saved: true,
            space: Some("10.0 GB free of 64.0 GB".into()),
            usb: Some(UsbLinkView { line: "The drive runs at 5 Gbit/s on USB port 2, UAS (fast).".into(), warn: false, advice: String::new(), compat: false }),
            loss: None,
            disks_allowed: true,
            open_drives: vec![],
            close_at_signout: true,
            virtual_disks: false,
            devices: vec![dev("sdb", false, None, None), dev("sdb1", true, Some("it is a partition"), None), dev("sdc", false, None, Some("Windows"))],
        };
        MemStorage { inner: Arc::new(Mutex::new(StorageInner { view, calls: vec![], refuse: None, admin, power: true })), audit: Default::default() }
    }
    pub fn calls(&self) -> Vec<String> {
        lock(&self.inner).calls.clone()
    }
    pub fn refuse(&self, why: Option<&str>) {
        lock(&self.inner).refuse = why.map(String::from);
    }
    pub fn edit(&self, f: impl FnOnce(&mut StorageView)) {
        f(&mut lock(&self.inner).view);
    }
    pub fn set_power(&self, on: bool) {
        lock(&self.inner).power = on;
    }
    pub fn audited(&self) -> Vec<(String, String)> {
        lock(&self.audit).clone()
    }
    fn call(&self, what: String) -> Result<(), String> {
        let mut i = lock(&self.inner);
        i.calls.push(what);
        i.refuse.clone().map_or(Ok(()), Err)
    }
}

impl AreaPort for MemStorage {
    fn is_admin(&self) -> bool {
        lock(&self.inner).admin
    }
    fn audit(&self, a: &str, d: &str) {
        lock(&self.audit).push((a.into(), d.into()));
    }
}

impl StoragePort for MemStorage {
    fn view(&self) -> StorageView {
        lock(&self.inner).view.clone()
    }
    fn rescan(&self) {
        lock(&self.inner).calls.push("rescan".into());
    }
    fn allows_power(&self) -> bool {
        lock(&self.inner).power
    }
    fn set_close_at_signout(&self, on: bool) -> Result<(), String> {
        self.call(format!("signout {on}"))?;
        lock(&self.inner).view.close_at_signout = on;
        Ok(())
    }
    fn set_usb_compat(&self, on: bool) -> Result<String, String> {
        self.call(format!("compat {on}"))?;
        if let Some(u) = lock(&self.inner).view.usb.as_mut() {
            u.compat = on;
        }
        Ok(if on { "Compatible USB mode is on from the next start.".into() } else { "Compatible USB mode is off from the next start.".into() })
    }
    fn new_virtual_disk(&self, size: &str) -> Result<String, String> {
        self.call(format!("new {size}"))?;
        Ok(format!("Made a virtual disk of {size}."))
    }
    fn remove_virtual_disk(&self, name: &str) -> Result<String, String> {
        self.call(format!("remove {name}"))?;
        Ok(format!("Removed {name}."))
    }
    fn use_for_data(&self, name: &str) -> Result<String, String> {
        self.call(format!("use {name}"))?;
        Ok(format!("{name} now holds your data."))
    }
    fn restart(&self) -> Result<(), String> {
        self.call("restart".into())
    }
    fn open_disks(&self) {
        lock(&self.inner).calls.push("disks".into());
    }
}

// ---- Install ------------------------------------------------------------------------------------------------------------------------------

/// A disk IYAKKI could be put on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallDisk {
    pub name: String,
    pub path: String,
    pub detail: String,
    pub size_text: String,
    pub removable: bool,
    /// Why this disk may not be used (None: it may).
    pub refusal: Option<String>,
}

/// The questions of the install form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallChoices {
    pub zram: String,
    pub swapfile: String,
    pub hostname: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum InstallState {
    Idle,
    Running { phase: String, done: u64, total: u64 },
    Finished(Result<String, String>),
}

pub trait InstallPort: AreaPort {
    fn rescan(&self);
    /// Where IYAKKI is copied from, or why nothing can be installed.
    fn source(&self) -> Result<String, String>;
    fn disks(&self) -> Vec<InstallDisk>;
    /// The partition table choice: its label and the line that explains it.
    fn table(&self) -> (String, String);
    fn next_table(&self);
    /// The plan for a disk, one line each (nothing is written).
    fn plan(&self, disk: &str) -> Result<Vec<String>, String>;
    /// The words the person must type to erase the disk: its drive name and its size.
    fn confirm_words(&self, disk: &str) -> Option<(String, String)>;
    /// Check the typed words and start the installation.
    fn start(&self, disk: &str, c: &InstallChoices, typed_name: &str, typed_size: &str) -> Result<String, String>;
    fn poll(&self) -> InstallState;
    fn allows_power(&self) -> bool;
    fn restart(&self) -> Result<(), String>;
}

struct InstallInner {
    source: Result<String, String>,
    disks: Vec<InstallDisk>,
    table: usize,
    started: Vec<(String, InstallChoices)>,
    state: Option<InstallState>,
    running: Option<(String, u64, u64)>,
    restarts: usize,
    power: bool,
    admin: bool,
    /// F-SDK-9976: the core gives no confirmation words for any disk.
    no_words: bool,
}

#[derive(Clone)]
pub struct MemInstall {
    inner: Arc<Mutex<InstallInner>>,
    pub audit: AuditLog,
}

const TABLES: [(&str, &str); 3] = [("Auto", "Uses GPT on a computer that starts with UEFI and MBR otherwise."), ("GPT", "A GPT table with an EFI partition."), ("MBR", "An old style table for computers that start with BIOS.")];

impl MemInstall {
    pub fn new(admin: bool) -> MemInstall {
        let d = |n: &str, refusal: Option<&str>| InstallDisk { name: n.into(), path: format!("/dev/{n}"), detail: "Fake SSD".into(), size_text: "64.0 GB".into(), removable: false, refusal: refusal.map(String::from) };
        MemInstall { inner: Arc::new(Mutex::new(InstallInner { source: Ok("/dev/sda".into()), disks: vec![d("nvme0n1", None), d("sdb", Some("it is too small"))], table: 0, started: vec![], state: None, running: None, restarts: 0, power: true, admin, no_words: false })), audit: Default::default() }
    }
    /// F-SDK-9976: the core does not give the words to type for the erase (`confirm_words` answers `None`).
    pub fn refuse_confirm_words(&self, on: bool) {
        lock(&self.inner).no_words = on;
    }
    pub fn set_source(&self, s: Result<String, String>) {
        lock(&self.inner).source = s;
    }
    pub fn started(&self) -> Vec<(String, InstallChoices)> {
        lock(&self.inner).started.clone()
    }
    pub fn set_running(&self, phase: &str, done: u64, total: u64) {
        lock(&self.inner).running = Some((phase.into(), done, total));
    }
    pub fn finish(&self, r: Result<String, String>) {
        let mut i = lock(&self.inner);
        i.running = None;
        i.state = Some(InstallState::Finished(r));
    }
    pub fn restarts(&self) -> usize {
        lock(&self.inner).restarts
    }
    pub fn set_power(&self, on: bool) {
        lock(&self.inner).power = on;
    }
    pub fn audited(&self) -> Vec<(String, String)> {
        lock(&self.audit).clone()
    }
}

impl AreaPort for MemInstall {
    fn is_admin(&self) -> bool {
        lock(&self.inner).admin
    }
    fn audit(&self, a: &str, d: &str) {
        lock(&self.audit).push((a.into(), d.into()));
    }
}

impl InstallPort for MemInstall {
    fn rescan(&self) {}
    fn source(&self) -> Result<String, String> {
        lock(&self.inner).source.clone()
    }
    fn disks(&self) -> Vec<InstallDisk> {
        lock(&self.inner).disks.clone()
    }
    fn table(&self) -> (String, String) {
        let t = TABLES[lock(&self.inner).table];
        (t.0.into(), t.1.into())
    }
    fn next_table(&self) {
        let mut i = lock(&self.inner);
        i.table = (i.table + 1) % TABLES.len();
    }
    fn plan(&self, disk: &str) -> Result<Vec<String>, String> {
        let i = lock(&self.inner);
        let d = i.disks.iter().find(|d| d.name == disk).ok_or("no such disk")?;
        match &d.refusal {
            Some(r) => Err(format!("{} cannot be used: {r}", d.path)),
            None => Ok(vec![format!("Erase {}", d.path), "Make an EFI partition".into(), "Copy the system".into()]),
        }
    }
    fn confirm_words(&self, disk: &str) -> Option<(String, String)> {
        let i = lock(&self.inner);
        if i.no_words {
            return None;
        }
        i.disks.iter().find(|d| d.name == disk).map(|d| (d.name.clone(), d.size_text.clone()))
    }
    fn start(&self, disk: &str, c: &InstallChoices, typed_name: &str, typed_size: &str) -> Result<String, String> {
        let (n, s) = self.confirm_words(disk).ok_or("no such disk")?;
        if typed_name != n || typed_size != s {
            return Err(format!("Type the drive name ({n}) and its size ({s}) exactly as shown, or press Esc."));
        }
        let mut i = lock(&self.inner);
        i.started.push((disk.into(), c.clone()));
        i.running = Some(("Starting".into(), 0, 1));
        Ok("The installation has started. Do not switch the computer off.".into())
    }
    fn poll(&self) -> InstallState {
        let mut i = lock(&self.inner);
        if let Some(s) = i.state.take() {
            return s;
        }
        match &i.running {
            Some((p, d, t)) => InstallState::Running { phase: p.clone(), done: *d, total: *t },
            None => InstallState::Idle,
        }
    }
    fn allows_power(&self) -> bool {
        lock(&self.inner).power
    }
    fn restart(&self) -> Result<(), String> {
        lock(&self.inner).restarts += 1;
        Ok(())
    }
}

// ---- System update ------------------------------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Versions {
    pub on_disk: String,
    pub running: String,
    pub variant: String,
    pub previous: Option<String>,
    pub interrupted: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trust {
    Signed,
    Unsigned,
    Bad,
}

/// An update pack that was found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pack {
    pub id: String,
    pub version: String,
    pub variant: String,
    pub trust: Trust,
    pub dir: String,
}

/// What installing a pack would do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preview {
    pub from: String,
    pub lines: Vec<String>,
    /// What needs the person's yes.
    pub confirm: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdJob {
    Install,
    Rollback,
    Check,
    ComponentsReview,
    ComponentsApply,
}

#[derive(Clone, Debug, PartialEq)]
pub enum UpdState {
    Idle,
    /// Words, and how far (`done` of `total`, total 0: not known).
    Running { words: String, done: u64, total: u64 },
    Finished(Result<String, String>),
}

/// How a line of the update check is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineTone {
    Plain,
    Muted,
    Warn,
    Good,
    Bad,
}

pub trait UpdatesPort: AreaPort {
    /// The installed versions. None means the core did not serve them (the page says "cannot read this from the core" and offers
    /// Retry); it never means "no previous version is kept", which is `Some` with `previous: None` (F-SDK-7498, KI-3922).
    fn versions(&self) -> Option<Versions>;
    /// What the first start after an update found.
    fn notice(&self) -> Option<String>;
    /// Look for packs (in `folder` when it is not empty, and on the usual places).
    fn find(&self, folder: &str) -> Vec<Pack>;
    fn preview(&self, id: &str) -> Result<Preview, String>;
    fn open_file(&self, path: &str) -> Result<Pack, String>;
    fn fetch(&self, url: &str) -> Result<Pack, String>;
    /// Start a job on the chosen pack (Install) or alone; refused while one runs.
    fn start(&self, job: UpdJob, pack: Option<&str>) -> Result<String, String>;
    fn poll(&self) -> UpdState;
    /// The lines about checking for updates, the channel, the last result and the components.
    fn check_lines(&self) -> Vec<(String, LineTone)>;
    /// The review of the components that `ComponentsReview` read, when ready.
    fn review_text(&self) -> Option<String>;
    fn compat_lines(&self) -> Vec<String>;
    fn next_check_mode(&self) -> Result<String, String>;
    fn next_store(&self) -> Result<String, String>;
    fn next_channel(&self) -> Result<String, String>;
    fn set_source_url(&self, url: &str) -> Result<String, String>;
    /// Setup steps an app brought that wait for a person.
    fn wizards_waiting(&self) -> Vec<String>;
    /// The switch and the address of the GitHub releases source (F-UPD-39): None when the core did not serve it.
    fn github(&self) -> Option<(bool, String)> {
        None
    }
    /// Change the switch and/or the address (empty text keeps the address); the answer is one sentence. The page has already asked the person.
    fn github_set(&self, _enabled: Option<bool>, _repo: &str) -> Result<String, String> {
        Err("GitHub updates are not available here.".into())
    }
    /// The layer versions, the state of each patch and the history, one plain line each (F-UPD-34, F-UPD-35). None: the core did not serve them.
    fn layers(&self, _history: bool) -> Option<Vec<String>> {
        None
    }
    /// The review that `ComponentsReview` read says a part of the boot partition or the system image changes, so the machine must restart.
    fn review_needs_restart(&self) -> bool {
        false
    }
    /// This account may restart the machine (the power door's own policy).
    fn allows_power(&self) -> bool {
        false
    }
    /// Restart the machine through the core's power door (it checks the policy again); the page asked and audits.
    fn restart(&self) -> Result<(), String> {
        Err("Restarting is not available here.".into())
    }
}

type Previews = Vec<(String, Result<Preview, String>)>;

struct UpdInner {
    versions: Option<Versions>,
    packs: Vec<Pack>,
    previews: Previews,
    jobs: Vec<(UpdJob, Option<String>)>,
    state: Option<UpdState>,
    running: Option<(String, u64, u64)>,
    calls: Vec<String>,
    refuse: Option<String>,
    wizards: Vec<String>,
    review: Option<String>,
    admin: bool,
    github: Option<(bool, String)>,
    layers: Option<Vec<String>>,
    layer_asks: Vec<bool>,
    review_restart: bool,
    power: bool,
    restarts: usize,
}

#[derive(Clone)]
pub struct MemUpdates {
    inner: Arc<Mutex<UpdInner>>,
    pub audit: AuditLog,
}

impl MemUpdates {
    pub fn new(admin: bool) -> MemUpdates {
        let pack = Pack { id: "p1".into(), version: "0.2.0".into(), variant: "desktop".into(), trust: Trust::Signed, dir: "/media/stick/update".into() };
        let prev = Preview { from: "0.1.0".into(), lines: vec!["Changes the kernel.".into(), "Needs your yes: another variant.".into()], confirm: vec!["another variant".into()] };
        MemUpdates {
            inner: Arc::new(Mutex::new(UpdInner {
                versions: Some(Versions { on_disk: "0.1.0".into(), running: "0.1.0".into(), variant: "desktop".into(), previous: Some("0.0.9".into()), interrupted: None }),
                packs: vec![pack],
                previews: vec![("p1".into(), Ok(prev))],
                jobs: vec![],
                state: None,
                running: None,
                calls: vec![],
                refuse: None,
                wizards: vec![],
                review: None,
                admin,
                github: Some((false, "meisync/iyakki".into())),
                layers: None,
                layer_asks: vec![],
                review_restart: false,
                power: true,
                restarts: 0,
            })),
            audit: Default::default(),
        }
    }
    pub fn set_github(&self, g: Option<(bool, &str)>) {
        lock(&self.inner).github = g.map(|(e, r)| (e, r.to_string()));
    }
    /// The layer lines the core serves (None: not served).
    pub fn set_layers(&self, l: Option<Vec<String>>) {
        lock(&self.inner).layers = l;
    }
    /// Each read of the layers: whether the history was asked for.
    pub fn layer_asks(&self) -> Vec<bool> {
        lock(&self.inner).layer_asks.clone()
    }
    pub fn set_review_restart(&self, on: bool) {
        lock(&self.inner).review_restart = on;
    }
    pub fn set_power(&self, on: bool) {
        lock(&self.inner).power = on;
    }
    /// How many times the machine was asked to restart.
    pub fn restarts(&self) -> usize {
        lock(&self.inner).restarts
    }
    /// F-SDK-9812: no update pack in sight (the list the page shows is empty and served).
    pub fn without_packs(&self) {
        lock(&self.inner).packs.clear();
    }
    pub fn jobs(&self) -> Vec<(UpdJob, Option<String>)> {
        lock(&self.inner).jobs.clone()
    }
    pub fn calls(&self) -> Vec<String> {
        lock(&self.inner).calls.clone()
    }
    pub fn set_running(&self, words: &str, done: u64, total: u64) {
        lock(&self.inner).running = Some((words.into(), done, total));
    }
    pub fn finish(&self, r: Result<String, String>) {
        let mut i = lock(&self.inner);
        i.running = None;
        i.state = Some(UpdState::Finished(r));
    }
    pub fn refuse(&self, why: Option<&str>) {
        lock(&self.inner).refuse = why.map(String::from);
    }
    pub fn set_wizards(&self, w: &[&str]) {
        lock(&self.inner).wizards = w.iter().map(|s| s.to_string()).collect();
    }
    pub fn set_review(&self, t: Option<&str>) {
        lock(&self.inner).review = t.map(String::from);
    }
    pub fn set_versions(&self, v: Option<Versions>) {
        lock(&self.inner).versions = v;
    }
    pub fn set_packs(&self, p: Vec<Pack>) {
        lock(&self.inner).packs = p;
    }
    pub fn set_preview(&self, id: &str, p: Result<Preview, String>) {
        lock(&self.inner).previews.push((id.into(), p));
    }
    pub fn audited(&self) -> Vec<(String, String)> {
        lock(&self.audit).clone()
    }
    fn call(&self, what: String) -> Result<(), String> {
        let mut i = lock(&self.inner);
        i.calls.push(what);
        i.refuse.clone().map_or(Ok(()), Err)
    }
}

impl AreaPort for MemUpdates {
    fn is_admin(&self) -> bool {
        lock(&self.inner).admin
    }
    fn audit(&self, a: &str, d: &str) {
        lock(&self.audit).push((a.into(), d.into()));
    }
}

impl UpdatesPort for MemUpdates {
    fn layers(&self, history: bool) -> Option<Vec<String>> {
        let mut i = lock(&self.inner);
        i.layer_asks.push(history);
        i.layers.clone()
    }
    fn versions(&self) -> Option<Versions> {
        lock(&self.inner).versions.clone()
    }
    fn notice(&self) -> Option<String> {
        None
    }
    fn find(&self, _folder: &str) -> Vec<Pack> {
        lock(&self.inner).packs.clone()
    }
    fn preview(&self, id: &str) -> Result<Preview, String> {
        lock(&self.inner).previews.iter().rev().find(|p| p.0 == id).map(|p| p.1.clone()).unwrap_or(Err("no such update".into()))
    }
    fn open_file(&self, path: &str) -> Result<Pack, String> {
        self.call(format!("open {path}"))?;
        lock(&self.inner).packs.first().cloned().ok_or_else(|| "nothing".into())
    }
    fn fetch(&self, url: &str) -> Result<Pack, String> {
        self.call(format!("fetch {url}"))?;
        lock(&self.inner).packs.first().cloned().ok_or_else(|| "nothing".into())
    }
    fn start(&self, job: UpdJob, pack: Option<&str>) -> Result<String, String> {
        let mut i = lock(&self.inner);
        if let Some(e) = i.refuse.clone() {
            return Err(e);
        }
        if i.running.is_some() {
            return Err("Another operation is still running.".into());
        }
        i.jobs.push((job, pack.map(String::from)));
        i.running = Some(("Working".into(), 0, 0));
        Ok("Started.".into())
    }
    fn poll(&self) -> UpdState {
        let mut i = lock(&self.inner);
        if let Some(s) = i.state.take() {
            return s;
        }
        match &i.running {
            Some((w, d, t)) => UpdState::Running { words: w.clone(), done: *d, total: *t },
            None => UpdState::Idle,
        }
    }
    fn check_lines(&self) -> Vec<(String, LineTone)> {
        vec![("Checking for updates: daily.".into(), LineTone::Plain), ("Components: all up to date.".into(), LineTone::Muted)]
    }
    fn review_text(&self) -> Option<String> {
        lock(&self.inner).review.clone()
    }
    fn compat_lines(&self) -> Vec<String> {
        vec!["Compatibility: this computer runs 0.1.0".into()]
    }
    fn next_check_mode(&self) -> Result<String, String> {
        self.call("mode".into())?;
        Ok("Checking for updates: weekly.".into())
    }
    fn next_store(&self) -> Result<String, String> {
        self.call("store".into())?;
        Ok("The update list is the announcement of the store.".into())
    }
    fn next_channel(&self) -> Result<String, String> {
        self.call("channel".into())?;
        Ok("Channel: beta.".into())
    }
    fn set_source_url(&self, url: &str) -> Result<String, String> {
        self.call(format!("source {url}"))?;
        Ok("Address saved.".into())
    }
    fn wizards_waiting(&self) -> Vec<String> {
        lock(&self.inner).wizards.clone()
    }
    fn github(&self) -> Option<(bool, String)> {
        lock(&self.inner).github.clone()
    }
    fn github_set(&self, enabled: Option<bool>, repo: &str) -> Result<String, String> {
        self.call(format!("github {enabled:?} {repo}"))?;
        let mut i = lock(&self.inner);
        let g = i.github.as_mut().ok_or("GitHub updates are not available here.")?;
        if let Some(e) = enabled {
            g.0 = e;
        }
        if !repo.is_empty() {
            if !repo.contains('/') {
                return Err("The GitHub address must look like owner/name.".into());
            }
            g.1 = repo.to_string();
        }
        Ok(format!("GitHub release updates are {} (from {}).", if g.0 { "on" } else { "off" }, g.1))
    }
    fn review_needs_restart(&self) -> bool {
        lock(&self.inner).review_restart
    }
    fn allows_power(&self) -> bool {
        lock(&self.inner).power
    }
    fn restart(&self) -> Result<(), String> {
        self.call("restart".into())?;
        lock(&self.inner).restarts += 1;
        Ok(())
    }
}

// ---- Setup wizards ------------------------------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WizField {
    pub id: String,
    pub label: String,
    /// `text`, `secret`, `choice` or `toggle`.
    pub kind: String,
    pub help: String,
    pub required: bool,
    pub choices: Vec<(String, String)>,
    pub value: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WizOutcome {
    Done { more: usize },
    Failed(String),
    Cancelled,
}

/// Where the setup is now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WizStep {
    Form { app: String, title: String, fields: Vec<WizField> },
    /// Steps that run checks or move data: shown first, run after a yes.
    Working { app: String, steps: Vec<String> },
    Summary { app: String, title: String, text: String },
    Finished { app: String, outcome: WizOutcome },
}

/// One answer: a secret travels as a [`Secret`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WizValue {
    Text(String),
    Secret(Secret),
    Bool(bool),
}

pub trait WizardPort: AreaPort {
    /// Open the first waiting setup, or pick up the one that is already running.
    fn open(&self) -> Result<(), String>;
    /// Is there anything to open.
    fn available(&self) -> bool;
    fn step(&self) -> Option<WizStep>;
    /// Answer a question step: the reasons per field when it is refused.
    fn answer(&self, values: &[(String, WizValue)]) -> Result<(), Vec<(String, String)>>;
    fn cancel(&self);
    /// Start the running steps (a polled job).
    fn run_steps(&self) -> Result<(), String>;
    /// The result of the steps, once.
    fn poll(&self) -> Option<Result<(), String>>;
    fn finish(&self) -> Result<(), String>;
    fn waiting(&self) -> Vec<String>;
}

struct WizInner {
    step: Option<WizStep>,
    waiting: Vec<String>,
    answers: Vec<Vec<(String, WizValue)>>,
    refuse_fields: Vec<(String, String)>,
    running: bool,
    done: Option<Result<(), String>>,
    cancelled: usize,
    finished: usize,
    next: Vec<WizStep>,
}

#[derive(Clone)]
pub struct MemWizard {
    inner: Arc<Mutex<WizInner>>,
    pub audit: AuditLog,
}

impl MemWizard {
    pub fn new() -> MemWizard {
        MemWizard { inner: Arc::new(Mutex::new(WizInner { step: None, waiting: vec![], answers: vec![], refuse_fields: vec![], running: false, done: None, cancelled: 0, finished: 0, next: vec![] })), audit: Default::default() }
    }
    /// One setup waits; its steps in order, the first is shown when it is opened.
    pub fn wait_with(&self, steps: Vec<WizStep>) {
        let mut i = lock(&self.inner);
        i.waiting = vec!["notes - Set up notes (install)".into()];
        i.next = steps;
        i.next.reverse();
    }
    pub fn answers(&self) -> Vec<Vec<(String, WizValue)>> {
        lock(&self.inner).answers.clone()
    }
    pub fn refuse_field(&self, id: &str, why: &str) {
        lock(&self.inner).refuse_fields = vec![(id.into(), why.into())];
    }
    pub fn finish_run(&self, r: Result<(), String>) {
        let mut i = lock(&self.inner);
        i.running = false;
        i.done = Some(r);
    }
    pub fn cancelled(&self) -> usize {
        lock(&self.inner).cancelled
    }
    pub fn finished(&self) -> usize {
        lock(&self.inner).finished
    }
    fn advance(i: &mut WizInner) {
        i.step = i.next.pop();
    }
}

impl Default for MemWizard {
    fn default() -> Self {
        MemWizard::new()
    }
}

impl AreaPort for MemWizard {
    fn is_admin(&self) -> bool {
        true
    }
    fn audit(&self, a: &str, d: &str) {
        lock(&self.audit).push((a.into(), d.into()));
    }
}

impl WizardPort for MemWizard {
    fn open(&self) -> Result<(), String> {
        let mut i = lock(&self.inner);
        if i.step.is_none() {
            if i.waiting.is_empty() {
                return Err("No setup is waiting.".into());
            }
            MemWizard::advance(&mut i);
        }
        Ok(())
    }
    fn available(&self) -> bool {
        let i = lock(&self.inner);
        !i.waiting.is_empty() || i.step.as_ref().is_some_and(|s| !matches!(s, WizStep::Finished { .. }))
    }
    fn step(&self) -> Option<WizStep> {
        lock(&self.inner).step.clone()
    }
    fn answer(&self, values: &[(String, WizValue)]) -> Result<(), Vec<(String, String)>> {
        let mut i = lock(&self.inner);
        i.answers.push(values.to_vec());
        if !i.refuse_fields.is_empty() {
            return Err(i.refuse_fields.clone());
        }
        MemWizard::advance(&mut i);
        Ok(())
    }
    fn cancel(&self) {
        let mut i = lock(&self.inner);
        i.cancelled += 1;
        i.step = Some(WizStep::Finished { app: "notes".into(), outcome: WizOutcome::Cancelled });
    }
    fn run_steps(&self) -> Result<(), String> {
        let mut i = lock(&self.inner);
        if i.running {
            return Err("Another operation is still running.".into());
        }
        i.running = true;
        Ok(())
    }
    fn poll(&self) -> Option<Result<(), String>> {
        let mut i = lock(&self.inner);
        let r = i.done.take();
        if let Some(Ok(())) = &r {
            MemWizard::advance(&mut i);
        }
        r
    }
    fn finish(&self) -> Result<(), String> {
        let mut i = lock(&self.inner);
        i.finished += 1;
        i.waiting.clear();
        i.step = Some(WizStep::Finished { app: "notes".into(), outcome: WizOutcome::Done { more: 0 } });
        Ok(())
    }
    fn waiting(&self) -> Vec<String> {
        lock(&self.inner).waiting.clone()
    }
}
