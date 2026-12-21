//! The device core's embedded browser (F-SDK-63): the real [`iyakki_core_browser::LocalBrowserSessions`] with this machine's host. One
//! per data folder (the shell builds a few `AgentCore` handles over the same services, and a view must find its session through any
//! of them). The host judges with what the machine already keeps: the person's known-bad site list (`iyakki_web::badsites::Guard`, the
//! same list the Browser app uses, also checked at every redirect and by the transport itself), a per-person switch file, and the audit
//! sink the shell gives (`set_audit`, the hash-chained audit log). The host policy of the signed-in account (`net_hosts`) is a hook,
//! `set_policy`; until the shell sets it every host the known-bad list lets through is allowed.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use iyakki_core_browser::{BrowserHost, LocalBrowserSessions};
use iyakki_web::Fetch;

type AuditFn = Arc<dyn Fn(&str, &str, &str) + Send + Sync>;
type PolicyFn = Arc<dyn Fn(&str, &str) -> bool + Send + Sync>;

struct Shared {
    dir: PathBuf,
    fetch: OnceLock<Arc<dyn Fetch>>,
    audit: Mutex<Option<AuditFn>>,
    policy: Mutex<Option<PolicyFn>>,
}

/// The browser sessions of one machine and the switches around them.
pub struct Embedded {
    shared: Arc<Shared>,
    sessions: LocalBrowserSessions,
}

fn name_ok(n: &str) -> bool {
    !n.is_empty() && n.len() <= 48 && n.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
}

fn lk<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The browser's network for embedded views: the HTTP client behind connection limits, the ad and tracker filter outside it, and the
/// known-bad site list outside everything (a listed site is never asked). No page cache: a view is a window, not a second browser.
fn transport() -> Arc<dyn Fetch> {
    use iyakki_web::net::{LimitedFetch, Limiter, GLOBAL, PER_HOST};
    let limited: Arc<dyn Fetch> = Arc::new(LimitedFetch::new(iyakki_proxy::https::BrowserFetch::default(), Arc::new(Limiter::new(PER_HOST, GLOBAL))));
    Arc::new(iyakki_web::badsites::BadSiteFetch::new(Arc::new(iyakki_web::blocker_state::FilteredFetch::new(limited, iyakki_web::blocker_state::Filter::global())), iyakki_web::badsites::Guard::global()))
}

impl Shared {
    fn switch_path(&self, user: &str) -> Option<PathBuf> {
        name_ok(user).then(|| self.dir.join(format!("browser-embed-{user}.json")))
    }
}

impl BrowserHost for Shared {
    fn fetch(&self, _user: &str) -> Arc<dyn Fetch> {
        self.fetch.get_or_init(transport).clone()
    }
    fn known_bad(&self, host: &str) -> Option<(String, String)> {
        iyakki_web::badsites::Guard::global().check(host)
    }
    fn allows_host(&self, user: &str, host: &str) -> bool {
        match lk(&self.policy).clone() {
            Some(p) => p(user, host),
            None => true,
        }
    }
    fn enabled(&self, user: &str) -> bool {
        let Some(p) = self.switch_path(user) else { return false };
        std::fs::read_to_string(p).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()).and_then(|v| v["enabled"].as_bool()).unwrap_or(true)
    }
    fn set_enabled(&self, user: &str, on: bool) -> Result<(), String> {
        let p = self.switch_path(user).ok_or("that person name is not allowed")?;
        iyakki_schema::write_atomic(&p, serde_json::json!({ "enabled": on }).to_string().as_bytes(), 0o600)
    }
    /// F-SDK-9997a: the person said yes to the card of a file: the core fetches it again through the same judged transport (known-bad list and the
    /// account policy at every redirect), refuses a part file or one over the limit in words, and saves it into the person's own `Downloads`
    /// folder under one plain name, never over an older file, with no execute bit. The view never holds the bytes.
    fn save_download(&self, user: &str, _app: &str, url: &str) -> Result<String, String> {
        use iyakki_web::fetch::{fetch_following, Request};
        if !name_ok(user) {
            return Err("that is not a person's name".into());
        }
        let u = iyakki_web::url::Url::parse(url).map_err(|e| format!("that address cannot be used: {e}"))?;
        let allow = |h: &str| self.known_bad(h).is_none() && self.allows_host(user, h);
        if !allow(&u.host) {
            return Err(format!("your account may not open files from {}", u.host));
        }
        let fetch = self.fetch(user);
        let (_, r) = fetch_following(&*fetch, Request::get(&u), &allow, None)?;
        if r.status != 200 {
            return Err(format!("the site answered {} instead of the file", r.status));
        }
        let size = r.content_length.map_or(r.body.len() as u64, |l| l.max(r.body.len() as u64));
        let mb = |n: u64| format!("{:.1} MB", n as f64 / (1u64 << 20) as f64);
        if size > iyakki_core_browser::MAX_DOWNLOAD as u64 {
            return Err(format!("the file is {}, too big to save here (the limit is {})", mb(size), mb(iyakki_core_browser::MAX_DOWNLOAD as u64)));
        }
        if r.body.len() as u64 != size {
            return Err("only part of the file arrived, so nothing was saved".into());
        }
        let folder = iyakki_approot::default_folder_of(iyakki_approot::StandardUse::BrowserDownload);
        let dir = crate::scope::home_root_for_writes(user, &self.dir).join(folder);
        let name = iyakki_core_browser::save_into_folder(&dir, &iyakki_core_browser::file_name_of(&u), &r.body)?;
        Ok(format!("Saved to {folder}/{name}"))
    }
    fn audit(&self, user: &str, app: &str, event: &str, detail: &str) {
        let line = format!("{app}: {detail}");
        match lk(&self.audit).clone() {
            Some(f) => f(user, event, &line),
            None => log::info!("{event} {user} {line}"),
        }
    }
}

impl Embedded {
    pub fn sessions(&self) -> &LocalBrowserSessions {
        &self.sessions
    }

    /// Where the shell's audit log gets a line: `(person, event, detail)`.
    pub fn set_audit(&self, f: AuditFn) {
        *lk(&self.shared.audit) = Some(f);
    }

    /// The account policy: `(person, host)` is allowed or not.
    pub fn set_policy(&self, f: PolicyFn) {
        *lk(&self.shared.policy) = Some(f);
    }
}

/// The embedded browser of the machine whose data folder this is.
pub fn for_dir(dir: &Path) -> Arc<Embedded> {
    static ALL: OnceLock<Mutex<HashMap<PathBuf, Arc<Embedded>>>> = OnceLock::new();
    let mut m = lk(ALL.get_or_init(|| Mutex::new(HashMap::new())));
    m.entry(dir.to_path_buf())
        .or_insert_with(|| {
            let shared = Arc::new(Shared { dir: dir.to_path_buf(), fetch: OnceLock::new(), audit: Mutex::new(None), policy: Mutex::new(None) });
            Arc::new(Embedded { sessions: LocalBrowserSessions::new(shared.clone()), shared })
        })
        .clone()
}

/// The embedded browser of a data folder with a chosen transport (tests: a fake web).
#[cfg(test)]
pub(crate) fn with_fetch(dir: &Path, fetch: Arc<dyn Fetch>) -> Arc<Embedded> {
    let shared = Arc::new(Shared { dir: dir.to_path_buf(), fetch: OnceLock::new(), audit: Mutex::new(None), policy: Mutex::new(None) });
    let _ = shared.fetch.set(fetch);
    Arc::new(Embedded { sessions: LocalBrowserSessions::new(shared.clone()), shared })
}

/// The device's embedded browser as a shared handle (`Arc<dyn BrowserSessions>`), for the web service's tile host: every call goes to the same
/// [`LocalBrowserSessions`] the shell's views use, so a tile's views are counted, switched and judged like any app's.
pub struct SharedSessions(pub Arc<Embedded>);

impl iyakki_core_api::BrowserSessions for SharedSessions {
    fn enabled(&self, user: &str) -> bool {
        self.0.sessions().enabled(user)
    }
    fn set_enabled(&self, user: &str, on: bool) -> iyakki_core_api::browsersession::BrowserResult<()> {
        self.0.sessions().set_enabled(user, on)
    }
    fn open_views(&self, user: &str) -> usize {
        self.0.sessions().open_views(user)
    }
    fn open(&self, user: &str, app: &str, spec: &iyakki_core_api::browsersession::OpenSpec) -> iyakki_core_api::browsersession::BrowserResult<iyakki_core_api::browsersession::SessionId> {
        self.0.sessions().open(user, app, spec)
    }
    fn close(&self, user: &str, app: &str, id: iyakki_core_api::browsersession::SessionId) {
        self.0.sessions().close(user, app, id)
    }
    fn navigate(&self, user: &str, app: &str, id: iyakki_core_api::browsersession::SessionId, nav: &iyakki_core_api::browsersession::Navigate) -> iyakki_core_api::browsersession::BrowserResult<()> {
        self.0.sessions().navigate(user, app, id, nav)
    }
    fn input(&self, user: &str, app: &str, id: iyakki_core_api::browsersession::SessionId, input: &iyakki_core_api::browsersession::Input) -> iyakki_core_api::browsersession::BrowserResult<()> {
        self.0.sessions().input(user, app, id, input)
    }
    fn find(&self, user: &str, app: &str, id: iyakki_core_api::browsersession::SessionId, query: &str, forward: bool) -> iyakki_core_api::browsersession::BrowserResult<iyakki_core_api::browsersession::FindState> {
        self.0.sessions().find(user, app, id, query, forward)
    }
    fn state(&self, user: &str, app: &str, id: iyakki_core_api::browsersession::SessionId) -> iyakki_core_api::browsersession::BrowserResult<iyakki_core_api::browsersession::PageState> {
        self.0.sessions().state(user, app, id)
    }
    fn frame(&self, user: &str, app: &str, id: iyakki_core_api::browsersession::SessionId, since: u64) -> iyakki_core_api::browsersession::BrowserResult<Option<iyakki_core_api::browsersession::Frame>> {
        self.0.sessions().frame(user, app, id, since)
    }
    fn prompts(&self, user: &str, app: &str, id: iyakki_core_api::browsersession::SessionId) -> Vec<iyakki_core_api::browsersession::Prompt> {
        self.0.sessions().prompts(user, app, id)
    }
    fn answer_prompt(&self, user: &str, app: &str, id: iyakki_core_api::browsersession::SessionId, prompt: u64, allow: bool) -> iyakki_core_api::browsersession::BrowserResult<()> {
        self.0.sessions().answer_prompt(user, app, id, prompt, allow)
    }
    fn waiting_prompts(&self, user: &str) -> Vec<iyakki_core_api::browsersession::WaitingPrompt> {
        self.0.sessions().waiting_prompts(user)
    }
}

#[cfg(test)]
mod download_tests {
    use super::*;
    use iyakki_web::fetch::Response;
    use iyakki_web::url::Url;

    struct Web {
        status: u16,
        body: Vec<u8>,
        announced: Option<u64>,
        asked: Mutex<Vec<String>>,
    }
    impl Fetch for Web {
        fn get(&self, url: &Url) -> Result<Response, String> {
            lk(&self.asked).push(url.host.clone());
            if url.host == "down.example" {
                return Err("the connection failed".into());
            }
            Ok(Response { status: self.status, body: self.body.clone(), content_length: self.announced, content_type: "application/zip".into(), ..Response::default() })
        }
    }

    fn setup(tag: &str, web: Web) -> (Arc<Embedded>, Arc<Web>, PathBuf) {
        let dir = crate::testdir::outside_project("embdl", tag);
        let web = Arc::new(web);
        (with_fetch(&dir, web.clone()), web, dir)
    }
    fn ok_web(body: &[u8]) -> Web {
        Web { status: 200, body: body.to_vec(), announced: None, asked: Mutex::new(Vec::new()) }
    }
    fn downloads(dir: &Path, user: &str) -> PathBuf {
        crate::scope::home_root_for_writes(user, dir).join("Downloads")
    }

    #[test]
    fn a_download_the_person_allowed_is_fetched_by_the_core_and_saved_into_their_own_downloads() {
        let (e, web, dir) = setup("ok", ok_web(b"PK\x03\x04data"));
        let said = e.shared.save_download("alice", "demo", "https://files.example/a/f.zip?x=1").unwrap();
        assert!(said.contains("Downloads") && said.contains("f.zip"), "{said}");
        assert_eq!(std::fs::read(downloads(&dir, "alice").join("f.zip")).unwrap(), b"PK\x03\x04data");
        assert_eq!(lk(&web.asked).as_slice(), ["files.example"]);
        // the same name again never covers the first file
        e.shared.save_download("alice", "demo", "https://files.example/a/f.zip").unwrap();
        assert!(downloads(&dir, "alice").join("f (1).zip").exists());
        assert!(!downloads(&dir, "bob").exists(), "another person's folder is not touched");
    }

    #[test]
    fn a_host_the_account_may_not_reach_and_a_wrong_person_name_save_nothing_and_say_why() {
        let (e, web, dir) = setup("deny", ok_web(b"x"));
        e.set_policy(Arc::new(|_, h| h != "blocked.example"));
        let err = e.shared.save_download("alice", "demo", "https://blocked.example/f.zip").unwrap_err();
        assert!(err.contains("blocked.example"), "{err}");
        assert!(e.shared.save_download("../x", "demo", "https://files.example/f.zip").is_err());
        assert!(e.shared.save_download("alice", "demo", "not an address").is_err());
        assert!(lk(&web.asked).is_empty(), "nothing was fetched");
        assert!(!downloads(&dir, "alice").exists());
    }

    #[test]
    fn a_failed_fetch_a_bad_status_a_part_file_and_a_too_big_file_each_say_so_and_leave_no_file() {
        let (e, _, dir) = setup("fail", ok_web(b"x"));
        let err = e.shared.save_download("alice", "demo", "https://down.example/f.zip").unwrap_err();
        assert!(err.contains("connection failed"), "{err}");
        let (e2, _, dir2) = setup("404", Web { status: 404, ..ok_web(b"gone") });
        let err = e2.shared.save_download("alice", "demo", "https://files.example/f.zip").unwrap_err();
        assert!(err.contains("404"), "{err}");
        let (e3, _, dir3) = setup("part", Web { announced: Some(5_000_000), ..ok_web(b"start") });
        let err = e3.shared.save_download("alice", "demo", "https://files.example/f.zip").unwrap_err();
        assert!(err.contains("only part"), "{err}");
        let (e4, _, dir4) = setup("big", Web { announced: Some(iyakki_core_browser::MAX_DOWNLOAD as u64 + 1), ..ok_web(b"start") });
        let err = e4.shared.save_download("alice", "demo", "https://files.example/f.zip").unwrap_err();
        assert!(err.contains("MB") && err.contains("too big"), "{err}");
        for d in [dir, dir2, dir3, dir4] {
            assert!(!downloads(&d, "alice").join("f.zip").exists());
        }
    }

    /// F-SDK-9997a, a real service (2026-12-19): the person's own transport (the HTTP client behind the limits, the filter and the known-bad list)
    /// asks a real HTTP server (python's `http.server` in a process of its own) for a real file, a redirect and a missing file.
    #[test]
    fn a_download_from_a_real_http_server_is_saved_whole_follows_a_redirect_and_says_404() {
        let root = iyakki_testkit::TestRoot::new("dlreal");
        let www = root.dir("www");
        let bytes: Vec<u8> = (0..200_000u32).map(|i| (i.wrapping_mul(31) >> 3) as u8).collect();
        std::fs::write(www.join("pack.zip"), &bytes).unwrap();
        let script = format!("{}\n", iyakki_testkit::realsvc::STATIC_FILES);
        let Some(svc) = iyakki_testkit::PyHttp::start(&script, root.path()) else { return };
        // the served folder is root/www (made by `start`): the file is already in it
        let dir = root.dir("data");
        let e = for_dir(&dir);
        let said = e.shared.save_download("alice", "demo", &svc.url("/pack.zip")).unwrap();
        assert!(said.contains("Downloads/pack.zip"), "{said}");
        assert_eq!(std::fs::read(downloads(&dir, "alice").join("pack.zip")).unwrap(), bytes, "every byte of the real answer");
        // a second save never covers the first
        e.shared.save_download("alice", "demo", &svc.url("/pack.zip")).unwrap();
        assert!(downloads(&dir, "alice").join("pack (1).zip").exists());
        // a folder address makes python redirect to the address with a slash: the redirect is followed
        std::fs::create_dir_all(www.join("sub")).unwrap();
        std::fs::write(www.join("sub").join("index.html"), b"<p>hi</p>").unwrap();
        let said = e.shared.save_download("alice", "demo", &svc.url("/sub")).unwrap();
        assert!(said.contains("Saved to"), "{said}");
        // a file that is not there: the real 404 is said and nothing is written
        let err = e.shared.save_download("alice", "demo", &svc.url("/nothing.zip")).unwrap_err();
        assert!(err.contains("404"), "{err}");
        assert!(!downloads(&dir, "alice").join("nothing.zip").exists());
        // the account policy still comes first: the real server is never asked for a host the account may not reach
        e.set_policy(Arc::new(|_, h| h != "127.0.0.1"));
        assert!(e.shared.save_download("alice", "demo", &svc.url("/pack.zip")).unwrap_err().contains("may not open files"));
        // a stopped server: the connection failure is said, not a made-up file
        drop(svc);
        e.set_policy(Arc::new(|_, _| true));
        assert!(e.shared.save_download("alice", "demo", "http://127.0.0.1:9/x.zip").is_err());
    }
}
