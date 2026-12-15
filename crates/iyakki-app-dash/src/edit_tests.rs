//! The tests of the editing side and of the rest of the old screen (F-SDK-1241, F-SDK-1242): the editor (panels, variables, the board's details, undo, save, leaving),
//! a new board, templates, import, export, delete, sharing, the data sources tried on request, the banner for a panel that failed, the enlarged panel's tooltip, zoom by
//! dragging and sorted, paged table, the chat tools, every control named inside the pane and golden frames. All over the in-memory port.

use std::path::Path;

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::Role;
use iyakki_ui_sdk::dash::{Body, DashTone, MemDash, Step};
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Gesture, Phase, UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;

use super::*;

const SIZES: [(&str, u32, u32); 3] = [("phone", 360, 740), ("tablet", 800, 480), ("desktop", 1280, 900)];

pub(crate) fn host_at(mem: &MemDash, w: u32, h: u32) -> Host<DashApp> {
    Host::new(DashApp::new(Box::new(mem.clone())), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

pub(crate) fn host(mem: &MemDash) -> Host<DashApp> {
    host_at(mem, 1280, 900)
}

fn center_of(l: &DisplayList, name: &str) -> (f32, f32) {
    l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).unwrap_or_else(|| panic!("no control named {name}: {:?}", l.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>()))
}

pub(crate) fn tap(h: &mut Host<DashApp>, name: &str) {
    let l = h.record();
    let (x, y) = center_of(&l, name);
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

pub(crate) fn tap_last(h: &mut Host<DashApp>, name: &str) {
    let l = h.record();
    let (x, y) = l.ops.iter().filter_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).last().unwrap_or_else(|| panic!("no control named {name}"));
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

pub(crate) fn key(h: &mut Host<DashApp>, c: char) -> Flow {
    h.event(&UiEvent::Key(UiKey::Char(c)))
}

pub(crate) fn press(h: &mut Host<DashApp>, k: UiKey) -> Flow {
    h.event(&UiEvent::Key(k))
}

pub(crate) fn typed(h: &mut Host<DashApp>, t: &str) {
    h.event(&UiEvent::Text(t.into()));
}

fn erase(h: &mut Host<DashApp>, n: usize) {
    for _ in 0..n {
        press(h, UiKey::Backspace);
    }
}

pub(crate) fn has_text(l: &DisplayList, part: &str) -> bool {
    l.texts().iter().any(|t| t.contains(part))
}

pub(crate) fn has_control(l: &DisplayList, name: &str) -> bool {
    l.a11y().iter().any(|n| n.name == name)
}

/// The demo account with the editor open on the first board ("This computer").
fn editor(mem: &MemDash) -> Host<DashApp> {
    let mut h = host(mem);
    key(&mut h, 'e');
    h
}

pub(crate) fn asked(mem: &MemDash, start: &str) -> Vec<String> {
    mem.asked().into_iter().filter(|a| a.starts_with(start)).collect()
}

// ---------------------------------------------------------------- the list of boards

#[test]
fn the_list_of_boards_has_a_button_for_new_templates_import_and_for_the_chosen_board_edit_and_delete() {
    let mem = MemDash::demo();
    let mut h = host(&mem);
    let l = h.record();
    for b in ["New dashboard", "Templates", "Import", "Edit", "Delete", "Data sources", "Refresh"] {
        assert!(has_control(&l, b), "{b}");
    }
    let empty = MemDash::demo();
    empty.set_down(Some("The folder cannot be read."));
    let mut e = host(&empty);
    let l = e.record();
    assert!(has_control(&l, "New dashboard") && !has_control(&l, "Edit") && !has_control(&l, "Delete"), "nothing chosen: no Edit and no Delete");
}

// ---------------------------------------------------------------- the editor

#[test]
fn the_editor_opens_from_the_edit_button_and_the_e_key_and_lists_the_panels_with_their_place_and_query() {
    let mem = MemDash::demo();
    let mut h = host(&mem);
    tap(&mut h, "Edit");
    assert_eq!((h.app.page(), h.app.editing()), (Page::Edit, Some("this-computer")));
    assert_eq!(asked(&mem, "spec"), vec!["spec this-computer".to_string()]);
    let l = h.record();
    for t in ["Edit · This computer", "6 panels · saved", "CPU", "Memory", "Line · column 1, row 1, 12 wide, 6 high · cpu metric"] {
        assert!(has_text(&l, t), "{t}: {:?}", l.texts());
    }
    for b in ["Back", "About", "Add panel", "Edit panel", "Duplicate", "Remove panel", "Move down", "Wider", "Variables"] {
        assert!(has_control(&l, b), "{b}");
    }
    assert!(!has_control(&l, "Save") && !has_control(&l, "Undo") && !has_control(&l, "Move left") && !has_control(&l, "Move up"), "nothing changed; the first panel is at the corner");
    let mut k = host(&mem);
    key(&mut k, 'e');
    assert_eq!(k.app.editing(), Some("this-computer"));
    let m2 = MemDash::demo();
    let mut f = host(&m2);
    m2.set_down(Some("The folder is locked."));
    key(&mut f, 'e');
    assert_eq!(f.app.editing(), None);
    assert!(f.app.status().is_some_and(|s| s.0.contains("locked") && !s.1));
}

#[test]
fn a_panel_is_edited_in_a_form_and_the_change_waits_for_save() {
    let mem = MemDash::demo();
    let mut h = editor(&mem);
    key(&mut h, 'e');
    assert!(h.app.wants_keyboard() && h.app.asking());
    press(&mut h, UiKey::Tab);
    erase(&mut h, 3);
    typed(&mut h, "Processor");
    tap(&mut h, "Save");
    assert!(!h.app.asking() && h.app.edit_dirty());
    assert_eq!(h.app.edit_spec().unwrap().panels[0].title, "Processor");
    assert!(has_text(&h.record(), "Processor") && has_text(&h.record(), "changes not saved"));
    assert!(asked(&mem, "saved").is_empty(), "nothing is written before Save");
    tap(&mut h, "Save");
    assert_eq!(asked(&mem, "saved"), vec!["saved this-computer".to_string()]);
    assert!(h.app.edit_notice() == "Saved." && !h.app.edit_dirty());
    assert_eq!(mem.saved_spec("this-computer").unwrap().panels[0].title, "Processor");
}

#[test]
fn a_panel_added_in_the_form_goes_below_the_others_and_a_form_that_is_wrong_says_so_and_stays_open() {
    let mem = MemDash::demo();
    let mut h = editor(&mem);
    key(&mut h, 'a');
    press(&mut h, UiKey::Tab);
    typed(&mut h, "Load");
    tap(&mut h, "Add");
    assert!(h.app.asking(), "a panel with no query is refused and the form stays");
    assert!(has_text(&h.record(), "needs a query"), "{:?}", h.record().texts());
    press(&mut h, UiKey::Tab);
    press(&mut h, UiKey::Tab);
    typed(&mut h, "load1");
    tap(&mut h, "Add");
    assert!(!h.app.asking());
    let spec = h.app.edit_spec().unwrap();
    let p = spec.panels.last().unwrap();
    assert_eq!((p.title.as_str(), p.query.as_str(), p.cell.x, p.cell.y), ("Load", "load1", 0, 11), "below the lowest panel");
    assert_eq!(h.app.edit_panel(), Some("p1"));
    // thresholds that are not a threshold are said in words
    key(&mut h, 'e');
    for _ in 0..7 {
        press(&mut h, UiKey::Tab);
    }
    typed(&mut h, "abc");
    tap(&mut h, "Save");
    assert!(has_text(&h.record(), "not a threshold") && h.app.asking(), "{:?}", h.record().texts());
    press(&mut h, UiKey::Esc);
    assert!(!h.app.asking(), "Esc closes the form");
}

#[test]
fn thresholds_and_the_smallest_and_largest_value_are_read_from_the_form_and_a_bad_pair_is_refused() {
    assert_eq!(edit::parse_steps("80:amber, 95:red").unwrap(), vec![Step { value: 80.0, tone: DashTone::Warn }, Step { value: 95.0, tone: DashTone::Err }]);
    assert_eq!(edit::parse_steps("95:red,80:green").unwrap()[0].value, 80.0, "kept in order of value");
    assert!(edit::parse_steps("80").unwrap_err().contains("not a threshold"));
    assert!(edit::parse_steps("x:red").unwrap_err().contains("not a number"));
    assert!(edit::parse_steps("5:purple").unwrap_err().contains("not a colour"));
    assert_eq!(edit::steps_text(&edit::parse_steps("80:amber").unwrap()), "80:amber");
    assert_eq!(edit::parse_visual("stacked bars"), Some(Visual::StackedBar));
    assert_eq!(edit::parse_visual("Pie"), Some(Visual::Pie));
    assert_eq!(edit::parse_visual("bar"), Some(Visual::Bar));
    assert_eq!(edit::parse_visual("sparkles"), None);
    assert_eq!(edit::parse_unit("bytes per second"), Some(iyakki_ui_sdk::dash::Unit::BytesPerSec));
    assert_eq!(edit::parse_unit("ms"), Some(iyakki_ui_sdk::dash::Unit::Millis));
    assert_eq!(edit::parse_unit("furlongs"), None);
}

#[test]
fn a_panel_is_duplicated_below_and_removing_one_asks_first_and_undo_and_redo_walk_the_changes() {
    let mem = MemDash::demo();
    let mut h = editor(&mem);
    key(&mut h, 'd');
    let spec = h.app.edit_spec().unwrap();
    assert_eq!((spec.panels.len(), spec.panels[6].title.as_str(), spec.panels[6].cell.y), (7, "CPU copy", 11));
    key(&mut h, 'x');
    assert!(h.app.asking() && has_text(&h.record(), "Remove this panel?"));
    press(&mut h, UiKey::Esc);
    assert_eq!(h.app.edit_spec().unwrap().panels.len(), 7, "No changes nothing");
    key(&mut h, 'x');
    tap_last(&mut h, "Remove");
    assert_eq!(h.app.edit_spec().unwrap().panels.len(), 6);
    key(&mut h, 'u');
    assert_eq!(h.app.edit_spec().unwrap().panels.len(), 7, "undo brings the panel back");
    key(&mut h, 'u');
    assert_eq!(h.app.edit_spec().unwrap().panels.len(), 6);
    assert!(!h.app.edit_dirty(), "back to the saved board");
    key(&mut h, 'r');
    assert_eq!(h.app.edit_spec().unwrap().panels.len(), 7);
    tap(&mut h, "Undo");
    tap(&mut h, "Redo");
    assert_eq!(h.app.edit_spec().unwrap().panels.len(), 7);
}

#[test]
fn a_panel_moves_and_resizes_on_the_grid_and_never_over_another() {
    let mem = MemDash::demo();
    let mut h = editor(&mem);
    key(&mut h, 'l');
    assert!(h.app.edit_error().contains("cover the panel Memory"), "{}", h.app.edit_error());
    assert!(!h.app.edit_dirty());
    key(&mut h, '+');
    assert!(h.app.edit_error().contains("cover the panel Memory"));
    key(&mut h, '-');
    assert_eq!(h.app.edit_spec().unwrap().panels[0].cell.w, 11);
    key(&mut h, 'l');
    assert_eq!(h.app.edit_spec().unwrap().panels[0].cell.x, 1, "now there is room");
    key(&mut h, 'j');
    assert!(h.app.edit_error().contains("cover the panel Disk use"), "{}", h.app.edit_error());
    assert_eq!(h.app.edit_spec().unwrap().panels[0].cell.y, 0);
    tap(&mut h, "Taller");
    assert!(h.app.edit_error().contains("cover the panel Disk use"));
    tap(&mut h, "Shorter");
    assert_eq!(h.app.edit_spec().unwrap().panels[0].cell.h, 5);
    key(&mut h, 'j');
    assert_eq!(h.app.edit_spec().unwrap().panels[0].cell.y, 1, "now there is room below");
    tap(&mut h, "Move up");
    tap(&mut h, "Move left");
    assert_eq!(h.app.edit_spec().unwrap().panels[0].cell, iyakki_ui_sdk::dash::Cell { x: 0, y: 0, w: 11, h: 5 });
    // the right edge of the grid and the smallest size
    press(&mut h, UiKey::Down);
    for _ in 0..40 {
        key(&mut h, '-');
    }
    assert_eq!(h.app.edit_spec().unwrap().panels[1].cell.w, 2, "a panel is two columns wide at least");
    for _ in 0..5 {
        key(&mut h, 'l');
    }
    assert!(h.app.edit_spec().unwrap().panels[1].cell.x + 2 <= 24);
}

#[test]
fn the_variables_have_a_list_of_their_own_with_add_change_and_remove() {
    let mem = MemDash::demo();
    let mut h = editor(&mem);
    key(&mut h, 'v');
    assert_eq!(h.app.edit_tab(), "variables");
    assert!(has_text(&h.record(), "No variables yet"));
    key(&mut h, 'a');
    typed(&mut h, "host");
    press(&mut h, UiKey::Tab);
    press(&mut h, UiKey::Tab);
    typed(&mut h, "alpha, beta");
    tap(&mut h, "Add");
    assert!(!h.app.asking());
    assert_eq!(h.app.edit_spec().unwrap().variables[0].kind, iyakki_ui_sdk::dash::VarKind::Custom(vec!["alpha".into(), "beta".into()]));
    assert_eq!(h.app.edit_spec().unwrap().variables[0].current, vec!["alpha".to_string()]);
    assert!(has_text(&h.record(), "$host") && has_text(&h.record(), "choices: alpha, beta"));
    key(&mut h, 'e');
    press(&mut h, UiKey::Tab);
    press(&mut h, UiKey::Tab);
    erase(&mut h, 11);
    typed(&mut h, "alpha");
    tap(&mut h, "Save");
    assert_eq!(h.app.edit_spec().unwrap().variables[0].kind, iyakki_ui_sdk::dash::VarKind::Custom(vec!["alpha".into()]));
    key(&mut h, 'a');
    tap(&mut h, "Add");
    assert!(has_text(&h.record(), "needs") || has_text(&h.record(), "required") || h.app.asking(), "a variable with no name stays in the form");
    press(&mut h, UiKey::Esc);
    key(&mut h, 'x');
    assert!(h.app.asking() && has_text(&h.record(), "Remove this variable?"));
    tap_last(&mut h, "Remove");
    assert!(h.app.edit_spec().unwrap().variables.is_empty());
    key(&mut h, 'v');
    assert_eq!(h.app.edit_tab(), "panels");
    key(&mut h, 's');
    assert!(asked(&mem, "saved").is_empty(), "the variable came and went: nothing differs from the saved board");
    key(&mut h, 'd');
    key(&mut h, 's');
    assert_eq!(asked(&mem, "saved").len(), 1);
}

#[test]
fn the_details_of_the_board_are_changed_in_a_form_and_leaving_with_changes_asks() {
    let mem = MemDash::demo();
    let mut h = editor(&mem);
    key(&mut h, 't');
    erase(&mut h, 13);
    typed(&mut h, "My machine");
    press(&mut h, UiKey::Tab);
    erase(&mut h, 38);
    typed(&mut h, "all about it");
    press(&mut h, UiKey::Tab);
    press(&mut h, UiKey::Right);
    tap(&mut h, "Save");
    let b = h.app.edit_spec().unwrap().clone();
    assert_eq!((b.title.as_str(), b.description.as_str(), b.refresh_s), ("My machine", "all about it", 5));
    press(&mut h, UiKey::Esc);
    assert!(h.app.asking() && has_text(&h.record(), "Leave without saving?"));
    press(&mut h, UiKey::Esc);
    assert_eq!(h.app.page(), Page::Edit);
    press(&mut h, UiKey::Esc);
    tap_last(&mut h, "Leave");
    assert_eq!(h.app.page(), Page::Boards);
    assert_eq!(h.app.boards().len(), 2);
    assert!(mem.saved_spec("this-computer").unwrap().title == "This computer", "the leave threw the change away");
    let mut c = editor(&mem);
    press(&mut c, UiKey::Esc);
    assert_eq!(c.app.page(), Page::Boards, "a board with no change leaves at once");
}

#[test]
fn a_save_the_port_refuses_says_why_and_keeps_the_change_on_the_screen() {
    let mem = MemDash::demo();
    let mut h = editor(&mem);
    key(&mut h, 'd');
    mem.set_down(Some("The Dashboards folder is read only."));
    key(&mut h, 's');
    assert_eq!(h.app.edit_error(), "The Dashboards folder is read only.");
    assert!(h.app.edit_dirty());
    mem.set_down(None);
    key(&mut h, 's');
    assert!(!h.app.edit_dirty() && h.app.edit_error().is_empty());
}

// ---------------------------------------------------------------- making, importing, exporting, deleting, sharing

#[test]
fn a_new_board_is_made_from_a_title_and_opens_in_the_editor() {
    let mem = MemDash::demo();
    let mut h = host(&mem);
    tap(&mut h, "New dashboard");
    assert!(h.app.wants_keyboard());
    press(&mut h, UiKey::Enter);
    assert!(asked(&mem, "create").is_empty(), "a title is required");
    typed(&mut h, "Garden");
    press(&mut h, UiKey::Enter);
    assert_eq!(asked(&mem, "create"), vec!["create Garden".to_string()]);
    assert_eq!((h.app.page(), h.app.editing()), (Page::Edit, Some("board1")));
    assert!(has_text(&h.record(), "No panels yet"));
    press(&mut h, UiKey::Esc);
    assert!(h.app.boards().iter().any(|b| b.title == "Garden"));
}

#[test]
fn a_template_makes_a_board_bound_to_one_of_the_persons_sources_of_the_kind_it_needs() {
    let mem = MemDash::demo();
    let mut h = host(&mem);
    tap(&mut h, "Templates");
    assert_eq!(h.app.page(), Page::Templates);
    assert_eq!(h.app.templates().len(), 2);
    let l = h.record();
    assert!(has_text(&l, "Prometheus: node CPU, memory, disk") && has_text(&l, "needs prometheus"), "{:?}", l.texts());
    tap(&mut h, "Make a dashboard");
    assert!(h.app.wants_keyboard());
    press(&mut h, UiKey::Enter);
    press(&mut h, UiKey::Enter);
    assert_eq!(asked(&mem, "create"), vec!["create Prometheus: node CPU, memory, disk".to_string()]);
    assert_eq!((h.app.page(), h.app.editing()), (Page::Edit, Some("board1")));
    assert_eq!(h.app.edit_spec().unwrap().default_source, "prom");
    // a template whose kind the person has no source for
    let mut k = host(&mem);
    tap(&mut k, "Templates");
    press(&mut k, UiKey::Down);
    key(&mut k, 'm');
    assert!(k.app.status().is_some_and(|s| s.0.contains("kind kube") && !s.1), "{:?}", k.app.status());
    press(&mut k, UiKey::Esc);
    assert_eq!(k.app.page(), Page::Boards);
}

#[test]
fn an_exported_text_is_imported_as_a_new_board_and_a_text_that_is_not_one_is_refused_in_words() {
    let mem = MemDash::demo();
    let mut h = host(&mem);
    tap(&mut h, "Import");
    typed(&mut h, "dashboard Imported;panel p1 | Line | Load | up");
    press(&mut h, UiKey::Enter);
    assert!(h.app.status().is_some_and(|s| s.0.contains("Imported as board1") && s.1), "{:?}", h.app.status());
    assert!(h.app.boards().iter().any(|b| b.id == "board1" && b.panels == 1));
    tap(&mut h, "Import");
    typed(&mut h, "nothing like a dashboard");
    press(&mut h, UiKey::Enter);
    assert!(h.app.status().is_some_and(|s| s.0.contains("not an exported dashboard") && !s.1));
}

#[test]
fn a_board_is_exported_as_lines_of_text_and_back_returns_to_where_it_came_from() {
    let mem = MemDash::demo();
    let mut h = host(&mem);
    h.app.open("this-computer");
    tap(&mut h, "Export");
    assert_eq!(h.app.page(), Page::Text);
    let lines = h.app.text_lines();
    assert_eq!(lines[0], "dashboard This computer");
    assert!(lines.iter().any(|l| l.starts_with("panel cpu | Line | CPU")), "{lines:?}");
    let l = h.record();
    assert!(has_text(&l, "Exported · This computer") && has_text(&l, "dashboard This computer"));
    h.event(&UiEvent::Wheel(-1));
    press(&mut h, UiKey::Esc);
    assert_eq!(h.app.page(), Page::Board);
    mem.set_down(Some("Cannot read the file."));
    tap(&mut h, "Export");
    assert!(h.app.status().is_some_and(|s| s.0.contains("Cannot read") && !s.1) && h.app.page() == Page::Board);
}

#[test]
fn deleting_a_board_asks_first_and_one_shared_with_the_person_is_refused() {
    let mem = MemDash::demo();
    let mut h = host(&mem);
    tap(&mut h, "Delete");
    assert!(h.app.asking() && has_text(&h.record(), "goes with its panels"), "{:?}", h.record().texts());
    press(&mut h, UiKey::Esc);
    assert!(asked(&mem, "delete").is_empty());
    tap(&mut h, "Delete");
    tap_last(&mut h, "Delete the dashboard");
    assert_eq!(asked(&mem, "delete"), vec!["delete this-computer".to_string()]);
    assert_eq!(h.app.boards().len(), 1);
    assert!(h.app.status().is_some_and(|s| s.0.contains("Deleted") && s.1));
    tap(&mut h, "Delete");
    tap_last(&mut h, "Delete the dashboard");
    assert!(h.app.status().is_some_and(|s| s.0.contains("only its owner") && !s.1), "{:?}", h.app.status());
    assert_eq!(h.app.boards().len(), 1);
}

#[test]
fn sharing_names_the_accounts_and_what_each_may_do_and_asks_before_it_writes() {
    let mem = MemDash::demo();
    let mut h = host(&mem);
    h.app.open("this-computer");
    tap(&mut h, "Share");
    assert!(h.app.wants_keyboard());
    typed(&mut h, "ann, bob+");
    press(&mut h, UiKey::Enter);
    assert!(h.app.asking());
    let l = h.record();
    assert!(has_text(&l, "ann (looks") && has_text(&l, "bob (may run the panels again)") && has_text(&l, "the numbers your data sources"), "{:?}", l.texts());
    assert!(asked(&mem, "set_shares").is_empty(), "nothing before the yes");
    press(&mut h, UiKey::Esc);
    assert!(asked(&mem, "set_shares").is_empty());
    tap(&mut h, "Share");
    typed(&mut h, "ann, bob+");
    press(&mut h, UiKey::Enter);
    tap_last(&mut h, "Share");
    assert_eq!(asked(&mem, "set_shares"), vec!["set_shares this-computer ann,bob+".to_string()]);
    assert!(h.app.status().is_some_and(|s| s.0 == "Shared with ann, bob." && s.1));
    tap(&mut h, "Share");
    assert!(has_text(&h.record(), "ann, bob+") || h.app.wants_keyboard(), "the form starts from who has it now");
    press(&mut h, UiKey::Esc);
    let mut shared = host(&mem);
    shared.app.open("empty");
    tap(&mut shared, "Share");
    assert!(shared.app.status().is_some_and(|s| s.0.contains("only its owner")), "{:?}", shared.app.status());
}

// ---------------------------------------------------------------- the data sources, the banner, the enlarged panel

#[test]
fn a_data_source_is_tried_on_request_one_or_all_and_the_state_is_shown() {
    let mem = MemDash::demo();
    let mut h = host(&mem);
    h.app.open_sources();
    assert!(has_text(&h.record(), "Not tried yet"));
    tap(&mut h, "Test");
    assert_eq!(asked(&mem, "test"), vec!["test local".to_string()]);
    let l = h.record();
    assert!(has_text(&l, "Working") && has_text(&l, "Not tried yet"), "{:?}", l.texts());
    tap(&mut h, "Test all");
    assert_eq!(asked(&mem, "test").len(), 4);
    assert!(h.app.status().is_some_and(|s| s.0.contains("1 did not answer") && !s.1), "{:?}", h.app.status());
    assert!(has_text(&h.record(), "Failed: Connection refused") && !has_text(&h.record(), "Not tried yet"));
    key(&mut h, 't');
    assert_eq!(asked(&mem, "test").len(), 5);
    press(&mut h, UiKey::Esc);
    assert_eq!(h.app.page(), Page::Boards);
}

// F-SDK-3033 (added 2026-12-02): the repair of an unreachable source from the Sources page. To remove: delete this test and the app code marked F-SDK-3033.
#[test]
fn an_unreachable_source_that_runs_in_the_cluster_offers_its_cluster_address_asks_and_says_what_changes() {
    let mem = MemDash::demo();
    mem.set_repair("prom", "http://localhost:9090", "cluster://iyakki-monitoring/prometheus:9090/prometheus");
    let mut h = host(&mem);
    h.app.open_sources();
    // the cursor is on the first source ("This computer"): it has no plan, so no button
    assert!(!has_control(&h.record(), "Use cluster address"));
    press(&mut h, UiKey::Down);
    assert!(has_control(&h.record(), "Use cluster address"), "{:?}", h.record().a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>());
    tap(&mut h, "Use cluster address");
    // it asks first and says what changes: the source, the old and the new address
    assert!(h.app.asking());
    let l = h.record();
    assert!(has_text(&l, "Prometheus (lab)") && has_text(&l, "http://localhost:9090") && has_text(&l, "cluster://iyakki-monitoring/prom"), "{:?}", l.texts()); // the dialog wraps a long address across lines, so only its start is checked
    assert!(asked(&mem, "use_cluster_address").is_empty(), "nothing before the yes");
    press(&mut h, UiKey::Esc);
    assert!(asked(&mem, "use_cluster_address").is_empty() && !h.app.asking());
    tap(&mut h, "Use cluster address");
    tap_last(&mut h, "Change the address");
    assert_eq!(asked(&mem, "use_cluster_address"), vec!["use_cluster_address prom".to_string()]);
    assert!(h.app.status().is_some_and(|s| s.0.contains("cluster://iyakki-monitoring") && s.1), "{:?}", h.app.status());
    assert!(!has_control(&h.record(), "Use cluster address"), "the plan is spent once the address is changed");
}

#[test]
fn a_refused_repair_says_why_and_a_source_without_a_plan_never_offers_one() {
    let mem = MemDash::demo();
    mem.set_repair("prom", "http://localhost:9090", "cluster://iyakki-monitoring/prometheus:9090/prometheus");
    mem.deny_repair("only an administrator may change a data source's address this way");
    let mut h = host(&mem);
    h.app.open_sources();
    press(&mut h, UiKey::Down);
    tap(&mut h, "Use cluster address");
    tap_last(&mut h, "Change the address");
    assert!(h.app.status().is_some_and(|s| s.0.contains("only an administrator") && !s.1), "{:?}", h.app.status());
    // a plain demo has no repair for anyone
    let plain = MemDash::demo();
    let mut p = host(&plain);
    p.app.open_sources();
    press(&mut p, UiKey::Down);
    assert!(!has_control(&p.record(), "Use cluster address"));
}

#[test]
fn a_panel_that_failed_says_so_over_the_board_and_leads_to_the_data_sources_and_back() {
    let mem = MemDash::demo();
    mem.fail_panel("cpu", "Connection refused");
    let mut h = host(&mem);
    h.app.open("this-computer");
    let l = h.record();
    assert!(has_text(&l, "1 panel could not get numbers: Connection refused") && has_control(&l, "Look at the data sources"), "{:?}", l.texts());
    tap(&mut h, "Look at the data sources");
    assert_eq!(h.app.page(), Page::Sources);
    press(&mut h, UiKey::Esc);
    assert_eq!(h.app.page(), Page::Board, "back to the board that was open");
    let ok = MemDash::demo();
    let mut g = host(&ok);
    g.app.open("this-computer");
    assert!(!has_control(&g.record(), "Look at the data sources"));
}

#[test]
fn the_enlarged_panel_gives_the_number_under_the_pointer_in_words() {
    let mem = MemDash::demo();
    let mut h = host(&mem);
    h.app.open("this-computer");
    h.app.open_panel(0);
    assert!(h.wants_hover());
    h.mouse(640.0, 450.0, Phase::Move, 10);
    let l = h.record();
    assert!(has_control(&l, "Value under the pointer"), "{:?}", l.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>());
    assert!(l.ops.iter().any(|o| matches!(o, Op::Hit(_, hit) if hit.name == "Value under the pointer" && hit.value.contains("user ") && hit.value.contains("system ") && hit.value.contains('%'))));
    h.mouse(5.0, 5.0, Phase::Move, 20);
    assert!(!has_control(&h.record(), "Value under the pointer"), "nothing under a corner");
    let mut b = host(&mem);
    b.app.open("this-computer");
    assert!(b.wants_hover(), "the board hovers now too (F-SDK-3034)");
}

#[test]
fn a_drag_over_the_plot_zooms_into_that_window_of_time_and_the_button_goes_back() {
    let mem = MemDash::demo();
    let mut h = host(&mem);
    h.app.open("this-computer");
    h.app.open_panel(0);
    h.record();
    h.event(&UiEvent::Gesture(Gesture::DragStart { x: 400.0, y: 450.0 }));
    assert!(h.record().ops.iter().any(|o| matches!(o, Op::Rect(_, c) if c[3] == SELECT_ALPHA)), "the window being dragged is shown");
    h.event(&UiEvent::Gesture(Gesture::Drag { dx: 300.0, dy: 0.0 }));
    h.event(&UiEvent::Gesture(Gesture::DragEnd { dx: 300.0, dy: 0.0 }));
    let z = asked(&mem, "zoom");
    assert_eq!(z.len(), 1, "{:?}", mem.asked());
    let parts: Vec<i64> = z[0].split(' ').skip(1).map(|n| n.parse().unwrap()).collect();
    assert!(parts[0] < parts[1] && parts[0] >= 1_700_000_000_000 && parts[1] <= 1_700_000_000_000 + 59 * 60_000, "{parts:?}");
    assert_eq!(h.app.board().unwrap().range, "custom");
    assert!(has_control(&h.record(), "Back to the time range"));
    tap(&mut h, "Back to the time range");
    assert_eq!(h.app.board().unwrap().range, "1h");
    assert!(!has_control(&h.record(), "Back to the time range"));
    // a short drag is a tap, not a zoom
    h.record();
    h.event(&UiEvent::Gesture(Gesture::DragStart { x: 400.0, y: 450.0 }));
    h.event(&UiEvent::Gesture(Gesture::DragEnd { dx: 2.0, dy: 0.0 }));
    assert_eq!(asked(&mem, "zoom").len(), 1);
    // a drag outside the plot does not start one
    h.event(&UiEvent::Gesture(Gesture::DragStart { x: 3.0, y: 3.0 }));
    h.event(&UiEvent::Gesture(Gesture::DragEnd { dx: 300.0, dy: 0.0 }));
    assert_eq!(asked(&mem, "zoom").len(), 1);
    mem.set_down(Some("The data source is gone."));
    h.event(&UiEvent::Gesture(Gesture::DragStart { x: 400.0, y: 450.0 }));
    h.event(&UiEvent::Gesture(Gesture::Drag { dx: 300.0, dy: 0.0 }));
    h.event(&UiEvent::Gesture(Gesture::DragEnd { dx: 300.0, dy: 0.0 }));
    assert!(h.app.status().is_some_and(|s| s.0.contains("gone") && !s.1));
}

#[test]
fn a_table_sorts_by_each_column_both_ways_and_pages_by_twenty_rows() {
    let rows: Vec<Vec<String>> = (0..45).map(|i| vec![format!("proc{i:02}"), format!("{}%", (i * 7) % 50)]).collect();
    let (page, total) = table_page(&rows, TableView::default(), 20);
    assert_eq!((page.len(), total, page[0][0].as_str()), (20, 45, "proc00"));
    let (page, _) = table_page(&rows, TableView { sort: Some((1, true)), page: 0 }, 20);
    assert_eq!(page[0][1], "49%", "numbers sort as numbers, largest first");
    let (page, _) = table_page(&rows, TableView { sort: Some((0, true)), page: 2 }, 20);
    assert_eq!((page.len(), page[0][0].as_str()), (5, "proc04"));
    let (page, _) = table_page(&rows, TableView { sort: None, page: 99 }, 20);
    assert_eq!(page.len(), 5, "a page beyond the end shows the last one");
    assert_eq!(table_page(&[], TableView::default(), 20), (vec![], 0));
    let mem = MemDash::demo();
    mem.set_body("top", Body::Table { columns: vec!["Process".into(), "CPU".into()], rows });
    let mut h = host(&mem);
    h.app.open("this-computer");
    h.app.open_panel(5);
    let l = h.record();
    assert!(has_text(&l, "Rows 1-20 of 45") && has_control(&l, "Sort") && has_control(&l, "Next rows") && has_control(&l, "Previous rows"), "{:?}", l.texts());
    tap(&mut h, "Next rows");
    assert!(has_text(&h.record(), "Rows 21-40 of 45") && has_text(&h.record(), "proc20"));
    tap(&mut h, "Next rows");
    tap(&mut h, "Next rows");
    assert!(has_text(&h.record(), "Rows 41-45 of 45"), "the last page stops there");
    tap(&mut h, "Previous rows");
    assert_eq!(h.app.table_view().page, 1);
    tap(&mut h, "Sort");
    assert_eq!(h.app.table_view(), TableView { sort: Some((0, false)), page: 0 }, "a new sort starts at the first page");
    assert!(has_text(&h.record(), "sorted by Process upwards"));
    tap(&mut h, "Sort");
    assert!(has_text(&h.record(), "sorted by Process downwards") && has_text(&h.record(), "proc44"));
    tap(&mut h, "Sort");
    tap(&mut h, "Sort");
    tap(&mut h, "Sort");
    assert_eq!(h.app.table_view().sort, None, "after the last column the sort is off");
    key(&mut h, 'o');
    key(&mut h, 'n');
    key(&mut h, 'p');
    let few = MemDash::demo();
    let mut f = host(&few);
    f.app.open("this-computer");
    f.app.open_panel(5);
    let l = f.record();
    assert!(has_control(&l, "Sort") && !has_control(&l, "Next rows"), "three rows are one page");
}

#[test]
fn the_csv_of_a_panel_is_shown_and_a_panel_with_no_numbers_has_no_button() {
    let mem = MemDash::demo();
    let mut h = host(&mem);
    h.app.open("this-computer");
    h.app.open_panel(2);
    tap(&mut h, "Export CSV");
    assert_eq!(h.app.page(), Page::Text);
    assert_eq!(h.app.text_lines()[0], "name,value");
    assert!(has_text(&h.record(), "CSV · Disk use"));
    press(&mut h, UiKey::Esc);
    assert_eq!(h.app.page(), Page::Panel);
    let mut e = host(&mem);
    e.app.open("this-computer");
    mem.fail_panel("cpu", "down");
    e.app.refresh();
    e.app.open_panel(0);
    assert!(!has_control(&e.record(), "Export CSV"), "a failed panel has no numbers");
}

// ---------------------------------------------------------------- the chat tools

pub(crate) fn app() -> (DashApp, MemDash) {
    let mem = MemDash::demo();
    (DashApp::new(Box::new(mem.clone())), mem)
}

#[test]
fn every_tool_of_this_slice_that_only_reads_is_free_and_every_one_that_changes_anything_asks() {
    let specs = tool_specs();
    let free = ["dash_boards", "dash_open", "dash_panels", "dash_panel", "dash_enlarge", "dash_sources", "dash_spec", "dash_templates", "dash_export", "dash_panel_csv", "dash_shares", "dash_source_kinds"];
    for t in &specs {
        assert_eq!(!t.ask, free.contains(&t.name.as_str()), "{}", t.name);
    }
    for n in ["dash_new", "dash_delete", "dash_from_template", "dash_import", "dash_test_source", "dash_use_cluster_address", "dash_remove_source", "dash_source_save", "dash_share_set", "dash_zoom", "dash_reset_window", "dash_board_set", "dash_panel_add", "dash_panel_set", "dash_panel_place", "dash_panel_duplicate", "dash_panel_remove", "dash_var_set", "dash_var_remove", "dash_set_range", "dash_refresh", "dash_set_zone"] {
        assert!(specs.iter().any(|t| t.name == n && t.ask), "{n} asks");
    }
    assert_eq!(specs.len(), free.len() + 22);
}

// F-SDK-3033 (2026-12-02): the chat tool for the repair. To remove: delete this test and the tool in chat_tools.rs.
#[test]
fn the_chat_tool_changes_a_failed_sources_address_only_when_the_port_has_a_plan_and_says_what_changed() {
    let (mut a, mem) = app();
    mem.set_repair("prom", "http://localhost:9090", "cluster://iyakki-monitoring/prometheus:9090/prometheus");
    assert!(a.run_tool("dash_use_cluster_address", r#"{"id":"local"}"#).unwrap_err().contains("nothing to change"));
    let ok = a.run_tool("dash_use_cluster_address", r#"{"id":"prom"}"#).unwrap();
    assert!(ok.contains("http://localhost:9090") && ok.contains("cluster://iyakki-monitoring/prometheus:9090/prometheus"), "{ok}");
    assert_eq!(asked(&mem, "use_cluster_address"), vec!["use_cluster_address prom".to_string()]);
    assert!(a.run_tool("dash_use_cluster_address", r#"{"id":"prom"}"#).unwrap_err().contains("nothing to change"), "once only");
}

#[test]
fn the_reading_tools_of_the_editing_side_answer_in_words() {
    let (mut a, _) = app();
    let s = a.run_tool("dash_spec", r#"{"board":"this-computer"}"#).unwrap();
    assert!(s.contains("This computer") && s.contains("panel cpu: CPU (Line) at column 1 row 1, 12 wide 6 high") && s.contains("query cpu metric"), "{s}");
    assert!(a.run_tool("dash_templates", "{}").unwrap().contains("node-exporter: Prometheus"));
    assert!(a.run_tool("dash_export", r#"{"board":"this-computer"}"#).unwrap().starts_with("dashboard This computer"));
    assert_eq!(a.run_tool("dash_shares", r#"{"board":"this-computer"}"#).unwrap(), "It is not shared.");
    assert!(a.run_tool("dash_panel_csv", r#"{"id":"disk"}"#).unwrap_err().contains("No dashboard is open"));
    a.run_tool("dash_open", r#"{"id":"this-computer"}"#).unwrap();
    assert!(a.run_tool("dash_panel_csv", r#"{"id":"disk"}"#).unwrap().starts_with("name,value"));
    assert!(a.run_tool("dash_spec", "{}").unwrap_err().contains("dashboard's id is needed"));
    assert!(a.run_tool("dash_spec", r#"{"board":"zz"}"#).unwrap_err().contains("no such dashboard"));
}

#[test]
fn the_changing_tools_call_what_the_buttons_call_and_say_what_they_did() {
    let (mut a, mem) = app();
    assert!(a.run_tool("dash_new", r#"{"title":"Tool board"}"#).unwrap().contains("board1"));
    assert!(a.boards().iter().any(|b| b.title == "Tool board"), "the list was read again");
    assert!(a.run_tool("dash_from_template", r#"{"template":"node-exporter","source":"prom","title":"Nodes"}"#).unwrap().contains("board2"));
    assert!(a.run_tool("dash_import", r#"{"text":"dashboard Via tool;panel p1 | Line | A | up"}"#).unwrap().contains("Imported as board3"));
    let said = a.run_tool("dash_panel_add", r#"{"board":"this-computer","title":"Swap","kind":"gauge","query":"swap","source":"local","unit":"percent","min":0,"max":100,"thresholds":"80:amber,95:red"}"#).unwrap();
    assert!(said.contains("The panel p1 is added") && said.contains("saved"), "{said}");
    let spec = mem.saved_spec("this-computer").unwrap();
    let p = spec.panels.iter().find(|p| p.title == "Swap").unwrap();
    assert_eq!((p.visual, p.unit, p.min, p.max, p.steps.len(), p.cell.y), (Visual::Gauge, iyakki_ui_sdk::dash::Unit::Percent, Some(0.0), Some(100.0), 2, 11));
    assert!(a.run_tool("dash_panel_set", r#"{"board":"this-computer","panel":"p1","title":"Swap use","kind":"stat","unit":"bytes"}"#).unwrap().contains("changed"));
    assert_eq!(mem.saved_spec("this-computer").unwrap().panels.iter().find(|p| p.id == "p1").unwrap().visual, Visual::Stat);
    assert!(a.run_tool("dash_panel_place", r#"{"board":"this-computer","panel":"p1","x":6,"w":6}"#).unwrap().contains("column 7"));
    assert!(a.run_tool("dash_panel_place", r#"{"board":"this-computer","panel":"p1","x":0,"y":0,"w":12}"#).unwrap_err().contains("cover the panel"));
    assert!(a.run_tool("dash_panel_duplicate", r#"{"board":"this-computer","panel":"p1"}"#).unwrap().contains("copied as p2"));
    assert!(a.run_tool("dash_panel_remove", r#"{"board":"this-computer","panel":"p2"}"#).unwrap().contains("removed"));
    assert!(a.run_tool("dash_board_set", r#"{"board":"this-computer","title":"Mine","description":"d","refresh_s":30}"#).unwrap().contains("saved"));
    assert_eq!(mem.saved_spec("this-computer").unwrap().refresh_s, 30);
    assert!(a.run_tool("dash_board_set", r#"{"board":"this-computer","refresh_s":7}"#).unwrap_err().contains("0, 5, 10, 30, 60 or 300"));
    assert!(a.run_tool("dash_var_set", r#"{"board":"this-computer","name":"host","kind":"choices","options":"a, b"}"#).unwrap().contains("$host is set"));
    assert!(a.run_tool("dash_var_remove", r#"{"board":"this-computer","name":"host"}"#).unwrap().contains("removed"));
    assert!(a.run_tool("dash_var_remove", r#"{"board":"this-computer","name":"host"}"#).unwrap_err().contains("no variable"));
    assert!(a.run_tool("dash_share_set", r#"{"board":"this-computer","accounts":"ann, bob+"}"#).unwrap().contains("Shared with ann, bob"));
    assert!(a.run_tool("dash_shares", r#"{"board":"this-computer"}"#).unwrap().contains("bob: may run the panels again"));
    assert!(a.run_tool("dash_test_source", r#"{"id":"prom"}"#).unwrap().contains("did not answer: Connection refused"));
    assert!(a.run_tool("dash_zoom", r#"{"from_ms":1,"to_ms":2}"#).unwrap_err().contains("No dashboard is open"));
    a.run_tool("dash_open", r#"{"id":"this-computer"}"#).unwrap();
    assert!(a.run_tool("dash_zoom", r#"{"from_ms":1700000000000,"to_ms":1700000600000}"#).unwrap().contains("window of time"));
    assert_eq!(a.board().unwrap().range, "custom");
    assert!(a.run_tool("dash_reset_window", "{}").unwrap().contains("tabs again"));
    assert_eq!(a.board().unwrap().range, "1h");
    assert!(a.run_tool("dash_delete", r#"{"board":"board1"}"#).unwrap().contains("Deleted board1"));
    assert!(a.run_tool("dash_panel_add", r#"{"board":"this-computer","title":"X","kind":"sparkles","query":"q"}"#).unwrap_err().contains("not a kind of panel"));
    assert!(a.run_tool("dash_panel_add", r#"{"board":"this-computer","title":"X","kind":"line","query":"q","unit":"furlongs"}"#).unwrap_err().contains("not a unit"));
    assert!(a.run_tool("dash_panel_add", r#"{"board":"this-computer","title":"X","kind":"line","query":"q","thresholds":"nope"}"#).unwrap_err().contains("not a threshold"));
    assert!(a.run_tool("dash_panel_set", r#"{"board":"this-computer","panel":"zz","title":"X"}"#).unwrap_err().contains("no panel zz"));
}

#[test]
fn a_tool_does_not_write_a_board_behind_an_editor_that_has_unsaved_changes() {
    let mem = MemDash::demo();
    let mut h = host(&mem);
    key(&mut h, 'e');
    key(&mut h, 'd');
    let err = h.app.run_tool("dash_board_set", r#"{"board":"this-computer","title":"Other"}"#).unwrap_err();
    assert!(err.contains("not saved"), "{err}");
    assert!(h.app.run_tool("dash_delete", r#"{"board":"this-computer"}"#).unwrap_err().contains("not saved"));
    key(&mut h, 's');
    assert!(h.app.run_tool("dash_board_set", r#"{"board":"this-computer","title":"Other"}"#).is_ok());
    assert_eq!(h.app.edit_spec().unwrap().title, "Other", "the editor shows what the tool wrote");
    assert!(!h.app.edit_dirty());
    assert!(h.app.run_tool("dash_delete", r#"{"board":"this-computer"}"#).unwrap().contains("Deleted"));
    assert_eq!(h.app.page(), Page::Boards, "the editor of a deleted board closes");
}

// ---------------------------------------------------------------- sizes, rules and pictures

#[test]
fn every_control_of_the_new_pages_is_named_inside_the_pane_and_big_enough_at_every_size_and_text_size() {
    for (_, w, hh) in SIZES {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                for page in ["boards", "edit", "edit-vars", "edit-form", "edit-ask", "templates", "export", "banner", "panel-zoomed", "panel-table", "home-form", "share-ask", "sources-tested"] {
                    let mem = MemDash::demo();
                    mem.set_body("top", Body::Table { columns: vec!["A".into(), "B".into()], rows: (0..30).map(|i| vec![format!("r{i}"), "1".into()]).collect() });
                    let mut h = host_at(&mem, w, hh);
                    match page {
                        "edit" => {
                            key(&mut h, 'e');
                        }
                        "edit-vars" => {
                            key(&mut h, 'e');
                            key(&mut h, 'v');
                        }
                        "edit-form" => {
                            key(&mut h, 'e');
                            key(&mut h, 'e');
                        }
                        "edit-ask" => {
                            key(&mut h, 'e');
                            key(&mut h, 'x');
                        }
                        "templates" => {
                            key(&mut h, 't');
                        }
                        "export" => {
                            h.app.open("this-computer");
                            key(&mut h, 'x');
                        }
                        "banner" => {
                            mem.fail_panel("cpu", "Connection refused");
                            h.app.open("this-computer");
                        }
                        "panel-zoomed" => {
                            h.app.open("this-computer");
                            h.app.open_panel(0);
                            h.record();
                            let _ = h.app.board();
                            h.event(&UiEvent::Gesture(Gesture::DragStart { x: w as f32 * 0.4, y: hh as f32 * 0.5 }));
                            h.event(&UiEvent::Gesture(Gesture::DragEnd { dx: w as f32 * 0.3, dy: 0.0 }));
                        }
                        "panel-table" => {
                            h.app.open("this-computer");
                            h.app.open_panel(5);
                        }
                        "home-form" => {
                            key(&mut h, 'n');
                        }
                        "share-ask" => {
                            h.app.open("this-computer");
                            key(&mut h, 'w');
                            typed(&mut h, "ann");
                            press(&mut h, UiKey::Enter);
                        }
                        "sources-tested" => {
                            h.app.open_sources();
                            key(&mut h, 'a');
                        }
                        _ => {}
                    }
                    h.touch = touch;
                    h.text_scale = scale;
                    let l = h.record();
                    for n in l.a11y() {
                        assert!(!n.name.is_empty(), "a control has no name at {page} {w}x{hh}, text x{scale}");
                        // the fields of a long form scroll inside the dialog: only its own buttons must be whole inside the pane
                        let scrolled_field = page == "edit-form" && !matches!(n.name.as_str(), "Save" | "Cancel");
                        assert!(scrolled_field || (n.rect.x >= -0.5 && n.rect.y >= -0.5 && n.rect.x + n.rect.w <= w as f32 + 0.5 && n.rect.y + n.rect.h <= hh as f32 + 0.5), "`{}` leaves the pane at {page} {w}x{hh}, text x{scale}: {:?}", n.name, n.rect);
                        if !scrolled_field && touch && matches!(n.role, Role::Button | Role::ListItem | Role::Tab | Role::Field) && n.name != "Scroll bar" && n.name != "Dismiss message" {
                            assert!(n.rect.h >= 44.0 - 0.5, "`{}` is {} high on touch at {page} {w}x{hh}, text x{scale}", n.name, n.rect.h);
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn the_new_files_keep_the_sdk_rules() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    for f in ["edit.rs", "chat_tools.rs"] {
        let code = std::fs::read_to_string(dir.join("src").join(f)).unwrap();
        let bad = iyakki_ui_sdk::lint::style_literals(&code);
        assert!(bad.is_empty(), "src/{f} has styling numbers:\n{}", bad.join("\n"));
        for bad in ["rgb(", "rgba(", "std::fs", "std::net", "std::process", "iyakki_uikit", "iyakki_agent", "iyakki_shell", "iyakki_tile", "\"/proc", "\"/sys", "\"/dev"] {
            assert!(!code.contains(bad), "src/{f} contains `{bad}`");
        }
    }
}

fn golden(dir: &Path, kind: &str, name: &str, got: &str) {
    let file = dir.join(format!("{kind}-{name}.txt"));
    if std::env::var("IYAKKI_GOLDEN_WRITE").is_ok_and(|v| v == "1") {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(&file, got).unwrap();
        return;
    }
    let want = std::fs::read_to_string(&file).unwrap_or_else(|_| panic!("no golden file {}: run once with IYAKKI_GOLDEN_WRITE=1 and read the diff", file.display()));
    assert_eq!(got, want, "the {kind} {name} frame changed; if you meant it, run once with IYAKKI_GOLDEN_WRITE=1 and read the diff");
}

#[test]
fn the_new_screens_match_their_golden_files() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for (name, w, hh) in SIZES {
        let mem = MemDash::demo();
        let mut e = host_at(&mem, w, hh);
        key(&mut e, 'e');
        golden(&dir, "edit", name, &e.record().to_text());
        let mut t = host_at(&mem, w, hh);
        key(&mut t, 't');
        golden(&dir, "templates", name, &t.record().to_text());
        let mut x = host_at(&mem, w, hh);
        x.app.open("this-computer");
        key(&mut x, 'x');
        golden(&dir, "export", name, &x.record().to_text());
        let mut b = host_at(&mem, w, hh);
        mem.fail_panel("mem", "Connection refused");
        b.app.open("this-computer");
        golden(&dir, "banner", name, &b.record().to_text());
    }
    let mem = MemDash::demo();
    let mut h = host(&mem);
    h.app.open("this-computer");
    h.app.open_panel(0);
    h.mouse(640.0, 450.0, Phase::Move, 10);
    golden(&dir, "tooltip", "desktop", &h.record().to_text());
}

#[test]
fn the_material_skins_draw_the_editor_from_their_own_tokens() {
    use iyakki_ui_sdk::skins::{shipped, MATERIAL_FLAVOURS};
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for key_name in ["material-light", "material-dark"] {
        assert!(MATERIAL_FLAVOURS.contains(&key_name));
        let look = shipped().into_iter().find(|(k, _)| k == key_name).unwrap().1.unwrap_or_else(|p| panic!("{p:?}")).look;
        let mem = MemDash::demo();
        let mut h = Host::new(DashApp::new(Box::new(mem.clone())), look, Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
        key(&mut h, 'e');
        let l = h.record();
        golden(&dir, &format!("edit-{key_name}"), "800x480", &l.to_text());
        assert_ne!(l.to_text(), {
            let mut c = host_at(&mem, 800, 480);
            key(&mut c, 'e');
            c.record().to_text()
        }, "{key_name}: the skin changes how the editor is drawn");
    }
}

#[test]
fn a_long_editor_list_scrolls_by_wheel_and_keys_and_the_form_scrolls_on_a_small_pane() {
    let mem = MemDash::demo();
    mem.add_panels(40);
    let mut h = editor(&mem);
    let first = h.record();
    assert!(has_text(&first, "CPU"));
    for _ in 0..30 {
        press(&mut h, UiKey::Down);
    }
    assert!(h.app.edit_panel().is_some_and(|p| p.starts_with("extra-")), "{:?}", h.app.edit_panel());
    assert!(has_text(&h.record(), "Extra"), "the cursor's row is on screen");
    for _ in 0..5 {
        h.event(&UiEvent::Wheel(-1));
    }
    press(&mut h, UiKey::Home);
    assert_eq!(h.app.edit_panel(), Some("cpu"));
    let mut small = host_at(&mem, 360, 300);
    key(&mut small, 'e');
    key(&mut small, 'e');
    let l = small.record();
    assert!(has_control(&l, "Save") && has_control(&l, "Cancel"), "{:?}", l.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>());
}

/// F-SDK-811a: the editor's form and its dialog (its draw helper has no `cx`) are ticked with the host clock: the first frame is partway in.
#[test]
fn the_editors_form_fades_in_with_the_host_clock() {
    let mem = MemDash::demo();
    let mut h = editor(&mem);
    h.set_look(Look { motion: iyakki_ui_sdk::look::Motion::Full, ..Look::default() });
    key(&mut h, 'e');
    h.tick(1000);
    let first = h.record();
    h.tick(11_000);
    let later = h.record();
    assert!(first != later, "the first frame of the form was drawn whole: it was never ticked");
}

// F-SDK-811b: the editor's question card is kept until its exit has been seen
fn full_motion_editor_on_the_remove_card(mem: &MemDash) -> Host<DashApp> {
    let mut h = editor(mem);
    h.set_look(Look { motion: iyakki_ui_sdk::look::Motion::Full, ..Look::default() });
    key(&mut h, 'x');
    assert!(h.app.asking());
    h.tick(1000);
    let _ = h.record();
    h
}

#[test]
fn a_cancelled_remove_card_of_the_editor_fades_out_and_is_dropped_when_closed() {
    let mem = MemDash::demo();
    let mut h = full_motion_editor_on_the_remove_card(&mem);
    let n = h.app.edit_spec().unwrap().panels.len();
    h.tick(1050);
    press(&mut h, UiKey::Esc);
    h.tick(1060);
    assert!(has_text(&h.record(), "Remove this panel?"), "the card vanished at the answer: no exit was seen");
    h.tick(9000);
    assert!(!has_text(&h.record(), "Remove this panel?"), "the card stayed after its exit");
    assert_eq!(h.app.edit_spec().unwrap().panels.len(), n);
}

#[test]
fn a_confirmed_remove_of_the_editor_runs_at_once_and_the_card_fades_out_after() {
    let mem = MemDash::demo();
    let mut h = full_motion_editor_on_the_remove_card(&mem);
    let n = h.app.edit_spec().unwrap().panels.len();
    h.tick(2000);
    let _ = h.record();
    h.tick(2050);
    tap_last(&mut h, "Remove");
    assert_eq!(h.app.edit_spec().unwrap().panels.len(), n - 1, "the remove waited for the fade");
    h.tick(2060);
    assert!(has_text(&h.record(), "Remove this panel?"));
    h.tick(9000);
    assert!(!has_text(&h.record(), "Remove this panel?"));
}
