//! The few facts the kit asks the operating system. Each works on Linux and on macOS (tests run on both: the Mac build hosts run the unit
//! tests); where one of them has no answer the function says so with `None` and the caller degrades, it never fails the test for it.

use std::path::Path;

/// Does a process with this id exist? (`kill(pid, 0)`: no signal is sent.)
pub fn alive(pid: u32) -> bool {
    if pid == 0 || pid > i32::MAX as u32 {
        return false;
    }
    // SAFETY: signal 0 sends nothing; the call only checks that the process exists.
    let r = unsafe { libc::kill(pid as libc::pid_t, 0) };
    r == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

/// The id of this boot of the machine, where there is one (Linux); `None` on macOS.
pub fn boot_id() -> Option<String> {
    std::fs::read_to_string("/proc/sys/kernel/random/boot_id").ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

/// How many threads this process has now. Linux: the entries of `/proc/self/task`. macOS: `ps -M` of this process. `None`: unknown.
pub fn thread_count() -> Option<usize> {
    if let Ok(rd) = std::fs::read_dir("/proc/self/task") {
        return Some(rd.flatten().count());
    }
    let out = std::process::Command::new("ps").args(["-M", "-p", &std::process::id().to_string()]).output().ok()?;
    let n = String::from_utf8_lossy(&out.stdout).lines().count();
    (out.status.success() && n > 1).then(|| n - 1)
}

/// The child processes of this process that exist now (with zombies: a child nobody waited for is a leak too). `None`: unknown.
pub fn child_pids() -> Option<Vec<u32>> {
    let me = std::process::id();
    if let Ok(rd) = std::fs::read_dir("/proc") {
        let mut v = Vec::new();
        for e in rd.flatten() {
            let Some(pid) = e.file_name().to_str().and_then(|n| n.parse::<u32>().ok()) else { continue };
            // field 4 of /proc/<pid>/stat is the parent; the name (field 2) may hold spaces and brackets, so count from the last ')'
            let Ok(stat) = std::fs::read_to_string(e.path().join("stat")) else { continue };
            let parent = stat.rsplit_once(')').and_then(|(_, rest)| rest.split_whitespace().nth(1)).and_then(|p| p.parse::<u32>().ok());
            if parent == Some(me) {
                v.push(pid);
            }
        }
        return Some(v);
    }
    let out = std::process::Command::new("pgrep").args(["-P", &me.to_string()]).output().ok()?;
    // pgrep itself is a child while it runs: it is gone when its output is read
    Some(String::from_utf8_lossy(&out.stdout).lines().filter_map(|l| l.trim().parse::<u32>().ok()).filter(|p| alive(*p)).collect())
}

/// Copies a file so that the copy shares the blocks of the original until one of them is written (a reflink): instant, and a write to the
/// copy never reaches the original. False when the file system cannot do it (the caller copies the bytes then).
pub fn reflink(from: &Path, to: &Path) -> bool {
    #[cfg(target_os = "linux")]
    {
        use std::os::fd::AsRawFd;
        let (Ok(src), Ok(dst)) = (std::fs::File::open(from), std::fs::OpenOptions::new().write(true).create_new(true).open(to)) else { return false };
        // SAFETY: both descriptors are open and owned by the two files above; FICLONE only reads the source descriptor number.
        let ok = unsafe { libc::ioctl(dst.as_raw_fd(), libc::FICLONE as _, src.as_raw_fd()) } == 0;
        if !ok {
            drop(dst);
            let _ = std::fs::remove_file(to);
        }
        ok
    }
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::ffi::OsStrExt;
        let (Ok(a), Ok(b)) = (std::ffi::CString::new(from.as_os_str().as_bytes()), std::ffi::CString::new(to.as_os_str().as_bytes())) else { return false };
        // SAFETY: both pointers are valid NUL-terminated paths for the length of the call.
        unsafe { libc::clonefile(a.as_ptr(), b.as_ptr(), 0) == 0 }
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = (from, to);
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_process_is_alive_a_reaped_child_is_not_and_the_counts_answer_where_the_system_can() {
        assert!(alive(std::process::id()));
        let mut c = std::process::Command::new("true").spawn().unwrap();
        let pid = c.id();
        c.wait().unwrap();
        assert!(!alive(pid) || child_pids().is_some_and(|k| !k.contains(&pid)), "a child that was waited for is gone");
        if let Some(n) = thread_count() {
            assert!(n >= 1);
        }
        // Linux has a boot id, macOS has none: both are answers
        assert_eq!(boot_id().is_some(), Path::new("/proc/sys/kernel/random/boot_id").exists());
    }
}
