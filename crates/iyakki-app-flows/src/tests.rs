//! The behaviour tests of FLOWS as an SDK app, slice 1 (the lists and one run's page). What they cover: the flow list and the run list, starting a run
//! (published and draft), the run page (header, banner, steps, the four tabs of a step, the whole run), the changes (stop, retry, skip, run from here,
//! approve, reject) with the asks of the three that destroy or redo work, the keys of the old tile, refusals said in words, every control named inside
//! the pane and big enough at three sizes and text 1x and 3x, the source rules, golden frames at three sizes and two Material skins, and the shared
//! scroll harness over the lists and the lines of a step. The old tile's own tests of the editor, the board and the rest are not ported yet (slices 2
//! and 3); the comparison with the old tile is in docs/development/SDK-MIGRATION-FLOWS-NOTES.md.

use std::path::Path;

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::Role;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Phase, UiEvent, UiKey};
use iyakki_ui_sdk::flows::{FlowRow, MemFlows, RunPage, RunRow, RunStatus, StepDetail, StepRow, StepState};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;

use super::{FlowsApp, HELP, HINT, ID};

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

/// Tap the LAST control of that name: a dialog is drawn over the page, so its button is the last one (the page has a button of the same name under it).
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

fn has_text(l: &DisplayList, part: &str) -> bool {
    l.texts().iter().any(|t| t.contains(part))
}

fn has_control(l: &DisplayList, name: &str) -> bool {
    l.a11y().iter().any(|n| n.name == name)
}

fn calls_of(mem: &MemFlows, method: &str) -> Vec<String> {
    mem.calls().into_iter().filter(|c| c.0 == method).map(|c| c.1).collect()
}

/// The demo account with the failed run (run2) opened and its failing step chosen.
fn failed_step(mem: &MemFlows, w: u32, hh: u32) -> Host<FlowsApp> {
    let mut h = host(mem, w, hh);
    tap(&mut h, "Runs");
    tap(&mut h, "run2 · Morning report");
    tap(&mut h, "Ask before sending");
    h
}

/// The demo account with the waiting run (run1) opened and its waiting step chosen.
fn waiting_step(mem: &MemFlows, w: u32, hh: u32) -> Host<FlowsApp> {
    let mut h = host(mem, w, hh);
    tap(&mut h, "Runs");
    tap(&mut h, "run1 · Morning report");
    tap(&mut h, "Ask before sending");
    h
}

// ---- the lists

#[test]
fn the_flows_tab_lists_the_flows_and_the_runs_tab_lists_the_runs() {
    let mem = MemFlows::demo();
    let mut h = host(&mem, 1280, 720);
    let l = h.record();
    for want in ["FLOWS", "Morning report", "Backup the notes", "v3 · 3 steps · 1 trigger"] {
        assert!(l.texts().contains(&want) || has_control(&l, want), "{want} in {:?}", l.texts());
    }
    assert!(has_control(&l, "Run") && has_control(&l, "Run draft") && has_control(&l, "Refresh"));
    tap(&mut h, "Runs");
    let l = h.record();
    let rows: Vec<String> = l.a11y().into_iter().filter(|n| n.role == Role::ListItem).map(|n| n.name).collect();
    assert_eq!(rows, vec!["run1 · Morning report", "run2 · Morning report", "run3 · Backup the notes"]);
    assert!(has_text(&l, "needs you") && has_text(&l, "failed") && has_text(&l, "succeeded"));
    assert!(!has_control(&l, "Run draft"), "the Run buttons belong to the flows tab");
}

#[test]
fn an_empty_account_and_a_port_that_does_not_answer_say_so_in_words() {
    let mem = MemFlows::new();
    let mut h = host(&mem, 800, 480);
    assert!(has_text(&h.record(), "No flows yet."));
    tap(&mut h, "Runs");
    assert!(has_text(&h.record(), "No runs yet."));
    let mut e = Host::new(FlowsApp::empty(), Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    assert!(has_text(&e.record(), "The flows are not available now."));
}

#[test]
fn enter_on_a_flow_shows_its_runs_and_all_runs_and_esc_come_back() {
    let mem = MemFlows::demo();
    let mut h = host(&mem, 1280, 720);
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.tab(), "Runs");
    assert_eq!(calls_of(&mem, "runs").last().map(String::as_str), Some("f2"));
    let l = h.record();
    assert!(has_control(&l, "run3") && !has_control(&l, "run1"), "only that flow's runs, named by id: {:?}", l.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>());
    tap(&mut h, "All runs");
    assert_eq!(h.app.runs().len(), 3);
    press(&mut h, UiKey::Down);
    // Esc with a flow filter clears it, then leaves
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
}

// ---- starting a run

#[test]
fn run_starts_the_chosen_flows_published_version_and_opens_the_run() {
    let mem = MemFlows::demo();
    let mut h = host(&mem, 1280, 720);
    tap(&mut h, "Run");
    assert_eq!(calls_of(&mem, "start"), vec!["f1 published"]);
    assert_eq!(h.app.open_run(), Some("new1"));
    assert_eq!(mem.audit(), vec![("flows.tile.start".to_string(), "f1 new1".to_string())]);
    assert!(has_text(&h.record(), "running"));
}

#[test]
fn run_draft_asks_for_the_draft_and_a_refusal_is_said_and_nothing_opens() {
    let mem = MemFlows::demo();
    let mut h = host(&mem, 800, 480);
    press(&mut h, UiKey::Down);
    tap(&mut h, "Run draft");
    assert_eq!(calls_of(&mem, "start"), vec!["f2 draft"]);
    let mem2 = MemFlows::demo();
    let mut h2 = host(&mem2, 800, 480);
    mem2.fail_next("your account may not start flows");
    tap(&mut h2, "Run");
    assert!(h2.app.open_run().is_none());
    assert!(has_text(&h2.record(), "your account may not start flows"));
}

// ---- the run page

#[test]
fn a_run_page_shows_its_header_banner_and_steps_and_back_returns() {
    let mem = MemFlows::demo();
    let mut h = host(&mem, 1280, 720);
    tap(&mut h, "Runs");
    tap(&mut h, "run1 · Morning report");
    let l = h.record();
    assert_eq!(h.app.open_run(), Some("run1"));
    for want in ["Morning report · run1", "needs you", "Waiting for you. Sending the mail needs your answer.", "Whole run (choose a step)"] {
        assert!(has_text(&l, want), "{want} in {:?}", l.texts());
    }
    for step in ["Read the calendar", "Ask before sending", "Send the mail"] {
        assert!(has_control(&l, step), "{step}");
    }
    assert!(has_control(&l, "Back") && has_control(&l, "Stop run") && has_control(&l, "Refresh"));
    assert!(!has_control(&l, "Approve") && !has_control(&l, "Retry"), "no step is chosen yet");
    tap(&mut h, "Back");
    assert!(h.app.open_run().is_none());
}

#[test]
fn choosing_a_step_shows_its_four_tabs_and_choosing_it_again_shows_the_whole_run() {
    let mem = MemFlows::demo();
    let mut h = host(&mem, 1280, 720);
    tap(&mut h, "Runs");
    tap(&mut h, "run1 · Morning report");
    assert!(has_text(&h.record(), "Whole run (choose a step)"));
    tap(&mut h, "Read the calendar");
    assert_eq!(h.app.step(), Some("a"));
    let l = h.record();
    assert!(has_text(&l, "Read the calendar · done") && has_text(&l, "\"events\": 3"), "{:?}", l.texts());
    tap(&mut h, "Input");
    assert!(has_text(&h.record(), "(nothing)"));
    tap(&mut h, "Log");
    assert!(has_text(&h.record(), "read 3 events"));
    tap(&mut h, "Attempts");
    assert!(has_text(&h.record(), "attempt 1 of 1"));
    tap(&mut h, "Read the calendar");
    assert_eq!(h.app.step(), None);
    assert!(has_text(&h.record(), "Whole run (choose a step)"));
    assert_eq!(calls_of(&mem, "detail").last().map(String::as_str), Some("run1 -"));
}

#[test]
fn the_open_run_is_read_again_every_two_seconds_of_the_hosts_clock_and_not_before() {
    let mem = MemFlows::demo();
    let mut h = host(&mem, 800, 480);
    tap(&mut h, "Runs");
    tap(&mut h, "run1 · Morning report");
    let n = calls_of(&mem, "run").len();
    h.tick(1500);
    assert_eq!(calls_of(&mem, "run").len(), n, "not before two seconds");
    h.tick(2100);
    assert_eq!(calls_of(&mem, "run").len(), n + 1);
}

// ---- the changes

#[test]
fn approve_and_reject_answer_a_waiting_step_and_the_keys_y_and_n_do_the_same() {
    let mem = MemFlows::demo();
    let mut h = waiting_step(&mem, 1280, 720);
    let l = h.record();
    assert!(has_control(&l, "Approve") && has_control(&l, "Reject") && !has_control(&l, "Retry"));
    tap(&mut h, "Approve");
    assert_eq!(calls_of(&mem, "decide"), vec!["run1 b approve"]);
    assert!(!has_control(&h.record(), "Approve"), "answered once");
    let mem2 = MemFlows::demo();
    let mut h2 = waiting_step(&mem2, 1280, 720);
    key(&mut h2, 'n');
    assert_eq!(calls_of(&mem2, "decide"), vec!["run1 b reject"]);
    let mem3 = MemFlows::demo();
    let mut h3 = waiting_step(&mem3, 1280, 720);
    key(&mut h3, 'y');
    assert_eq!(calls_of(&mem3, "decide"), vec!["run1 b approve"]);
}

#[test]
fn retry_goes_straight_through_and_a_refusal_is_said_in_words() {
    let mem = MemFlows::demo();
    let mut h = failed_step(&mem, 1280, 720);
    assert!(has_control(&h.record(), "Retry"));
    mem.fail_next("that step is busy");
    tap(&mut h, "Retry");
    assert!(has_text(&h.record(), "that step is busy"));
    tap(&mut h, "Retry");
    assert_eq!(calls_of(&mem, "retry"), vec!["run2 b", "run2 b"]);
    assert!(!has_text(&h.record(), "that step is busy"), "a call that worked clears the line");
}

#[test]
fn stop_skip_and_run_from_here_ask_first_and_only_a_yes_changes_anything() {
    let mem = MemFlows::demo();
    let mut h = failed_step(&mem, 1280, 720);
    for (button, method) in [("Skip", "skip"), ("Run from here", "rerun_from")] {
        tap(&mut h, button);
        assert!(h.app.asking(), "{button} asks");
        assert!(calls_of(&mem, method).is_empty(), "nothing yet");
        press(&mut h, UiKey::Esc);
        assert!(!h.app.asking() && calls_of(&mem, method).is_empty(), "No changes nothing");
    }
    tap(&mut h, "Skip");
    tap_last(&mut h, "Skip");
    assert_eq!(calls_of(&mem, "skip"), vec!["run2 b"], "the dialog's button is named like the button under it");
    // Stop: asked, then done; the run is over afterwards
    let mem = MemFlows::demo();
    let mut h = waiting_step(&mem, 1280, 720);
    tap(&mut h, "Stop run");
    assert!(h.app.asking() && calls_of(&mem, "cancel").is_empty());
    tap_last(&mut h, "Stop run");
    assert_eq!(calls_of(&mem, "cancel"), vec!["run1"]);
    assert_eq!(h.app.page().map(|p| p.status), Some(RunStatus::Cancelled));
    assert!(has_control(&h.record(), "Run again") && !has_control(&h.record(), "Stop run"));
}

#[test]
fn run_again_starts_a_new_run_of_the_same_flow_and_the_key_a_does_the_same() {
    let mem = MemFlows::demo();
    let mut h = host(&mem, 800, 480);
    tap(&mut h, "Runs");
    tap(&mut h, "run3 · Backup the notes");
    assert!(!has_control(&h.record(), "Stop run"), "a finished run is not stopped");
    tap(&mut h, "Run again");
    assert_eq!(calls_of(&mem, "start"), vec!["f2 published"]);
    assert_eq!(h.app.open_run(), Some("new1"));
    let mem = MemFlows::demo();
    let mut h = host(&mem, 800, 480);
    tap(&mut h, "Runs");
    tap(&mut h, "run3 · Backup the notes");
    key(&mut h, 'a');
    assert_eq!(calls_of(&mem, "start"), vec!["f2 published"]);
}

#[test]
fn the_old_tiles_keys_on_a_run_are_the_same_functions_as_its_buttons() {
    let mem = MemFlows::demo();
    let mut h = failed_step(&mem, 1280, 720);
    key(&mut h, 's');
    assert!(h.app.asking());
    press(&mut h, UiKey::Esc);
    key(&mut h, 'R');
    assert!(h.app.asking());
    press(&mut h, UiKey::Esc);
    key(&mut h, 'c');
    assert!(!h.app.asking(), "the run is over: nothing to stop");
    key(&mut h, 'r');
    assert_eq!(calls_of(&mem, "retry"), vec!["run2 b"]);
    key(&mut h, 'c');
    assert!(h.app.asking(), "the retried run goes on: stop asks");
    press(&mut h, UiKey::Esc);
    assert!(h.app.open_run().is_some(), "Esc answers the question, it does not leave the run");
    press(&mut h, UiKey::Esc);
    assert!(h.app.open_run().is_none(), "Esc leaves the run");
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
}

#[test]
fn a_key_that_does_not_fit_the_step_does_nothing() {
    let mem = MemFlows::demo();
    let mut h = host(&mem, 1280, 720);
    tap(&mut h, "Runs");
    tap(&mut h, "run1 · Morning report");
    for c in ['r', 's', 'R', 'y', 'n'] {
        key(&mut h, c);
    }
    assert!(mem.calls().iter().all(|c| !matches!(c.0.as_str(), "retry" | "skip" | "rerun_from" | "decide")), "no step is chosen: {:?}", mem.calls());
}

// ---- limits and accessibility

#[test]
fn what_is_read_is_cut_to_the_limits() {
    let mem = MemFlows::new();
    mem.set_flows((0..300).map(|i| FlowRow::new(&format!("f{i}"), &format!("flow {i}"), "", true)).collect());
    mem.set_runs((0..300).map(|i| RunRow::new(&format!("r{i}"), "f1", "flow", RunStatus::Succeeded, "1m ago")).collect());
    let h = host(&mem, 1280, 720);
    assert_eq!(h.app.flows().len(), 200);
    assert_eq!(h.app.runs().len(), 100);
    let mem = MemFlows::new();
    mem.set_runs(vec![RunRow::new("r0", "f1", "flow", RunStatus::Running, "now")]);
    let mut p = RunPage::new("r0", "flow", RunStatus::Running, (0..400).map(|i| StepRow::new(&format!("s{i}"), "step", StepState::Done)).collect());
    p.progress = "x".into();
    mem.set_page(p);
    mem.set_detail("r0", None, StepDetail { output: (0..900).map(|i| format!("line {i}")).collect(), ..Default::default() });
    let mut h = host(&mem, 1280, 720);
    tap(&mut h, "Runs");
    h.event(&UiEvent::Key(UiKey::Enter));
    assert_eq!(h.app.page().map(|p| p.steps.len()), Some(200));
}

#[test]
fn every_control_is_named_inside_the_pane_and_big_enough_at_every_size_and_text_size_on_every_screen() {
    for (_, w, hh) in SIZES {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                for screen in ["flows", "runs", "failed", "waiting", "dialog", "error"] {
                    let mem = MemFlows::demo();
                    let mut h = match screen {
                        "failed" => failed_step(&mem, w, hh),
                        "waiting" => waiting_step(&mem, w, hh),
                        "dialog" => {
                            let mut x = failed_step(&mem, w, hh);
                            key(&mut x, 'R');
                            x
                        }
                        "error" => {
                            mem.fail_next("the service did not answer, so this sentence is long enough to need two lines on a phone");
                            host(&mem, w, hh)
                        }
                        "runs" => {
                            let mut x = host(&mem, w, hh);
                            tap(&mut x, "Runs");
                            x
                        }
                        _ => host(&mem, w, hh),
                    };
                    h.touch = touch;
                    h.text_scale = scale;
                    let l = h.record();
                    let nodes = l.a11y();
                    for n in &nodes {
                        assert!(!n.name.is_empty(), "a control has no name at {screen} {w}x{hh}, text x{scale}");
                        assert!(n.rect.x >= -0.5 && n.rect.y >= -0.5 && n.rect.x + n.rect.w <= w as f32 + 0.5 && n.rect.y + n.rect.h <= hh as f32 + 0.5, "`{}` leaves the pane at {screen} {w}x{hh}, text x{scale}: {:?}", n.name, n.rect);
                        if touch && matches!(n.role, Role::Button | Role::ListItem | Role::Field | Role::Tab) {
                            assert!(n.rect.h >= 44.0 - 0.5, "`{}` is {} high on touch at {screen} {w}x{hh}, text x{scale}", n.name, n.rect.h);
                        }
                    }
                    if scale == 1.0 && screen == "failed" {
                        assert!(nodes.iter().any(|n| n.name == "Back"), "{screen} {w}x{hh}: Back is never left out");
                    }
                }
            }
        }
    }
}

#[test]
fn id_title_hint_and_help_are_the_apps_own_words() {
    let a = FlowsApp::new(Box::new(MemFlows::new()));
    assert_eq!((a.id(), a.title().as_str(), a.hint().as_str()), ("flows", "Flows", HINT));
    assert_eq!(a.help().len(), HELP.len());
    assert!(!a.wants_keyboard() && a.dock_status().is_none() && !a.wants_hover());
}

// ---- source rules and golden frames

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
    for bad in ["rgb(", "rgba(", "std::fs", "std::net", "std::process", "iyakki_uikit", "iyakki_agent", "iyakki_shell", "iyakki_tile", "\"/proc", "\"/sys", "\"/dev"] {
        assert!(!code.contains(bad), "src/lib.rs contains `{bad}`: colours come from cx.colors(), the machine only through a port");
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
    assert!(manifest.contains(&format!("id = \"{ID}\"")) && manifest.contains("ports = [\"flows\", \"assistant\", \"dock\"]"));
    assert!(manifest.contains("tile_caps = [\"flows\", \"assistant\", \"dock\"]") && super::TILE_CAPS == ["flows", "assistant", "dock"], "app.toml and TILE_CAPS name the same capabilities");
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

#[test]
fn the_frames_match_their_golden_files() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for (name, w, hh) in SIZES {
        let mem = MemFlows::demo();
        golden(&dir, "flows", name, &host(&mem, w, hh).record().to_text());
        let mut r = host(&mem, w, hh);
        tap(&mut r, "Runs");
        golden(&dir, "runs", name, &r.record().to_text());
        golden(&dir, "run-waiting", name, &waiting_step(&mem, w, hh).record().to_text());
        golden(&dir, "run-failed", name, &failed_step(&mem, w, hh).record().to_text());
    }
}

#[test]
fn the_material_skins_draw_the_same_screens_from_their_own_tokens() {
    use iyakki_ui_sdk::skins::{shipped, MATERIAL_FLAVOURS};
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for key_name in ["material-light", "material-dark"] {
        assert!(MATERIAL_FLAVOURS.contains(&key_name));
        let look = shipped().into_iter().find(|(k, _)| k == key_name).unwrap().1.unwrap_or_else(|p| panic!("{p:?}")).look;
        let mem = MemFlows::demo();
        let mut h = host_look(&mem, look.clone(), 800, 480);
        let home = h.record();
        golden(&dir, &format!("flows-{key_name}"), "800x480", &home.to_text());
        tap(&mut h, "Runs");
        tap(&mut h, "run2 · Morning report");
        tap(&mut h, "Ask before sending");
        let run = h.record();
        golden(&dir, &format!("run-failed-{key_name}"), "800x480", &run.to_text());
        key(&mut h, 'R');
        golden(&dir, &format!("run-dialog-{key_name}"), "800x480", &h.record().to_text());
        let classic = host(&mem, 800, 480).record();
        assert_ne!(classic.to_text(), home.to_text(), "{key_name}: the skin changes how the screen is drawn");
        assert!(has_control(&run, "Retry") && has_control(&run, "Back"), "{key_name}");
    }
}

// ---- the shared scroll harness: the lists and the lines of a step

#[test]
fn the_flow_list_the_run_list_and_the_lines_of_a_step_scroll_by_wheel_trackpad_and_keys() {
    use iyakki_ui_sdk::scrolltest::{area_of_prefix, check, Probe};
    let mem = MemFlows::new();
    mem.set_flows((0..40).map(|i| FlowRow::new(&format!("f{i}"), &format!("flow number {i:02}"), "v1", true)).collect());
    mem.set_runs((0..40).map(|i| RunRow::new(&format!("r{i:02}"), "f0", "flow", RunStatus::Succeeded, "1m ago")).collect());
    let mut h = host(&mem, 800, 480);
    let l = h.record();
    let rows = area_of_prefix(&l, "flow number").expect("the flow list shows rows");
    let s = check(&mut h, &Probe::new("the flow list", rows).with_keys()).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
    tap(&mut h, "Runs");
    let l = h.record();
    let rows = area_of_prefix(&l, "r").expect("the run list shows rows");
    let s = check(&mut h, &Probe::new("the run list", rows).with_keys()).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
    // the lines of a step
    mem.set_page(RunPage::new("r00", "flow", RunStatus::Succeeded, vec![StepRow::new("a", "Only step", StepState::Done)]));
    mem.set_detail("r00", None, StepDetail { output: (0..80).map(|i| format!("output line {i:02} {}", "word ".repeat(10))).collect(), ..Default::default() });
    tap(&mut h, "r00 · flow");
    let l = h.record();
    let lines = area_of_prefix(&l, "output line").expect("the lines show");
    let s = check(&mut h, &Probe::new("the lines of a run", lines)).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
}

// ---- the assistant's tools for the run page's three changes

#[test]
fn the_three_step_tools_ask_every_time() {
    let t: Vec<(String, bool)> = super::tool_specs().into_iter().map(|t| (t.name, t.ask)).collect();
    assert_eq!(t, vec![("flows_step_retry".to_string(), true), ("flows_step_skip".to_string(), true), ("flows_step_rerun_from".to_string(), true)]);
}

#[test]
fn the_step_tools_call_the_same_port_functions_as_the_buttons_and_the_open_page_follows() {
    let mem = MemFlows::demo();
    let mut h = failed_step(&mem, 1280, 720);
    assert_eq!(h.app.run_tool("flows_step_retry", r#"{"run":"run2","step":"b"}"#).unwrap(), "Step b of run run2 is retried.");
    assert_eq!(calls_of(&mem, "retry"), vec!["run2 b"]);
    assert_eq!(h.app.page().map(|p| p.status), Some(RunStatus::Running), "the open run page was read again");
    assert!(h.app.run_tool("flows_step_skip", r#"{"run":"run2","step":"b"}"#).unwrap().contains("skipped"));
    assert_eq!(calls_of(&mem, "skip"), vec!["run2 b"]);
    assert!(h.app.run_tool("flows_step_rerun_from", r#"{"run":"run2","step":"b"}"#).unwrap().contains("run again"));
    assert_eq!(calls_of(&mem, "rerun_from"), vec!["run2 b"]);
}

#[test]
fn a_step_tool_without_ids_an_unknown_tool_and_a_refusal_of_the_port_answer_in_words() {
    let mem = MemFlows::demo();
    let mut h = host(&mem, 800, 480);
    assert!(h.app.run_tool("flows_step_retry", r#"{"step":"b"}"#).unwrap_err().contains("run's id"));
    assert!(h.app.run_tool("flows_step_retry", r#"{"run":"run2"}"#).unwrap_err().contains("step's id"));
    assert!(h.app.run_tool("flows_other", "{}").unwrap_err().contains("no tool"));
    mem.fail_next("that step is busy");
    assert_eq!(h.app.run_tool("flows_step_retry", r#"{"run":"run2","step":"b"}"#).unwrap_err(), "that step is busy");
}


/// F-SDK-7495: the second keyboard-walk key (F6, Ctrl+Tab) reaches every button and tab of the first frame, Shift goes back, Enter uses the one the ring
/// is on and Esc takes it away (that the app is never told the key is the SDK host test `second_walk_tests`).
#[test]
fn the_second_walk_key_reaches_every_button_and_esc_takes_the_ring_away() {
    iyakki_ui_sdk::walktest::assert_second_key_walk(&mut host(&MemFlows::default(), 1000, 700));
}
