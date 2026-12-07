//! The behaviour tests of DEV TOOLS as an SDK app. Every test of the older tile (`iyakki-tile-devtools`, `src/fake_tests.rs`) is ported one by one onto
//! `Host` and `MemDevTools` (the first block, named after theirs); then what the SDK adds: every control named, inside the pane and 44 high on touch at
//! three sizes and text 1x and 3x on every tool, the source rules, golden frames at three sizes and Material skins, and the shared scroll harness over
//! the tool list, the page with its output and a box with many lines. The comparison with the older tile is in `tests/parity.rs`.

use std::path::Path;

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::Role;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Mods, Phase, UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;

use super::*;

const SIZES: [(&str, u32, u32); 3] = [("360x740", 360, 740), ("800x480", 800, 480), ("1280x720", 1280, 720)];

fn app(mem: &MemDevTools) -> DevToolsApp {
    DevToolsApp::new(Box::new(mem.clone()))
}

fn host_look(mem: &MemDevTools, look: Look, w: u32, h: u32) -> Host<DevToolsApp> {
    Host::new(app(mem), look, Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

fn host(mem: &MemDevTools, w: u32, h: u32) -> Host<DevToolsApp> {
    host_look(mem, Look::default(), w, h)
}

fn center_of(l: &DisplayList, name: &str) -> (f32, f32) {
    l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).unwrap_or_else(|| panic!("no control named {name}: {:?}", names(l)))
}

fn tap(h: &mut Host<DevToolsApp>, name: &str) {
    let l = h.record();
    let (x, y) = center_of(&l, name);
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

fn press(h: &mut Host<DevToolsApp>, k: UiKey) -> Flow {
    h.event(&UiEvent::Key(k))
}

fn type_text(h: &mut Host<DevToolsApp>, t: &str) {
    h.event(&UiEvent::Text(t.into()));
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

/// Run button `act` of tool `tool` on `input` (and `aux`), as the older tile's `run` helper did.
fn run(a: &mut DevToolsApp, tool: usize, input: &str, aux: &str, act: usize) {
    a.select(tool);
    a.set_input(input);
    a.set_aux(aux);
    a.run(act);
}

// ---- the tests of the older tile, ported one by one ----

#[test]
fn a_text_tool_runs_without_touching_the_port() {
    let mem = MemDevTools::new();
    let mut a = app(&mem);
    run(&mut a, 0, "{\"b\":1,\"a\":2}", "", 3);
    assert!(!a.output().err && a.output().text.find("\"a\"") < a.output().text.find("\"b\""), "{}", a.output().text);
    assert!(mem.audit().is_empty() && mem.saved().is_empty() && mem.calls().is_empty());
}

#[test]
fn at_path_reads_the_file_through_the_port_and_a_refusal_is_the_output() {
    let mem = MemDevTools::new();
    mem.add_file("/data/x.json", "{\"k\":[1,2]}");
    let mut a = app(&mem);
    run(&mut a, 0, "@/data/x.json", "", 1);
    assert!(!a.output().err && a.output().text.contains("[1,2]"), "{}", a.output().text);
    run(&mut a, 0, "@/secret/y.json", "", 0);
    assert!(a.output().err && a.output().text.contains("may not read /secret/y.json"));
    assert_eq!(mem.calls(), vec!["read /data/x.json", "read /secret/y.json"]);
}

#[test]
fn paste_and_copy_go_through_the_port() {
    let mem = MemDevTools::new();
    let mut a = app(&mem);
    a.press(T_PASTE);
    assert!(a.output().err && a.output().text.contains("no text to paste"));
    mem.set_clipboard(Some("hello"));
    a.press(T_PASTE);
    assert_eq!(a.input_text(), "hello");
    run(&mut a, 2, "hi", "", 0);
    a.press(T_COPY);
    assert_eq!(mem.clipboard().as_deref(), Some(a.output().text.as_str()));
}

#[test]
fn ping_follows_the_check_the_port_starts_and_stop_stops_it() {
    let mem = MemDevTools::new();
    mem.script_net(&["PING example.org", "reply time=3 ms", "done"]);
    let mut h = host(&mem, 1000, 600);
    run(&mut h.app, tools::PING, "example.org", "", 0);
    assert!(h.app.is_running());
    assert_eq!(h.app.output().text, "PING example.org");
    assert_eq!(mem.calls(), vec!["ping example.org 5"]);
    h.event(&UiEvent::Tick);
    assert!(h.app.output().text.contains("time=3"), "{}", h.app.output().text);
    assert!(has_text(&h.record(), "time=3"));
    h.app.press(T_STOP);
    assert!(mem.calls().contains(&"stop".to_string()));
    h.event(&UiEvent::Tick);
    assert!(!h.app.is_running(), "a stopped or finished check is no longer followed");
    assert!(h.app.buttons().iter().any(|(l, _)| l == "Ping 5 times"), "the buttons are back");
}

#[test]
fn a_port_check_the_port_refuses_is_an_error_line() {
    let mem = MemDevTools::new();
    mem.refuse_net(Some("bad is not a port"));
    let mut a = app(&mem);
    a.select(tools::PORTS);
    a.set_input("example.org");
    a.set_aux("bad");
    a.press(T_ACT);
    assert!(a.output().err && a.output().text.contains("not a port") && !a.is_running());
    assert_eq!(mem.calls(), vec!["ports example.org bad"]);
}

#[test]
fn saving_a_qr_picture_names_the_stamp_the_pictures_folder_and_audits_the_file_only() {
    let mem = MemDevTools::new();
    let mut a = app(&mem);
    a.select(tools::QR);
    a.set_input("https://example.org");
    a.press(T_SAVE_SVG);
    a.press(T_SAVE_PNG);
    let saved = mem.saved();
    assert_eq!(saved.len(), 2, "{:?}", a.qr_note());
    assert_eq!(saved[0].0, "/home/ada/Pictures/qr-20261105-143012.svg");
    assert_eq!(saved[1].0, "/home/ada/Pictures/qr-20261105-143012.png");
    let audit = mem.audit();
    assert_eq!(audit[0].0, "devtools.qr.save");
    assert!(!audit[0].1.contains("example.org"), "what the code holds is never logged: {}", audit[0].1);
    assert!(a.qr_note().is_some_and(|(t, err)| t.starts_with("Saved /home/ada/Pictures/qr-") && !err));
}

#[test]
fn a_save_the_port_refuses_says_why_and_audits_nothing() {
    let mem = MemDevTools::new();
    mem.set_save_error(Some("the Pictures folder is full"));
    let mut a = app(&mem);
    a.select(tools::QR);
    a.set_input("hello");
    a.press(T_SAVE_PNG);
    assert!(a.qr_note().is_some_and(|(t, err)| t.contains("the Pictures folder is full") && *err), "{:?}", a.qr_note());
    assert!(mem.audit().is_empty());
}

#[test]
fn saving_with_nothing_typed_says_so_and_writes_nothing() {
    let mem = MemDevTools::new();
    let mut a = app(&mem);
    a.select(tools::QR);
    a.press(T_SAVE_PNG);
    assert!(mem.saved().is_empty());
    assert!(a.qr_note().is_some_and(|(_, err)| *err));
}

#[test]
fn the_app_draws_every_tool_with_something_to_press() {
    for t in 0..TOOLS.len() {
        let mut h = host(&MemDevTools::new(), 1000, 600);
        h.app.select(t);
        let l = h.record();
        assert!(l.a11y().iter().any(|n| n.role == Role::Button), "tool {t} drew nothing clickable");
        assert!(has_text(&l, TOOLS[t].name), "tool {t}");
    }
}

#[test]
fn escape_from_the_list_goes_back_and_elsewhere_steps_to_the_list() {
    let mut h = host(&MemDevTools::new(), 800, 480);
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay);
    assert_eq!(h.app.focus(), Focus::List);
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
}

// ---- what the SDK version adds: keys, clicks and the narrow chooser ----

#[test]
fn typing_ctrl_enter_and_the_keys_of_the_list_work_from_the_keyboard() {
    let mut h = host(&MemDevTools::new(), 1000, 600);
    type_text(&mut h, "{\"a\":1}");
    assert_eq!(h.app.input_text(), "{\"a\":1}");
    h.event(&UiEvent::KeyMod(UiKey::Enter, Mods::CTRL));
    assert!(h.app.output().text.contains("\"a\": 1"), "{}", h.app.output().text);
    press(&mut h, UiKey::Tab);
    assert_eq!(h.app.focus(), Focus::Buttons, "the second tab stop of JSON is the buttons (no second box)");
    press(&mut h, UiKey::Tab);
    assert_eq!(h.app.focus(), Focus::List);
    press(&mut h, UiKey::Down);
    assert_eq!(h.app.tool(), 1);
    assert_eq!(h.app.aux_text(), "");
    press(&mut h, UiKey::Up);
    press(&mut h, UiKey::Up);
    assert_eq!(h.app.tool(), 0, "stops at the first");
}

#[test]
fn the_keyboard_walks_the_buttons_and_enter_presses_the_one_it_is_on() {
    let mut h = host(&MemDevTools::new(), 1000, 600);
    type_text(&mut h, "[3,1]");
    press(&mut h, UiKey::Tab);
    assert_eq!(h.app.focus(), Focus::Buttons);
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.output().text, "[3,1]", "the second button is Minify");
}

#[test]
fn a_click_on_a_tool_row_chooses_it_and_a_click_on_a_button_runs_it() {
    let mut h = host(&MemDevTools::new(), 1000, 600);
    tap(&mut h, "Base64");
    assert_eq!(h.app.tool(), 2);
    assert_eq!(h.app.focus(), Focus::Input);
    type_text(&mut h, "hi");
    tap(&mut h, "Encode");
    assert_eq!(h.app.output().text, "aGk=");
}

#[test]
fn what_was_typed_in_the_second_box_is_kept_per_tool() {
    let mut a = app(&MemDevTools::new());
    a.select(1);
    a.set_aux(".a[1]");
    a.select(3);
    assert_eq!(a.aux_text(), "");
    a.select(1);
    assert_eq!(a.aux_text(), ".a[1]");
}

#[test]
fn on_a_narrow_pane_the_tool_button_opens_a_chooser_and_a_choice_closes_it() {
    let mut h = host(&MemDevTools::new(), 360, 740);
    let l = h.record();
    assert!(has_control(&l, "Tool: JSON") && !has_control(&l, "Base64"), "{:?}", names(&l));
    tap(&mut h, "Tool: JSON");
    assert!(h.app.chooser_open());
    let l = h.record();
    assert!(has_control(&l, "Base64") && has_control(&l, "Cancel"), "{:?}", names(&l));
    tap(&mut h, "Base64");
    assert!(!h.app.chooser_open());
    assert_eq!(h.app.tool(), 2);
    assert!(has_control(&h.record(), "Tool: Base64"));
    tap(&mut h, "Tool: Base64");
    press(&mut h, UiKey::Esc);
    assert!(!h.app.chooser_open(), "Esc closes the chooser");
}

#[test]
fn the_qr_page_draws_a_code_for_the_typed_text_and_the_kinds_change_what_is_typed() {
    let mem = MemDevTools::new();
    let mut h = host(&mem, 1000, 700);
    h.app.select(tools::QR);
    type_text(&mut h, "hello");
    let l = h.record();
    assert!(has_control(&l, "QR code") && has_text(&l, "modules"), "{:?}", names(&l));
    tap(&mut h, "Wi-Fi");
    assert_eq!(h.app.input_text(), "", "each kind keeps its own text");
    assert!(h.record().a11y().iter().any(|n| n.name.starts_with("Security:")), "the Wi-Fi kind has its choices");
    tap(&mut h, "Text");
    assert_eq!(h.app.input_text(), "hello");
    tap(&mut h, "Copy text");
    assert_eq!(mem.clipboard().as_deref(), Some("hello"));
}

#[test]
fn a_long_output_shows_the_first_lines_and_show_more_adds_the_next() {
    let mut a = app(&MemDevTools::new());
    let big = format!("[{}]", (0..SHOW_LINES + 100).map(|i| i.to_string()).collect::<Vec<_>>().join(","));
    run(&mut a, 0, &big, "", 0);
    assert!(a.output().total > SHOW_LINES, "{}", a.output().total);
    assert!(a.buttons().iter().any(|(l, _)| l == "Show more"));
    a.press(T_MORE);
    assert!(!a.buttons().iter().any(|(l, _)| l == "Show more"));
}

#[test]
fn id_title_hint_and_help_are_the_apps_own_words() {
    let a = app(&MemDevTools::new());
    assert_eq!((a.id(), a.title().as_str()), ("devtools", "Developer tools"));
    assert_eq!(a.hint(), HINT);
    assert_eq!(a.help().len(), HELP.len());
    assert!(a.wants_keyboard() && a.wants_hover() && a.wants_all_keys());
}

#[test]
fn every_control_is_named_inside_the_pane_and_big_enough_at_every_size_and_text_size_on_every_tool() {
    for (_, w, hh) in SIZES {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                for tool in 0..TOOLS.len() {
                    for screen in ["page", "chooser", "output"] {
                        let mem = MemDevTools::demo();
                        mem.script_net(&["PING h", "reply time=1 ms"]);
                        let mut h = host(&mem, w, hh);
                        h.touch = touch;
                        h.text_scale = scale;
                        h.app.select(tool);
                        match screen {
                            "chooser" if w < 400 => tap(&mut h, &format!("Tool: {}", TOOLS[tool].name)),
                            "output" => {
                                h.app.set_input("{\"a\":[1,2,3],\"b\":\"text\"}");
                                h.app.run(0);
                            }
                            _ => {}
                        }
                        let l = h.record();
                        for n in l.a11y() {
                            assert!(!n.name.is_empty(), "a control has no name at {screen} tool {tool} {w}x{hh}, text x{scale}");
                            // the chooser's rows scroll inside the dialog (the harness checks that below): only its fixed Cancel button must be in the pane
                            if screen == "chooser" && w < 400 && n.name != "Cancel" {
                                continue;
                            }
                            assert!(n.rect.x >= -0.5 && n.rect.y >= -0.5 && n.rect.x + n.rect.w <= w as f32 + 0.5 && n.rect.y + n.rect.h <= hh as f32 + 0.5, "`{}` leaves the pane at {screen} tool {tool} {w}x{hh}, text x{scale}: {:?}", n.name, n.rect);
                            if touch && matches!(n.role, Role::Button | Role::ListItem) && n.name != "Scroll bar" {
                                assert!(n.rect.h >= 44.0 - 0.5, "`{}` is {} high on touch at {screen} tool {tool} {w}x{hh}, text x{scale}", n.name, n.rect.h);
                            }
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
            assert!(l.starts_with("iyakki-ui-sdk") || l.starts_with("iyakki-sdk-tile = { path = \"../iyakki-sdk-tile\", optional = true }"), "Cargo.toml [dependencies] has `{l}`");
        }
    }
    let manifest = std::fs::read_to_string(dir.join("app.toml")).unwrap();
    assert!(manifest.contains(&format!("id = \"{ID}\"")) && manifest.contains("ports = [\"devtools\", \"dock\"]"));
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

fn json_page(w: u32, h: u32, look: Look) -> Host<DevToolsApp> {
    let mut s = host_look(&MemDevTools::demo(), look, w, h);
    type_text(&mut s, "{\"b\":1,\"a\":[1,2]}");
    s.app.run(3);
    s
}

#[test]
fn the_frames_match_their_golden_files() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for (name, w, hh) in SIZES {
        golden(&dir, "empty", name, &host(&MemDevTools::demo(), w, hh).record().to_text());
        golden(&dir, "json", name, &json_page(w, hh, Look::default()).record().to_text());
        let mut q = host(&MemDevTools::demo(), w, hh);
        q.app.select(tools::QR);
        type_text(&mut q, "hi");
        golden(&dir, "qr", name, &q.record().to_text());
        if w < 400 {
            let mut c = host(&MemDevTools::demo(), w, hh);
            tap(&mut c, "Tool: JSON");
            golden(&dir, "chooser", name, &c.record().to_text());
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
        let mut h = json_page(800, 480, look);
        let f = h.record();
        golden(&dir, &format!("json-{key_name}"), "800x480", &f.to_text());
        let classic = json_page(800, 480, Look::default()).record();
        assert_ne!(classic.to_text(), f.to_text(), "{key_name}: the skin changes how the page is drawn");
        assert!(has_control(&f, "Format") && has_control(&f, "Clear"), "{key_name}");
    }
}

// ---- the shared scroll harness (F-SDK-870): the list, the page with its output and a box with many lines

#[test]
fn the_tool_list_scrolls_by_wheel_trackpad_and_keys_when_the_pane_is_short() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let mut h = host(&MemDevTools::new(), 800, 260);
    let l = h.record();
    let (x, y) = center_of(&l, "JSON");
    let s = check(&mut h, &Probe::new("the tool list", Rect::new(0.0, 0.0, l.width * 0.25, l.height)).at(x, y)).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
}

#[test]
fn the_page_with_a_long_output_scrolls_by_wheel_trackpad_keys_and_a_finger() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let mut h = host(&MemDevTools::new(), 800, 400);
    let big = format!("[{}]", (0..300).map(|i| i.to_string()).collect::<Vec<_>>().join(","));
    h.app.set_input(&big);
    h.app.run(0);
    assert!(h.app.output().total > 250);
    h.app.set_input("[1]");
    let l = h.record();
    let at = (l.width * 0.75, l.height * 0.8);
    let s = check(&mut h, &Probe::new("the page", Rect::new(l.width * 0.3, 0.0, l.width * 0.7, l.height)).at(at.0, at.1).with_keys()).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1 && s.touch == iyakki_ui_sdk::scrolltest::Touch::Dragged, "{s:?}");
}

#[test]
fn a_box_with_many_lines_scrolls_inside_while_the_page_stays() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let mut h = host(&MemDevTools::new(), 800, 700);
    h.app.set_input(&(0..60).map(|i| format!("line {i}")).collect::<Vec<_>>().join("\n"));
    let l = h.record();
    let r = l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { (hit.role == Role::Field && hit.name == "JSON").then_some(*r) } else { None }).expect("the input box is a field named after its label");
    let s = check(&mut h, &Probe::new("the input box", r).from_end()).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end >= 1, "{s:?}");
}

#[test]
fn the_chooser_of_tools_scrolls_inside_its_dialog_on_a_short_narrow_pane() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let mut h = host(&MemDevTools::new(), 360, 360);
    tap(&mut h, "Tool: JSON");
    let l = h.record();
    let s = check(&mut h, &Probe::new("the chooser", Rect::new(l.width * 0.1, l.height * 0.3, l.width * 0.8, l.height * 0.4))).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end >= 1, "{s:?}");
}

// ---- the chat tools (F-SDK-982)
#[test]
fn every_devtools_tool_that_changes_something_asks_and_the_reads_do_not() {
    let specs = tool_specs();
    assert_eq!(specs.len(), 5);
    for t in &specs {
        assert_eq!(t.ask, !matches!(t.name.as_str(), "devtools_list" | "devtools_output"), "{}", t.name);
    }
}

#[test]
fn the_devtools_run_tool_types_into_the_boxes_and_presses_the_buttons_of_the_screen() {
    let mem = MemDevTools::new();
    let mut a = app(&mem);
    let list = a.run_tool("devtools_list", "{}").unwrap();
    assert_eq!(list.lines().count(), 13);
    assert!(list.contains("Base64: ") && list.contains("Buttons: Encode, Encode URL-safe, Decode.") && list.contains("Switch: Ignore case.") && list.contains("QR"), "{list}");
    assert_eq!(a.run_tool("devtools_run", "{\"tool\":\"base64\",\"input\":\"hi\"}").unwrap(), "aGk=");
    assert_eq!(a.run_tool("devtools_run", "{\"tool\":\"Base64\",\"action\":\"decode\",\"input\":\"aGk=\"}").unwrap(), "hi");
    assert_eq!(a.run_tool("devtools_run", "{\"tool\":\"Base64\",\"action\":\"3\",\"input\":\"aGk=\"}").unwrap(), "hi");
    assert!(a.run_tool("devtools_run", "{\"tool\":\"Base64\",\"action\":\"shout\",\"input\":\"x\"}").unwrap_err().contains("Its buttons: Encode, Encode URL-safe, Decode."));
    assert!(a.run_tool("devtools_run", "{\"tool\":\"flying\",\"input\":\"x\"}").is_err());
    assert!(a.run_tool("devtools_run", &format!("{{\"tool\":\"{}\",\"input\":\"x\"}}", TOOLS[tools::QR].name)).unwrap_err().contains("used on the screen"));
    // a tool's own error is the answer, the second box and the switch are used
    assert!(a.run_tool("devtools_run", "{\"tool\":\"JSON\",\"action\":\"Validate\",\"input\":\"{\"}").is_err());
    let m = a.run_tool("devtools_run", "{\"tool\":\"Regex\",\"aux\":\"H.\",\"flag\":true,\"input\":\"hi there\"}").unwrap();
    assert!(m.contains("hi"), "{m}");
    assert!(a.run_tool("nothing", "{}").is_err());
}

#[test]
fn the_devtools_tools_read_a_file_through_the_port_copy_and_follow_a_ping() {
    let mem = MemDevTools::new();
    mem.add_file("/data/a.txt", "hello");
    let mut a = app(&mem);
    assert_eq!(a.run_tool("devtools_output", "{}").unwrap(), "Nothing has been run yet.");
    assert_eq!(a.run_tool("devtools_run", "{\"tool\":\"Base64\",\"input\":\"@/data/a.txt\"}").unwrap(), "aGVsbG8=");
    assert!(a.run_tool("devtools_run", "{\"tool\":\"Base64\",\"input\":\"@/data/missing.txt\"}").is_err());
    assert_eq!(a.run_tool("devtools_copy", "{}").unwrap(), "Copied the output.");
    assert!(mem.clipboard().is_some());
    mem.script_net(&["PING example.org", "reply time=3 ms", "done"]);
    assert!(a.run_tool("devtools_run", "{\"tool\":\"Ping\",\"input\":\"example.org\"}").unwrap().starts_with("Ping 5 times started."));
    assert_eq!(mem.calls().last().map(String::as_str), Some("ping example.org 5"));
    assert!(a.run_tool("devtools_output", "{}").unwrap().contains("(still running)"));
    assert_eq!(a.run_tool("devtools_stop", "{}").unwrap(), "Stopped.");
    assert!(mem.calls().contains(&"stop".to_string()));
    assert_eq!(a.run_tool("devtools_stop", "{}").unwrap_err(), "Nothing is running.");
    mem.refuse_net(Some("The account may not ping."));
    assert_eq!(a.run_tool("devtools_run", "{\"tool\":\"Ping\",\"input\":\"x.org\"}").unwrap_err(), "The account may not ping.");
}


/// F-SDK-7495: the second keyboard-walk key (F6, Ctrl+Tab) reaches every button and tab of the first frame, Shift goes back, Enter uses the one the ring
/// is on and Esc takes it away (that the app is never told the key is the SDK host test `second_walk_tests`).
#[test]
fn the_second_walk_key_reaches_every_button_and_esc_takes_the_ring_away() {
    iyakki_ui_sdk::walktest::assert_second_key_walk(&mut host(&MemDevTools::new(), 1000, 600));
}
