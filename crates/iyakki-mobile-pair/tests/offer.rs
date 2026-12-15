//! The pairing offer: its bytes, the signature, the limits, the phone's checks of time and key, and the two written forms.
mod common;
use common::*;
use iyakki_mobile_pair::offer::*;
use iyakki_mobile_proto::route::Via;

#[test]
fn a_signed_offer_reads_back_with_the_signers_key_and_a_fixed_layout() {
    let signed = sign(&usual(), &SEED).unwrap();
    assert_eq!(&signed[..5], b"IYMP\x01");
    assert_eq!(&signed[5..9], &(NOW as u32).to_be_bytes());
    assert_eq!(&signed[9..11], &300u16.to_be_bytes());
    assert_eq!(&signed[11..43], &usual().token);
    assert_eq!(&signed[43..75], &usual().pin);
    assert_eq!(signed[75] as usize, "Study box".len());
    let c = parse(&signed).unwrap();
    assert_eq!(c.offer, usual());
    assert_eq!(c.signer, public_of(&SEED));
    assert_eq!(&signed[signed.len() - 96..signed.len() - 64], &c.signer);
    // Ed25519 is deterministic: the same offer and key give the same bytes, another key gives another signature and id
    assert_eq!(sign(&usual(), &SEED).unwrap(), signed);
    let other = parse(&sign(&usual(), &[0x43; 32]).unwrap()).unwrap();
    assert_ne!(other.signer, c.signer);
    assert_ne!(other.instance_id(), c.instance_id());
    assert_eq!(c.instance_id(), parse(&signed).unwrap().instance_id());
}

#[test]
fn any_changed_bit_is_refused() {
    let signed = sign(&usual(), &SEED).unwrap();
    for i in 0..signed.len() {
        for bit in [0x01u8, 0x80] {
            let mut m = signed.clone();
            m[i] ^= bit;
            assert!(parse(&m).is_err(), "byte {i} bit {bit:#x} was changed and the offer was still believed");
        }
    }
    // the addresses and the fingerprint are inside the signature: changing one gives a bad signature, not another offer
    let mut m = signed.clone();
    m[43] ^= 1;
    assert_eq!(parse(&m), Err(OfferError::BadSignature));
    let ip = signed.windows(4).position(|w| w == [192, 168, 1, 20]).unwrap();
    let mut m = signed.clone();
    m[ip + 3] = 66;
    assert_eq!(parse(&m), Err(OfferError::BadSignature));
    // a signature by another key over the same body: the key inside the body no longer matches
    let mut forged = signed.clone();
    let n = forged.len();
    let theirs = sign(&usual(), &[0x43; 32]).unwrap();
    forged[n - 64..].copy_from_slice(&theirs[n - 64..]);
    assert_eq!(parse(&forged), Err(OfferError::BadSignature));
}

#[test]
fn cut_padded_and_foreign_bytes_are_refused_and_never_panic() {
    let signed = sign(&usual(), &SEED).unwrap();
    for i in 0..signed.len() {
        assert!(parse(&signed[..i]).is_err(), "cut at {i}");
    }
    let mut m = signed.clone();
    m.push(0);
    assert_eq!(parse(&m), Err(OfferError::Malformed));
    assert_eq!(parse(b""), Err(OfferError::NotAnOffer));
    assert_eq!(parse(b"WIFI:T:WPA;S:x;P:y;;"), Err(OfferError::NotAnOffer));
    let mut m = signed.clone();
    m[4] = 2;
    assert_eq!(parse(&m), Err(OfferError::BadVersion(2)));
    // limits are checked on what the bytes claim, before the signature
    let mut m = signed.clone();
    m[9..11].copy_from_slice(&(TTL_MAX + 1).to_be_bytes());
    assert_eq!(parse(&m), Err(OfferError::TtlOutOfRange));
    let mut m = signed.clone();
    m[9..11].copy_from_slice(&[0, 0]);
    assert_eq!(parse(&m), Err(OfferError::TtlOutOfRange));
    let mut m = signed.clone();
    m[75] = 0;
    assert_eq!(parse(&m), Err(OfferError::BadName));
    let count_at = 76 + "Study box".len();
    for bad in [0u8, ADDRS_MAX as u8 + 1, 255] {
        let mut m = signed.clone();
        m[count_at] = bad;
        assert_eq!(parse(&m), Err(OfferError::AddressCount));
    }
    let mut m = signed.clone();
    m[count_at + 1] = 4;
    assert_eq!(parse(&m), Err(OfferError::BadAddress), "an address tag with an unknown bit");
}

#[test]
fn the_signer_cannot_make_an_offer_that_breaks_a_limit() {
    let with = |f: &dyn Fn(&mut Offer)| {
        let mut o = usual();
        f(&mut o);
        sign(&o, &SEED)
    };
    assert_eq!(with(&|o| o.ttl = 0), Err(OfferError::TtlOutOfRange));
    assert_eq!(with(&|o| o.ttl = TTL_MAX + 1), Err(OfferError::TtlOutOfRange));
    assert!(with(&|o| o.ttl = TTL_MAX).is_ok());
    assert_eq!(with(&|o| o.name = String::new()), Err(OfferError::BadName));
    assert_eq!(with(&|o| o.name = "x".repeat(NAME_MAX + 1)), Err(OfferError::BadName));
    assert_eq!(with(&|o| o.name = "two\nlines".into()), Err(OfferError::BadName));
    assert_eq!(with(&|o| o.addrs.clear()), Err(OfferError::AddressCount));
    assert_eq!(with(&|o| o.addrs = vec![o.addrs[0].clone(); ADDRS_MAX + 1]), Err(OfferError::AddressCount));
    assert_eq!(with(&|o| o.addrs[0].port = 0), Err(OfferError::BadAddress));
    assert_eq!(with(&|o| o.addrs[0].host = Host::Name("bad host".into())), Err(OfferError::BadAddress));
}

#[test]
fn an_address_is_an_ipv4_address_or_a_plain_host_name_with_a_port() {
    assert_eq!(Addr::parse(Via::Direct, "192.168.1.20:8443").unwrap(), Addr { via: Via::Direct, host: Host::V4([192, 168, 1, 20]), port: 8443 });
    assert_eq!(Addr::parse(Via::Vpn, "IYAKKI-30ed15.Local:443").unwrap(), Addr { via: Via::Vpn, host: Host::Name("iyakki-30ed15.local".into()), port: 443 });
    assert_eq!(Addr::parse(Via::Direct, "192.168.1.20:8443").unwrap().text(), "192.168.1.20:8443");
    assert_eq!(Addr::parse(Via::Direct, "box.example.test:1").unwrap().text(), "box.example.test:1");
    let long = format!("{}.test:1", "a".repeat(HOST_MAX));
    for bad in ["", "host", "host:", "host:0", "host:65536", "host:+80", "host:80x", ":80", "300.1.1.1:80", "1.2.3:80", "1.2.3.4.5:80", "a b:80", "a/b:80", "-a.test:80", "a..b:80", ".a:80", "user@a.test:80", "[::1]:80", long.as_str()] {
        assert_eq!(Addr::parse(Via::Direct, bad), Err(OfferError::BadAddress), "{bad:?}");
    }
}

#[test]
fn the_phone_checks_the_time_and_the_key_it_knew() {
    let c = parse(&sign(&usual(), &SEED).unwrap()).unwrap();
    assert_eq!(c.accept(NOW, None), Ok(()));
    assert_eq!(c.accept(NOW + 299, None), Ok(()));
    assert_eq!(c.seconds_left(NOW + 299), 1);
    assert_eq!(c.accept(NOW + 300, None), Err(OfferError::Expired));
    assert_eq!(c.seconds_left(NOW + 300), 0);
    assert_eq!(c.accept(NOW + 86_400, None), Err(OfferError::Expired));
    // the phone's clock a little behind the instance's is fine, far behind is named
    assert_eq!(c.accept(NOW - SKEW_SECS, None), Ok(()));
    assert_eq!(c.accept(NOW - SKEW_SECS - 1, None), Err(OfferError::NotYetValid));
    // an instance that was paired before must still have its key
    assert_eq!(c.accept(NOW, Some(&public_of(&SEED))), Ok(()));
    assert_eq!(c.accept(NOW, Some(&public_of(&[0x43; 32]))), Err(OfferError::KeyChanged));
    // the key is checked first: a run-out offer with a strange key is reported as the strange key
    assert_eq!(c.accept(NOW + 9_999, Some(&[1; 32])), Err(OfferError::KeyChanged));
    for e in [OfferError::NotAnOffer, OfferError::BadVersion(2), OfferError::Expired, OfferError::NotYetValid, OfferError::KeyChanged, OfferError::BadSignature, OfferError::Malformed] {
        assert!(e.sentence().len() > 30 && e.sentence().ends_with('.'), "{e:?}");
    }
}

#[test]
fn the_token_is_never_printed() {
    let c = parse(&sign(&usual(), &SEED).unwrap()).unwrap();
    let shown = format!("{:?} {:?}", c, c.offer);
    assert!(shown.contains("token hidden") && shown.contains("Study box"), "{shown}");
    // token bytes a0 a1 a2 a3 in hex, and as a Debug list of numbers
    assert!(!shown.contains(&c.token_hex()[..16]) && !shown.contains("160, 161, 162"), "{shown}");
    assert_eq!(c.token_hex().len(), 64);
    assert!(c.token_hex().starts_with("a0a1a2a3"));
}

#[test]
fn the_link_form_carries_the_same_signed_bytes_and_its_host_is_not_believed() {
    let signed = sign(&usual(), &SEED).unwrap();
    let link = to_link(&signed, "192.168.1.20:8443");
    assert!(link.starts_with("https://192.168.1.20:8443/connect/m#"));
    assert!(!link[link.find('#').unwrap()..].contains(['=', '+', '/']), "the fragment is base64url without padding");
    let want = parse(&signed).unwrap();
    assert_eq!(from_scan(link.as_bytes()).unwrap(), want);
    assert_eq!(from_scan(format!("  {link}\n").as_bytes()).unwrap(), want);
    assert_eq!(from_scan(&signed).unwrap(), want);
    // somebody passes the link on with their own host in front: the offer inside is the same, and its addresses are the signed ones
    let moved = to_link(&signed, "evil.example.test");
    let c = from_scan(moved.as_bytes()).unwrap();
    assert_eq!(c, want);
    assert!(c.offer.addrs.iter().all(|a| !a.text().contains("evil")));
    for bad in ["https://x.test/connect#abc", "http://192.168.1.20:8443/connect/m#abc", "https://x.test/connect/m", "https://x.test/connect/m#not base64!", "https://x.test/other/connect/m#QUJD", "hello", "https://x.test/connect/m#QUJD"] {
        assert_eq!(from_scan(bad.as_bytes()), Err(OfferError::NotAnOffer), "{bad}");
    }
    assert_eq!(from_scan(&[0xff, 0xfe, 0x00]), Err(OfferError::NotAnOffer));
    // a link whose fragment is an altered offer fails like the bytes do
    let mut m = signed.clone();
    m[50] ^= 1;
    assert_eq!(from_scan(to_link(&m, "h.test").as_bytes()), Err(OfferError::BadSignature));
}

#[test]
fn a_checked_offer_gives_the_client_link_and_the_instance_the_phone_remembers() {
    let c = parse(&sign(&usual(), &SEED).unwrap()).unwrap();
    let pin_hex: String = usual().pin.iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(c.connect_link("192.168.1.20:8443"), Some(format!("https://192.168.1.20:8443/connect?pin={pin_hex}#{}", c.token_hex())));
    assert_eq!(c.connect_link("192.168.1.99:8443"), None, "only a signed address gets a link");
    let i = c.to_instance();
    assert_eq!((i.id, i.name.as_str(), i.pin), (c.instance_id(), "Study box", usual().pin));
    assert_eq!(i.direct, ["192.168.1.20:8443", "iyakki-30ed15.local:8443"]);
    assert_eq!(i.vpn, ["10.77.0.2:8443"]);
}
