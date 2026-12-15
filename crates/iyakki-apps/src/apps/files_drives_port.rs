//! F-SDK-2465: the drives of the one Files app, over the core. WHAT: [`CoreFilesDrives`] is the SDK's `DrivesPort` (list the removable drives, say whether each is open and where in the
//! person's home it opened, eject after a question) over the SAME drive engine and person as the Disks app (`CoreDisksPort`), so the app layer never touches a device and the core's
//! rules (a drive that holds the running system is never offered, the capability `system.disk.mount`, the audit line) apply unchanged. WHY a port of its own: FILES needs three things
//! of the drives, not the whole partition manager. The drives are read again only when the engine's fingerprint changes (a plug or a pull), so a tick costs two small reads. HOW to remove:
//! delete this file, its `mod` line and the `.with_drives(...)` call in `make_files`.

use iyakki_ui_sdk::disks::{DisksPort, Job};
use iyakki_ui_sdk::files::{Ask, FilesError};
use iyakki_ui_sdk::filesdrives::{DriveRow, DriveState, DrivesPort};

use super::disks_sdk::CoreDisksPort;
use super::AppCx;

pub struct CoreFilesDrives {
    port: CoreDisksPort,
    /// The rows at the engine fingerprint they were read at.
    cache: Option<(u64, Vec<DriveRow>)>,
    waiting: Option<(String, String)>,
    n: u32,
}

impl CoreFilesDrives {
    pub fn new(cx: &AppCx) -> CoreFilesDrives {
        CoreFilesDrives::over(CoreDisksPort::new_inline(cx))
    }

    /// Over a port made by hand (the tests').
    pub fn over(port: CoreDisksPort) -> CoreFilesDrives {
        CoreFilesDrives { port, cache: None, waiting: None, n: 0 }
    }

    fn read(&mut self) -> Vec<DriveRow> {
        let fp = self.port.fingerprint();
        if let Some((f, rows)) = &self.cache {
            if *f == fp {
                return rows.clone();
            }
        }
        self.port.scan_start();
        let Some((snap, fp)) = self.port.scan_poll() else { return self.cache.as_ref().map(|(_, r)| r.clone()).unwrap_or_default() };
        let home = self.port.who().home;
        let rows: Vec<DriveRow> = snap
            .disks
            .iter()
            .filter(|d| d.removable_media() && !d.system)
            .map(|d| {
                // open where a mount point lies inside the person's home (a mount elsewhere is not a folder of their files)
                let open = d.parts.iter().filter(|p| p.mounted()).find_map(|p| {
                    p.mountpoints.iter().find_map(|m| m.strip_prefix(home.as_str()).map(|r| r.trim_matches('/').to_string()).filter(|r| !r.is_empty() && !r.split('/').any(|c| c == ".." || c.starts_with('.'))).map(|r| (r, p.mounted_ro)))
                });
                match open {
                    Some((folder, ro)) => DriveRow { name: d.name.clone(), label: d.title(), size_bytes: d.size_bytes, state: DriveState::Open { folder }, read_only: ro },
                    None => DriveRow { name: d.name.clone(), label: d.title(), size_bytes: d.size_bytes, state: DriveState::NotOpen, read_only: d.read_only },
                }
            })
            .collect();
        self.cache = Some((fp, rows.clone()));
        rows
    }
}

impl DrivesPort for CoreFilesDrives {
    fn drives(&mut self) -> Result<Vec<DriveRow>, FilesError> {
        Ok(self.read())
    }

    fn eject(&mut self, name: &str) -> Result<Ask, FilesError> {
        if self.waiting.is_some() {
            return Err(FilesError::Refused("answer the question that is waiting first".into()));
        }
        let rows = self.read();
        let Some(r) = rows.iter().find(|r| r.name == name) else { return Err(FilesError::Refused("that is not a drive you can eject".into())) };
        self.n += 1;
        let call = format!("e{}", self.n);
        let summary = format!("Eject {} ({})? Anything of it that is still open will stop.", r.label, iyakki_ui_sdk::filesview::size_text(r.size_bytes));
        self.waiting = Some((call.clone(), name.to_string()));
        Ok(Ask { call, summary })
    }

    fn decide(&mut self, call: &str, approve: bool) -> Result<String, FilesError> {
        let Some((c, name)) = self.waiting.take() else { return Err(FilesError::Refused("there is no such question waiting".into())) };
        if c != call {
            self.waiting = Some((c, name));
            return Err(FilesError::Refused("there is no such question waiting".into()));
        }
        if !approve {
            return Ok("Not ejected: you said no.".into());
        }
        // the core's engine does it: it refuses a drive that holds the running system, checks the person's right and writes the audit line
        let started = self.port.job_start("Eject", Job::Eject { disk: name });
        self.cache = None;
        started.map_err(FilesError::Refused)?;
        match self.port.job_poll() {
            Some(Ok(t)) => Ok(t),
            Some(Err(e)) => Err(FilesError::Refused(e)),
            None => Ok("The drive is being ejected.".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::tests::cx_with_admin_store;
    use iyakki_core_api::diskmodel::DiskEngine;
    use iyakki_core_local::diskengine::LocalDiskEngine;
    use iyakki_disksx::disks_fake::machine;
    use iyakki_ui_sdk::disks::MountOpts;
    use std::sync::Arc;

    fn rig(tag: &str) -> (CoreFilesDrives, AppCx, Arc<dyn DiskEngine>) {
        let cx = cx_with_admin_store(tag);
        let eng: Arc<dyn DiskEngine> = Arc::new(LocalDiskEngine::over(Arc::new(machine().disks())));
        (CoreFilesDrives::over(CoreDisksPort::with_engine(&cx, eng.clone(), true)), cx, eng)
    }

    /// F-SDK-2465 (test first): the removable drives of the core's drive engine are listed (the stick, not the system disk and not the internal ones), not open until opened.
    #[test]
    fn the_removable_drives_are_listed_over_the_core_and_the_system_disk_is_not() {
        let (mut d, _cx, _e) = rig("filesdrives-list");
        let rows = d.drives().unwrap();
        let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
        assert!(names.contains(&"sda"), "{names:?}");
        assert!(!names.contains(&"nvme0n1") && !names.contains(&"sdb") && !names.contains(&"nvme1n1"), "internal drives are not offered: {names:?}");
        let stick = rows.iter().find(|r| r.name == "sda").unwrap();
        assert!(stick.label.contains("SanDisk") && stick.state == DriveState::NotOpen && stick.size_bytes > 0, "{stick:?}");
    }

    /// F-SDK-2465: after the core opens the stick in the person's home its row says where (a folder of the home, no `..`), read again when the engine says something changed.
    #[test]
    fn an_open_drive_says_where_in_the_home_it_opened() {
        let (mut d, cx, eng) = rig("filesdrives-open");
        assert_eq!(d.drives().unwrap().iter().find(|r| r.name == "sda").unwrap().state, DriveState::NotOpen);
        // the same chain the Disks app uses opens the stick
        let mut other = CoreDisksPort::with_engine(&cx, eng, true);
        other.job_start("Mount", Job::Mount { part: "sda1".into(), opts: MountOpts::default() }).unwrap();
        assert!(matches!(other.job_poll(), Some(Ok(_))));
        match &d.drives().unwrap().iter().find(|r| r.name == "sda").unwrap().state {
            DriveState::Open { folder } => assert!(!folder.is_empty() && !folder.starts_with('/') && !folder.contains(".."), "{folder}"),
            s => panic!("the stick is open now: {s:?}"),
        }
    }

    /// F-SDK-2465: an eject asks in words and does nothing before Yes; No keeps the drive; Yes goes through the core's engine; the system disk and an unknown name are refused.
    #[test]
    fn an_eject_asks_first_goes_through_the_engine_and_refuses_the_system_disk() {
        let (mut d, _cx, _e) = rig("filesdrives-eject");
        let ask = d.eject("sda").unwrap();
        assert!(ask.summary.contains("Eject") && ask.summary.contains("SanDisk"), "{}", ask.summary);
        assert!(d.drives().unwrap().iter().any(|r| r.name == "sda"), "asking ejects nothing");
        assert_eq!(d.decide(&ask.call, false).unwrap(), "Not ejected: you said no.");
        assert!(d.decide(&ask.call, true).is_err(), "answered once");
        for bad in ["nvme0n1", "nope", ""] {
            assert!(d.eject(bad).is_err(), "{bad}");
        }
        let ask = d.eject("sda").unwrap();
        let said = d.decide(&ask.call, true).unwrap();
        assert!(!said.is_empty(), "the engine says what it did");
    }
}
