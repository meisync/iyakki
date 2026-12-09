//! The behaviour tests of INBOX as an SDK app. The tests of the older tile (`iyakki-tile-inbox`, `src/fake_tests.rs`) that are about the notifications, the tasks and
//! the approvals are ported onto `Host` and `MemInbox` (the first block, named after theirs); the ones about a secret request, the browser questions, trusting devices
//! and the calendar belong to what this app does not do yet (rows F-SDK-1002 to F-SDK-1004). Then what the SDK adds: every control named, inside the pane and 44 high on
//! touch at three sizes and text 1x and 3x on every page, the source rules, golden frames at three sizes and Material skins, and the shared scroll harness.

use std::path::Path;

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::Role;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Phase, UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::inbox::{InboxPort, Link, MemInbox, DEMO_NOW};
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;

use super::*;

const SIZES: [(&str, u32, u32); 3] = [("360x740", 360, 740), ("800x480", 800, 480), ("1280x720", 1280, 720)];

fn host_look(mem: &MemInbox, look: Look, w: u32, h: u32) -> Host<InboxApp> {
    Host::new(InboxApp::new(Box::new(mem.clone())), Look { motion: iyakki_ui_sdk::look::Motion::Reduced, ..look }, Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

fn host(mem: &MemInbox) -> Host<InboxApp> {
    host_look(mem, Look::default(), 1280, 900)
}

fn center_of(l: &DisplayList, name: &str) -> (f32, f32) {
    l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).unwrap_or_else(|| panic!("no control named {name}: {:?}", names(l)))
}

fn tap(h: &mut Host<InboxApp>, name: &str) {
    let l = h.record();
    let (x, y) = center_of(&l, name);
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

fn key(h: &mut Host<InboxApp>, c: char) -> Flow {
    h.event(&UiEvent::Key(UiKey::Char(c)))
}

fn press(h: &mut Host<InboxApp>, k: UiKey) -> Flow {
    h.event(&UiEvent::Key(k))
}

fn typed(h: &mut Host<InboxApp>, s: &str) {
    h.event(&UiEvent::Text(s.into()));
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

fn approval(call: &str) -> PendingApproval {
    PendingApproval { run_id: "r1".into(), user: "ada".into(), prompt: "tidy up".into(), call_id: call.into(), tool: "write_file".into(), summary: "write notes.txt".into(), detail: "line one\nline two".into(), risk: "medium", since: DEMO_NOW - 60 }
}

fn titles(h: &Host<InboxApp>) -> Vec<String> {
    h.app.notifications().iter().map(|n| n.title.clone()).collect()
}

mod asked;

// ---- the tests of the older tile ----

#[test]
fn notes_are_read_flagged_snoozed_and_opened_and_each_change_writes_its_audit_line() {
    let mem = MemInbox::empty();
    mem.add_note_at(Kind::Info, "oldest", "body", "x", None, DEMO_NOW - 300);
    mem.add_note_at(Kind::Device, "middle", "", "scan", Some(Link::new("scan", "aa:bb")), DEMO_NOW - 200);
    mem.add_note_at(Kind::Reminder, "newest", "", "calendar", None, DEMO_NOW - 100);
    let mut h = host(&mem);
    assert_eq!(titles(&h), ["newest", "middle", "oldest"]);
    key(&mut h, 'r');
    assert!(h.app.notifications()[0].read);
    press(&mut h, UiKey::Down);
    key(&mut h, 'f');
    assert!(h.app.notifications()[1].flagged);
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.take_request(), Some(("scan".into(), "aa:bb".into())));
    key(&mut h, 's');
    assert_eq!(h.app.notifications().len(), 2, "snoozed is hidden");
    assert_eq!(h.app.snoozed(), 1);
    assert!(has_text(&h.record(), "1 snoozed note will come back by itself."));
    let log = mem.audit_lines().join("\n");
    for w in ["inbox.read", "inbox.flag", "inbox.open", "inbox.snooze"] {
        assert!(log.contains(w), "{w} missing from {log}");
    }
    // delete asks first
    key(&mut h, 'd');
    assert!(h.app.confirming().is_some() && has_text(&h.record(), "Delete \u{201c}oldest\u{201d}?"));
    key(&mut h, 'n');
    assert_eq!(h.app.notifications().len(), 2);
    key(&mut h, 'd');
    key(&mut h, 'y');
    assert_eq!(h.app.notifications().len(), 1);
    assert!(mem.audit_lines().iter().any(|l| l.starts_with("inbox.delete")));
}

/// F-SDK-2492 (test first): the Tasks page writes a heading, the state in capitals and how many, before each group of tasks, as the older tile does.
#[test]
fn the_tasks_page_writes_a_heading_with_the_state_and_how_many_before_each_group() {
    let mem = MemInbox::empty();
    mem.add_task_full("A", "", None, iyakki_ui_sdk::inbox::Priority::Normal, Status::Pending);
    mem.add_task_full("B", "", None, iyakki_ui_sdk::inbox::Priority::Normal, Status::Pending);
    mem.add_task_full("C", "", None, iyakki_ui_sdk::inbox::Priority::Normal, Status::Doing);
    let mut h = host(&mem);
    key(&mut h, '2');
    let l = h.record();
    assert!(has_text(&l, "PENDING (2)"), "{:?}", l.texts());
    assert!(has_text(&l, "DOING (1)"), "{:?}", l.texts());
    assert!(!has_text(&l, "DONE ("), "no heading for a state with no task");
    // the rows are still reached one by one (a heading is not a row): the arrows move over the three tasks
    assert_eq!(h.app.task_rows().len(), 3);
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Down);
    assert_eq!(h.app.task().unwrap().title, "C");
}

#[test]
fn a_task_is_added_through_the_form_moved_and_deleted_on_the_ports_store() {
    let mem = MemInbox::empty();
    let mut h = host(&mem);
    key(&mut h, '2');
    assert_eq!(h.app.page(), Page::Tasks);
    key(&mut h, 'n');
    assert!(h.app.in_form());
    h.record();
    typed(&mut h, "Pay rent");
    press(&mut h, UiKey::Enter);
    typed(&mut h, "2031-01-05");
    press(&mut h, UiKey::Enter);
    h.app.set_choice(2, 2); // F-SDK-2493: the priority is a choice (low, normal, high), not typed text
    press(&mut h, UiKey::Enter);
    typed(&mut h, "before the 5th");
    press(&mut h, UiKey::Enter);
    assert!(!h.app.in_form(), "{:?}", h.app.status());
    let t = h.app.task_rows()[0].clone();
    assert_eq!((t.title.as_str(), t.priority, t.status, t.notes.as_str()), ("Pay rent", Priority::High, Status::Pending, "before the 5th"));
    assert_eq!(t.due, Some(1_925_337_600 + 86_399), "a date alone is the end of that day");
    assert!(mem.audit_lines().contains(&"inbox.task.add Pay rent".to_string()));
    // a bad date keeps the form open and says why
    key(&mut h, 'n');
    typed(&mut h, "x");
    press(&mut h, UiKey::Enter);
    typed(&mut h, "not a date");
    press(&mut h, UiKey::Enter);
    press(&mut h, UiKey::Enter);
    press(&mut h, UiKey::Enter);
    assert!(h.app.in_form(), "the form stays open for a date it cannot read");
    assert!(h.app.form_error().unwrap().contains("YYYY-MM-DD"), "{:?}", h.app.form_error());
    h.app.set_field(1, "");
    // F-SDK-2493: the priority is a choice field now, so a word that is none of the three cannot be typed (and `set_field` does not touch a choice)
    h.app.set_field(2, "urgent");
    assert_eq!(h.app.form_choice(2), 1, "a choice field ignores typed text; it starts on normal");
    assert!(has_text(&h.record(), "Left and Right change it"), "the field says how it is changed");
    press(&mut h, UiKey::Esc);
    assert_eq!(h.app.task_rows().len(), 1);
    // move it on, then delete it after asking
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.task_rows()[0].status, Status::Doing);
    key(&mut h, 'd');
    assert!(has_text(&h.record(), "Delete the task \u{201c}Pay rent\u{201d}?"));
    key(&mut h, 'y');
    assert!(h.app.task_rows().is_empty());
    assert!(mem.audit_lines().iter().any(|l| l.starts_with("inbox.task.delete")));
}

#[test]
fn approvals_go_to_the_port_one_at_a_time_and_the_audit_line_keeps_the_reason() {
    let mem = MemInbox::empty();
    let mut h = host(&mem);
    key(&mut h, '3');
    assert!(h.app.approval_rows().is_empty());
    mem.set_approvals(vec![approval("c1")]);
    h.tick(1000);
    assert_eq!(h.app.approval_rows().len(), 1);
    let l = h.record();
    assert!(has_control(&l, "Approve") && has_control(&l, "Reject"), "{:?}", names(&l));
    key(&mut h, 'y');
    assert!(h.app.approval_rows().is_empty() && mem.approvals_now().is_empty());
    assert!(mem.audit_lines().contains(&"inbox.approve write_file: write notes.txt".to_string()), "{:?}", mem.audit_lines());
    // reject asks for an optional reason and puts it in the audit line
    mem.set_approvals(vec![approval("c2")]);
    h.tick(2000);
    key(&mut h, 'n');
    assert!(h.app.in_form());
    typed(&mut h, "not that folder");
    press(&mut h, UiKey::Enter);
    assert!(h.app.approval_rows().is_empty());
    assert!(mem.audit_lines().iter().any(|l| l.starts_with("inbox.reject") && l.contains("not that folder")), "{:?}", mem.audit_lines());
    // one answered elsewhere is reported, not repeated
    mem.set_approvals(vec![approval("c3")]);
    h.tick(3000);
    mem.set_approvals(vec![]);
    key(&mut h, 'y');
    assert!(h.app.status().unwrap().0.contains("not waiting any more"), "{:?}", h.app.status());
    assert!(h.app.approval_rows().is_empty());
}

// ---- what the SDK adds ----

#[test]
fn the_buttons_do_what_the_keys_do_on_every_page() {
    let mem = MemInbox::demo();
    let mut h = host(&mem);
    tap(&mut h, "Read or unread");
    assert!(h.app.notifications()[0].read, "the first note (the flagged disk warning) was unread");
    tap(&mut h, "All read");
    assert!(h.app.status().unwrap().0.starts_with("Marked "));
    tap(&mut h, "Clear read");
    assert!(h.app.confirming().is_some());
    key(&mut h, 'y');
    assert_eq!(h.app.notifications().len(), 1, "the flagged note stays");
    tap(&mut h, "Tasks");
    assert_eq!(h.app.page(), Page::Tasks);
    tap(&mut h, "Filter: all");
    assert_eq!((h.app.filter(), h.app.task_rows().len()), (Filter::Open, 2));
    tap(&mut h, "Filter: open");
    assert_eq!((h.app.filter(), h.app.task_rows().len()), (Filter::Done, 1));
    tap(&mut h, "Filter: done");
    assert_eq!(h.app.filter(), Filter::All);
    tap(&mut h, "Pay the invoice");
    tap(&mut h, "Priority");
    assert_eq!(h.app.task().unwrap().priority, Priority::High.cycle());
    tap(&mut h, "Drop");
    assert_eq!(h.app.task().unwrap().status, Status::Dropped);
    tap(&mut h, "Approvals");
    assert_eq!(h.app.approval_rows().len(), 2);
    tap(&mut h, "Details");
    assert!(h.app.details_open() && has_text(&h.record(), "Delete 12 files in Downloads"));
    press(&mut h, UiKey::Esc);
    assert!(!h.app.details_open());
    tap(&mut h, "Approve");
    assert_eq!(h.app.approval_rows().len(), 1);
}

#[test]
fn a_source_is_muted_one_step_at_a_time_and_a_group_says_where_it_opens() {
    let mem = MemInbox::empty();
    mem.add_note_at(Kind::Info, "three scans", "", "scan", None, DEMO_NOW - 10);
    mem.change_notes(|n| n[0].count = 3);
    let mut h = host(&mem);
    key(&mut h, 'm');
    assert_eq!(h.app.status().unwrap().0, "scan: Quiet (panel only). Press m again to change it, or use Settings \u{2192} Notifications.");
    key(&mut h, 'm');
    assert!(h.app.status().unwrap().0.starts_with("scan: Off."));
    assert!(mem.audit_lines().contains(&"inbox.level scan off".to_string()));
    assert!(has_text(&h.record(), "3 notes"));
    // a group opens its own list (F-SDK-1600) and counts as read
    press(&mut h, UiKey::Enter);
    assert!(h.app.open_group().is_some());
}

#[test]
fn a_refusal_from_the_store_is_said_in_words_and_changes_nothing() {
    let mem = MemInbox::demo();
    let mut h = host(&mem);
    mem.fail_with(Some("the inbox file is read-only"));
    key(&mut h, 'f');
    assert_eq!(h.app.status().unwrap(), &("the inbox file is read-only".to_string(), false));
    key(&mut h, '2');
    key(&mut h, 'x');
    assert!(h.app.status().unwrap().0.contains("read-only") && h.app.task().unwrap().status != Status::Dropped);
}

#[test]
fn what_arrives_while_it_is_open_shows_up_on_the_heartbeat_but_not_under_a_form() {
    let mem = MemInbox::empty();
    let mut h = host(&mem);
    assert!(h.app.notifications().is_empty());
    assert!(has_text(&h.record(), "Nothing needs your attention."));
    mem.add_note_at(Kind::Error, "disk failing", "", "system", None, DEMO_NOW - 5);
    h.tick(1000);
    assert_eq!(titles(&h), ["disk failing"]);
    key(&mut h, '2');
    key(&mut h, 'n');
    mem.add_note_at(Kind::Info, "later", "", "x", None, DEMO_NOW - 4);
    h.tick(2000);
    assert_eq!(h.app.notifications().len(), 1, "nothing is read again under a form");
    press(&mut h, UiKey::Esc);
    h.tick(3000);
    assert_eq!(h.app.notifications().len(), 2);
}

#[test]
fn id_title_hint_and_help_are_the_apps_own_words() {
    let mut a = InboxApp::new(Box::new(MemInbox::demo()));
    assert_eq!((a.id(), a.title().as_str()), ("inbox", "Inbox"));
    assert!(a.hint().contains("A all read") && a.wants_all_keys() && !a.wants_keyboard());
    a.goto(Page::Tasks);
    assert!(a.hint().contains("f filter"));
    a.new_task();
    assert!(a.hint().contains("Esc cancel") && a.wants_keyboard());
    assert_eq!(a.help().len(), HELP.len());
}

#[test]
fn every_control_is_named_inside_the_pane_and_big_enough_at_every_size_and_text_size_on_every_page() {
    for (_, w, hh) in SIZES {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                for screen in ["notes", "tasks", "approvals", "confirm", "form", "reject", "details"] {
                    // KI-1300: a Material form taller than the pane registers the controls of its scrolled-out fields at text 3x (the SDK form, not this app)
                    if screen == "form" && scale > 1.0 {
                        continue;
                    }
                    let mem = MemInbox::demo();
                    let mut h = host_look(&mem, Look::default(), w, hh);
                    h.touch = touch;
                    h.text_scale = scale;
                    match screen {
                        "tasks" => h.app.goto(Page::Tasks),
                        "approvals" => h.app.goto(Page::Approvals),
                        "confirm" => h.app.note_action('d'),
                        "form" => {
                            h.app.goto(Page::Tasks);
                            h.app.new_task();
                        }
                        "reject" => {
                            h.app.goto(Page::Approvals);
                            h.app.ask_reject();
                        }
                        "details" => {
                            h.app.goto(Page::Approvals);
                            h.app.open_details();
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
    for bad in ["rgb(", "rgba(", "Color::new(", "std::fs", "std::net", "std::process", "std::thread", "iyakki_uikit", "iyakki_agent", "iyakki_shell", "iyakki_tile", "iyakki_shared", "iyakki_clock", "\"/proc", "\"/sys", "\"/dev"] {
        assert!(!code.contains(bad), "src/lib.rs contains `{bad}`: colours come from cx.colors(), the inbox and the clock only through a port");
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
    assert!(manifest.contains(&format!("id = \"{ID}\"")) && manifest.contains("ports = [\"inbox\"]"));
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
    let mem = MemInbox::demo();
    out.push(("notifications", host_look(&mem, look.clone(), w, hh).record()));
    let mut h = host_look(&mem, look.clone(), w, hh);
    h.app.goto(Page::Tasks);
    out.push(("tasks", h.record()));
    let mut h = host_look(&mem, look.clone(), w, hh);
    h.app.goto(Page::Approvals);
    out.push(("approvals", h.record()));
    h.app.open_details();
    out.push(("details", h.record()));
    let mut h = host_look(&mem, look.clone(), w, hh);
    h.app.goto(Page::Tasks);
    h.app.new_task();
    out.push(("form", h.record()));
    let mut h = host_look(&mem, look, w, hh);
    h.app.note_action('d');
    out.push(("confirm", h.record()));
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
            if *kind == "notifications" || *kind == "form" {
                golden(&dir, &format!("{kind}-{key_name}"), "800x480", &f.to_text());
            }
            assert_ne!(c.to_text(), f.to_text(), "{key_name} {kind}: the skin changes how the page is drawn");
        }
    }
}

// ---- the shared scroll harness (F-SDK-870): long lists on a short pane

/// F-SDK-740 (lane LD): a finger drags the long list of notes, and the oldest note can be reached.
#[test]
fn a_finger_drag_scrolls_the_notes_and_the_last_note_can_be_reached() {
    use iyakki_ui_sdk::scrolltest::{check, finger_to_end, Probe, Touch};
    let mem = MemInbox::empty();
    for i in 0..60 {
        mem.add_note_at(Kind::Info, &format!("note {i}"), "body", "x", None, DEMO_NOW - 10 * i as i64);
    }
    let mut h = host_look(&mem, Look::default(), 800, 400);
    let l = h.record();
    let area = || iyakki_ui_sdk::geom::Rect::new(0.0, l.height * 0.7, l.width, l.height * 0.25);
    let s = check(&mut h, &Probe::new("the notes", area())).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(s.touch, Touch::Dragged, "the notes take the finger's drags");
    let n = finger_to_end(&mut h, &Probe::new("the notes", area()), "note 59").unwrap_or_else(|e| panic!("{e}"));
    assert!(n > 1, "{n}");
}

#[test]
fn a_long_list_of_notes_scrolls_by_wheel_trackpad_keys_and_a_finger() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let mem = MemInbox::empty();
    for i in 0..60 {
        mem.add_note_at(Kind::Info, &format!("note {i}"), "body", "x", None, DEMO_NOW - 10 * i as i64);
    }
    let mut h = host_look(&mem, Look::default(), 800, 400);
    let l = h.record();
    let s = check(&mut h, &Probe::new("the notes", iyakki_ui_sdk::geom::Rect::new(0.0, l.height * 0.7, l.width, l.height * 0.25)).with_keys()).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
}

#[test]
fn a_long_list_of_tasks_scrolls_by_wheel_and_trackpad() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let mem = MemInbox::empty();
    for i in 0..60 {
        mem.add_task_full(&format!("task {i}"), "", None, Priority::Normal, Status::Pending);
    }
    let mut h = host_look(&mem, Look::default(), 800, 400);
    h.app.goto(Page::Tasks);
    let l = h.record();
    let s = check(&mut h, &Probe::new("the tasks", iyakki_ui_sdk::geom::Rect::new(0.0, l.height * 0.7, l.width, l.height * 0.25))).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
}

#[test]
fn a_long_list_of_approvals_scrolls_by_wheel_and_trackpad() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let mem = MemInbox::empty();
    mem.set_approvals((0..40).map(|i| approval(&format!("c{i}"))).collect());
    let mut h = host_look(&mem, Look::default(), 800, 400);
    h.app.goto(Page::Approvals);
    let l = h.record();
    let s = check(&mut h, &Probe::new("the approvals", iyakki_ui_sdk::geom::Rect::new(0.0, l.height * 0.7, l.width, l.height * 0.25))).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
}

// ---- groups, the calendar, trusting devices and the chat tools (F-SDK-1600)

fn device_group(mem: &MemInbox) -> String {
    let id = mem.add_note_at(Kind::Device, "new devices on your network", "", "devices", Some(Link { app: "mesh".into(), id: "aa:01".into() }), DEMO_NOW - 10);
    mem.change_notes(|n| {
        let g = n.iter_mut().find(|x| x.id == id).unwrap();
        g.count = 3;
        g.items = vec![
            iyakki_ui_sdk::inbox::Item { time: DEMO_NOW - 300, text: "printer joined".into(), id: "aa:01".into() },
            iyakki_ui_sdk::inbox::Item { time: DEMO_NOW - 200, text: "phone joined".into(), id: "aa:02".into() },
            iyakki_ui_sdk::inbox::Item { time: DEMO_NOW - 100, text: "tv joined".into(), id: "aa:03".into() },
        ];
    });
    id
}

#[test]
fn a_group_opens_its_list_newest_first_and_the_open_one_goes_to_its_app() {
    let mem = MemInbox::empty();
    let id = device_group(&mem);
    let mut h = host(&mem);
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.open_group(), Some(id.as_str()));
    assert_eq!(h.app.group_lines(), vec!["tv joined".to_string(), "phone joined".to_string(), "printer joined".to_string()]);
    assert!(mem.notes_now()[0].read, "looking at a group counts as reading it");
    let l = h.record();
    assert!(has_text(&l, "tv joined") && has_control(&l, "Close group") && has_control(&l, "Clear group") && has_control(&l, "Mute source"));
    assert!(!has_control(&l, "Trust all"), "only an administrator is offered to trust");
    press(&mut h, UiKey::Down);
    assert_eq!(h.app.selected(), 1);
    // Enter opens the chosen line in the app the group's link names, with that line's own id
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.open_group(), None);
    let mut app = h;
    assert_eq!(iyakki_ui_sdk::app::UiApp::take_request(&mut app.app), Some(("mesh".into(), "aa:02".into())));
}

#[test]
fn a_group_is_closed_by_esc_and_by_its_button_and_a_note_row_still_works_after() {
    let mem = MemInbox::empty();
    device_group(&mem);
    let mut h = host(&mem);
    press(&mut h, UiKey::Enter);
    press(&mut h, UiKey::Esc);
    assert_eq!(h.app.open_group(), None);
    press(&mut h, UiKey::Enter);
    tap(&mut h, "Close group");
    assert_eq!(h.app.open_group(), None);
    let l = h.record();
    assert!(has_control(&l, "Add to calendar"));
}

#[test]
fn clearing_a_group_asks_in_words_with_the_count_and_the_group_goes() {
    let mem = MemInbox::empty();
    device_group(&mem);
    let mut h = host(&mem);
    press(&mut h, UiKey::Enter);
    key(&mut h, 'g');
    assert!(h.app.confirming().is_some());
    let l = h.record();
    assert!(has_text(&l, "Clear this group: 3 notifications"), "{:?}", l.texts());
    key(&mut h, 'n');
    assert_eq!(mem.notes_now().len(), 1, "no changes without the yes");
    key(&mut h, 'g');
    key(&mut h, 'y');
    assert!(mem.notes_now().is_empty());
    assert_eq!(h.app.open_group(), None);
}

#[test]
fn only_an_administrator_trusts_the_devices_of_a_note_and_a_refusal_is_said() {
    let mem = MemInbox::empty();
    let id = device_group(&mem);
    let mut h = host(&mem);
    key(&mut h, 't');
    assert_eq!(h.app.status().unwrap(), &("Only an administrator can trust devices.".to_string(), false));
    assert!(mem.trusted_devices().is_empty());
    mem.set_admin(true);
    key(&mut h, 't');
    assert_eq!(h.app.status().unwrap().0, "Trusted 3 devices.");
    assert_eq!(mem.trusted_devices(), vec!["aa:01".to_string(), "aa:02".to_string(), "aa:03".to_string()]);
    assert!(mem.audit_lines().contains(&"inbox.trust_devices 3".to_string()));
    assert!(mem.notes_now().iter().find(|n| n.id == id).unwrap().read);
    // a note that is not about devices cannot trust anything; ignore trusts nothing
    let other = mem.add_note_at(Kind::Info, "hello", "", "x", None, DEMO_NOW - 5);
    let mut h2 = host(&mem);
    h2.app.choose(h2.app.notifications().iter().position(|n| n.id == other).unwrap());
    key(&mut h2, 't');
    assert!(h2.app.status().unwrap().0.contains("Only a note about new devices"));
    let mem3 = MemInbox::empty();
    device_group(&mem3);
    mem3.set_admin(true);
    let mut h3 = host(&mem3);
    key(&mut h3, 'i');
    assert!(h3.app.status().unwrap().0.starts_with("Ignored") && mem3.trusted_devices().is_empty());
    // a port that cannot reach the device watch says so
    let mem4 = MemInbox::empty();
    device_group(&mem4);
    mem4.set_admin(true);
    mem4.fail_with(Some("the device watch is off"));
    let mut h4 = host(&mem4);
    key(&mut h4, 't');
    assert_eq!(h4.app.status().unwrap().0, "the device watch is off");
}

#[test]
fn add_to_the_calendar_is_a_form_with_tomorrow_filled_in_and_a_bad_date_stays_in_the_form() {
    let mem = MemInbox::empty();
    mem.add_note_at(Kind::Info, "Dentist on Friday", "bring the card", "mail", None, DEMO_NOW - 5);
    let mut h = host(&mem);
    key(&mut h, 'c');
    assert!(h.app.in_form());
    let l = h.record();
    assert!(has_text(&l, "Add to the calendar"), "{:?}", l.texts());
    h.app.set_field(1, "not a date");
    h.app.submit_form();
    assert!(h.app.in_form() && h.app.form_error().is_some());
    assert!(mem.calendar_events().is_empty());
    h.app.set_field(1, "2026-12-14");
    h.app.set_field(2, "09:30");
    h.app.submit_form();
    assert!(!h.app.in_form());
    let ev = mem.calendar_events();
    assert_eq!(ev.len(), 1);
    assert_eq!((ev[0].0.as_str(), ev[0].2.as_str()), ("Dentist on Friday", "bring the card"));
    assert_eq!(InboxPort::show_time(&mut MemInbox::empty(), ev[0].1), "2026-12-14 09:30");
    assert!(mem.audit_lines().contains(&"inbox.calendar Dentist on Friday".to_string()));
    assert_eq!(h.app.status().unwrap(), &("Added to the calendar.".to_string(), true));
    // the tomorrow of the form is a day after the clock
    key(&mut h, 'c');
    assert_eq!(h.app.form_value(1), "2026-11-29", "tomorrow of the clock (DEMO_NOW is 2026-11-28)");
    assert_eq!(h.app.form_value(2), "09:00");
}

#[test]
fn a_reminder_is_opened_in_the_calendar_not_added_twice() {
    let mem = MemInbox::empty();
    mem.add_note_at(Kind::Reminder, "Stand-up", "", "calendar", Some(Link { app: "calendar".into(), id: "e1".into() }), DEMO_NOW - 5);
    let mut h = host(&mem);
    key(&mut h, 'c');
    assert!(!h.app.in_form());
    assert_eq!(iyakki_ui_sdk::app::UiApp::take_request(&mut h.app), Some(("calendar".into(), "e1".into())));
}

fn call(h: &mut Host<InboxApp>, tool: &str, args: &str) -> Result<String, String> {
    h.app.run_tool(tool, args)
}

#[test]
fn every_tool_that_changes_something_asks_and_every_read_does_not() {
    let ask: Vec<(String, bool)> = tool_specs().into_iter().map(|t| (t.name, t.ask)).collect();
    let reads = ["inbox_notes_list", "inbox_group_lines", "inbox_tasks_list", "inbox_approvals_list", "inbox_questions_list", "inbox_secret_open", "inbox_browser_open"];
    for (n, a) in &ask {
        assert_eq!(*a, !reads.contains(&n.as_str()), "{n}");
    }
    assert_eq!(ask.len(), 16);
}

#[test]
fn the_tools_for_the_notes_do_what_the_buttons_do() {
    let mem = MemInbox::empty();
    let gid = device_group(&mem);
    let nid = mem.add_note_at(Kind::Info, "Dentist on Friday", "bring the card", "mail", None, DEMO_NOW - 5);
    let mut h = host(&mem);
    let list = call(&mut h, "inbox_notes_list", "{}").unwrap();
    assert!(list.contains(&format!("{gid}: unread device new devices on your network (3 notes)")), "{list}");
    assert_eq!(call(&mut h, "inbox_group_lines", &format!("{{\"id\":\"{gid}\"}}")).unwrap(), "tv joined\nphone joined\nprinter joined");
    assert!(call(&mut h, "inbox_group_lines", "{\"id\":\"zz\"}").is_err());
    // mute: the same step as the m key
    assert!(call(&mut h, "inbox_note_mute", &format!("{{\"id\":\"{nid}\"}}")).unwrap().starts_with("mail: Quiet"));
    // calendar
    let args = format!("{{\"id\":\"{nid}\",\"date\":\"2026-12-14\",\"time\":\"09:30\"}}");
    assert_eq!(call(&mut h, "inbox_note_calendar", &args).unwrap(), "Added to the calendar.");
    assert_eq!(mem.calendar_events()[0].0, "Dentist on Friday");
    assert!(call(&mut h, "inbox_note_calendar", &format!("{{\"id\":\"{nid}\",\"date\":\"soon\",\"time\":\"09:30\"}}")).is_err());
    // trust needs an administrator
    assert_eq!(call(&mut h, "inbox_note_trust", &format!("{{\"id\":\"{gid}\"}}")).unwrap_err(), "Only an administrator can trust devices.");
    mem.set_admin(true);
    assert_eq!(call(&mut h, "inbox_note_trust", &format!("{{\"id\":\"{gid}\"}}")).unwrap(), "Trusted 3 devices.");
    assert_eq!(call(&mut h, "inbox_note_ignore", &format!("{{\"id\":\"{nid}\"}}")).unwrap_err(), "Only a note about new devices can be ignored this way.");
    assert!(call(&mut h, "inbox_note_mute", "{\"id\":\"nope\"}").is_err());
    assert!(call(&mut h, "nothing", "{}").is_err());
    assert!(call(&mut h, "inbox_notes_list", "not json").is_err());
}

#[test]
fn the_tools_for_the_tasks_add_move_prioritise_and_delete_through_the_same_calls() {
    let mem = MemInbox::empty();
    let mut h = host(&mem);
    assert_eq!(call(&mut h, "inbox_tasks_list", "{}").unwrap(), "No tasks.");
    assert_eq!(call(&mut h, "inbox_task_add", "{\"title\":\"Pay rent\",\"due\":\"2026-12-01\",\"priority\":\"high\"}").unwrap(), "Task added: Pay rent.");
    assert!(call(&mut h, "inbox_task_add", "{\"title\":\"x\",\"priority\":\"urgent\"}").is_err());
    assert!(call(&mut h, "inbox_task_add", "{\"title\":\"  \"}").is_err());
    let id = mem.tasks_now()[0].id.clone();
    let list = call(&mut h, "inbox_tasks_list", "{}").unwrap();
    assert!(list.contains(&format!("{id}: pending, high, due 2026-12-01 23:59: Pay rent")), "{list}");
    assert_eq!(call(&mut h, "inbox_task_move", &format!("{{\"id\":\"{id}\",\"state\":\"doing\"}}")).unwrap(), "\u{201c}Pay rent\u{201d} is now doing.");
    assert!(call(&mut h, "inbox_task_move", &format!("{{\"id\":\"{id}\",\"state\":\"flying\"}}")).is_err());
    assert!(call(&mut h, "inbox_task_priority", &format!("{{\"id\":\"{id}\"}}")).unwrap().starts_with("Priority of"));
    assert_ne!(mem.tasks_now()[0].priority, iyakki_ui_sdk::inbox::Priority::High);
    assert_eq!(call(&mut h, "inbox_task_delete", &format!("{{\"id\":\"{id}\"}}")).unwrap(), "Task deleted.");
    assert!(mem.tasks_now().is_empty());
    assert!(call(&mut h, "inbox_task_delete", &format!("{{\"id\":\"{id}\"}}")).is_err());
    mem.fail_with(Some("the inbox file is read-only"));
    assert_eq!(call(&mut h, "inbox_task_add", "{\"title\":\"y\"}").unwrap_err(), "the inbox file is read-only");
}

#[test]
fn the_approvals_list_names_each_call_and_nothing_decides_for_the_person() {
    let mem = MemInbox::demo();
    let mut h = host(&mem);
    let list = call(&mut h, "inbox_approvals_list", "{}").unwrap();
    assert!(list.contains("r1/c1: files_delete (high risk): Delete 12 files in Downloads") && list.contains("r2/c2"), "{list}");
    assert!(!tool_specs().iter().any(|t| t.name.contains("approve") || t.name.contains("decide")), "approving is the person's own, one call at a time (the core has approvals_decide with its card)");
    assert_eq!(mem.approvals_now().len(), 2);
}

#[test]
fn a_long_group_scrolls_by_wheel_trackpad_keys_and_a_finger() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let mem = MemInbox::empty();
    let id = mem.add_note_at(Kind::Device, "new devices", "", "devices", None, DEMO_NOW - 10);
    mem.change_notes(|n| {
        let g = n.iter_mut().find(|x| x.id == id).unwrap();
        g.count = 120;
        g.items = (0..120).map(|i| iyakki_ui_sdk::inbox::Item { time: DEMO_NOW - i, text: format!("device {i} joined"), id: format!("aa:{i:02x}") }).collect();
    });
    let mut h = host_look(&mem, Look::default(), 360, 740);
    press(&mut h, UiKey::Enter);
    let l = h.record();
    let area = iyakki_ui_sdk::geom::Rect::new(0.0, l.height * 0.5, l.width, l.height * 0.4);
    let s = check(&mut h, &Probe::new("the group list", area).with_keys()).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end >= 1, "{s:?}");
}

// ---- the WASM tile starts without asking (F-SDK-2484)

#[test]
fn a_deferred_app_holds_nothing_while_it_is_made_and_reads_the_inbox_at_its_first_heartbeat() {
    let mem = MemInbox::demo();
    let app = InboxApp::deferred(Box::new(mem.clone()));
    assert!(app.notes.is_empty() && app.tasks.is_empty() && app.approvals.is_empty(), "nothing is read while the module is made");
    let mut h = Host::new(app, Look { motion: iyakki_ui_sdk::look::Motion::Reduced, ..Look::default() }, Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    h.event(&UiEvent::Tick);
    assert!(!h.app.notes.is_empty() && !h.app.tasks.is_empty() && !h.app.approvals.is_empty(), "the first heartbeat reads the notes, the tasks and the approvals");
}

/// F-SDK-7495 (F-SDK-284, lane W4-W2, test first): the keyboard walk reaches every button and tab of INBOX. Key decision: Tab used to step the pages; the digits
/// 1 to 3 still jump to a page and each page tab is a control the walk visits, so Tab is the host's walk key here. The walk is not offered while a form is open
/// (`wants_keyboard`), so Tab still moves between the fields of the secret form. Added with the `wants_walk` line in `lib.rs`; remove both together.
#[test]
fn the_keyboard_walk_reaches_every_button_and_tab() {
    let mut h = host(&MemInbox::demo());
    h.event(&UiEvent::Tick);
    let frame = h.record();
    let mut names: Vec<String> = Vec::new();
    for op in &frame.ops {
        if let Op::Hit(_, hit) = op {
            if matches!(hit.role, Role::Button | Role::Tab) && hit.state & iyakki_ui_sdk::canvas::Hit::DISABLED == 0 && !names.contains(&hit.name) {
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

// F-SDK-811b: the confirm card, the details card and the question card are kept until their exit has been seen
fn full_motion_host(mem: &MemInbox) -> Host<InboxApp> {
    let mut h = host(mem);
    h.set_look(Look { motion: iyakki_ui_sdk::look::Motion::Full, ..Look::default() });
    h
}

fn full_motion_host_on_a_delete_card(mem: &MemInbox) -> Host<InboxApp> {
    let mut h = full_motion_host(mem);
    key(&mut h, 'd');
    assert!(h.app.confirming().is_some());
    h.tick(1000);
    let _ = h.record();
    h
}

#[test]
fn a_cancelled_delete_card_fades_out_and_is_dropped_when_closed() {
    let mem = MemInbox::demo();
    let mut h = full_motion_host_on_a_delete_card(&mem);
    let n = h.app.notifications().len();
    h.tick(1050);
    key(&mut h, 'n');
    h.tick(1060);
    assert!(has_text(&h.record(), "Delete \u{201c}Disk almost full\u{201d}?"), "the card vanished at the answer: no exit was seen");
    h.tick(9000);
    assert!(!has_text(&h.record(), "Delete \u{201c}Disk almost full\u{201d}?"), "the card stayed after its exit");
    assert!(h.app.confirming().is_none() && h.app.notifications().len() == n);
}

#[test]
fn a_confirmed_delete_runs_at_once_and_the_card_fades_out_after() {
    let mem = MemInbox::demo();
    let mut h = full_motion_host_on_a_delete_card(&mem);
    let n = h.app.notifications().len();
    h.tick(1050);
    key(&mut h, 'y');
    h.tick(1060);
    assert_eq!(h.app.notifications().len(), n - 1, "the delete waited for the fade");
    assert!(has_text(&h.record(), "Delete \u{201c}Disk almost full\u{201d}?"));
    h.tick(9000);
    assert!(!has_text(&h.record(), "Delete \u{201c}Disk almost full\u{201d}?"));
}

#[test]
fn the_details_card_fades_out_after_it_is_closed() {
    let mem = MemInbox::demo();
    let mut h = full_motion_host(&mem);
    h.app.goto(Page::Approvals);
    h.app.open_details();
    assert!(h.app.details_open());
    h.tick(1000);
    let _ = h.record();
    h.tick(1050);
    press(&mut h, UiKey::Esc);
    h.tick(1060);
    assert!(has_text(&h.record(), "Approval details"), "the card vanished at the answer: no exit was seen");
    h.tick(9000);
    assert!(!has_text(&h.record(), "Approval details"), "the card stayed after its exit");
}

#[test]
fn a_cancelled_browser_question_card_fades_out_and_is_dropped_when_closed() {
    use iyakki_ui_sdk::inbox::{Answer, ConsentKind};
    let mem = MemInbox::empty();
    mem.add_browser_question(ConsentKind::Handover, "shop.example", "Your turn: enter the code", "Type the code.", &[(Answer::Continue, "Continue"), (Answer::NotNow, "Cancel")]);
    let mut h = full_motion_host(&mem);
    h.app.goto(Page::Approvals);
    let r = h.app.port.browser_questions().remove(0);
    h.app.open_question(r);
    h.tick(1000);
    let _ = h.record();
    h.tick(1050);
    key(&mut h, '2');
    h.tick(1060);
    assert!(has_text(&h.record(), "Your turn: enter the code"), "the card vanished at the answer: no exit was seen");
    h.tick(9000);
    assert!(!has_text(&h.record(), "Your turn: enter the code"), "the card stayed after its exit");
}
