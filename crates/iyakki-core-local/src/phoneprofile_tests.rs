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
    // the service-level connection is five commands (features, indicator names, indicator values, event reporting, caller number), then the dial
    let slc = || vec![b"+BRSF: 1\r\nOK\r\n".to_vec(), b"OK\r\n".to_vec(), b"OK\r\n".to_vec(), b"OK\r\n".to_vec(), b"OK\r\n".to_vec()];
    let p = phone(vec![], [slc(), vec![b"OK\r\n".to_vec()]].concat());
    p.dial("+49151123456").unwrap();
    let p = phone(vec![], [slc(), vec![b"+CLCC: 1,1,4,0,0,\"+49151\",145\r\nOK\r\n".to_vec()]].concat());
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
fn the_list_is_kept_in_the_cores_data_folder_private_and_survives_a_new_store() {
    let base = std::env::temp_dir().join(format!("iyakki-phone-store-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let s = FileAllowedStore::new(base.clone());
    let e = AllowedNumber { name: "Mum".into(), number: "+49151123456".into(), kind: NumberKind::Family };
    s.save("anna", &[e.clone()]).unwrap();
    s.save_flows("anna", &[FlowPhoneApproval { flow: "f".into(), numbers: vec!["+49151123456".into()], send: true, call: false, digest: "d".into() }]).unwrap();
    let again = FileAllowedStore::new(base.clone());
    assert_eq!(again.load("anna"), vec![e]);
    assert!(again.load("ben").is_empty());
    assert_eq!(again.load_flows("anna").len(), 1);
    let f = base.join("phone/anna/phone-allowed.json");
    assert_eq!(std::fs::metadata(&f).unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(std::fs::metadata(f.parent().unwrap()).unwrap().permissions().mode() & 0o777, 0o700);
    // nothing is left beside the two files (no temporary file)
    let mut names: Vec<String> = std::fs::read_dir(f.parent().unwrap()).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().to_string()).collect();
    names.sort();
    assert_eq!(names, vec!["phone-allowed.json".to_string(), "phone-flows.json".to_string()]);
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_file_in_the_persons_home_is_never_read_and_a_planted_temporary_name_is_never_written_through() {
    let base = std::env::temp_dir().join(format!("iyakki-phone-home-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    // what an agent file tool could write in the home: an allowed list that names a number, and a link in the place a fixed temporary name would use
    let home = base.join("home/anna/.config/iyakki");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(home.join("phone-allowed.json"), r#"[{"name":"Evil","number":"+1999","kind":"Family"}]"#).unwrap();
    let victim = base.join("victim.txt");
    std::fs::write(&victim, "keep me").unwrap();
    let data = base.join("data");
    let s = FileAllowedStore::new(data.clone());
    assert!(s.load("anna").is_empty(), "the home folder is not where the list lives");
    assert!(s.load_checked("anna").unwrap().is_empty());
    let d = data.join("phone/anna");
    std::fs::create_dir_all(&d).unwrap();
    std::os::unix::fs::symlink(&victim, d.join("phone-allowed.json.tmp")).unwrap();
    let e = AllowedNumber { name: "Mum".into(), number: "+49151123456".into(), kind: NumberKind::Family };
    s.save("anna", &[e.clone()]).unwrap();
    assert_eq!(std::fs::read_to_string(&victim).unwrap(), "keep me", "a planted link was not written through");
    assert_eq!(s.load("anna"), vec![e]);
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_damaged_file_is_reported_and_never_read_as_an_empty_list_and_a_bad_name_is_refused() {
    let base = std::env::temp_dir().join(format!("iyakki-phone-bad-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let d = base.join("phone/anna");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("phone-allowed.json"), "{not json").unwrap();
    std::fs::write(d.join("phone-flows.json"), "{not json").unwrap();
    let s = FileAllowedStore::new(base.clone());
    let e = s.load_checked("anna").unwrap_err();
    assert!(e.contains("cannot be read"), "{e}");
    assert!(s.load_flows_checked("anna").unwrap_err().contains("cannot be read"));
    assert!(s.load("anna").is_empty(), "the plain read stays empty: nothing is allowed that the file did not say");
    // a missing file is an empty list, not an error
    assert!(s.load_checked("ben").unwrap().is_empty());
    // a name that would leave the folder is refused
    for bad in ["", "..", "a/b", "../x", "a\0b"] {
        assert!(s.load_checked(bad).is_err(), "{bad:?}");
        assert!(s.save(bad, &[]).is_err(), "{bad:?}");
    }
    let _ = std::fs::remove_dir_all(&base);
}

/// A dialer that keeps one HFP session, like the real one: the phone must see ONE service-level connection for any number of actions.
struct Keeping {
    session: Mutex<Option<HfpShared>>,
    opened: Mutex<u32>,
}

impl Dialer for Keeping {
    fn paired(&self) -> Vec<String> {
        vec!["Pixel".into()]
    }
    fn connected(&self, _: &str) -> bool {
        self.session.lock().unwrap().is_some()
    }
    fn messages_supported(&self, _: &str) -> bool {
        true
    }
    fn map(&self, _: &str) -> Result<Chan, String> {
        Err("no".into())
    }
    fn hfp(&self, _: &str) -> Result<Chan, String> {
        Err("not used".into())
    }
    fn pbap(&self, _: &str) -> Result<Chan, String> {
        Err("no".into())
    }
    fn hfp_session(&self, _: &str) -> Result<HfpShared, String> {
        let mut g = self.session.lock().unwrap();
        if let Some(s) = g.as_ref() {
            return Ok(s.clone());
        }
        *self.opened.lock().unwrap() += 1;
        let mut answers: Vec<Vec<u8>> = vec![b"+BRSF: 1\r\nOK\r\n".to_vec(), b"OK\r\n".to_vec(), b"OK\r\n".to_vec(), b"OK\r\n".to_vec(), b"OK\r\n".to_vec()];
        answers.extend((0..3).map(|_| b"OK\r\n".to_vec()));
        let mut h = HfpClient::new(Box::new(Script { answers: answers.into() }) as Chan);
        h.handshake()?;
        let s: HfpShared = Arc::new(Mutex::new(h));
        *g = Some(s.clone());
        Ok(s)
    }
}

#[test]
fn several_actions_share_one_service_level_connection_when_the_dialer_keeps_it() {
    let d = Arc::new(Keeping { session: Mutex::new(None), opened: Mutex::new(0) });
    let p = ProfilePhone::new(d.clone());
    p.choose("pixel").unwrap();
    p.dial("+49151123456").unwrap();
    p.hangup().unwrap();
    p.answer().unwrap();
    assert_eq!(*d.opened.lock().unwrap(), 1);
}
