// #[cfg(test)] -- this whole file is test code (it is included under #[cfg(test)] from lib.rs); the marker keeps the BOUNDARY check from counting it.
//! F-SDK-624d (D-CHATPIC-1), tests first: the REAL core answer for `Assistant::picture`. A card names the address and nothing is fetched before the yes; the yes covers that
//! address for the session; the fetch goes through the core's web client (policy, no local addresses, redirects checked, size limit); what comes back is untrusted data:
//! the content type is checked, the bytes are never run, only the existing safe decoder reads them, within size and dimension limits. Fakes only: no real network.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use iyakki_core_api::assistant::{AnswerPicture, AssistEvent, Assistant, Choice, SessionSpec};
use iyakki_core_api::AuditSink;
use iyakki_proxy::{Upstream, UpstreamResponse};
use iyakki_web::fetch::{Fetch, Response};
use iyakki_web::Url;

use crate::chat::ChatBackend;
use crate::chatpicture::PictureBytes;
use crate::embedassist::{AgentAssistant, AssistantHost, ServicesHost};
use crate::services::Services;

fn png(w: u32, h: u32) -> Vec<u8> {
    let mut pm = tiny_skia::Pixmap::new(w, h).unwrap();
    pm.fill(tiny_skia::Color::from_rgba8(10, 200, 30, 255));
    pm.encode_png().unwrap()
}

/// A host that offers pictures from a table of addresses and records every fetch.
struct PicHost {
    pages: Mutex<BTreeMap<String, (String, Vec<u8>)>>,
    fetched: Mutex<Vec<String>>,
    offers: bool,
    /// Lane lvfix2: the pictures of the person's own work folder, by absolute path (`Err` is the sentence of a refusal).
    local: Mutex<BTreeMap<String, Result<(String, Vec<u8>), String>>>,
    local_asked: Mutex<Vec<String>>,
}

impl PicHost {
    fn new(offers: bool) -> Arc<PicHost> {
        Arc::new(PicHost { pages: Mutex::new(BTreeMap::new()), fetched: Mutex::new(Vec::new()), offers, local: Mutex::new(BTreeMap::new()), local_asked: Mutex::new(Vec::new()) })
    }
    fn serve(&self, url: &str, content_type: &str, bytes: Vec<u8>) {
        self.pages.lock().unwrap().insert(url.into(), (content_type.into(), bytes));
    }
}

impl AssistantHost for PicHost {
    fn allowed(&self, _user: &str) -> Result<(), String> {
        Ok(())
    }
    fn backend(&self, _user: &str, _model: Option<&str>) -> Result<Arc<dyn ChatBackend>, String> {
        Err("no model in this test".into())
    }
    fn models(&self, _user: &str) -> Vec<Choice> {
        Vec::new()
    }
    fn pictures_offered(&self, _user: &str) -> bool {
        self.offers
    }
    fn read_local_picture(&self, _user: &str, path: &str) -> Option<Result<PictureBytes, String>> {
        self.local_asked.lock().unwrap().push(path.into());
        self.local.lock().unwrap().get(path).map(|r| r.clone().map(|(t, b)| PictureBytes { content_type: t, bytes: b }))
    }
    fn fetch_picture(&self, _user: &str, url: &str) -> Option<Result<PictureBytes, String>> {
        if !self.offers {
            return None;
        }
        self.fetched.lock().unwrap().push(url.into());
        Some(match self.pages.lock().unwrap().get(url) {
            Some((t, b)) => Ok(PictureBytes { content_type: t.clone(), bytes: b.clone() }),
            None => Err("the server did not answer".into()),
        })
    }
}

#[derive(Default)]
struct Lines(Mutex<Vec<String>>);
impl AuditSink for Lines {
    fn record(&self, user: &str, event: &str, detail: &str) {
        self.0.lock().unwrap().push(format!("{user} {event} {detail}"));
    }
}

fn open(host: Arc<dyn AssistantHost>) -> (AgentAssistant, Arc<Lines>, String) {
    let audit = Arc::new(Lines::default());
    let a = AgentAssistant::new(host, audit.clone());
    let id = a.open("ann", "chat", &SessionSpec { conversation: "c".into(), title: "t".into(), ..Default::default() }).unwrap().id;
    (a, audit, id)
}

/// The cards waiting now (call, summary, detail).
fn cards(a: &AgentAssistant, id: &str) -> Vec<(String, String, String)> {
    a.poll("ann", id).into_iter().filter_map(|e| if let AssistEvent::Approval { call, summary, detail, .. } = e { Some((call, summary, detail)) } else { None }).collect()
}

/// Ask again until the core stops saying Pending (the fetch runs on a thread of its own; nothing here sleeps or reads a clock).
fn settle(a: &AgentAssistant, id: &str, url: &str) -> AnswerPicture {
    for _ in 0..5_000_000 {
        let r = a.picture("ann", id, url);
        if r != AnswerPicture::Pending {
            return r;
        }
        std::thread::yield_now();
    }
    panic!("the picture never settled");
}

const URL: &str = "https://img.example.org/cat.png?token=SECRET";

#[test]
fn an_address_asks_one_card_that_names_it_and_nothing_is_fetched_before_the_yes() {
    let h = PicHost::new(true);
    h.serve(URL, "image/png", png(8, 6));
    let (a, audit, id) = open(h.clone());
    assert_eq!(a.picture("ann", &id, URL), AnswerPicture::Pending, "the card is open: the picture waits");
    let c = cards(&a, &id);
    assert_eq!(c.len(), 1, "{c:?}");
    assert!(c[0].1.contains("img.example.org") && c[0].2 == URL, "the card names the host and the whole address: {c:?}");
    assert_eq!(a.picture("ann", &id, URL), AnswerPicture::Pending, "asking again is not a second card");
    assert!(cards(&a, &id).is_empty(), "one card for one address");
    assert!(h.fetched.lock().unwrap().is_empty(), "nothing is fetched before the yes");
    assert!(audit.0.lock().unwrap().iter().any(|l| l.contains("assistant.picture") && l.contains("asked") && l.contains("img.example.org")), "{:?}", audit.0.lock().unwrap());
    assert!(audit.0.lock().unwrap().iter().all(|l| !l.contains("SECRET")), "the query of an address never reaches the log");
}

#[test]
fn the_yes_fetches_once_hands_over_decoded_pixels_and_remembers_the_address_for_the_session() {
    let h = PicHost::new(true);
    h.serve(URL, "image/png", png(8, 6));
    let (a, audit, id) = open(h.clone());
    assert_eq!(a.picture("ann", &id, URL), AnswerPicture::Pending);
    let call = cards(&a, &id).remove(0).0;
    a.decide("ann", &id, &call, true).unwrap();
    match settle(&a, &id, URL) {
        AnswerPicture::Ready { width, height, rgba } => {
            assert_eq!((width, height), (8, 6));
            assert_eq!(rgba.len(), 8 * 6 * 4);
            assert_eq!(&rgba[..4], &[10, 200, 30, 255]);
        }
        other => panic!("{other:?}"),
    }
    assert!(matches!(a.picture("ann", &id, URL), AnswerPicture::Ready { .. }), "the same address answers again without a new card or fetch");
    assert!(cards(&a, &id).is_empty());
    assert_eq!(h.fetched.lock().unwrap().len(), 1, "fetched once");
    let log = audit.0.lock().unwrap().clone();
    assert!(log.iter().any(|l| l.contains("allowed") && l.contains("img.example.org")) && log.iter().any(|l| l.contains("fetched") && l.contains("8x6")), "{log:?}");
}

#[test]
fn a_no_fetches_nothing_says_so_in_words_and_does_not_ask_again() {
    let h = PicHost::new(true);
    h.serve(URL, "image/png", png(2, 2));
    let (a, audit, id) = open(h.clone());
    a.picture("ann", &id, URL);
    let call = cards(&a, &id).remove(0).0;
    a.decide("ann", &id, &call, false).unwrap();
    match a.picture("ann", &id, URL) {
        AnswerPicture::Failed(w) => assert!(w.contains("said no") && w.contains("not fetched"), "{w}"),
        other => panic!("{other:?}"),
    }
    assert!(cards(&a, &id).is_empty(), "the no is kept for the session");
    assert!(h.fetched.lock().unwrap().is_empty());
    assert!(audit.0.lock().unwrap().iter().any(|l| l.contains("denied") && l.contains("img.example.org")));
}

#[test]
fn each_address_has_its_own_card_a_card_is_not_another_persons_and_a_core_without_fetching_offers_nothing() {
    let h = PicHost::new(true);
    let (a, _audit, id) = open(h.clone());
    a.picture("ann", &id, "https://a.example.org/1.png");
    a.picture("ann", &id, "https://b.example.org/2.png");
    let two = cards(&a, &id);
    assert_eq!(two.len(), 2, "two addresses, two cards");
    assert_eq!(a.picture("bob", &id, "https://a.example.org/1.png"), AnswerPicture::NotOffered, "another person's session is like an unknown one");
    assert!(a.decide("bob", &id, &two[0].0, true).is_err(), "nobody else answers the card");
    let none = PicHost::new(false);
    let (b, _audit, id2) = open(none);
    assert_eq!(b.picture("ann", &id2, URL), AnswerPicture::NotOffered);
    assert!(cards(&b, &id2).is_empty(), "no fetching, no card");
}

#[test]
fn an_address_that_is_not_http_or_has_a_password_is_refused_in_words_before_any_card() {
    let h = PicHost::new(true);
    let (a, _audit, id) = open(h.clone());
    for bad in ["file:///etc/passwd", "ftp://example.org/a.png", "data:image/png;base64,AAAA", "javascript:alert(1)", "https://user:pw@example.org/a.png", "", "//example.org/a.png"] {
        match a.picture("ann", &id, bad) {
            AnswerPicture::Failed(w) => assert!(!w.is_empty(), "{bad}"),
            other => panic!("{bad}: {other:?}"),
        }
    }
    assert!(cards(&a, &id).is_empty(), "no card for an address that can never be fetched");
    assert!(h.fetched.lock().unwrap().is_empty());
}

#[test]
fn at_most_sixteen_addresses_ask_a_card_in_one_conversation() {
    let h = PicHost::new(true);
    let (a, _audit, id) = open(h);
    for i in 0..16 {
        assert_eq!(a.picture("ann", &id, &format!("https://x.example.org/{i}.png")), AnswerPicture::Pending);
    }
    match a.picture("ann", &id, "https://x.example.org/17.png") {
        AnswerPicture::Failed(w) => assert!(w.contains("16"), "{w}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(cards(&a, &id).len(), 16);
}

fn allowed_answer(h: &Arc<PicHost>, content_type: &str, bytes: Vec<u8>) -> AnswerPicture {
    let url = "https://img.example.org/x";
    h.serve(url, content_type, bytes);
    let (a, _audit, id) = open(h.clone());
    a.picture("ann", &id, url);
    let call = cards(&a, &id).remove(0).0;
    a.decide("ann", &id, &call, true).unwrap();
    settle(&a, &id, url)
}

fn failed(r: AnswerPicture) -> String {
    match r {
        AnswerPicture::Failed(w) => w,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[test]
fn what_comes_back_is_untrusted_the_content_type_and_the_bytes_must_both_be_a_picture() {
    let h = PicHost::new(true);
    assert!(failed(allowed_answer(&h, "text/html", b"<script>alert(1)</script>".to_vec())).contains("not a picture"));
    assert!(failed(allowed_answer(&h, "image/png", b"<html><script>alert(1)</script></html>".to_vec())).contains("not a picture"), "a label is not proof");
    assert!(failed(allowed_answer(&h, "image/svg+xml", b"<svg xmlns='http://www.w3.org/2000/svg' onload='alert(1)'/>".to_vec())).contains("not a picture"), "a drawing can hold scripts and links: not taken");
    assert!(failed(allowed_answer(&h, "application/octet-stream", png(2, 2))).contains("not a picture"), "the type must say picture too");
    assert!(failed(allowed_answer(&h, "image/png", b"\x89PNG\r\n\x1a\nnot really".to_vec())).contains("not a picture"), "a broken file is refused, not run");
    assert!(failed(allowed_answer(&h, "image/png", Vec::new())).contains("not a picture"));
    assert!(matches!(allowed_answer(&h, "image/png; charset=binary", png(2, 2)), AnswerPicture::Ready { .. }), "a type with a parameter is still a type");
}

#[test]
fn a_big_file_or_a_huge_declared_size_is_refused_before_it_is_decoded() {
    let h = PicHost::new(true);
    let mut big = png(2, 2);
    big.extend(std::iter::repeat_n(0u8, 5 * 1024 * 1024));
    assert!(failed(allowed_answer(&h, "image/png", big)).contains("MB"), "bytes over the limit");
    // a header that claims 60000 x 60000 pixels (a few hundred bytes of file): never decoded
    let mut bomb = png(1, 1);
    bomb[16..20].copy_from_slice(&60_000u32.to_be_bytes());
    bomb[20..24].copy_from_slice(&60_000u32.to_be_bytes());
    assert!(failed(allowed_answer(&h, "image/png", bomb)).contains("pixels"), "dimension limit");
}

#[test]
fn a_large_but_allowed_picture_is_scaled_to_fit_the_one_megabyte_the_window_takes() {
    let h = PicHost::new(true);
    match allowed_answer(&h, "image/png", png(1600, 1200)) {
        AnswerPicture::Ready { width, height, rgba } => {
            assert!(width <= 512 && height <= 512 && width > 0 && height > 0, "{width}x{height}");
            assert_eq!(rgba.len(), width as usize * height as usize * 4);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_server_failure_is_said_in_its_words() {
    let h = PicHost::new(true);
    let url = "https://gone.example.org/a.png";
    let (a, _audit, id) = open(h.clone());
    a.picture("ann", &id, url);
    let call = cards(&a, &id).remove(0).0;
    a.decide("ann", &id, &call, true).unwrap();
    assert!(failed(settle(&a, &id, url)).contains("did not answer"));
}

// ------------------------------------------------------------------ the real host: the core's web client

struct Dead;
impl Upstream for Dead {
    fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<UpstreamResponse, String> {
        Err("no internet".into())
    }
}

struct Web {
    seen: Mutex<Vec<String>>,
    reply: Mutex<Response>,
}
impl Fetch for Web {
    fn get(&self, url: &Url) -> Result<Response, String> {
        self.seen.lock().unwrap().push(url.to_string());
        Ok(self.reply.lock().unwrap().clone())
    }
}

fn services_world(tag: &str, reply: Response) -> (Arc<Web>, AgentAssistant, String) {
    let (_data, web, a, id) = services_world_in(tag, reply);
    (web, a, id)
}

/// [`services_world`] with the core's data folder too.
fn services_world_in(tag: &str, reply: Response) -> (std::path::PathBuf, Arc<Web>, AgentAssistant, String) {
    let d = crate::testdir::short("iyakki-chatpic", tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let svc = Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
    let data = d.join("svc");
    let web = Arc::new(Web { seen: Mutex::new(Vec::new()), reply: Mutex::new(reply) });
    svc.web.set_fetch(web.clone());
    svc.web.set_resolver(Arc::new(|h: &str| if h == "internal.example.org" { vec!["10.0.0.7".parse().unwrap()] } else { vec!["93.184.216.34".parse().unwrap()] }));
    let policy_of: Arc<dyn Fn(&str) -> Option<iyakki_sec::policy::Policy> + Send + Sync> = Arc::new(|u: &str| (!u.is_empty()).then(|| {
        let mut p = iyakki_sec::policy::Role::User.template();
        p.net_hosts = vec!["*".into()];
        p
    }));
    struct NoModel;
    impl ChatBackend for NoModel {
        fn provider_name(&self) -> String {
            String::new()
        }
        fn complete(&self, _: &[crate::chat::Message]) -> Result<String, String> {
            Err("none".into())
        }
        fn complete_tools(&self, _: &[crate::chat::Message], _: &[crate::chat::ToolSpec]) -> Result<crate::chat::ModelTurn, String> {
            Err("none".into())
        }
    }
    let host = Arc::new(ServicesHost { services: svc, chat: Arc::new(NoModel), policy_of });
    let (a, _audit, id) = open(host);
    (data, web, a, id)
}

fn ok_png(bytes: Vec<u8>) -> Response {
    Response { status: 200, content_type: "image/png".into(), body: bytes, ..Response::default() }
}

#[test]
fn the_real_host_fetches_through_the_core_web_client_after_the_yes_and_never_a_local_address() {
    let (web, a, id) = services_world("ok", ok_png(png(4, 4)));
    let url = "https://img.example.org/p.png";
    a.picture("ann", &id, url);
    assert!(web.seen.lock().unwrap().is_empty(), "nothing before the yes");
    let call = cards(&a, &id).remove(0).0;
    a.decide("ann", &id, &call, true).unwrap();
    assert!(matches!(settle(&a, &id, url), AnswerPicture::Ready { width: 4, height: 4, .. }));
    assert_eq!(web.seen.lock().unwrap().as_slice(), [url.to_string()], "one request, through the web client");
    // a machine on this network: the card is still asked (the person decides), the web client refuses it in words and nothing is requested
    for local in ["http://192.168.1.5/a.png", "http://localhost/a.png", "http://127.0.0.1:8080/a.png", "https://internal.example.org/a.png"] {
        a.picture("ann", &id, local);
        let c = cards(&a, &id);
        let call = c.last().map(|c| c.0.clone());
        match call {
            Some(call) => {
                a.decide("ann", &id, &call, true).unwrap();
                let w = failed(settle(&a, &id, local));
                assert!(w.contains("local or private") || w.contains("local addresses"), "{local}: {w}");
            }
            None => assert!(matches!(a.picture("ann", &id, local), AnswerPicture::Failed(_)), "{local}"),
        }
    }
    assert_eq!(web.seen.lock().unwrap().len(), 1, "no local address was requested");
}

#[test]
fn the_real_host_says_a_failing_status_by_its_number() {
    let reply = Response { status: 404, content_type: "text/html".into(), body: b"nope".to_vec(), ..Response::default() };
    let (_web, a, id) = services_world("404", reply);
    let url = "https://img.example.org/missing.png";
    a.picture("ann", &id, url);
    let call = cards(&a, &id).remove(0).0;
    a.decide("ann", &id, &call, true).unwrap();
    assert!(failed(settle(&a, &id, url)).contains("404"));
}

#[test]
fn a_redirect_to_a_machine_on_this_network_is_refused_at_the_hop_and_never_requested() {
    let reply = Response { status: 302, location: Some("http://192.168.0.9/a.png".into()), ..Response::default() };
    let (web, a, id) = services_world("redirect", reply);
    let url = "https://img.example.org/go.png";
    a.picture("ann", &id, url);
    let call = cards(&a, &id).remove(0).0;
    a.decide("ann", &id, &call, true).unwrap();
    assert!(failed(settle(&a, &id, url)).contains("local or private"));
    assert_eq!(web.seen.lock().unwrap().len(), 1, "only the first hop was requested");
}

// Lane lvfix2 (2026-12-17, KI-32003, tests first): the picture a tool saved in the chat's work folder (`IMAGE: /var/lib/iyakki/work/<person>/chat-N/drawing-....svg`) is asked
// of the core by its absolute path. The core reads it through the person's own file rules (the host), needs no card (the person's own folder, the tool that made it was
// already allowed), keeps the same size and type checks, and an SVG is drawn by the in-house renderer.
const WORK: &str = "/var/lib/iyakki/work/ann/chat-1797507032-1/drawing-20261217-033121.svg";
const SVG: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"120\" height=\"80\"><rect width=\"120\" height=\"80\" fill=\"white\"/><circle cx=\"60\" cy=\"40\" r=\"30\" fill=\"red\"/></svg>";

#[test]
fn a_picture_in_the_work_folder_is_given_by_its_path_with_no_card_and_an_svg_is_drawn() {
    let h = PicHost::new(true);
    h.local.lock().unwrap().insert(WORK.into(), Ok(("image/svg+xml".into(), SVG.as_bytes().to_vec())));
    let (a, audit, id) = open(h.clone());
    match settle(&a, &id, WORK) {
        AnswerPicture::Ready { width, height, rgba } => {
            assert!(width > 0 && height > 0 && rgba.len() == (width * height * 4) as usize, "{width}x{height}");
            assert!(rgba.chunks(4).any(|p| p[0] > 200 && p[1] < 60 && p[2] < 60), "the red circle is drawn");
        }
        other => panic!("{other:?}"),
    }
    assert!(cards(&a, &id).is_empty(), "no card for the person's own folder");
    assert!(h.fetched.lock().unwrap().is_empty(), "nothing goes to the network");
    assert!(audit.0.lock().unwrap().iter().any(|l| l.contains("assistant.picture") && l.contains("local")), "{:?}", audit.0.lock().unwrap());
    let n = h.local_asked.lock().unwrap().len();
    settle(&a, &id, WORK);
    assert_eq!(h.local_asked.lock().unwrap().len(), n, "kept: the file is not read again");
}

#[test]
fn a_png_in_the_work_folder_is_given_and_what_the_host_refuses_or_is_not_a_picture_is_a_sentence() {
    let h = PicHost::new(true);
    let (png_path, secret, junk) = ("/var/lib/iyakki/work/ann/chat-1/p.png", "/home/bob/secret.png", "/var/lib/iyakki/work/ann/chat-1/notes.txt");
    h.local.lock().unwrap().insert(png_path.into(), Ok(("image/png".into(), png(8, 6))));
    h.local.lock().unwrap().insert(secret.into(), Err("You may not read that folder.".into()));
    h.local.lock().unwrap().insert(junk.into(), Ok(("image/png".into(), b"just words".to_vec())));
    let (a, _audit, id) = open(h.clone());
    assert!(matches!(settle(&a, &id, png_path), AnswerPicture::Ready { width: 8, height: 6, .. }));
    assert_eq!(settle(&a, &id, secret), AnswerPicture::Failed("You may not read that folder.".into()));
    assert!(matches!(settle(&a, &id, junk), AnswerPicture::Failed(w) if w.contains("not a picture")));
    // a path that is not absolute, or climbs, never reaches the host
    for bad in ["relative.png", "/var/lib/iyakki/work/ann/../../ann2/x.png", "/a/./b.png"] {
        assert!(matches!(a.picture("ann", &id, bad), AnswerPicture::Failed(_)), "{bad}");
    }
    assert!(h.local_asked.lock().unwrap().iter().all(|p| !p.contains("..") && p.starts_with('/')), "{:?}", h.local_asked.lock().unwrap());
}

#[test]
fn a_host_that_reads_no_local_pictures_offers_none_for_a_path() {
    let h = PicHost::new(true);
    let (a, _audit, id) = open(h.clone());
    assert_eq!(a.picture("ann", &id, WORK), AnswerPicture::NotOffered);
}

#[test]
fn a_drawing_from_the_network_is_still_refused_only_the_work_folder_may_give_one() {
    let h = PicHost::new(true);
    h.local.lock().unwrap().insert(WORK.into(), Ok(("image/svg+xml".into(), SVG.as_bytes().to_vec())));
    let (a, _audit, id) = open(h.clone());
    assert!(matches!(settle(&a, &id, WORK), AnswerPicture::Ready { .. }));
    assert!(failed(allowed_answer(&h, "image/svg+xml", SVG.as_bytes().to_vec())).contains("not a picture"));
}

/// KI-34202 (lane lvdiag, test first; red: a person whose files policy is only the home and /shared was refused the picture a tool saved in their OWN chat work folder
/// `<data>/work/<person>/chat-N`, which is outside both): the real host gives the person's own work folders (`work/<person>`, `assistant-work/<person>`) whatever the
/// policy says, never another person's, and never a file outside them that the policy does not allow.
#[test]
fn the_real_host_gives_a_picture_of_the_persons_own_work_folder_even_when_the_policy_reads_only_the_home() {
    let (data, _web, a, id) = services_world_in("ownwork", ok_png(png(4, 4)));
    let mine = data.join("work/ann/chat-1");
    let chat = data.join("assistant-work/ann/chat");
    let other = data.join("work/bob/chat-1");
    for d in [&mine, &chat, &other] {
        std::fs::create_dir_all(d).unwrap();
        std::fs::write(d.join("p.png"), png(8, 6)).unwrap();
    }
    let real = |d: &std::path::Path| std::fs::canonicalize(d).unwrap().join("p.png").display().to_string();
    assert!(matches!(settle(&a, &id, &real(&mine)), AnswerPicture::Ready { width: 8, height: 6, .. }), "the chat's scratch folder");
    assert!(matches!(settle(&a, &id, &real(&chat)), AnswerPicture::Ready { width: 8, height: 6, .. }), "the assistant's own folder");
    assert!(matches!(settle(&a, &id, &real(&other)), AnswerPicture::Failed(w) if w.contains("permission")), "another person's folder is not given");
}

/// Lane picdiag (2026-12-17, KI-34900, written before the code): every ask for a picture leaves a line, even one the core cannot serve (no session) and one that is
/// asked by a path before it is read, so the next device pack tells whether the call arrived at all (names only: the file name, never the folder or the content).
#[test]
fn a_path_ask_and_an_ask_for_a_session_the_core_does_not_have_both_leave_an_audit_line() {
    let h = PicHost::new(true);
    h.local.lock().unwrap().insert(WORK.into(), Ok(("image/svg+xml".into(), SVG.as_bytes().to_vec())));
    let (a, audit, id) = open(h.clone());
    settle(&a, &id, WORK);
    let name = WORK.rsplit('/').next().unwrap();
    assert!(audit.0.lock().unwrap().iter().any(|l| l.contains("assistant.picture") && l.contains("local asked") && l.contains(name)), "{:?}", audit.0.lock().unwrap());
    assert!(audit.0.lock().unwrap().iter().all(|l| !l.contains("/var/lib")), "no folder in the log");
    let n = audit.0.lock().unwrap().len();
    assert_eq!(a.picture("ann", "no-such-session", WORK), AnswerPicture::NotOffered);
    let log = audit.0.lock().unwrap().clone();
    assert!(log.len() > n && log.last().unwrap().contains("assistant.picture") && log.last().unwrap().contains("no session"), "{log:?}");
}
