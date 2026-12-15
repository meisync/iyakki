//! The real side of the boot-stick watcher (KI-3943, `iyakki_storage::bootmedia`): a thread that looks once a second whether the disk
//! holding the boot volume is still there and writes the answer to a RAM file the shell and the chat tool read.
//!
//! The decisions are the pure watcher's (tested with a fake sysfs there). The look spawns no process: it reads `/proc/self/mountinfo`,
//! `/sys/block` and, only while the stick is away, the first sector of partitions (on a helper thread with a bounded wait). Nothing is
//! mounted, unmounted or written outside `/run/iyakki`.

use iyakki_storage::bootmedia::{self as bm, Candidate, Env, Watcher};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::storageloss::{fat_label, read_head, SUPER_WAIT};

pub struct SysEnv {
    pub sys: PathBuf,
    pub dev: PathBuf,
    pub mountinfo: PathBuf,
}

impl SysEnv {
    pub fn real() -> SysEnv {
        SysEnv { sys: "/sys".into(), dev: "/dev".into(), mountinfo: "/proc/self/mountinfo".into() }
    }
}

fn read_trim(p: &Path) -> String {
    std::fs::read_to_string(p).map(|s| s.trim().to_string()).unwrap_or_default()
}

fn head_identity(head: &[u8]) -> Option<(String, String)> {
    Some((fat_label(head)?, bm::fat_serial(head)?))
}

impl Env for SysEnv {
    fn mountinfo(&self) -> String {
        std::fs::read_to_string(&self.mountinfo).unwrap_or_default()
    }

    fn disk_present(&self, disk: &str) -> bool {
        self.sys.join("block").join(disk).exists()
    }

    fn external(&self, disk: &str) -> bool {
        let d = self.sys.join("block").join(disk);
        read_trim(&d.join("removable")) == "1" || std::fs::canonicalize(&d).is_ok_and(|p| p.to_string_lossy().contains("/usb"))
    }

    fn identity(&self, node: &str) -> Option<(String, String)> {
        head_identity(&read_head(self.dev.join(node), SUPER_WAIT)?)
    }

    fn candidates(&self) -> Vec<Candidate> {
        let mut out = Vec::new();
        let mut disks: Vec<String> = std::fs::read_dir(self.sys.join("block")).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        disks.sort();
        for d in disks.iter().filter(|d| !["loop", "ram", "zram", "dm-", "md", "sr", "fd", "nbd"].iter().any(|p| d.starts_with(p))) {
            let dir = self.sys.join("block").join(d);
            let mut nodes: Vec<String> = std::fs::read_dir(&dir).into_iter().flatten().flatten().filter(|e| e.path().join("partition").exists()).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
            nodes.sort();
            for n in nodes {
                if let Some((label, serial)) = read_head(self.dev.join(&n), SUPER_WAIT).and_then(|h| head_identity(&h)) {
                    if label == bm::BOOT_LABEL {
                        out.push(Candidate { node: n, serial });
                    }
                }
            }
        }
        out
    }

    fn old_mount_answers(&self, point: &str) -> bool {
        // a stat on a dead vfat mount can hang: bounded, on a helper thread
        let p = PathBuf::from(point);
        let (tx, rx) = std::sync::mpsc::channel();
        let spawned = std::thread::Builder::new().name("iyakki-bootmedia-stat".into()).spawn(move || {
            let _ = tx.send(std::fs::read_dir(&p).map(|mut d| d.next().is_some()).is_ok());
        });
        spawned.is_ok() && rx.recv_timeout(Duration::from_millis(1500)).unwrap_or(false)
    }

    fn uptime_secs(&self) -> u64 {
        iyakki_storage::uptime_now().map_or(0, |v| v as u64)
    }
}

fn write_status(text: &str) {
    let _ = std::fs::create_dir_all("/run/iyakki");
    let tmp = format!("{}.tmp", bm::STATUS_FILE);
    if std::fs::write(&tmp, text).is_ok() {
        let _ = std::fs::rename(&tmp, bm::STATUS_FILE);
    }
}

/// Called once the root is up. Does nothing when no removable IYAKKI-BOOT volume is mounted (an installed internal disk, cloud, tests).
pub fn start() {
    if let Err(e) = std::thread::Builder::new().name("iyakki-bootmedia-watch".into()).spawn(run) {
        log::warn!("bootmedia: could not start the stick watcher ({e})");
    }
}

fn run() {
    let env = SysEnv::real();
    let mut w = Watcher::new();
    if !w.learn(&env) {
        log::info!("bootmedia: no removable boot volume is mounted, nothing to watch");
        return;
    }
    let b = w.baseline.clone();
    log::info!("bootmedia: watching the boot stick ({})", b.map_or_else(String::new, |b| format!("{} serial {}", b.node, b.serial)));
    write_status(&bm::status_text(&w));
    let clock = std::time::Instant::now();
    loop {
        std::thread::sleep(Duration::from_secs(1));
        if let Some(to) = w.tick(&env, clock.elapsed().as_millis() as u64) {
            log::warn!("bootmedia: {} ({})", to.word(), w.note);
            write_status(&bm::status_text(&w));
        }
    }
}

#[cfg(test)]
#[path = "bootmedia_tests.rs"]
mod tests;
