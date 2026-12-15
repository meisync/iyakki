//! The radio's sound frames: the byte layout, every refusal, plain samples cut into frames, and the reorder buffer with frames that
//! come late, twice, out of order, not at all, or from another stream.
use iyakki_mobile_proto::radio::*;

fn audio(stream: u32, seq: u32) -> Msg {
    Msg::Audio { stream, seq, ts_ms: seq.wrapping_mul(20), payload: vec![seq as u8, 1, 2, 3] }
}

fn seqs(j: &mut Jitter) -> Vec<String> {
    let mut out = Vec::new();
    while let Some(o) = j.pop() {
        out.push(match o {
            Out::Frame { seq, .. } => format!("{seq}"),
            Out::Gap { seq } => format!("gap{seq}"),
        });
    }
    out
}

#[test]
fn every_message_round_trips_and_the_layout_is_fixed() {
    let all = [
        Msg::Start { stream: 7, codec: Codec::Mp3, rate: 44_100, channels: 2, title: "Radio Tamil FM".into() },
        Msg::Start { stream: 8, codec: Codec::PcmS16le, rate: 48_000, channels: 1, title: String::new() },
        Msg::Start { stream: 9, codec: Codec::AacAdts, rate: 22_050, channels: 2, title: "ä".repeat(MAX_TITLE / 2) },
        Msg::Start { stream: 9, codec: Codec::Ogg, rate: 8_000, channels: 1, title: "x".into() },
        Msg::Audio { stream: 7, seq: u32::MAX, ts_ms: 123_456, payload: vec![9; MAX_PAYLOAD] },
        Msg::Audio { stream: 7, seq: 0, ts_ms: 0, payload: vec![1] },
        Msg::Meta { stream: 7, title: "Now: a song".into() },
        Msg::Stop { stream: 7, reason: StopReason::Ended },
        Msg::Stop { stream: 7, reason: StopReason::Stopped },
        Msg::Stop { stream: 7, reason: StopReason::Revoked },
        Msg::Stop { stream: 7, reason: StopReason::Replaced },
        Msg::Stop { stream: 7, reason: StopReason::Error },
    ];
    for m in &all {
        assert_eq!(&decode(&encode(m).unwrap()).unwrap(), m);
    }
    assert_eq!(encode(&Msg::Audio { stream: 0x0102_0304, seq: 5, ts_ms: 6, payload: vec![0xaa, 0xbb] }).unwrap(), [b'I', b'R', 1, 2, 1, 2, 3, 4, 0, 0, 0, 5, 0, 0, 0, 6, 0, 2, 0xaa, 0xbb]);
    assert_eq!(encode(&Msg::Start { stream: 1, codec: Codec::Mp3, rate: 44_100, channels: 2, title: "ab".into() }).unwrap(), [b'I', b'R', 1, 1, 0, 0, 0, 1, 2, 0, 0, 0xac, 0x44, 2, 0, 2, b'a', b'b']);
    assert_eq!(encode(&Msg::Stop { stream: 1, reason: StopReason::Revoked }).unwrap(), [b'I', b'R', 1, 4, 0, 0, 0, 1, 2]);
}

#[test]
fn the_sender_cannot_make_a_message_that_breaks_a_limit() {
    assert_eq!(encode(&Msg::Audio { stream: 1, seq: 1, ts_ms: 0, payload: vec![] }), Err(FrameError::Empty));
    assert_eq!(encode(&Msg::Audio { stream: 1, seq: 1, ts_ms: 0, payload: vec![0; MAX_PAYLOAD + 1] }), Err(FrameError::TooBig(MAX_PAYLOAD + 1)));
    assert_eq!(encode(&Msg::Start { stream: 1, codec: Codec::Mp3, rate: 44_101, channels: 2, title: String::new() }), Err(FrameError::BadRate(44_101)));
    assert_eq!(encode(&Msg::Start { stream: 1, codec: Codec::Mp3, rate: 44_100, channels: 6, title: String::new() }), Err(FrameError::BadChannels(6)));
    assert_eq!(encode(&Msg::Meta { stream: 1, title: "x".repeat(MAX_TITLE + 1) }), Err(FrameError::TooBig(MAX_TITLE + 1)));
    assert_eq!(encode(&Msg::Meta { stream: 1, title: "two\nlines".into() }), Err(FrameError::BadText));
}

#[test]
fn the_receiver_refuses_every_damaged_message_and_never_panics() {
    let a = encode(&audio(1, 1)).unwrap();
    assert_eq!(decode(&a[..5]), Err(FrameError::Short));
    assert_eq!(decode(&a[..12]), Err(FrameError::Short));
    assert_eq!(decode(&a[..a.len() - 1]), Err(FrameError::Length));
    let mut m = a.clone();
    m.push(0);
    assert_eq!(decode(&m), Err(FrameError::Length));
    let mut m = a.clone();
    m[0] = b'X';
    assert_eq!(decode(&m), Err(FrameError::BadMagic));
    let mut m = a.clone();
    m[2] = 9;
    assert_eq!(decode(&m), Err(FrameError::BadVersion(9)));
    let mut m = a.clone();
    m[3] = 77;
    assert_eq!(decode(&m), Err(FrameError::UnknownType(77)));
    // a claimed payload over the limit is refused on the claim
    let mut m = a.clone();
    m[16..18].copy_from_slice(&(MAX_PAYLOAD as u16 + 1).to_be_bytes());
    assert_eq!(decode(&m), Err(FrameError::TooBig(MAX_PAYLOAD + 1)));
    // an audio message with a zero length
    let mut m = a[..18].to_vec();
    m[16..18].copy_from_slice(&[0, 0]);
    assert_eq!(decode(&m), Err(FrameError::Empty));
    let s = encode(&Msg::Start { stream: 1, codec: Codec::Mp3, rate: 44_100, channels: 2, title: "ab".into() }).unwrap();
    let mut m = s.clone();
    m[8] = 0;
    assert_eq!(decode(&m), Err(FrameError::UnknownCodec(0)));
    let mut m = s.clone();
    m[9..13].copy_from_slice(&1_000_000u32.to_be_bytes());
    assert_eq!(decode(&m), Err(FrameError::BadRate(1_000_000)));
    let mut m = s.clone();
    m[13] = 0;
    assert_eq!(decode(&m), Err(FrameError::BadChannels(0)));
    let mut m = s.clone();
    m[16] = 0xff;
    assert_eq!(decode(&m), Err(FrameError::BadText));
    let mut m = s.clone();
    m[16] = 0x07;
    assert_eq!(decode(&m), Err(FrameError::BadText));
    let stop = encode(&Msg::Stop { stream: 1, reason: StopReason::Ended }).unwrap();
    let mut m = stop.clone();
    m[8] = 200;
    assert_eq!(decode(&m), Err(FrameError::UnknownReason(200)));
    assert_eq!(decode(&stop[..8]), Err(FrameError::Short));
    // every cut and every single-byte change of every kind of message gives a message or an error
    for good in [a, s, stop, encode(&Msg::Meta { stream: 3, title: "t".into() }).unwrap()] {
        for i in 0..good.len() {
            let _ = decode(&good[..i]);
            for v in [0u8, 1, 0x7f, 0x80, 0xff] {
                let mut m = good.clone();
                m[i] = v;
                let _ = decode(&m);
            }
        }
    }
}

#[test]
fn plain_samples_are_cut_into_frames_that_decode_to_the_same_samples() {
    // 50 ms of 48 kHz stereo and one spare sample, in 20 ms frames: 960, 960 and 480 sample frames
    let samples: Vec<i16> = (0..(2400 * 2 + 1)).map(|i| (i as i16).wrapping_mul(7)).collect();
    let frames = cut_pcm(4, u32::MAX, 1_000, 48_000, 2, &samples, 20);
    assert_eq!(frames.len(), 3);
    let mut back = Vec::new();
    for (i, f) in frames.iter().enumerate() {
        let Msg::Audio { stream, seq, ts_ms, payload } = decode(&encode(f).unwrap()).unwrap() else { panic!("not audio") };
        assert_eq!((stream, seq, ts_ms), (4, u32::MAX.wrapping_add(i as u32), 1_000 + 20 * i as u32), "the number wraps, the time counts on");
        assert_eq!(payload.len() % 4, 0, "whole stereo sample frames");
        back.extend(payload.chunks(2).map(|b| i16::from_le_bytes([b[0], b[1]])));
    }
    assert_eq!(back, samples[..4800]);
    // a long frame time never makes a message over the limit
    let big = cut_pcm(1, 0, 0, 48_000, 2, &vec![0i16; 48_000 * 2], 1_000);
    assert!(big.len() > 1 && big.iter().all(|m| encode(m).is_ok()));
    assert!(cut_pcm(1, 0, 0, 48_000, 2, &[], 20).is_empty());
}

#[test]
fn frames_out_of_order_come_out_in_order_once_enough_are_collected() {
    let mut j = Jitter::new(1, 3);
    assert_eq!(j.pop(), None, "nothing came yet");
    assert_eq!(j.push(&audio(1, 11)), Pushed::Kept);
    assert_eq!(j.push(&audio(1, 10)), Pushed::Kept, "before playing starts an earlier frame moves the start back");
    assert_eq!(j.pop(), None, "still collecting: two of three");
    assert_eq!(j.push(&audio(1, 13)), Pushed::Kept);
    assert_eq!(j.pop(), Some(Out::Frame { seq: 10, ts_ms: 200, payload: vec![10, 1, 2, 3] }));
    assert_eq!(j.push(&audio(1, 12)), Pushed::Kept);
    assert_eq!(seqs(&mut j), ["11", "12", "13"]);
    assert_eq!(j.buffered(), 0);
    assert_eq!(j.pop(), None, "empty: the player waits, it is not told there is a hole");
}

#[test]
fn doubles_late_frames_other_streams_and_other_messages_are_dropped() {
    let mut j = Jitter::new(1, 1);
    assert_eq!(j.push(&audio(1, 5)), Pushed::Kept);
    assert_eq!(j.push(&audio(1, 5)), Pushed::Duplicate);
    assert_eq!(j.push(&audio(2, 6)), Pushed::OtherStream);
    assert_eq!(j.push(&Msg::Meta { stream: 1, title: "t".into() }), Pushed::NotAudio);
    assert_eq!(seqs(&mut j), ["5"]);
    assert_eq!(j.push(&audio(1, 5)), Pushed::Late);
    assert_eq!(j.push(&audio(1, 4)), Pushed::Late);
    assert_eq!(j.buffered(), 0);
}

#[test]
fn a_frame_that_never_comes_is_named_as_a_hole_only_when_enough_wait_behind_it() {
    let mut j = Jitter::new(1, 2);
    for s in [1, 2] {
        j.push(&audio(1, s));
    }
    assert_eq!(seqs(&mut j), ["1", "2"]);
    // 3 is lost; 4 alone is not enough to give 3 up, 4 and 5 are
    j.push(&audio(1, 4));
    assert_eq!(j.pop(), None);
    j.push(&audio(1, 5));
    assert_eq!(seqs(&mut j), ["gap3", "4", "5"]);
    // the lost frame turning up afterwards is late
    assert_eq!(j.push(&audio(1, 3)), Pushed::Late);
}

#[test]
fn the_numbers_wrap_around_without_a_hiccup() {
    let mut j = Jitter::new(1, 2);
    for s in [u32::MAX - 1, u32::MAX, 0, 1] {
        assert_eq!(j.push(&audio(1, s)), Pushed::Kept);
    }
    assert_eq!(seqs(&mut j), [format!("{}", u32::MAX - 1), format!("{}", u32::MAX), "0".to_string(), "1".to_string()]);
    assert_eq!(j.push(&audio(1, u32::MAX)), Pushed::Late);
}

#[test]
fn the_buffer_is_bounded_and_starts_again_from_a_frame_far_ahead() {
    let mut j = Jitter::new(1, 4);
    // a sender that floods without the player pulling: never more than the limit
    let mut resyncs = 0;
    for s in 0..10_000u32 {
        if j.push(&audio(1, s)) == Pushed::Resynced {
            resyncs += 1;
        }
        assert!(j.buffered() <= MAX_BUFFERED);
    }
    assert!(resyncs > 100);
    // a jump far ahead while playing: the buffer starts again there and collects before it plays
    let mut j = Jitter::new(1, 2);
    j.push(&audio(1, 1));
    j.push(&audio(1, 2));
    assert_eq!(seqs(&mut j), ["1", "2"]);
    assert_eq!(j.push(&audio(1, 5_000)), Pushed::Resynced);
    assert_eq!(j.pop(), None);
    j.push(&audio(1, 5_001));
    assert_eq!(seqs(&mut j), ["5000", "5001"]);
    // before playing, a frame far behind the start does not grow the buffer past its limit
    let mut j = Jitter::new(1, 32);
    j.push(&audio(1, 1_000));
    assert_eq!(j.push(&audio(1, 1_000 - MAX_BUFFERED as u32)), Pushed::Late);
    // a new stream after reset
    j.reset(2);
    assert_eq!(j.push(&audio(1, 1_001)), Pushed::OtherStream);
    assert_eq!(j.push(&audio(2, 0)), Pushed::Kept);
}

#[test]
fn a_station_the_phone_plays_itself_has_a_name_and_a_secure_address() {
    assert_eq!(station_check("  Jazz   FM ", " https://stream.example.org:8002/live.mp3?x=1 "), Ok(("Jazz FM".to_string(), "https://stream.example.org:8002/live.mp3?x=1".to_string())));
    assert_eq!(station_check("A", "https://radio.example.org/;stream.mp3").map(|p| p.1), Ok("https://radio.example.org/;stream.mp3".to_string()));
    assert_eq!(station_check("", "https://a.example.org/x"), Err(StationError::NoName));
    assert_eq!(station_check(&"n".repeat(MAX_STATION_NAME + 1), "https://a.example.org/x"), Err(StationError::NameTooLong));
    for plain in ["http://a.example.org/x", "HTTP://a.example.org/x"] {
        assert_eq!(station_check("A", plain), Err(StationError::NotHttps), "{plain}");
    }
    let long = format!("https://a.example.org/{}", "x".repeat(MAX_STATION_URL));
    for bad in ["", "ftp://a.example.org/x", "https://", "https:///x", "https://a b.example.org/x", "https://a.example.org/x y", "https://user@a.example.org/x", "https://a.example.org:port/x", "https://a.example.org/\"x", "https://a.example.org/<x>", "file:///sdcard/x.mp3", "javascript:alert(1)", "content://x", long.as_str()] {
        assert_eq!(station_check("A", bad), Err(StationError::BadAddress), "{bad:?}");
    }
    for e in [StationError::NoName, StationError::NameTooLong, StationError::NotHttps, StationError::BadAddress] {
        assert!(e.sentence().len() > 20 && e.sentence().ends_with('.'));
    }
}
