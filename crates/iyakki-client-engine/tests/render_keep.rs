//! KI-5480: the client's picture is never blanked by a change of size, and the engine says which rectangle each message changed.

use iyakki_client_engine::picture::{decode_frame, Canvas};
use iyakki_link::pixelcodec::{Caps, Level, Opts, Streamer};

fn page(w: usize, h: usize, shade: u8) -> Vec<u8> {
    let mut v = vec![255u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            if (x / 5 + y / 7) % 3 == 0 {
                let o = (y * w + x) * 4;
                v[o..o + 3].copy_from_slice(&[shade, shade, 120]);
            }
        }
    }
    v
}

fn opts(level: Level, budget: usize, now: u64) -> Opts {
    Opts { level, caps: Caps { deflate: true }, budget, now_ms: now }
}

#[test]
fn a_change_of_scale_stretches_what_is_there_instead_of_clearing_it() {
    let (w, h) = (320, 192);
    let mut st = Streamer::new();
    st.set_source(w, h, page(w, h, 20));
    let mut c = Canvas::default();
    let first = st.encode(&opts(Level::Lossless, 1 << 20, 0)).unwrap();
    decode_frame(&first.msg, &mut c).unwrap();
    assert_eq!((c.w, c.h), (w, h));
    assert!(c.rgba.chunks_exact(4).all(|p| p[3] == 255), "the first picture is whole");
    // the line gets slow: the picture is halved, and only ONE small message of the halved picture arrives (a tiny budget)
    st.set_source(w, h, page(w, h, 40));
    let half = st.encode(&opts(Level::VeryLow, 1, 10)).unwrap();
    decode_frame(&half.msg, &mut c).unwrap();
    assert_eq!((c.w, c.h), (w / 2, h / 2));
    let drawn = c.rgba.chunks_exact(4).filter(|p| p[3] == 255).count();
    assert_eq!(drawn, c.w * c.h, "the rest of the picture is the old one stretched, not black ({drawn} of {} pixels drawn)", c.w * c.h);
    // and back up: still whole
    let full = st.encode(&opts(Level::Lossless, 1, 20)).unwrap();
    decode_frame(&full.msg, &mut c).unwrap();
    assert_eq!((c.w, c.h), (w, h));
    assert!(c.rgba.chunks_exact(4).all(|p| p[3] == 255), "no black after the way back up");
}

#[test]
fn the_damage_is_the_union_of_the_tiles_a_message_drew_and_is_taken_once() {
    let (w, h) = (320, 192);
    let mut st = Streamer::new();
    st.set_source(w, h, page(w, h, 20));
    let mut c = Canvas::default();
    let first = st.encode(&opts(Level::Lossless, 1 << 20, 0)).unwrap();
    decode_frame(&first.msg, &mut c).unwrap();
    assert_eq!(c.take_damage(), Some((0, 0, w, h)), "the first picture is all new");
    assert_eq!(c.take_damage(), None, "taken once");
    // one 64x64 tile changes (the third column of the second row)
    let mut p = page(w, h, 20);
    for y in 64..128 {
        for x in 128..192 {
            let o = (y * w + x) * 4;
            p[o..o + 3].copy_from_slice(&[1, 2, 3]);
        }
    }
    st.set_source(w, h, p);
    let m = st.encode(&opts(Level::Lossless, 1 << 20, 100)).unwrap();
    decode_frame(&m.msg, &mut c).unwrap();
    assert_eq!(c.take_damage(), Some((128, 64, 64, 64)));
}

// ---------------------------------------------------------------- picture.copy: scrolled pages as copies (KI-5480)

use iyakki_link::pixelcodec::{self as pc, T_COPY};

/// A page of text-like rows (every row of the scrolling part differs), a static dark bar on top and a static column at the left.
fn scrolled(w: usize, h: usize, scroll: usize) -> Vec<u8> {
    let mut v = vec![255u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let o = (y * w + x) * 4;
            let c = if y < 24 {
                [30, 30, 60]
            } else if x < 20 {
                [0, 90, 160]
            } else {
                let k = (((y - 24 + scroll) * 2_654_435_761usize) ^ (x * 40_503)) as u32;
                if k % 7 < 3 { [(k >> 8) as u8, (k >> 16) as u8, 40] } else { [255, 255, 255] }
            };
            v[o..o + 3].copy_from_slice(&c);
        }
    }
    v
}

fn run_scroll(copy: bool) -> (usize, Vec<Vec<u8>>, usize) {
    let (w, h) = (512, 384);
    let mut st = Streamer::new();
    st.set_copy(copy);
    let mut bytes = 0;
    let mut msgs = Vec::new();
    let mut copies = 0;
    for step in 0..12 {
        st.set_source(w, h, scrolled(w, h, step * 24));
        let e = st.encode(&opts(Level::Lossless, usize::MAX, step as u64 * 100)).unwrap();
        if step > 0 {
            bytes += e.msg.len();
        }
        // count copy tiles by decoding the body
        let hd_body = if e.msg[1] & 1 != 0 { miniz_oxide::inflate::decompress_to_vec(&e.msg[18..]).unwrap() } else { e.msg[18..].to_vec() };
        let mut p = 0;
        for _ in 0..u16::from_le_bytes([e.msg[12], e.msg[13]]) {
            let (_w, _h, ty) = (hd_body[p + 4], hd_body[p + 5], hd_body[p + 6]);
            p += 7;
            if ty == T_COPY {
                copies += 1;
                p += 4;
            } else if ty == pc::T_SOLID {
                p += 3;
            } else if ty == pc::T_RAW {
                p += _h as usize * (_w as usize * 3 + 1);
            } else if ty == pc::T_PALETTE {
                let n = hd_body[p] as usize + 1;
                let bits = if n <= 2 { 1 } else if n <= 4 { 2 } else if n <= 16 { 4 } else { 8 };
                p += 1 + n * 3 + (_w as usize * bits).div_ceil(8) * _h as usize;
            } else {
                panic!("tile type {ty} in a lossless scroll test");
            }
        }
        msgs.push(e.msg);
    }
    (bytes, msgs, copies)
}

#[test]
fn a_scrolled_page_is_sent_as_copies_and_both_decoders_rebuild_it_exactly_for_a_fraction_of_the_bytes() {
    let (plain, _, none) = run_scroll(false);
    let (cheap, msgs, copies) = run_scroll(true);
    assert_eq!(none, 0, "a client that did not offer picture.copy never gets a copy tile");
    assert!(copies > 0, "the scroll was found");
    assert!(cheap * 3 < plain, "11 scroll steps: {cheap} bytes with copies against {plain} without");
    // both decoders, message by message, give exactly the machine's picture
    let (mut a, mut b) = (Canvas::default(), pc::Canvas::default());
    for (step, m) in msgs.iter().enumerate() {
        decode_frame(m, &mut a).unwrap();
        pc::decode_frame(m, &mut b).unwrap();
        let want = scrolled(512, 384, step * 24);
        assert_eq!(a.rgba, want, "the client engine's picture after step {step}");
        assert_eq!(b.rgba, want, "the connector's picture after step {step}");
    }
}

#[test]
fn a_copy_from_outside_the_picture_is_an_error_not_a_panic() {
    // one copy tile, x=0 y=0 w=64 h=64, source (500, 500) of a 128 x 128 picture
    let mut body = vec![0, 0, 0, 0, 64, 64, T_COPY, 0xf4, 0x01, 0xf4, 0x01];
    let mut msg = vec![2u8, 0];
    msg.extend_from_slice(&1u32.to_le_bytes());
    msg.extend_from_slice(&128u16.to_le_bytes());
    msg.extend_from_slice(&128u16.to_le_bytes());
    msg.extend_from_slice(&[1, 0]);
    msg.extend_from_slice(&1u16.to_le_bytes());
    msg.extend_from_slice(&(body.len() as u32).to_le_bytes());
    msg.append(&mut body);
    assert!(decode_frame(&msg, &mut Canvas::default()).is_err());
    assert!(pc::decode_frame(&msg, &mut pc::Canvas::default()).is_err());
}
