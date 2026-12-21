//! F-SDK-1423 over a REAL instance side: the program `iyakki-connect` asks `/connect` of a real `iyakki-remote` server over real TLS on the loopback
//! with the certificate pin, and the mode plan follows the answer (own-browser page served, 404 while client connections are off, a wrong pin, nothing
//! listening). The gate and the screen are made-up (the machine is not a core); the server, the TLS handshake, the pin check, the route and the
//! connect program's probe and plan are the real code. No sleeps.

use std::sync::Arc;
use std::time::Duration;

use iyakki_agent::clientlink as link;
use iyakki_connect::mode::{plan, probe, Mode, Probe};
use iyakki_core_api::appcaps::Approval;
use iyakki_core_api::broker::{ApprovalLookup, Broker, CardAnswer, CardAsk, Caller, MemoryLog};
use iyakki_link::cloudclient::{Pin, Target};
use iyakki_remote::clientsession::{CallHandler, ClientEndpoint, FailLimit};
use iyakki_remote::screen::{Gate, LoginError, Screen};
use iyakki_remote::server::{Config, Server};

struct G(Arc<ClientEndpoint>);
impl Gate for G {
    fn login(&self, _: &str, _: &str) -> Result<Box<dyn Screen>, LoginError> {
        Err(LoginError::Invalid)
    }
    fn client_endpoint(&self) -> Option<&ClientEndpoint> {
        Some(&self.0)
    }
}

struct Book;
impl ApprovalLookup for Book {
    fn approval(&self, _: &str) -> Option<Approval> {
        None
    }
}
struct NoAsk;
impl CardAsk for NoAsk {
    fn ask(&self, _: &Caller, _: &str, _: &str) -> CardAnswer {
        CardAnswer::Unavailable
    }
}
struct Calls;
impl CallHandler for Calls {
    fn role_allows(&self, _: &str, _: &str) -> bool {
        true
    }
    fn perform(&self, _: &str, c: &str, _: Option<&str>) -> Result<String, String> {
        Ok(c.into())
    }
}

struct Inst {
    _srv: Server,
    target: Target,
    data: std::path::PathBuf,
    _root: iyakki_testkit::TestRoot,
}

fn instance(tag: &str, enabled: bool) -> Inst {
    let root = iyakki_testkit::TestRoot::new(tag);
    let dir = root.path().to_path_buf();
    let data = dir.join("data");
    std::fs::create_dir_all(&data).unwrap();
    link::set_enabled(&data, enabled).unwrap();
    let log = Arc::new(MemoryLog::new(100));
    let broker = Arc::new(Broker::new(Arc::new(Book), Arc::new(NoAsk), log, Arc::new(|| iyakki_agent::clock::now_unix())));
    let ep = Arc::new(ClientEndpoint::with_limit(&data, broker, Arc::new(Calls), Arc::new(|_: &str, _: &str, _: &str| {}), FailLimit::new(50, Duration::from_secs(60))));
    let id = iyakki_remote::tls::identity_on(&dir.join("tls"), &["localhost".to_string()], "remote-connect-probe-test").unwrap();
    let srv = Server::start(Config { addr: "127.0.0.1:0".into(), tls: Some(id.config) }, Arc::new(G(ep))).unwrap();
    let target = Target { addr: format!("127.0.0.1:{}", srv.local_addr().port()), pin: Pin::parse(&id.fingerprint).unwrap() };
    Inst { _srv: srv, target, data, _root: root }
}

#[test]
fn the_connect_program_probes_a_real_instance_over_pinned_tls_and_the_plan_follows_the_answer() {
    // client connections on: the own-browser page is served, the program keeps the mode it was asked for
    let on = instance("on", true);
    let p = probe(&on.target);
    assert_eq!(p, Probe::Served, "{p:?}");
    let plan_on = plan(Mode::Browser, &p, &on.target.addr);
    assert_eq!((plan_on.shown, plan_on.direct.clone(), plan_on.notice.clone()), (Mode::Browser, None, None));

    // client connections off: 404 for the page, said in words, and the plan falls back to the picture loudly with the address to open
    link::set_enabled(&on.data, false).unwrap();
    let p = probe(&on.target);
    match &p {
        Probe::NotServed(w) => assert!(w.contains("404") && w.contains("off there"), "{w}"),
        other => panic!("{other:?}"),
    }
    let plan_off = plan(Mode::Browser, &p, &on.target.addr);
    assert_eq!(plan_off.shown, Mode::Pixel);
    assert_eq!(plan_off.direct.as_deref(), Some(format!("https://{}{}", on.target.addr, Mode::Pixel.path()).as_str()));
    assert!(plan_off.notice.as_deref().unwrap().contains("not available") && plan_off.notice.unwrap().contains("fingerprint"));

    // a wrong pin: the handshake is refused, nothing is served, the reason is a sentence and the plan falls back
    link::set_enabled(&on.data, true).unwrap();
    let wrong = Target { addr: on.target.addr.clone(), pin: Pin([9u8; 32]) };
    let p = probe(&wrong);
    assert!(matches!(&p, Probe::NotServed(w) if !w.is_empty()), "{p:?}");
    assert_eq!(plan(Mode::Browser, &p, &wrong.addr).shown, Mode::Pixel);

    // the pixel and frame modes need no probe answer and open the instance's own pages
    assert_eq!(plan(Mode::Pixel, &Probe::Served, &on.target.addr).shown, Mode::Pixel);

    // nothing listening: a sentence, not a hang
    let gone = { let i = instance("gone", true); i.target.clone() };
    let t0 = std::time::Instant::now();
    let p = probe(&gone);
    assert!(matches!(p, Probe::NotServed(_)));
    assert!(t0.elapsed() < Duration::from_secs(10));
}
