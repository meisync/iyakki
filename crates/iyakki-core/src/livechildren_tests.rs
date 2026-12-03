use super::*;
use std::path::PathBuf;

fn alive(pid: u32) -> bool {
    // read /proc, not `try_wait`: other tests of this program reap children of the process too
    std::fs::read_to_string(format!("/proc/{pid}/stat")).ok().and_then(|t| t.rsplit(')').next().map(|r| !r.trim_start().starts_with('Z'))).unwrap_or(false)
}

fn kill(pid: u32) {
    // SAFETY: kill(2) with the pid of our own child
    unsafe { libc::kill(pid as libc::pid_t, libc::SIGKILL) };
}

/// A copy of a helper the new core starts itself is stopped, a child with other arguments or another name is left, and a spec that has no
/// arguments never matches by name alone.
#[test]
fn a_copy_of_a_helper_the_new_core_starts_is_stopped_and_every_other_child_is_left_running() {
    let d = std::env::temp_dir().join(format!("iyakki-lchild-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let (helper, other) = (d.join("lv-helper"), d.join("lv-other"));
    std::os::unix::fs::symlink("/bin/sh", &helper).unwrap();
    std::os::unix::fs::symlink("/bin/sh", &other).unwrap();
    let start = |p: &PathBuf, script: &str| std::process::Command::new(p).args(["-c", script]).spawn().unwrap();
    let dup = start(&helper, "sleep 30; sleep 1");
    let same_name_other_args = start(&helper, "sleep 31; sleep 1");
    let other_name_same_args = start(&other, "sleep 30; sleep 1");
    let spec = Spec { name: "lv".into(), program: PathBuf::from("/somewhere/else/lv-helper"), args: vec!["-c".into(), "sleep 30; sleep 1".into()] };
    let me = std::process::id();

    let p = plan(Path::new("/proc"), me, std::slice::from_ref(&spec));
    let pids = |v: &[ChildRec]| v.iter().map(|c| c.pid).collect::<Vec<_>>();
    assert_eq!(pids(&p.stopped).iter().filter(|x| **x == dup.id()).count(), 1);
    assert!(!pids(&p.stopped).contains(&same_name_other_args.id()) && !pids(&p.stopped).contains(&other_name_same_args.id()));
    assert!(pids(&p.left).contains(&same_name_other_args.id()) && pids(&p.left).contains(&other_name_same_args.id()));
    assert!(alive(dup.id()), "planning touches nothing");

    let out = reconcile(Path::new("/proc"), me, std::slice::from_ref(&spec), Duration::from_secs(5));
    assert!(pids(&out.stopped).contains(&dup.id()));
    assert!(!alive(dup.id()), "the copy is gone, so the supervisor's helper is the only one");
    assert!(alive(same_name_other_args.id()) && alive(other_name_same_args.id()), "the others still run");

    // no wanted helper: nothing is stopped
    let none = reconcile(Path::new("/proc"), me, &[], Duration::from_secs(1));
    assert!(none.stopped.is_empty());
    assert!(alive(same_name_other_args.id()));
    // a spec without arguments never matches on the name alone
    let bare = Spec { name: "b".into(), program: helper.clone(), args: vec![] };
    assert!(plan(Path::new("/proc"), me, &[bare]).stopped.is_empty());

    kill(same_name_other_args.id());
    kill(other_name_same_args.id());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_arguments_of_a_process_are_read_without_its_name_and_a_missing_process_reads_nothing() {
    let d = std::env::temp_dir().join(format!("iyakki-lchild-args-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("7")).unwrap();
    std::fs::write(d.join("7/cmdline"), b"/usr/bin/iyakki\0fan-service\0--sys\0/sys\0").unwrap();
    assert_eq!(args_of(&d, 7), Some(vec!["fan-service".into(), "--sys".into(), "/sys".into()]));
    std::fs::write(d.join("7/cmdline"), b"").unwrap();
    assert_eq!(args_of(&d, 7), None, "a process that is gone or a kernel thread has no arguments to compare");
    assert_eq!(args_of(&d, 8), None);
    let _ = std::fs::remove_dir_all(&d);
}
