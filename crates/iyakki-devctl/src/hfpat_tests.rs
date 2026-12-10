use super::*;

#[test]
fn commands_end_in_a_carriage_return_and_a_dial_ends_in_a_semicolon_for_voice() {
    assert_eq!(dial("+4915112345678").unwrap(), b"ATD+4915112345678;\r".to_vec());
    assert_eq!(answer(), b"ATA\r".to_vec());
    assert_eq!(hangup(), b"AT+CHUP\r".to_vec());
    assert_eq!(list_calls(), b"AT+CLCC\r".to_vec());
    assert_eq!(features(0x3f), b"AT+BRSF=63\r".to_vec());
    assert_eq!(caller_id_on(), b"AT+CLIP=1\r".to_vec());
}

#[test]
fn a_dial_refuses_anything_that_is_not_a_plain_number_so_no_at_command_can_be_smuggled() {
    for bad in ["", "+49;AT+CHUP", "123\rATA", "*21*+491511#", "#31#", "ATD1", "+", "12", "1234567890123456", "+49 1511", "+49abc"] {
        assert!(dial(bad).is_err(), "{bad:?}");
    }
    assert!(dial("0151123456").is_ok());
}

#[test]
fn lines_are_cut_at_carriage_return_and_line_feed_and_the_rest_waits() {
    let (lines, rest) = split_lines(b"\r\n+CLIP: \"+49151\",145\r\n\r\nOK\r\nRI");
    assert_eq!(lines, vec!["+CLIP: \"+49151\",145".to_string(), "OK".to_string()]);
    assert_eq!(rest, b"RI".to_vec());
}

#[test]
fn a_line_is_read_into_ok_error_ring_caller_call_entry_or_indicator() {
    assert_eq!(parse_line("OK"), Line::Ok);
    assert_eq!(parse_line("ERROR"), Line::Error);
    assert_eq!(parse_line("+CME ERROR: 30"), Line::Error);
    assert_eq!(parse_line("NO CARRIER"), Line::NoCarrier);
    assert_eq!(parse_line("RING"), Line::Ring);
    assert_eq!(parse_line("+CLIP: \"+4915112345678\",145,,,\"Anna\""), Line::Clip { number: "+4915112345678".into() });
    assert_eq!(parse_line("+BRSF: 871"), Line::Brsf(871));
    assert_eq!(parse_line("+CIEV: 2,1"), Line::Ciev { indicator: 2, value: 1 });
    assert_eq!(parse_line("+CLCC: 1,1,4,0,0,\"+4915112345678\",145"), Line::Clcc(CallEntry { index: 1, incoming: true, status: CallStatus::Incoming, number: "+4915112345678".into() }));
    assert_eq!(parse_line("+CLCC: 2,0,0,0,0"), Line::Clcc(CallEntry { index: 2, incoming: false, status: CallStatus::Active, number: String::new() }));
}

#[test]
fn every_call_status_has_its_word_and_an_unknown_one_is_not_guessed() {
    for (n, s) in [(0, CallStatus::Active), (1, CallStatus::Held), (2, CallStatus::Dialing), (3, CallStatus::Alerting), (4, CallStatus::Incoming), (5, CallStatus::Waiting)] {
        assert_eq!(CallStatus::from_code(n), Some(s));
        assert!(!s.word().is_empty());
    }
    assert_eq!(CallStatus::from_code(9), None);
    assert_eq!(parse_line("+CLCC: 1,1,9,0,0"), Line::Other("+CLCC: 1,1,9,0,0".into()));
}

#[test]
fn a_broken_line_is_other_never_a_panic() {
    for s in ["+CLCC:", "+CLCC: x", "+CIEV: 2", "+CLIP: ", "garbage", "+BRSF: z", "+CLIP: \"unterminated"] {
        let _ = parse_line(s);
    }
    assert_eq!(parse_line("+CIEV: 2"), Line::Other("+CIEV: 2".into()));
}

#[test]
fn a_line_longer_than_the_cap_is_other_and_cut() {
    let long = format!("+CLIP: \"{}\",145", "9".repeat(5000));
    match parse_line(&long) {
        Line::Other(s) => assert!(s.len() <= MAX_LINE),
        o => panic!("{o:?}"),
    }
}
