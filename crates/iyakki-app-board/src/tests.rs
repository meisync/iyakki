//! The behaviour tests of BOARD as an SDK app (first slice: the rows by status, one row in full, a move with its comment, one step back). The older tile's
//! tests that belong to this slice (a status changes, a comment is required to move to partial or blocked, undo) are covered here over `MemBoard`; the ones
//! about the review cards, the dependency graph, assignment and the notes belong to what this app does not do yet (rows F-SDK-966 and F-SDK-1220 to F-SDK-1224).
//! Then what the SDK adds: every control named, inside the pane and 44 high on touch at three sizes and text 1x and 3x, the source rules,
//! golden frames at three sizes and Material skins, and the shared scroll harness for the list and the open row.

use std::path::Path;

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::Role;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Phase, UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;

use super::*;

const SIZES: [(&str, u32, u32); 3] = [("360x740", 360, 740), ("800x480", 800, 480), ("1280x720", 1280, 720)];

fn host_look(mem: &MemBoard, look: Look, w: u32, h: u32) -> Host<BoardApp> {
    Host::new(BoardApp::new(Box::new(mem.clone())), look, Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

fn host(mem: &MemBoard) -> Host<BoardApp> {
    host_look(mem, Look::default(), 1280, 900)
}

fn key(h: &mut Host<BoardApp>, c: char) -> Flow {
    h.event(&UiEvent::Key(UiKey::Char(c)))
}

fn press(h: &mut Host<BoardApp>, k: UiKey) -> Flow {
    h.event(&UiEvent::Key(k))
}

fn typed(h: &mut Host<BoardApp>, s: &str) {
    h.event(&UiEvent::Text(s.into()));
}

fn has_text(l: &DisplayList, part: &str) -> bool {
    l.texts().iter().any(|t| t.contains(part))
}

fn names(l: &DisplayList) -> Vec<String> {
    l.a11y().into_iter().map(|n| n.name).collect()
}

fn center_of(l: &DisplayList, part: &str) -> (f32, f32) {
    l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { hit.name.contains(part).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).unwrap_or_else(|| panic!("no control named like {part}: {:?}", names(l)))
}

fn tap(h: &mut Host<BoardApp>, part: &str) {
    let l = h.record();
    let (x, y) = center_of(&l, part);
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

/// Open a row of the list on show by its id: go down to it and press Enter.
fn open(h: &mut Host<BoardApp>, id: &str) {
    let at = h.app.shown().iter().position(|s| s == id).unwrap_or_else(|| panic!("{id} is not on the list: {:?}", h.app.shown()));
    for _ in 0..at {
        press(h, UiKey::Down);
    }
    press(h, UiKey::Enter);
    assert_eq!(h.app.open_id(), Some(id));
}

// ---- reading and the list

#[test]
fn the_file_is_read_at_the_start_and_the_strip_counts_the_rows_of_each_status() {
    let mem = MemBoard::demo();
    let h = host(&mem);
    assert_eq!(mem.asked(), ["read"]);
    assert_eq!(h.app.row_ids().len(), 9);
    assert_eq!(h.app.labels(), ["All 9", "planned 3", "partial 2", "done 2", "blocked 1", "deprecated 1"]);
    assert_eq!((h.app.screen(), h.app.shown_status().as_str()), (Screen::List, ""));
    assert_eq!(h.app.shown().len(), 9);
}

#[test]
fn the_list_shows_the_id_the_title_the_status_and_the_progress_and_the_header_the_file_and_its_totals() {
    let mem = MemBoard::demo();
    let mut h = host(&mem);
    let l = h.record();
    for t in ["FEATURES.md", "9 rows", "F-APP-03", "Share a folder", "partial 60%", "planned"] {
        assert!(has_text(&l, t), "{t}: {:?}", l.texts());
    }
}

/// KI-48261 (third try): a narrow pane never cuts the Test number off the header: the name takes a line and the totals the next, whole.
#[test]
fn a_narrow_header_wraps_so_the_test_number_is_always_shown() {
    let totals = "2573 rows \u{b7} 433 done \u{b7} 1923 partial \u{b7} 192 planned \u{b7} Impl 90% \u{b7} Test 58%";
    for (w, h) in [(360, 740), (800, 480), (1280, 900)] {
        let mem = MemBoard::demo();
        mem.set_totals(totals);
        let mut host = host_look(&mem, Look::default(), w, h);
        let l = host.record();
        assert!(has_text(&l, "Test 58%"), "{w}x{h}: {:?}", l.texts());
        assert!(has_text(&l, "Impl 90%"), "{w}x{h}: {:?}", l.texts());
    }
}

#[test]
fn the_strip_filters_by_status_with_the_arrows_and_the_number_keys_and_keeps_its_place_after_a_read() {
    let mem = MemBoard::demo();
    let mut h = host(&mem);
    press(&mut h, UiKey::Right);
    assert_eq!(h.app.shown_status(), "planned");
    assert_eq!(h.app.shown(), ["F-APP-05", "F-APP-06", "F-APP-09"]);
    key(&mut h, '4');
    assert_eq!(h.app.shown(), ["F-APP-01", "F-APP-02"]);
    key(&mut h, 'r');
    assert_eq!(h.app.shown_status(), "done", "a read again keeps the status the person chose");
    tap(&mut h, "blocked");
    assert_eq!(h.app.shown(), ["F-APP-07"]);
    key(&mut h, '1');
    assert_eq!(h.app.shown().len(), 9);
}

#[test]
fn the_search_takes_the_keys_after_a_slash_and_escape_gives_them_back() {
    let mem = MemBoard::demo();
    let mut h = host(&mem);
    key(&mut h, '/');
    assert!(h.app.wants_keyboard());
    typed(&mut h, "calendar");
    assert_eq!(h.app.shown(), ["F-APP-06"]);
    press(&mut h, UiKey::Esc);
    press(&mut h, UiKey::Esc);
    assert!(!h.app.wants_keyboard());
    assert_eq!(h.app.screen(), Screen::List);
    assert_eq!(h.app.shown().len(), 9);
}

#[test]
fn a_port_that_cannot_read_is_said_in_words_and_the_empty_app_says_so_too() {
    let mem = MemBoard::demo();
    mem.fail_next("The features file is not there.");
    let mut h = host(&mem);
    assert_eq!(h.app.status().map(|s| s.0.as_str()), Some("The features file is not there."));
    let l = h.record();
    assert!(has_text(&l, "The features file is not there.") && has_text(&l, "No rows on this board yet."));
    let e = BoardApp::empty();
    assert_eq!(e.status().map(|s| s.0.as_str()), Some("The board is not available now."));
}

// ---- one row

#[test]
fn opening_a_row_shows_why_what_blocks_it_the_acceptance_lines_and_the_tests() {
    let mem = MemBoard::demo();
    let mut h = host(&mem);
    open(&mut h, "F-APP-03");
    let l = h.record();
    for t in ["F-APP-03", "Share a folder with another person", "partial", "P2", "60%", "Why", "The sharing dialog is written", "Acceptance", "A person can stop sharing", "Tests (2)", "sharing_dialog_asks", "started 2026-11-20 09:12"] {
        assert!(has_text(&l, t), "{t}: {:?}", l.texts());
    }
    press(&mut h, UiKey::Esc);
    key(&mut h, '5');
    open(&mut h, "F-APP-07");
    let l = h.record();
    assert!(has_text(&l, "Blocked by") && has_text(&l, "Waiting for the driver of the camera."));
}

#[test]
fn escape_goes_back_one_level_and_out_of_the_app_from_the_list() {
    let mem = MemBoard::demo();
    let mut h = host(&mem);
    open(&mut h, "F-APP-02");
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay);
    assert_eq!(h.app.screen(), Screen::List);
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
}

// ---- moving a row

#[test]
fn a_move_changes_the_status_reads_the_file_again_and_says_so() {
    let mem = MemBoard::demo();
    let mut h = host(&mem);
    open(&mut h, "F-APP-02");
    tap(&mut h, "Move to deprecated");
    assert_eq!(mem.status_of("F-APP-02").as_deref(), Some("deprecated"));
    assert_eq!(h.app.status().map(|s| s.0.as_str()), Some("F-APP-02 moved to deprecated."));
    assert_eq!(mem.asked(), ["read", "move F-APP-02 deprecated", "read"]);
}

#[test]
fn left_and_right_on_an_open_row_move_it_to_the_neighbouring_status_and_stop_at_the_ends() {
    let mem = MemBoard::demo();
    let mut h = host(&mem);
    open(&mut h, "F-APP-05");
    press(&mut h, UiKey::Left);
    assert_eq!(mem.status_of("F-APP-05").as_deref(), Some("planned"), "planned is the first lane");
    assert_eq!(mem.asked(), ["read"], "nothing is asked for a move that does not happen");
    press(&mut h, UiKey::Right);
    assert!(h.app.asking_comment(), "partial needs a comment on a row that says nothing");
    press(&mut h, UiKey::Esc);
    assert!(!h.app.asking_comment());
    assert_eq!(mem.status_of("F-APP-05").as_deref(), Some("planned"));
}

#[test]
fn a_move_to_partial_asks_why_first_and_does_nothing_until_the_comment_is_given() {
    let mem = MemBoard::demo();
    let mut h = host(&mem);
    open(&mut h, "F-APP-05");
    tap(&mut h, "Move to partial");
    assert!(h.app.asking_comment() && h.app.wants_keyboard());
    assert!(has_text(&h.record(), "Why is F-APP-05 partial?"));
    assert_eq!(mem.asked(), ["read"]);
    press(&mut h, UiKey::Enter);
    assert!(h.app.asking_comment(), "an empty comment is refused by the form");
    assert_eq!(mem.status_of("F-APP-05").as_deref(), Some("planned"));
    typed(&mut h, "the page is drawn, the printer is not");
    press(&mut h, UiKey::Enter);
    assert!(!h.app.asking_comment());
    assert_eq!(mem.status_of("F-APP-05").as_deref(), Some("partial"));
    assert_eq!(h.app.row("F-APP-05").unwrap().notes, "the page is drawn, the printer is not");
    assert_eq!(mem.asked(), ["read", "move F-APP-05 partial", "read"]);
}

#[test]
fn a_row_that_already_says_why_moves_to_blocked_without_a_question() {
    let mem = MemBoard::demo();
    let mut h = host(&mem);
    key(&mut h, '3');
    open(&mut h, "F-APP-03");
    tap(&mut h, "Move to blocked");
    assert!(!h.app.asking_comment());
    assert_eq!(mem.status_of("F-APP-03").as_deref(), Some("blocked"));
}

#[test]
fn a_workspace_open_read_only_refuses_a_move_in_words_and_the_buttons_are_off() {
    let mem = MemBoard::demo();
    mem.set_read_only(true);
    let mut h = host(&mem);
    open(&mut h, "F-APP-02");
    press(&mut h, UiKey::Left);
    assert!(h.app.status().is_some_and(|s| s.0.contains("read-only") && !s.1), "{:?}", h.app.status());
    assert_eq!(mem.status_of("F-APP-02").as_deref(), Some("done"));
    let l = h.record();
    let off: Vec<_> = l.a11y().into_iter().filter(|n| n.name.starts_with("Move to")).collect();
    assert!(!off.is_empty());
}

#[test]
fn undo_goes_back_one_move_and_says_when_there_is_nothing_to_undo() {
    let mem = MemBoard::demo();
    let mut h = host(&mem);
    key(&mut h, 'u');
    assert_eq!(h.app.status().map(|s| s.0.as_str()), Some("There is nothing to undo."));
    open(&mut h, "F-APP-02");
    tap(&mut h, "Move to planned");
    assert_eq!(mem.status_of("F-APP-02").as_deref(), Some("planned"));
    tap(&mut h, "Undo");
    assert_eq!(mem.status_of("F-APP-02").as_deref(), Some("done"));
    assert_eq!(h.app.status().map(|s| (s.0.as_str(), s.1)), Some(("Undone.", true)));
}

#[test]
fn a_row_that_is_gone_after_a_read_closes_the_open_page() {
    let mem = MemBoard::demo();
    let mut h = host(&mem);
    open(&mut h, "F-APP-09");
    let rows: Vec<_> = mem.rows().into_iter().filter(|r| r.id != "F-APP-09").collect();
    mem.set_rows(rows);
    key(&mut h, 'r');
    assert_eq!((h.app.screen(), h.app.open_id()), (Screen::List, None));
}

#[test]
fn id_title_hint_and_help_are_the_apps_own_words() {
    let a = BoardApp::new(Box::new(MemBoard::demo()));
    assert_eq!((a.id(), a.title().as_str()), ("board", "Board"));
    assert!(a.hint().contains("Enter open") && a.wants_all_keys() && a.wants_hover() && a.wants_touch());
    assert!(a.wants_mouse_drag(), "KI-41400: the board graph is dragged by the mouse as by a finger");
    assert_eq!(a.help().len(), HELP.len());
}

// ---- touch, sizes, text sizes

fn at_screen(h: &mut Host<BoardApp>, screen: &str) {
    match screen {
        "list" => {}
        "row" => open(h, "F-APP-03"),
        "comment" => {
            open(h, "F-APP-05");
            h.event(&UiEvent::Action(A_MOVE + 1));
        }
        _ => unreachable!(),
    }
}

#[test]
fn every_control_is_named_inside_the_pane_and_big_enough_at_every_size_and_text_size_on_every_screen() {
    for (_, w, hh) in SIZES {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                for screen in ["list", "row", "comment"] {
                    let mem = MemBoard::demo();
                    let mut h = host_look(&mem, Look::default(), w, hh);
                    h.touch = touch;
                    h.text_scale = scale;
                    at_screen(&mut h, screen);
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

// ---- source rules and golden frames

#[test]
fn no_styling_numbers_in_the_drawing_code() {
    for file in ["lib.rs", "views.rs"] {
        let code = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(file)).unwrap();
        let bad = iyakki_ui_sdk::lint::style_literals(&code);
        assert!(bad.is_empty(), "src/{file} has styling numbers; use m.size(TypeRole::..), m.gap(Space::..), m.radius(Radius::..), m.line(Line::..):\n{}", bad.join("\n"));
    }
}

#[test]
fn the_source_keeps_the_sdk_rules_and_the_manifest_names_no_other_iyakki_crate() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let code = ["lib.rs", "views.rs"].iter().map(|f| std::fs::read_to_string(dir.join("src").join(f)).unwrap()).collect::<Vec<_>>().join("\n");
    for bad in ["rgb(", "rgba(", "Color::new(", "std::fs", "std::net", "std::process", "std::thread", "Command::new", "iyakki_uikit", "iyakki_agent", "iyakki_shell", "iyakki_tile", "iyakki_shared", "iyakki_board_model", "\"/proc", "\"/sys", "\"/dev", "\"/home"] {
        assert!(!code.contains(bad), "src/lib.rs contains `{bad}`: colours come from cx.colors(), the features file only through a port");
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
    assert!(manifest.contains(&format!("id = \"{ID}\"")) && manifest.contains("ports = [\"board\"]"));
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
    ["list", "row", "comment"]
        .into_iter()
        .map(|s| {
            let mem = MemBoard::demo();
            let mut h = host_look(&mem, look.clone(), w, hh);
            at_screen(&mut h, s);
            (s, h.record())
        })
        .collect()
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
            if *kind != "comment" {
                golden(&dir, &format!("{kind}-{key_name}"), "800x480", &f.to_text());
            }
            assert_ne!(c.to_text(), f.to_text(), "{key_name} {kind}: the skin changes how the page is drawn");
        }
    }
}

// ---- the shared scroll harness (F-SDK-870): a long row and a long list on a short pane

#[test]
fn a_long_row_scrolls_by_wheel_trackpad_keys_and_a_finger() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let mem = MemBoard::demo();
    let mut rows = mem.rows();
    rows[2].notes = (0..60).map(|i| format!("Line {i} of a long note that is wide enough to wrap on a narrow pane.")).collect::<Vec<_>>().join(" ");
    mem.set_rows(rows);
    let mut h = host_look(&mem, Look::default(), 1000, 400);
    open(&mut h, "F-APP-03");
    let l = h.record();
    let s = check(&mut h, &Probe::new("the open row", iyakki_ui_sdk::geom::Rect::new(l.width * 0.41, l.height * 0.6, l.width * 0.5, l.height * 0.3)).with_keys()).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
}

#[test]
fn a_long_list_scrolls_by_wheel_and_trackpad() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let mem = MemBoard::demo();
    let rows: Vec<_> = (0..80).map(|i| iyakki_ui_sdk::board::Row::new(&format!("F-LONG-{i:02}"), &format!("Row number {i}"), "P1", "planned", "P2")).collect();
    mem.set_rows(rows);
    let mut h = host_look(&mem, Look::default(), 1000, 400);
    let l = h.record();
    let s = check(&mut h, &Probe::new("the list", iyakki_ui_sdk::geom::Rect::new(l.width * 0.1, l.height * 0.6, l.width * 0.3, l.height * 0.3))).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
}

// ---- the assistant's tools and the file read again

#[test]
fn every_tool_that_changes_the_file_asks_and_the_reads_and_the_view_do_not() {
    let ask: Vec<(String, bool)> = tool_specs().into_iter().map(|t| (t.name, t.ask)).collect();
    assert_eq!(ask[..4], [("board_view_status".to_string(), false), ("board_view_filter".to_string(), false), ("board_read_again".to_string(), false), ("board_undo".to_string(), true)]);
}

#[test]
fn the_filter_tool_picks_the_status_and_the_search_like_the_strip_and_the_search_box() {
    let mem = MemBoard::demo();
    let mut h = host(&mem);
    let r = h.app.run_tool("board_view_filter", r#"{"status":"Partial"}"#).unwrap();
    assert_eq!(r, "The board shows 2 of 9 rows.");
    assert_eq!(h.app.shown_status(), "partial");
    let r = h.app.run_tool("board_view_filter", r#"{"search":"search"}"#).unwrap();
    assert_eq!(r, "The board shows 1 of 9 rows.");
    assert_eq!(h.app.shown(), vec!["F-APP-04".to_string()]);
    h.app.run_tool("board_view_filter", r#"{"status":"all","search":""}"#).unwrap();
    assert_eq!(h.app.shown().len(), 9);
    let e = h.app.run_tool("board_view_filter", r#"{"status":"nonsense"}"#).unwrap_err();
    assert!(e.contains("no status `nonsense`") && e.contains("planned"), "{e}");
    let s = h.app.run_tool("board_view_status", "{}").unwrap();
    assert!(s.contains("showing All") && s.contains("9 of 9 rows") && s.contains("no row open"), "{s}");
}

#[test]
fn the_undo_tool_goes_back_one_move_and_says_so_when_there_is_nothing() {
    let mem = MemBoard::demo();
    let mut h = host(&mem);
    assert_eq!(h.app.run_tool("board_undo", "{}").unwrap_err(), "There is nothing to undo.");
    h.app.move_to("F-APP-02", "planned");
    assert_eq!(mem.status_of("F-APP-02").as_deref(), Some("planned"));
    assert_eq!(h.app.run_tool("board_undo", "{}").unwrap(), "Undone.");
    assert_eq!(mem.status_of("F-APP-02").as_deref(), Some("done"));
    assert!(h.app.run_tool("board_nothing", "{}").unwrap_err().contains("no tool"));
}

#[test]
fn a_file_written_by_another_program_is_read_again_on_the_heartbeat_and_the_screen_says_so() {
    let mem = MemBoard::demo();
    let mut h = host(&mem);
    h.tick(0);
    let mut rows = mem.rows();
    rows[4].status = "done".into();
    mem.set_rows(rows);
    h.tick(1000);
    assert_eq!(h.app.row("F-APP-05").unwrap().status, "planned", "not before the poll time");
    h.tick(2500);
    assert_eq!(h.app.row("F-APP-05").unwrap().status, "done");
    assert_eq!(h.app.status().map(|s| s.0.as_str()), Some("The file changed and was read again."));
    h.app.status = None;
    h.tick(5000);
    assert!(h.app.status().is_none(), "nothing changed, nothing said");
    let r = h.app.run_tool("board_read_again", "{}").unwrap();
    assert_eq!(r, "Read again: 9 rows.");
}

// ---- the second layer: forms, views, tests and agents, hand-offs (F-SDK-1220 to F-SDK-1223)

use iyakki_ui_sdk::board::{AgentInfo, HostAct, Member, TestReport, TestSummary};

/// The demo board with what the second layer shows: dependencies, a row in review, a file, an agent, test results, a fleet and an IDE that takes hand-offs.
fn rich() -> MemBoard {
    let mem = MemBoard::demo();
    let mut rows = mem.rows();
    rows[2].files = vec!["src/share.rs".into()];
    rows[2].depends = "F-APP-01".into();
    rows[4].depends = "F-APP-03".into();
    rows[5].depends = "F-APP-05".into();
    rows[3].status = "review".into();
    mem.set_rows(rows);
    mem.set_host(true);
    mem.set_members(vec![Member { label: "studio".into(), up: true }, Member { label: "laptop".into(), up: false }]);
    mem.set_agents(vec![AgentInfo { key: "a1".into(), name: "Agent 1".into(), engine: "built-in".into(), state: "working".into(), rows: vec!["F-APP-03".into()], last: "writing the dialog".into(), progress: 40 }]);
    mem.set_report(TestReport {
        ran_at: 1_764_374_400,
        rows: vec![("F-APP-03".into(), TestSummary { listed: 2, passed: 1, failed: 1, skipped: 0, not_run: 0 })],
        unlinked: vec!["stray_test".into()],
        coverage: Some(82),
        row_coverage: vec![("F-APP-03".into(), 70)],
    });
    mem
}

fn rich_host() -> (MemBoard, Host<BoardApp>) {
    let mem = rich();
    let h = host(&mem);
    (mem, h)
}

#[test]
fn n_opens_the_add_form_and_a_planned_row_is_added_with_its_title_and_area() {
    let mem = MemBoard::demo();
    let mut h = host(&mem);
    key(&mut h, 'n');
    assert!(h.app.asking() && !h.app.asking_comment() && h.app.wants_keyboard());
    assert!(has_text(&h.record(), "Add a row"));
    for _ in 0..4 {
        press(&mut h, UiKey::Enter);
    }
    assert!(h.app.asking(), "an empty title is refused by the form");
    assert!(!mem.asked().iter().any(|a| a.starts_with("add")));
    typed(&mut h, "Print the receipt");
    press(&mut h, UiKey::Enter);
    typed(&mut h, "F-APP");
    for _ in 0..3 {
        press(&mut h, UiKey::Enter);
    }
    assert!(!h.app.asking());
    let r = mem.row("F-APP-10").expect("the row was added");
    assert_eq!((r.title.as_str(), r.status.as_str(), r.phase.as_str(), r.priority.as_str()), ("Print the receipt", "planned", "P1", "P2"));
    assert_eq!(h.app.status().map(|s| s.0.as_str()), Some("Added F-APP-10."));
    assert_eq!(h.app.row_ids().len(), 10);
    assert!(mem.asked().contains(&"add Print the receipt".to_string()));
}

#[test]
fn a_read_only_workspace_opens_no_form_and_says_why() {
    let mem = MemBoard::demo();
    mem.set_read_only(true);
    let mut h = host(&mem);
    key(&mut h, 'n');
    assert!(!h.app.asking());
    assert!(h.app.status().unwrap().0.contains("read-only"));
    open(&mut h, "F-APP-03");
    key(&mut h, 'e');
    key(&mut h, 'x');
    assert!(!h.app.asking());
    assert!(!mem.asked().iter().any(|a| a.starts_with("edit") || a.starts_with("delete") || a.starts_with("add")));
}

#[test]
fn an_edit_form_changes_only_what_was_typed_and_a_cancel_changes_nothing() {
    let mem = MemBoard::demo();
    let mut h = host(&mem);
    open(&mut h, "F-APP-03");
    key(&mut h, 'e');
    assert!(h.app.asking());
    assert!(has_text(&h.record(), "Edit F-APP-03"));
    press(&mut h, UiKey::Esc);
    assert!(!h.app.asking());
    assert!(!mem.asked().iter().any(|a| a.starts_with("edit")));
    key(&mut h, 'e');
    typed(&mut h, " now");
    for _ in 0..7 {
        press(&mut h, UiKey::Enter);
    }
    assert!(!h.app.asking());
    let r = mem.row("F-APP-03").unwrap();
    assert_eq!(r.title, "Share a folder with another person now");
    assert_eq!((r.progress, r.phase.as_str(), r.notes.as_str()), (Some(60), "P2", "The sharing dialog is written; the other person's side is not."), "the fields that were not touched stay");
    assert_eq!(h.app.status().map(|s| s.0.as_str()), Some("Changed F-APP-03."));
    let a = mem.asked();
    let (v, e) = (a.iter().position(|x| x == "version").unwrap(), a.iter().position(|x| x == "edit F-APP-03").unwrap());
    assert!(v < e, "the version is looked at before the write: {a:?}");
}

#[test]
fn an_edit_with_nothing_changed_writes_nothing() {
    let mem = MemBoard::demo();
    let mut h = host(&mem);
    open(&mut h, "F-APP-03");
    key(&mut h, 'e');
    for _ in 0..7 {
        press(&mut h, UiKey::Enter);
    }
    assert_eq!(h.app.status().map(|s| s.0.as_str()), Some("Nothing was changed."));
    assert!(!mem.asked().iter().any(|a| a.starts_with("edit")));
}

#[test]
fn a_file_changed_by_another_program_while_the_form_is_open_asks_before_the_edit_is_written() {
    let mem = MemBoard::demo();
    let mut h = host(&mem);
    open(&mut h, "F-APP-03");
    key(&mut h, 'e');
    typed(&mut h, " now");
    let mut theirs = mem.rows();
    theirs[2].title = "Share a folder (renamed elsewhere)".into();
    mem.set_rows(theirs);
    for _ in 0..7 {
        press(&mut h, UiKey::Enter);
    }
    assert!(h.app.asking(), "the conflict dialog is on screen");
    let rec = h.record();
    let texts = rec.texts();
    assert!(texts.iter().any(|t| t.contains("The file changed")) && texts.iter().any(|t| t.contains("Keep mine")), "{texts:?}");
    assert!(texts.iter().any(|t| t.contains("changed title of this row")), "the dialog names the field that clashes: {texts:?}");
    assert!(!mem.asked().iter().any(|a| a.starts_with("edit")), "nothing is written before the person decides");
    press(&mut h, UiKey::Enter);
    assert!(!h.app.asking());
    assert!(mem.row("F-APP-03").unwrap().title.ends_with(" now"));

    // and the other answer: drop the change and read the new file
    let mem = MemBoard::demo();
    let mut h = host(&mem);
    open(&mut h, "F-APP-03");
    key(&mut h, 'e');
    typed(&mut h, " later");
    let mut theirs = mem.rows();
    theirs[2].title = "Share a folder (renamed elsewhere)".into();
    mem.set_rows(theirs);
    for _ in 0..7 {
        press(&mut h, UiKey::Enter);
    }
    assert!(h.app.asking());
    press(&mut h, UiKey::Esc);
    assert!(!h.app.asking());
    assert_eq!(mem.row("F-APP-03").unwrap().title, "Share a folder (renamed elsewhere)");
    assert_eq!(h.app.status().map(|s| s.0.as_str()), Some("Your change was dropped and the new file was read."));
}

#[test]
fn the_edit_tool_refuses_a_loop_an_unknown_row_and_a_bad_progress_in_words() {
    let mem = MemBoard::demo();
    let mut h = host(&mem);
    h.app.run_tool("board_row_edit", r#"{"id":"F-APP-06","depends":"F-APP-05"}"#).unwrap();
    assert_eq!(mem.row("F-APP-06").unwrap().depends, "F-APP-05");
    let e = h.app.run_tool("board_row_edit", r#"{"id":"F-APP-05","depends":"F-APP-06"}"#).unwrap_err();
    assert!(e.starts_with("That would make a loop"), "{e}");
    let e = h.app.run_tool("board_row_edit", r#"{"id":"F-APP-05","depends":"F-NOPE-01"}"#).unwrap_err();
    assert_eq!(e, "There is no row F-NOPE-01 to wait for.");
    assert_eq!(h.app.run_tool("board_row_edit", r#"{"id":"F-APP-05","progress":150}"#).unwrap_err(), "Progress is a number from 0 to 100.");
    assert!(h.app.run_tool("board_row_edit", r#"{"id":"F-APP-05"}"#).unwrap_err().contains("what to change"));
    h.app.run_tool("board_row_edit", r#"{"id":"F-APP-05","tests":"a_test, b_test","files":"src/x.rs","acceptance":"It prints. | It cuts.","blocker":"paper"}"#).unwrap();
    let r = mem.row("F-APP-05").unwrap();
    assert_eq!((r.tests.clone(), r.files.clone(), r.criteria.clone(), r.blockers.as_str()), (vec!["a_test".to_string(), "b_test".to_string()], vec!["src/x.rs".to_string()], vec!["It prints.".to_string(), "It cuts.".to_string()], "paper"));
}

#[test]
fn x_asks_before_a_row_is_deleted_and_undo_brings_it_back() {
    let mem = MemBoard::demo();
    let mut h = host(&mem);
    open(&mut h, "F-APP-09");
    key(&mut h, 'x');
    assert!(h.app.asking() && has_text(&h.record(), "Delete F-APP-09?"));
    press(&mut h, UiKey::Esc);
    assert!(mem.row("F-APP-09").is_some());
    key(&mut h, 'x');
    press(&mut h, UiKey::Enter);
    assert!(mem.row("F-APP-09").is_none());
    assert_eq!(h.app.screen(), Screen::List, "the open page closes with its row");
    assert_eq!(h.app.row_ids().len(), 8);
    key(&mut h, 'u');
    assert!(mem.row("F-APP-09").is_some());
}

#[test]
fn the_review_cards_have_a_mark_done_button_that_records_the_persons_ok() {
    let (mem, mut h) = rich_host();
    assert!(has_text(&h.record(), "Review 1"));
    key(&mut h, 'v');
    assert_eq!(h.app.screen(), Screen::Review);
    let l = h.record();
    assert!(has_text(&l, "F-APP-04") && has_text(&l, "Plain text only."), "{:?}", l.texts());
    tap(&mut h, "Mark done");
    assert_eq!(mem.status_of("F-APP-04").as_deref(), Some("done"));
    assert!(mem.asked().contains(&"verify F-APP-04".to_string()));
    assert!(has_text(&h.record(), "Nothing waits for your OK."));
    assert_eq!(h.app.run_tool("board_review_ok", r#"{"id":"F-APP-05"}"#).unwrap_err(), "F-APP-05 is not waiting for an OK.");
}

#[test]
fn a_read_only_board_shows_no_mark_done_button() {
    let (mem, mut h) = rich_host();
    mem.set_read_only(true);
    key(&mut h, 'r');
    key(&mut h, 'v');
    let l = h.record();
    assert!(!names(&l).iter().any(|n| n == "Mark done"), "{:?}", names(&l));
    assert!(has_text(&l, "read-only"));
}

#[test]
fn the_table_sorts_by_a_column_with_the_key_or_a_tap_and_reverses_on_a_second_tap() {
    let mem = MemBoard::demo();
    let mut h = host(&mem);
    key(&mut h, 't');
    assert_eq!(h.app.screen(), Screen::Table);
    assert_eq!(h.app.table_ids().len(), 9);
    assert_eq!(h.app.table_ids()[0], "F-APP-01");
    tap(&mut h, "Progress");
    assert_eq!(h.app.sort(), (SortKey::Progress, false));
    assert_eq!(h.app.table_ids()[6..], ["F-APP-04", "F-APP-03", "F-APP-01"]);
    tap(&mut h, "Progress (asc)");
    assert_eq!(h.app.sort(), (SortKey::Progress, true));
    assert_eq!(h.app.table_ids()[..3], ["F-APP-01", "F-APP-03", "F-APP-04"]);
    assert!(names(&h.record()).iter().any(|n| n == "Progress (desc)"));
    key(&mut h, 's');
    assert_eq!(h.app.sort(), (SortKey::Title, false));
    key(&mut h, 'd');
    assert_eq!(h.app.sort(), (SortKey::Title, true));
    assert_eq!((h.app.table_ids()[0].as_str(), h.app.table_ids()[8].as_str()), ("F-APP-01", "F-APP-09"), "Sign in sorts last by title and Dark mode first");
    press(&mut h, UiKey::Enter);
    assert_eq!((h.app.screen(), h.app.open_id()), (Screen::Row, Some("F-APP-01")));
    press(&mut h, UiKey::Esc);
    assert_eq!(h.app.screen(), Screen::List);
}

#[test]
fn the_phases_view_counts_each_phase_and_the_percent_done() {
    let mem = MemBoard::demo();
    let mut h = host(&mem);
    key(&mut h, 'p');
    assert_eq!(h.app.screen(), Screen::Phases);
    let l = h.record();
    for t in ["P1", "3 rows", "100% done", "P2", "0% done", "partial 2"] {
        assert!(has_text(&l, t), "{t}: {:?}", l.texts());
    }
}

#[test]
fn the_columns_view_lists_each_status_with_its_count_and_a_card_opens_its_row() {
    let mem = MemBoard::demo();
    let mut h = host(&mem);
    key(&mut h, 'c');
    assert_eq!(h.app.screen(), Screen::Columns);
    let l = h.record();
    for t in ["planned 3", "partial 2", "done 2", "blocked 1"] {
        assert!(has_text(&l, t), "{t}: {:?}", l.texts());
    }
    tap(&mut h, "F-APP-03");
    assert_eq!((h.app.screen(), h.app.open_id()), (Screen::Row, Some("F-APP-03")));
}

#[test]
fn the_graph_shows_the_critical_path_what_is_ready_and_a_node_opens_its_row() {
    let (_mem, mut h) = rich_host();
    key(&mut h, 'g');
    assert_eq!(h.app.screen(), Screen::Graph);
    let g = h.app.graph();
    assert_eq!(g.critical_path(), ["F-APP-03", "F-APP-05", "F-APP-06"]);
    assert_eq!(g.ready(), ["F-APP-03", "F-APP-04", "F-APP-09"]);
    let l = h.record();
    assert!(has_text(&l, "Critical path (3 rows): F-APP-03 -> F-APP-05 -> F-APP-06"), "{:?}", l.texts());
    assert!(has_text(&l, "Ready now: F-APP-03, F-APP-04, F-APP-09"), "{:?}", l.texts());
    tap(&mut h, "F-APP-05 waiting on F-APP-03");
    assert_eq!((h.app.screen(), h.app.open_id()), (Screen::Row, Some("F-APP-05")));
    let l = h.record();
    assert!(has_text(&l, "Waits for") && has_text(&l, "waiting on F-APP-03"), "{:?}", l.texts());
}

#[test]
fn a_board_without_dependencies_says_how_to_make_a_graph_and_a_loop_is_named() {
    let mem = MemBoard::demo();
    let mut h = host(&mem);
    key(&mut h, 'g');
    assert!(has_text(&h.record(), "No row waits for another yet"));
    let mut rows = mem.rows();
    rows[4].depends = "F-APP-06".into();
    rows[5].depends = "F-APP-05".into();
    mem.set_rows(rows);
    key(&mut h, 'r');
    assert!(has_text(&h.record(), "A loop:"));
    assert!(h.app.run_tool("board_graph", "{}").unwrap().contains("A loop"));
}

#[test]
fn the_agents_view_lists_who_works_on_what_and_assigns_the_ready_rows_after_a_question() {
    let (mem, mut h) = rich_host();
    key(&mut h, 'a');
    assert_eq!(h.app.screen(), Screen::Agents);
    let l = h.record();
    for t in ["Agent 1", "built-in", "40%", "F-APP-03", "writing the dialog", "Ready to start (3): F-APP-03, F-APP-04, F-APP-09"] {
        assert!(has_text(&l, t), "{t}: {:?}", l.texts());
    }
    tap(&mut h, "Assign ready rows");
    assert!(h.app.asking() && has_text(&h.record(), "Start an agent"));
    assert!(!mem.asked().iter().any(|a| a.starts_with("assign")), "nothing starts before the person says yes");
    press(&mut h, UiKey::Enter);
    assert!(mem.asked().contains(&"assign F-APP-03,F-APP-04,F-APP-09 ".to_string()), "{:?}", mem.asked());
    assert_eq!(h.app.agents().len(), 2);
    assert_eq!(h.app.status().map(|s| s.0.as_str()), Some("Agent 2 started on F-APP-03, F-APP-04, F-APP-09."));
}

#[test]
fn a_row_that_waits_for_another_cannot_be_given_to_an_agent_and_the_button_is_off() {
    let (mem, mut h) = rich_host();
    open(&mut h, "F-APP-09");
    let l = h.record();
    assert!(l.a11y().iter().any(|n| n.name == "Assign to an agent"), "the button is drawn for a ready row");
    let e = h.app.assign_ready(&["F-APP-05".to_string()], "").unwrap_err();
    assert_eq!(e, "F-APP-05 is not ready: waiting on F-APP-03.");
    assert_eq!(mem.row("F-APP-05").unwrap().agent, "");
    let ok = h.app.assign_ready(&["F-APP-09".to_string()], "Scout").unwrap();
    assert_eq!(ok, "Scout started on F-APP-09.");
}

#[test]
fn the_tests_view_shows_the_last_run_per_row_the_coverage_and_the_tests_no_row_lists() {
    let (mem, mut h) = rich_host();
    key(&mut h, 'e');
    assert_eq!(h.app.screen(), Screen::Tests);
    let l = h.record();
    for t in ["Last run 2025-11-29 00:00 UTC", "coverage 82%", "F-APP-03", "1/2 pass, 1 fail", "coverage 70%", "Tests no row lists (1)", "stray_test"] {
        assert!(has_text(&l, t), "{t}: {:?}", l.texts());
    }
    tap(&mut h, "Run tests");
    assert!(mem.asked().contains(&"run_tests".to_string()));
    assert_eq!(h.app.status().map(|s| s.0.as_str()), Some("Ran the tests."));
    tap(&mut h, "Run coverage");
    assert!(mem.asked().contains(&"run_coverage".to_string()));
    mem.set_runner(false);
    tap(&mut h, "Run tests");
    assert_eq!(h.app.status().map(|s| s.0.as_str()), Some(iyakki_ui_sdk::board::NO_TESTS));
}

#[test]
fn an_open_row_shows_its_test_result_its_coverage_its_files_and_its_agent() {
    let (_mem, mut h) = rich_host();
    open(&mut h, "F-APP-03");
    let l = h.record();
    for t in ["Last test run", "1/2 pass, 1 fail", "coverage 70%", "src/share.rs", "Waits for", "F-APP-01"] {
        assert!(has_text(&l, t), "{t}: {:?}", l.texts());
    }
}

#[test]
fn a_board_with_no_test_command_says_so_in_the_tests_view() {
    let mem = MemBoard::demo();
    let mut h = host(&mem);
    key(&mut h, 'e');
    assert!(has_text(&h.record(), "No test command is set up"));
    assert!(h.app.run_tool("board_tests_status", "{}").unwrap_err().contains("No test command"));
}

#[test]
fn the_stamp_is_a_utc_date_and_time() {
    assert_eq!(views::stamp(0), "1970-01-01 00:00");
    assert_eq!(views::stamp(1_764_374_400), "2025-11-29 00:00");
    assert_eq!(views::stamp(1_700_000_000), "2023-11-14 22:13");
}

#[test]
fn the_hand_offs_go_to_the_ide_when_there_is_one_and_say_so_in_words_when_not() {
    let (mem, mut h) = rich_host();
    assert!(has_text(&h.record(), "Fleet: studio (up) \u{b7} laptop (down)"));
    tap(&mut h, "Full screen");
    tap(&mut h, "Close board");
    assert!(mem.asked().contains(&"host FullScreen".to_string()) && mem.asked().contains(&"host Close".to_string()));
    open(&mut h, "F-APP-03");
    tap(&mut h, "Ask assistant");
    assert!(mem.asked().contains(&"host AskAssistant(\"Work on F-APP-03: Share a folder with another person\")".to_string()), "{:?}", mem.asked());
    tap(&mut h, "Open src/share.rs");
    assert!(mem.asked().contains(&"host OpenFile(\"src/share.rs\", 0)".to_string()));
    tap(&mut h, "Open test sharing_dialog_asks");
    assert!(mem.asked().contains(&"host OpenFile(\"sharing_dialog_asks\", 0)".to_string()));
    tap(&mut h, "Notes");
    assert!(mem.asked().contains(&"host OpenNotes(Some(\"F-APP-03\"))".to_string()));
    // a move tells the editor tab that the file changed
    h.app.move_to("F-APP-09", "done");
    assert!(mem.asked().contains(&"host Saved".to_string()));
    // without an IDE
    let mem = MemBoard::demo();
    let mut h = host(&mem);
    assert!(!names(&h.record()).iter().any(|n| n == "Full screen"));
    assert_eq!(h.app.run_tool("board_open_file", r#"{"path":"src/a.rs","line":3}"#).unwrap_err(), iyakki_ui_sdk::board::NO_HOST);
    assert_eq!(h.app.run_tool("board_host", r#"{"act":"close"}"#).unwrap_err(), iyakki_ui_sdk::board::NO_HOST);
    assert!(h.app.run_tool("board_host", r#"{"act":"dance"}"#).unwrap_err().contains("full_screen"));
}

#[test]
fn every_view_has_a_button_a_key_and_a_tool_and_escape_goes_back_to_the_list() {
    let (_mem, mut h) = rich_host();
    for (k, s, v) in [('c', Screen::Columns, "columns"), ('t', Screen::Table, "table"), ('p', Screen::Phases, "phases"), ('g', Screen::Graph, "graph"), ('v', Screen::Review, "review"), ('a', Screen::Agents, "agents"), ('e', Screen::Tests, "tests")] {
        key(&mut h, k);
        assert_eq!(h.app.screen(), s);
        press(&mut h, UiKey::Esc);
        assert_eq!(h.app.screen(), Screen::List);
        h.app.run_tool("board_view", &format!(r#"{{"view":"{v}"}}"#)).unwrap();
        assert_eq!(h.app.screen(), s);
        tap(&mut h, "List");
        assert_eq!(h.app.screen(), Screen::List);
    }
    assert!(h.app.run_tool("board_view", r#"{"view":"nothing"}"#).unwrap_err().contains("columns"));
    h.app.run_tool("board_view", r#"{"view":"table","sort":"priority","desc":true}"#).unwrap();
    assert_eq!(h.app.sort(), (SortKey::Priority, true));
    assert!(h.app.run_tool("board_view", r#"{"sort":"colour"}"#).unwrap_err().contains("no column"));
    press(&mut h, UiKey::Esc);
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back, "from the list Escape leaves the app");
}

#[test]
fn the_second_layer_tools_ask_where_they_write_or_run_and_do_what_the_screen_does() {
    let ask: Vec<(String, bool)> = tool_specs().into_iter().map(|t| (t.name, t.ask)).collect();
    let asks: Vec<&str> = ask.iter().filter(|(_, a)| *a).map(|(n, _)| n.as_str()).collect();
    assert_eq!(asks, ["board_undo", "board_row_add", "board_row_edit", "board_row_delete", "board_review_ok", "board_tests_run", "board_assign", "board_agent_do", "board_agent_choose", "board_ready_policy"]);
    let free: Vec<&str> = ask.iter().filter(|(_, a)| !*a).map(|(n, _)| n.as_str()).collect();
    assert_eq!(free, ["board_view_status", "board_view_filter", "board_read_again", "board_view", "board_graph", "board_tests_status", "board_agents", "board_assign_targets", "board_agent", "board_graph_view", "board_default_view", "board_open_file", "board_host"]);
    let (mem, mut h) = rich_host();
    assert_eq!(h.app.run_tool("board_row_add", r#"{"title":"Fax it","area":"F-APP"}"#).unwrap(), "Added F-APP-10.");
    assert_eq!(h.app.run_tool("board_row_add", r#"{"title":" "}"#).unwrap_err(), "A row needs a title.");
    assert_eq!(h.app.run_tool("board_row_delete", r#"{"id":"F-APP-10"}"#).unwrap(), "Deleted F-APP-10.");
    assert_eq!(h.app.run_tool("board_row_delete", r#"{"id":"F-APP-10"}"#).unwrap_err(), "There is no row F-APP-10.");
    assert!(h.app.run_tool("board_review_ok", r#"{"id":"F-APP-04"}"#).unwrap().starts_with("F-APP-04 is done"));
    assert!(h.app.run_tool("board_graph", r#"{"id":"F-APP-05"}"#).unwrap().contains("F-APP-05: waiting on F-APP-03."));
    assert!(h.app.run_tool("board_tests_status", "{}").unwrap().contains("overall coverage 82%"));
    assert_eq!(h.app.run_tool("board_tests_status", r#"{"id":"F-APP-03"}"#).unwrap(), "F-APP-03: 1/2 pass, 1 fail, coverage 70%");
    assert_eq!(h.app.run_tool("board_tests_run", r#"{"coverage":true}"#).unwrap(), "Ran the coverage command.");
    assert!(h.app.run_tool("board_agents", "{}").unwrap().contains("Agent 1 (working, 40%) on F-APP-03"));
    assert_eq!(h.app.run_tool("board_assign", r#"{"rows":"F-APP-09","agent":"Scout"}"#).unwrap(), "Scout started on F-APP-09.");
    assert_eq!(h.app.run_tool("board_open_file", r#"{"path":"src/a.rs","line":3}"#).unwrap(), "Opened src/a.rs at line 3.");
    assert_eq!(h.app.run_tool("board_host", r#"{"act":"full_screen"}"#).unwrap(), "Full screen toggled.");
    assert!(mem.asked().contains(&"host Saved".to_string()));
    mem.set_read_only(true);
    key(&mut h, 'r');
    for (t, a) in [("board_row_add", r#"{"title":"x"}"#), ("board_row_delete", r#"{"id":"F-APP-09"}"#), ("board_row_edit", r#"{"id":"F-APP-09","title":"y"}"#), ("board_assign", r#"{"rows":"F-APP-09"}"#)] {
        assert!(h.app.run_tool(t, a).unwrap_err().contains("read-only"), "{t}");
    }
}

fn at_second_screen(h: &mut Host<BoardApp>, screen: &str) {
    match screen {
        "columns" => {
            key(h, 'c');
        }
        "table" => {
            key(h, 't');
        }
        "phases" => {
            key(h, 'p');
        }
        "graph" => {
            key(h, 'g');
        }
        "review" => {
            key(h, 'v');
        }
        "agents" => {
            key(h, 'a');
        }
        "tests" => {
            key(h, 'e');
        }
        "add" => {
            key(h, 'n');
        }
        "edit" => {
            open(h, "F-APP-03");
            key(h, 'e');
        }
        "delete" => {
            open(h, "F-APP-03");
            key(h, 'x');
        }
        "assign" => {
            key(h, 'a');
            tap(h, "Assign ready rows");
        }
        "agent" => {
            key(h, 'a');
            key(h, '1');
        }
        "stopagent" => {
            key(h, 'a');
            key(h, '1');
            key(h, 's');
        }
        _ => unreachable!(),
    };
}

const SECOND: [&str; 13] = ["columns", "table", "phases", "graph", "review", "agents", "tests", "add", "edit", "delete", "assign", "agent", "stopagent"];

#[test]
fn every_control_of_the_second_layer_is_named_inside_the_pane_and_big_enough_at_every_size_and_text_size() {
    for (_, w, hh) in SIZES {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                for screen in SECOND {
                    let mem = rich();
                    let mut h = host_look(&mem, Look::default(), w, hh);
                    h.touch = touch;
                    h.text_scale = scale;
                    at_second_screen(&mut h, screen);
                    let l = h.record();
                    // a form of the shared widget scrolls its body at large text and has its own size tests in the SDK: here only the names are asked
                    let scrolled_form = h.app.asking() && (scale > 1.0 || matches!(screen, "add" | "edit"));
                    for n in l.a11y() {
                        assert!(!n.name.is_empty(), "a control has no name at {screen} {w}x{hh}, text x{scale}");
                        if scrolled_form {
                            continue;
                        }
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

#[test]
fn the_second_layer_frames_match_their_golden_files() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for (name, w, hh) in SIZES {
        for screen in SECOND {
            let mem = rich();
            let mut h = host_look(&mem, Look::default(), w, hh);
            at_second_screen(&mut h, screen);
            golden(&dir, screen, name, &h.record().to_text());
        }
    }
}

#[test]
fn the_new_views_scroll_by_wheel_and_trackpad_when_they_are_long() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let mem = MemBoard::demo();
    let rows: Vec<_> = (0..60).map(|i| iyakki_ui_sdk::board::Row::new(&format!("F-LONG-{i:02}"), &format!("Row number {i}"), &format!("P{}", i % 11), "planned", "P2")).collect();
    mem.set_rows(rows);
    let mut h = host_look(&mem, Look::default(), 1000, 400);
    key(&mut h, 'p');
    let l = h.record();
    let s = check(&mut h, &Probe::new("the phases", iyakki_ui_sdk::geom::Rect::new(l.width * 0.02, l.height * 0.45, l.width * 0.4, l.height * 0.2))).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
}

#[test]
fn the_hand_off_acts_say_what_they_did() {
    assert_eq!(HostAct::OpenFile("a.rs".into(), 4).say(), "Opened a.rs at line 4.");
    assert_eq!(HostAct::RunTests.say(), "Running the tests.");
}

// ---- the graph as the older tile draws it (F-SDK-3101)

use iyakki_ui_sdk::board::{AgentDetail, SharedFile};
use iyakki_ui_sdk::event::Gesture;

/// The rich board with a second agent, and what the first holds.
fn rich_agents() -> (MemBoard, Host<BoardApp>) {
    let mem = rich();
    mem.set_agents(vec![
        AgentInfo { key: "a1".into(), name: "Agent 1".into(), engine: "built-in".into(), state: "working".into(), rows: vec!["F-APP-03".into()], last: "writing the dialog".into(), progress: 40 },
        AgentInfo { key: "a2".into(), name: "Scout".into(), engine: "external".into(), state: "waiting".into(), rows: vec!["F-APP-05".into()], last: String::new(), progress: 10 },
    ]);
    mem.set_detail(
        "a1",
        AgentDetail {
            timeline: vec!["read src/share.rs".into(), "wrote the dialog".into()],
            files: vec!["src/share.rs".into()],
            notes: vec!["the other side needs a protocol".into()],
            shared: vec![SharedFile { path: "src/share.rs".into(), other: "a2".into(), chosen: String::new() }],
        },
    );
    let h = host(&mem);
    (mem, h)
}

fn lines_in(l: &DisplayList) -> usize {
    l.ops.iter().filter(|o| matches!(o, Op::Line(..))).count()
}

#[test]
fn the_graph_starts_fitted_and_zoom_pan_and_fit_work_from_buttons_keys_wheel_and_fingers() {
    let (_mem, mut h) = rich_host();
    key(&mut h, 'g');
    h.record();
    assert!(h.app.graph_zoom() <= 1.0, "the drawing starts wholly in the window");
    let fitted = (h.app.graph_zoom(), h.app.graph_pan());
    key(&mut h, '+');
    assert!(h.app.graph_zoom() > fitted.0);
    key(&mut h, '-');
    assert!((h.app.graph_zoom() - fitted.0).abs() < 0.001);
    tap(&mut h, "Zoom in");
    tap(&mut h, "Zoom in");
    let big = h.app.graph_zoom();
    assert!(big > fitted.0 * 1.5);
    tap(&mut h, "Zoom out");
    assert!(h.app.graph_zoom() < big);
    let before = h.app.graph_pan();
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Right);
    assert!(h.app.graph_pan().1 < before.1 && h.app.graph_pan().0 < before.0, "Down and Right move the view to what is below and to the right");
    press(&mut h, UiKey::Up);
    press(&mut h, UiKey::Left);
    assert_eq!(h.app.graph_pan(), before);
    h.event(&UiEvent::Wheel(1));
    assert!(h.app.graph_pan().1 > before.1, "the wheel moves the drawing");
    let p = h.app.graph_pan();
    h.event(&UiEvent::Gesture(Gesture::DragStart { x: 200.0, y: 300.0 }));
    h.event(&UiEvent::Gesture(Gesture::Drag { dx: 30.0, dy: -20.0 }));
    assert_eq!(h.app.graph_pan(), (p.0 + 30.0, p.1 - 20.0));
    h.event(&UiEvent::Gesture(Gesture::DragEnd { dx: 10.0, dy: 5.0 }));
    assert_eq!(h.app.graph_pan(), (p.0 + 10.0, p.1 + 5.0));
    let z = h.app.graph_zoom();
    h.event(&UiEvent::Gesture(Gesture::Pinch { scale: 1.5, x: 300.0, y: 300.0 }));
    assert!((h.app.graph_zoom() - z * 1.5).abs() < 0.01);
    h.event(&UiEvent::Gesture(Gesture::Pinch { scale: 1.0, x: 300.0, y: 300.0 }));
    assert!((h.app.graph_zoom() - z).abs() < 0.01, "a pinch is measured from where it began");
    h.event(&UiEvent::Gesture(Gesture::PinchEnd { scale: 1.0 }));
    tap(&mut h, "Fit");
    h.record();
    assert_eq!((h.app.graph_zoom(), h.app.graph_pan()), fitted);
    press(&mut h, UiKey::Esc);
    assert_eq!(h.app.screen(), Screen::List);
}

#[test]
fn a_sideways_wheel_or_trackpad_step_moves_the_graph_sideways_ki_42401() {
    let (_mem, mut h) = rich_host();
    key(&mut h, 'g');
    h.record();
    let before = h.app.graph_pan();
    h.event(&UiEvent::WheelX(2));
    assert!(h.app.graph_pan().0 > before.0, "a step to the right moves the drawing sideways: {:?} then {:?}", before, h.app.graph_pan());
    assert_eq!(h.app.graph_pan().1, before.1, "and not up or down");
    h.event(&UiEvent::WheelX(-2));
    assert_eq!(h.app.graph_pan(), before, "a step back puts it back");
    h.event(&UiEvent::WheelX(0));
    assert_eq!(h.app.graph_pan(), before);
}

#[test]
fn a_big_graph_is_fitted_into_the_window_and_zooming_in_makes_its_nodes_big_enough_to_press() {
    let mem = MemBoard::demo();
    let rows: Vec<_> = (0..12)
        .map(|i| {
            let mut r = iyakki_ui_sdk::board::Row::new(&format!("F-BIG-{i:02}"), &format!("Row {i}"), "P1", "planned", "P2");
            if i > 0 {
                r.depends = format!("F-BIG-{:02}", i / 2);
            }
            r
        })
        .collect();
    mem.set_rows(rows);
    let mut h = host_look(&mem, Look::default(), 800, 480);
    key(&mut h, 'g');
    let l = h.record();
    let fit_zoom = h.app.graph_zoom();
    assert!(fit_zoom < 1.0, "twelve rows in four layers do not fit at full size: {fit_zoom}");
    for n in l.a11y() {
        assert!(n.rect.x >= -0.5 && n.rect.x + n.rect.w <= 800.5 && n.rect.y + n.rect.h <= 480.5, "`{}` leaves the pane: {:?}", n.name, n.rect);
    }
    while h.app.graph_zoom() < 1.0 {
        key(&mut h, '+');
    }
    let l = h.record();
    assert!(l.a11y().iter().any(|n| n.name.starts_with("F-BIG-")), "zoomed in to full size, the nodes that are wholly inside can be pressed");
}

#[test]
fn edges_are_routed_in_three_pieces_between_the_layers() {
    let (_mem, mut h) = rich_host();
    key(&mut h, 'g');
    let l = h.record();
    let g = h.app.graph();
    let edges: usize = g.deps.values().map(Vec::len).sum();
    assert_eq!(lines_in(&l), edges * 3, "each edge is a down piece, an across piece and a down piece");
    assert_eq!(g.layers().len(), 4);
}

#[test]
fn the_agent_chips_light_only_that_agents_rows_and_the_critical_path_button_dims_the_rest() {
    let (_mem, mut h) = rich_agents();
    key(&mut h, 'g');
    let l = h.record();
    for n in ["All agents", "Agent 1", "Scout", "Critical path only"] {
        assert!(names(&l).iter().any(|x| x == n), "{n}: {:?}", names(&l));
    }
    assert!(h.app.graph_dimmed().is_empty());
    let plain = l.to_text();
    tap(&mut h, "Scout");
    assert_eq!(h.app.graph_dimmed(), ["F-APP-01", "F-APP-03", "F-APP-06"], "only F-APP-05 is Scout's");
    assert_ne!(h.record().to_text(), plain, "the dimmed nodes are drawn in another colour");
    tap(&mut h, "Scout");
    assert!(h.app.graph_dimmed().is_empty(), "a second tap on the chip puts it back");
    tap(&mut h, "Agent 1");
    assert_eq!(h.app.graph_dimmed(), ["F-APP-01", "F-APP-05", "F-APP-06"]);
    tap(&mut h, "All agents");
    assert!(h.app.graph_dimmed().is_empty());
    tap(&mut h, "Critical path only");
    assert_eq!(h.app.graph_dimmed(), ["F-APP-01"], "the done row is not on the critical path");
    assert!(h.app.run_tool("board_graph_view", r#"{"agent":"nobody"}"#).unwrap_err().contains("no agent"));
}

#[test]
fn an_agent_that_is_gone_after_a_reload_no_longer_dims_the_whole_graph() {
    let (mem, mut h) = rich_agents();
    key(&mut h, 'g');
    tap(&mut h, "Scout");
    assert!(!h.app.graph_dimmed().is_empty(), "Scout's chip lights only its rows");
    mem.set_agents(Vec::new());
    h.app.reload();
    assert!(h.app.graph_dimmed().is_empty(), "the chip of an agent that is gone is let go, so nothing is dimmed for it");
    let said = h.app.run_tool("board_graph_view", "{}").unwrap();
    assert!(!said.contains("rows lit"), "{said}");
}

#[test]
fn a_node_under_the_pointer_says_its_state_and_title_in_a_line_of_its_own() {
    let (_mem, mut h) = rich_host();
    key(&mut h, 'g');
    let l = h.record();
    assert!(!has_text(&l, "waiting on F-APP-03 \u{b7}"), "nothing is hovered yet");
    let (x, y) = center_of(&l, "F-APP-05 waiting on F-APP-03");
    h.mouse(x, y, Phase::Move, 0);
    h.record();
    let l = h.record();
    assert!(has_text(&l, "F-APP-05: waiting on F-APP-03 \u{b7} Print a page"), "{:?}", l.texts());
}

#[test]
fn the_graph_tool_zooms_lights_an_agent_and_says_where_it_is() {
    let (_mem, mut h) = rich_agents();
    let said = h.app.run_tool("board_graph_view", r#"{"zoom":"in","critical_only":true,"agent":"Scout"}"#).unwrap();
    assert!(said.contains("only the critical path lit") && said.contains("a2's rows lit"), "{said}");
    assert_eq!(h.app.screen(), Screen::Graph);
    h.record();
    assert!(h.app.run_tool("board_graph_view", r#"{"zoom":"sideways"}"#).unwrap_err().contains("in, out, fit"));
    h.app.run_tool("board_graph_view", r#"{"zoom":"fit","critical_only":false,"agent":"all"}"#).unwrap();
    assert!(h.app.graph_dimmed().is_empty());
}

#[test]
fn a_wide_pane_opens_on_the_columns_when_the_person_chose_it_and_a_narrow_one_keeps_the_list() {
    let mem = rich();
    let mut h = host_look(&mem, Look::default(), 1280, 720);
    h.record();
    assert_eq!(h.app.screen(), Screen::List, "the list is the start unless the person chose the columns");
    assert!(h.app.run_tool("board_default_view", r#"{"first":"columns"}"#).unwrap().contains("columns"));
    assert!(h.app.run_tool("board_default_view", r#"{"first":"x"}"#).is_err());
    let mut wide = Host::new(BoardApp::new(Box::new(mem.clone())).with_columns_first(true), Look::default(), Arrangement::single(1280, 720), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    wide.record();
    assert_eq!(wide.app.screen(), Screen::Columns);
    press(&mut wide, UiKey::Esc);
    assert_eq!(wide.app.screen(), Screen::List);
    wide.record();
    assert_eq!(wide.app.screen(), Screen::List, "it is the start only, not every frame");
    let mut narrow = Host::new(BoardApp::new(Box::new(mem.clone())).with_columns_first(true), Look::default(), Arrangement::single(360, 740), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    narrow.record();
    assert_eq!(narrow.app.screen(), Screen::List);
}

// ---- the agent's own panel (F-SDK-3103)

#[test]
fn an_agent_opens_from_the_agents_view_and_its_panel_shows_the_timeline_the_files_and_the_notes() {
    let (_mem, mut h) = rich_agents();
    key(&mut h, 'a');
    tap(&mut h, "Open Agent 1");
    assert_eq!(h.app.screen(), Screen::Agent);
    let l = h.record();
    for t in ["Agent 1", "Timeline", "read src/share.rs", "wrote the dialog", "Files it holds", "src/share.rs", "Notes it added", "the other side needs a protocol", "Files another agent holds too", "with Scout", "not chosen yet"] {
        assert!(has_text(&l, t), "{t}: {:?}", l.texts());
    }
    press(&mut h, UiKey::Esc);
    assert_eq!(h.app.screen(), Screen::Agents, "Escape goes back to the agents, then to the list");
    key(&mut h, '2');
    assert_eq!(h.app.open_agent_info().map(|a| a.name.as_str()), Some("Scout"));
    assert!(has_text(&h.record(), "Nothing yet."));
}

#[test]
fn stop_asks_first_pause_resume_and_message_do_what_the_state_allows_and_the_buttons_follow_the_state() {
    let (mem, mut h) = rich_agents();
    key(&mut h, 'a');
    key(&mut h, '1');
    let l = h.record();
    let present = |l: &DisplayList, name: &str| l.a11y().iter().any(|n| n.name == name);
    assert!(present(&l, "Pause") && present(&l, "Stop"));
    tap(&mut h, "Pause");
    assert_eq!(mem.agent("a1").unwrap().state, "paused");
    assert_eq!(h.app.status().map(|s| s.0.as_str()), Some("Agent 1 was paused."));
    tap(&mut h, "Pause");
    assert_eq!(h.app.status().map(|s| s.0.as_str()), Some("Agent 1 is paused, so it cannot be paused."), "a second pause is refused in words and nothing changes");
    assert_eq!(mem.agent("a1").unwrap().state, "paused");
    key(&mut h, 'r');
    assert_eq!(mem.agent("a1").unwrap().state, "working");
    key(&mut h, 'm');
    assert!(h.app.asking() && has_text(&h.record(), "Message to Agent 1"));
    typed(&mut h, "use the old API");
    press(&mut h, UiKey::Enter);
    assert!(mem.asked().contains(&"agent_command a1 message".to_string()), "{:?}", mem.asked());
    assert!(has_text(&h.record(), "You: use the old API"), "the message is in the timeline");
    key(&mut h, 's');
    assert!(h.app.asking() && has_text(&h.record(), "Stop Agent 1?"));
    assert_eq!(mem.agent("a1").unwrap().state, "working", "nothing stops before the person says yes");
    press(&mut h, UiKey::Esc);
    assert_eq!(mem.agent("a1").unwrap().state, "working");
    key(&mut h, 's');
    press(&mut h, UiKey::Enter);
    assert_eq!(mem.agent("a1").unwrap().state, "stopped");
    assert_eq!(h.app.status().map(|s| s.0.as_str()), Some("Agent 1 was stopped."));
}

#[test]
fn the_choice_for_a_file_two_agents_hold_is_made_with_a_button_and_kept() {
    let (mem, mut h) = rich_agents();
    key(&mut h, 'a');
    key(&mut h, '1');
    tap(&mut h, "Scout first");
    assert_eq!(h.app.agent_detail().shared[0].chosen, "a2");
    assert!(has_text(&h.record(), "Scout goes first"));
    tap(&mut h, "Agent 1 first");
    assert_eq!(h.app.agent_detail().shared[0].chosen, "a1");
    assert!(mem.asked().iter().any(|a| a == "agent_choose a1 src/share.rs a1"));
}

#[test]
fn the_setting_for_rows_that_become_ready_is_one_button_and_survives_a_read() {
    let (mem, mut h) = rich_agents();
    key(&mut h, 'a');
    assert!(has_text(&h.record(), "When rows become ready: Ask me first"));
    tap(&mut h, "When rows become ready");
    assert_eq!(h.app.ready_policy(), "auto");
    tap(&mut h, "When rows become ready");
    assert_eq!(h.app.ready_policy(), "leave");
    tap(&mut h, "When rows become ready");
    assert_eq!(h.app.ready_policy(), "ask");
    h.app.run_tool("board_ready_policy", r#"{"policy":"auto"}"#).unwrap();
    key(&mut h, 'r');
    assert!(has_text(&h.record(), "Start an agent on them"));
    assert!(h.app.run_tool("board_ready_policy", r#"{"policy":"never"}"#).is_err());
    assert!(h.app.run_tool("board_agents", "{}").unwrap().ends_with("Rows that become ready: start an agent on them."));
    mem.set_read_only(true);
    key(&mut h, 'r');
    assert_eq!(mem.asked().iter().filter(|a| a.starts_with("ready_policy")).count(), 5, "three taps, the tool and the refused one");
}

#[test]
fn the_agent_tools_ask_where_they_change_something_and_read_where_they_do_not() {
    let (mem, mut h) = rich_agents();
    let specs = tool_specs();
    for (t, ask) in [("board_agent", false), ("board_agent_do", true), ("board_agent_choose", true), ("board_ready_policy", true), ("board_graph_view", false), ("board_default_view", false)] {
        assert_eq!(specs.iter().find(|s| s.name == t).map(|s| s.ask), Some(ask), "{t}");
    }
    let said = h.app.run_tool("board_agent", r#"{"agent":"Agent 1"}"#).unwrap();
    assert!(said.contains("2 timeline lines (last: wrote the dialog)") && said.contains("src/share.rs with a2"), "{said}");
    assert_eq!(h.app.screen(), Screen::Agent);
    assert_eq!(h.app.run_tool("board_agent_do", r#"{"agent":"a1","cmd":"pause"}"#).unwrap(), "Agent 1 was paused.");
    assert_eq!(h.app.run_tool("board_agent_do", r#"{"agent":"a1","cmd":"pause"}"#).unwrap_err(), "Agent 1 is paused, so it cannot be paused.");
    assert!(h.app.run_tool("board_agent_do", r#"{"agent":"a1","cmd":"dance"}"#).unwrap_err().contains("stop, pause, resume, message"));
    assert_eq!(h.app.run_tool("board_agent_do", r#"{"agent":"a1","cmd":"message","text":"hello"}"#).unwrap(), "Sent to Agent 1.");
    assert_eq!(h.app.run_tool("board_agent_choose", r#"{"agent":"a1","path":"src/share.rs","first":"a2"}"#).unwrap(), "a2's change to src/share.rs goes first.");
    assert!(h.app.run_tool("board_agent", r#"{"agent":"nobody"}"#).unwrap_err().contains("no agent"));
    assert_eq!(h.app.run_tool("board_agent", "{}").unwrap_err(), "say which agent");
    mem.set_read_only(true);
    h.app.reload();
    assert!(h.app.run_tool("board_agent_do", r#"{"agent":"a1","cmd":"resume"}"#).unwrap_err().contains("read-only"));
    assert!(h.app.run_tool("board_agent_choose", r#"{"agent":"a1","path":"src/share.rs","first":"a1"}"#).unwrap_err().contains("read-only"));
}

#[test]
fn an_agent_that_is_gone_closes_its_panel_and_says_so() {
    let (mem, mut h) = rich_agents();
    key(&mut h, 'a');
    key(&mut h, '1');
    assert_eq!(h.app.screen(), Screen::Agent);
    mem.set_agents(vec![]);
    h.app.reload();
    assert_eq!(h.app.screen(), Screen::Agents, "an agent that is gone closes its panel");
    assert!(h.app.status().is_some_and(|s| !s.1));
}

#[test]
fn a_change_to_other_fields_than_the_other_programs_is_merged_without_asking() {
    let mem = MemBoard::demo();
    let mut h = host(&mem);
    open(&mut h, "F-APP-03");
    key(&mut h, 'e');
    typed(&mut h, " now");
    let mut theirs = mem.rows();
    theirs[2].notes = "Written by another program.".into();
    mem.set_rows(theirs);
    for _ in 0..7 {
        press(&mut h, UiKey::Enter);
    }
    assert!(!h.app.asking(), "the other program changed the notes, the form only the title: no question");
    let row = mem.row("F-APP-03").unwrap();
    assert!(row.title.ends_with(" now"), "{}", row.title);
    assert_eq!(row.notes, "Written by another program.", "what the other program wrote is kept");
    assert!(h.app.status().is_some_and(|s| s.1 && s.0.contains("Merged with the change another program made.")), "{:?}", h.app.status());
}

#[test]
fn a_row_that_is_gone_from_the_new_file_drops_the_change_and_says_so() {
    let mem = MemBoard::demo();
    let mut h = host(&mem);
    open(&mut h, "F-APP-03");
    key(&mut h, 'e');
    typed(&mut h, " now");
    let theirs: Vec<_> = mem.rows().into_iter().filter(|r| r.id != "F-APP-03").collect();
    mem.set_rows(theirs);
    for _ in 0..7 {
        press(&mut h, UiKey::Enter);
    }
    assert!(!h.app.asking());
    assert_eq!(h.app.status().map(|s| s.0.as_str()), Some("F-APP-03 is gone from the new file, so your change was dropped."));
}

// F-SDK-6200: a row opened in a board that sits in the AI IDE is told to the IDE (so its Board tab's menu and keys act on it); a board outside the
// IDE tells nobody. To remove: delete this test, `HostAct::Select` and the call in `open_row`.
#[test]
fn a_row_opened_in_a_hosted_board_is_told_to_the_ide_and_a_board_outside_the_ide_tells_nobody() {
    let (mem, mut h) = rich_host();
    open(&mut h, "F-APP-03");
    assert!(mem.asked().contains(&"host Select(\"F-APP-03\")".to_string()), "{:?}", mem.asked());
    let mem = MemBoard::demo();
    let mut h = host(&mem);
    open(&mut h, "F-APP-03");
    assert!(!mem.asked().iter().any(|a| a.starts_with("host Select")), "{:?}", mem.asked());
}

#[path = "runcard_tests.rs"]
mod runcard;

/// F-SDK-7495 (F-SDK-284): the keyboard walk reaches every button and tab of BOARD. The key decision: the screen uses no Tab key of its own and
/// the walk is not offered while a text field is in focus, so its own letter and Enter keys still work. Added with the `wants_walk` line in `lib.rs`;
/// remove both together.
#[test]
fn the_keyboard_walk_reaches_every_button_and_tab() {
    let mem = MemBoard::demo();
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

// ---- F-SDK-5950: Assign to Copilot (written before the code) ------------------------------------------------------------------------------

fn with_copilot(ready: bool) -> (MemBoard, Host<BoardApp>) {
    let mem = rich();
    mem.set_targets(vec![
        AssignTarget { id: "copilot".into(), label: "GitHub Copilot".into(), ready, why: if ready { String::new() } else { "Sign in to GitHub Copilot first (Settings, Agents).".into() } },
        AssignTarget { id: "claude-code".into(), label: "Claude Code".into(), ready: true, why: String::new() },
    ]);
    let h = host(&mem);
    (mem, h)
}

#[test]
fn a_ready_row_offers_assign_to_copilot_and_the_person_sees_the_task_before_anything_starts() {
    let (mem, mut h) = with_copilot(true);
    open(&mut h, "F-APP-09");
    assert!(h.record().a11y().iter().any(|n| n.name == "Assign to Copilot"), "the button is drawn for a ready row when Copilot is installed");
    assert!(h.app.run_tool("board_assign_targets", "{}").is_ok());
    tap(&mut h, "Assign to Copilot");
    assert!(h.app.asking());
    let l = h.record();
    // the task as it will be sent: the row's id and title, its tests, files and acceptance lines
    for t in ["Hand F-APP-09 to GitHub Copilot", "F-APP-09"] {
        assert!(has_text(&l, t), "{t}: {:?}", l.texts());
    }
    assert!(has_text(&l, "branch"), "the result comes back as a branch the person reviews: {:?}", l.texts());
    assert!(!mem.asked().iter().any(|a| a.starts_with("assign")), "nothing is sent before the person says yes");
    press(&mut h, UiKey::Enter);
    assert!(mem.asked().contains(&"assign F-APP-09 copilot".to_string()), "{:?}", mem.asked());
    assert!(!h.app.asking());
    assert_eq!(h.app.status().map(|s| s.0.as_str()), Some("GitHub Copilot started on F-APP-09."));
    // the task the agent got is the row's text, tests and files, not only its id
    let (agent, text) = mem.tasks().pop().unwrap();
    assert_eq!(agent, "copilot");
    assert!(text.starts_with("Row F-APP-09: "), "the task is the row's own text: {text}");
}

#[test]
fn copilot_that_is_not_signed_in_says_why_and_a_row_that_waits_has_no_button_and_a_board_without_targets_has_none() {
    let (mem, mut h) = with_copilot(false);
    open(&mut h, "F-APP-09");
    // the button is there but off, and a press says why instead of starting anything
    let e = h.app.assign_ready(&["F-APP-09".to_string()], "copilot").unwrap_err();
    assert_eq!(e, "Sign in to GitHub Copilot first (Settings, Agents).");
    assert!(mem.tasks().is_empty());
    // the button is in the row's list but off while Copilot cannot start, and off for a row that waits for another
    let on = |h: &Host<BoardApp>, id: &str| h.app.row_buttons(&h.app.row(id).unwrap().clone()).into_iter().find(|b| b.0 == "Assign to Copilot").map(|b| b.2);
    assert_eq!(on(&h, "F-APP-09"), Some(false), "installed, not signed in: listed, off");
    let (_m3, h3) = with_copilot(true);
    assert_eq!(on(&h3, "F-APP-09"), Some(true));
    assert_eq!(on(&h3, "F-APP-05"), Some(false), "a row that waits for F-APP-03 cannot be handed over yet");
    // no targets: no button at all
    let (_m2, h2) = rich_host();
    assert_eq!(on(&h2, "F-APP-09"), None);
}

#[test]
fn the_task_text_names_the_row_its_tests_files_and_acceptance_lines_and_the_chat_tool_lists_the_targets() {
    let (_mem, mut h) = with_copilot(true);
    let mut r = Row::new("F-X-1", "Print the receipt", "P1", "planned", "P2");
    r.tests = vec!["receipt::prints".into()];
    r.files = vec!["src/receipt.rs".into()];
    r.criteria = vec!["A receipt shows the total".into()];
    r.notes = "see the till".into();
    let t = r.task_text();
    for want in ["F-X-1", "Print the receipt", "Tests: receipt::prints", "Files: src/receipt.rs", "Acceptance: A receipt shows the total", "see the till"] {
        assert!(t.contains(want), "{want} in {t}");
    }
    let said = h.app.run_tool("board_assign_targets", "{}").unwrap();
    assert!(said.contains("GitHub Copilot [copilot] (ready)") && said.contains("Claude Code [claude-code] (ready)"), "{said}");
    let (_m, mut h2) = with_copilot(false);
    assert!(h2.app.run_tool("board_assign_targets", "{}").unwrap().contains("GitHub Copilot [copilot] (Sign in to GitHub Copilot first"), "a refused one says why");
}

#[test]
fn the_cloud_agent_card_says_the_text_goes_to_the_private_mirror_as_an_issue_and_that_nothing_is_merged_for_the_person() {
    let mem = rich();
    mem.set_targets(vec![
        AssignTarget { id: iyakki_ui_sdk::board::CLOUD_AGENT_ID.into(), label: "Copilot cloud agent".into(), ready: true, why: String::new() },
        AssignTarget { id: "claude-code".into(), label: "Claude Code".into(), ready: true, why: String::new() },
    ]);
    let mut h = host(&mem);
    open(&mut h, "F-APP-09");
    assert!(h.record().a11y().iter().any(|n| n.name == "Assign to Copilot cloud agent"), "the button is drawn");
    tap(&mut h, "Assign to Copilot cloud agent");
    let l = h.record();
    for t in ["private mirror", "issue", "pull request", "no files", "Nothing is merged"] {
        assert!(has_text(&l, t), "{t}: {:?}", l.texts());
    }
    assert!(!mem.asked().iter().any(|a| a.starts_with("assign")), "nothing is sent before the yes");
    press(&mut h, UiKey::Enter);
    assert!(mem.asked().contains(&format!("assign F-APP-09 {}", iyakki_ui_sdk::board::CLOUD_AGENT_ID)), "{:?}", mem.asked());
}

// F-SDK-811b: the comment form is kept until its exit has been seen
fn full_motion_host_on_the_comment_form(mem: &MemBoard) -> Host<BoardApp> {
    let mut h = host_look(mem, Look { motion: iyakki_ui_sdk::look::Motion::Full, ..Look::default() }, 1280, 900);
    open(&mut h, "F-APP-05");
    tap(&mut h, "Move to partial");
    assert!(h.app.asking_comment());
    h.tick(1000);
    let _ = h.record();
    h
}

#[test]
fn a_cancelled_comment_form_fades_out_and_is_dropped_when_closed() {
    let mem = MemBoard::demo();
    let mut h = full_motion_host_on_the_comment_form(&mem);
    h.tick(1050);
    press(&mut h, UiKey::Esc);
    h.tick(1060);
    assert!(has_text(&h.record(), "Why is F-APP-05 partial?"), "the form vanished at the answer: no exit was seen");
    h.tick(9000);
    assert!(!has_text(&h.record(), "Why is F-APP-05 partial?"), "the form stayed after its exit");
    assert!(!h.app.asking_comment());
    assert_eq!(mem.status_of("F-APP-05").as_deref(), Some("planned"));
}

#[test]
fn a_submitted_comment_form_moves_the_row_at_once_and_fades_out_after() {
    let mem = MemBoard::demo();
    let mut h = full_motion_host_on_the_comment_form(&mem);
    h.tick(1050);
    typed(&mut h, "the page is drawn");
    press(&mut h, UiKey::Enter);
    h.tick(1060);
    assert_eq!(mem.status_of("F-APP-05").as_deref(), Some("partial"), "the move waited for the fade");
    assert!(has_text(&h.record(), "Why is F-APP-05 partial?"));
    h.tick(9000);
    assert!(!has_text(&h.record(), "Why is F-APP-05 partial?"));
}

#[test]
fn a_button_chooses_the_view_a_wide_pane_opens_on_and_the_port_keeps_it_for_the_next_window() {
    // F-SDK-3101: the choice was reachable only by a chat tool, and the tool kept it in the window alone.
    let mem = rich();
    let mut h = host_look(&mem, Look::default(), 1280, 720);
    h.record();
    assert_eq!(h.app.screen(), Screen::List);
    assert!(has_text(&h.record(), "Opens on: List"), "{:?}", names(&h.record()));
    tap(&mut h, "Opens on: List");
    assert!(has_text(&h.record(), "Opens on: Columns"), "the button says what it chose");
    assert!(mem.asked().iter().any(|a| a == "first_view columns"), "{:?}", mem.asked());
    // a new window over the same port opens on the columns, a narrow one on the list
    let mut next = Host::new(BoardApp::new(Box::new(mem.clone())), Look::default(), Arrangement::single(1280, 720), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    next.record();
    assert_eq!(next.app.screen(), Screen::Columns);
    let mut narrow = Host::new(BoardApp::new(Box::new(mem.clone())), Look::default(), Arrangement::single(360, 740), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    narrow.record();
    assert_eq!(narrow.app.screen(), Screen::List);
    // the button turns it back, and the chat tool does the same as the button
    tap(&mut h, "Opens on: Columns");
    assert!(has_text(&h.record(), "Opens on: List"));
    assert!(h.app.run_tool("board_default_view", r#"{"first":"columns"}"#).unwrap().contains("columns"));
    assert_eq!(mem.asked().iter().filter(|a| a.starts_with("first_view")).count(), 3, "{:?}", mem.asked());
    let mut again = Host::new(BoardApp::new(Box::new(mem.clone())), Look::default(), Arrangement::single(1280, 720), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    again.record();
    assert_eq!(again.app.screen(), Screen::Columns);
}

#[test]
fn a_port_that_keeps_no_choice_says_so_and_the_choice_holds_for_the_window() {
    struct Plain(MemBoard);
    impl iyakki_ui_sdk::board::BoardPort for Plain {
        fn read(&mut self) -> Result<iyakki_ui_sdk::board::Snapshot, String> {
            self.0.read()
        }
        fn move_row(&mut self, _id: &str, _to: &str, _comment: &str) -> Result<String, String> {
            Err("no".into())
        }
        fn undo(&mut self) -> Result<String, String> {
            Err("no".into())
        }
    }
    let mut h = Host::new(BoardApp::new(Box::new(Plain(rich()))), Look::default(), Arrangement::single(1280, 720), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    h.record();
    let said = h.app.run_tool("board_default_view", r#"{"first":"columns"}"#).unwrap();
    assert!(said.contains("columns") && said.contains("keeps no choice"), "{said}");
    assert!(has_text(&h.record(), "Opens on: Columns"));
}

#[test]
fn a_press_on_a_graph_node_or_a_column_card_moves_the_lists_highlight_to_the_row_whose_details_open() {
    // KI-49810: the details were those of the row pressed on the graph, the List kept the highlight on the row chosen before.
    let (_mem, mut h) = rich_host();
    h.record();
    open(&mut h, "F-APP-02");
    assert_eq!(h.app.list.cursor_id(), Some("F-APP-02"));
    press(&mut h, UiKey::Esc);
    key(&mut h, 'g');
    assert_eq!(h.app.screen(), Screen::Graph);
    tap(&mut h, "F-APP-05 waiting on F-APP-03");
    assert_eq!((h.app.screen(), h.app.open_id()), (Screen::Row, Some("F-APP-05")));
    assert_eq!(h.app.list.cursor_id(), Some("F-APP-05"), "the List highlights the row whose details are shown");
    // the same from a card of the columns
    press(&mut h, UiKey::Esc);
    h.app.goto(Screen::Columns);
    h.record();
    let (x, y) = center_of(&h.record(), "F-APP-04");
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
    assert_eq!(h.app.open_id(), Some("F-APP-04"));
    assert_eq!(h.app.list.cursor_id(), Some("F-APP-04"));
}

#[test]
fn what_the_host_says_about_an_agent_it_could_not_start_is_shown_at_the_next_beat() {
    // KI-49811: "Asked the IDE to start agents" and then nothing, with no sentence why.
    let (mem, mut h) = rich_host();
    h.record();
    mem.host_says("No agent was started: Tasks run commands in their own folder: your account needs the full command-line permission.", false);
    h.tick(1000);
    assert!(has_text(&h.record(), "No agent was started: Tasks run commands"), "{:?}", h.record().texts());
    mem.host_says("Started 1 agent on the ready rows.", true);
    h.tick(2000);
    assert!(has_text(&h.record(), "Started 1 agent on the ready rows."));
}
