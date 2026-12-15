//! How big the browser's page cache may be on this machine right now: the machine's memory, the free space of the data volume and the processors
//! (the rest of the browser's speed numbers stays in the apps; moved with F-SDK-1483 so the core can start the shell environment without the apps).

use std::path::Path;

use iyakki_web::net::{self, Budget, CacheSize};

/// What the machine has to spare right now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Machine {
    pub mem_total: u64,
    pub mem_available: u64,
    /// Free bytes on the data volume (0 = unknown).
    pub disk_free: u64,
    pub cores: usize,
}

/// Read the machine through the core API: memory, the data volume's free space, the processor count.
pub fn machine_os(os: &dyn iyakki_core_api::Os, data: &Path) -> Machine {
    let m = crate::memgate::read_mem_os(os);
    Machine { mem_total: m.total, mem_available: m.available, disk_free: os.disks().space(&data.to_string_lossy()).map(|s| s.0).unwrap_or(0), cores: os.sysinfo().cpu_count().map(|n| n as usize).unwrap_or(2) }
}

/// [`machine_os`] on this machine, for code that has no `AppCx` (the shell starting up).
pub fn machine(data: &Path) -> Machine {
    machine_os(&iyakki_core_local::LocalOs::system(), data)
}

/// The cache sizes for this machine and choice.
pub fn budget_for(size: CacheSize, m: &Machine) -> Budget {
    net::budget(size, m.mem_available, m.disk_free)
}

