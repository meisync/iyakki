//! Tests of the bench: every page at the five sizes and two text scales, every control named and big enough, the report round trip on the fake, secrets that
//! never reach the log, marks that persist through the port, and no panic on any event.

use iyakki_ui_sdk::canvas::Role;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Gesture, Mods, Phase, Pointer, UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::size::Metrics;

use super::*;
use crate::model::Mark;

const SIZES: [(f32, f32, bool); 5] = [(320.0, 480.0, true), (360.0, 740.0, true), (800.0, 480.0, false), (1280.0, 720.0, false), (1600.0, 900.0, false)];
const SCALES: [f32; 2] = [1.0, 3.0];

fn host_at(port: &MemReports, w: f32, h: f32, touch: bool, scale: f32) -> Host<WidgetsApp> {
    let mut host = Host::new(WidgetsApp::new(Box::new(port.clone())), Look { motion: iyakki_ui_sdk::look::Motion::Reduced, ..Look::default() }, Arrangement::single(w as u32, h as u32), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    host.touch = touch;
    host.text_scale = scale;
    host.resize(w, h);
    host.tick(1);
    host
}

fn host(port: &MemReports) -> Host<WidgetsApp> {
    host_at(port, 1280.0, 720.0, false, 1.0)
}

fn hits(l: &DisplayList) -> Vec<(Rect, iyakki_ui_sdk::canvas::Hit)> {
    l.ops.iter().filter_map(|o| if let Op::Hit(r, h) = o { Some((*r, h.clone())) } else { None }).collect()
}

fn centre(l: &DisplayList, name: &str) -> (f32, f32) {
    hits(l).into_iter().find(|(_, h)| h.name == name).map(|(r, _)| (r.x + r.w / 2.0, r.y + r.h / 2.0)).unwrap_or_else(|| panic!("no control named {name:?}: {:?}", l.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>()))
}

fn has(h: &mut Host<WidgetsApp>, name: &str) -> bool {
    hits(&h.record()).iter().any(|(_, x)| x.name == name)
}

fn tap(h: &mut Host<WidgetsApp>, name: &str) {
    let l = h.record();
    let (x, y) = centre(&l, name);
    h.mouse(x, y, Phase::Down, 1000);
    h.mouse(x, y, Phase::Up, 1060);
}

fn text(h: &mut Host<WidgetsApp>, t: &str) {
    h.event(&UiEvent::Text(t.into()));
}

fn open(h: &mut Host<WidgetsApp>, id: &str) {
    h.app.open_page(id);
    h.app.narrow_page = true;
    h.record();
}

fn ids() -> Vec<&'static str> {
    COMPONENTS.iter().map(|c| c.id).chain([SUMMARY, REPORTS]).collect()
}

/// What is wrong with the controls of one frame: a missing name, no width, or a pressable thing shorter than a finger.
fn problems(l: &DisplayList, m: &Metrics) -> Vec<String> {
    let mut bad = Vec::new();
    for (r, h) in hits(l) {
        if h.name.trim().is_empty() {
            bad.push("a control has no name".to_string());
        }
        if matches!(h.role, Role::Button | Role::Tab | Role::Field | Role::ListItem | Role::Link) {
            if r.h < m.min_target() - 0.5 {
                bad.push(format!("{:?} ({:?}) is only {} high", h.name, h.role, r.h));
            }
            if r.w <= 0.0 {
                bad.push(format!("{:?} has no width", h.name));
            }
        }
    }
    bad
}

/// The things the bench does not own: the lines of the embedded editor (each line of text is one hit region to place the caret, shorter than a finger by
/// nature) and the links of a web page the browser port draws. Both are the embedded view's own content (see the gaps in the feature rows).
fn is_embedded_content(id: &str, problem: &str) -> bool {
    (id == "editorview" && problem.contains("\"line ")) || (id == "browserview" && problem.contains("(Link)"))
}

#[test]
fn every_page_in_every_tab_and_state_draws_at_five_sizes_and_two_text_scales_with_named_big_controls() {
    let port = MemReports::new();
    let (mut drawn, mut bad) = (0, Vec::<String>::new());
    for (w, hgt, touch) in SIZES {
        for scale in SCALES {
            let mut h = host_at(&port, w, hgt, touch, scale);
            let m = Metrics::new(w, hgt, 1.0, scale, touch);
            for id in ids() {
                h.app.open_page(id);
                h.app.narrow_page = true;
                let tabs = if model::find(id).is_some() { 3 } else { 1 };
                for tab in 0..tabs {
                    h.app.tab.set_selected(tab);
                    let states = model::find(id).map_or(1, |c| c.states.len());
                    for st in 0..states {
                        h.app.state = st;
                        h.app.rebuild_demo();
                        let who = format!("{id} tab {tab} state {st} at {w}x{hgt} text {scale}x");
                        let l = h.record();
                        assert!(!hits(&l).is_empty(), "{who}: nothing to press");
                        for p in problems(&l, &m) {
                            if !is_embedded_content(id, &p) {
                                bad.push(format!("{who}: {p}"));
                            }
                        }
                        assert!(l.texts().iter().any(|t| !t.is_empty()), "{who}: no text drawn");
                        drawn += 1;
                    }
                }
            }
            // the list screen of a narrow pane, and the wide layout with both
            h.app.narrow_page = false;
            let l = h.record();
            assert!(!hits(&l).is_empty());
            bad.extend(problems(&l, &m).into_iter().map(|p| format!("list at {w}x{hgt} text {scale}x: {p}")));
        }
    }
    bad.sort();
    bad.dedup();
    assert!(bad.is_empty(), "{} problems:\n{}", bad.len(), bad.iter().take(40).cloned().collect::<Vec<_>>().join("\n"));
    assert!(drawn > 1500, "{drawn} pages drawn");
}

#[test]
fn every_control_answers_a_finger_on_the_list_the_page_and_every_tab() {
    use iyakki_ui_sdk::touchcheck::assert_touchable;
    let mk = |page: &'static str, tab: usize| {
        move || {
            let mut a = WidgetsApp::new(Box::new(MemReports::new()));
            a.open_page(page);
            a.narrow_page = page != "listview" || tab > 0;
            a.tab.set_selected(tab);
            a
        }
    };
    assert!(assert_touchable(&mk("listview", 0)) > 0, "the list and the first page");
    for (page, tab) in [("formrows", 1), ("listview", 2), ("summary", 0), ("reports", 0), ("treeview", 0), ("dialog", 0), ("cards", 0), ("table", 0)] {
        assert!(assert_touchable(&mk(page, tab)) > 0, "{page} tab {tab}");
    }
}

#[test]
fn the_list_has_every_component_in_its_group_and_a_search() {
    let port = MemReports::new();
    let mut h = host(&port);
    h.app.tree.expand_all();
    let shown = h.app.tree.shown();
    for g in GROUPS {
        assert!(shown.iter().any(|s| s == g), "group {g} is in the list");
    }
    for c in COMPONENTS {
        assert!(shown.iter().any(|s| s.trim() == c.title), "{} is in the list", c.title);
    }
    assert!(shown.iter().any(|s| s.trim() == "Summary") && shown.iter().any(|s| s.trim() == "Reports"));
    assert!(has(&mut h, "Search"), "the list is searchable");
    // typing in the list narrows it
    h.app.focus = Focus::Tree;
    text(&mut h, "table");
    let rows = h.app.tree.shown();
    assert!(rows.iter().any(|s| s.trim() == "Table") && rows.len() < 8, "{rows:?}");
}

#[test]
fn a_tap_on_a_component_opens_it_and_a_narrow_pane_shows_the_list_first_and_a_way_back() {
    let port = MemReports::new();
    let mut h = host_at(&port, 360.0, 740.0, true, 1.0);
    h.record();
    assert!(!h.app.wide);
    assert!(has(&mut h, "Search") && has(&mut h, "Report issue") && !has(&mut h, "List"), "the list screen first, with Report issue");
    h.app.tree.expand("g:0");
    tap(&mut h, "TreeView");
    assert_eq!(h.app.page(), "treeview");
    assert!(has(&mut h, "Report issue") && has(&mut h, "List"), "the page with a way back");
    tap(&mut h, "List");
    assert!(has(&mut h, "Search") && !has(&mut h, "List"));
    // a wide pane shows both at once
    let mut w = host_at(&port, 1280.0, 720.0, false, 1.0);
    assert!(w.app.wide && has(&mut w, "Search") && has(&mut w, "Report issue"));
}

#[test]
fn report_issue_is_on_every_page_at_every_size() {
    let port = MemReports::new();
    for (w, hgt, touch) in SIZES {
        for scale in SCALES {
            let mut h = host_at(&port, w, hgt, touch, scale);
            for id in ids() {
                open(&mut h, id);
                for tab in 0..if model::find(id).is_some() { 3 } else { 1 } {
                    h.app.tab.set_selected(tab);
                    assert!(has(&mut h, "Report issue"), "{id} tab {tab} at {w}x{hgt} text {scale}x");
                }
            }
        }
    }
}

fn fill_and_save(h: &mut Host<WidgetsApp>, did: &str, happened: &str) {
    tap(h, "Report issue");
    assert!(h.app.overlay_open());
    // the form starts on the component field; the others follow with Tab
    text(h, " (sample)");
    h.key(UiKey::Tab, Mods::NONE);
    text(h, did);
    h.key(UiKey::Tab, Mods::NONE);
    text(h, "the row should open");
    h.key(UiKey::Tab, Mods::NONE);
    text(h, happened);
    h.key(UiKey::Tab, Mods::NONE);
    tap(h, "Save");
}

#[test]
fn the_report_form_saves_one_json_and_one_markdown_file_that_round_trip_with_the_environment_and_the_last_30_events() {
    let port = MemReports::new();
    let mut h = host_at(&port, 800.0, 480.0, true, 1.5);
    h.app.narrow_page = true;
    // 40 events before the report: only the last 30 are attached
    for i in 0..40 {
        h.event(&UiEvent::Action(100_000 + i));
    }
    fill_and_save(&mut h, "tapped the third row", "nothing opened");
    assert!(!h.app.overlay_open(), "the form closed: {:?}", h.app.status());
    assert_eq!(port.names().into_iter().filter(|n| n.starts_with("reports/")).collect::<Vec<_>>(), vec!["reports/2026-11-27-1.json", "reports/2026-11-27-1.md"]);
    let json = port.get("reports/2026-11-27-1.json").unwrap();
    let md = port.get("reports/2026-11-27-1.md").unwrap();
    let r = Report::from_json(&json).unwrap();
    assert_eq!((r.id.as_str(), r.date.as_str(), r.component.as_str()), ("2026-11-27-1", "2026-11-27", "ListView (one choice) (sample)"));
    assert_eq!((r.did.as_str(), r.expected.as_str(), r.happened.as_str(), r.severity.as_str()), ("tapped the third row", "the row should open", "nothing opened", "Major"));
    assert_eq!(r.events.len(), EVENTS_IN_REPORT, "the last 30 events");
    assert!(r.events.iter().any(|e| e.starts_with("action")), "{:?}", r.events);
    assert_eq!((r.env.pane_w, r.env.pane_h, r.env.input.as_str(), r.env.host.as_str(), r.env.sdk_version), (800, 480, "touch", "test", UI_SDK_VERSION));
    assert!((r.env.text_scale - 1.5).abs() < 1e-6 && !r.env.look.is_empty() && !r.env.app_version.is_empty());
    assert!(r.env.sample.contains("state Many items"), "{}", r.env.sample);
    assert_eq!(r.to_markdown(), md, "the Markdown file is the report's own");
    assert_eq!(Report::from_json(&r.to_json()).unwrap(), r, "the JSON file reads back to the same report");
    // the second report of the day is number 2, and the status says so
    fill_and_save(&mut h, "again", "same");
    assert!(port.get("reports/2026-11-27-2.json").is_some() && h.app.status().unwrap().contains("2026-11-27-2"));
}

#[test]
fn a_report_needs_what_happened_and_a_failing_port_loses_nothing_silently() {
    let port = MemReports::new();
    let mut h = host(&port);
    tap(&mut h, "Report issue");
    tap(&mut h, "Save");
    assert!(h.app.overlay_open(), "the form refuses an empty what-happened");
    assert!(port.names().iter().all(|n| !n.starts_with("reports/")));
    // a port that fails: said in words, no half-saved pair
    h.key(UiKey::Esc, Mods::NONE);
    assert!(!h.app.overlay_open());
    port.set_limit(10);
    fill_and_save(&mut h, "x", "y");
    assert!(h.app.status().unwrap().contains("could not be saved") && h.app.status().unwrap().contains("full"), "{:?}", h.app.status());
    assert!(port.names().iter().all(|n| !n.starts_with("reports/")), "no half pair: {:?}", port.names());
}

#[test]
fn text_typed_into_a_report_is_stored_as_typed_and_a_secret_typed_into_a_sample_never_reaches_the_log_or_a_report() {
    let port = MemReports::new();
    let mut h = host(&port);
    // the tester's own words, with something that looks like a secret, are kept exactly
    fill_and_save(&mut h, "typed my password hunter2 into the box", "it showed hunter2");
    let r = Report::from_json(&port.get("reports/2026-11-27-1.json").unwrap()).unwrap();
    assert_eq!((r.did.as_str(), r.happened.as_str()), ("typed my password hunter2 into the box", "it showed hunter2"));
    // a secret typed into a sample's secret field
    let port2 = MemReports::new();
    let mut h = host(&port2);
    open(&mut h, "modalform");
    tap(&mut h, "Open the form");
    h.key(UiKey::Tab, Mods::NONE);
    for ch in "s3cretpass".chars() {
        h.key(UiKey::Char(ch), Mods::NONE);
    }
    text(&mut h, "pastedsecret");
    let joined = h.app.log_lines().join("\n");
    assert!(!joined.contains("s3cretpass") && !joined.contains("pastedsecret") && !joined.contains("s3cr"), "the log shows no secret: {joined}");
    assert!(joined.contains("hidden"), "but it says text arrived: {joined}");
    h.key(UiKey::Esc, Mods::NONE);
    fill_and_save(&mut h, "typed a secret", "see log");
    let all: String = port2.names().iter().filter_map(|n| port2.get(n)).collect::<Vec<_>>().join("\n");
    assert!(!all.contains("s3cretpass") && !all.contains("pastedsecret"), "no file has the secret");
}

#[test]
fn marks_are_one_tap_toggle_and_survive_a_new_session_through_the_port() {
    let port = MemReports::new();
    let mut h = host(&port);
    h.app.tab.set_selected(1);
    assert_eq!(h.app.tab(), Tab::Steps);
    tap(&mut h, "Works, step 1");
    tap(&mut h, "Broken, step 2");
    tap(&mut h, "Skip, step 3");
    assert_eq!(h.app.marks().get("listview", 0), Some(Mark::Works));
    assert_eq!(h.app.marks().get("listview", 1), Some(Mark::Broken));
    assert_eq!(h.app.marks().get("listview", 2), Some(Mark::Skip));
    tap(&mut h, "Works, step 1");
    assert_eq!(h.app.marks().get("listview", 0), None, "the same mark again takes it away");
    assert!(port.get("marks.txt").unwrap().contains("listview 1 B"));
    // a new session over the same port
    let h2 = host(&port);
    assert_eq!(h2.app.marks().get("listview", 1), Some(Mark::Broken));
    assert_eq!(h2.app.marks().get("listview", 2), Some(Mark::Skip));
    // a mark that could not be kept says so but is kept for now
    port.fail_next("disk full");
    tap(&mut h, "Works, step 4");
    assert!(h.app.status().unwrap().contains("could not be saved") && h.app.marks().get("listview", 3) == Some(Mark::Works));
}

#[test]
fn the_summary_counts_and_the_reports_page_lists_opens_copies_and_deletes() {
    let port = MemReports::new();
    let mut h = host(&port);
    h.app.tab.set_selected(1);
    for name in ["Works, step 1", "Works, step 2", "Broken, step 3"] {
        tap(&mut h, name);
    }
    open(&mut h, SUMMARY);
    let l = h.record();
    let texts = l.texts().join("\n");
    assert!(texts.contains("Overall: 2 of "), "{texts}");
    assert!(hits(&l).iter().any(|(_, x)| x.name == "Open ListView (one choice)" && x.value.contains("works 2, broken 1")));
    tap(&mut h, "Save summary");
    assert!(port.get("summary.md").unwrap().contains("| ListView (one choice) | 2 | 1 | 0 | 3 |"));
    // a tap on a row of the summary opens that component
    tap(&mut h, "Open ListView (one choice)");
    assert_eq!(h.app.page(), "listview");
    // two reports, then the page
    open(&mut h, "treeview");
    fill_and_save(&mut h, "first", "one");
    fill_and_save(&mut h, "second", "two");
    open(&mut h, REPORTS);
    assert_eq!(h.app.reports_shown(), vec!["2026-11-27-2", "2026-11-27-1"], "newest first");
    assert!(h.record().texts().join("\n").contains("What happened"), "the first report's Markdown is shown");
    tap(&mut h, "Copy all as Markdown");
    let copied = port.clipboard().unwrap();
    assert!(copied.contains("# TreeView") && copied.contains("second") && copied.contains("first") && copied.matches("## Environment").count() == 2, "{copied}");
    // delete asks first
    tap(&mut h, "Delete");
    assert!(h.app.overlay_open());
    tap(&mut h, "Cancel");
    assert_eq!(h.app.reports_shown().len(), 2);
    tap(&mut h, "Delete");
    h.key(UiKey::Right, Mods::NONE);
    h.key(UiKey::Enter, Mods::NONE);
    assert_eq!(h.app.reports_shown(), vec!["2026-11-27-1"]);
    assert!(port.get("reports/2026-11-27-2.json").is_none() && port.get("reports/2026-11-27-2.md").is_none());
}

#[test]
fn an_empty_reports_page_says_so_and_unreadable_files_are_listed_not_hidden() {
    let port = MemReports::new();
    let mut h = host(&port);
    open(&mut h, REPORTS);
    assert!(h.record().texts().join(" ").contains("No reports yet"));
    port.put("reports/2026-11-26-1.json", "{ this is not json");
    h.app.load_reports();
    assert_eq!(h.app.reports_shown(), vec!["2026-11-26-1"]);
    assert!(h.record().texts().join(" ").contains("unreadable"));
}

#[test]
fn the_options_form_changes_the_state_and_the_switches_of_the_sample() {
    let port = MemReports::new();
    let mut h = host(&port);
    assert_eq!(h.app.state_name(), "Many items");
    tap(&mut h, "Options");
    assert!(h.app.overlay_open());
    h.key(UiKey::Right, Mods::NONE); // State: One item
    h.key(UiKey::Tab, Mods::NONE);
    h.key(UiKey::Right, Mods::NONE); // text 1x
    h.key(UiKey::Tab, Mods::NONE);
    h.key(UiKey::Right, Mods::NONE); // look Dark
    h.key(UiKey::Tab, Mods::NONE);
    h.key(UiKey::Right, Mods::NONE); // width Large
    tap(&mut h, "Save");
    assert!(!h.app.overlay_open());
    assert_eq!(h.app.state_name(), "One item");
    assert_eq!(h.app.switches(), Switches { text: 1, look: 1, pane: 1 });
    assert!(h.record().texts().iter().any(|t| t.contains("The only item")), "the sample shows one item");
    // Esc leaves the form without a change
    tap(&mut h, "Options");
    h.key(UiKey::Right, Mods::NONE);
    h.key(UiKey::Esc, Mods::NONE);
    assert_eq!(h.app.state_name(), "One item");
}

#[test]
fn the_sample_text_size_look_and_width_switches_change_what_is_drawn() {
    let port = MemReports::new();
    let mut h = host(&port);
    let size_of = |l: &DisplayList| l.ops.iter().filter_map(|o| if let Op::Text { size, text, .. } = o { text.contains("Invoice").then_some(*size) } else { None }).fold(0.0f32, f32::max);
    let base = size_of(&h.record());
    h.app.switches.text = 4;
    let big = size_of(&h.record());
    assert!(big > base * 2.5, "3x text in the sample: {base} -> {big}");
    h.app.switches = Switches { text: 0, look: 2, pane: 3 };
    let l = h.record();
    let widest = hits(&l).iter().filter(|(_, x)| x.name.starts_with("Invoice") || x.name.starts_with("Holiday")).map(|(r, _)| r.w).fold(0.0f32, f32::max);
    assert!(widest <= 320.0, "the small width: {widest}");
}

#[test]
fn the_event_log_shows_the_raw_events_a_tap_makes_and_what_the_component_said() {
    let port = MemReports::new();
    let mut h = host(&port);
    tap(&mut h, "Invoice 1");
    let lines = h.app.log_lines().join("\n");
    assert!(lines.contains("pointer 0 down") && lines.contains("pointer 0 up") && lines.contains("gesture tap") && lines.contains("action"), "{lines}");
    assert!(lines.contains("-> activated item00"), "the component's own word: {lines}");
    assert!(h.record().texts().iter().any(|t| t.starts_with("Event log:")), "the strip");
    h.app.tab.set_selected(2);
    assert!(h.record().texts().iter().any(|t| t.contains("gesture tap")), "the log tab");
    tap(&mut h, "Clear log");
    assert!(h.app.log_lines().iter().all(|l| !l.contains("gesture tap")));
}

#[test]
fn the_gesture_pad_the_pointer_monitor_and_the_key_monitor_see_what_the_host_delivers() {
    let port = MemReports::new();
    let mut h = host_at(&port, 800.0, 480.0, true, 1.0);
    open(&mut h, "gesture_pad");
    let l = h.record();
    let (x, y) = centre(&l, "Gesture pad");
    // a drag: start, moves, end
    h.mouse(x, y, Phase::Down, 1000);
    for i in 1..8 {
        h.mouse(x + i as f32 * 10.0, y, Phase::Move, 1000 + i * 20);
    }
    h.mouse(x + 80.0, y, Phase::Up, 1200);
    let log = h.app.log_lines().join("\n");
    assert!(log.contains("gesture drag start") && log.contains("gesture drag end"), "{log}");
    open(&mut h, "keys");
    h.record();
    h.key(UiKey::Home, Mods::NONE);
    h.key(UiKey::F(5), Mods::NONE);
    h.key(UiKey::Char('c'), Mods::CTRL);
    h.key(UiKey::Tab, Mods::SHIFT);
    let log = h.app.log_lines().join("\n");
    assert!(h.app.wants_all_keys() || h.wants_all_keys());
    for want in ["key home", "key f5", "key ctrl+'c'", "key shift+tab"] {
        assert!(log.contains(want), "{want} in {log}");
    }
}

#[test]
fn the_refresh_page_counts_the_hosts_refreshes_and_asks_for_them_only_while_it_is_shown() {
    let port = MemReports::new();
    let mut h = host(&port);
    assert!(h.app.refresh_plan().is_empty());
    open(&mut h, "refresh");
    assert_eq!(h.app.refresh_plan().len(), 1);
    for t in 0..8 {
        h.tick(2000 + t * 1000);
    }
    let l = h.record().texts().join("\n");
    assert!(l.contains("Refreshes received:"), "{l}");
    assert!(h.app.log_lines().iter().any(|l| l.contains("refresh bench")), "the refresh event is in the log");
    open(&mut h, "listview");
    assert!(h.app.refresh_plan().is_empty());
}

#[test]
fn every_component_takes_every_kind_of_event_in_every_state_without_a_panic() {
    let port = MemReports::new();
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for (w, hgt, touch) in [(320.0, 480.0, true), (800.0, 480.0, false), (1280.0, 720.0, false)] {
        let mut h = host_at(&port, w, hgt, touch, 1.0);
        for id in ids() {
            let states = model::find(id).map_or(1, |c| c.states.len());
            for st in 0..states {
                open(&mut h, id);
                h.app.state = st;
                h.app.rebuild_demo();
                h.app.tab.set_selected(0);
                for step in 0..120u64 {
                    let (x, y) = ((next() % (w as u64 + 20)) as f32 - 10.0, (next() % (hgt as u64 + 20)) as f32 - 10.0);
                    let k = [UiKey::Up, UiKey::Down, UiKey::Left, UiKey::Right, UiKey::Enter, UiKey::Esc, UiKey::Tab, UiKey::Backspace, UiKey::Delete, UiKey::Home, UiKey::End, UiKey::PageUp, UiKey::PageDown, UiKey::Char('a'), UiKey::Char(' '), UiKey::F(3)][(next() % 16) as usize];
                    let ev = match next() % 14 {
                        0 => UiEvent::Pointer(Pointer { id: (next() % 3) as u32, x, y, phase: [Phase::Down, Phase::Move, Phase::Up, Phase::Cancel][(next() % 4) as usize], t_ms: step * 10 }),
                        1 => UiEvent::Gesture(Gesture::Tap { x, y }),
                        2 => UiEvent::Gesture(Gesture::LongPress { x, y }),
                        3 => UiEvent::Gesture(Gesture::DragStart { x, y }),
                        4 => UiEvent::Gesture(Gesture::Drag { dx: x - 100.0, dy: y - 100.0 }),
                        5 => UiEvent::Gesture(Gesture::DragEnd { dx: -5.0, dy: 40.0 }),
                        6 => UiEvent::Gesture(Gesture::Pinch { scale: 1.0 + (x / 300.0), x, y }),
                        7 => UiEvent::Wheel((next() % 9) as i32 - 4),
                        8 => UiEvent::Key(k),
                        9 => UiEvent::KeyMod(k, Mods { shift: next() % 2 == 0, ctrl: next() % 2 == 0, alt: false }),
                        10 => UiEvent::Text(["x", "hello world", "\u{e9}", "line\nbreak", ""][(next() % 5) as usize].into()),
                        11 => UiEvent::Action((next() % 200_000) as u32),
                        12 => UiEvent::Drop { from: (next() % 20_000) as u32, to: (next() % 20_000) as u32 },
                        _ => UiEvent::Refresh("bench"),
                    };
                    h.event(&ev);
                    if step % 7 == 0 {
                        h.tick(step * 33);
                    }
                    if step % 20 == 0 {
                        h.record();
                    }
                }
                h.record();
                // whatever was left open does not stop the next page
                h.app.overlay = None;
            }
        }
    }
}

// the Dialogs page, themes and skins (F-SDK-803)
#[path = "dialogs_page_tests.rs"]
mod dialogs_page;

// ---- F-SDK-870: the shared scroll harness over the bench: the list of components and each list, tree and table page

#[test]
fn the_component_list_and_every_list_tree_and_table_page_scroll_by_wheel_trackpad_and_finger() {
    use iyakki_ui_sdk::scrolltest::{area_where, check, check_isolated, Probe, Touch};
    let port = MemReports::new();
    let mut h = host_at(&port, 1280.0, 360.0, false, 1.0);
    let l = h.record();
    let left = h.app.tree_rect.w.max(1.0);
    let tree = Probe::new("the components", area_where(&l, |n| n.role == Role::ListItem && n.rect.x < left).expect("the components are listed"));
    let s = check(&mut h, &tree).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1 && s.touch == Touch::Dragged, "{s:?}");
    for id in ["listview", "listview_multi", "treeview", "table"] {
        h.app.open_page(id);
        let l = h.record();
        let rows = area_where(&l, |n| n.role == Role::ListItem && n.rect.x >= left).unwrap_or_else(|| panic!("{id}: no rows: {:?}", l.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>()));
        let page = Probe::new(id, rows);
        let s = check(&mut h, &page).unwrap_or_else(|e| panic!("{e}"));
        assert!(s.steps_to_end >= 1 && s.touch == Touch::Dragged, "{id}: {s:?}");
        let rest = area_where(&h.record(), |n| n.role == Role::ListItem && n.rect.x < left).expect("the components are still listed");
        check_isolated(&mut h, &page, &Probe::new("the components", rest)).unwrap_or_else(|e| panic!("{id}: {e}"));
    }
}

/// F-SDK-870 (lane S3, test first): the Files and Audio demos of the bench hold enough to scroll (a folder of 40 files, 40 more tracks), and each list scrolls by wheel,
/// trackpad steps and finger through the shared harness. To remove: this test and the extra data in `demos/views.rs`.
#[test]
fn the_files_and_audio_demos_have_enough_in_them_to_scroll_by_wheel_trackpad_and_finger() {
    use iyakki_ui_sdk::scrolltest::{area_where, check, Probe};
    let port = MemReports::new();
    for (id, enter) in [("filesview", true), ("audioview", false)] {
        let mut h = host_at(&port, 1280.0, 520.0, false, 1.0);
        h.app.open_page(id);
        h.event(&UiEvent::Tick);
        let left = h.app.tree_rect.w.max(1.0);
        if enter {
            // the sample home opens its longest folder
            let l = h.record();
            let (x, y) = l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { (hit.name.starts_with("Archive")).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).unwrap_or_else(|| panic!("{id}: no Archive folder: {:?}", l.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>()));
            h.mouse(x, y, Phase::Down, 0);
            h.mouse(x, y, Phase::Up, 60);
            h.event(&UiEvent::Tick);
        }
        let l = h.record();
        let rows = area_where(&l, |n| n.role == Role::ListItem && n.rect.x >= left && (n.name.contains("Old letter") || n.name.contains("Track"))).unwrap_or_else(|| panic!("{id}: no rows: {:?}", l.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>()));
        let s = check(&mut h, &Probe::new(id, rows)).unwrap_or_else(|e| panic!("{id}: {e}"));
        assert!(s.steps_to_end > 1, "{id}: {s:?}");
    }
}

/// F-SDK-870 (lane W6-1, test first): the bench Chat, Terminal and Editor demos each hold enough to scroll, and the transcript, the shell's output and the long
/// file scroll by wheel, trackpad steps and finger through the shared harness. The chat and the terminal are filled the way a person fills them (typing and
/// Enter); the editor demo has its own long state. To remove: this test.
#[test]
fn the_chat_terminal_and_editor_demos_scroll_by_wheel_trackpad_and_finger() {
    use iyakki_ui_sdk::geom::Rect;
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let port = MemReports::new();
    for id in ["chatview", "terminalview", "editorview"] {
        let mut h = host_at(&port, 1280.0, 560.0, false, 1.0);
        h.app.open_page(id);
        if id == "editorview" {
            // the long state of the sample file (200 lines)
            h.app.state = 1;
            h.app.rebuild_demo();
        }
        h.event(&UiEvent::Tick);
        if id != "editorview" {
            for i in 0..45 {
                if id == "chatview" {
                    // the input line takes the typing only once it is the focus (a tap on Allow takes it away)
                    tap(&mut h, "Ask the assistant");
                }
                let line: String = if id == "chatview" { format!("question {i}") } else { format!("echo line {i}") };
                h.event(&UiEvent::Text(line.into()));
                h.event(&UiEvent::Key(UiKey::Enter));
                for _ in 0..12 {
                    h.event(&UiEvent::Tick);
                }
                // the scripted tool call asks first: a person says yes
                if id == "chatview" && has(&mut h, "Allow") {
                    tap(&mut h, "Allow");
                    for _ in 0..12 {
                        h.event(&UiEvent::Tick);
                    }
                }
            }
        }
        let left = h.app.tree_rect.w.max(1.0);
        let area = Rect::new(left + 20.0, 140.0, 1280.0 - left - 40.0, 300.0);
        let mut probe = Probe::new(id, area);
        if id != "editorview" {
            probe = probe.from_end();
        }
        let s = check(&mut h, &probe).unwrap_or_else(|e| panic!("{id}: {e}"));
        assert!(s.steps_to_end > 1, "{id}: {s:?}");
    }
}


/// F-SDK-7495: the second keyboard-walk key (F6, Ctrl+Tab) reaches every button and tab of the first frame, Shift goes back, Enter uses the one the ring
/// is on and Esc takes it away (that the app is never told the key is the SDK host test `second_walk_tests`).
#[test]
fn the_second_walk_key_reaches_every_button_and_esc_takes_the_ring_away() {
    iyakki_ui_sdk::walktest::assert_second_key_walk(&mut host(&MemReports::new()));
}

// ---- KI-9962: a touch tap on the Editor view arrives as an action (no pointer press), and it must take the keys from the sidebar Search

#[test]
fn a_touch_tap_on_the_editor_view_gives_it_the_typing_instead_of_the_search_box() {
    let port = MemReports::new();
    let mut h = host_at(&port, 1280.0, 720.0, true, 1.0);
    h.app.open_page("editorview");
    let l = h.record();
    assert!(h.app.focus == Focus::Tree, "a wide list starts with the keys on the list");
    let x = h.app.tree_rect.w + 80.0;
    // the action of the sample's text line under the finger, as the host hands it over after a tap
    let (_, hit) = hits(&l).into_iter().filter(|(r, hit)| hit.action >= demos::BASE && hit.role != Role::Button && r.x >= x - 80.0).last().expect("a line of the sample file is under the finger");
    h.event(&UiEvent::Action(hit.action));
    text(&mut h, "zq");
    assert!(h.app.demo_note().starts_with("changed true"), "the editor took the text: {}", h.app.demo_note());
    assert!(h.app.tree.pick.filter().is_empty(), "the Search box did not: {:?}", h.app.tree.pick.filter());
}
