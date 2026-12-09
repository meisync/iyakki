//! The functions the app's page calls, natively: QR make and read, the offer check's JSON, the route choice's JSON, the parts
//! collector, and the C-style interface used the way the page uses it.
use iyakki_mobile_pair::offer::{public_of, sign, to_link, Addr, Offer};
use iyakki_mobile_proto::qrparts::Assembler;
use iyakki_mobile_proto::route::Via;
use iyakki_mobile_wasm::calls::*;

const SEED: [u8; 32] = [0x42; 32];
const NOW: u64 = 1_800_000_000;

fn usual() -> Vec<u8> {
    let o = Offer {
        issued: NOW as u32,
        ttl: 300,
        token: [0xab; 32],
        pin: [0x11; 32],
        name: "Study \"box\"".into(),
        addrs: vec![Addr::parse(Via::Direct, "192.168.1.20:8443").unwrap(), Addr::parse(Via::Vpn, "10.77.0.2:8443").unwrap()],
    };
    sign(&o, &SEED).unwrap()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// The symbol of `qr_make` as an RGBA picture, `scale` pixels to a module, with a quiet zone.
fn rgba(symbol: &[u8], scale: usize) -> (usize, Vec<u8>) {
    let size = symbol[0] as usize;
    let n = (size + 8) * scale;
    let mut px = vec![255u8; n * n * 4];
    for y in 0..size {
        for x in 0..size {
            if symbol[1 + y * size + x] == 1 {
                for dy in 0..scale {
                    for dx in 0..scale {
                        let at = (((y + 4) * scale + dy) * n + (x + 4) * scale + dx) * 4;
                        px[at..at + 3].copy_from_slice(&[0, 0, 0]);
                    }
                }
            }
        }
    }
    (n, px)
}

#[test]
fn a_symbol_made_here_is_read_back_from_its_picture() {
    let symbol = qr_make(b"https://iyakki.test/hello");
    let size = symbol[0] as usize;
    assert_eq!(size, 25, "25 bytes fit version 2");
    assert_eq!(symbol.len(), 1 + size * size);
    assert!(symbol[1..].iter().all(|m| *m <= 1));
    assert_eq!(&symbol[1..8], &[1; 7], "the finder pattern's top row");
    let (n, px) = rgba(&symbol, 4);
    assert_eq!(qr_scan_rgba(n, n, &px), b"https://iyakki.test/hello");
    // nothing to read, and too much to write
    assert!(qr_diag().starts_with("finders 3, groups 1, formats ") && qr_diag().ends_with("uncorrectable 0"), "{}", qr_diag());
    assert!(qr_scan_rgba(n, n, &vec![255u8; n * n * 4]).is_empty());
    assert_eq!(qr_diag(), "finders 0, groups 0, formats 0, uncorrectable 0");
    assert!(qr_scan_rgba(n, n, &px[..100]).is_empty(), "a short buffer is refused, not read past");
    assert!(qr_make(&vec![b'x'; 3000]).is_empty());
}

#[test]
fn a_good_offer_gives_the_instance_as_json_and_a_bad_one_a_sentence() {
    let signed = usual();
    let got = offer_check(&signed, NOW + 100, "");
    let signer = hex(&public_of(&SEED));
    assert!(got.starts_with("{\"ok\":true,"), "{got}");
    for want in [
        "\"name\":\"Study \\\"box\\\"\"".to_string(),
        format!("\"signer\":\"{signer}\""),
        format!("\"pin\":\"{}\"", "11".repeat(32)),
        "\"direct\":[\"192.168.1.20:8443\"]".to_string(),
        "\"vpn\":[\"10.77.0.2:8443\"]".to_string(),
        "\"left\":200".to_string(),
        format!("\"token\":\"{}\"", "ab".repeat(32)),
    ] {
        assert!(got.contains(&want), "{want} missing in {got}");
    }
    // the same through the link form, and with the key the phone remembers
    assert_eq!(offer_check(to_link(&signed, "192.168.1.20:8443").as_bytes(), NOW + 100, &signer), got);
    // refusals: a code and a sentence, and never the token
    for (scanned, now, known, code) in [
        (signed.clone(), NOW + 300, String::new(), "expired"),
        (signed.clone(), NOW - 1_000, String::new(), "not-yet-valid"),
        (signed.clone(), NOW, "22".repeat(32), "key-changed"),
        (signed.clone(), NOW, "garbage".to_string(), "key-changed"),
        (b"WIFI:T:WPA;S:x;P:y;;".to_vec(), NOW, String::new(), "not-an-offer"),
        ({ let mut m = signed.clone(); m[60] ^= 1; m }, NOW, String::new(), "signature"),
        (signed[..signed.len() - 3].to_vec(), NOW, String::new(), "malformed"),
    ] {
        let got = offer_check(&scanned, now, &known);
        assert!(got.starts_with(&format!("{{\"ok\":false,\"code\":\"{code}\",\"error\":\"")), "{code}: {got}");
        assert!(got.ends_with(".\"}") && !got.contains("abab"), "{got}");
    }
}

#[test]
fn the_client_link_an_instance_shows_today_is_read_as_json() {
    let token = "0123456789abcdef".repeat(4);
    let pin = "cd".repeat(32);
    assert_eq!(
        link_check(format!("https://192.168.1.20:8443/connect?pin={pin}#{token}").as_bytes()),
        format!("{{\"ok\":true,\"addr\":\"192.168.1.20:8443\",\"pin\":\"{pin}\",\"url\":\"https://192.168.1.20:8443/connect?pin={pin}#{token}\",\"alt\":[]}}")
    );
    assert!(link_check(format!("https://box.example.test/connect#{token}").as_bytes()).contains("\"addr\":\"box.example.test:443\",\"pin\":\"\""));
    assert!(link_check(format!("https://box.local:8443/connect?pin={pin}&alt=192.168.1.20:8443#{token}").as_bytes()).contains("\"alt\":[\"192.168.1.20:8443\"]"));
    assert!(link_check(b"hello").starts_with("{\"ok\":false,\"code\":\"not-a-link\""));
    assert!(link_check(&[0xff, 0xfe]).starts_with("{\"ok\":false,\"code\":\"not-a-link\""));
    assert!(link_check(format!("http://192.168.1.20/connect#{token}").as_bytes()).starts_with("{\"ok\":false,\"code\":\"not-https\""));
    assert!(link_check(b"https://192.168.1.20/connect#short").starts_with("{\"ok\":false,\"code\":\"malformed\""));
}

#[test]
fn the_way_is_chosen_from_the_answers_the_shell_collected() {
    let pin = "11".repeat(32);
    let other = "99".repeat(32);
    let base = format!("mode auto\ntunnel down\npin {pin}\ndirect 192.168.1.20:8443\nvpn 10.77.0.2:8443\n");
    assert_eq!(route_choose(&format!("{base}answer direct 192.168.1.20:8443 {pin}\n")), "{\"ok\":true,\"via\":\"direct\",\"addr\":\"192.168.1.20:8443\",\"wrong\":[]}");
    let got = route_choose(&base);
    assert!(got.starts_with("{\"ok\":false,\"code\":\"vpn-down\",\"error\":\"The VPN to home is off."), "{got}");
    let got = route_choose(&format!("{base}answer direct 192.168.1.20:8443 {other}\n"));
    assert!(got.starts_with("{\"ok\":false,\"code\":\"wrong-pin\"") && got.ends_with("\"wrong\":[\"direct 192.168.1.20:8443\"]}"), "{got}");
    let up = base.replace("tunnel down", "tunnel up");
    assert_eq!(
        route_choose(&format!("{up}answer direct 192.168.1.20:8443 {other}\nanswer vpn 10.77.0.2:8443 {pin}\n")),
        "{\"ok\":true,\"via\":\"vpn\",\"addr\":\"10.77.0.2:8443\",\"wrong\":[\"direct 192.168.1.20:8443\"]}"
    );
    // VPN only with a direct answer on the table: not used
    let vpn_only = base.replace("mode auto", "mode vpn");
    assert!(route_choose(&format!("{vpn_only}answer direct 192.168.1.20:8443 {pin}\n")).contains("\"code\":\"vpn-down\""));
    assert!(route_choose(&base.replace("tunnel down", "tunnel none")).contains("\"code\":\"vpn-not-set-up\""));
    assert!(route_choose(&format!("mode direct\npin {pin}\ndirect 192.168.1.20:8443\n")).contains("\"code\":\"unreachable\""));
    assert!(route_choose(&format!("mode direct\npin {pin}\n")).contains("\"code\":\"nothing-to-try\""));
    // a request that cannot be read is refused whole
    for bad in ["", "mode auto\n", "mode sideways\npin 00\n", &format!("mode auto\npin {pin}\nanswer direct x nothex\n"), &format!("mode auto\npin {pin}\nfly me to the moon\n"), "mode auto\npin 1234\n"] {
        assert!(route_choose(bad).starts_with("{\"ok\":false,\"code\":\"request\""), "{bad:?}");
    }
}

#[test]
fn a_long_text_goes_through_the_parts_collector() {
    let text = "clipboard ".repeat(70);
    let packed = parts_split(7, 1, text.as_bytes());
    let mut parts = Vec::new();
    let mut at = 0;
    while at < packed.len() {
        let n = u16::from_be_bytes([packed[at], packed[at + 1]]) as usize;
        parts.push(packed[at + 2..at + 2 + n].to_vec());
        at += 2 + n;
    }
    assert_eq!(parts.len(), 3);
    let mut a = Assembler::new();
    assert_eq!(parts_push(&mut a, b"https://iyakki.test/"), [0]);
    assert_eq!(parts_push(&mut a, &parts[2]), [1, 1, 3]);
    assert_eq!(parts_push(&mut a, &parts[2]), [1, 1, 3]);
    assert_eq!(parts_push(&mut a, &parts_split(8, 1, b"other")[2..]), [3]);
    assert_eq!(parts_push(&mut a, &parts[0]), [1, 2, 3]);
    let done = parts_push(&mut a, &parts[1]);
    assert_eq!((done[0], done[1], &done[2..]), (2, 1, text.as_bytes()));
    let mut cut = parts[0].clone();
    cut.pop();
    assert_eq!(parts_push(&mut a, &cut), [5]);
    assert!(parts_split(7, 9, b"x").is_empty() && parts_split(7, 1, b"").is_empty());
}

#[test]
fn the_c_style_interface_works_the_way_the_page_uses_it() {
    use iyakki_mobile_wasm::*;
    // SAFETY: every block is one of im_alloc with the same length, filled before use and freed once
    unsafe {
        let put = |data: &[u8]| -> (*mut u8, usize) {
            let p = im_alloc(data.len());
            std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
            (p, data.len())
        };
        let result = || std::slice::from_raw_parts(im_result(), im_result_len()).to_vec();
        let (p, n) = put(b"hello phone");
        let len = im_qr_make(p, n);
        im_free(p, n);
        let symbol = result();
        assert_eq!((len, symbol[0]), (1 + 21 * 21, 21));
        let (side, px) = rgba(&symbol, 4);
        let (p, n) = put(&px);
        assert_eq!(im_qr_scan_rgba(side, side, p, n), 11);
        im_free(p, n);
        assert_eq!(result(), b"hello phone");
        let signed = usual();
        let (p, n) = put(&signed);
        im_offer_check(p, n, (NOW + 1) as f64, std::ptr::null(), 0);
        assert!(result().starts_with(b"{\"ok\":true"));
        im_offer_check(p, n, f64::NAN, std::ptr::null(), 0);
        assert!(String::from_utf8(result()).unwrap().contains("not-yet-valid"), "a clock that gives no number is not 'now'");
        im_free(p, n);
        let (p, n) = put(b"mode direct\npin zz\n");
        im_route_choose(p, n);
        im_free(p, n);
        assert!(result().starts_with(b"{\"ok\":false,\"code\":\"request\""));
        assert_eq!(im_parts_split(1, 1, std::ptr::null(), 0), 0);
        let (p, n) = put(b"abc");
        assert_eq!(im_parts_split(1, 1, p, n), 2 + 21 + 3);
        im_free(p, n);
        let part = result()[2..].to_vec();
        let (p, n) = put(&part);
        assert_eq!(im_parts_push(p, n), 5);
        im_free(p, n);
        assert_eq!(result(), [2, 1, b'a', b'b', b'c']);
        im_parts_reset();
    }
}

#[test]
fn a_typed_computer_a_vpn_profile_and_a_station_are_checked_as_json() {
    let pin = "ab".repeat(32);
    let got = manual_check(&format!("Study\n192.168.1.20\n\n{pin}\n"));
    assert_eq!(got, format!("{{\"ok\":true,\"name\":\"Study\",\"addr\":\"192.168.1.20:8443\",\"pin\":\"{pin}\",\"shown\":\"{}\",\"token\":\"\"}}", vec!["AB"; 32].join(":")));
    assert!(manual_check("\r\nbox.local\r\n9443\r\n\r\n").contains("\"name\":\"box.local\",\"addr\":\"box.local:9443\",\"pin\":\"\",\"shown\":\"\""));
    assert!(manual_check("x").starts_with("{\"ok\":false,\"error\":\"Type the address"));
    assert!(manual_check("x\nhttp://a.test").contains("secure connection"));
    assert_eq!(pin_show(&pin), vec!["AB"; 32].join(":"));
    assert_eq!(pin_show("nonsense"), "");
    let profile = "[Interface]\nPrivateKey = yAnz5TF+lXXJte14tji3zlMNq+hd2rYUIgJBgB3fBmk=\nAddress = 10.77.0.9/32\n[Peer]\nPublicKey = xTIBA5rboUvnH4htodjb6e697QjLERt1NAB4mZqp8Dg=\nAllowedIPs = 10.77.0.0/24\nEndpoint = home.example.test:51820\n";
    let got = vpn_inspect(profile.as_bytes());
    assert!(got.starts_with("{\"ok\":true,\"kind\":\"wireguard\",\"ending\":\"conf\",\"endpoints\":[\"home.example.test:51820\"],\"routes\":[\"10.77.0.0/24\"],\"secret\":true,\"lines\":[\"WireGuard profile\""), "{got}");
    assert!(!got.contains("yAnz5") && !got.contains("xTIBA5"), "a key is in the answer: {got}");
    assert!(vpn_inspect(b"a shopping list").starts_with("{\"ok\":false,\"error\":\"This is neither"));
    assert_eq!(station_check("Jazz  FM\nhttps://jazz.example.org/live.mp3"), "{\"ok\":true,\"name\":\"Jazz FM\",\"url\":\"https://jazz.example.org/live.mp3\"}");
    assert!(station_check("Jazz FM\nhttp://jazz.example.org/live.mp3").contains("secure address"));
    assert!(station_check("only a name").starts_with("{\"ok\":false"));
}

#[test]
fn the_tunnel_rule_answers_start_keep_and_stop_with_the_state_the_page_keeps() {
    let first = vpn_use("state off\nmode a when\nevent acquire a\n");
    assert_eq!(first, "{\"ok\":true,\"step\":\"start\",\"state\":\"starting\",\"open\":[[\"a\",1]]}");
    let second = vpn_use("state up\nmode a when\nmode b when\nopen a 1\nevent acquire b\n");
    assert_eq!(second, "{\"ok\":true,\"step\":\"keep\",\"state\":\"up\",\"open\":[[\"a\",1],[\"b\",1]]}");
    let third = vpn_use("state up\nmode a when\nopen a 1\nevent release a\n");
    assert_eq!(third, "{\"ok\":true,\"step\":\"stop\",\"state\":\"stopping\",\"open\":[]}");
    let always = vpn_use("state off\nmode h always\nevent started\n");
    assert!(always.contains("\"step\":\"start\""), "{always}");
    let down = vpn_use("state stopping\nmode a when\nopen a 1\nevent down\n");
    assert!(down.contains("\"step\":\"start\""), "{down}");
}

#[test]
fn the_tunnel_rule_refuses_what_it_cannot_read_and_never_starts_for_an_off_computer() {
    for bad in ["", "event\n", "event fly a\n", "state sideways\nevent started\n", "mode a when\n", "open a x\nevent started\n", "event acquire\n"] {
        let got = vpn_use(bad);
        assert!(got.starts_with("{\"ok\":false,\"error\":"), "{bad:?} -> {got}");
    }
    assert!(vpn_use("state off\nmode a off\nevent acquire a\n").contains("\"step\":\"keep\""));
}

#[test]
fn the_route_request_may_carry_the_computers_own_vpn_setting() {
    let pin = hex(&[0x11; 32]);
    let base = format!("mode direct\nuse always\ntunnel none\npin {pin}\ndirect 192.168.1.20:8443\nvpn 10.77.0.2:8443\n");
    let got = route_choose(&base);
    assert!(got.contains("\"code\":\"vpn-not-set-up\""), "a computer that wants the VPN is not reached directly by a global 'directly only': {got}");
    let off = route_choose(&base.replace("use always", "use off"));
    assert!(off.contains("\"code\":\"unreachable\"") || off.contains("nothing"), "{off}");
}
