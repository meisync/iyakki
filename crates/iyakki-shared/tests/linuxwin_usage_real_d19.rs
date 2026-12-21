//! F-SDK-1301, real run (lane sdk-70-amd-d19): what the core answers to a page that asks for the use of a Linux window's programs (`CoreHost::family_usage`, which is
//! `linuxwin::usage_of` over the core's own `/proc`): read from the REAL `/proc` of this machine for a real tree of real processes, not a made-up table.
#![cfg(target_os = "linux")]

use std::path::Path;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::time::Duration;

use iyakki_shared::linuxwin::usage_of;
use iyakki_testkit::wait::wait_for_state;

struct Tree(std::process::Child);
impl Drop for Tree {
    fn drop(&mut self) {
        // only what this test started: its own process group (made at the start, the group id is the shell's pid), then the shell by its handle
        let _ = Command::new("kill").args(["-KILL", "--", &format!("-{}", self.0.id())]).status();
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn the_use_of_a_real_program_tree_counts_its_children_and_grandchildren_and_nothing_else() {
    // a shell (root) -> a sub shell -> two sleeps; plus one more sleep of the root; a SECOND tree that must not be counted
    let script = "sleep 60 & ( sleep 60 & sleep 60 & wait ) & wait";
    let root = Tree(Command::new("sh").args(["-c", script]).process_group(0).stdin(Stdio::null()).stdout(Stdio::null()).spawn().expect("sh starts"));
    let other = Tree(Command::new("sh").args(["-c", "sleep 60 & wait"]).process_group(0).stdin(Stdio::null()).stdout(Stdio::null()).spawn().expect("sh starts"));
    let proc = Path::new("/proc");
    // sh + sleep + subshell + two sleeps = 5 programs in the first tree
    let u = wait_for_state(Duration::from_secs(20), || {
        let u = usage_of(proc, root.0.id());
        if u.procs >= 5 { Ok(u) } else { Err(format!("only {} processes of the tree seen so far", u.procs)) }
    });
    assert_eq!(u.procs, 5, "the shell, its sleep, the sub shell and the sub shell's two sleeps");
    assert!(u.rss_kb > 0, "memory read from the real /proc/PID/status: {u:?}");
    let o = wait_for_state(Duration::from_secs(20), || {
        let o = usage_of(proc, other.0.id());
        if o.procs >= 2 { Ok(o) } else { Err("the other tree is not up yet".into()) }
    });
    assert_eq!(o.procs, 2, "the other tree is its own family");
    // a pid that does not exist is nothing, and so is a folder that is not a /proc
    assert_eq!(usage_of(proc, 4_000_000_000).procs, 0);
    assert_eq!(usage_of(Path::new("/nonexistent-proc"), root.0.id()).procs, 0);
    // the root shell ends: its sleeps are no longer below it, so the family is no longer counted
    let mut root = root;
    let id = root.0.id();
    root.0.kill().unwrap();
    root.0.wait().unwrap();
    let after = wait_for_state(Duration::from_secs(20), || {
        let a = usage_of(proc, id);
        if a.procs < 5 { Ok(a) } else { Err("the family is still counted".into()) }
    });
    assert_eq!(after.procs, 0, "{after:?}");
}
