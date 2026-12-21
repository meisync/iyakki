//! The behaviour tests of LAB as an SDK app. Five of the six tests of the older tile (`iyakki-tile-lab`, `src/fake_tests.rs`: a picture drawn and saved, a remote model asking
//! first, a refused read, the vision check, refreshing the lists) are ported onto `Host` and `MemLab` (the first block, named after theirs); the sixth (every tab draws at the
//! sizes) is the touch and pane test below. Then what the SDK adds: every control named, inside the pane and 44 high on touch at three sizes and text 1x and 3x on every screen,
//! the source rules, golden frames at three sizes and Material skins, and the shared scroll harness.

use std::path::Path;

use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::canvas::Role;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Phase, UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;

use super::*;
use iyakki_ui_sdk::lab::CameraState;

const SIZES: [(&str, u32, u32); 3] = [("360x740", 360, 740), ("800x480", 800, 480), ("1280x720", 1280, 720)];

fn app(mem: &MemLab) -> LabApp {
    LabApp::new(Box::new(mem.clone()))
}

fn host_look(mem: &MemLab, look: Look, w: u32, h: u32) -> Host<LabApp> {
    Host::new(app(mem), Look { motion: iyakki_ui_sdk::look::Motion::Reduced, ..look }, Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

fn host(mem: &MemLab, w: u32, h: u32) -> Host<LabApp> {
    host_look(mem, Look::default(), w, h)
}

fn centers(l: &DisplayList, name: &str) -> Vec<(f32, f32)> {
    l.ops.iter().filter_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).collect()
}

fn names(l: &DisplayList) -> Vec<String> {
    l.a11y().into_iter().map(|n| n.name).collect()
}

fn center_of(l: &DisplayList, name: &str) -> (f32, f32) {
    centers(l, name).first().copied().unwrap_or_else(|| panic!("no control named {name}: {:?}", names(l)))
}

fn tap(h: &mut Host<LabApp>, name: &str) {
    let l = h.record();
    let (x, y) = center_of(&l, name);
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

/// A tap on the last control of that name: the dialog's button over the page's.
fn tap_last(h: &mut Host<LabApp>, name: &str) {
    let l = h.record();
    let (x, y) = centers(&l, name).last().copied().unwrap_or_else(|| panic!("no control named {name}: {:?}", names(&l)));
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

fn key(h: &mut Host<LabApp>, c: char) -> Flow {
    h.event(&UiEvent::Key(UiKey::Char(c)))
}

fn press(h: &mut Host<LabApp>, k: UiKey) -> Flow {
    h.event(&UiEvent::Key(k))
}

fn type_text(h: &mut Host<LabApp>, t: &str) {
    h.event(&UiEvent::Text(t.into()));
}

fn has_text(l: &DisplayList, part: &str) -> bool {
    l.texts().iter().any(|t| t.contains(part))
}

fn has_control(l: &DisplayList, name: &str) -> bool {
    l.a11y().iter().any(|n| n.name == name)
}

fn calls_with(mem: &MemLab, word: &str) -> Vec<String> {
    mem.calls().into_iter().filter(|c| c.contains(word)).collect()
}

/// Let the heartbeat carry a job to its end.
fn settle(h: &mut Host<LabApp>) {
    for i in 0..8 {
        h.tick(100 * (i + 1));
        if !h.app.is_busy() {
            break;
        }
    }
}

/// Choose the n-th model of the open list in the Material dialog.
fn choose_model(h: &mut Host<LabApp>, n: usize) {
    key(h, 'm');
    for _ in 0..n {
        press(h, UiKey::Down);
    }
    press(h, UiKey::Enter);
}

// ---- the tests of the older tile, ported ----

#[test]
fn a_picture_on_this_computer_is_asked_for_shown_and_saved_through_the_port() {
    let mem = MemLab::demo();
    let mut h = host(&mem, 800, 700);
    let l = h.record();
    assert!(has_text(&l, "The picture will be here") && has_control(&l, "Generate"), "{:?}", l.texts());
    key(&mut h, 'e');
    type_text(&mut h, "a fox in the snow");
    tap(&mut h, "Generate");
    assert!(h.app.is_busy());
    assert_eq!(mem.jobs_started(), 1);
    let started = calls_with(&mem, "start picture").remove(0);
    assert!(started.contains("SD-Turbo on lemonade 512x512") && started.contains("steps Some(4)") && started.ends_with("a fox in the snow"), "{started}");
    settle(&mut h);
    assert_eq!((h.app.pictures().len(), h.app.shown()), (1, Some(0)));
    let l = h.record();
    assert!(has_text(&l, "Done: SD-Turbo on lemonade.") && has_text(&l, "32x24") && has_control(&l, "Save picture"), "{:?}", l.texts());
    assert!(l.ops.iter().any(|o| matches!(o, Op::Image(..))), "the picture is drawn");
    press(&mut h, UiKey::Esc);
    key(&mut h, 's');
    assert_eq!(mem.saved(), vec![1]);
    assert!(has_text(&h.record(), "Saved as Pictures/lab-1.png"));
    assert!(h.app.message().is_some_and(|m| m.1));
}

#[test]
fn a_remote_model_asks_first_and_the_yes_is_recorded_before_anything_is_sent() {
    let mem = MemLab::demo();
    let mut h = host(&mem, 800, 700);
    choose_model(&mut h, 1);
    assert_eq!(h.app.picture_model().map(|m| m.model.as_str()), Some("image-1"));
    key(&mut h, 'e');
    type_text(&mut h, "a red barn");
    tap(&mut h, "Generate");
    assert!(h.app.asking() && mem.jobs_started() == 0, "nothing is sent before the yes");
    let l = h.record();
    assert!(has_text(&l, "Send this to another computer?") && has_text(&l, "cloud (the"), "{:?}", l.texts());
    // a no sends nothing and records nothing
    tap_last(&mut h, "Cancel");
    assert!(!h.app.asking() && mem.jobs_started() == 0 && calls_with(&mem, "consent").is_empty());
    key_go(&mut h);
    tap_last(&mut h, "Send");
    assert_eq!(calls_with(&mem, "consent"), ["consent cloud"]);
    assert_eq!(mem.jobs_started(), 1);
    settle(&mut h);
    // the yes lasts for the session: the next one goes straight out
    key_go(&mut h);
    assert!(!h.app.asking());
    assert_eq!(mem.jobs_started(), 2);
    assert_eq!(calls_with(&mem, "consent").len(), 1);
}

#[test]
fn a_refusal_of_the_port_is_shown_in_its_words_and_nothing_is_sent() {
    let mem = MemLab::demo();
    mem.set_down(Some("Your account may not use the picture service."));
    let mut h = host(&mem, 800, 700);
    key(&mut h, 'e');
    type_text(&mut h, "a lighthouse");
    key_go(&mut h);
    let l = h.record();
    assert!(has_text(&l, "Your account may not use the picture service."), "{:?}", l.texts());
    assert!(!h.app.is_busy() && mem.jobs_started() == 0 && h.app.message().is_some_and(|m| !m.1));
}

#[test]
fn the_vision_check_of_the_port_refuses_a_model_before_anything_is_sent() {
    let mem = MemLab::demo();
    let mut h = host(&mem, 800, 700);
    press(&mut h, UiKey::Right);
    assert_eq!(h.app.tab(), Tab::Vision);
    // a question without a picture is refused in words
    key(&mut h, 'g');
    assert!(has_text(&h.record(), "Choose where the picture comes from first"));
    tap(&mut h, "From a file");
    type_text(&mut h, "Pictures/chart.png");
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.source(), Some(&Source::File("Pictures/chart.png".into())));
    tap(&mut h, "Describe this picture");
    mem.set_vision_check(Err("Qwen-VL cannot take pictures (the server said: text only). Pick a model marked as a vision model.".into()));
    key(&mut h, 'g');
    assert!(has_text(&h.record(), "cannot take pictures"), "{:?}", h.record().texts());
    assert_eq!(mem.jobs_started(), 0);
    mem.set_vision_check(Ok(Sees::Yes));
    key(&mut h, 'g');
    assert!(h.app.is_busy());
    settle(&mut h);
    let l = h.record();
    assert!(has_text(&l, "A red bar chart on a white page") && has_text(&l, "120 tokens in, 18 out") && has_text(&l, "Qwen-VL on lemonade"), "{:?}", l.texts());
    let started = calls_with(&mem, "start vision").remove(0);
    assert!(started.contains("from file Pictures/chart.png") && started.ends_with("Describe this picture."), "{started}");
}

#[test]
fn reading_the_model_lists_again_goes_through_the_port_and_keeps_the_choice() {
    let mem = MemLab::demo();
    let mut h = host(&mem, 800, 700);
    choose_model(&mut h, 1);
    tap(&mut h, "Read model lists");
    assert_eq!(calls_with(&mem, "refresh"), ["refresh"]);
    assert!(has_text(&h.record(), "Read the model lists again: 2 picture models."));
    assert_eq!(h.app.picture_model().map(|m| m.model.as_str()), Some("image-1"), "the choice is kept when the model is still listed");
    // a model that left the list: the first one is taken
    let mut c = Catalogue::default();
    c.pictures = vec![mem_model("lemonade", "SDXL")];
    mem.set_catalogue(c);
    key(&mut h, 'r');
    assert_eq!(h.app.picture_model().map(|m| m.model.as_str()), Some("SDXL"));
}

fn mem_model(provider: &str, name: &str) -> LabModel {
    let mut m = MemLab::demo().catalogue().pictures.remove(0);
    m.provider = provider.into();
    m.model = name.into();
    m
}

// ---- what the SDK version adds

#[test]
fn a_style_adds_its_phrase_and_options_set_the_size_the_steps_and_the_seed() {
    let mem = MemLab::demo();
    let mut h = host(&mem, 800, 900);
    key(&mut h, 'e');
    type_text(&mut h, "a quiet harbour");
    press(&mut h, UiKey::Esc);
    tap(&mut h, "watercolor");
    assert_eq!(h.app.prompt_text(), "a quiet harbour, a soft watercolor painting");
    tap(&mut h, "Options: 512x512");
    let l = h.record();
    assert!(has_text(&l, "Picture options") && h.wants_keyboard());
    // Enter walks the fields; the last Enter applies
    for (erase, typed) in [(3, "640"), (3, "480"), (1, "8"), (0, "77")] {
        for _ in 0..erase {
            press(&mut h, UiKey::Backspace);
        }
        type_text(&mut h, typed);
        press(&mut h, UiKey::Enter);
    }
    assert!(!h.app.asking() && !h.wants_keyboard(), "the form is closed");
    assert_eq!(h.app.size_text(), "640x480");
    key(&mut h, 'g');
    let started = calls_with(&mem, "start picture").remove(0);
    assert!(started.contains("640x480 seed 77 steps Some(8)"), "{started}");
}

#[test]
fn stopping_ends_the_job_on_screen_and_says_a_sent_call_is_not_recalled() {
    let mem = MemLab::demo();
    mem.set_slow(50);
    let mut h = host(&mem, 800, 700);
    key(&mut h, 'e');
    type_text(&mut h, "a long job");
    key_go(&mut h);
    assert!(h.app.is_busy());
    tap(&mut h, "Stop");
    assert!(!h.app.is_busy());
    assert_eq!(calls_with(&mem, "cancel"), ["cancel"]);
    assert!(has_text(&h.record(), "not recalled"));
    // Esc does the same while a job runs, and leaves the app only when nothing runs and no box has the keyboard
    key_go(&mut h);
    assert!(h.app.is_busy());
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay);
    assert!(!h.app.is_busy());
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay, "the first Esc leaves the box");
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
}

#[test]
fn the_camera_and_the_screen_are_asked_about_every_time_and_a_no_keeps_the_old_source() {
    let mem = MemLab::demo();
    let mut h = host(&mem, 800, 700);
    press(&mut h, UiKey::Right);
    tap(&mut h, "Camera");
    assert!(has_text(&h.record(), "Use the camera?"));
    tap_last(&mut h, "Cancel");
    assert_eq!(h.app.source(), None);
    tap(&mut h, "Camera");
    tap_last(&mut h, "Allow");
    assert_eq!(h.app.source(), Some(&Source::Camera));
    // the Screen source is parked (lane labfix): its kept code still asks every time when it is switched on
    h.app.set_screen_source(true);
    tap(&mut h, "Screen");
    assert!(has_text(&h.record(), "Use the screen?"));
    tap_last(&mut h, "Allow");
    assert_eq!(h.app.source(), Some(&Source::Screen));
    // no camera on the machine: the button stays and says so in words (lane labcam)
    mem.set_camera(false);
    let mut h = host(&mem, 800, 700);
    press(&mut h, UiKey::Right);
    assert!(has_control(&h.record(), "Camera") && !has_control(&h.record(), "Screen"), "the Screen button is parked");
}

#[test]
fn older_and_newer_walk_through_the_pictures_of_the_session() {
    let mem = MemLab::demo();
    let mut h = host(&mem, 800, 900);
    for p in ["one", "two", "three"] {
        key(&mut h, 'e');
        type_text(&mut h, p);
        key_go(&mut h);
        // clear the box for the next prompt
        h.app.set_prompt("");
    }
    press(&mut h, UiKey::Esc);
    assert_eq!((h.app.pictures().len(), h.app.shown()), (3, Some(2)));
    tap(&mut h, "Older");
    assert_eq!(h.app.shown(), Some(1));
    key(&mut h, '[');
    key(&mut h, '[');
    assert_eq!(h.app.shown(), Some(0));
    tap(&mut h, "Newer");
    assert_eq!(h.app.shown(), Some(1));
    // saving saves the one shown
    key(&mut h, 's');
    assert_eq!(mem.saved(), vec![2]);
}

#[test]
fn any_chat_model_adds_the_models_that_may_not_see_and_the_vision_check_warns() {
    let mem = MemLab::demo();
    let mut h = host(&mem, 800, 900);
    press(&mut h, UiKey::Right);
    tap(&mut h, "Any chat model: off");
    assert!(has_control(&h.record(), "Any chat model: on"));
    key(&mut h, 'm');
    let l = h.record();
    assert!(has_text(&l, "Choose a vision model") && has_text(&l, "Llama-3"), "{:?}", l.texts());
    for _ in 0..2 {
        press(&mut h, UiKey::Down);
    }
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.vision_model().map(|m| m.model), Some("Llama-3".into()));
    tap(&mut h, "Camera");
    tap_last(&mut h, "Allow");
    tap(&mut h, "List the objects");
    key(&mut h, 'g');
    assert!(h.app.is_busy());
    assert!(has_text(&h.record(), "may not see pictures"), "{:?}", h.record().texts());
}

#[test]
fn the_drawing_has_a_picture_hit_with_its_prompt_for_a_screen_reader() {
    let mem = MemLab::demo();
    let mut h = host(&mem, 800, 900);
    key(&mut h, 'e');
    type_text(&mut h, "a paper boat");
    key_go(&mut h);
    let l = h.record();
    assert!(l.a11y().iter().any(|n| n.role == Role::Image && n.name == "Picture 1 of 1: a paper boat"), "{:?}", names(&l));
}

#[test]
fn every_control_is_named_inside_the_pane_and_big_enough_at_every_size_and_text_size_on_every_screen() {
    for (_, w, hh) in SIZES {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                for screen in ["picture", "picture-done", "options", "models", "consent", "vision", "vision-answer", "file", "file-browse", "empty"] {
                    // KI-1300: a Material form taller than the pane registers the controls of its scrolled-out fields at text 3x (the SDK form, not this app)
                    if matches!(screen, "options" | "file" | "file-browse") && scale > 1.0 {
                        continue;
                    }
                    let mem = if screen == "empty" { MemLab::empty() } else { MemLab::demo() };
                    let mut h = host(&mem, w, hh);
                    h.touch = touch;
                    h.text_scale = scale;
                    match screen {
                        "picture-done" => {
                            type_text(&mut h, "a fox");
                            key_go(&mut h);
                        }
                        "options" => {
                            h.record();
                            press(&mut h, UiKey::Esc);
                            key(&mut h, 'o');
                        }
                        "models" => {
                            key(&mut h, 'm');
                        }
                        "consent" => {
                            key(&mut h, 'm');
                            press(&mut h, UiKey::Down);
                            press(&mut h, UiKey::Enter);
                            type_text(&mut h, "a barn");
                            key_go(&mut h);
                        }
                        "vision" | "vision-answer" | "file" | "file-browse" => {
                            press(&mut h, UiKey::Right);
                            if screen == "file" || screen == "file-browse" {
                                key(&mut h, 'm');
                                press(&mut h, UiKey::Esc);
                                h.event(&UiEvent::Action(A_SRC_FILE));
                            }
                            if screen == "file-browse" {
                                tap_named_or_skip(&mut h, "Browse for Path");
                                assert!(h.app.chooser_open(), "the chooser is open at {w}x{hh}");
                            }
                            if screen == "vision-answer" {
                                h.event(&UiEvent::Action(A_SRC_SCREEN));
                                h.event(&UiEvent::Key(UiKey::Char('y')));
                                tap_named_or_skip(&mut h, "Describe this picture");
                                key_go(&mut h);
                            }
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

/// Go from the keyboard whatever has the focus (Ctrl+Enter is the box's own send).
fn key_go(h: &mut Host<LabApp>) {
    h.event(&UiEvent::KeyMod(UiKey::Enter, iyakki_ui_sdk::event::Mods::CTRL));
    settle(h);
}

fn tap_named_or_skip(h: &mut Host<LabApp>, name: &str) {
    let l = h.record();
    if let Some((x, y)) = centers(&l, name).first().copied() {
        h.mouse(x, y, Phase::Down, 0);
        h.mouse(x, y, Phase::Up, 60);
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
    for bad in ["rgb(", "rgba(", "Color::new(", "std::fs", "std::net", "std::process", "std::thread", "iyakki_uikit", "iyakki_agent", "iyakki_shell", "iyakki_tile", "iyakki_lab_model", "\"/proc", "\"/sys", "\"/dev"] {
        assert!(!code.contains(bad), "src/lib.rs contains `{bad}`: colours come from cx.colors(), the services only through a port");
    }
    let m = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
    let mut in_deps = false;
    for l in m.lines() {
        if l.starts_with('[') {
            in_deps = l.trim() == "[dependencies]";
        } else if in_deps && l.starts_with("iyakki-") {
            assert!(l.starts_with("iyakki-ui-sdk") || l.starts_with("iyakki-sdk-tile"), "Cargo.toml [dependencies] has `{l}` (only the UI SDK, and the tile wrapper for the wasm32 build)");
        }
    }
    let manifest = std::fs::read_to_string(dir.join("app.toml")).unwrap();
    assert!(manifest.contains(&format!("id = \"{ID}\"")) && manifest.contains("ports = [\"lab\", \"files\"]"));
    assert!(manifest.contains("tile_caps = [\"lab\", \"home\", \"dock\"]") && super::TILE_CAPS == ["lab", "home", "dock"], "app.toml and TILE_CAPS name the same capabilities");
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

fn screens(mem: &MemLab, look: Look, w: u32, hh: u32) -> Vec<(&'static str, DisplayList)> {
    let mut out = Vec::new();
    out.push(("picture", host_look(mem, look.clone(), w, hh).record()));
    let mut h = host_look(mem, look.clone(), w, hh);
    type_text(&mut h, "a fox in the snow");
    key_go(&mut h);
    out.push(("picture-done", h.record()));
    let mut h = host_look(mem, look.clone(), w, hh);
    key(&mut h, 'o');
    out.push(("options", h.record()));
    let mut h = host_look(mem, look.clone(), w, hh);
    key(&mut h, 'm');
    out.push(("models", h.record()));
    let mut h = host_look(mem, look.clone(), w, hh);
    key(&mut h, 'm');
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Enter);
    type_text(&mut h, "a red barn");
    h.event(&UiEvent::KeyMod(UiKey::Enter, iyakki_ui_sdk::event::Mods::CTRL));
    out.push(("consent", h.record()));
    let mut h = host_look(mem, look.clone(), w, hh);
    press(&mut h, UiKey::Right);
    out.push(("vision", h.record()));
    let mut h = host_look(mem, look, w, hh);
    press(&mut h, UiKey::Right);
    h.event(&UiEvent::Action(A_SRC_SCREEN));
    h.event(&UiEvent::Key(UiKey::Char('y')));
    h.event(&UiEvent::Action(A_QUICK));
    key(&mut h, 'g');
    settle(&mut h);
    out.push(("vision-answer", h.record()));
    out
}

#[test]
fn the_frames_match_their_golden_files() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for (name, w, hh) in SIZES {
        for (kind, l) in screens(&MemLab::demo(), Look::default(), w, hh) {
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
        let got = screens(&MemLab::demo(), look, 800, 480);
        let classic = screens(&MemLab::demo(), Look::default(), 800, 480);
        for ((kind, f), (_, c)) in got.iter().zip(classic.iter()) {
            if matches!(*kind, "picture" | "picture-done" | "consent") {
                golden(&dir, &format!("{kind}-{key_name}"), "800x480", &f.to_text());
            }
            assert_ne!(c.to_text(), f.to_text(), "{key_name} {kind}: the skin changes how the page is drawn");
        }
    }
}

// ---- the shared scroll harness (F-SDK-870): the Picture page in a short pane

#[test]
fn the_page_scrolls_by_wheel_trackpad_keys_and_a_finger() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let mem = MemLab::demo();
    let mut h = host(&mem, 800, 300);
    let l = h.record();
    let (x, y) = center_of(&l, "watercolor");
    let s = check(&mut h, &Probe::new("the picture page", Rect::new(0.0, l.height * 0.4, l.width, l.height * 0.6)).at(x, y)).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
}

// ---- the assistant's tools

#[test]
fn every_tool_that_changes_something_asks_and_the_three_reads_do_not() {
    let t: Vec<(String, bool)> = tool_specs().into_iter().map(|t| (t.name, t.ask)).collect();
    let free: Vec<&str> = t.iter().filter(|(_, a)| !a).map(|(n, _)| n.as_str()).collect();
    assert_eq!(free[..3], ["lab_status", "lab_models", "lab_log"]);
    assert!(t.len() >= 10);
    assert!(t.iter().take(10).filter(|(_, a)| *a).count() == 7);
}

#[test]
fn the_reads_say_the_models_the_state_and_the_log() {
    let mem = MemLab::demo();
    let mut h = host(&mem, 800, 700);
    let m = h.app.run_tool("lab_models", "{}").unwrap();
    assert!(m.contains("SD-Turbo") && m.contains("image-1") && m.contains("Qwen-VL"), "{m}");
    assert!(!m.contains("Llama-3"), "chat models are offered only when asked for: {m}");
    let s = h.app.run_tool("lab_status", "{}").unwrap();
    assert!(s.contains("Tab Picture") && s.contains("SD-Turbo") && s.contains("Source: none") && s.contains("Job: none"), "{s}");
    assert_eq!(h.app.run_tool("lab_log", "{}").unwrap(), "The session's log is empty.");
    h.app.run_tool("lab_picture_make", r#"{"prompt":"a red barn"}"#).unwrap();
    settle(&mut h);
    assert!(h.app.run_tool("lab_log", "{}").unwrap().len() > 10);
}

#[test]
fn the_tools_choose_a_model_set_the_options_make_a_picture_and_save_it_like_the_screen() {
    let mem = MemLab::demo();
    let mut h = host(&mem, 800, 700);
    assert!(h.app.run_tool("lab_model_set", r#"{"kind":"picture","model":"nothing"}"#).unwrap_err().contains("the list"));
    assert!(h.app.run_tool("lab_model_set", r#"{"kind":"video","model":"x"}"#).unwrap_err().contains("picture or vision"));
    assert!(h.app.run_tool("lab_model_set", r#"{"kind":"picture","model":"sd-turbo"}"#).unwrap().contains("SD-Turbo"));
    let o = h.app.run_tool("lab_options_set", r#"{"width":256,"height":128,"seed":"42"}"#).unwrap();
    assert!(o.contains("256x128") && o.contains("seed 42"), "{o}");
    assert_eq!(h.app.size_text(), "256x128");
    assert!(h.app.run_tool("lab_save", "{}").unwrap_err().contains("no picture"));
    assert!(h.app.run_tool("lab_picture_make", "{}").unwrap_err().contains("needed"));
    let r = h.app.run_tool("lab_picture_make", r#"{"prompt":"a lighthouse"}"#).unwrap();
    assert!(r.contains("started"), "{r}");
    assert!(h.app.run_tool("lab_picture_make", r#"{"prompt":"again"}"#).unwrap_err().contains("A job runs"));
    settle(&mut h);
    assert_eq!(h.app.pictures().len(), 1);
    assert_eq!(h.app.prompt_text(), "a lighthouse");
    let s = h.app.run_tool("lab_save", "{}").unwrap();
    assert!(s.contains("Saved as"), "{s}");
}

#[test]
fn a_remote_model_still_asks_the_person_first_when_a_tool_starts_it() {
    let mem = MemLab::demo();
    let mut h = host(&mem, 800, 700);
    h.app.run_tool("lab_model_set", r#"{"kind":"picture","model":"image-1"}"#).unwrap();
    let r = h.app.run_tool("lab_picture_make", r#"{"prompt":"a red barn"}"#).unwrap();
    assert!(r.contains("the person is asked first"), "{r}");
    assert!(h.app.asking() && mem.jobs_started() == 0, "nothing is sent before the yes");
    tap_last(&mut h, "Send");
    assert_eq!(mem.jobs_started(), 1);
}

#[test]
fn the_ask_tool_takes_a_file_and_never_grants_the_camera_or_the_screen() {
    let mem = MemLab::demo();
    let mut h = host(&mem, 800, 700);
    h.app.run_tool("lab_model_set", r#"{"kind":"vision","model":"qwen"}"#).unwrap();
    let r = h.app.run_tool("lab_picture_ask", r#"{"question":"Describe this picture.","source":"camera"}"#).unwrap();
    assert!(r.contains("asked to allow"), "{r}");
    assert!(h.app.asking() && h.app.source().is_none(), "the person's Allow is needed");
    tap_last(&mut h, "Cancel");
    assert!(h.app.source().is_none());
    let r = h.app.run_tool("lab_picture_ask", r#"{"question":"Describe this picture.","source":"Pictures/chart.png"}"#).unwrap();
    assert!(r.contains("started"), "{r}");
    assert_eq!(h.app.source(), Some(&Source::File("Pictures/chart.png".into())));
    settle(&mut h);
    assert!(h.app.answer().is_some_and(|a| a.text.contains("bar chart")));
    let s = h.app.run_tool("lab_status", "{}").unwrap();
    assert!(s.contains("Last answer: A red bar chart"), "{s}");
    mem.set_camera(false);
    let mut h = host(&mem, 800, 700);
    assert!(h.app.run_tool("lab_picture_ask", r#"{"question":"q","source":"camera"}"#).unwrap_err().contains("no camera"));
}

#[test]
fn the_stop_and_refresh_tools_do_what_the_keys_do() {
    let mem = MemLab::demo();
    mem.set_slow(5);
    let mut h = host(&mem, 800, 700);
    assert!(h.app.run_tool("lab_stop", "{}").unwrap_err().contains("No job"));
    h.app.run_tool("lab_picture_make", r#"{"prompt":"a boat"}"#).unwrap();
    assert!(h.app.is_busy());
    assert_eq!(h.app.run_tool("lab_stop", "{}").unwrap(), "The job was stopped.");
    assert!(!h.app.is_busy());
    assert!(h.app.run_tool("lab_models_refresh", "{}").is_ok());
    assert!(h.app.run_tool("lab_unknown", "{}").unwrap_err().contains("no tool"));
}

// ---- the later additions (F-SDK-1060 to F-SDK-1062): two models side by side, the video tab, seeds, the strip, copying

use iyakki_ui_sdk::lab::{Every, NO_COPY};

fn tool(h: &mut Host<LabApp>, name: &str, args: &str) -> Result<String, String> {
    h.app.run_tool(name, args)
}

/// The Picture tab with a second model chosen (the cloud one) and the words typed.
fn pair_host(mem: &MemLab) -> Host<LabApp> {
    let mut h = host(mem, 1000, 1600);
    tap(&mut h, "Compare with: none");
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Enter);
    h
}

#[test]
fn two_picture_models_draw_the_same_words_one_after_the_other_and_show_side_by_side() {
    let mem = MemLab::demo();
    let mut h = pair_host(&mem);
    assert_eq!(h.app.compare(), Some(&("cloud".to_string(), "image-1".to_string())));
    assert!(has_control(&h.record(), "Compare with: image-1 on cloud") || names(&h.record()).iter().any(|n| n.starts_with("Compare with: image-1")), "{:?}", names(&h.record()));
    key(&mut h, 'e');
    type_text(&mut h, "a red barn");
    tap(&mut h, "Generate");
    // one question covers both providers, and nothing is sent before the yes
    assert!(h.app.asking() && mem.jobs_started() == 0);
    tap_last(&mut h, "Send");
    settle(&mut h);
    assert_eq!(mem.jobs_started(), 2);
    let starts = calls_with(&mem, "start picture");
    assert!(starts[0].contains("SD-Turbo on lemonade") && starts[1].contains("image-1 on cloud"), "{starts:?}");
    let seed = |s: &str| s.split("seed ").nth(1).unwrap().split(' ').next().unwrap().to_string();
    assert_eq!(seed(&starts[0]), seed(&starts[1]), "the same seed in both");
    assert_eq!((h.app.pictures().len(), h.app.pair_pictures().len()), (2, 2));
    let l = h.record();
    assert!(has_text(&l, "Side by side") && has_control(&l, "Compared picture 1: SD-Turbo on lemonade") && has_control(&l, "Compared picture 2: image-1 on cloud"), "{:?}", names(&l));
    assert_eq!(calls_with(&mem, "consent").len(), 1, "one yes, for the provider on another computer");
}

#[test]
fn a_comparison_that_fails_at_the_first_model_does_not_start_the_second() {
    let mem = MemLab::demo();
    mem.set_picture_reply(Err("The picture service is not ready.".into()));
    let mut h = host(&mem, 1000, 1600);
    tool(&mut h, "lab_compare_set", r#"{"kind":"picture","model":"image-1"}"#).unwrap();
    key(&mut h, 'e');
    type_text(&mut h, "a fox");
    tap(&mut h, "Generate");
    tap_last(&mut h, "Send");
    settle(&mut h);
    assert_eq!(mem.jobs_started(), 1);
    assert_eq!(h.app.message().unwrap().0, "The picture service is not ready.");
    assert!(h.app.pair_pictures().is_empty());
}

#[test]
fn a_no_to_the_question_drops_the_pair_and_a_model_compared_with_itself_runs_once() {
    let mem = MemLab::demo();
    let mut h = host(&mem, 1000, 1600);
    tool(&mut h, "lab_compare_set", r#"{"kind":"picture","model":"image-1"}"#).unwrap();
    key(&mut h, 'e');
    type_text(&mut h, "a fox");
    tap(&mut h, "Generate");
    tap_last(&mut h, "Cancel");
    assert_eq!(mem.jobs_started(), 0);
    tool(&mut h, "lab_compare_set", r#"{"kind":"picture","model":"SD-Turbo"}"#).unwrap();
    tap(&mut h, "Generate");
    settle(&mut h);
    assert_eq!(mem.jobs_started(), 1, "the same model twice is one run");
    assert!(h.app.pair_pictures().is_empty());
    assert_eq!(tool(&mut h, "lab_compare_set", r#"{"kind":"picture","model":"none"}"#).unwrap(), "Comparing is off.");
    assert!(h.app.compare().is_none());
}

#[test]
fn a_comparison_needs_two_models() {
    let mem = MemLab::demo();
    let mut c = Catalogue::default();
    c.pictures = vec![mem_model("lemonade", "SD-Turbo")];
    mem.set_catalogue(c);
    let mut h = host(&mem, 1000, 1600);
    h.app.open_compare();
    assert!(h.app.message().unwrap().0.contains("needs two models"));
    assert!(!h.app.asking());
}

#[test]
fn two_vision_models_answer_the_same_question_and_the_answers_stand_side_by_side() {
    let mem = MemLab::demo();
    let mut h = host(&mem, 1000, 1600);
    tool(&mut h, "lab_compare_set", r#"{"kind":"vision","model":"gpt-vision"}"#).unwrap();
    assert_eq!(h.app.tab(), Tab::Vision);
    let r = tool(&mut h, "lab_picture_ask", r#"{"question":"What is this?","source":"Pictures/a.png"}"#).unwrap();
    assert!(r.contains("the person is asked first"), "{r}");
    tap_last(&mut h, "Send");
    settle(&mut h);
    assert_eq!((mem.jobs_started(), h.app.pair_answers().len()), (2, 2));
    let l = h.record();
    assert!(has_text(&l, "Side by side") && has_text(&l, "Qwen-VL on lemonade") && has_text(&l, "gpt-vision on cloud"), "{:?}", l.texts());
}

#[test]
fn the_video_tab_says_the_honest_line_takes_frames_and_shows_an_answer_for_each() {
    let mem = MemLab::demo();
    let mut h = host(&mem, 1000, 1600);
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Right);
    assert_eq!(h.app.tab(), Tab::Video);
    let l = h.record();
    assert!(has_text(&l, "No video generation model") && has_control(&l, "Choose a video") && has_control(&l, "Frames: 4 frames, evenly"), "{:?}", l.texts());
    assert!(has_control(&l, "Ask about the frames"));
    tap(&mut h, "Choose a video");
    type_text(&mut h, "Videos/clip.mp4");
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.video_path(), "Videos/clip.mp4");
    tap(&mut h, "Frames: 4 frames, evenly");
    assert_eq!(h.app.every(), Every::Frames(8));
    key(&mut h, 'e');
    type_text(&mut h, "What moves?");
    tap(&mut h, "Ask about the frames");
    assert!(h.app.is_busy());
    assert_eq!(calls_with(&mem, "start video"), ["start video Qwen-VL on lemonade Videos/clip.mp4 Frames(8): What moves?"]);
    settle(&mut h);
    let o = h.app.video_out().unwrap();
    assert_eq!((o.frames, o.answers.len()), (8, 8));
    let l = h.record();
    assert!(has_text(&l, "0 s: Someone walks across the room.") && has_text(&l, "Answered for 8 frames"), "{:?}", l.texts());
}

#[test]
fn a_video_needs_a_file_and_a_question_and_a_provider_on_another_computer_is_asked_first() {
    let mem = MemLab::demo();
    let mut h = host(&mem, 1000, 1600);
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Right);
    h.app.go();
    assert_eq!(h.app.message().unwrap().0, "Choose a video file first.");
    assert_eq!(tool(&mut h, "lab_video_ask", r#"{"question":"x"}"#).unwrap_err(), "the path of a video file is needed");
    choose_model(&mut h, 1);
    let r = tool(&mut h, "lab_video_ask", r#"{"question":"What moves?","path":"Videos/a.mp4","every":"seconds:5"}"#).unwrap();
    assert!(r.contains("the person is asked first"), "{r}");
    assert_eq!(mem.jobs_started(), 0);
    assert!(has_text(&h.record(), "Frames of the video"));
    tap_last(&mut h, "Send");
    assert_eq!(calls_with(&mem, "consent"), ["consent cloud"]);
    assert!(calls_with(&mem, "start video")[0].contains("gpt-vision on cloud") && calls_with(&mem, "start video")[0].contains("Seconds(5)"));
    settle(&mut h);
    assert_eq!(h.app.video_out().unwrap().frames, 6);
    assert!(tool(&mut h, "lab_video_ask", r#"{"question":"x","path":"v","every":"fortnights"}"#).unwrap_err().contains("every is"));
    assert!(tool(&mut h, "lab_video_ask", r#"{"question":"x","path":"v","every":"frames:3"}"#).unwrap_err().contains("the choices are"));
}

#[test]
fn a_seed_is_reused_or_made_new_and_the_session_pictures_are_a_strip_that_shows_one() {
    let mem = MemLab::demo();
    let mut h = host(&mem, 1000, 1600);
    for words in ["a fox", "a barn", "a boat"] {
        key(&mut h, 'e');
        h.app.set_prompt(words);
        press(&mut h, UiKey::Esc);
        tap(&mut h, "Generate");
        settle(&mut h);
    }
    assert_eq!(h.app.pictures().len(), 3);
    let l = h.record();
    assert!(has_text(&l, "Pictures of this session") && has_control(&l, "Show picture 1") && has_control(&l, "Show picture 3"), "{:?}", names(&l));
    tap(&mut h, "Show picture 1");
    assert_eq!(h.app.shown(), Some(0));
    let seed1 = h.app.pictures()[0].seed;
    tap(&mut h, "Reuse seed");
    assert_eq!(h.app.message().unwrap().0, format!("The next picture uses seed {seed1}."));
    tap(&mut h, "Generate");
    settle(&mut h);
    assert!(calls_with(&mem, "start picture").last().unwrap().contains(&format!("seed {seed1} ")));
    tap(&mut h, "New seed");
    assert_eq!(h.app.message().unwrap().0, "Every picture gets a new seed.");
    assert_eq!(tool(&mut h, "lab_picture_show", r#"{"n":2}"#).unwrap(), "Picture 2 of 4 is on show.");
    assert!(tool(&mut h, "lab_picture_show", r#"{"n":9}"#).unwrap_err().contains("this session has 4"));
    assert!(tool(&mut h, "lab_seed", r#"{"action":"reuse"}"#).unwrap().contains("seed"));
    assert_eq!(tool(&mut h, "lab_seed", r#"{"action":"new"}"#).unwrap(), "Every picture gets a new seed.");
    assert!(tool(&mut h, "lab_seed", r#"{"action":"x"}"#).is_err());
}

#[test]
fn reuse_seed_without_a_picture_says_so() {
    let mem = MemLab::demo();
    let mut h = host(&mem, 1000, 1600);
    h.app.reuse_seed();
    assert_eq!(h.app.message().unwrap().0, "There is no picture to take a seed from yet.");
}

#[test]
fn the_words_the_answer_and_the_log_are_copied_and_the_log_is_cleared() {
    let mem = MemLab::demo();
    let mut h = host(&mem, 1000, 1600);
    key(&mut h, 'e');
    type_text(&mut h, "a fox in the snow");
    press(&mut h, UiKey::Esc);
    tap(&mut h, "Copy words");
    assert_eq!(mem.copied(), ["a fox in the snow"]);
    tap(&mut h, "Generate");
    settle(&mut h);
    tap(&mut h, "Copy log");
    assert!(mem.copied()[1].contains("SD-Turbo"), "{:?}", mem.copied());
    tap(&mut h, "Clear log");
    assert!(has_text(&h.record(), "No call has been made yet"));
    h.app.copy("answer");
    assert_eq!(h.app.message().unwrap().0, "There is nothing to copy: the answer is empty.");
    assert_eq!(tool(&mut h, "lab_copy", r#"{"what":"words"}"#).unwrap(), "Copied. (the words)");
    assert!(tool(&mut h, "lab_copy", r#"{"what":"x"}"#).unwrap_err().contains("the words, the answer or the log"));
    assert_eq!(tool(&mut h, "lab_log_clear", "{}").unwrap(), "The log is empty.");
    assert_eq!(NO_COPY, "This screen cannot copy to the clipboard yet.");
}

#[test]
fn the_later_tools_ask_except_showing_a_picture() {
    let t: Vec<(String, bool)> = tool_specs().into_iter().map(|t| (t.name, t.ask)).collect();
    let free: Vec<&str> = t.iter().filter(|(_, a)| !a).map(|(n, _)| n.as_str()).collect();
    assert_eq!(free, ["lab_status", "lab_models", "lab_log", "lab_picture_show"]);
    assert_eq!(t.len(), 17);
    assert!(t.iter().filter(|(_, a)| *a).count() == 13);
    assert_eq!(tool(&mut host(&MemLab::demo(), 800, 700), "lab_compare_set", r#"{"kind":"colour","model":"x"}"#).unwrap_err(), "the kind is picture or vision");
}

fn later(name: &str, h: &mut Host<LabApp>) {
    match name {
        "compared" => {
            tool(h, "lab_compare_set", r#"{"kind":"picture","model":"image-1"}"#).unwrap();
            h.app.set_prompt("a red barn");
            h.app.go();
            h.event(&UiEvent::Key(UiKey::Char('y')));
            settle(h);
        }
        "answers" => {
            tool(h, "lab_compare_set", r#"{"kind":"vision","model":"gpt-vision"}"#).unwrap();
            tool(h, "lab_picture_ask", r#"{"question":"What is this?","source":"Pictures/a.png"}"#).unwrap();
            h.event(&UiEvent::Key(UiKey::Char('y')));
            settle(h);
        }
        "video" => {
            press(h, UiKey::Right);
            press(h, UiKey::Right);
        }
        "video-done" => {
            tool(h, "lab_video_ask", r#"{"question":"What moves?","path":"Videos/a.mp4"}"#).unwrap();
            settle(h);
        }
        "strip" => {
            for words in ["a fox", "a barn"] {
                h.app.set_prompt(words);
                h.app.go();
                settle(h);
            }
        }
        _ => unreachable!(),
    }
}

const LATER: [&str; 5] = ["compared", "answers", "video", "video-done", "strip"];

#[test]
fn every_control_of_the_later_additions_is_named_inside_the_pane_and_big_enough_at_every_size_and_text_size() {
    for (_, w, hh) in SIZES {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                for name in LATER {
                    let mem = MemLab::demo();
                    let mut h = host(&mem, w, hh);
                    h.touch = touch;
                    h.text_scale = scale;
                    later(name, &mut h);
                    let l = h.record();
                    for n in l.a11y() {
                        assert!(!n.name.is_empty(), "a control has no name at {name} {w}x{hh}, text x{scale}");
                        assert!(n.rect.x >= -0.5 && n.rect.y >= -0.5 && n.rect.x + n.rect.w <= w as f32 + 0.5 && n.rect.y + n.rect.h <= hh as f32 + 0.5, "`{}` leaves the pane at {name} {w}x{hh}, text x{scale}: {:?}", n.name, n.rect);
                        if touch && matches!(n.role, Role::Button | Role::ListItem | Role::Tab) && n.name != "Scroll bar" {
                            assert!(n.rect.h >= 44.0 - 0.5, "`{}` is {} high on touch at {name} {w}x{hh}, text x{scale}", n.name, n.rect.h);
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn the_frames_of_the_later_additions_match_their_golden_files() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for (size, w, hh) in SIZES {
        for name in LATER {
            let mem = MemLab::demo();
            let mut h = host(&mem, w, hh);
            later(name, &mut h);
            golden(&dir, name, size, &h.record().to_text());
        }
    }
}

// ---- F-SDK-3121: the clipboard as a source, the answer as it streams in, the log in a box

#[test]
fn the_clipboard_is_a_private_source_asked_every_time_and_a_picture_on_it_is_needed() {
    let mem = MemLab::demo();
    let mut h = host(&mem, 800, 700);
    press(&mut h, UiKey::Right);
    tap(&mut h, "Clipboard");
    assert!(has_text(&h.record(), "Use the clipboard picture?"));
    tap_last(&mut h, "Cancel");
    assert_eq!(h.app.source(), None);
    tap(&mut h, "Clipboard");
    tap_last(&mut h, "Allow");
    assert_eq!(h.app.source(), Some(&Source::Clipboard));
    // nothing on the clipboard: the port's sentence is shown and nothing started
    mem.set_clipboard_picture(false);
    h.app.set_question("What is this?");
    h.app.go();
    assert_eq!(h.app.message().unwrap().0, iyakki_ui_sdk::lab::NO_CLIPBOARD_PICTURE);
    assert_eq!(mem.jobs_started(), 0);
    mem.set_clipboard_picture(true);
    h.app.go();
    settle(&mut h);
    assert!(h.app.answer().is_some());
    assert_eq!(calls_with(&mem, "from the clipboard").len(), 1);
    // the chat tool names it too and still asks the person on the screen first
    let mut h = host(&mem, 800, 700);
    assert!(tool(&mut h, "lab_picture_ask", r#"{"question":"What is this?","source":"clipboard"}"#).unwrap().contains("allow it"));
}

#[test]
fn the_words_of_an_answer_show_while_it_is_asked_and_are_gone_when_it_ends() {
    let mem = MemLab::demo();
    mem.set_slow(3);
    mem.set_vision_reply(Ok("A red square on a table.".into()));
    mem.set_clipboard_picture(true);
    let mut h = host(&mem, 800, 900);
    press(&mut h, UiKey::Right);
    tap(&mut h, "Clipboard");
    tap_last(&mut h, "Allow");
    h.app.set_question("What is this?");
    h.app.go();
    h.tick(100);
    h.tick(200);
    let l = h.record();
    assert!(has_text(&l, "Answer so far") && has_text(&l, "A red square"), "{:?}", l.texts());
    assert!(!has_text(&l, "table."));
    settle(&mut h);
    let l = h.record();
    assert!(!has_text(&l, "Answer so far") && has_text(&l, "A red square on a table."));
}

#[test]
fn a_long_log_shows_six_lines_and_the_buttons_move_the_box() {
    let mem = MemLab::demo();
    let mut h = host(&mem, 1000, 1800);
    for i in 0..9 {
        h.app.set_prompt(&format!("picture number {i}"));
        h.app.go();
        settle(&mut h);
    }
    let l = h.record();
    assert!(has_text(&l, "Log, lines 4-9 of 9"), "{:?}", l.texts());
    tap(&mut h, "Earlier lines");
    let l = h.record();
    assert!(has_text(&l, "Log, lines 1-6 of 9"), "{:?}", l.texts());
    assert!(has_control(&l, "Later lines"));
    tap(&mut h, "Later lines");
    assert!(has_text(&h.record(), "Log, lines 4-9 of 9"));
    tap(&mut h, "Clear log");
    let l = h.record();
    assert!(has_text(&l, "No call has been made yet") && !has_control(&l, "Earlier lines"));
}

// ---- the Browse file picker (F-SDK-7422): a PathField over the files port

#[test]
fn browse_in_the_picture_file_form_opens_the_chooser_and_the_file_chosen_fills_the_path_and_becomes_the_source() {
    let mem = MemLab::demo();
    let mut h = host(&mem, 800, 700);
    press(&mut h, UiKey::Right);
    tap(&mut h, "From a file");
    assert!(!h.app.chooser_open());
    tap(&mut h, "Browse for Path");
    assert!(h.app.chooser_open());
    let l = h.record();
    assert!(has_control(&l, "Pictures/") && has_control(&l, "Videos/"), "{:?}", names(&l));
    tap(&mut h, "Pictures/");
    tap(&mut h, "fox.jpg");
    assert!(!h.app.chooser_open(), "the chooser closes with the choice");
    // the form is still there with the path in it; Use takes it
    assert!(has_control(&h.record(), "Use"));
    tap(&mut h, "Use");
    assert_eq!(h.app.source(), Some(&Source::File("Pictures/fox.jpg".into())));
    // the app only chose a path: the file itself was never read through the port
    assert!(calls_with(&mem, "read").is_empty());
}

#[test]
fn browse_for_the_video_file_chooses_a_video_and_escape_closes_the_chooser_before_the_form() {
    let mem = MemLab::demo();
    let mut h = host(&mem, 800, 700);
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Right);
    assert_eq!(h.app.tab(), Tab::Video);
    tap(&mut h, "Choose a video");
    tap(&mut h, "Browse for Path");
    assert!(h.app.chooser_open());
    // Esc leaves the chooser first and keeps the form; a second Esc closes the form
    press(&mut h, UiKey::Esc);
    assert!(!h.app.chooser_open() && has_control(&h.record(), "Use"));
    tap(&mut h, "Browse for Path");
    tap(&mut h, "Videos/");
    tap(&mut h, "clip.mp4");
    tap(&mut h, "Use");
    assert_eq!(h.app.video_path(), "Videos/clip.mp4");
    assert_eq!(h.app.source(), None, "a video path is not a picture source");
}

#[test]
fn a_host_with_no_file_browser_says_so_in_words_and_the_path_can_still_be_typed() {
    let mem = MemLab::demo();
    mem.set_no_files();
    let mut h = host(&mem, 800, 700);
    press(&mut h, UiKey::Right);
    tap(&mut h, "From a file");
    tap(&mut h, "Browse for Path");
    assert!(!h.app.chooser_open());
    assert!(has_text(&h.record(), "Browsing files is not available here"), "{:?}", h.record().texts());
    type_text(&mut h, "Pictures/chart.png");
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.source(), Some(&Source::File("Pictures/chart.png".into())));
}

/// Every control of the open Browse chooser (F-SDK-7422) is a finger target at 360 x 740 and answers one tap: a fresh screen for each control, the chooser opened as
/// the person opens it, one tap on that control's centre. Nothing panics.
#[test]
fn every_control_of_the_browse_chooser_is_a_finger_target_and_answers_one_tap() {
    fn chooser(mem: &MemLab) -> Host<LabApp> {
        let mut h = host(mem, 360, 740);
        h.touch = true;
        press(&mut h, UiKey::Right);
        tap(&mut h, "From a file");
        tap(&mut h, "Browse for Path");
        assert!(h.app.chooser_open());
        h
    }
    let mem = MemLab::demo();
    let frame = chooser(&mem).record();
    let taps: Vec<(String, Role, (f32, f32), f32)> = frame
        .ops
        .iter()
        .filter_map(|o| if let Op::Hit(r, hit) = o { (r.w > 0.0 && r.h > 0.0).then(|| (hit.name.clone(), hit.role, (r.x + r.w / 2.0, r.y + r.h / 2.0), r.h)) } else { None })
        .collect();
    assert!(taps.len() >= 3, "the chooser has its folders and its buttons: {:?}", names(&frame));
    for (name, role, _, h) in &taps {
        if matches!(role, Role::Button | Role::ListItem) {
            assert!(*h >= 44.0 - 0.5, "`{name}` is {h} high on touch");
        }
    }
    for (_, _, (x, y), _) in taps {
        let mut h = chooser(&mem);
        h.mouse(x, y, Phase::Down, 0);
        h.mouse(x, y, Phase::Up, 60);
    }
}


/// F-SDK-7495: the second keyboard-walk key (F6, Ctrl+Tab) reaches every button and tab of the first frame, Shift goes back, Enter uses the one the ring
/// is on and Esc takes it away (that the app is never told the key is the SDK host test `second_walk_tests`).
#[test]
fn the_second_walk_key_reaches_every_button_and_esc_takes_the_ring_away() {
    iyakki_ui_sdk::walktest::assert_second_key_walk(&mut host(&MemLab::demo(), 800, 700));
}

// ---- lane labcam (owner, 2026-12-16; KI-25100, KI-25101): the toolbar is icons, and a still from a camera is a picture source. Written before the code.

fn vision_host(mem: &MemLab, w: u32, hh: u32, scale: f32) -> Host<LabApp> {
    let mut h = host(mem, w, hh);
    h.text_scale = scale;
    press(&mut h, UiKey::Right);
    h
}

fn icons_drawn(l: &DisplayList) -> usize {
    l.ops.iter().filter(|o| matches!(o, Op::Path { .. })).count()
}

/// Every control of the Vision tab by the name the screen reader and `input click` know it by (they are the names the tab had before the icons).
const VISION_NAMES: [&str; 11] = ["Picture", "Vision", "Video", "From a file", "Camera", "Clipboard", "Describe this picture", "Read the text", "What is wrong with this screenshot?", "List the objects", "Ask"];

#[test]
fn the_vision_toolbar_is_icons_and_every_older_name_is_still_there() {
    let mem = MemLab::demo();
    let mut h = vision_host(&mem, 1280, 800, 1.0);
    let l = h.record();
    for n in VISION_NAMES {
        assert!(has_control(&l, n), "no control named {n}: {:?}", names(&l));
    }
    assert!(names(&l).iter().any(|n| n.starts_with("Model: ")) && has_control(&l, "Stop") && has_control(&l, "Read model lists"), "{:?}", names(&l));
    // the three tabs, the four sources, Ask, Stop, the model and the refresh each wear a picture
    assert!(icons_drawn(&l) >= 12, "only {} pictures", icons_drawn(&l));
    // the words are still drawn at a wide window
    assert!(has_text(&l, "From a file") && has_text(&l, "Ask"), "{:?}", l.texts());
}

#[test]
fn the_picture_and_video_toolbars_wear_icons_too_and_keep_their_names() {
    let mem = MemLab::demo();
    let mut h = host(&mem, 1280, 900);
    let l = h.record();
    for n in ["Generate", "Stop", "Save picture", "Read model lists"] {
        assert!(has_control(&l, n), "no control named {n}: {:?}", names(&l));
    }
    assert!(icons_drawn(&l) >= 8, "only {} pictures", icons_drawn(&l));
    assert!(names(&l).iter().any(|n| n.starts_with("Compare with")), "{:?}", names(&l));
}

#[test]
fn no_label_of_the_lab_toolbar_is_cut_or_overlapped_from_360x800_to_2560x1600_and_text_1x_to_3x() {
    for (w, hh) in [(360u32, 800u32), (800, 480), (1280, 720), (2560, 1600)] {
        for scale in [1.0f32, 2.0, 3.0] {
            for tab in 0..3 {
                let mem = MemLab::demo();
                let mut h = host(&mem, w, hh);
                h.text_scale = scale;
                for _ in 0..tab {
                    press(&mut h, UiKey::Right);
                }
                let l = h.record();
                let btn: Vec<_> = l.a11y().into_iter().filter(|n| matches!(n.role, Role::Button | Role::Tab)).collect();
                for n in &btn {
                    assert!(n.rect.x >= -0.5 && n.rect.right() <= w as f32 + 0.5, "`{}` leaves the pane at {w}x{hh} x{scale}: {:?}", n.name, n.rect);
                }
                assert!(!l.texts().iter().any(|t| t.ends_with('\u{2026}') && btn.iter().any(|n| labicons::icon_for(&n.name).is_some() && n.name.len() > 3 && n.name.starts_with(t.trim_end_matches('\u{2026}')))), "a label of an icon button is cut at {w}x{hh} x{scale}: {:?}", l.texts());
                for (i, a) in btn.iter().enumerate() {
                    for b in btn.iter().skip(i + 1) {
                        let inter = a.rect.x < b.rect.right() - 0.5 && b.rect.x < a.rect.right() - 0.5 && a.rect.y < b.rect.bottom() - 0.5 && b.rect.y < a.rect.bottom() - 0.5;
                        assert!(!inter, "`{}` and `{}` overlap at {w}x{hh} x{scale} tab {tab}", a.name, b.name);
                    }
                }
            }
        }
    }
}

#[test]
fn a_button_with_no_room_for_its_words_is_its_picture_alone_and_still_named() {
    let mem = MemLab::demo();
    let mut h = vision_host(&mem, 360, 800, 3.0);
    let l = h.record();
    for n in ["From a file", "Camera", "Clipboard"] {
        let node = l.a11y().into_iter().find(|x| x.name == n).unwrap_or_else(|| panic!("no {n}: {:?}", names(&l)));
        assert!(node.rect.w <= 360.5, "{n} {:?}", node.rect);
    }
}

fn camera_ready(mem: &MemLab, w: u32, hh: u32) -> Host<LabApp> {
    let mut h = vision_host(mem, w, hh, 1.0);
    tap(&mut h, "Camera");
    tap_last(&mut h, "Allow");
    tap(&mut h, "Describe this picture");
    h
}

#[test]
fn from_a_camera_takes_one_still_from_the_core_and_logs_it_without_the_picture_and_writes_no_file() {
    let mem = MemLab::demo();
    mem.set_cameras(&["video0: HD 4MP WEBCAM"]);
    let mut h = camera_ready(&mem, 1280, 800);
    assert_eq!(h.app.source(), Some(&Source::Camera));
    assert!(mem.camera_stills().is_empty(), "nothing is taken before Ask");
    tap(&mut h, "Ask");
    settle(&mut h);
    assert_eq!(mem.camera_stills(), vec![String::new()], "one still, from the usual camera");
    assert!(h.app.answer().is_some(), "the model answered about the still");
    let log = mem.log_lines().join("\n");
    assert!(log.contains("camera, one still"), "{log}");
    assert!(!log.contains("PNG") && !log.contains("base64") && !log.contains("JFIF"), "no picture in the log: {log}");
    assert_eq!(mem.files_written(), 0, "the still is held in memory only");
}

#[test]
fn with_several_cameras_the_person_chooses_one_and_that_one_takes_the_still() {
    let mem = MemLab::demo();
    mem.set_cameras(&["video0: HD 4MP WEBCAM", "video2: USB Document camera"]);
    let mut h = vision_host(&mem, 1280, 800, 1.0);
    tap(&mut h, "Camera");
    tap_last(&mut h, "Allow");
    assert!(has_text(&h.record(), "Which camera?"), "{:?}", h.record().texts());
    assert!(has_text(&h.record(), "USB Document camera"));
    tap_last(&mut h, "video2: USB Document camera");
    assert_eq!(h.app.source(), Some(&Source::Camera));
    tap(&mut h, "Describe this picture");
    tap(&mut h, "Ask");
    settle(&mut h);
    assert_eq!(mem.camera_stills(), vec!["video2: USB Document camera".to_string()]);
}

// ---- lane labcam2 (owner, 2026-12-17; KI-37903): the three reasons a camera cannot be used are three different sentences. Written before the code.
#[test]
fn a_camera_the_person_has_switched_off_is_told_as_permission_not_as_no_camera() {
    let mem = MemLab::demo();
    mem.set_cameras(&["video0: HP True Vision HD Camera"]);
    mem.set_camera_state(CameraState::NotAllowed);
    let mut h = vision_host(&mem, 800, 700, 1.0);
    tap(&mut h, "Camera");
    assert!(h.app.source().is_none() && !h.app.asking());
    let m = h.app.message().cloned().expect("a message");
    assert!(!m.1 && m.0.contains("permission") && m.0.contains("Settings") && !m.0.contains("no camera"), "{m:?}");
    // the chat tool says the same
    let e = h.app.run_tool("lab_picture_source", r#"{"source":"camera"}"#).unwrap_err();
    assert!(e.contains("permission") && e.contains("Settings"), "{e}");
}

#[test]
fn no_camera_found_and_camera_permission_off_are_different_sentences() {
    let none = MemLab::demo();
    none.set_camera(false);
    let mut h = vision_host(&none, 800, 700, 1.0);
    tap(&mut h, "Camera");
    let a = h.app.message().cloned().expect("a message").0;
    let off = MemLab::demo();
    off.set_camera_state(CameraState::NotAllowed);
    let mut h2 = vision_host(&off, 800, 700, 1.0);
    tap(&mut h2, "Camera");
    let b = h2.app.message().cloned().expect("a message").0;
    assert_ne!(a, b);
    assert!(a.contains("no camera"), "{a}");
}

#[test]
fn with_no_camera_the_button_says_so_in_words_and_nothing_is_chosen() {
    let mem = MemLab::demo();
    mem.set_camera(false);
    let mut h = vision_host(&mem, 800, 700, 1.0);
    tap(&mut h, "Camera");
    assert!(h.app.source().is_none() && !h.app.asking());
    let m = h.app.message().cloned().expect("a message");
    assert!(!m.1 && m.0.contains("no camera"), "{m:?}");
    assert!(mem.camera_stills().is_empty());
}

#[test]
fn a_refused_permission_is_said_in_words_and_no_picture_is_kept() {
    let mem = MemLab::demo();
    mem.set_cameras(&["video0: HD 4MP WEBCAM"]);
    // the person says no to the question of the Lab
    let mut h = vision_host(&mem, 800, 700, 1.0);
    tap(&mut h, "Camera");
    tap_last(&mut h, "Cancel");
    assert!(h.app.source().is_none());
    assert!(h.app.message().is_some_and(|m| m.0.contains("camera was not allowed")), "{:?}", h.app.message());
    // the core refuses at the moment of the still (the access card was refused, or the camera is busy)
    mem.refuse_camera("The camera was not allowed. Nothing was taken.");
    let mut h = camera_ready(&mem, 800, 700);
    tap(&mut h, "Ask");
    settle(&mut h);
    let m = h.app.message().cloned().expect("a message");
    assert!(!m.1 && m.0.contains("not allowed"), "{m:?}");
    assert!(h.app.answer().is_none());
    assert!(mem.camera_stills().is_empty() && mem.files_written() == 0);
}

#[test]
fn the_source_tool_chooses_the_camera_through_the_same_question_and_asks_the_assistant_s_person() {
    let t: Vec<(String, bool)> = tool_specs().into_iter().map(|t| (t.name, t.ask)).collect();
    assert!(t.iter().any(|(n, a)| n == "lab_picture_source" && *a), "{t:?}");
    let mem = MemLab::demo();
    mem.set_cameras(&["video0: HD 4MP WEBCAM"]);
    let mut h = host(&mem, 800, 700);
    let r = tool(&mut h, "lab_picture_source", r#"{"source":"camera"}"#).unwrap();
    assert!(r.contains("asked"), "{r}");
    assert!(h.app.asking() && h.app.source().is_none(), "the person's Allow is needed, a tool never grants the camera");
    tap_last(&mut h, "Allow");
    assert_eq!(h.app.source(), Some(&Source::Camera));
    mem.set_camera(false);
    let mut h = host(&mem, 800, 700);
    assert!(tool(&mut h, "lab_picture_source", r#"{"source":"camera"}"#).unwrap_err().contains("no camera"));
    assert!(tool(&mut h, "lab_picture_source", "{}").is_err());
}

// ---- lane labfix (owner photo from the HP, 2026-12-17): the default vision model, where it runs, the parked Screen source and the clipboard list

/// A catalogue with a model on the local Lemonade, one on a Lemonade on another computer (the GPU server) and one in the cloud; `named` is what the core says is the default.
fn two_servers(named: Option<(&str, &str)>) -> MemLab {
    let mem = MemLab::demo();
    let mut c = mem.clone().catalogue();
    let base = c.vision[0].clone();
    let at = |provider: &str, model: &str, remote: bool, place: &'static str| LabModel { provider: provider.into(), model: model.into(), remote, place, ..base.clone() };
    c.vision = vec![at("lemonade-local", "Gemma-3-4b-it-GGUF", false, "this computer"), at("cloud", "gpt-vision", true, "the internet"), at("lemonade", "Gemma-4-E2B-it-GGUF", true, "the network")];
    c.vision_default = named.map(|(p, m)| (p.to_string(), m.to_string()));
    mem.set_catalogue(c);
    mem
}

#[test]
fn the_lab_starts_with_the_vision_model_the_settings_name_and_the_button_says_where_it_runs() {
    let mem = two_servers(Some(("lemonade", "Gemma-4-E2B-it-GGUF")));
    let mut h = vision_host(&mem, 1280, 800, 1.0);
    assert_eq!(h.app.vision_model().map(|m| (m.provider, m.model)), Some(("lemonade".into(), "Gemma-4-E2B-it-GGUF".into())));
    let l = h.record();
    assert!(has_control(&l, "Model: Gemma-4-E2B-it-GGUF on lemonade (another computer)"), "{:?}", names(&l));
}

#[test]
fn a_named_model_on_this_computer_says_so_and_a_named_model_that_is_not_listed_is_not_used() {
    let mem = two_servers(Some(("lemonade-local", "Gemma-3-4b-it-GGUF")));
    let mut h = vision_host(&mem, 1280, 800, 1.0);
    assert!(has_control(&h.record(), "Model: Gemma-3-4b-it-GGUF on lemonade-local (this computer)"), "{:?}", names(&h.record()));
    // a setting that is not in the lists: the first of the list, which is the server on the network
    let mem = two_servers(Some(("lemonade", "Not-there")));
    let h = vision_host(&mem, 1280, 800, 1.0);
    assert_eq!(h.app.vision_model().map(|m| m.model), Some("Gemma-4-E2B-it-GGUF".into()));
    // nothing named: the same first of the list, never the local one by habit
    let mem = two_servers(None);
    let h = vision_host(&mem, 1280, 800, 1.0);
    assert_eq!(h.app.vision_model().map(|m| m.provider), Some("lemonade".into()));
}

#[test]
fn the_model_chooser_lists_the_servers_on_the_network_first_says_where_each_runs_and_a_pick_stays_in_the_lab() {
    let mem = two_servers(Some(("lemonade", "Gemma-4-E2B-it-GGUF")));
    let mut h = vision_host(&mem, 1280, 900, 1.0);
    key(&mut h, 'm');
    let l = h.record();
    let rows: Vec<String> = l.texts().into_iter().filter(|t| t.contains(" \u{b7} ")).map(String::from).collect();
    assert!(rows[0].contains("Gemma-4-E2B-it-GGUF") && rows[0].contains("another computer"), "{rows:?}");
    assert!(rows[1].contains("Gemma-3-4b-it-GGUF") && rows[1].contains("this computer"), "{rows:?}");
    assert!(rows[2].contains("gpt-vision") && rows[2].contains("the internet"), "{rows:?}");
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.vision_model().map(|m| m.model), Some("Gemma-3-4b-it-GGUF".into()));
    // the pick is the Lab's own: the port was only asked to read the lists and to check the model, never to change a Settings model (KI-37900)
    assert!(mem.calls().iter().all(|c| c == "catalogue" || c.starts_with("check_vision")), "{:?}", mem.calls());
}

#[test]
fn the_screen_source_is_parked_no_button_and_the_tools_refuse_it_in_words() {
    let mem = MemLab::demo();
    let mut h = vision_host(&mem, 1280, 800, 1.0);
    assert!(!has_control(&h.record(), "Screen") && has_control(&h.record(), "From a file") && has_control(&h.record(), "Camera") && has_control(&h.record(), "Clipboard"));
    for (t, a) in [("lab_picture_source", r#"{"source":"screen"}"#), ("lab_picture_ask", r#"{"question":"q","source":"Screen"}"#)] {
        let e = h.app.run_tool(t, a).unwrap_err();
        assert!(e.contains("screen") && e.contains("parked") && e.contains("camera"), "{e}");
        assert!(h.app.source().is_none() && !h.app.asking() && !h.app.is_busy());
    }
    // the kept code still works when it is switched on
    h.app.set_screen_source(true);
    assert!(has_control(&h.record(), "Screen"));
    assert!(h.app.run_tool("lab_picture_source", r#"{"source":"screen"}"#).unwrap().contains("asked"));
}

fn three_pictures() -> MemLab {
    let mem = MemLab::demo();
    mem.set_clipboard_pictures(&[(800, 600), (640, 480), (1024, 768)]);
    mem
}

#[test]
fn the_clipboard_source_lists_the_pictures_and_the_person_picks_one_with_the_keyboard() {
    let mem = three_pictures();
    let mut h = vision_host(&mem, 1280, 900, 1.0);
    tap(&mut h, "Clipboard");
    tap_last(&mut h, "Allow");
    let l = h.record();
    assert!(has_text(&l, "Which picture?") && has_text(&l, "Picture 1 (newest) \u{b7} 800 x 600") && has_text(&l, "Picture 2 \u{b7} 640 x 480") && has_text(&l, "Picture 3 \u{b7} 1024 x 768"), "{:?}", l.texts());
    assert_eq!(h.app.source(), None, "nothing is chosen before the pick");
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.source(), Some(&Source::Clipboard));
    assert_eq!(mem.clipboard_chosen(), Some(1));
    assert!(has_text(&h.record(), "Picture: the clipboard, Picture 2"), "{:?}", h.record().texts());
}

#[test]
fn the_clipboard_list_can_be_picked_by_touch_and_cancel_keeps_the_old_source() {
    let mem = three_pictures();
    let mut h = vision_host(&mem, 360, 800, 1.0);
    tap(&mut h, "Clipboard");
    tap_last(&mut h, "Allow");
    tap_last(&mut h, "Cancel");
    assert_eq!(h.app.source(), None);
    assert_eq!(mem.clipboard_chosen(), None);
    tap(&mut h, "Clipboard");
    tap_last(&mut h, "Allow");
    tap(&mut h, "Picture 3 \u{b7} 1024 x 768 \u{b7} 3.0 MB");
    assert_eq!(mem.clipboard_chosen(), Some(2));
    assert_eq!(h.app.source(), Some(&Source::Clipboard));
}

#[test]
fn an_empty_clipboard_history_says_what_to_do() {
    let mem = MemLab::demo();
    mem.set_clipboard_pictures(&[]);
    let mut h = vision_host(&mem, 800, 700, 1.0);
    tap(&mut h, "Clipboard");
    tap_last(&mut h, "Allow");
    assert_eq!(h.app.source(), None);
    assert_eq!(h.app.message().map(|m| m.0.as_str()), Some("The clipboard holds no picture. Copy a picture, then come back."));
}

#[test]
fn the_clipboard_tool_takes_a_number_and_still_asks_the_person_first() {
    let mem = three_pictures();
    let mut h = vision_host(&mem, 1280, 900, 1.0);
    let r = h.app.run_tool("lab_picture_source", r#"{"source":"clipboard:3"}"#).unwrap();
    assert!(r.contains("asked"), "{r}");
    assert!(h.app.asking() && h.app.source().is_none() && mem.clipboard_chosen().is_none(), "a tool never grants it");
    tap_last(&mut h, "Allow");
    assert_eq!((mem.clipboard_chosen(), h.app.source()), (Some(2), Some(&Source::Clipboard)), "the number skips the list");
    assert!(h.app.run_tool("lab_picture_source", r#"{"source":"clipboard:9"}"#).is_ok());
    tap_last(&mut h, "Allow");
    assert!(h.app.message().is_some_and(|m| !m.1 && m.0.contains("no number 9")), "{:?}", h.app.message());
    assert!(h.app.run_tool("lab_picture_source", r#"{"source":"clipboard:zero"}"#).unwrap_err().contains("number"));
    // a file whose name starts with the word is a file
    assert!(h.app.run_tool("lab_picture_source", r#"{"source":"clipboard-notes.png"}"#).unwrap().contains("file"));
}

#[test]
fn a_port_that_cannot_list_the_clipboard_keeps_the_old_newest_picture_source() {
    let mem = MemLab::demo();
    mem.set_clipboard_picture(true);
    let mut h = vision_host(&mem, 800, 700, 1.0);
    tap(&mut h, "Clipboard");
    tap_last(&mut h, "Allow");
    assert_eq!(h.app.source(), Some(&Source::Clipboard));
    assert_eq!(mem.clipboard_chosen(), None);
}

// ---- row F-LAB-07, written before the code (TDD-RULE): a split view on every tab. Wide and medium: the controls in the left 30%, the result in the right 70%.
// Narrow (under about 700 logical pixels): the two stack, controls on top.

/// The most the page keeps free on each side of the content at these sizes.
const SIDE_GUTTER: f32 = 16.0;
const SPLIT_WIDE: [(u32, u32); 2] = [(1280, 720), (800, 480)];

/// The part a tab shows the result in, and the control that begins the work: after one run of the tab.
fn run_tab(tab: usize, w: u32, hh: u32) -> (Host<LabApp>, &'static str, &'static str) {
    let mem = MemLab::demo();
    match tab {
        0 => {
            let mut h = host(&mem, w, hh);
            key(&mut h, 'e');
            type_text(&mut h, "a fox in the snow");
            tap(&mut h, "Generate");
            settle(&mut h);
            (h, "Generate", "Picture 1 of")
        }
        1 => {
            mem.set_cameras(&["video0: HD 4MP WEBCAM"]);
            let mut h = camera_ready(&mem, w, hh);
            tap(&mut h, "Ask");
            settle(&mut h);
            (h, "Ask", "Answer text")
        }
        _ => {
            let mut h = host(&mem, w, hh);
            press(&mut h, UiKey::Right);
            press(&mut h, UiKey::Right);
            tap(&mut h, "Choose a video");
            type_text(&mut h, "Videos/clip.mp4");
            press(&mut h, UiKey::Enter);
            key(&mut h, 'e');
            type_text(&mut h, "What moves?");
            tap(&mut h, "Ask about the frames");
            settle(&mut h);
            (h, "Ask about the frames", "Video answers")
        }
    }
}

fn rect_of(l: &DisplayList, start: &str) -> iyakki_ui_sdk::geom::Rect {
    l.a11y().into_iter().find(|n| n.name.starts_with(start)).unwrap_or_else(|| panic!("no `{start}`: {:?}", names(l))).rect
}

#[test]
fn on_every_tab_a_wide_window_has_the_controls_in_thirty_percent_and_the_result_in_seventy() {
    for tab in 0..3 {
        for (w, hh) in SPLIT_WIDE {
            let (mut h, go, result) = run_tab(tab, w, hh);
            let l = h.record();
            let (w, ctl, media) = (w as f32, rect_of(&l, go), rect_of(&l, result));
            let g = 0.3 * w + SIDE_GUTTER; // the controls' share of the content, which starts one gutter in
            assert!(ctl.right() <= g + 1.0, "tab {tab} {w}: `{go}` {ctl:?} leaves the left 30%");
            assert!(media.x >= 0.3 * w - 1.0, "tab {tab} {w}: the result {media:?} starts in the controls' column");
            assert!(media.w > 0.45 * w, "tab {tab} {w}: the result {media:?} does not use the 70%");
            assert!(media.right() <= w + 1.0, "tab {tab} {w}: the result leaves the window");
            // every button of the tab sits in the left column (the way through the results, Older and Newer and the strip, belongs to the result)
            let wide: Vec<_> = l.a11y().into_iter().filter(|n| n.role == Role::Button && n.rect.y > 60.0 && n.rect.right() > g + 1.0 && !matches!(n.name.as_str(), "Older" | "Newer" | "Scroll bar") && !n.name.starts_with("Show picture")).map(|n| format!("{} {:?}", n.name, n.rect)).collect();
            assert!(wide.is_empty(), "tab {tab} {w}: buttons outside the left 30%: {wide:?}");
        }
    }
}

#[test]
fn on_every_tab_a_narrow_window_stacks_the_result_under_the_controls() {
    for tab in 0..3 {
        let (mut h, go, result) = run_tab(tab, 360, 740);
        let l = h.record();
        let (ctl, media) = (rect_of(&l, go), rect_of(&l, result));
        assert!(media.y > ctl.y, "tab {tab}: the result {media:?} is not under `{go}` {ctl:?}");
        assert!(media.x < 60.0 && media.right() <= 361.0, "tab {tab}: stacked, the result uses the width: {media:?}");
    }
}

#[test]
fn the_picture_keeps_its_own_proportions_in_the_right_area() {
    for (w, hh) in SPLIT_WIDE {
        let (mut h, _, result) = run_tab(0, w, hh);
        let r = rect_of(&h.record(), result);
        // the demo picture is 32x24
        assert!((r.w / r.h - 32.0 / 24.0).abs() < 0.05, "{w}: stretched {r:?}");
        assert!(r.w > 0.3 * w as f32, "{w}: the picture is small {r:?}");
    }
}
