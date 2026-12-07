//! The two-way clipboard: limits, kinds, the switches, and the guards against a loop. Two ends are wired to each other in memory; the
//! "platform" is a few lines here that report a change whenever an item is applied, as a real clipboard listener does.
use iyakki_mobile_proto::clip::*;

const PHONE: u64 = 0x1111;
const BOX: u64 = 0x2222;
const ON: ClipPolicy = ClipPolicy { send: true, receive: true, pictures: true };

fn sent(o: Outgoing) -> Vec<u8> {
    match o {
        Outgoing::Send(b) => b,
        Outgoing::Skip(s) => panic!("expected a send, got {s:?}"),
    }
}

fn applied(i: Incoming) -> ClipItem {
    match i {
        Incoming::Apply(i) => i,
        Incoming::Skip(s) => panic!("expected an item, got {s:?}"),
    }
}

fn png(extra: usize) -> Vec<u8> {
    let mut p = b"\x89PNG\r\n\x1a\n".to_vec();
    p.resize(8 + extra, 7);
    p
}

#[test]
fn a_message_round_trips_and_its_layout_is_fixed() {
    let item = ClipItem { kind: ClipKind::Text, origin: 0x0102_0304_0506_0708, seq: 9, sensitive: true, data: "héllo".as_bytes().to_vec() };
    let bytes = encode(&item).unwrap();
    assert_eq!(&bytes[..6], b"IYC\x01\x01\x01");
    assert_eq!(&bytes[6..14], &[1, 2, 3, 4, 5, 6, 7, 8]);
    assert_eq!(&bytes[14..22], &9u64.to_be_bytes());
    assert_eq!(&bytes[22..26], &6u32.to_be_bytes());
    assert_eq!(&bytes[26..], "héllo".as_bytes());
    assert_eq!(decode(&bytes).unwrap(), item);
    for (kind, data) in [(ClipKind::Url, b"https://iyakki.test/a?b=c".to_vec()), (ClipKind::Png, png(40))] {
        let item = ClipItem { kind, origin: 1, seq: 1, sensitive: false, data };
        assert_eq!(decode(&encode(&item).unwrap()).unwrap(), item);
    }
}

#[test]
fn the_content_rules_refuse_what_is_empty_too_big_or_of_the_wrong_kind() {
    assert_eq!(check(ClipKind::Text, b""), Err(ClipError::Empty));
    assert_eq!(check(ClipKind::Text, &[0xff, 0xfe]), Err(ClipError::NotText));
    assert_eq!(check(ClipKind::Text, b"a\0b"), Err(ClipError::NotText));
    assert_eq!(check(ClipKind::Text, &vec![b'a'; MAX_TEXT]), Ok(()));
    assert_eq!(check(ClipKind::Text, &vec![b'a'; MAX_TEXT + 1]), Err(ClipError::TooBig { kind: ClipKind::Text, len: MAX_TEXT + 1, max: MAX_TEXT }));
    for bad in ["ftp://x.test/", "javascript:alert(1)", "https://", "https://a b.test/", "https://a.test/\n", "file:///etc/passwd"] {
        assert_eq!(check(ClipKind::Url, bad.as_bytes()), Err(ClipError::NotUrl), "{bad}");
    }
    assert_eq!(check(ClipKind::Url, format!("https://a.test/{}", "x".repeat(MAX_URL)).as_bytes()), Err(ClipError::TooBig { kind: ClipKind::Url, len: MAX_URL + 15, max: MAX_URL }));
    assert_eq!(check(ClipKind::Png, b"GIF89a......"), Err(ClipError::NotPng));
    assert_eq!(check(ClipKind::Png, &png(MAX_PNG - 8)), Ok(()));
    assert!(matches!(check(ClipKind::Png, &png(MAX_PNG)), Err(ClipError::TooBig { .. })));
    // every refusal has a sentence for the screen
    for e in [ClipError::Empty, ClipError::NotText, ClipError::NotUrl, ClipError::NotPng, ClipError::Short, ClipError::TooBig { kind: ClipKind::Png, len: 9, max: 8 }] {
        assert!(e.sentence().ends_with('.') && e.sentence().len() > 20, "{e:?}");
    }
}

#[test]
fn a_damaged_message_is_refused_and_never_panics() {
    let good = encode(&ClipItem { kind: ClipKind::Text, origin: 1, seq: 1, sensitive: false, data: b"hello".to_vec() }).unwrap();
    assert_eq!(decode(&good[..10]), Err(ClipError::Short));
    assert_eq!(decode(b""), Err(ClipError::Short));
    let mut m = good.clone();
    m[0] = b'X';
    assert_eq!(decode(&m), Err(ClipError::BadMagic));
    let mut m = good.clone();
    m[3] = 2;
    assert_eq!(decode(&m), Err(ClipError::BadVersion(2)));
    let mut m = good.clone();
    m[4] = 9;
    assert_eq!(decode(&m), Err(ClipError::UnknownKind(9)));
    let mut m = good.clone();
    m[5] = 0x82;
    assert_eq!(decode(&m), Err(ClipError::UnknownFlags(0x82)));
    let mut m = good.clone();
    m.push(0);
    assert_eq!(decode(&m), Err(ClipError::Length));
    assert_eq!(decode(&good[..good.len() - 1]), Err(ClipError::Length));
    // a head that claims four gigabytes is refused on the claim, before anything is copied
    let mut m = good.clone();
    m[22..26].copy_from_slice(&u32::MAX.to_be_bytes());
    assert!(matches!(decode(&m), Err(ClipError::TooBig { len, .. }) if len == u32::MAX as usize));
    // every single-byte change and every cut gives an item or an error, never a panic
    for i in 0..good.len() {
        for v in [0u8, 1, 0x7f, 0xff] {
            let mut m = good.clone();
            m[i] = v;
            let _ = decode(&m);
        }
        let _ = decode(&good[..i]);
    }
}

#[test]
fn a_copy_on_one_end_arrives_on_the_other_and_does_not_come_back() {
    let mut phone = ClipSync::new(PHONE, ON);
    let mut instance = ClipSync::new(BOX, ON);
    // the person copies on the phone
    let wire = sent(phone.local_changed(ClipKind::Text, b"meeting at four", false, 1_000));
    let item = applied(instance.remote_arrived(&wire));
    assert_eq!((item.kind, item.data.as_slice(), item.origin), (ClipKind::Text, b"meeting at four".as_slice(), PHONE));
    // the instance's clipboard listener now reports the change it just made: that is the echo, and it is not sent
    assert_eq!(instance.local_changed(item.kind, &item.data, false, 1_010), Outgoing::Skip(Skip::Echo));
    // a clipboard manager that reports the same change again, later, is still not sent
    assert_eq!(instance.local_changed(item.kind, &item.data, false, 9_000), Outgoing::Skip(Skip::Echo));
    // and the phone's own listener reporting its copy a second time does not send twice
    assert_eq!(phone.local_changed(ClipKind::Text, b"meeting at four", false, 2_000), Outgoing::Skip(Skip::Same));
    // the other direction works the same way
    let wire = sent(instance.local_changed(ClipKind::Url, b"https://iyakki.test/doc", false, 10_000));
    let item = applied(phone.remote_arrived(&wire));
    assert_eq!(phone.local_changed(item.kind, &item.data, false, 10_005), Outgoing::Skip(Skip::Echo));
}

#[test]
fn two_ends_wired_together_settle_after_one_message_whatever_is_copied() {
    // a tiny world: each applied item is reported back by the "platform" at once; count what crosses the wire
    let mut ends = [ClipSync::new(PHONE, ON), ClipSync::new(BOX, ON)];
    let mut crossed = 0;
    let mut now = 0u64;
    for (round, text) in ["a", "b", "a", "a", "c", "b"].iter().enumerate() {
        let from = round % 2;
        now += 1_000;
        let mut pending: Vec<(usize, Vec<u8>)> = Vec::new();
        if let Outgoing::Send(w) = ends[from].local_changed(ClipKind::Text, text.as_bytes(), false, now) {
            pending.push((1 - from, w));
        }
        let mut steps = 0;
        while let Some((to, wire)) = pending.pop() {
            crossed += 1;
            steps += 1;
            assert!(steps < 4, "the clipboard is bouncing between the two ends");
            if let Incoming::Apply(item) = ends[to].remote_arrived(&wire) {
                if let Outgoing::Send(w) = ends[to].local_changed(item.kind, &item.data, false, now + steps) {
                    pending.push((1 - to, w));
                }
            }
        }
    }
    // six copies; the fourth ("a" again on the end that already holds "a" from the third) is a repeat and is not sent
    assert_eq!(crossed, 5);
}

#[test]
fn a_reflection_a_replay_and_a_repeat_are_dropped() {
    let mut phone = ClipSync::new(PHONE, ON);
    let mut instance = ClipSync::new(BOX, ON);
    let first = sent(phone.local_changed(ClipKind::Text, b"one", false, 0));
    let second = sent(phone.local_changed(ClipKind::Text, b"two", false, 1_000));
    // the phone's own message comes back to it (a relay that reflects): dropped
    assert_eq!(phone.remote_arrived(&first), Incoming::Skip(Skip::OwnItem));
    applied(instance.remote_arrived(&first));
    applied(instance.remote_arrived(&second));
    // an old message again, and the newest again: both are replays
    assert_eq!(instance.remote_arrived(&first), Incoming::Skip(Skip::Replay));
    assert_eq!(instance.remote_arrived(&second), Incoming::Skip(Skip::Replay));
    // a new number with the content the clipboard already holds changes nothing
    let again = sent(phone.send_confirmed(ClipKind::Text, b"two", false, 2_000));
    assert_eq!(instance.remote_arrived(&again), Incoming::Skip(Skip::Same));
    assert_eq!(instance.local_changed(ClipKind::Text, b"two", false, 2_010), Outgoing::Skip(Skip::Echo));
}

#[test]
fn both_directions_are_off_until_switched_on_and_pictures_have_their_own_switch() {
    let mut phone = ClipSync::new(PHONE, ClipPolicy::default());
    let mut instance = ClipSync::new(BOX, ON);
    assert_eq!(phone.policy(), ClipPolicy { send: false, receive: false, pictures: false });
    assert_eq!(phone.local_changed(ClipKind::Text, b"x", false, 0), Outgoing::Skip(Skip::SendOff));
    assert_eq!(phone.send_confirmed(ClipKind::Text, b"x", false, 0), Outgoing::Skip(Skip::SendOff));
    let wire = sent(instance.local_changed(ClipKind::Text, b"from the box", false, 0));
    assert_eq!(phone.remote_arrived(&wire), Incoming::Skip(Skip::ReceiveOff));
    // receive only: the item arrives, nothing goes out
    phone.set_policy(ClipPolicy { send: false, receive: true, pictures: false });
    let wire = sent(instance.local_changed(ClipKind::Text, b"second", false, 1_000));
    applied(phone.remote_arrived(&wire));
    assert_eq!(phone.local_changed(ClipKind::Text, b"typed on the phone", false, 2_000), Outgoing::Skip(Skip::SendOff));
    // pictures off: refused in both directions on this end
    phone.set_policy(ClipPolicy { send: true, receive: true, pictures: false });
    assert_eq!(phone.local_changed(ClipKind::Png, &png(10), false, 3_000), Outgoing::Skip(Skip::PicturesOff));
    let wire = sent(instance.local_changed(ClipKind::Png, &png(10), false, 4_000));
    assert_eq!(phone.remote_arrived(&wire), Incoming::Skip(Skip::PicturesOff));
    phone.set_policy(ON);
    let wire = sent(instance.send_confirmed(ClipKind::Png, &png(11), false, 5_000));
    assert_eq!(applied(phone.remote_arrived(&wire)).kind, ClipKind::Png);
}

#[test]
fn a_sensitive_item_goes_only_on_the_persons_button_and_is_never_printed() {
    let mut phone = ClipSync::new(PHONE, ON);
    let mut instance = ClipSync::new(BOX, ON);
    assert_eq!(phone.local_changed(ClipKind::Text, b"hunter2-secret", true, 0), Outgoing::Skip(Skip::Sensitive));
    let wire = sent(phone.send_confirmed(ClipKind::Text, b"hunter2-secret", true, 10));
    let item = applied(instance.remote_arrived(&wire));
    assert!(item.sensitive, "the mark travels, so the other end does not pass it on by itself either");
    let shown = format!("{item:?} {:?}", Incoming::Apply(item.clone()));
    assert!(!shown.contains("hunter2") && shown.contains("14 bytes") && shown.contains("sensitive"), "{shown}");
}

#[test]
fn automatic_sends_keep_a_gap_and_the_button_does_not_wait() {
    let mut phone = ClipSync::new(PHONE, ON);
    sent(phone.local_changed(ClipKind::Text, b"1", false, 1_000));
    assert_eq!(phone.local_changed(ClipKind::Text, b"2", false, 1_000 + MIN_GAP_MS - 1), Outgoing::Skip(Skip::TooFast));
    sent(phone.send_confirmed(ClipKind::Text, b"3", false, 1_001));
    assert_eq!(phone.local_changed(ClipKind::Text, b"4", false, 1_002), Outgoing::Skip(Skip::TooFast));
    sent(phone.local_changed(ClipKind::Text, b"4", false, 1_001 + MIN_GAP_MS));
    // a clock that steps back does not send early and does not panic
    assert_eq!(phone.local_changed(ClipKind::Text, b"5", false, 5), Outgoing::Skip(Skip::TooFast));
}

#[test]
fn content_that_breaks_a_rule_is_refused_before_it_is_sent_or_applied() {
    let mut phone = ClipSync::new(PHONE, ON);
    assert_eq!(phone.local_changed(ClipKind::Text, b"", false, 0), Outgoing::Skip(Skip::Refused(ClipError::Empty)));
    assert!(matches!(phone.local_changed(ClipKind::Text, &vec![b'a'; MAX_TEXT + 1], false, 0), Outgoing::Skip(Skip::Refused(ClipError::TooBig { .. }))));
    assert_eq!(phone.send_confirmed(ClipKind::Url, b"javascript:alert(1)", false, 0), Outgoing::Skip(Skip::Refused(ClipError::NotUrl)));
    assert_eq!(phone.remote_arrived(b"junk"), Incoming::Skip(Skip::Refused(ClipError::Short)));
    // a refused item used no number: the next good one is number 1
    let wire = sent(phone.local_changed(ClipKind::Text, b"ok", false, 0));
    assert_eq!(decode(&wire).unwrap().seq, 1);
}
