use crate::canvas::{Image, ImageFormat};
use crate::event::Gesture;
use crate::geom::Rect;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::look::Look;
use crate::size::Metrics;
use crate::stereo::*;
use crate::stereoview::*;
use std::sync::Arc;

const BASE: u32 = 700;

fn pic(seq: u64, shade: u8) -> Image {
    Image { format: ImageFormat::Rgba, width: 16, height: 8, seq, data: Arc::new([shade, shade, shade, 255].iter().copied().cycle().take(16 * 8 * 4).collect()) }
}

fn rig() -> (StereoView, MemStereo) {
    let mem = MemStereo::new();
    mem.add_pair("stereo:video0", "Stereo Camera");
    mem.set_frame(Frame { seq: 1, left: pic(1, 90), right: pic(1, 100), depth: pic(1, 200), near_mm: 500.0, far_mm: 20_000.0 });
    mem.set_reading(2010.0, 60.0);
    (StereoView::new(Box::new(mem.clone()), BASE), mem)
}

fn draw(v: &mut StereoView, w: f32, h: f32, touch: bool, scale: f32) -> DisplayList {
    let th = Look::default().theme;
    let m = Metrics::new(w, h, 1.0, scale, touch);
    let mut c = ListCanvas::new(w, h);
    v.draw(&mut c, &th, &m, Rect::new(0.0, 0.0, w, h));
    c.finish()
}

fn action_named(l: &DisplayList, name: &str) -> u32 {
    l.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { h.name.starts_with(name).then_some(h.action) } else { None }).unwrap_or_else(|| panic!("no control {name}: {:?}", l.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>()))
}

fn texts(l: &DisplayList) -> String {
    l.texts().join(" | ")
}

fn images(l: &DisplayList) -> usize {
    l.ops.iter().filter(|o| matches!(o, Op::Image(..))).count()
}

fn lines(l: &DisplayList) -> usize {
    l.ops.iter().filter(|o| matches!(o, Op::Line { .. })).count()
}

/// Tick until the first picture is there and draw once so the picture rectangle is known.
fn live(v: &mut StereoView) -> DisplayList {
    v.tick(0);
    v.tick(300);
    draw(v, 800.0, 600.0, false, 1.0)
}

fn tap_in_picture(v: &mut StereoView, fx: f32, fy: f32) -> bool {
    let l = draw(v, 800.0, 600.0, false, 1.0);
    let r = l.ops.iter().find_map(|o| if let Op::Image(r, _) = o { Some(*r) } else { None }).expect("a picture is drawn");
    v.gesture(&Gesture::Tap { x: r.x + fx * r.w, y: r.y + fy * r.h })
}

#[test]
fn without_a_stereo_camera_the_view_says_so_and_offers_refresh_and_a_host_without_stereo_says_its_sentence() {
    let mut v = StereoView::new(Box::new(MemStereo::new()), BASE);
    v.tick(0);
    let l = draw(&mut v, 800.0, 480.0, false, 1.0);
    assert!(texts(&l).contains("No stereo camera found."), "{}", texts(&l));
    action_named(&l, "Refresh");
    let mut n = StereoView::new(Box::new(NoStereo), BASE);
    n.tick(0);
    assert!(texts(&draw(&mut n, 800.0, 480.0, false, 1.0)).contains("Stereo depth is not available here."));
}

#[test]
fn the_picture_is_drawn_the_modes_switch_and_a_closed_camera_shows_the_ports_sentence() {
    let (mut v, mem) = rig();
    let l = live(&mut v);
    assert_eq!(images(&l), 1);
    action_named(&l, "Picture");
    for (name, _) in [("Left", 0), ("Right", 1), ("Depth", 2)] {
        assert!(v.action(action_named(&l, name)));
    }
    mem.set_open(false);
    v.tick(900);
    let l = draw(&mut v, 800.0, 480.0, false, 1.0);
    assert!(texts(&l).contains("open the camera and allow it"), "{}", texts(&l));
    assert_eq!(images(&l), 0, "no picture without the person's camera");
    assert!(!v.owns(BASE - 1) && v.owns(BASE) && !v.owns(BASE + ACTIONS));
}

#[test]
fn two_taps_on_the_picture_measure_a_box_with_its_error_and_the_estimate_sentence() {
    let (mut v, mem) = rig();
    live(&mut v);
    assert!(tap_in_picture(&mut v, 0.2, 0.2), "the first corner");
    assert!(v.reading().is_none() && v.bbox().is_none());
    assert!(texts(&draw(&mut v, 800.0, 600.0, false, 1.0)).contains("opposite corner"));
    assert!(tap_in_picture(&mut v, 0.6, 0.7));
    let b = v.bbox().unwrap();
    assert!((b[0] - 0.2).abs() < 0.02 && (b[3] - 0.7).abs() < 0.02, "{b:?}");
    let t = texts(&draw(&mut v, 800.0, 600.0, false, 1.0));
    assert!(t.contains("2.01 m") && t.contains("0.06 m") && t.contains("estimate only"), "{t}");
    assert!(mem.calls().iter().any(|c| c == "distance_in"));
    // a tap outside the picture, or a gesture that is not a tap, is not ours
    assert!(!v.gesture(&Gesture::Tap { x: 1.0, y: 1.0 }));
    assert!(!v.gesture(&Gesture::Drag { dx: 1.0, dy: 1.0 }));
    // a box that is too small is refused in words
    v.action(BASE + 9);
    tap_in_picture(&mut v, 0.5, 0.5);
    tap_in_picture(&mut v, 0.5, 0.5);
    assert!(v.error().unwrap().contains("too small"));
}

#[test]
fn a_mark_keeps_its_label_and_distance_shows_in_the_list_is_removable_and_limited() {
    let (mut v, mem) = rig();
    let l = live(&mut v);
    // mark with no box: a sentence, nothing sent
    v.action(action_named(&l, "Mark it"));
    assert!(v.error().unwrap().contains("Tap two corners"));
    assert!(!mem.calls().iter().any(|c| c.starts_with("mark")));
    v.action(action_named(&l, "Measure the centre"));
    assert!(v.reading().is_some());
    let l = draw(&mut v, 800.0, 600.0, false, 1.0);
    v.action(action_named(&l, "Mark it"));
    assert_eq!(v.marks().len(), 1);
    assert!(v.note().unwrap().contains("mark 1 2.01 m"), "{:?}", v.note());
    let l = draw(&mut v, 800.0, 600.0, false, 1.0);
    assert!(texts(&l).contains("mark 1 2.01 m \u{00B1} 0.06 m"), "{}", texts(&l));
    // remove by its named control
    v.action(action_named(&l, "Remove mark mark 1"));
    assert!(v.marks().is_empty());
    // the port's limit is shown as the port says it
    for _ in 0..MAX_MARKS {
        v.action(BASE + 7);
    }
    v.action(BASE + 7);
    assert!(v.error().unwrap().contains("most for one pair"), "{:?}", v.error());
    // Find objects replaces the automatic ones and says how many
    v.action(BASE + 8);
    assert!(v.note().unwrap().contains("Found 1 object"), "{:?}", v.note());
}

#[test]
fn a_box_with_no_depth_is_the_ports_sentence_not_a_number() {
    let (mut v, mem) = rig();
    live(&mut v);
    // a port with no reading: the core's refusal
    let mem2 = MemStereo::new();
    mem2.add_pair("stereo:video0", "Stereo Camera");
    mem2.set_frame(Frame { seq: 1, left: pic(1, 1), right: pic(1, 1), depth: pic(1, 1), near_mm: 500.0, far_mm: 20_000.0 });
    let mut w = StereoView::new(Box::new(mem2), BASE);
    live(&mut w);
    w.action(BASE + 6);
    assert!(w.error().unwrap().contains("percent of the marked box"), "{:?}", w.error());
    assert!(w.reading().is_none());
    let _ = (&mut v, mem);
}

fn road_map() -> GroundMap {
    GroundMap {
        ground: true,
        camera_height_m: Some(1.0),
        lines: vec![
            MapLine { points: vec![(-1.2, 3.0), (-1.2, 12.0)], confidence: 0.9, dashed: false, paint: "white".into(), start_z_m: 3.0, end_z_m: 12.0 },
            MapLine { points: vec![(2.3, 3.0), (2.3, 6.0), (2.3, 9.0), (2.4, 12.0)], confidence: 0.8, dashed: true, paint: "yellow".into(), start_z_m: 3.0, end_z_m: 12.0 },
        ],
        lane: Some(Lane { left_x_m: -1.2, right_x_m: 2.3, width_m: 3.5, camera_offset_m: -0.55, at_z_m: 3.0 }),
        objects: vec![MapObject { label: "cone".into(), x_m: 0.5, z_m: 6.0, distance_mm: 6000.0 }],
        calibrated: false,
        note: ESTIMATE.into(),
    }
}

#[test]
fn the_map_tab_draws_the_lines_the_camera_the_objects_and_says_the_lane_and_the_estimate() {
    let (mut v, mem) = rig();
    let l = live(&mut v);
    mem.set_map(road_map());
    v.action(action_named(&l, "Map"));
    v.tick(2000);
    let l = draw(&mut v, 800.0, 600.0, false, 1.0);
    let t = texts(&l);
    assert!(t.contains("Lane 3.50 m wide") && t.contains("0.55 m left of its centre") && t.contains("estimate only"), "{t}");
    assert!(t.contains("cone 6.0 m"), "{t}");
    assert!(lines(&l) >= 6, "grid, lines and the camera: {}", lines(&l));
    assert_eq!(images(&l), 0, "the map is drawn, not a picture");
}

#[test]
fn the_map_says_when_there_are_no_lines_no_lane_or_no_ground_and_never_draws_one() {
    let (mut v, mem) = rig();
    let l = live(&mut v);
    v.action(action_named(&l, "Map"));
    mem.set_map(GroundMap { ground: true, camera_height_m: Some(1.0), lines: vec![], lane: None, objects: vec![], calibrated: true, note: "no lines found on the ground".into() });
    v.tick(2000);
    assert!(texts(&draw(&mut v, 800.0, 600.0, false, 1.0)).contains("No lines found on the ground."));
    let mut one = road_map();
    one.lines.truncate(1);
    one.lane = None;
    mem.set_map(one);
    v.tick(4000);
    assert!(texts(&draw(&mut v, 800.0, 600.0, false, 1.0)).contains("No lane: a line is needed on each side."));
    mem.set_map(GroundMap { ground: false, camera_height_m: None, lines: vec![], lane: None, objects: vec![], calibrated: false, note: "no ground plane was found in view".into() });
    v.tick(6000);
    let t = texts(&draw(&mut v, 800.0, 600.0, false, 1.0));
    assert!(t.contains("No map.") && t.contains("no ground plane"), "{t}");
}

#[test]
fn setup_shows_the_calibration_steps_it_and_calibrates_with_a_known_object_and_resets() {
    let (mut v, mem) = rig();
    let l = live(&mut v);
    v.action(action_named(&l, "Setup"));
    let l = draw(&mut v, 800.0, 600.0, false, 1.0);
    let t = texts(&l);
    assert!(t.contains("Field of view 70 degrees") && t.contains("baseline 60 mm") && t.contains("estimate only"), "{t}");
    v.action(action_named(&l, "Baseline +5"));
    assert!(texts(&draw(&mut v, 800.0, 600.0, false, 1.0)).contains("baseline 65 mm") && texts(&draw(&mut v, 800.0, 600.0, false, 1.0)).contains("Calibrated by you"));
    v.action(action_named(&l, "Baseline -5"));
    v.action(action_named(&l, "Field of view +5"));
    assert!(texts(&draw(&mut v, 800.0, 600.0, false, 1.0)).contains("Field of view 75"));
    // a known object needs a box first
    v.action(action_named(&l, "Calibrate with the box"));
    assert!(v.error().unwrap().contains("Measure a box"));
    v.action(BASE + 6);
    v.action(action_named(&l, "Known distance +0.5"));
    assert_eq!(v.known_mm(), 1500.0);
    v.action(action_named(&l, "Calibrate with the box"));
    assert!(v.note().unwrap().contains("1.50 m"), "{:?}", v.note());
    let t = texts(&draw(&mut v, 800.0, 600.0, false, 1.0));
    assert!(t.contains("Focal length") && t.contains("Calibrated by you"), "{t}");
    // the field of view cannot be stepped once the focal length is in pixels
    v.action(action_named(&l, "Field of view +5"));
    assert!(v.error().unwrap().contains("reset"), "{:?}", v.error());
    v.action(action_named(&l, "Reset to default"));
    assert!(texts(&draw(&mut v, 800.0, 600.0, false, 1.0)).contains("estimate only"));
    assert!(mem.calls().iter().filter(|c| *c == "set_calibration").count() >= 3);
    // the port's refusal is shown
    for _ in 0..500 {
        v.action(action_named(&l, "Baseline +5"));
    }
    assert!(v.error().unwrap().contains("1 to 2000 mm"), "{:?}", v.error());
}

#[test]
fn every_tab_stays_inside_its_rectangle_with_named_targets_at_every_size_and_text_size() {
    for (w, h, touch) in [(360.0f32, 740.0f32, true), (800.0, 480.0, false), (1280.0, 720.0, false)] {
        for scale in [1.0f32, 3.0] {
            let area = Rect::new(0.0, 0.0, w, h);
            let check = |l: &DisplayList, what: &str| {
                for node in l.a11y() {
                    assert!(!node.name.trim().is_empty(), "{what}: a control without a name");
                    let r = node.rect;
                    assert!(r.x >= -0.5 && r.y >= -0.5 && r.right() <= area.right() + 0.5 && r.bottom() <= area.bottom() + 0.5, "{what} at {w}x{h} {scale}x: {} sits outside: {r:?}", node.name);
                    if touch && node.role == crate::canvas::Role::Button {
                        assert!(r.h >= 44.0 - 0.5, "{what} at {w}x{h} {scale}x: {} is {} high", node.name, r.h);
                    }
                }
                for o in &l.ops {
                    if let Op::Image(r, _) = o {
                        assert!(r.x >= -0.5 && r.right() <= w + 0.5 && r.bottom() <= h + 0.5, "{what}: a picture outside");
                    }
                }
            };
            let (mut v, mem) = rig();
            mem.set_map(road_map());
            check(&draw(&mut v, w, h, touch, scale), "before the first tick");
            v.tick(0);
            v.tick(300);
            check(&draw(&mut v, w, h, touch, scale), "depth");
            v.action(BASE + 6);
            v.action(BASE + 7);
            v.action(BASE + 7);
            check(&draw(&mut v, w, h, touch, scale), "depth with marks");
            v.action(BASE + 1);
            v.tick(2000);
            check(&draw(&mut v, w, h, touch, scale), "map");
            v.action(BASE + 2);
            check(&draw(&mut v, w, h, touch, scale), "setup");
            mem.set_open(false);
            v.action(BASE);
            v.tick(4000);
            check(&draw(&mut v, w, h, touch, scale), "camera closed");
        }
    }
}

#[test]
fn the_view_uses_the_theme_and_metrics_only() {
    let src = include_str!("stereoview.rs");
    for bad in ["std::fs", "std::net", "std::process", "/proc", "/sys/", "/dev/", "iyakki_agent", "iyakki_core"] {
        assert!(!src.contains(bad), "machine access: {bad}");
    }
}

#[test]
fn at_a_phone_size_with_big_text_the_rest_of_a_tab_is_one_wheel_step_away_and_nothing_is_cut_in_half() {
    let (mut v, _) = rig();
    v.tick(0);
    v.tick(300);
    v.action(BASE + 2);
    let l = draw(&mut v, 360.0, 740.0, true, 3.0);
    assert!(texts(&l).contains("Scroll for more."), "{}", texts(&l));
    assert!(!l.a11y().iter().any(|n| n.name.starts_with("Reset to default")), "the last control is not drawn half");
    let mut guard = 0;
    while !draw(&mut v, 360.0, 740.0, true, 3.0).a11y().iter().any(|n| n.name.starts_with("Reset to default")) {
        assert!(v.wheel(-1), "the wheel moves while there is more");
        guard += 1;
        assert!(guard < 10);
    }
    assert!(v.wheel(5), "and back up");
    assert!(!v.wheel(1), "at the top there is nothing above");
}
