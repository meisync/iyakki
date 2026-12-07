//! The pure half of switching between mini PCs (F-FLEET-20, F-FLEET-21): tiles, the framebuffer, the preview, the master's input router and
//! the link monitor. No socket here; the hub over a real loopback socket is `fleet_hub/display_tests.rs`.

use super::*;

fn pattern(w: u32, h: u32) -> Vec<u8> {
    let mut v = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            v.extend_from_slice(&[(x % 251) as u8, (y % 241) as u8, ((x + y) % 239) as u8, 255]);
        }
    }
    v
}

fn key(code: &str, down: bool) -> InputEvent {
    InputEvent::Key { code: code.into(), down }
}

#[test]
fn tiles_cover_a_damage_rectangle_exactly_and_stay_under_the_tile_size() {
    let r = Rect { x: 10, y: 20, w: 300, h: 130 };
    let tiles = split_rect(r);
    assert!(tiles.iter().all(|t| (t.w * t.h * 4) as usize <= TILE_BYTES && t.w > 0 && t.h > 0));
    let area: u64 = tiles.iter().map(|t| u64::from(t.w) * u64::from(t.h)).sum();
    assert_eq!(area, 300 * 130, "no pixel twice, none missing");
    assert!(tiles.iter().all(|t| t.x >= r.x && t.y >= r.y && t.x + t.w <= r.x + r.w && t.y + t.h <= r.y + r.h));
    assert!(split_rect(Rect { x: 0, y: 0, w: 0, h: 5 }).is_empty(), "an empty rectangle makes no tile");
}

#[test]
fn a_framebuffer_reassembles_tiles_into_the_source_picture_and_ignores_a_tile_outside_it() {
    let (w, h) = (200u32, 90u32);
    let src = pattern(w, h);
    let mut fb = Framebuffer::new(w, h);
    for r in split_rect(Rect { x: 0, y: 0, w, h }) {
        let mut data = vec![];
        for y in r.y..r.y + r.h {
            let a = ((y * w + r.x) * 4) as usize;
            data.extend_from_slice(&src[a..a + (r.w * 4) as usize]);
        }
        fb.apply(&Tile { seq: 1, rect: r, rgba: encode(&data), enc: 0 }).unwrap();
    }
    assert_eq!(fb.rgba, src);
    let outside = Tile { seq: 2, rect: Rect { x: 190, y: 80, w: 50, h: 50 }, rgba: encode(&vec![0u8; 50 * 50 * 4]), enc: 0 };
    assert!(fb.apply(&outside).unwrap_err().contains("outside"));
    let short = Tile { seq: 3, rect: Rect { x: 0, y: 0, w: 4, h: 4 }, rgba: encode(&[1, 2, 3]), enc: 0 };
    assert!(fb.apply(&short).unwrap_err().contains("size"));
    assert_eq!(fb.rgba, src, "a refused tile changes nothing");
}

#[test]
fn a_preview_is_a_small_picture_of_the_same_screen() {
    let mut fb = Framebuffer::new(320, 200);
    fb.rgba = pattern(320, 200);
    let p = fb.downscale(80, 50);
    assert_eq!((p.w, p.h), (80, 50));
    assert_eq!(p.rgba.len(), 80 * 50 * 4);
    assert_eq!(&p.rgba[0..4], &fb.rgba[0..4], "the top left corner is the same pixel");
    let last = fb.pixel(316, 196);
    assert_eq!(&p.rgba[(79 + 49 * 80) * 4..][..4], &last);
    // never larger than the source, and an empty picture stays empty
    assert_eq!(fb.downscale(1000, 1000).w, 320);
    assert_eq!(Framebuffer::new(0, 0).downscale(10, 10).rgba.len(), 0);
}

#[test]
fn secret_rectangles_are_blank_in_a_preview_and_present_in_the_view() {
    let mut rgba = pattern(100, 60);
    let secret = [Rect { x: 10, y: 10, w: 30, h: 8 }];
    let live = rgba.clone();
    blank(&mut rgba, 100, 60, &secret);
    assert_ne!(rgba, live);
    for y in 10..18u32 {
        for x in 10..40u32 {
            assert_eq!(&rgba[((y * 100 + x) * 4) as usize..][..4], &[0, 0, 0, 255], "pixel {x},{y}");
        }
    }
    assert_eq!(&rgba[0..4], &live[0..4], "the rest is untouched");
    // a rectangle that sticks out is clipped, never a panic
    blank(&mut rgba, 100, 60, &[Rect { x: 90, y: 55, w: 50, h: 50 }]);
}

#[test]
fn the_masters_own_chords_are_never_forwarded_to_the_shown_machine() {
    for (letter, want) in [("Home", MasterAction::Back), ("KeyS", MasterAction::Switcher)] {
        let mut r = InputRouter::new();
        r.set_shown(true);
        assert!(matches!(r.route(key("ControlLeft", true)), Routed::Forward(_)), "a lone modifier is the shown machine's");
        assert!(matches!(r.route(key("AltLeft", true)), Routed::Forward(_)));
        match r.route(key(letter, true)) {
            Routed::Master { action, release } => {
                assert_eq!(action, want);
                assert!(release.contains(&key("ControlLeft", false)) && release.contains(&key("AltLeft", false)), "the machine is told the modifiers are up: {release:?}");
            }
            other => panic!("{letter}: {other:?}"),
        }
        assert!(matches!(r.route(key(letter, false)), Routed::Swallowed), "the release of a chord key is not forwarded either");
    }
    // the same keys without the chord are ordinary keys of the shown machine
    let mut r = InputRouter::new();
    r.set_shown(true);
    assert!(matches!(r.route(key("Home", true)), Routed::Forward(_)));
    assert!(matches!(r.route(key("KeyS", true)), Routed::Forward(_)));
}

#[test]
fn nothing_is_forwarded_when_no_other_machine_is_shown_and_back_means_nothing_then() {
    let mut r = InputRouter::new();
    assert!(matches!(r.route(InputEvent::Text("abc".into())), Routed::Local));
    assert!(matches!(r.route(key("ControlLeft", true)), Routed::Local));
    assert!(matches!(r.route(key("AltLeft", true)), Routed::Local));
    assert!(matches!(r.route(key("Home", true)), Routed::Local), "back is the master's own Home key when nothing is shown");
    assert!(matches!(r.route(key("KeyS", true)), Routed::Master { action: MasterAction::Switcher, .. }), "the switcher opens from the master itself");
}

#[test]
fn leaving_a_machine_releases_every_key_still_held_on_it() {
    let mut r = InputRouter::new();
    r.set_shown(true);
    r.route(key("ShiftLeft", true));
    r.route(key("KeyA", true));
    let rel = r.set_shown(false);
    assert!(rel.contains(&key("ShiftLeft", false)) && rel.contains(&key("KeyA", false)), "{rel:?}");
    assert!(matches!(r.route(key("KeyA", true)), Routed::Local));
    assert!(r.set_shown(false).is_empty(), "nothing is held twice");
}

#[test]
fn what_is_typed_never_appears_in_debug_text_or_the_audit_summary() {
    let canary = "hunter2-canary";
    let ev = [InputEvent::Text(canary.into()), key("KeyQ", true), InputEvent::Pointer { x: 1, y: 2, buttons: 1 }];
    for e in &ev {
        let d = format!("{e:?}");
        assert!(!d.contains(canary) && !d.contains("KeyQ"), "{d}");
    }
    let line = summary(&ev);
    assert!(!line.contains(canary) && !line.contains("KeyQ") && !line.contains(char::is_numeric), "no content, not even a count: {line}");
    assert_eq!(InputEvent::Text("x".into()).kind(), "text");
}

#[test]
fn an_event_that_is_too_long_or_a_batch_that_is_too_big_is_refused() {
    assert!(InputEvent::Text("x".repeat(MAX_TEXT + 1)).check().is_err());
    assert!(InputEvent::Text("ok".into()).check().is_ok());
    assert!(key("A".repeat(65).as_str(), true).check().is_err());
    assert!(InputEvent::Pointer { x: -100_000, y: 0, buttons: 0 }.check().is_err());
    let many = vec![key("KeyA", true); MAX_EVENTS + 1];
    assert!(check_events(&many).is_err());
}

#[test]
fn a_link_that_goes_quiet_is_reported_in_words_not_left_frozen() {
    let mut l = LinkMonitor::new("mini-1");
    assert_eq!(l.state(100), LinkState::Connecting);
    l.opened(100);
    l.got_frame(101);
    assert_eq!(l.state(103), LinkState::Live);
    // no frame and no answer for longer than the timeout
    assert!(matches!(l.state(101 + LINK_TIMEOUT_SECS + 1), LinkState::Lost(_)));
    let words = l.words(101 + LINK_TIMEOUT_SECS + 1);
    assert!(words.contains("mini-1") && words.contains("not answering") && words.contains("try again"), "{words}");
    l.failed("this computer does not know where that member is yet", 120);
    assert!(l.words(120).contains("does not know where"), "{}", l.words(120));
    l.got_frame(130);
    assert_eq!(l.state(130), LinkState::Live, "it comes back by itself");
    l.waiting_for_approval(131);
    assert!(l.words(131).contains("waiting") && l.words(131).contains("mini-1"));
    l.closed();
    assert_eq!(l.state(140), LinkState::Closed);
}

#[test]
fn the_host_queue_sends_each_tile_once_in_batches_and_resyncs_when_it_falls_behind() {
    let (w, h) = (256u32, 128u32);
    let mut q = TileQueue::default();
    // a picture with no two neighbouring pixels alike (a photograph): it cannot be packed, so it travels as it is
    let noisy = |r: Rect| -> Vec<u8> { (0..r.w * r.h).flat_map(|i| [(i % 251) as u8, (i / 251 % 241) as u8, (i % 7) as u8, 255]).collect() };
    q.push_full(w, h, &mut |r| noisy(r));
    let first = q.batch(0);
    assert!(first.tiles.iter().all(|t| t.enc == ENC_RAW), "a picture that does not pack is sent as it is");
    assert!(!first.tiles.is_empty() && first.tiles.iter().map(|t| decode(&t.rgba).unwrap().len()).sum::<usize>() <= BATCH_BYTES);
    assert!(first.more, "a full frame is more than one batch");
    let mut seen = first.tiles.len();
    let mut after = first.tiles.last().unwrap().seq;
    loop {
        let b = q.batch(after);
        seen += b.tiles.len();
        if let Some(t) = b.tiles.last() {
            after = t.seq;
        }
        if !b.more {
            break;
        }
    }
    assert_eq!(seen, split_rect(Rect { x: 0, y: 0, w, h }).len(), "every tile once");
    assert!(q.batch(after).tiles.is_empty(), "acknowledged tiles are gone");
    // a viewer that never acknowledges makes the queue grow without bound: it is cut and a full frame follows
    for _ in 0..=MAX_QUEUE_TILES {
        q.push_rect(Rect { x: 0, y: 0, w: 128, h: 32 }, &mut |r| vec![1u8; (r.w * r.h * 4) as usize]);
    }
    let b = q.batch(after);
    assert!(b.resync, "the queue was cut");
    assert!(q.len() <= MAX_QUEUE_TILES);
}

// ---- lane machines-host (2026-12-06): flat parts of a screen are packed as runs

#[test]
fn a_flat_tile_is_a_few_bytes_a_noisy_one_is_sent_as_it_is_and_both_come_back_exactly() {
    let rect = Rect { x: 0, y: 0, w: 128, h: 32 };
    // a flat panel with one line of text-like pixels in it
    let mut flat = vec![0u8; 128 * 32 * 4];
    for p in flat.chunks_exact_mut(4) {
        p.copy_from_slice(&[30, 32, 40, 255]);
    }
    for x in 10..60usize {
        let a = (12 * 128 + x) * 4;
        flat[a..a + 4].copy_from_slice(&[240, 240, 240, 255]);
    }
    let t = Tile::pack(1, rect, &flat);
    assert_eq!(t.enc, ENC_RUNS);
    assert!(t.wire_bytes() < 200, "a flat tile of 16 KiB travels as {} bytes", t.wire_bytes());
    assert_eq!(t.pixels().unwrap(), flat);
    let mut fb = Framebuffer::new(128, 32);
    fb.apply(&t).unwrap();
    assert_eq!(fb.rgba, flat, "the master holds exactly the host's pixels");
    // a tile that does not pack is not made bigger by trying
    let noisy: Vec<u8> = (0..128 * 32u32).flat_map(|i| [(i % 251) as u8, (i / 251) as u8, (i % 13) as u8, 255]).collect();
    let n = Tile::pack(2, rect, &noisy);
    assert_eq!(n.enc, ENC_RAW);
    assert!(n.wire_bytes() <= noisy.len() + 2, "a tile that does not pack costs what it did (base 64 rounds up by at most two bytes)");
    assert_eq!(n.pixels().unwrap(), noisy);
    // the field is left out for a raw tile, so a tile made before the packing existed reads the same
    let old: Tile = serde_json::from_value(serde_json::json!({"seq": 9, "rect": {"x": 0, "y": 0, "w": 1, "h": 1}, "rgba": encode(&[1, 2, 3, 4])})).unwrap();
    assert_eq!((old.enc, old.pixels().unwrap()), (ENC_RAW, vec![1, 2, 3, 4]));
    assert!(!serde_json::to_string(&n).unwrap().contains("\"enc\""));
    // bad data is refused, never trusted for its length: a run that would overflow the tile, a count of nothing, a torn run, an unknown packing
    let lie = |data: &[u8], enc: u8| Tile { seq: 3, rect: Rect { x: 0, y: 0, w: 2, h: 1 }, rgba: encode(data), enc };
    assert!(lie(&[255, 1, 2, 3, 4], ENC_RUNS).pixels().is_err(), "more pixels than the tile has");
    assert!(lie(&[0, 1, 2, 3, 4, 2, 1, 2, 3, 4], ENC_RUNS).pixels().is_err());
    assert!(lie(&[2, 1, 2, 3], ENC_RUNS).pixels().is_err());
    assert!(lie(&[1, 1, 2, 3, 4], ENC_RUNS).pixels().is_err(), "fewer pixels than the tile has");
    assert!(lie(&[2, 1, 2, 3, 4], 7).pixels().unwrap_err().contains("does not know"));
    assert_eq!(lie(&[2, 1, 2, 3, 4], ENC_RUNS).pixels().unwrap(), vec![1, 2, 3, 4, 1, 2, 3, 4]);
    assert!(runs_encode(&[]).is_empty());
}

#[test]
fn a_whole_flat_screen_fits_in_a_few_batches_and_no_batch_holds_too_many_tiles() {
    // 1920 x 1080 of one colour: about 500 tiles that would be 8 MiB as they are
    let (w, h) = (1920u32, 1080u32);
    let mut q = TileQueue::default();
    q.push_full(w, h, &mut |r| [20u8, 22, 28, 255].repeat((r.w * r.h) as usize));
    let all = q.len();
    assert!(all > 400);
    let (mut after, mut batches, mut bytes) = (0u64, 0usize, 0usize);
    loop {
        let b = q.batch(after);
        assert!(b.tiles.len() <= MAX_BATCH_TILES);
        bytes += b.tiles.iter().map(Tile::wire_bytes).sum::<usize>();
        batches += 1;
        after = b.tiles.last().map(|t| t.seq).unwrap_or(after);
        if !b.more {
            break;
        }
    }
    assert!(batches <= all.div_ceil(MAX_BATCH_TILES), "{batches} batches for {all} tiles");
    assert!(bytes < 64 * 1024, "a flat 1080p screen travels as {bytes} bytes, not 8 MiB");
}
