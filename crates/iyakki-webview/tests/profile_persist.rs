//! Cookies and site storage across an engine restart (owner report 2026-12-04, F-BROW-102): the REAL WebKitGTK host helper
//! (`dist/webview/host-helper.py`) against a tiny server on 127.0.0.1 that sets one persistent and one session cookie and records the
//! `Cookie:` header of every request. The engine is stopped the way a sign-out stops it (the view is dropped: Quit, then a kill after 2 s),
//! started again with the same profile folder, and the second visit must carry the cookies.
//!
//! Needs python3 with WebKit2 4.1 (python3-gi, gir1.2-webkit2-4.1); Xvfb is used when present. When the engine is missing the tests print
//! `SKIPPED: ...` and pass (a labelled skip, never silent); `IYAKKI_REQUIRE_WEBKIT=1` makes a missing engine a failure.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use iyakki_webview::proto::{Hello, ToHelper};
use iyakki_webview::{Config, Event, WebView};

fn helper() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../dist/webview/host-helper.py")
}

fn engine_present() -> bool {
    std::process::Command::new("python3")
        .args(["-c", "import gi; gi.require_version('WebKit2','4.1'); from gi.repository import WebKit2"])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

macro_rules! need_engine {
    () => {
        if !engine_present() {
            assert!(std::env::var_os("IYAKKI_REQUIRE_WEBKIT").is_none(), "WebKit2 4.1 for python3 is required here");
            eprintln!("SKIPPED: python3 WebKit2 4.1 is not installed (apt install python3-gi gir1.2-webkit2-4.1)");
            return;
        }
    };
}

/// A server that sets two cookies on `/set` and records the Cookie header of every request.
struct Site {
    port: u16,
    seen: Arc<Mutex<Vec<(String, String)>>>,
}

fn site() -> Site {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let seen: Arc<Mutex<Vec<(String, String)>>> = Arc::default();
    let s2 = seen.clone();
    std::thread::spawn(move || {
        for c in l.incoming() {
            let Ok(mut c) = c else { continue };
            let s3 = s2.clone();
            std::thread::spawn(move || {
                let mut buf = vec![0u8; 8192];
                let n = c.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let path = req.split_whitespace().nth(1).unwrap_or("/").to_string();
                let cookie = req.lines().find(|l| l.to_lowercase().starts_with("cookie:")).map(|l| l[7..].trim().to_string()).unwrap_or_default();
                if path != "/favicon.ico" {
                    s3.lock().unwrap().push((path.clone(), cookie));
                }
                let (extra, title) = if path.starts_with("/set") {
                    ("Set-Cookie: persist=p1; Max-Age=3600; Path=/\r\nSet-Cookie: sess=s1; Path=/\r\n", "set")
                } else {
                    ("", "plain")
                };
                let body = format!("<html><head><title>{title}</title></head><body>{title}</body></html>");
                let _ = write!(c, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\n{extra}Connection: close\r\n\r\n{body}", body.len());
            });
        }
    });
    Site { port, seen }
}

fn start(profile: &Path, env: &[(&str, &str)]) -> WebView {
    let mut hello = Hello { w: 400, h: 300, max_w: 800, max_h: 600, ..Hello::default() };
    hello.profile = profile.display().to_string();
    let mut c = Config::new(helper(), hello);
    let mut e: Vec<(String, String)> = std::env::vars().collect();
    e.extend(env.iter().map(|(k, v)| (k.to_string(), v.to_string())));
    c.env = Some(e);
    WebView::start(c).expect("the helper starts")
}

fn visit(v: &mut WebView, url: &str, title: &str) {
    let t = Instant::now();
    let mut sent = false;
    loop {
        for ev in v.poll() {
            if let Event::Ready { .. } = ev {
                if !sent {
                    assert!(v.send(ToHelper::Navigate(url.to_string())));
                    sent = true;
                }
            }
            if let Event::Title(x) = &ev {
                if x == title {
                    return;
                }
            }
        }
        if v.engine().is_some() && !sent {
            assert!(v.send(ToHelper::Navigate(url.to_string())));
            sent = true;
        }
        assert!(t.elapsed() < Duration::from_secs(60), "no page titled {title} from {url}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Stop the engine as a sign-out does (the view is dropped), and give the helper time to end.
fn stop(v: WebView) {
    drop(v);
    std::thread::sleep(Duration::from_millis(3500));
}

/// Waits until the engine says it holds `want` cookies (it writes the number every `IYAKKI_WEBVIEW_COOKIE_TICK` seconds): the thing itself, not a pause.
fn wait_for_cookie_count(profile: &std::path::Path, want: &str) {
    iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || {
        let seen = std::fs::read_to_string(profile.join("data/cookies.count")).unwrap_or_default();
        if seen.trim() == want { Ok(()) } else { Err(format!("the engine holds {:?} cookies, waiting for {want}", seen.trim())) }
    });
}

fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("iyakki-profile-persist-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn second_visit_cookie(site: &Site) -> String {
    site.seen.lock().unwrap().iter().rev().find(|(p, _)| p == "/plain").map(|(_, c)| c.clone()).unwrap_or_else(|| "<no request>".into())
}

#[test]
fn a_persistent_cookie_survives_an_engine_restart() {
    need_engine!();
    let site = site();
    let profile = tmp("persistent");
    let mut v = start(&profile, &[]);
    visit(&mut v, &format!("http://127.0.0.1:{}/set", site.port), "set");
    stop(v);
    let mut v = start(&profile, &[]);
    visit(&mut v, &format!("http://127.0.0.1:{}/plain", site.port), "plain");
    let got = second_visit_cookie(&site);
    stop(v);
    assert!(got.contains("persist=p1"), "the persistent cookie must come back after a restart, the server saw: {got:?}");
}

#[test]
fn a_session_cookie_survives_a_restart_when_the_person_keeps_their_session() {
    need_engine!();
    let site = site();
    let profile = tmp("session");
    let env = [("IYAKKI_WEBVIEW_KEEP_SESSION", "1")];
    let mut v = start(&profile, &env);
    visit(&mut v, &format!("http://127.0.0.1:{}/set", site.port), "set");
    stop(v);
    let mut v = start(&profile, &env);
    visit(&mut v, &format!("http://127.0.0.1:{}/plain", site.port), "plain");
    let got = second_visit_cookie(&site);
    stop(v);
    assert!(got.contains("sess=s1") && got.contains("persist=p1"), "both cookies must come back, the server saw: {got:?}");
}

#[test]
fn a_session_cookie_dies_with_the_engine_when_the_setting_is_off() {
    need_engine!();
    let site = site();
    let profile = tmp("session-off");
    let mut v = start(&profile, &[]);
    visit(&mut v, &format!("http://127.0.0.1:{}/set", site.port), "set");
    stop(v);
    let mut v = start(&profile, &[]);
    visit(&mut v, &format!("http://127.0.0.1:{}/plain", site.port), "plain");
    let got = second_visit_cookie(&site);
    stop(v);
    assert!(!got.contains("sess=s1"), "a session cookie must not outlive the engine with the setting off: {got:?}");
}

#[test]
fn nothing_is_kept_when_the_person_does_not_want_to_stay_signed_in() {
    need_engine!();
    let site = site();
    let profile = tmp("no-cookies");
    let env = [("IYAKKI_WEBVIEW_KEEP_COOKIES", "0")];
    let mut v = start(&profile, &env);
    visit(&mut v, &format!("http://127.0.0.1:{}/set", site.port), "set");
    stop(v);
    let mut v = start(&profile, &env);
    visit(&mut v, &format!("http://127.0.0.1:{}/plain", site.port), "plain");
    let got = second_visit_cookie(&site);
    stop(v);
    assert!(got.is_empty(), "no cookie is kept with 'keep me signed in' off: {got:?}");
}

#[test]
fn switching_the_setting_off_removes_the_session_cookies_kept_earlier() {
    need_engine!();
    let site = site();
    let profile = tmp("switch-off");
    let mut v = start(&profile, &[("IYAKKI_WEBVIEW_KEEP_SESSION", "1")]);
    visit(&mut v, &format!("http://127.0.0.1:{}/set", site.port), "set");
    stop(v);
    // an engine started with the setting off deletes what the earlier run made lasting (and says nothing about values)
    // (the engine's cookie count is how the test sees that the deletion is done: one cookie is left, the ordinary persistent one)
    let v = start(&profile, &[("IYAKKI_WEBVIEW_COOKIE_TICK", "1")]);
    wait_for_cookie_count(&profile, "1");
    stop(v);
    let mut v = start(&profile, &[]);
    visit(&mut v, &format!("http://127.0.0.1:{}/plain", site.port), "plain");
    let got = second_visit_cookie(&site);
    stop(v);
    assert!(!got.contains("sess=s1"), "the kept session cookie must be gone: {got:?}");
    assert!(got.contains("persist=p1"), "the ordinary persistent cookie stays: {got:?}");
}

#[test]
fn a_clear_marker_makes_the_engine_start_empty_and_the_engine_reports_only_a_cookie_count() {
    need_engine!();
    let site = site();
    let profile = tmp("clear");
    let mut v = start(&profile, &[("IYAKKI_WEBVIEW_COOKIE_TICK", "1")]);
    visit(&mut v, &format!("http://127.0.0.1:{}/set", site.port), "set");
    wait_for_cookie_count(&profile, "2");
    let count = std::fs::read_to_string(profile.join("data/cookies.count")).expect("the engine writes how many cookies it holds");
    assert_eq!(count.trim(), "2", "a number, nothing else");
    assert!(!count.contains("p1") && !count.contains("persist"));
    stop(v);
    std::fs::write(profile.join("data/clear-pending"), b"").unwrap();
    let mut v = start(&profile, &[]);
    visit(&mut v, &format!("http://127.0.0.1:{}/plain", site.port), "plain");
    let got = second_visit_cookie(&site);
    stop(v);
    assert!(got.is_empty(), "'Clear browsing data' left a cookie: {got:?}");
    assert!(!profile.join("data/clear-pending").exists(), "the marker is used up");
}
