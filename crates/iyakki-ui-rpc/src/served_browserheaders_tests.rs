//! The pure parts of the served browser headers: what a wire request may be, that the answer goes there and back, and the refusing end.

use super::*;

fn wire(url: &str, method: &str) -> RequestWire {
    RequestWire { url: url.into(), method: method.into(), ..RequestWire::default() }
}

#[test]
fn a_wire_request_is_parsed_again_and_only_three_methods_are_sent() {
    assert!(wire("https://api.example.test/a", "get").into_request().is_ok());
    assert!(wire("https://api.example.test/a", "HEAD").into_request().is_ok());
    assert!(wire("https://api.example.test/a", "POST").into_request().is_ok());
    assert!(wire("https://api.example.test/a", "DELETE").into_request().is_err());
    assert!(wire("https://api.example.test/a", "CONNECT").into_request().is_err());
    assert!(wire("not an address", "GET").into_request().is_err());
    assert!(wire("file:///etc/passwd", "GET").into_request().is_err());
}

#[test]
fn the_body_is_base64_and_bounded_and_the_request_never_carries_headers_from_the_wire() {
    let mut w = wire("https://api.example.test/a", "POST");
    w.body = base64_encode(b"a=1&b=2");
    let r = w.clone().into_request().unwrap();
    assert_eq!(r.body, b"a=1&b=2");
    assert!(r.extra.0.is_empty(), "the screen set headers");
    w.body = "!!not base64!!".into();
    assert!(w.clone().into_request().is_err());
    w.body = base64_encode(&vec![0u8; MAX_BODY + 1]);
    assert!(w.into_request().is_err());
}

#[test]
fn the_request_goes_through_the_wire_form_and_back_without_its_extra_headers() {
    let url = Url::parse("https://api.example.test/a?x=1").unwrap();
    let mut r = Request::get(&url);
    r.cookie = "s=1".into();
    r.referer = "https://example.test/".into();
    r.extra = iyakki_web::ExtraHeaders(vec![("Authorization".into(), "Bearer not-a-real-token".into())]);
    let text = serde_json::to_string(&RequestWire::of(&r)).unwrap();
    assert!(!text.contains("not-a-real-token"), "a value is in the wire request");
    let back = serde_json::from_str::<RequestWire>(&text).unwrap().into_request().unwrap();
    assert_eq!(back.url, url);
    assert_eq!(back.cookie, "s=1");
    assert!(back.extra.0.is_empty());
}

#[test]
fn the_response_goes_through_the_wire_form_and_back() {
    let r = Response { status: 200, location: Some("/next".into()), content_type: "text/html".into(), set_cookies: vec!["a=b".into()], body: vec![0, 1, 2, 255], content_length: Some(4), max_age: Some(5), etag: "e".into(), headers: vec![("X-A".into(), "1".into())], ..Default::default() };
    let back = ResponseWire::of(&r).into_response().unwrap();
    assert_eq!((back.status, back.body.clone(), back.location.clone(), back.set_cookies.clone(), back.headers.clone()), (200, vec![0, 1, 2, 255], Some("/next".to_string()), vec!["a=b".to_string()], vec![("X-A".to_string(), "1".to_string())]));
    assert_eq!(back.max_age, Some(5));
}

#[test]
fn the_refusing_end_has_no_rules_sends_nothing_and_says_why_on_every_change() {
    let f = RefusingBrowserHeaders("the core has none".into());
    let s = f.open(std::path::Path::new("/x"), Arc::new(NoValues));
    assert!(s.list().is_empty());
    let rule = HeaderRule::default();
    assert_eq!(s.add(rule.clone(), "v").unwrap_err(), "the core has none");
    assert_eq!(s.update("a", rule, None).unwrap_err(), "the core has none");
    assert_eq!(s.set_enabled("a", true).unwrap_err(), "the core has none");
    assert_eq!(s.delete("a").unwrap_err(), "the core has none");
    assert!(f.send_headed(&Request::get(&Url::parse("https://a.example.test/").unwrap())).is_none());
    assert!(f.active_here(&Url::parse("https://a.example.test/").unwrap()).is_empty());
}

struct NoValues;
impl iyakki_agent_api::HeaderValues for NoValues {
    fn get(&self, _id: &str) -> Result<Option<String>, String> {
        Ok(None)
    }
    fn set(&self, _id: &str, _value: &str) -> Result<(), String> {
        Ok(())
    }
    fn delete(&self, _id: &str) -> Result<(), String> {
        Ok(())
    }
}
