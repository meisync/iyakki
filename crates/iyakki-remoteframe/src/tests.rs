use super::*;
use iyakki_web::Response;
use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};

/// A web that answers from a table, keyed by `host` + path, and remembers what was asked.
#[derive(Default)]
struct Web {
    pages: Mutex<HashMap<String, Response>>,
    asked: Mutex<Vec<String>>,
}

impl Web {
    fn put(&self, key: &str, status: u16, ct: &str, body: &[u8]) {
        self.pages.lock().unwrap().insert(key.to_string(), Response { status, content_type: ct.into(), body: body.to_vec(), ..Response::default() });
    }
    fn html(&self, key: &str, body: &str) {
        self.put(key, 200, "text/html; charset=utf-8", body.as_bytes());
    }
    fn redirect(&self, key: &str, to: &str) {
        self.pages.lock().unwrap().insert(key.to_string(), Response { status: 302, location: Some(to.into()), ..Response::default() });
    }
    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
}

impl Fetch for Web {
    fn get(&self, u: &Url) -> Result<Response, String> {
        let key = format!("{}{}", u.host, u.path);
        self.asked.lock().unwrap().push(key.clone());
        self.pages.lock().unwrap().get(&key).cloned().ok_or_else(|| format!("no such page {key}"))
    }
}

struct Env {
    allowed: Mutex<HashSet<String>>,
    resolves: Mutex<HashMap<String, Vec<IpAddr>>>,
    audit: Mutex<Vec<String>>,
    clock: AtomicU64,
}

impl FrameEnv for Env {
    fn host_allowed(&self, host: &str) -> bool {
        self.allowed.lock().unwrap().contains(host)
    }
    fn resolve(&self, host: &str) -> Vec<IpAddr> {
        self.resolves.lock().unwrap().get(host).cloned().unwrap_or_default()
    }
    fn audit(&self, who: &str, action: &str, detail: &str) {
        self.audit.lock().unwrap().push(format!("{who} {action} {detail}"));
    }
    fn now_ms(&self) -> u64 {
        self.clock.load(Ordering::SeqCst)
    }
}

fn rig() -> (RemoteFrame, Arc<Web>, Arc<Env>) {
    let web = Arc::new(Web::default());
    let env = Arc::new(Env { allowed: Mutex::default(), resolves: Mutex::default(), audit: Mutex::default(), clock: AtomicU64::new(1_000) });
    (RemoteFrame::new(web.clone(), env.clone()), web, env)
}

const PAGE: &str = r##"<html><head><title>Hello <b>there</b></title><style>body{background:red}</style><script>alert(1)</script></head>
<body onload="steal()"><h1>Heading</h1><p>Text with <a href="https://other.example/next?x=1#frag" onclick="evil()">a link</a> and <a href="javascript:alert(2)">bad</a> and
<a href="#sec">anchor</a>. <img src="/pic.png" alt="a picture" onerror="evil()"><img src="data:image/png;base64,AAAA" alt="inline"></p>
<p style="color:red">Plain "quotes" &amp; <i>italic</i></p><script src="https://tracker.example/t.js"></script><iframe src="https://x.example/"></iframe></body></html>"##;

#[test]
fn a_page_becomes_script_free_html_with_no_address_that_leaves_this_machine() {
    let (f, web, _) = rig();
    web.html("example.org/", PAGE);
    let o = f.open("ann", "https://example.org/").unwrap();
    let h = f.page("ann", &o.id).unwrap().html;
    for bad in ["<script", "onclick", "onerror", "onload", "alert(1)", "javascript:", "tracker.example", "other.example", "x.example", "<iframe", "style=\"", "<style", "background:red"] {
        assert!(!h.contains(bad), "{bad} must not be in the frame page:\n{h}");
    }
    assert!(h.contains("<h1>Heading</h1>"), "{h}");
    assert!(h.contains("href=\"/frame/go?v=") && h.contains(&o.view), "links are the frame's own, with the view token filled: {h}");
    assert!(h.contains("src=\"/frame/img?v="), "pictures are re-served: {h}");
    assert!(h.contains("href=\"#sec\""), "an anchor inside the page stays");
    assert!(h.contains("[picture: inline]"), "a data picture is not passed on, its words are: {h}");
    assert!(h.contains("<i>italic</i>") && h.contains("&quot;quotes&quot; &amp;"), "{h}");
    assert!(h.contains("href=\"/frame/style.css\""), "the one style sheet is ours");
    assert_eq!(o.page.title, "Hello <b>there</b>", "the title is text, shown escaped");
    assert!(o.page.html.contains("&lt;b&gt;there&lt;/b&gt;"));
    assert_eq!(o.page.address, "https://example.org/");
}

#[test]
fn text_from_the_page_cannot_break_out_of_the_document() {
    let (f, web, _) = rig();
    web.html("example.org/", r#"<html><head><title>"><script>x()</script></title></head><body><p>&lt;script&gt;boom()&lt;/script&gt; "><img src=x onerror=1></p><pre>&lt;/pre&gt;&lt;script&gt;</pre></body></html>"#);
    let o = f.open("ann", "example.org").unwrap();
    assert!(!o.page.html.contains("<script"), "{}", o.page.html);
    assert!(o.page.html.contains("&lt;script&gt;boom()"), "{}", o.page.html);
    assert!(!o.page.html.contains("onerror=1\">") || o.page.html.contains("&gt;"), "{}", o.page.html);
    assert!(o.page.title.contains("script") && !o.page.html.contains("<title>\"><script>"), "the title is escaped too");
}

#[test]
fn a_link_works_once_and_goes_through_the_frame_not_the_browser() {
    let (f, web, env) = rig();
    web.html("example.org/", r#"<html><body><a href="/next?a=1#top">next</a></body></html>"#);
    web.html("example.org/next", "<html><head><title>Next</title></head><body><p>second</p></body></html>");
    let o = f.open("ann", "https://example.org/").unwrap();
    let h = f.page("ann", &o.id).unwrap().html;
    let t = h.split("&amp;t=").nth(1).unwrap().split('"').next().unwrap().to_string();
    f.go(&o.view, &t).unwrap();
    assert_eq!(web.asked(), vec!["example.org/", "example.org/next"], "the frame fetched, the browser did not");
    let p = f.page("ann", &o.id).unwrap();
    assert!(p.html.contains("second") && p.title == "Next");
    assert_eq!(f.go(&o.view, &t).unwrap_err().code, "frame_bad_token", "a link token works once");
    assert!(env.audit.lock().unwrap().iter().any(|l| l.starts_with("ann remote.frame.act host=example.org bytes=")));
}

#[test]
fn private_and_local_addresses_are_refused_without_a_fetch_and_the_refusal_is_audited() {
    let (f, web, env) = rig();
    for a in ["http://127.0.0.1/", "http://localhost/x", "https://192.168.1.5/", "http://10.0.0.1:8080/", "http://0x7f.1/", "http://2130706433/", "http://printer.local/", "http://nas/", "http://169.254.169.254/latest", "http://100.64.0.1/", "http://0.0.0.0/"] {
        let e = f.open("ann", a).unwrap_err();
        assert_eq!(e.code, "frame_private_host", "{a}: {e}");
    }
    // the page engine reads no IPv6 literal at all, so those are refused as bad addresses: also never fetched
    for a in ["http://[::1]/", "http://[::ffff:127.0.0.1]/"] {
        assert_eq!(f.open("ann", a).unwrap_err().code, "frame_bad_address", "{a}");
    }
    assert!(web.asked().is_empty(), "nothing was fetched: {:?}", web.asked());
    assert!(env.audit.lock().unwrap().iter().any(|l| l == "ann remote.frame.refused host=127.0.0.1 reason=private"), "{:?}", env.audit.lock().unwrap());
    assert!(f.status("ann").frames.is_empty(), "a refused frame is not kept");
}

#[test]
fn a_public_name_that_resolves_to_a_private_address_is_refused_and_so_is_a_redirect_into_the_network() {
    let (f, web, env) = rig();
    env.resolves.lock().unwrap().insert("rebind.example".into(), vec!["10.1.2.3".parse().unwrap()]);
    web.html("rebind.example/", "<p>x</p>");
    assert_eq!(f.open("ann", "https://rebind.example/").unwrap_err().code, "frame_private_host");
    web.redirect("example.org/go", "http://127.0.0.1:9100/metrics");
    assert_eq!(f.open("ann", "https://example.org/go").unwrap_err().code, "frame_private_host", "every hop is judged again");
    assert_eq!(web.asked(), vec!["example.org/go"], "the second hop was never asked");
}

#[test]
fn an_administrator_allowed_host_is_fetched_and_only_that_host() {
    let (f, web, env) = rig();
    web.html("192.168.1.5/", "<html><body><p>router page</p></body></html>");
    web.html("192.168.1.6/", "<html><body><p>other</p></body></html>");
    env.allowed.lock().unwrap().insert("192.168.1.5".into());
    assert!(f.open("ann", "http://192.168.1.5/").unwrap().page.html.contains("router page"));
    assert_eq!(f.open("ann", "http://192.168.1.6/").unwrap_err().code, "frame_private_host");
}

#[test]
fn another_account_cannot_read_act_on_or_close_a_frame_and_does_not_see_it_listed() {
    let (f, web, _) = rig();
    web.html("example.org/", r#"<html><body><a href="/n">n</a></body></html>"#);
    web.html("example.org/n", "<p>n</p>");
    let o = f.open("ann", "https://example.org/").unwrap();
    assert_eq!(f.page("bob", &o.id).unwrap_err().code, "frame_unknown");
    assert_eq!(f.act("bob", &o.id, "x").unwrap_err().code, "frame_unknown");
    assert_eq!(f.close("bob", &o.id).unwrap_err().code, "frame_unknown");
    assert!(f.status("bob").frames.is_empty());
    assert_eq!(f.status("ann").frames.len(), 1);
    assert_eq!(f.view("not-a-token").unwrap_err().code, "frame_bad_token");
    assert_eq!(f.view("").unwrap_err().code, "frame_bad_token", "an empty token matches nothing");
    // the frame id is not the view token: it does not open the document
    assert_eq!(f.view(&o.id).unwrap_err().code, "frame_bad_token");
    f.close("ann", &o.id).unwrap();
    assert_eq!(f.view(&o.view).unwrap_err().code, "frame_bad_token", "a closed frame's view token is dead");
}

#[test]
fn eight_frames_per_person_idle_close_after_ten_minutes_and_a_rate_limit() {
    let (f, web, env) = rig();
    web.html("example.org/", "<p>x</p>");
    let mut ids = Vec::new();
    for _ in 0..MAX_FRAMES_PER_PERSON {
        ids.push(f.open("ann", "https://example.org/").unwrap().id);
    }
    assert_eq!(f.open("ann", "https://example.org/").unwrap_err().code, "frame_too_many");
    assert!(f.open("bob", "https://example.org/").is_ok(), "the cap is per person");
    f.close("ann", &ids[0]).unwrap();
    assert!(f.open("ann", "https://example.org/").is_ok());
    env.clock.fetch_add(IDLE_MS + 1, Ordering::SeqCst);
    assert!(f.status("ann").frames.is_empty(), "idle frames are closed");
    assert!(env.audit.lock().unwrap().iter().any(|l| l == "ann remote.frame.close idle"));
    // the rate: 30 fetches a minute, counting the ones above (10 so far for ann a minute ago: they have aged out)
    let mut n = 0;
    let err = loop {
        match f.open("cy", "https://example.org/") {
            Ok(o) => {
                n += 1;
                f.close("cy", &o.id).unwrap();
            }
            Err(e) => break e,
        }
    };
    assert_eq!((n, err.code), (FETCHES_PER_MINUTE, "frame_rate"));
    env.clock.fetch_add(61_000, Ordering::SeqCst);
    assert!(f.open("cy", "https://example.org/").is_ok(), "a minute later it works again");
}

#[test]
fn a_page_over_the_limit_is_cut_and_says_so() {
    let (f, web, _) = rig();
    let f = f.with_page_budget(20_000);
    let big: String = (0..2_000).map(|i| format!("<p>paragraph number {i} with some words in it</p>")).collect();
    web.html("example.org/", &format!("<html><body>{big}</body></html>"));
    let o = f.open("ann", "https://example.org/").unwrap();
    assert!(o.page.html.len() < 20_000 + 2_000, "{}", o.page.html.len());
    assert!(o.page.notes.iter().any(|n| n.contains("cut")), "{:?}", o.page.notes);
}

/// A PNG of one colour, `w` by `h`.
fn test_png(w: u32, h: u32) -> Vec<u8> {
    let mut pm = tiny_skia::Pixmap::new(w, h).unwrap();
    pm.fill(tiny_skia::Color::from_rgba8(200, 30, 60, 255));
    pm.encode_png().unwrap()
}

/// The width and height a PNG says (its first chunk).
fn png_size(b: &[u8]) -> (u32, u32) {
    (u32::from_be_bytes(b[16..20].try_into().unwrap()), u32::from_be_bytes(b[20..24].try_into().unwrap()))
}

#[test]
fn a_picture_is_drawn_again_by_the_core_made_smaller_when_large_and_nothing_of_the_file_is_passed_on() {
    // larger than a side may be: made smaller, the aspect kept
    let (w, h, png) = pic::reencode(&test_png(3200, 800)).unwrap();
    assert_eq!((w, h), (pic::MAX_SIDE, 400));
    assert_eq!(png_size(&png), (1600, 400));
    let (w, h, _) = pic::reencode(&test_png(500, 2400)).unwrap();
    assert_eq!((w, h), (333, pic::MAX_SIDE));
    // a small one keeps its size, and a payload after the picture is gone
    let mut with_tail = test_png(6, 6);
    with_tail.extend_from_slice(b"<script>alert(1)</script>");
    let (_, _, again) = pic::reencode(&with_tail).unwrap();
    assert!(!again.windows(8).any(|w| w == b"<script>"), "the bytes after the picture are not passed on");
    assert_eq!(png_size(&again), (6, 6));
    // the colour survives the shrink
    let (_, _, small) = pic::reencode(&test_png(3200, 800)).unwrap();
    let pm = tiny_skia::Pixmap::decode_png(&small).unwrap();
    let p = pm.pixel(10, 10).unwrap();
    assert_eq!((p.red(), p.green(), p.blue(), p.alpha()), (200, 30, 60, 255));
    // not a picture: refused, never passed through
    assert!(pic::reencode(b"\x89PNG\r\n\x1a\nrest").is_err());
    assert!(pic::reencode(b"GIF89a-not-really").is_err());
    assert!(pic::reencode(&[0xff, 0xd8, 0xff, 0x00]).is_err());
}

#[test]
fn a_picture_that_is_not_a_real_one_is_refused_by_the_frame_though_its_first_bytes_look_right() {
    let (f, web, _) = rig();
    web.html("example.org/", r#"<html><body><img src="/z.png"></body></html>"#);
    web.put("example.org/z.png", 200, "image/png", b"\x89PNG\r\n\x1a\nrest");
    let o = f.open("ann", "https://example.org/").unwrap();
    let h = f.page("ann", &o.id).unwrap().html;
    let t = h.split("&amp;t=").nth(1).unwrap().split('"').next().unwrap().to_string();
    assert_eq!(f.image(&o.view, &t).unwrap_err().code, "frame_not_a_page");
}

#[test]
fn pictures_are_fetched_by_the_frame_checked_by_their_first_bytes_and_limited() {
    let (f, web, _) = rig();
    web.html("example.org/", r#"<html><body><img src="/a.png"><img src="/b.svg"><img src="/c.png"><img src="/big.png"></body></html>"#);
    web.put("example.org/a.png", 200, "image/png", &test_png(4, 3));
    web.put("example.org/b.svg", 200, "image/svg+xml", b"<svg onload=alert(1)></svg>");
    web.put("example.org/c.png", 200, "image/png", b"<html>not a picture</html>");
    web.put("example.org/big.png", 200, "image/png", &[&b"\x89PNG"[..], &vec![0u8; MAX_IMAGE_BYTES + 1]].concat());
    let o = f.open("ann", "https://example.org/").unwrap();
    let h = f.page("ann", &o.id).unwrap().html;
    let toks: Vec<String> = h.split("/frame/img?v=").skip(1).map(|r| r.split("&amp;t=").nth(1).unwrap().split('"').next().unwrap().to_string()).collect();
    assert_eq!(toks.len(), 4);
    let (kind, bytes) = f.image(&o.view, &toks[0]).unwrap();
    assert_eq!(kind, "image/png");
    assert_eq!(png_size(&bytes), (4, 3), "drawn again at its own size");
    assert_eq!(f.image(&o.view, &toks[1]).unwrap_err().code, "frame_not_a_page", "an SVG can carry script and is never re-served");
    assert_eq!(f.image(&o.view, &toks[2]).unwrap_err().code, "frame_not_a_page", "the header is not trusted, the bytes are");
    assert!(f.image(&o.view, &toks[3]).unwrap_err().message.contains("1.5 MB"));
    assert_eq!(f.image(&o.view, "guess").unwrap_err().code, "frame_bad_token");
    // a picture token of one frame does not work with another frame's view token
    let o2 = f.open("bob", "https://example.org/").unwrap();
    assert_eq!(f.image(&o2.view, &toks[0]).unwrap_err().code, "frame_bad_token");
}

#[test]
fn a_picture_on_a_private_host_is_refused_too() {
    let (f, web, _) = rig();
    web.html("example.org/", r#"<html><body><img src="http://127.0.0.1:9000/secret.png"></body></html>"#);
    web.put("127.0.0.1/secret.png", 200, "image/png", b"\x89PNGxx");
    let o = f.open("ann", "https://example.org/").unwrap();
    let h = f.page("ann", &o.id).unwrap().html;
    let t = h.split("&amp;t=").nth(1).unwrap().split('"').next().unwrap().to_string();
    assert_eq!(f.image(&o.view, &t).unwrap_err().code, "frame_private_host");
    assert!(!web.asked().iter().any(|k| k.starts_with("127.0.0.1")));
}

#[test]
fn audit_lines_hold_names_only() {
    let (f, web, env) = rig();
    web.html("example.org/secret/path", "<p>page text that must not be logged</p>");
    f.open("ann", "https://example.org/secret/path?token=abc123#frag").unwrap();
    let lines = env.audit.lock().unwrap().clone();
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].starts_with("ann remote.frame.open host=example.org bytes="), "{}", lines[0]);
    for l in &lines {
        for secret in ["secret", "path", "abc123", "frag", "page text"] {
            assert!(!l.contains(secret), "{secret} in {l}");
        }
    }
}

#[test]
fn a_file_an_error_status_a_bad_address_and_a_failed_fetch_each_have_their_own_code() {
    let (f, web, _) = rig();
    web.put("example.org/f.zip", 200, "application/zip", b"PK\x03\x04");
    web.put("example.org/gone", 404, "text/html", b"<p>gone</p>");
    for (a, code) in [("https://example.org/f.zip", "frame_not_a_page"), ("https://example.org/gone", "frame_http_status"), ("javascript:alert(1)", "frame_bad_address"), ("file:///etc/passwd", "frame_bad_address"), ("ftp://example.org/", "frame_bad_address"), ("https://nothing.example/", "frame_fetch_failed"), ("", "frame_bad_address")] {
        assert_eq!(f.open("ann", a).unwrap_err().code, code, "{a}");
    }
    for c in CODES {
        assert!(c.starts_with("frame_"));
    }
}

#[test]
fn a_page_that_needs_scripts_or_forms_says_so_and_points_to_the_screen_picture() {
    let (f, web, _) = rig();
    web.html("app.example/", r#"<html><body><div id="root"></div><script src="/app.js"></script></body></html>"#);
    web.html("form.example/", r#"<html><body><form action="/login" method="post"><input name="u" type="text"><input type="password" name="p"><input type="submit" value="Go"></form></body></html>"#);
    let a = f.open("ann", "https://app.example/").unwrap();
    assert!(a.page.notes.iter().any(|n| n.contains("needs scripts") && n.contains("screen picture")), "{:?}", a.page.notes);
    let b = f.open("ann", "https://form.example/").unwrap();
    assert!(b.page.notes.iter().any(|n| n.contains("form")), "{:?}", b.page.notes);
    assert!(!b.page.html.contains("<form") && !b.page.html.contains("<input") && !b.page.html.contains("login"), "{}", b.page.html);
}

#[test]
fn the_policies_run_nothing_and_allow_nothing_but_our_own_files() {
    for p in [CSP_DOCUMENT, CSP_SHELL] {
        assert!(p.starts_with("default-src 'none'"), "{p}");
        assert!(!p.contains("unsafe-inline") && !p.contains("unsafe-eval") && !p.contains('*') && !p.contains("http"), "{p}");
    }
    assert!(!CSP_DOCUMENT.contains("script-src") && CSP_DOCUMENT.contains("sandbox") && CSP_DOCUMENT.contains("frame-ancestors 'self'"));
    assert!(CSP_DOCUMENT.contains("img-src 'self'") && CSP_DOCUMENT.contains("form-action 'none'") && CSP_DOCUMENT.contains("base-uri 'none'"));
    assert!(CSP_SHELL.contains("script-src 'self'") && CSP_SHELL.contains("frame-ancestors 'none'"));
}

#[test]
fn the_address_rules_know_the_odd_spellings() {
    use crate::addr::*;
    for h in ["127.0.0.1", "[::1]", "::1", "0x7f.0.0.1", "2130706433", "017700000001", "10.2.3.4", "172.16.0.1", "172.31.255.255", "192.168.0.1", "169.254.1.1", "fc00::1", "fe80::1", "localhost", "foo.localhost", "box.local", "router", "nas.lan", "x.internal", "[::ffff:10.0.0.1]"] {
        assert!(looks_private(h), "{h}");
    }
    for h in ["example.org", "8.8.8.8", "172.32.0.1", "1.1.1.1", "[2606:4700::1111]", "sub.example.co.uk"] {
        assert!(!looks_private(h), "{h}");
    }
}

#[test]
fn the_allowed_host_list_takes_names_only_keeps_at_most_64_and_survives_a_reopen() {
    let d = std::path::PathBuf::from("/tmp").join(format!("iyk-rf-hosts-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let h = AllowedHosts::new(&d);
    assert_eq!(h.allow(" NAS.Local. ").unwrap(), "nas.local");
    for bad in ["", "a b", "http://x/", "*.local", "x/y", "x?y"] {
        assert!(h.allow(bad).is_err(), "{bad}");
    }
    assert!(AllowedHosts::new(&d).contains("nas.local"));
    assert!(!h.contains("nas2.local"));
    assert!(h.forget("nas.local").unwrap() && !h.forget("nas.local").unwrap());
    for i in 0..hosts::MAX_HOSTS {
        h.allow(&format!("h{i}.local")).unwrap();
    }
    assert!(h.allow("one-more.local").unwrap_err().contains("64"));
    let _ = std::fs::remove_dir_all(&d);
}

// ---- F-SDK-6500: the connection goes to the address that was checked (DNS rebinding) ------------------------------------------------

/// A transport that can connect to a chosen address (`get_pinned`), keeps what it was asked and refuses a plain `get`: a frame that still
/// lets the transport resolve the name again would fail the test.
#[derive(Default)]
struct PinWeb {
    pages: Mutex<HashMap<String, Response>>,
    pinned: Mutex<Vec<(String, IpAddr)>>,
    plain: Mutex<Vec<String>>,
}

impl Fetch for PinWeb {
    fn get(&self, u: &Url) -> Result<Response, String> {
        self.plain.lock().unwrap().push(u.host.clone());
        Err("a plain get: the transport would resolve the name itself".into())
    }
    fn get_pinned(&self, u: &Url, addr: IpAddr) -> Result<Response, String> {
        self.pinned.lock().unwrap().push((u.host.clone(), addr));
        self.pages.lock().unwrap().get(&format!("{}{}", u.host, u.path)).cloned().ok_or_else(|| "no such page".to_string())
    }
}

/// A resolver that answers a public address the first time and a private one every time after (the rebinding trick), and counts the asks.
struct Rebind {
    asked: Mutex<Vec<String>>,
}

impl FrameEnv for Rebind {
    fn host_allowed(&self, _: &str) -> bool {
        false
    }
    fn resolve(&self, host: &str) -> Vec<IpAddr> {
        let mut a = self.asked.lock().unwrap();
        a.push(host.to_string());
        if a.iter().filter(|h| *h == host).count() == 1 { vec!["93.184.216.34".parse().unwrap()] } else { vec!["10.0.0.5".parse().unwrap()] }
    }
    fn audit(&self, _: &str, _: &str, _: &str) {}
    fn now_ms(&self) -> u64 {
        1_000
    }
}

#[test]
fn the_name_is_resolved_once_per_load_and_the_connection_goes_to_the_address_that_was_checked() {
    let web = Arc::new(PinWeb::default());
    web.pages.lock().unwrap().insert("rebind.example/".into(), Response { status: 200, content_type: "text/html".into(), body: b"<html><body><p>hello</p><img src=\"/p.png\"></body></html>".to_vec(), ..Response::default() });
    web.pages.lock().unwrap().insert("rebind.example/next".into(), Response { status: 302, location: Some("/".into()), ..Response::default() });
    let env = Arc::new(Rebind { asked: Mutex::default() });
    let f = RemoteFrame::new(web.clone(), env.clone());
    let o = f.open("ann", "https://rebind.example/next").unwrap();
    assert!(o.page.html.contains("hello"));
    // both hops (the redirect and the page) went to the one address the check saw, and the name was asked once
    let pinned = web.pinned.lock().unwrap().clone();
    let public: IpAddr = "93.184.216.34".parse().unwrap();
    assert_eq!(pinned, vec![("rebind.example".to_string(), public), ("rebind.example".to_string(), public)]);
    assert!(web.plain.lock().unwrap().is_empty(), "the transport never resolved the name itself");
    assert_eq!(env.asked.lock().unwrap().iter().filter(|h| *h == "rebind.example").count(), 1, "resolved once for the whole load");
}

#[test]
fn a_transport_that_cannot_pin_still_works_and_a_name_that_does_not_resolve_is_left_to_it() {
    // the default `get_pinned` says so; the frame falls back to the plain `get` (the old behaviour) and the private-range check is unchanged
    let (f, web, _) = rig();
    web.html("example.org/", "<html><body><p>plain</p></body></html>");
    assert!(f.open("ann", "https://example.org/").unwrap().page.html.contains("plain"));
    assert_eq!(web.asked(), vec!["example.org/"]);
}
