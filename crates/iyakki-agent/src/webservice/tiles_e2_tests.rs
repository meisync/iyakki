//! The browser tiles of lane E2 as real wasm in the real web service: DEV TOOLS over the `devtools` domain (F-SDK-2364), DASH over the `dash` domain (F-SDK-2107) and K8S over the
//! `k8s` domain (F-SDK-4800). The machine is the SDK's made-up port kept on a
//! thread of its own, so the tile's `CoreDevTools`, the tile door, the capability check, the domain file and the audit are the real ones.

use super::*;
use crate::webservice::tiledomain::scripted::MemDomain;

fn open(h: &H, ann: &str, tile: &str, w: i64, ht: i64) -> Value {
    runs_tile_named(h, ann, tile, json!({"width": w, "height": ht}));
    runs_tile_named(h, ann, tile, json!({"events": [{"type": "tick", "dt_ms": 100}]}));
    runs_tile_named(h, ann, tile, json!({"events": [{"type": "tick", "dt_ms": 100}]}))
}

fn seen(h: &H) -> Vec<(String, String)> {
    h.extras.domains.seen.lock().unwrap().clone()
}

fn tick(h: &H, ann: &str, tile: &str) -> Value {
    runs_tile_named(h, ann, tile, json!({"events": [{"type": "tick", "dt_ms": 100}]}))
}

/// Click the text `label` of a frame (near its first character), as a pointer does.
fn click_label(h: &H, ann: &str, tile: &str, v: &Value, label: &str) -> Value {
    let o = v["frame"]["ops"].as_array().unwrap().iter().find(|o| o["op"] == "text" && o["text"] == label).unwrap_or_else(|| panic!("no text {label} in {:?}", texts(v)));
    click_at(h, ann, tile, o["x"].as_i64().unwrap() + 4, o["y"].as_i64().unwrap() + 4)
}

#[test]
fn the_devtools_tile_runs_a_pure_tool_without_the_core_reads_a_file_through_the_devtools_domain_and_names_no_path_in_the_audit() {
    use crate::webservice::tiledevtools;
    use iyakki_ui_sdk::devtools::{tools::TOOLS, MemDevTools};
    let h = harness("agent-api", |_| {});
    let ann = h.ann();
    h.extras.domains.serve("devtools", MemDomain::new(MemDevTools::new, |p: &mut MemDevTools, a, m, j| tiledevtools::call_on(p, a, m, j)));
    let v = open(&h, &ann, "devtools", 800, 480);
    for want in ["JSON", "Base64"] {
        assert!(texts(&v).iter().any(|x| x.contains(want)), "{want} in {:?}", texts(&v));
    }
    assert!(seen(&h).is_empty(), "the tools are pure: nothing is asked of the core while the tile is drawn: {:?}", seen(&h));
    // a pure tool runs inside the sandbox with no call to the core
    let first = TOOLS[0].actions[0].0;
    type_into(&h, &ann, "devtools", r#"{"b":[1,2],"a":1}"#);
    let v = click_label(&h, &ann, "devtools", &tick(&h, &ann, "devtools"), first);
    assert!(texts(&v).iter().any(|x| x.contains("\"b\"") || x.contains("\"a\"")), "{:?}", texts(&v));
    assert!(seen(&h).is_empty(), "{:?}", seen(&h));
    // a file the made-up machine does not let the account read: the core's sentence is drawn and nothing pretends to have read it
    click_label(&h, &ann, "devtools", &tick(&h, &ann, "devtools"), "Clear");
    type_into(&h, &ann, "devtools", "@/etc/shadow");
    click_label(&h, &ann, "devtools", &tick(&h, &ann, "devtools"), first);
    let v = tick(&h, &ann, "devtools");
    assert!(seen(&h).contains(&("devtools".into(), "read_text".into())), "{:?}", seen(&h));
    assert!(texts(&v).iter().any(|x| x.contains("may not read")), "{:?}", texts(&v));
    let lines = h.accounts.lines().join("\n");
    assert!(lines.contains("tile.call tile=devtools tool=devtools_read_text") && !lines.contains("/etc/shadow"), "the path is in no audit line: {lines}");
}

#[test]
fn a_machine_that_serves_no_devtools_domain_says_so_in_words_for_a_file() {
    use iyakki_ui_sdk::devtools::tools::TOOLS;
    let h = harness("agent-api", |_| {});
    let ann = h.ann();
    open(&h, &ann, "devtools", 800, 480);
    let first = TOOLS[0].actions[0].0;
    type_into(&h, &ann, "devtools", "@/etc/hosts");
    click_label(&h, &ann, "devtools", &tick(&h, &ann, "devtools"), first);
    let v = tick(&h, &ann, "devtools");
    assert!(texts(&v).iter().any(|x| x.contains("does not serve")), "{:?}", texts(&v));
}

#[test]
fn the_dash_tile_lists_the_boards_opens_one_and_draws_its_panels_through_the_dash_domain_and_names_no_board_in_the_audit() {
    use crate::webservice::tiledash;
    use iyakki_ui_sdk::dash::MemDash;
    let h = harness("agent-api", |_| {});
    let ann = h.ann();
    h.extras.domains.serve("dash", MemDomain::new(MemDash::demo, |p: &mut MemDash, a, m, j| tiledash::call_on(p, a, m, j)));
    let v = open(&h, &ann, "dash", 800, 600);
    assert!(texts(&v).iter().any(|x| x.contains("This computer")), "the boards are listed: {:?}", texts(&v));
    assert!(seen(&h).contains(&("dash".into(), "boards".into())), "{:?}", seen(&h));
    // Enter opens the first board; the panels are asked for on the beats that follow
    press(&h, &ann, "dash", 13);
    let mut v = tick(&h, &ann, "dash");
    for _ in 0..4 {
        v = runs_tile_named(&h, &ann, "dash", json!({"events": [{"type": "tick", "dt_ms": 600}]}));
    }
    assert!(seen(&h).contains(&("dash".into(), "open".into())) && seen(&h).contains(&("dash".into(), "board".into())), "{:?}", seen(&h));
    let t = texts(&v);
    assert!(t.iter().any(|x| x.contains("CPU")), "the panels are drawn: {t:?}");
    let lines = h.accounts.lines().join("\n");
    assert!(lines.contains("tile.call tile=dash tool=dash_boards") && !lines.contains("this-computer"), "no board id in an audit line: {lines}");
}

#[test]
fn a_machine_that_serves_no_dash_or_k8s_domain_says_so_in_words_on_the_tile() {
    let h = harness("agent-api", |_| {});
    let ann = h.ann();
    let v = open(&h, &ann, "dash", 800, 600);
    assert!(texts(&v).iter().any(|x| x.contains("does not serve")), "{:?}", texts(&v));
    let v = open(&h, &ann, "k8s", 1000, 700);
    assert!(texts(&v).iter().any(|x| x.contains("does not serve")), "{:?}", texts(&v));
}

#[test]
fn the_k8s_tile_reads_the_cluster_through_the_k8s_domain_draws_the_table_and_asks_for_no_change() {
    use crate::webservice::tilek8s;
    use iyakki_ui_sdk::k8s::MemK8s;
    let h = harness("agent-api", |_| {});
    let ann = h.ann();
    h.extras.domains.serve("k8s", MemDomain::new(MemK8s::demo, |p: &mut MemK8s, a, m, j| tilek8s::call_on(p, a, m, j)));
    let v = open(&h, &ann, "k8s", 1000, 700);
    let t = texts(&v);
    for want in ["web-6d8f9c7b5-abcde", "CrashLoop"] {
        assert!(t.iter().any(|x| x.contains(want)), "{want} in {t:?}");
    }
    let s = seen(&h);
    for m in ["clusters", "kinds", "view", "table"] {
        assert!(s.contains(&("k8s".into(), m.into())), "{m} in {s:?}");
    }
    assert!(s.iter().all(|(d, m)| d != "k8s" || ["clusters", "kinds", "view", "table", "namespaces", "refresh", "detail", "set_view", "select_cluster", "allow"].contains(&m.as_str())), "only reads were asked (the Allow changes switch is read to draw the tile: `allow` is a read, `set_allow` is not): {s:?}");
    let lines = h.accounts.lines().join("\n");
    assert!(lines.contains("tile.call tile=k8s tool=k8s_table") && !lines.contains("web-6d8f9c7b5"), "no object name in an audit line: {lines}");
}
