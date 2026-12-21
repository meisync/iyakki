//! The guided calibration wizard (F-STEREO-12, written first) over the in-memory port: instructions and Print, ONE start, ONE card, the live
//! line with the counter and Stop, the result in words, and an Advanced fold that is the only place to change the board.
use crate::geom::Rect;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::look::Look;
use crate::size::Metrics;
use crate::stereocalib::*;

const BASE: u32 = 900;
const PAIR: &str = "stereo:video0";

fn draw(w: &CalibWizard, wd: f32, h: f32) -> DisplayList {
    let th = Look::default().theme;
    let m = Metrics::new(wd, h, 1.0, 1.0, false);
    let mut c = ListCanvas::new(wd, h);
    w.draw(&mut c, &th, &m, Rect::new(0.0, 0.0, wd, h), Some("3D USB Camera"));
    c.finish()
}

fn names(l: &DisplayList) -> Vec<String> {
    l.ops.iter().filter_map(|o| if let Op::Hit(_, h) = o { Some(h.name.clone()) } else { None }).collect()
}

fn press(w: &mut CalibWizard, port: &mut MemStereo, l: &DisplayList, name: &str) {
    let a = l.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { h.name.starts_with(name).then_some(h.action) } else { None }).unwrap_or_else(|| panic!("no control {name}: {:?}", names(l)));
    assert!(w.owns(a));
    assert!(w.action(a, port, Some(PAIR)));
}

fn texts(l: &DisplayList) -> String {
    l.texts().join(" | ")
}

fn rig() -> (CalibWizard, MemStereo) {
    let mem = MemStereo::new();
    mem.add_pair(PAIR, "3D USB Camera");
    (CalibWizard::new(BASE), mem)
}

#[test]
fn the_first_screen_says_how_to_print_and_hold_the_board_and_has_print_and_one_start_button() {
    let (w, _) = rig();
    let l = draw(&w, 900.0, 700.0);
    let t = texts(&l);
    assert!(t.contains("100 percent") && t.contains("7 x 10 squares") && t.contains("25 mm") && t.contains("third to half"), "{t}");
    assert!(t.contains("3D USB Camera"), "the detected stereo camera is named: {t}");
    let n = names(&l);
    assert_eq!(n.iter().filter(|x| x.starts_with("Start calibration")).count(), 1, "{n:?}");
    assert!(n.iter().any(|x| x.starts_with("Print board")) && n.iter().any(|x| x.starts_with("Advanced")));
    assert!(!n.iter().any(|x| x.contains("Square") || x.contains("Pairs")), "the board settings hide in the Advanced fold: {n:?}");
}

#[test]
fn print_saves_the_board_through_the_port_and_says_where() {
    let (mut w, mut mem) = rig();
    let l = draw(&w, 900.0, 700.0);
    press(&mut w, &mut mem, &l, "Print board");
    assert!(mem.calls().iter().any(|c| c == "guided_print stereo-board-7x10-25mm-a4.svg"), "{:?}", mem.calls());
    assert!(texts(&draw(&w, 900.0, 700.0)).contains("Saved Documents/stereo-board-7x10-25mm-a4.svg"));
}

#[test]
fn start_shows_one_card_and_allow_starts_the_run_with_the_counter_hints_and_stop() {
    let (mut w, mut mem) = rig();
    let l = draw(&w, 900.0, 700.0);
    press(&mut w, &mut mem, &l, "Start calibration");
    assert!(mem.calls().iter().any(|c| c == "guided_start stereo:video0 9x6 25 mm 28"), "the defaults: {:?}", mem.calls());
    let l = draw(&w, 900.0, 700.0);
    let n = names(&l);
    assert!(n.iter().any(|x| x.starts_with("Allow")) && n.iter().any(|x| x.starts_with("Deny")), "{n:?}");
    assert!(!n.iter().any(|x| x.starts_with("Start calibration")), "one card, no second start");
    assert!(texts(&l).contains("28 pictures"), "{}", texts(&l));
    press(&mut w, &mut mem, &l, "Allow");
    assert!(mem.calls().iter().any(|c| c == "guided_decide card-1 true"));
    mem.push_guided(CalRun { phase: CalPhase::Running, taken: 6, target: 28, line: "Picture 7 of 28 - hold still".into(), hints: vec!["hold still".into()], refused: None, ..CalRun::default() });
    w.tick(&mut mem, Some(PAIR), 1000);
    let l = draw(&w, 900.0, 700.0);
    let t = texts(&l);
    assert!(t.contains("Picture 7 of 28 - hold still") && t.contains("6 of 28"), "{t}");
    mem.push_guided(CalRun { phase: CalPhase::Running, taken: 6, target: 28, line: "Picture 7 of 28 - the whole board is not found".into(), refused: Some("the whole board (6 x 9 inner corners) is not found in either eye; the picture is dark (brightness 30 of 255)".into()), hints: vec!["bring the whole board into view; in this 800 x 600 eye the board should look about 266 to 400 px wide".into()], ..CalRun::default() });
    w.tick(&mut mem, Some(PAIR), 1500);
    let t = texts(&draw(&w, 900.0, 700.0));
    assert!(t.contains("dark") && t.contains("266 to 400 px"), "why a picture is refused is shown: {t}");
    let l = draw(&w, 900.0, 700.0);
    press(&mut w, &mut mem, &l, "Stop");
    assert_eq!(mem.guided().phase, CalPhase::Stopped);
    assert!(texts(&draw(&w, 900.0, 700.0)).contains("nothing was kept"));
}

#[test]
fn deny_starts_nothing() {
    let (mut w, mut mem) = rig();
    let l = draw(&w, 900.0, 700.0);
    press(&mut w, &mut mem, &l, "Start calibration");
    let l = draw(&w, 900.0, 700.0);
    press(&mut w, &mut mem, &l, "Deny");
    assert_eq!(mem.guided().phase, CalPhase::Idle);
    assert!(names(&draw(&w, 900.0, 700.0)).iter().any(|x| x.starts_with("Start calibration")));
}

#[test]
fn the_result_is_said_in_words_with_the_numbers_and_take_more_starts_again() {
    let (mut w, mut mem) = rig();
    let l = draw(&w, 900.0, 700.0);
    press(&mut w, &mut mem, &l, "Start calibration");
    let l = draw(&w, 900.0, 700.0);
    press(&mut w, &mut mem, &l, "Allow");
    mem.push_guided(CalRun { phase: CalPhase::Done, taken: 28, target: 28, line: "Calibrated: baseline 60.1 mm, error 0.42 px - kept for this camera".into(), result: Some("Baseline 60.1 mm between the lenses, focal length 520 px (left) and 521 px (right), error 0.42 px for the pair.".into()), take_more: true, baseline_mm: Some(60.1), focal_px: Some(520.0), error_px: Some(0.42), ..CalRun::default() });
    w.tick(&mut mem, Some(PAIR), 2000);
    let l = draw(&w, 900.0, 700.0);
    let t = texts(&l);
    assert!(t.contains("Baseline 60.1 mm") && t.contains("focal length 520 px") && t.contains("error 0.42 px") && t.contains("kept for this camera"), "{t}");
    press(&mut w, &mut mem, &l, "Take more");
    assert_eq!(mem.guided().phase, CalPhase::Asking, "a new run asks a new card");
}

#[test]
fn the_advanced_fold_changes_the_count_and_the_paper_but_not_the_board_size() {
    let (mut w, mut mem) = rig();
    let l = draw(&w, 900.0, 700.0);
    press(&mut w, &mut mem, &l, "Advanced");
    let l = draw(&w, 900.0, 700.0);
    for n in ["Pairs fewer", "Pairs more", "Paper"] {
        assert!(names(&l).iter().any(|x| x.starts_with(n)), "{n}: {:?}", names(&l));
    }
    // owner 2026-12-20: the square is fixed at 25 mm and the grid is found by itself, so no board-size control exists
    assert!(!names(&l).iter().any(|x| x.contains("Square") || x.contains("Inner corners")), "no board size to match: {:?}", names(&l));
    let t = texts(&l);
    assert!(t.contains("25 mm") && t.contains("found by itself") && !t.contains("inner corners"), "{t}");
    press(&mut w, &mut mem, &l, "Pairs fewer");
    assert_eq!((w.board().square_mm, w.board().pairs), (25.0, 27));
    for _ in 0..100 {
        let l = draw(&w, 900.0, 700.0);
        press(&mut w, &mut mem, &l, "Pairs fewer");
    }
    assert_eq!(w.board().pairs, 5, "at least 5");
    let l = draw(&w, 900.0, 700.0);
    press(&mut w, &mut mem, &l, "Start calibration");
    assert!(mem.calls().iter().any(|c| c == "guided_start stereo:video0 9x6 25 mm 5"), "{:?}", mem.calls());
}

#[test]
fn the_status_line_shows_the_squares_the_camera_found() {
    let (mut w, mut mem) = rig();
    mem.push_guided(CalRun { phase: CalPhase::Running, target: 28, line: "Picture 1 of 28 - hold still".into(), seen: Some("board seen: 10 x 7 squares, 285 px wide, need 266 to 400 px in this 800 x 600 eye: good".into()), ..CalRun::default() });
    let l = draw(&w, 900.0, 700.0);
    press(&mut w, &mut mem, &l, "Start calibration");
    let l = draw(&w, 900.0, 700.0);
    press(&mut w, &mut mem, &l, "Allow");
    w.tick(&mut mem, Some(PAIR), 1000);
    let t = texts(&draw(&w, 900.0, 700.0));
    assert!(t.contains("board seen: 10 x 7 squares"), "{t}");
}

#[test]
fn without_a_stereo_camera_the_start_says_so_and_asks_nothing() {
    let (mut w, mut mem) = rig();
    let l = draw(&w, 900.0, 700.0);
    let a = l.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { h.name.starts_with("Start calibration").then_some(h.action) } else { None }).unwrap();
    w.action(a, &mut mem, None);
    assert!(!mem.calls().iter().any(|c| c.starts_with("guided_start")));
    assert!(texts(&draw(&w, 900.0, 700.0)).contains("No stereo camera"));
}

#[test]
fn every_text_and_control_stays_inside_a_small_phone_screen() {
    let (mut w, mut mem) = rig();
    for wd in [360.0f32, 900.0] {
        let l = draw(&w, wd, 640.0);
        for o in &l.ops {
            if let Op::Hit(r, _) = o {
                assert!(r.x >= -0.5 && r.right() <= wd + 0.5 && r.bottom() <= 640.5, "{r:?} at {wd}");
            }
        }
    }
    let l = draw(&w, 360.0, 640.0);
    press(&mut w, &mut mem, &l, "Start calibration");
    let l = draw(&w, 360.0, 640.0);
    assert!(names(&l).iter().any(|x| x.starts_with("Allow")), "the card fits a phone: {:?}", names(&l));
}

/// The owner's first real-camera run (2026-12-19): every picture was refused and the board was only about a tenth of an eye wide. The live
/// screen says the camera's eye size and how wide the board was seen against the width needed, and shows what the camera sees (written first).
#[test]
fn a_running_calibration_says_the_eye_size_and_how_wide_the_board_was_seen_and_shows_what_the_camera_sees() {
    let (mut w, mut mem) = rig();
    let l = draw(&w, 900.0, 700.0);
    press(&mut w, &mut mem, &l, "Start calibration");
    let l = draw(&w, 900.0, 700.0);
    press(&mut w, &mut mem, &l, "Allow");
    mem.push_guided(CalRun { phase: CalPhase::Running, taken: 0, target: 28, line: "Picture 1 of 28 - the whole board is not found".into(), mode: Some("each eye 800 x 600 pixels".into()), seen: Some("board seen: 80 px wide, need 266 to 400 px in this 800 x 600 eye: come closer".into()), ..CalRun::default() });
    w.tick(&mut mem, Some(PAIR), 1000);
    let t = texts(&draw(&w, 900.0, 700.0));
    assert!(t.contains("Camera: each eye 800 x 600 pixels"), "the eye size is said: {t}");
    assert!(t.contains("board seen: 80 px wide") && t.contains("come closer"), "how wide the board was seen is said: {t}");
    let images = |l: &DisplayList| l.ops.iter().filter(|o| matches!(o, Op::Image(..))).count();
    assert_eq!(images(&draw(&w, 900.0, 700.0)), 0, "no picture before the camera gave one");
    let pic = |shade: u8| crate::canvas::Image { format: crate::canvas::ImageFormat::Rgba, width: 16, height: 6, seq: 1, data: std::sync::Arc::new([shade, shade, shade, 255].iter().copied().cycle().take(16 * 6 * 4).collect()) };
    w.show_preview(Some(&crate::stereo::Frame { seq: 1, left: pic(90), right: pic(100), depth: pic(200), near_mm: 500.0, far_mm: 20_000.0 }));
    let l = draw(&w, 900.0, 700.0);
    assert_eq!(images(&l), 2, "both eyes are shown small: {:?}", l.texts());
    assert!(texts(&l).contains("What the camera sees now"), "{}", texts(&l));
    w.show_preview(None);
    assert_eq!(images(&draw(&w, 900.0, 700.0)), 0);
}


#[test]
fn a_waiting_run_shows_why_it_waits_with_the_countdown_the_time_since_the_last_good_picture_and_the_gentle_hint() {
    let (mut w, mut mem) = rig();
    let l = draw(&w, 900.0, 700.0);
    press(&mut w, &mut mem, &l, "Start calibration");
    let l = draw(&w, 900.0, 700.0);
    press(&mut w, &mut mem, &l, "Allow");
    mem.push_guided(CalRun {
        phase: CalPhase::Running,
        target: 28,
        line: "Picture 1 of 28 - bring the whole board into view".into(),
        waiting_reason: Some("Waiting for the board: looking again in 3 s".into()),
        seconds_to_next: Some(3),
        since_good_s: Some(24),
        waiting_hint: Some("No board for a while: come closer, add light, hold it flat, no glare".into()),
        ..CalRun::default()
    });
    w.tick(&mut mem, Some(PAIR), 1000);
    let t = texts(&draw(&w, 900.0, 700.0));
    assert!(t.contains("Waiting for the board: looking again in 3 s"), "{t}");
    assert!(t.contains("Last good picture: 24 s ago"), "{t}");
    assert!(t.contains("No board for a while: come closer"), "{t}");
}
