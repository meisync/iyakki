use super::*;

#[test]
fn a_connect_request_has_version_flags_max_packet_and_the_length_of_the_whole_packet() {
    let p = connect_request(Some(&MAP_MAS_TARGET), 0x2000);
    assert_eq!(p[0], 0x80);
    assert_eq!(u16::from_be_bytes([p[1], p[2]]) as usize, p.len());
    assert_eq!(&p[3..7], &[0x10, 0x00, 0x20, 0x00]);
    assert_eq!(p[7], 0x46, "the Target header");
    assert_eq!(u16::from_be_bytes([p[8], p[9]]), 3 + 16);
    assert_eq!(&p[10..26], &MAP_MAS_TARGET);
}

#[test]
fn headers_round_trip_with_unicode_names_bytes_and_numbers() {
    let hs = vec![
        Header::Name("telecom/msg/inbox".into()),
        Header::Type(b"x-bt/MAP-msg-listing".to_vec()),
        Header::Length(1234),
        Header::ConnectionId(7),
        Header::AppParams(vec![1, 2, 0x03, 0xe8]),
        Header::Body(b"abc".to_vec()),
        Header::EndOfBody(b"de".to_vec()),
    ];
    let bytes = encode_headers(&hs);
    assert_eq!(parse_headers(&bytes).unwrap(), hs);
}

#[test]
fn a_name_is_utf16_big_endian_with_a_null_and_a_type_ends_in_a_null() {
    let b = encode_headers(&[Header::Name("A".into()), Header::Type(b"x".to_vec())]);
    assert_eq!(b, vec![0x01, 0, 7, 0, 0x41, 0, 0, 0x42, 0, 5, b'x', 0]);
}

#[test]
fn a_header_longer_than_its_packet_or_of_an_odd_form_is_refused_not_read_past() {
    assert!(parse_headers(&[0x48, 0x00, 0x20, 1, 2]).is_err());
    assert!(parse_headers(&[0x48, 0x00]).is_err());
    assert!(parse_headers(&[0xC3, 0, 0]).is_err());
    assert!(parse_headers(&[0x01, 0, 6, 0, 0x41, 0]).is_err(), "odd UTF-16 length");
}

#[test]
fn a_response_is_split_into_code_headers_and_for_connect_the_connection_id() {
    let mut p = vec![0xA0, 0, 0, 0x10, 0x00, 0x10, 0x00];
    p.extend(encode_headers(&[Header::ConnectionId(0x1234)]));
    let n = p.len() as u16;
    p[1..3].copy_from_slice(&n.to_be_bytes());
    let r = parse_response(&p, true).unwrap();
    assert_eq!(r.code, 0xA0);
    assert!(r.is_ok());
    assert_eq!(r.connection_id(), Some(0x1234));
    assert_eq!(r.max_packet, Some(0x1000));
}

#[test]
fn a_response_with_a_wrong_length_field_is_refused() {
    assert!(parse_response(&[0xA0, 0, 9, 1], false).is_err());
    assert!(parse_response(&[0xA0], false).is_err());
}

#[test]
fn a_get_and_a_put_set_the_final_bit_and_carry_the_connection_id_first() {
    let g = request(Op::GetFinal, &[Header::ConnectionId(9), Header::Name("x".into())]);
    assert_eq!(g[0], 0x83);
    assert_eq!(&g[3..8], &[0xCB, 0, 0, 0, 9]);
    let p = request(Op::PutFinal, &[Header::EndOfBody(vec![1])]);
    assert_eq!(p[0], 0x82);
    assert_eq!(u16::from_be_bytes([p[1], p[2]]) as usize, p.len());
}

#[test]
fn app_parameters_are_tag_length_value_and_read_back() {
    let a = app_params(&[(0x01, vec![0x00, 0x0A]), (0x02, vec![0, 0])]);
    assert_eq!(a, vec![1, 2, 0, 10, 2, 2, 0, 0]);
    assert_eq!(parse_app_params(&a).unwrap(), vec![(1, vec![0, 10]), (2, vec![0, 0])]);
    assert!(parse_app_params(&[1, 5, 0]).is_err());
}

#[test]
fn the_body_of_a_response_joins_body_and_end_of_body() {
    let r = Response { code: 0xA0, headers: vec![Header::Body(b"ab".to_vec()), Header::EndOfBody(b"cd".to_vec())], max_packet: None };
    assert_eq!(r.body(), b"abcd".to_vec());
}
