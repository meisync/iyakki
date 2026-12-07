//! The mode picker and the frame (mode 1) over a real loopback server with a fake gate (F-SDK-1424, F-SDK-1422, F-SDK-1423): `/modes`, the sign-in
//! answer with its fallback banner, `/frame/` with its policies and tokens, person-bound frames, the private address refusal, and the connect download.
//! Level: real HTTP server, fake machine.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{IpAddr, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_remote::input::Input;
use iyakki_remote::screen::{Frame, Gate, LoginError, PendingLogin, Screen};
use iyakki_remote::server::{Config, Server};
use iyakki_remoteframe::{FrameEnv, RemoteFrame};
use iyakki_shared::remotemodes::{Code, Mode, ModeBook, ModeEnv, Readiness};
use iyakki_web::{Fetch, Response, Url};

struct Fake(String);
impl Screen for Fake {
    fn user(&self) -> String {
        self.0.clone()
    }
    fn input(&mut self, _: Input) {}
    fn viewing(&mut self, _: bool) {}
    fn step(&mut self) -> Option<Frame> {
        std::thread::sleep(Duration::from_millis(5)); // flaky-ok: paces the fake screen's poll loop, nothing waits on it
        None
    }
    fn take_copy(&mut self) -> Option<String> {
        None
    }
    fn finished(&self) -> bool {
        false
    }
}

#[derive(Default)]
struct Machine {
    audit: Mutex<Vec<String>>,
    connect_ready: Mutex<bool>,
    /// What a frame download saved: (person, name, bytes).
    saved: Mutex<Vec<(String, String, Vec<u8>)>>,
}

struct Env(Arc<Machine>);
impl ModeEnv for Env {
    fn readiness(&self, mode: Mode, _who: &str) -> Readiness {
        match mode {
            Mode::Browser if !*self.0.connect_ready.lock().unwrap() => Readiness::not(Code::RemoteOff, "client connections are off"),
            _ => Readiness::ready(),
        }
    }
    fn is_admin(&self, who: &str) -> bool {
        who == "ann"
    }
    fn audit(&self, who: &str, action: &str, detail: &str) {
        self.0.audit.lock().unwrap().push(format!("{who} {action} {detail}"));
    }
}

struct FrameMachine(Arc<Machine>);
impl FrameEnv for FrameMachine {
    fn host_allowed(&self, _: &str) -> bool {
        false
    }
    fn resolve(&self, _: &str) -> Vec<IpAddr> {
        Vec::new()
    }
    fn audit(&self, who: &str, action: &str, detail: &str) {
        self.0.audit.lock().unwrap().push(format!("{who} {action} {detail}"));
    }
    fn now_ms(&self) -> u64 {
        0
    }
    fn save_download(&self, who: &str, name: &str, bytes: &[u8]) -> Result<String, String> {
        self.0.saved.lock().unwrap().push((who.into(), name.into(), bytes.to_vec()));
        Ok(format!("Downloads/{name}"))
    }
}

#[derive(Default)]
struct Web(Mutex<HashMap<String, iyakki_web::Response>>, Mutex<Vec<String>>);
impl Fetch for Web {
    fn get(&self, u: &Url) -> Result<Response, String> {
        self.0.lock().unwrap().get(&format!("{}{}", u.host, u.path)).cloned().ok_or_else(|| "no such page".to_string())
    }
    fn send(&self, r: &iyakki_web::Request) -> Result<Response, String> {
        if r.method == "POST" {
            self.1.lock().unwrap().push(format!("{}{} {}", r.url.host, r.url.path, String::from_utf8_lossy(&r.body)));
        }
        self.get(&r.url)
    }
}

struct TestGate {
    book: Arc<ModeBook>,
    frames: Option<Arc<RemoteFrame>>,
    /// How many screens were opened (F-SDK-1753: in the image each one is a screen session in the program `iyakki-ui`).
    screens: Arc<std::sync::atomic::AtomicUsize>,
}

/// A password the gate accepted; the screen is opened only by `open`, like the image's gate does.
struct Pending {
    user: String,
    screens: Arc<std::sync::atomic::AtomicUsize>,
}

impl PendingLogin for Pending {
    fn user(&self) -> String {
        self.user.clone()
    }
    fn open(self: Box<Self>) -> Result<Box<dyn Screen>, LoginError> {
        self.screens.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(Box::new(Fake(self.user.clone())))
    }
}

impl Gate for TestGate {
    fn login(&self, user: &str, password: &str) -> Result<Box<dyn Screen>, LoginError> {
        if (user == "ann" || user == "bob") && password == "right" { Ok(Box::new(Fake(user.into()))) } else { Err(LoginError::Invalid) }
    }
    fn begin_login(&self, user: &str, password: &str) -> Result<Box<dyn PendingLogin>, LoginError> {
        if (user == "ann" || user == "bob") && password == "right" { Ok(Box::new(Pending { user: user.into(), screens: self.screens.clone() })) } else { Err(LoginError::Invalid) }
    }
    fn modes(&self) -> Option<Arc<ModeBook>> {
        Some(self.book.clone())
    }
    fn frames(&self) -> Option<Arc<RemoteFrame>> {
        self.frames.clone()
    }
}

struct Rig {
    server: Server,
    screens: Arc<std::sync::atomic::AtomicUsize>,
    machine: Arc<Machine>,
    web: Arc<Web>,
    dir: std::path::PathBuf,
}
impl Drop for Rig {
    fn drop(&mut self) {
        self.server.stop();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn rig(tag: &str, with_frames: bool) -> Rig {
    let dir = std::path::PathBuf::from("/tmp").join(format!("iyk-mf-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let machine = Arc::new(Machine::default());
    let web = Arc::new(Web::default());
    let book = Arc::new(ModeBook::open(&dir, Arc::new(Env(machine.clone()))));
    let frames = with_frames.then(|| Arc::new(RemoteFrame::new(web.clone(), Arc::new(FrameMachine(machine.clone())))));
    let screens = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let server = Server::start(Config { addr: "127.0.0.1:0".into(), tls: None }, Arc::new(TestGate { book, frames, screens: screens.clone() })).unwrap();
    Rig { server, screens, machine, web, dir }
}

fn http(rig: &Rig, raw: &str) -> (u16, String, String) {
    let mut s = TcpStream::connect(rig.server.local_addr()).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    s.write_all(raw.as_bytes()).unwrap();
    let mut out = Vec::new();
    let _ = s.read_to_end(&mut out);
    let text = String::from_utf8_lossy(&out).into_owned();
    let code = text.split(' ').nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
    let (head, body) = text.split_once("\r\n\r\n").map(|(h, b)| (h.to_string(), b.to_string())).unwrap_or_default();
    (code, head, body)
}

fn get(rig: &Rig, path: &str, cookie: &str) -> (u16, String, String) {
    let a = rig.server.local_addr();
    http(rig, &format!("GET {path} HTTP/1.1\r\nHost: {a}\r\n{}\r\n", if cookie.is_empty() { String::new() } else { format!("Cookie: {cookie}\r\n") }))
}

fn post(rig: &Rig, path: &str, body: &str, cookie: &str, csrf: &str) -> (u16, String, String) {
    let a = rig.server.local_addr();
    let extra = format!("{}{}", if cookie.is_empty() { String::new() } else { format!("Cookie: {cookie}\r\n") }, if csrf.is_empty() { String::new() } else { format!("X-CSRF: {csrf}\r\n") });
    http(rig, &format!("POST {path} HTTP/1.1\r\nHost: {a}\r\nOrigin: http://{a}\r\nContent-Type: application/json\r\n{extra}Content-Length: {}\r\n\r\n{body}", body.len()))
}

/// A sign-in; the answer's body and the session (cookie, csrf).
fn sign_in(rig: &Rig, user: &str, mode: Option<&str>) -> (serde_json::Value, String, String) {
    let body = match mode {
        Some(m) => format!(r#"{{"user":"{user}","password":"right","mode":"{m}"}}"#),
        None => format!(r#"{{"user":"{user}","password":"right"}}"#),
    };
    let (code, head, b) = post(rig, "/api/login", &body, "", "");
    assert_eq!(code, 200, "{b}");
    let cookie = head.lines().find_map(|l| l.strip_prefix("Set-Cookie: ")).unwrap().split(';').next().unwrap().to_string();
    let j: serde_json::Value = serde_json::from_str(&b).unwrap();
    let csrf = j["csrf"].as_str().unwrap().to_string();
    (j, cookie, csrf)
}

fn header<'a>(head: &'a str, name: &str) -> Option<&'a str> {
    head.lines().find_map(|l| l.split_once(": ").filter(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v))
}

// ------------------------------------------------------------------------------------------------ the picker

#[test]
fn modes_is_public_labelled_experimental_and_says_why_a_mode_is_not_ready() {
    let r = rig("modes", true);
    let (code, _, body) = get(&r, "/modes", "");
    assert_eq!(code, 200);
    let j: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(j["experimental"], "Experimental, off by default");
    assert_eq!((j["machine_default"].as_str(), j["wanted"].as_str(), j["serving"].as_str()), (Some("pixel"), Some("pixel"), Some("pixel")));
    let rows = j["rows"].as_array().unwrap();
    let browser = rows.iter().find(|x| x["name"] == "browser").unwrap();
    assert_eq!((browser["ready"].clone(), browser["code"].as_str(), browser["reason"].as_str()), (false.into(), Some("mode_remote_off"), Some("client connections are off")));
    assert!(j["person"].is_null() && j["last_fallback"].is_null(), "nothing about a person before sign-in");
}

#[test]
fn a_person_sets_their_own_choice_with_the_cookie_and_the_csrf_value_and_only_their_own() {
    let r = rig("own", true);
    let (_, ann, ann_csrf) = sign_in(&r, "ann", None);
    let (_, bob, bob_csrf) = sign_in(&r, "bob", None);
    assert_eq!(post(&r, "/modes", r#"{"mode":"frame"}"#, "", "").0, 401, "no cookie");
    assert_eq!(post(&r, "/modes", r#"{"mode":"frame"}"#, &ann, "wrong").0, 403, "wrong csrf value");
    assert_eq!(post(&r, "/modes", r#"{"mode":"vnc"}"#, &ann, &ann_csrf).0, 400);
    let (code, _, body) = post(&r, "/modes", r#"{"mode":"frame"}"#, &ann, &ann_csrf);
    assert_eq!(code, 200, "{body}");
    assert_eq!(serde_json::from_str::<serde_json::Value>(&body).unwrap()["person"], "frame");
    let (_, _, b) = get(&r, "/modes", &bob);
    assert!(serde_json::from_str::<serde_json::Value>(&b).unwrap()["person"].is_null(), "bob does not see or share ann's choice");
    // bob's cookie with ann's csrf value is refused
    assert_eq!(post(&r, "/modes", r#"{"mode":"browser"}"#, &bob, &ann_csrf).0, 403);
    assert_eq!(post(&r, "/modes", r#"{"mode":"default"}"#, &bob, &bob_csrf).0, 200);
    assert!(r.machine.audit.lock().unwrap().iter().any(|l| l == "ann remote.mode.set own choice machine default -> frame"));
}

#[test]
fn a_sign_in_that_asked_for_my_browser_gets_the_picture_a_visible_banner_a_stable_code_and_one_audit_line() {
    let r = rig("fallback", true);
    let (j, _, _) = sign_in(&r, "ann", Some("browser"));
    let m = &j["mode"];
    assert_eq!((m["requested"].as_str(), m["served"].as_str()), (Some("browser"), Some("pixel")));
    assert_eq!(m["banner"]["code"], "mode_connect_missing");
    assert_eq!(m["banner"]["text"], "Your own browser mode needs the IYAKKI connect program; showing the screen picture instead.");
    assert_eq!(m["banner"]["action"]["href"], "/connect/download");
    assert!(m["redirect"].is_null());
    assert_eq!(r.machine.audit.lock().unwrap().iter().filter(|l| l.contains("remote.mode.fallback")).count(), 1);
    assert!(r.machine.audit.lock().unwrap().contains(&"ann remote.mode.fallback requested=browser served=pixel reason=mode_connect_missing".to_string()));
    // the status of the same person remembers the last fallback
    let (_, _, b) = get(&r, "/modes", &sign_in(&r, "ann", None).1);
    assert_eq!(serde_json::from_str::<serde_json::Value>(&b).unwrap()["last_fallback"]["banner"]["code"], "mode_connect_missing");
}

#[test]
fn a_sign_in_that_asked_for_the_picture_has_no_banner_and_one_that_asked_for_the_frame_goes_to_it() {
    let r = rig("plain", true);
    let (j, _, _) = sign_in(&r, "ann", Some("pixel"));
    assert!(j["mode"]["banner"].is_null() && j["mode"]["redirect"].is_null(), "{j}");
    let (j, _, _) = sign_in(&r, "ann", Some("frame"));
    assert_eq!(j["mode"]["redirect"], "/frame/");
    assert!(j["mode"]["banner"].is_null());
    assert!(r.machine.audit.lock().unwrap().iter().all(|l| !l.contains("fallback")), "no fallback, no line");
}

#[test]
fn a_sign_in_that_is_served_the_frame_opens_no_screen_and_one_that_is_served_the_picture_opens_exactly_one() {
    use std::sync::atomic::Ordering::SeqCst;
    let r = rig("noscreen", true);
    // served the frame: the session exists (cookie, csrf, the page goes to /frame/) and no screen was asked of the program
    let (j, cookie, csrf) = sign_in(&r, "ann", Some("frame"));
    assert_eq!(j["mode"]["served"], "frame");
    assert_eq!(r.screens.load(SeqCst), 0, "no screen session for a sign-in that is served the frame");
    assert_eq!(get(&r, "/api/session", &cookie).0, 200, "the session is real");
    assert_eq!(post(&r, "/modes", r#"{"mode":"default"}"#, &cookie, &csrf).0, 200, "and it does what a session does");
    // the picture: one screen
    sign_in(&r, "bob", Some("pixel"));
    assert_eq!(r.screens.load(SeqCst), 1);
    // the person's own browser cannot be served by this page: it falls back to the picture, which needs the screen (and the banner says so)
    let (j, _, _) = sign_in(&r, "bob", Some("browser"));
    assert_eq!(j["mode"]["served"], "pixel");
    assert_eq!(r.screens.load(SeqCst), 2);
    // a wrong password asks nothing of the program either, and says nothing about the mode
    let (code, _, b) = post(&r, "/api/login", r#"{"user":"ann","password":"wrong","mode":"frame"}"#, "", "");
    assert_eq!((code, b.contains("mode")), (401, false), "{b}");
    assert_eq!(r.screens.load(SeqCst), 2);
}

// ------------------------------------------------------------------------------------------------ the frame

#[test]
fn every_frame_path_is_a_plain_404_while_the_server_has_no_frame() {
    let r = rig("noframe", false);
    for p in ["/frame/", "/frame", "/frame/app.js", "/frame/view?v=x", "/frame/status"] {
        assert_eq!(get(&r, p, "").0, 404, "{p}");
    }
}

#[test]
fn the_frame_page_and_its_document_carry_the_policies_and_run_no_script_of_the_pages() {
    let r = rig("policies", true);
    let (code, head, body) = get(&r, "/frame/", "");
    assert_eq!(code, 200);
    assert_eq!(header(&head, "Content-Security-Policy"), Some(iyakki_remoteframe::CSP_SHELL));
    assert!(body.contains("<iframe id=\"v\" sandbox=\"\""), "the frame is sandboxed with nothing allowed");
    assert!(!body.contains("<script>") && !body.contains(" onclick") && !body.contains("style=\""), "no inline script, handler or style: {body}");
    let (_, head, js) = get(&r, "/frame/app.js", "");
    assert_eq!(header(&head, "Content-Security-Policy"), Some(iyakki_remoteframe::CSP_SHELL));
    assert!(!js.contains("innerHTML") && !js.contains("eval(") && !js.contains("document.write"), "the page script never writes markup");
    let (_, head, css) = get(&r, "/frame/style.css", "");
    assert!(header(&head, "Content-Security-Policy").is_some_and(|c| c.starts_with("default-src 'none'")) && !css.contains("url(") && !css.contains("@import"));
}

#[test]
fn a_frame_opens_for_the_signed_in_person_only_and_the_document_and_links_stay_on_this_machine() {
    let r = rig("open", true);
    r.web.0.lock().unwrap().insert("example.org/".into(), Response { status: 200, content_type: "text/html".into(), body: br##"<html><head><title>T</title><script>evil()</script></head><body><h1>Hi</h1><a href="/two">two</a><img src="/p.png"></body></html>"##.to_vec(), ..Response::default() });
    r.web.0.lock().unwrap().insert("example.org/two".into(), Response { status: 200, content_type: "text/html".into(), body: b"<html><body><p>second</p></body></html>".to_vec(), ..Response::default() });
    r.web.0.lock().unwrap().insert("example.org/p.png".into(), Response { status: 200, content_type: "image/png".into(), body: { let mut pm = tiny_skia::Pixmap::new(3, 2).unwrap(); pm.fill(tiny_skia::Color::from_rgba8(10, 20, 30, 255)); pm.encode_png().unwrap() }, ..Response::default() });
    assert_eq!(post(&r, "/frame/open", r#"{"address":"https://example.org/"}"#, "", "").0, 401, "no cookie");
    let (_, ann, csrf) = sign_in(&r, "ann", None);
    assert_eq!(post(&r, "/frame/open", r#"{"address":"https://example.org/"}"#, &ann, "wrong").0, 403, "wrong csrf value");
    let (code, _, body) = post(&r, "/frame/open", r#"{"address":"https://example.org/"}"#, &ann, &csrf);
    assert_eq!(code, 200, "{body}");
    let o: serde_json::Value = serde_json::from_str(&body).unwrap();
    let (id, view) = (o["id"].as_str().unwrap().to_string(), o["view"].as_str().unwrap().to_string());
    // the document: no cookie needed, the token is the authority; the headers are the frame's
    let (code, head, doc) = get(&r, &format!("/frame/view?v={view}"), "");
    assert_eq!(code, 200);
    assert_eq!(header(&head, "Content-Security-Policy"), Some(iyakki_remoteframe::CSP_DOCUMENT));
    assert_eq!(header(&head, "X-Frame-Options"), Some("SAMEORIGIN"));
    assert_eq!(header(&head, "X-Content-Type-Options"), Some("nosniff"));
    assert!(doc.contains("<h1>Hi</h1>") && !doc.contains("evil()") && !doc.contains("<script") && !doc.contains("example.org/two"), "{doc}");
    // a picture
    let img = doc.split("/frame/img?").nth(1).unwrap().split('"').next().unwrap().replace("&amp;", "&");
    let (code, head, bytes) = get(&r, &format!("/frame/img?{img}"), "");
    assert_eq!((code, header(&head, "Content-Type")), (200, Some("image/png")));
    assert!(bytes.starts_with("\u{fffd}PNG") || bytes.starts_with("\u{89}PNG") || bytes.contains("PNG"));
    // the link: one use, then the next page in the same frame
    let go = doc.split("/frame/go?").nth(1).unwrap().split('"').next().unwrap().replace("&amp;", "&");
    let (code, head, _) = get(&r, &format!("/frame/go?{go}"), "");
    assert_eq!(code, 303);
    assert_eq!(header(&head, "Location"), Some(format!("/frame/view?v={view}").as_str()), "the browser goes back to the frame's own document, never to the site");
    assert!(get(&r, &format!("/frame/view?v={view}"), "").2.contains("second"));
    assert_eq!(get(&r, &format!("/frame/go?{go}"), "").0, 403, "a link works once");
    // another account: cannot close ann's frame, does not see it listed
    let (_, bob, bob_csrf) = sign_in(&r, "bob", None);
    assert_eq!(post(&r, "/frame/close", &format!(r#"{{"id":"{id}"}}"#), &bob, &bob_csrf).0, 404);
    assert_eq!(get(&r, "/frame/status", &bob).2.contains(&id), false);
    assert!(get(&r, "/frame/status", &ann).2.contains(&id));
    assert_eq!(post(&r, "/frame/open", &format!(r#"{{"frame":"{id}"}}"#), &bob, &bob_csrf).0, 404, "bob cannot reopen it either");
    assert_eq!(post(&r, "/frame/close", &format!(r#"{{"id":"{id}"}}"#), &ann, &csrf).0, 200);
    assert_eq!(get(&r, &format!("/frame/view?v={view}"), "").0, 403, "a closed frame's token is dead");
    let lines = r.machine.audit.lock().unwrap().clone();
    for l in ["ann remote.frame.open host=example.org", "ann remote.frame.act host=example.org", "ann remote.frame.close closed"] {
        assert!(lines.iter().any(|x| x.starts_with(l)), "{l} in {lines:?}");
    }
}

#[test]
fn a_private_address_is_refused_through_the_route_with_its_code_and_nothing_is_fetched() {
    let r = rig("private", true);
    let (_, ann, csrf) = sign_in(&r, "ann", None);
    for a in ["http://127.0.0.1:9100/", "http://192.168.1.1/", "http://localhost/", "http://printer.local/"] {
        let (code, _, body) = post(&r, "/frame/open", &format!(r#"{{"address":"{a}"}}"#), &ann, &csrf);
        assert_eq!(code, 403, "{a}: {body}");
        assert_eq!(serde_json::from_str::<serde_json::Value>(&body).unwrap()["code"], "frame_private_host");
    }
    assert!(r.machine.audit.lock().unwrap().iter().any(|l| l.starts_with("ann remote.frame.refused host=127.0.0.1")));
}

#[test]
fn a_wrong_token_shows_a_message_inside_the_frame_not_a_page_of_the_site() {
    let r = rig("badtoken", true);
    let (code, head, body) = get(&r, "/frame/view?v=nope", "");
    assert_eq!(code, 403);
    assert_eq!(header(&head, "Content-Security-Policy"), Some(iyakki_remoteframe::CSP_DOCUMENT));
    assert!(body.contains("frame_bad_token"));
}

// ------------------------------------------------------------------------------------------------ the download

fn key() -> ed25519_dalek::SigningKey {
    ed25519_dalek::SigningKey::from_bytes(&[7u8; 32])
}

fn put(dir: &std::path::Path, file: &[u8], sig: Option<String>) {
    let d = dir.join(iyakki_remote::modes::DOWNLOAD_DIR);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join(iyakki_remote::connectdl::FILE), file).unwrap();
    if let Some(s) = sig {
        std::fs::write(d.join(iyakki_remote::connectdl::SIG), s).unwrap();
    }
}

#[test]
fn the_connect_download_is_served_only_for_a_signed_file_an_administrator_put_there() {
    use iyakki_remote::connectdl::{serve, state, State};
    let dir = std::path::PathBuf::from("/tmp").join(format!("iyk-dl-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let k = key();
    let vk = k.verifying_key();
    // nothing there: a page that links to the release page, never a file
    assert_eq!(state(&dir, Some(&vk)), State::Absent);
    let r = serve(&dir, Some(&vk));
    let text = String::from_utf8_lossy(&r.body).into_owned();
    assert!(r.headers.iter().any(|(k, v)| k == "Content-Type" && v.starts_with("text/html")) && text.contains(iyakki_shared::remotemodes::RELEASE_PAGE) && text.contains("does not carry"), "{text}");
    // a file without a signature
    put(&dir, b"program bytes", None);
    assert!(matches!(state(&dir, Some(&vk)), State::Refused(w) if w.contains("no signature")));
    assert!(String::from_utf8_lossy(&serve(&dir, Some(&vk)).body).contains("not offered"));
    // a signature of other bytes
    let other = iyakki_agent::dlmanifest::sign_bytes(&k, b"other bytes");
    put(&dir, b"program bytes", Some(other));
    assert!(matches!(state(&dir, Some(&vk)), State::Refused(w) if w.contains("does not match")));
    // a signature by another key
    let stranger = iyakki_agent::dlmanifest::sign_bytes(&ed25519_dalek::SigningKey::from_bytes(&[9u8; 32]), b"program bytes");
    put(&dir, b"program bytes", Some(stranger));
    assert!(matches!(state(&dir, Some(&vk)), State::Refused(_)));
    // no key in the image: nothing is served
    let good = iyakki_agent::dlmanifest::sign_bytes(&k, b"program bytes");
    put(&dir, b"program bytes", Some(good));
    assert!(matches!(state(&dir, None), State::Refused(w) if w.contains("no signing key")));
    // the real thing
    let r = serve(&dir, Some(&vk));
    assert_eq!(r.status, 200);
    assert_eq!(r.body, b"program bytes");
    assert!(r.headers.iter().any(|(k, v)| k == "Content-Disposition" && v.contains("attachment")) && r.headers.iter().any(|(k, v)| k == "Content-Type" && v == "application/octet-stream"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_download_route_answers_404_while_client_connections_are_off_or_there_is_no_endpoint() {
    let r = rig("dl404", true);
    assert_eq!(get(&r, "/connect/download", "").0, 404);
}

#[test]
fn a_form_is_listed_asked_about_and_sent_only_after_a_yes_by_the_person_who_owns_the_frame() {
    let r = rig("forms", true);
    r.web.0.lock().unwrap().insert("example.org/login".into(), Response { status: 200, content_type: "text/html".into(), body: br##"<html><head><title>L</title></head><body><form action="/in" method="post"><input type="hidden" name="csrf" value="tok-9"><input type="text" name="u"><input type="password" name="p"></form></body></html>"##.to_vec(), ..Response::default() });
    r.web.0.lock().unwrap().insert("example.org/in".into(), Response { status: 200, content_type: "text/html".into(), body: b"<html><head><title>Welcome</title></head><body>in</body></html>".to_vec(), ..Response::default() });
    let (_, ann, csrf) = sign_in(&r, "ann", None);
    let (_, bob, bob_csrf) = sign_in(&r, "bob", None);
    let o: serde_json::Value = serde_json::from_str(&post(&r, "/frame/open", r#"{"address":"https://example.org/login"}"#, &ann, &csrf).2).unwrap();
    let id = o["id"].as_str().unwrap().to_string();
    assert_eq!(get(&r, &format!("/frame/forms?id={id}"), "").0, 401, "no cookie");
    assert_eq!(get(&r, &format!("/frame/forms?id={id}"), &bob).0, 404, "another person's frame");
    let (code, head, body) = get(&r, &format!("/frame/forms?id={id}"), &ann);
    assert_eq!(code, 200, "{body}");
    assert_eq!(header(&head, "Cache-Control"), Some("no-store"));
    let forms: serde_json::Value = serde_json::from_str(&body).unwrap();
    let form = forms["forms"][0]["id"].as_str().unwrap().to_string();
    assert!(!body.contains("tok-9"), "a hidden value never leaves the core: {body}");
    let ask = format!(r#"{{"id":"{id}","form":"{form}","values":{{"u":"me","p":"s3cret-pw"}}}}"#);
    assert_eq!(post(&r, "/frame/submit", &ask, &ann, "wrong").0, 403, "wrong csrf value");
    assert_eq!(post(&r, "/frame/submit", &ask, &bob, &bob_csrf).0, 404, "bob cannot send ann's form");
    let (code, _, body) = post(&r, "/frame/submit", &ask, &ann, &csrf);
    assert_eq!(code, 200, "{body}");
    let card: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!((card["card"]["host"].as_str(), card["card"]["login"].as_bool()), (Some("example.org"), Some(true)));
    assert!(!body.contains("s3cret-pw") && r.web.1.lock().unwrap().is_empty(), "asked, nothing sent: {body}");
    let c = card["card"]["card"].as_str().unwrap().to_string();
    let (code, _, body) = post(&r, "/frame/submit", &format!(r#"{{"id":"{id}","card":"{c}","ok":true}}"#), &ann, &csrf);
    assert_eq!(code, 200, "{body}");
    let done: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(done["title"], "Welcome");
    assert_eq!(r.web.1.lock().unwrap().clone(), vec!["example.org/in csrf=tok-9&u=me&p=s3cret-pw".to_string()]);
    assert!(r.machine.audit.lock().unwrap().iter().all(|l| !l.contains("s3cret-pw") && !l.contains("tok-9")), "no value in an audit line");
    assert_eq!(post(&r, "/frame/submit", &format!(r#"{{"id":"{id}","card":"{c}","ok":true}}"#), &ann, &csrf).0, 403, "a card works once");
    let ask2 = ask.replace(&form, &form);
    assert_eq!(post(&r, "/frame/submit", &ask2, &ann, &csrf).0, 400, "the answer page has no such form any more");
}

#[test]
fn a_file_link_gets_a_card_over_the_routes_and_a_yes_saves_it_for_the_owner_only() {
    let r = rig("download", true);
    r.web.0.lock().unwrap().insert("example.org/".into(), Response { status: 200, content_type: "text/html".into(), body: br#"<html><head><title>T</title></head><body><a href="https://files.example/pub/Report.pdf">report</a></body></html>"#.to_vec(), ..Response::default() });
    r.web.0.lock().unwrap().insert("files.example/pub/Report.pdf".into(), Response { status: 200, content_type: "application/pdf".into(), body: b"%PDF the-secret-bytes".to_vec(), ..Response::default() });
    let (_, ann, csrf) = sign_in(&r, "ann", None);
    let (_, bob, bob_csrf) = sign_in(&r, "bob", None);
    let o: serde_json::Value = serde_json::from_str(&post(&r, "/frame/open", r#"{"address":"https://example.org/"}"#, &ann, &csrf).2).unwrap();
    let (id, view) = (o["id"].as_str().unwrap().to_string(), o["view"].as_str().unwrap().to_string());
    let doc = get(&r, &format!("/frame/view?v={view}"), "").2;
    let go = doc.split("/frame/go?").nth(1).unwrap().split('"').next().unwrap().replace("&amp;", "&");
    assert_eq!(get(&r, &format!("/frame/download?id={id}"), &ann).2.contains("\"download\":null"), true, "no card before a file answered");
    let (code, _, body) = get(&r, &format!("/frame/go?{go}"), "");
    assert_eq!(code, 502, "the link is shown in words, not as a page: {body}");
    assert!(body.contains("frame_not_a_page") && !body.contains("the-secret-bytes"));
    assert_eq!(get(&r, &format!("/frame/download?id={id}"), "").0, 401, "no cookie");
    assert_eq!(get(&r, &format!("/frame/download?id={id}"), &bob).0, 404, "another person's frame");
    let (code, head, body) = get(&r, &format!("/frame/download?id={id}"), &ann);
    assert_eq!(code, 200, "{body}");
    assert_eq!(header(&head, "Cache-Control"), Some("no-store"));
    let j: serde_json::Value = serde_json::from_str(&body).unwrap();
    let c = &j["download"];
    assert_eq!((c["host"].as_str(), c["file_name"].as_str(), c["content_type"].as_str(), c["bytes"].as_u64()), (Some("files.example"), Some("Report.pdf"), Some("application/pdf"), Some(21)));
    assert!(!body.contains("the-secret-bytes"), "the card never carries the content: {body}");
    let card = c["card"].as_str().unwrap().to_string();
    let answer = format!(r#"{{"id":"{id}","card":"{card}","ok":true}}"#);
    assert_eq!(post(&r, "/frame/download", &answer, &ann, "wrong").0, 403, "wrong csrf value");
    assert_eq!(post(&r, "/frame/download", &answer, &bob, &bob_csrf).0, 404, "bob cannot answer ann's card");
    assert!(r.machine.saved.lock().unwrap().is_empty(), "nothing is saved before the owner's yes");
    let (code, _, body) = post(&r, "/frame/download", &answer, &ann, &csrf);
    assert_eq!(code, 200, "{body}");
    let done: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!((done["saved"].as_bool(), done["path"].as_str(), done["bytes"].as_u64()), (Some(true), Some("Downloads/Report.pdf"), Some(21)));
    assert_eq!(r.machine.saved.lock().unwrap().clone(), vec![("ann".to_string(), "Report.pdf".to_string(), b"%PDF the-secret-bytes".to_vec())]);
    let audit = r.machine.audit.lock().unwrap().clone();
    assert!(audit.iter().any(|l| l == "ann remote.frame.download host=files.example bytes=21"), "{audit:?}");
    assert!(audit.iter().all(|l| !l.contains("Report") && !l.contains("the-secret-bytes")), "host and size only: {audit:?}");
    assert_eq!(post(&r, "/frame/download", &answer, &ann, &csrf).0, 403, "a card works once");
}

#[test]
fn a_no_to_the_download_card_saves_nothing_and_says_so() {
    let r = rig("download-no", true);
    r.web.0.lock().unwrap().insert("example.org/".into(), Response { status: 200, content_type: "text/html".into(), body: br#"<html><body><a href="https://files.example/a.zip">z</a></body></html>"#.to_vec(), ..Response::default() });
    r.web.0.lock().unwrap().insert("files.example/a.zip".into(), Response { status: 200, content_type: "application/zip".into(), body: b"PK".to_vec(), ..Response::default() });
    let (_, ann, csrf) = sign_in(&r, "ann", None);
    let o: serde_json::Value = serde_json::from_str(&post(&r, "/frame/open", r#"{"address":"https://example.org/"}"#, &ann, &csrf).2).unwrap();
    let (id, view) = (o["id"].as_str().unwrap().to_string(), o["view"].as_str().unwrap().to_string());
    let go = get(&r, &format!("/frame/view?v={view}"), "").2.split("/frame/go?").nth(1).unwrap().split('"').next().unwrap().replace("&amp;", "&");
    get(&r, &format!("/frame/go?{go}"), "");
    let j: serde_json::Value = serde_json::from_str(&get(&r, &format!("/frame/download?id={id}"), &ann).2).unwrap();
    let card = j["download"]["card"].as_str().unwrap().to_string();
    let (code, _, body) = post(&r, "/frame/download", &format!(r#"{{"id":"{id}","card":"{card}","ok":false}}"#), &ann, &csrf);
    assert_eq!(code, 200, "{body}");
    let done: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(done["saved"].as_bool(), Some(false));
    assert!(done["message"].as_str().unwrap().contains("Nothing was saved"));
    assert!(r.machine.saved.lock().unwrap().is_empty());
}

#[test]
fn the_frame_page_script_asks_before_it_saves_and_names_host_file_and_size() {
    let js = iyakki_remote::frameroutes::APP_JS;
    assert!(js.contains("/frame/download"), "the page asks the core for the card");
    assert!(js.contains("window.confirm") && js.contains("file_name") && js.contains("c.host") && js.contains("c.bytes"), "the person says yes to a card that names host, file and size");
    let ask = js.find("window.confirm(\"Save ").expect("the question starts with Save");
    let answer = js.find("api(\"/frame/download\", { id: current, card:").expect("the answer is sent with the card");
    assert!(ask < answer, "the question comes before the answer is sent");
}
