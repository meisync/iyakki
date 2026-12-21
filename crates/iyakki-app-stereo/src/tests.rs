//! The behaviour tests of STEREO as an SDK app, through `Host` over the in-memory ports (the same rules as the core). Synthetic pictures only: no
//! camera was used.

use std::path::Path;
use std::sync::Arc;

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::cameras::{CamInfo, MemCameras};
use iyakki_ui_sdk::canvas::{Image, ImageFormat};
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Phase, UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::{Chrome, Look};
use iyakki_ui_sdk::skin;
use iyakki_ui_sdk::stereo::{CalPhase, CalRun, Frame, GroundMap, Lane, MapLine, MemStereo};

use super::{Page, StereoApp, HELP, ID};

const SIZES: [(&str, u32, u32); 3] = [("phone", 360, 740), ("tablet", 800, 480), ("desktop", 1280, 720)];

fn pic(seq: u64, shade: u8) -> Image {
    Image { format: ImageFormat::Rgba, width: 16, height: 8, seq, data: Arc::new([shade, shade, shade, 255].iter().copied().cycle().take(16 * 8 * 4).collect()) }
}

fn mems() -> (MemCameras, MemStereo) {
    let cams = MemCameras::new(ID);
    cams.add(CamInfo::new("usb:video0", "Stereo Camera"));
    cams.push_solid("usb:video0", 8, 6, [40, 90, 120]);
    let st = MemStereo::new();
    st.add_pair("stereo:video0", "Stereo Camera");
    st.set_frame(Frame { seq: 1, left: pic(1, 90), right: pic(1, 100), depth: pic(1, 200), near_mm: 500.0, far_mm: 20_000.0 });
    st.set_reading(2010.0, 60.0);
    st.set_map(GroundMap {
        ground: true,
        camera_height_m: Some(1.0),
        lines: vec![MapLine { points: vec![(-1.2, 3.0), (-1.2, 12.0)], confidence: 0.9, dashed: false, paint: "white".into(), start_z_m: 3.0, end_z_m: 12.0 }, MapLine { points: vec![(2.3, 3.0), (2.3, 12.0)], confidence: 0.8, dashed: true, paint: "yellow".into(), start_z_m: 3.0, end_z_m: 12.0 }],
        lane: Some(Lane { left_x_m: -1.2, right_x_m: 2.3, width_m: 3.5, camera_offset_m: -0.55, at_z_m: 3.0 }),
        objects: vec![],
        calibrated: false,
        note: "estimate only: the camera is not calibrated yet".into(),
    });
    (cams, st)
}

fn host_look(cams: &MemCameras, st: &MemStereo, w: u32, h: u32, look: Look) -> Host<StereoApp> {
    Host::new(StereoApp::new(Box::new(cams.clone()), Box::new(st.clone())), look, Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

fn host(cams: &MemCameras, st: &MemStereo, w: u32, h: u32) -> Host<StereoApp> {
    host_look(cams, st, w, h, Look::default())
}

fn center_with(l: &DisplayList, prefix: &str) -> (f32, f32) {
    l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { hit.name.starts_with(prefix).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).unwrap_or_else(|| panic!("no control named {prefix}...: {:?}", l.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>()))
}

fn tap(h: &mut Host<StereoApp>, prefix: &str) {
    let l = h.record();
    let (x, y) = center_with(&l, prefix);
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

fn has_text(l: &DisplayList, part: &str) -> bool {
    l.texts().iter().any(|t| t.contains(part))
}

#[test]
fn the_camera_page_comes_first_and_the_stereo_page_waits_for_the_persons_yes() {
    let (cams, st) = mems();
    let mut h = host(&cams, &st, 800, 480);
    h.tick(0);
    assert_eq!(h.app.page(), Page::Camera);
    let l = h.record();
    assert!(has_text(&l, "Stereo Camera"), "{:?}", l.texts());
    // the Stereo page before the yes: the depth is read from nothing the person allowed; the picture area is still drawn from the scripted port, but the
    // app itself pulled nothing from the camera
    tap(&mut h, "Stereo");
    assert_eq!(h.app.page(), Page::Stereo);
    assert_eq!(cams.pulled("usb:video0"), 0, "the app pulled no picture before the yes");
    // back, tick the camera, show, allow
    tap(&mut h, "Camera");
    assert_eq!(h.app.page(), Page::Camera);
    // the only camera of the computer is offered at once: the card waits for the person, nothing is pulled
    assert!(has_text(&h.record(), "wants to show 1 camera: Stereo Camera"), "{:?}", h.record().texts());
    for t in (100..600).step_by(100) {
        h.tick(t);
    }
    assert_eq!(cams.pulled("usb:video0"), 0, "no picture while the card waits");
    tap(&mut h, "Allow");
    for t in (100..1000).step_by(100) {
        h.tick(t);
    }
    assert!(cams.pulled("usb:video0") > 0, "after the yes pictures are pulled");
}

#[test]
fn the_stereo_page_measures_marks_and_reads_the_map_through_the_stereo_port() {
    let (cams, st) = mems();
    let mut h = host(&cams, &st, 800, 480);
    h.tick(0);
    tap(&mut h, "Stereo");
    h.tick(400);
    tap(&mut h, "Measure the centre");
    let l = h.record();
    assert!(has_text(&l, "Distance 2.01 m") && has_text(&l, "0.06 m") && has_text(&l, "estimate only"), "{:?}", l.texts());
    tap(&mut h, "Mark it");
    assert!(has_text(&h.record(), "mark 1 2.01 m"), "{:?}", h.record().texts());
    tap(&mut h, "Map");
    h.tick(2000);
    let l = h.record();
    assert!(has_text(&l, "Lane 3.50 m wide") && has_text(&l, "0.55 m left of its centre"), "{:?}", l.texts());
    assert!(st.calls().iter().any(|c| c == "ground_map") && st.calls().iter().any(|c| c.starts_with("mark")));
}

#[test]
fn a_host_with_no_cameras_and_no_stereo_says_so_in_words() {
    let mut h = Host::new(StereoApp::empty(), Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    h.tick(0);
    tap(&mut h, "Stereo");
    h.tick(300);
    assert!(has_text(&h.record(), "Stereo depth is not available here."), "{:?}", h.record().texts());
}

#[test]
fn esc_goes_back_one_step_and_then_leaves() {
    let (cams, st) = mems();
    let mut h = host(&cams, &st, 800, 480);
    h.tick(0);
    tap(&mut h, "Stereo");
    h.event(&UiEvent::Key(UiKey::Esc));
    assert_eq!(h.app.page(), Page::Camera);
    let mut left = false;
    for _ in 0..3 {
        if h.event(&UiEvent::Key(UiKey::Esc)) == Flow::Back {
            left = true;
            break;
        }
    }
    assert!(left, "Esc steps back and then leaves");
    assert_eq!(h.app.hint(), super::HINT);
    assert!(HELP.len() >= 4 && ID == "stereo");
}

// F-STEREO-12 (written first): the guided calibration in the app: instructions and Print board, ONE start, ONE card, the counter line and Stop,
// the result in words; the core takes the pictures, the app takes none.
#[test]
fn the_calibrate_page_prints_the_board_starts_with_one_card_and_shows_the_counter_and_the_result() {
    let (cams, st) = mems();
    let mut h = host(&cams, &st, 800, 480);
    h.tick(0);
    tap(&mut h, "Calibrate");
    assert_eq!(h.app.page(), Page::Calibrate);
    h.tick(400);
    let l = h.record();
    assert!(has_text(&l, "100 percent") && has_text(&l, "Camera: Stereo Camera"), "{:?}", l.texts());
    tap(&mut h, "Print board");
    assert!(st.calls().iter().any(|c| c == "guided_print stereo-board-7x10-25mm-a4.svg"), "{:?}", st.calls());
    tap(&mut h, "Start calibration");
    assert!(st.calls().iter().any(|c| c == "guided_start stereo:video0 9x6 25 mm 28"), "{:?}", st.calls());
    tap(&mut h, "Allow");
    assert_eq!(st.guided().phase, CalPhase::Running);
    st.push_guided(CalRun { phase: CalPhase::Running, taken: 3, target: 28, line: "Picture 4 of 28 - tilt the board a little up or down".into(), hints: vec!["tilt the board a little up or down".into()], ..CalRun::default() });
    h.tick(1000);
    let l = h.record();
    assert!(has_text(&l, "Picture 4 of 28 - tilt the board a little up or down"));
    // what the camera sees is shown small on the Calibrate page, so a person can see the board is too small (2026-12-19, written first)
    assert!(has_text(&l, "What the camera sees now") && l.ops.iter().filter(|o| matches!(o, Op::Image(..))).count() == 2, "{:?}", l.texts());
    st.push_guided(CalRun { phase: CalPhase::Done, taken: 28, target: 28, line: "Calibrated: baseline 60.1 mm, error 0.42 px - kept for this camera".into(), result: Some("Baseline 60.1 mm between the lenses, focal length 520 px (left) and 521 px (right), error 0.42 px for the pair.".into()), baseline_mm: Some(60.1), focal_px: Some(520.0), error_px: Some(0.42), ..CalRun::default() });
    h.tick(1600);
    let l = h.record();
    assert!(has_text(&l, "Baseline 60.1 mm") && has_text(&l, "kept for this camera"), "{:?}", l.texts());
    assert!(st.calls().iter().all(|c| !c.contains("snapshot")), "the app saves no picture itself");
    h.event(&UiEvent::Key(UiKey::Esc));
    assert_eq!(h.app.page(), Page::Camera, "Esc goes back to the camera page");
}

#[test]
fn no_styling_numbers_in_the_drawing_code() {
    let code = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/lib.rs")).unwrap();
    let bad = iyakki_ui_sdk::lint::style_literals(&code);
    assert!(bad.is_empty(), "src/lib.rs has styling numbers:\n{}", bad.join("\n"));
}

#[test]
fn the_source_keeps_the_sdk_rules_and_the_manifest_names_no_other_iyakki_crate() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let code = std::fs::read_to_string(dir.join("src/lib.rs")).unwrap();
    for bad in ["rgb(", "rgba(", "std::fs", "std::net", "std::process", "iyakki_uikit", "iyakki_agent", "iyakki_shell", "iyakki_tile", "iyakki_core", "\"/proc", "\"/sys", "\"/dev", "[255,", "[0,"] {
        assert!(!code.contains(bad), "src/lib.rs contains `{bad}`");
    }
    let m = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
    let mut in_deps = false;
    for l in m.lines() {
        if l.starts_with('[') {
            in_deps = l.trim() == "[dependencies]";
        } else if in_deps && l.starts_with("iyakki-") {
            assert!(l.starts_with("iyakki-ui-sdk"), "Cargo.toml [dependencies] has `{l}`");
        }
    }
    let manifest = std::fs::read_to_string(dir.join("app.toml")).unwrap();
    assert!(manifest.contains(&format!("id = \"{ID}\"")) && manifest.contains("ports = [\"cameras\", \"stereo\"]"));
}

#[test]
fn the_frames_match_their_golden_files() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    let base = Look::default();
    for (name, w, h) in SIZES {
        for (skin_name, look) in [("classic", skin::compose(&base, &base.theme, Chrome::Classic)), ("material", skin::compose(&base, &base.theme, Chrome::Material))] {
            if skin_name == "material" && name != "tablet" {
                continue;
            }
            let (cams, st) = mems();
            let mut camera_host = host_look(&cams, &st, w, h, look.clone());
            camera_host.tick(0);
            let camera = camera_host.record().to_text();
            let mut depth_host = host_look(&cams, &st, w, h, look.clone());
            depth_host.tick(0);
            tap(&mut depth_host, "Stereo");
            depth_host.tick(400);
            tap(&mut depth_host, "Measure the centre");
            let depth = depth_host.record().to_text();
            let mut map_host = host_look(&cams, &st, w, h, look.clone());
            map_host.tick(0);
            tap(&mut map_host, "Stereo");
            map_host.tick(400);
            tap(&mut map_host, "Map");
            map_host.tick(2000);
            let map = map_host.record().to_text();
            for (kind, got) in [("camera", camera), ("depth", depth), ("map", map)] {
                let file = dir.join(format!("{kind}-{name}-{skin_name}.txt"));
                if std::env::var("IYAKKI_GOLDEN_WRITE").is_ok_and(|v| v == "1") {
                    std::fs::create_dir_all(&dir).unwrap();
                    std::fs::write(&file, &got).unwrap();
                    continue;
                }
                let Ok(want) = std::fs::read_to_string(&file) else {
                    std::fs::create_dir_all(&dir).unwrap();
                    std::fs::write(&file, &got).unwrap();
                    eprintln!("wrote {}: read it and commit it", file.display());
                    continue;
                };
                assert_eq!(got, want, "the {kind} {name} {skin_name} frame changed; delete tests/golden and run once to rewrite, then read the diff");
            }
        }
    }
}
