use super::*;
use iyakki_core_api::phone::NumberKind;
use iyakki_devctl::obex::{encode_headers, Header};
use std::collections::VecDeque;
use std::os::unix::fs::PermissionsExt;

struct Script {
    answers: VecDeque<Vec<u8>>,
}

impl Channel for Script {
    fn send(&mut self, _: &[u8]) -> Result<(), String> {
        Ok(())
    }
    fn recv(&mut self) -> Result<Vec<u8>, String> {
        self.answers.pop_front().ok_or_else(|| "the phone said nothing more".to_string())
    }
}

fn resp(code: u8, headers: &[Header]) -> Vec<u8> {
    let mut p = vec![code, 0, 0];
    p.extend(encode_headers(headers));
    let n = p.len() as u16;
    p[1..3].copy_from_slice(&n.to_be_bytes());
    p
}

fn connect_ok() -> Vec<u8> {
    let mut p = vec![0xA0, 0, 0, 0x10, 0, 0x20, 0x00];
    p.extend(encode_headers(&[Header::ConnectionId(5)]));
    let n = p.len() as u16;
    p[1..3].copy_from_slice(&n.to_be_bytes());
    p
}

/// Answers per profile, in order; a profile with none refuses to open.
struct Scripted {
    map: Mutex<Vec<Vec<u8>>>,
    hfp: Mutex<Vec<Vec<u8>>>,
    ios: bool,
}

impl Dialer for Scripted {
    fn paired(&self) -> Vec<String> {
        vec!["Pixel".into()]
    }
    fn connected(&self, _: &str) -> bool {
        true
    }
    fn messages_supported(&self, _: &str) -> bool {
        !self.ios
    }
    fn map(&self, _: &str) -> Result<Chan, String> {
        Ok(Box::new(Script { answers: self.map.lock().unwrap().drain(..).collect() }))
    }
    fn hfp(&self, _: &str) -> Result<Chan, String> {
        Ok(Box::new(Script { answers: self.hfp.lock().unwrap().drain(..).collect() }))
    }
    fn pbap(&self, _: &str) -> Result<Chan, String> {
        Err("no".into())
    }
}

fn phone(map: Vec<Vec<u8>>, hfp: Vec<Vec<u8>>) -> ProfilePhone {
    let p = ProfilePhone::new(Arc::new(Scripted { map: Mutex::new(map), hfp: Mutex::new(hfp), ios: false }));
    p.choose("pixel").unwrap();
    p
}

#[test]
fn the_computer_without_channel_code_says_so_in_a_sentence_and_sends_nothing() {
    let p = ProfilePhone::new(Arc::new(NoDialer));
    assert!(p.phones().is_empty() && !p.connected());
    assert!(p.choose("Pixel").is_err());
    assert!(p.send_sms("+49151123456", "x").unwrap_err().contains("no phone is chosen"));
}

#[test]
fn a_text_goes_through_map_connect_the_walk_to_the_outbox_and_one_put() {
    let ok = resp(0xA0, &[]);
    let p = phone(vec![connect_ok(), ok.clone(), ok.clone(), ok.clone(), ok.clone(), ok], vec![]);
    p.send_sms("+49151123456", "hello").unwrap();
}

#[test]
fn a_refusal_of_the_phone_comes_back_in_words() {
    let p = phone(vec![connect_ok(), resp(0xC3, &[])], vec![]);
    assert!(p.send_sms("+49151123456", "hello").unwrap_err().contains("not allowed"));
}

#[test]
fn messages_are_listed_then_each_is_read_and_an_mms_says_its_attachments_are_not_shown() {
    let ok = resp(0xA0, &[]);
    let listing = "<MAP-msg-listing><msg handle=\"1\" sender_addressing=\"+49151\" type=\"MMS\" read=\"no\" sent=\"no\"/></MAP-msg-listing>";
    let b = "BEGIN:BMSG\r\nTYPE:MMS\r\nBEGIN:BENV\r\nBEGIN:BBODY\r\nBEGIN:MSG\r\nlook\r\nEND:MSG\r\nEND:BBODY\r\nEND:BENV\r\nEND:BMSG\r\n";
    let p = phone(vec![connect_ok(), ok.clone(), ok.clone(), ok.clone(), ok, resp(0xA0, &[Header::EndOfBody(listing.as_bytes().to_vec())]), resp(0xA0, &[Header::EndOfBody(b.as_bytes().to_vec())])], vec![]);
    let m = p.messages(5).unwrap();
    assert_eq!(m.len(), 1);
    assert!(m[0].mms && m[0].incoming && !m[0].read);
    assert!(m[0].text.starts_with("look") && m[0].text.contains("attachments are not shown"), "{}", m[0].text);
}

#[test]
fn a_dial_and_the_call_list_go_through_hfp() {
    let p = phone(vec![], vec![b"+BRSF: 1\r\nOK\r\n".to_vec(), b"OK\r\n".to_vec(), b"OK\r\n".to_vec()]);
    p.dial("+49151123456").unwrap();
    let p = phone(vec![], vec![b"OK\r\n".to_vec(), b"OK\r\n".to_vec(), b"+CLCC: 1,1,4,0,0,\"+49151\",145\r\nOK\r\n".to_vec()]);
    let c = p.calls().unwrap();
    assert_eq!(c[0].state, "incoming");
    assert!(c[0].incoming);
}

#[test]
fn an_iphone_is_reported_as_sharing_no_messages() {
    let p = ProfilePhone::new(Arc::new(Scripted { map: Mutex::new(vec![]), hfp: Mutex::new(vec![]), ios: true }));
    p.choose("Pixel").unwrap();
    assert!(!p.messages_supported());
}

#[test]
fn the_list_is_kept_in_the_home_of_each_person_private_and_survives_a_new_store() {
    let base = std::env::temp_dir().join(format!("iyakki-phone-store-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let b2 = base.clone();
    let s = FileAllowedStore::new(move |u| b2.join(u));
    let e = AllowedNumber { name: "Mum".into(), number: "+49151123456".into(), kind: NumberKind::Family };
    s.save("anna", &[e.clone()]).unwrap();
    s.save_flows("anna", &[FlowPhoneApproval { flow: "f".into(), numbers: vec!["+49151123456".into()], send: true, call: false, digest: "d".into() }]).unwrap();
    let b3 = base.clone();
    let again = FileAllowedStore::new(move |u| b3.join(u));
    assert_eq!(again.load("anna"), vec![e]);
    assert!(again.load("ben").is_empty());
    assert_eq!(again.load_flows("anna").len(), 1);
    let f = base.join("anna/.config/iyakki/phone-allowed.json");
    assert_eq!(std::fs::metadata(&f).unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(std::fs::metadata(f.parent().unwrap()).unwrap().permissions().mode() & 0o777, 0o700);
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_damaged_file_reads_as_an_empty_list_never_as_a_broader_one() {
    let base = std::env::temp_dir().join(format!("iyakki-phone-bad-{}", std::process::id()));
    let d = base.join("anna/.config/iyakki");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("phone-allowed.json"), "{not json").unwrap();
    let b2 = base.clone();
    let s = FileAllowedStore::new(move |u| b2.join(u));
    assert!(s.load("anna").is_empty());
    let _ = std::fs::remove_dir_all(&base);
}
