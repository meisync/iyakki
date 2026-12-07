//! F-SDK-9103: the namespace plan of a Linux app and its set-up over a made-up kernel. To remove: delete with `namespace.rs`.

use super::*;
use crate::namespace::{setup, NsError, NsKernel, NsStep, SYSTEM_RO};

fn home(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("iyakki-approot-ns-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[derive(Default)]
struct Fake {
    log: Vec<String>,
    fail_on: Option<&'static str>,
}
impl Fake {
    fn go(&mut self, what: String, key: &'static str) -> Result<(), String> {
        self.log.push(what);
        if self.fail_on == Some(key) { Err("the kernel said no".into()) } else { Ok(()) }
    }
}
impl NsKernel for Fake {
    fn unshare(&mut self) -> Result<(), String> {
        self.go("unshare".into(), "unshare")
    }
    fn bind(&mut self, from: &Path, to: &Path, options: &str) -> Result<(), String> {
        self.go(format!("bind {} {} {options}", from.display(), to.display()), if from.starts_with("/usr") { "bind-usr" } else { "bind" })
    }
    fn tmpfs(&mut self, at: &Path, bytes: u64) -> Result<(), String> {
        self.go(format!("tmpfs {} {bytes}", at.display()), "tmpfs")
    }
    fn enter_root(&mut self, r: &Path) -> Result<(), String> {
        self.go(format!("enter {}", r.display()), "enter")
    }
    fn unmount(&mut self, at: &Path) -> Result<(), String> {
        self.go(format!("unmount {}", at.display()), "unmount")
    }
}

#[test]
fn the_plan_binds_the_apps_root_and_only_the_system_folders_read_only_and_nothing_of_the_home() {
    let h = home("plan");
    let roots = Roots::new(&h);
    roots.ensure("notes").unwrap();
    roots.ensure("mail").unwrap();
    let runtime = std::env::temp_dir().join("iyakki-runtime-x");
    let p = roots.bind_plan("notes", &runtime, &SYSTEM_RO[..3], false, 8 << 20).unwrap();
    assert_eq!(p.new_root, runtime.join("approot/notes"));
    assert_eq!(p.steps.first(), Some(&NsStep::Unshare));
    assert!(matches!(p.steps.last(), Some(NsStep::EnterRoot { new_root }) if *new_root == p.new_root), "the root is entered last");
    let binds: Vec<(&PathBuf, &PathBuf, &String)> = p.steps.iter().filter_map(|s| if let NsStep::Bind { from, to, options } = s { Some((from, to, options)) } else { None }).collect();
    assert_eq!(binds.len(), 4, "the app's root and three system folders");
    assert_eq!(binds[0].0, &h.join(".data/notes"));
    assert!(binds[0].2.contains("rw") && binds[0].2.contains("nosuid") && binds[0].2.contains("nodev") && binds[0].2.contains("noexec"));
    for (from, to, opts) in &binds[1..] {
        assert!(SYSTEM_RO.contains(&from.to_str().unwrap()) && opts.starts_with("ro,"), "{from:?} is bound read-only: {opts}");
        assert!(to.starts_with(&p.new_root));
    }
    // nothing of the home or of another app is ever a source
    for (from, _, _) in &binds {
        assert!(!from.starts_with(h.join(".data/mail")) && **from != h, "{from:?}");
    }
    // a folder that is missing here is skipped; `exec` drops noexec
    assert_eq!(roots.bind_plan("notes", &runtime, &[], true, 1 << 20).unwrap().steps.len(), 4, "unshare, root, tmp, enter");
    assert!(!matches!(&roots.bind_plan("notes", &runtime, &[], true, 1).unwrap().steps[1], NsStep::Bind { options, .. } if options.contains("noexec")));
}

#[test]
fn the_plan_refuses_a_bad_id_no_root_a_linked_root_and_a_runtime_place_inside_the_home() {
    let h = home("refuse");
    let roots = Roots::new(&h);
    let rt = std::env::temp_dir().join("iyakki-runtime-y");
    assert_eq!(roots.bind_plan("../x", &rt, &[], false, 1), Err(NsError::BadId));
    assert_eq!(roots.bind_plan("ghost", &rt, &[], false, 1), Err(NsError::NoRoot));
    roots.ensure("notes").unwrap();
    assert_eq!(roots.bind_plan("notes", &h.join("run"), &[], false, 1), Err(NsError::RuntimeInsideHome));
    assert_eq!(roots.bind_plan("notes", &h.join(".data/run"), &[], false, 1), Err(NsError::RuntimeInsideHome));
    std::os::unix::fs::symlink(h.join(".data/notes"), h.join(".data/linked")).unwrap();
    assert_eq!(roots.bind_plan("linked", &rt, &[], false, 1), Err(NsError::NotAFolder), "a root that is a link is refused");
}

#[test]
fn setup_runs_the_steps_in_order_and_a_failure_undoes_the_mounts_before_it_newest_first() {
    let h = home("setup");
    let roots = Roots::new(&h);
    roots.ensure("notes").unwrap();
    let rt = std::env::temp_dir().join("iyakki-runtime-z");
    let plan = roots.bind_plan("notes", &rt, &["/usr", "/lib"], false, 1024).unwrap();
    let mut k = Fake::default();
    setup(&plan, &mut k).unwrap();
    let n = rt.join("approot/notes");
    assert_eq!(k.log[0], "unshare");
    assert!(k.log[1].starts_with(&format!("bind {} {} rw,nosuid,nodev,noexec", h.join(".data/notes").display(), n.display())));
    assert_eq!(k.log[2], format!("bind /usr {} ro,nosuid,nodev", n.join("usr").display()));
    assert_eq!(k.log.last().unwrap(), &format!("enter {}", n.display()));
    // the second system bind fails (here: any bind from /usr is the first one): the root bind is undone, and the sentence says which step
    let mut bad = Fake { fail_on: Some("bind-usr"), ..Default::default() };
    let e = setup(&plan, &mut bad).unwrap_err();
    assert!(e.to_string().contains("step 3 of") && e.to_string().contains("notes"), "{e}");
    assert_eq!(bad.log.last().unwrap(), &format!("unmount {}", n.display()), "the app's root bind was undone");
    // a failing enter undoes everything, newest first (tmpfs, lib, usr, root)
    let mut late = Fake { fail_on: Some("enter"), ..Default::default() };
    setup(&plan, &mut late).unwrap_err();
    let undone: Vec<&String> = late.log.iter().filter(|l| l.starts_with("unmount")).collect();
    assert_eq!(undone.len(), 4);
    assert!(undone[0].ends_with("tmp") && undone[3].ends_with(&format!("{}", n.display())));
}
