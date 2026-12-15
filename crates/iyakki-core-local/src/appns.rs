//! F-SDK-9103: the real mount steps under `iyakki_approot::ns_setup` (a Linux app gets its root by bind mounts). WHAT: [`RealNs`] is the `NsKernel` of a launcher process (a child
//! that is about to start the app's program): `unshare(CLONE_NEWNS)` and every mount made private, bind mounts (read-only ones remounted read-only, because a bind ignores `ro`
//! on the first call), a `tmpfs` for `/tmp`, then `chroot` into the new root. WHY here: this crate has `libc`; `iyakki-approot` stays std only. It must only ever run in a CHILD of
//! the core (the namespace and the root belong to the process): never call [`ns_setup`](iyakki_approot::ns_setup) with it in the core itself.
//! Known wart (the plan was silent): the mount points of the system folders (`usr`, `lib`, ...) are made as empty folders inside the app's root, so the app and Settings see them as
//! "other" bytes of zero; a tmpfs skeleton that holds the mount points would avoid it, at the cost of the app's root no longer being `/` itself (open).
//! NOT run on a machine (needs root and a child process): the pure part (`mount_flags`) is tested; the run is the row's Manual. HOW to remove: delete this file and its `mod` line.

#![cfg(target_os = "linux")]

use std::ffi::CString;
use std::path::Path;

use iyakki_approot::NsKernel;

/// The mount flags of an options text (`rw,nosuid,nodev,noexec`, `ro,nosuid,nodev`); a word that is not one of these is refused so a typo never loosens a mount.
pub fn mount_flags(options: &str) -> Result<libc::c_ulong, String> {
    let mut f: libc::c_ulong = 0;
    for w in options.split(',').filter(|w| !w.is_empty()) {
        f |= match w {
            "rw" => 0,
            "ro" => libc::MS_RDONLY,
            "nosuid" => libc::MS_NOSUID,
            "nodev" => libc::MS_NODEV,
            "noexec" => libc::MS_NOEXEC,
            other => return Err(format!("the mount option `{other}` is not one of rw, ro, nosuid, nodev, noexec")),
        };
    }
    Ok(f)
}

fn c(p: &Path) -> Result<CString, String> {
    CString::new(p.as_os_str().as_encoded_bytes()).map_err(|_| "a path holds a NUL".to_string())
}

fn last(what: &str) -> String {
    format!("{what}: {}", std::io::Error::last_os_error())
}

pub struct RealNs;

impl NsKernel for RealNs {
    fn unshare(&mut self) -> Result<(), String> {
        // SAFETY: plain system calls with constant arguments and NUL-terminated literals.
        unsafe {
            if libc::unshare(libc::CLONE_NEWNS) != 0 {
                return Err(last("a new mount namespace could not be made"));
            }
            if libc::mount(std::ptr::null(), c"/".as_ptr(), std::ptr::null(), libc::MS_REC | libc::MS_PRIVATE, std::ptr::null()) != 0 {
                return Err(last("the mounts could not be made private"));
            }
        }
        Ok(())
    }

    fn bind(&mut self, from: &Path, to: &Path, options: &str) -> Result<(), String> {
        let flags = mount_flags(options)?;
        let (f, t) = (c(from)?, c(to)?);
        std::fs::create_dir_all(to).map_err(|e| format!("the mount point could not be made: {e}"))?;
        // SAFETY: both paths are NUL-terminated and live for the calls.
        unsafe {
            if libc::mount(f.as_ptr(), t.as_ptr(), std::ptr::null(), libc::MS_BIND, std::ptr::null()) != 0 {
                return Err(last("the bind mount failed"));
            }
            // a bind mount takes its flags only on a remount
            if flags != 0 && libc::mount(std::ptr::null(), t.as_ptr(), std::ptr::null(), libc::MS_BIND | libc::MS_REMOUNT | flags, std::ptr::null()) != 0 {
                let e = last("the mount could not be restricted");
                libc::umount2(t.as_ptr(), libc::MNT_DETACH);
                return Err(e);
            }
        }
        Ok(())
    }

    fn tmpfs(&mut self, at: &Path, bytes: u64) -> Result<(), String> {
        let t = c(at)?;
        std::fs::create_dir_all(at).map_err(|e| format!("the mount point could not be made: {e}"))?;
        let data = CString::new(format!("size={bytes},mode=1777")).map_err(|_| "bad size".to_string())?;
        // SAFETY: NUL-terminated strings that live for the call.
        let r = unsafe { libc::mount(c"tmpfs".as_ptr(), t.as_ptr(), c"tmpfs".as_ptr(), libc::MS_NOSUID | libc::MS_NODEV, data.as_ptr().cast()) };
        if r != 0 { Err(last("the temporary folder could not be mounted")) } else { Ok(()) }
    }

    fn enter_root(&mut self, new_root: &Path) -> Result<(), String> {
        let r = c(new_root)?;
        // SAFETY: NUL-terminated path; chdir first so the chroot leaves no handle to the old root.
        unsafe {
            if libc::chdir(r.as_ptr()) != 0 || libc::chroot(c".".as_ptr()) != 0 || libc::chdir(c"/".as_ptr()) != 0 {
                return Err(last("the root could not be entered"));
            }
        }
        Ok(())
    }

    fn unmount(&mut self, at: &Path) -> Result<(), String> {
        let t = c(at)?;
        // SAFETY: NUL-terminated path.
        if unsafe { libc::umount2(t.as_ptr(), libc::MNT_DETACH) } != 0 { Err(last("the mount could not be undone")) } else { Ok(()) }
    }
}

/// F-SDK-9103: what the launcher child starts. `program` is a path as the APP sees it (inside the new root: one of the read-only system folders or a file of its own root); `env` is
/// the whole environment (stricter choice: the child starts with NOTHING of the core's environment, so no token or home path leaks in).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launch {
    pub program: std::path::PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

/// How the child gets its kernel (a closure so a test can hand it a fake; the real one is [`real_kernel`]).
pub type MakeKernel = std::sync::Arc<dyn Fn() -> Box<dyn NsKernel> + Send + Sync>;

/// The real kernel steps.
pub fn real_kernel() -> MakeKernel {
    std::sync::Arc::new(|| Box::new(RealNs) as Box<dyn NsKernel>)
}

/// Start `launch` as a child whose mount namespace is set up by `plan` BEFORE the program starts (the launcher child that calls `ns_setup`). The steps run in the child between the fork
/// and the exec (the namespace and the root belong to that child alone, never to the core); when a step fails nothing starts and the sentence of the failed step comes back (the child
/// writes it to a pipe, because an exec error carries only a number). The program must be an absolute path without `..` or NUL.
pub fn spawn_in_ns(plan: &iyakki_approot::BindPlan, launch: &Launch, kernel: MakeKernel) -> Result<std::process::Child, String> {
    use std::io::{Read, Write};
    use std::os::unix::process::CommandExt;
    let prog = launch.program.to_string_lossy();
    if !launch.program.is_absolute() || prog.contains('\0') || launch.program.components().any(|c| matches!(c, std::path::Component::ParentDir)) {
        return Err("the program of an app is an absolute path inside its own view, without ..".into());
    }
    let (mut rd, wr) = std::io::pipe().map_err(|e| format!("the launcher could not make its pipe: {e}"))?;
    let mut cmd = std::process::Command::new(&launch.program);
    cmd.args(&launch.args).env_clear().envs(launch.env.iter().map(|(k, v)| (k, v))).stdin(std::process::Stdio::null());
    let plan = plan.clone();
    // SAFETY: the closure runs in the forked child before exec. It uses the plan, the kernel steps (system calls and a few folder makes) and one write to a pipe; the parent holds no lock it needs.
    unsafe {
        cmd.pre_exec(move || {
            let mut k = kernel();
            iyakki_approot::ns_setup(&plan, &mut *k).map_err(|e| {
                let _ = (&wr).write_all(e.to_string().as_bytes());
                std::io::Error::from_raw_os_error(libc::EPERM)
            })
        });
    }
    let spawned = cmd.spawn();
    drop(cmd); // the parent's copy of the write end goes with the command
    match spawned {
        Ok(child) => Ok(child),
        Err(e) => {
            let mut said = String::new();
            let _ = rd.read_to_string(&mut said);
            Err(if said.is_empty() { format!("the app could not be started: {e}") } else { said })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A kernel that only writes down what the child asked it to do (a file named by the test), so the real fork and exec path runs without root.
    struct Note(std::path::PathBuf, Option<&'static str>);
    impl NsKernel for Note {
        fn unshare(&mut self) -> Result<(), String> {
            self.line("unshare")
        }
        fn bind(&mut self, _f: &Path, to: &Path, o: &str) -> Result<(), String> {
            self.line(&format!("bind {} {o}", to.file_name().unwrap().to_string_lossy()))
        }
        fn tmpfs(&mut self, _a: &Path, _b: u64) -> Result<(), String> {
            self.line("tmpfs")
        }
        fn enter_root(&mut self, _n: &Path) -> Result<(), String> {
            self.line("enter")
        }
        fn unmount(&mut self, _a: &Path) -> Result<(), String> {
            self.line("unmount")
        }
    }
    impl Note {
        fn line(&mut self, what: &str) -> Result<(), String> {
            use std::io::Write;
            if self.1 == Some(what.split(' ').next().unwrap()) {
                return Err("the kernel said no".into());
            }
            let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&self.0).unwrap();
            writeln!(f, "{what}").unwrap();
            Ok(())
        }
    }

    fn plan_of(tag: &str) -> (iyakki_approot::BindPlan, std::path::PathBuf) {
        let d = std::env::temp_dir().join(format!("iyakki-appns-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let home = d.join("home");
        std::fs::create_dir_all(&home).unwrap();
        let roots = iyakki_approot::Roots::new(&home);
        roots.ensure("notes").unwrap();
        (roots.bind_plan("notes", &d.join("run"), &["/usr", "/bin"], false, 1 << 20).unwrap(), d)
    }

    #[test]
    fn the_launcher_child_runs_the_steps_in_order_before_the_program_and_the_program_starts() {
        let (plan, d) = plan_of("order");
        let log = d.join("steps.txt");
        let l2 = log.clone();
        let launch = Launch { program: "/bin/true".into(), args: vec![], env: vec![("A".into(), "1".into())] };
        let mut child = spawn_in_ns(&plan, &launch, std::sync::Arc::new(move || Box::new(Note(l2.clone(), None)) as Box<dyn NsKernel>)).expect("the program starts after the steps");
        assert!(child.wait().unwrap().success());
        let said = std::fs::read_to_string(&log).unwrap();
        let lines: Vec<&str> = said.lines().collect();
        assert_eq!(lines.first(), Some(&"unshare"));
        assert_eq!(lines[1], "bind notes rw,nosuid,nodev,noexec", "the app's own root first, no exec");
        assert!(lines.contains(&"bind usr ro,nosuid,nodev") && lines.contains(&"tmpfs"));
        assert_eq!(lines.last(), Some(&"enter"), "the root is entered last, right before the program");
    }

    #[test]
    fn a_failed_step_starts_nothing_says_which_step_and_a_bad_program_path_is_refused_at_once() {
        let (plan, d) = plan_of("fail");
        let log = d.join("steps.txt");
        let l2 = log.clone();
        let marker = d.join("ran");
        let touch = Launch { program: "/usr/bin/touch".into(), args: vec![marker.display().to_string()], env: vec![] };
        let err = spawn_in_ns(&plan, &touch, std::sync::Arc::new(move || Box::new(Note(l2.clone(), Some("tmpfs"))) as Box<dyn NsKernel>)).unwrap_err();
        assert!(err.contains("failed") && err.contains("the kernel said no") && err.contains("notes"), "{err}");
        assert!(!marker.exists(), "the program never started");
        assert!(std::fs::read_to_string(&log).unwrap().contains("unmount"), "what was mounted before the failure is undone");
        for bad in ["bin/true", "/bin/../etc/x", "/bin/tr\0ue"] {
            let l = Launch { program: bad.into(), args: vec![], env: vec![] };
            assert!(spawn_in_ns(&plan, &l, real_kernel()).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_options_of_a_plan_become_the_flags_and_a_word_that_is_not_one_is_refused() {
        assert_eq!(mount_flags("rw").unwrap(), 0);
        assert_eq!(mount_flags("ro,nosuid,nodev").unwrap(), libc::MS_RDONLY | libc::MS_NOSUID | libc::MS_NODEV);
        assert_eq!(mount_flags("rw,nosuid,nodev,noexec").unwrap(), libc::MS_NOSUID | libc::MS_NODEV | libc::MS_NOEXEC);
        assert!(mount_flags("rw,suid").unwrap_err().contains("suid"), "a typo never loosens a mount");
        assert!(mount_flags("rw,exec").is_err());
    }

    #[test]
    fn a_path_with_a_nul_is_refused_before_any_system_call() {
        assert!(RealNs.bind(Path::new("/a\0b"), Path::new("/x"), "ro").is_err());
        assert!(RealNs.unmount(Path::new("/a\0b")).is_err());
    }
}
