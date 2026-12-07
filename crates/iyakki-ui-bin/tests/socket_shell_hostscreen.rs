//! The host side of the Machines switcher with the REAL program parts (F-FLEET-32): a master hub sees and drives the screen the program's own
//! shell draws, over the real chain.
//!
//! What is real: the core's UI socket and its broker, the program's web worker (it takes the mirror command over the socket and redeems the
//! core-minted token), the tap of the display loop (`iyakki_shell::screentap`), a real `Shell` over the core's services drawing its real sign-in
//! screen and then the person's launcher, the core's `HostScreen`/`HostInput`, two fleet hubs with real signatures and sealing on real loopback
//! sockets. What is not: a second machine, a LAN, a framebuffer or a KMS display (the display loop here draws into memory and calls the same two
//! tap functions `backend.rs` and `backend_kms.rs` call), a real keyboard. Linux only (peer credentials on the socket).
#![cfg(all(target_os = "linux", feature = "socket-shell"))]

mod common;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::Device;
use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiSocketConfig};
use iyakki_agent::fleet::{FixedSource, Heartbeat};
use iyakki_agent::fleet_display::{InputEvent, LinkState};
use iyakki_agent::fleet_hub::Hub;
use iyakki_remote::fleet_screen::attach_host;
use iyakki_shell::gfx::Gfx;
use iyakki_shell::shell::Shell;
use iyakki_shell::ui::Event;
use iyakki_ui_bin::socket_shell::environment;
use iyakki_websession::{Broker, MIRROR_ACCOUNT};

fn hb(n: u64) -> Heartbeat {
    Heartbeat { disk_free_mb: 1000 * n, disk_total_mb: 9000, cpu_load_pct: 10, cpus: 4, mem_used_pct: 20, mem_total_mb: 8000, tasks_running: 0, models: vec![], battery_pct: None }
}

fn eventually(what: &str, mut f: impl FnMut() -> bool) {
    iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || if f() { Ok(()) } else { Err(format!("never happened: {what}")) });
}

/// Wait (bounded) until `f` is `Ok`; the last `Err` is what the failure says.
fn eventually_ok(mut f: impl FnMut() -> Result<(), String>) {
    iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, &mut f);
}

/// Whether the master's picture is what the host's screen shows; else where they differ, in words.
fn same_picture(master: &Hub, on: &OnScreen, want: &str) -> Result<(), String> {
    if on.name != want {
        return Err(format!("the host's screen is {:?}, not {want:?}", on.name));
    }
    let Some(p) = master.display_picture() else { return Err(format!("the master holds no picture ({})", master.display_link_words())) };
    if (p.w, p.h) != (640, 400) || p.rgba.len() != on.rgba.len() {
        return Err(format!("the master's picture is {}x{} ({} bytes), the host's screen has {} bytes; {}", p.w, p.h, p.rgba.len(), on.rgba.len(), master.display_link_words()));
    }
    // exactly one of the pictures the host had on its screen in the last moments
    let n = number_of(&p.rgba);
    if on.recent.iter().any(|(m, screen)| *m == n && screen == want) {
        return Ok(());
    }
    match iyakki_websession::frame::changed_rect(&p.rgba, &on.rgba, 640, 400) {
        None => Ok(()),
        Some(r) => {
            let (n, map) = diff_map(&p.rgba, &on.rgba);
            Err(format!("the pictures differ in the rectangle {r:?} (x, y, w, h): {n} pixels, map {map}; the host drew {} pictures, {} of them moved; tiles received {}; {}", on.renders, on.moved, master.display_tiles_received(), master.display_link_words()))
        }
    }
}

/// Every file below `dir`.
fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            files(&p, out);
        } else {
            out.push(p);
        }
    }
}

/// What the program's display loop last put on "the machine's screen": the picture and the name of the screen shown.
#[derive(Default)]
struct OnScreen {
    rgba: Vec<u8>,
    name: String,
    /// How many pictures the loop drew, and how many of them differed from the one before (a screen that moves by itself).
    renders: u64,
    moved: u64,
    /// The numbers of the last pictures the loop put on the screen (the sign-in screen moves by itself: a ring turns around the logo, so the
    /// master, which is always a picture behind, is compared with what the host showed a moment ago, pixel for pixel).
    recent: std::collections::VecDeque<(u64, String)>,
}

/// A number for a whole picture (two pictures with one number are the same picture, for the purpose of a test).
fn number_of(rgba: &[u8]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    rgba.hash(&mut h);
    h.finish()
}

/// Where two pictures of 640 x 400 differ, as a map of 16 x 10 cells (`#`: the cell holds a differing pixel) and the number of such pixels.
fn diff_map(a: &[u8], b: &[u8]) -> (usize, String) {
    let mut cells = [[false; 16]; 10];
    let mut n = 0;
    for (i, (p, q)) in a.chunks_exact(4).zip(b.chunks_exact(4)).enumerate() {
        if p != q {
            n += 1;
            cells[(i / 640) / 40][(i % 640) / 40] = true;
        }
    }
    (n, cells.iter().map(|row| row.iter().map(|c| if *c { '#' } else { '.' }).collect::<String>()).collect::<Vec<_>>().join("/"))
}

#[test]
fn a_master_sees_the_hosts_real_sign_in_screen_signs_in_from_its_own_keyboard_and_the_password_is_in_no_log_file_or_frame() {
    let dev = Device::new("hostscreen");
    let frames = PathBuf::from("/tmp").join(format!("iyk-hostscr-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&frames);
    let lines: Arc<Mutex<Vec<String>>> = Arc::default();
    let broker = Arc::new(Broker::new(frames.clone()));
    let core = iyakki_agent::contract_local::core_for(&dev.svc);
    let roots = dev.roots().with_web_sessions(broker.clone());
    let facets = Facets { rpc: Some(roots.factory()), ..Facets::default() };
    let cfg = UiSocketConfig { enabled: true, scopes: vec!["settings:read".into()], account: "ui".into(), admin: false, rpc: true };
    let on = start_with(&core, &cfg, "iyakki-test", &dev.dir.join("hs.sock"), &facets).unwrap();

    // ---- the program: its display loop on a thread of its own (as `backend::run_fb` runs it, into memory), and its web worker
    let stop: &'static AtomicBool = Box::leak(Box::new(AtomicBool::new(false)));
    let screen: Arc<Mutex<OnScreen>> = Arc::default();
    let (path, scr) = (on.path().to_path_buf(), screen.clone());
    let display_loop = std::thread::Builder::new()
        .name("test-display-loop".into())
        .stack_size(32 * 1024 * 1024)
        .spawn(move || {
            let env = environment(&path, false, 3, &std::thread::yield_now).ok().expect("the program reaches the core");
            iyakki_ui_bin::websessions::spawn(path.clone(), stop).unwrap();
            let mut sh = Shell::new(env);
            let mut g = Gfx::new(640, 400);
            // the beat of `backend::run_fb_once`: the master's input, a tick every 33 ms, a new picture only when the shell says something changed
            // (or its redraw interval passed), and after each picture the tap
            let (mut last_tick, mut last_render, mut first) = (std::time::Instant::now(), std::time::Instant::now(), true);
            while !stop.load(Ordering::SeqCst) {
                let mut dirty = iyakki_shell::screentap::pump(&mut sh);
                if last_tick.elapsed() >= Duration::from_millis(33) {
                    last_tick = std::time::Instant::now();
                    sh.handle(&Event::Tick);
                    dirty |= sh.take_stale();
                }
                if dirty || first || last_render.elapsed() >= Duration::from_millis(sh.redraw_interval_ms()) {
                    first = false;
                    last_render = std::time::Instant::now();
                    sh.render(&mut g);
                    iyakki_shell::screentap::present(&sh, g.width(), g.height(), g.rgba());
                    let mut s = scr.lock().unwrap();
                    s.renders += 1;
                    if s.rgba != g.rgba() {
                        s.moved += 1;
                    }
                    s.rgba.clear();
                    s.rgba.extend_from_slice(g.rgba());
                    s.name = sh.screen_name();
                    if s.recent.len() >= 48 {
                        s.recent.pop_front();
                    }
                    let n = number_of(g.rgba());
                    let name = s.name.clone();
                    s.recent.push_back((n, name));
                }
                std::thread::sleep(Duration::from_millis(5)); // flaky-ok: the beat of the test's display loop (it ends on its stop flag), not a wait for an outcome
            }
        })
        .unwrap();
    eventually("the program asks the core for work and shows its sign-in screen", || broker.ui_running() && screen.lock().unwrap().name == "login");

    // ---- two computers of one pair group
    let root = dev.dir.join("fleet");
    let host = Arc::new(Hub::load(&root.join("host")).unwrap());
    let master = Arc::new(Hub::load(&root.join("master")).unwrap());
    let host_addr = host.start_node("127.0.0.1:0", Arc::new(FixedSource(hb(1)))).unwrap().to_string();
    master.start_node("127.0.0.1:0", Arc::new(FixedSource(hb(2)))).unwrap();
    let fid = host.create_fleet("lab", "alpha").unwrap();
    let (code, _) = host.offer_code(&fid).unwrap();
    let t = master.join_start(&host_addr, &code, "master").unwrap();
    master.poll_pending();
    host.approve_join(&host.status().requests[0].id).unwrap();
    master.poll_pending();
    master.join_accept(&t).unwrap();
    host.settle();
    for _ in 0..2 {
        host.heartbeat_tick(&FixedSource(hb(1)));
        master.heartbeat_tick(&FixedSource(hb(2)));
    }
    for h in [&host, &master] {
        let l = lines.clone();
        h.set_audit(Arc::new(move |w, d| l.lock().unwrap().push(format!("{w} {d}"))));
    }

    // ---- the core gives the hub this computer's own screen; the person at the host takes the role and approves the master once
    let own = attach_host(&host, broker.clone());
    host.display_host_set(true).unwrap();
    assert_eq!(master.display_show(&fid, "alpha").unwrap(), LinkState::Waiting, "the first view waits for the person at the host");
    assert!(!iyakki_shell::screentap::attached(), "nothing is mirrored for a master nobody approved");
    host.display_approve(&host.display_requests()[0].id).unwrap();
    assert_eq!(master.display_show(&fid, "alpha").unwrap(), LinkState::Live, "{}", master.display_link_words());
    assert!(iyakki_shell::screentap::attached(), "the program's tap runs: the worker took the mirror command and the core vouched for it");
    assert_eq!(broker.list(), vec![(MIRROR_ACCOUNT.to_string(), Broker::short(&own.session().unwrap()).to_string(), "open")], "one session of no person: nobody was signed in for it");

    // ---- the master holds exactly what the host program shows: its sign-in screen (nobody is signed in on the host)
    // (the master holds the host's own sign-in screen, pixel for pixel: one of the pictures the host showed in the last moments)
    eventually_ok(|| {
        master.display_poll();
        same_picture(&master, &screen.lock().unwrap(), "login")
    });
    let colours: std::collections::HashSet<[u8; 4]> = master.display_picture().unwrap().rgba.chunks_exact(4).step_by(31).map(|p| [p[0], p[1], p[2], p[3]]).collect();
    assert!(colours.len() > 4, "a real sign-in screen, not a flat colour: {} colours", colours.len());
    assert!(!master.display_secret_focus(), "the name has the focus");

    // ---- the master's person types the name and goes to the password: the master learns a protected field has the focus
    master.display_send(vec![InputEvent::Text("root".into()), InputEvent::Key { code: "Tab".into(), down: true }, InputEvent::Key { code: "Tab".into(), down: false }]).unwrap();
    eventually("the host reports that its password box has the focus", || {
        master.display_poll();
        master.display_secret_focus()
    });
    // the small preview of the switcher is black where the password box is
    let peek = master.display_peek(&fid, "alpha", 160, 100).unwrap();
    assert!(peek.rgba.chunks_exact(4).any(|p| p == [0, 0, 0, 255]), "the protected field is blank in the preview");

    // ---- the password, typed on the master's keyboard, signs the person in on their own host
    let secret = "rootpass12";
    master.display_send(vec![InputEvent::Text(secret.into()), InputEvent::Key { code: "Enter".into(), down: true }, InputEvent::Key { code: "Enter".into(), down: false }]).unwrap();
    eventually("the host signed the person in: its screen is the launcher now", || screen.lock().unwrap().name == "launcher");
    // (the master sees the host's desktop after the sign-in)
    eventually_ok(|| {
        master.display_poll();
        same_picture(&master, &screen.lock().unwrap(), "launcher")
    });

    // ---- the typed secret: in no audit line, no log line of the device, no file of either computer, no picture file, no frame the master holds
    master.display_back_wait();
    let said = lines.lock().unwrap().join("\n");
    assert!(!said.contains(secret), "an audit line of a hub or the broker holds the password:\n{said}");
    for want in ["display.view.request viewer=master", "display.view.approved viewer=master", "display.view.start viewer=master", "display.input.start viewer=master", "display.input.stop viewer=master events=6", "display.view.stop viewer=master"] {
        assert!(said.contains(want), "the audit log misses `{want}`:\n{said}");
    }
    // the broker writes into the device's own audit log (the core's roots gave it that log): the mirror is in it, the password is not
    let device_log = dev.audit_text();
    assert!(device_log.contains("display.screen.open") && device_log.contains("@display"), "the device's audit log has the mirror: {device_log}");
    assert!(!device_log.contains(secret), "the device's audit log holds the password");
    let mut all = vec![];
    files(&dev.dir, &mut all);
    files(&frames, &mut all);
    assert!(all.iter().any(|f| f.starts_with(root.join("master"))) && all.iter().any(|f| f.starts_with(root.join("host"))), "the hubs keep files: {all:?}");
    for f in &all {
        let bytes = std::fs::read(f).unwrap_or_default();
        assert!(!bytes.windows(secret.len()).any(|w| w == secret.as_bytes()), "{} holds the typed password", f.display());
    }
    assert!(!all.iter().any(|f| f.starts_with(root.join("master")) && std::fs::metadata(f).is_ok_and(|m| m.len() >= 640 * 400 * 4)), "the master keeps no picture of the host in a file");

    // ---- the role is given up: no further look reaches the screen
    host.display_host_set(false).unwrap();
    assert!(master.display_show(&fid, "alpha").unwrap_err().contains("does not share its screen"));
    stop.store(true, Ordering::SeqCst);
    display_loop.join().unwrap();
    host.stop_node();
    master.stop_node();
    let _ = std::fs::remove_dir_all(&frames);
}
