//! The behaviour tests of K8S as an SDK app (the read-only slice). The old tile's own tests (`iyakki-tile-k8s`, `src/fake_tests.rs`, `src/cluster_switch_tests.rs`, and the
//! shell's `k8s_tile_tests.rs`) are about the cluster client, the feed's retries, the switcher and the changes; this slice ports what it does: the choices of cluster,
//! namespace and kind, the table with its sort and filter, the four tabs of an object and the logs' controls (the first block). Then what the SDK adds: every control
//! named, inside the pane and 44 high on touch at three sizes and text 1x and 3x on every page, the source rules, golden frames at three sizes and Material skins, and the
//! shared scroll harness.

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

fn host_look(mem: &MemK8s, look: Look, w: u32, h: u32) -> Host<K8sApp> {
    Host::new(K8sApp::new(Box::new(mem.clone())), look, Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

fn host(mem: &MemK8s) -> Host<K8sApp> {
    host_look(mem, Look::default(), 1280, 900)
}

fn center_of(l: &DisplayList, name: &str) -> (f32, f32) {
    l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).unwrap_or_else(|| panic!("no control named {name}: {:?}", names(l)))
}

fn tap(h: &mut Host<K8sApp>, name: &str) {
    let l = h.record();
    let (x, y) = center_of(&l, name);
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

fn key(h: &mut Host<K8sApp>, c: char) -> Flow {
    h.event(&UiEvent::Key(UiKey::Char(c)))
}

fn press(h: &mut Host<K8sApp>, k: UiKey) -> Flow {
    h.event(&UiEvent::Key(k))
}

fn typed(h: &mut Host<K8sApp>, s: &str) {
    h.event(&UiEvent::Text(s.into()));
}

fn has_text(l: &DisplayList, part: &str) -> bool {
    l.texts().iter().any(|t| t.contains(part))
}

fn names(l: &DisplayList) -> Vec<String> {
    l.a11y().into_iter().map(|n| n.name).collect()
}

fn ids(h: &Host<K8sApp>) -> Vec<String> {
    h.app.rows().iter().map(|r| r.id()).collect()
}

// ---- what the screen does ----

#[test]
fn the_first_screen_lists_the_pods_of_every_namespace_of_the_chosen_cluster() {
    let mem = MemK8s::demo();
    let mut h = host(&mem);
    assert_eq!((h.app.page(), h.app.kind(), h.app.namespace()), (Page::Browse, "pods", ""));
    assert_eq!(h.app.rows().len(), 5);
    assert_eq!(h.app.feed(), &Feed::Ready);
    let l = h.record();
    for t in ["Cluster: Dev cluster (managed k3s)", "Namespace: all", "Kind: Pods", "5 pods", "web-6d8f9c7b5-abcde", "CrashLoopBackOff"] {
        assert!(has_text(&l, t), "{t} missing: {:?}", l.texts());
    }
    assert_eq!(mem.asked(), ["list pods all"]);
}

#[test]
fn a_namespace_is_chosen_from_its_list_with_the_pod_counts_and_the_table_follows() {
    let mem = MemK8s::demo();
    let mut h = host(&mem);
    key(&mut h, 'n');
    assert_eq!(h.app.page(), Page::Namespaces);
    let l = h.record();
    assert!(has_text(&l, "All namespaces") && has_text(&l, "kube-system") && has_text(&l, "1 pods, 1 failing") && has_text(&l, "2 pods"), "{:?}", l.texts());
    typed(&mut h, "data");
    press(&mut h, UiKey::Enter);
    assert_eq!((h.app.page(), h.app.namespace()), (Page::Browse, "data"));
    assert_eq!(ids(&h), ["data/db-0", "data/batch-28391"]);
    assert_eq!(mem.asked().last().unwrap(), "list pods data");
    // and back to all namespaces
    key(&mut h, 'n');
    typed(&mut h, "all");
    press(&mut h, UiKey::Enter);
    assert_eq!((h.app.namespace(), h.app.rows().len()), ("", 5));
}

#[test]
fn a_kind_is_chosen_from_its_list_and_the_columns_follow() {
    let mem = MemK8s::demo();
    let mut h = host(&mem);
    key(&mut h, 'k');
    assert_eq!(h.app.page(), Page::Kinds);
    typed(&mut h, "deploy");
    press(&mut h, UiKey::Enter);
    assert_eq!((h.app.page(), h.app.kind()), (Page::Browse, "deployments"));
    assert_eq!(ids(&h), ["default/web", "data/db"]);
    let l = h.record();
    assert!(has_text(&l, "Kind: Deployments") && has_text(&l, "Up-to-date") && has_text(&l, "2/2"), "{:?}", l.texts());
    // a cluster-wide kind has no namespace in its row ids
    key(&mut h, 'k');
    typed(&mut h, "nodes");
    press(&mut h, UiKey::Enter);
    assert_eq!(ids(&h), ["dev-node"]);
}

#[test]
fn another_cluster_is_chosen_from_the_switcher_and_keeps_its_own_namespace_and_kind() {
    let mem = MemK8s::demo();
    let mut h = host(&mem);
    key(&mut h, 'n');
    typed(&mut h, "data");
    press(&mut h, UiKey::Enter);
    key(&mut h, 'c');
    assert_eq!(h.app.page(), Page::Clusters);
    assert!(has_text(&h.record(), "gpu-box") && has_text(&h.record(), "Running"));
    typed(&mut h, "gpu");
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.page(), Page::Browse);
    assert!(mem.asked().contains(&"select profile:gpu-box".to_string()));
    assert_eq!(h.app.namespace(), "", "the other cluster starts from all namespaces");
    assert!(h.app.status().unwrap().0.contains("gpu-box"), "{:?}", h.app.status());
    assert!(has_text(&h.record(), "Cluster: gpu-box"));
    // back to the first: its own choice is still there
    key(&mut h, 'c');
    typed(&mut h, "dev");
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.namespace(), "data");
}

#[test]
fn the_filter_keeps_the_rows_that_hold_every_word_and_escape_clears_it_before_it_leaves() {
    let mem = MemK8s::demo();
    let mut h = host(&mem);
    key(&mut h, '/');
    typed(&mut h, "crash kube");
    assert_eq!(ids(&h), ["kube-system/api-7c9d4f8b6-klmno"]);
    assert!(has_text(&h.record(), "5 pods · 1 shown") && has_text(&h.record(), "Filter: crash kube"));
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.filter(), "crash kube");
    typed(&mut h, "zzz");
    assert_eq!(h.app.rows().len(), 1, "keys outside the filter box are not typed");
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay);
    assert_eq!((h.app.filter(), h.app.rows().len()), ("", 5));
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
    // a filter with no match says so
    key(&mut h, '/');
    typed(&mut h, "nothing like this");
    assert!(has_text(&h.record(), "No row matches the filter."));
    press(&mut h, UiKey::Backspace);
    assert!(h.app.filter().ends_with("thi"));
}

#[test]
fn a_tap_on_a_header_sorts_by_that_column_and_again_the_other_way() {
    let mem = MemK8s::demo();
    let mut h = host(&mem);
    tap(&mut h, "Sort by Restarts");
    assert_eq!(h.app.sort_state().map(|s| (s.0.to_string(), s.1)), Some(("Restarts".to_string(), SortDir::Asc)));
    assert_eq!(h.app.rows().len(), 5);
    tap(&mut h, "Sort by Restarts");
    assert_eq!(h.app.sort_state().map(|s| s.1), Some(SortDir::Desc));
}

#[test]
fn a_row_opens_its_object_and_the_four_tabs_show_summary_yaml_events_and_logs() {
    let mem = MemK8s::demo();
    let mut h = host(&mem);
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.page(), Page::Object);
    let o = h.app.object().unwrap().clone();
    assert_eq!((o.kind.as_str(), o.ns.as_str()), ("pods", "default"));
    let l = h.record();
    assert!(has_text(&l, "Pods · default/") && has_text(&l, "Node") && has_text(&l, "dev-node"), "{:?}", l.texts());
    key(&mut h, '2');
    assert_eq!(h.app.tab(), Tab::Yaml);
    assert!(has_text(&h.record(), "kind: Pod") && has_text(&h.record(), "  name: "), "{:?}", h.record().texts());
    key(&mut h, '3');
    assert!(has_text(&h.record(), "Back-off restarting failed container") && has_text(&h.record(), "×14"));
    key(&mut h, '4');
    assert_eq!(h.app.tab(), Tab::Logs);
    assert!(has_text(&h.record(), "[app]"), "{:?}", h.record().texts());
    assert!(mem.asked().iter().any(|a| a.starts_with("logs default/") && a.ends_with("previous=false tail=100")));
    // Left and Right move along the tabs
    press(&mut h, UiKey::Left);
    assert_eq!(h.app.tab(), Tab::Events);
    // Esc goes back to the table, and Esc there leaves
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay);
    assert_eq!(h.app.page(), Page::Browse);
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
}

#[test]
fn a_secrets_values_are_masked_and_a_tap_opens_a_row_and_back_closes_it() {
    let mem = MemK8s::demo();
    let mut h = host(&mem);
    key(&mut h, 'k');
    typed(&mut h, "secret");
    press(&mut h, UiKey::Enter);
    tap(&mut h, "db-password");
    assert_eq!(h.app.page(), Page::Object, "a tap on a row opens it");
    key(&mut h, '2');
    let l = h.record();
    assert!(has_text(&l, "\u{2022}\u{2022}\u{2022}") && !l.texts().iter().any(|t| t.contains("hunter")), "{:?}", l.texts());
    tap(&mut h, "Back");
    assert_eq!(h.app.page(), Page::Browse);
}

#[test]
fn the_logs_controls_choose_the_container_the_previous_run_and_how_many_lines() {
    let mem = MemK8s::demo();
    let mut h = host(&mem);
    press(&mut h, UiKey::Enter);
    key(&mut h, '4');
    key(&mut h, 'o');
    assert_eq!(h.app.log_ask().container, "sidecar");
    key(&mut h, 'p');
    assert!(h.app.log_ask().previous);
    key(&mut h, 't');
    assert_eq!(h.app.log_ask().tail, 500);
    key(&mut h, 't');
    key(&mut h, 't');
    assert_eq!(h.app.log_ask().tail, 100, "the tail goes round");
    let l = h.record();
    assert!(has_text(&l, "[sidecar]") && has_text(&l, "(previous)"));
    for want in ["Container: sidecar", "Previous: on", "Tail: 100"] {
        assert!(names(&l).iter().any(|n| n == want), "{want} missing: {:?}", names(&l));
    }
    assert!(mem.asked().iter().any(|a| a.contains("sidecar previous=true tail=500")));
    tap(&mut h, "Tail: 100");
    assert_eq!(h.app.log_ask().tail, 500);
}

#[test]
fn logs_are_for_pods_only_and_the_tab_is_not_offered_for_another_kind() {
    let mem = MemK8s::demo();
    let mut h = host(&mem);
    key(&mut h, 'k');
    typed(&mut h, "deploy");
    press(&mut h, UiKey::Enter);
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.page(), Page::Object);
    key(&mut h, '4');
    assert_eq!(h.app.tab(), Tab::Summary);
    assert!(h.app.status().unwrap().0.contains("Logs are for pods") && !h.app.status().unwrap().1);
    assert!(!names(&h.record()).iter().any(|n| n == "Logs"), "{:?}", names(&h.record()));
}

#[test]
fn a_cluster_that_cannot_be_asked_says_why_instead_of_an_empty_table_and_recovers() {
    let mem = MemK8s::demo();
    let mut h = host(&mem);
    mem.set_down(Some("The dev cluster is not running. Start it from Settings."));
    key(&mut h, 'r');
    assert!(matches!(h.app.feed(), Feed::Failed(_)));
    let l = h.record();
    assert!(has_text(&l, "The dev cluster is not running."), "{:?}", l.texts());
    assert!(!has_text(&l, "web-6d8f9c7b5-abcde"), "no stale rows under a failure that is not transient");
    mem.set_down(None);
    key(&mut h, 'r');
    assert_eq!((h.app.feed(), h.app.rows().len()), (&Feed::Ready, 5));
}

#[test]
fn an_object_that_is_still_loading_says_so_and_a_read_again_brings_it() {
    let mem = MemK8s::demo();
    mem.set_slow(1);
    let mut h = host(&mem);
    press(&mut h, UiKey::Enter);
    assert!(has_text(&h.record(), "Loading the summary…"));
    key(&mut h, 'r');
    assert!(has_text(&h.record(), "dev-node"));
    // and a failure of the object is shown in words
    mem.set_down(Some("forbidden: cannot get pods"));
    key(&mut h, 'r');
    assert!(has_text(&h.record(), "forbidden: cannot get pods"));
}

#[test]
fn the_table_is_read_again_on_the_heartbeat_and_not_under_a_picker() {
    let mem = MemK8s::demo();
    let mut h = host(&mem);
    let n = mem.asked().len();
    h.tick(1000);
    assert_eq!(mem.asked().len(), n + 1);
    h.tick(1500);
    assert_eq!(mem.asked().len(), n + 1, "not again so soon");
    key(&mut h, 'k');
    h.tick(9000);
    assert_eq!(mem.asked().len(), n + 1, "nothing is read under a picker");
}

#[test]
fn id_title_hint_and_help_are_the_apps_own_words() {
    let mut a = K8sApp::empty();
    assert_eq!((a.id(), a.title().as_str()), ("k8s", "K8S"));
    assert!(a.hint().contains("c cluster") && a.wants_all_keys() && !a.wants_keyboard());
    a.open_picker(Page::Kinds);
    assert!(a.wants_keyboard() && a.hint().contains("Esc back"));
    assert_eq!(a.help().len(), HELP.len());
}

#[test]
fn every_control_is_named_inside_the_pane_and_big_enough_at_every_size_and_text_size_on_every_page() {
    for (_, w, hh) in SIZES {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                for screen in ["browse", "clusters", "namespaces", "kinds", "summary", "yaml", "events", "logs", "down"] {
                    let mem = MemK8s::demo();
                    let mut h = host_look(&mem, Look::default(), w, hh);
                    h.touch = touch;
                    h.text_scale = scale;
                    match screen {
                        "clusters" => h.app.open_picker(Page::Clusters),
                        "namespaces" => h.app.open_picker(Page::Namespaces),
                        "kinds" => h.app.open_picker(Page::Kinds),
                        "summary" | "yaml" | "events" | "logs" => {
                            h.app.open(ObjKey { kind: "pods".into(), ns: "default".into(), name: "web-6d8f9c7b5-abcde".into() });
                            h.app.choose_tab(match screen {
                                "yaml" => Tab::Yaml,
                                "events" => Tab::Events,
                                "logs" => Tab::Logs,
                                _ => Tab::Summary,
                            });
                        }
                        "down" => {
                            mem.set_down(Some("The cluster is not reachable."));
                            h.app.reload_table();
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
    for bad in ["rgb(", "rgba(", "Color::new(", "std::fs", "std::net", "std::process", "std::thread", "iyakki_uikit", "iyakki_agent", "iyakki_shell", "iyakki_tile", "iyakki_shared", "iyakki_k8s_model", "kubectl(", "\"/proc", "\"/sys", "\"/dev"] {
        assert!(!code.contains(bad), "src/lib.rs contains `{bad}`: colours come from cx.colors(), the cluster only through a port");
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
    assert!(manifest.contains(&format!("id = \"{ID}\"")) && manifest.contains("ports = [\"k8s\", \"dock\"]"));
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
    let mem = MemK8s::demo();
    out.push(("browse", host_look(&mem, look.clone(), w, hh).record()));
    let mut h = host_look(&mem, look.clone(), w, hh);
    h.app.open_picker(Page::Namespaces);
    out.push(("namespaces", h.record()));
    let pod = ObjKey { kind: "pods".into(), ns: "default".into(), name: "web-6d8f9c7b5-abcde".into() };
    let mut h = host_look(&mem, look.clone(), w, hh);
    h.app.open(pod.clone());
    out.push(("summary", h.record()));
    h.app.choose_tab(Tab::Yaml);
    out.push(("yaml", h.record()));
    let mut h = host_look(&mem, look.clone(), w, hh);
    h.app.open(pod);
    h.app.choose_tab(Tab::Logs);
    out.push(("logs", h.record()));
    let allowed = MemK8s::demo();
    let mut h = host_look(&allowed, look.clone(), w, hh);
    h.event(&UiEvent::Key(UiKey::Char('a')));
    out.push(("allowed", h.record()));
    h.app.open(ObjKey { kind: "deployments".into(), ns: "default".into(), name: "web".into() });
    out.push(("changes", h.record()));
    h.event(&UiEvent::Key(UiKey::Char('d')));
    out.push(("ask", h.record()));
    let down = MemK8s::demo();
    down.set_down(Some("The dev cluster is not running. Start it from Settings."));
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
            if matches!(*kind, "browse" | "summary" | "ask") {
                golden(&dir, &format!("{kind}-{key_name}"), "800x480", &f.to_text());
            }
            assert_ne!(c.to_text(), f.to_text(), "{key_name} {kind}: the skin changes how the page is drawn");
        }
    }
}

// ---- the shared scroll harness (F-SDK-870): long lists on a short pane

#[test]
fn a_long_table_scrolls_by_wheel_and_trackpad() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let mem = MemK8s::demo();
    mem.add_pods(80);
    let mut h = host_look(&mem, Look::default(), 800, 400);
    let l = h.record();
    let s = check(&mut h, &Probe::new("the pods", iyakki_ui_sdk::geom::Rect::new(0.0, l.height * 0.65, l.width, l.height * 0.25))).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
}

/// F-SDK-740 (lane LD): a finger drags the long table, and the last pod can be reached.
#[test]
fn a_finger_drag_scrolls_the_long_table_and_the_last_pod_can_be_reached() {
    use iyakki_ui_sdk::scrolltest::{check, finger_to_end, Probe, Touch};
    let mem = MemK8s::demo();
    mem.add_pods(80);
    let mut h = host_look(&mem, Look::default(), 800, 400);
    let l = h.record();
    let area = || iyakki_ui_sdk::geom::Rect::new(0.0, l.height * 0.65, l.width, l.height * 0.25);
    let s = check(&mut h, &Probe::new("the pods", area())).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(s.touch, Touch::Dragged, "the table takes the finger's drags");
    let n = finger_to_end(&mut h, &Probe::new("the pods", area()), "pod-79").unwrap_or_else(|e| panic!("{e}"));
    assert!(n > 1, "{n}");
}

#[test]
fn the_yaml_of_an_object_scrolls_by_wheel_trackpad_and_keys() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let mem = MemK8s::demo();
    let mut h = host_look(&mem, Look::default(), 800, 400);
    h.app.open(ObjKey { kind: "pods".into(), ns: "default".into(), name: "web-6d8f9c7b5-abcde".into() });
    h.app.choose_tab(Tab::Yaml);
    let l = h.record();
    let s = check(&mut h, &Probe::new("the yaml", iyakki_ui_sdk::geom::Rect::new(0.0, l.height * 0.65, l.width, l.height * 0.25)).with_keys()).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
}

#[test]
fn the_logs_start_at_the_newest_line() {
    let mem = MemK8s::demo();
    let mut h = host_look(&mem, Look::default(), 800, 400);
    h.app.open(ObjKey { kind: "pods".into(), ns: "default".into(), name: "web-6d8f9c7b5-abcde".into() });
    h.app.choose_tab(Tab::Logs);
    h.record();
    let l = h.record();
    assert!(has_text(&l, "line 99"), "the end of the log is shown first: {:?}", l.texts());
    assert!(!has_text(&l, "line 0 "), "the beginning is scrolled out");
}

/// F-SDK-7495 (F-SDK-284): the keyboard walk reaches every button and tab of K8S. The key decision: the screen uses no Tab key of its own and
/// the walk is not offered while a text field is in focus, so its own letter and Enter keys still work. Added with the `wants_walk` line in `lib.rs`;
/// remove both together.
#[test]
fn the_keyboard_walk_reaches_every_button_and_tab() {
    let mem = MemK8s::demo();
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
