//! The behaviour tests of RUNS as an SDK app. The ten tests of the older tile (`iyakki-tile-runs`, `src/lib.rs`) are ported one by one onto `Host` and
//! `MemRuns` (the first ten below, named after theirs); then what the SDK adds: the keys (a printable key is a filter key only after `/` or a tap on
//! Search), no key for Stop, Approve or Deny, the limits of what is read, every control named inside the pane and big enough at three sizes and text
//! 1x and 3x on both screens, the source rules and golden frames. The comparison with the older tile is in `tests/parity.rs`.

use std::path::Path;

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::Role;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Phase, UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::runs::{MemRuns, Pending, RunRow, RunView, MAX_LINES, MAX_PENDING, MAX_RUNS, MAX_SUMMARY};
use iyakki_ui_sdk::theme::ThemeId;

use super::{RunsApp, HELP, HINT, ID};

mod more;

const SIZES: [(&str, u32, u32); 3] = [("phone", 360, 740), ("tablet", 800, 480), ("desktop", 1280, 720)];

fn list_of(n: usize) -> Vec<RunRow> {
    (0..n).map(|i| RunRow::new(&format!("r{i}"), if i == 0 { "running" } else { "done" }, &format!("task number {i}"))).collect()
}

fn host(mem: &MemRuns, w: u32, h: u32) -> Host<RunsApp> {
    Host::new(RunsApp::new(Box::new(mem.clone())), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

fn center_of(l: &DisplayList, name: &str) -> (f32, f32) {
    l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).unwrap_or_else(|| panic!("no control named {name}: {:?}", l.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>()))
}

fn tap(h: &mut Host<RunsApp>, name: &str) {
    let l = h.record();
    let (x, y) = center_of(&l, name);
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

fn key(h: &mut Host<RunsApp>, c: char) -> Flow {
    h.event(&UiEvent::Key(UiKey::Char(c)))
}

fn has_text(l: &DisplayList, part: &str) -> bool {
    l.texts().iter().any(|t| t.contains(part))
}

fn has_control(l: &DisplayList, name: &str) -> bool {
    l.a11y().iter().any(|n| n.name == name)
}

fn calls_of(mem: &MemRuns, method: &str) -> usize {
    mem.calls().iter().filter(|c| c.0 == method).count()
}

/// A run that goes on with two questions waiting, opened.
fn open_with_question(mem: &MemRuns, w: u32, h: u32) -> Host<RunsApp> {
    mem.set_rows(list_of(2));
    mem.set_view(RunView::new("r0", "running", &["you: clean up"]).asking(vec![Pending::new("c9", "run_command", "delete the old files"), Pending::new("c10", "web_fetch", "fetch a page")]));
    let mut hst = host(mem, w, h);
    tap(&mut hst, "task number 0");
    hst
}

// ---- the tests of the older tile, ported (same names) ----

#[test]
fn the_list_shows_each_run_with_its_status_and_a_hit_region_per_row() {
    let mem = MemRuns::new();
    mem.set_rows(list_of(3));
    let mut h = host(&mem, 1280, 720);
    let l = h.record();
    for want in ["RUNS", "task number 0", "running", "done"] {
        assert!(l.texts().contains(&want), "{want} in {:?}", l.texts());
    }
    let rows: Vec<String> = l.a11y().into_iter().filter(|n| n.role == Role::ListItem).map(|n| n.name).collect();
    assert_eq!(rows, vec!["task number 0", "task number 1", "task number 2"]);
    assert!(has_control(&l, "Refresh"), "the Refresh button");
    assert!(!has_control(&l, "Up") && !has_control(&l, "Down") && !has_control(&l, "Back"), "no scroll or back buttons on a short list");
}

#[test]
fn opening_a_run_reads_it_and_back_returns_to_the_list() {
    let mem = MemRuns::new();
    mem.set_rows(list_of(2));
    mem.set_view(RunView::new("r1", "done", &["you: hello", "answer: it is 4"]));
    let mut h = host(&mem, 1280, 720);
    tap(&mut h, "task number 1");
    assert_eq!(mem.calls().last().unwrap(), &("get".to_string(), "r1".to_string()));
    let l = h.record();
    assert!(l.texts().contains(&"r1") && l.texts().contains(&"done") && l.texts().contains(&"answer: it is 4"), "{:?}", l.texts());
    assert!(has_control(&l, "Back"), "a Back button");
    assert_eq!(h.app.open_run(), Some("r1"));
    tap(&mut h, "Back");
    assert!(h.record().texts().contains(&"RUNS"));
    assert_eq!(mem.calls().last().unwrap().0, "list");
    // a row that is not there is nothing
    let n = mem.calls().len();
    h.event(&UiEvent::Action(100 + 8 + 50));
    assert_eq!((mem.calls().len(), h.app.open_run()), (n, None));
}

#[test]
fn the_open_run_and_the_list_are_read_again_every_three_seconds_of_tick_time_and_not_before() {
    let mem = MemRuns::new();
    let mut h = host(&mem, 1280, 720);
    let n = mem.calls().len();
    h.tick(0);
    h.tick(2900);
    assert_eq!(mem.calls().len(), n, "not before three seconds");
    h.tick(3100);
    assert_eq!(mem.calls().len(), n + 1);
    h.tick(4100);
    assert_eq!(mem.calls().len(), n + 1, "the three seconds count from the read");
    h.tick(7200);
    assert_eq!(mem.calls().len(), n + 2);
    // the open run is read again too, not the list
    mem.set_rows(list_of(1));
    mem.set_view(RunView::new("r0", "running", &["you: go"]));
    let mut h = host(&mem, 1280, 720);
    tap(&mut h, "task number 0");
    let gets = calls_of(&mem, "get");
    h.tick(1000);
    h.tick(3100);
    assert_eq!(calls_of(&mem, "get"), gets + 1);
}

#[test]
fn a_failed_call_is_said_in_a_line_and_the_old_list_stays() {
    let mem = MemRuns::new();
    mem.set_rows(list_of(2));
    let mut h = host(&mem, 1280, 720);
    mem.fail_next("the service did not answer");
    tap(&mut h, "Refresh");
    let l = h.record();
    assert!(l.texts().contains(&"the service did not answer") && l.texts().contains(&"task number 1"), "{:?}", l.texts());
    assert_eq!(h.app.error(), "the service did not answer");
    tap(&mut h, "Refresh");
    assert_eq!(h.app.error(), "", "it clears when the next call works");
    // the very first read failing is a sentence too, not the words "No runs yet."
    let down = MemRuns::new();
    down.fail_next("the service did not answer");
    let mut h = host(&down, 1280, 720);
    let l = h.record();
    assert!(has_text(&l, "the service did not answer") && !has_text(&l, "No runs yet."), "{:?}", l.texts());
    assert!(has_text(&host(&MemRuns::new(), 1280, 720).record(), "No runs yet."));
}

#[test]
fn long_lists_scroll_by_a_page_inside_the_bounds_and_long_text_is_clipped_to_the_width() {
    let mem = MemRuns::new();
    mem.set_rows((0..30).map(|i| RunRow::new(&format!("r{i}"), "done", &format!("{i:02}{}", "x".repeat(200)))).collect());
    let mut h = host(&mem, 360, 300);
    let first = h.record();
    let names = |l: &DisplayList| l.a11y().into_iter().filter(|n| n.role == Role::ListItem).map(|n| n.name).collect::<Vec<_>>();
    for n in first.a11y() {
        assert!(n.rect.x >= 0.0 && n.rect.x + n.rect.w <= 360.5 && n.rect.y + n.rect.h <= 300.5, "`{}` leaves the tile: {:?}", n.name, n.rect);
    }
    assert!(!names(&first).iter().any(|n| n.starts_with("29")));
    for _ in 0..40 {
        h.event(&UiEvent::Key(UiKey::Down));
    }
    assert!(names(&h.record()).iter().any(|n| n.starts_with("29")), "the last page still shows the last rows");
    for _ in 0..40 {
        h.event(&UiEvent::Key(UiKey::Up));
    }
    assert_eq!(names(&h.record()), names(&first));
    // the wheel scrolls the rows too (positive = towards older content)
    h.event(&UiEvent::Wheel(-100));
    assert!(names(&h.record()).iter().any(|n| n.starts_with("29")));
    h.event(&UiEvent::Wheel(100));
    assert_eq!(names(&h.record()), names(&first));
    // the lines of a run scroll by a page with the Up and Down buttons, inside the pane
    let lines: Vec<String> = (0..40).map(|i| format!("line {i:02} {}", "word ".repeat(12))).collect();
    mem.set_view(RunView { id: "r0".into(), status: "done".into(), lines, pending: vec![] });
    let mut h = host(&mem, 360, 400);
    tap(&mut h, &format!("00{}", "x".repeat(200)));
    let l = h.record();
    assert!(has_control(&l, "Up") && has_control(&l, "Down"), "paging buttons when the lines do not fit");
    let top = l.texts().iter().map(|s| s.to_string()).collect::<Vec<_>>();
    for n in l.a11y() {
        assert!(n.rect.y >= 0.0 && n.rect.y + n.rect.h <= 400.5 && n.rect.x + n.rect.w <= 360.5, "`{}` leaves the pane: {:?}", n.name, n.rect);
    }
    tap(&mut h, "Down");
    assert_ne!(h.record().texts().iter().map(|s| s.to_string()).collect::<Vec<_>>(), top);
    for _ in 0..80 {
        tap(&mut h, "Down");
    }
    assert!(has_text(&h.record(), "line 39"), "the last page still shows the last line");
    for _ in 0..80 {
        tap(&mut h, "Up");
    }
    assert_eq!(h.record().texts().iter().map(|s| s.to_string()).collect::<Vec<_>>(), top);
}

#[test]
fn hostile_answers_never_panic_and_a_different_look_changes_the_colours() {
    let mem = MemRuns::new();
    let junk = "\u{0}\u{1}\u{7f} <b>&amp; \u{202e}abc é世界 ".repeat(40);
    mem.set_rows((0..1000).map(|i| RunRow::new(&format!("r{i}"), &junk, if i % 2 == 0 { "" } else { &junk })).collect());
    mem.set_view(RunView::new("r0", &junk, &["", &junk, "\n\n", &"y".repeat(5000)]).asking((0..9).map(|i| Pending::new(&format!("c{i}"), "t", &junk)).collect()));
    for (w, hh) in [(360u32, 740u32), (800, 480), (1280, 720), (40, 40)] {
        for scale in [1.0f32, 3.0] {
            let mut h = host(&mem, w, hh);
            h.text_scale = scale;
            let _ = h.record().to_text();
            if w != 40 {
                tap(&mut h, "(no request text)");
                let _ = h.record().to_text();
            }
        }
    }
    let mut a = host(&mem, 800, 480);
    let mut b = host(&mem, 800, 480);
    b.look.theme = *ThemeId::Light.theme();
    assert_ne!(a.record().to_text(), b.record().to_text());
}

#[test]
fn a_question_of_the_open_run_is_shown_with_approve_and_deny_and_answered_by_a_click() {
    let mem = MemRuns::new();
    let mut h = open_with_question(&mem, 1280, 720);
    let l = h.record();
    assert!(l.texts().iter().any(|s| s.starts_with("asks (1 of 2): delete")), "{:?}", l.texts());
    assert!(has_control(&l, "Approve") && has_control(&l, "Deny"));
    tap(&mut h, "Approve");
    assert_eq!(mem.calls().iter().find(|c| c.0 == "decide").unwrap().1, "r0 c9 approve");
    // the run is read again and the next question is the one shown
    assert!(h.record().texts().iter().any(|s| s.starts_with("asks: fetch a page")), "{:?}", h.record().texts());
    assert_eq!(mem.audit().last().unwrap().0, "runs.tile.decide");
}

#[test]
fn deny_sends_a_no_a_failed_answer_is_said_and_with_no_question_the_buttons_do_nothing() {
    let mem = MemRuns::new();
    let mut h = open_with_question(&mem, 1280, 720);
    tap(&mut h, "Deny");
    assert_eq!(mem.calls().iter().find(|c| c.0 == "decide").unwrap().1, "r0 c9 deny");
    tap(&mut h, "Deny");
    assert!(!has_control(&h.record(), "Approve") && !has_control(&h.record(), "Deny"), "no question left: no buttons");
    let n = mem.calls().len();
    h.event(&UiEvent::Action(7));
    h.event(&UiEvent::Action(8));
    assert_eq!(mem.calls().len(), n, "nothing is sent without a question");
    // a refused answer is said and the question stays
    let mem = MemRuns::new();
    let mut h = open_with_question(&mem, 1280, 720);
    mem.fail_next("the service did not answer");
    tap(&mut h, "Approve");
    assert_eq!(h.app.error(), "the service did not answer");
    assert!(h.record().texts().iter().any(|s| s.starts_with("asks (1 of 2): delete")), "the question stays");
    // on the list screen there are no such buttons at all
    let mem = MemRuns::new();
    mem.set_rows(list_of(1));
    let mut h = host(&mem, 1280, 720);
    let n = mem.calls().len();
    for a in [7, 8, 9] {
        h.event(&UiEvent::Action(a));
    }
    assert_eq!(mem.calls().len(), n);
}

#[test]
fn stop_is_there_only_for_a_run_that_goes_on_and_asks_the_service_to_stop_that_run() {
    let mem = MemRuns::new();
    mem.set_rows(list_of(2));
    mem.set_view(RunView::new("r0", "running", &["you: long job"]));
    let mut h = host(&mem, 1280, 720);
    tap(&mut h, "task number 0");
    assert!(has_control(&h.record(), "Stop"), "Stop while the open run goes on");
    let n = mem.calls().len();
    tap(&mut h, "Stop");
    assert_eq!(mem.calls()[n], ("stop".to_string(), "r0".to_string()));
    let l = h.record();
    assert!(l.texts().contains(&"stopped: you stopped it") && !has_control(&l, "Stop"), "{:?}", l.texts());
    let n = mem.calls().len();
    h.event(&UiEvent::Action(9));
    assert_eq!(mem.calls().len(), n, "a run that is over cannot be stopped again");
    // on the list there is no Stop, and a refusal is one red line
    let mem2 = MemRuns::new();
    mem2.set_rows(list_of(1));
    let mut h2 = host(&mem2, 1280, 720);
    let n = mem2.calls().len();
    h2.event(&UiEvent::Action(9));
    assert!(!has_control(&h2.record(), "Stop") && mem2.calls().len() == n);
    let mem3 = MemRuns::new();
    mem3.set_rows(list_of(2));
    mem3.set_view(RunView::new("r0", "running", &[]));
    let mut h3 = host(&mem3, 1280, 720);
    tap(&mut h3, "task number 0");
    mem3.fail_next("no such run");
    tap(&mut h3, "Stop");
    assert_eq!(h3.app.error(), "no such run");
    assert_eq!(mem3.audit().len(), 0, "a refused stop writes no audit line");
}

// ---- what the SDK adds ----

#[test]
fn a_printable_key_is_a_filter_key_only_after_slash_or_a_tap_on_search() {
    let mem = MemRuns::new();
    mem.set_rows(list_of(3));
    let mut h = host(&mem, 1280, 720);
    h.record();
    // without focus the keys are commands: r reads again, the rest does nothing
    let n = mem.calls().len();
    key(&mut h, 'x');
    key(&mut h, 's');
    key(&mut h, 'a');
    key(&mut h, 'd');
    assert_eq!((mem.calls().len(), h.app.shown().len(), h.app.wants_keyboard()), (n, 3, false));
    key(&mut h, 'r');
    assert_eq!(mem.calls().len(), n + 1);
    // / puts the keys in the filter: r is typed, not a read
    key(&mut h, '/');
    assert!(h.app.wants_keyboard());
    for c in "num 1".chars() {
        key(&mut h, c);
    }
    assert_eq!(h.app.shown(), vec!["task number 1"]);
    key(&mut h, 'r');
    assert_eq!((mem.calls().len(), h.app.shown().len()), (n + 1, 0), "r went into the filter");
    h.event(&UiEvent::Key(UiKey::Backspace));
    assert_eq!(h.event(&UiEvent::Key(UiKey::Esc)), Flow::Stay, "Esc clears the filter first");
    assert_eq!(h.app.shown().len(), 3);
    assert_eq!(h.event(&UiEvent::Key(UiKey::Esc)), Flow::Stay, "then gives the keys back");
    assert!(!h.app.wants_keyboard());
    assert_eq!(h.event(&UiEvent::Key(UiKey::Esc)), Flow::Back, "then leaves");
    // a tap on the Search field and pasted text work too; the filter also reads the status
    tap(&mut h, "Search");
    assert!(h.app.wants_keyboard());
    h.event(&UiEvent::Text("running".into()));
    assert_eq!(h.app.shown(), vec!["task number 0"]);
    assert!(has_control(&h.record(), "Clear"));
}

#[test]
fn enter_and_the_arrows_open_a_run_and_escape_goes_back_one_screen_at_a_time() {
    let mem = MemRuns::new();
    mem.set_rows(list_of(3));
    mem.set_view(RunView::new("r1", "done", &["answer: one"]));
    let mut h = host(&mem, 1280, 720);
    h.record();
    h.event(&UiEvent::Key(UiKey::Down));
    h.event(&UiEvent::Key(UiKey::Enter));
    assert_eq!(h.app.open_run(), Some("r1"));
    assert_eq!(h.app.lines(), ["answer: one".to_string()]);
    assert_eq!(h.event(&UiEvent::Key(UiKey::Esc)), Flow::Stay, "Esc on a run goes to the list");
    assert_eq!(h.app.open_run(), None);
    assert_eq!(h.event(&UiEvent::Key(UiKey::Esc)), Flow::Back, "Esc on the list leaves the app");
    // r on a run reads that run
    h.event(&UiEvent::Key(UiKey::Enter));
    let gets = calls_of(&mem, "get");
    key(&mut h, 'r');
    assert_eq!(calls_of(&mem, "get"), gets + 1);
}

#[test]
fn there_is_no_key_for_stop_approve_or_deny_only_the_persons_tap() {
    let mem = MemRuns::new();
    let mut h = open_with_question(&mem, 1280, 720);
    let n = mem.calls().len();
    for c in ['s', 'a', 'd', 'y', 'n', 'x', ' '] {
        key(&mut h, c);
    }
    for k in [UiKey::Enter, UiKey::Backspace, UiKey::Left, UiKey::Right] {
        h.event(&UiEvent::Key(k));
    }
    assert_eq!(mem.calls().len(), n, "no key asked the service anything");
    assert_eq!(calls_of(&mem, "stop") + calls_of(&mem, "decide"), 0);
}

#[test]
fn what_is_read_is_cut_to_the_limits_of_the_older_tile() {
    let mem = MemRuns::new();
    mem.set_rows((0..(MAX_RUNS + 25)).map(|i| RunRow::new(&format!("r{i}"), "done", "p")).collect());
    mem.set_view(RunView {
        id: "r0".into(),
        status: "running".into(),
        lines: (0..100).map(|i| format!("line {i}")).collect(),
        pending: (0..9).map(|i| Pending::new(&format!("c{i}"), "t", &"s".repeat(500))).chain([Pending::new("", "t", "no call id")]).collect(),
    });
    let mut h = host(&mem, 1280, 720);
    assert_eq!(h.app.runs().len(), MAX_RUNS);
    h.event(&UiEvent::Key(UiKey::Enter));
    assert_eq!(h.app.lines().len(), MAX_LINES);
    assert_eq!(h.app.lines()[0], "line 40", "the last lines are kept");
    assert_eq!(h.app.pending().len(), MAX_PENDING);
    assert!(h.app.pending().iter().all(|p| p.summary.chars().count() == MAX_SUMMARY && !p.call.is_empty()));
}

#[test]
fn an_empty_prompt_still_has_a_name_and_a_port_that_does_not_answer_is_said_in_words() {
    let mem = MemRuns::new();
    mem.set_rows(vec![RunRow::new("r0", "done", "  ")]);
    let mut h = host(&mem, 800, 480);
    assert!(has_control(&h.record(), "(no request text)"));
    let mut e = Host::new(RunsApp::empty(), Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    assert!(has_text(&e.record(), "The runs are not available now."));
}

#[test]
fn every_control_is_named_inside_the_pane_and_big_enough_at_every_size_and_text_size_on_both_screens() {
    for (_, w, h) in SIZES {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                for screen in ["list", "run", "error"] {
                    let mem = MemRuns::new();
                    let mut hst = match screen {
                        "run" => {
                            let mut hh = open_with_question(&mem, w, h);
                            hh.touch = touch;
                            hh.text_scale = scale;
                            hh
                        }
                        _ => {
                            mem.set_rows(list_of(30));
                            if screen == "error" {
                                mem.fail_next("the service did not answer, so this sentence is long enough to need two lines on a phone");
                            }
                            let mut hh = host(&mem, w, h);
                            hh.touch = touch;
                            hh.text_scale = scale;
                            hh
                        }
                    };
                    let l = hst.record();
                    let nodes = l.a11y();
                    let want: &[&str] = match screen {
                        "run" => &["Back", "Stop", "Approve", "Deny"],
                        _ => &["Refresh"],
                    };
                    for name in want {
                        assert!(nodes.iter().any(|n| n.name == *name), "{screen} {w}x{h} text x{scale}: `{name}` in {:?}", nodes.iter().map(|n| n.name.clone()).collect::<Vec<_>>());
                    }
                    if scale == 1.0 {
                        assert!(nodes.iter().any(|n| n.name == "Refresh"), "{screen} {w}x{h}: Refresh");
                    }
                    for n in nodes {
                        assert!(!n.name.is_empty(), "a control has no name at {w}x{h}, text x{scale}");
                        assert!(n.rect.x >= -0.5 && n.rect.y >= -0.5 && n.rect.x + n.rect.w <= w as f32 + 0.5 && n.rect.y + n.rect.h <= h as f32 + 0.5, "`{}` leaves the pane at {screen} {w}x{h}, text x{scale}: {:?}", n.name, n.rect);
                        if touch && matches!(n.role, Role::Button | Role::ListItem | Role::Field) {
                            assert!(n.rect.h >= 44.0 - 0.5, "`{}` is {} high on touch at {screen} {w}x{h}, text x{scale}", n.name, n.rect.h);
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn id_title_hint_and_help_are_the_apps_own_words() {
    let a = RunsApp::new(Box::new(MemRuns::new()));
    assert_eq!((a.id(), a.title().as_str(), a.hint().as_str()), ("runs", "Runs", HINT));
    assert_eq!(a.help().len(), HELP.len());
    assert!(!a.wants_keyboard() && a.dock_status().is_none());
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
    for bad in ["rgb(", "rgba(", "std::fs", "std::net", "std::process", "iyakki_uikit", "iyakki_agent", "iyakki_shell", "iyakki_tile", "\"/proc", "\"/sys", "\"/dev"] {
        assert!(!code.contains(bad), "src/lib.rs contains `{bad}`: colours come from cx.colors(), the machine only through a port");
    }
    let m = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
    let mut in_deps = false;
    for l in m.lines() {
        if l.starts_with('[') {
            in_deps = l.trim() == "[dependencies]";
        } else if in_deps && l.starts_with("iyakki-") {
            assert!(l.starts_with("iyakki-ui-sdk") || l.starts_with("iyakki-sdk-tile"), "Cargo.toml [dependencies] has `{l}`");
        }
    }
    let manifest = std::fs::read_to_string(dir.join("app.toml")).unwrap();
    assert!(manifest.contains(&format!("id = \"{ID}\"")) && manifest.contains("ports = [\"runs\"]"));
}

#[test]
fn the_frames_match_their_golden_files() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for (name, w, h) in SIZES {
        let mem = MemRuns::demo();
        let list = host(&mem, w, h).record().to_text();
        let mut hst = host(&mem, w, h);
        tap(&mut hst, "Tidy the notes folder and delete the old drafts");
        let run = hst.record().to_text();
        for (kind, got) in [("list", list), ("run-with-question", run)] {
            let file = dir.join(format!("{kind}-{name}.txt"));
            if std::env::var("IYAKKI_GOLDEN_WRITE").is_ok_and(|v| v == "1") {
                std::fs::create_dir_all(&dir).unwrap();
                std::fs::write(&file, &got).unwrap();
                continue;
            }
            let Ok(want) = std::fs::read_to_string(&file) else {
                // the first run makes the golden file; read it and commit it (a later run compares against it)
                std::fs::create_dir_all(&dir).unwrap();
                std::fs::write(&file, &got).unwrap();
                eprintln!("wrote {}: read it and commit it", file.display());
                continue;
            };
            assert_eq!(got, want, "the {kind} {name} frame changed; if you meant it, delete tests/golden and run the tests once, then read the diff");
        }
    }
}

// ---- F-SDK-870: the shared scroll harness over the list of runs and over the lines of a run

#[test]
fn the_list_of_runs_and_the_lines_of_a_run_scroll_by_wheel_trackpad_and_keys() {
    use iyakki_ui_sdk::scrolltest::{area_of_prefix, check, Probe};
    let mem = MemRuns::new();
    mem.set_rows((0..40).map(|i| RunRow::new(&format!("r{i}"), "done", &format!("task {i:02}"))).collect());
    let mut h = host(&mem, 360, 300);
    let l = h.record();
    let rows = area_of_prefix(&l, "task ").expect("the list shows rows");
    let s = check(&mut h, &Probe::new("the list of runs", rows).with_keys()).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
    let lines: Vec<String> = (0..60).map(|i| format!("line {i:02} {}", "word ".repeat(12))).collect();
    mem.set_view(RunView { id: "r0".into(), status: "done".into(), lines, pending: vec![] });
    tap(&mut h, "task 00");
    let l = h.record();
    let s = check(&mut h, &Probe::new("the lines of a run", iyakki_ui_sdk::geom::Rect::new(0.0, 0.0, l.width, l.height - 80.0))).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
}
