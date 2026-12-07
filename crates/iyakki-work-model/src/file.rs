//! The ledger as a file (F-FLEET-25): the one place of this crate that touches the disk, and only through `std::fs`.
//!
//! * **open**: reads the file (creating it with its header when it is not there), decodes it with [`crate::ledger::decode`], and cuts off a
//!   torn last line (the power went in the middle of a write) before anything is appended; the cut is reported in [`Opened::torn_tail`].
//!   Damage anywhere else, a newer version or another kind of file is an error with words, and the file is not touched.
//! * **append**: the new records as lines in one write, then `fsync`. Only after this returns may the caller send what the records promise.
//! * **rewrite** (compaction): the whole new ledger in a file beside the old one, fsynced, renamed over it, and the folder fsynced.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::ledger;
use crate::state::Record;

pub struct LedgerFile {
    path: PathBuf,
    file: File,
    next_index: u64,
}

/// A ledger file opened: the writer and what was in it.
pub struct Opened {
    pub file: LedgerFile,
    pub records: Vec<Record>,
    /// The last line was a torn write: it was dropped and cut off the file.
    pub torn_tail: bool,
}

fn io(what: &str, path: &Path, e: std::io::Error) -> String {
    format!("the work ledger {} could not be {what}: {e}", path.display())
}

fn sync_dir(path: &Path) -> Result<(), String> {
    let dir = path.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
    File::open(dir).and_then(|d| d.sync_all()).map_err(|e| io("synced (folder)", dir, e))
}

impl LedgerFile {
    pub fn open(path: &Path) -> Result<Opened, String> {
        let text = match std::fs::read(path) {
            Ok(b) => String::from_utf8(b).map_err(|_| format!("the work ledger {} is not text", path.display()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(io("read", path, e)),
        };
        let d = ledger::decode(&text).map_err(|e| e.words)?;
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir).map_err(|e| io("made (folder)", dir, e))?;
        }
        let mut file = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(path).map_err(|e| io("opened", path, e))?;
        let fresh = text.is_empty() || (d.torn_tail && d.good_bytes == 0);
        if fresh {
            file.set_len(0).map_err(|e| io("cut", path, e))?;
            file.write_all(ledger::header().as_bytes()).map_err(|e| io("written", path, e))?;
        } else if d.torn_tail || d.good_bytes < text.len() {
            file.set_len(d.good_bytes as u64).map_err(|e| io("cut", path, e))?;
        }
        // appends go to the end, whatever the position of the reads above
        drop(file);
        let mut file = OpenOptions::new().append(true).open(path).map_err(|e| io("opened", path, e))?;
        if d.needs_break {
            file.write_all(b"\n").map_err(|e| io("written", path, e))?;
        }
        file.sync_all().map_err(|e| io("synced", path, e))?;
        if text.is_empty() || fresh {
            sync_dir(path)?;
        }
        Ok(Opened { file: LedgerFile { path: path.to_path_buf(), file, next_index: d.next_index }, records: d.records, torn_tail: d.torn_tail })
    }

    /// The index the next record gets (= how many records the file holds).
    pub fn next_index(&self) -> u64 {
        self.next_index
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Write the records after the ones already in the file, and `fsync`.
    pub fn append(&mut self, records: &[Record]) -> Result<(), String> {
        if records.is_empty() {
            return Ok(());
        }
        let mut text = String::new();
        for (i, r) in records.iter().enumerate() {
            text.push_str(&ledger::encode_record(self.next_index + i as u64, r));
        }
        self.file.write_all(text.as_bytes()).map_err(|e| io("written", &self.path, e))?;
        self.file.sync_data().map_err(|e| io("synced", &self.path, e))?;
        self.next_index += records.len() as u64;
        Ok(())
    }

    /// Replace the file by one holding exactly `records` (a snapshot after compaction).
    pub fn rewrite(&mut self, records: &[Record]) -> Result<(), String> {
        let tmp = self.path.with_extension("tmp");
        {
            let mut f = File::create(&tmp).map_err(|e| io("written", &tmp, e))?;
            f.write_all(ledger::encode(records).as_bytes()).map_err(|e| io("written", &tmp, e))?;
            f.sync_all().map_err(|e| io("synced", &tmp, e))?;
        }
        std::fs::rename(&tmp, &self.path).map_err(|e| io("replaced", &self.path, e))?;
        sync_dir(&self.path)?;
        self.file = OpenOptions::new().append(true).open(&self.path).map_err(|e| io("opened", &self.path, e))?;
        self.next_index = records.len() as u64;
        Ok(())
    }
}
