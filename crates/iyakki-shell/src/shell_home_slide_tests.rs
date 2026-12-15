//! The Home page slide after a swipe is time-based: its progress comes from a clock, so it lasts the same 250 ms at any frame rate
//! (owner 2026-12-04, Lenovo 2560x1600: "not that smooth on tab transition").

use super::home_impl::{set_slide_clock, slide_progress};
use super::tests::*;
use super::*;

fn slid() -> (Shell, Gfx) {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    crate::input::home_swipe_for_this_thread(Some((true, 3)));
    let (mut sh, _) = shell_with_users(&format!("slide{}", N.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
    login(&mut sh, "alice", "alicepass1");
    let mut g = Gfx::new(1280, 720);
    sh.render(&mut g);
    (sh, g)
}

#[test]
fn the_progress_is_0_then_eased_then_1_and_never_goes_backwards_or_past_the_end() {
    assert_eq!(slide_progress(0), 0.0);
    let mid = slide_progress(125);
    assert!(mid > 0.7 && mid < 0.95, "ease-out: most of the way at the middle: {mid}");
    assert_eq!(slide_progress(250), 1.0);
    assert_eq!(slide_progress(100_000), 1.0, "no overshoot after a very late frame");
    let mut last = 0.0;
    for ms in 0..=400 {
        let p = slide_progress(ms);
        assert!(p >= last && p <= 1.0, "{ms} ms: {p} after {last}");
        last = p;
    }
}

#[test]
fn the_offset_follows_the_clock_not_the_frame_count() {
    let was = crate::fx::reduced_motion();
    crate::fx::set_reduced_motion(false);
    let (mut sh, mut g) = slid();
    set_slide_clock(Some(10_000));
    sh.handle(&Event::Swipe { back: false, at: None });
    let w = 1280.0;
    let start = sh.slide_offset(w);
    assert!((start - 0.12 * w).abs() < 0.01, "t = 0: the full shift {start}");
    // many heartbeats and frames at the same clock time change nothing
    for _ in 0..20 {
        sh.handle(&Event::Tick);
        sh.render(&mut g);
    }
    assert_eq!(sh.slide_offset(w), start, "no time passed, no progress");
    set_slide_clock(Some(10_125));
    let mid = sh.slide_offset(w);
    assert!((mid - 0.12 * w * (1.0 - slide_progress(125))).abs() < 0.01, "t = 125 ms: {mid}");
    set_slide_clock(Some(10_250));
    assert_eq!(sh.slide_offset(w), 0.0, "t = 250 ms: at rest");
    assert!(!sh.slide_active());
    set_slide_clock(None);
    crate::fx::set_reduced_motion(was);
}

#[test]
fn slow_and_fast_frame_rates_end_at_the_same_time_and_only_ever_go_forward() {
    let was = crate::fx::reduced_motion();
    crate::fx::set_reduced_motion(false);
    for step in [4u64, 16, 33, 90, 400] {
        let (mut sh, _) = slid();
        set_slide_clock(Some(5_000));
        sh.handle(&Event::Swipe { back: true, at: None });
        let (mut t, mut last) = (0u64, f32::MAX);
        loop {
            set_slide_clock(Some(5_000 + t));
            let off = sh.slide_offset(1000.0).abs();
            assert!(off <= last + 1e-3, "step {step}: the shift only shrinks ({off} after {last} at {t} ms)");
            assert!(off <= 120.0 + 1e-3);
            last = off;
            if t >= 250 {
                break;
            }
            assert!(sh.slide_active() == (t < 250), "step {step} at {t} ms");
            t += step;
        }
        assert_eq!(last, 0.0, "step {step}: at rest once 250 ms are over, whatever the frame rate");
    }
    set_slide_clock(None);
    crate::fx::set_reduced_motion(was);
}

#[test]
fn while_the_slide_moves_the_backend_polls_fast_and_every_poll_asks_for_a_frame() {
    let was = crate::fx::reduced_motion();
    crate::fx::set_reduced_motion(false);
    let (mut sh, _) = slid();
    assert!(!sh.fast_poll());
    set_slide_clock(Some(1_000));
    sh.handle(&Event::Swipe { back: false, at: None });
    sh.take_stale();
    assert!(sh.fast_poll(), "the backend waits only a few ms, not the 33 ms heartbeat");
    assert!(sh.poll_live(), "a frame is asked for between heartbeats");
    set_slide_clock(Some(1_260));
    assert!(!sh.fast_poll());
    assert!(!sh.poll_live());
    set_slide_clock(None);
    crate::fx::set_reduced_motion(was);
}

#[test]
fn the_slide_does_not_paint_the_island_afresh_at_every_frame() {
    let was = crate::fx::reduced_motion();
    crate::fx::set_reduced_motion(false);
    let (mut sh, mut g) = slid();
    // (a swipe to a page seen before: its island is kept; the first visit paints it once)
    set_slide_clock(Some(20_000));
    sh.handle(&Event::Swipe { back: false, at: None });
    let mut frost_fills = Vec::new();
    for i in 0..16u64 {
        set_slide_clock(Some(20_000 + i * 16));
        iyakki_uikit::prof::enable(true);
        iyakki_uikit::prof::take();
        sh.render(&mut g);
        iyakki_uikit::prof::enable(false);
        frost_fills.push(iyakki_uikit::prof::take().iter().filter(|p| p.0 == "gfx.rrect_picture").map(|p| p.2).sum::<u32>());
    }
    assert!(frost_fills[0] <= 1, "the first frame paints the new page's island once: {frost_fills:?}");
    assert!(frost_fills[1..].iter().all(|n| *n == 0), "no frame after it paints the frost, shadow and gloss again: {frost_fills:?}");
    set_slide_clock(None);
    crate::fx::set_reduced_motion(was);
}

/// Timing of the Home slide frames (run on purpose: `cargo test --release -p iyakki-shell --features iyakki-agent/testing --lib -- --ignored --nocapture home_slide_frame_times`).
/// Each frame is the whole `render` of Home at a point of the slide plus the copy of the finished frame, as the display does, in
/// milliseconds; budget at 2560x1600: median under 8 ms and p95 under 16 ms.
#[test]
#[ignore = "timing run: prints ms per frame, run in release on purpose"]
fn home_slide_frame_times() {
    let was = crate::fx::reduced_motion();
    crate::fx::set_reduced_motion(false);
    let ms = |d: std::time::Duration| d.as_secs_f64() * 1000.0;
    let stats = |mut v: Vec<f64>| {
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        (v[0], v[v.len() / 2], v[(v.len() * 95 / 100).min(v.len() - 1)])
    };
    let mut worst_median = 0.0f64;
    for (w, h) in [(1920u32, 1080u32), (2560, 1600)] {
        let (mut sh, _) = slid();
        let mut g = Gfx::new(w, h);
        let mut fb = vec![0u8; (w * h * 4) as usize];
        sh.render(&mut g);
        let (mut render, mut copy, mut total) = (Vec::new(), Vec::new(), Vec::new());
        iyakki_uikit::prof::enable(true);
        iyakki_uikit::prof::take();
        let mut frames = 0;
        for round in 0..6u64 {
            set_slide_clock(Some(100_000 + round * 1000));
            sh.handle(&Event::Swipe { back: round % 2 == 0, at: None });
            for i in 0..16u64 {
                set_slide_clock(Some(100_000 + round * 1000 + i * 16));
                let t0 = std::time::Instant::now();
                sh.render(&mut g);
                let t1 = std::time::Instant::now();
                fb.copy_from_slice(g.rgba());
                let t2 = std::time::Instant::now();
                std::hint::black_box(&fb);
                if round > 0 {
                    frames += 1;
                    render.push(ms(t1 - t0));
                    copy.push(ms(t2 - t1));
                    total.push(ms(t2 - t0));
                }
            }
        }
        iyakki_uikit::prof::enable(false);
        for (name, ns, calls) in iyakki_uikit::prof::take().into_iter().take(8) {
            eprintln!("SLIDE {w}x{h} cost-centre {name:28} {:7.2} ms per frame (inclusive, {} calls per frame)", ns as f64 / 1e6 / (frames + 16) as f64, calls / (frames + 16));
        }
        for (name, v) in [("render", render), ("copy 16MB", copy), ("total", total)] {
            let (min, med, p95) = stats(v);
            eprintln!("SLIDE {w}x{h} {name:10} min {min:7.2} ms  median {med:7.2} ms  p95 {p95:7.2} ms");
            if name == "total" && w == 2560 {
                worst_median = med;
            }
        }
    }
    set_slide_clock(None);
    crate::fx::set_reduced_motion(was);
    eprintln!("SLIDE budget at 2560x1600: median under 8 ms and p95 under 16 ms; measured median {worst_median:.2} ms");
}
