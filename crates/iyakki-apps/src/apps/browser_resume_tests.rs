//! F-SDK-9963a / F-SDK-9999a: the Browser hands the HOST of the page in front to the core's resume ticket and takes it back into the address bar. D-TRIAGE-3: never a path, a
//! query or a fragment; a restart never loads a page by itself. Over a made-up site; no network. To remove: delete this file and its `mod` line in browser.rs.
use super::*;
use crate::apps::tests::cx_with_admin_store;
use iyakki_web::fetch::{Fetch, Response};

struct Site;
impl Fetch for Site {
    fn get(&self, url: &Url) -> Result<Response, String> {
        if url.host == "s0.org" {
            Ok(Response { status: 200, content_type: "text/html".into(), body: b"<html><head><title>T</title></head><body><p>x</p></body></html>".to_vec(), ..Response::default() })
        } else {
            Err("connection refused".into())
        }
    }
}

fn cx(tag: &str) -> AppCx {
    let mut cx = cx_with_admin_store(tag);
    cx.web = Arc::new(Site);
    cx
}

fn settle(a: &mut BrowserApp, cx: &AppCx) {
    for _ in 0..24_000 {
        a.handle(&Event::Tick, cx);
        if !a.is_loading() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("the page never finished loading");
}

#[test]
fn the_browser_hands_over_only_the_host_of_its_page_and_never_a_path_or_a_query() {
    let cx = cx("b-resume-1");
    let mut a = BrowserApp::new(&cx);
    assert_eq!(a.resume_item(), None, "no page, nothing to hand over");
    a.open_url("https://s0.org/private/path?token=secret#frag", &cx);
    settle(&mut a, &cx);
    assert_eq!(a.resume_item().as_deref(), Some("state:host=s0.org"));
}

#[test]
fn a_new_browser_puts_the_host_in_the_address_bar_and_loads_nothing_by_itself() {
    let cx = cx("b-resume-2");
    let mut b = BrowserApp::new(&cx);
    b.open_item("state:host=s0.org", &cx);
    assert_eq!(b.field.value, "s0.org");
    assert!(!b.is_loading(), "a restart never loads a page");
    assert!(b.current_url().is_none());
}

#[test]
fn a_wrong_item_changes_nothing() {
    let cx = cx("b-resume-3");
    for bad in ["state:host=a/b", "state:host=a?x=1", "state:host=", "state:host=a b", "state:host=a;b", "state:path=x", "state:host=s0.org;bogus", "state:", "state:host=a#f", "state:host=user@h"] {
        let mut b = BrowserApp::new(&cx);
        let before = b.field.value.clone();
        b.open_item(bad, &cx);
        assert_eq!(b.field.value, before, "{bad}");
    }
}
