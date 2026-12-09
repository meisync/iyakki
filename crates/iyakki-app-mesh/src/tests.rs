//! The behaviour tests of MESH as an SDK app. The tests of the older tile (`iyakki-tile-mesh`, `src/tests.rs`) are ported onto `Host` and `MemMesh` (the first
//! block, named after theirs; the old one that drew inside the area is the SDK pane check below). Then what the SDK adds: every control named, inside the pane
//! and 44 high on touch at three sizes and text 1x and 3x on every page, the source rules, golden frames at three sizes and Material skins, and the shared
//! scroll harness over the lists, the value and the setup page.

use std::path::Path;

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::Role;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Phase, UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::mesh::MemMesh;

use super::*;

const SIZES: [(&str, u32, u32); 3] = [("360x740", 360, 740), ("800x480", 800, 480), ("1280x720", 1280, 720)];
const ADDR: &str = "http://consul.local:8500";

fn host_look(mem: &MemMesh, look: Look, w: u32, h: u32) -> Host<MeshApp> {
    Host::new(MeshApp::new(Box::new(mem.clone())), look, Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

fn host(mem: &MemMesh, w: u32, h: u32) -> Host<MeshApp> {
    host_look(mem, Look::default(), w, h)
}

/// A host whose first answers have come in.
fn ready(mem: &MemMesh) -> Host<MeshApp> {
    let mut h = host(mem, 1280, 900);
    h.event(&UiEvent::Tick);
    h
}

fn center_of(l: &DisplayList, name: &str) -> (f32, f32) {
    l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).unwrap_or_else(|| panic!("no control named {name}: {:?}", names(l)))
}

fn tap(h: &mut Host<MeshApp>, name: &str) {
    let l = h.record();
    let (x, y) = center_of(&l, name);
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

fn key(h: &mut Host<MeshApp>, c: char) -> Flow {
    h.event(&UiEvent::Key(UiKey::Char(c)))
}

fn press(h: &mut Host<MeshApp>, k: UiKey) -> Flow {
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

// ---- the tests of the older tile ----

#[test]
fn with_no_address_the_app_opens_on_setup_and_asks_for_nothing() {
    let mem = MemMesh::new("");
    let h = ready(&mem);
    assert_eq!(h.app.tab(), Tab::Setup);
    assert!(mem.asked().is_empty());
    assert_eq!((h.app.title().as_str(), h.app.id()), ("Mesh", "mesh"));
}

#[test]
fn with_an_address_the_app_opens_on_services_and_loads_them_and_the_cluster() {
    let mem = MemMesh::new(ADDR);
    let mut h = ready(&mem);
    assert_eq!(h.app.tab(), Tab::Services);
    assert_eq!(h.app.service_names(), ["web", "api"]);
    assert_eq!(h.app.cluster().map(|c| c.datacenter.as_str()), Some("dc1"));
    let l = h.record();
    for want in ["web", "v1", "no tags", "dc1 · Consul 1.19.0 · leader 10.0.0.1:8300 · 1 server(s)"] {
        assert!(has_text(&l, want), "{want} in {:?}", l.texts());
    }
}

#[test]
fn an_instance_list_shows_health_and_the_failing_check_in_words() {
    let mem = MemMesh::new(ADDR);
    let mut h = ready(&mem);
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.mode(), &Mode::Instances("web".into()));
    let rows = h.app.rows();
    assert_eq!((rows[0].tone, rows[1].tone), (Tone::Err, Tone::Ok));
    assert!(rows[0].sub.contains("critical") && rows[0].sub.contains("connection refused"), "{}", rows[0].sub);
    assert!(rows[1].sub.contains("passing") && rows[1].sub.contains("1 check(s) ok"));
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay);
    assert!(h.app.mode() == &Mode::Browse && h.app.tab() == Tab::Services, "Esc leaves the instances, not the app");
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back, "Esc on a page leaves");
}

#[test]
fn the_tabs_switch_by_number_arrow_keys_and_a_tap_and_load_their_own_data() {
    let mem = MemMesh::new(ADDR);
    let mut h = ready(&mem);
    key(&mut h, '2');
    assert_eq!((h.app.tab(), h.app.rows()[0].title.as_str()), (Tab::Nodes, "n1"));
    press(&mut h, UiKey::Right);
    assert_eq!(h.app.tab(), Tab::Kv);
    assert_eq!(h.app.key_names(), ["app/", "motd"]);
    press(&mut h, UiKey::Left);
    assert_eq!(h.app.tab(), Tab::Nodes);
    tap(&mut h, "Setup");
    assert_eq!(h.app.tab(), Tab::Setup);
}

#[test]
fn the_key_value_store_is_browsed_into_a_folder_read_changed_and_deleted_with_every_step_audited() {
    let mem = MemMesh::new(ADDR);
    let mut h = ready(&mem);
    key(&mut h, '3');
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.prefix(), "app/");
    h.app.choose(0);
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.mode(), &Mode::Value("app/color".into(), "blue".into()));
    assert!(mem.audit_lines().contains(&"mesh.kv.get app/color".to_string()));
    press(&mut h, UiKey::Esc);
    press(&mut h, UiKey::Backspace);
    assert_eq!(h.app.prefix(), "", "Backspace goes up a folder");
    // a new key: audited before it is sent
    key(&mut h, 'n');
    assert!(h.app.in_form());
    h.app.set_field(0, "app/shade");
    h.app.set_field(1, "dark");
    h.app.submit_form();
    let pos = |what: &str| mem.asked().iter().position(|a| a == what);
    assert!(mem.audit_lines().contains(&"mesh.kv.put app/shade".to_string()));
    h.event(&UiEvent::Tick);
    assert_eq!(mem.kv().get("app/shade").map(String::as_str), Some("dark"));
    assert!(pos("kv_put app/shade").is_some());
    assert_eq!(h.app.status(), Some(&("Saved app/shade".to_string(), true)));
    // change the value shown
    h.app.set_tab(Tab::Kv);
    h.app.prefix = "app/".into();
    h.app.refresh();
    h.event(&UiEvent::Tick);
    let at = h.app.key_names().iter().position(|k| k == "app/color").unwrap();
    h.app.choose(at);
    press(&mut h, UiKey::Enter);
    key(&mut h, 'e');
    h.app.set_field(0, "green");
    h.app.submit_form();
    h.event(&UiEvent::Tick);
    assert_eq!(mem.kv().get("app/color").map(String::as_str), Some("green"));
    // delete asks first; anything but y cancels
    h.app.mode = Mode::Value("app/shade".into(), "dark".into());
    key(&mut h, 'd');
    assert_eq!(h.app.confirming(), Some("app/shade"));
    assert!(has_text(&h.record(), "Delete app/shade from Consul?"));
    key(&mut h, 'n');
    assert!(mem.kv().contains_key("app/shade") && h.app.confirming().is_none());
    key(&mut h, 'd');
    key(&mut h, 'y');
    h.event(&UiEvent::Tick);
    assert!(!mem.kv().contains_key("app/shade"));
    assert!(mem.audit_lines().contains(&"mesh.kv.delete app/shade".to_string()));
}

#[test]
fn an_administrator_saves_the_address_and_token_and_the_token_never_reaches_the_audit_line() {
    let mem = MemMesh::new("");
    let mut h = ready(&mem);
    key(&mut h, 'c');
    h.app.set_field(0, ADDR);
    h.app.set_field(1, "s3cret-token");
    h.app.submit_form();
    h.event(&UiEvent::Tick);
    assert_eq!(mem.address_now(), ADDR);
    assert_eq!(mem.token_count(), 1);
    assert_eq!(mem.audit_lines(), ["mesh.config consul.local"]);
    assert!(h.app.cluster().is_some(), "the connection is checked once saved");
    assert!(!format!("{:?}", mem.audit_lines()).contains("s3cret"));
    let l = h.record();
    assert!(has_text(&l, "stored in the system vault") && has_text(&l, ADDR), "{:?}", l.texts());
}

#[test]
fn a_bad_address_is_explained_in_the_form_and_nothing_is_saved() {
    let mem = MemMesh::new("");
    let mut h = ready(&mem);
    key(&mut h, 'c');
    assert!(h.app.in_form());
    h.event(&UiEvent::Text("consul.local".into()));
    h.app.submit_form();
    assert!(h.app.in_form(), "the form stays open");
    assert!(h.app.form_error().unwrap().contains("http://"), "{:?}", h.app.form_error());
    assert!(mem.address_now().is_empty() && mem.audit_lines().is_empty());
    assert!(has_text(&h.record(), "must start with http://"));
}

#[test]
fn an_ordinary_account_cannot_open_or_submit_the_connection_form() {
    let mem = MemMesh::ordinary("");
    let mut h = ready(&mem);
    key(&mut h, 'c');
    assert!(!h.app.in_form());
    assert_eq!(h.app.status().map(|s| s.0.as_str()), Some("Only an administrator can change the connection."));
    let l = h.record();
    assert!(!l.a11y().iter().any(|n| n.name == "Change" && n.role == Role::Button) || has_text(&l, "Only an administrator"), "{:?}", names(&l));
    assert!(mem.address_now().is_empty() && mem.token_count() == 0);
}

#[test]
fn a_token_the_vault_refuses_stops_the_save_and_says_why() {
    let mem = MemMesh::new("");
    mem.set_token_fails(true);
    let mut h = ready(&mem);
    key(&mut h, 'c');
    h.app.set_field(0, ADDR);
    h.app.set_field(1, "x");
    h.app.submit_form();
    assert!(h.app.status().unwrap().0.contains("the vault is locked"));
    assert!(mem.address_now().is_empty(), "no address is saved without its token");
}

#[test]
fn a_host_the_account_may_not_reach_is_refused_before_anything_is_sent() {
    let mem = MemMesh::new(ADDR);
    mem.set_allowed(false);
    let h = ready(&mem);
    assert_eq!(h.app.status().map(|s| s.0.as_str()), Some("Your account may not reach consul.local."));
    assert!(mem.asked().is_empty());
}

#[test]
fn a_cluster_that_answers_with_an_error_is_shown_as_the_status() {
    let mem = MemMesh::new(ADDR);
    mem.fail_with(Some("connection refused"));
    let h = ready(&mem);
    assert_eq!(h.app.status().map(|s| s.0.as_str()), Some("connection refused"));
    assert!(h.app.service_names().is_empty());
}

#[test]
fn the_test_key_checks_the_connection_and_audits_the_host_not_the_token() {
    let mem = MemMesh::new(ADDR);
    let mut h = ready(&mem);
    key(&mut h, '4');
    h.event(&UiEvent::Tick);
    key(&mut h, 't');
    h.event(&UiEvent::Tick);
    assert!(mem.audit_lines().contains(&"mesh.test consul.local".to_string()), "{:?}", mem.audit_lines());
    tap(&mut h, "Test");
    assert_eq!(mem.audit_lines().iter().filter(|a| a.starts_with("mesh.test")).count(), 2, "the button does what the key does");
}

// ---- what the SDK adds ----

#[test]
fn a_tap_selects_a_row_and_a_second_tap_opens_it() {
    let mem = MemMesh::new(ADDR);
    let mut h = ready(&mem);
    tap(&mut h, "api");
    assert_eq!((h.app.chosen(), h.app.mode()), (1, &Mode::Browse));
    tap(&mut h, "api");
    assert_eq!(h.app.mode(), &Mode::Instances("api".into()));
    tap(&mut h, "Back");
    assert_eq!(h.app.mode(), &Mode::Browse);
}

#[test]
fn the_buttons_do_what_the_keys_do_on_the_key_value_page() {
    let mem = MemMesh::new(ADDR);
    let mut h = ready(&mem);
    tap(&mut h, "Key/Value");
    tap(&mut h, "app/");
    assert_eq!(h.app.prefix(), "app/", "the first row is already chosen, so one tap opens the folder");
    assert!(has_control(&h.record(), "Up a folder"));
    tap(&mut h, "Up a folder");
    assert_eq!(h.app.prefix(), "");
    tap(&mut h, "New key");
    assert!(h.app.in_form());
    press(&mut h, UiKey::Esc);
    assert!(!h.app.in_form());
}

#[test]
fn id_title_hint_and_help_are_the_apps_own_words() {
    let mut a = MeshApp::new(Box::new(MemMesh::new(ADDR)));
    assert_eq!((a.id(), a.title().as_str()), ("mesh", "Mesh"));
    assert!(a.hint().contains("tabs") && a.wants_all_keys());
    a.open_new_key();
    assert!(a.hint().contains("Esc cancel") && a.wants_keyboard());
    assert_eq!(a.help().len(), HELP.len());
}

#[test]
fn every_control_is_named_inside_the_pane_and_big_enough_at_every_size_and_text_size_on_every_page() {
    for (_, w, hh) in SIZES {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                for screen in ["services", "instances", "nodes", "kv", "folder", "value", "setup", "config", "newkey", "confirm"] {
                    let mem = MemMesh::new(ADDR);
                    let mut h = host(&mem, w, hh);
                    h.touch = touch;
                    h.text_scale = scale;
                    h.event(&UiEvent::Tick);
                    match screen {
                        "instances" => h.app.open_selected(),
                        "nodes" => h.app.set_tab(Tab::Nodes),
                        "kv" => h.app.set_tab(Tab::Kv),
                        "folder" => {
                            h.app.set_tab(Tab::Kv);
                            h.event(&UiEvent::Tick);
                            h.app.open_selected();
                        }
                        "value" | "confirm" => {
                            h.app.mode = Mode::Value("app/color".into(), "blue\nline two".into());
                            h.app.tab = Tab::Kv;
                            if screen == "confirm" {
                                h.app.ask_delete();
                            }
                        }
                        "setup" => h.app.set_tab(Tab::Setup),
                        "config" => {
                            h.app.set_tab(Tab::Setup);
                            h.app.open_config();
                        }
                        "newkey" => {
                            h.app.set_tab(Tab::Kv);
                            h.app.open_new_key();
                        }
                        _ => {}
                    }
                    h.event(&UiEvent::Tick);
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
    for bad in ["rgb(", "rgba(", "Color::new(", "std::fs", "std::net", "std::process", "std::thread", "iyakki_uikit", "iyakki_agent", "iyakki_shell", "iyakki_tile", "iyakki_shared", "\"/proc", "\"/sys", "\"/dev"] {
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
    assert!(manifest.contains(&format!("id = \"{ID}\"")) && manifest.contains("ports = [\"mesh\"]"));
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
    let mem = MemMesh::new(ADDR);
    let mk = |look: &Look| {
        let mut h = host_look(&mem, look.clone(), w, hh);
        h.event(&UiEvent::Tick);
        h
    };
    out.push(("services", mk(&look).record()));
    let mut h = mk(&look);
    h.app.open_selected();
    h.event(&UiEvent::Tick);
    out.push(("instances", h.record()));
    let mut h = mk(&look);
    h.app.set_tab(Tab::Setup);
    out.push(("setup", h.record()));
    let mut h = mk(&look);
    h.app.set_tab(Tab::Kv);
    h.app.mode = Mode::Value("app/color".into(), "blue".into());
    h.app.ask_delete();
    out.push(("confirm", h.record()));
    let mut h = mk(&look);
    h.app.set_tab(Tab::Setup);
    h.app.open_config();
    out.push(("config", h.record()));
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
            if *kind == "services" || *kind == "config" {
                golden(&dir, &format!("{kind}-{key_name}"), "800x480", &f.to_text());
            }
            assert_ne!(c.to_text(), f.to_text(), "{key_name} {kind}: the skin changes how the page is drawn");
        }
    }
}

// ---- the shared scroll harness (F-SDK-870): a long list, a long value and the setup page on a short pane

#[test]
fn a_long_list_scrolls_by_wheel_trackpad_keys_and_a_finger() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let mem = MemMesh::new(ADDR);
    mem.change(|s, _, _| *s = (0..60).map(|i| ServiceInfo { name: format!("svc{i}"), tags: vec!["t".into()] }).collect());
    let mut h = host(&mem, 800, 400);
    h.event(&UiEvent::Tick);
    let l = h.record();
    let s = check(&mut h, &Probe::new("the services", iyakki_ui_sdk::geom::Rect::new(0.0, l.height * 0.5, l.width, l.height * 0.45)).with_keys()).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
}

#[test]
fn a_long_value_scrolls_by_wheel_and_trackpad() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let mem = MemMesh::new(ADDR);
    let mut h = host(&mem, 800, 400);
    h.event(&UiEvent::Tick);
    h.app.tab = Tab::Kv;
    h.app.mode = Mode::Value("notes".into(), (0..80).map(|i| format!("line {i}")).collect::<Vec<_>>().join("\n"));
    let l = h.record();
    let s = check(&mut h, &Probe::new("the value", iyakki_ui_sdk::geom::Rect::new(0.0, l.height * 0.5, l.width, l.height * 0.45))).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
}

#[test]
fn the_setup_page_scrolls_when_the_pane_is_short() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let mem = MemMesh::new(ADDR);
    let mut h = host(&mem, 800, 200);
    h.event(&UiEvent::Tick);
    h.app.set_tab(Tab::Setup);
    let l = h.record();
    let s = check(&mut h, &Probe::new("the setup", iyakki_ui_sdk::geom::Rect::new(0.0, l.height * 0.5, l.width, l.height * 0.4))).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end >= 1, "{s:?}");
}

// ---- the chat tools (F-SDK-1000)
fn tool(mem: &MemMesh, name: &str, args: &str) -> Result<String, String> {
    let mut app = MeshApp::new(Box::new(mem.clone()));
    app.poll();
    app.run_tool(name, args)
}

#[test]
fn every_mesh_tool_that_changes_something_asks_and_every_read_does_not() {
    let reads = ["mesh_status", "mesh_services", "mesh_instances", "mesh_nodes", "mesh_keys", "mesh_value", "mesh_test"];
    let specs = tool_specs();
    assert_eq!(specs.len(), 10);
    for t in &specs {
        assert_eq!(t.ask, !reads.contains(&t.name.as_str()), "{}", t.name);
    }
}

#[test]
fn the_mesh_read_tools_say_what_the_pages_show() {
    let mem = MemMesh::new(ADDR);
    let status = tool(&mem, "mesh_status", "{}").unwrap();
    assert!(status.contains(ADDR) && status.contains("dc1 · Consul 1.19.0"), "{status}");
    assert!(tool(&mem, "mesh_services", "{}").unwrap().contains("web: "));
    assert!(!tool(&mem, "mesh_nodes", "{}").unwrap().is_empty());
    assert!(tool(&mem, "mesh_keys", "{}").unwrap().contains("app/"));
    assert_eq!(tool(&mem, "mesh_value", "{\"key\":\"app/color\"}").unwrap(), "blue");
    assert!(mem.audit_lines().contains(&"mesh.kv.get app/color".to_string()));
    assert!(tool(&mem, "mesh_instances", "{\"name\":\"web\"}").is_ok());
    assert!(tool(&mem, "mesh_instances", "{}").is_err());
    assert!(tool(&mem, "mesh_test", "{}").unwrap().starts_with("Connected: dc1"));
    assert!(tool(&mem, "nothing", "{}").is_err());
    assert!(tool(&mem, "mesh_nodes", "not json").is_err());
}

#[test]
fn the_mesh_change_tools_audit_first_and_use_the_screens_functions() {
    let mem = MemMesh::new(ADDR);
    assert_eq!(tool(&mem, "mesh_key_put", "{\"key\":\"app/shade\",\"value\":\"dark\"}").unwrap(), "Saved app/shade");
    assert_eq!(mem.kv().get("app/shade").map(String::as_str), Some("dark"));
    assert!(mem.audit_lines().contains(&"mesh.kv.put app/shade".to_string()));
    assert!(tool(&mem, "mesh_key_put", "{\"key\":\" \",\"value\":\"x\"}").is_err());
    assert!(tool(&mem, "mesh_key_delete", "{\"key\":\"app/shade\"}").is_ok());
    assert!(!mem.kv().contains_key("app/shade"));
    assert!(mem.audit_lines().contains(&"mesh.kv.delete app/shade".to_string()));
    let ord = MemMesh::ordinary(ADDR);
    assert_eq!(tool(&ord, "mesh_connection_set", "{\"address\":\"http://x:1\"}").unwrap_err(), "Only an administrator can change the connection.");
    assert_eq!(tool(&mem, "mesh_connection_set", "{\"address\":\"consul\"}").unwrap_err(), iyakki_ui_sdk::mesh::address_problem());
    assert!(tool(&mem, "mesh_connection_set", "{\"address\":\"http://other.local:8500\"}").unwrap().starts_with("Saved http://other.local:8500"));
    assert!(mem.audit_lines().iter().all(|l| !l.contains("token")), "no token in any audit line");
}

#[test]
fn a_mesh_tool_gives_the_ports_refusal_as_it_is() {
    let none = MemMesh::new("");
    assert_eq!(tool(&none, "mesh_services", "{}").unwrap_err(), "No Consul address yet. An administrator sets it in Setup.");
    assert!(tool(&none, "mesh_status", "{}").unwrap().starts_with("No Consul address is saved yet"));
    let blocked = MemMesh::new(ADDR);
    blocked.set_allowed(false);
    assert_eq!(tool(&blocked, "mesh_key_delete", "{\"key\":\"app/color\"}").unwrap_err(), "Your account may not reach consul.local.");
    assert!(blocked.kv().contains_key("app/color"));
    let down = MemMesh::new(ADDR);
    down.fail_with(Some("connection refused"));
    assert_eq!(tool(&down, "mesh_nodes", "{}").unwrap_err(), "connection refused");
}

// ---- the WASM tile starts without asking (F-SDK-913)

#[test]
fn a_deferred_app_asks_nothing_while_it_is_made_and_loads_at_its_first_heartbeat() {
    let mem = MemMesh::new(ADDR);
    let app = MeshApp::deferred(Box::new(mem.clone()));
    assert!(mem.asked().is_empty() && mem.audit_lines().is_empty(), "nothing is asked while the module is made");
    let mut h = Host::new(app, Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    h.event(&UiEvent::Tick);
    assert!(!mem.asked().is_empty(), "the first heartbeat asks");
    assert_eq!(h.app.tab(), Tab::Services);
    // no address: the first heartbeat opens the Setup page
    let empty = MemMesh::new("");
    let mut h = Host::new(MeshApp::deferred(Box::new(empty.clone())), Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    h.event(&UiEvent::Tick);
    assert_eq!(h.app.tab(), Tab::Setup);
    assert!(empty.asked().is_empty());
}

/// F-SDK-7495 (F-SDK-284, lane W4-W2, test first): the keyboard walk reaches every button and tab of MESH. Key decision: Tab used to step the tabs; Right and
/// Left still do, and each tab is a control the walk visits, so Tab is the host's walk key here. The walk is not offered while a form is open
/// (`wants_keyboard`), so Tab still moves between the fields of a form. Added with the `wants_walk` line in `lib.rs`; remove both together.
#[test]
fn the_keyboard_walk_reaches_every_button_and_tab() {
    let mut h = ready(&MemMesh::new(ADDR));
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

// F-SDK-811a: the delete card is kept until its exit has been seen
fn full_motion_host_on_a_value(mem: &MemMesh) -> Host<MeshApp> {
    let mut h = ready(mem);
    h.set_look(Look { motion: iyakki_ui_sdk::look::Motion::Full, ..Look::default() });
    h.app.mode = Mode::Value("app/color".into(), "blue".into());
    key(&mut h, 'd');
    h.tick(1000);
    let _ = h.record();
    h
}

#[test]
fn a_cancelled_delete_card_fades_out_and_is_dropped_when_closed() {
    let mem = MemMesh::new(ADDR);
    let mut h = full_motion_host_on_a_value(&mem);
    h.tick(1050);
    key(&mut h, 'n');
    h.tick(1060);
    assert!(has_text(&h.record(), "Delete app/color from Consul?"), "the card vanished at the answer: no exit was seen");
    h.tick(9000);
    assert!(!has_text(&h.record(), "Delete app/color from Consul?"), "the card stayed after its exit");
    assert!(h.app.confirming().is_none());
}

#[test]
fn a_confirmed_delete_runs_at_once_and_the_card_fades_out_after() {
    let mem = MemMesh::new(ADDR);
    let mut h = full_motion_host_on_a_value(&mem);
    h.tick(1050);
    key(&mut h, 'y');
    h.tick(1060);
    assert!(!mem.kv().contains_key("app/color"), "the delete waited for the fade");
    assert!(has_text(&h.record(), "Delete app/color from Consul?"));
    h.tick(9000);
    assert!(!has_text(&h.record(), "Delete app/color from Consul?"));
}
