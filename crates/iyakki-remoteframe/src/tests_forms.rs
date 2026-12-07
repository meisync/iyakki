//! F-SDK-1751: forms in the frame. Test first: these failed before `forms.rs` existed.
use super::*;
use iyakki_web::{Request, Response};
use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};

/// A web that answers pages and form posts from a table and remembers every request (method, host+path, query, content type, body, cookie).
#[derive(Default)]
struct FormWeb {
    pages: Mutex<HashMap<String, Response>>,
    seen: Mutex<Vec<(String, String, String, String, String)>>,
    reads_only: bool,
}

impl FormWeb {
    fn html(&self, key: &str, body: &str) {
        self.pages.lock().unwrap().insert(key.to_string(), Response { status: 200, content_type: "text/html".into(), body: body.as_bytes().to_vec(), ..Response::default() });
    }
    fn html_cookie(&self, key: &str, body: &str, cookie: &str) {
        self.pages.lock().unwrap().insert(key.to_string(), Response { status: 200, content_type: "text/html".into(), body: body.as_bytes().to_vec(), set_cookies: vec![cookie.into()], ..Response::default() });
    }
    fn seen(&self) -> Vec<(String, String, String, String, String)> {
        self.seen.lock().unwrap().clone()
    }
}

impl Fetch for FormWeb {
    fn get(&self, u: &Url) -> Result<Response, String> {
        self.send(&Request::get(u))
    }
    fn send(&self, r: &Request) -> Result<Response, String> {
        if self.reads_only && r.method != "GET" {
            return Err("this connection can only read pages (GET)".into());
        }
        let key = format!("{}{}", r.url.host, r.url.path);
        self.seen.lock().unwrap().push((r.method.clone(), key.clone(), r.url.query.clone().unwrap_or_default(), String::from_utf8_lossy(&r.body).into(), r.cookie.clone()));
        self.pages.lock().unwrap().get(&key).cloned().ok_or_else(|| format!("no such page {key}"))
    }
}

struct Env {
    allowed: Mutex<HashSet<String>>,
    audit: Mutex<Vec<String>>,
    clock: AtomicU64,
}

impl FrameEnv for Env {
    fn host_allowed(&self, host: &str) -> bool {
        self.allowed.lock().unwrap().contains(host)
    }
    fn resolve(&self, _host: &str) -> Vec<IpAddr> {
        Vec::new()
    }
    fn audit(&self, who: &str, action: &str, detail: &str) {
        self.audit.lock().unwrap().push(format!("{who} {action} {detail}"));
    }
    fn now_ms(&self) -> u64 {
        self.clock.fetch_add(1, Ordering::SeqCst)
    }
}

fn rig_with(web: FormWeb) -> (RemoteFrame, Arc<FormWeb>, Arc<Env>) {
    let web = Arc::new(web);
    let env = Arc::new(Env { allowed: Mutex::default(), audit: Mutex::default(), clock: AtomicU64::new(1_000) });
    (RemoteFrame::new(web.clone(), env.clone()), web, env)
}

fn rig() -> (RemoteFrame, Arc<FormWeb>, Arc<Env>) {
    rig_with(FormWeb::default())
}

const LOGIN: &str = r#"<html><head><title>Sign in</title></head><body><h1>Sign in</h1>
<form action="/session" method="post"><input type="hidden" name="csrf" value="tok-777"><label>Email <input type="text" name="email" value="you@example.org"></label>
<label>Password <input type="password" name="pw"></label><input type="checkbox" name="remember" value="yes"><input type="submit" value="Go"></form>
<form action="https://other.example/search" method="get"><input type="text" name="q"></form></body></html>"#;

fn open_login(f: &RemoteFrame, web: &FormWeb) -> (Opened, FormInfo) {
    web.html("example.org/login", LOGIN);
    web.html("example.org/session", "<html><head><title>Welcome back</title></head><body><p>Signed in.</p></body></html>");
    let o = f.open("ann", "https://example.org/login").unwrap();
    let form = f.forms("ann", &o.id).unwrap().into_iter().find(|x| x.method == "POST").unwrap();
    (o, form)
}

fn vals(p: &[(&str, &str)]) -> Vec<(String, String)> {
    p.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
}

#[test]
fn a_form_is_listed_with_its_field_names_and_never_with_a_password_or_hidden_value() {
    let (f, web, _) = rig();
    let (o, form) = open_login(&f, &web);
    assert_eq!(f.forms("ann", &o.id).unwrap().len(), 2);
    assert_eq!(form.action_host, "example.org");
    let names: Vec<_> = form.fields.iter().map(|x| (x.name.as_str(), x.kind.as_str())).collect();
    assert_eq!(names, vec![("email", "text"), ("pw", "password"), ("remember", "checkbox")], "hidden fields are not for the person; submit buttons are not fields");
    assert!(form.has_password);
    assert_eq!(form.fields[0].value.as_deref(), Some("you@example.org"));
    assert!(form.fields[1].value.is_none(), "a password has no shown value");
    let json = serde_json::to_string(&form).unwrap();
    assert!(!json.contains("tok-777"), "a hidden value stays in the core: {json}");
    assert!(o.page.html.contains("form"), "the page tells the person where its forms are");
    assert!(!o.page.html.contains("<form") && !o.page.html.contains("<input"), "the document itself still carries no form: {}", o.page.html);
    assert!(f.forms("bob", &o.id).is_err(), "another person's frame is not reachable");
}

#[test]
fn a_card_asks_first_and_nothing_is_sent_until_the_person_says_yes() {
    let (f, web, env) = rig();
    let (o, form) = open_login(&f, &web);
    let card = f.submit_card("ann", &o.id, &form.id, &vals(&[("email", "me@example.org"), ("pw", "hunter2-secret")])).unwrap();
    assert_eq!((card.host.as_str(), card.page_host.as_str(), card.method.as_str()), ("example.org", "example.org", "POST"));
    assert!(card.has_password && card.login);
    assert_eq!(card.fields, vec!["email".to_string(), "pw".to_string()], "names only, in page order");
    assert!(!serde_json::to_string(&card).unwrap().contains("hunter2"), "the card carries no value");
    assert_eq!(web.seen().len(), 1, "only the page itself was fetched");
    assert!(!env.audit.lock().unwrap().iter().any(|l| l.contains("hunter2") || l.contains("me@example.org")));
}

#[test]
fn a_yes_posts_the_typed_values_and_the_hidden_ones_through_the_frame_and_shows_the_answer() {
    let (f, web, env) = rig();
    let (o, form) = open_login(&f, &web);
    let card = f.submit_card("ann", &o.id, &form.id, &vals(&[("email", "me@example.org"), ("pw", "hunter2-secret"), ("remember", "on")])).unwrap();
    let page = f.submit("ann", &o.id, &card.card, true).unwrap();
    assert_eq!(page.title, "Welcome back");
    assert!(page.html.contains("Signed in."));
    let posted = web.seen().into_iter().find(|s| s.0 == "POST").expect("a POST was sent");
    assert_eq!(posted.1, "example.org/session");
    assert_eq!(posted.3, "csrf=tok-777&email=me%40example.org&pw=hunter2-secret&remember=yes");
    assert_eq!(f.forms("ann", &o.id).unwrap().len(), 0, "the answer page has no forms");
    let audit = env.audit.lock().unwrap().join("\n");
    assert!(audit.contains("ann remote.frame.submit host=example.org method=POST fields=email,pw,remember login=yes"), "{audit}");
    assert!(!audit.contains("hunter2") && !audit.contains("me@example.org") && !audit.contains("tok-777"), "no value in any audit line: {audit}");
    assert_eq!(f.submit("ann", &o.id, &card.card, true).unwrap_err().code, "frame_bad_token", "a card works once");
}

#[test]
fn a_no_sends_nothing_and_spends_the_card() {
    let (f, web, env) = rig();
    let (o, form) = open_login(&f, &web);
    let card = f.submit_card("ann", &o.id, &form.id, &vals(&[("pw", "x")])).unwrap();
    assert!(f.submit("ann", &o.id, &card.card, false).is_err(), "declined is an answer in words, not a page");
    assert!(web.seen().iter().all(|s| s.0 == "GET"));
    assert!(env.audit.lock().unwrap().iter().any(|l| l.contains("remote.frame.submit.declined host=example.org")));
    assert_eq!(f.submit("ann", &o.id, &card.card, true).unwrap_err().code, "frame_bad_token");
}

#[test]
fn a_name_the_form_does_not_have_a_file_field_and_a_private_target_are_refused_before_any_card() {
    let (f, web, _) = rig();
    let (o, form) = open_login(&f, &web);
    assert_eq!(f.submit_card("ann", &o.id, &form.id, &vals(&[("nope", "1")])).unwrap_err().code, "frame_bad_form");
    assert_eq!(f.submit_card("ann", &o.id, "made-up", &vals(&[])).unwrap_err().code, "frame_bad_form");
    web.html("example.org/up", r#"<form action="/u" method="post" enctype="multipart/form-data"><input type="file" name="f"><input type="text" name="t"></form>"#);
    let u = f.open("ann", "https://example.org/up").unwrap();
    let fid = f.forms("ann", &u.id).unwrap()[0].id.clone();
    assert_eq!(f.submit_card("ann", &u.id, &fid, &vals(&[("t", "x")])).unwrap_err().code, "frame_bad_form", "a file goes on the screen picture, not through a frame");
    web.html("example.org/priv", r#"<form action="http://192.168.1.9/x" method="post"><input type="text" name="t"></form>"#);
    let p = f.open("ann", "https://example.org/priv").unwrap();
    let pid = f.forms("ann", &p.id).unwrap()[0].id.clone();
    assert_eq!(f.submit_card("ann", &p.id, &pid, &vals(&[("t", "x")])).unwrap_err().code, "frame_private_host");
}

#[test]
fn a_get_form_goes_to_the_query_and_another_host_is_named_on_the_card() {
    let (f, web, _) = rig();
    let (o, _) = open_login(&f, &web);
    let search = f.forms("ann", &o.id).unwrap().into_iter().find(|x| x.method == "GET").unwrap();
    web.html("other.example/search", "<html><head><title>Results</title></head><body>found</body></html>");
    let card = f.submit_card("ann", &o.id, &search.id, &vals(&[("q", "a b&c")])).unwrap();
    assert_eq!((card.host.as_str(), card.page_host.as_str(), card.method.as_str()), ("other.example", "example.org", "GET"));
    assert!(!card.login);
    f.submit("ann", &o.id, &card.card, true).unwrap();
    let s = web.seen().into_iter().find(|s| s.1 == "other.example/search").unwrap();
    assert_eq!((s.0.as_str(), s.2.as_str()), ("GET", "q=a+b%26c"));
}

#[test]
fn the_session_cookie_of_a_login_comes_back_on_the_next_page_of_the_same_frame_only() {
    let (f, web, _) = rig();
    let (o, form) = open_login(&f, &web);
    web.html_cookie("example.org/session", r#"<html><head><title>In</title></head><body><a href="/inbox">inbox</a></body></html>"#, "sid=abc123; Path=/");
    web.html("example.org/inbox", "<html><head><title>Inbox</title></head><body>mail</body></html>");
    let card = f.submit_card("ann", &o.id, &form.id, &vals(&[("pw", "x")])).unwrap();
    let page = f.submit("ann", &o.id, &card.card, true).unwrap();
    let t = page.html.split("&amp;t=").nth(1).unwrap().split('"').next().unwrap().to_string();
    f.go(&o.view, &t).unwrap();
    let inbox = web.seen().into_iter().find(|s| s.1 == "example.org/inbox").unwrap();
    assert_eq!(inbox.4, "sid=abc123");
    let other = f.open("ann", "https://example.org/inbox").unwrap();
    let again = web.seen().into_iter().filter(|s| s.1 == "example.org/inbox").last().unwrap();
    assert_eq!(again.4, "", "a second frame does not share the first one's cookies: {}", other.id);
}

#[test]
fn a_transport_that_only_reads_says_so_in_words() {
    let (f, web, _) = rig_with(FormWeb { reads_only: true, ..FormWeb::default() });
    let (o, form) = open_login(&f, &web);
    let card = f.submit_card("ann", &o.id, &form.id, &vals(&[("pw", "x")])).unwrap();
    let e = f.submit("ann", &o.id, &card.card, true).unwrap_err();
    assert_eq!(e.code, "frame_fetch_failed");
    assert!(e.message.contains("only read pages"), "{}", e.message);
}

// ---- F-SDK-9998: the form post and the cookie-carrying request use the pinned connection ----------------------------------------------

/// A transport that can pin any request and refuses every unpinned one; it hands out a cookie with the login page.
#[derive(Default)]
struct PinForm {
    seen: Mutex<Vec<(String, String, IpAddr, String)>>,
    unpinned: Mutex<usize>,
}

impl Fetch for PinForm {
    fn get(&self, _u: &Url) -> Result<Response, String> {
        *self.unpinned.lock().unwrap() += 1;
        Err("unpinned get".into())
    }
    fn send(&self, _r: &Request) -> Result<Response, String> {
        *self.unpinned.lock().unwrap() += 1;
        Err("unpinned send".into())
    }
    fn get_pinned(&self, u: &Url, addr: IpAddr) -> Result<Response, String> {
        self.send_pinned(&Request::get(u), addr)
    }
    fn send_pinned(&self, r: &Request, addr: IpAddr) -> Result<Response, String> {
        self.seen.lock().unwrap().push((r.method.clone(), format!("{}{}", r.url.host, r.url.path), addr, r.cookie.clone()));
        match r.url.path.as_str() {
            "/login" => Ok(Response { status: 200, content_type: "text/html".into(), body: LOGIN.as_bytes().to_vec(), set_cookies: vec!["sid=abc; Path=/".into()], ..Response::default() }),
            "/session" => Ok(Response { status: 200, content_type: "text/html".into(), body: b"<html><head><title>Welcome back</title></head><body><p>Signed in.</p></body></html>".to_vec(), ..Response::default() }),
            _ => Err("no such page".into()),
        }
    }
}

struct PublicEnv;
impl FrameEnv for PublicEnv {
    fn host_allowed(&self, _: &str) -> bool {
        false
    }
    fn resolve(&self, _: &str) -> Vec<IpAddr> {
        vec!["93.184.216.34".parse().unwrap()]
    }
    fn audit(&self, _: &str, _: &str, _: &str) {}
    fn now_ms(&self) -> u64 {
        1_000
    }
}

#[test]
fn a_form_post_and_a_cookie_carrying_request_go_to_the_address_that_was_checked() {
    let web = Arc::new(PinForm::default());
    let f = RemoteFrame::new(web.clone(), Arc::new(PublicEnv));
    let o = f.open("ann", "https://example.org/login").unwrap();
    let form = f.forms("ann", &o.id).unwrap().into_iter().find(|x| x.method == "POST").unwrap();
    let card = f.submit_card("ann", &o.id, &form.id, &vals(&[("email", "me@example.org"), ("pw", "hunter2-secret")])).unwrap();
    let page = f.submit("ann", &o.id, &card.card, true).unwrap();
    assert_eq!(page.title, "Welcome back");
    let public: IpAddr = "93.184.216.34".parse().unwrap();
    let seen = web.seen.lock().unwrap().clone();
    let post = seen.iter().find(|s| s.0 == "POST").expect("the post was sent");
    assert_eq!((post.1.as_str(), post.2), ("example.org/session", public));
    assert_eq!(post.3, "sid=abc", "the frame's own cookie travelled on the pinned connection");
    assert!(seen.iter().all(|s| s.2 == public));
    assert_eq!(*web.unpinned.lock().unwrap(), 0, "nothing went through an unpinned send");
}
