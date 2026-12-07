//! The stick the system runs from (KI-3943): noticing that it was pulled out and that it is back.
//!
//! The first stage mounts the boot volume (FAT, label `IYAKKI-BOOT`) and the root image on it stays in use for the whole session, so
//! pulling the stick makes the system fragile without any message. This module is the pure part: a [`Watcher`] that learns which
//! device holds the boot volume (from the mount table), says when that disk is gone, and when a volume with the same identity (label
//! and FAT serial) is back. It never promises a transparent re-attach: the old mounts of a vanished device cannot be revived by a
//! new one, so a returned stick means "restart" unless the old mount still answers. Everything that touches the machine sits behind
//! [`Env`]; the tests use a fake. The thread, `/sys` and `/dev` reads are in `iyakki-core` (`bootmedia.rs`).

pub const BOOT_LABEL: &str = "IYAKKI-BOOT";
/// RAM copy of the watcher's state, read by the shell (any process) and the chat tool.
pub const STATUS_FILE: &str = "/run/iyakki/boot-media-state";
/// A returned stick is only trusted after it has been there this long.
pub const STABLE_MS: u64 = 3000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MediaState {
    /// The stick is there (or nothing is watched).
    Present,
    /// The disk the boot volume is on has vanished.
    Gone,
    /// The same stick is plugged in again but the running system cannot pick it up: restart.
    BackNeedsRestart,
}

impl MediaState {
    pub fn word(&self) -> &'static str {
        match self {
            MediaState::Present => "present",
            MediaState::Gone => "gone",
            MediaState::BackNeedsRestart => "back-restart",
        }
    }
}

/// The boot volume as it was when all was well.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Baseline {
    pub node: String,
    pub disk: String,
    pub point: String,
    pub serial: String,
}

/// A partition that carries the boot-volume label.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub node: String,
    pub serial: String,
}

pub trait Env {
    fn mountinfo(&self) -> String;
    fn disk_present(&self, disk: &str) -> bool;
    /// Removable or on the USB bus (an internal disk is never watched).
    fn external(&self, disk: &str) -> bool;
    /// `(label, serial)` of a node, read from its boot sector.
    fn identity(&self, node: &str) -> Option<(String, String)>;
    /// Partitions of all disks now whose FAT label is [`BOOT_LABEL`].
    fn candidates(&self) -> Vec<Candidate>;
    /// Does a bounded stat of the old mount point still answer?
    fn old_mount_answers(&self, point: &str) -> bool;
    fn uptime_secs(&self) -> u64;
}

pub struct Watcher {
    pub state: MediaState,
    pub baseline: Option<Baseline>,
    pub since: u64,
    pub note: String,
    /// How many times the stick went away and the system carried on after it came back.
    pub returned: u32,
    back_seen_ms: Option<u64>,
}

impl Default for Watcher {
    fn default() -> Watcher {
        Watcher::new()
    }
}

impl Watcher {
    pub fn new() -> Watcher {
        Watcher { state: MediaState::Present, baseline: None, since: 0, note: String::new(), returned: 0, back_seen_ms: None }
    }

    /// Find the boot volume among the vfat mounts. False (nothing to watch) when there is none or its disk is internal.
    pub fn learn(&mut self, env: &dyn Env) -> bool {
        for m in crate::loss::parse_mountinfo(&env.mountinfo()).into_iter().filter(|m| m.fstype == "vfat") {
            let node = crate::loss::node_name(&m.source);
            let Some((label, serial)) = env.identity(&node) else { continue };
            if label != BOOT_LABEL {
                continue;
            }
            let disk = crate::loss::disk_of(&node);
            if !env.external(&disk) {
                continue;
            }
            self.baseline = Some(Baseline { node, disk, point: m.point.clone(), serial });
            return true;
        }
        false
    }

    /// One look (about once a second). Returns the new state when it changed.
    pub fn tick(&mut self, env: &dyn Env, now_ms: u64) -> Option<MediaState> {
        let base = self.baseline.clone()?;
        match self.state {
            MediaState::Present => {
                if env.disk_present(&base.disk) {
                    return None;
                }
                self.state = MediaState::Gone;
                self.since = env.uptime_secs();
                self.back_seen_ms = None;
                self.note = format!("The disk {} the system started from is gone.", base.disk);
                Some(MediaState::Gone)
            }
            MediaState::Gone => {
                let cands = env.candidates();
                if !cands.iter().any(|c| c.serial == base.serial) {
                    self.back_seen_ms = None;
                    self.note = if cands.is_empty() { format!("The disk {} the system started from is gone.", base.disk) } else { "A different IYAKKI stick was plugged in; plug the original one back in.".into() };
                    return None;
                }
                let first = *self.back_seen_ms.get_or_insert(now_ms);
                if now_ms.saturating_sub(first) < STABLE_MS {
                    return None;
                }
                self.back_seen_ms = None;
                self.since = env.uptime_secs();
                if env.old_mount_answers(&base.point) {
                    self.state = MediaState::Present;
                    self.returned += 1;
                    self.note = "The stick is back and the system can carry on.".into();
                    Some(MediaState::Present)
                } else {
                    self.state = MediaState::BackNeedsRestart;
                    self.note = "The stick is back, but the running system cannot pick it up again: restart to carry on.".into();
                    Some(MediaState::BackNeedsRestart)
                }
            }
            MediaState::BackNeedsRestart => None,
        }
    }
}

/// FAT volume serial (FAT32 at 0x43, FAT12/16 at 0x27) as `XXXX-XXXX`.
pub fn fat_serial(b: &[u8]) -> Option<String> {
    if b.len() < 0x5A || b.len() < 512 || b[510] != 0x55 || b[511] != 0xAA {
        return None;
    }
    let off = if &b[0x52..0x5A] == b"FAT32   " { 0x43 } else { 0x27 };
    let v = u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]]);
    Some(format!("{:04X}-{:04X}", v >> 16, v & 0xFFFF))
}

/// The status file text.
pub fn status_text(w: &Watcher) -> String {
    let dev = w.baseline.as_ref().map_or("", |b| b.node.as_str());
    format!("state={}\nsince={}\ndev={}\nreturned={}\nnote={}\n", w.state.word(), w.since, dev, w.returned, w.note.replace('\n', " "))
}

/// What the status file says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reading {
    pub state: MediaState,
    pub since: u64,
    pub dev: String,
    pub note: String,
    pub returned: u32,
}

pub fn parse_status(text: &str) -> Option<Reading> {
    let v = |k: &str| text.lines().find_map(|l| l.strip_prefix(k).and_then(|r| r.strip_prefix('='))).map(str::to_string);
    let state = match v("state")?.as_str() {
        "present" => MediaState::Present,
        "gone" => MediaState::Gone,
        "back-restart" => MediaState::BackNeedsRestart,
        _ => return None,
    };
    Some(Reading { state, since: v("since")?.parse().ok()?, dev: v("dev").unwrap_or_default(), note: v("note").unwrap_or_default(), returned: v("returned").and_then(|r| r.parse().ok()).unwrap_or(0) })
}

static CACHE: std::sync::Mutex<Option<(std::time::Instant, Option<Reading>)>> = std::sync::Mutex::new(None);

/// The status of the running system (None when nothing is watched). Read from the RAM file, at most twice a second.
pub fn current() -> Option<Reading> {
    let mut g = CACHE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((at, r)) = g.as_ref() {
        if at.elapsed() < std::time::Duration::from_millis(500) {
            return r.clone();
        }
    }
    let r = std::fs::read_to_string(STATUS_FILE).ok().and_then(|t| parse_status(&t));
    *g = Some((std::time::Instant::now(), r.clone()));
    r
}

#[cfg(test)]
#[path = "bootmedia_tests.rs"]
mod tests;
