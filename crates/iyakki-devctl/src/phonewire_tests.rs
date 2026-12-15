use super::*;
use crate::obex::{encode_headers, Header};
use std::collections::VecDeque;

/// A phone made of a script: each `recv` gives the next prepared answer, each `send` is kept.
struct Script {
    answers: VecDeque<Vec<u8>>,
    sent: Vec<Vec<u8>>,
}

impl Script {
    fn new(answers: Vec<Vec<u8>>) -> Script {
        Script { answers: answers.into(), sent: Vec::new() }
    }
}

impl Channel for Script {
    fn send(&mut self, b: &[u8]) -> Result<(), String> {
        self.sent.push(b.to_vec());
        Ok(())
    }
    fn recv(&mut self) -> Result<Vec<u8>, String> {
        self.answers.pop_front().ok_or_else(|| "the phone said nothing more".to_string())
    }
}

fn resp(code: u8, headers: &[Header]) -> Vec<u8> {
    let h = encode_headers(headers);
    let mut p = vec![code, 0, 0];
    p.extend(h);
    let n = p.len() as u16;
    p[1..3].copy_from_slice(&n.to_be_bytes());
    p
}

fn connect_ok() -> Vec<u8> {
    let h = encode_headers(&[Header::ConnectionId(5)]);
    let mut p = vec![0xA0, 0, 0, 0x10, 0, 0x20, 0x00];
    p.extend(h);
    let n = p.len() as u16;
    p[1..3].copy_from_slice(&n.to_be_bytes());
    p
}

const LISTING: &str = "<MAP-msg-listing><msg handle=\"7\" subject=\"Hi\" sender_addressing=\"+49151\" type=\"SMS_GSM\" read=\"no\"/></MAP-msg-listing>";

#[test]
fn a_message_list_connects_walks_to_the_folder_and_reads_the_listing() {
    let ch = Script::new(vec![connect_ok(), resp(0xA0, &[]), resp(0xA0, &[]), resp(0xA0, &[]), resp(0xA0, &[]), resp(0xA0, &[Header::EndOfBody(LISTING.as_bytes().to_vec())])]);
    let mut m = MapClient::new(ch);
    m.connect().unwrap();
    let l = m.list_messages("inbox", 20).unwrap();
    assert_eq!(l.len(), 1);
    assert_eq!(l[0].handle, "7");
    let sent = &m.channel().sent;
    assert_eq!(sent[0][0], 0x80, "connect");
    assert_eq!(sent[1][0], 0x85, "to the root");
    assert_eq!(sent[4][0], 0x85, "into the folder");
    assert_eq!(sent[5][0], 0x83, "get final");
    assert!(sent[5].windows(19).any(|w| w == b"x-bt/MAP-msg-listin"), "the listing type is named");
}

#[test]
fn a_listing_in_two_parts_is_joined_by_asking_again_after_continue() {
    let (a, b) = LISTING.as_bytes().split_at(30);
    let ch = Script::new(vec![connect_ok(), resp(0xA0, &[]), resp(0xA0, &[]), resp(0xA0, &[]), resp(0xA0, &[]), resp(0x90, &[Header::Body(a.to_vec())]), resp(0xA0, &[Header::EndOfBody(b.to_vec())])]);
    let mut m = MapClient::new(ch);
    m.connect().unwrap();
    assert_eq!(m.list_messages("inbox", 20).unwrap().len(), 1);
    assert_eq!(m.channel().sent.len(), 7);
}

#[test]
fn a_refusal_of_the_phone_is_said_in_words_and_not_as_a_code() {
    let ch = Script::new(vec![resp(0xC3, &[])]);
    let mut m = MapClient::new(ch);
    let e = m.connect().unwrap_err();
    assert!(e.contains("not allowed"), "{e}");
}

#[test]
fn pushing_an_sms_walks_to_the_outbox_and_puts_a_bmessage_with_the_text() {
    let ch = Script::new(vec![connect_ok(), resp(0xA0, &[]), resp(0xA0, &[]), resp(0xA0, &[]), resp(0xA0, &[]), resp(0xA0, &[])]);
    let mut m = MapClient::new(ch);
    m.connect().unwrap();
    m.push_sms("+4915112345678", "see you").unwrap();
    let put = m.channel().sent.last().unwrap().clone();
    assert_eq!(put[0], 0x82);
    let s = String::from_utf8_lossy(&put).to_string();
    assert!(s.contains("TEL:+4915112345678") && s.contains("see you") && s.contains("telecom/msg/outbox"));
}

#[test]
fn a_bad_number_or_text_is_refused_before_anything_is_sent() {
    let ch = Script::new(vec![connect_ok()]);
    let mut m = MapClient::new(ch);
    m.connect().unwrap();
    assert!(m.push_sms("+49\r\nTEL:+1", "x").is_err());
    assert_eq!(m.channel().sent.len(), 1, "only the connect went out");
}

#[test]
fn a_message_is_read_by_its_handle() {
    let b = "BEGIN:BMSG\r\nSTATUS:UNREAD\r\nTYPE:SMS_GSM\r\nFOLDER:telecom/msg/inbox\r\nBEGIN:BENV\r\nBEGIN:BBODY\r\nBEGIN:MSG\r\nhello\r\nEND:MSG\r\nEND:BBODY\r\nEND:BENV\r\nEND:BMSG\r\n";
    let ch = Script::new(vec![connect_ok(), resp(0xA0, &[Header::EndOfBody(b.as_bytes().to_vec())])]);
    let mut m = MapClient::new(ch);
    m.connect().unwrap();
    assert_eq!(m.message("0007").unwrap().text, "hello");
    assert!(m.message("../x").is_err(), "a handle is hex digits only");
}

#[test]
fn the_phone_book_is_read_into_contacts() {
    let v = "BEGIN:VCARD\r\nFN:Anna\r\nTEL:+4915112345678\r\nEND:VCARD\r\n";
    let ch = Script::new(vec![connect_ok(), resp(0xA0, &[Header::EndOfBody(v.as_bytes().to_vec())])]);
    let mut p = PbapClient::new(ch);
    p.connect().unwrap();
    let c = p.contacts(200).unwrap();
    assert_eq!(c[0].name, "Anna");
    assert!(p.channel().sent[0].windows(16).any(|w| w == crate::pbap::PBAP_TARGET));
}

#[test]
fn a_dial_sends_the_command_and_waits_for_ok_and_an_error_is_a_sentence() {
    let ok = Script::new(vec![b"\r\nOK\r\n".to_vec()]);
    let mut h = HfpClient::new(ok);
    h.dial("+4915112345678").unwrap();
    assert_eq!(h.channel().sent[0], b"ATD+4915112345678;\r".to_vec());
    let bad = Script::new(vec![b"\r\nERROR\r\n".to_vec()]);
    let mut h = HfpClient::new(bad);
    assert!(h.dial("+4915112345678").unwrap_err().contains("refused"));
    let none = Script::new(vec![]);
    let mut h = HfpClient::new(none);
    assert!(h.hangup().is_err());
}

#[test]
fn a_dial_with_a_smuggled_command_never_reaches_the_channel() {
    let mut h = HfpClient::new(Script::new(vec![]));
    assert!(h.dial("+49;ATA").is_err());
    assert!(h.channel().sent.is_empty());
}

#[test]
fn the_call_list_is_read_from_clcc_lines_split_over_several_reads() {
    let ch = Script::new(vec![b"+CLCC: 1,1,4,0,0,\"+4915".to_vec(), b"112345678\",145\r\n".to_vec(), b"OK\r\n".to_vec()]);
    let mut h = HfpClient::new(ch);
    let calls = h.calls().unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].number, "+4915112345678");
    assert_eq!(calls[0].status, crate::hfpat::CallStatus::Incoming);
}

#[test]
fn the_handshake_runs_the_service_level_sequence_and_reads_the_features_of_the_phone() {
    let ch = Script::new(vec![
        b"+BRSF: 871\r\nOK\r\n".to_vec(),
        b"+CIND: (\"service\",(0,1)),(\"call\",(0,1)),(\"callsetup\",(0-3)),(\"callheld\",(0-2))\r\nOK\r\n".to_vec(),
        b"+CIND: 1,0,0,0\r\nOK\r\n".to_vec(),
        b"OK\r\n".to_vec(),
        b"OK\r\n".to_vec(),
    ]);
    let mut h = HfpClient::new(ch);
    assert_eq!(h.handshake().unwrap(), 871);
    let sent: Vec<&[u8]> = h.channel().sent.iter().map(|s| s.as_slice()).collect();
    assert_eq!(sent, vec![&b"AT+BRSF=52\r"[..], b"AT+CIND=?\r", b"AT+CIND?\r", b"AT+CMER=3,0,0,1\r", b"AT+CLIP=1\r"]);
    assert_eq!(h.call_state(), "no call");
}

#[test]
fn a_phone_that_refuses_the_service_level_connection_gives_one_sentence() {
    let ch = Script::new(vec![b"+BRSF: 1\r\nOK\r\n".to_vec(), b"ERROR\r\n".to_vec()]);
    let mut h = HfpClient::new(ch);
    assert_eq!(h.handshake().unwrap_err(), "the phone refused the command");
}

#[test]
fn indicator_changes_that_come_by_themselves_update_the_call_state_and_the_event_list_is_bounded() {
    let ch = Script::new(vec![
        b"+BRSF: 871\r\nOK\r\n".to_vec(),
        b"+CIND: (\"service\",(0,1)),(\"call\",(0,1)),(\"callsetup\",(0-3)),(\"callheld\",(0-2))\r\nOK\r\n".to_vec(),
        b"+CIND: 1,0,0,0\r\nOK\r\n".to_vec(),
        b"OK\r\n".to_vec(),
        b"OK\r\n".to_vec(),
        // while a command waits, the phone says a call is coming in
        b"+CIEV: 3,1\r\nRING\r\n+CLCC: 1,1,4,0,0,\"+49151\",145\r\nOK\r\n".to_vec(),
    ]);
    let mut h = HfpClient::new(ch);
    h.handshake().unwrap();
    h.calls().unwrap();
    assert_eq!(h.call_state(), "a call is coming in");
    let many: Vec<u8> = (0..200).flat_map(|_| b"RING\r\n".to_vec()).chain(b"OK\r\n".to_vec()).collect();
    let mut h = HfpClient::new(Script::new(vec![many]));
    h.calls().unwrap();
    assert!(h.events.len() <= 64, "{}", h.events.len());
}

#[test]
fn a_failed_send_or_receive_marks_the_client_broken_but_a_refusal_does_not() {
    let mut h = HfpClient::new(Script::new(vec![b"ERROR\r\n".to_vec()]));
    assert!(h.hangup().is_err());
    assert!(!h.is_broken(), "an ERROR line is the phone's answer, the link is fine");
    let mut h = HfpClient::new(Script::new(vec![]));
    assert!(h.hangup().is_err());
    assert!(h.is_broken(), "no answer at all: the link is gone");
}

#[test]
fn the_phone_book_size_is_asked_with_a_count_of_zero_and_read_from_the_parameters() {
    let size = resp(0xA0, &[Header::AppParams(vec![0x08, 0x02, 0x00, 0x78])]);
    let mut p = PbapClient::new(Script::new(vec![connect_ok(), size]));
    p.connect().unwrap();
    assert_eq!(p.size().unwrap(), 120);
    // MaxListCount (tag 04, two bytes) 0 in the request
    let req = &p.channel().sent[1];
    assert!(req.windows(4).any(|w| w == [0x04, 0x02, 0x00, 0x00]), "{req:?}");
    // an answer without the size is an error in words
    let mut p = PbapClient::new(Script::new(vec![connect_ok(), resp(0xA0, &[])]));
    p.connect().unwrap();
    assert_eq!(p.size().unwrap_err(), "the phone did not say how many entries its phone book holds");
}
