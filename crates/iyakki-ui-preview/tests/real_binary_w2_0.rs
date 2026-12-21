//! Test 70, wave 2 slice 0 (2026-12-16), F-SDK-323 and F-SDK-949: the REAL `iyakki-ui-preview` program is started as a process (`--app runlog`,
//! `--app cameras`), a client on 127.0.0.1 fetches the page, the frame and sends keys over the real socket, and the process is stopped by the test.
//! The ports behind the screens are the in-memory demo ports the binary wires itself. Not covered: a browser drawing the canvas, the WASM tile host
//! arm of the cameras row, a real camera.
//! To remove: delete this file.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

struct Preview(Child, u16);
impl Drop for Preview {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn start(app: &str, size: &str) -> Preview {
    // a reserved port, handed to the program (which binds it itself)
    let port = iyakki_testkit::port().release();
    let child = Command::new(env!("CARGO_BIN_EXE_iyakki-ui-preview")).args(["--app", app, "--port", &port.to_string(), "--size", size]).stdout(Stdio::null()).stderr(Stdio::null()).spawn().expect("the preview program starts");
    let p = Preview(child, port);
    iyakki_testkit::wait_until(Duration::from_secs(20), || TcpStream::connect(("127.0.0.1", port)).is_ok());
    p
}

fn http(port: u16, method: &str, path: &str, host: &str, marked: bool, body: &str) -> (u16, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let m = if marked { "X-Iyakki-Preview: 1\r\n" } else { "" };
    let _ = write!(s, "{method} {path} HTTP/1.1\r\nHost: {host}\r\n{m}Content-Length: {}\r\n\r\n{body}", body.len());
    let mut out = String::new();
    let _ = s.read_to_string(&mut out);
    let code = out.split(' ').nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
    (code, out.split_once("\r\n\r\n").map(|x| x.1.to_string()).unwrap_or_default())
}

fn words(frame: &str) -> Vec<String> {
    let l = iyakki_ui_sdk::list::DisplayList::parse(frame).unwrap_or_else(|e| panic!("{e}: {frame}"));
    l.ops.iter().filter_map(|o| if let iyakki_ui_sdk::list::Op::Text { text, .. } = o { Some(text.clone()) } else { None }).collect()
}

#[test]
fn the_real_program_serves_the_runs_screen_to_a_loopback_client_and_keys_reach_the_broken_run() {
    let p = start("runlog", "1280x720");
    let host = format!("127.0.0.1:{}", p.1);
    let (c, page) = http(p.1, "GET", "/", &host, false, "");
    assert!(c == 200 && page.contains("displaylist.js"), "{c}");
    let (c, frame) = http(p.1, "GET", "/frame", &host, false, "");
    assert!(c == 200 && frame.starts_with("iyakki-display-list 1 1280 720\n"), "{frame}");
    assert!(!words(&frame).iter().any(|w| w.contains("NOT TRUSTWORTHY")));
    let (c, f2) = http(p.1, "POST", "/event", &host, true, "key down\nkey down\n");
    assert_eq!(c, 200, "{f2}");
    assert!(words(&f2).iter().any(|w| w.contains("NOT TRUSTWORTHY")), "{:?}", words(&f2));
    // the page's own safety rules hold in the real process: no marker header, a foreign Host header
    assert_eq!(http(p.1, "POST", "/event", &host, false, "key down\n").0, 403);
    assert_ne!(http(p.1, "GET", "/frame", "evil.example", false, "").0, 200);
}

#[test]
fn the_real_program_serves_the_cameras_screen_with_its_demo_cameras_and_a_resize_to_a_phone() {
    let p = start("cameras", "1280x720");
    let host = format!("127.0.0.1:{}", p.1);
    let (c, frame) = http(p.1, "GET", "/frame", &host, false, "");
    assert!(c == 200 && frame.starts_with("iyakki-display-list 1 1280 720\n"), "{frame}");
    // the list is read on the app's clock: send ticks (as the page does) until the cameras are listed, bounded
    let t0 = Instant::now();
    let mut ms = 0u64;
    let mut w = words(&frame);
    while !w.iter().any(|x| x.contains("Front door")) && t0.elapsed() < Duration::from_secs(10) {
        ms += 1000;
        let (_, f) = http(p.1, "POST", "/event", &host, true, &format!("tick {ms}\n"));
        w = words(&f);
    }
    assert!(w.iter().any(|x| x.contains("Front door")) && w.iter().any(|x| x.contains("Yard")), "{w:?}");
    let (c, f2) = http(p.1, "POST", "/event", &host, true, "resize 360 740\n");
    assert!(c == 200 && f2.starts_with("iyakki-display-list 1 360 740\n"), "{f2}");
    assert!(words(&f2).iter().any(|x| x.contains("Front door")), "the cameras are still listed at phone size");
    // the camera that needs its password says so in words
    let (_, f3) = http(p.1, "GET", "/frame", &host, false, "");
    assert!(words(&f3).iter().any(|x| x.to_lowercase().contains("password")), "{:?}", words(&f3));
}
