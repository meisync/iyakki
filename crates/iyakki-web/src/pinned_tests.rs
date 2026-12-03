//! F-SDK-9101 (test first): every transport wrapper hands `Fetch::get_pinned` on to the transport below it, so the address the frame checked reaches the connection
//! (no DNS rebinding between the check and the connection). A wrapper that gates a request (the known-bad list) still gates a pinned one before anything is sent.
//! To remove: delete this file and the `get_pinned` methods of the wrappers (they then answer `PIN_UNSUPPORTED` as before).

use crate::badsites::{BadSiteFetch, BadSites, Guard};
use crate::cache::{ArcFetch, CachedFetch, UserCaches};
use crate::fetch::{Fetch, Request, Response, PIN_UNSUPPORTED};
use crate::net::{Budget, Limiter, LimitedFetch};
use crate::netstats::TimedFetch;
use crate::url::Url;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};

/// A transport that can connect to a chosen address: it keeps what it was asked and refuses a plain `get`, so a wrapper that forgets to forward shows up.
#[derive(Default)]
struct Pinning {
    pinned: Mutex<Vec<(String, IpAddr)>>,
    plain: Mutex<usize>,
}

impl Fetch for Pinning {
    fn get(&self, _url: &Url) -> Result<Response, String> {
        *self.plain.lock().unwrap() += 1;
        Err("a plain get was used instead of the pinned one".into())
    }
    fn get_pinned(&self, url: &Url, addr: IpAddr) -> Result<Response, String> {
        self.pinned.lock().unwrap().push((url.to_string(), addr));
        Ok(Response { status: 200, body: b"pinned".to_vec(), content_type: "text/plain".into(), ..Default::default() })
    }
}

fn url() -> Url {
    Url::parse("http://news.example/page").unwrap()
}

fn addr() -> IpAddr {
    "93.184.216.34".parse().unwrap()
}

fn dir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("iyakki-pinned-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

fn answered<F: Fetch + ?Sized>(f: &F, inner: &Pinning) {
    let r = f.get_pinned(&url(), addr()).unwrap_or_else(|e| panic!("the wrapper did not forward the pinned call: {e}"));
    assert_eq!(r.body, b"pinned");
    assert_eq!(inner.pinned.lock().unwrap().as_slice(), &[("http://news.example/page".to_string(), addr())], "the connection was asked to go to the checked address");
    assert_eq!(*inner.plain.lock().unwrap(), 0, "no plain get that would resolve the name again");
}

#[test]
fn the_cache_the_shared_handle_and_the_user_caches_forward_the_pinned_call() {
    let inner = Arc::new(Pinning::default());
    answered(&CachedFetch::new(ArcFetch(inner.clone()), dir("cache")), &inner);
    let inner = Arc::new(Pinning::default());
    answered(&ArcFetch(inner.clone()), &inner);
    let inner = Arc::new(Pinning::default());
    answered(&UserCaches::new(inner.clone(), dir("users"), Budget::OFF), &inner);
}

#[test]
fn the_limiter_the_timer_and_the_blocker_lists_forward_the_pinned_call() {
    let inner = Arc::new(Pinning::default());
    answered(&LimitedFetch::new(ArcFetch(inner.clone()), Arc::new(Limiter::new(4, 8))), &inner);
    let inner = Arc::new(Pinning::default());
    answered(&TimedFetch::new(ArcFetch(inner.clone())), &inner);
    let inner = Arc::new(Pinning::default());
    answered(&BadSiteFetch::new(inner.clone(), Arc::new(Guard::default())), &inner);
    let inner = Arc::new(Pinning::default());
    answered(&crate::blocker_state::FilteredFetch::new(inner.clone(), crate::blocker_state::Filter::new()), &inner);
    let inner = Arc::new(Pinning::default());
    let allow: Arc<dyn Fn(&str) -> bool + Send + Sync> = Arc::new(|_| true);
    answered(&*crate::preload::Preloader::new(inner.clone(), &url(), allow, None, 1), &inner);
}

#[test]
fn a_listed_site_is_refused_for_a_pinned_call_before_anything_is_sent() {
    let inner = Arc::new(Pinning::default());
    let guard = Arc::new(Guard::default());
    let mut list = BadSites::default();
    list.read_text("news.example\n");
    guard.set(list, true);
    let f = BadSiteFetch::new(inner.clone(), guard);
    let r = f.get_pinned(&url(), addr());
    let shown = match &r {
        Ok(resp) => String::from_utf8_lossy(&resp.body).to_string(),
        Err(e) => e.clone(),
    };
    assert!(shown.contains("known-bad"), "the listed site is not opened: {shown}");
    assert!(inner.pinned.lock().unwrap().is_empty(), "nothing was sent to the site");
    assert_ne!(r.err().as_deref(), Some(PIN_UNSUPPORTED));
    let _ = Request::get(&url());
}

/// F-SDK-1751 (test first): `Fetch::post` sends a POST with the given type and body through `send`; a transport that only reads refuses it in words (the default), and the
/// wrappers hand the request on (a listed site is refused before anything is sent).
#[test]
fn a_post_goes_through_send_with_its_type_and_body_and_a_reading_transport_refuses_it_in_words() {
    struct Reads;
    impl Fetch for Reads {
        fn get(&self, _url: &Url) -> Result<Response, String> {
            Ok(Response { status: 200, ..Default::default() })
        }
    }
    let e = Reads.post(&url(), "application/x-www-form-urlencoded", b"a=1").unwrap_err();
    assert!(e.contains("only read pages"), "{e}");

    #[derive(Default)]
    struct Sends(Mutex<Vec<Request>>);
    impl Fetch for Sends {
        fn get(&self, _url: &Url) -> Result<Response, String> {
            Err("a post must not use get".into())
        }
        fn send(&self, req: &Request) -> Result<Response, String> {
            self.0.lock().unwrap().push(req.clone());
            Ok(Response { status: 200, body: b"sent".to_vec(), ..Default::default() })
        }
    }
    let inner = Arc::new(Sends::default());
    let r = inner.post(&url(), "application/x-www-form-urlencoded", b"q=rust").unwrap();
    assert_eq!(r.body, b"sent");
    let seen = inner.0.lock().unwrap().clone();
    assert_eq!((seen[0].method.as_str(), seen[0].content_type.as_str(), seen[0].body.as_slice()), ("POST", "application/x-www-form-urlencoded", &b"q=rust"[..]));
    // through a wrapper, and a listed site is refused before anything is sent
    let guard = Arc::new(Guard::default());
    let wrapped = BadSiteFetch::new(inner.clone(), guard.clone());
    wrapped.post(&url(), "text/plain", b"x").unwrap();
    assert_eq!(inner.0.lock().unwrap().len(), 2);
    let mut list = BadSites::default();
    list.read_text("news.example\n");
    guard.set(list, true);
    let shown = match wrapped.post(&url(), "text/plain", b"x") {
        Ok(resp) => String::from_utf8_lossy(&resp.body).to_string(),
        Err(e) => e,
    };
    assert!(shown.contains("known-bad"), "{shown}");
    assert_eq!(inner.0.lock().unwrap().len(), 2, "nothing was sent to the listed site");
}
