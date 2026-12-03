use super::*;

/// The statics are one story, so one test walks it in order (parallel tests would see each other's state).
#[test]
fn a_restart_is_refused_without_a_supervised_program_and_taken_once_with_one() {
    assert!(!supervised() && current_exe().is_none());
    assert!(request_restart(Path::new("/run/iyakki/live/prog-ui-x")).unwrap_err().contains("not running as its own program"));
    assert_eq!(take_restart(), None, "a refused request leaves nothing behind");
    mark_running(Path::new("/usr/bin/iyakki-ui"));
    assert!(supervised());
    assert_eq!(current_exe().as_deref(), Some(Path::new("/usr/bin/iyakki-ui")));
    request_restart(Path::new("/run/iyakki/live/prog-ui-x")).unwrap();
    assert_eq!(take_restart().as_deref(), Some(Path::new("/run/iyakki/live/prog-ui-x")));
    assert_eq!(take_restart(), None, "once");
    mark_stopped();
    assert!(!supervised());
    assert!(request_restart(Path::new("/x")).is_err(), "given up on: the shell is a thread, nothing to restart");
}

/// The UI program the old core left behind is stopped; another child of the same parent is not.
#[test]
fn the_ui_program_the_old_core_left_behind_is_stopped_and_other_children_are_not() {
    let d = std::env::temp_dir().join(format!("iyakki-uilive-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    // a program with the name the supervisor looks for, and one with another name
    let (ui, other) = (d.join("iyakki-ui"), d.join("lv-other"));
    // the kernel names a process after the file it was started from (a link keeps its own name): two links to the shell that wait a while
    std::os::unix::fs::symlink("/bin/sh", &ui).unwrap();
    std::os::unix::fs::symlink("/bin/sh", &other).unwrap();
    let start = |p: &Path| std::process::Command::new(p).args(["-c", "sleep 30; sleep 1"]).spawn().unwrap();
    let keep = start(&other);
    let gone = start(&ui);
    let me = std::process::id();
    assert!(child_pids(Path::new("/proc"), me).contains(&gone.id()));
    let n = stop_children(Path::new("/proc"), me, "iyakki-ui", Duration::from_secs(5));
    assert_eq!(n, 1);
    // read /proc, not `try_wait`: other tests of this program reap children of the process too
    let alive = |pid: u32| std::fs::read_to_string(format!("/proc/{pid}/stat")).ok().and_then(|t| t.rsplit(')').next().map(|r| !r.trim_start().starts_with('Z'))).unwrap_or(false);
    assert!(!alive(gone.id()), "the UI program is gone");
    assert!(alive(keep.id()), "the other child still runs");
    // SAFETY: kill(2) with the pid of our own child
    unsafe { libc::kill(keep.id() as libc::pid_t, libc::SIGKILL) };
    let _ = std::fs::remove_dir_all(&d);
}

/// A live push of the core starts a new core process; the UI program it starts must be the one that was pushed, not the image's file again
/// (F-SDK-1372, KI-1602). The choice is kept in memory (the live folder is `/run`), only for a program under that folder, and ends with the
/// pushed program being given up on or with a reboot.
#[test]
fn the_ui_program_pushed_before_a_live_restart_of_the_core_is_the_one_started_after_it_and_only_when_it_is_still_there() {
    let d = std::env::temp_dir().join(format!("iyakki-uikept-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let image = d.join("image-iyakki-ui");
    let pushed = d.join("prog-ui-a");
    std::fs::write(&image, b"i").unwrap();
    std::fs::write(&pushed, b"p").unwrap();
    // nothing kept: the image's file
    assert_eq!(kept_program(&d, &image), None);
    // the image's own file running keeps nothing; a pushed one is kept
    keep_for_restart(&d, &image, &image);
    assert_eq!(kept_program(&d, &image), None);
    keep_for_restart(&d, &pushed, &image);
    assert_eq!(kept_program(&d, &image), Some(pushed.clone()));
    // the pushed program was given up on: the image's file runs again and nothing stays kept
    keep_for_restart(&d, &image, &image);
    assert_eq!(kept_program(&d, &image), None);
    // a pushed program that is gone (a patch removed) is not started
    keep_for_restart(&d, &pushed, &image);
    std::fs::remove_file(&pushed).unwrap();
    assert_eq!(kept_program(&d, &image), None);
    // a kept record that names a file outside the live folder (somebody wrote it) is not trusted
    std::fs::write(&pushed, b"p").unwrap();
    std::fs::write(d.join(KEPT_FILE), "/usr/bin/sh").unwrap();
    assert_eq!(kept_program(&d, &image), None);
    let _ = std::fs::remove_dir_all(&d);
}
