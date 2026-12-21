//! The behaviour tests of SYSTEM as an SDK app. The tests of the older tile (`iyakki-tile-system`, `src/fake_tests.rs`) that are about what a page shows or
//! does are ported onto `Host` and `MemSystem` (the first block, named after theirs); the ones about how the older tile works out the processor percentage from
//! two readings and how it reads the kernel belong to the port now (the shell's, `system_sdk.rs`). Then what the SDK adds: every control named, inside the
//! pane and 44 high on touch at three sizes and text 1x and 3x on every page, the source rules, golden frames at three sizes and Material skins, and the shared
//! scroll harness over the lists and the overview.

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

fn app(mem: &MemSystem) -> SystemApp {
    SystemApp::new(Box::new(mem.clone()))
}

fn host_look(mem: &MemSystem, look: Look, w: u32, h: u32) -> Host<SystemApp> {
    Host::new(app(mem), look, Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

fn host(mem: &MemSystem, w: u32, h: u32) -> Host<SystemApp> {
    host_look(mem, Look::default(), w, h)
}

fn center_of(l: &DisplayList, name: &str) -> (f32, f32) {
    l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).unwrap_or_else(|| panic!("no control named {name}: {:?}", names(l)))
}

fn tap(h: &mut Host<SystemApp>, name: &str) {
    let l = h.record();
    let (x, y) = center_of(&l, name);
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

fn key(h: &mut Host<SystemApp>, c: char) -> Flow {
    h.event(&UiEvent::Key(UiKey::Char(c)))
}

fn press(h: &mut Host<SystemApp>, k: UiKey) -> Flow {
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

// ---- the tests of the older tile that are about what a page shows or does ----

#[test]
fn the_pages_follow_the_role_and_the_overview_shows_the_figures_the_port_gave() {
    let mem = MemSystem::demo();
    let mut h = host(&mem, 1280, 900);
    let l = h.record();
    assert_eq!(h.app.pages(), vec![Page::Overview, Page::Processes, Page::Agents, Page::Hardware, Page::Mine]);
    for t in ["Overview", "Processes", "Agents", "Hardware", "Mine"] {
        assert!(l.a11y().iter().any(|n| n.name == t && n.role == Role::Tab), "{t}: {:?}", names(&l));
    }
    for want in ["PROCESSOR", "37%", "8 cores", "MEMORY", "59%", "9.4 GB of 16.0 GB", "swap 300.0 MB of 4.0 GB", "up 3d 4h", "hottest sensor 61 °C", "flows scheduler running", "iyakki-30ed15", "↓ 125.0 KB/s ↑ 40.0 KB/s", "120.0 GB free of 500.0 GB", "2 running, 1 waiting for an answer", "dev cluster running, 6 pods"] {
        assert!(has_text(&l, want), "{want} in {:?}", l.texts());
    }
    mem.change(|s| s.admin = false);
    let mut h = host(&mem, 1280, 900);
    h.record();
    assert_eq!(h.app.pages(), vec![Page::Overview, Page::Agents, Page::Mine], "an ordinary person has no Processes or Hardware");
}

#[test]
fn stopping_a_process_asks_first_signals_through_the_port_and_writes_the_audit_line() {
    let mem = MemSystem::demo();
    let mut h = host(&mem, 1280, 900);
    h.app.goto(Page::Processes);
    h.app.choose(1);
    key(&mut h, 'k');
    assert!(matches!(h.app.confirming(), Some(Confirm::Signal { hard: false, mine: false, .. })));
    assert!(!mem.calls().iter().any(|c| c.starts_with("signal")), "nothing is sent before the answer");
    let l = h.record();
    assert!(has_text(&l, "Ask to stop") && has_control(&l, "Stop"), "{:?}", l.texts());
    key(&mut h, 'n');
    assert!(h.app.confirming().is_none() && !mem.calls().iter().any(|c| c.starts_with("signal")));
    key(&mut h, 'K');
    key(&mut h, 'y');
    let sent: Vec<String> = mem.calls().into_iter().filter(|c| c.starts_with("signal")).collect();
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert!(sent[0].contains("kill any"), "{sent:?}");
    assert_eq!(mem.audit().len(), 1);
    assert_eq!(mem.audit()[0].0, "system.kill");
    assert!(h.app.status().is_some_and(|(t, ok)| t.starts_with("Killed") && *ok));
}

#[test]
fn process_one_and_the_shell_are_never_offered_for_a_stop() {
    let mem = MemSystem::demo();
    let mut h = host(&mem, 1280, 900);
    h.app.goto(Page::Processes);
    h.app.choose(0);
    // the demo's protected process is the one whose number is 1 (sorted by number it is first)
    key(&mut h, 'p');
    h.app.choose(0);
    key(&mut h, 'k');
    assert!(h.app.confirming().is_none());
    assert!(h.app.status().is_some_and(|(t, ok)| t.contains("cannot be stopped") && !*ok), "{:?}", h.app.status());
    assert!(mem.calls().iter().all(|c| !c.starts_with("signal")));
}

#[test]
fn a_refused_stop_says_why_and_a_person_without_the_right_cannot_ask() {
    let mem = MemSystem::demo();
    let mut h = host(&mem, 1280, 900);
    h.app.goto(Page::Processes);
    h.app.choose(2);
    mem.refuse(Some("that process is not yours"));
    key(&mut h, 'k');
    key(&mut h, 'y');
    assert!(h.app.status().is_some_and(|(t, ok)| t.contains("that process is not yours") && !*ok));
    let ord = MemSystem::ordinary();
    let mut h = host(&ord, 1280, 900);
    h.record();
    key(&mut h, 'k');
    assert!(h.app.confirming().is_none(), "on the Overview there is nothing to stop");
}

#[test]
fn a_person_sees_and_stops_only_their_own_runs_and_an_administrator_everyones() {
    let mem = MemSystem::ordinary();
    let mut h = host(&mem, 1280, 900);
    h.app.goto(Page::Agents);
    let l = h.record();
    assert!(has_text(&l, "ada") && !has_text(&l, "bob"), "{:?}", l.texts());
    key(&mut h, 'x');
    assert!(mem.calls().contains(&"stop_run r1".to_string()));
    assert!(h.app.status().is_some_and(|(t, ok)| t.contains("Stopping ada's run") && *ok));
    key(&mut h, 'X');
    assert!(h.app.confirming().is_none() && h.app.status().is_some_and(|(t, _)| t.contains("No run is going on")));
    let adm = MemSystem::demo();
    let mut h = host(&adm, 1280, 900);
    h.app.goto(Page::Agents);
    key(&mut h, 'X');
    assert_eq!(h.app.confirming(), Some(&Confirm::StopAll));
    assert!(has_text(&h.record(), "Stop all 2 runs?"));
    press(&mut h, UiKey::Enter);
    assert!(adm.calls().contains(&"stop_all_runs".to_string()));
    assert_eq!(adm.audit(), vec![("system.agents.stop_all".to_string(), "2".to_string())]);
}

#[test]
fn the_mine_page_lists_the_programs_of_the_port_and_stops_one_through_it() {
    let mem = MemSystem::demo();
    let mut h = host(&mem, 1280, 900);
    h.app.goto(Page::Mine);
    let l = h.record();
    assert!(has_control(&l, "python3 2201") && has_control(&l, "ffmpeg 2202"), "{:?}", names(&l));
    h.app.choose(1);
    key(&mut h, 'k');
    key(&mut h, 'y');
    assert!(mem.calls().contains(&"signal 2202 stop mine".to_string()), "{:?}", mem.calls());
    assert!(!has_control(&h.record(), "ffmpeg 2202"), "the list is read again after a stop");
    h.app.choose(1);
    key(&mut h, 'k');
    assert!(h.app.confirming().is_none() && h.app.status().is_some_and(|(t, _)| t.contains("it is this shell")), "the shell itself is never offered");
}

#[test]
fn the_hardware_page_reads_when_opened_and_again_on_r() {
    let mem = MemSystem::demo();
    let mut h = host(&mem, 1280, 900);
    h.record();
    assert!(!mem.calls().contains(&"read_hardware".to_string()), "not read until the page is opened");
    h.app.goto(Page::Hardware);
    assert_eq!(mem.calls().iter().filter(|c| *c == "read_hardware").count(), 1);
    assert!(has_text(&h.record(), "00:00.0 device 0: driver drv0"));
    key(&mut h, 'r');
    assert_eq!(mem.calls().iter().filter(|c| *c == "read_hardware").count(), 2);
}

#[test]
fn the_overview_keeps_what_it_shows_when_the_memory_or_the_cluster_are_missing() {
    let mem = MemSystem::demo();
    mem.change(|s| {
        s.swap_total = 0;
        s.temp = None;
        s.cluster.installed = false;
        s.scheduler = false;
        s.runs.clear();
    });
    let l = host(&mem, 800, 900).record();
    assert!(has_text(&l, "no swap") && has_text(&l, "no temperature sensor") && has_text(&l, "none running"), "{:?}", l.texts());
    assert!(!has_text(&l, "dev cluster running") && !has_text(&l, "flows scheduler"));
}

// ---- keys, clicks and the clock ----

#[test]
fn digits_the_walk_and_clicks_change_the_page_and_esc_leaves() {
    let mut h = host(&MemSystem::demo(), 1280, 900);
    // F-SDK-7495: Tab is the host's keyboard walk now (it used to step the pages): Tab to a page tab and Enter opens it
    key(&mut h, '2');
    assert_eq!(h.app.page(), Page::Processes);
    key(&mut h, '1');
    assert_eq!(h.app.page(), Page::Overview);
    key(&mut h, '3');
    assert_eq!(h.app.page(), Page::Agents);
    tap(&mut h, "Mine");
    assert_eq!(h.app.page(), Page::Mine);
    key(&mut h, '9');
    assert_eq!(h.app.page(), Page::Mine, "a number past the last page does nothing");
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
}

#[test]
fn the_sort_keys_and_buttons_order_the_processes() {
    let mut h = host(&MemSystem::demo(), 1280, 900);
    h.app.goto(Page::Processes);
    let first = |h: &Host<SystemApp>| h.app.sorted()[0].name.clone();
    assert_eq!((h.app.sort(), first(&h).as_str()), (Sort::Cpu, "init"));
    key(&mut h, 'n');
    assert_eq!((h.app.sort(), first(&h).as_str()), (Sort::Name, "bash"));
    key(&mut h, 'm');
    assert_eq!(h.app.sort(), Sort::Memory);
    tap(&mut h, "Number");
    assert_eq!((h.app.sort(), h.app.sorted()[0].pid), (Sort::Pid, 1));
    assert!(has_text(&h.record(), "sorted by number"));
}

#[test]
fn up_down_choose_and_the_chosen_row_stays_in_view() {
    let mem = MemSystem::demo();
    mem.change(|s| {
        s.procs = (0..80u32).map(|i| iyakki_ui_sdk::system::ProcLine { pid: 100 + i, user: "ada".into(), name: format!("proc{i}"), cpu: 1.0, rss: 1000, service: String::new(), protected: String::new(), io_read: 0.0, io_write: 0.0 }).collect();
    });
    let mut h = host(&mem, 800, 400);
    h.app.goto(Page::Processes);
    key(&mut h, 'p');
    h.record();
    for _ in 0..60 {
        press(&mut h, UiKey::Down);
    }
    assert_eq!(h.app.chosen(), 60);
    assert!(has_control(&h.record(), "proc60 160"), "the chosen row is scrolled into view");
    press(&mut h, UiKey::Home);
    assert_eq!(h.app.chosen(), 0);
    press(&mut h, UiKey::End);
    assert_eq!(h.app.chosen(), 79);
}

#[test]
fn the_machine_is_read_again_about_once_a_second_of_the_hosts_clock() {
    let mem = MemSystem::demo();
    let mut h = host(&mem, 800, 480);
    let n = |m: &MemSystem| m.calls().iter().filter(|c| *c == "snapshot").count();
    assert_eq!(n(&mem), 1, "read once at the start");
    for _ in 0..3 {
        h.event(&UiEvent::Tick);
    }
    let after = n(&mem);
    assert!(after <= 2, "{after}: a few quick ticks are not a reading each");
}

#[test]
fn a_reading_that_loses_the_role_drops_the_pages_it_had() {
    let mem = MemSystem::demo();
    let mut h = host(&mem, 800, 480);
    h.app.goto(Page::Processes);
    mem.change(|s| s.admin = false);
    h.app.refresh();
    assert_eq!(h.app.page(), Page::Overview);
    assert_eq!(h.app.pages().len(), 3);
}

#[test]
fn id_title_hint_and_help_are_the_apps_own_words() {
    let mut a = app(&MemSystem::demo());
    assert_eq!((a.id(), a.title().as_str()), ("system", "System"));
    assert!(a.hint().contains("figures update every second"));
    a.goto(Page::Processes);
    assert!(a.hint().contains("c m p n sort"));
    assert_eq!(a.help().len(), HELP.len());
}

#[test]
fn every_control_is_named_inside_the_pane_and_big_enough_at_every_size_and_text_size_on_every_page() {
    for (_, w, hh) in SIZES {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                for page in [Page::Overview, Page::Processes, Page::Agents, Page::Hardware, Page::Mine] {
                    for screen in ["page", "confirm"] {
                        if screen == "confirm" && page == Page::Overview {
                            continue;
                        }
                        let mem = MemSystem::demo();
                        let mut h = host(&mem, w, hh);
                        h.touch = touch;
                        h.text_scale = scale;
                        h.app.goto(page);
                        if screen == "confirm" {
                            match page {
                                Page::Agents => h.app.ask_stop_all(),
                                Page::Processes => {
                                    h.app.choose(2);
                                    h.app.ask_signal(true)
                                }
                                _ => {
                                    h.app.choose(0);
                                    h.app.ask_signal(false)
                                }
                            }
                        }
                        let l = h.record();
                        for n in l.a11y() {
                            assert!(!n.name.is_empty(), "a control has no name at {page:?} {screen} {w}x{hh}, text x{scale}");
                            assert!(n.rect.x >= -0.5 && n.rect.y >= -0.5 && n.rect.x + n.rect.w <= w as f32 + 0.5 && n.rect.y + n.rect.h <= hh as f32 + 0.5, "`{}` leaves the pane at {page:?} {screen} {w}x{hh}, text x{scale}: {:?}", n.name, n.rect);
                            if touch && matches!(n.role, Role::Button | Role::ListItem | Role::Tab) && n.name != "Scroll bar" {
                                assert!(n.rect.h >= 44.0 - 0.5, "`{}` is {} high on touch at {page:?} {screen} {w}x{hh}, text x{scale}", n.name, n.rect.h);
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
    for bad in ["rgb(", "rgba(", "Color::new(", "std::fs", "std::net", "std::process", "std::thread", "iyakki_uikit", "iyakki_agent", "iyakki_shell", "iyakki_tile", "iyakki_sysinfo", "\"/proc", "\"/sys", "\"/dev"] {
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
    assert!(manifest.contains(&format!("id = \"{ID}\"")) && manifest.contains("ports = [\"system\"]"));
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
    let mem = MemSystem::demo();
    out.push(("overview", host_look(&mem, look.clone(), w, hh).record()));
    for (kind, page) in [("processes", Page::Processes), ("agents", Page::Agents), ("mine", Page::Mine)] {
        let mut h = host_look(&mem, look.clone(), w, hh);
        h.app.goto(page);
        out.push((kind, h.record()));
    }
    let mut h = host_look(&mem, look, w, hh);
    h.app.goto(Page::Processes);
    h.app.choose(2);
    h.app.ask_signal(false);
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
            if *kind == "overview" || *kind == "confirm" {
                golden(&dir, &format!("{kind}-{key_name}"), "800x480", &f.to_text());
            }
            assert_ne!(c.to_text(), f.to_text(), "{key_name} {kind}: the skin changes how the page is drawn");
        }
    }
}

// ---- the shared scroll harness (F-SDK-870): the process list, the hardware lines and the overview

#[test]
fn the_process_list_scrolls_by_wheel_trackpad_keys_and_a_finger() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let mem = MemSystem::demo();
    mem.change(|s| {
        s.procs = (0..60u32).map(|i| iyakki_ui_sdk::system::ProcLine { pid: 100 + i, user: "ada".into(), name: format!("proc{i}"), cpu: 1.0, rss: 1000, service: String::new(), protected: String::new(), io_read: 0.0, io_write: 0.0 }).collect();
    });
    let mut h = host(&mem, 800, 400);
    h.app.goto(Page::Processes);
    let l = h.record();
    let s = check(&mut h, &Probe::new("the processes", iyakki_ui_sdk::geom::Rect::new(0.0, l.height * 0.5, l.width, l.height * 0.45)).with_keys()).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
}

#[test]
fn the_hardware_lines_scroll_by_wheel_and_trackpad() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let mut h = host(&MemSystem::demo(), 800, 400);
    h.app.goto(Page::Hardware);
    let l = h.record();
    let s = check(&mut h, &Probe::new("the hardware", iyakki_ui_sdk::geom::Rect::new(0.0, l.height * 0.5, l.width, l.height * 0.45))).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
}

#[test]
fn the_overview_scrolls_when_the_pane_is_short() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let mut h = host(&MemSystem::demo(), 800, 300);
    let l = h.record();
    let s = check(&mut h, &Probe::new("the overview", iyakki_ui_sdk::geom::Rect::new(0.0, l.height * 0.4, l.width, l.height * 0.55))).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
}

// ---- the chat tools (F-SDK-982)
#[test]
fn every_system_tool_that_changes_something_asks_and_every_read_does_not() {
    let reads = ["system_status", "system_processes", "system_processes_io", "system_top", "system_busy_why", "performance_report", "system_runs", "system_mine", "system_hardware"];
    let specs = tool_specs();
    assert_eq!(specs.len(), 14);
    for t in &specs {
        assert_eq!(t.ask, !reads.contains(&t.name.as_str()), "{}", t.name);
    }
}

#[test]
fn the_system_read_tools_say_what_the_pages_show() {
    let mem = MemSystem::demo();
    let mut a = app(&mem);
    let st = a.run_tool("system_status", "{}").unwrap();
    assert!(st.contains("iyakki-30ed15") && st.contains("Processor 37% of 8 cores") && st.contains("dev cluster running, 6 pods"), "{st}");
    let p = a.run_tool("system_processes", "{\"sort\":\"pid\"}").unwrap();
    assert!(p.starts_with("1 init: ") && p.contains("cannot be stopped: it is the system itself") && p.contains("default/k3s-0"), "{p}");
    assert!(a.run_tool("system_processes", "{\"sort\":\"colour\"}").is_err());
    assert!(a.run_tool("system_runs", "{}").unwrap().contains("r1: ada · 7 steps, 1 waiting · Summarise the audit log"));
    assert!(a.run_tool("system_mine", "{}").unwrap().contains("2203 bash: a terminal · cannot be stopped: it is this shell"));
    assert!(a.run_tool("system_hardware", "{}").unwrap().lines().count() == 30);
    let mut o = app(&MemSystem::ordinary());
    assert!(o.run_tool("system_processes", "{}").is_err() && o.run_tool("system_hardware", "{}").is_err());
    assert!(a.run_tool("nothing", "{}").is_err());
}

#[test]
fn the_system_stop_tools_do_what_the_dialog_does_with_the_audit_line_and_the_refusals() {
    let mem = MemSystem::demo();
    let mut a = app(&mem);
    assert_eq!(a.run_tool("system_stop_process", "{\"pid\":1}").unwrap_err(), "Process 1 cannot be stopped: it is the system itself.");
    assert!(a.run_tool("system_stop_process", "{\"pid\":99999}").is_err());
    assert_eq!(a.run_tool("system_stop_process", "{\"pid\":38}").unwrap(), "Asked to stop iyakki-core (38).");
    assert_eq!(a.run_tool("system_stop_process", "{\"pid\":75,\"hard\":true}").unwrap(), "Killed iyakki-ui (75).");
    assert_eq!(mem.audit()[0], ("system.stop".to_string(), "38 iyakki-core".to_string()));
    assert_eq!(mem.audit()[1].0, "system.kill");
    mem.refuse(Some("not permitted"));
    assert_eq!(a.run_tool("system_stop_process", "{\"pid\":2201}").unwrap_err(), "Could not stop python3 (2201): not permitted");
    mem.refuse(None);
    assert!(a.run_tool("system_stop_run", "{\"id\":\"nope\"}").is_err());
    assert_eq!(a.run_tool("system_stop_run", "{\"id\":\"r2\"}").unwrap(), "Stopping bob's run.");
    assert!(mem.calls().contains(&"stop_run r2".to_string()));
    assert_eq!(a.run_tool("system_stop_all_runs", "{}").unwrap(), "Told 1 run to stop.");
    assert_eq!(a.run_tool("system_stop_all_runs", "{}").unwrap_err(), "No run is going on.");
    // an ordinary person may stop their own program but not another process
    let ord = MemSystem::ordinary();
    let mut o = app(&ord);
    assert!(o.run_tool("system_stop_process", "{\"pid\":38}").is_err());
    assert!(o.run_tool("system_stop_process", "{\"pid\":2202}").is_ok());
}

// ---- grouped by service, what a pod is busy with, the dev cluster's log window (F-SDK-981)

use iyakki_ui_sdk::event::Mods;

const LOG: &str = "level=info msg=\"starting\"\nlevel=error msg=\"image *pull* failed [retry](x)\"\nthird line";

/// The words of a frame in reading order (the canvas draws a wrapped text word by word).
fn has_words(l: &DisplayList, phrase: &str) -> bool {
    l.texts().join(" ").contains(phrase)
}

fn admin_host(mem: &MemSystem, w: u32, hh: u32) -> Host<SystemApp> {
    let mut h = host(mem, w, hh);
    h.app.goto(Page::Processes);
    h
}

#[test]
fn the_processes_group_by_service_with_the_machines_own_in_one_line() {
    let mem = MemSystem::demo();
    mem.change(|s| {
        s.procs[5].service = "default/k3s-0".into();
        s.procs[6].service = "data/clickhouse-0".into();
    });
    let mut h = admin_host(&mem, 1280, 900);
    assert!(!h.app.grouped());
    tap(&mut h, "By service");
    assert!(h.app.grouped());
    let g = h.app.groups();
    let names_of: Vec<&str> = g.iter().map(|x| x.name.as_str()).collect();
    assert_eq!(g.len(), 3, "{names_of:?}");
    let host_line = g.iter().find(|x| x.name == "host").unwrap();
    assert_eq!(host_line.count, 9);
    assert_eq!(g.iter().find(|x| x.name == "default/k3s-0").unwrap().pod, Some(("default".into(), "k3s-0".into())));
    assert!(host_line.pod.is_none());
    let l = h.record();
    assert!(has_control(&l, "host 9 processes") && has_control(&l, "default/k3s-0 2 processes"), "{:?}", names(&l));
    assert!(has_control(&l, "Single processes"));
    // one process cannot be stopped from a group
    key(&mut h, 'k');
    assert!(h.app.confirming().is_none());
    assert!(h.app.status().unwrap().0.contains("Switch grouping off"));
    tap(&mut h, "Single processes");
    assert!(!h.app.grouped());
    // memory sort orders the groups by memory
    key(&mut h, 'g');
    key(&mut h, 'm');
    let by_mem = h.app.groups();
    assert!(by_mem.windows(2).all(|w| w[0].rss >= w[1].rss));
}

#[test]
fn what_is_this_pod_busy_with_is_audited_read_by_the_port_and_opens_selectable_text() {
    let mem = MemSystem::demo();
    mem.set_pod_busy_text("k3s-0", "cpu 350m\nmemory 1.2Gi\nlevel=error *oops*");
    let mut h = admin_host(&mem, 1280, 900);
    // a process of the machine itself is not a pod
    h.app.choose(1);
    key(&mut h, 'b');
    assert!(h.app.win.as_ref().is_some_and(|w| w.title.starts_with("What the machine is busy with")), "a line that is not a pod gets the machine's own answer in the window");
    h.app.win = None;
    assert!(!mem.calls().iter().any(|c| c.starts_with("ask_pod_busy")));
    // the pod's own process
    let at = h.app.sorted().iter().position(|p| p.service == "default/k3s-0").unwrap();
    h.app.choose(at);
    tap(&mut h, "What is it busy with");
    assert!(mem.calls().contains(&"ask_pod_busy default/k3s-0".to_string()));
    assert!(mem.audit().contains(&("system.pod_busy".to_string(), "default/k3s-0".to_string())));
    assert!(h.app.window_title().is_none(), "the answer comes later");
    h.event(&UiEvent::Tick);
    assert_eq!(h.app.window_title(), Some("What k3s-0 is busy with"));
    let l = h.record();
    assert!(has_words(&l, "memory 1.2Gi") && has_words(&l, "*oops*"), "{:?}", l.texts());
    // a refusal is shown in its words
    let mut h2 = admin_host(&mem, 1280, 900);
    let at = h2.app.sorted().iter().position(|p| p.service == "default/k3s-0").unwrap();
    h2.app.choose(at);
    mem.refuse(Some("kubectl is not reachable"));
    key(&mut h2, 'b');
    assert!(h2.app.status().unwrap().0.contains("kubectl is not reachable"));
    // and the group's line reaches the same pod
    mem.refuse(None);
    key(&mut h2, 'g');
    let gi = h2.app.groups().iter().position(|g| g.name == "default/k3s-0").unwrap();
    h2.app.choose(gi);
    assert_eq!(h2.app.selected_pod(), Some(("default".into(), "k3s-0".into())));
}

#[test]
fn the_cluster_log_opens_as_text_that_is_selected_and_copied_through_the_port() {
    let mem = MemSystem::demo();
    mem.set_cluster_log(Some(LOG));
    let mut h = host(&mem, 1280, 900);
    tap(&mut h, "Cluster log");
    assert!(mem.audit().contains(&("devcluster.logs".to_string(), String::new())));
    assert_eq!(h.app.window_title(), Some("The dev cluster's log"));
    let l = h.record();
    // plain text: markers stay as written
    assert!(has_words(&l, "image *pull* failed [retry](x)"), "{:?}", l.texts());
    assert_eq!(h.app.window_text().unwrap().lines().count(), 3);
    // Ctrl+A, Ctrl+C
    h.event(&UiEvent::KeyMod(UiKey::Char('a'), Mods::CTRL));
    h.event(&UiEvent::KeyMod(UiKey::Char('c'), Mods::CTRL));
    let copied = mem.copied();
    assert_eq!(copied.len(), 1);
    assert!(copied[0].contains("level=info") && copied[0].contains("third line"), "{copied:?}");
    assert!(h.app.status().unwrap().0.starts_with("Copied "));
    // the Copy button copies all when nothing is selected
    press(&mut h, UiKey::Esc);
    assert!(h.app.window_title().is_some(), "Esc clears the selection first");
    tap(&mut h, "Copy");
    assert_eq!(mem.copied().len(), 2);
    // Esc closes
    press(&mut h, UiKey::Esc);
    assert!(h.app.window_title().is_none());
    tap(&mut h, "Cluster log");
    tap(&mut h, "Close");
    assert!(h.app.window_title().is_none());
    // a tap on a page tab leaves the window for that page
    tap(&mut h, "Cluster log");
    tap(&mut h, "Mine");
    assert!(h.app.window_title().is_none() && h.app.page() == Page::Mine);
}

#[test]
fn the_log_window_is_for_administrators_with_a_cluster_and_says_why_it_cannot_open() {
    let mem = MemSystem::demo();
    mem.set_cluster_log(None);
    let mut h = host(&mem, 1280, 900);
    key(&mut h, 'l');
    assert!(h.app.window_title().is_none());
    assert!(h.app.status().unwrap().0.contains("not running"));
    mem.change(|s| s.cluster.installed = false);
    h.app.refresh();
    assert!(!has_control(&h.record(), "Cluster log"));
    let ord = MemSystem::ordinary();
    let mut o = host(&ord, 1280, 900);
    assert!(!has_control(&o.record(), "Cluster log"));
    key(&mut o, 'l');
    assert!(o.app.window_title().is_none());
    assert!(!ord.calls().iter().any(|c| c.starts_with("cluster_log")));
}

#[test]
fn a_long_log_scrolls_by_wheel_trackpad_keys_and_a_finger() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let mem = MemSystem::demo();
    mem.set_cluster_log(Some(&(0..300).map(|i| format!("line {i} of the cluster log")).collect::<Vec<_>>().join("\n")));
    let mut h = host(&mem, 800, 400);
    tap(&mut h, "Cluster log");
    let l = h.record();
    let s = check(&mut h, &Probe::new("the log", iyakki_ui_sdk::geom::Rect::new(0.0, l.height * 0.5, l.width, l.height * 0.4)).with_keys()).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
}

#[test]
fn the_log_window_names_every_control_and_fits_at_every_size_and_text_size_on_touch() {
    for (_, w, hh) in SIZES {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                let mem = MemSystem::demo();
                mem.set_cluster_log(Some(LOG));
                let mut h = host(&mem, w, hh);
                h.touch = touch;
                h.text_scale = scale;
                h.app.open_cluster_log();
                let l = h.record();
                for n in l.a11y() {
                    assert!(!n.name.is_empty(), "no name at {w}x{hh} x{scale}");
                    assert!(n.rect.x >= -0.5 && n.rect.y >= -0.5 && n.rect.x + n.rect.w <= w as f32 + 0.5 && n.rect.y + n.rect.h <= hh as f32 + 0.5, "`{}` leaves the pane {w}x{hh} x{scale}: {:?}", n.name, n.rect);
                    if touch && matches!(n.role, Role::Button | Role::Tab) {
                        assert!(n.rect.h >= 44.0 - 0.5, "`{}` is {} high on touch at {w}x{hh} x{scale}", n.name, n.rect.h);
                    }
                }
            }
        }
    }
}

fn service_screens(look: Look, w: u32, hh: u32) -> Vec<(&'static str, DisplayList)> {
    let mem = MemSystem::demo();
    mem.set_cluster_log(Some(LOG));
    let mut out = Vec::new();
    let mut h = host_look(&mem, look.clone(), w, hh);
    h.app.goto(Page::Processes);
    h.app.set_grouped(true);
    out.push(("grouped", h.record()));
    let mut h = host_look(&mem, look, w, hh);
    h.app.open_cluster_log();
    out.push(("clusterlog", h.record()));
    out
}

#[test]
fn the_grouped_page_and_the_log_window_match_their_golden_files_at_three_sizes_and_in_material() {
    use iyakki_ui_sdk::skins::{shipped, MATERIAL_FLAVOURS};
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for (name, w, hh) in SIZES {
        for (kind, l) in service_screens(Look::default(), w, hh) {
            golden(&dir, kind, name, &l.to_text());
        }
    }
    for key_name in ["material-light", "material-dark"] {
        assert!(MATERIAL_FLAVOURS.contains(&key_name));
        let look = shipped().into_iter().find(|(k, _)| k == key_name).unwrap().1.unwrap_or_else(|p| panic!("{p:?}")).look;
        for (kind, l) in service_screens(look, 800, 480) {
            golden(&dir, &format!("{kind}-{key_name}"), "800x480", &l.to_text());
        }
    }
}

#[test]
fn the_service_tools_group_read_a_pod_and_the_log_with_the_audit_line_and_ask() {
    let specs = tool_specs();
    assert_eq!(specs.len(), 14);
    for n in ["system_pod_busy", "system_cluster_log"] {
        assert!(specs.iter().find(|t| t.name == n).unwrap().ask, "{n}");
    }
    let mem = MemSystem::demo();
    mem.set_cluster_log(Some(LOG));
    mem.set_pod_busy_text("k3s-0", "cpu 350m");
    let mut a = app(&mem);
    let g = a.run_tool("system_processes", "{\"by_service\":true}").unwrap();
    assert!(g.contains("host: 11 processes") && g.contains("default/k3s-0: 1 process"), "{g}");
    assert_eq!(a.run_tool("system_pod_busy", "{\"namespace\":\"default\",\"pod\":\"k3s-0\"}").unwrap(), "cpu 350m");
    assert!(a.run_tool("system_pod_busy", "{\"namespace\":\"default\",\"pod\":\"nothing\"}").is_err());
    assert!(a.run_tool("system_pod_busy", "{}").is_err());
    assert!(mem.audit().contains(&("system.pod_busy".to_string(), "default/k3s-0".to_string())));
    assert_eq!(a.run_tool("system_cluster_log", "{}").unwrap().lines().count(), 3);
    assert!(mem.audit().contains(&("devcluster.logs".to_string(), String::new())));
    mem.set_cluster_log(None);
    assert!(a.run_tool("system_cluster_log", "{}").unwrap_err().contains("not running"));
    let mut o = app(&MemSystem::ordinary());
    assert!(o.run_tool("system_cluster_log", "{}").is_err() && o.run_tool("system_pod_busy", "{\"namespace\":\"a\",\"pod\":\"b\"}").is_err());
}

// ---- the WASM tile starts without asking (F-SDK-2482)

#[test]
fn a_deferred_app_asks_nothing_while_it_is_made_and_reads_the_machine_at_its_first_heartbeat() {
    let mem = MemSystem::demo();
    let app = SystemApp::deferred(Box::new(mem.clone()));
    assert!(mem.calls().is_empty(), "nothing is asked while the module is made");
    assert!(!app.snapshot().admin, "until the machine is read the app knows nobody");
    let mut h = Host::new(app, Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    h.event(&UiEvent::Tick);
    assert_eq!(mem.calls(), ["snapshot"], "the first heartbeat reads the machine, once");
    assert!(h.app.snapshot().admin && h.app.snapshot().procs.len() == 12);
    assert_eq!(h.app.pages().len(), 5, "an administrator's pages appear after the first reading");
}

/// F-SDK-7495 (F-SDK-284, lane W4-W2, test first): the keyboard walk reaches every button and tab of SYSTEM. Key decision: Tab used to step the pages; the digits
/// 1 to 5 still jump to a page and each page tab is a control the walk visits, so Tab is the host's walk key here (the older page test now uses the digits).
/// Added with the `wants_walk` line in `lib.rs`; remove both together.
#[test]
fn the_keyboard_walk_reaches_every_button_and_tab() {
    let mut h = host(&MemSystem::demo(), 1280, 900);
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

// F-SDK-811b: the question card is kept until its exit has been seen
fn full_motion_host_asking(mem: &MemSystem) -> Host<SystemApp> {
    let mut h = host(mem, 1280, 900);
    h.set_look(Look { motion: iyakki_ui_sdk::look::Motion::Full, ..Look::default() });
    h.app.goto(Page::Processes);
    h.app.choose(1);
    key(&mut h, 'k');
    h.tick(1000);
    let _ = h.record();
    h
}

#[test]
fn a_cancelled_stop_card_fades_out_and_is_dropped_when_closed() {
    let mem = MemSystem::demo();
    let mut h = full_motion_host_asking(&mem);
    assert!(h.app.confirming().is_some());
    h.tick(1050);
    key(&mut h, 'n');
    h.tick(1060);
    assert!(has_text(&h.record(), "Ask to stop"), "the card vanished at the answer: no exit was seen");
    h.tick(9000);
    assert!(!has_text(&h.record(), "Ask to stop"), "the card stayed after its exit");
    assert!(h.app.confirming().is_none() && !mem.calls().iter().any(|c| c.starts_with("signal")));
}

#[test]
fn a_confirmed_stop_runs_at_once_and_the_card_fades_out_after() {
    let mem = MemSystem::demo();
    let mut h = full_motion_host_asking(&mem);
    h.tick(1050);
    key(&mut h, 'y');
    h.tick(1060);
    assert!(mem.calls().iter().any(|c| c.starts_with("signal")), "the stop waited for the fade");
    assert!(has_text(&h.record(), "Ask to stop"));
    h.tick(9000);
    assert!(!has_text(&h.record(), "Ask to stop"));
}

/// F-SDK-811b: with reduced motion the answered stop card is gone at the next frame (no exit to wait for) and the stop still runs at once.
#[test]
fn with_reduced_motion_the_answered_stop_card_is_gone_at_once() {
    let mem = MemSystem::demo();
    let mut h = host(&mem, 1280, 900);
    h.set_look(Look { motion: iyakki_ui_sdk::look::Motion::Reduced, ..Look::default() });
    h.app.goto(Page::Processes);
    h.app.choose(1);
    key(&mut h, 'k');
    h.tick(1000);
    assert!(has_text(&h.record(), "Ask to stop"));
    h.tick(1050);
    key(&mut h, 'y');
    h.tick(1060);
    assert!(mem.calls().iter().any(|c| c.starts_with("signal")));
    assert!(!has_text(&h.record(), "Ask to stop"), "no exit to see: the card is gone at the next frame");
}

/// KI-12402: an empty hardware report says why in words after Read again, not "Nothing to show."
#[test]
fn an_empty_hardware_page_says_why_after_read_again() {
    let mem = MemSystem::demo();
    mem.set_hardware(vec![]);
    let mut h = host(&mem, 1280, 900);
    h.record();
    h.app.goto(Page::Hardware);
    key(&mut h, 'r');
    let l = h.record();
    assert!(!has_text(&l, "Nothing to show."), "{:?}", l.texts());
    assert!(has_text(&l, "hardware facts"), "{:?}", l.texts());
    // the page that has facts shows them
    mem.set_hardware(vec!["00:00.0 device 0: driver drv0".into()]);
    key(&mut h, 'r');
    assert!(has_text(&h.record(), "00:00.0 device 0: driver drv0"));
}

/// KI-12402: the next snapshot carries no hardware lines and must not wipe the page that was read.
#[test]
fn the_hardware_page_keeps_its_lines_when_the_next_snapshot_comes() {
    let mem = MemSystem::demo();
    let mut h = host(&mem, 1280, 900);
    h.record();
    h.app.goto(Page::Hardware);
    key(&mut h, 'r');
    assert!(has_text(&h.record(), "00:00.0 device 0: driver drv0"));
    h.app.refresh();
    assert!(has_text(&h.record(), "00:00.0 device 0: driver drv0"), "{:?}", h.record().texts());
}

// ---- disk use per process (what keeps writing while the machine is idle)
#[test]
fn the_processes_can_be_sorted_by_disk_writes_and_say_the_rates() {
    let mem = MemSystem::demo();
    let mut a = app(&mem);
    // the tool lists the top writers first, with both rates and the memory
    let t = a.run_tool("system_processes_io", "{}").unwrap();
    let first = t.lines().next().unwrap();
    assert!(first.starts_with("149 k3s: ") && first.contains("write 173.6 KB/s") && first.contains("read 0 B/s"), "{t}");
    assert!(t.lines().count() <= 25 + 1);
    // a quiet process (no writes) is not listed as a writer
    assert!(!t.contains("pipewire"), "{t}");
    // the Processes page sorts by writes with the key w and shows the rate in the row
    let mut h = host(&mem, 800, 600);
    h.app.goto(Page::Processes);
    h.event(&UiEvent::Key(UiKey::Char('w')));
    assert_eq!(h.app.sort, Sort::Write);
    let a = &mut h.app;
    assert_eq!(a.sorted()[0].name, "k3s");
    assert!(a.rows().iter().any(|r| r.right.contains("write 173.6 KB/s")), "{:?}", a.rows().iter().map(|r| r.right.clone()).collect::<Vec<_>>());
    // an ordinary person gets no process list, so no writers either
    assert!(app(&MemSystem::ordinary()).run_tool("system_processes_io", "{}").is_err());
    // when nothing writes, the tool says so in words
    let mut quiet = MemSystem::demo();
    let mut s = quiet.snapshot();
    s.procs.iter_mut().for_each(|p| {
        p.io_write = 0.0;
        p.io_read = 0.0;
    });
    quiet = MemSystem::new(s);
    assert!(app(&quiet).run_tool("system_processes_io", "{}").unwrap().contains("No process is writing to a disk"));
}

// ---- "what is using memory, the disk, the processor": one function for the chat tools and the button
#[test]
fn system_top_lists_the_top_processes_by_what_was_asked_with_owner_and_service() {
    let mut a = app(&MemSystem::demo());
    let cpu = a.run_tool("system_top", "{\"by\":\"cpu\",\"n\":3}").unwrap();
    assert_eq!(cpu.lines().count(), 3, "{cpu}");
    assert!(cpu.lines().next().unwrap().starts_with("1 init: 40% of one core") && cpu.contains("root"), "{cpu}");
    let mem = a.run_tool("system_top", "{\"by\":\"memory\",\"n\":2}").unwrap();
    assert!(mem.lines().next().unwrap().contains("900.0 MB"), "{mem}");
    let w = a.run_tool("system_top", "{\"by\":\"write\"}").unwrap();
    assert!(w.lines().next().unwrap().starts_with("149 k3s: writing 173.6 KB/s") && w.contains("default/k3s-0"), "{w}");
    assert!(a.run_tool("system_top", "{\"by\":\"read\"}").unwrap().contains("No process"), "nothing reads in the demo");
    assert!(a.run_tool("system_top", "{\"by\":\"colour\"}").is_err());
    assert!(app(&MemSystem::ordinary()).run_tool("system_top", "{}").is_err());
}

#[test]
fn busy_why_names_the_threads_of_process_one_and_says_expected_or_unexpected_for_each_top_process() {
    let mut a = app(&MemSystem::demo());
    let t = a.run_tool("system_busy_why", "{}").unwrap();
    assert!(t.contains("Threads of process 1") && t.contains("audio-out 92%"), "{t}");
    assert!(t.lines().any(|l| l.starts_with("1 init") && l.contains("unexpected") && l.contains("audio-out")), "the system itself at 40% is unexpected and names its busiest thread: {t}");
    assert!(t.lines().any(|l| l.contains("k3s") && l.contains("unexpected") && l.contains("writing")), "{t}");
    assert!(t.lines().any(|l| l.contains("pipewire") && l.contains("expected") && !l.contains("unexpected")) || !t.contains("pipewire"), "{t}");
    // the button on a line that is not a pod gives the same text in the window (one code path)
    let mem = MemSystem::demo();
    let mut h = host(&mem, 800, 600);
    h.app.goto(Page::Processes);
    h.event(&UiEvent::Key(UiKey::Char('b')));
    assert!(h.app.win.as_ref().is_some_and(|w| w.title.starts_with("What the machine is busy with")), "the window opened");
    assert_eq!(h.app.busy_text(), t, "screen and chat tool say the same");
    assert!(app(&MemSystem::ordinary()).run_tool("system_busy_why", "{}").is_err());
}

// ---- F-PERF-03: the performance report (a free read tool; the same numbers and budgets as dist/release/measure-runtime.sh)
mod perf_tests {
    use super::*;
    use crate::perf::{self, Budget, State};
    use iyakki_ui_sdk::host::EventStat;

    fn stat(app: &str, p95: f32, max: f32) -> EventStat {
        EventStat { app: app.into(), tick: false, count: 500, p50_ms: 1.0, p95_ms: p95, max_ms: max }
    }
    fn demo_snap() -> iyakki_ui_sdk::system::Snapshot {
        use iyakki_ui_sdk::system::SystemPort;
        MemSystem::demo().snapshot()
    }
    fn budgets() -> Vec<Budget> {
        let b = |id, max| Budget { id, label: id, unit: "x", max };
        vec![b("pid1_idle_cpu_pct", Some(5.0)), b("idle_write_kib_s_total", Some(1000.0)), b("ui_event_max_ms", Some(50.0)), b("ui_event_p95_ms", None), b("boot_to_sign_in_s", Some(12.0))]
    }

    #[test]
    fn each_budget_gets_a_verdict_over_ok_no_budget_or_unmeasured_and_never_ok_without_a_number() {
        let snap = demo_snap();
        let r = perf::readings(&budgets(), &snap, &[stat("files", 3.0, 80.0)]);
        let get = |id: &str| r.iter().find(|x| x.id == id).unwrap();
        assert_eq!(get("pid1_idle_cpu_pct").state, State::Over, "the demo core uses 40 percent: {:?}", get("pid1_idle_cpu_pct"));
        assert_eq!(get("idle_write_kib_s_total").state, State::Ok);
        assert_eq!(get("ui_event_max_ms").state, State::Over, "80 ms against 50");
        assert_eq!(get("ui_event_max_ms").value, Some(80.0));
        assert_eq!(get("ui_event_p95_ms").state, State::NoBudget);
        let boot = get("boot_to_sign_in_s");
        assert_eq!(boot.state, State::Unmeasured, "the boot time is only measured by the QEMU run");
        assert!(boot.value.is_none() && boot.note.contains("measure-runtime"), "{boot:?}");
    }

    #[test]
    fn without_any_event_statistics_the_ui_figures_are_unmeasured_not_zero() {
        let snap = demo_snap();
        let r = perf::readings(&budgets(), &snap, &[]);
        assert_eq!(r.iter().find(|x| x.id == "ui_event_max_ms").unwrap().state, State::Unmeasured);
    }

    #[test]
    fn the_report_names_the_busiest_thread_and_says_over_per_line_for_administrators_only() {
        let text = perf::report_text(&budgets(), &demo_snap(), &[]);
        assert!(text.lines().any(|l| l.contains("pid1_idle_cpu_pct") && l.contains("40") && l.contains("over")), "{text}");
        assert!(text.contains("busiest thread") && text.contains("audio-out"), "{text}");
        assert!(text.lines().any(|l| l.contains("ui_event_p95_ms") && l.contains("unmeasured")), "{text}");
        // the tool gives the report to an administrator and refuses the others
        let mut a = app(&MemSystem::demo());
        let t = a.run_tool("performance_report", "{}").unwrap();
        assert!(t.contains("pid1_idle_cpu_pct") && t.contains("budgets"), "{t}");
        assert!(app(&MemSystem::ordinary()).run_tool("performance_report", "{}").is_err());
    }

    #[test]
    fn the_budget_table_equals_the_shipped_budget_file() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(root.join("dist/release/runtime-budgets.json")).unwrap()).unwrap();
        let file: Vec<(String, Option<f64>)> = v["metrics"].as_array().unwrap().iter().map(|m| (m["id"].as_str().unwrap().to_string(), m["max"].as_f64())).collect();
        let table: Vec<(String, Option<f64>)> = perf::BUDGETS.iter().map(|b| (b.id.to_string(), b.max)).collect();
        assert_eq!(table, file, "crates/iyakki-app-system/src/perf.rs and dist/release/runtime-budgets.json must hold the same ids and ceilings");
    }
}
