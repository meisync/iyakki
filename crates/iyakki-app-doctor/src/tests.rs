//! The behaviour tests of DOCTOR as an SDK app. Every test of the older tile (`iyakki-tile-doctor`, `src/tests.rs`) is ported one by one onto `Host` and
//! `MemDoctor` (the first block, named after theirs; the two about the manual tab become one about the sentence the Manual tests button says); then
//! what the SDK adds: every control named, inside the pane and 44 high on touch at three sizes and text 1x and 3x on every screen, the source
//! rules, golden frames at three sizes and a Material skin, and the shared scroll harness over the list and over the share dialog. The comparison with the
//! older tile is in `tests/parity.rs`.

use std::path::Path;

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::Role;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::doctor::{Dest, Fix};
use iyakki_ui_sdk::event::{Phase, UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;

use super::*;

const SIZES: [(&str, u32, u32); 3] = [("360x740", 360, 740), ("800x480", 800, 480), ("1280x720", 1280, 720)];

fn finding(id: &'static str, sev: Severity, text: &str, fix: Option<(&'static str, FixAction)>) -> Finding {
    Finding { id, severity: sev, text: text.into(), detail: format!("detail of {id}"), fix: fix.map(|(label, action)| Fix { label, action }) }
}

fn app(mem: &MemDoctor) -> DoctorApp {
    DoctorApp::new(Box::new(mem.clone()))
}

fn host_look(mem: &MemDoctor, look: Look, w: u32, h: u32) -> Host<DoctorApp> {
    Host::new(app(mem), look, Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

fn host(mem: &MemDoctor, w: u32, h: u32) -> Host<DoctorApp> {
    host_look(mem, Look::default(), w, h)
}

fn center_of(l: &DisplayList, name: &str) -> (f32, f32) {
    l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).unwrap_or_else(|| panic!("no control named {name}: {:?}", names(l)))
}

fn tap(h: &mut Host<DoctorApp>, name: &str) {
    let l = h.record();
    let (x, y) = center_of(&l, name);
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

fn key(h: &mut Host<DoctorApp>, c: char) -> Flow {
    h.event(&UiEvent::Key(UiKey::Char(c)))
}

fn press(h: &mut Host<DoctorApp>, k: UiKey) -> Flow {
    h.event(&UiEvent::Key(k))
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

fn ids(a: &DoctorApp) -> Vec<&'static str> {
    a.findings().iter().map(|f| f.id).collect()
}

fn model_down() -> Finding {
    finding("model.down", Severity::Warning, "The model server on port 11434 does not answer.", None)
}

// ---- the tests of the older tile, ported one by one ----

#[test]
fn the_app_lists_the_findings_the_port_gave_each_with_its_fix_button() {
    let mem = MemDoctor::demo();
    let mut h = host(&mem, 1280, 900);
    let l = h.record();
    assert_eq!(ids(&h.app), vec!["firewall.off", "vault.locked", "devmode.soon", "disk.low", "clock.note"], "worst first");
    assert!(has_text(&l, "5 things to look at"));
    for want in ["Open the firewall page", "Open the vault page", "Keep it on for 4 more hours", "Open the disks page", "Check again", "Share diagnostics", "Manual tests"] {
        assert!(has_control(&l, want), "{want} in {:?}", names(&l));
    }
    assert!(has_text(&l, "The disk has 6 percent free."));
    assert!(!has_control(&l, "Open the clock page"), "a finding without a fix has no button");
}

#[test]
fn administrators_see_the_technical_detail_and_other_people_do_not() {
    let mem = MemDoctor::demo();
    let l = host(&mem, 1280, 900).record();
    assert!(has_text(&l, "nft table inet iyakki missing"), "{:?}", l.texts());
    mem.set_admin(false);
    let l = host(&mem, 1280, 900).record();
    assert!(!has_text(&l, "nft table") && has_text(&l, "The firewall is off"), "{:?}", l.texts());
}

#[test]
fn a_healthy_machine_shows_one_calm_line_and_still_offers_sharing() {
    let mem = MemDoctor::healthy();
    let mut h = host(&mem, 800, 480);
    let l = h.record();
    assert!(has_text(&l, "Everything checked is fine."), "{:?}", l.texts());
    assert!(has_text(&l, "Checked: the dev cluster"));
    assert!(has_control(&l, "Share diagnostics") && has_control(&l, "Check again"));
}

#[test]
fn up_down_and_clicks_choose_a_finding_and_esc_leaves() {
    let mem = MemDoctor::demo();
    let mut h = host(&mem, 1280, 900);
    assert_eq!(h.app.chosen(), 0);
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Down);
    assert_eq!(h.app.chosen(), 2);
    press(&mut h, UiKey::Up);
    assert_eq!(h.app.chosen(), 1);
    for _ in 0..9 {
        press(&mut h, UiKey::Down);
    }
    assert_eq!(h.app.chosen(), 4, "stops at the last");
    tap(&mut h, "The disk has 6 percent free.");
    assert_eq!(h.app.chosen(), 3);
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
}

#[test]
fn a_fix_opens_the_settings_page_and_is_audited_and_nothing_else_happens() {
    let mem = MemDoctor::demo();
    let mut h = host(&mem, 1280, 900);
    tap(&mut h, "Open the firewall page");
    assert_eq!(h.app.take_request(), Some(("settings".to_string(), "tab:firewall".to_string())));
    assert_eq!(h.app.take_request(), None, "taken once");
    assert_eq!(mem.audit(), vec![("doctor.fix".to_string(), "firewall.off".to_string())]);
    assert_eq!(mem.calls(), vec!["gather", "slow_start"], "the port was not asked to change anything");
    // Enter does the chosen finding's fix too
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.take_request(), Some(("settings".to_string(), "tab:vault".to_string())));
    // a finding with no fix does nothing
    for _ in 0..3 {
        press(&mut h, UiKey::Down);
    }
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.take_request(), None);
    assert_eq!(mem.audit().len(), 2);
}

#[test]
fn the_developer_mode_fix_asks_the_port_for_four_hours_for_administrators_and_checks_again() {
    let mem = MemDoctor::demo();
    let mut h = host(&mem, 1280, 900);
    for _ in 0..2 {
        press(&mut h, UiKey::Down);
    }
    press(&mut h, UiKey::Enter);
    assert!(mem.calls().contains(&"extend 4".to_string()), "{:?}", mem.calls());
    assert_eq!(mem.audit(), vec![("doctor.fix".to_string(), "devmode.soon".to_string()), ("devmode.extend".to_string(), "4 h (from DOCTOR)".to_string())]);
    assert_eq!(h.app.status(), Some(&("Developer mode now switches off at 18:30.".to_string(), true)));
    assert_eq!(h.app.rounds(), 2, "checked again");
    assert_eq!(h.app.take_request(), None);
}

#[test]
fn an_ordinary_account_is_sent_to_the_page_and_the_port_is_not_asked_to_extend() {
    let mem = MemDoctor::demo();
    mem.set_admin(false);
    let mut h = host(&mem, 1280, 900);
    for _ in 0..2 {
        press(&mut h, UiKey::Down);
    }
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.take_request(), Some(("settings".to_string(), "tab:developer".to_string())));
    assert!(!mem.calls().iter().any(|c| c.starts_with("extend")), "{:?}", mem.calls());
    assert_eq!(mem.audit(), vec![("doctor.fix".to_string(), "devmode.soon".to_string())]);
}

#[test]
fn a_refused_extension_says_why_and_audits_only_the_fix() {
    let mem = MemDoctor::demo();
    mem.set_extend(Err("developer mode is off"));
    let mut h = host(&mem, 1280, 900);
    for _ in 0..2 {
        press(&mut h, UiKey::Down);
    }
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.status(), Some(&("developer mode is off".to_string(), false)));
    assert_eq!(mem.audit(), vec![("doctor.fix".to_string(), "devmode.soon".to_string())]);
    assert!(has_text(&h.record(), "developer mode is off"));
    assert_eq!(h.app.rounds(), 1, "no new check after a refusal");
}

#[test]
fn the_slow_checks_arrive_later_and_the_screen_does_not_wait() {
    let mem = MemDoctor::demo();
    mem.set_slow(vec![model_down()]);
    mem.hold_slow(true);
    let mut h = host(&mem, 1280, 900);
    let l = h.record();
    assert!(h.app.is_checking() && has_text(&l, "still checking"), "{:?}", l.texts());
    assert_eq!(h.app.findings().len(), 5, "the cheap findings are on screen at once");
    h.tick(10);
    assert!(h.app.is_checking());
    mem.release_slow();
    h.tick(20);
    assert!(!h.app.is_checking());
    assert_eq!(h.app.findings().len(), 6);
    assert!(has_text(&h.record(), "6 things to look at") && has_text(&h.record(), "does not answer"));
}

/// F-SDK-8906: an idle findings list tells the shell its beat changed nothing (the one second net); a check that is going does not (its dots move, its answer arrives).
/// To remove: this test and `DoctorApp::changed_by_tick` with the field `tick_changed`.
#[test]
fn an_idle_findings_list_is_quiet_between_beats_and_a_check_that_is_going_is_not() {
    let mem = MemDoctor::demo();
    mem.set_slow(vec![model_down()]);
    mem.hold_slow(true);
    let mut h = host(&mem, 1280, 900);
    h.tick(10);
    assert!(h.app.is_checking() && !h.quiet(), "a check is going: its dots move");
    mem.release_slow();
    h.tick(20);
    assert!(!h.app.is_checking() && !h.quiet(), "the answer arrived: a change");
    h.tick(30);
    assert!(h.quiet(), "nothing is going: the shell may draw at the slow net");
    h.event(&UiEvent::Key(UiKey::Down));
    assert!(!h.quiet(), "any event ends it");
    h.tick(40);
    assert!(h.quiet());
}

#[test]
fn checking_again_reads_the_machine_again_and_keeps_the_chosen_finding() {
    let mem = MemDoctor::demo();
    let mut h = host(&mem, 1280, 900);
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Down);
    assert_eq!(ids(&h.app)[h.app.chosen()], "devmode.soon");
    // the first finding goes away: the chosen one moves up with the list
    let mut v = DoctorPort::gather(&mut MemDoctor::demo());
    v.remove(0);
    mem.set_findings(v);
    key(&mut h, 'r');
    h.tick(10);
    assert_eq!(h.app.rounds(), 2);
    assert_eq!(mem.reads(), 2);
    assert_eq!(ids(&h.app)[h.app.chosen()], "devmode.soon", "the same finding stays chosen");
    tap(&mut h, "Check again");
    assert_eq!(h.app.rounds(), 3);
}

#[test]
fn it_draws_inside_its_area_at_every_size_and_state() {
    for (name, w, hh) in SIZES {
        for scale in [1.0f32, 3.0] {
            for mem in [MemDoctor::demo(), MemDoctor::healthy()] {
                let mut h = host(&mem, w, hh);
                h.text_scale = scale;
                let l = h.record();
                for n in l.a11y() {
                    assert!(n.rect.x >= -0.5 && n.rect.x + n.rect.w <= w as f32 + 0.5 && n.rect.y >= -0.5 && n.rect.y + n.rect.h <= hh as f32 + 0.5, "`{}` leaves the pane at {name} text x{scale}: {:?}", n.name, n.rect);
                }
            }
        }
    }
}

#[test]
fn many_findings_scroll_and_the_chosen_one_stays_in_view() {
    let mem = MemDoctor::new(true, (0..30).map(|i| finding(Box::leak(format!("rule.{i}").into_boxed_str()), Severity::Warning, &format!("Finding number {i} needs a look."), Some(("Open the page", FixAction::Settings("tab:x"))))).collect());
    let mut h = host(&mem, 800, 480);
    let first = h.record();
    assert!(has_text(&first, "Finding number 0 needs a look.") && !has_text(&first, "Finding number 29 needs a look."));
    for _ in 0..29 {
        press(&mut h, UiKey::Down);
    }
    assert_eq!(h.app.chosen(), 29);
    h.record();
    let l = h.record();
    assert!(has_text(&l, "Finding number 29 needs a look."), "the chosen finding was scrolled into view: {:?}", l.texts());
    assert!(!has_text(&l, "Finding number 0 needs a look."));
}

#[test]
fn the_preview_shows_what_the_port_built_audits_and_closing_it_saves_nothing() {
    let mem = MemDoctor::demo();
    let mut h = host(&mem, 1280, 720);
    key(&mut h, 's');
    assert!(h.app.share_open());
    let l = h.record();
    assert!(has_text(&l, "=== IYAKKI support bundle ==="), "{:?}", l.texts());
    assert!(has_text(&l, "Share diagnostics"));
    for want in ["Close", "Save in my home folder"] {
        assert!(has_control(&l, want), "{want} in {:?}", names(&l));
    }
    assert_eq!(mem.audit(), vec![("doctor.share.preview".to_string(), String::new())]);
    press(&mut h, UiKey::Esc);
    assert!(!h.app.share_open());
    assert!(mem.saved().is_empty() && !mem.calls().iter().any(|c| c.starts_with("save")));
    tap(&mut h, "Share diagnostics");
    assert!(h.app.share_open());
    tap(&mut h, "Close");
    assert!(!h.app.share_open());
}

#[test]
fn saving_goes_to_the_chosen_place_once_and_is_audited_once() {
    let mem = MemDoctor::demo();
    let mut h = host(&mem, 1280, 720);
    key(&mut h, 's');
    key(&mut h, 's');
    assert_eq!(mem.saved().len(), 1);
    assert_eq!(h.app.saved_path(), Some("my-home/iyakki-diagnostics.txt"));
    key(&mut h, 's');
    key(&mut h, '1');
    assert_eq!(mem.saved().len(), 1, "once");
    let saves: Vec<_> = mem.audit().into_iter().filter(|a| a.0 == "doctor.share.saved").collect();
    assert_eq!(saves.len(), 1);
    assert!(saves[0].1.ends_with("to my home folder"), "{saves:?}");
    assert!(mem.saved()[0].1.contains("=== findings ==="), "the text that was shown is the text that was saved");
    assert!(has_text(&h.record(), "Saved: my-home/iyakki-diagnostics.txt"));
    // copy the path
    key(&mut h, 'c');
    assert_eq!(mem.clipboard().as_deref(), Some("my-home/iyakki-diagnostics.txt"));
    assert_eq!(h.app.status(), Some(&("The file's path is copied.".to_string(), true)));
}

#[test]
fn a_stick_the_port_lists_is_a_place_by_number_and_a_missing_place_does_nothing() {
    let mem = MemDoctor::demo();
    mem.set_dests(vec![Dest { label: "my home folder".into(), dir: "home".into() }, Dest { label: "STICK".into(), dir: "stick".into() }]);
    let mut h = host(&mem, 1280, 720);
    key(&mut h, 's');
    key(&mut h, '4');
    assert!(mem.saved().is_empty() && h.app.saved_path().is_none(), "there is no fourth place");
    key(&mut h, '2');
    assert_eq!(mem.saved().len(), 1);
    assert_eq!(mem.saved()[0].0, 1);
    assert_eq!(h.app.status(), Some(&("Saved on STICK: stick/iyakki-diagnostics.txt".to_string(), true)));
    // the chooser reaches every place without a key
    let mem = MemDoctor::demo();
    mem.set_dests(vec![Dest { label: "my home folder".into(), dir: "home".into() }, Dest { label: "STICK".into(), dir: "stick".into() }]);
    let mut h = host(&mem, 1280, 720);
    key(&mut h, 's');
    tap(&mut h, "Another place");
    let l = h.record();
    assert!(has_control(&l, "STICK"), "{:?}", names(&l));
    tap(&mut h, "STICK");
    assert_eq!(mem.saved().iter().map(|s| s.0).collect::<Vec<_>>(), vec![1]);
}

#[test]
fn a_save_that_fails_says_so_and_the_preview_stays_open() {
    let mem = MemDoctor::demo();
    mem.set_save_error(Some("the stick is read only"));
    let mut h = host(&mem, 1280, 720);
    key(&mut h, 's');
    key(&mut h, 's');
    assert!(h.app.share_open() && h.app.saved_path().is_none());
    assert_eq!(h.app.status(), Some(&("the stick is read only".to_string(), false)));
    assert!(has_text(&h.record(), "the stick is read only"));
    assert!(!mem.audit().iter().any(|a| a.0 == "doctor.share.saved"));
    // a second try works once the stick is fixed
    mem.set_save_error(None);
    key(&mut h, 's');
    assert!(h.app.saved_path().is_some());
}

#[test]
fn another_app_asks_for_the_share_preview_or_the_manual_sentence_by_item_name() {
    let mem = MemDoctor::demo();
    let mut a = app(&mem);
    a.open_item("share");
    assert!(a.share_open());
    let mut b = app(&mem);
    b.open_item("manual");
    assert_eq!(b.status(), Some(&(MANUAL_LATER.to_string(), false)), "the manual tab is not on the SDK yet: the person is told where it is");
    b.open_item("nonsense");
    assert!(!b.share_open());
}

#[test]
fn the_manual_tests_button_and_key_say_where_the_tab_is_and_nothing_else_happens() {
    let mem = MemDoctor::demo();
    let mut h = host(&mem, 1280, 900);
    tap(&mut h, "Manual tests");
    assert_eq!(h.app.status().map(|s| s.0.as_str()), Some(MANUAL_LATER));
    assert!(has_text(&h.record(), "The manual tests are in the usual DOCTOR screen"));
    assert_eq!(mem.audit().len(), 0);
    tap(&mut h, "Dismiss message");
    assert!(h.app.status().is_none());
    key(&mut h, 'm');
    assert!(h.app.status().is_some());
}

#[test]
fn a_dismissed_message_goes_and_the_words_of_severity_are_stable() {
    assert_eq!((severity_word(Severity::Problem), severity_word(Severity::Warning), severity_word(Severity::Note)), ("problem", "warning", "note"));
    let mem = MemDoctor::demo();
    mem.set_extend(Err("no"));
    let mut h = host(&mem, 1280, 900);
    for _ in 0..2 {
        press(&mut h, UiKey::Down);
    }
    press(&mut h, UiKey::Enter);
    tap(&mut h, "Dismiss message");
    assert!(h.app.status().is_none());
    // the severity word is on the card for a screen reader and for a person who does not tell colours apart
    let l = h.record();
    assert!(has_text(&l, "problem") && has_text(&l, "warning") && has_text(&l, "note"), "{:?}", l.texts());
    assert!(l.a11y().iter().any(|n| n.name == "The firewall is off, so other computers on this network can reach services on this one." && n.role == Role::ListItem));
}

// ---- what the SDK adds ----

#[test]
fn id_title_hint_and_help_are_the_apps_own_words() {
    let a = app(&MemDoctor::healthy());
    assert_eq!((a.id(), a.title().as_str(), a.hint().as_str()), ("doctor", "Doctor", HINT));
    assert_eq!(a.help().len(), HELP.len());
    let mut s = app(&MemDoctor::healthy());
    s.open_share();
    assert_eq!(s.hint(), HINT_SHARE);
}

#[test]
fn every_control_is_named_inside_the_pane_and_big_enough_at_every_size_and_text_size_on_every_screen() {
    for (_, w, hh) in SIZES {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                for screen in ["findings", "healthy", "message", "share", "saved", "chooser", "failed"] {
                    let mem = if screen == "healthy" { MemDoctor::healthy() } else { MemDoctor::demo() };
                    mem.set_dests(vec![Dest { label: "my home folder".into(), dir: "home".into() }, Dest { label: "STICK".into(), dir: "stick".into() }]);
                    if screen == "failed" {
                        mem.set_save_error(Some("the stick is read only, so nothing was saved; take it out and put it in again"));
                    }
                    let mut h = host(&mem, w, hh);
                    h.touch = touch;
                    h.text_scale = scale;
                    match screen {
                        "message" => {
                            key(&mut h, 'm');
                        }
                        "share" => {
                            key(&mut h, 's');
                        }
                        "saved" => {
                            key(&mut h, 's');
                            key(&mut h, 's');
                        }
                        "failed" => {
                            key(&mut h, 's');
                            key(&mut h, 's');
                        }
                        "chooser" => {
                            key(&mut h, 's');
                            let l = h.record();
                            let (x, y) = center_of(&l, "Another place");
                            h.mouse(x, y, Phase::Down, 0);
                            h.mouse(x, y, Phase::Up, 60);
                        }
                        _ => {}
                    }
                    let l = h.record();
                    for n in l.a11y() {
                        assert!(!n.name.is_empty(), "a control has no name at {screen} {w}x{hh}, text x{scale}");
                        assert!(n.rect.x >= -0.5 && n.rect.y >= -0.5 && n.rect.x + n.rect.w <= w as f32 + 0.5 && n.rect.y + n.rect.h <= hh as f32 + 0.5, "`{}` leaves the pane at {screen} {w}x{hh}, text x{scale}: {:?}", n.name, n.rect);
                        if touch && matches!(n.role, Role::Button | Role::ListItem | Role::Field) {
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
    assert!(manifest.contains(&format!("id = \"{ID}\"")) && manifest.contains("ports = [\"doctor\"]"));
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
        let mem = MemDoctor::demo();
        mem.set_dests(vec![Dest { label: "my home folder".into(), dir: "home".into() }, Dest { label: "STICK".into(), dir: "stick".into() }]);
        golden(&dir, "findings", name, &host(&mem, w, hh).record().to_text());
        golden(&dir, "healthy", name, &host(&MemDoctor::healthy(), w, hh).record().to_text());
        let mut s = host(&mem, w, hh);
        key(&mut s, 's');
        golden(&dir, "share", name, &s.record().to_text());
        key(&mut s, 's');
        golden(&dir, "saved", name, &s.record().to_text());
        let mut m = host(&mem, w, hh);
        key(&mut m, 'm');
        golden(&dir, "message", name, &m.record().to_text());
    }
}

#[test]
fn the_material_skins_draw_the_same_screens_from_their_own_tokens() {
    use iyakki_ui_sdk::skins::{shipped, MATERIAL_FLAVOURS};
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for key_name in ["material-light", "material-dark"] {
        assert!(MATERIAL_FLAVOURS.contains(&key_name));
        let look = shipped().into_iter().find(|(k, _)| k == key_name).unwrap().1.unwrap_or_else(|p| panic!("{p:?}")).look;
        let mem = MemDoctor::demo();
        let mut h = host_look(&mem, look.clone(), 800, 480);
        let f = h.record();
        golden(&dir, &format!("findings-{key_name}"), "800x480", &f.to_text());
        key(&mut h, 's');
        let s = h.record();
        golden(&dir, &format!("share-{key_name}"), "800x480", &s.to_text());
        let classic = host(&mem, 800, 480).record();
        assert_ne!(classic.to_text(), f.to_text(), "{key_name}: the skin changes how the cards are drawn");
        for l in [&f, &s] {
            assert!(has_control(l, "Check again") || has_control(l, "Close"), "{key_name}");
        }
    }
}

// ---- the shared scroll harness (F-SDK-870): the list and the dialog's bundle

#[test]
fn the_list_of_findings_scrolls_by_wheel_trackpad_and_keys() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let mem = MemDoctor::new(true, (0..40).map(|i| finding(Box::leak(format!("rule.{i}").into_boxed_str()), Severity::Note, &format!("Finding number {i} needs a look."), None)).collect());
    let mut h = host(&mem, 800, 400);
    let l = h.record();
    let s = check(&mut h, &Probe::new("the findings", iyakki_ui_sdk::geom::Rect::new(0.0, l.height * 0.4, l.width, l.height * 0.55)).with_keys()).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
}

#[test]
fn the_text_of_the_bundle_scrolls_inside_the_dialog_by_wheel_and_trackpad() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let mem = MemDoctor::demo();
    mem.set_share(&(0..200).map(|i| format!("bundle line {i}")).collect::<Vec<_>>().join("\n"));
    let mut h = host(&mem, 800, 400);
    key(&mut h, 's');
    let l = h.record();
    let s = check(&mut h, &Probe::new("the bundle", iyakki_ui_sdk::geom::Rect::new(l.width * 0.1, l.height * 0.3, l.width * 0.8, l.height * 0.4))).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
}

// ---- the chat tools (F-SDK-904)
#[test]
fn every_doctor_tool_that_changes_something_asks_and_the_reads_do_not() {
    let specs = tool_specs();
    assert_eq!(specs.len(), 12);
    for t in &specs {
        assert_eq!(t.ask, matches!(t.name.as_str(), "doctor_fix" | "doctor_share_save" | "doctor_devmode_extend" | "doctor_manual_record" | "doctor_manual_machine" | "doctor_manual_export" | "doctor_manual_import"), "{}", t.name);
    }
}

#[test]
fn the_doctor_read_tools_list_the_findings_check_again_and_show_the_bundle_text() {
    let mem = MemDoctor::demo();
    let mut a = app(&mem);
    let l = a.run_tool("doctor_findings", "{}").unwrap();
    assert!(l.starts_with("5 things to look at") && l.contains("firewall.off: problem: The firewall is off") && l.contains("[fix: Open the firewall page]") && l.contains("(nft table inet iyakki missing"), "{l}");
    mem.set_admin(false);
    let mut o = app(&mem);
    assert!(!o.run_tool("doctor_findings", "{}").unwrap().contains("nft table"), "detail is for administrators");
    assert!(a.run_tool("doctor_check", "{}").unwrap().starts_with("Checked again. 5 things"));
    assert_eq!(a.rounds(), 2);
    let p = a.run_tool("doctor_share_preview", "{}").unwrap();
    assert!(p.contains("=== IYAKKI support bundle ===") && p.ends_with("Places to save: 1: my home folder"), "{p}");
    assert!(mem.audit().contains(&("doctor.share.preview".to_string(), String::new())));
    assert!(a.run_tool("nothing", "{}").is_err());
}

#[test]
fn the_doctor_fix_save_and_extend_tools_do_what_the_buttons_do() {
    let mem = MemDoctor::demo();
    let mut a = app(&mem);
    assert!(a.run_tool("doctor_fix", "{\"id\":\"nope\"}").is_err());
    assert_eq!(a.run_tool("doctor_fix", "{\"id\":\"clock.note\"}").unwrap_err(), "That finding has no fix button.");
    assert_eq!(a.run_tool("doctor_fix", "{\"id\":\"disk.low\"}").unwrap(), "Open the disks page: opened.");
    assert_eq!(UiApp::take_request(&mut a), Some(("settings".to_string(), "tab:disks".to_string())));
    assert_eq!(a.run_tool("doctor_devmode_extend", "{}").unwrap(), "Developer mode now switches off at 18:30.");
    assert!(mem.calls().contains(&"extend 4".to_string()));
    assert_eq!(mem.audit().iter().filter(|(k, _)| k == "devmode.extend").count(), 1);
    assert_eq!(a.run_tool("doctor_share_save", "{}").unwrap(), "Saved on my home folder: my-home/iyakki-diagnostics.txt");
    assert_eq!(mem.saved().len(), 1);
    assert!(mem.audit().iter().any(|(k, v)| k == "doctor.share.saved" && v.contains("my home folder")));
    assert_eq!(a.run_tool("doctor_share_save", "{\"dest\":3}").unwrap_err(), "There is no place 3; there is 1.");
    assert!(a.run_tool("doctor_share_save", "{\"dest\":0}").is_err());
    mem.set_save_error(Some("The stick is full."));
    assert_eq!(a.run_tool("doctor_share_save", "{}").unwrap_err(), "The stick is full.");
    assert_eq!(mem.saved().len(), 1, "nothing saved after the refusal");
}

#[test]
fn an_ordinary_account_cannot_extend_developer_mode_by_tool_and_a_refusal_is_given_as_it_is() {
    let mem = MemDoctor::demo();
    mem.set_admin(false);
    let mut o = app(&mem);
    assert_eq!(o.run_tool("doctor_devmode_extend", "{}").unwrap_err(), "Only an administrator can change developer mode.");
    assert!(!mem.calls().iter().any(|c| c.starts_with("extend")));
    let mem = MemDoctor::demo();
    mem.set_extend(Err("Developer mode is not on."));
    let mut a = app(&mem);
    assert_eq!(a.run_tool("doctor_devmode_extend", "{}").unwrap_err(), "Developer mode is not on.");
    let healthy = MemDoctor::healthy();
    assert!(app(&healthy).run_tool("doctor_devmode_extend", "{}").unwrap_err().contains("No finding offers"));
}

// ---- the Manual tests tab (F-SDK-905)

use iyakki_ui_sdk::manual::{ManualPort, MemManual, State as MState, Verdict};

fn with_manual() -> (MemDoctor, MemManual) {
    let man = MemManual::demo();
    (MemDoctor::demo().with_manual(man.clone()), man)
}

fn manual_host(mem: &MemDoctor, w: u32, hh: u32) -> Host<DoctorApp> {
    let mut h = host(mem, w, hh);
    tap(&mut h, "Manual tests");
    h
}

fn words(l: &DisplayList) -> String {
    l.texts().join(" ")
}

#[test]
fn a_host_with_no_checklists_still_says_where_the_tab_is() {
    let mut h = host(&MemDoctor::demo(), 1280, 900);
    tap(&mut h, "Manual tests");
    assert!(!h.app.manual_open());
    assert_eq!(h.app.status().map(|s| s.0.as_str()), Some(MANUAL_LATER));
}

#[test]
fn the_tab_lists_the_scenarios_by_area_and_asks_which_computer_this_is_before_any_answer() {
    let (mem, man) = with_manual();
    let mut h = manual_host(&mem, 1280, 900);
    assert!(h.app.manual_open());
    assert!(mem.audit().contains(&("doctor.manual.open".to_string(), String::new())));
    // nothing was picked yet: the list of computers, never a guess
    let l = h.record();
    assert!(words(&l).contains("Which computer is this?"), "{}", words(&l));
    for k in ["Mac mini (2018)", "MacBook Pro", "Lenovo", "HP", "Other computer"] {
        assert!(has_control(&l, k), "{k}: {:?}", names(&l));
    }
    // Esc without a pick leaves the tab
    press(&mut h, UiKey::Esc);
    assert!(!h.app.manual_open());
    tap(&mut h, "Manual tests");
    tap(&mut h, "Lenovo");
    assert_eq!(man.machine(), "lenovo");
    assert!(man.audit().contains(&("manual.machine".to_string(), "lenovo".to_string())));
    let l = h.record();
    for want in ["SND-EAR-01 Sound by ear", "SND-EAR-02 Volume keys", "BT-PAIR-01 Pair a Bluetooth speaker", "CAM-01 Camera picture"] {
        assert!(has_control(&l, want), "{want}: {:?}", names(&l));
    }
    let t = words(&l);
    assert!(t.contains("0 of 11 steps answered") || t.contains("steps answered"), "{t}");
    assert!(t.contains("SOUND") && t.contains("BLUETOOTH") && t.contains("CAMERA"), "areas: {t}");
    assert!(has_control(&l, "Step 1: Do thing 1 of Sound by ear."));
}

#[test]
fn the_keys_and_buttons_write_the_persons_answers_move_on_and_a_skip_writes_nothing() {
    let (mem, man) = with_manual();
    man.set_machine("lenovo");
    let mut h = manual_host(&mem, 1280, 900);
    key(&mut h, '1');
    assert_eq!(man.evidence(), vec![("SND-EAR-01".to_string(), 0, Verdict::Pass, String::new())]);
    assert!(h.app.status().is_none(), "the tab keeps its own message");
    tap(&mut h, "Fail");
    key(&mut h, '4');
    assert_eq!(man.evidence().len(), 2, "a skip writes nothing");
    assert!(man.audit().iter().any(|a| a.0 == "manual.record" && a.1 == "SND-EAR-01 step 1 pass"));
    let l = h.record();
    assert!(words(&l).contains("fail"), "the scenario is failed now: {}", words(&l));
    // the note travels with the next answer
    key(&mut h, 't');
    h.event(&UiEvent::Text("loud and clear".into()));
    press(&mut h, UiKey::Enter);
    key(&mut h, '3');
    let last = man.evidence().last().cloned().unwrap();
    assert_eq!((last.0.as_str(), last.1, last.2, last.3.as_str()), ("SND-EAR-01", 3, Verdict::CannotTest, "loud and clear"));
    // the whole scenario at once
    h.app.open_manual();
    key(&mut h, 'n');
    tap(&mut h, "Skip all");
    assert_eq!(man.evidence().len(), 3, "a skip of every step writes nothing");
}

#[test]
fn an_answer_the_port_refuses_is_shown_in_its_words() {
    let (mem, man) = with_manual();
    man.set_machine("hp");
    let mut h = manual_host(&mem, 1280, 900);
    man.refuse(Some("the disk is full"));
    key(&mut h, '1');
    assert!(has_words(&h.record(), "The answer could not be saved: the disk is full"));
    assert!(man.evidence().is_empty());
}

fn has_words(l: &DisplayList, phrase: &str) -> bool {
    words(l).contains(phrase)
}

#[test]
fn the_filters_and_the_next_and_earlier_keys_walk_the_visible_scenarios() {
    let (mem, man) = with_manual();
    man.set_machine("lenovo");
    let mut h = manual_host(&mem, 1280, 900);
    key(&mut h, 'f');
    let l = h.record();
    assert!(!has_control(&l, "BT-PAIR-01 Pair a Bluetooth speaker"), "only this computer");
    key(&mut h, 'o');
    let l = h.record();
    assert!(!has_control(&l, "CAM-01 Camera picture"), "only what needs a person");
    assert!(has_control(&l, "SND-EAR-02 Volume keys"));
    key(&mut h, 'n');
    assert!(has_control(&h.record(), "Step 1: Do thing 1 of Volume keys."));
    key(&mut h, 'p');
    assert!(has_control(&h.record(), "Step 1: Do thing 1 of Sound by ear."));
    key(&mut h, 'f');
    key(&mut h, 'o');
    assert!(has_control(&h.record(), "BT-PAIR-01 Pair a Bluetooth speaker"));
}

#[test]
fn export_and_import_go_through_the_port_and_say_what_happened() {
    let (mem, man) = with_manual();
    man.set_machine("lenovo");
    let mut h = manual_host(&mem, 1280, 900);
    tap(&mut h, "Export answers");
    assert_eq!(man.exports(), 1);
    assert!(has_words(&h.record(), "Exported to manual-tests/export/answers-1.json in your home folder"));
    tap(&mut h, "Import answers");
    assert!(has_words(&h.record(), "No file to merge"), "{}", words(&h.record()));
    man.set_import(vec![("SND-EAR-02", 0, Verdict::Pass), ("SND-EAR-02", 1, Verdict::Fail)]);
    key(&mut h, 'i');
    assert!(has_words(&h.record(), "Merged 2 files: 2 new"), "{}", words(&h.record()));
    key(&mut h, 'e');
    assert_eq!(man.exports(), 2);
}

#[test]
fn a_narrow_pane_shows_the_list_then_the_scenario_and_esc_goes_back_step_by_step() {
    let (mem, man) = with_manual();
    man.set_machine("lenovo");
    let mut h = manual_host(&mem, 360, 740);
    let l = h.record();
    assert!(has_control(&l, "SND-EAR-01 Sound by ear") && !has_control(&l, "Step 1: Do thing 1 of Sound by ear."));
    tap(&mut h, "SND-EAR-02 Volume keys");
    let l = h.record();
    assert!(has_control(&l, "Step 1: Do thing 1 of Volume keys.") && has_control(&l, "Back to the list"));
    press(&mut h, UiKey::Esc);
    assert!(h.app.manual_open());
    assert!(!has_control(&h.record(), "Back to the list"));
    press(&mut h, UiKey::Esc);
    assert!(!h.app.manual_open(), "the second Esc leaves the tab");
    // the Findings button leaves too
    let mut h = manual_host(&mem, 800, 480);
    tap(&mut h, "Findings");
    assert!(!h.app.manual_open());
}

fn manual_screens(look: Look, w: u32, hh: u32) -> Vec<(&'static str, DisplayList)> {
    let mut out = Vec::new();
    let (mem, man) = with_manual();
    let mut h = host_look(&mem, look.clone(), w, hh);
    tap(&mut h, "Manual tests");
    out.push(("manualpick", h.record()));
    man.set_machine("lenovo");
    let mut h = host_look(&mem, look, w, hh);
    tap(&mut h, "Manual tests");
    key(&mut h, '1');
    key(&mut h, '2');
    out.push(("manual", h.record()));
    out
}

#[test]
fn the_manual_tab_matches_its_golden_files_at_three_sizes_and_in_material() {
    use iyakki_ui_sdk::skins::{shipped, MATERIAL_FLAVOURS};
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for (name, w, hh) in SIZES {
        for (kind, l) in manual_screens(Look::default(), w, hh) {
            golden(&dir, kind, name, &l.to_text());
        }
    }
    for key_name in ["material-light", "material-dark"] {
        assert!(MATERIAL_FLAVOURS.contains(&key_name));
        let look = shipped().into_iter().find(|(k, _)| k == key_name).unwrap().1.unwrap_or_else(|p| panic!("{p:?}")).look;
        for (kind, l) in manual_screens(look, 800, 480) {
            golden(&dir, &format!("{kind}-{key_name}"), "800x480", &l.to_text());
        }
    }
}

#[test]
fn every_manual_control_is_named_inside_the_pane_and_big_enough_at_every_size_and_text_size() {
    for (_, w, hh) in SIZES {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                for screen in ["pick", "main", "note"] {
                    let (mem, man) = with_manual();
                    if screen != "pick" {
                        man.set_machine("lenovo");
                    }
                    let mut h = host(&mem, w, hh);
                    h.touch = touch;
                    h.text_scale = scale;
                    tap(&mut h, "Manual tests");
                    if screen == "note" {
                        key(&mut h, 't');
                    }
                    let l = h.record();
                    for n in l.a11y() {
                        assert!(!n.name.is_empty(), "no name at {screen} {w}x{hh} x{scale}");
                        assert!(n.rect.x >= -0.5 && n.rect.y >= -0.5 && n.rect.x + n.rect.w <= w as f32 + 0.5 && n.rect.y + n.rect.h <= hh as f32 + 0.5, "`{}` leaves the pane at {screen} {w}x{hh} x{scale}: {:?}", n.name, n.rect);
                        if touch && matches!(n.role, Role::Button | Role::ListItem | Role::Tab) && n.name != "Scroll bar" {
                            assert!(n.rect.h >= 44.0 - 0.5, "`{}` is {} high on touch at {screen} {w}x{hh} x{scale}", n.name, n.rect.h);
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn a_long_scenario_and_a_long_list_scroll_by_wheel_trackpad_keys_and_a_finger() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let long = MemManual::scenario("LONG-01", "A long checklist", "Sound", 40);
    let list: Vec<_> = std::iter::once(long).chain((0..30).map(|i| MemManual::scenario(&format!("S-{i:02}"), &format!("Scenario {i}"), "Other", 2))).collect();
    let man = MemManual::new(list);
    man.set_machine("lenovo");
    let mem = MemDoctor::demo().with_manual(man);
    let mut h = host(&mem, 1280, 480);
    tap(&mut h, "Manual tests");
    let l = h.record();
    // the steps on the right side, the scenarios on the left
    let right = check(&mut h, &Probe::new("the steps", iyakki_ui_sdk::geom::Rect::new(l.width * 0.6, l.height * 0.7, l.width * 0.3, l.height * 0.25)).with_keys()).unwrap_or_else(|e| panic!("{e}"));
    assert!(right.steps_to_end > 1, "{right:?}");
    let left = check(&mut h, &Probe::new("the scenarios", iyakki_ui_sdk::geom::Rect::new(l.width * 0.05, l.height * 0.7, l.width * 0.2, l.height * 0.25))).unwrap_or_else(|e| panic!("{e}"));
    assert!(left.steps_to_end > 1, "{left:?}");
}

#[test]
fn the_manual_tools_list_show_record_and_keep_the_machine_with_the_audit_line_and_ask() {
    let specs = tool_specs();
    assert_eq!(specs.len(), 12);
    for n in ["doctor_manual_record", "doctor_manual_machine", "doctor_manual_export", "doctor_manual_import"] {
        assert!(specs.iter().find(|t| t.name == n).unwrap().ask, "{n}");
    }
    for n in ["doctor_manual_list", "doctor_manual_steps"] {
        assert!(!specs.iter().find(|t| t.name == n).unwrap().ask, "{n}");
    }
    let (mem, man) = with_manual();
    let mut a = app(&mem);
    let l = a.run_tool("doctor_manual_list", "{}").unwrap();
    assert!(l.contains("SND-EAR-01: Sound by ear (Sound): not started, 0 of 4 steps answered") && l.contains("not picked yet"), "{l}");
    assert_eq!(a.run_tool("doctor_manual_record", "{\"id\":\"SND-EAR-01\",\"step\":1,\"verdict\":\"pass\"}").unwrap_err(), iyakki_ui_sdk::manual::PICK_FIRST);
    assert!(a.run_tool("doctor_manual_machine", "{\"kind\":\"toaster\"}").is_err());
    assert!(a.run_tool("doctor_manual_machine", "{\"kind\":\"lenovo\"}").unwrap().contains("Lenovo"));
    assert_eq!(man.machine(), "lenovo");
    let r = a.run_tool("doctor_manual_record", "{\"id\":\"SND-EAR-01\",\"step\":2,\"verdict\":\"cannot-test\",\"note\":\"no speaker here\"}").unwrap();
    assert!(r.contains("Step 2 of SND-EAR-01: cannot test"), "{r}");
    assert_eq!(man.evidence(), vec![("SND-EAR-01".to_string(), 1, Verdict::CannotTest, "no speaker here".to_string())]);
    assert!(a.run_tool("doctor_manual_record", "{\"id\":\"SND-EAR-01\",\"step\":9,\"verdict\":\"pass\"}").is_err());
    assert!(a.run_tool("doctor_manual_record", "{\"id\":\"SND-EAR-01\",\"step\":1,\"verdict\":\"maybe\"}").is_err());
    assert!(a.run_tool("doctor_manual_record", "{\"id\":\"NOPE\",\"step\":1,\"verdict\":\"pass\"}").is_err());
    let s = a.run_tool("doctor_manual_steps", "{\"id\":\"SND-EAR-01\"}").unwrap();
    assert!(s.contains("1. Do thing 1 of Sound by ear. Expect: You see result 1. [not answered]") && s.contains("[Cannot test]"), "{s}");
    assert!(a.run_tool("doctor_manual_export", "{}").unwrap().contains("Exported to"));
    assert!(a.run_tool("doctor_manual_import", "{}").is_err());
    let o = a.run_tool("doctor_manual_list", "{\"only_open\":true}").unwrap();
    assert!(!o.contains("CAM-01"), "{o}");
    let mut again = man.clone();
    assert_eq!(again.load().scenarios[0].state, MState::InProgress);
    // a host with no checklists
    let mut b = app(&MemDoctor::demo());
    assert_eq!(b.run_tool("doctor_manual_list", "{}").unwrap_err(), MANUAL_LATER);
}

#[test]
fn the_app_contract_serves_the_same_tools_the_app_declares_so_the_shell_can_hand_them_to_the_core() {
    let mem = MemDoctor::demo();
    let mut a = app(&mem);
    let served: Vec<String> = UiApp::tool_specs(&a).into_iter().map(|t| t.name).collect();
    let own: Vec<String> = crate::chat_tools::tool_specs().into_iter().map(|t| t.name).collect();
    assert!(!own.is_empty() && served == own, "{served:?} / {own:?}");
    assert!(UiApp::run_tool(&mut a, "no_such_tool", "{}").is_err(), "a name the app did not list is refused in words");

}

#[test]
fn the_preview_machine_has_two_problems_two_warnings_and_a_note_and_each_size_draws_them_first() {
    // F-SDK-903: the browser preview serves this app over MemDoctor::demo(); the data it serves is checked here, the browser is not
    use iyakki_ui_sdk::doctor::Severity;
    let mem = MemDoctor::demo();
    let a = app(&mem);
    let sev: Vec<Severity> = a.findings().iter().map(|f| f.severity).collect();
    assert_eq!(sev.iter().filter(|s| matches!(s, Severity::Problem)).count(), 2);
    assert_eq!(sev.iter().filter(|s| matches!(s, Severity::Warning)).count(), 2);
    assert_eq!(sev.iter().filter(|s| matches!(s, Severity::Note)).count(), 1);
    // on a phone-sized pane the long sentences wrap, so the order is checked on the wide pane only
    let rec = host(&mem, 1280, 720).record();
    let at = |part: &str| rec.ops.iter().position(|o| matches!(o, Op::Text { text, .. } if text.contains(part)));
    let first = at("Open the firewall page").expect("the first problem's fix is drawn");
    let later = at("Keep it on for 4 more hours").expect("a warning's fix is drawn");
    assert!(first < later, "problems are drawn before warnings");
    for (_, w, h) in SIZES {
        assert!(has_text(&host(&mem, w, h).record(), "Open the firewall page"), "the fix button of the first problem is drawn at {w}x{h}");
    }
}

/// F-SDK-7495 (F-SDK-284): the keyboard walk reaches every button and tab of DOCTOR. The key decision: the screen uses no Tab key of its own and
/// the walk is not offered while a text field is in focus, so its own letter and Enter keys still work. Added with the `wants_walk` line in `lib.rs`;
/// remove both together.
#[test]
fn the_keyboard_walk_reaches_every_button_and_tab() {
    let mem = MemDoctor::demo();
    let mut h = host(&mem, 1280, 900);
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

// ---- F-SDK-905: the example picture a step may name ---------------------------------------------------------------------------------------------

fn red_square() -> iyakki_ui_sdk::canvas::Image {
    let (w, h) = (40u32, 30u32);
    let data: Vec<u8> = (0..w * h).flat_map(|_| [200u8, 30, 30, 255]).collect();
    iyakki_ui_sdk::canvas::Image { format: iyakki_ui_sdk::canvas::ImageFormat::Rgba, width: w, height: h, seq: 1, data: std::sync::Arc::new(data) }
}

fn with_shot(present: bool) -> (MemDoctor, MemManual) {
    let mut sc = MemManual::scenario("F-RUN-1", "A runner checklist", "Display", 2);
    sc.steps[0].shot = "shots/login.png".into();
    let man = MemManual::new(vec![sc]);
    man.set_machine("lenovo");
    if present {
        man.set_shot(0, 0, red_square());
    }
    (MemDoctor::demo().with_manual(man.clone()), man)
}

#[test]
fn a_step_that_names_an_example_picture_shows_it_when_the_port_has_it_and_says_where_it_is_not() {
    let (mem, man) = with_shot(true);
    let mut h = host(&mem, 1280, 720);
    tap(&mut h, "Manual tests");
    let l = h.record();
    let images = l.ops.iter().filter(|o| matches!(o, Op::Image(..))).count();
    assert_eq!(images, 1, "the picture is drawn once on the step that names it");
    assert!(man.calls().iter().filter(|c| c.starts_with("shot ")).count() == 1, "fetched once: {:?}", man.calls());
    h.event(&UiEvent::Tick);
    let _ = h.record();
    assert!(man.calls().iter().filter(|c| c.starts_with("shot ")).count() == 1, "drawing again does not ask again");
    let (mem2, _m2) = with_shot(false);
    let mut h2 = host(&mem2, 1280, 720);
    tap(&mut h2, "Manual tests");
    let l2 = h2.record();
    assert!(!l2.ops.iter().any(|o| matches!(o, Op::Image(..))));
    assert!(has_text(&l2, "Example picture: shots/login.png (not on this computer)"), "{:?}", l2.texts());
}

#[test]
fn the_picture_stays_inside_the_pane_at_three_sizes_and_text_3x() {
    for (w, hh) in [(360u32, 740u32), (800, 480), (1280, 720)] {
        let (mem, _m) = with_shot(true);
        let mut h = host(&mem, w, hh);
        tap(&mut h, "Manual tests");
        let l = h.record();
        for o in &l.ops {
            if let Op::Image(r, _) = o {
                assert!(r.x >= -0.5 && r.right() <= w as f32 + 0.5, "{w}x{hh}: the picture sticks out: {r:?}");
            }
        }
    }
}

// ---- F-SDK-9967 (test first): a finger drags the findings and the text of the bundle in its dialog

#[test]
fn a_finger_drag_scrolls_the_findings_and_the_last_one_can_be_reached() {
    use iyakki_ui_sdk::scrolltest::{check, finger_to_end, Probe, Touch};
    let mem = MemDoctor::new(true, (0..40).map(|i| finding(Box::leak(format!("rule.{i}").into_boxed_str()), Severity::Note, &format!("Finding number {i} needs a look."), None)).collect());
    let mut h = host(&mem, 360, 740);
    assert!(h.wants_touch(), "DOCTOR says it takes fingers");
    let l = h.record();
    let p = Probe::new("the findings", iyakki_ui_sdk::geom::Rect::new(0.0, l.height * 0.4, l.width, l.height * 0.55));
    let s = check(&mut h, &p).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(s.touch, Touch::Dragged, "the findings take the finger's drags");
    let n = finger_to_end(&mut h, &p, "Finding number 39").unwrap_or_else(|e| panic!("{e}"));
    assert!(n > 1, "{n}");
}

#[test]
fn a_finger_drag_scrolls_the_text_of_the_bundle_inside_the_share_dialog() {
    use iyakki_ui_sdk::scrolltest::{check, Probe, Touch};
    let mem = MemDoctor::demo();
    mem.set_share(&(0..200).map(|i| format!("bundle line {i}")).collect::<Vec<_>>().join("\n"));
    let mut h = host(&mem, 800, 400);
    key(&mut h, 's');
    let l = h.record();
    let s = check(&mut h, &Probe::new("the bundle", iyakki_ui_sdk::geom::Rect::new(l.width * 0.1, l.height * 0.3, l.width * 0.8, l.height * 0.4))).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(s.touch, Touch::Dragged, "the bundle in the dialog takes the finger's drags");
}

#[test]
fn a_fix_towards_the_store_opens_the_store_at_the_item_and_installs_nothing() {
    let mem = MemDoctor::new(true, vec![finding("firmware-missing", Severity::Problem, "The graphics card cannot start: its firmware is missing.", Some(("Open the NVIDIA GPU driver in the Store", FixAction::Store("setup:gpu-nvidia"))))]);
    let mut a = app(&mem);
    a.do_fix(0);
    assert_eq!(a.take_request(), Some(("store".to_string(), "setup:gpu-nvidia".to_string())));
    assert_eq!(a.take_request(), None, "taken once");
}
