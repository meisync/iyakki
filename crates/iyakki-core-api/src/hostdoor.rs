//! The host door for a connected window's own computer (F-SDK-9900): ONE call, [`Files::host_door`](crate::files::Files::host_door), that carries a [`DoorReq`] and answers a [`DoorReply`].
//! WHAT: a person at a browser (or a window) picks ONE folder of the computer they sit at, through the connector program; the core then lists, reads and copies through that folder with the
//! same consent and audit as the desktop Host files window. A copy between the person's files and the offered folder asks first (what, how many files, how many bytes, which way), waits in a
//! QUEUE after the yes, and can be paused, resumed, cancelled or force-started, each step audited by names and sizes (never contents).
//! WHY one call: the core API grows by one method, like the cloud drive door. HOW it is carried: the connector (a separate small program) offers the folder with a one-time handle and answers the
//! core's list/read/write/mkdir requests through [`DoorConnector`]; the real transport is the connector's pinned-TLS link (a next slice), the tests drive an in-process connector.
//! HOW to remove: delete this module, `hostdoor_engine.rs`, the `Files::host_door` method and its arms in the served files, the fake and the agent.

use serde::{Deserialize, Serialize};

pub const NO_APPEND: &str = "This computer's connector cannot save in pieces.";
pub const NO_HOST_DOOR: &str = "this core has no door to the computer of a connected window";
/// The only app that may use the door (the Files app and its chat tools).
pub const ONLY_APP: &str = "files";
/// The biggest file the door moves (the core's own upload limit).
pub const MAX_DOOR_FILE: usize = crate::files::MAX_UPLOAD;
/// The most files one copy may hold, and the most copies one person may have waiting for an answer.
pub const MAX_COPY_FILES: usize = 1000;
pub const MAX_PENDING_COPIES: usize = 4;
/// F-SDK-9950e: the most bytes one `Append` piece carries (decoded), and the most one saved file may hold in all.
pub const MAX_APPEND_PIECE: usize = 4 << 20;
pub const MAX_APPEND_TOTAL: u64 = 64 << 30;
/// The ending of the file a save in pieces grows until `Finish` gives it its name.
pub const PART_END: &str = ".part";
/// The most jobs kept in the queue listing (finished ones are dropped oldest first).
pub const MAX_JOBS: usize = 50;

/// Which way a copy goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    /// From the offered folder of the window's computer into the person's files.
    In,
    /// From the person's files into the offered folder of the window's computer.
    Out,
}

/// What to do with a name that is already there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Exists {
    /// Stop that copy at the file (nothing is replaced).
    Fail,
    /// Save under a new name (`a (2).txt`).
    KeepBoth,
    Replace,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum DoorReq {
    /// What the person may see: is a folder offered, is it accepted, how many copies wait or run.
    Status,
    /// The person's answer to the card of an offered folder.
    OfferAnswer { call: String, approve: bool },
    /// Let go of the offered folder at once (queued copies are cancelled).
    Revoke,
    List { dir: String },
    Read { path: String, max: usize },
    /// Ask to copy `paths` (relative to the source side) into `dest` (a folder of the other side). Nothing starts: the reply is the card.
    CopyAsk { direction: Direction, paths: Vec<String>, dest: String, exists: Exists },
    /// The person's answer to a copy card: a yes puts the copy in the queue.
    CopyAnswer { call: String, approve: bool },
    /// The queue as the person sees it (changes nothing).
    Queue,
    /// Do the next small step of every running job (the Files app calls it on its tick).
    Step,
    Pause { job: u64 },
    Resume { job: u64 },
    Cancel { job: u64 },
    /// Start a waiting (or paused) copy now, even when others run or wait.
    RunNow { job: u64 },
    /// F-SDK-9950e: a piece of a file that is saved INTO the offered folder (append only, to `path` + `.part`). `offset` is how many bytes the part holds, `total` the size of the whole file (the card
    /// names it). The first piece of a save asks first (a `Card`, nothing written); after the yes the pieces follow in order, at most 4 MB each.
    Append { path: String, offset: u64, total: u64, b64: String },
    /// The person's answer to the card of a save in pieces.
    AppendAnswer { call: String, approve: bool },
    /// The whole file arrived: the part gets its name (never over a file that is there: `a (2).txt`).
    Finish { path: String },
    /// Throw the part away (a file that did not arrive intact, or a save given up).
    Discard { path: String },
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DoorStatus {
    /// A folder is offered by a connector (it may still wait for the person's yes).
    pub offered: bool,
    /// The person said yes: the door is open.
    pub active: bool,
    /// The computer and the folder, by name only (never a full path).
    pub computer: String,
    pub folder: String,
    /// The call of the card that waits for the yes, when it does.
    pub waiting_card: Option<String>,
    pub queued: usize,
    pub running: usize,
    pub paused: usize,
    /// What to do next, in a sentence.
    pub note: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DoorEntry {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobState {
    Queued,
    Running,
    Paused,
    Cancelled,
    Done,
    Failed,
}

impl JobState {
    pub fn word(self) -> &'static str {
        match self {
            JobState::Queued => "queued",
            JobState::Running => "running",
            JobState::Paused => "paused",
            JobState::Cancelled => "cancelled",
            JobState::Done => "done",
            JobState::Failed => "failed",
        }
    }
    pub fn finished(self) -> bool {
        matches!(self, JobState::Cancelled | JobState::Done | JobState::Failed)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DoorJob {
    pub id: u64,
    pub state: JobState,
    pub direction: Direction,
    pub files: usize,
    pub bytes: u64,
    pub done_files: usize,
    pub done_bytes: u64,
    /// One line for the person ("Copy 3 files (12 KB) from ... to ...", then the outcome).
    pub words: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reply", rename_all = "snake_case")]
pub enum DoorReply {
    Status(DoorStatus),
    /// A sentence for the person.
    Done { words: String },
    /// A question that waits for the person's answer (`call` goes back in the answer).
    Card { call: String, words: String },
    Listing { dir: String, entries: Vec<DoorEntry>, skipped: usize },
    Data { b64: String },
    Queue { jobs: Vec<DoorJob> },
}

/// The connector's side as the core sees it: the offered folder of the window's computer, by plain relative names. An implementation never leaves the folder (no `..`, no link followed) and
/// never reads on its own: it answers only what the core asks.
pub trait DoorConnector: Send + Sync {
    fn list(&self, dir: &str) -> Result<Vec<DoorEntry>, String>;
    fn read(&self, path: &str, max: usize) -> Result<Vec<u8>, String>;
    fn exists(&self, path: &str) -> Result<bool, String>;
    fn write(&self, path: &str, bytes: &[u8], replace: bool) -> Result<(), String>;
    fn mkdir(&self, path: &str) -> Result<(), String>;
    /// F-SDK-9950e: put `bytes` at the end of `path` (a file this save made; `offset` is its size now, created when 0). A connector that cannot says so.
    fn append(&self, _path: &str, _offset: u64, _bytes: &[u8]) -> Result<(), String> {
        Err(NO_APPEND.into())
    }
    /// F-SDK-9950e: rename `from` to `to` and NEVER replace a file that is there.
    fn rename_new(&self, _from: &str, _to: &str) -> Result<(), String> {
        Err(NO_APPEND.into())
    }
    /// F-SDK-9950e: remove one file (a part).
    fn remove(&self, _path: &str) -> Result<(), String> {
        Err(NO_APPEND.into())
    }
    /// The grant was let go (the person revoked it, picked another folder or the page closed).
    fn release(&self) {}
}

/// A name that is never sent through the door (the design's short fixed list: private keys, the key stores, the `.ssh` and `.gnupg` folders).
pub fn secret_kind(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.starts_with("id_") || [".key", ".pem", ".p12", ".kdbx"].iter().any(|e| n.ends_with(e)) || n == ".ssh" || n == ".gnupg"
}

/// A relative path inside the offered folder: plain names (see `files::check_rel`) and no secret-kind name.
pub fn check_door_path(p: &str) -> Result<(), String> {
    crate::files::check_rel(p)?;
    if p.split('/').any(secret_kind) {
        return Err("Some files are never sent: keys and the ssh folder.".into());
    }
    Ok(())
}

/// The checks every implementation shares before anything else happens. A sentence when it fails.
pub fn check_door_req(req: &DoorReq) -> Result<(), String> {
    match req {
        DoorReq::List { dir } => crate::files::check_rel(dir).map(|_| ()),
        DoorReq::Read { path, max } => {
            if *max > MAX_DOOR_FILE {
                return Err(format!("a read is at most {} MB", MAX_DOOR_FILE >> 20));
            }
            check_door_path(path)
        }
        DoorReq::CopyAsk { paths, dest, .. } => {
            if paths.is_empty() || paths.len() > MAX_COPY_FILES {
                return Err(format!("name 1 to {MAX_COPY_FILES} things to copy"));
            }
            crate::files::check_rel(dest)?;
            for p in paths {
                if crate::files::check_rel(p)?.is_empty() {
                    return Err("name a file or a folder to copy, not the whole top".into());
                }
                check_door_path(p)?;
            }
            Ok(())
        }
        DoorReq::Append { path, total, b64, .. } => {
            check_save_path(path)?;
            if *total > MAX_APPEND_TOTAL {
                return Err(format!("a saved file is at most {} GB", MAX_APPEND_TOTAL >> 30));
            }
            if b64.len() > (MAX_APPEND_PIECE / 3 + 1) * 4 {
                return Err(format!("a piece is at most {} MB", MAX_APPEND_PIECE >> 20));
            }
            match b64_decode(b64) {
                Some(b) if b.len() <= MAX_APPEND_PIECE => Ok(()),
                Some(_) => Err(format!("a piece is at most {} MB", MAX_APPEND_PIECE >> 20)),
                None => Err("the piece is not plain base64".into()),
            }
        }
        DoorReq::Finish { path } | DoorReq::Discard { path } => check_save_path(path),
        _ => Ok(()),
    }
}

/// The name of a saved file: a plain path inside the offered folder, no secret-kind name, never one that already ends in the part ending.
pub fn check_save_path(p: &str) -> Result<(), String> {
    if p.is_empty() || p.to_ascii_lowercase().ends_with(PART_END) {
        return Err("name the file to save (a name that does not end in .part)".into());
    }
    check_door_path(p)
}

/// Standard base64 with padding (the bytes of a read as plain text).
pub fn b64_encode(bytes: &[u8]) -> String {
    crate::clouddrive::b64_encode(bytes)
}

pub fn b64_decode(s: &str) -> Option<Vec<u8>> {
    crate::clouddrive::b64_decode(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_kinds_and_bad_paths_are_refused_before_anything_else() {
        for n in ["id_rsa", "ID_ed25519", "a.key", "x.PEM", "b.p12", "c.kdbx", ".ssh", ".gnupg"] {
            assert!(secret_kind(n), "{n}");
        }
        for n in ["idea.txt", "notes.md", "monkey", "keynote.pdf"] {
            assert!(!secret_kind(n), "{n}");
        }
        assert!(check_door_path("a/b.txt").is_ok());
        assert!(check_door_path("a/.ssh/config").unwrap_err().contains("never sent"));
        assert!(check_door_path("../x").is_err());
        assert!(check_door_req(&DoorReq::Read { path: "a".into(), max: MAX_DOOR_FILE + 1 }).is_err());
        let ask = |p: &str| DoorReq::CopyAsk { direction: Direction::In, paths: vec![p.into()], dest: String::new(), exists: Exists::Fail };
        assert!(check_door_req(&ask("")).is_err());
        assert!(check_door_req(&ask("a/b")).is_ok());
        assert!(check_door_req(&DoorReq::CopyAsk { direction: Direction::In, paths: Vec::new(), dest: String::new(), exists: Exists::Fail }).is_err());
    }

    #[test]
    fn a_request_is_plain_json_and_comes_back_the_same() {
        let r = DoorReq::CopyAsk { direction: Direction::Out, paths: vec!["a".into()], dest: "up".into(), exists: Exists::KeepBoth };
        let t = serde_json::to_string(&r).unwrap();
        assert!(t.contains("\"op\":\"copy_ask\"") && t.contains("\"direction\":\"out\""), "{t}");
        assert_eq!(serde_json::from_str::<DoorReq>(&t).unwrap(), r);
        let q = DoorReply::Queue { jobs: vec![DoorJob { id: 1, state: JobState::Paused, direction: Direction::In, files: 2, bytes: 3, done_files: 0, done_bytes: 0, words: "w".into() }] };
        assert_eq!(serde_json::from_str::<DoorReply>(&serde_json::to_string(&q).unwrap()).unwrap(), q);
    }
}
