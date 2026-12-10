// SPDX-License-Identifier: Apache-2.0
// Copyright IYAKKI contributors. Licensed under the Apache License, Version 2.0 (see LICENSE at the root of the repository).

//! F-SDK-323 and F-SDK-903: the preview serves RUNS (`runlog`) and DOCTOR over real sockets on 127.0.0.1, wired as `--app runlog` and
//! `--app doctor` wire them (the same Host, the same in-memory demo ports). The frame a browser would fetch carries the demo data, and a key
//! sent as the page sends it changes what is served. No browser is used here (the page's canvas is not drawn).

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use iyakki_ui_sdk::app::UiApp;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::wire::Session;

fn start<A: UiApp + 'static>(make: impl FnOnce() -> A + Send + 'static, id: &'static str, w: u32, h: u32) -> (u16, Arc<AtomicBool>, std::thread::JoinHandle<()>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let stop = Arc::new(AtomicBool::new(false));
    let s2 = stop.clone();
    // the app is made on the serving thread (an SDK app is not `Send`)
    (port, stop, std::thread::spawn(move || {
        let host = Host::new(make(), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[id])), Box::new(MemWallpaper::default()));
        iyakki_ui_preview::serve(l, Session::new(host), s2).unwrap()
    }))
}

fn http(port: u16, method: &str, path: &str, body: &str) -> (u16, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let _ = write!(s, "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nX-Iyakki-Preview: 1\r\nContent-Length: {}\r\n\r\n{body}", body.len());
    let mut out = String::new();
    let _ = s.read_to_string(&mut out);
    let code = out.split(' ').nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
    (code, out.split_once("\r\n\r\n").map(|x| x.1.to_string()).unwrap_or_default())
}

/// The words the frame draws (the text of the list is percent-encoded on the wire).
fn words(frame: &str) -> Vec<String> {
    let l = iyakki_ui_sdk::list::DisplayList::parse(frame).unwrap_or_else(|e| panic!("{e}: {frame}"));
    l.ops.iter().filter_map(|o| if let iyakki_ui_sdk::list::Op::Text { text, .. } = o { Some(text.clone()) } else { None }).collect()
}

fn has(frame: &str, part: &str) -> bool {
    words(frame).iter().any(|w| w.contains(part))
}

#[test]
fn the_runs_preview_serves_the_three_demo_runs_and_a_key_over_the_wire_reaches_the_tampered_one() {
    let (port, stop, t) = start(|| iyakki_app_runlog::RunLogApp::new(Box::new(iyakki_ui_sdk::runlog::MemRunLog::demo())), iyakki_app_runlog::ID, 1280, 720);
    let (c, frame) = http(port, "GET", "/frame", "");
    assert!(c == 200 && frame.starts_with("iyakki-display-list 1 1280 720\n"), "{frame}");
    assert!(!has(&frame, "NOT TRUSTWORTHY"), "the chain is fine until the broken run is chosen");
    let (c, f2) = http(port, "POST", "/event", "key down\nkey down\n");
    assert_eq!(c, 200, "{f2}");
    assert!(has(&f2, "NOT TRUSTWORTHY") && has(&f2, "line 3 does not follow line 2"), "{f2}");
    // a resize to a phone is served at that size, and the verdict is still said
    let (c, f3) = http(port, "POST", "/event", "resize 360 740\n");
    assert!(c == 200 && f3.starts_with("iyakki-display-list 1 360 740\n") && has(&f3, "NOT TRUSTWORTHY"), "{f3}");
    stop.store(true, Ordering::Relaxed);
    t.join().unwrap();
}

#[test]
fn the_doctor_preview_serves_the_demo_findings_with_their_fix_buttons_at_both_sizes() {
    let (port, stop, t) = start(|| iyakki_app_doctor::DoctorApp::new(Box::new(iyakki_ui_sdk::doctor::MemDoctor::demo())), iyakki_app_doctor::ID, 1280, 720);
    let (c, frame) = http(port, "GET", "/frame", "");
    assert!(c == 200 && frame.starts_with("iyakki-display-list 1 1280 720\n"), "{frame}");
    let w = words(&frame);
    let at = |s: &str| w.iter().position(|x| x.contains(s)).unwrap_or_else(|| panic!("{s} is served: {w:?}"));
    assert!(at("Open the firewall page") < at("Keep it on for 4 more hours"), "problems before warnings, as the app draws them");
    let (c, f2) = http(port, "POST", "/event", "resize 360 740\n");
    assert!(c == 200 && f2.starts_with("iyakki-display-list 1 360 740\n") && has(&f2, "Open the firewall page"), "{f2}");
    // the page refuses a batch that is no event, and the answer names the line
    let (c, why) = http(port, "POST", "/event", "fly 1\n");
    assert!(c == 400 && why.contains("line 1"), "{why}");
    stop.store(true, Ordering::Relaxed);
    t.join().unwrap();
}
