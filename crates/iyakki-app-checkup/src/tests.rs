//! The behaviour tests of CHECK-UP as an SDK app. Every test of the older tile (`iyakki-tile-checkup`, `src/tests.rs`) is ported one by one onto `Host` and
//! `MemCheckup` (the first block, named after theirs; the one about closing the tile while it records is the app's `end_active`); then what the SDK adds:
//! every control named, inside the pane and 44 high on touch at three sizes and text 1x and 3x on every screen, the source rules, golden frames at three
//! sizes and Material skins, and the shared scroll harness over the list.

use std::path::Path;

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::Role;
use iyakki_ui_sdk::checkup::{CameraShot, MemCheckup};
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Phase, UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;

use super::*;

const SIZES: [(&str, u32, u32); 3] = [("360x740", 360, 740), ("800x480", 800, 480), ("1280x720", 1280, 720)];

fn app(mem: &MemCheckup) -> CheckupApp {
    CheckupApp::new(Box::new(mem.clone()))
}

fn host_look(mem: &MemCheckup, look: Look, w: u32, h: u32) -> Host<CheckupApp> {
    Host::new(app(mem), look, Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

fn host(mem: &MemCheckup, w: u32, h: u32) -> Host<CheckupApp> {
    host_look(mem, Look::default(), w, h)
}

fn center_of(l: &DisplayList, name: &str) -> (f32, f32) {
    l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).unwrap_or_else(|| panic!("no control named {name}: {:?}", names(l)))
}

fn tap(h: &mut Host<CheckupApp>, name: &str) {
    let l = h.record();
    let (x, y) = center_of(&l, name);
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

fn key(h: &mut Host<CheckupApp>, c: char) -> Flow {
    h.event(&UiEvent::Key(UiKey::Char(c)))
}

fn press(h: &mut Host<CheckupApp>, k: UiKey) -> Flow {
    h.event(&UiEvent::Key(k))
}

fn tick(h: &mut Host<CheckupApp>) {
    h.event(&UiEvent::Tick);
}

fn has_text(l: &DisplayList, part: &str) -> bool {
    l.texts().iter().any(|t| t.contains(part))
}

fn has_control(l: &DisplayList, name: &str) -> bool {
    l.a11y().iter().any(|n| n.name == name)
}

fn names(l: &DisplayList) -> Vec<String> {
    l.a11y().into_iter().map(|n| n.name).collect()
}

fn step(id: StepId) -> usize {
    StepId::ALL.iter().position(|i| *i == id).unwrap()
}

/// Start step `id` as the person does: choose it and press Enter.
fn start(h: &mut Host<CheckupApp>, id: StepId) {
    h.app.select(step(id));
    press(h, UiKey::Enter);
}

fn outcomes(a: &CheckupApp) -> Vec<Outcome> {
    a.results().iter().map(|r| r.outcome).collect()
}

fn shot() -> CameraShot {
    CameraShot { heard: CamHeard::Picture { name: "USB Camera".into(), width: 2, height: 2, spread: 80 }, picture: Some((2, 2, vec![200; 16])) }
}

// ---- the tests of the older tile, ported one by one ----

#[test]
fn it_lists_fourteen_steps_not_done_yet_reads_the_machine_once_and_keeps_an_empty_report() {
    let mem = MemCheckup::demo();
    let mut h = host(&mem, 800, 700);
    let l = h.record();
    assert_eq!(h.app.results().len(), 14);
    assert!(outcomes(&h.app).iter().all(|o| *o == Outcome::Pending));
    assert_eq!(mem.calls(), vec!["refresh"], "the machine is read once at the start");
    assert_eq!(mem.report().len(), 14);
    assert!(has_text(&l, "0 passed, 0 failed, 0 skipped, 14 not done yet"), "{:?}", l.texts());
    for id in StepId::ALL {
        assert!(has_control(&l, id.title()) || h.app.selected() != step(id), "{}", id.title());
    }
}

#[test]
fn the_machines_own_steps_are_judged_by_the_port_at_once_and_the_list_moves_on() {
    let mem = MemCheckup::demo();
    let mut h = host(&mem, 800, 700);
    start(&mut h, StepId::Monitor);
    assert_eq!(h.app.results()[step(StepId::Monitor)].outcome, Outcome::Pass);
    assert_eq!(h.app.selected(), step(StepId::Network), "the list opens the next step that is not done");
    assert!(!h.app.is_active());
    start(&mut h, StepId::Network);
    assert_eq!(h.app.results()[step(StepId::Network)].outcome, Outcome::Fail);
    h.app.select(step(StepId::Network));
    let l = h.record();
    assert!(has_control(&l, "Open the network page") && has_control(&l, "Open DOCTOR"), "{:?}", names(&l));
}

#[test]
fn the_screen_step_shows_the_bars_and_y_or_n_decides_with_a_fix_for_a_no() {
    let mem = MemCheckup::demo();
    let mut h = host(&mem, 800, 700);
    start(&mut h, StepId::Display);
    assert!(matches!(h.app.active(), Some(Active::Bars)));
    let l = h.record();
    assert!(has_text(&l, "four colour bars") && has_control(&l, "Yes, I see them"), "{:?}", names(&l));
    key(&mut h, 'n');
    assert_eq!(h.app.results()[0].outcome, Outcome::Fail);
    assert!(!h.app.is_active());
    start(&mut h, StepId::Display);
    key(&mut h, 'y');
    assert_eq!(h.app.results()[0].outcome, Outcome::Pass);
}

#[test]
fn the_touch_step_without_a_touch_screen_is_judged_at_once_and_with_one_it_shows_a_target() {
    let mem = MemCheckup::bare();
    let mut h = host(&mem, 800, 700);
    start(&mut h, StepId::Touch);
    assert_eq!(h.app.results()[step(StepId::Touch)].outcome, Outcome::Skipped, "no touch screen: judged at once");
    let mem = MemCheckup::demo();
    let mut h = host(&mem, 800, 700);
    start(&mut h, StepId::Touch);
    assert!(matches!(h.app.active(), Some(Active::Target)));
    assert!(has_control(&h.record(), "Target"));
    tap(&mut h, "Target");
    assert_eq!(h.app.results()[step(StepId::Touch)].outcome, Outcome::Pass);
}

#[test]
fn the_pointer_step_counts_a_click_on_the_target() {
    let mem = MemCheckup::demo();
    let mut h = host(&mem, 800, 700);
    start(&mut h, StepId::Pointer);
    tap(&mut h, "Target");
    assert!(mem.calls().iter().any(|c| c.contains("Pointer { clicked: true")), "{:?}", mem.calls());
    assert_eq!(h.app.results()[step(StepId::Pointer)].outcome, Outcome::Pass);
    start(&mut h, StepId::Pointer);
    key(&mut h, 'n');
    assert_eq!(h.app.results()[step(StepId::Pointer)].outcome, Outcome::Fail);
}

#[test]
fn the_keyboard_step_counts_different_keys_and_ends_at_three() {
    let mem = MemCheckup::demo();
    let mut h = host(&mem, 800, 700);
    start(&mut h, StepId::Keyboard);
    key(&mut h, 'a');
    key(&mut h, 'a');
    assert!(h.app.is_active(), "the same key twice counts once");
    key(&mut h, 'b');
    assert!(has_text(&h.record(), "2 so far"));
    press(&mut h, UiKey::Left);
    assert!(!h.app.is_active());
    assert_eq!(h.app.results()[step(StepId::Keyboard)].outcome, Outcome::Pass);
    assert!(mem.calls().iter().any(|c| c.contains("Keyboard { keys: 3")), "{:?}", mem.calls());
}

#[test]
fn escape_in_the_keys_step_stops_it_and_a_second_escape_leaves() {
    let mut h = host(&MemCheckup::demo(), 800, 700);
    start(&mut h, StepId::Keyboard);
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay);
    assert!(!h.app.is_active());
    assert_eq!(h.app.results()[step(StepId::Keyboard)].outcome, Outcome::Pending, "stopping is not an answer");
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
}

#[test]
fn the_speaker_step_plays_through_the_port_and_says_a_refusal_in_words() {
    let mem = MemCheckup::demo();
    let mut h = host(&mem, 800, 700);
    start(&mut h, StepId::Speaker);
    assert!(mem.tone_playing() && has_control(&h.record(), "Yes, I heard it"));
    key(&mut h, 'y');
    assert!(!mem.tone_playing(), "the tone stops when the step ends");
    assert_eq!(h.app.results()[step(StepId::Speaker)].outcome, Outcome::Pass);
    mem.set_tone_error(Some("The sound mixer is not running."));
    start(&mut h, StepId::Speaker);
    assert!(has_text(&h.record(), "The tone could not be played: The sound mixer is not running."));
    key(&mut h, 'y');
    assert_eq!(h.app.results()[step(StepId::Speaker)].outcome, Outcome::Fail, "a tone that did not play cannot pass");
}

#[test]
fn the_microphone_step_lights_the_sign_records_and_drops_the_sound() {
    let mem = MemCheckup::demo();
    let mut h = host(&mem, 800, 700);
    start(&mut h, StepId::Microphone);
    assert!(matches!(h.app.active(), Some(Active::Record { .. })));
    assert_eq!(mem.sign_bits(), bits::MICROPHONE, "the sign is lit");
    assert_eq!(mem.audit(), vec![("checkup.microphone".to_string(), String::new())]);
    mem.set_level(0.6);
    tick(&mut h);
    let l = h.record();
    assert!(has_text(&l, "Microphone on") && has_text(&l, "Recording 2 seconds from Built-in microphone"), "{:?}", l.texts());
    assert!(has_control(&l, "Microphone level"));
    mem.finish_mic(MicHeard::Samples(vec![1000, -1000, 900]));
    tick(&mut h);
    assert_eq!(mem.sign_bits(), 0, "the sign goes out");
    assert_eq!(h.app.results()[step(StepId::Microphone)].outcome, Outcome::Pass);
    assert!(!mem.recording(), "nothing is kept");
}

#[test]
fn no_microphone_or_a_failed_start_is_judged_without_a_recording_or_a_sign() {
    let mem = MemCheckup::bare();
    let mut h = host(&mem, 800, 700);
    start(&mut h, StepId::Microphone);
    assert!(!h.app.is_active() && mem.sign_bits() == 0);
    assert_eq!(h.app.results()[step(StepId::Microphone)].outcome, Outcome::Fail);
    mem.set_mic(Err(MicStart::Failed("the recorder did not start".into())));
    start(&mut h, StepId::Microphone);
    assert!(!h.app.is_active() && mem.sign_bits() == 0 && mem.audit().is_empty());
}

#[test]
fn the_sign_click_stops_a_recording_and_nothing_is_kept() {
    let mem = MemCheckup::demo();
    let mut h = host(&mem, 800, 700);
    start(&mut h, StepId::Microphone);
    mem.click_sign();
    tick(&mut h);
    assert!(!h.app.is_active() && mem.sign_bits() == 0 && !mem.recording());
    assert_eq!(h.app.results()[step(StepId::Microphone)].outcome, Outcome::Pending);
    assert!(h.app.message().is_some_and(|(t, ok)| t.contains("Nothing was kept") && *ok));
}

#[test]
fn the_camera_step_takes_one_picture_shows_it_and_drops_it_when_the_person_moves_on() {
    let mem = MemCheckup::demo();
    let mut h = host(&mem, 800, 700);
    start(&mut h, StepId::Camera);
    assert!(matches!(h.app.active(), Some(Active::Grab)) && mem.sign_bits() == bits::CAMERA);
    assert!(has_text(&h.record(), "Camera on"));
    mem.deliver_shot(shot());
    tick(&mut h);
    assert_eq!(h.app.results()[step(StepId::Camera)].outcome, Outcome::Pass);
    assert_eq!(h.app.selected(), step(StepId::Camera), "the camera step stays open: its picture is shown there");
    assert!(h.app.has_preview() && has_control(&h.record(), "Camera picture"));
    assert_eq!(mem.sign_bits(), 0);
    press(&mut h, UiKey::Down);
    assert!(!h.app.has_preview(), "the picture is dropped when the person moves on");
}

#[test]
fn a_picture_that_is_too_short_is_padded_and_an_empty_one_is_not_shown() {
    let mem = MemCheckup::demo();
    let mut h = host(&mem, 800, 700);
    start(&mut h, StepId::Camera);
    mem.deliver_shot(CameraShot { heard: CamHeard::Picture { name: "c".into(), width: 4, height: 4, spread: 9 }, picture: Some((4, 4, vec![7; 10])) });
    tick(&mut h);
    assert!(h.app.has_preview());
    start(&mut h, StepId::Camera);
    mem.deliver_shot(CameraShot { heard: CamHeard::Picture { name: "c".into(), width: 0, height: 0, spread: 0 }, picture: Some((0, 0, vec![])) });
    tick(&mut h);
    assert!(!h.app.has_preview(), "an empty picture is not shown");
    let big = picture(1920, 1080, vec![9; 1920 * 1080 * 4], 1).unwrap();
    assert!(big.data.len() <= iyakki_ui_sdk::canvas::MAX_IMAGE_BYTES && big.check().is_ok(), "a camera frame is cut down to what a display list carries");
}

#[test]
fn closing_the_app_while_it_records_stops_the_recording_and_puts_the_sign_out() {
    let mem = MemCheckup::demo();
    let mut a = app(&mem);
    a.begin(step(StepId::Microphone));
    assert!(mem.sign_bits() != 0 && mem.recording());
    a.end_active();
    assert!(mem.sign_bits() == 0 && !mem.recording());
}

#[test]
fn share_needs_a_result_then_hands_the_report_to_doctor_and_d_opens_doctor() {
    let mem = MemCheckup::demo();
    let mut h = host(&mem, 800, 700);
    key(&mut h, 's');
    assert!(h.app.message().is_some_and(|(t, ok)| t.contains("Nothing has been checked yet") && !*ok));
    assert_eq!(h.app.take_request(), None);
    start(&mut h, StepId::Monitor);
    tap(&mut h, "Share result");
    assert_eq!(h.app.take_request(), Some(("doctor".to_string(), "share".to_string())));
    assert_eq!(mem.report()[step(StepId::Monitor)].outcome, Outcome::Pass, "the report was kept");
    key(&mut h, 'd');
    assert_eq!(h.app.take_request(), Some(("doctor".to_string(), String::new())));
}

#[test]
fn check_again_reads_the_machine_again_and_clears_every_result() {
    let mem = MemCheckup::demo();
    let mut h = host(&mem, 800, 700);
    start(&mut h, StepId::Monitor);
    start(&mut h, StepId::Wifi);
    mem.set_touchscreens(2);
    tap(&mut h, "Check again");
    assert!(outcomes(&h.app).iter().all(|o| *o == Outcome::Pending));
    assert_eq!((h.app.selected(), h.app.touchscreens()), (0, 2));
    assert!(mem.report().iter().all(|r| r.outcome == Outcome::Pending));
}

#[test]
fn skip_ends_the_chosen_step_as_skipped() {
    let mem = MemCheckup::demo();
    let mut h = host(&mem, 800, 700);
    h.app.select(step(StepId::Speaker));
    key(&mut h, 'k');
    assert_eq!(h.app.results()[step(StepId::Speaker)].outcome, Outcome::Skipped);
}

#[test]
fn every_finished_step_keeps_the_newest_report_with_the_port() {
    let mem = MemCheckup::demo();
    let mut h = host(&mem, 800, 700);
    start(&mut h, StepId::Monitor);
    assert_eq!(mem.report().iter().filter(|r| r.outcome == Outcome::Pass).count(), 1);
    start(&mut h, StepId::Wifi);
    assert_eq!(mem.report().iter().filter(|r| r.outcome == Outcome::Pass).count(), 2);
}

#[test]
fn a_fix_opens_the_settings_page_and_is_audited() {
    let mem = MemCheckup::demo();
    let mut h = host(&mem, 800, 700);
    start(&mut h, StepId::Network);
    h.app.select(step(StepId::Network));
    tap(&mut h, "Open the network page");
    assert_eq!(h.app.take_request(), Some(("settings".to_string(), "tab:network".to_string())));
    assert_eq!(mem.audit(), vec![("checkup.fix".to_string(), "network".to_string())]);
}

// ---- what the SDK version adds ----

#[test]
fn the_camera_and_microphone_never_start_without_a_press() {
    let mem = MemCheckup::demo();
    let mut h = host(&mem, 1280, 900);
    for _ in 0..40 {
        tick(&mut h);
    }
    press(&mut h, UiKey::Down);
    tap(&mut h, "Check again");
    assert!(!mem.calls().iter().any(|c| c.starts_with("mic_") || c.starts_with("camera_") || c.starts_with("tone_")), "{:?}", mem.calls());
}

#[test]
fn clicking_a_row_opens_it_and_up_down_move_and_keep_it_in_view() {
    let mem = MemCheckup::demo();
    let mut h = host(&mem, 800, 300);
    tap(&mut h, "Touch screen");
    assert_eq!(h.app.selected(), step(StepId::Touch));
    for _ in 0..20 {
        press(&mut h, UiKey::Down);
    }
    assert_eq!(h.app.selected(), 13, "stops at the last");
    let l = h.record();
    assert!(has_control(&l, "USB devices"), "the chosen row is scrolled into view: {:?}", names(&l));
}

#[test]
fn id_title_hint_and_help_are_the_apps_own_words() {
    let mut a = app(&MemCheckup::demo());
    assert_eq!((a.id(), a.title().as_str()), ("checkup", "Check-up"));
    assert_eq!(a.hint(), HINT);
    a.begin(step(StepId::Display));
    assert_eq!(a.hint(), "y yes · n no · Esc stop");
    assert_eq!(a.help().len(), HELP.len());
}

#[test]
fn every_control_is_named_inside_the_pane_and_big_enough_at_every_size_and_text_size_on_every_screen() {
    for (_, w, hh) in SIZES {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                for screen in ["list", "bars", "target", "keys", "tone", "record", "grab", "preview", "failed"] {
                    let mem = MemCheckup::demo();
                    let mut h = host(&mem, w, hh);
                    h.touch = touch;
                    h.text_scale = scale;
                    match screen {
                        "bars" => start(&mut h, StepId::Display),
                        "target" => start(&mut h, StepId::Pointer),
                        "keys" => start(&mut h, StepId::Keyboard),
                        "tone" => start(&mut h, StepId::Speaker),
                        "record" => start(&mut h, StepId::Microphone),
                        "grab" => start(&mut h, StepId::Camera),
                        "preview" => {
                            start(&mut h, StepId::Camera);
                            mem.deliver_shot(shot());
                            tick(&mut h);
                        }
                        "failed" => {
                            start(&mut h, StepId::Network);
                            h.app.select(step(StepId::Network));
                        }
                        _ => {}
                    }
                    let l = h.record();
                    for n in l.a11y() {
                        assert!(!n.name.is_empty(), "a control has no name at {screen} {w}x{hh}, text x{scale}");
                        assert!(n.rect.x >= -0.5 && n.rect.y >= -0.5 && n.rect.x + n.rect.w <= w as f32 + 0.5 && n.rect.y + n.rect.h <= hh as f32 + 0.5, "`{}` leaves the pane at {screen} {w}x{hh}, text x{scale}: {:?}", n.name, n.rect);
                        if touch && matches!(n.role, Role::Button | Role::ListItem) && n.name != "Scroll bar" {
                            assert!(n.rect.h >= 44.0 - 0.5, "`{}` is {} high on touch at {screen} {w}x{hh}, text x{scale}", n.name, n.rect.h);
                        }
                    }
                }
            }
        }
    }
}

// ---- source rules and golden frames ----

#[test]
fn no_styling_numbers_in_the_drawing_code() {
    let code = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/lib.rs")).unwrap();
    let bad = iyakki_ui_sdk::lint::style_literals(&code);
    assert!(bad.is_empty(), "src/lib.rs has styling numbers; use m.size(TypeRole::..), m.gap(Space::..), m.radius(Radius::..), m.line(Line::..):\n{}", bad.join("\n"));
}

#[test]
fn the_source_keeps_the_sdk_rules_and_the_manifest_names_no_other_iyakki_crate() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let code = std::fs::read_to_string(dir.join("src/lib.rs")).unwrap();
    for bad in ["rgb(", "rgba(", "Color::new(", "std::fs", "std::net", "std::process", "std::thread", "iyakki_uikit", "iyakki_agent", "iyakki_shell", "iyakki_tile", "\"/proc", "\"/sys", "\"/dev"] {
        assert!(!code.contains(bad), "src/lib.rs contains `{bad}`: colours come from cx.colors(), the machine only through a port");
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
    assert!(manifest.contains(&format!("id = \"{ID}\"")) && manifest.contains("ports = [\"checkup\"]"));
}

fn golden(dir: &Path, kind: &str, name: &str, got: &str) {
    let file = dir.join(format!("{kind}-{name}.txt"));
    if std::env::var("IYAKKI_GOLDEN_WRITE").is_ok_and(|v| v == "1") {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(&file, got).unwrap();
        return;
    }
    let Ok(want) = std::fs::read_to_string(&file) else {
        // the first run makes the golden file; read it and commit it (a later run compares against it)
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(&file, got).unwrap();
        eprintln!("wrote {}: read it and commit it", file.display());
        return;
    };
    assert_eq!(got, want, "the {kind} {name} frame changed; if you meant it, delete tests/golden and run the tests once, then read the diff");
}

fn screens(mem: &MemCheckup, look: Look, w: u32, hh: u32) -> Vec<(&'static str, DisplayList)> {
    let mut out = Vec::new();
    out.push(("list", host_look(mem, look.clone(), w, hh).record()));
    let mut h = host_look(mem, look.clone(), w, hh);
    start(&mut h, StepId::Display);
    out.push(("bars", h.record()));
    let mut h = host_look(mem, look.clone(), w, hh);
    start(&mut h, StepId::Network);
    h.app.select(step(StepId::Network));
    out.push(("failed", h.record()));
    let mut h = host_look(mem, look, w, hh);
    start(&mut h, StepId::Microphone);
    out.push(("record", h.record()));
    out
}

#[test]
fn the_frames_match_their_golden_files() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for (name, w, hh) in SIZES {
        for (kind, l) in screens(&MemCheckup::demo(), Look::default(), w, hh) {
            golden(&dir, kind, name, &l.to_text());
        }
    }
}

#[test]
fn the_material_skins_draw_the_same_screens_from_their_own_tokens() {
    use iyakki_ui_sdk::skins::{shipped, MATERIAL_FLAVOURS};
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for key_name in ["material-light", "material-dark"] {
        assert!(MATERIAL_FLAVOURS.contains(&key_name));
        let look = shipped().into_iter().find(|(k, _)| k == key_name).unwrap().1.unwrap_or_else(|p| panic!("{p:?}")).look;
        let got = screens(&MemCheckup::demo(), look, 800, 480);
        let classic = screens(&MemCheckup::demo(), Look::default(), 800, 480);
        for ((kind, f), (_, c)) in got.iter().zip(classic.iter()) {
            if *kind == "list" || *kind == "failed" {
                golden(&dir, &format!("{kind}-{key_name}"), "800x480", &f.to_text());
            }
            assert_ne!(c.to_text(), f.to_text(), "{key_name} {kind}: the skin changes how the page is drawn");
            assert!(has_control(f, "Check again"), "{key_name} {kind}");
        }
    }
}

// ---- the shared scroll harness (F-SDK-870): the list of steps

#[test]
fn the_list_of_steps_scrolls_by_wheel_trackpad_keys_and_a_finger() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let mut h = host(&MemCheckup::demo(), 800, 300);
    let l = h.record();
    let (x, y) = center_of(&l, "Touch screen");
    let s = check(&mut h, &Probe::new("the steps", Rect::new(0.0, l.height * 0.4, l.width, l.height * 0.6)).at(x, y)).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
}

// ---- the chat tools (F-SDK-982)
#[test]
fn every_checkup_tool_that_changes_something_asks_and_the_read_does_not() {
    let specs = tool_specs();
    assert_eq!(specs.len(), 7);
    for t in &specs {
        assert_eq!(t.ask, t.name != "checkup_status", "{}", t.name);
    }
}

#[test]
fn the_checkup_tools_run_a_machine_step_and_report_what_the_screen_would() {
    let mem = MemCheckup::demo();
    let mut a = app(&mem);
    let st = a.run_tool("checkup_status", "{}").unwrap();
    assert!(st.starts_with("0 passed, 0 failed, 0 skipped, 14 not done yet") && st.contains("network: not done yet"), "{st}");
    let r = a.run_tool("checkup_run_step", "{\"step\":\"network\"}").unwrap();
    assert!(r.starts_with("network: fail \u{2013} The adapter has no link.") && r.contains("Plug in the cable"), "{r}");
    assert!(a.run_tool("checkup_run_step", "{\"step\":\"wifi\"}").unwrap().starts_with("wifi: pass"));
    assert!(a.run_tool("checkup_run_step", "{\"step\":\"flying\"}").unwrap_err().contains("The steps are: display"));
    assert_eq!(mem.report().iter().filter(|r| r.outcome == Outcome::Pass).count(), 1);
}

#[test]
fn a_tool_starts_the_microphone_with_the_sign_and_stop_keeps_nothing() {
    let mem = MemCheckup::demo();
    let mut a = app(&mem);
    assert_eq!(a.run_tool("checkup_stop", "{}").unwrap_err(), "Nothing is running.");
    assert!(a.run_tool("checkup_run_step", "{\"step\":\"microphone\"}").unwrap().starts_with("Started microphone"));
    assert!(mem.recording() && mem.sign_bits() != 0);
    assert_eq!(mem.audit(), vec![("checkup.microphone".to_string(), String::new())]);
    assert!(a.run_tool("checkup_run_step", "{\"step\":\"camera\"}").unwrap_err().contains("A step is running"));
    assert_eq!(a.run_tool("checkup_stop", "{}").unwrap(), "Stopped. Nothing was kept.");
    assert!(!mem.recording() && mem.sign_bits() == 0);
}

#[test]
fn skip_fix_again_and_share_go_through_the_buttons_functions() {
    let mem = MemCheckup::demo();
    let mut a = app(&mem);
    assert!(a.run_tool("checkup_share", "{}").unwrap_err().contains("Nothing has been checked yet"));
    assert!(a.run_tool("checkup_skip_step", "{\"step\":\"display\"}").unwrap().starts_with("display: skipped"));
    assert!(a.run_tool("checkup_fix", "{\"step\":\"network\"}").unwrap_err().contains("has no fix button"));
    a.run_tool("checkup_run_step", "{\"step\":\"network\"}").unwrap();
    assert_eq!(a.run_tool("checkup_fix", "{\"step\":\"network\"}").unwrap(), "Open the network page: opened.");
    assert_eq!(mem.audit(), vec![("checkup.fix".to_string(), "network".to_string())]);
    assert_eq!(UiApp::take_request(&mut a), Some(("settings".to_string(), "tab:network".to_string())));
    assert!(a.run_tool("checkup_share", "{}").unwrap().contains("diagnostics preview"));
    assert_eq!(UiApp::take_request(&mut a), Some(("doctor".to_string(), "share".to_string())));
    assert!(a.run_tool("checkup_again", "{}").unwrap().contains("14 not done yet"));
    assert!(a.run_tool("nothing", "{}").is_err());
}

/// F-SDK-7487 (F-SDK-284): the keyboard walk reaches every button of CHECK-UP's first screen and Enter presses the focused one as a tap does. CHECK-UP uses
/// no Tab; its Enter answers or starts the step when no control is focused, and the walk only takes Enter after Tab put the ring on a button. Added with
/// the `wants_walk` line in `lib.rs`; remove both together.
#[test]
fn the_keyboard_walk_reaches_every_button_and_enter_presses_the_focused_one() {
    let mem = MemCheckup::demo();
    let mut h = host(&mem, 800, 700);
    let names: Vec<String> = h.record().a11y().into_iter().filter(|n| matches!(n.role, Role::Button | Role::Tab) && n.name != "Dismiss message").map(|n| n.name).collect();
    assert!(!names.is_empty(), "the screen has buttons");
    let mut seen: Vec<String> = Vec::new();
    for _ in 0..names.len() * 2 + 2 {
        h.event(&UiEvent::Key(UiKey::Tab));
        if let Some(n) = h.walk_name() {
            seen.push(n);
        }
    }
    for n in &names {
        assert!(seen.contains(n), "the walk never reached `{n}`; it visited {seen:?}");
    }
    // Enter presses the focused control exactly as the tap on the same name does
    let first = seen[0].clone();
    let mem_a = MemCheckup::demo();
    let mut a = host(&mem_a, 800, 700);
    a.record();
    a.event(&UiEvent::Key(UiKey::Tab));
    assert_eq!(a.walk_name().as_deref(), Some(first.as_str()));
    a.event(&UiEvent::Key(UiKey::Enter));
    let mem_b = MemCheckup::demo();
    let mut b = host(&mem_b, 800, 700);
    tap(&mut b, &first);
    assert_eq!(mem_a.calls(), mem_b.calls(), "Enter on `{first}` does what a tap on it does");
}

// F-SDK-7487, test-phase 2026-12-04 (lane test-sdk3): the walk back with Shift+Tab (wraps to the last control), Esc and a pointer press take the
// ring away, and a screen with the ring on still answers its own keys. To remove: delete this test with the `wants_walk` line.
#[test]
fn shift_tab_walks_back_and_wraps_and_escape_and_a_press_take_the_ring_away() {
    let mut h = host(&MemCheckup::demo(), 800, 700);
    h.record();
    h.event(&UiEvent::Key(UiKey::Tab));
    let first = h.walk_name().expect("Tab puts the ring on the first control");
    h.event(&UiEvent::KeyMod(UiKey::Tab, iyakki_ui_sdk::event::Mods::SHIFT));
    let last = h.walk_name().expect("Shift+Tab from the first control wraps to the last");
    h.event(&UiEvent::Key(UiKey::Tab));
    assert_eq!(h.walk_name().as_deref(), Some(first.as_str()), "Tab from the last control wraps to the first again");
    h.event(&UiEvent::KeyMod(UiKey::Tab, iyakki_ui_sdk::event::Mods::SHIFT));
    assert_eq!(h.walk_name().as_deref(), Some(last.as_str()), "and Shift+Tab undoes it");
    h.event(&UiEvent::Key(UiKey::Esc));
    assert_eq!(h.walk_name(), None, "Esc takes the ring away");
    h.event(&UiEvent::Key(UiKey::Tab));
    assert!(h.walk_name().is_some());
    h.mouse(1.0, 1.0, Phase::Down, 0);
    h.mouse(1.0, 1.0, Phase::Up, 40);
    assert_eq!(h.walk_name(), None, "a press with the pointer ends the keyboard walk");
}
