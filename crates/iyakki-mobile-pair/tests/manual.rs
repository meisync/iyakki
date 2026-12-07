//! A computer added by typing its address.
use iyakki_mobile_pair::manual::*;

const CODE: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";

#[test]
fn an_address_typed_any_of_the_usual_ways_is_understood() {
    let m = check("Study", "192.168.1.20", "", "", "").unwrap();
    assert_eq!((m.name.as_str(), m.addr.as_str(), m.pin, m.token.clone()), ("Study", "192.168.1.20:8443", None, None));
    assert_eq!(check("", " Box.Local ", " 9443 ", "", "").unwrap().addr, "box.local:9443");
    assert_eq!(check("", "box.local:7000", "9443", "", "").unwrap().addr, "box.local:7000", "a port in the address wins");
    assert_eq!(check("", "https://192.168.1.20:8443/connect?pin=abc#tok", "", "", "").unwrap().addr, "192.168.1.20:8443");
    assert_eq!(check("", "https://box.example.test/", "", "", "").unwrap().addr, "box.example.test:8443");
    assert_eq!(check("", "Box.Local", "", "", "").unwrap().name, "box.local", "an empty name becomes the host");
    assert_eq!(DEFAULT_PORT, 8443);
}

#[test]
fn a_fingerprint_is_read_the_way_the_computer_shows_it() {
    let pin: [u8; 32] = core::array::from_fn(|i| 0xa0 + i as u8);
    let shown = pin_text(&pin);
    assert!(shown.starts_with("A0:A1:A2:") && shown.len() == 95);
    assert_eq!(pin_from_text(&shown), Some(pin));
    assert_eq!(pin_from_text(&shown.to_lowercase().replace(':', " ")), Some(pin));
    assert_eq!(pin_from_text(&shown.replace(':', "")), Some(pin));
    assert_eq!(pin_from_text("AB:CD"), None);
    assert_eq!(pin_from_text(&"zz".repeat(32)), None);
    let m = check("x", "192.168.1.20", "", &format!("  {shown}\n"), &CODE.to_uppercase()).unwrap();
    assert_eq!((m.pin, m.token.as_deref()), (Some(pin), Some(CODE)));
}

#[test]
fn what_cannot_be_right_is_refused_with_its_own_sentence() {
    assert_eq!(check("", "", "", "", ""), Err(ManualError::NoHost));
    assert_eq!(check("", "  ", "8443", "", ""), Err(ManualError::NoHost));
    assert_eq!(check("", ":8443", "", "", ""), Err(ManualError::NoHost));
    assert_eq!(check("", "http://192.168.1.20", "", "", ""), Err(ManualError::NotHttps));
    for bad in ["a b", "user@box.local", "300.1.1.1", "box..local", "[::1]", "box.local:port", "-box"] {
        assert_eq!(check("", bad, "", "", ""), Err(ManualError::BadHost), "{bad:?}");
    }
    for bad in ["0", "65536", "x", "-1", "80 80", "+80"] {
        assert_eq!(check("", "box.local", bad, "", ""), Err(ManualError::BadPort), "{bad:?}");
    }
    assert_eq!(check("", "box.local:0", "", "", ""), Err(ManualError::BadPort));
    assert_eq!(check("", "box.local", "", "AB:CD", ""), Err(ManualError::BadPin));
    assert_eq!(check("", "box.local", "", "", "short"), Err(ManualError::BadCode));
    assert_eq!(check("", "box.local", "", "", &"g".repeat(64)), Err(ManualError::BadCode));
    assert_eq!(check(&"n".repeat(25), "box.local", "", "", ""), Err(ManualError::BadName));
    assert_eq!(check("two\nlines", "box.local", "", "", ""), Err(ManualError::BadName));
    for e in [ManualError::NoHost, ManualError::BadHost, ManualError::BadPort, ManualError::BadPin, ManualError::BadCode, ManualError::BadName, ManualError::NotHttps] {
        assert!(e.sentence().len() > 30 && e.sentence().ends_with('.'), "{e:?}");
    }
}

#[test]
fn the_code_is_never_printed() {
    let m = check("Study", "192.168.1.20", "", "", CODE).unwrap();
    let shown = format!("{m:?}");
    assert!(shown.contains("Study") && shown.contains("code hidden") && !shown.contains(&CODE[..10]), "{shown}");
}
