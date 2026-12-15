//! RAG, SYSTEM, INBOX and LEARN as real wasm tiles in the real web service (F-SDK-2601, F-SDK-2483, F-SDK-2485, F-SDK-2487): each domain is answered by the SDK's
//! made-up port (`MemRag` ...) kept on a thread of its own, so the whole chain (the tile's `Core*` port, the tile door, the capability check, the domain file, the
//! audit) is the real one and only the machine is made up.

use super::*;
use crate::webservice::tiledomain::scripted::MemDomain;
use crate::webservice::{tileflows, tilehostfiles, tilelab, tiletales, tileinbox, tilelearn, tilerag, tileremote, tilescan, tilesystem};
use iyakki_ui_sdk::{flows::MemFlows, hostfiles::MemHostFiles, lab::MemLab, tales::MemTales, inbox::MemInbox, learn::MemLearn, rag::MemRag, remotefiles::MemRemote, scan::MemScan, system::MemSystem};

fn open(h: &H, ann: &str, tile: &str, w: i64, ht: i64) -> Value {
    runs_tile_named(h, ann, tile, json!({"width": w, "height": ht}));
    runs_tile_named(h, ann, tile, json!({"events": [{"type": "tick", "dt_ms": 100}]}));
    runs_tile_named(h, ann, tile, json!({"events": [{"type": "tick", "dt_ms": 100}]}))
}

fn seen(h: &H) -> Vec<(String, String)> {
    h.extras.domains.seen.lock().unwrap().clone()
}

#[test]
fn the_learn_tile_reads_the_study_store_through_the_learn_domain_and_draws_the_plans_and_the_audit_names_no_argument() {
    let h = harness("agent-api", |_| {});
    let ann = h.ann();
    h.extras.domains.serve("learn", MemDomain::new(MemLearn::demo, |p: &mut MemLearn, a, m, j| tilelearn::call_on(p, a, m, j)));
    let v = open(&h, &ann, "learn", 480, 480);
    let t = texts(&v);
    assert!(t.iter().any(|x| x.contains("Programming basics")), "{t:?}");
    let s = seen(&h);
    assert!(s.contains(&("learn".into(), "plans".into())) && s.contains(&("learn".into(), "quizzes".into())), "{s:?}");
    let lines = h.accounts.lines().join("\n");
    assert!(lines.contains("tile.call tile=learn tool=learn_plans"), "{lines}");
    assert!(!lines.contains("Programming basics"), "no content in the audit: {lines}");
}

#[test]
fn the_system_tile_reads_the_machine_through_the_system_domain_and_draws_the_pages_and_the_processes() {
    let h = harness("agent-api", |_| {});
    let ann = h.ann();
    h.extras.domains.serve("system", MemDomain::new(MemSystem::demo, |p: &mut MemSystem, a, m, j| tilesystem::call_on(p, a, m, j)));
    let v = open(&h, &ann, "system", 800, 480);
    let t = texts(&v);
    for want in ["Overview", "Processes", "Hardware"] {
        assert!(t.iter().any(|x| x.contains(want)), "{want} in {t:?}");
    }
    assert!(seen(&h).contains(&("system".into(), "snapshot".into())));
    // key 2: the processes page
    let v = press(&h, &ann, "system", 50);
    assert!(texts(&v).iter().any(|x| x.contains("llama-server")), "{:?}", texts(&v));
}

#[test]
fn the_inbox_tile_reads_the_notes_the_tasks_and_the_approvals_through_the_inbox_domain() {
    let h = harness("agent-api", |_| {});
    let ann = h.ann();
    h.extras.domains.serve("inbox", MemDomain::new(MemInbox::demo, |p: &mut MemInbox, a, m, j| tileinbox::call_on(p, a, m, j)));
    let v = open(&h, &ann, "inbox", 800, 480);
    assert!(texts(&v).iter().any(|x| x.contains("Disk almost full")), "{:?}", texts(&v));
    let s = seen(&h);
    for m in ["notes", "tasks", "approvals"] {
        assert!(s.contains(&("inbox".into(), m.into())), "{m} in {s:?}");
    }
    let v = press(&h, &ann, "inbox", 50);
    assert!(texts(&v).iter().any(|x| x.contains("Pay the invoice")), "{:?}", texts(&v));
    let v = press(&h, &ann, "inbox", 51);
    assert!(texts(&v).iter().any(|x| x.contains("Delete 12 files")), "{:?}", texts(&v));
}

fn rag_call(p: &mut MemRag, a: &dyn Fn(&str, &str), m: &str, j: &str) -> Result<String, String> {
    tilerag::call_on(p, std::time::Duration::from_secs(5), a, m, j)
}

#[test]
fn the_rag_tile_indexes_at_its_first_heartbeat_through_the_rag_domain_and_a_typed_question_reaches_the_search() {
    let h = harness("agent-api", |_| {});
    let ann = h.ann();
    h.extras.domains.serve("rag", MemDomain::new(MemRag::demo, rag_call));
    let v = open(&h, &ann, "rag", 480, 480);
    assert!(texts(&v).iter().any(|x| x.contains("indexed")), "the sentence of the finished job: {:?}", texts(&v));
    assert!(seen(&h).contains(&("rag".into(), "index_start".into())) && seen(&h).contains(&("rag".into(), "answers".into())), "the job is started at once and asked for on a later beat: {:?}", seen(&h));
    type_into(&h, &ann, "rag", "deploy key");
    press(&h, &ann, "rag", 13);
    let v = runs_tile_named(&h, &ann, "rag", json!({"events": [{"type": "tick", "dt_ms": 100}]}));
    assert!(seen(&h).contains(&("rag".into(), "search_start".into())), "{:?}", seen(&h));
    assert!(texts(&v).iter().any(|x| x.contains("sample-ops.md")), "the hit is drawn: {:?}", texts(&v));
    let lines = h.accounts.lines().join("\n");
    assert!(lines.contains("tile.call tile=rag tool=rag_search_start") && !lines.contains("deploy key"), "the question is in no audit line: {lines}");
}

#[test]
fn a_machine_that_serves_none_of_the_domains_draws_nothing_of_the_store_and_a_tile_without_the_capability_is_refused_before_the_core() {
    let h = harness("agent-api", |_| {});
    let ann = h.ann();
    let v = open(&h, &ann, "learn", 480, 480);
    assert!(!texts(&v).iter().any(|x| x.contains("Programming basics")), "{:?}", texts(&v));
    assert!(seen(&h).is_empty());
    h.extras.domains.serve("system", MemDomain::new(MemSystem::demo, |p: &mut MemSystem, a, m, j| tilesystem::call_on(p, a, m, j)));
    h.svc.shared().tiles.register(TileDef { id: "system-nocap".into(), title: "System".into(), wasm: Arc::new(iyakki_app_system::TILE_WASM.to_vec()), caps: vec!["dock".into()], width: 480, height: 480, pictures: vec![] });
    open(&h, &ann, "system-nocap", 800, 480);
    let lines = h.accounts.lines().join("\n");
    assert!(lines.contains("tile.denied tile=system-nocap tool=system_") && !lines.contains("tile.call tile=system-nocap"), "{lines}");
    assert!(!seen(&h).iter().any(|(d, _)| d == "system"), "the machine was not asked");
}

#[test]
fn the_hostfiles_tile_decides_its_first_screen_through_the_hostfiles_domain_and_shows_the_menu_and_the_computers_folders() {
    let h = harness("agent-api", |_| {});
    let ann = h.ann();
    h.extras.domains.serve("hostfiles", MemDomain::new(MemHostFiles::example, |p: &mut MemHostFiles, a, m, j| tilehostfiles::call_on(p, a, m, j)));
    let v = open(&h, &ann, "hostfiles", 800, 480);
    let t = texts(&v);
    for want in ["Import files or folders from your computer", "Share a folder of your computer"] {
        assert!(t.iter().any(|x| x.contains(want)), "{want} in {t:?}");
    }
    let s = seen(&h);
    for m in ["availability", "consented", "mounts"] {
        assert!(s.contains(&("hostfiles".into(), m.into())), "{m} in {s:?}");
    }
    // Enter: the host browser at the home folder
    press(&h, &ann, "hostfiles", 13);
    let v = runs_tile_named(&h, &ann, "hostfiles", json!({"events": [{"type": "tick", "dt_ms": 100}]}));
    assert!(seen(&h).contains(&("hostfiles".into(), "listing".into())), "{:?}", seen(&h));
    assert!(texts(&v).iter().any(|x| x.contains("Documents")), "{:?}", texts(&v));
    // a machine with no host files says why on the tile, not a blank
    let h2 = harness("agent-api", |_| {});
    let ann2 = h2.ann();
    h2.extras.domains.serve("hostfiles", MemDomain::new(MemHostFiles::unavailable, |p: &mut MemHostFiles, a, m, j| tilehostfiles::call_on(p, a, m, j)));
    let v = open(&h2, &ann2, "hostfiles", 800, 480);
    assert!(texts(&v).join(" ").contains("not available here"), "{:?}", texts(&v));
}

#[test]
fn the_remote_tile_lists_the_saved_connections_through_the_remote_domain_and_opens_one_without_a_password_in_any_audit_line() {
    let h = harness("agent-api", |_| {});
    let ann = h.ann();
    h.extras.domains.serve("remote", MemDomain::new(|| MemRemote::new().with_saved(), |p: &mut MemRemote, a, m, j| tileremote::call_on(p, a, m, j)));
    let v = open(&h, &ann, "remote", 800, 480);
    assert!(texts(&v).iter().any(|x| x.contains("nas")), "the saved connection is drawn: {:?}", texts(&v));
    assert!(seen(&h).contains(&("remote".into(), "connections".into())));
    press(&h, &ann, "remote", 13);
    for _ in 0..3 {
        runs_tile_named(&h, &ann, "remote", json!({"events": [{"type": "tick", "dt_ms": 100}]}));
    }
    let s = seen(&h);
    assert!(s.contains(&("remote".into(), "submit".into())) && s.contains(&("remote".into(), "take".into())), "{s:?}");
    let lines = h.accounts.lines().join("\n");
    assert!(lines.contains("tile.call tile=remote tool=remote_connections") && !lines.contains("nas.lan"), "no host in the audit: {lines}");
}

#[test]
fn the_scan_tile_reads_the_networks_scans_on_a_key_and_draws_the_machine_it_found() {
    let h = harness("agent-api", |_| {});
    let ann = h.ann();
    h.extras.domains.serve("scan", MemDomain::new(MemScan::example, |p: &mut MemScan, a, m, j| tilescan::call_on(p, a, m, j)));
    let v = open(&h, &ann, "scan", 800, 480);
    assert!(texts(&v).iter().any(|x| x.contains("eth0") && x.contains("192.168.7.4/30")), "the network is drawn: {:?}", texts(&v));
    assert!(seen(&h).contains(&("scan".into(), "subnets".into())));
    press(&h, &ann, "scan", 115);
    let mut v = Value::Null;
    for _ in 0..3 {
        v = runs_tile_named(&h, &ann, "scan", json!({"events": [{"type": "tick", "dt_ms": 100}]}));
    }
    let s = seen(&h);
    assert!(s.contains(&("scan".into(), "scan_start".into())) && s.contains(&("scan".into(), "scan_poll".into())), "{s:?}");
    assert!(texts(&v).iter().any(|x| x.contains("192.168.")), "a machine that was found is drawn: {:?}", texts(&v));
    let lines = h.accounts.lines().join("\n");
    assert!(lines.contains("tile.call tile=scan tool=scan_scan_start"), "{lines}");
    // the line the host writes for each call names the call and never an address (what the app itself audits, "scan.start", is the app's own line)
    assert!(lines.lines().filter(|l| l.contains("tile.call")).all(|l| !l.contains("192.168.")), "no address in a call line: {lines}");
}

#[test]
fn a_machine_that_has_no_real_scan_port_refuses_the_scan_domain_in_words_and_the_tile_says_it_cannot_start() {
    let h = harness("agent-api", |_| {});
    let ann = h.ann();
    open(&h, &ann, "scan", 800, 480);
    press(&h, &ann, "scan", 115);
    let v = runs_tile_named(&h, &ann, "scan", json!({"events": [{"type": "tick", "dt_ms": 100}]}));
    assert!(!texts(&v).iter().any(|x| x.contains("192.168.")), "{:?}", texts(&v));
    let lines = h.accounts.lines().join("\n");
    assert!(lines.contains("tile.call tile=scan tool=scan_subnets"), "the call was made and answered with a refusal: {lines}");
}

#[test]
fn the_flows_tile_lists_the_flows_and_the_runs_through_the_flows_domain_and_a_machine_that_serves_none_draws_none_of_them() {
    let h = harness("agent-api", |_| {});
    let ann = h.ann();
    h.extras.domains.serve("flows", MemDomain::new(MemFlows::demo, |p: &mut MemFlows, _a, m, j| tileflows::call_on(p, m, j)));
    let v = open(&h, &ann, "flows", 800, 560);
    assert!(texts(&v).iter().any(|x| x.contains("Morning report")), "{:?}", texts(&v));
    assert!(seen(&h).contains(&("flows".into(), "flows".into())), "{:?}", seen(&h));
    let lines = h.accounts.lines().join("\n");
    assert!(lines.contains("tile.call tile=flows tool=flows_flows") && !lines.contains("Morning report"), "no content in the audit: {lines}");
    let h2 = harness("agent-api", |_| {});
    let ann2 = h2.ann();
    let v = open(&h2, &ann2, "flows", 800, 560);
    assert!(!texts(&v).iter().any(|x| x.contains("Morning report")), "{:?}", texts(&v));
    assert!(seen(&h2).is_empty());
}

#[test]
fn the_tales_tile_lists_the_library_through_the_tales_domain_and_a_machine_that_serves_none_draws_no_story() {
    let h = harness("agent-api", |_| {});
    let ann = h.ann();
    h.extras.domains.serve("tales", MemDomain::new(MemTales::demo, |p: &mut MemTales, _a, m, j| tiletales::call_on(p, m, j)));
    let v = open(&h, &ann, "tales", 800, 560);
    assert!(texts(&v).iter().any(|x| x.contains("Write")) && texts(&v).iter().any(|x| x.contains("Library")), "{:?}", texts(&v));
    let s = seen(&h);
    assert!(s.contains(&("tales".into(), "library".into())) && s.contains(&("tales".into(), "write_ready".into())), "{s:?}");
    let lines = h.accounts.lines().join("\n");
    assert!(lines.contains("tile.call tile=tales tool=tales_library"), "{lines}");
    let h2 = harness("agent-api", |_| {});
    let ann2 = h2.ann();
    let v = open(&h2, &ann2, "tales", 800, 560);
    assert!(!texts(&v).iter().any(|x| x.contains("Little Lantern")), "{:?}", texts(&v));
    assert!(seen(&h2).is_empty());
}

#[test]
fn the_lab_tile_asks_for_its_models_through_the_lab_domain_and_a_machine_that_serves_none_draws_none() {
    let h = harness("agent-api", |_| {});
    let ann = h.ann();
    h.extras.domains.serve("lab", MemDomain::new(MemLab::demo, |p: &mut MemLab, _a, m, j| tilelab::call_on(p, m, j)));
    let v = open(&h, &ann, "lab", 800, 560);
    assert!(texts(&v).iter().any(|x| x.contains("Picture")) && texts(&v).iter().any(|x| x.contains("Vision")), "{:?}", texts(&v));
    let s = seen(&h);
    assert!(s.contains(&("lab".into(), "catalogue".into())) && s.contains(&("lab".into(), "has_camera".into())), "{s:?}");
    assert!(texts(&v).iter().any(|x| x.contains("SD-Turbo")), "a model of the catalogue is drawn: {:?}", texts(&v));
    let lines = h.accounts.lines().join("\n");
    assert!(lines.contains("tile.call tile=lab tool=lab_catalogue"), "{lines}");
    let h2 = harness("agent-api", |_| {});
    let ann2 = h2.ann();
    let v = open(&h2, &ann2, "lab", 800, 560);
    // the lines that say which models to install name SD-Turbo too: only a model drawn as a choice counts here
    let install_hint = |x: &str| x.starts_with("No picture model") || x.starts_with("→ Models (Lemonade");
    assert!(!texts(&v).iter().any(|x| x.contains("SD-Turbo") && !install_hint(x)), "{:?}", texts(&v));
    assert!(seen(&h2).is_empty(), "{:?}", seen(&h2));
}
