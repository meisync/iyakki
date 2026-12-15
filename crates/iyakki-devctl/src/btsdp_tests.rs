use super::*;
use crate::btfake::{scripted, PipeEnd};
use std::time::Duration;

fn hex(s: &str) -> Vec<u8> {
    let c: Vec<char> = s.chars().filter(|c| !c.is_whitespace()).collect();
    c.chunks(2).map(|p| u8::from_str_radix(&p.iter().collect::<String>(), 16).unwrap()).collect()
}

// SDP answers (Bluetooth Core 5.x vol 3 part B 4.7), built by hand from the data element rules. Each is: PDU id 07, transaction, parameter length,
// attribute byte count, a sequence of records, continuation state length 0.
/// One MAS record of an Android phone: handle 0x10003, class 0x1132, protocols L2CAP + RFCOMM channel 11 + OBEX, profile 0x1134 v1.4,
/// name "SMS/MMS Msg", instance 0, message types 0x0e (SMS GSM, SMS CDMA, MMS), features 0x7f.
const MAS_ANSWER: &str = "070001005c0059355735550900000a000100030900013503191132090004351135031901003505190003080b350319000809000935083506191134090104090100250b534d532f4d4d53204d73670903150800090316080e0903170a0000007f00";
/// Two MAS records: an e-mail one on channel 12 (types 0x01) first, then the SMS one on channel 11.
const MAS_TWO_ANSWER: &str = "07000200a900a635a4354b0900000a000100040900013503191132090004351135031901003505190003080c3503190008090009350835061911340901040901002509456d61696c204d73670903150801090316080135550900000a000100030900013503191132090004351135031901003505190003080b350319000809000935083506191134090104090100250b534d532f4d4d53204d73670903150800090316080e0903170a0000007f00";
/// The HFP AG record: classes 0x111f and 0x1203, RFCOMM channel 13, profile 0x111e v1.7, name "Handsfree Gateway", features 0x0035.
const HFP_ANSWER: &str = "07000100540051354f354d0900000a00010005090001350619111f191203090004350c35031901003505190003080d0900093508350619111e090107090100251148616e647366726565204761746577617909031109003500";
/// The PBAP PSE record: RFCOMM channel 15, OBEX, profile 0x1130 v1.2, GOEP L2CAP PSM 0x1005, repositories 3.
const PBAP_ANSWER: &str = "070001005e005b355935570900000a00010006090001350319112f090004351135031901003505190003080f350319000809000935083506191130090102090100251450686f6e65626f6f6b2041636365737320505345090200091005090314080300";
/// No record matches: an empty sequence.
const EMPTY_ANSWER: &str = "07000100050002350000";

#[test]
fn the_request_for_a_service_class_is_the_exact_search_attribute_pdu() {
    // 06, transaction 0001, parameter length 000f, pattern 35 03 19 1132, max bytes ffff, attribute range 35 05 0a 0000 ffff, no continuation
    assert_eq!(request(UUID_MAP_MAS, 1, &[]), hex("06 0001 000f 3503191132 ffff 35050a0000ffff 00"));
    assert_eq!(request(UUID_HFP_AG, 7, &[0xaa, 0xbb]), hex("06 0007 0011 350319111f ffff 35050a0000ffff 02aabb"));
}

#[test]
fn an_android_message_access_record_gives_its_channel_profile_and_types() {
    let (data, cont) = crate::bthid::parse_sdp_response(1, &hex(MAS_ANSWER)).unwrap();
    assert!(cont.is_empty());
    let s = parse_services(&data).unwrap();
    assert_eq!(s.len(), 1);
    let m = &s[0];
    assert_eq!(m.handle, Some(0x10003));
    assert_eq!(m.classes, vec![0x1132]);
    assert_eq!(m.rfcomm, Some(11));
    assert_eq!(m.profiles, vec![(0x1134, 0x0104)]);
    assert_eq!(m.name, "SMS/MMS Msg");
    assert_eq!(m.instance, Some(0));
    assert_eq!(m.message_types, Some(0x0e));
    assert_eq!(m.features, Some(0x7f));
    assert_eq!(m.goep_psm, None);
}

#[test]
fn the_record_that_carries_text_messages_is_chosen_over_an_email_one() {
    let (data, _) = crate::bthid::parse_sdp_response(2, &hex(MAS_TWO_ANSWER)).unwrap();
    let s = parse_services(&data).unwrap();
    assert_eq!(s.len(), 2);
    assert_eq!(s[0].rfcomm, Some(12));
    let offer = Offer { mas: s, hfp: vec![], pbap: vec![] };
    assert_eq!(offer.map_service().unwrap().rfcomm, Some(11));
    // only an email record: no message service for the phone feature
    let (data, _) = crate::bthid::parse_sdp_response(2, &hex(MAS_TWO_ANSWER)).unwrap();
    let mut s = parse_services(&data).unwrap();
    s.remove(1);
    assert!(Offer { mas: s, hfp: vec![], pbap: vec![] }.map_service().is_none());
}

#[test]
fn the_hands_free_and_phone_book_records_give_their_channels() {
    let (d, _) = crate::bthid::parse_sdp_response(1, &hex(HFP_ANSWER)).unwrap();
    let h = parse_services(&d).unwrap().remove(0);
    assert_eq!((h.rfcomm, h.classes.clone(), h.features), (Some(13), vec![0x111f, 0x1203], Some(0x35)));
    assert_eq!(h.profiles, vec![(0x111e, 0x0107)]);
    let (d, _) = crate::bthid::parse_sdp_response(1, &hex(PBAP_ANSWER)).unwrap();
    let p = parse_services(&d).unwrap().remove(0);
    assert_eq!((p.rfcomm, p.goep_psm, p.repositories), (Some(15), Some(0x1005), Some(3)));
    assert_eq!(p.name, "Phonebook Access PSE");
}

#[test]
fn an_empty_answer_is_no_service_not_an_error() {
    let (d, _) = crate::bthid::parse_sdp_response(1, &hex(EMPTY_ANSWER)).unwrap();
    assert!(parse_services(&d).unwrap().is_empty());
}

#[test]
fn hostile_record_data_is_an_error_or_ignored_never_a_panic() {
    for bad in ["", "35", "3555", "35030900", "35 07 35 05 09 00 04 35 ff", "36ffff00"] {
        let _ = parse_services(&hex(bad));
    }
    // a protocol list whose RFCOMM element has no channel: the service is kept, without a channel
    let rec = hex("35 0d 35 0b 09 00 04 35 06 35 04 19 00 03 00 00");
    let r = parse_services(&rec);
    assert!(r.is_err() || r.unwrap().iter().all(|s| s.rfcomm.is_none()));
}

fn sdp_phone(answers: Vec<(u16, &'static str)>) -> PipeEnd {
    // the phone answers each request by the service class asked for (bytes 6 and 7 of the pattern are the class)
    scripted(move |req: &[u8]| {
        let class = u16::from_be_bytes([req[8], req[9]]);
        let tid = u16::from_be_bytes([req[1], req[2]]);
        let a = answers.iter().find(|(c, _)| *c == class).map(|(_, a)| hex(a)).unwrap_or_else(|| hex(EMPTY_ANSWER));
        let mut a = a;
        a[1..3].copy_from_slice(&tid.to_be_bytes());
        vec![a]
    })
}

#[test]
fn browsing_asks_for_the_three_services_and_returns_what_the_phone_offers() {
    let mut ch = sdp_phone(vec![(0x1132, MAS_ANSWER), (0x111f, HFP_ANSWER), (0x112f, PBAP_ANSWER)]);
    let o = browse(&mut ch, Duration::from_secs(1)).unwrap();
    assert_eq!(o.map_service().unwrap().rfcomm, Some(11));
    assert_eq!(o.hfp_service().unwrap().rfcomm, Some(13));
    assert_eq!(o.pbap_service().unwrap().rfcomm, Some(15));
    assert_eq!(ch.sent().len(), 3, "one request per class");
    assert_eq!(ch.sent()[0], request(UUID_MAP_MAS, 1, &[]));
    assert_eq!(ch.sent()[1], request(UUID_HFP_AG, 2, &[]));
    assert_eq!(ch.sent()[2], request(UUID_PBAP_PSE, 3, &[]));
}

#[test]
fn an_iphone_like_phone_with_no_message_record_is_reported_without_one() {
    let mut ch = sdp_phone(vec![(0x111f, HFP_ANSWER), (0x112f, PBAP_ANSWER)]);
    let o = browse(&mut ch, Duration::from_secs(1)).unwrap();
    assert!(o.map_service().is_none());
    assert!(o.hfp_service().is_some());
}

#[test]
fn an_answer_in_two_parts_is_put_together_with_the_continuation_state_sent_back() {
    let frag1 = "0700010023001e355735550900000a0001000309000135031911320900043511350319010002aabb";
    let frag2 = "070002003e003b3505190003080b350319000809000935083506191134090104090100250b534d532f4d4d53204d73670903150800090316080e0903170a0000007f00";
    let mut n = 0;
    let mut ch = scripted(move |_req: &[u8]| {
        n += 1;
        vec![hex(if n == 1 { frag1 } else { frag2 })]
    });
    let s = fetch_services(&mut ch, UUID_MAP_MAS, 1, Duration::from_secs(1)).unwrap();
    assert_eq!(s[0].rfcomm, Some(11));
    assert_eq!(ch.sent()[1], request(UUID_MAP_MAS, 2, &[0xaa, 0xbb]));
}

#[test]
fn a_refusal_a_silent_phone_and_a_closed_channel_each_answer_in_one_sentence() {
    // SDP error response 01 tid len 0002 code 0003
    let mut ch = scripted(|_| vec![hex("01 0001 0002 0003")]);
    let e = fetch_services(&mut ch, UUID_MAP_MAS, 1, Duration::from_secs(1)).unwrap_err();
    assert!(e.contains("refused"), "{e}");
    let mut ch = scripted(|_| vec![]);
    let e = fetch_services(&mut ch, UUID_MAP_MAS, 1, Duration::from_secs(1)).unwrap_err();
    assert!(e.contains("did not answer"), "{e}");
    let mut ch = scripted(|_| vec![]);
    ch.close();
    let e = fetch_services(&mut ch, UUID_MAP_MAS, 1, Duration::from_secs(1)).unwrap_err();
    assert!(e.contains("closed") || e.contains("lost"), "{e}");
}

#[test]
fn a_phone_that_never_stops_sending_parts_is_cut_off() {
    let mut ch = scripted(|req: &[u8]| {
        let tid = u16::from_be_bytes([req[1], req[2]]);
        let mut a = hex("0700010023001e355735550900000a0001000309000135031911320900043511350319010002aabb");
        a[1..3].copy_from_slice(&tid.to_be_bytes());
        vec![a]
    });
    assert!(fetch_services(&mut ch, UUID_MAP_MAS, 1, Duration::from_secs(1)).is_err());
}

#[test]
fn profile_names_are_in_words() {
    assert_eq!(profile_name(0x1134), "message access (MAP)");
    assert_eq!(profile_name(0x111e), "hands-free (HFP)");
    assert_eq!(profile_name(0x1130), "phone book (PBAP)");
    assert_eq!(profile_name(0x1234), "a service (0x1234)");
}
