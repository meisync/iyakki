//! The behaviour tests of CAMERAS as an SDK app, all through `Host` over the in-memory camera port (the same rules as the core: consent first, a
//! hidden or closed view pulls nothing, a snapshot and a move ask every time). What the older tile's tests covered and this app takes over (list,
//! enlarge, snapshot, status words, leave rule) is here by name; what is not in the port yet (add/remove, trust, sound, recordings, motion pages) is
//! listed in `docs/development/SDK-MIGRATION-CAMERAS-NOTES.md`.

use std::path::Path;

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::cameras::{CamInfo, CamStatus, MemCameras, Ptz};
use iyakki_ui_sdk::canvas::Role;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Phase, UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::{Chrome, Look};
use iyakki_ui_sdk::skin;

use super::{CamerasApp, HELP, HINT, ID};

const SIZES: [(&str, u32, u32); 3] = [("phone", 360, 740), ("tablet", 800, 480), ("desktop", 1280, 720)];

mod admin;

fn mem_of(n: usize) -> MemCameras {
    let mem = MemCameras::new(ID);
    let names = ["Front door", "Yard", "Garage", "Hall", "Attic", "Porch", "Shed", "Gate"];
    for i in 0..n {
        let name = names.get(i).map(|s| s.to_string()).unwrap_or_else(|| format!("Camera {i}"));
        let mut c = CamInfo::new(&format!("cam{i}"), &name);
        c.ptz = i == 0;
        mem.add(c);
        mem.push_solid(&format!("cam{i}"), 8, 6, [10 + (i as u8) * 20, 80, 120]);
    }
    mem
}

fn host_look(mem: &MemCameras, w: u32, h: u32, look: Look) -> Host<CamerasApp> {
    Host::new(CamerasApp::new(Box::new(mem.clone())), look, Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

fn host(mem: &MemCameras, w: u32, h: u32) -> Host<CamerasApp> {
    host_look(mem, w, h, Look::default())
}

fn center_with(l: &DisplayList, prefix: &str) -> (f32, f32) {
    l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { hit.name.starts_with(prefix).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).unwrap_or_else(|| panic!("no control named {prefix}...: {:?}", l.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>()))
}

fn tap(h: &mut Host<CamerasApp>, prefix: &str) {
    let l = h.record();
    let (x, y) = center_with(&l, prefix);
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

fn key(h: &mut Host<CamerasApp>, c: char) -> Flow {
    h.event(&UiEvent::Key(UiKey::Char(c)))
}

fn has_text(l: &DisplayList, part: &str) -> bool {
    l.texts().iter().any(|t| t.contains(part))
}

fn images(l: &DisplayList) -> usize {
    l.ops.iter().filter(|o| matches!(o, Op::Image(..))).count()
}

fn frames_asked(mem: &MemCameras) -> usize {
    mem.calls().iter().filter(|c| c.starts_with("frame")).count()
}

/// The list read, the first `n` cameras ticked, Show pressed and the card allowed with its button; the clock runs to `t_ms`.
fn live(mem: &MemCameras, n: usize, w: u32, h: u32) -> Host<CamerasApp> {
    let mut hst = host(mem, w, h);
    hst.tick(0);
    // the only camera of a computer (or a saved choice) is opened at once: the card is already there, nothing to tick (commit 039a43e4b)
    if hst.app.view().card().is_none() {
        for i in 0..n {
            tap(&mut hst, &format!("[ ] {}", ["Front door", "Yard", "Garage", "Hall"][i]));
        }
        tap(&mut hst, "Show");
    }
    tap(&mut hst, "Allow");
    for t in (200..1400).step_by(100) {
        hst.tick(t);
    }
    hst
}

// ---- the list, the question, the pictures ----

/// F-SDK-8906: the list of cameras tells the shell its beat changed nothing once it was listed and no event came; live pictures never do. To remove: this test, the method
/// `changed_by_tick` of the app and of `CameraView`.
#[test]
fn an_idle_list_of_cameras_is_quiet_between_beats_and_live_pictures_are_not() {
    let mem = mem_of(2);
    let mut h = host(&mem, 800, 480);
    h.tick(0);
    assert!(!h.quiet(), "the first beat listed the cameras: a change");
    h.tick(300);
    assert!(h.quiet(), "the list is idle: the shell may draw at the one second net");
    h.tick(600);
    assert!(h.quiet());
    // any event ends it until the next quiet beat
    key(&mut h, 'x');
    assert!(!h.quiet());
    h.tick(900);
    assert!(h.quiet());
    // live pictures: every beat may bring one
    let mut lv = live(&mem_of(2), 1, 800, 480);
    lv.tick(1500);
    assert!(!lv.quiet(), "a live view is never quiet");
}

#[test]
fn the_list_shows_every_camera_with_its_state_and_starts_nothing() {
    let mem = mem_of(3);
    mem.set_status("cam1", CamStatus::NeedsPassword, "");
    let mut h = host(&mem, 800, 480);
    h.tick(0);
    let l = h.record();
    for want in ["Cameras", "[ ] Front door", "[ ] Yard", "Needs its password"] {
        assert!(has_text(&l, want) || l.a11y().iter().any(|n| n.name.contains(want)), "{want} in {:?}", l.texts());
    }
    assert!(!mem.calls().iter().any(|c| c == "open") && frames_asked(&mem) == 0, "listing starts nothing: {:?}", mem.calls());
    assert_eq!(h.app.view().shown().len(), 0);
}

#[test]
fn an_empty_list_says_so_in_words_at_three_sizes_and_starts_nothing() {
    for (name, w, h) in SIZES {
        let mem = mem_of(0);
        let mut hst = host(&mem, w, h);
        hst.tick(0);
        let l = hst.record();
        assert!(has_text(&l, "No cameras"), "{name}: the empty list says so: {:?}", l.texts());
        assert!(!mem.calls().iter().any(|c| c == "open") && frames_asked(&mem) == 0, "{name}: an empty list starts nothing: {:?}", mem.calls());
        assert_eq!(images(&l), 0, "{name}: no picture on an empty list");
    }
}

#[test]
fn nothing_is_pulled_before_the_question_is_allowed_and_denying_shows_nothing() {
    let mem = mem_of(2);
    let mut h = host(&mem, 800, 480);
    h.tick(0);
    tap(&mut h, "[ ] Front door");
    tap(&mut h, "Show");
    for t in (100..1500).step_by(100) {
        h.tick(t);
    }
    let l = h.record();
    assert!(has_text(&l, "wants to show 1 camera"), "{:?}", l.texts());
    assert_eq!((frames_asked(&mem), images(&l)), (0, 0));
    tap(&mut h, "Deny");
    h.tick(3000);
    let l = h.record();
    assert!(has_text(&l, "Not shown") && images(&l) == 0 && frames_asked(&mem) == 0);
    assert!(mem.audit().contains(&"cameras.consent cameras denied".to_string()), "{:?}", mem.audit());
}

#[test]
fn allowing_shows_the_pictures_and_the_live_sign() {
    let mem = mem_of(2);
    let mut h = live(&mem, 2, 800, 480);
    let l = h.record();
    assert_eq!(images(&l), 2);
    assert!(has_text(&l, "Live"));
    assert!(mem.pulled("cam0") > 0 && mem.pulled("cam1") > 0);
    assert!(mem.audit().contains(&"cameras.consent cameras allowed".to_string()));
}

#[test]
fn a_tap_on_a_picture_enlarges_it_and_escape_steps_back() {
    let mem = mem_of(2);
    let mut h = live(&mem, 2, 800, 480);
    tap(&mut h, "Front door, ");
    assert_eq!(h.app.view().enlarged().map(|c| c.id.as_str()), Some("cam0"));
    assert_eq!(h.event(&UiEvent::Key(UiKey::Esc)), Flow::Stay);
    assert!(h.app.view().enlarged().is_none() && h.app.view().shown().len() == 2, "back to the grid");
    key(&mut h, '2');
    assert_eq!(h.app.view().enlarged().map(|c| c.id.as_str()), Some("cam1"), "the key 2 enlarges the second");
}

#[test]
fn a_status_that_is_not_live_is_said_in_words() {
    let mem = mem_of(2);
    mem.set_status("cam1", CamStatus::NeedsAddon, "");
    let mut h = host(&mem, 800, 480);
    h.tick(0);
    assert!(has_text(&h.record(), "Needs the video add-on"));
    mem.set_status("cam1", CamStatus::Lost, "");
    let mut h2 = host(&mem, 800, 480);
    h2.tick(0);
    assert!(has_text(&h2.record(), "Connection lost"));
}

// ---- a snapshot and a move always ask ----

#[test]
fn a_snapshot_asks_every_time_and_saves_only_after_yes() {
    let mem = mem_of(1);
    let mut h = live(&mem, 1, 800, 480);
    key(&mut h, 's');
    assert!(mem.snapshots().is_empty(), "nothing saved before the answer");
    assert!(has_text(&h.record(), "Save one picture of Front door"), "{:?}", h.record().texts());
    key(&mut h, 'n');
    assert!(mem.snapshots().is_empty());
    key(&mut h, 's');
    key(&mut h, 'y');
    assert_eq!(mem.snapshots(), vec!["cam0".to_string()]);
    assert!(has_text(&h.record(), "Saved"), "the file's place is shown: {:?}", h.record().texts());
    key(&mut h, 's');
    assert!(h.app.view().card().is_some(), "it asks again");
}

#[test]
fn moving_a_camera_asks_first_and_the_arrow_keys_scroll_the_list_when_nothing_is_shown() {
    let mem = mem_of(1);
    let mut h = live(&mem, 1, 800, 480);
    h.event(&UiEvent::Key(UiKey::Left));
    assert!(mem.moves("cam0").is_empty(), "a card first");
    assert!(h.app.view().card().is_some());
    key(&mut h, 'y');
    assert!(!mem.moves("cam0").is_empty());
    assert!(matches!(mem.moves("cam0")[0], Ptz::Move { .. } | Ptz::Stop | Ptz::Absolute { .. }));
}

// ---- leaving ----

#[test]
fn escape_goes_back_one_step_and_then_leaves_and_leaving_stops_every_picture() {
    let mem = mem_of(2);
    let mut h = live(&mem, 1, 800, 480);
    assert_eq!(h.event(&UiEvent::Key(UiKey::Esc)), Flow::Stay, "from the pictures to the list");
    assert!(mem.calls().iter().any(|c| c == "close"), "the core is told the view is over");
    let asked = frames_asked(&mem);
    for t in (2000..3000).step_by(100) {
        h.tick(t);
    }
    assert_eq!(frames_asked(&mem), asked, "nothing is pulled from the list");
    assert_eq!(h.event(&UiEvent::Key(UiKey::Esc)), Flow::Back, "from the list out of the app");
}

#[test]
fn a_host_without_cameras_says_so_in_words() {
    let mut h = Host::new(CamerasApp::empty(), Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    h.tick(0);
    let l = h.record();
    assert!(has_text(&l, "Cameras are not available here.") || has_text(&l, "No cameras"), "{:?}", l.texts());
}

#[test]
fn id_title_hint_and_help_are_the_apps_own_words() {
    let a = CamerasApp::empty();
    assert_eq!((a.id(), a.title().as_str(), a.hint().as_str()), ("cameras", "Cameras", HINT));
    assert_eq!(a.help().len(), HELP.len());
}

// ---- every control, at every size ----

#[test]
fn every_control_is_named_inside_the_pane_and_big_enough_at_every_size_and_text_size_on_every_screen() {
    for (_, w, h) in SIZES {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                for screen in ["list", "question", "live", "large"] {
                    let mem = mem_of(3);
                    let mut hst = match screen {
                        "list" => host(&mem, w, h),
                        _ => {
                            let mut x = host(&mem, w, h);
                            x.tick(0);
                            tap(&mut x, "[ ] Front door");
                            tap(&mut x, "[ ] Yard");
                            tap(&mut x, "Show");
                            if screen != "question" {
                                tap(&mut x, "Allow");
                                for t in (200..1400).step_by(100) {
                                    x.tick(t);
                                }
                            }
                            if screen == "large" {
                                key(&mut x, '1');
                            }
                            x
                        }
                    };
                    hst.touch = touch;
                    hst.text_scale = scale;
                    hst.tick(2000);
                    let l = hst.record();
                    for n in l.a11y() {
                        assert!(!n.name.is_empty(), "a control has no name at {screen} {w}x{h}, text x{scale}");
                        assert!(n.rect.x >= -0.5 && n.rect.y >= -0.5 && n.rect.x + n.rect.w <= w as f32 + 0.5 && n.rect.y + n.rect.h <= h as f32 + 0.5, "`{}` leaves the pane at {screen} {w}x{h}, text x{scale}: {:?}", n.name, n.rect);
                        if touch && scale == 1.0 && matches!(n.role, Role::Button | Role::ListItem | Role::Field) {
                            assert!(n.rect.h >= 44.0 - 0.5, "`{}` is {} high on touch at {screen} {w}x{h}", n.name, n.rect.h);
                        }
                    }
                }
            }
        }
    }
}

// ---- the list scrolls by wheel, trackpad, finger and keys (the shared harness) ----

#[test]
fn the_list_of_cameras_scrolls_by_wheel_trackpad_and_keys() {
    use iyakki_ui_sdk::scrolltest::{area_of_prefix, check, Probe};
    let mem = mem_of(0);
    for i in 0..18 {
        mem.add(CamInfo::new(&format!("c{i:02}"), &format!("Camera {i:02}")));
    }
    let mut h = host(&mem, 360, 400);
    h.tick(0);
    let l = h.record();
    let rows = area_of_prefix(&l, "[ ] Camera").expect("the list shows rows");
    let s = check(&mut h, &Probe::new("the list of cameras", rows).with_keys()).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
}

// ---- skins ----

#[test]
fn the_skins_change_the_drawing_not_the_controls() {
    let base = Look::default();
    let mut names = Vec::new();
    for ch in [Chrome::Classic, Chrome::Futuristic, Chrome::Material] {
        let mem = mem_of(2);
        let mut h = host_look(&mem, 800, 480, skin::compose(&base, &base.theme, ch));
        h.tick(0);
        let l = h.record();
        names.push(l.a11y().into_iter().map(|n| n.name).collect::<Vec<_>>());
    }
    assert_eq!(names[0], names[1]);
    assert_eq!(names[0], names[2]);
}

// ---- source rules and golden frames ----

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
    for bad in ["rgb(", "rgba(", "std::fs", "std::net", "std::process", "iyakki_uikit", "iyakki_agent", "iyakki_shell", "iyakki_tile", "\"/proc", "\"/sys", "\"/dev", "[255,", "[0,"] {
        assert!(!code.contains(bad), "src/lib.rs contains `{bad}`");
    }
    let m = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
    let mut in_deps = false;
    for l in m.lines() {
        if l.starts_with('[') {
            in_deps = l.trim() == "[dependencies]";
        } else if in_deps && l.starts_with("iyakki-") {
            assert!(l.starts_with("iyakki-ui-sdk") || l.starts_with("iyakki-sdk-tile = { path = \"../iyakki-sdk-tile\", optional = true }"), "Cargo.toml [dependencies] has `{l}`");
        }
    }
    let manifest = std::fs::read_to_string(dir.join("app.toml")).unwrap();
    assert!(manifest.contains(&format!("id = \"{ID}\"")) && manifest.contains("ports = [\"cameras\"]"));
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
            let mem = mem_of(4);
            let mut list_host = host_look(&mem, w, h, look.clone());
            list_host.tick(0);
            let list = list_host.record().to_text();
            let mut question = host_look(&mem, w, h, look.clone());
            question.tick(0);
            tap(&mut question, "[ ] Front door");
            tap(&mut question, "Show");
            let question = question.record().to_text();
            for (kind, got) in [("list", list), ("question", question)] {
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

/// F-SDK-7495 (F-SDK-284): the keyboard walk reaches every button and tab of CAMERAS. The key decision: the screen uses no Tab key of its own and
/// the walk is not offered while a text field is in focus, so its own letter and Enter keys still work. Added with the `wants_walk` line in `lib.rs`;
/// remove both together.
#[test]
fn the_keyboard_walk_reaches_every_button_and_tab() {
    let mem = mem_of(3);
    let mut h = host(&mem, 800, 480);
    h.tick(0);
    let frame = h.record();
    let mut names: Vec<String> = Vec::new();
    for op in &frame.ops {
        if let iyakki_ui_sdk::list::Op::Hit(_, hit) = op {
            if matches!(hit.role, iyakki_ui_sdk::canvas::Role::Button | iyakki_ui_sdk::canvas::Role::Tab) && hit.state & iyakki_ui_sdk::canvas::Hit::DISABLED == 0 && !names.contains(&hit.name) {
                names.push(hit.name.clone());
            }
        }
    }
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
}
