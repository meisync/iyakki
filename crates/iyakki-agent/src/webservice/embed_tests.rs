//! The API inside another server (`embed.rs`): the desktop's sign-in carried over to `/api/v1/`, and every refusal the pipeline gives.

use super::*;
use crate::webservice::embed::{self, DesktopSession, Embedded};

fn embedded() -> (Embedded, std::path::PathBuf) {
    let dir = crate::testdir::unique("webservice-embed", &format!("{}", std::thread::current().name().unwrap_or("t")));
    std::fs::create_dir_all(&dir).unwrap();
    let accounts = accounts();
    let deps = Arc::new(Deps {
        auth: accounts.clone(),
        audit: accounts,
        store: Arc::new(RunStore::new(&dir.join("runs"))),
        chat: Arc::new(Script { turns: Mutex::new(VecDeque::new()) }),
        tools: Arc::new(FakeSource { executed: Arc::new(Mutex::new(vec![])) }),
        extras: Arc::new(FakeExtras { ready: AtomicBool::new(true), web: Mutex::new((false, 8443)), switched: Default::default(), progs: Default::default(), pscopes: Default::default(), paused: Default::default(), home: Default::default(), tile_status: Default::default(), voice_ret: Default::default(), terminal: Default::default(), mesh: Default::default(), usage: Default::default(), domains: Default::default() }),
        system_prompt: "test".into(),
    });
    (Embedded::new(deps).expect("embedded"), dir)
}

const PEER: &str = "10.1.1.1";

fn go(e: &Embedded, r: Request, s: Option<DesktopSession>) -> (u16, Value) {
    let resp = e.handle(&r, PEER.parse().unwrap(), s);
    (resp.status, serde_json::from_slice(&resp.body).unwrap_or(Value::Null))
}

#[test]
fn only_the_api_prefix_is_the_apis() {
    for p in ["/api/v1", "/api/v1/whoami", "/api/v1/chat/runs/x"] {
        assert!(embed::owns(p), "{p}");
    }
    for p in ["/api/login", "/api/session", "/api/v10/x", "/ui/", "/", "/api/v1x"] {
        assert!(!embed::owns(p), "{p}");
    }
}

#[test]
fn a_desktop_session_signs_the_page_in_once_and_the_token_is_reused() {
    let (e, dir) = embedded();
    let s = DesktopSession { cookie: "cookie-of-ann", user: "ann", csrf: "csrf-value" };
    let (st, v) = go(&e, req("GET", "/api/v1/whoami", None, None), Some(s));
    assert_eq!((st, v["user"].as_str()), (200, Some("ann")), "{v}");
    assert_eq!(e.tokens(), 1);
    for _ in 0..3 {
        assert_eq!(go(&e, req("GET", "/api/v1/whoami", None, None), Some(s)).0, 200);
    }
    assert_eq!(e.tokens(), 1, "one token for the session, not one per request");
    // another session is another token, and the role of the account decides as everywhere else
    let root = DesktopSession { cookie: "cookie-of-root", user: "root", csrf: "csrf-value" };
    assert_eq!(go(&e, req("GET", "/api/v1/admin/status", None, None), Some(root)).0, 200);
    assert_eq!(go(&e, req("GET", "/api/v1/admin/status", None, None), Some(s)).0, 403);
    assert_eq!(e.tokens(), 2);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn without_a_session_or_token_nothing_but_the_public_routes_answers() {
    let (e, dir) = embedded();
    assert_eq!(go(&e, req("GET", "/api/v1/whoami", None, None), None).0, 401);
    assert_eq!(go(&e, req("GET", "/api/v1/chat/runs", None, None), None).0, 401);
    assert_eq!(go(&e, req("GET", "/api/v1/version", None, None), None).0, 200);
    assert_eq!(go(&e, req("GET", "/api/v1/nothing", None, None), None).0, 404);
    // a cloud-only route does not exist on the desktop profile, session or not
    let s = DesktopSession { cookie: "c", user: "ann", csrf: "csrf-value" };
    assert_eq!(go(&e, req("GET", "/api/v1/files?scope=person", None, None), Some(s)).0, 404);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_page_can_still_sign_in_by_itself_and_its_own_token_wins() {
    let (e, dir) = embedded();
    let s = DesktopSession { cookie: "cookie-of-ann", user: "ann", csrf: "csrf-value" };
    // password sign-in over the API, with a desktop session present: the login is the login, no token is made for the session
    let (st, v) = go(&e, req("POST", "/api/v1/login", None, Some(json!({"name": "bob", "password": "bob-password-1"}))), Some(s));
    assert_eq!(st, 200, "{v}");
    assert_eq!(e.tokens(), 1);
    let bob = v["token"].as_str().unwrap().to_string();
    let (st, v) = go(&e, req("GET", "/api/v1/whoami", Some(&bob), None), Some(s));
    assert_eq!((st, v["user"].as_str()), (200, Some("bob")), "the request's own token is used, not the session's");
    // a wrong token is refused, not replaced by the session's
    assert_eq!(go(&e, req("GET", "/api/v1/whoami", Some("iyk_nope"), None), Some(s)).0, 401);
    // a wrong password is refused
    assert_eq!(go(&e, req("POST", "/api/v1/login", None, Some(json!({"name": "bob", "password": "no"}))), None).0, 401);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_cross_site_request_does_not_ride_the_session() {
    let (e, dir) = embedded();
    let s = DesktopSession { cookie: "cookie-of-ann", user: "ann", csrf: "csrf-value" };
    for site in ["cross-site", "same-site"] {
        let mut r = req("GET", "/api/v1/whoami", None, None);
        r.headers.insert("sec-fetch-site".into(), site.into());
        assert_eq!(go(&e, r, Some(s)).0, 401, "{site}");
    }
    let mut r = req("GET", "/api/v1/whoami", None, None);
    r.headers.insert("sec-fetch-site".into(), "same-origin".into());
    assert_eq!(go(&e, r, Some(s)).0, 200);
    // another origin is refused by the pipeline itself
    let mut r = req("GET", "/api/v1/whoami", None, None);
    r.headers.insert("origin".into(), "https://evil.example".into());
    assert_eq!(go(&e, r, Some(s)).0, 403);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn forgetting_a_session_ends_its_token() {
    let (e, dir) = embedded();
    let s = DesktopSession { cookie: "cookie-of-ann", user: "ann", csrf: "csrf-value" };
    assert_eq!(go(&e, req("GET", "/api/v1/whoami", None, None), Some(s)).0, 200);
    assert_eq!(e.tokens(), 1);
    e.forget("cookie-of-ann");
    assert_eq!(e.tokens(), 0);
    // no session any more: nothing is added
    assert_eq!(go(&e, req("GET", "/api/v1/whoami", None, None), None).0, 401);
    // an account that does not exist gets no token that works
    let ghost = DesktopSession { cookie: "c2", user: "ghost", csrf: "csrf-value" };
    assert_eq!(go(&e, req("GET", "/api/v1/whoami", None, None), Some(ghost)).0, 401);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_state_changing_request_on_the_cookie_session_needs_the_csrf_header() {
    let (e, dir) = embedded();
    let s = DesktopSession { cookie: "cookie-of-ann", user: "ann", csrf: "csrf-value" };
    let post = |hdr: Option<&str>| {
        let mut r = req("POST", "/api/v1/logout", None, Some(json!({})));
        if let Some(h) = hdr {
            r.headers.insert("x-csrf".into(), h.into());
        }
        r
    };
    // no header, a wrong header: refused before anything runs; the right header: the request goes through as before
    assert_eq!(go(&e, post(None), Some(s)).0, 403);
    assert_eq!(go(&e, post(Some("not-it")), Some(s)).0, 403);
    assert_eq!(go(&e, post(Some("csrf-value")), Some(s)).0, 200);
    for m in ["PUT", "PATCH", "DELETE"] {
        assert_eq!(go(&e, req(m, "/api/v1/whoami", None, None), Some(s)).0, 403, "{m} without the header");
    }
    // the page learns the value from the cookie session; a request without the session gets nothing
    let (st, v) = go(&e, req("GET", "/api/v1/session-csrf", None, None), Some(s));
    assert_eq!((st, v["csrf"].as_str()), (200, Some("csrf-value")), "{v}");
    assert_ne!(go(&e, req("GET", "/api/v1/session-csrf", None, None), None).0, 200);
    // reading needs no header; a request with its own bearer token is not on the session at all
    assert_eq!(go(&e, req("GET", "/api/v1/whoami", None, None), Some(s)).0, 200);
    assert_ne!(go(&e, req("HEAD", "/api/v1/whoami", None, None), Some(s)).0, 403, "HEAD reads: no header needed");
    let (_, v) = go(&e, req("POST", "/api/v1/login", None, Some(json!({"name": "bob", "password": "bob-password-1"}))), Some(s));
    let bob = v["token"].as_str().unwrap().to_string();
    assert_eq!(go(&e, req("POST", "/api/v1/logout", Some(&bob), Some(json!({}))), Some(s)).0, 200, "a bearer token is no ambient credential");
    let _ = std::fs::remove_dir_all(dir);
}
