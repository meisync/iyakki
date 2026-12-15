use super::*;
use crate::phoneprofile::ProfilePhone;
use iyakki_core_api::phone::PhoneLink;
use iyakki_devctl::btfake::{scripted, FakeTransport};
use iyakki_devctl::btlink::ManualClock;
use iyakki_devctl::obex::{encode_headers, Header};

const ADDR: &str = "AA:BB:CC:DD:EE:FF";

fn hex(s: &str) -> Vec<u8> {
    let c: Vec<char> = s.chars().filter(|c| !c.is_whitespace()).collect();
    c.chunks(2).map(|p| u8::from_str_radix(&p.iter().collect::<String>(), 16).unwrap()).collect()
}

const MAS_ANSWER: &str = "070001005c0059355735550900000a000100030900013503191132090004351135031901003505190003080b350319000809000935083506191134090104090100250b534d532f4d4d53204d73670903150800090316080e0903170a0000007f00";
const HFP_ANSWER: &str = "07000100540051354f354d0900000a00010005090001350619111f191203090004350c35031901003505190003080d0900093508350619111e090107090100251148616e647366726565204761746577617909031109003500";
const PBAP_ANSWER: &str = "070001005e005b355935570900000a00010006090001350319112f090004351135031901003505190003080f350319000809000935083506191130090102090100251450686f6e65626f6f6b2041636365737320505345090200091005090314080300";
const EMPTY_ANSWER: &str = "07000100050002350000";

struct Paired(Vec<(String, String)>);
impl PairedPhones for Paired {
    fn list(&self) -> Vec<(String, String)> {
        self.0.clone()
    }
}

fn resp(code: u8, hs: &[Header]) -> Vec<u8> {
    let mut p = vec![code, 0, 0];
    p.extend(encode_headers(hs));
    let n = p.len() as u16;
    p[1..3].copy_from_slice(&n.to_be_bytes());
    p
}

fn dialer(map: bool) -> (Arc<LinkDialer>, Arc<FakeTransport>) {
    let t = Arc::new(FakeTransport::new());
    t.on_sdp(move || {
        Ok(Box::new(scripted(move |req: &[u8]| {
            let a = match u16::from_be_bytes([req[8], req[9]]) {
                0x1132 if map => MAS_ANSWER,
                0x111f => HFP_ANSWER,
                0x112f => PBAP_ANSWER,
                _ => EMPTY_ANSWER,
            };
            let mut a = hex(a);
            a[1..3].copy_from_slice(&req[1..3]);
            vec![a]
        })))
    });
    t.on_rfcomm(13, || {
        Ok(Box::new(scripted(|req: &[u8]| match req {
            b"AT+BRSF=52\r" => vec![b"\r\n+BRSF: 871\r\n\r\nOK\r\n".to_vec()],
            b"AT+CLCC\r" => vec![b"\r\n+CLCC: 1,1,4,0,0,\"+49151\",145\r\n\r\nOK\r\n".to_vec()],
            _ => vec![b"\r\nOK\r\n".to_vec()],
        })))
    });
    t.on_rfcomm(11, || {
        Ok(Box::new(scripted(|req: &[u8]| match req[0] {
            0x80 => vec![hex("a0 000c 10 00 2000 cb 00000005")],
            0x83 => vec![resp(0xA0, &[Header::EndOfBody(b"<MAP-msg-listing version=\"1.0\"></MAP-msg-listing>".to_vec())])],
            _ => vec![resp(0xA0, &[])],
        })))
    });
    t.on_rfcomm(15, || {
        Ok(Box::new(scripted(|req: &[u8]| match req[0] {
            0x80 => vec![hex("a0 000c 10 00 2000 cb 00000006")],
            _ => vec![resp(0xA0, &[Header::EndOfBody(b"BEGIN:VCARD\r\nVERSION:3.0\r\nFN:Anna\r\nTEL:+49151123456\r\nEND:VCARD\r\n".to_vec())])],
        })))
    });
    let d = LinkDialer::new(Arc::new(Paired(vec![("Pixel".into(), ADDR.into())])), t.clone(), Arc::new(ManualClock::new()), Arc::new(|_: &str| {}));
    (Arc::new(d), t)
}

#[test]
fn the_phone_facet_reaches_calls_names_and_messages_through_the_real_dialer_over_fake_channels() {
    let (d, t) = dialer(true);
    let p = ProfilePhone::new(d);
    assert_eq!(p.phones(), vec!["Pixel".to_string()]);
    p.choose("pixel").unwrap();
    assert_eq!(p.calls().unwrap()[0].number, "+49151");
    assert_eq!(p.contacts().unwrap()[0].name, "Anna");
    assert!(p.messages(5).unwrap().is_empty());
    assert!(p.connected());
    assert!(p.messages_supported());
    // one SDP lookup for all three, one HFP session
    assert_eq!(t.opens().iter().filter(|o| o.starts_with("sdp")).count(), 1);
    assert_eq!(t.opens().iter().filter(|o| o.ends_with(" 13")).count(), 1);
}

#[test]
fn a_phone_that_is_not_paired_cannot_be_chosen() {
    let (d, _) = dialer(true);
    let p = ProfilePhone::new(d);
    assert_eq!(p.choose("Galaxy").unwrap_err(), "Galaxy is not a paired phone");
}

#[test]
fn an_iphone_without_a_message_service_is_reported_as_sharing_no_messages() {
    let (d, _) = dialer(false);
    let p = ProfilePhone::new(d);
    p.choose("Pixel").unwrap();
    assert!(p.calls().is_ok());
    assert!(!p.messages_supported());
    assert!(p.messages(5).unwrap_err().contains("does not offer message access"));
}

#[test]
fn a_refused_channel_comes_back_as_the_sentence_and_the_phone_is_not_connected() {
    let (d, t) = dialer(true);
    t.fail_rfcomm(13, "the phone refused the connection (allow calls for this computer on the phone)");
    let p = ProfilePhone::new(d);
    p.choose("Pixel").unwrap();
    assert!(p.dial("+49151123456").unwrap_err().contains("refused the connection"));
    assert!(!p.connected());
}

fn two() -> Vec<(String, String)> {
    vec![("Pixel".into(), ADDR.into()), ("Galaxy".into(), "11:22:33:44:55:66".into())]
}

#[test]
fn the_phone_to_probe_is_named_by_name_or_address_or_is_the_only_one() {
    assert_eq!(resolve_phone(&two(), "pixel").unwrap().1, ADDR);
    assert_eq!(resolve_phone(&two(), "11:22:33:44:55:66").unwrap().0, "Galaxy");
    assert_eq!(resolve_phone(&two()[..1], "").unwrap().0, "Pixel");
    assert!(resolve_phone(&two(), "").unwrap_err().contains("--phone (paired phones: Pixel, Galaxy)"));
    assert!(resolve_phone(&[], "").unwrap_err().contains("no phone is paired"));
    // a stranger's address is never connected to
    assert!(resolve_phone(&two(), "AA:AA:AA:AA:AA:AA").unwrap_err().contains("is not a paired phone"));
}
