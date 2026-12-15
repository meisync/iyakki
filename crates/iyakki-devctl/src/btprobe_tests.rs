use super::*;
use crate::btfake::{scripted, FakeTransport, PipeEnd};
use crate::btlink::{LinkManager, ManualClock};
use crate::obex::{encode_headers, Header};
use std::sync::{Arc, Mutex};

const ADDR: &str = "AA:BB:CC:DD:EE:FF";

fn hex(s: &str) -> Vec<u8> {
    let c: Vec<char> = s.chars().filter(|c| !c.is_whitespace()).collect();
    c.chunks(2).map(|p| u8::from_str_radix(&p.iter().collect::<String>(), 16).unwrap()).collect()
}

const MAS_ANSWER: &str = "070001005c0059355735550900000a000100030900013503191132090004351135031901003505190003080b350319000809000935083506191134090104090100250b534d532f4d4d53204d73670903150800090316080e0903170a0000007f00";
const HFP_ANSWER: &str = "07000100540051354f354d0900000a00010005090001350619111f191203090004350c35031901003505190003080d0900093508350619111e090107090100251148616e647366726565204761746577617909031109003500";
const PBAP_ANSWER: &str = "070001005e005b355935570900000a00010006090001350319112f090004351135031901003505190003080f350319000809000935083506191130090102090100251450686f6e65626f6f6b2041636365737320505345090200091005090314080300";
const EMPTY_ANSWER: &str = "07000100050002350000";

fn resp(code: u8, hs: &[Header]) -> Vec<u8> {
    let mut p = vec![code, 0, 0];
    p.extend(encode_headers(hs));
    let n = p.len() as u16;
    p[1..3].copy_from_slice(&n.to_be_bytes());
    p
}

fn connect_ok() -> Vec<u8> {
    hex("a0 000c 10 00 2000 cb 00000005")
}

fn sdp(map: bool, hfp: bool, pbap: bool) -> PipeEnd {
    scripted(move |req: &[u8]| {
        let a = match u16::from_be_bytes([req[8], req[9]]) {
            0x1132 if map => MAS_ANSWER,
            0x111f if hfp => HFP_ANSWER,
            0x112f if pbap => PBAP_ANSWER,
            _ => EMPTY_ANSWER,
        };
        let mut a = hex(a);
        a[1..3].copy_from_slice(&req[1..3]);
        vec![a]
    })
}

const LISTING: &str = "<MAP-msg-listing version=\"1.0\"><msg handle=\"0001\" subject=\"secret words\" sender_addressing=\"+4915112345678\" type=\"SMS_GSM\" read=\"no\" sent=\"no\"/><msg handle=\"0002\" subject=\"more\" sender_addressing=\"+4915198765432\" type=\"SMS_GSM\" read=\"yes\" sent=\"no\"/></MAP-msg-listing>";

fn mas(refuse: bool) -> PipeEnd {
    scripted(move |req: &[u8]| match req[0] {
        0x80 if refuse => vec![hex("c3 0003")],
        0x80 => vec![connect_ok()],
        0x85 => vec![resp(0xA0, &[])],
        0x83 => vec![resp(0xA0, &[Header::EndOfBody(LISTING.as_bytes().to_vec())])],
        _ => vec![resp(0xC0, &[])],
    })
}

fn pse() -> PipeEnd {
    scripted(|req: &[u8]| match req[0] {
        0x80 => vec![connect_ok()],
        // the size only: no body, the application parameters carry PhonebookSize (tag 08, two bytes) = 120
        0x83 => vec![resp(0xA0, &[Header::AppParams(vec![0x08, 0x02, 0x00, 0x78])])],
        _ => vec![resp(0xC0, &[])],
    })
}

fn ag(log: Arc<Mutex<Vec<String>>>) -> PipeEnd {
    scripted(move |req: &[u8]| {
        log.lock().unwrap().push(String::from_utf8_lossy(req).trim().to_string());
        match req {
            b"AT+BRSF=52\r" => vec![b"\r\n+BRSF: 871\r\n\r\nOK\r\n".to_vec()],
            b"AT+CIND=?\r" => vec![b"\r\n+CIND: (\"service\",(0,1)),(\"call\",(0,1)),(\"callsetup\",(0-3)),(\"callheld\",(0-2))\r\n\r\nOK\r\n".to_vec()],
            b"AT+CIND?\r" => vec![b"\r\n+CIND: 1,0,0,0\r\n\r\nOK\r\n".to_vec()],
            b"AT+CLCC\r" => vec![b"\r\n+CLCC: 1,1,4,0,0,\"+4915100000000\",145\r\n\r\nOK\r\n".to_vec()],
            _ => vec![b"\r\nOK\r\n".to_vec()],
        }
    })
}

fn rig(map: bool, hfp: bool, pbap: bool, refuse_map: bool) -> (LinkManager, Arc<FakeTransport>, Arc<Mutex<Vec<String>>>, Arc<Mutex<Vec<String>>>) {
    let t = Arc::new(FakeTransport::new());
    t.on_sdp(move || Ok(Box::new(sdp(map, hfp, pbap))));
    t.on_rfcomm(11, move || Ok(Box::new(mas(refuse_map))));
    t.on_rfcomm(15, || Ok(Box::new(pse())));
    let log = Arc::new(Mutex::new(Vec::new()));
    let l2 = log.clone();
    t.on_rfcomm(13, move || Ok(Box::new(ag(l2.clone()))));
    let audit = Arc::new(Mutex::new(Vec::new()));
    let a2 = audit.clone();
    let m = LinkManager::new(t.clone(), Arc::new(ManualClock::new()), Arc::new(move |l: &str| a2.lock().unwrap().push(l.to_string())));
    (m, t, log, audit)
}

#[test]
fn a_full_phone_prints_what_it_offers_and_each_first_message_result() {
    let (m, _t, log, _a) = rig(true, true, true, false);
    let r = probe(&m, "Pixel", ADDR);
    let text = r.text();
    let expect = [
        "Phone: Pixel (AA:BB:CC:DD:EE:FF)",
        "Services the phone offers:",
        "  message access (MAP): RFCOMM channel 11, profile 0x1134 version 1.4, name \"SMS/MMS Msg\", message types: SMS, MMS",
        "  hands-free (HFP): RFCOMM channel 13, profile 0x111e version 1.7, name \"Handsfree Gateway\"",
        "  phone book (PBAP): RFCOMM channel 15, profile 0x1130 version 1.2, name \"Phonebook Access PSE\", OBEX over L2CAP PSM 0x1005",
        "MAP: worked. The inbox lists 2 messages.",
        "PBAP: worked. The phone book holds 120 entries.",
        "HFP: worked. The phone's features are 0x367. Call state: no call. Calls listed: 1.",
        "Result: 3 of 3 profiles worked.",
    ];
    assert_eq!(text.lines().collect::<Vec<_>>(), expect, "\n{text}");
    assert_eq!((r.worked, r.failed), (3, 0));
    // the probe only reads: it never dials, answers or sends
    assert!(log.lock().unwrap().iter().all(|l| !l.starts_with("ATD") && l != "ATA" && l != "AT+CHUP"), "{:?}", log.lock().unwrap());
}

#[test]
fn the_report_never_prints_message_text_names_or_numbers() {
    let (m, ..) = rig(true, true, true, false);
    let text = probe(&m, "Pixel", ADDR).text();
    for secret in ["secret words", "+4915112345678", "+4915100000000", "more"] {
        assert!(!text.contains(secret), "{secret} in {text}");
    }
}

#[test]
fn a_phone_that_refuses_message_access_says_what_to_allow_and_the_other_profiles_still_run() {
    let (m, _t, _l, audit) = rig(true, true, true, true);
    let r = probe(&m, "Pixel", ADDR);
    let text = r.text();
    assert!(text.contains("MAP: FAILED. the phone says this is not allowed (allow message or contact access on the phone)"), "{text}");
    assert!(text.contains("PBAP: worked.") && text.contains("HFP: worked."), "{text}");
    assert!(text.ends_with("Result: 2 of 3 profiles worked."), "{text}");
    assert_eq!((r.worked, r.failed), (2, 1));
    assert!(audit.lock().unwrap().iter().any(|l| l.starts_with("phone probe:") && l.contains("MAP")), "{:?}", audit.lock().unwrap());
}

#[test]
fn an_iphone_like_phone_has_no_message_service_and_that_is_not_a_failure_of_the_computer() {
    let (m, ..) = rig(false, true, true, false);
    let r = probe(&m, "iPhone", ADDR);
    let text = r.text();
    assert!(text.contains("MAP: not offered by this phone (an iPhone does not share messages with a computer)"), "{text}");
    assert_eq!((r.worked, r.failed), (2, 0));
    assert!(text.ends_with("Result: 2 of 2 offered profiles worked."), "{text}");
}

#[test]
fn a_phone_that_does_not_answer_at_all_is_one_failed_line_and_a_hint() {
    let t = Arc::new(FakeTransport::new());
    t.on_sdp(|| Err("the phone did not answer in time (is it near, with Bluetooth on?)".into()));
    let m = LinkManager::new(t, Arc::new(ManualClock::new()), Arc::new(|_: &str| {}));
    let r = probe(&m, "Pixel", ADDR);
    let text = r.text();
    assert!(text.contains("Service lookup: FAILED. the phone did not answer in time"), "{text}");
    assert!(text.ends_with("Result: 0 profiles could be tried."), "{text}");
    assert_eq!(r.failed, 1);
}

#[test]
fn a_bad_address_is_refused_before_any_socket() {
    let (m, t, ..) = rig(true, true, true, false);
    let r = probe(&m, "x", "nonsense");
    assert!(r.text().contains("not a Bluetooth address"), "{}", r.text());
    assert!(t.opens().is_empty());
}
