//! Switching between mini PCs with the REAL host side (F-FLEET-20, F-FLEET-21): two hubs in one process on real loopback sockets, paired through
//! the real code exchange, the host's screen and input being a session of the program `iyakki-ui` as the core's broker serves it (the program's part
//! is played by this test: it redeems the session, draws into the picture file and takes the input commands). What is real: the TCP exchange, the
//! signatures and sealing, the role and the approval, the picture file, the broker and its rules. What is not: a second machine, a LAN, the real
//! program and its sign-in screen, a real keyboard.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use iyakki_agent::fleet::{fingerprint, FixedSource, Heartbeat};
use iyakki_agent::fleet_display::{InputEvent, LinkState};
use iyakki_agent::fleet_hub::Hub;
use iyakki_remote::fleet_screen::attach;
use iyakki_websession::frame::FrameWriter;
use iyakki_websession::{Broker, Op, RawInput};

struct Dir(PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn hb(n: u64) -> Heartbeat {
    Heartbeat { disk_free_mb: 1000 * n, disk_total_mb: 9000, cpu_load_pct: 10, cpus: 4, mem_used_pct: 20, mem_total_mb: 8000, tasks_running: 0, models: vec![], battery_pct: None }
}

fn picture(w: u32, h: u32, v: u8) -> Vec<u8> {
    (0..w * h * 4).map(|i| ((i / 4) as u8).wrapping_mul(3).wrapping_add(v).wrapping_add((i % 4) as u8)).collect()
}

#[test]
fn a_master_sees_and_types_into_the_host_session_through_real_sockets_and_the_secret_stays_out_of_every_log() {
    let root = Dir(PathBuf::from("/tmp").join(format!("iyk-fscr-real-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&root.0);
    std::fs::create_dir_all(root.0.join("frames")).unwrap();
    // the two computers
    let host = Arc::new(Hub::load(&root.0.join("host")).unwrap());
    let master = Arc::new(Hub::load(&root.0.join("master")).unwrap());
    let host_addr = host.start_node("127.0.0.1:0", Arc::new(FixedSource(hb(1)))).unwrap().to_string();
    master.start_node("127.0.0.1:0", Arc::new(FixedSource(hb(2)))).unwrap();
    let fid = host.create_fleet("lab", "alpha").unwrap();
    let (code, _) = host.offer_code(&fid).unwrap();
    let t = master.join_start(&host_addr, &code, "master").unwrap();
    master.poll_pending();
    let req = host.status().requests;
    assert_eq!(req[0].fingerprint, fingerprint(&master.my_id()));
    host.approve_join(&req[0].id).unwrap();
    master.poll_pending();
    master.join_accept(&t).unwrap();
    host.settle();
    for _ in 0..2 {
        host.heartbeat_tick(&FixedSource(hb(1)));
        master.heartbeat_tick(&FixedSource(hb(2)));
    }
    let clock = Arc::new(AtomicU64::new(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs()));
    for h in [&host, &master] {
        let c = clock.clone();
        h.set_clock(Arc::new(move || c.load(Ordering::SeqCst)));
    }
    let lines: Arc<Mutex<Vec<String>>> = Arc::default();
    for h in [&host, &master] {
        let l = lines.clone();
        h.set_audit(Arc::new(move |w, d| l.lock().unwrap().push(format!("{w} {d}"))));
    }
    // the host's session of the program
    let broker = Arc::new(Broker::new(root.0.join("frames")));
    let bl = lines.clone();
    broker.set_audit(Arc::new(move |who, ev, what| bl.lock().unwrap().push(format!("{who} {ev} {what}"))));
    broker.poll();
    let session = broker.open("admin", None, 160, 96).ok().expect("the program is there");
    let cmds = broker.poll();
    let Op::Open { token, .. } = &cmds[0].op else { panic!("open first") };
    broker.redeem(&session, "admin", token).unwrap();
    let mut fw = FrameWriter::create(&root.0.join("frames"), &session).unwrap();
    let mut shown = picture(160, 96, 0);
    fw.write(160, 96, &shown).unwrap();
    attach(&host, broker.clone(), &session, "admin").unwrap();

    // the role, the approval, the view
    host.display_host_set(true).unwrap();
    assert_eq!(master.display_show(&fid, "alpha").unwrap(), LinkState::Waiting);
    let id = host.display_requests()[0].id.clone();
    host.display_approve(&id).unwrap();
    assert_eq!(master.display_show(&fid, "alpha").unwrap(), LinkState::Live);
    let settle = |m: &Hub| (0..8).map(|_| m.display_poll()).last().unwrap();
    assert_eq!(settle(&master), LinkState::Live);
    assert_eq!(master.display_picture().unwrap().rgba, shown, "the master holds the picture the program drew into the file");

    // the program draws something: only that part travels
    let before = master.display_tiles_received();
    for y in 20..28usize {
        for x in 30..50usize {
            shown[(y * 160 + x) * 4] = 255;
        }
    }
    fw.write(160, 96, &shown).unwrap();
    assert_eq!(settle(&master), LinkState::Live);
    assert_eq!(master.display_picture().unwrap().rgba, shown);
    assert!(master.display_tiles_received() - before <= 2, "a small change is a tile or two, not the whole screen");

    // typing: the password goes to the session as keys of the account's own session, and to no log
    broker.poll();
    let canary = "hunter2-canary";
    master.display_send(vec![InputEvent::Key { code: "KeyA".into(), down: true }, InputEvent::Key { code: "KeyA".into(), down: false }, InputEvent::Text(canary.into()), InputEvent::Pointer { x: 10, y: 12, buttons: 1 }, InputEvent::Pointer { x: 10, y: 12, buttons: 0 }]).unwrap();
    let ops: Vec<Op> = broker.poll().into_iter().map(|c| c.op).collect();
    let typed: String = ops.iter().filter_map(|o| if let Op::Input(RawInput::Key { key, .. }) = o { Some(key.as_str()) } else { None }).collect();
    assert_eq!(typed, format!("a{canary}"), "every key reached the session");
    assert!(ops.contains(&Op::Input(RawInput::MouseDown(10, 12))) && ops.contains(&Op::Input(RawInput::MouseUp(10, 12))));
    let all = lines.lock().unwrap().join("\n");
    assert!(!all.contains(canary) && !all.contains("hunter"), "the typed secret is in no audit line of either computer or of the broker:\n{all}");
    assert!(!ops.iter().any(|o| format!("{o:?}").contains("hunter")), "nor in the debug text of what the program is sent");

    // the program ends: the master is told in words and does not keep a frozen picture alive
    drop(fw);
    let s = settle(&master);
    assert!(matches!(s, LinkState::Lost(_)), "{s:?}");
    assert!(master.display_link_words().contains("no picture"), "{}", master.display_link_words());
    // a session of another account cannot be attached
    assert!(attach(&host, broker.clone(), &session, "someone-else").is_err());
}

// ------------------------------------------------------------------------------------------------ F-FLEET-32: the host's OWN screen

use iyakki_remote::fleet_screen::{attach_host, LIVE_FPS, PREVIEW_FPS};
use iyakki_websession::frame::Note;
use iyakki_websession::MIRROR_ACCOUNT;
use std::sync::atomic::AtomicBool;

/// What the program draws on its own screen in this test: the picture, its protected fields, and whether it changed since it was last written.
type Shown = Arc<Mutex<(Vec<u8>, Note, bool)>>;

/// The program `iyakki-ui` as far as the mirror goes, played by a thread: it asks the broker for work, takes the mirror session with the
/// core-minted token, writes its "screen" into the picture file when the core says somebody looks (or the screen changed), and records the
/// commands it was sent. The real tap is `iyakki-shell::screentap` (its own tests, and `iyakki-ui-bin/tests/socket_shell_hostscreen.rs`).
struct Program {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    seen: Arc<Mutex<Vec<Op>>>,
}

impl Program {
    fn start(broker: Arc<Broker>, dir: PathBuf, size: (u32, u32), shown: Shown) -> Program {
        let stop = Arc::new(AtomicBool::new(false));
        let seen: Arc<Mutex<Vec<Op>>> = Arc::default();
        let (s2, seen2) = (stop.clone(), seen.clone());
        let thread = std::thread::spawn(move || {
            let mut writer: Option<(String, FrameWriter)> = None;
            let mut asked = false;
            while !s2.load(Ordering::SeqCst) {
                for c in broker.poll() {
                    match &c.op {
                        Op::Mirror { token } => {
                            broker.redeem(&c.session, MIRROR_ACCOUNT, token).unwrap();
                            writer = Some((c.session.clone(), FrameWriter::create(&dir, &c.session).unwrap()));
                        }
                        // somebody looks: a fresh picture
                        Op::MirrorRate(n) if *n > 0 => asked = true,
                        Op::Close if writer.as_ref().is_some_and(|(s, _)| *s == c.session) => writer = None,
                        _ => {}
                    }
                    seen2.lock().unwrap().push(c.op);
                }
                if let Some((_, w)) = writer.as_mut() {
                    let mut g = shown.lock().unwrap();
                    if g.2 || asked {
                        w.write_noted(size.0, size.1, &g.0, &g.1).unwrap();
                        g.2 = false;
                        asked = false;
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(2)); // flaky-ok: the beat of the stand-in program's own loop (it ends on its stop flag), not a wait for an outcome
            }
            // the program ends: its picture file goes with it (the writer is dropped here)
        });
        Program { stop, thread: Some(thread), seen }
    }

    fn rates(&self) -> Vec<u8> {
        self.seen.lock().unwrap().iter().filter_map(|o| if let Op::MirrorRate(n) = o { Some(*n) } else { None }).collect()
    }

    fn typed(&self) -> String {
        self.seen.lock().unwrap().iter().filter_map(|o| if let Op::Input(RawInput::Key { key, .. }) = o { Some(key.clone()) } else { None }).collect()
    }

    fn end(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            t.join().unwrap();
        }
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        self.end();
    }
}

fn eventually(what: &str, mut f: impl FnMut() -> bool) {
    iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || if f() { Ok(()) } else { Err(format!("never happened: {what}")) });
}

#[test]
fn the_hosts_own_screen_is_mirrored_only_while_an_approved_master_looks_and_comes_back_after_the_program_restarts() {
    let root = Dir(PathBuf::from("/tmp").join(format!("iyk-fscr-own-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&root.0);
    std::fs::create_dir_all(&root.0).unwrap();
    let host = Arc::new(Hub::load(&root.0.join("host")).unwrap());
    let master = Arc::new(Hub::load(&root.0.join("master")).unwrap());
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
    let lines: Arc<Mutex<Vec<String>>> = Arc::default();
    for h in [&host, &master] {
        let l = lines.clone();
        h.set_audit(Arc::new(move |w, d| l.lock().unwrap().push(format!("{w} {d}"))));
    }
    // the core's broker, with a clock the test moves (so "the program stopped asking" needs no waiting) and the machine's random numbers
    let clock = iyakki_testkit::ManualClock::new(10_000);
    let random = |n: usize| -> Result<Vec<u8>, String> {
        use std::io::Read;
        let mut b = vec![0u8; n];
        std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b)).map_err(|e| e.to_string())?;
        Ok(b)
    };
    let frames = root.0.join("frames");
    let broker = Arc::new(Broker::new(frames.clone()).with_parts(Arc::new(clock.reader()), Arc::new(random)));
    let bl = lines.clone();
    broker.set_audit(Arc::new(move |who, ev, what| bl.lock().unwrap().push(format!("{who} {ev} {what}"))));
    let secret = (40u32, 30u32, 60u32, 12u32);
    let shown: Shown = Arc::new(Mutex::new((picture(160, 96, 0), Note { protected: vec![secret], protected_focus: true }, false)));
    let mut program = Program::start(broker.clone(), frames.clone(), (160, 96), shown.clone());
    eventually("the program asks the core for work", || broker.ui_running());

    // the core gives the hub this computer's own screen at start: the role can be taken, and nothing is mirrored yet
    let screen = attach_host(&host, broker.clone());
    host.display_host_set(true).unwrap();
    assert!(screen.session().is_none() && broker.list().is_empty(), "a computer nobody views mirrors nothing");
    // a master that is not approved yet starts no mirror either: nothing of the screen is even drawn for it
    assert_eq!(master.display_show(&fid, "alpha").unwrap(), LinkState::Waiting);
    assert!(broker.list().is_empty() && program.rates().is_empty(), "no mirror before the person at the host said yes");
    host.display_approve(&host.display_requests()[0].id).unwrap();

    // approved: the first look opens the mirror, the program draws, the master holds the host's own screen
    assert_eq!(master.display_show(&fid, "alpha").unwrap(), LinkState::Live);
    assert_eq!(broker.list(), vec![(MIRROR_ACCOUNT.to_string(), Broker::short(&screen.session().unwrap()).to_string(), "open")], "one session, of no person");
    let settle = |m: &Hub| (0..8).map(|_| m.display_poll()).last().unwrap();
    assert_eq!(settle(&master), LinkState::Live);
    assert_eq!(master.display_picture().unwrap().rgba, shown.lock().unwrap().0, "the master holds the picture the program has on its own screen");
    assert!(master.display_secret_focus(), "the program's note says a password box has the focus: the master draws its lock");
    let rates = program.rates();
    assert_eq!(rates.first(), Some(&PREVIEW_FPS), "opening asks for one fresh picture: {rates:?}");
    assert!(rates.contains(&LIVE_FPS), "pulling asks for the live rate: {rates:?}");
    assert!(rates.iter().all(|r| *r <= LIVE_FPS));

    // a small change on the host's screen: only that part travels
    let before = master.display_tiles_received();
    {
        let mut g = shown.lock().unwrap();
        for y in 60..68usize {
            for x in 10..30usize {
                g.0[(y * 160 + x) * 4] = 255;
            }
        }
        g.2 = true;
    }
    eventually("the change reaches the master", || {
        master.display_poll();
        master.display_picture().unwrap().rgba == shown.lock().unwrap().0
    });
    assert!(master.display_tiles_received() - before <= 2, "a small change is a tile or two, not the whole screen");

    // the small preview has the password box black; the live view shows it as the host draws it
    let p = master.display_peek(&fid, "alpha", 160, 96).unwrap();
    assert_eq!(p.pixel(secret.0 + 5, secret.1 + 5), [0, 0, 0, 255]);
    assert_ne!(master.display_picture().unwrap().pixel(secret.0 + 5, secret.1 + 5), [0, 0, 0, 255]);

    // typing a password on the master's keyboard: it reaches the program's own screen, and no log of anybody holds it
    let canary = "hunter2-own-screen";
    master.display_send(vec![InputEvent::Text(canary.into()), InputEvent::Key { code: "Enter".into(), down: true }, InputEvent::Pointer { x: 10, y: 12, buttons: 1 }]).unwrap();
    eventually("the keys reach the program", || program.typed() == format!("{canary}Enter"));
    let ops = program.seen.lock().unwrap().clone();
    assert!(ops.contains(&Op::Input(RawInput::MouseDown(10, 12))));
    assert!(!ops.iter().any(|o| format!("{o:?}").contains("hunter")), "the debug text of what the program is sent holds no key");
    let all = lines.lock().unwrap().join("\n");
    assert!(!all.contains(canary) && !all.contains("hunter"), "the typed secret is in no audit line of either computer or of the broker:\n{all}");
    assert!(all.contains("display.input.start viewer=master"), "{all}");
    // nothing typed lies in a file of either computer or beside the pictures
    fn files(dir: &std::path::Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                files(&p, out);
            } else {
                out.push(p);
            }
        }
    }
    let mut all_files = vec![];
    files(&root.0, &mut all_files);
    assert!(all_files.len() > 3, "the two computers keep files: {all_files:?}");
    for f in &all_files {
        let bytes = std::fs::read(f).unwrap_or_default();
        assert!(!bytes.windows(canary.len()).any(|w| w == canary.as_bytes()), "{} holds what was typed", f.display());
    }

    // the view ends: the mouse button the master still held is let go on the host
    master.display_back_wait();
    eventually("the held button is released on the host", || program.seen.lock().unwrap().contains(&Op::Input(RawInput::MouseUp(10, 12))));

    // the program dies (its picture file goes, it stops asking): the master is told in words, typing is refused in words, nothing is frozen
    assert_eq!(master.display_show(&fid, "alpha").unwrap(), LinkState::Live);
    assert_eq!(settle(&master), LinkState::Live);
    program.end();
    clock.advance(std::time::Duration::from_secs(6));
    let s = settle(&master);
    assert!(matches!(s, LinkState::Lost(_)), "{s:?}");
    assert!(master.display_link_words().contains("no picture"), "{}", master.display_link_words());
    let e = master.display_send(vec![InputEvent::Text("x".into())]).unwrap_err();
    assert!(e.contains("nothing was typed"), "{e}");
    // the core's supervisor starts the program again: the mirror is opened anew by the next look and the picture is back by itself
    let mut program = Program::start(broker.clone(), frames.clone(), (160, 96), shown.clone());
    eventually("the program is back", || broker.ui_running());
    eventually("the master sees the host again without anybody asking", || master.display_poll() == LinkState::Live && master.display_picture().unwrap().rgba == shown.lock().unwrap().0);
    assert!(lines.lock().unwrap().iter().filter(|l| l.contains("display.screen.open")).count() >= 2, "each mirror is in the audit log");
    // the role is given up: the mirror session ends and the program removes its picture file
    let session = screen.session().expect("a mirror runs");
    host.display_host_set(false).unwrap();
    assert!(screen.session().is_none() && !broker.is_live(&session));
    eventually("the picture file is gone with the role", || !frames.join(format!("{session}.fb")).exists());
    program.end();
}
