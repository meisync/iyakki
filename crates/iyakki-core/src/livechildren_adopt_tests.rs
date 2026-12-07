//! F-SDK-4902 (written test first; red: `plan_adopt` and `reconcile_adopt` did not exist). A child that runs exactly the helper the new core wants is ADOPTED, not
//! stopped; a helper of the same program whose arguments changed or whose setting is now off is stale and stopped; everything else is left.

use super::*;
use std::path::PathBuf;

fn alive(pid: u32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat")).ok().and_then(|t| t.rsplit(')').next().map(|r| !r.trim_start().starts_with('Z'))).unwrap_or(false)
}

fn kill(pid: u32) {
    // SAFETY: kill(2) with the pid of our own child
    unsafe { libc::kill(pid as libc::pid_t, libc::SIGKILL) };
}

#[test]
fn a_copy_of_a_wanted_helper_is_adopted_a_stale_helper_is_stopped_and_every_other_child_is_left() {
    let d = std::env::temp_dir().join(format!("iyakki-lchild-adopt-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let (helper, other) = (d.join("lv-helper2"), d.join("lv-other2"));
    std::os::unix::fs::symlink("/bin/sh", &helper).unwrap();
    std::os::unix::fs::symlink("/bin/sh", &other).unwrap();
    // the first argument is the subcommand a real helper has (`fan-service`, `vpn-helper`); in this test `-c` plays it, and `-e -c` is "another kind of child"
    let launch = |p: &PathBuf, script: &str, sub: &str| {
        let mut c = std::process::Command::new(p);
        if sub == "k3s" {
            c.arg("-e");
        }
        c.args(["-c", script]).spawn().unwrap()
    };
    let same = launch(&helper, "sleep 40; sleep 1", "fan-service");
    let stale_args = launch(&helper, "sleep 41; sleep 1", "fan-service");
    let off = launch(&helper, "sleep 42; sleep 1", "vpn-helper");
    let not_a_helper = launch(&helper, "sleep 43; sleep 1", "k3s");
    let other_prog = launch(&other, "sleep 40; sleep 1", "fan-service");
    let spec = Spec { name: "fan".into(), program: PathBuf::from("/somewhere/lv-helper2"), args: vec!["-c".into(), "sleep 40; sleep 1".into()] };
    let me = std::process::id();
    let p = plan_adopt(Path::new("/proc"), me, std::slice::from_ref(&spec), "lv-helper2", &["-c"]);
    let ids = |v: &[ChildRec]| v.iter().map(|c| c.pid).collect::<Vec<_>>();
    assert_eq!(p.adopt.iter().map(|(n, c)| (n.clone(), c.pid)).collect::<Vec<_>>(), vec![("fan".to_string(), same.id())]);
    assert!(ids(&p.stale).contains(&stale_args.id()) && ids(&p.stale).contains(&off.id()), "changed arguments and a switched-off helper are stale: {:?}", p.stale);
    assert!(!ids(&p.stale).contains(&not_a_helper.id()) && !ids(&p.stale).contains(&other_prog.id()));
    assert!(ids(&p.left).contains(&not_a_helper.id()) && ids(&p.left).contains(&other_prog.id()));
    assert!(alive(same.id()) && alive(stale_args.id()), "planning touches nothing");
    // the act: the stale ones are stopped, the adopted one and the others keep running
    let out = reconcile_adopt(Path::new("/proc"), me, std::slice::from_ref(&spec), "lv-helper2", &["-c"], Duration::from_secs(5));
    assert_eq!(out.adopt.len(), 1);
    assert!(!alive(stale_args.id()) && !alive(off.id()), "stale helpers stopped");
    assert!(alive(same.id()) && alive(not_a_helper.id()) && alive(other_prog.id()), "adopted and others still run");
    // one spec adopts only one child: a second copy of the same helper is stale
    let twin = launch(&helper, "sleep 40; sleep 1", "fan-service");
    let p2 = plan_adopt(Path::new("/proc"), me, std::slice::from_ref(&spec), "lv-helper2", &["-c"]);
    assert_eq!(p2.adopt.len(), 1);
    assert_eq!(ids(&p2.stale).len(), 1, "the second copy is stale: {:?}", p2.stale);
    for pid in [same.id(), not_a_helper.id(), other_prog.id(), twin.id()] {
        kill(pid);
    }
    let _ = std::fs::remove_dir_all(&d);
}
