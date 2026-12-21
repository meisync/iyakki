use super::*;
use std::sync::{Arc, Mutex};

fn lines() -> (Arc<Mutex<Vec<String>>>, impl Fn(&str)) {
    let l: Arc<Mutex<Vec<String>>> = Arc::default();
    let l2 = l.clone();
    (l, move |s: &str| l2.lock().unwrap().push(s.to_string()))
}

type Calls = Arc<Mutex<Vec<(u32, i32)>>>;

fn null_file() -> Result<OwnedFd, String> {
    Ok(std::fs::File::open("/dev/null").map_err(|e| e.to_string())?.into())
}

/// A grab that hands out duplicates of an ordinary file and notes every call.
fn file_grab() -> (Calls, impl Fn(u32, i32) -> Result<OwnedFd, String> + Send + Sync + 'static) {
    let calls: Calls = Arc::default();
    let c2 = calls.clone();
    (calls, move |pid, fd| {
        c2.lock().unwrap().push((pid, fd));
        null_file()
    })
}

fn report(pid: u32, generation: u32, fd: Option<i32>, first_frame: bool) -> Report {
    Report { pid, generation, drm_fd: fd, card: if fd.is_some() { "/dev/dri/card1".into() } else { String::new() }, first_frame }
}

#[test]
fn the_first_start_of_a_boot_shows_the_boot_screen_and_every_later_start_is_quiet() {
    assert_eq!(start_kind(true, false), Kind::Boot, "a real boot: no program has shown a frame yet");
    assert_eq!(start_kind(true, true), Kind::Quiet, "a live push, a crash restart, a start after a live restart of the core");
    assert_eq!(start_kind(false, true), Kind::Boot, "switched off: the old way");
    assert!(launch_args(Kind::Boot, Some((9, "/dev/dri/card1"))).is_empty(), "a boot start gets nothing extra, whatever is kept");
    assert_eq!(launch_args(Kind::Quiet, None), vec!["--quiet-start"]);
    assert_eq!(launch_args(Kind::Quiet, Some((9, "/dev/dri/card1"))), vec!["--quiet-start", "--drm-fd", "9", "--drm-card", "/dev/dri/card1"]);
}

#[test]
fn the_quiet_restart_is_on_unless_the_kernel_parameter_or_the_file_asks_for_the_old_way() {
    assert!(enabled("quiet", false));
    assert!(!enabled("quiet", true), "the file keeps one image on the old way");
    assert!(!enabled("quiet iyakki.uiswap=off", false));
    assert!(enabled("quiet iyakki.uiswap=on", true), "the kernel parameter wins over the file");
}

#[test]
fn a_pushed_program_is_healthy_at_its_own_first_frame_and_the_old_one_is_retired_only_then() {
    let mut s = Swap::default();
    assert_eq!(s.tick(Duration::from_secs(99), None, Some(5)), None, "nothing pushed, nothing to decide");
    s.pushed(PathBuf::from("/usr/bin/iyakki-ui"), Duration::from_secs(100));
    // the report still on the disk is of the program before: that is not the new program's frame
    assert_eq!(s.tick(Duration::from_secs(101), Some(&report(40, 1, Some(9), true)), Some(41)), None);
    // the new program opened the card but has shown nothing yet
    assert_eq!(s.tick(Duration::from_secs(102), Some(&report(41, 1, Some(9), false)), Some(41)), None);
    assert!(s.pending(), "the old program is not retired before the first frame");
    // between two starts (the new one crashed and waits to be started again) nothing counts
    assert_eq!(s.tick(Duration::from_secs(103), Some(&report(41, 1, Some(9), true)), None), None);
    assert_eq!(s.tick(Duration::from_secs(104), Some(&report(41, 1, Some(9), true)), Some(41)), Some(Verdict::Healthy { after: Duration::from_secs(4) }));
    assert!(!s.pending());
    assert_eq!(s.tick(Duration::from_secs(200), None, Some(41)), None, "decided once");
}

#[test]
fn a_pushed_program_without_a_first_frame_in_20_s_is_rolled_back_to_the_one_before() {
    let mut s = Swap::default();
    s.pushed(PathBuf::from("/run/iyakki/live/ui-old/iyakki-ui"), Duration::from_secs(10));
    assert_eq!(s.tick(Duration::from_secs(10) + HEALTH_LIMIT - Duration::from_millis(1), Some(&report(41, 1, Some(9), false)), Some(41)), None, "not before the limit");
    assert_eq!(s.tick(Duration::from_secs(10) + HEALTH_LIMIT, Some(&report(41, 1, Some(9), false)), Some(41)), Some(Verdict::RollBack(PathBuf::from("/run/iyakki/live/ui-old/iyakki-ui"))));
    assert!(!s.pending(), "rolled back once");
    assert_eq!(HEALTH_LIMIT, Duration::from_secs(20), "the same 20 s as the core's own live restart");
}

#[test]
fn a_display_step_that_never_returns_is_given_up_on_and_its_line_was_written_before_it_began() {
    let (l, say) = lines();
    let (gate, held) = std::sync::mpsc::channel::<()>();
    let l2 = l.clone();
    let got: Option<u32> = bounded("a call into a display driver that hangs", Duration::from_millis(50), &say, move || {
        // the early line is already there when the step runs
        assert!(l2.lock().unwrap().iter().any(|x| x == "display step: a call into a display driver that hangs begins"));
        let _ = held.recv();
        7
    });
    assert_eq!(got, None, "the supervisor went on");
    let said = l.lock().unwrap().clone();
    assert_eq!(said[0], "display step: a call into a display driver that hangs begins");
    assert!(said[1].contains("did not return in 50 ms"), "{said:?}");
    drop(gate);
    // and a step that returns gives its result, with only the early line
    let (l, say) = lines();
    assert_eq!(bounded("a quick step", Duration::from_secs(30), &say, || 7), Some(7));
    assert_eq!(*l.lock().unwrap(), vec!["display step: a quick step begins".to_string()]);
}

#[test]
fn the_card_handle_of_the_running_program_is_kept_once_and_follows_a_new_program_or_a_new_open() {
    let (l, say) = lines();
    let (calls, grab) = file_grab();
    let mut k = Keeper::new(grab);
    assert!(!k.follow(None, &say), "no report, nothing to keep");
    assert!(!k.follow(Some(&report(40, 1, None, true)), &say), "a program on the framebuffer device has no card handle");
    assert!(k.follow(Some(&report(40, 2, Some(9), false)), &say));
    assert_eq!(k.kept(), Some((40, 2, "/dev/dri/card1")));
    assert!(!k.follow(Some(&report(40, 2, Some(9), true)), &say), "the same open is not taken twice");
    assert_eq!(calls.lock().unwrap().len(), 1);
    // the program ended (a crash): no new report, the handle stays for the next start
    assert!(!k.follow(None, &say));
    assert!(k.kept().is_some(), "the picture stays on the screen while no program runs");
    // the next program reports its own handle (the same open file, inherited): that one is kept, the older duplicate is closed
    assert!(k.follow(Some(&report(41, 1, Some(9), false)), &say));
    assert_eq!(k.kept(), Some((41, 1, "/dev/dri/card1")));
    assert!(l.lock().unwrap().iter().any(|x| x.contains("closing the kept card handle") && x.ends_with("begins")), "the close is a display step with its early line: {:?}", l.lock().unwrap());
    // a program that went back to the framebuffer device: nothing is kept
    assert!(!k.follow(Some(&report(41, 2, None, true)), &say));
    assert_eq!(k.kept(), None);
}

#[test]
fn a_handle_that_cannot_be_taken_or_a_grab_that_hangs_never_stops_the_supervisor() {
    let (l, say) = lines();
    let mut k = Keeper::new(|_: u32, _: i32| -> Result<OwnedFd, String> { Err("not allowed (made up)".into()) });
    assert!(!k.follow(Some(&report(40, 1, Some(9), false)), &say));
    assert_eq!(k.kept(), None);
    assert!(l.lock().unwrap().iter().any(|x| x.contains("could not be kept")));
    let (gate, held) = std::sync::mpsc::channel::<()>();
    // a grab that waits until the test lets it go
    let held = Mutex::new(held);
    let mut k = Keeper::new(move |_: u32, _: i32| -> Result<OwnedFd, String> {
        let _ = held.lock().unwrap().recv();
        null_file()
    })
    .with_limit(Duration::from_millis(50));
    assert!(!k.follow(Some(&report(40, 1, Some(9), false)), &say), "the grab never returned: the supervisor goes on without a kept handle");
    assert_eq!(k.kept(), None);
    assert!(l.lock().unwrap().iter().any(|x| x.contains("did not return in 50 ms")));
    drop(gate);
}

#[test]
fn every_start_after_the_first_frame_of_a_boot_is_quiet_and_inherits_the_kept_handle() {
    let root = iyakki_testkit::TestRoot::new("uiswap-launch");
    let up = root.join("display-up");
    let (l, say) = lines();
    let s = Seamless::new(true, file_grab().1, &up);
    // boot: no marker
    let boot = s.launch(&say);
    assert!(boot.args.is_empty() && boot.inherit.is_none(), "the boot start is the old command, with the boot screen");
    // the program showed its first frame and the supervisor kept its card handle
    std::fs::write(&up, "1\n").unwrap();
    s.keeper.lock().unwrap().follow(Some(&report(40, 1, Some(9), true)), &say);
    // a crash restart and a live push take the same path
    for _ in 0..2 {
        let q = s.launch(&say);
        let fd = q.inherit.as_ref().expect("the kept handle is handed on").as_raw_fd();
        assert_eq!(q.args, vec!["--quiet-start".to_string(), "--drm-fd".into(), fd.to_string(), "--drm-card".into(), "/dev/dri/card1".into()]);
        assert!(s.keeper.lock().unwrap().kept().is_some(), "the supervisor still holds its own duplicate: never a moment without an owner of the screen");
    }
    // without a kept handle (a machine on the framebuffer device) the start is quiet all the same
    s.keeper.lock().unwrap().release("test", &say);
    let q = s.launch(&say);
    assert_eq!(q.args, vec!["--quiet-start".to_string()]);
    assert!(q.inherit.is_none());
    // switched off: the old way, always
    let off = Seamless::new(false, file_grab().1, &up);
    assert!(off.launch(&say).args.is_empty());
    assert!(l.lock().unwrap().iter().any(|x| x.contains("quiet start")));
}

/// The real grab against a real child process (not a graphics card): the duplicate is the child's own open file, and it outlives the child.
#[cfg(target_os = "linux")]
#[test]
fn the_real_grab_takes_a_duplicate_of_a_childs_descriptor_that_outlives_the_child() {
    use std::io::{BufRead, Read, Write};
    let root = iyakki_testkit::TestRoot::new("uiswap-grab");
    let file = root.join("picture");
    std::fs::write(&file, "the last picture").unwrap();
    // the child opens the file as its descriptor 7, says so, and waits for its input to end
    let mut child = std::process::Command::new("sh")
        .args(["-c", "exec 7<\"$1\"; echo ready; read _", "sh"])
        .arg(&file)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    std::io::BufReader::new(child.stdout.take().unwrap()).read_line(&mut line).unwrap();
    assert_eq!(line.trim(), "ready");
    let got = PidfdGrab.grab(child.id(), 7);
    // the child ends; the duplicate is still the open file
    child.stdin.take().unwrap().write_all(b"\n").unwrap();
    child.wait().unwrap();
    let fd = got.expect("process 1 (here: the test) may take a descriptor of its own child");
    let mut text = String::new();
    std::fs::File::from(fd).read_to_string(&mut text).unwrap();
    assert_eq!(text, "the last picture");
    assert!(PidfdGrab.grab(child.id(), 7).is_err(), "a program that is gone has nothing to take");
}
