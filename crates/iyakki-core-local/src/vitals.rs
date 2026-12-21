//! The readings of the once-a-minute vitals line of the persistent system log (F-SYS-04): the load, the memory still available, the 10 second
//! pressure of the processor, memory and disk, and the uptime, as the kernel's own text. This is the one reader of those files for the log
//! (the log writer in `iyakki-storage` formats them and never opens `/proc`); every function has an `_in` form that takes the root so a test uses
//! a made-up tree. Also the zone offset the day files use, so the day changes at the person's midnight.

use std::path::Path;

use iyakki_storage::daylog::RawVitals;

fn text(proc_: &Path, name: &str) -> String {
    std::fs::read_to_string(proc_.join(name)).unwrap_or_default()
}

/// The vitals under `proc_` (a file that is not there, such as the pressure files of a kernel built without them, is empty text).
pub fn read_in(proc_: &Path) -> RawVitals {
    RawVitals {
        loadavg: text(proc_, "loadavg"),
        meminfo: text(proc_, "meminfo"),
        pressure_cpu: text(proc_, "pressure/cpu"),
        pressure_memory: text(proc_, "pressure/memory"),
        pressure_io: text(proc_, "pressure/io"),
        uptime: text(proc_, "uptime"),
    }
}

/// [`read_in`] on this machine.
pub fn read() -> RawVitals {
    read_in(Path::new("/proc"))
}

/// The offset from UTC in seconds that `zone` has at `unix`.
pub fn offset_in(zone: &iyakki_clock::Zone, unix: i64) -> i64 {
    zone.local(unix).offset as i64
}

/// The offset of this machine's zone (the person's choice in Settings -> Time, else `TZ`, else `/etc/localtime`, else UTC) at `unix`.
pub fn local_offset(unix: i64) -> i64 {
    offset_in(&iyakki_clock::Zone::system(), unix)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(tag: &str) -> std::path::PathBuf {
        let d = crate::keptlog::tests::dir(&format!("vitals-{tag}"));
        std::fs::create_dir_all(d.join("pressure")).unwrap();
        d
    }

    #[test]
    fn the_vitals_are_read_from_the_kernel_files_and_a_missing_file_is_empty() {
        let d = tree("read");
        std::fs::write(d.join("loadavg"), "0.10 0.20 0.30 1/100 5\n").unwrap();
        std::fs::write(d.join("meminfo"), "MemAvailable: 1024 kB\n").unwrap();
        std::fs::write(d.join("uptime"), "42.00 10.00\n").unwrap();
        std::fs::write(d.join("pressure/cpu"), "some avg10=1.00 avg60=0 avg300=0 total=0\n").unwrap();
        let v = read_in(&d);
        assert!(v.loadavg.starts_with("0.10") && v.meminfo.contains("1024") && v.uptime.starts_with("42") && v.pressure_cpu.contains("avg10=1.00"));
        assert_eq!((v.pressure_memory.as_str(), v.pressure_io.as_str()), ("", ""), "no pressure file: empty, not an error");
        let line = iyakki_storage::daylog::format_vitals(&v, None, 0);
        assert!(line.contains("load 0.10 0.20 0.30") && line.contains("memavail 1 MB") && line.contains("psi10 cpu 1.00 mem - io -") && line.contains("up 42 s"), "{line}");
        assert_eq!(read_in(&d.join("nothing")), RawVitals::default());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_zone_offset_is_the_zones_own() {
        let ist = iyakki_clock::Zone::from_posix("IST-5:30").unwrap();
        assert_eq!(offset_in(&ist, 1_797_377_400), 19_800);
        assert_eq!(offset_in(&iyakki_clock::Zone::utc(), 1_797_377_400), 0);
    }
}
