//! The byte helpers against published values (RFC 4648 section 10, the CRC-32 check value, the FNV test vectors).
use iyakki_mobile_proto::bytes::*;

#[test]
fn base64url_matches_the_rfc_vectors_without_padding() {
    for (plain, text) in [("", ""), ("f", "Zg"), ("fo", "Zm8"), ("foo", "Zm9v"), ("foob", "Zm9vYg"), ("fooba", "Zm9vYmE"), ("foobar", "Zm9vYmFy")] {
        assert_eq!(b64url(plain.as_bytes()), text);
        assert_eq!(b64url_decode(text).as_deref(), Some(plain.as_bytes()));
    }
    // the two characters that differ from plain base64
    assert_eq!(b64url(&[0xfb, 0xff]), "-_8");
    assert_eq!(b64url_decode("-_8"), Some(vec![0xfb, 0xff]));
}

#[test]
fn base64url_refuses_padding_other_characters_impossible_lengths_and_spare_bits() {
    for bad in ["Zg==", "Zm8=", "Z", "Zm9vY", "Zm+v", "Zm/v", "Zm 9v", "Zh", "Zm9"] {
        assert_eq!(b64url_decode(bad), None, "{bad:?}");
    }
}

#[test]
fn every_length_up_to_70_round_trips() {
    for n in 0..70usize {
        let data: Vec<u8> = (0..n).map(|i| (i * 37 + n) as u8).collect();
        assert_eq!(b64url_decode(&b64url(&data)), Some(data));
    }
}

#[test]
fn crc32_and_fnv_give_the_published_check_values() {
    assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
    assert_eq!(crc32(b""), 0);
    assert_eq!(fnv64(b""), 0xcbf2_9ce4_8422_2325);
    assert_eq!(fnv64(b"a"), 0xaf63_dc4c_8601_ec8c);
    assert_eq!(fnv64(b"foobar"), 0x8594_4171_f739_67e8);
}

#[test]
fn hex_round_trips_and_refuses_what_is_not_hex() {
    assert_eq!(hex(&[0, 0xab, 0xff]), "00abff");
    assert_eq!(unhex("00ABff"), Some(vec![0, 0xab, 0xff]));
    assert_eq!(unhex("0"), None);
    assert_eq!(unhex("zz"), None);
}
