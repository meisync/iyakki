use super::*;

const LISTING: &str = r#"<?xml version="1.0"?>
<MAP-msg-listing version="1.0">
<msg handle="0001" subject="Hello &amp; welcome" datetime="20261209T101500+0100" sender_name="Anna" sender_addressing="+4915112345678" recipient_addressing="+4930111" type="SMS_GSM" size="12" read="no" sent="no"/>
<msg handle="0002" subject="Photo" datetime="20261208T090000" sender_addressing="+4915198765432" type="MMS" size="40000" attachment_size="39000" read="yes" sent="yes"/>
</MAP-msg-listing>"#;

#[test]
fn a_listing_gives_handle_sender_subject_time_type_and_read_flags() {
    let l = parse_messages_listing(LISTING).unwrap();
    assert_eq!(l.len(), 2);
    assert_eq!(l[0].handle, "0001");
    assert_eq!(l[0].subject, "Hello & welcome");
    assert_eq!(l[0].sender_name, "Anna");
    assert_eq!(l[0].sender_number, "+4915112345678");
    assert_eq!(l[0].datetime, "20261209T101500+0100");
    assert_eq!(l[0].kind, MsgKind::Sms);
    assert!(!l[0].read && !l[0].sent);
    assert_eq!(l[1].kind, MsgKind::Mms);
    assert!(l[1].read && l[1].sent);
    assert_eq!(l[1].attachment_size, 39000);
}

#[test]
fn a_listing_without_the_root_element_is_refused_and_an_empty_one_is_empty() {
    assert!(parse_messages_listing("hello").is_err());
    assert!(parse_messages_listing("<MAP-msg-listing version=\"1.0\"></MAP-msg-listing>").unwrap().is_empty());
}

#[test]
fn a_listing_with_more_than_the_cap_of_entries_is_cut_not_trusted() {
    let mut s = String::from("<MAP-msg-listing>");
    for i in 0..(MAX_LISTING + 50) {
        s.push_str(&format!("<msg handle=\"{i}\" type=\"SMS_GSM\"/>"));
    }
    s.push_str("</MAP-msg-listing>");
    assert_eq!(parse_messages_listing(&s).unwrap().len(), MAX_LISTING);
}

#[test]
fn an_sms_to_push_is_a_bmessage_with_the_number_the_text_and_a_correct_length() {
    let b = encode_bmessage_sms("+4915112345678", "Hi there\nsecond line").unwrap();
    assert!(b.starts_with("BEGIN:BMSG\r\nVERSION:1.0\r\nSTATUS:UNREAD\r\nTYPE:SMS_GSM\r\nFOLDER:telecom/msg/outbox\r\n"));
    assert!(b.contains("TEL:+4915112345678\r\n"));
    let msg = "BEGIN:MSG\r\nHi there\nsecond line\r\nEND:MSG\r\n";
    assert!(b.contains(&format!("LENGTH:{}\r\n", msg.len())));
    assert!(b.contains(msg));
    assert!(b.ends_with("END:BBODY\r\nEND:BENV\r\nEND:BMSG\r\n"));
}

#[test]
fn a_text_that_could_close_the_message_early_or_is_empty_or_too_long_is_refused() {
    assert!(encode_bmessage_sms("+491511", "a\r\nEND:MSG\r\nEND:BBODY").is_err());
    assert!(encode_bmessage_sms("+491511", "").is_err());
    assert!(encode_bmessage_sms("+491511", &"x".repeat(MAX_SMS_CHARS + 1)).is_err());
    assert!(encode_bmessage_sms("+49 1511\r\nTEL:+1", "hi").is_err(), "a number with a line break is not a number");
}

#[test]
fn a_bmessage_is_read_back_with_sender_status_folder_and_text() {
    let b = "BEGIN:BMSG\r\nVERSION:1.0\r\nSTATUS:UNREAD\r\nTYPE:SMS_GSM\r\nFOLDER:telecom/msg/inbox\r\nBEGIN:BENV\r\nBEGIN:VCARD\r\nVERSION:2.1\r\nN:Anna\r\nTEL:+4915112345678\r\nEND:VCARD\r\nBEGIN:BBODY\r\nCHARSET:UTF-8\r\nLENGTH:40\r\nBEGIN:MSG\r\nsee you at 5\r\nEND:MSG\r\nEND:BBODY\r\nEND:BENV\r\nEND:BMSG\r\n";
    let m = parse_bmessage(b).unwrap();
    assert_eq!(m.text, "see you at 5");
    assert!(!m.read);
    assert_eq!(m.folder, "telecom/msg/inbox");
    assert_eq!(m.kind, MsgKind::Sms);
    assert_eq!(m.parties, vec![("Anna".to_string(), "+4915112345678".to_string())]);
}

#[test]
fn a_bmessage_text_that_pretends_to_be_another_part_stays_text() {
    let b = "BEGIN:BMSG\r\nTYPE:SMS_GSM\r\nBEGIN:BENV\r\nBEGIN:BBODY\r\nBEGIN:MSG\r\nBEGIN:VCARD\r\nTEL:+1\r\nEND:MSG\r\nEND:BBODY\r\nEND:BENV\r\nEND:BMSG\r\n";
    let m = parse_bmessage(b).unwrap();
    assert!(m.text.contains("TEL:+1"));
    assert!(m.parties.is_empty());
}

#[test]
fn a_thing_that_is_not_a_bmessage_is_refused() {
    assert!(parse_bmessage("hello").is_err());
    assert!(parse_bmessage("BEGIN:BMSG\r\nEND:BMSG\r\n").is_err(), "no body");
}

// F-NET-38: the MNS event report the phone pushes when something happens to a message
const REPORT: &str = r#"<?xml version="1.0"?>
<MAP-event-report version="1.0">
<event type="NewMessage" handle="0000000000000A1B" folder="TELECOM/MSG/INBOX" msg_type="SMS_GSM"/>
</MAP-event-report>"#;

#[test]
fn an_event_report_names_a_new_message_by_handle_folder_and_kind() {
    let e = parse_event_report(REPORT).unwrap();
    assert_eq!(e.len(), 1);
    assert_eq!(e[0].kind, EventKind::NewMessage);
    assert_eq!(e[0].handle, "0000000000000A1B");
    assert_eq!(e[0].folder, "TELECOM/MSG/INBOX");
    assert_eq!(e[0].msg_kind, MsgKind::Sms);
}

#[test]
fn other_events_are_named_and_a_text_that_is_no_report_or_has_odd_handles_is_refused_or_cut() {
    let more = REPORT.replace("NewMessage", "DeliverySuccess");
    assert_eq!(parse_event_report(&more).unwrap()[0].kind, EventKind::Other);
    assert!(parse_event_report("<html>hello</html>").unwrap_err().contains("not an event report"));
    // a handle that is not hexadecimal never reaches the message calls
    let bad = REPORT.replace("0000000000000A1B", "../../etc");
    assert!(parse_event_report(&bad).unwrap().is_empty());
    // at most MAX_EVENTS events are read from one report
    let many = format!("<MAP-event-report>{}</MAP-event-report>", "<event type=\"NewMessage\" handle=\"01\" folder=\"x\" msg_type=\"MMS\"/>".repeat(MAX_EVENTS + 5));
    assert_eq!(parse_event_report(&many).unwrap().len(), MAX_EVENTS);
}
