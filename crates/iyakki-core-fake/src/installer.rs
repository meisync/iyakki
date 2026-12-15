//! The fake [`Installer`]: canned disks and a canned source, a scripted progress, every plan it was asked to write recorded, nothing written.

use std::sync::Mutex;
use std::time::Duration;

use iyakki_core_api::installer::{DiskInfo, InstallReport, Installer, Phase, Plan, Progress, SourceInfo};

struct State {
    disks: Vec<DiskInfo>,
    source: Result<SourceInfo, String>,
    uefi: bool,
    /// What `execute` answers (default: written).
    refuse: Option<String>,
    plans: Vec<Plan>,
    calls: Vec<String>,
}

pub struct FakeInstaller {
    state: Mutex<State>,
}

impl Default for FakeInstaller {
    fn default() -> FakeInstaller {
        FakeInstaller { state: Mutex::new(State { disks: Vec::new(), source: Err("nothing to copy from".into()), uefi: false, refuse: None, plans: Vec::new(), calls: Vec::new() }) }
    }
}

/// A made-up internal disk for tests: `name` (for example `sdb`) of `size_bytes`, GPT, nothing on it and nothing mounted. Nothing is opened:
/// the path is only a name the fake records.
pub fn made_up_disk(name: &str, size_bytes: u64) -> DiskInfo {
    let drive = iyakki_core_api::device_types::usb::drives::Drive { path: format!("/dev/{name}"), name: name.into(), model: "Test SSD".into(), size_bytes, removable: false, usb: false, read_only: false, mounts: vec![], swap: false };
    DiskInfo { drive, serial: "S1".into(), logical_sector: 512, partitions: vec![], gpt: true, table: "GPT".into() }
}

/// A made-up stick to copy from, for tests: a 4 MiB boot volume at sector 2048 followed by a second partition, no BIOS part, a system the
/// installer cannot name. The path does not exist, so nothing can be read from it.
pub fn made_up_stick() -> SourceInfo {
    let mut sector0 = vec![0u8; 512];
    for (at, kind, start, sectors) in [(446usize, 0xEFu8, 2048u32, 8192u32), (462, 0x83, 10240, 2048)] {
        sector0[at + 4] = kind;
        sector0[at + 8..at + 12].copy_from_slice(&start.to_le_bytes());
        sector0[at + 12..at + 16].copy_from_slice(&sectors.to_le_bytes());
    }
    sector0[510] = 0x55;
    sector0[511] = 0xAA;
    SourceInfo { path: "/nonexistent/stick".into(), sector0, p1_start: 2048, p1_sectors: 8192, p2_start: 10240, copy_bytes: (2048 + 8192) * 512, bios: None, system: iyakki_core_api::installer::SourceSystem::Unknown(String::new()) }
}

impl FakeInstaller {
    pub fn new() -> FakeInstaller {
        FakeInstaller::default()
    }
    /// One made-up disk ([`made_up_disk`]) and the made-up stick ([`made_up_stick`]): a machine where "Install to disk" has something to offer.
    pub fn set_one_disk_and_a_stick(&self, name: &str, size_bytes: u64) {
        self.set_disks(vec![made_up_disk(name, size_bytes)]);
        self.set_source(Ok(made_up_stick()));
    }
    pub fn set_disks(&self, d: Vec<DiskInfo>) {
        self.state.lock().unwrap().disks = d;
    }
    pub fn set_source(&self, s: Result<SourceInfo, String>) {
        self.state.lock().unwrap().source = s;
    }
    pub fn set_uefi(&self, u: bool) {
        self.state.lock().unwrap().uefi = u;
    }
    /// Make `execute` fail with this sentence.
    pub fn refuse_execute(&self, why: &str) {
        self.state.lock().unwrap().refuse = Some(why.into());
    }
    /// Every plan `execute` was given.
    pub fn written(&self) -> Vec<Plan> {
        self.state.lock().unwrap().plans.clone()
    }
    pub fn calls(&self) -> Vec<String> {
        self.state.lock().unwrap().calls.clone()
    }
    fn rec(&self, what: impl Into<String>) {
        self.state.lock().unwrap().calls.push(what.into());
    }
}

impl Installer for FakeInstaller {
    fn disks(&self) -> Vec<DiskInfo> {
        self.rec("disks");
        self.state.lock().unwrap().disks.clone()
    }
    fn source(&self, _: &[DiskInfo]) -> Result<SourceInfo, String> {
        self.rec("source");
        self.state.lock().unwrap().source.clone()
    }
    fn uefi(&self) -> bool {
        self.state.lock().unwrap().uefi
    }
    fn execute(&self, plan: &Plan, progress: &mut dyn FnMut(Progress)) -> Result<InstallReport, String> {
        self.rec(format!("execute({})", plan.target.drive.path));
        let mut s = self.state.lock().unwrap();
        if let Some(why) = &s.refuse {
            return Err(why.clone());
        }
        s.plans.push(plan.clone());
        drop(s);
        for (phase, done) in [(Phase::Writing, 0), (Phase::Writing, 1), (Phase::Verifying, 1)] {
            progress(Progress { phase, done, total: 1, elapsed: Duration::ZERO });
        }
        Ok(InstallReport { written: 1, head_sha256: String::new(), dry_run: false, checks: vec![] })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_core_api::installer::NoInstaller;

    #[test]
    fn the_fake_answers_what_it_was_given_and_a_machine_without_an_installer_refuses() {
        let f = FakeInstaller::new();
        assert!(!f.available(), "no source: nothing to install from");
        f.set_uefi(true);
        assert!(f.uefi());
        assert_eq!(f.source(&[]).unwrap_err(), "nothing to copy from");
        assert!(f.disks().is_empty());
        assert_eq!(f.calls(), vec!["disks", "source", "source", "disks"]);
        let n = NoInstaller;
        assert!(!n.available() && !n.uefi() && n.disks().is_empty());
    }

    #[test]
    fn the_made_up_disk_and_stick_give_a_machine_something_to_install_onto() {
        let f = FakeInstaller::new();
        f.set_one_disk_and_a_stick("sdb", 256_000_000_000);
        assert!(f.available());
        let d = f.disks();
        assert_eq!((d.len(), d[0].drive.name.as_str(), d[0].drive.path.as_str(), d[0].drive.size_bytes), (1, "sdb", "/dev/sdb", 256_000_000_000));
        assert!(d[0].drive.mounts.is_empty() && !d[0].drive.removable && d[0].gpt);
        let s = f.source(&d).unwrap();
        assert_eq!((s.p1_start, s.p1_sectors, s.p2_start, &s.sector0[510..]), (2048, 8192, 10240, &[0x55u8, 0xAA][..]));
        assert!(f.written().is_empty(), "nothing is written by making the machine up");
    }
}
