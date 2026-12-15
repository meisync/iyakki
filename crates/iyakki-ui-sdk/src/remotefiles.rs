//! The REMOTE FILES port: what the Remote files app (an SFTP and FTPS client) may ask the core for (F-SDK-922). An SDK app never opens a socket, a
//! key or a vault (the core rule): it is handed a [`RemoteFilesPort`], and the port is the core's (the person's manager of sessions, pinned server
//! identities, the vault for passwords and keys, and the transfer queue). A call that touches the network never blocks: [`RemoteFilesPort::submit`]
//! returns a ticket and the app asks [`RemoteFilesPort::take`] on every heartbeat.
//!
//! The data types are the facade's own (`iyakki_tile_api::remote`: `Conn`, `Entry`, `HostCard`, `Job`, `JobResult`, `TransferReq`, `TransferInfo`), so
//! the SDK app and the older tile (`iyakki-tile-remotefiles`) share one model. The files of the person's own computer (what an upload sends and where a
//! download lands) are chosen through the SDK's [`FilesPort`], which the port lends with [`RemoteFilesPort::files`]: the app never learns a real path.
//!
//! [`MemRemote`] is the in-memory port for tests and the preview: a server with a few folders, a server identity that can be pinned, changed or
//! held back, a transfer queue the test fills, and a record of every ask. Clones share one state, so a test keeps a handle while the app owns another.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

pub use iyakki_tile_api::remote::{clean_path, join, parent, safe_name, Auth, Conn, Entry, HostCard, Job, JobResult, Opened, Proto, State, TransferInfo, TransferReq};

use crate::files::{DirListing, FilesError, FilesPort, MemFiles};
pub use crate::filesview::size_text;

/// The sentence when remote files are not there (the port of a program that was not given the manager).
pub const UNAVAILABLE_SENTENCE: &str = "remote files are not available here";

/// How a folder of the server is sorted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortBy {
    Name,
    Size,
    Modified,
}

/// Folders first, then by name, size or date; `ascending` false reverses the second part only (folders stay first).
pub fn sort_entries(entries: &mut [Entry], by: SortBy, ascending: bool) {
    entries.sort_by(|a, b| {
        let dirs = b.is_dir.cmp(&a.is_dir);
        let by_name = a.name.to_lowercase().cmp(&b.name.to_lowercase());
        let main = match by {
            SortBy::Name => by_name,
            SortBy::Size if a.is_dir && b.is_dir => by_name,
            SortBy::Size => a.size.cmp(&b.size).then(by_name),
            SortBy::Modified => a.modified.cmp(&b.modified).then(by_name),
        };
        dirs.then(if ascending { main } else { main.reverse() })
    });
}

/// "1.5 MB/s".
pub fn rate_text(bytes_per_second: u64) -> String {
    format!("{}/s", size_text(bytes_per_second))
}

/// `2026-11-28` from Unix seconds; empty when the server did not say.
pub fn date_text(t: i64) -> String {
    if t <= 0 {
        String::new()
    } else {
        iyakki_tile_api::radio::date_text(t)
    }
}

/// A new folder or a new name on the server: a plain name, not a path.
pub fn check_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() || name.contains('/') || name == "." || name == ".." || name.chars().any(char::is_control) {
        return Err("a name, not a path: no slashes, not . or ..".into());
    }
    Ok(name.to_string())
}

#[allow(clippy::too_many_arguments)]
/// What a connection form asked for, checked: the connection and the password to keep (`None` keeps the stored one).
pub fn conn_from_fields(name: &str, proto: usize, host: &str, port: &str, user: &str, key_auth: bool, password: &str, key: &str, plain_ok: bool) -> Result<(Conn, Option<String>), String> {
    let proto = Proto::ALL[proto.min(2)];
    let port = if port.trim().is_empty() { proto.default_port() } else { port.trim().parse::<u16>().map_err(|_| "the port is a number from 1 to 65535".to_string())? };
    let auth = if key_auth { Auth::Key } else { Auth::Password };
    if auth == Auth::Key && (key.is_empty() || proto != Proto::Sftp) {
        return Err(if proto != Proto::Sftp { "keys are for SFTP; FTP and FTPS use a password".into() } else { "choose a key from your vault, or sign in with a password".to_string() });
    }
    if proto == Proto::Ftp && !plain_ok {
        return Err("Plain FTP sends your password and files unencrypted. Choose SFTP or FTPS, or accept the warning in the last field.".into());
    }
    let conn = Conn { name: name.trim().to_string(), host: host.trim().to_string(), port, user: user.trim().to_string(), proto, auth, key: key.to_string(), plain_ok: proto == Proto::Ftp && plain_ok, has_password: false };
    Ok((conn, if password.is_empty() { None } else { Some(password.to_string()) }))
}

/// What the Remote files app asks of the core. The port knows who is signed in; the app never names a person. Every call may be refused with a
/// sentence.
pub trait RemoteFilesPort {
    fn connections(&mut self) -> Vec<Conn>;
    /// Adds a connection, or (with `replacing`) changes the one called that. `password` goes to the vault and nowhere else (`None` keeps the stored one).
    fn save(&mut self, conn: &Conn, password: Option<&str>, replacing: Option<&str>) -> Result<(), String>;
    fn remove(&mut self, name: &str) -> Result<(), String>;
    /// The person's vault keys that can be used to sign in (names only).
    fn key_names(&mut self) -> Vec<String>;
    /// Start a job on the server; the answer is asked for with [`RemoteFilesPort::take`].
    fn submit(&mut self, job: Job) -> u64;
    fn take(&mut self, ticket: u64) -> Option<JobResult>;
    /// The person compared the card and confirmed it: pin this fingerprint for the connection (refused if the server now presents another).
    fn trust(&mut self, name: &str, fingerprint: &str) -> Result<(), String>;
    /// Drop the pin of a connection (after the person understood why the key changed).
    fn forget_host(&mut self, name: &str) -> Result<(), String>;
    fn close(&mut self, session: u64);
    fn start_transfer(&mut self, req: &TransferReq) -> Result<u64, String>;
    fn transfers(&mut self) -> Vec<TransferInfo>;
    fn cancel_transfer(&mut self, id: u64);
    /// Continue a failed or cancelled transfer from the bytes already there.
    fn retry_transfer(&mut self, id: u64) -> Result<u64, String>;
    fn clear_finished(&mut self);
    /// The folder on this computer that downloads go to unless the person picks another.
    fn download_dir(&mut self) -> String;
    /// The person's own files, for choosing what to upload and where a download lands.
    fn files(&mut self) -> &mut dyn FilesPort;
    /// F-SDK-5903a (D-BULKCOPY-1): one line for the core's activity log (the approval of a bulk copy and its result). Default: the port has no log.
    fn audit(&mut self, _line: &str) {}
}

struct Mem {
    conns: Vec<Conn>,
    passwords: Vec<(String, Option<String>)>,
    presents: String,
    pinned: Option<String>,
    dirs: HashMap<String, Vec<Entry>>,
    jobs: Vec<Job>,
    results: HashMap<u64, JobResult>,
    next: u64,
    hold: bool,
    off: bool,
    started: Vec<TransferReq>,
    transfers: Vec<TransferInfo>,
    cancelled: Vec<u64>,
    retried: Vec<u64>,
    cleared: bool,
    forgotten: Vec<String>,
    closed: Vec<u64>,
    removed: Vec<String>,
    audit: Vec<String>,
}

/// A file or folder entry for a made-up server.
pub fn entry(name: &str, dir: bool, size: u64, modified: i64) -> Entry {
    Entry { name: name.into(), is_dir: dir, is_link: false, size, modified, perms: String::new() }
}

/// The files of the made-up computer, shared by the clones of one [`MemRemote`].
struct SharedFiles(Rc<RefCell<MemFiles>>);

impl FilesPort for SharedFiles {
    fn list(&mut self, dir: &str) -> Result<DirListing, FilesError> {
        self.0.borrow_mut().list(dir)
    }
    fn read_text(&mut self, path: &str, max: usize) -> Result<String, FilesError> {
        self.0.borrow_mut().read_text(path, max)
    }
}

/// The in-memory port (see the module text). The made-up server has `/` (four entries) and `/docs`; its identity is `SHA256:abc` and not pinned.
pub struct MemRemote {
    state: Rc<RefCell<Mem>>,
    local: SharedFiles,
}

impl Clone for MemRemote {
    fn clone(&self) -> MemRemote {
        MemRemote { state: self.state.clone(), local: SharedFiles(self.local.0.clone()) }
    }
}

impl Default for MemRemote {
    fn default() -> Self {
        MemRemote::new()
    }
}

impl MemRemote {
    pub fn new() -> MemRemote {
        let mut dirs = HashMap::new();
        dirs.insert("/".to_string(), vec![entry("zeta.txt", false, 10, 300), entry("docs", true, 0, 100), entry("alpha.bin", false, 5000, 200), entry("Beta.txt", false, 70, 50)]);
        dirs.insert("/docs".to_string(), vec![entry("readme.md", false, 12, 1)]);
        let m = Mem {
            conns: Vec::new(),
            passwords: Vec::new(),
            presents: "SHA256:abc".into(),
            pinned: None,
            dirs,
            jobs: Vec::new(),
            results: HashMap::new(),
            next: 1,
            hold: false,
            off: false,
            started: Vec::new(),
            transfers: Vec::new(),
            cancelled: Vec::new(),
            retried: Vec::new(),
            cleared: false,
            forgotten: Vec::new(),
            closed: Vec::new(),
            removed: Vec::new(),
            audit: Vec::new(),
        };
        let mut files = MemFiles::new();
        files.put("Documents/report.txt", "quarterly numbers");
        files.put("Downloads/old.txt", "old");
        MemRemote { state: Rc::new(RefCell::new(m)), local: SharedFiles(Rc::new(RefCell::new(files))) }
    }

    /// A port of a program that was not given the manager: it lists nothing and refuses every change.
    pub fn unavailable() -> MemRemote {
        let m = MemRemote::new();
        m.state.borrow_mut().off = true;
        m
    }

    /// One saved connection called `nas` (a password in the vault), as the older tests had.
    pub fn with_saved(self) -> MemRemote {
        self.state.borrow_mut().conns.push(Conn { name: "nas".into(), host: "nas.lan".into(), port: 22, user: "amy".into(), proto: Proto::Sftp, auth: Auth::Password, has_password: true, ..Conn::default() });
        self
    }

    pub fn add_conn(&self, c: Conn) {
        self.state.borrow_mut().conns.push(c);
    }

    /// The identity the server presents now.
    pub fn present(&self, fingerprint: &str) {
        self.state.borrow_mut().presents = fingerprint.to_string();
    }

    /// The identity pinned earlier (`None`: first contact).
    pub fn pin(&self, fingerprint: Option<&str>) {
        self.state.borrow_mut().pinned = fingerprint.map(str::to_string);
    }

    pub fn pinned(&self) -> Option<String> {
        self.state.borrow().pinned.clone()
    }

    /// Hold the answers back (the server is slow) or let them come.
    pub fn hold(&self, on: bool) {
        self.state.borrow_mut().hold = on;
    }

    pub fn set_folder(&self, path: &str, entries: Vec<Entry>) {
        self.state.borrow_mut().dirs.insert(path.to_string(), entries);
    }

    /// The server no longer has this folder: listing it fails.
    pub fn remove_folder(&self, path: &str) {
        self.state.borrow_mut().dirs.remove(path);
    }

    pub fn folder(&self, path: &str) -> Vec<Entry> {
        self.state.borrow().dirs.get(path).cloned().unwrap_or_default()
    }

    pub fn set_transfers(&self, t: Vec<TransferInfo>) {
        self.state.borrow_mut().transfers = t;
    }

    /// A file on the made-up computer (a path of the person's home; the folders above it appear).
    pub fn put_local(&self, path: &str, text: &str) {
        self.local.0.borrow_mut().put(path, text);
    }

    pub fn jobs(&self) -> Vec<Job> {
        self.state.borrow().jobs.clone()
    }

    pub fn audit(&self) -> Vec<String> {
        self.state.borrow().audit.clone()
    }
    pub fn started(&self) -> Vec<TransferReq> {
        self.state.borrow().started.clone()
    }

    pub fn cancelled(&self) -> Vec<u64> {
        self.state.borrow().cancelled.clone()
    }

    pub fn retried(&self) -> Vec<u64> {
        self.state.borrow().retried.clone()
    }

    pub fn cleared(&self) -> bool {
        self.state.borrow().cleared
    }

    pub fn forgotten(&self) -> Vec<String> {
        self.state.borrow().forgotten.clone()
    }

    pub fn closed(&self) -> Vec<u64> {
        self.state.borrow().closed.clone()
    }

    pub fn removed(&self) -> Vec<String> {
        self.state.borrow().removed.clone()
    }

    /// Every password handed to `save`, with the connection name (`None`: kept as it was).
    pub fn passwords(&self) -> Vec<(String, Option<String>)> {
        self.state.borrow().passwords.clone()
    }

    pub fn conns(&self) -> Vec<Conn> {
        self.state.borrow().conns.clone()
    }

    fn card(&self) -> HostCard {
        let m = self.state.borrow();
        HostCard { host: "nas.lan".into(), port: 22, kind: "ssh-ed25519".into(), fingerprint: m.presents.clone(), pinned: m.pinned.clone().filter(|p| *p != m.presents) }
    }
}

impl RemoteFilesPort for MemRemote {
    fn connections(&mut self) -> Vec<Conn> {
        let m = self.state.borrow();
        if m.off { Vec::new() } else { m.conns.clone() }
    }

    fn save(&mut self, c: &Conn, pw: Option<&str>, replacing: Option<&str>) -> Result<(), String> {
        let mut m = self.state.borrow_mut();
        if m.off {
            return Err(UNAVAILABLE_SENTENCE.into());
        }
        if c.name.is_empty() {
            return Err("the name is required".into());
        }
        m.conns.retain(|x| Some(x.name.as_str()) != replacing);
        m.conns.push(Conn { has_password: pw.is_some(), ..c.clone() });
        m.passwords.push((c.name.clone(), pw.map(str::to_string)));
        Ok(())
    }

    fn remove(&mut self, name: &str) -> Result<(), String> {
        let mut m = self.state.borrow_mut();
        if m.off {
            return Err(UNAVAILABLE_SENTENCE.into());
        }
        m.conns.retain(|c| c.name != name);
        m.removed.push(name.to_string());
        Ok(())
    }

    fn key_names(&mut self) -> Vec<String> {
        vec!["ssh.laptop".into()]
    }

    fn submit(&mut self, job: Job) -> u64 {
        let card = self.card();
        let mut m = self.state.borrow_mut();
        if m.off {
            return 0;
        }
        let id = m.next;
        m.next += 1;
        let r = match &job {
            Job::Open(_) => match m.pinned.clone() {
                None => JobResult::Opened(Opened::Unknown(card)),
                Some(p) if p == card.fingerprint => JobResult::Opened(Opened::Ready(7)),
                Some(_) => JobResult::Opened(Opened::Changed(card)),
            },
            Job::List(_, p) => match m.dirs.get(p) {
                Some(v) => JobResult::Listing(p.clone(), v.clone()),
                None => JobResult::Failed(format!("{p}: no such folder")),
            },
            Job::Mkdir(_, p) => {
                let (d, n) = (parent(p), p.rsplit('/').next().unwrap_or("").to_string());
                m.dirs.entry(d).or_default().push(entry(&n, true, 0, 0));
                JobResult::Done(format!("made {p}"))
            }
            Job::Rename(_, a, b) => {
                let d = parent(a);
                let (from, to) = (a.rsplit('/').next().unwrap_or("").to_string(), b.rsplit('/').next().unwrap_or("").to_string());
                if let Some(v) = m.dirs.get_mut(&d) {
                    for x in v.iter_mut().filter(|x| x.name == from) {
                        x.name = to.clone();
                    }
                }
                JobResult::Done("renamed".into())
            }
            Job::Delete(_, p, _) => {
                let d = parent(p);
                let n = p.rsplit('/').next().unwrap_or("").to_string();
                if let Some(v) = m.dirs.get_mut(&d) {
                    v.retain(|x| x.name != n);
                }
                JobResult::Done("deleted".into())
            }
        };
        m.jobs.push(job);
        m.results.insert(id, r);
        id
    }

    fn take(&mut self, t: u64) -> Option<JobResult> {
        let mut m = self.state.borrow_mut();
        if m.off {
            return Some(JobResult::Failed(UNAVAILABLE_SENTENCE.into()));
        }
        if m.hold { None } else { m.results.remove(&t) }
    }

    fn trust(&mut self, _: &str, fp: &str) -> Result<(), String> {
        let mut m = self.state.borrow_mut();
        if fp != m.presents {
            return Err("the server presents another identity now".into());
        }
        m.pinned = Some(fp.into());
        Ok(())
    }

    fn forget_host(&mut self, name: &str) -> Result<(), String> {
        let mut m = self.state.borrow_mut();
        m.pinned = None;
        m.forgotten.push(name.into());
        Ok(())
    }

    fn close(&mut self, s: u64) {
        self.state.borrow_mut().closed.push(s);
    }

    fn start_transfer(&mut self, r: &TransferReq) -> Result<u64, String> {
        let mut m = self.state.borrow_mut();
        if m.off {
            return Err(UNAVAILABLE_SENTENCE.into());
        }
        m.started.push(r.clone());
        Ok(m.started.len() as u64)
    }

    fn transfers(&mut self) -> Vec<TransferInfo> {
        self.state.borrow().transfers.clone()
    }

    fn cancel_transfer(&mut self, id: u64) {
        self.state.borrow_mut().cancelled.push(id);
    }

    fn retry_transfer(&mut self, id: u64) -> Result<u64, String> {
        self.state.borrow_mut().retried.push(id);
        Ok(id + 100)
    }

    fn clear_finished(&mut self) {
        self.state.borrow_mut().cleared = true;
    }

    fn download_dir(&mut self) -> String {
        "Downloads".into()
    }

    fn files(&mut self) -> &mut dyn FilesPort {
        &mut self.local
    }

    fn audit(&mut self, line: &str) {
        self.state.borrow_mut().audit.push(line.to_string());
    }
}
