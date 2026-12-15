//! KI-9641 (found 2026-12-13, MacBook Pro 14,1; cause proven by a root diagnosis on the device): the data folder `/var/lib/iyakki` is `drwx------ root`, so
//! once the sandbox runner has changed its file identity to the sandbox's own root (`setfsuid`) it cannot walk below it any more: every bind from a path under
//! the data folder (the run folder of a Linux window, a person's mounted folder) failed with `mount ...: Permission denied (os error 13)` while binds of
//! `/usr`, `/etc`, `/tmp` and the data folder itself worked. The chosen folders are bound into the new root BEFORE the pivot, while the process still has the
//! identity of the program that started it (the sandbox's own root bind, which also walks below the data folder, works the same way).
//! A real run needs root and a kernel (done on the device); this guards the order in the source so the bind is not moved back behind the identity change.

const SRC: &str = include_str!("../src/linuxapps_init.rs");

fn init_body() -> &'static str {
    let a = SRC.find("fn init(spec: &Spec)").expect("fn init");
    &SRC[a..]
}

#[test]
fn the_chosen_folders_are_bound_into_the_new_root_before_the_pivot_and_before_the_identity_change() {
    let init = init_body();
    let binds = init.find("for b in &spec.binds {").expect("the bind loop");
    let pivot = init.find("enter_root(root, &put_old)").expect("the pivot");
    let fsuid = init.find("libc::setfsuid(0)").expect("the identity change");
    assert!(binds < pivot && binds < fsuid, "the bind loop must come before enter_root and setfsuid(0)");
}

#[test]
fn a_bind_names_its_mount_point_below_the_new_root_and_its_source_on_the_host() {
    let init = init_body();
    let a = init.find("for b in &spec.binds {").unwrap();
    let end = init[a..].find("\n    }\n").expect("the end of the bind loop");
    let loop_text = &init[a..a + end];
    assert!(loop_text.contains("format!(\"{root}{}\", b.dst)"), "the mount point is below the new root while the host is still the root");
    assert!(!loop_text.contains("/.old"), "no host path through /.old: the source is the host path itself");
}
