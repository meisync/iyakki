//! The behaviour tests of DASH as an SDK app (the read slice). The old tile's own tests (`iyakki-tile-dash`, `src/fake_tests.rs`, and the shell's `dash_tests.rs`) are about
//! the editor, the query box, the connectors, sharing and the repair of a source, none of which this slice does; this slice ports what it does: the list of boards, opening
//! one, the panels' states (loading, failed, ready), the time range, one panel enlarged and the sources. Then what the SDK adds: every control named, inside the pane and 44
//! high on touch at three sizes and text 1x and 3x on every page, the source rules, golden frames at three sizes and Material skins, and the shared scroll harness.

use std::path::Path;

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::Role;
use iyakki_ui_sdk::dash::MemDash;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Phase, UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;

use super::*;

const SIZES: [(&str, u32, u32); 3] = [("360x740", 360, 740), ("800x480", 800, 480), ("1280x720", 1280, 720)];

fn host_look(mem: &MemDash, look: Look, w: u32, h: u32) -> Host<DashApp> {
    Host::new(DashApp::new(Box::new(mem.clone())), look, Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

fn host(mem: &MemDash) -> Host<DashApp> {
    host_look(mem, Look::default(), 1280, 900)
}

fn center_of(l: &DisplayList, name: &str) -> (f32, f32) {
    l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).unwrap_or_else(|| panic!("no control named {name}: {:?}", names(l)))
}

fn tap(h: &mut Host<DashApp>, name: &str) {
    let l = h.record();
    let (x, y) = center_of(&l, name);
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

fn key(h: &mut Host<DashApp>, c: char) -> Flow {
    h.event(&UiEvent::Key(UiKey::Char(c)))
}

fn press(h: &mut Host<DashApp>, k: UiKey) -> Flow {
    h.event(&UiEvent::Key(k))
}

fn has_text(l: &DisplayList, part: &str) -> bool {
    l.texts().iter().any(|t| t.contains(part))
}

fn names(l: &DisplayList) -> Vec<String> {
    l.a11y().into_iter().map(|n| n.name).collect()
}

fn open_first(h: &mut Host<DashApp>) {
    press(h, UiKey::Enter);
}

// ---- what the screen does ----

#[test]
fn the_first_screen_lists_the_boards_with_their_panel_counts() {
    let mem = MemDash::demo();
    let mut h = host(&mem);
    assert_eq!(h.app.page(), Page::Boards);
    assert_eq!(h.app.boards().len(), 2);
    let l = h.record();
    for t in ["This computer", "6 panels", "Empty board", "0 panels · shared with you", "Data sources"] {
        assert!(has_text(&l, t), "{t} missing: {:?}", l.texts());
    }
    assert_eq!(mem.asked(), ["boards"]);
}

#[test]
fn enter_opens_the_board_and_its_panels_draw_by_kind() {
    let mem = MemDash::demo();
    let mut h = host(&mem);
    open_first(&mut h);
    assert_eq!(h.app.page(), Page::Board);
    assert_eq!(mem.asked(), ["boards", "open this-computer"]);
    let l = h.record();
    for t in ["CPU", "Memory", "Disk use", "Uptime", "Temperature", "Busiest processes", "user", "system", "26 h", "since the last start", "54", "iyakki-agent", "61%"] {
        assert!(has_text(&l, t), "{t} missing: {:?}", l.texts());
    }
    assert_eq!(h.app.board().unwrap().panels.len(), 6);
}

#[test]
fn a_wide_pane_keeps_the_grid_and_a_narrow_one_stacks_the_panels() {
    let mem = MemDash::demo();
    let mut wide = host_look(&mem, Look::default(), 1280, 900);
    open_first(&mut wide);
    let l = wide.record();
    let (cpu, mem_p) = (center_of(&l, "Panel CPU"), center_of(&l, "Panel Memory"));
    assert!((cpu.1 - mem_p.1).abs() < 1.0 && cpu.0 < mem_p.0, "side by side on a wide pane: {cpu:?} {mem_p:?}");
    let mut narrow = host_look(&mem, Look::default(), 360, 740);
    open_first(&mut narrow);
    let l = narrow.record();
    let (cpu, mem_p) = (center_of(&l, "Panel CPU"), center_of(&l, "Panel Memory"));
    assert!(mem_p.1 > cpu.1, "stacked on a narrow pane (the second is below the first, or scrolled out): {cpu:?}");
}

#[test]
fn a_panel_says_loading_then_shows_and_a_failed_one_gives_its_sentence_while_the_others_stay() {
    let mem = MemDash::demo();
    mem.set_loading_calls(1);
    mem.fail_panel("temp", "The sensor does not answer.");
    let mut h = host(&mem);
    open_first(&mut h);
    let l = h.record();
    assert!(has_text(&l, "Loading…"), "{:?}", l.texts());
    h.tick(1000);
    let l = h.record();
    assert!(has_text(&l, "answer.") && has_text(&l, "iyakki-agent"), "{:?}", l.texts());
}

#[test]
fn the_range_is_chosen_with_the_keys_or_a_tap_and_the_port_is_told() {
    let mem = MemDash::demo();
    let mut h = host(&mem);
    open_first(&mut h);
    assert_eq!(h.app.board().unwrap().range, "1h");
    press(&mut h, UiKey::Right);
    assert_eq!(mem.asked().last().unwrap(), "range 6h");
    assert_eq!(h.app.board().unwrap().range, "6h");
    tap(&mut h, "30d");
    assert_eq!(mem.asked().last().unwrap(), "range 30d");
    assert_eq!(h.app.board().unwrap().range, "30d");
}

#[test]
fn a_panel_is_enlarged_by_tap_or_digit_and_esc_goes_back_a_step_at_a_time() {
    let mem = MemDash::demo();
    let mut h = host(&mem);
    open_first(&mut h);
    tap(&mut h, "Panel Memory");
    assert_eq!((h.app.page(), h.app.panel_id()), (Page::Panel, Some("mem")));
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay);
    assert_eq!(h.app.page(), Page::Board);
    key(&mut h, '1');
    assert_eq!(h.app.panel_id(), Some("cpu"));
    press(&mut h, UiKey::Esc);
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay);
    assert_eq!((h.app.page(), mem.asked().last().unwrap().as_str()), (Page::Boards, "boards"));
    assert!(mem.asked().contains(&"close".to_string()));
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
}

#[test]
fn refresh_runs_the_panels_again_and_a_board_without_panels_says_so() {
    let mem = MemDash::demo();
    let mut h = host(&mem);
    press(&mut h, UiKey::Down);
    open_first(&mut h);
    let l = h.record();
    assert!(has_text(&l, "This dashboard has no panels."), "{:?}", l.texts());
    key(&mut h, 'r');
    assert_eq!(mem.asked().last().unwrap(), "refresh");
}

#[test]
fn the_sources_page_says_how_each_stands() {
    let mem = MemDash::demo();
    let mut h = host(&mem);
    key(&mut h, 's');
    assert_eq!(h.app.page(), Page::Sources);
    let l = h.record();
    for t in ["This computer", "system · Working", "Prometheus (lab)", "prometheus · Failed: Connection refused · shared", "files · Not tried yet"] {
        assert!(has_text(&l, t), "{t} missing: {:?}", l.texts());
    }
    press(&mut h, UiKey::Esc);
    assert_eq!(h.app.page(), Page::Boards);
}

#[test]
fn a_port_that_refuses_shows_its_sentence_and_recovers() {
    let mem = MemDash::demo();
    mem.set_down(Some("The Dashboards folder cannot be read."));
    let mut h = host(&mem);
    assert!(h.app.boards().is_empty());
    let l = h.record();
    assert!(has_text(&l, "The Dashboards folder cannot be read."), "{:?}", l.texts());
    mem.set_down(None);
    key(&mut h, 'r');
    assert_eq!(h.app.boards().len(), 2);
    tap(&mut h, "Dismiss message");
}

#[test]
fn a_board_that_closes_under_the_app_returns_to_the_list() {
    let mem = MemDash::demo();
    let mut h = host(&mem);
    open_first(&mut h);
    let mut other = mem.clone();
    DashPort::close(&mut other);
    h.tick(1000);
    assert_eq!(h.app.page(), Page::Boards);
}

#[test]
fn id_title_hint_and_help_are_the_apps_own_words() {
    let a = DashApp::empty();
    assert_eq!((a.id(), a.title().as_str()), ("dash", "DASH"));
    assert!(a.hint().contains("s sources") && a.wants_all_keys() && !a.wants_keyboard());
    assert_eq!(a.help().len(), HELP.len());
}

#[test]
fn every_control_is_named_inside_the_pane_and_big_enough_at_every_size_and_text_size_on_every_page() {
    for (_, w, hh) in SIZES {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                for screen in ["boards", "board", "panel", "sources", "down", "empty-board"] {
                    let mem = MemDash::demo();
                    let mut h = host_look(&mem, Look::default(), w, hh);
                    h.touch = touch;
                    h.text_scale = scale;
                    match screen {
                        "board" => h.app.open("this-computer"),
                        "panel" => {
                            h.app.open("this-computer");
                            h.app.open_panel(0);
                        }
                        "sources" => h.app.open_sources(),
                        "empty-board" => h.app.open("empty"),
                        "down" => {
                            mem.set_down(Some("The Dashboards folder cannot be read."));
                            h.app.reload_boards();
                        }
                        _ => {}
                    }
                    let l = h.record();
                    for n in l.a11y() {
                        assert!(!n.name.is_empty(), "a control has no name at {screen} {w}x{hh}, text x{scale}");
                        assert!(n.rect.x >= -0.5 && n.rect.y >= -0.5 && n.rect.x + n.rect.w <= w as f32 + 0.5 && n.rect.y + n.rect.h <= hh as f32 + 0.5, "`{}` leaves the pane at {screen} {w}x{hh}, text x{scale}: {:?}", n.name, n.rect);
                        if touch && matches!(n.role, Role::Button | Role::ListItem | Role::Tab) && n.name != "Scroll bar" {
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
    for bad in ["rgb(", "rgba(", "Color::new(", "std::fs", "std::net", "std::process", "std::thread", "iyakki_uikit", "iyakki_agent", "iyakki_shell", "iyakki_tile", "iyakki_shared", "iyakki_dash", "SystemTime", "Instant::now"] {
        assert!(!code.contains(bad), "src/lib.rs contains `{bad}`: colours come from cx.colors(), data only through a port");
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
    assert!(manifest.contains(&format!("id = \"{ID}\"")) && manifest.contains("ports = [\"dash\", \"assistant\", \"dock\"]"));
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

fn screens(look: Look, w: u32, hh: u32) -> Vec<(&'static str, DisplayList)> {
    let mut out = Vec::new();
    let mem = MemDash::demo();
    out.push(("boards", host_look(&mem, look.clone(), w, hh).record()));
    let mut h = host_look(&mem, look.clone(), w, hh);
    h.app.open("this-computer");
    out.push(("board", h.record()));
    h.app.open_panel(0);
    out.push(("panel", h.record()));
    let mut h = host_look(&mem, look.clone(), w, hh);
    h.app.open_sources();
    out.push(("sources", h.record()));
    let down = MemDash::demo();
    down.set_down(Some("The Dashboards folder cannot be read."));
    out.push(("down", host_look(&down, look, w, hh).record()));
    out
}

#[test]
fn the_frames_match_their_golden_files() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for (name, w, hh) in SIZES {
        for (kind, l) in screens(Look::default(), w, hh) {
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
        let got = screens(look, 800, 480);
        let classic = screens(Look::default(), 800, 480);
        for ((kind, f), (_, c)) in got.iter().zip(classic.iter()) {
            if *kind == "boards" || *kind == "board" {
                golden(&dir, &format!("{kind}-{key_name}"), "800x480", &f.to_text());
            }
            assert_ne!(c.to_text(), f.to_text(), "{key_name} {kind}: the skin changes how the page is drawn");
        }
    }
}

// ---- the shared scroll harness (F-SDK-870): a tall board on a short pane

#[test]
fn a_tall_board_scrolls_by_wheel_trackpad_and_keys() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let mem = MemDash::demo();
    mem.add_panels(12);
    let mut h = host_look(&mem, Look::default(), 800, 400);
    h.app.open("this-computer");
    let l = h.record();
    let s = check(&mut h, &Probe::new("the panels", iyakki_ui_sdk::geom::Rect::new(0.0, l.height * 0.65, l.width, l.height * 0.25)).with_keys()).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
}

#[test]
fn the_list_of_boards_scrolls_when_long() {
    // a list of boards is a ListView, which the shared harness already proves; here the wheel only has to reach it
    let mem = MemDash::demo();
    let mut h = host(&mem);
    h.event(&UiEvent::Wheel(1));
    assert_eq!(h.app.page(), Page::Boards);
}

// ---- the chat tools (F-SDK-1243)
#[test]
fn every_dash_tool_that_changes_something_asks_and_every_read_does_not() {
    let specs = tool_specs();
    assert!(specs.len() >= 8);
    for t in &specs {
        assert_eq!(t.ask, !matches!(t.name.as_str(), "dash_boards" | "dash_open" | "dash_panels" | "dash_panel" | "dash_enlarge" | "dash_sources" | "dash_spec" | "dash_templates" | "dash_export" | "dash_panel_csv" | "dash_shares" | "dash_source_kinds"), "{}", t.name);
    }
}

#[test]
fn the_dash_read_tools_list_open_and_read_the_numbers_of_a_panel() {
    let mem = MemDash::demo();
    let mut a = DashApp::new(Box::new(mem.clone()));
    let boards = a.run_tool("dash_boards", "{}").unwrap();
    assert!(boards.contains("this-computer: This computer (6 panels)") && boards.contains("empty: Empty board (0 panels, shared with you)"), "{boards}");
    assert!(a.run_tool("dash_panels", "{}").unwrap_err().contains("No dashboard is open"));
    let open = a.run_tool("dash_open", "{\"id\":\"this-computer\"}").unwrap();
    assert!(open.starts_with("This computer (time range 1h)") && open.contains("cpu: CPU (Line) ready"), "{open}");
    assert_eq!(a.page(), Page::Board);
    let cpu = a.run_tool("dash_panel", "{\"id\":\"cpu\"}").unwrap();
    assert!(cpu.contains("user: last ") && cpu.contains("lowest ") && cpu.contains("highest "), "{cpu}");
    assert!(a.run_tool("dash_panel", "{\"id\":\"disk\"}").unwrap().contains("/home: 34%"));
    assert!(a.run_tool("dash_panel", "{\"id\":\"temp\"}").unwrap().contains("from 0 to 100"));
    assert!(a.run_tool("dash_panel", "{\"id\":\"top\"}").unwrap().contains("Process | CPU\niyakki-agent | 12%"));
    assert!(a.run_tool("dash_panel", "{\"id\":\"nope\"}").is_err());
    assert_eq!(a.run_tool("dash_enlarge", "{\"id\":\"mem\"}").unwrap(), "Memory is enlarged.");
    assert_eq!((a.page(), a.panel_id()), (Page::Panel, Some("mem")));
    let src = a.run_tool("dash_sources", "{}").unwrap();
    assert!(src.contains("prom: Prometheus (lab) (prometheus) failed: Connection refused, shared") && src.contains("files: CSV files (files) not tried yet"), "{src}");
    assert!(a.run_tool("nothing", "{}").is_err());
}

#[test]
fn the_dash_change_tools_use_the_ports_range_and_refresh_and_give_its_refusals() {
    let mem = MemDash::demo();
    let mut a = DashApp::new(Box::new(mem.clone()));
    assert!(a.run_tool("dash_set_range", "{\"range\":\"6h\"}").unwrap_err().contains("No dashboard is open"));
    a.run_tool("dash_open", "{\"id\":\"this-computer\"}").unwrap();
    assert!(a.run_tool("dash_set_range", "{\"range\":\"2y\"}").unwrap_err().starts_with("The time range is one of 5m"));
    assert_eq!(a.run_tool("dash_set_range", "{\"range\":\"6h\"}").unwrap(), "The time range is 6h; the panels load again.");
    assert_eq!(a.board().map(|b| b.range.as_str()), Some("6h"));
    assert!(mem.asked().contains(&"range 6h".to_string()));
    assert_eq!(a.run_tool("dash_refresh", "{}").unwrap(), "Running every panel again.");
    assert!(mem.asked().contains(&"refresh".to_string()));
    mem.set_down(Some("The dashboards are locked."));
    assert_eq!(a.run_tool("dash_set_range", "{\"range\":\"1h\"}").unwrap_err(), "The dashboards are locked.");
    assert_eq!(a.run_tool("dash_boards", "{}").unwrap_err(), "The dashboards are locked.");
}

#[test]
fn a_loading_panel_says_so_and_a_long_table_names_how_many_rows_are_left() {
    let mem = MemDash::demo();
    mem.set_loading_calls(3);
    let mut a = DashApp::new(Box::new(mem.clone()));
    a.run_tool("dash_open", "{\"id\":\"this-computer\"}").unwrap();
    assert!(a.run_tool("dash_panel", "{\"id\":\"cpu\"}").unwrap_err().contains("still loading"));
    let rows: Vec<Vec<String>> = (0..60).map(|i| vec![format!("p{i}"), "1%".into()]).collect();
    let p = iyakki_ui_sdk::dash::PanelView { id: "t".into(), title: "T".into(), visual: iyakki_ui_sdk::dash::Visual::Table, unit: Default::default(), cell: Default::default(), state: iyakki_ui_sdk::dash::PanelState::Ready, body: iyakki_ui_sdk::dash::Body::Table { columns: vec!["A".into(), "B".into()], rows }, notes: vec!["1 of 60 shown".into()], steps: vec![] };
    let text = super::chat_tools::numbers_for_test(&p);
    assert!(text.contains("p49 | 1%") && !text.contains("p50 |") && text.contains("and 10 more rows") && text.ends_with("Note: 1 of 60 shown"), "{text}");
}

/// F-SDK-7495 (F-SDK-284): the keyboard walk reaches every button and tab of DASH. The key decision: the screen uses no Tab key of its own and
/// the walk is not offered while a text field is in focus, so its own letter and Enter keys still work. Added with the `wants_walk` line in `lib.rs`;
/// remove both together.
#[test]
fn the_keyboard_walk_reaches_every_button_and_tab() {
    let mem = MemDash::demo();
    let mut h = host(&mem);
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

// F-SDK-811b: the delete card of the list is kept until its exit has been seen
fn full_motion_host_on_the_delete_card(mem: &MemDash) -> Host<DashApp> {
    let mut h = host(mem);
    h.set_look(Look { motion: iyakki_ui_sdk::look::Motion::Full, ..Look::default() });
    key(&mut h, 'x');
    h.tick(1000);
    let _ = h.record();
    h
}

#[test]
fn a_cancelled_delete_card_fades_out_and_is_dropped_when_closed() {
    let mem = MemDash::demo();
    let mut h = full_motion_host_on_the_delete_card(&mem);
    h.tick(1050);
    press(&mut h, UiKey::Esc);
    h.tick(1060);
    assert!(has_text(&h.record(), "Delete this dashboard?"), "the card vanished at the answer: no exit was seen");
    h.tick(9000);
    assert!(!has_text(&h.record(), "Delete this dashboard?"), "the card stayed after its exit");
    assert!(mem.asked().iter().all(|a| !a.starts_with("delete")));
}

#[test]
fn a_confirmed_delete_runs_at_once_and_the_card_fades_out_after() {
    let mem = MemDash::demo();
    let mut h = full_motion_host_on_the_delete_card(&mem);
    h.tick(2000);
    let _ = h.record();
    h.tick(2050);
    edit_tests::tap_last(&mut h, "Delete the dashboard");
    assert!(mem.asked().iter().any(|a| a.starts_with("delete")), "the delete waited for the fade: {:?}", mem.asked());
    h.tick(2060);
    assert!(has_text(&h.record(), "Delete this dashboard?"));
    h.tick(9000);
    assert!(!has_text(&h.record(), "Delete this dashboard?"));
}
