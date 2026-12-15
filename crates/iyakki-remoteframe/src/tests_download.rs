//! F-SDK-9997: a link whose answer is a file becomes a download card. Test first: these failed before `download.rs` existed.
use super::*;
use iyakki_web::Response;
use std::collections::HashSet;

/// A web that answers from a table keyed by `host` + path and remembers what it was asked.
#[derive(Default)]
struct Web {
    pages: Mutex<HashMap<String, Response>>,
    asked: Mutex<Vec<String>>,
}

impl Web {
    fn put(&self, key: &str, ct: &str, body: &[u8]) {
        self.pages.lock().unwrap().insert(key.to_string(), Response { status: 200, content_type: ct.into(), body: body.to_vec(), ..Response::default() });
    }
    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
}

impl Fetch for Web {
    fn get(&self, u: &Url) -> Result<iyakki_web::Response, String> {
        let key = format!("{}{}", u.host, u.path);
        self.asked.lock().unwrap().push(key.clone());
        self.pages.lock().unwrap().get(&key).cloned().ok_or_else(|| format!("no such page {key}"))
    }
}

/// An environment that keeps the files it was asked to save and can refuse to save.
#[derive(Default)]
struct Env {
    allowed: Mutex<HashSet<String>>,
    audit: Mutex<Vec<String>>,
    saved: Mutex<Vec<(String, String, Vec<u8>)>>,
    refuse_save: bool,
    no_saving: bool,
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
        1_000
    }
    fn save_download(&self, who: &str, name: &str, bytes: &[u8]) -> Result<String, String> {
        if self.no_saving {
            return Err("this machine keeps no downloads from a frame".into());
        }
        if self.refuse_save {
            return Err("the Downloads folder is full".into());
        }
        self.saved.lock().unwrap().push((who.to_string(), name.to_string(), bytes.to_vec()));
        Ok(format!("Downloads/{name}"))
    }
}

const PDF: &[u8] = b"%PDF-1.4 the secret content of the file 0123456789";

fn rig_with(env: Env) -> (RemoteFrame, Arc<Web>, Arc<Env>) {
    let web = Arc::new(Web::default());
    let env = Arc::new(env);
    (RemoteFrame::new(web.clone(), env.clone()), web, env)
}

fn rig() -> (RemoteFrame, Arc<Web>, Arc<Env>) {
    rig_with(Env::default())
}

/// A frame on a page with one link; the link token, the view token and the frame id.
fn page_with_link(f: &RemoteFrame, web: &Web, href: &str) -> (Opened, String) {
    web.pages.lock().unwrap().insert("example.org/".into(), Response { status: 200, content_type: "text/html".into(), body: format!("<html><body><p>Files</p><a href=\"{href}\">get it</a></body></html>").into_bytes(), ..Response::default() });
    let o = f.open("ann", "https://example.org/").unwrap();
    let h = f.page("ann", &o.id).unwrap().html;
    let t = h.split("&amp;t=").nth(1).unwrap().split('"').next().unwrap().to_string();
    (o, t)
}

#[test]
fn a_link_whose_answer_is_a_file_makes_a_card_with_host_name_size_and_type_and_never_the_content() {
    let (f, web, _) = rig();
    web.put("files.example/pub/report%20final.pdf", "application/pdf", PDF);
    let (o, t) = page_with_link(&f, &web, "https://files.example/pub/report%20final.pdf");
    let e = f.go(&o.view, &t).unwrap_err();
    assert_eq!(e.code, "frame_not_a_page", "the page stays as it was; the answer is a file");
    let card = f.download_card("ann", &o.id).unwrap();
    assert_eq!((card.host.as_str(), card.file_name.as_str(), card.content_type.as_str(), card.bytes), ("files.example", "report final.pdf", "application/pdf", PDF.len()));
    let json = serde_json::to_string(&card).unwrap();
    assert!(!json.contains("secret") && !json.contains("%PDF"), "the card carries no content: {json}");
    assert!(f.page("ann", &o.id).unwrap().html.contains("Files"), "the frame still shows the page it showed");
}

#[test]
fn nothing_is_saved_before_a_yes_and_a_no_saves_nothing_and_spends_the_card() {
    let (f, web, env) = rig();
    web.put("files.example/a.zip", "application/zip", PDF);
    let (o, t) = page_with_link(&f, &web, "https://files.example/a.zip");
    f.go(&o.view, &t).unwrap_err();
    let card = f.download_card("ann", &o.id).unwrap();
    assert!(env.saved.lock().unwrap().is_empty(), "asking saves nothing");
    let asked_before = web.asked().len();
    assert_eq!(f.download("ann", &o.id, &card.card, false).unwrap_err().code, "frame_declined");
    assert!(env.saved.lock().unwrap().is_empty());
    assert_eq!(web.asked().len(), asked_before, "a no fetches nothing more");
    assert_eq!(f.download("ann", &o.id, &card.card, true).unwrap_err().code, "frame_bad_token", "a card works once, yes or no");
    assert_eq!(f.download_card("ann", &o.id).unwrap_err().code, "frame_bad_token", "no card waits any more");
    assert!(env.audit.lock().unwrap().iter().any(|l| l == "ann remote.frame.download.declined host=files.example"), "{:?}", env.audit.lock().unwrap());
}

#[test]
fn a_yes_saves_the_file_through_the_environment_and_the_audit_line_has_host_and_size_only() {
    let (f, web, env) = rig();
    web.put("files.example/pub/Report.PDF", "application/pdf", PDF);
    let (o, t) = page_with_link(&f, &web, "https://files.example/pub/Report.PDF?token=abc123");
    f.go(&o.view, &t).unwrap_err();
    let card = f.download_card("ann", &o.id).unwrap();
    let saved = f.download("ann", &o.id, &card.card, true).unwrap();
    assert_eq!((saved.file_name.as_str(), saved.path.as_str(), saved.bytes), ("Report.PDF", "Downloads/Report.PDF", PDF.len()));
    assert_eq!(env.saved.lock().unwrap().clone(), vec![("ann".to_string(), "Report.PDF".to_string(), PDF.to_vec())]);
    let audit = env.audit.lock().unwrap().join("\n");
    assert!(audit.contains(&format!("ann remote.frame.download host=files.example bytes={}", PDF.len())), "{audit}");
    for secret in ["Report", "abc123", "secret", "pub"] {
        assert!(!audit.contains(secret), "{secret} must not be in an audit line: {audit}");
    }
}

#[test]
fn the_name_is_made_safe_before_it_reaches_the_folder() {
    let u = |p: &str| Url::parse(&format!("https://x.example{p}")).unwrap();
    assert_eq!(download::safe_name(&u("/a/b/report.pdf")), "report.pdf");
    assert_eq!(download::safe_name(&u("/a/..%2f..%2fetc%2fpasswd")), "etcpasswd", "a path inside the name does not survive");
    assert_eq!(download::safe_name(&u("/")), "download");
    assert_eq!(download::safe_name(&u("/..")), "download");
    assert_eq!(download::safe_name(&u("/.hidden")), "hidden");
    assert_eq!(download::safe_name(&u("/a%00b%0ac.txt")), "abc.txt", "controls and NUL are dropped");
    assert_eq!(download::safe_name(&u("/x%5cy%3a*%3f.zip")), "xy.zip", "separators and the characters a system refuses are dropped");
    let long = format!("/{}.tar.gz", "n".repeat(300));
    let n = download::safe_name(&u(&long));
    assert!(n.chars().count() <= 100 && n.ends_with(".gz"), "{n}");
}

#[test]
fn a_private_host_gets_no_card_and_nothing_is_fetched_from_it() {
    let (f, web, _) = rig();
    let (o, t) = page_with_link(&f, &web, "http://10.0.0.5/secret.zip");
    assert_eq!(f.go(&o.view, &t).unwrap_err().code, "frame_private_host");
    assert_eq!(f.download_card("ann", &o.id).unwrap_err().code, "frame_bad_token", "no card for a private host");
    assert!(!web.asked().iter().any(|a| a.starts_with("10.0.0.5")), "nothing was fetched from it");
}

#[test]
fn another_person_cannot_see_or_answer_the_card_and_a_wrong_card_is_refused() {
    let (f, web, env) = rig();
    web.put("files.example/a.zip", "application/zip", PDF);
    let (o, t) = page_with_link(&f, &web, "https://files.example/a.zip");
    f.go(&o.view, &t).unwrap_err();
    let card = f.download_card("ann", &o.id).unwrap();
    assert_eq!(f.download_card("bob", &o.id).unwrap_err().code, "frame_unknown");
    assert_eq!(f.download("bob", &o.id, &card.card, true).unwrap_err().code, "frame_unknown");
    assert_eq!(f.download("ann", &o.id, "not-the-card", true).unwrap_err().code, "frame_bad_token");
    assert!(f.download_card("ann", &o.id).is_ok(), "a wrong card leaves the real one open");
    assert!(env.saved.lock().unwrap().is_empty());
}

#[test]
fn a_file_over_the_limit_gets_no_card_and_says_the_size_in_words() {
    let web = Arc::new(Web::default());
    let env = Arc::new(Env::default());
    let f = RemoteFrame::new(web.clone(), env).with_download_budget(10);
    web.put("files.example/big.bin", "application/octet-stream", PDF);
    let (o, t) = page_with_link(&f, &web, "https://files.example/big.bin");
    let e = f.go(&o.view, &t).unwrap_err();
    assert_eq!(e.code, "frame_not_a_page");
    assert!(e.message.contains("too big") || e.message.contains("larger"), "{}", e.message);
    assert_eq!(f.download_card("ann", &o.id).unwrap_err().code, "frame_bad_token");
}

#[test]
fn a_machine_that_cannot_save_says_so_and_a_refused_save_is_an_error_with_the_reason() {
    for (env, word) in [(Env { no_saving: true, ..Env::default() }, "keeps no downloads"), (Env { refuse_save: true, ..Env::default() }, "full")] {
        let (f, web, env) = rig_with(env);
        web.put("files.example/a.zip", "application/zip", PDF);
        let (o, t) = page_with_link(&f, &web, "https://files.example/a.zip");
        f.go(&o.view, &t).unwrap_err();
        let card = f.download_card("ann", &o.id).unwrap();
        let e = f.download("ann", &o.id, &card.card, true).unwrap_err();
        assert!(e.message.contains(word), "{}", e.message);
        assert!(env.saved.lock().unwrap().is_empty());
        assert!(!env.audit.lock().unwrap().iter().any(|l| l.contains("remote.frame.download host=")), "a save that did not happen is not audited as one");
    }
}

#[test]
fn a_page_after_the_file_clears_the_waiting_card() {
    let (f, web, _) = rig();
    web.put("files.example/a.zip", "application/zip", PDF);
    web.pages.lock().unwrap().insert("example.org/next".into(), Response { status: 200, content_type: "text/html".into(), body: b"<html><body><p>next</p></body></html>".to_vec(), ..Response::default() });
    web.pages.lock().unwrap().insert("example.org/".into(), Response { status: 200, content_type: "text/html".into(), body: br#"<html><body><a href="https://files.example/a.zip">f</a><a href="/next">n</a></body></html>"#.to_vec(), ..Response::default() });
    let o = f.open("ann", "https://example.org/").unwrap();
    let h = f.page("ann", &o.id).unwrap().html;
    let toks: Vec<String> = h.split("&amp;t=").skip(1).map(|s| s.split('"').next().unwrap().to_string()).collect();
    f.go(&o.view, &toks[0]).unwrap_err();
    assert!(f.download_card("ann", &o.id).is_ok());
    f.go(&o.view, &toks[1]).unwrap();
    assert_eq!(f.download_card("ann", &o.id).unwrap_err().code, "frame_bad_token", "the card belongs to the link that was followed");
}

#[test]
fn a_content_disposition_name_is_read_and_made_safe() {
    let h = |v: &str| v.to_string();
    assert_eq!(download::disposition_name(&h("attachment; filename=\"invoice 7.pdf\"")).as_deref(), Some("invoice 7.pdf"));
    assert_eq!(download::disposition_name(&h("attachment; filename=plain.zip; size=3")).as_deref(), Some("plain.zip"));
    assert_eq!(download::disposition_name(&h("attachment; filename=\"old.txt\"; filename*=UTF-8''r%C3%A9sum%C3%A9.pdf")).as_deref(), Some("résumé.pdf"), "the extended name wins");
    assert_eq!(download::disposition_name(&h("attachment; filename=\"../../etc/x.sh\"")).as_deref(), Some("x.sh"), "a path inside the name does not survive");
    assert_eq!(download::disposition_name(&h("attachment; filename=\"..\"")), None, "nothing usable means the address name stays");
    assert_eq!(download::disposition_name(&h("inline")), None);
    assert_eq!(download::disposition_name(""), None);
    assert_eq!(download::disposition_name("ATTACHMENT; FILENAME=lower.bin").as_deref(), Some("lower.bin"), "the parameter name is case free");
}

#[test]
fn a_yes_saves_under_the_name_the_server_gave_and_the_saved_answer_says_it() {
    let (f, web, env) = rig();
    web.pages.lock().unwrap().insert(
        "files.example/get".into(),
        Response { status: 200, content_type: "application/pdf".into(), body: PDF.to_vec(), headers: vec![("Content-Disposition".into(), "attachment; filename=\"Q3 report.pdf\"".into())], ..Response::default() },
    );
    let (o, t) = page_with_link(&f, &web, "https://files.example/get");
    f.go(&o.view, &t).unwrap_err();
    let card = f.download_card("ann", &o.id).unwrap();
    assert_eq!(card.file_name, "Q3 report.pdf", "the card already shows the name the server gave");
    let saved = f.download("ann", &o.id, &card.card, true).unwrap();
    assert_eq!(saved.file_name, "Q3 report.pdf");
    assert_eq!(env.saved.lock().unwrap()[0].1, "Q3 report.pdf");
}
