use super::*;

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

#[test]
fn every_client_message_survives_encode_and_decode() {
    let all = vec![
        ClientMsg::Hello { v: 1, min_v: 1, offered: s(&["picture"]), needed: s(&["calls"]), client: "web".into(), mode: None },
        ClientMsg::Enrol { token: "t".into(), public: "ab".repeat(32), name: "Maya's laptop".into() },
        ClientMsg::Auth { authorization: "IYAKKI-SIG id=x".into() },
        ClientMsg::SignIn { user: "ann".into(), password: "pw".into() },
        ClientMsg::Call { id: 7, capability: "camera.view".into(), unit: Some("usb:1".into()) },
        ClientMsg::Input { msg: r#"{"t":"key"}"#.into() },
        ClientMsg::PictureOpen { deflate: true },
        ClientMsg::Ack { seq: 9 },
        ClientMsg::Resume { last_seq: 3 },
        ClientMsg::Ping { ts: 5 },
        ClientMsg::Bye,
        ClientMsg::AppOpen { app: "sample".into(), w: 800, h: 600 },
        ClientMsg::AppInput { lines: "key enter\naction 3".into() },
        ClientMsg::AppClose,
    ];
    for m in all {
        assert_eq!(decode_client(&encode_client(&m)).unwrap(), m);
    }
}

#[test]
fn every_server_message_survives_encode_and_decode() {
    let all = vec![
        ServerMsg::HelloOk { v: 1, caps: s(&["picture"]), challenge: "ff".into(), tile: 64, max_message: 10, deprecations: vec![] },
        ServerMsg::Enrolled { device: "d".into(), challenge: "c".into() },
        ServerMsg::Authed { device: "d".into(), name: "n".into() },
        ServerMsg::SignedIn { person: "ann".into() },
        ServerMsg::CallOk { id: 1, detail: String::new() },
        ServerMsg::CallErr { id: 2, code: "not_granted".into(), message: "no".into() },
        ServerMsg::Event { seq: 4, topic: "t".into(), body: "b".into() },
        ServerMsg::ResumeOk { from: 1, count: 2 },
        ServerMsg::ResumeGap { oldest: 8 },
        ServerMsg::PictureOk,
        ServerMsg::Pong { ts: 1 },
        ServerMsg::Error { code: ErrorCode::BadSignature, message: "x".into() },
        ServerMsg::Bye { reason: "revoked".into() },
    ];
    for m in all {
        assert_eq!(decode_server(&encode_server(&m)).unwrap(), m);
    }
}

#[test]
fn error_codes_are_stable_strings_and_match_the_wire() {
    for (c, w) in [(ErrorCode::VersionMismatch, "version_mismatch"), (ErrorCode::TokenUsed, "token_used"), (ErrorCode::DeviceRevoked, "device_revoked"), (ErrorCode::Replayed, "replayed"), (ErrorCode::NotSignedIn, "not_signed_in")] {
        assert_eq!(c.as_str(), w);
        assert_eq!(serde_json::to_string(&c).unwrap(), format!("\"{w}\""));
    }
}

#[test]
fn a_hello_with_only_the_version_is_enough_and_unknown_messages_are_refused() {
    let m = decode_client(r#"{"t":"hello","v":1}"#).unwrap();
    assert_eq!(m, ClientMsg::Hello { v: 1, min_v: 1, offered: vec![], needed: vec![], client: String::new(), mode: None });
    assert_eq!(decode_client(r#"{"t":"nope"}"#).unwrap(), ClientMsg::Unknown, "a type a newer client added is an open case, not an error");
    assert_eq!(decode_client("not json").unwrap_err().code, ErrorCode::BadMessage);
    assert_eq!(decode_client(&format!(r#"{{"t":"ping","ts":1,"x":"{}"}}"#, "a".repeat(MAX_TEXT))).unwrap_err().code, ErrorCode::TooBig);
}

/// F-SDK-6501 (ADDITIVE): the hello may carry `mode` (the remote client mode the client would like, a word the instance's mode book understands).
/// A hello without it is read exactly as before and, with none, is written exactly as before (no `mode` key), so an older instance and an older
/// client see the old bytes. The answer is its own message `mode`, sent only to a client that asked; an older client reads it as an unknown message.
#[test]
fn the_hello_mode_and_the_mode_answer_are_additive() {
    let asked = ClientMsg::Hello { v: 1, min_v: 1, offered: vec![], needed: vec![], client: "web".into(), mode: Some("frame".into()) };
    assert!(encode_client(&asked).contains(r#""mode":"frame""#));
    assert_eq!(decode_client(&encode_client(&asked)).unwrap(), asked);
    let none = ClientMsg::Hello { v: 1, min_v: 1, offered: vec![], needed: vec![], client: "web".into(), mode: None };
    assert!(!encode_client(&none).contains("mode"), "no key when nothing was asked: {}", encode_client(&none));
    assert_eq!(decode_client(r#"{"t":"hello","v":1,"client":"old"}"#).unwrap(), ClientMsg::Hello { v: 1, min_v: 1, offered: vec![], needed: vec![], client: "old".into(), mode: None });
    for m in [ServerMsg::Mode { requested: "frame".into(), served: Some("pixel".into()), code: Some("mode_not_built".into()) }, ServerMsg::Mode { requested: "pixel".into(), served: Some("pixel".into()), code: None }] {
        assert_eq!(decode_server(&encode_server(&m)).unwrap(), m);
    }
    assert!(!encode_server(&ServerMsg::Mode { requested: "pixel".into(), served: Some("pixel".into()), code: None }).contains("code"), "no code when it was served as asked");
    // an older client has no `mode` message: its reader falls on the open case and goes on
    assert_eq!(decode_server(r#"{"t":"some_future_message","x":1}"#).unwrap(), ServerMsg::Unknown);
}

#[test]
fn version_mismatch_is_refused_both_ways() {
    let ok = negotiate(1, 1, &[], &[], cap::SERVER).unwrap();
    assert!(ok.is_empty());
    // a client that only speaks a newer protocol
    let e = negotiate(PROTOCOL_VERSION + 3, PROTOCOL_VERSION + 1, &[], &[], cap::SERVER).unwrap_err();
    assert_eq!(e.code, ErrorCode::VersionMismatch);
    assert!(e.message.contains(&PROTOCOL_VERSION.to_string()), "the answer names what the instance speaks");
    // a client that only speaks an older protocol than the oldest kept
    let e = negotiate(0, 0, &[], &[], cap::SERVER).unwrap_err();
    assert_eq!(e.code, ErrorCode::VersionMismatch);
    // a nonsense range
    assert_eq!(negotiate(1, 5, &[], &[], cap::SERVER).unwrap_err().code, ErrorCode::VersionMismatch);
    // a newer client that can also speak ours is fine
    assert!(negotiate(PROTOCOL_VERSION + 2, MIN_PROTOCOL_VERSION, &[], &[], cap::SERVER).is_ok());
}

#[test]
fn needed_capabilities_must_exist_and_offered_ones_are_intersected() {
    let agreed = negotiate(1, 1, &s(&["picture", "teleport"]), &s(&["calls"]), cap::SERVER).unwrap();
    assert_eq!(agreed, s(&["picture", "calls"]));
    let e = negotiate(1, 1, &[], &s(&["audio", "calls"]), cap::SERVER).unwrap_err();
    assert_eq!(e.code, ErrorCode::CapabilityMissing);
    assert!(e.message.contains("audio") && !e.message.contains("calls"));
}

#[test]
fn a_debug_print_never_shows_a_password_token_or_signature() {
    let shown = format!(
        "{:?} {:?} {:?}",
        ClientMsg::SignIn { user: "ann".into(), password: "hunter2".into() },
        ClientMsg::Enrol { token: "SECRETTOKEN".into(), public: "00".into(), name: "x".into() },
        ClientMsg::Auth { authorization: "sig=DEADBEEF".into() }
    );
    assert!(!shown.contains("hunter2") && !shown.contains("SECRETTOKEN") && !shown.contains("DEADBEEF"), "{shown}");
}

#[test]
fn binary_messages_carry_a_stream_tag() {
    let m = binary(STREAM_PICTURE, &[9, 8, 7]);
    assert_eq!(split_binary(&m), Some((STREAM_PICTURE, &[9u8, 8, 7][..])));
    assert_eq!(split_binary(&[]), None);
}

#[test]
fn events_resume_after_a_sequence_number_and_a_hole_is_a_gap() {
    let mut r = EventRing::new(3);
    assert_eq!(r.latest(), 0);
    assert_eq!(r.since(0, "ann"), Resumed::Events(vec![]));
    for i in 0..5 {
        r.push(if i == 3 { "bob" } else { "" }, "t", &format!("b{i}"));
    }
    assert_eq!(r.latest(), 5);
    // kept: 3, 4, 5. From 2 is still contiguous; 3 is bob's own
    match r.since(2, "ann") {
        Resumed::Events(v) => assert_eq!(v.iter().map(|k| k.seq).collect::<Vec<_>>(), vec![3, 5], "bob's event (seq 4) is not shown to ann"),
        other => panic!("{other:?}"),
    }
    assert_eq!(r.since(1, "ann"), Resumed::Gap { oldest: 3 });
    assert_eq!(r.since(5, "ann"), Resumed::Events(vec![]));
    assert_eq!(r.since(99, "ann"), Resumed::Gap { oldest: 3 }, "a client ahead of the ring (the instance restarted) starts again");
}

#[test]
fn the_display_list_pair_is_additive_a_list_may_be_long_and_typed_text_is_never_printed() {
    // advertised by its own capability; the old lists are unchanged, so an older client that offers nothing new agrees on nothing new
    assert!(cap::SERVER_UI.contains(&cap::DISPLAY_LIST) && !cap::SERVER.contains(&cap::DISPLAY_LIST) && !cap::SERVER_MEDIA.contains(&cap::DISPLAY_LIST));
    let mut server: Vec<&str> = cap::SERVER.to_vec();
    assert!(negotiate(1, 1, &s(&["picture"]), &[], &server).unwrap() == s(&["picture"]), "without the list capability an old client's agreement is as before");
    server.extend_from_slice(cap::SERVER_UI);
    assert_eq!(negotiate(1, 1, &s(&["picture", "display.list"]), &[], &server).unwrap(), s(&["picture", "display.list"]));
    assert_eq!(negotiate(1, 1, &[], &s(&["display.list"]), cap::SERVER).unwrap_err().code, ErrorCode::CapabilityMissing, "an instance without it says so");
    // every message of the instance's side survives encode and decode, and none of them is a ServerMsg (that reader is unchanged)
    for m in [
        AppMsg::AppList { app: "sample".into(), text: "iyakki-display-list 1 800 600\n".into() },
        AppMsg::AppClosed { app: "sample".into(), reason: "left".into() },
        AppMsg::AppErr { code: "not_found".into(), message: "no such app".into() },
    ] {
        let text = encode_app(&m);
        assert_eq!(decode_app(&text).unwrap(), Some(m));
        assert_eq!(decode_server(&text).unwrap(), ServerMsg::Unknown, "the old reader does not know it (a type it has no name for is Unknown): {text}");
    }
    // a text that is not one of these is not this reader's
    assert_eq!(decode_app(&encode_server(&ServerMsg::PictureOk)).unwrap(), None);
    assert_eq!(decode_app("not json").unwrap(), None);
    assert_eq!(decode_app(r#"{"t":"app_nope"}"#).unwrap_err().code, ErrorCode::BadMessage);
    assert_eq!(decode_app(r#"{"t":"app_list","app":"x"}"#).unwrap_err().code, ErrorCode::BadMessage, "a field missing");
    assert_eq!(decode_app(r#"{"t":"app_list","app":1,"text":"x"}"#).unwrap_err().code, ErrorCode::BadMessage, "a field of the wrong kind");
    // a list is longer than an ordinary message but not longer than its own bound; any other long message is still refused
    let long = AppMsg::AppList { app: "sample".into(), text: "x".repeat(MAX_TEXT * 2) };
    assert_eq!(decode_app(&encode_app(&long)).unwrap(), Some(long));
    let too_long = AppMsg::AppList { app: "sample".into(), text: "x".repeat(MAX_APP_LIST + 512) };
    assert_eq!(decode_app(&encode_app(&too_long)).unwrap_err().code, ErrorCode::TooBig);
    let other = AppMsg::AppClosed { app: "x".repeat(MAX_TEXT), reason: String::new() };
    assert_eq!(decode_app(&encode_app(&other)).unwrap_err().code, ErrorCode::TooBig);
    // the client's own input lines are ordinary messages: bounded by MAX_TEXT
    let big = ClientMsg::AppInput { lines: "t".repeat(MAX_TEXT) };
    assert_eq!(decode_client(&encode_client(&big)).unwrap_err().code, ErrorCode::TooBig);
    let shown = format!("{:?}", ClientMsg::AppInput { lines: "text hunter2".into() });
    assert!(!shown.contains("hunter2"), "{shown}");
    // the old wire is untouched: an old message decodes exactly as before
    assert_eq!(decode_client(r#"{"t":"picture_open"}"#).unwrap(), ClientMsg::PictureOpen { deflate: false });
    assert_eq!(decode_server(r#"{"t":"picture_ok"}"#).unwrap(), ServerMsg::PictureOk);
}

#[test]
fn the_clipboard_sync_messages_are_additive_pass_through_for_the_engine_and_never_print_the_text() {
    // its own capability, offered with the media half's cards; every list that existed before is unchanged
    assert_eq!(cap::SERVER_CLIP, &[cap::CLIPBOARD_SYNC]);
    assert_eq!(cap::CLIPBOARD_SYNC, "clipboard.sync");
    assert!(!cap::SERVER.contains(&cap::CLIPBOARD_SYNC) && !cap::SERVER_MEDIA.contains(&cap::CLIPBOARD_SYNC) && !cap::SERVER_FILES.contains(&cap::CLIPBOARD_SYNC));
    let mut server: Vec<&str> = cap::SERVER.to_vec();
    assert_eq!(negotiate(1, 1, &s(&["picture", "clipboard.sync"]), &[], &server).unwrap(), s(&["picture"]), "an instance without it agrees on nothing new");
    server.extend_from_slice(cap::SERVER_CLIP);
    assert_eq!(negotiate(1, 1, &s(&["picture", "clipboard.sync"]), &[], &server).unwrap(), s(&["picture", "clipboard.sync"]));
    // the client's four messages: tags are the wire words, and they survive encode and decode
    for (m, tag) in [
        (ClientMsg::ClipList, "clip_list"),
        (ClientMsg::ClipOffer { text: "hello".into(), set: false }, "clip_offer"),
        (ClientMsg::ClipGet { id: 3 }, "clip_get"),
        (ClientMsg::ClipSet { id: 3 }, "clip_set"),
    ] {
        let text = encode_client(&m);
        assert!(text.starts_with(&format!(r#"{{"t":"{tag}""#)), "{text}");
        assert_eq!(decode_client(&text).unwrap(), m);
    }
    assert_eq!(decode_client(r#"{"t":"clip_offer","text":"x"}"#).unwrap(), ClientMsg::ClipOffer { text: "x".into(), set: false }, "set is optional and off by default");
    // a copied text may be a password: never printed
    let shown = format!("{:?} {:?}", ClientMsg::ClipOffer { text: "hunter2".into(), set: true }, ClientMsg::ClipGet { id: 1 });
    assert!(!shown.contains("hunter2"), "{shown}");
    // an offer may be longer than an ordinary message (JSON escaping), but not longer than the clipboard message bound
    let near = ClientMsg::ClipOffer { text: "\u{1}".repeat(media::MAX_CLIPBOARD), set: false };
    assert!(decode_client(&encode_client(&near)).is_ok());
    let over = ClientMsg::ClipOffer { text: "a".repeat(MAX_CLIPBOARD_MESSAGE), set: false };
    assert_eq!(decode_client(&encode_client(&over)).unwrap_err().code, ErrorCode::TooBig);
    // the instance's side: its own type, passed on by the engine like a file message, and not a ServerMsg
    for m in [
        ClipMsg::ClipItems { items: vec![ClipRow { id: 1, bytes: 5, preview: "hello".into(), from: "phone".into() }] },
        ClipMsg::ClipItem { id: 1, text: "hello".into() },
        ClipMsg::ClipOk { what: "offered".into(), id: 1 },
        ClipMsg::ClipErr { code: "too_big".into(), message: "x".into() },
    ] {
        let text = encode_clip(&m);
        assert!(text.starts_with(r#"{"t":"clip_"#), "{text}");
        assert_eq!(app_text(&text).unwrap(), true, "{text}");
        assert_eq!(decode_server(&text).unwrap(), ServerMsg::Unknown, "the old reader does not know it");
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert!(app_from_value(&v).is_ok(), "the engine takes it without a reader of its own: {text}");
    }
    // one item may be as long as the clipboard message bound; any other clip message is held to an ordinary message
    let long = encode_clip(&ClipMsg::ClipItem { id: 1, text: "\u{1}".repeat(media::MAX_CLIPBOARD) });
    assert_eq!(app_text(&long).unwrap(), true);
    let too_long = encode_clip(&ClipMsg::ClipItem { id: 1, text: "a".repeat(MAX_CLIPBOARD_MESSAGE) });
    assert_eq!(app_text(&too_long).unwrap_err().code, ErrorCode::TooBig);
    let list = encode_clip(&ClipMsg::ClipErr { code: "x".into(), message: "y".repeat(MAX_TEXT) });
    assert_eq!(app_text(&list).unwrap_err().code, ErrorCode::TooBig);
}

// F-MOB-48: the Mobile view's port calls are one capability word and one message pair, additive for every older client and instance.
#[test]
fn the_port_call_messages_are_additive_pass_through_for_the_engine_and_never_print_the_line() {
    assert_eq!(cap::SERVER_PORTS, &[cap::PORT_CALLS]);
    assert_eq!(cap::PORT_CALLS, "port.calls");
    for list in [cap::SERVER, cap::SERVER_MEDIA, cap::SERVER_UI, cap::SERVER_FILES, cap::SERVER_CLIP] {
        assert!(!list.contains(&cap::PORT_CALLS), "every list that existed before is unchanged");
    }
    let mut server: Vec<&str> = cap::SERVER.to_vec();
    assert_eq!(negotiate(1, 1, &s(&["picture", "port.calls"]), &[], &server).unwrap(), s(&["picture"]), "an instance without it agrees on nothing new");
    server.extend_from_slice(cap::SERVER_PORTS);
    assert_eq!(negotiate(1, 1, &s(&["picture", "port.calls"]), &[], &server).unwrap(), s(&["picture", "port.calls"]));
    assert_eq!(negotiate(1, 1, &s(&["picture"]), &[], &server).unwrap(), s(&["picture"]), "a client that does not offer it never hears of it");
    // the client's message: its tag is the wire word, it survives encode and decode with tabs inside, and the line is never printed
    let m = ClientMsg::PortCall { line: "call 7 agents.tell\ttask-2\thunter2".into() };
    let text = encode_client(&m);
    assert!(text.starts_with(r#"{"t":"port_call""#), "{text}");
    assert_eq!(decode_client(&text).unwrap(), m);
    assert!(!format!("{m:?}").contains("hunter2"), "{m:?}");
    assert_eq!(decode_client(r#"{"t":"port_call"}"#).unwrap_err().code, ErrorCode::BadMessage, "the line is needed");
    assert_eq!(MAX_PORT_CALL, 16 * 1024);
    assert!(MAX_PORT_CALL < MAX_TEXT, "a call line fits an ordinary message");
    // the instance's side: its own type, passed on by the engine like a clip message, and not a ServerMsg
    for m in [PortMsg::PortAnswer { text: "ok 7 agents.tell\nSent to task-2.".into() }, PortMsg::PortErr { code: "off".into(), message: "x".into() }] {
        let text = encode_port(&m);
        assert!(text.starts_with(r#"{"t":"port_"#), "{text}");
        assert_eq!(app_text(&text).unwrap(), true, "{text}");
        assert_eq!(decode_server(&text).unwrap(), ServerMsg::Unknown, "the old reader does not know it");
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert!(app_from_value(&v).is_ok(), "the engine takes it without a reader of its own: {text}");
    }
    // F-MOB-121: the pushed event is a third message of the same family: passes the engine, unknown to an old reader, an ordinary message in size
    let ev = encode_port(&PortMsg::PortEvent { text: "ok 0 mobile.waiting\nab12\t1000\t2".into() });
    assert!(ev.starts_with(r#"{"t":"port_event""#), "{ev}");
    assert_eq!(app_text(&ev).unwrap(), true);
    assert_eq!(decode_server(&ev).unwrap(), ServerMsg::Unknown);
    assert_eq!(app_text(&encode_port(&PortMsg::PortEvent { text: "a".repeat(MAX_TEXT) })).unwrap_err().code, ErrorCode::TooBig, "an event is an ordinary message in size");
    // an answer may be as long as a display list; a refusal is an ordinary message
    let long = encode_port(&PortMsg::PortAnswer { text: "a".repeat(MAX_PORT_ANSWER) });
    assert_eq!(app_text(&long).unwrap(), true);
    let too_long = encode_port(&PortMsg::PortAnswer { text: "a".repeat(MAX_PORT_ANSWER + 300) });
    assert_eq!(app_text(&too_long).unwrap_err().code, ErrorCode::TooBig);
    let err = encode_port(&PortMsg::PortErr { code: "x".into(), message: "y".repeat(MAX_TEXT) });
    assert_eq!(app_text(&err).unwrap_err().code, ErrorCode::TooBig);
    // the old wire is untouched
    assert_eq!(decode_client(r#"{"t":"clip_list"}"#).unwrap(), ClientMsg::ClipList);
}

// D-CONN-1: staying signed in is two small client messages, one that shows a ticket, and an instance reply of its own type; nothing is printed.
#[test]
fn the_keep_signed_in_messages_are_additive_and_never_print_the_ticket() {
    for (m, tag) in [(ClientMsg::Keep, "keep"), (ClientMsg::KeepOff, "keep_off")] {
        let text = encode_client(&m);
        assert_eq!(text, format!(r#"{{"t":"{tag}"}}"#));
        assert_eq!(decode_client(&text).unwrap(), m);
    }
    let m = ClientMsg::TicketSignIn { ticket: "sekrit-ticket".into() };
    let text = encode_client(&m);
    assert!(text.starts_with(r#"{"t":"ticket_sign_in""#), "{text}");
    assert_eq!(decode_client(&text).unwrap(), m);
    assert!(!format!("{m:?}").contains("sekrit"), "{m:?}");
    assert_eq!(decode_client(r#"{"t":"ticket_sign_in"}"#).unwrap_err().code, ErrorCode::BadMessage, "the ticket is needed");
    let kept = TicketMsg::TicketKept { ticket: Some("sekrit-next".into()), until: 1_800_000_000, resumed: true };
    let text = encode_ticket(&kept);
    assert!(text.starts_with(r#"{"t":"ticket_kept""#) && text.contains("sekrit-next"), "{text}");
    assert!(!format!("{kept:?}").contains("sekrit"), "{kept:?}");
    assert_eq!(encode_ticket(&TicketMsg::TicketOff), r#"{"t":"ticket_off"}"#);
    assert!(encode_ticket(&TicketMsg::TicketKept { ticket: None, until: 5, resumed: false }).find("\"ticket\"").is_none(), "no ticket field when there is none");
    let no = TicketMsg::TicketRefused { code: "ticket_expired".into(), message: "x".into() };
    assert!(format!("{no:?}").contains("ticket_expired"));
    // an older reader of the instance's messages ignores them; they are not a ServerMsg
    assert_eq!(decode_server(&text).unwrap(), ServerMsg::Unknown);
}

// KI-5480: scrolled pictures as copies are one capability word, additive for every older client and instance.
#[test]
fn picture_copy_is_agreed_only_when_both_sides_have_it_and_changes_no_older_list() {
    assert_eq!(cap::SERVER_PICTURE, &[cap::PICTURE_COPY]);
    assert_eq!(cap::PICTURE_COPY, "picture.copy");
    for list in [cap::SERVER, cap::SERVER_MEDIA, cap::SERVER_UI, cap::SERVER_FILES, cap::SERVER_CLIP, cap::SERVER_PORTS] {
        assert!(!list.contains(&cap::PICTURE_COPY), "every list that existed before is unchanged");
    }
    let mut server: Vec<&str> = cap::SERVER.to_vec();
    assert_eq!(negotiate(1, 1, &s(&["picture", "picture.copy"]), &[], &server).unwrap(), s(&["picture"]), "an older instance agrees on nothing new");
    server.extend_from_slice(cap::SERVER_PICTURE);
    assert_eq!(negotiate(1, 1, &s(&["picture", "picture.copy"]), &[], &server).unwrap(), s(&["picture", "picture.copy"]));
    assert_eq!(negotiate(1, 1, &s(&["picture"]), &[], &server).unwrap(), s(&["picture"]), "an older client never hears of it");
}

#[test]
fn unlock_vault_decodes_and_its_debug_and_answers_never_show_the_password() {
    let m = decode_client(r#"{"t":"unlock_vault","password":"sekrit-pw"}"#).unwrap();
    assert_eq!(m, ClientMsg::UnlockVault { password: "sekrit-pw".into() });
    assert!(!format!("{m:?}").contains("sekrit-pw"));
    assert_eq!(decode_client(r#"{"t":"unlock_vault"}"#).unwrap_err().code, ErrorCode::BadMessage, "the password is needed");
    assert_eq!(encode_ticket(&TicketMsg::VaultUnlocked), r#"{"t":"vault_unlocked"}"#);
    assert_eq!(encode_ticket(&TicketMsg::VaultRefused { code: "wrong_password".into(), message: "Wrong password".into() }), r#"{"t":"vault_refused","code":"wrong_password","message":"Wrong password"}"#);
}
