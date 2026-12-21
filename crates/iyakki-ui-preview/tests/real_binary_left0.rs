//! Test 70, lane left0 (2026-12-16), F-SDK-903: the REAL `iyakki-ui-preview` program is started as a process (`--app doctor`),
//! a client on 127.0.0.1 fetches the page, the frame and sends keys over the real socket, and the process is stopped by the test.
//! The ports behind the screen are the in-memory demo ports the binary wires itself. Not covered: a browser drawing the canvas (no browser was run).
//! To remove: delete this file.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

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
fn the_real_program_serves_the_doctor_screen_with_its_demo_findings_and_a_phone_resize() {
    let p = start("doctor", "1280x720");
    let host = format!("127.0.0.1:{}", p.1);
    let (c, page) = http(p.1, "GET", "/", &host, false, "");
    assert!(c == 200 && page.contains("displaylist.js"), "{c}");
    let (c, frame) = http(p.1, "GET", "/frame", &host, false, "");
    assert!(c == 200 && frame.starts_with("iyakki-display-list 1 1280 720\n"), "{frame}");
    let w = words(&frame);
    let at = |s: &str| w.iter().position(|x| x.contains(s)).unwrap_or_else(|| panic!("{s} is served: {w:?}"));
    assert!(at("Open the firewall page") < at("Keep it on for 4 more hours"), "problems before warnings");
    let (c, f2) = http(p.1, "POST", "/event", &host, true, "resize 360 740\n");
    assert!(c == 200 && f2.starts_with("iyakki-display-list 1 360 740\n"), "{f2}");
    assert!(words(&f2).iter().any(|x| x.contains("Open the firewall page")));
    assert_eq!(http(p.1, "POST", "/event", &host, false, "key down\n").0, 403);
    assert_eq!(http(p.1, "POST", "/event", &host, true, "fly 1\n").0, 400);
    assert_ne!(http(p.1, "GET", "/frame", "evil.example", false, "").0, 200);
}
