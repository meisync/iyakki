//! The functions the app's page calls, as plain Rust: bytes and text in, bytes or a small JSON text out. `lib.rs` wraps each one for
//! WebAssembly; the tests call them directly. JSON is written by hand (a dozen fields) so the module needs no serialiser.

use iyakki_mobile_pair::link::{self, LinkError};
use iyakki_mobile_pair::manual;
use iyakki_mobile_pair::offer::{self, OfferError};
use iyakki_mobile_proto::bytes::{hex, unhex};
use iyakki_mobile_proto::qrparts::{self, Assembler, Kind, PartsError, Progress};
use iyakki_mobile_proto::radio;
use iyakki_mobile_proto::vpnconf;
use iyakki_mobile_proto::vpnuse::{self, Step, UseMode, Users};
use iyakki_mobile_proto::route::{self, fake::FakeNet, Instance, Mode, Tunnel, Via};
use iyakki_qr::{qr, qr_decode};

/// A text inside JSON quotes.
pub fn json_text(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn json_list(items: &[String]) -> String {
    format!("[{}]", items.iter().map(|s| json_text(s)).collect::<Vec<_>>().join(","))
}

/// A QR symbol for `data` (level L, the smallest version that holds it): one byte for the size in modules, then one byte (0 or 1) for
/// each module, row by row. Empty when the data does not fit a symbol (more than 2953 bytes).
pub fn qr_make(data: &[u8]) -> Vec<u8> {
    match qr::encode_level(data, qr::Level::L) {
        Some(q) => {
            let mut out = Vec::with_capacity(1 + q.size * q.size);
            out.push(q.size as u8);
            for y in 0..q.size {
                for x in 0..q.size {
                    out.push(q.get(x, y) as u8);
                }
            }
            out
        }
        None => Vec::new(),
    }
}

/// What the last reading saw, as one short line for a scanner's own diagnosis (numbers only, never the content of a code):
/// `finders N, groups N, formats N, uncorrectable N`.
pub fn qr_diag() -> String {
    let d = qr_decode::last_diag();
    format!("finders {}, groups {}, formats {}, uncorrectable {}", d.finders, d.tried, d.formats, d.uncorrectable)
}

/// Read a QR code in an RGBA picture (what a canvas hands out). Empty when there is none.
pub fn qr_scan_rgba(w: usize, h: usize, rgba: &[u8]) -> Vec<u8> {
    qr_decode::decode_rgba(w, h, rgba).unwrap_or_default()
}

fn offer_code(e: &OfferError) -> &'static str {
    match e {
        OfferError::NotAnOffer => "not-an-offer",
        OfferError::BadVersion(_) => "version",
        OfferError::Expired => "expired",
        OfferError::NotYetValid => "not-yet-valid",
        OfferError::KeyChanged => "key-changed",
        OfferError::BadSignature | OfferError::BadKey => "signature",
        _ => "malformed",
    }
}

/// Check what a camera read as a pairing offer. `now` is seconds since 1970; `known_hex` is the key (hex) the phone remembers for this
/// instance, or empty. The answer is JSON: `{"ok":true,"id","name","signer","pin","direct":[..],"vpn":[..],"left","token"}` or
/// `{"ok":false,"code","error"}` where `error` is the sentence for the screen. The token is handed out only for an offer that passed
/// every check.
pub fn offer_check(scanned: &[u8], now: u64, known_hex: &str) -> String {
    let fail = |e: OfferError| format!("{{\"ok\":false,\"code\":{},\"error\":{}}}", json_text(offer_code(&e)), json_text(&e.sentence()));
    let c = match offer::from_scan(scanned) {
        Ok(c) => c,
        Err(e) => return fail(e),
    };
    let known: Option<[u8; 32]> = match known_hex {
        "" => None,
        h => match unhex(h).and_then(|b| b.try_into().ok()) {
            Some(k) => Some(k),
            // a remembered key that cannot be read is treated as a different key, never as "no key"
            None => return fail(OfferError::KeyChanged),
        },
    };
    if let Err(e) = c.accept(now, known.as_ref()) {
        return fail(e);
    }
    let i = c.to_instance();
    format!(
        "{{\"ok\":true,\"id\":{},\"name\":{},\"signer\":{},\"pin\":{},\"direct\":{},\"vpn\":{},\"left\":{},\"token\":{}}}",
        json_text(&hex(&i.id)),
        json_text(&i.name),
        json_text(&hex(&c.signer)),
        json_text(&hex(&i.pin)),
        json_list(&i.direct),
        json_list(&i.vpn),
        c.seconds_left(now),
        json_text(&c.token_hex())
    )
}

/// Check what a camera read as the client link an instance shows today (`https://HOST/connect?pin=HEX#TOKEN`). The answer is JSON:
/// `{"ok":true,"addr","pin","url","alt":[..]}` (`pin` is empty when the link carries none; `alt` are the computer's other addresses) or `{"ok":false,"code","error"}`.
pub fn link_check(scanned: &[u8]) -> String {
    let fail = |e: LinkError| {
        let code = match e {
            LinkError::NotALink => "not-a-link",
            LinkError::NotHttps => "not-https",
            _ => "malformed",
        };
        format!("{{\"ok\":false,\"code\":{},\"error\":{}}}", json_text(code), json_text(&e.sentence()))
    };
    let Ok(text) = std::str::from_utf8(scanned) else { return fail(LinkError::NotALink) };
    match link::parse(text) {
        Ok(l) => format!("{{\"ok\":true,\"addr\":{},\"pin\":{},\"url\":{},\"alt\":{}}}", json_text(&l.addr), json_text(&l.pin.map(|p| hex(&p)).unwrap_or_default()), json_text(&l.url()), json_list(&l.alt)),
        Err(e) => fail(e),
    }
}

/// Choose the way to an instance from what the shell found out. The request is lines of text:
/// `mode auto|vpn|direct`, `tunnel up|down|none`, `pin HEX`, `direct ADDR`, `vpn ADDR` (the instance's addresses, in order), and
/// `answer direct|vpn ADDR HEX` (an address that answered, with the fingerprint of the certificate it showed). The answer is JSON:
/// `{"ok":true,"via":"direct"|"vpn","addr","wrong":[..]}` or `{"ok":false,"code","error","wrong":[..]}`.
pub fn route_choose(request: &str) -> String {
    let bad = |why: &str| format!("{{\"ok\":false,\"code\":\"request\",\"error\":{},\"wrong\":[]}}", json_text(why));
    let pin32 = |h: &str| -> Option<[u8; 32]> { unhex(h).and_then(|b| b.try_into().ok()) };
    let via_of = |w: &str| match w {
        "direct" => Some(Via::Direct),
        "vpn" => Some(Via::Vpn),
        _ => None,
    };
    let mut mode = None;
    let mut per = UseMode::Off;
    let mut net = FakeNet::new(Tunnel::NotSetUp);
    let mut inst = Instance { id: [0; 8], name: String::new(), pin: [0; 32], direct: Vec::new(), vpn: Vec::new() };
    let mut have_pin = false;
    for line in request.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let words: Vec<&str> = line.split_whitespace().collect();
        match words.as_slice() {
            ["mode", "auto"] => mode = Some(Mode::Auto),
            ["mode", "vpn"] => mode = Some(Mode::VpnOnly),
            ["mode", "direct"] => mode = Some(Mode::DirectOnly),
            ["use", w] => per = UseMode::parse(w),
            ["tunnel", "up"] => net.tunnel = Tunnel::Up,
            ["tunnel", "down"] => net.tunnel = Tunnel::Down,
            ["tunnel", "none"] => net.tunnel = Tunnel::NotSetUp,
            ["pin", h] => match pin32(h) {
                Some(p) => {
                    inst.pin = p;
                    have_pin = true;
                }
                None => return bad("The fingerprint of the computer could not be read."),
            },
            ["direct", a] => inst.direct.push(a.to_string()),
            ["vpn", a] => inst.vpn.push(a.to_string()),
            ["answer", v, a, h] => match (via_of(v), pin32(h)) {
                (Some(v), Some(p)) => net.answers.push((v, a.to_string(), p)),
                _ => return bad("An answer from the network could not be read."),
            },
            _ => return bad("The request could not be read."),
        }
    }
    let (Some(mode), true) = (mode, have_pin) else { return bad("The request names no mode or no fingerprint.") };
    let mode = vpnuse::effective_mode(mode, per);
    let name = |v: Via| if v == Via::Vpn { "vpn" } else { "direct" };
    let wrong = |w: &[(Via, String)]| json_list(&w.iter().map(|(v, a)| format!("{} {a}", name(*v))).collect::<Vec<_>>());
    match route::choose(mode, &inst, &mut net) {
        Ok(r) => format!("{{\"ok\":true,\"via\":{},\"addr\":{},\"wrong\":{}}}", json_text(name(r.via)), json_text(&r.addr), wrong(&r.wrong_pin)),
        Err(e) => {
            let (code, w) = match &e {
                route::RouteError::NothingToTry(_) => ("nothing-to-try", Vec::new()),
                route::RouteError::VpnDown => ("vpn-down", Vec::new()),
                route::RouteError::VpnNotSetUp => ("vpn-not-set-up", Vec::new()),
                route::RouteError::WrongPin(w) => ("wrong-pin", w.clone()),
                route::RouteError::Unreachable { .. } => ("unreachable", Vec::new()),
            };
            format!("{{\"ok\":false,\"code\":{},\"error\":{},\"wrong\":{}}}", json_text(code), json_text(&e.sentence()), wrong(&w))
        }
    }
}

/// Cut `data` into QR parts: for each part two bytes of length (big-endian), then the part. Empty when the data is empty or too big.
/// `kind`: 1 text, 2 address, 3 bytes.
pub fn parts_split(id: u32, kind: u8, data: &[u8]) -> Vec<u8> {
    let kind = match kind {
        1 => Kind::Text,
        2 => Kind::Url,
        3 => Kind::Bytes,
        _ => return Vec::new(),
    };
    let mut out = Vec::new();
    for p in qrparts::split(id, kind, data).unwrap_or_default() {
        out.extend_from_slice(&(p.len() as u16).to_be_bytes());
        out.extend_from_slice(&p);
    }
    out
}

/// One scanned code handed to the collector. The answer starts with one byte: 0 not a part (go on looking), 1 a part was taken
/// (then: have, total, one byte each), 2 done (then: kind, one byte, and the content), 3 a part of another transfer, 4 the content was
/// damaged (start again), 5 an impossible part.
pub fn parts_push(a: &mut Assembler, scanned: &[u8]) -> Vec<u8> {
    match a.push(scanned) {
        Ok(Progress::Need { have, total }) => vec![1, have as u8, total as u8],
        Ok(Progress::Done { kind, data }) => {
            let mut out = vec![2, kind as u8];
            out.extend_from_slice(&data);
            out
        }
        Err(PartsError::OtherTransfer) => vec![3],
        Err(PartsError::Corrupt) => vec![4],
        Err(PartsError::BadPart) => vec![5],
        Err(_) => vec![0],
    }
}

/// Check a computer the person typed in. The request is five lines: name, host, port, fingerprint, one-time code (any may be empty
/// except the host). The answer is JSON: `{"ok":true,"name","addr","pin","shown","token"}` (`pin` is 64 hex digits or empty, `shown` the
/// same fingerprint as the computer writes it, `token` the code or empty) or `{"ok":false,"error"}`.
pub fn manual_check(request: &str) -> String {
    let mut f = request.split('\n').map(|l| l.trim_end_matches('\r'));
    let mut next = || f.next().unwrap_or("");
    let (name, host, port, pin, code) = (next(), next(), next(), next(), next());
    match manual::check(name, host, port, pin, code) {
        Ok(m) => format!(
            "{{\"ok\":true,\"name\":{},\"addr\":{},\"pin\":{},\"shown\":{},\"token\":{}}}",
            json_text(&m.name),
            json_text(&m.addr),
            json_text(&m.pin.map(|p| hex(&p)).unwrap_or_default()),
            json_text(&m.pin.map(|p| manual::pin_text(&p)).unwrap_or_default()),
            json_text(m.token.as_deref().unwrap_or(""))
        ),
        Err(e) => format!("{{\"ok\":false,\"error\":{}}}", json_text(&e.sentence())),
    }
}

/// A fingerprint (64 hex digits) as the computer's Settings write it (`AB:CD:..`); empty when it is not one.
pub fn pin_show(hex_text: &str) -> String {
    manual::pin_from_text(hex_text).map(|p| manual::pin_text(&p)).unwrap_or_default()
}

/// Look at an imported VPN profile. The answer is JSON and holds nothing secret:
/// `{"ok":true,"kind":"wireguard"|"openvpn","ending","endpoints":[..],"routes":[..],"secret":bool,"lines":[..]}` or `{"ok":false,"error"}`.
pub fn vpn_inspect(profile: &[u8]) -> String {
    match vpnconf::inspect(profile) {
        Ok(s) => format!(
            "{{\"ok\":true,\"kind\":{},\"ending\":{},\"endpoints\":{},\"routes\":{},\"secret\":{},\"lines\":{}}}",
            json_text(s.kind.word()),
            json_text(s.kind.ending()),
            json_list(&s.endpoints),
            json_list(&s.routes),
            s.has_secret,
            json_list(&s.lines())
        ),
        Err(e) => format!("{{\"ok\":false,\"error\":{}}}", json_text(&e.sentence())),
    }
}

/// Check a station for the phone's own player. The request is two lines: name, stream address. The answer is JSON:
/// `{"ok":true,"name","url"}` or `{"ok":false,"error"}`.
pub fn station_check(request: &str) -> String {
    let (name, url) = request.split_once('\n').unwrap_or((request, ""));
    match radio::station_check(name, url) {
        Ok((name, url)) => format!("{{\"ok\":true,\"name\":{},\"url\":{}}}", json_text(&name), json_text(&url)),
        Err(e) => format!("{{\"ok\":false,\"error\":{}}}", json_text(&e.sentence())),
    }
}

/// The rule for when the phone's own tunnel runs, for the page (F-MOB-19). The page keeps the state between calls and hands it in:
/// `state off|starting|up|stopping`, `mode ID off|when|always` (the saved setting of each computer), `open ID N` (connections now open), and
/// one `event`: `acquire ID`, `release ID`, `set ID WORD`, `forget ID`, `started` (the app began), `up` or `down` (what the tunnel reported).
/// The answer is JSON: `{"ok":true,"step":"start"|"stop"|"keep","state":WORD,"open":[[ID,N],..]}` or `{"ok":false,"error":..}`.
pub fn vpn_use(request: &str) -> String {
    let bad = |why: &str| format!("{{\"ok\":false,\"error\":{}}}", json_text(why));
    let id_ok = |id: &str| !id.is_empty() && id.len() <= 80 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.:".contains(&b));
    let mut users = Users::new();
    let mut step = None;
    let mut state_seen = false;
    let mut events = Vec::new();
    for line in request.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let words: Vec<&str> = line.split_whitespace().collect();
        match words.as_slice() {
            ["state", w] if ["off", "starting", "up", "stopping"].contains(w) => {
                users.restore_state(w);
                state_seen = true;
            }
            ["mode", id, w] if id_ok(id) => users.load(id, UseMode::parse(w)),
            ["open", id, n] if id_ok(id) => match n.parse::<u32>() {
                Ok(n) => users.restore_open(id, n),
                Err(_) => return bad("A count of connections could not be read."),
            },
            ["event", rest @ ..] => events.push(rest.to_vec()),
            _ => return bad("The request could not be read."),
        }
    }
    if !state_seen || events.len() != 1 {
        return bad("The request needs a state and one event.");
    }
    match events[0].as_slice() {
        ["acquire", id] if id_ok(id) => step = Some(users.acquire(id)),
        ["release", id] if id_ok(id) => step = Some(users.release(id)),
        ["forget", id] if id_ok(id) => step = Some(users.forget(id)),
        ["set", id, w] if id_ok(id) => step = Some(users.set_mode(id, UseMode::parse(w))),
        ["started"] => step = Some(users.app_started()),
        ["up"] => step = Some(users.tunnel_changed(true)),
        ["down"] => step = Some(users.tunnel_changed(false)),
        _ => {}
    }
    let Some(step) = step else { return bad("The event could not be read.") };
    let word = match step {
        Step::Start => "start",
        Step::Stop => "stop",
        Step::Keep => "keep",
    };
    let open: Vec<String> = users.open_counts().iter().map(|(id, n)| format!("[{},{n}]", json_text(id))).collect();
    format!("{{\"ok\":true,\"step\":\"{word}\",\"state\":\"{}\",\"open\":[{}]}}", users.state_word(), open.join(","))
}
