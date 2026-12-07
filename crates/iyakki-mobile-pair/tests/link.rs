//! The client link an instance shows today, as the phone reads it from a QR code.
use iyakki_mobile_pair::link::*;

const TOKEN: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";

#[test]
fn the_link_an_instance_shows_today_is_read() {
    let pin = "ab".repeat(32);
    let l = parse(&format!("https://192.168.1.20:8443/connect?pin={pin}#{TOKEN}")).unwrap();
    assert_eq!((l.addr.as_str(), l.pin, l.token.as_str()), ("192.168.1.20:8443", Some([0xab; 32]), TOKEN));
    assert_eq!(l.url(), format!("https://192.168.1.20:8443/connect?pin={pin}#{TOKEN}"));
    // a name, no port, no fingerprint (an instance behind a public certificate), upper case, spaces around
    let l = parse(&format!("  https://Box.Example.test/connect#{}\n", TOKEN.to_uppercase())).unwrap();
    assert_eq!((l.addr.as_str(), l.pin, l.token.as_str()), ("box.example.test:443", None, TOKEN));
    assert_eq!(l.url(), format!("https://box.example.test:443/connect#{TOKEN}"));
    // what the instance writes and what is read back agree
    assert_eq!(parse(&l.url()).unwrap(), l);
}

#[test]
fn other_codes_are_not_links_and_faulty_links_are_named() {
    let pin = "ab".repeat(32);
    for other in ["", "hello", "WIFI:T:WPA;S:x;P:y;;", "https://iyakki.test/", "https://iyakki.test/connect/m#QUJD", "https://iyakki.test/connected#abc", "ftp://iyakki.test/connect#abc", "https://iyakki.test", &format!("https://iyakki.test/connect#{}", "a".repeat(600))] {
        assert_eq!(parse(other), Err(LinkError::NotALink), "{other:?}");
    }
    assert_eq!(parse(&format!("http://192.168.1.20:8443/connect?pin={pin}#{TOKEN}")), Err(LinkError::NotHttps));
    for bad_host in ["user@box.test", "box.test:0", "a b", "[::1]:8443", "box.test:99999", ""] {
        assert_eq!(parse(&format!("https://{bad_host}/connect#{TOKEN}")), Err(LinkError::BadHost), "{bad_host:?}");
    }
    for bad_query in ["pin=abcd", "pin=", &format!("pin={}", "zz".repeat(32)), &format!("pin={pin}&next=https://evil.test/"), "other=1"] {
        assert_eq!(parse(&format!("https://box.test/connect?{bad_query}#{TOKEN}")), Err(LinkError::BadPin), "{bad_query:?}");
    }
    for bad_token in ["", "abc", "not-hex-not-hex-not-hex-not-hex-not-hex", &"a".repeat(129)] {
        assert_eq!(parse(&format!("https://box.test/connect#{bad_token}")), Err(LinkError::BadToken), "{bad_token:?}");
    }
    assert_eq!(parse("https://box.test/connect"), Err(LinkError::BadToken));
    for e in [LinkError::NotALink, LinkError::NotHttps, LinkError::BadHost, LinkError::BadPin, LinkError::BadToken] {
        assert!(e.sentence().len() > 30 && e.sentence().ends_with('.'));
    }
}

#[test]
fn the_token_is_never_printed() {
    let l = parse(&format!("https://192.168.1.20:8443/connect?pin={}#{TOKEN}", "ab".repeat(32))).unwrap();
    let shown = format!("{l:?}");
    assert!(shown.contains("192.168.1.20:8443") && shown.contains("token hidden") && !shown.contains(&TOKEN[..12]), "{shown}");
}

#[test]
fn a_link_with_the_computers_other_addresses_gives_them_all() {
    let pin = "ab".repeat(32);
    let l = parse(&format!("https://iyakki-box.local:8443/connect?pin={pin}&alt=192.168.1.20:8443,10.0.0.5:8443#{TOKEN}")).unwrap();
    assert_eq!((l.addr.as_str(), l.pin, l.alt.clone()), ("iyakki-box.local:8443", Some([0xab; 32]), vec!["192.168.1.20:8443".to_string(), "10.0.0.5:8443".to_string()]));
    // the link the phone opens is the plain pinned one (the other addresses are for the phone, not for the page)
    assert_eq!(l.url(), format!("https://iyakki-box.local:8443/connect?pin={pin}#{TOKEN}"));
    // no other addresses: an empty list, as before
    assert!(parse(&format!("https://box.test/connect?pin={pin}#{TOKEN}")).unwrap().alt.is_empty());
    // other addresses are believed only beside a fingerprint, at most four, each a plain host and port, none twice
    for bad in [format!("alt=192.168.1.20:8443"), format!("pin={pin}&alt="), format!("pin={pin}&alt=a b"), format!("pin={pin}&alt=user@x.test:1"), format!("pin={pin}&alt=1.1.1.1:1,1.1.1.2:1,1.1.1.3:1,1.1.1.4:1,1.1.1.5:1"), format!("pin={pin}&alt=x.test"), format!("pin={pin}&alt=1.1.1.1:1&alt=1.1.1.2:1"), format!("pin={pin}&next=https://evil.test/")] {
        assert_eq!(parse(&format!("https://box.test/connect?{bad}#{TOKEN}")), Err(LinkError::BadPin), "{bad}");
    }
    let l = parse(&format!("https://box.test:8443/connect?pin={pin}&alt=box.test:8443,1.1.1.1:8443,1.1.1.1:8443#{TOKEN}")).unwrap();
    assert_eq!(l.alt, ["1.1.1.1:8443"], "the link's own address and a repeat are not listed again");
}
