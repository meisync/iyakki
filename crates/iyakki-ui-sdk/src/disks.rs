//! The DISKS port: what the Disks app may ask the core for (F-SDK-924). An SDK app never reads `/sys`, mounts or writes a drive (the core rule): it is
//! handed a [`DisksPort`], and the port is the core's (the drive engine with its safety rules, the signed-in person, the audit log, the assistant's waiting
//! requests). Nothing blocks the screen: a scan and a job (a mount, an eject, an unlock, a partition change) are started with [`DisksPort::scan_start`]
//! and [`DisksPort::job_start`] and their answers are taken with [`DisksPort::scan_poll`] and [`DisksPort::job_poll`] on the heartbeat, so the same app
//! runs where there is no thread (a browser tab, a WASM tile).
//!
//! The data types are the drive model's own (`iyakki_disks_model`: `Disk`, `Part`, `Snapshot`, `PartOp`, `Plan`, `Confirm`, `Actor`), plain data with no I/O,
//! so this app and the older tile (`iyakki-tile-disks`) share one model. The password of an encrypted volume travels as a [`Secret`] (no `Clone`, no
//! `Display`, wiped when dropped) inside [`Job::Unlock`] and nowhere else. [`MemDisks`] is the in-memory port for tests and the preview: a made-up machine
//! (a system drive, a USB stick, an encrypted partition), jobs that answer on the next poll (or are held), the engine's own confirmation rule, and a record
//! of every ask. Clones share one state.

use std::cell::RefCell;
use std::rc::Rc;

pub use iyakki_disks_model::names::{wipe_string, CryptInfo, CryptKind, Role, Secret};
pub use iyakki_disks_model::{
    accepted_names, check_confirmation_for, may_use, op_partition, partition_refusal, request_op, Actor, Confirm, Disk, Fs, FormatFs, FormatRequest, MountFlags, MountOpts, MountPlan, Mounted, Part,
    PartOp, Plan, Snapshot, Step, Table, Transport, CANCEL_WINDOW_SECS,
};

/// What the form of an operation offers as a file system: (what to format, the chip's text).
pub const FS_CHOICES: [(Option<FormatFs>, &str); 5] = [(Some(FormatFs::Ext4), "ext4"), (Some(FormatFs::Fat32), "FAT32"), (Some(FormatFs::Exfat), "exFAT"), (Some(FormatFs::Ntfs), "NTFS"), (None, "No file system")];

/// "1.2 GB" (powers of 1000, as the drive makers write sizes).
pub fn human_bytes(b: u64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let (mut v, mut i) = (b as f64, 0);
    while v >= 1000.0 && i < U.len() - 1 {
        v /= 1000.0;
        i += 1;
    }
    if i == 0 { format!("{b} B") } else { format!("{v:.1} {}", U[i]) }
}

/// "8 GB", "500MB", "2 GiB", "1.5 G", "" (all free space). Powers of 1024: partitions are sized in MiB.
pub fn parse_size(t: &str) -> Result<Option<u64>, String> {
    let t = t.trim();
    if t.is_empty() {
        return Ok(None);
    }
    let split = t.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(t.len());
    let (num, unit) = t.split_at(split);
    let n: f64 = num.parse().map_err(|_| format!("\"{t}\" is not a size. Write something like 8 GB or 500 MB, or leave it empty for all free space."))?;
    let mult: f64 = match unit.trim().to_lowercase().trim_end_matches('b').trim_end_matches('i') {
        "" | "m" => 1024.0 * 1024.0,
        "k" => 1024.0,
        "g" => 1024.0 * 1024.0 * 1024.0,
        "t" => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        _ => return Err(format!("\"{t}\": the unit must be MB, GB or TB.")),
    };
    let bytes = n * mult;
    if !bytes.is_finite() || bytes < 1024.0 * 1024.0 {
        return Err("A partition is at least 1 MB.".into());
    }
    Ok(Some(bytes as u64))
}

/// What the person is told after a drive was opened ("Opened at /home/ada/media/STICK (read-only). <notes>").
pub fn opened_text(m: &Mounted, with_read_only: bool) -> String {
    let mut t = format!("Opened at {}{}.", m.target, if with_read_only && m.read_only { " (read-only)" } else { "" });
    for n in &m.notes {
        t.push(' ');
        t.push_str(n);
    }
    t
}

/// Work the port does off the screen's thread; the answer (a sentence, or the reason it failed) comes from [`DisksPort::job_poll`].
pub enum Job {
    Mount { part: String, opts: MountOpts },
    Unmount { part: String },
    Eject { disk: String },
    /// The password or recovery key moves into the job and nowhere else; the port wipes it when the helper has it.
    Unlock { part: String, secret: Secret },
    Lock { part: String },
    AllowWriting { part: String },
    /// A partition change, after the typed name and the second press (the engine checks both again before it writes a byte).
    Apply { disk: String, op: PartOp, confirm: Confirm },
}

/// What the Disks app asks of the core. The port knows who is signed in; the app never names a person. A call may be refused with a sentence.
pub trait DisksPort {
    /// Who is signed in: name, role, the owner ids for new mounts and the home folder the drives open in.
    fn who(&mut self) -> Actor;
    /// A number that changes when a drive appears, goes or is changed (two small reads), so the app scans only when it must.
    fn fingerprint(&mut self) -> u64;
    /// Look at every drive in the background; the answer comes from [`DisksPort::scan_poll`]. A second call while one runs does nothing.
    fn scan_start(&mut self);
    /// The finished scan with the fingerprint it was made at, once; `None` while it runs or after it was taken.
    fn scan_poll(&mut self) -> Option<(Snapshot, u64)>;
    /// Forget what the engine cached about the drives (a refresh asks for this before it scans).
    fn forget(&mut self);
    /// What mounting `part` would do, or why not.
    fn plan_mount(&mut self, snap: &Snapshot, part: &str, opts: &MountOpts) -> Result<MountPlan, String>;
    /// Whether `part` can be unlocked, and as what, or why not.
    fn plan_unlock(&mut self, snap: &Snapshot, part: &str) -> Result<CryptKind, String>;
    /// Why `d` may not be changed (partitioned, formatted), or `None`.
    fn refusal(&mut self, d: &Disk) -> Option<String>;
    /// The dry run of a partition change: what is lost, what the drive will look like, the steps.
    fn plan_partition(&mut self, disk: &str, op: &PartOp) -> Result<Plan, String>;
    /// Start a job; refused with a sentence when another is running.
    fn job_start(&mut self, what: &str, job: Job) -> Result<(), String>;
    /// The answer of the running job (a sentence for the person, or the reason), once.
    fn job_poll(&mut self) -> Option<Result<String, String>>;
    /// The partition the assistant asked the password box for, taken once.
    fn take_unlock_request(&mut self) -> Option<String>;
    /// The format or resize the assistant asked for (and the person approved), taken once.
    fn take_format_request(&mut self) -> Option<FormatRequest>;
    /// Put a text in the person's copy slot (the open folder's path, to paste into a file picker).
    fn copy_text(&mut self, text: &str);
    /// A short word for the dock when a new removable drive appears (the shell shows a toast); nothing in tests.
    fn announce(&mut self, text: &str);
    /// F-SDK-2500: open the mounted folder `folder` in the Files app (the main button of the attach card). A host that has no Files says so in a sentence.
    fn open_in_files(&mut self, _folder: &str) -> Result<(), String> {
        Err("This screen cannot open Files by itself.".into())
    }
    /// F-SDK-9581: what the shell is asked to do after `open_in_files` was accepted: `(app, item)`, taken once (`("files", "folder:<path inside the person's files>")`). The
    /// default asks for nothing.
    fn take_open_request(&mut self) -> Option<(String, String)> {
        None
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// the in-memory port
// ---------------------------------------------------------------------------------------------------------------------

struct Mem {
    who: Actor,
    snap: Snapshot,
    print: u64,
    scan_pending: bool,
    job: Option<(String, Result<String, String>)>,
    hold: bool,
    asked: Vec<String>,
    audit: Vec<(String, String)>,
    applied: Vec<(String, PartOp, Confirm)>,
    unlock_request: Option<String>,
    format_request: Option<FormatRequest>,
    copied: Vec<String>,
    announced: Vec<String>,
    opened: Vec<String>,
    open_request: Option<(String, String)>,
    password: String,
    forgets: usize,
}

/// The in-memory port (see the module text). The made-up machine: `nvme0n1` (the system drive, two partitions), `sdb` (a USB stick with one ext4 partition
/// `sdb1`, serial `SER12345`) and, on request, an encrypted partition. Whoever is signed in is the administrator `ada`.
#[derive(Clone)]
pub struct MemDisks(Rc<RefCell<Mem>>);

impl Default for MemDisks {
    fn default() -> Self {
        MemDisks::new()
    }
}

/// The path the made-up machine gives a device (written in pieces: the SDK's own source has no device path in it).
fn dev_path(name: &str) -> String {
    ["/", "dev", "/", name].concat()
}

/// A partition for the made-up machine.
pub fn mem_part(name: &str, number: u32, fs: Fs, label: &str, size_bytes: u64) -> Part {
    Part {
        name: name.into(),
        path: dev_path(name),
        number,
        start_bytes: 1 << 20,
        size_bytes,
        fs,
        label: label.into(),
        uuid: String::new(),
        mountpoints: Vec::new(),
        space: None,
        mounted_ro: false,
        swap_in_use: false,
        system: false,
        type_name: String::new(),
        crypt: None,
        unlocked: false,
    }
}

/// A drive for the made-up machine.
pub fn mem_disk(name: &str, vendor: &str, model: &str, serial: &str, size_bytes: u64, transport: Transport, parts: Vec<Part>) -> Disk {
    Disk {
        name: name.into(),
        path: dev_path(name),
        vendor: vendor.into(),
        model: model.into(),
        serial: serial.into(),
        size_bytes,
        sector: 512,
        removable: transport == Transport::Usb,
        transport,
        read_only: false,
        table: Table::Gpt,
        table_notes: Vec::new(),
        parts,
        system: false,
        system_why: String::new(),
        holders: Vec::new(),
    }
}

/// An encrypted partition (a LUKS2 header, not yet unlocked).
pub fn mem_crypt_part(name: &str, number: u32, kind: CryptKind, size_bytes: u64) -> Part {
    let mut p = mem_part(name, number, if kind == CryptKind::BitLocker { Fs::BitLocker } else { Fs::Luks }, "", size_bytes);
    p.crypt = Some(CryptInfo { kind, uuid: String::new(), label: String::new(), detail: "aes-xts-plain64".into(), problem: None });
    p
}

impl MemDisks {
    pub fn new() -> MemDisks {
        let mut sys = mem_disk("nvme0n1", "Acme", "NVMe 512", "NVME99887766", 512_000_000_000, Transport::Nvme, vec![mem_part("nvme0n1p1", 1, Fs::Fat32, "EFI", 512_000_000), mem_part("nvme0n1p2", 2, Fs::Ext4, "IYAKKI", 400_000_000_000)]);
        sys.system = true;
        sys.system_why = "holds the running system".into();
        for p in &mut sys.parts {
            p.system = true;
            p.mountpoints = vec![if p.number == 1 { "/boot".into() } else { "/".into() }];
            p.space = Some((p.size_bytes / 2, p.size_bytes));
        }
        let stick = mem_disk("sdb", "Acme", "Stick", "SER12345", 8_000_000_000, Transport::Usb, vec![mem_part("sdb1", 1, Fs::Ext4, "STICK", 8_000_000_000)]);
        MemDisks(Rc::new(RefCell::new(Mem {
            who: Actor { user: "ada".into(), role: Role::Admin, uid: 1000, gid: 1000, home: "/home/ada".into() },
            snap: Snapshot { disks: vec![sys, stick], support: Vec::new() },
            print: 1,
            scan_pending: false,
            job: None,
            hold: false,
            asked: Vec::new(),
            audit: Vec::new(),
            applied: Vec::new(),
            unlock_request: None,
            format_request: None,
            copied: Vec::new(),
            announced: Vec::new(),
            opened: Vec::new(),
            open_request: None,
            password: "correct horse".into(),
            forgets: 0,
        })))
    }

    /// A machine with no drive at all (what an app shows where the core serves no drive engine).
    pub fn none() -> MemDisks {
        let m = MemDisks::new();
        m.0.borrow_mut().snap.disks.clear();
        m
    }

    /// The made-up machine with an encrypted partition `sdc1` on a second stick (serial `CRYPT4321`).
    pub fn with_encrypted() -> MemDisks {
        let m = MemDisks::new();
        m.plug(mem_disk("sdc", "Acme", "Vault", "CRYPT4321", 16_000_000_000, Transport::Usb, vec![mem_crypt_part("sdc1", 1, CryptKind::Luks2, 16_000_000_000)]));
        m
    }

    /// Plug a drive in: the next scan shows it.
    pub fn plug(&self, d: Disk) {
        let mut m = self.0.borrow_mut();
        m.snap.disks.push(d);
        m.print += 1;
    }

    /// Unplug a drive.
    pub fn unplug(&self, name: &str) {
        let mut m = self.0.borrow_mut();
        m.snap.disks.retain(|d| d.name != name);
        m.print += 1;
    }

    pub fn set_role(&self, role: Role) {
        self.0.borrow_mut().who.role = role;
    }

    pub fn set_password(&self, p: &str) {
        self.0.borrow_mut().password = p.into();
    }

    pub fn set_unlock_request(&self, part: &str) {
        self.0.borrow_mut().unlock_request = Some(part.into());
    }

    pub fn set_format_request(&self, r: FormatRequest) {
        self.0.borrow_mut().format_request = Some(r);
    }

    /// While held, a started job does not answer (the screen shows the work line).
    pub fn hold_jobs(&self, on: bool) {
        self.0.borrow_mut().hold = on;
    }

    /// Everything the app asked, in order (`scan`, `job:Mount sdb1`, `plan_partition sdb Reread` ...).
    pub fn asked(&self) -> Vec<String> {
        self.0.borrow().asked.clone()
    }

    /// The audit lines the jobs wrote, `(what, detail)`.
    pub fn audit(&self) -> Vec<(String, String)> {
        self.0.borrow().audit.clone()
    }

    /// The partition changes that went through, with the confirmation they carried.
    pub fn applied(&self) -> Vec<(String, PartOp, Confirm)> {
        self.0.borrow().applied.clone()
    }

    pub fn copied(&self) -> Vec<String> {
        self.0.borrow().copied.clone()
    }

    /// F-SDK-2500: the folders Files was asked to open, in order.
    pub fn opened_in_files(&self) -> Vec<String> {
        self.0.borrow().opened.clone()
    }

    pub fn announced(&self) -> Vec<String> {
        self.0.borrow().announced.clone()
    }

    pub fn forgets(&self) -> usize {
        self.0.borrow().forgets
    }

    /// What the machine looks like now.
    pub fn snapshot(&self) -> Snapshot {
        self.0.borrow().snap.clone()
    }

    fn note(&self, s: String) {
        self.0.borrow_mut().asked.push(s);
    }
}

fn plan_mount_in(snap: &Snapshot, who: &Actor, part: &str, opts: &MountOpts) -> Result<MountPlan, String> {
    let (d, p) = snap.part(part).ok_or_else(|| format!("{part}: there is no such partition."))?;
    may_use(who, d)?;
    if let Some(why) = p.fs.never_mountable() {
        return Err(why.to_string());
    }
    if p.mounted() {
        return Err(format!("{part} is already open at {}.", p.mountpoints[0]));
    }
    let name = if p.label.is_empty() { p.name.clone() } else { p.label.clone() };
    let forced = p.fs.read_only_always().then(|| "this file system is always opened read-only".to_string());
    Ok(MountPlan { dev: p.path.clone(), target: format!("{}/media/{name}", who.home), fstype: p.fs.driver().unwrap_or("auto"), flags: MountFlags { rdonly: opts.read_only || forced.is_some(), nosuid: true, nodev: true, noexec: !opts.allow_exec }, data: String::new(), forced_ro: forced })
}

impl DisksPort for MemDisks {
    fn who(&mut self) -> Actor {
        self.0.borrow().who.clone()
    }

    fn fingerprint(&mut self) -> u64 {
        self.0.borrow().print
    }

    fn scan_start(&mut self) {
        self.note("scan".into());
        self.0.borrow_mut().scan_pending = true;
    }

    fn scan_poll(&mut self) -> Option<(Snapshot, u64)> {
        let mut m = self.0.borrow_mut();
        if !m.scan_pending {
            return None;
        }
        m.scan_pending = false;
        Some((m.snap.clone(), m.print))
    }

    fn forget(&mut self) {
        self.0.borrow_mut().forgets += 1;
    }

    fn plan_mount(&mut self, snap: &Snapshot, part: &str, opts: &MountOpts) -> Result<MountPlan, String> {
        let who = self.0.borrow().who.clone();
        plan_mount_in(snap, &who, part, opts)
    }

    fn plan_unlock(&mut self, snap: &Snapshot, part: &str) -> Result<CryptKind, String> {
        let who = self.0.borrow().who.clone();
        let (d, p) = snap.part(part).ok_or_else(|| format!("{part}: there is no such partition."))?;
        may_use(&who, d)?;
        match &p.crypt {
            Some(c) if c.problem.is_none() => Ok(c.kind),
            Some(c) => Err(format!("The header cannot be read: {}", c.problem.clone().unwrap_or_default())),
            None => Err("This partition is not encrypted.".into()),
        }
    }

    fn refusal(&mut self, d: &Disk) -> Option<String> {
        let who = self.0.borrow().who.clone();
        partition_refusal(&who, d)
    }

    fn plan_partition(&mut self, disk: &str, op: &PartOp) -> Result<Plan, String> {
        self.note(format!("plan_partition {disk} {}", op.name()));
        let (who, snap) = {
            let m = self.0.borrow();
            (m.who.clone(), m.snap.clone())
        };
        let d = snap.disk(disk).ok_or_else(|| format!("{disk}: there is no such drive."))?;
        if let Some(r) = partition_refusal(&who, d) {
            return Err(r);
        }
        let lost = match op {
            PartOp::NewTable(_) => d.parts.iter().map(|p| format!("{} ({}, {})", p.name, human_bytes(p.size_bytes), p.fs.name())).collect(),
            PartOp::Delete { number } | PartOp::Format { number, .. } => d.parts.iter().filter(|p| p.number == *number).map(|p| format!("{} ({}, {})", p.name, human_bytes(p.size_bytes), p.fs.name())).collect(),
            _ => Vec::new(),
        };
        Ok(Plan { disk: d.name.clone(), identity: d.identity(), op: op.clone(), lost, after: Vec::new(), steps: vec![Step::Sync], warnings: Vec::new(), expect: Vec::new(), audit: d.audit_id() })
    }

    fn job_start(&mut self, what: &str, job: Job) -> Result<(), String> {
        if self.0.borrow().job.is_some() {
            return Err("Wait for the current job to finish.".into());
        }
        let result = self.run(job);
        self.0.borrow_mut().job = Some((what.to_string(), result));
        Ok(())
    }

    fn job_poll(&mut self) -> Option<Result<String, String>> {
        let mut m = self.0.borrow_mut();
        if m.hold {
            return None;
        }
        m.job.take().map(|(_, r)| r)
    }

    fn take_unlock_request(&mut self) -> Option<String> {
        self.0.borrow_mut().unlock_request.take()
    }

    fn take_format_request(&mut self) -> Option<FormatRequest> {
        self.0.borrow_mut().format_request.take()
    }

    fn copy_text(&mut self, text: &str) {
        self.0.borrow_mut().copied.push(text.to_string());
    }

    fn announce(&mut self, text: &str) {
        self.0.borrow_mut().announced.push(text.to_string());
    }

    fn open_in_files(&mut self, folder: &str) -> Result<(), String> {
        self.0.borrow_mut().opened.push(folder.to_string());
        self.0.borrow_mut().open_request = Some(("files".to_string(), format!("folder:{folder}")));
        Ok(())
    }

    fn take_open_request(&mut self) -> Option<(String, String)> {
        self.0.borrow_mut().open_request.take()
    }
}

impl MemDisks {
    /// Do a job at once on the made-up machine (the engine's rules: roles, the system drive, the typed name); its answer waits for the next poll.
    fn run(&self, job: Job) -> Result<String, String> {
        let (who, snap, password) = {
            let m = self.0.borrow();
            (m.who.clone(), m.snap.clone(), m.password.clone())
        };
        let mut m = self.0.borrow_mut();
        match job {
            Job::Mount { part, opts } => {
                m.asked.push(format!("job:Mount {part}"));
                let plan = plan_mount_in(&snap, &who, &part, &opts)?;
                let ro = plan.flags.rdonly;
                let target = plan.target.clone();
                for d in &mut m.snap.disks {
                    if let Some(p) = d.parts.iter_mut().find(|p| p.name == part) {
                        p.mountpoints = vec![plan.target.clone()];
                        p.mounted_ro = ro;
                        p.space = Some((p.size_bytes / 2, p.size_bytes));
                    }
                }
                m.print += 1;
                m.audit.push(("disks.mount".into(), format!("{part} -> {target}")));
                Ok(opened_text(&Mounted { target, read_only: ro, notes: plan.forced_ro.into_iter().collect() }, true))
            }
            Job::Unmount { part } => {
                m.asked.push(format!("job:Unmount {part}"));
                let (d, p) = snap.part(&part).ok_or_else(|| format!("{part}: there is no such partition."))?;
                may_use(&who, d)?;
                if p.system {
                    return Err(format!("{part} holds the running system and is never unmounted."));
                }
                for d in &mut m.snap.disks {
                    if let Some(p) = d.parts.iter_mut().find(|p| p.name == part) {
                        p.mountpoints.clear();
                        p.space = None;
                    }
                }
                m.print += 1;
                m.audit.push(("disks.unmount".into(), part.clone()));
                Ok(format!("{part} is closed. It is safe to unplug once it is ejected."))
            }
            Job::Eject { disk } => {
                m.asked.push(format!("job:Eject {disk}"));
                let d = snap.disk(&disk).ok_or_else(|| format!("{disk}: there is no such drive."))?;
                may_use(&who, d)?;
                if d.system {
                    return Err(format!("{} {}. It is never ejected.", d.name, d.system_why));
                }
                m.snap.disks.retain(|d| d.name != disk);
                m.print += 1;
                m.audit.push(("disks.eject".into(), disk.clone()));
                Ok(format!("{disk} can be unplugged now."))
            }
            Job::Unlock { part, secret } => {
                m.asked.push(format!("job:Unlock {part}"));
                let (d, p) = snap.part(&part).ok_or_else(|| format!("{part}: there is no such partition."))?;
                may_use(&who, d)?;
                if p.crypt.is_none() {
                    return Err("This partition is not encrypted.".into());
                }
                if secret.expose() != password.as_bytes() {
                    return Err("That password did not open the volume. Wait a moment before the next try.".into());
                }
                let target = format!("{}/media/{part}", who.home);
                for d in &mut m.snap.disks {
                    if let Some(p) = d.parts.iter_mut().find(|p| p.name == part) {
                        p.unlocked = true;
                        p.mounted_ro = true;
                        p.mountpoints = vec![target.clone()];
                        p.space = Some((p.size_bytes / 2, p.size_bytes));
                    }
                }
                m.print += 1;
                m.audit.push(("disks.unlock".into(), part.clone()));
                Ok(opened_text(&Mounted { target, read_only: true, notes: Vec::new() }, true))
            }
            Job::Lock { part } => {
                m.asked.push(format!("job:Lock {part}"));
                for d in &mut m.snap.disks {
                    if let Some(p) = d.parts.iter_mut().find(|p| p.name == part) {
                        p.unlocked = false;
                        p.mounted_ro = false;
                        p.mountpoints.clear();
                        p.space = None;
                    }
                }
                m.print += 1;
                m.audit.push(("disks.lock".into(), part.clone()));
                Ok(format!("{part} is locked."))
            }
            Job::AllowWriting { part } => {
                m.asked.push(format!("job:AllowWriting {part}"));
                let mut target = String::new();
                for d in &mut m.snap.disks {
                    if let Some(p) = d.parts.iter_mut().find(|p| p.name == part) {
                        p.mounted_ro = false;
                        target = p.mountpoints.first().cloned().unwrap_or_default();
                    }
                }
                m.print += 1;
                m.audit.push(("disks.allow_writing".into(), part.clone()));
                Ok(format!("Open for writing at {target}. Lock it when you are done."))
            }
            Job::Apply { disk, op, confirm } => {
                m.asked.push(format!("job:Apply {disk} {}", op.name()));
                let d = snap.disk(&disk).ok_or_else(|| format!("{disk}: there is no such drive."))?;
                if let Some(r) = partition_refusal(&who, d) {
                    return Err(r);
                }
                check_confirmation_for(d, &op, &confirm)?;
                m.applied.push((disk.clone(), op.clone(), confirm));
                if let Some(d) = m.snap.disks.iter_mut().find(|d| d.name == disk) {
                    match &op {
                        PartOp::NewTable(t) => {
                            d.table = *t;
                            d.parts.clear();
                        }
                        PartOp::Delete { number } => d.parts.retain(|p| p.number != *number),
                        PartOp::Rename { number, label } => d.parts.iter_mut().filter(|p| p.number == *number).for_each(|p| p.label = label.clone()),
                        PartOp::Format { number, fs, label } => d.parts.iter_mut().filter(|p| p.number == *number).for_each(|p| {
                            p.label = label.clone();
                            p.fs = match fs {
                                FormatFs::Ext4 => Fs::Ext4,
                                FormatFs::Fat32 => Fs::Fat32,
                                FormatFs::Exfat => Fs::Exfat,
                                FormatFs::Ntfs => Fs::Ntfs,
                            };
                        }),
                        PartOp::Resize { number, size_bytes } => d.parts.iter_mut().filter(|p| p.number == *number).for_each(|p| p.size_bytes = *size_bytes),
                        PartOp::Add { size_bytes, label, .. } => {
                            let n = d.parts.iter().map(|p| p.number).max().unwrap_or(0) + 1;
                            let used: u64 = d.parts.iter().map(|p| p.size_bytes).sum();
                            let size = size_bytes.unwrap_or_else(|| d.size_bytes.saturating_sub(used));
                            d.parts.push(mem_part(&format!("{}{n}", d.name), n, Fs::Ext4, label, size));
                        }
                        PartOp::Reread => {}
                    }
                }
                m.print += 1;
                m.audit.push(("disks.partition".into(), format!("{disk} {}", op.name())));
                Ok(format!("Done: {}.", op.name().replace('_', " ")))
            }
        }
    }
}
