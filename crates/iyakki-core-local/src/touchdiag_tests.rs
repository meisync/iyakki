use super::*;
use std::collections::HashMap;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixDatagram;
use std::sync::Mutex;

/// A two-finger touch screen: application `0d:04`, report 1 (input), Contact Count Maximum feature (report 2), Device Mode feature (report 3).
fn touch_desc() -> Vec<u8> {
    let finger = [0x09, 0x22, 0xA1, 0x02, 0x09, 0x42, 0x15, 0x00, 0x25, 0x01, 0x75, 0x01, 0x95, 0x01, 0x81, 0x02, 0xC0];
    let mut d = vec![0x05, 0x0D, 0x09, 0x04, 0xA1, 0x01, 0x85, 0x01];
    d.extend(finger);
    d.extend(finger);
    d.extend([0x85, 0x02, 0x09, 0x55, 0x25, 0x05, 0x75, 0x08, 0x95, 0x01, 0xB1, 0x02]);
    d.extend([0x85, 0x03, 0x09, 0x52, 0x25, 0x0A, 0x75, 0x08, 0x95, 0x01, 0xB1, 0x02]);
    d.push(0xC0);
    d
}

/// The mouse-like interface of a touch monitor: application `01:02`, report 7 with a button and absolute X and Y.
fn mouse_desc() -> Vec<u8> {
    vec![
        0x05, 0x01, 0x09, 0x02, 0xA1, 0x01, 0x85, 0x07, 0x09, 0x01, 0xA1, 0x00, 0x05, 0x09, 0x19, 0x01, 0x29, 0x01, 0x15, 0x00, 0x25, 0x01, 0x95, 0x01, 0x75, 0x01, 0x81, 0x02, 0x05,
        0x01, 0x09, 0x30, 0x09, 0x31, 0x16, 0x00, 0x00, 0x26, 0xFF, 0x3F, 0x75, 0x10, 0x95, 0x02, 0x81, 0x02, 0xC0, 0xC0,
    ]
}

fn keyboard_desc() -> Vec<u8> {
    vec![0x05, 0x01, 0x09, 0x06, 0xA1, 0x01, 0x05, 0x07, 0x19, 0xE0, 0x29, 0xE7, 0x15, 0x00, 0x25, 0x01, 0x75, 0x01, 0x95, 0x08, 0x81, 0x02, 0xC0]
}

fn put(p: &Path, bytes: &[u8]) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, bytes).unwrap();
}

fn root(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("iyakki-touchdiag-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::canonicalize(&d).unwrap()
}

/// One HID device in a made-up sys tree: `hidrawN` pointing at `dev_dir`, its input node(s) below it.
fn hid(sys: &Path, n: u32, dev_dir: &Path, hid_id: &str, name: &str, desc: &[u8], driver: &str, events: &[(u32, bool)]) {
    put(&dev_dir.join("uevent"), format!("DRIVER={driver}\nHID_ID={hid_id}\nHID_NAME={name}\n").as_bytes());
    put(&dev_dir.join("report_descriptor"), desc);
    std::fs::create_dir_all(sys.join("bus/hid/drivers").join(driver)).unwrap();
    std::os::unix::fs::symlink(sys.join("bus/hid/drivers").join(driver), dev_dir.join("driver")).unwrap();
    for (i, (ev, mt)) in events.iter().enumerate() {
        let inp = dev_dir.join(format!("input/input{}", 20 + n * 4 + i as u32));
        put(&inp.join("name"), format!("{name}\n").as_bytes());
        put(&inp.join("capabilities/abs"), if *mt { b"20000000000000\n" } else { b"3\n" });
        std::fs::create_dir_all(inp.join(format!("event{ev}"))).unwrap();
    }
    std::fs::create_dir_all(sys.join("class/hidraw")).unwrap();
    // `class/hidraw/hidrawN/device` is the HID device: a directory holding that link
    let h = sys.join(format!("class/hidraw/hidraw{n}"));
    std::fs::create_dir_all(&h).unwrap();
    std::os::unix::fs::symlink(dev_dir, h.join("device")).unwrap();
}

/// The HP's panel: I2C, `hid-multitouch`, one multi-touch input node `event6`.
fn elan(sys: &Path) {
    let dev = sys.join("devices/pci0000:00/0000:00:15.0/i2c_designware.0/i2c-0/i2c-ELAN2513:00/0018:04F3:42B4.0001");
    put(&dev.parent().unwrap().join("power/runtime_status"), b"active\n");
    hid(sys, 0, &dev, "0018:000004F3:000042B4", "ELAN2513:00 04F3:42B4", &touch_desc(), "hid-multitouch", &[(6, true)]);
}

/// A USB touch monitor: the multi-touch interface (`hidraw1`, `event7`) and the mouse-like one (`hidraw2`, `event8`) of the same USB device,
/// and a keyboard (`hidraw3`) of another one.
fn usb_monitor(sys: &Path) {
    let usb = sys.join("devices/pci0000:00/0000:00:14.0/usb1/1-5");
    hid(sys, 1, &usb.join("1-5:1.0/0003:27C0:0859.0001"), "0003:000027C0:00000859", "wch.cn 27c0:0859", &touch_desc(), "hid-multitouch", &[(7, true)]);
    hid(sys, 2, &usb.join("1-5:1.2/0003:27C0:0859.0002"), "0003:000027C0:00000859", "wch.cn 27c0:0859 Mouse", &mouse_desc(), "hid-generic", &[(8, false)]);
    let kb = sys.join("devices/pci0000:00/0000:00:14.0/usb1/1-2");
    hid(sys, 3, &kb.join("1-2:1.0/0003:046D:C31C.0003"), "0003:0000046D:0000C31C", "Logitech Keyboard", &keyboard_desc(), "hid-generic", &[(9, false)]);
}

/// Made-up device nodes: the test keeps one end of each socket, the probe gets the other from the opener.
struct Nodes {
    ends: Arc<Mutex<HashMap<PathBuf, UnixDatagram>>>,
    deny: Arc<Mutex<Vec<PathBuf>>>,
    mine: HashMap<String, UnixDatagram>,
}

impl Nodes {
    fn new() -> Nodes {
        Nodes { ends: Default::default(), deny: Default::default(), mine: Default::default() }
    }
    /// A node `/dev/<rel>` that the probe can open; `send(rel, bytes)` writes one packet to it.
    fn add(&mut self, dev: &Path, rel: &str) {
        let (a, b) = UnixDatagram::pair().unwrap();
        a.set_nonblocking(true).unwrap();
        b.set_nonblocking(true).unwrap();
        self.ends.lock().unwrap().insert(dev.join(rel), a);
        self.mine.insert(rel.to_string(), b);
    }
    fn send(&self, rel: &str, bytes: &[u8]) {
        self.mine[rel].send(bytes).unwrap();
    }
    fn roots(&self, sys: &Path, dev: &Path) -> Roots {
        let (ends, deny) = (self.ends.clone(), self.deny.clone());
        Roots {
            sys: sys.to_path_buf(),
            dev: dev.to_path_buf(),
            proc: sys.join("_proc"),
            open: Arc::new(move |p: &Path| -> io::Result<OwnedFd> {
                if deny.lock().unwrap().iter().any(|d| d == p) {
                    return Err(io::Error::from(io::ErrorKind::PermissionDenied));
                }
                let e = ends.lock().unwrap();
                e.get(p).ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?.try_clone().map(OwnedFd::from)
            }),
        }
    }
}

fn ev(n: usize) -> Vec<u8> {
    vec![1u8; std::mem::size_of::<libc::input_event>() * n]
}

/// An `input_event` of type EV_SYN (0): the mark between frames, not a finger event.
fn syn() -> Vec<u8> {
    vec![0u8; std::mem::size_of::<libc::input_event>()]
}

const WIN: Duration = Duration::from_millis(120);

fn no_features() -> Arc<FeatureFn> {
    Arc::new(|_: &Path, _: u8, _: usize| Err(io::Error::other("not asked in this test")))
}

fn ok_features() -> Arc<FeatureFn> {
    Arc::new(|_: &Path, id: u8, _: usize| Ok(match id {
        3 => vec![3, 3],
        2 => vec![2, 5],
        _ => vec![id],
    }))
}

// ------------------------------------------------------------------ descriptor

#[test]
fn a_touch_descriptor_says_two_contacts_the_pages_and_where_the_two_feature_reports_are() {
    let d = parse_descriptor(&touch_desc());
    assert!(d.touch && !d.pointer);
    assert_eq!(d.fingers, 2);
    assert_eq!(d.applications, vec!["0d:04".to_string()]);
    assert_eq!(d.pages, vec!["0d".to_string()]);
    assert_eq!((d.device_mode_id, d.contact_max_id), (Some(3), Some(2)));
    assert_eq!(d.input_ids, vec![1]);
    assert_eq!(d.bytes, touch_desc().len());
}

#[test]
fn a_mouse_descriptor_is_pointer_like_and_names_its_pages() {
    let d = parse_descriptor(&mouse_desc());
    assert!(d.pointer && !d.touch);
    assert_eq!(d.fingers, 0);
    assert_eq!(d.applications, vec!["01:02".to_string()]);
    assert_eq!(d.pages, vec!["01".to_string(), "09".to_string()]);
    assert_eq!((d.device_mode_id, d.contact_max_id), (None, None));
}

#[test]
fn a_cut_or_damaged_descriptor_never_panics() {
    let full = touch_desc();
    for n in 0..full.len() {
        let _ = parse_descriptor(&full[..n]);
    }
    let _ = parse_descriptor(&[0xFE, 0xFF, 0x01]);
    let _ = parse_descriptor(&[0xC0, 0xC0, 0xC0]);
    assert_eq!(parse_descriptor(&[]), DescInfo::default());
}

#[test]
fn the_seconds_are_ten_by_default_at_least_one_and_at_most_thirty() {
    assert_eq!((clamp_secs(None), clamp_secs(Some(0)), clamp_secs(Some(7)), clamp_secs(Some(99))), (10, 1, 7, 30));
}

// ------------------------------------------------------------------ what is listed

#[test]
fn the_hp_panel_is_listed_with_its_bus_driver_descriptor_and_input_node() {
    let (sys, dev) = (root("list-hp"), root("list-hp-dev"));
    elan(&sys);
    let mut n = Nodes::new();
    n.add(&dev, "hidraw0");
    n.add(&dev, "input/event6");
    let r = probe(&n.roots(&sys, &dev), no_features().as_ref(), WIN);
    assert_eq!(r.hid.len(), 1);
    let h = &r.hid[0];
    assert_eq!((h.node.as_str(), h.bus.as_str(), h.role.as_str()), ("hidraw0", "I2C", "multi-touch"));
    assert_eq!(h.driver.as_deref(), Some("hid-multitouch"));
    assert_eq!(h.hid_id, "0018:04F3:42B4");
    assert_eq!(h.name, "ELAN2513:00 04F3:42B4");
    assert_eq!(h.desc.fingers, 2);
    assert_eq!(h.power.as_deref(), Some("active"));
    assert_eq!((h.evdev.len(), h.evdev[0].node.as_str(), h.evdev[0].multitouch), (1, "event6", true));
    assert!(r.lines.iter().any(|l| l.contains("hidraw0") && l.contains("I2C") && l.contains("2 contacts")), "{:?}", r.lines);
}

#[test]
fn a_usb_monitor_lists_its_mouse_like_sibling_and_never_a_keyboard() {
    let (sys, dev) = (root("list-usb"), root("list-usb-dev"));
    usb_monitor(&sys);
    let mut n = Nodes::new();
    for d in ["hidraw1", "hidraw2", "hidraw3", "input/event7", "input/event8", "input/event9"] {
        n.add(&dev, d);
    }
    let r = probe(&n.roots(&sys, &dev), no_features().as_ref(), WIN);
    let nodes: Vec<(&str, &str)> = r.hid.iter().map(|h| (h.node.as_str(), h.role.as_str())).collect();
    assert_eq!(nodes, vec![("hidraw1", "multi-touch"), ("hidraw2", "mouse-like")]);
    assert!(r.hid.iter().all(|h| h.bus == "USB"));
    assert!(r.lines.iter().all(|l| !l.contains("hidraw3") && !l.contains("Keyboard")), "a keyboard is never opened or named: {:?}", r.lines);
}

#[test]
fn a_machine_without_a_touch_device_says_so() {
    let (sys, dev) = (root("none"), root("none-dev"));
    std::fs::create_dir_all(sys.join("class/hidraw")).unwrap();
    let r = probe(&Nodes::new().roots(&sys, &dev), no_features().as_ref(), WIN);
    assert!(r.hid.is_empty());
    assert!(r.verdict.contains("No touch device"), "{}", r.verdict);
}

// ------------------------------------------------------------------ counting

#[test]
fn reports_and_events_are_counted_and_only_the_first_five_reports_are_shown_as_hex() {
    let (sys, dev) = (root("count"), root("count-dev"));
    elan(&sys);
    let mut n = Nodes::new();
    n.add(&dev, "hidraw0");
    n.add(&dev, "input/event6");
    for i in 0..8u8 {
        n.send("hidraw0", &[1, i, 0xAB, 0xCD, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xEE, 0xEE, 0xEE, 0xEE]);
    }
    n.send("input/event6", &ev(3));
    n.send("input/event6", &syn());
    n.send("input/event6", &ev(2));
    let r = probe(&n.roots(&sys, &dev), no_features().as_ref(), WIN);
    let h = &r.hid[0];
    assert_eq!(h.reports, 8);
    assert_eq!(h.evdev[0].events, 5, "the sync mark is not an event of a finger");
    assert!(h.opened && h.evdev[0].opened);
    assert_eq!(h.first.len(), SHOWN_REPORTS);
    assert_eq!(h.first[0], "01 00 ab cd 00 00 00 00 00 00 00 00 00 00 00 00", "{:?}", h.first);
    assert_eq!(h.first[4].split(' ').count(), SHOWN_BYTES, "the first 16 bytes only: nothing after them");
    assert!(!h.first.iter().any(|l| l.contains("ee")), "{:?}", h.first);
    assert!(r.verdict.contains("Reports arrive and the kernel turns them into events"), "{}", r.verdict);
}

#[test]
fn a_silent_panel_ends_the_window_by_itself_and_the_reader_never_blocks() {
    let (sys, dev) = (root("silent"), root("silent-dev"));
    elan(&sys);
    let mut n = Nodes::new();
    n.add(&dev, "hidraw0");
    n.add(&dev, "input/event6");
    let r = probe(&n.roots(&sys, &dev), no_features().as_ref(), WIN);
    assert_eq!((r.hid[0].reports, r.hid[0].evdev[0].events), (0, 0));
    assert!(r.hid[0].first.is_empty());
}

#[test]
fn a_node_that_cannot_be_opened_is_named_and_the_verdict_says_it_could_not_look() {
    let (sys, dev) = (root("deny"), root("deny-dev"));
    elan(&sys);
    let mut n = Nodes::new();
    n.add(&dev, "hidraw0");
    n.add(&dev, "input/event6");
    n.deny.lock().unwrap().push(dev.join("hidraw0"));
    let r = probe(&n.roots(&sys, &dev), no_features().as_ref(), WIN);
    assert!(!r.hid[0].opened && r.hid[0].evdev[0].opened);
    assert!(r.lines.iter().any(|l| l.contains("hidraw0") && l.contains("could not be opened")), "{:?}", r.lines);
}

// ------------------------------------------------------------------ feature reports

#[test]
fn the_two_feature_reports_are_asked_by_the_ids_the_descriptor_names_and_nothing_else() {
    let (sys, dev) = (root("feat"), root("feat-dev"));
    elan(&sys);
    let mut n = Nodes::new();
    n.add(&dev, "hidraw0");
    n.add(&dev, "input/event6");
    let asked: Arc<Mutex<Vec<(String, u8)>>> = Default::default();
    let a2 = asked.clone();
    let f: Arc<FeatureFn> = Arc::new(move |node: &Path, id: u8, _len: usize| {
        a2.lock().unwrap().push((node.file_name().unwrap().to_string_lossy().into_owned(), id));
        match id {
            3 => Ok(vec![3, 3]),
            _ => Err(io::Error::from_raw_os_error(libc::EIO)),
        }
    });
    let r = probe(&n.roots(&sys, &dev), f.as_ref(), WIN);
    let mut got = asked.lock().unwrap().clone();
    got.sort();
    assert_eq!(got, vec![("hidraw0".to_string(), 2), ("hidraw0".to_string(), 3)]);
    let h = &r.hid[0];
    let by = |name: &str| h.features.iter().find(|f| f.name == name).unwrap().clone();
    assert_eq!(by("Device Mode").value, Some(vec![3]));
    assert!(by("Contact Count Maximum").value.is_none() && by("Contact Count Maximum").error.is_some());
    assert!(r.lines.iter().any(|l| l.contains("Device Mode") && l.contains("03")), "{:?}", r.lines);
}

// ------------------------------------------------------------------ the verdict

fn evn(events: u64, mt: bool) -> EvNode {
    EvNode { node: "event6".into(), name: "ELAN".into(), multitouch: mt, inhibited: None, events, opened: true, error: None }
}

fn node(role: &str, reports: u64, ev_events: u64, features: Vec<Feature>) -> HidNode {
    HidNode {
        node: "hidraw0".into(),
        hid_id: "0018:04F3:42B4".into(),
        name: "ELAN".into(),
        bus: "I2C".into(),
        driver: Some("hid-multitouch".into()),
        role: role.into(),
        desc: parse_descriptor(&touch_desc()),
        power: None,
        opened: true,
        error: None,
        reports,
        first: vec![],
        features,
        evdev: vec![evn(ev_events, role == "multi-touch")],
        irq: None,
        extra: Extra::default(),
    }
}

fn feat_ok() -> Vec<Feature> {
    vec![Feature { name: "Device Mode".into(), id: 3, value: Some(vec![3]), error: None }]
}

fn feat_dead() -> Vec<Feature> {
    vec![Feature { name: "Device Mode".into(), id: 3, value: None, error: Some("Input/output error (os error 5)".into()) }]
}

fn rep(hid: Vec<HidNode>) -> Report {
    Report { seconds: 10, hid, ..Default::default() }
}

#[test]
fn reports_at_hidraw_and_an_empty_evdev_is_the_driver_dropping_them() {
    let v = verdict(&rep(vec![node("multi-touch", 40, 0, feat_ok())]));
    assert!(v.contains("Reports arrive at hidraw but evdev stays empty"), "{v}");
}

#[test]
fn a_panel_that_sends_nothing_and_answers_requests_is_not_a_dead_bus() {
    let v = verdict(&rep(vec![node("multi-touch", 0, 0, feat_ok())]));
    assert!(v.contains("No report reached hidraw and no event reached evdev"), "{v}");
    assert!(v.contains("answers"), "the feature reads worked: the bus and the power are fine: {v}");
}

#[test]
fn a_panel_that_sends_nothing_and_answers_no_request_is_in_a_bad_state() {
    let v = verdict(&rep(vec![node("multi-touch", 0, 0, feat_dead())]));
    assert!(v.contains("does not answer"), "{v}");
    assert!(v.contains("power"), "the next step is a power cycle: {v}");
}

#[test]
fn reports_only_on_the_mouse_like_interface_is_mouse_mode() {
    let v = verdict(&rep(vec![node("multi-touch", 0, 0, feat_ok()), node("mouse-like", 300, 120, vec![])]));
    assert!(v.contains("mouse mode"), "{v}");
}

#[test]
fn events_without_a_hidraw_report_still_mean_touch_works() {
    let v = verdict(&rep(vec![node("multi-touch", 0, 12, vec![])]));
    assert!(v.contains("events arrive") && !v.contains("No report reached"), "{v}");
}

#[test]
fn a_probe_that_did_not_finish_says_so_and_a_missing_node_is_not_called_silence() {
    let mut r = rep(vec![node("multi-touch", 0, 0, vec![])]);
    r.timed_out = true;
    assert!(verdict(&r).contains("did not finish"));
    let mut bad = node("multi-touch", 0, 0, vec![]);
    bad.opened = false;
    bad.evdev[0].opened = false;
    let v = verdict(&rep(vec![bad]));
    assert!(v.contains("could not be opened") && !v.contains("No report reached"), "{v}");
}

#[test]
fn an_inhibited_input_node_is_named_when_reports_arrive_and_evdev_is_empty() {
    let mut n = node("multi-touch", 9, 0, vec![]);
    n.evdev[0].inhibited = Some(true);
    let v = verdict(&rep(vec![n]));
    assert!(v.contains("inhibited"), "{v}");
}

// ------------------------------------------------------------------ read only and bounded

#[test]
fn the_real_opener_opens_for_reading_only_and_without_blocking() {
    let d = root("ro");
    std::fs::write(d.join("node"), b"x").unwrap();
    let fd = open_read_nonblock(&d.join("node")).unwrap();
    use std::os::fd::AsRawFd;
    // SAFETY: a write of one byte to a descriptor this test owns.
    let w = unsafe { libc::write(fd.as_raw_fd(), b"y".as_ptr().cast(), 1) };
    assert_eq!(w, -1, "a descriptor opened for reading cannot write");
    assert_eq!(io::Error::last_os_error().raw_os_error(), Some(libc::EBADF));
    let flags = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_GETFL) };
    assert!(flags & libc::O_NONBLOCK != 0 && flags & libc::O_ACCMODE == libc::O_RDONLY);
    assert!(open_read_nonblock(&d.join("missing")).is_err());
}

#[test]
fn a_feature_read_that_hangs_cannot_block_the_caller_past_the_hard_timeout() {
    let (sys, dev) = (root("hang"), root("hang-dev"));
    elan(&sys);
    let mut n = Nodes::new();
    n.add(&dev, "hidraw0");
    n.add(&dev, "input/event6");
    let (hold, wait) = std::sync::mpsc::channel::<()>();
    let wait = Mutex::new(wait);
    let f: Arc<FeatureFn> = Arc::new(move |_: &Path, _: u8, _: usize| {
        let _ = wait.lock().unwrap().recv();
        Err(io::Error::other("released"))
    });
    // the call returning at all is the proof: the feature read is stuck until `hold` is dropped below
    let r = probe_bounded(n.roots(&sys, &dev), f, 1, Duration::from_millis(400));
    assert!(r.timed_out);
    assert!(r.verdict.contains("did not finish"), "{}", r.verdict);
    drop(hold);
}

#[test]
fn a_probe_that_finishes_in_time_returns_its_own_report() {
    let (sys, dev) = (root("bounded"), root("bounded-dev"));
    elan(&sys);
    let mut n = Nodes::new();
    n.add(&dev, "hidraw0");
    n.add(&dev, "input/event6");
    n.send("hidraw0", &[1, 2, 3]);
    let r = probe_bounded(n.roots(&sys, &dev), ok_features(), 1, Duration::from_secs(20));
    assert!(!r.timed_out);
    assert_eq!(r.hid[0].reports, 1);
    assert_eq!(r.seconds, 1);
}

// ------------------------------------------------------------------ the interrupt line

const IRQ_BEFORE: &str = "           CPU0       CPU1\n  27:        120          3  IR-IO-APIC   27-fasteoi   i2c-ELAN2513:00\n  28:        900        800  IR-IO-APIC   28-edge      other\n";

fn irq_rig(tag: &str, after: &'static str) -> (Roots, Nodes) {
    let (sys, dev) = (root(tag), root(&format!("{tag}-dev")));
    elan(&sys);
    let mut n = Nodes::new();
    n.add(&dev, "hidraw0");
    n.add(&dev, "input/event6");
    let proc = sys.join("_proc/interrupts");
    put(&proc, IRQ_BEFORE.as_bytes());
    let mut roots = n.roots(&sys, &dev);
    let inner = roots.open.clone();
    // the file changes when the nodes are opened: after the "before" count was taken, before the "after" one
    roots.open = Arc::new(move |p: &Path| {
        std::fs::write(&proc, after).unwrap();
        inner(p)
    });
    (roots, n)
}

#[test]
fn the_interrupt_count_of_the_panels_i2c_client_is_read_before_and_after_the_window() {
    let (roots, _n) = irq_rig("irq-fires", "           CPU0       CPU1\n  27:        124          3  IR-IO-APIC   27-fasteoi   i2c-ELAN2513:00\n");
    let r = probe(&roots, no_features().as_ref(), WIN);
    assert_eq!(r.hid[0].irq, Some(Irq { name: "ELAN2513:00".into(), before: 123, after: 127 }));
    assert!(r.lines.iter().any(|l| l.contains("interrupt ELAN2513:00") && l.contains("123 before") && l.contains("4 in the window")), "{:?}", r.lines);
    assert!(r.verdict.contains("fired 4 time"), "reports 0, events 0, but the line fired: the driver cannot read: {}", r.verdict);
}

#[test]
fn a_panel_whose_interrupt_line_never_fires_is_not_signalling() {
    let (roots, _n) = irq_rig("irq-quiet", IRQ_BEFORE);
    let r = probe(&roots, no_features().as_ref(), WIN);
    assert_eq!(r.hid[0].irq.as_ref().map(|i| i.after - i.before), Some(0));
    assert!(r.verdict.contains("did not fire at all"), "{}", r.verdict);
}

#[test]
fn a_panel_without_a_line_in_proc_interrupts_has_no_irq_row() {
    let (roots, _n) = irq_rig("irq-none", "           CPU0\n  28:  1  other\n");
    let r = probe(&roots, no_features().as_ref(), WIN);
    assert!(r.hid[0].irq.is_none() || r.hid[0].irq.as_ref().is_some_and(|i| i.after == i.before));
}

// ------------------------------------------------------------------ the line's level, one input report asked, the ACPI block (HP 2026-12-06: the panel answers but never signals)

const IRQ_GPIO: &str = "            CPU0       CPU1\n 156:      13009          0  intel-gpio  352  SYNA32F8:00\n 157:          4          0  intel-gpio  139  ELAN2513:00\n";

fn gpio_dbg(level: &str) -> String {
    format!("gpiochip0: GPIOs 512-974, parent: platform/INTC1083:00, INTC1083:00:\n gpio-651 (                    |interrupt           ) in  {level} IRQ ACTIVE LOW\n gpio-864 (                    |interrupt           ) in  hi IRQ ACTIVE LOW\n")
}

#[test]
fn the_level_of_a_line_is_read_from_the_kernels_gpio_list_by_its_offset_in_the_chip() {
    assert_eq!(gpio_level(&gpio_dbg("hi"), 139), Some((true, true)), "512 + 139 = 651: high, active low");
    assert_eq!(gpio_level(&gpio_dbg("lo"), 139), Some((false, true)));
    assert_eq!(gpio_level(&gpio_dbg("hi"), 352), Some((true, true)));
    assert_eq!(gpio_level(&gpio_dbg("hi"), 140), None, "a line nobody asked for is not listed");
    assert_eq!(gpio_level("gpiochip1: GPIOs 100-131, parent: x:\n gpio-103 (a|b) out lo \n", 3), Some((false, false)));
    assert_eq!(gpio_level("", 139), None);
}

/// The HP's panel with its interrupt on a GPIO, the kernel's GPIO list, and the firmware's tables.
fn line_rig(tag: &str, level: Option<&str>, tables: bool) -> (Roots, Nodes) {
    let (sys, dev) = (root(tag), root(&format!("{tag}-dev")));
    elan(&sys);
    let mut n = Nodes::new();
    n.add(&dev, "hidraw0");
    n.add(&dev, "input/event6");
    put(&sys.join("_proc/interrupts"), IRQ_GPIO.as_bytes());
    put(&sys.join("kernel/irq/157/type"), b"level\n");
    if let Some(l) = level {
        put(&sys.join("kernel/debug/gpio"), gpio_dbg(l).as_bytes());
    }
    let client = sys.join("devices/pci0000:00/0000:00:15.0/i2c_designware.0/i2c-0/i2c-ELAN2513:00");
    put(&client.join("firmware_node/path"), b"\\_SB_.PC00.I2C3.TPL1\n");
    if tables {
        // Scope (I2C3) { Device (TPL1) { Name (_HID, 1) Method (_CRS) } }
        let dsdt: Vec<u8> = [&[0u8; 36][..], &[0x10, 0x1B], b"I2C3", &[0x5B, 0x82, 0x14], b"TPL1", &[0x08], b"_HID", &[0x01, 0x14, 0x08], b"_CRS", &[0x00, 0xA4, 0x00]].concat();
        put(&sys.join("firmware/acpi/tables/DSDT"), &dsdt);
    }
    (n.roots(&sys, &dev), n)
}

fn input_report() -> Arc<FeatureFn> {
    Arc::new(|_: &Path, id: u8, _: usize| Ok(vec![id, 0x00, 0x05]))
}

#[test]
fn a_line_that_stays_idle_while_the_count_does_not_move_points_at_the_panel() {
    let (roots, _n) = line_rig("line-idle", Some("hi"), true);
    let r = probe_with(&roots, no_features().as_ref(), Some(input_report().as_ref()), WIN);
    let x = &r.hid[0].extra;
    let l = x.line.as_ref().expect("the line is described");
    assert_eq!((l.irq, l.chip.as_str(), l.hwirq.as_str(), l.trigger.as_deref(), l.active_low), (157, "intel-gpio", "139", Some("level"), Some(true)));
    assert!(l.high >= 2 && l.low == 0, "sampled at the start and at the end at least: {l:?}");
    assert!(r.lines.iter().any(|s| s.contains("line: irq 157 (intel-gpio 139, level, active low)") && s.contains("high (idle)") && s.contains("low (asking) 0")), "{:?}", r.lines);
    // one input report asked in the middle of the window, shown as hex without its id
    assert_eq!(x.polled.len(), 1);
    assert_eq!(x.polled[0].value, Some(vec![0x00, 0x05]));
    assert!(r.lines.iter().any(|s| s.contains("input report 1 asked once (GET_REPORT): 00 05")), "{:?}", r.lines);
    // the firmware's block
    assert!(r.lines.iter().any(|s| s.starts_with("  ACPI \\_SB_.PC00.I2C3.TPL1: Device block in DSDT")), "{:?}", r.lines);
    assert!(r.lines.iter().any(|s| s.trim() == "methods: _CRS"), "{:?}", r.lines);
    assert!(r.verdict.contains("did not fire at all") && r.verdict.contains("never left its idle level"), "{}", r.verdict);
    assert!(r.verdict.contains("not in the interrupt setup"), "{}", r.verdict);
}

#[test]
fn a_line_that_asks_while_the_count_does_not_move_points_at_the_interrupt_setup() {
    let (roots, _n) = line_rig("line-asks", Some("lo"), false);
    let r = probe_with(&roots, no_features().as_ref(), None, WIN);
    let l = r.hid[0].extra.line.as_ref().unwrap();
    assert!(l.low >= 2 && l.high == 0, "{l:?}");
    assert!(r.verdict.contains("WAS at its asking level") && r.verdict.contains("interrupt setup of the pin"), "{}", r.verdict);
    assert!(r.hid[0].extra.polled.is_empty(), "no input report is asked when the caller gives no way to ask");
    assert!(r.lines.iter().any(|s| s.contains("ACPI tables could not be read")), "{:?}", r.lines);
}

#[test]
fn without_the_kernels_gpio_list_the_line_is_still_named_and_the_verdict_stays_as_it_was() {
    let (roots, _n) = line_rig("line-nodebug", None, false);
    let r = probe_with(&roots, no_features().as_ref(), None, WIN);
    let l = r.hid[0].extra.line.as_ref().unwrap();
    assert_eq!((l.irq, l.high, l.low), (157, 0, 0));
    assert!(l.note.as_deref().unwrap().contains("kernel/debug/gpio"), "{l:?}");
    assert!(r.lines.iter().any(|s| s.contains("line: irq 157") && s.contains("level could not be read")), "{:?}", r.lines);
    assert!(r.verdict.contains("did not fire at all") && !r.verdict.contains("idle level"), "{}", r.verdict);
    // the old entry point asks no input report and still fills the rest
    let r = probe(&roots, no_features().as_ref(), WIN);
    assert!(r.hid[0].extra.line.is_some() && r.hid[0].extra.polled.is_empty());
}

#[test]
fn an_interrupt_that_is_not_a_gpio_line_has_no_level_to_read_and_says_so() {
    let (roots, _n) = irq_rig("line-apic", IRQ_BEFORE);
    let r = probe(&roots, no_features().as_ref(), WIN);
    let l = r.hid[0].extra.line.as_ref().unwrap();
    assert_eq!((l.irq, l.chip.as_str(), l.hwirq.as_str()), (27, "IR-IO-APIC", "27-fasteoi"));
    assert!(l.note.as_deref().unwrap().contains("not a GPIO line"), "{l:?}");
}
