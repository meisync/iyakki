//! F-SDK-9103, real run (lane sdk-70-amd-d19): the launcher child makes a REAL mount namespace with the real kernel steps (`RealNs`), binds the app's root and the read-only
//! system folders, mounts a tmpfs, enters the root and starts a real program. The kernel allows it without root inside a user namespace, so the test starts itself again under
//! `unshare --user --map-root-user --mount` (the outer shell here is not root) and the inner run checks what the program SAW from inside.
#![cfg(target_os = "linux")]

use iyakki_core_local::appns::{real_kernel, spawn_in_ns, Launch};
use iyakki_testkit::TestRoot;

const INNER: &str = "IYAKKI_NS_REAL_INNER";

fn can_unshare() -> bool {
    std::process::Command::new("unshare").args(["--user", "--map-root-user", "--mount", "true"]).status().is_ok_and(|s| s.success())
}

#[test]
fn a_linux_app_gets_its_own_root_by_real_mounts_and_sees_nothing_else() {
    if std::env::var(INNER).is_ok() {
        return inner();
    }
    if !iyakki_testkit::require_or_skip("unshare with user namespaces", can_unshare()) {
        return;
    }
    let me = std::env::current_exe().unwrap();
    let out = std::process::Command::new("unshare")
        .args(["--user", "--map-root-user", "--mount"])
        .arg(&me)
        .args(["--exact", "a_linux_app_gets_its_own_root_by_real_mounts_and_sees_nothing_else", "--nocapture", "--test-threads", "1"])
        .env(INNER, "1")
        .output()
        .expect("unshare starts");
    let said = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success() && said.contains("1 passed"), "the inner run failed:\n{said}");
}

fn run_app(t: &TestRoot, home: &std::path::Path, tag: &str, exec: bool) -> String {
    let roots = iyakki_approot::Roots::new(home);
    let present: Vec<&str> = iyakki_approot::SYSTEM_RO.iter().copied().filter(|p| std::path::Path::new(p).exists()).collect();
    let plan = roots.bind_plan("notes", &t.dir(format!("run{tag}")), &present, exec, 1 << 20).unwrap();
    // what the program does inside: every line is a fact the host reads back from the app's own root
    let script = r#"
exec >/report 2>&1
echo "pwd=$(pwd)"
echo "env=$(env | wc -l)"
[ -e /secret ] && echo "sees-other-app-secret"
[ -e /diary ] && echo "sees-home-diary"
[ -e "/.data" ] && echo "sees-data-folder"
echo own > /own.txt && echo "own-root-writable"
echo x > /usr/zz && echo "usr-writable"
echo x > /tmp/t && echo "tmp-writable"
cp /bin/true /own-copy; /own-copy && echo "own-root-exec-ok"
echo done
"#;
    let launch = Launch { program: "/bin/sh".into(), args: vec!["-c".into(), script.into()], env: vec![("PATH".into(), "/usr/bin:/bin".into())] };
    let mut child = spawn_in_ns(&plan, &launch, real_kernel()).unwrap_or_else(|e| panic!("the real namespace could not be made: {e}"));
    assert!(child.wait().unwrap().success(), "the program ran to its end");
    std::fs::read_to_string(home.join(".data/notes/report")).expect("the program wrote its report into its own root")
}

fn inner() {
    let t = TestRoot::new("nsreal");
    let home = t.dir("home");
    let roots = iyakki_approot::Roots::new(&home);
    roots.ensure("notes").unwrap();
    roots.ensure("mail").unwrap();
    std::fs::write(home.join(".data/mail/secret"), "other app").unwrap();
    std::fs::write(home.join("diary"), "the person's own file").unwrap();
    let report = run_app(&t, &home, "a", false);
    for must in ["pwd=/", "own-root-writable", "tmp-writable", "done"] {
        assert!(report.contains(must), "{must} missing:\n{report}");
    }
    for never in ["sees-other-app-secret", "sees-home-diary", "sees-data-folder", "usr-writable", "own-root-exec-ok"] {
        assert!(!report.contains(never), "{never} appeared:\n{report}");
    }
    assert!(report.contains("cannot create /usr/zz: Read-only file system"), "the write to /usr is refused by the read-only mount:\n{report}");
    assert!(report.contains("/own-copy") && report.to_lowercase().contains("permission denied"), "a program copied into the app's root does not run (noexec):\n{report}");
    assert_eq!(std::fs::read_to_string(home.join(".data/notes/own.txt")).unwrap(), "own\n", "the app's file is in its own root on the host");
    assert!(!std::path::Path::new("/usr/zz").exists());
    assert!(report.contains("env=2"), "the environment was only the two words the launcher gave (PATH and the shell's PWD):\n{report}");
    // the stricter default is a choice of the caller: with `exec` the same copy runs
    let _ = std::fs::remove_file(home.join(".data/notes/own-copy"));
    let report = run_app(&t, &home, "b", true);
    assert!(report.contains("own-root-exec-ok"), "with exec allowed the copy runs:\n{report}");
}
