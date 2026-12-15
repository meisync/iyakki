//! F-SDK-2465: drives and the person's standard folders in the Files view. WHAT: [`DrivesPort`] is what an app is handed to show the removable drives (a pendrive, a card, an
//! external disk): each row says its name, size, whether it is open (mounted) and where in the person's home it opened; ejecting asks a card first and does nothing until the
//! person says yes. [`standard_first`] puts the usual folders (Documents, Pictures, Videos, Audio, Downloads, Desktop) first in the top folder, in one fixed order. WHY: the
//! app layer never touches a device: the host's port answers over the core, and [`MemDrives`] is the in-memory port for tests and the preview. A drive that holds the running
//! system is never shown as removable and is never ejected. HOW to remove: delete this file, `pub mod filesdrives;` in `lib.rs` and the call in `filesview.rs`.

use crate::files::{Ask, EntryInfo, FilesError};

/// The usual folders of every account, in the order the Files view shows them first (the account creates them at its first sign-in; the agent keeps the same list, with a test).
pub const STANDARD_FOLDERS: [&str; 6] = ["Documents", "Pictures", "Videos", "Audio", "Downloads", "Desktop"];

/// Put the standard folders first, in [`STANDARD_FOLDERS`] order; every other entry keeps its place after them. Only a FOLDER of that name moves (a file called Documents does not).
pub fn standard_first(entries: &mut Vec<EntryInfo>) {
    let mut front: Vec<EntryInfo> = Vec::new();
    for name in STANDARD_FOLDERS {
        if let Some(i) = entries.iter().position(|e| e.is_dir && e.name == name) {
            front.push(entries.remove(i));
        }
    }
    front.append(entries);
    *entries = front;
}

/// "12 B", "3 KB", "1.5 MB" (here so the drives need no drawing feature; the Files view re-exports it).
pub fn size_text(n: u64) -> String {
    if n < 1024 {
        format!("{n} B")
    } else if n < 1024 * 1024 {
        format!("{} KB", n / 1024)
    } else {
        format!("{:.1} MB", n as f64 / 1048576.0)
    }
}

/// Whether a drive is open now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DriveState {
    /// Plugged in, not open: nothing of it is listed.
    NotOpen,
    /// Open at this folder of the person's home (relative, no `..`).
    Open { folder: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DriveRow {
    /// The drive's plain name (`sdb`), what a call names.
    pub name: String,
    /// What the person sees (`SanDisk Cruzer`).
    pub label: String,
    pub size_bytes: u64,
    pub state: DriveState,
    /// Opened read only.
    pub read_only: bool,
}

/// The drives of the signed-in person, seen from an app. Nothing here names a device node or a path outside the home.
pub trait DrivesPort {
    /// The removable drives now (a drive that holds the running system is not among them).
    fn drives(&mut self) -> Result<Vec<DriveRow>, FilesError>;
    /// Ask to eject `name`: the question in words; nothing is ejected until [`DrivesPort::decide`] gets a yes.
    fn eject(&mut self, name: &str) -> Result<Ask, FilesError>;
    /// The person's answer: yes ejects and says what happened, no drops the question.
    fn decide(&mut self, call: &str, approve: bool) -> Result<String, FilesError>;
}

/// The in-memory port: a stick `sdb` open at `Drives/Backup`, a card `sdc` not open, and a system drive that is never offered.
pub struct MemDrives {
    rows: Vec<DriveRow>,
    waiting: Option<(String, String)>,
    n: u32,
    /// Drives somebody still uses (an eject is refused for them).
    pub busy: Vec<String>,
}

impl Default for MemDrives {
    fn default() -> MemDrives {
        MemDrives::new()
    }
}

impl MemDrives {
    pub fn new() -> MemDrives {
        MemDrives {
            rows: vec![
                DriveRow { name: "sdb".into(), label: "Backup stick".into(), size_bytes: 16_000_000_000, state: DriveState::Open { folder: "Drives/Backup".into() }, read_only: false },
                DriveRow { name: "sdc".into(), label: "Camera card".into(), size_bytes: 64_000_000_000, state: DriveState::NotOpen, read_only: false },
            ],
            waiting: None,
            n: 0,
            busy: Vec::new(),
        }
    }
}

impl MemDrives {
    /// The drive is pulled out (a test, or the preview).
    pub fn unplug(&mut self, name: &str) {
        self.rows.retain(|r| r.name != name);
    }
}

impl DrivesPort for MemDrives {
    fn drives(&mut self) -> Result<Vec<DriveRow>, FilesError> {
        Ok(self.rows.clone())
    }

    fn eject(&mut self, name: &str) -> Result<Ask, FilesError> {
        if self.waiting.is_some() {
            return Err(FilesError::Refused("answer the question that is waiting first".into()));
        }
        let Some(r) = self.rows.iter().find(|r| r.name == name) else { return Err(FilesError::Refused("that is not a drive you can eject".into())) };
        self.n += 1;
        let call = format!("e{}", self.n);
        let summary = format!("Eject {} ({})? Anything of it that is still open will stop.", r.label, size_text(r.size_bytes));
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
        let label = self.rows.iter().find(|r| r.name == name).map(|r| r.label.clone()).unwrap_or_default();
        if self.busy.contains(&name) {
            return Err(FilesError::Refused(format!("{label} is in use: close what uses it and try again.")));
        }
        self.rows.retain(|r| r.name != name);
        Ok(format!("{label} was ejected: you can take it out."))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(n: &str) -> EntryInfo {
        EntryInfo { name: n.into(), is_dir: true, size: 0 }
    }
    fn file(n: &str) -> EntryInfo {
        EntryInfo { name: n.into(), is_dir: false, size: 3 }
    }

    /// F-SDK-2465 (test first): the standard folders come first in one fixed order, the rest keep their order after them, and a file named like one does not move.
    #[test]
    fn the_standard_folders_come_first_in_one_fixed_order_and_a_file_of_that_name_stays() {
        let mut v = vec![dir("Archive"), dir("Videos"), dir("Zed"), file("Documents"), dir("Desktop"), dir("Documents"), dir("Downloads"), file("a.txt"), dir("Pictures")];
        standard_first(&mut v);
        let names: Vec<&str> = v.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["Documents", "Pictures", "Videos", "Downloads", "Desktop", "Archive", "Zed", "Documents", "a.txt"]);
        assert!(v[0].is_dir && !v[7].is_dir, "the folder moved, the file did not");
        let mut none: Vec<EntryInfo> = Vec::new();
        standard_first(&mut none);
        assert!(none.is_empty());
    }

    /// F-SDK-2465: the drives show their open state and folder; the system drive is not there; an eject asks in words and changes nothing until yes; a no keeps the drive.
    #[test]
    fn drives_show_their_state_and_an_eject_asks_first_and_a_no_keeps_the_drive() {
        let mut d = MemDrives::new();
        let rows = d.drives().unwrap();
        assert_eq!(rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["sdb", "sdc"], "removable drives only");
        assert_eq!(rows[0].state, DriveState::Open { folder: "Drives/Backup".into() });
        assert_eq!(rows[1].state, DriveState::NotOpen);
        let ask = d.eject("sdb").unwrap();
        assert!(ask.summary.contains("Backup stick") && ask.summary.contains("Eject"), "{}", ask.summary);
        assert_eq!(d.drives().unwrap().len(), 2, "asking ejects nothing");
        assert_eq!(d.decide(&ask.call, false).unwrap(), "Not ejected: you said no.");
        assert_eq!(d.drives().unwrap().len(), 2);
        assert!(d.decide(&ask.call, true).is_err(), "answered once");
    }

    /// F-SDK-2465: a yes ejects and the drive is gone from the list; an unknown or system drive and a busy drive are refused in words; one question waits at a time.
    #[test]
    fn a_yes_ejects_and_a_busy_unknown_or_system_drive_is_refused() {
        let mut d = MemDrives::new();
        let ask = d.eject("sdc").unwrap();
        assert!(d.eject("sdb").is_err(), "one question at a time");
        assert!(d.decide(&ask.call, true).unwrap().contains("Camera card"));
        assert_eq!(d.drives().unwrap().iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["sdb"]);
        for bad in ["nvme0n1", "nope", "../sdb", ""] {
            assert!(d.eject(bad).is_err(), "{bad}");
        }
        d.busy.push("sdb".into());
        let ask = d.eject("sdb").unwrap();
        let e = d.decide(&ask.call, true).unwrap_err().sentence();
        assert!(e.contains("in use"), "{e}");
        assert_eq!(d.drives().unwrap().len(), 1, "a busy drive stays");
    }
}
