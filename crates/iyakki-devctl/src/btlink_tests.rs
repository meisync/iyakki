use super::*;
use crate::btfake::{scripted, FakeTransport, LinkHandle};
use std::sync::{Arc, Mutex};

const ADDR: &str = "AA:BB:CC:DD:EE:FF";
const OTHER: &str = "11:22:33:44:55:66";

fn hex(s: &str) -> Vec<u8> {
    let c: Vec<char> = s.chars().filter(|c| !c.is_whitespace()).collect();
    c.chunks(2).map(|p| u8::from_str_radix(&p.iter().collect::<String>(), 16).unwrap()).collect()
}

const MAS_ANSWER: &str = "070001005c0059355735550900000a000100030900013503191132090004351135031901003505190003080b350319000809000935083506191134090104090100250b534d532f4d4d53204d73670903150800090316080e0903170a0000007f00";
const HFP_ANSWER: &str = "07000100540051354f354d0900000a00010005090001350619111f191203090004350c35031901003505190003080d0900093508350619111e090107090100251148616e647366726565204761746577617909031109003500";
const PBAP_ANSWER: &str = "070001005e005b355935570900000a00010006090001350319112f090004351135031901003505190003080f350319000809000935083506191130090102090100251450686f6e65626f6f6b2041636365737320505345090200091005090314080300";
const EMPTY_ANSWER: &str = "07000100050002350000";

fn sdp(with_map: bool) -> crate::btfake::PipeEnd {
    scripted(move |req: &[u8]| {
        let class = u16::from_be_bytes([req[8], req[9]]);
        let a = match class {
            0x1132 if with_map => MAS_ANSWER,
            0x111f => HFP_ANSWER,
            0x112f => PBAP_ANSWER,
            _ => EMPTY_ANSWER,
        };
        let mut a = hex(a);
        a[1..3].copy_from_slice(&req[1..3]);
        vec![a]
    })
}

/// The phone side of an HFP channel; every command it saw goes in `log`.
fn hfp_ag(log: Arc<Mutex<Vec<String>>>) -> crate::btfake::PipeEnd {
    scripted(move |req: &[u8]| {
        log.lock().unwrap().push(String::from_utf8_lossy(req).trim().to_string());
        match req {
            b"AT+BRSF=52\r" => vec![b"\r\n+BRSF: 871\r\n\r\nOK\r\n".to_vec()],
            b"AT+CIND=?\r" => vec![b"\r\n+CIND: (\"service\",(0,1)),(\"call\",(0,1)),(\"callsetup\",(0-3)),(\"callheld\",(0-2))\r\n\r\nOK\r\n".to_vec()],
            b"AT+CIND?\r" => vec![b"\r\n+CIND: 1,0,0,0\r\n\r\nOK\r\n".to_vec()],
            b"AT+CLCC\r" => vec![b"\r\nOK\r\n".to_vec()],
            _ => vec![b"\r\nOK\r\n".to_vec()],
        }
    })
}

struct Rig {
    mgr: LinkManager,
    t: Arc<FakeTransport>,
    clock: Arc<ManualClock>,
    audit: Arc<Mutex<Vec<String>>>,
    hfp_log: Arc<Mutex<Vec<String>>>,
    handles: Arc<Mutex<Vec<LinkHandle>>>,
}

fn rig(with_map: bool) -> Rig {
    let t = Arc::new(FakeTransport::new());
    let hfp_log = Arc::new(Mutex::new(Vec::new()));
    let handles = Arc::new(Mutex::new(Vec::new()));
    t.on_sdp(move || Ok(Box::new(sdp(with_map))));
    let (l, h) = (hfp_log.clone(), handles.clone());
    t.on_rfcomm(13, move || {
        let p = hfp_ag(l.clone());
        h.lock().unwrap().push(p.handle());
        Ok(Box::new(p))
    });
    t.on_rfcomm(11, || {
        Ok(Box::new(scripted(|_| vec![hex("a0 000c 10 00 2000 cb 00000005")])))
    });
    t.on_rfcomm(15, || Ok(Box::new(scripted(|_| vec![hex("a0 000c 10 00 2000 cb 00000006")]))));
    let clock = Arc::new(ManualClock::new());
    let audit = Arc::new(Mutex::new(Vec::new()));
    let a2 = audit.clone();
    let mgr = LinkManager::new(t.clone(), clock.clone(), Arc::new(move |l: &str| a2.lock().unwrap().push(l.to_string())));
    Rig { mgr, t, clock, audit, hfp_log, handles }
}

#[test]
fn no_phone_chosen_is_one_sentence_and_nothing_is_opened() {
    let r = rig(true);
    assert_eq!(r.mgr.hfp().err().unwrap(), "no phone is chosen");
    assert_eq!(r.mgr.map_channel().err().unwrap(), "no phone is chosen");
    assert!(r.t.opens().is_empty());
    assert!(!r.mgr.connected());
}

#[test]
fn the_first_call_looks_up_the_services_then_connects_and_the_session_is_kept() {
    let r = rig(true);
    r.mgr.select(ADDR, "Pixel");
    let h = r.mgr.hfp().unwrap();
    assert_eq!(r.t.opens(), vec![format!("sdp {ADDR}"), format!("rfcomm {ADDR} 13")]);
    assert!(r.mgr.connected());
    // the second call reuses the open session: nothing new is opened, no second handshake
    let h2 = r.mgr.hfp().unwrap();
    assert!(Arc::ptr_eq(&h, &h2));
    assert_eq!(r.t.opens().len(), 2);
    assert_eq!(r.hfp_log.lock().unwrap().iter().filter(|l| l.starts_with("AT+BRSF")).count(), 1);
}

#[test]
fn the_service_lookup_is_kept_for_ten_minutes_then_asked_again() {
    let r = rig(true);
    r.mgr.select(ADDR, "Pixel");
    r.mgr.map_channel().unwrap();
    r.mgr.pbap_channel().unwrap();
    assert_eq!(r.t.opens().iter().filter(|o| o.starts_with("sdp")).count(), 1);
    r.clock.advance(OFFER_TTL_MS - 1);
    r.mgr.map_channel().unwrap();
    assert_eq!(r.t.opens().iter().filter(|o| o.starts_with("sdp")).count(), 1);
    r.clock.advance(2);
    r.mgr.map_channel().unwrap();
    assert_eq!(r.t.opens().iter().filter(|o| o.starts_with("sdp")).count(), 2);
}

#[test]
fn map_and_phone_book_channels_open_on_the_channel_numbers_the_phone_gave() {
    let r = rig(true);
    r.mgr.select(ADDR, "Pixel");
    let mut m = phonewire::MapClient::new(r.mgr.map_channel().unwrap());
    m.connect().unwrap();
    let mut p = phonewire::PbapClient::new(r.mgr.pbap_channel().unwrap());
    p.connect().unwrap();
    let o = r.t.opens();
    assert!(o.contains(&format!("rfcomm {ADDR} 11")) && o.contains(&format!("rfcomm {ADDR} 15")), "{o:?}");
}

#[test]
fn a_phone_without_a_message_record_says_so_in_words_and_marks_messages_unsupported() {
    let r = rig(false);
    r.mgr.select(ADDR, "iPhone");
    let e = r.mgr.map_channel().err().unwrap();
    assert!(e.contains("does not offer message access"), "{e}");
    assert!(!r.mgr.messages_supported());
    // calls still work
    assert!(r.mgr.hfp().is_ok());
    assert!(r.audit.lock().unwrap().iter().any(|l| l.contains("does not offer message access")));
}

#[test]
fn a_refused_connection_is_one_sentence_and_one_audit_line() {
    let r = rig(true);
    r.t.fail_rfcomm(11, "the phone refused the connection (allow message access for this computer on the phone)");
    r.mgr.select(ADDR, "Pixel");
    let e = r.mgr.map_channel().err().unwrap();
    assert!(e.contains("refused"), "{e}");
    let a = r.audit.lock().unwrap().clone();
    assert_eq!(a.len(), 1, "{a:?}");
    assert!(a[0].contains("refused") && a[0].starts_with("phone link:"), "{}", a[0]);
}

#[test]
fn a_phone_that_does_not_answer_the_service_lookup_is_a_sentence_and_an_audit_line() {
    let r = rig(true);
    r.t.on_sdp(|| Ok(Box::new(scripted(|_| vec![]))));
    r.mgr.select(ADDR, "Pixel");
    let e = r.mgr.hfp().err().unwrap();
    assert!(e.contains("did not answer"), "{e}");
    assert_eq!(r.audit.lock().unwrap().len(), 1);
}

#[test]
fn when_the_link_drops_it_comes_back_after_a_wait_that_doubles_up_to_a_minute() {
    let r = rig(true);
    r.mgr.select(ADDR, "Pixel");
    r.mgr.hfp().unwrap();
    let t0 = r.t.opens().len();
    // the phone goes away
    for h in r.handles.lock().unwrap().iter() {
        h.cut();
    }
    assert!(!r.mgr.connected());
    r.mgr.tick();
    assert_eq!(r.t.opens().len(), t0, "the first try waits two seconds");
    r.clock.advance(RETRY_FIRST_MS - 1);
    r.mgr.tick();
    assert_eq!(r.t.opens().len(), t0);
    // the phone is still away: the next channel refuses
    r.t.fail_rfcomm(13, "the phone refused the connection");
    r.clock.advance(1);
    r.mgr.tick();
    assert_eq!(r.t.opens().len(), t0 + 1, "one try, the lookup is still kept");
    // the wait is now doubled
    r.clock.advance(RETRY_FIRST_MS * 2 - 1);
    r.mgr.tick();
    assert_eq!(r.t.opens().len(), t0 + 1);
    // the phone is back
    let (l, h) = (r.hfp_log.clone(), r.handles.clone());
    r.t.on_rfcomm(13, move || {
        let p = hfp_ag(l.clone());
        h.lock().unwrap().push(p.handle());
        Ok(Box::new(p))
    });
    r.clock.advance(1);
    r.mgr.tick();
    assert!(r.mgr.connected());
    assert!(r.audit.lock().unwrap().iter().any(|l| l.contains("lost")));
}

#[test]
fn the_wait_never_passes_one_minute() {
    assert_eq!(retry_wait(0), RETRY_FIRST_MS);
    assert_eq!(retry_wait(1), RETRY_FIRST_MS * 2);
    assert_eq!(retry_wait(5), RETRY_MAX_MS);
    assert_eq!(retry_wait(60), RETRY_MAX_MS);
}

#[test]
fn an_action_during_the_wait_says_how_long_and_opens_nothing() {
    let r = rig(true);
    r.t.fail_rfcomm(13, "the phone refused the connection");
    r.mgr.select(ADDR, "Pixel");
    assert!(r.mgr.hfp().is_err());
    let n = r.t.opens().len();
    r.clock.advance(500);
    let e = r.mgr.hfp().err().unwrap();
    assert!(e.contains("trying again in 2 s") || e.contains("trying again in 1 s"), "{e}");
    assert_eq!(r.t.opens().len(), n);
}

#[test]
fn an_idle_session_is_asked_a_harmless_question_every_thirty_seconds() {
    let r = rig(true);
    r.mgr.select(ADDR, "Pixel");
    r.mgr.hfp().unwrap();
    r.clock.advance(KEEPALIVE_MS - 1);
    r.mgr.tick();
    assert_eq!(r.hfp_log.lock().unwrap().iter().filter(|l| *l == "AT+CLCC").count(), 0);
    r.clock.advance(1);
    r.mgr.tick();
    assert_eq!(r.hfp_log.lock().unwrap().iter().filter(|l| *l == "AT+CLCC").count(), 1);
    r.mgr.tick();
    assert_eq!(r.hfp_log.lock().unwrap().iter().filter(|l| *l == "AT+CLCC").count(), 1, "not again at once");
}

#[test]
fn a_dead_session_found_by_the_keep_alive_is_dropped_with_an_audit_line() {
    let r = rig(true);
    r.mgr.select(ADDR, "Pixel");
    r.mgr.hfp().unwrap();
    for h in r.handles.lock().unwrap().iter() {
        h.cut();
    }
    r.clock.advance(KEEPALIVE_MS);
    r.mgr.tick();
    assert!(!r.mgr.connected());
    assert!(r.audit.lock().unwrap().iter().any(|l| l.contains("lost")));
}

#[test]
fn only_one_phone_at_a_time_choosing_another_drops_the_first() {
    let r = rig(true);
    r.mgr.select(ADDR, "Pixel");
    r.mgr.hfp().unwrap();
    r.mgr.select(OTHER, "Galaxy");
    assert!(!r.mgr.connected());
    assert_eq!(r.mgr.selected().as_deref(), Some(OTHER));
    r.mgr.hfp().unwrap();
    assert!(r.t.opens().iter().any(|o| o == &format!("rfcomm {OTHER} 13")));
    // choosing the same phone again keeps its session
    let n = r.t.opens().len();
    r.mgr.select(OTHER, "Galaxy");
    r.mgr.hfp().unwrap();
    assert_eq!(r.t.opens().len(), n);
}

#[test]
fn a_session_that_failed_in_use_is_replaced_on_the_next_action() {
    let r = rig(true);
    r.mgr.select(ADDR, "Pixel");
    let h = r.mgr.hfp().unwrap();
    for x in r.handles.lock().unwrap().iter() {
        x.cut();
    }
    assert!(h.lock().unwrap().dial("+4915112345678").is_err());
    r.clock.advance(RETRY_FIRST_MS);
    let h2 = r.mgr.hfp().unwrap();
    assert!(!Arc::ptr_eq(&h, &h2));
}

#[test]
fn the_manual_clock_only_moves_when_told() {
    let c = ManualClock::new();
    assert_eq!(c.now_ms(), 0);
    c.advance(5);
    c.set(100);
    assert_eq!(c.now_ms(), 100);
}
