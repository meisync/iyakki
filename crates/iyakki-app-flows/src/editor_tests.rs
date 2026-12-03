//! The tests of the flow editor (slice 2, F-SDK-1540): opening a draft, the settings of a step (text, number, switch, the name), adding, deleting,
//! moving, undo and redo, Save, Publish and leaving with the asks, a flow that branches, refusals said in words, every control named inside the pane
//! and 44 high on touch at three sizes, the source rules, golden frames, and the shared scroll harness over the steps and the settings.

use std::path::Path;

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::Role;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Phase, UiEvent, UiKey};
use iyakki_ui_sdk::flows::{EditStep, FlowDraft, MemFlows, Prop, PropKind};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;

use super::{FlowsApp, ID};

const SIZES: [(&str, u32, u32); 3] = [("phone", 360, 740), ("tablet", 800, 480), ("desktop", 1280, 720)];

fn host_look(mem: &MemFlows, look: Look, w: u32, h: u32) -> Host<FlowsApp> {
    Host::new(FlowsApp::new(Box::new(mem.clone())), look, Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

fn host(mem: &MemFlows, w: u32, h: u32) -> Host<FlowsApp> {
    host_look(mem, Look::default(), w, h)
}

fn center_of(l: &DisplayList, name: &str) -> (f32, f32) {
    l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).unwrap_or_else(|| panic!("no control named {name}: {:?}", l.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>()))
}

fn tap(h: &mut Host<FlowsApp>, name: &str) {
    let l = h.record();
    let (x, y) = center_of(&l, name);
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

fn tap_last(h: &mut Host<FlowsApp>, name: &str) {
    let l = h.record();
    let (x, y) = l.ops.iter().filter_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).last().unwrap_or_else(|| panic!("no control named {name}"));
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

fn key(h: &mut Host<FlowsApp>, c: char) -> Flow {
    h.event(&UiEvent::Key(UiKey::Char(c)))
}

fn press(h: &mut Host<FlowsApp>, k: UiKey) -> Flow {
    h.event(&UiEvent::Key(k))
}

fn typed(h: &mut Host<FlowsApp>, t: &str) {
    h.event(&UiEvent::Text(t.into()));
}

fn has_text(l: &DisplayList, part: &str) -> bool {
    l.texts().iter().any(|t| t.contains(part))
}

fn has_control(l: &DisplayList, name: &str) -> bool {
    l.a11y().iter().any(|n| n.name == name)
}

fn calls_of(mem: &MemFlows, method: &str) -> Vec<String> {
    mem.calls().into_iter().filter(|c| c.0 == method).map(|c| c.1).collect()
}

/// The demo account with the first flow's editor open (the flow list's first row is the cursor's).
fn editor(mem: &MemFlows, w: u32, hh: u32) -> Host<FlowsApp> {
    let mut h = host(mem, w, hh);
    key(&mut h, 'e');
    h
}

fn titles(mem: &MemFlows, flow: &str) -> Vec<String> {
    mem.saved_draft(flow).unwrap().steps.iter().map(|s| s.title().to_string()).collect()
}

fn erase(h: &mut Host<FlowsApp>, n: usize) {
    for _ in 0..n {
        press(h, UiKey::Backspace);
    }
}

// ---- opening

#[test]
fn the_editor_opens_from_the_edit_button_and_the_e_key_and_shows_the_steps_and_the_settings_of_the_chosen_one() {
    let mem = MemFlows::demo();
    let mut h = host(&mem, 1280, 720);
    tap(&mut h, "Edit");
    assert_eq!(calls_of(&mem, "draft"), vec!["f1".to_string()]);
    assert_eq!(calls_of(&mem, "kinds").len(), 1);
    let l = h.record();
    assert_eq!(h.app.editing(), Some("f1"));
    for t in ["Edit · Morning report", "Read the calendar", "Ask before sending", "Send the mail", "http · 2 settings", "url", "https://calendar.local/today", "timeout"] {
        assert!(has_text(&l, t), "{t}: {:?}", l.texts());
    }
    for b in ["Back", "Add step", "Publish", "Change", "Delete step", "Move down"] {
        assert!(has_control(&l, b), "{b}");
    }
    assert!(!has_control(&l, "Save") && !has_control(&l, "Undo") && !has_control(&l, "Move up"), "nothing changed, and the first step cannot go up");
    let mut k = host(&mem, 800, 480);
    key(&mut k, 'e');
    assert_eq!(k.app.editing(), Some("f1"));
}

#[test]
fn a_flow_that_cannot_be_opened_stays_on_the_list_with_the_ports_sentence() {
    let mem = MemFlows::demo();
    let mut h = host(&mem, 800, 480);
    mem.fail_next("the flow is locked by another editor");
    key(&mut h, 'e');
    assert_eq!(h.app.editing(), None);
    assert_eq!(h.app.error(), "the flow is locked by another editor");
    assert!(has_text(&h.record(), "locked by another editor"));
    mem.fail_next("x");
    assert!(FlowsApp::empty().error().contains("not available"));
}

// ---- the settings

#[test]
fn a_text_setting_is_changed_in_a_form_and_written_by_save_and_not_before() {
    let mem = MemFlows::demo();
    let mut h = editor(&mem, 800, 480);
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Up);
    press(&mut h, UiKey::Down); // the setting `url` (the first is the name)
    press(&mut h, UiKey::Enter);
    assert!(h.app.wants_keyboard(), "the form takes the keys");
    erase(&mut h, 40);
    typed(&mut h, "https://example.org/day");
    press(&mut h, UiKey::Enter);
    assert!(!h.app.wants_keyboard());
    assert!(h.app.edit_dirty());
    let l = h.record();
    assert!(has_text(&l, "https://example.org/day") && has_text(&l, "changes not saved") && has_control(&l, "Save") && has_control(&l, "Undo"));
    assert!(calls_of(&mem, "save_draft").is_empty(), "nothing is written before Save");
    assert_eq!(mem.saved_draft("f1").unwrap().steps[0].props[0].value, "https://calendar.local/today");
    tap(&mut h, "Save");
    assert_eq!(calls_of(&mem, "save_draft"), vec!["f1".to_string()]);
    assert_eq!(mem.saved_draft("f1").unwrap().steps[0].props[0].value, "https://example.org/day");
    assert!(!h.app.edit_dirty() && h.app.edit_notice() == "Saved.");
    assert!(mem.audit().contains(&("flows.tile.save".to_string(), "f1".to_string())));
}

#[test]
fn a_number_is_edited_with_digits_only_and_a_switch_flips_by_one_activation() {
    let mem = MemFlows::demo();
    let mut h = editor(&mem, 800, 480);
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Down); // timeout
    press(&mut h, UiKey::Enter);
    erase(&mut h, 5);
    typed(&mut h, "4x5");
    press(&mut h, UiKey::Enter);
    key(&mut h, 's');
    assert_eq!(mem.saved_draft("f1").unwrap().steps[0].props[1].value, "45", "the letter was not taken");
    // the third step has a switch `urgent`
    press(&mut h, UiKey::Left);
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Down);
    assert!(has_text(&h.record(), "off"));
    press(&mut h, UiKey::Enter);
    assert!(has_text(&h.record(), "on") && h.app.edit_dirty(), "no form: a switch flips at once");
    key(&mut h, 's');
    assert_eq!(mem.saved_draft("f1").unwrap().steps[2].props[1].value, "true");
}

#[test]
fn the_name_of_a_step_is_the_first_row_and_the_list_follows_it() {
    let mem = MemFlows::demo();
    let mut h = editor(&mem, 800, 480);
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Enter);
    erase(&mut h, 30);
    typed(&mut h, "Read today");
    press(&mut h, UiKey::Enter);
    let l = h.record();
    assert!(has_text(&l, "Read today") && !has_text(&l, "Read the calendar"));
    key(&mut h, 's');
    assert_eq!(titles(&mem, "f1")[0], "Read today");
}

#[test]
fn escape_in_a_form_changes_nothing() {
    let mem = MemFlows::demo();
    let mut h = editor(&mem, 800, 480);
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Enter);
    typed(&mut h, "zzz");
    press(&mut h, UiKey::Esc);
    assert!(!h.app.edit_dirty() && !h.app.wants_keyboard());
    assert_eq!(h.app.editing(), Some("f1"), "Esc closed the form only");
}

// ---- the steps

#[test]
fn a_step_is_added_after_the_chosen_one_with_a_kind_and_a_name_and_a_free_id() {
    let mem = MemFlows::demo();
    let mut h = editor(&mem, 800, 480);
    key(&mut h, 'a');
    assert!(has_text(&h.record(), "Add a step"));
    press(&mut h, UiKey::Right); // Command
    press(&mut h, UiKey::Enter);
    typed(&mut h, "Zip them");
    press(&mut h, UiKey::Enter);
    key(&mut h, 's');
    let d = mem.saved_draft("f1").unwrap();
    assert_eq!(d.steps.iter().map(|s| s.title()).collect::<Vec<_>>(), vec!["Read the calendar", "Zip them", "Ask before sending", "Send the mail"]);
    assert_eq!((d.steps[1].id.as_str(), d.steps[1].kind.as_str()), ("cli1", "cli"));
    assert_eq!(h.app.edit_step(), Some("cli1"), "the new step is the chosen one");
    key(&mut h, 'a');
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Enter);
    press(&mut h, UiKey::Enter);
    assert!(mem.saved_draft("f1").unwrap().steps.iter().all(|s| s.id != "cli2") && h.app.edit_dirty());
    key(&mut h, 's');
    assert!(mem.saved_draft("f1").unwrap().steps.iter().any(|s| s.id == "cli2"), "a second one of the kind gets the next free id");
}

#[test]
fn a_step_is_deleted_and_the_cursor_stays_on_a_row() {
    let mem = MemFlows::demo();
    let mut h = editor(&mem, 800, 480);
    press(&mut h, UiKey::Down);
    tap(&mut h, "Delete step");
    assert!(h.app.edit_dirty());
    assert_eq!(h.app.edit_step(), Some("c"));
    key(&mut h, 's');
    assert_eq!(titles(&mem, "f1"), vec!["Read the calendar", "Send the mail"]);
    key(&mut h, 'd');
    key(&mut h, 'd');
    assert!(h.record().texts().iter().any(|t| t.contains("No steps yet")));
    key(&mut h, 'd');
    assert!(h.app.edit_dirty());
}

#[test]
fn steps_move_up_and_down_and_the_ends_have_no_button_that_would_do_nothing() {
    let mem = MemFlows::demo();
    let mut h = editor(&mem, 800, 480);
    tap(&mut h, "Move down");
    assert_eq!(h.app.edit_step(), Some("a"), "the moved step stays chosen");
    let l = h.record();
    assert!(has_control(&l, "Move up") && has_control(&l, "Move down"));
    key(&mut h, 'j');
    assert!(!has_control(&h.record(), "Move down"), "last row");
    key(&mut h, 'k');
    key(&mut h, 'k');
    assert!(!has_control(&h.record(), "Move up"), "first row");
    key(&mut h, 's');
    assert_eq!(titles(&mem, "f1"), vec!["Read the calendar", "Ask before sending", "Send the mail"]);
    key(&mut h, 'j');
    key(&mut h, 's');
    assert_eq!(titles(&mem, "f1"), vec!["Ask before sending", "Read the calendar", "Send the mail"]);
}

#[test]
fn undo_and_redo_walk_the_changes_and_a_new_change_forgets_the_redo() {
    let mem = MemFlows::demo();
    let mut h = editor(&mem, 800, 480);
    key(&mut h, 'd');
    key(&mut h, 'd');
    assert_eq!(h.app.edit_step(), Some("c"));
    key(&mut h, 'u');
    key(&mut h, 'u');
    assert!(!h.app.edit_dirty(), "both deletions are taken back: the draft is the saved one");
    assert!(!has_control(&h.record(), "Undo") && has_control(&h.record(), "Redo"));
    key(&mut h, 'r');
    assert!(h.app.edit_dirty());
    key(&mut h, 'd');
    assert!(!has_control(&h.record(), "Redo"), "a new change forgets what could be redone");
    tap(&mut h, "Undo");
    tap(&mut h, "Undo");
    assert!(!h.app.edit_dirty());
    key(&mut h, 'u');
    key(&mut h, 'r');
    key(&mut h, 'r');
    key(&mut h, 'r');
}

#[test]
fn a_flow_that_branches_adds_at_the_end_and_its_steps_move_in_the_order_only_see_meta_edit_tests() {
    let mem = MemFlows::demo();
    let mut d = mem.saved_draft("f1").unwrap();
    d.branching = true;
    mem.set_draft(d);
    let mut h = editor(&mem, 800, 480);
    // F-SDK-8404: moving a step is allowed now (the order of the list only; the arrows stay by id): the test of that is meta_edit_tests
    assert!(has_control(&h.record(), "Move down"));
    key(&mut h, 'a');
    press(&mut h, UiKey::Enter);
    press(&mut h, UiKey::Enter);
    key(&mut h, 's');
    assert_eq!(mem.saved_draft("f1").unwrap().steps.last().unwrap().id, "http1");
}

// ---- save, publish, leave

#[test]
fn publishing_asks_first_saves_the_changes_then_publishes_and_the_list_shows_the_version() {
    let mem = MemFlows::demo();
    let mut h = editor(&mem, 800, 480);
    key(&mut h, 'd');
    key(&mut h, 'p');
    assert!(h.app.asking());
    let l = h.record();
    assert!(has_text(&l, "Publish this flow?") && has_text(&l, "Version 4 of Morning report") && has_text(&l, "saved first"), "{:?}", l.texts());
    assert!(calls_of(&mem, "publish").is_empty() && calls_of(&mem, "save_draft").is_empty());
    press(&mut h, UiKey::Esc);
    assert!(!h.app.asking() && calls_of(&mem, "publish").is_empty(), "No changes nothing");
    key(&mut h, 'p');
    tap_last(&mut h, "Publish");
    assert_eq!(calls_of(&mem, "save_draft").len(), 1);
    assert_eq!(calls_of(&mem, "publish"), vec!["f1".to_string()]);
    assert!(h.app.edit_notice().contains("version 4") && !h.app.edit_dirty());
    assert!(mem.audit().iter().any(|a| a.0 == "flows.tile.publish" && a.1 == "f1 v4"));
    press(&mut h, UiKey::Esc);
    assert_eq!(h.app.editing(), None);
    assert!(has_text(&h.record(), "v4 · 2 steps"), "the list was read again");
}

#[test]
fn a_flow_with_no_steps_is_not_published_and_the_port_can_refuse_in_words() {
    let mem = MemFlows::demo();
    let mut h = editor(&mem, 800, 480);
    for _ in 0..3 {
        key(&mut h, 'd');
    }
    key(&mut h, 'p');
    assert!(!h.app.asking() && h.app.edit_error().contains("Add a step"));
    key(&mut h, 'u');
    mem.fail_next("the disk is full");
    key(&mut h, 's');
    assert_eq!(h.app.edit_error(), "the disk is full");
    assert!(h.app.edit_dirty(), "a failed save keeps the changes");
    key(&mut h, 's');
    assert!(!h.app.edit_dirty());
    key(&mut h, 'p');
    mem.fail_next("another version is being made");
    tap_last(&mut h, "Publish");
    assert_eq!(h.app.edit_error(), "another version is being made");
}

#[test]
fn leaving_with_changes_asks_and_leaving_clean_does_not() {
    let mem = MemFlows::demo();
    let mut h = editor(&mem, 800, 480);
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay);
    assert_eq!(h.app.editing(), None, "nothing changed: Esc leaves at once");
    key(&mut h, 'e');
    key(&mut h, 'd');
    tap(&mut h, "Back");
    assert!(h.app.asking() && has_text(&h.record(), "Leave without saving?"));
    press(&mut h, UiKey::Esc);
    assert_eq!(h.app.editing(), Some("f1"), "No stays");
    assert!(h.app.edit_dirty());
    tap(&mut h, "Back");
    tap_last(&mut h, "Leave");
    assert_eq!(h.app.editing(), None);
    assert_eq!(mem.saved_draft("f1").unwrap().steps.len(), 3, "the draft was never written");
    key(&mut h, 'e');
    assert!(!h.app.edit_dirty(), "a new editor starts from the saved draft");
}

#[test]
fn no_call_reaches_the_port_except_the_five_of_the_editor() {
    let mem = MemFlows::demo();
    let mut h = editor(&mem, 800, 480);
    key(&mut h, 'd');
    key(&mut h, 's');
    key(&mut h, 'p');
    tap_last(&mut h, "Publish");
    let used: std::collections::BTreeSet<String> = mem.calls().into_iter().map(|c| c.0).collect();
    for m in &used {
        assert!(["flows", "runs", "draft", "kinds", "save_draft", "publish", "agent_changes"].contains(&m.as_str()), "{m}");
    }
}

// ---- the sizes, the source, the golden frames

#[test]
fn every_control_is_named_inside_the_pane_and_big_enough_at_every_size_and_text_size_on_every_editor_screen() {
    for (_, w, hh) in SIZES {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                for screen in ["steps", "changed", "form", "add", "publish", "leave", "error", "empty"] {
                    let mem = MemFlows::demo();
                    let mut h = editor(&mem, w, hh);
                    match screen {
                        "changed" => {
                            key(&mut h, 'j');
                        }
                        "form" => {
                            press(&mut h, UiKey::Right);
                            press(&mut h, UiKey::Enter);
                        }
                        "add" => {
                            key(&mut h, 'a');
                        }
                        "publish" => {
                            key(&mut h, 'p');
                        }
                        "leave" => {
                            key(&mut h, 'd');
                            key(&mut h, 'k');
                            press(&mut h, UiKey::Esc);
                        }
                        "error" => {
                            mem.fail_next("the service did not answer, so this sentence is long enough to need two lines on a phone");
                            key(&mut h, 'd');
                            key(&mut h, 's');
                        }
                        "empty" => {
                            for _ in 0..3 {
                                key(&mut h, 'd');
                            }
                        }
                        _ => {}
                    }
                    h.touch = touch;
                    h.text_scale = scale;
                    let l = h.record();
                    for n in l.a11y() {
                        assert!(!n.name.is_empty(), "a control has no name at {screen} {w}x{hh}, text x{scale}");
                        assert!(n.rect.x >= -0.5 && n.rect.y >= -0.5 && n.rect.x + n.rect.w <= w as f32 + 0.5 && n.rect.y + n.rect.h <= hh as f32 + 0.5, "`{}` leaves the pane at {screen} {w}x{hh}, text x{scale}: {:?}", n.name, n.rect);
                        if touch && matches!(n.role, Role::Button | Role::ListItem | Role::Field | Role::Tab) {
                            assert!(n.rect.h >= 44.0 - 0.5, "`{}` is {} high on touch at {screen} {w}x{hh}, text x{scale}", n.name, n.rect.h);
                        }
                    }
                    if scale == 1.0 && matches!(screen, "steps" | "changed") {
                        assert!(l.a11y().iter().any(|n| n.name == "Back"), "{screen} {w}x{hh}: Back is never left out");
                    }
                }
            }
        }
    }
}

#[test]
fn the_editor_source_keeps_the_sdk_rules() {
    let code = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/editor.rs")).unwrap();
    let bad = iyakki_ui_sdk::lint::style_literals(&code);
    assert!(bad.is_empty(), "src/editor.rs has styling numbers:\n{}", bad.join("\n"));
    for bad in ["rgb(", "rgba(", "std::fs", "std::net", "std::process", "iyakki_uikit", "iyakki_agent", "iyakki_shell", "iyakki_tile", "\"/proc", "\"/sys", "\"/dev"] {
        assert!(!code.contains(bad), "src/editor.rs contains `{bad}`");
    }
}

fn golden(dir: &Path, kind: &str, name: &str, got: &str) {
    let file = dir.join(format!("{kind}-{name}.txt"));
    if std::env::var("IYAKKI_GOLDEN_WRITE").is_ok_and(|v| v == "1") {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(&file, got).unwrap();
        return;
    }
    let Ok(want) = std::fs::read_to_string(&file) else {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(&file, got).unwrap();
        eprintln!("wrote {}: read it and commit it", file.display());
        return;
    };
    assert_eq!(got, want, "the {kind} {name} frame changed; if you meant it, delete the file and run the tests once, then read the diff");
}

#[test]
fn the_editor_frames_match_their_golden_files() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for (name, w, hh) in SIZES {
        let mem = MemFlows::demo();
        let mut h = editor(&mem, w, hh);
        golden(&dir, "edit", name, &h.record().to_text());
        key(&mut h, 'j');
        key(&mut h, 'p');
        golden(&dir, "edit-publish", name, &h.record().to_text());
    }
}

#[test]
fn the_material_skins_draw_the_editor_from_their_own_tokens() {
    use iyakki_ui_sdk::skins::{shipped, MATERIAL_FLAVOURS};
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for key_name in ["material-light", "material-dark"] {
        assert!(MATERIAL_FLAVOURS.contains(&key_name));
        let look = shipped().into_iter().find(|(k, _)| k == key_name).unwrap().1.unwrap_or_else(|p| panic!("{p:?}")).look;
        let mem = MemFlows::demo();
        let mut h = host_look(&mem, look, 800, 480);
        key(&mut h, 'e');
        key(&mut h, 'j');
        let l = h.record();
        golden(&dir, &format!("edit-{key_name}"), "800x480", &l.to_text());
        key(&mut h, 'p');
        golden(&dir, &format!("edit-publish-{key_name}"), "800x480", &h.record().to_text());
        let classic = {
            let mut c = host(&mem, 800, 480);
            key(&mut c, 'e');
            key(&mut c, 'j');
            c.record()
        };
        assert_ne!(classic.to_text(), l.to_text(), "{key_name}: the skin changes how the screen is drawn");
        assert!(has_control(&l, "Save") && has_control(&l, "Back"), "{key_name}");
    }
}

// ---- scrolling

fn long_draft(steps: usize, props: usize) -> FlowDraft {
    FlowDraft {
        id: "f1".into(),
        name: "Long flow".into(),
        steps: (0..steps).map(|i| EditStep::new(&format!("s{i}"), "cli", &format!("step number {i:02}"), (0..props).map(|p| Prop::new(&format!("setting{p:02}"), &format!("value {p}"), PropKind::Text)).collect())).collect(),
        branching: false,
        version: 1,
        edges: vec![],
        graph_edited: false,
        meta: Default::default(),
    }
}

#[test]
fn the_steps_and_the_settings_scroll_by_wheel_trackpad_and_keys_and_nothing_is_cut_off_silently() {
    use iyakki_ui_sdk::scrolltest::{area_of_prefix, check, Probe};
    let mem = MemFlows::demo();
    mem.set_draft(long_draft(60, 40));
    let mut h = editor(&mem, 800, 480);
    let l = h.record();
    let rows = area_of_prefix(&l, "step number").expect("the step list shows rows");
    let s = check(&mut h, &Probe::new("the steps", rows).with_keys()).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
    let mut h = editor(&mem, 800, 480);
    let l = h.record();
    let rows = area_of_prefix(&l, "setting").expect("the settings list shows rows");
    let s = check(&mut h, &Probe::new("the settings", rows)).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
    // all 60 steps are reachable by the keys: the cursor can reach the last one
    let mut h = editor(&mem, 800, 480);
    for _ in 0..70 {
        press(&mut h, UiKey::Down);
    }
    assert_eq!(h.app.edit_step(), Some("s59"));
    assert!(has_text(&h.record(), "step number 59"));
}

#[test]
fn a_draft_over_the_limits_is_refused_in_words_and_not_cut() {
    let mem = MemFlows::demo();
    mem.set_draft(long_draft(260, 3));
    let mut h = host(&mem, 800, 480);
    key(&mut h, 'e');
    assert_eq!(h.app.editing(), None);
    assert!(h.app.error().contains("260 steps") && h.app.error().contains("older FLOWS screen"), "{}", h.app.error());
    mem.set_draft(long_draft(3, 60));
    key(&mut h, 'e');
    assert!(h.app.error().contains("60 settings"), "{}", h.app.error());
    mem.set_draft(long_draft(200, 40));
    key(&mut h, 'e');
    assert_eq!(h.app.editing(), Some("f1"), "exactly the limit opens");
}
