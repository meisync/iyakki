//! The offer and the multi-part transfer through real QR symbols: made by the in-house encoder, drawn as a picture, read by the in-house
//! reader. No camera is involved (a head-on, sharp picture): that part needs a real phone and a real screen.
mod common;
use common::*;
use iyakki_mobile_pair::offer::*;
use iyakki_mobile_proto::qrparts::{self, Assembler, Kind, Progress};
use iyakki_qr::{qr, qr_decode};
use std::time::Duration;

fn read(q: &qr::Qr) -> Option<Vec<u8>> {
    let (w, h, gray) = picture(q, 4);
    // a generous budget: the reader's own (30 ms at this size) is for a live camera and can be missed on a loaded build host
    qr_decode::decode_with(w, h, &gray, Duration::from_secs(10))
}

#[test]
fn a_usual_offer_fits_the_in_house_reader_and_scans_back_to_the_same_offer() {
    let signed = sign(&usual(), &SEED).unwrap();
    assert!(fits_scanner(&signed), "{} bytes", signed.len());
    let q = qr::encode(&signed).unwrap();
    assert!(q.version() <= qr_decode::MAX_VERSION, "version {}", q.version());
    let scanned = read(&q).expect("the reader finds the symbol");
    assert_eq!(scanned, signed);
    let c = from_scan(&scanned).unwrap();
    assert_eq!(c.offer, usual());
    assert_eq!(c.accept(NOW + 10, None), Ok(()));
}

#[test]
fn the_biggest_offer_does_not_fit_the_in_house_reader_and_says_so() {
    let mut o = usual();
    o.name = "n".repeat(NAME_MAX);
    o.addrs = (0..ADDRS_MAX).map(|i| Addr::parse(iyakki_mobile_proto::route::Via::Direct, &format!("{}{i}.test:8443", "h".repeat(HOST_MAX - 6))).unwrap()).collect();
    let signed = sign(&o, &SEED).unwrap();
    assert!(!fits_scanner(&signed));
    // a phone's own camera reads bigger symbols: the encoder still makes one, and the link form too
    assert!(qr::encode(&signed).is_some());
    assert!(qr::encode_level(to_link(&signed, "192.168.1.20:8443").as_bytes(), qr::Level::L).is_some());
    assert_eq!(parse(&signed).unwrap().offer, o);
}

#[test]
fn the_link_form_of_a_usual_offer_makes_a_symbol_for_a_phones_own_camera() {
    let link = to_link(&sign(&usual(), &SEED).unwrap(), "192.168.1.20:8443");
    let q = qr::encode_level(link.as_bytes(), qr::Level::L).unwrap();
    assert!(q.version() > qr_decode::MAX_VERSION && q.version() <= 15, "version {} for {} bytes", q.version(), link.len());
}

#[test]
fn a_text_cut_into_three_qr_codes_is_put_together_from_the_scanned_symbols_in_any_order() {
    let text: String = (0..600).map(|i| char::from(b'a' + (i % 26) as u8)).collect();
    let parts = qrparts::split(42, Kind::Text, text.as_bytes()).unwrap();
    assert_eq!(parts.len(), 3);
    let mut a = Assembler::new();
    let mut got = None;
    for i in [2, 0, 2, 1] {
        let q = qr::encode(&parts[i]).unwrap();
        assert!(q.version() <= qr_decode::MAX_VERSION, "part {i} is version {}", q.version());
        let scanned = read(&q).expect("the reader finds the symbol");
        if let Progress::Done { kind, data } = a.push(&scanned).unwrap() {
            got = Some((kind, data));
        }
    }
    assert_eq!(got, Some((Kind::Text, text.into_bytes())));
}
