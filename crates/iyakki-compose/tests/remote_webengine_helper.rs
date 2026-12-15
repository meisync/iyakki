//! The core's real engine start over the real UI socket (KI-1095): the core starts a real helper program (the pure-Rust fake helper of `iyakki-webview`,
//! which speaks the whole protocol and draws a known picture) for each signed-in account, in a profile folder of that account's own, and the picture,
//! the address, the title and a script's answer reach the program. This is the same path the default image takes with the real WPE helper; only the
//! helper program differs. One test function (the helper is named by a process-wide variable), Linux only.
#![cfg(target_os = "linux")]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiSocketConfig};
use iyakki_agent_api::{AgentFacetsS6B, AuditApi, EngineSpec};
use iyakki_compose::rpc::RpcRoots;
use iyakki_sec::policy::{Policy, Role};
use iyakki_ui_client::client::Connection;
use iyakki_ui_rpc::{RemoteAgentApi, Rpc};
use iyakki_webview::proto::ToHelper;
use iyakki_webview::{Event, View};
use serde_json::{json, Value};

struct Dead;
impl iyakki_proxy::Upstream for Dead {
    fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
        Err("offline".into())
    }
}

#[derive(Default)]
struct Notes(Mutex<Vec<String>>);
impl AuditApi for Notes {
    fn path_buf(&self) -> PathBuf {
        PathBuf::new()
    }
    fn record(&self, user: &str, event: &str, detail: &str) {
        self.0.lock().unwrap().push(format!("{user} {event} {detail}"));
    }
    fn flush_notes(&self) {}
    fn start_new_log(&self) -> Result<PathBuf, String> {
        Err("none".into())
    }
    fn verify(&self) -> Result<usize, usize> {
        Ok(0)
    }
    fn recent(&self, _: usize) -> Vec<String> {
        Vec::new()
    }
}

struct Host;
impl iyakki_core_api::HostApi for Host {
    fn detect_env(&self) -> String {
        "test machine".into()
    }
    fn net_status(&self) -> String {
        "not reported".into()
    }
    fn run_wasm(&self, _: &str, _: &Policy, _: &[u8], _: &str) -> Result<String, String> {
        Err("no programs here".into())
    }
    fn power_off(&self) {}
    fn reboot(&self) {}
    fn can_power(&self) -> bool {
        false
    }
}

/// The pure-Rust fake helper of `iyakki-webview`, built on demand next to the test program.
fn fake_helper() -> PathBuf {
    let exe = std::env::current_exe().unwrap();
    let profile_dir = match exe.parent() {
        Some(d) if d.file_name().is_some_and(|n| n == "deps") => d.parent().unwrap().to_path_buf(),
        _ => exe.ancestors().skip(1).find(|d| d.file_name().is_some_and(|n| n == "debug" || n == "release")).expect("the profile folder above the test program").to_path_buf(),
    };
    let bin = profile_dir.join("iyakki-fake-webview");
    if bin.is_file() {
        return bin;
    }
    let target_dir = profile_dir.parent().expect("the target folder");
    let profile = profile_dir.file_name().and_then(|n| n.to_str()).unwrap_or("debug");
    let cargo = option_env!("CARGO").map(String::from).or_else(|| std::env::var("CARGO").ok()).unwrap_or_else(|| "cargo".into());
    let mut cmd = std::process::Command::new(&cargo);
    if let Some(dir) = Path::new(&cargo).parent().filter(|d| !d.as_os_str().is_empty()) {
        let mut paths = vec![dir.to_path_buf()];
        paths.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()));
        cmd.env("PATH", std::env::join_paths(paths).expect("a path"));
    }
    cmd.current_dir(env!("CARGO_MANIFEST_DIR")).args(["build", "-q", "--locked", "-p", "iyakki-webview", "--bin", "iyakki-fake-webview", "--profile", if profile == "debug" { "dev" } else { profile }]);
    cmd.arg("--target-dir").arg(target_dir);
    let out = cmd.output().expect("could not start cargo to build the fake helper");
    assert!(out.status.success() && bin.is_file(), "could not build the fake helper in {}: {}", target_dir.display(), String::from_utf8_lossy(&out.stderr));
    bin
}

fn person(path: &Path, name: &str, pw: &str) -> (Rpc, RemoteAgentApi) {
    let rpc = Rpc::new(Connection::unix(path, Duration::from_secs(10)).unwrap());
    let s: Value = rpc.call("AccountsApi", 0, "authenticate", json!([name, pw])).unwrap();
    assert!(s.get("Ok").is_some(), "{s}");
    let api = RemoteAgentApi::new(rpc.clone());
    (rpc, api)
}

fn until(v: &mut dyn View, mut want: impl FnMut(&[Event]) -> bool) -> Vec<Event> {
    let mut all = Vec::new();
    let end = Instant::now() + Duration::from_secs(20);
    while Instant::now() < end {
        all.extend(v.poll());
        if want(&all) {
            return all;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("the events never came: {all:?}");
}

/// What `fake_helper.rs` paints at (x, y) of a `w` x `h` picture without animation (BGRA).
fn painted(x: u32, y: u32, w: u32, h: u32) -> [u8; 4] {
    let (b, g, r) = match (x < w / 2, y < h / 2) {
        (true, true) => (40u8, 40u8, 220u8),
        (false, true) => (60, 200, 40),
        (true, false) => (230, 80, 50),
        (false, false) => (60, 220, 240),
    };
    let shade = if ((x / 8) + (y / 8)) % 2 == 0 { 0u8 } else { 18 };
    [b + shade, g + shade, r.min(255 - shade) + shade, 255]
}

fn logs(got: &[Event]) -> String {
    got.iter().filter_map(|e| if let Event::Log(l) = e { Some(l.clone()) } else { None }).collect::<Vec<_>>().join("\n")
}

#[test]
fn the_core_starts_the_helper_for_each_account_in_its_own_profile_folder_and_the_picture_reaches_the_program() {
    iyakki_compose::wire();
    std::env::set_var("IYAKKI_NO_HOST_HOME", "1"); // flaky-ok: the same constant every test sets, never removed
    let d = iyakki_agent::testdir::short("iyakki-webhelp", "one");
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    // the helper of this machine: a script that starts the fake helper (no animation, so the pixels are exact)
    let script = d.join("helper.sh");
    std::fs::write(&script, format!("#!/bin/sh\nexec {} --static \"$@\"\n", fake_helper().display())).unwrap();
    std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    std::env::set_var(iyakki_agent::webengine::HELPER_ENV, &script); // flaky-ok: the only test of this file, restored at the end
    iyakki_agent::webengine::set_host_mode(false);

    let svc = iyakki_agent::services::Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
    let core = iyakki_agent::contract_local::core_for(&svc);
    let notes = Arc::new(Notes::default());
    let users = Arc::new(Mutex::new(iyakki_accounts::UserStore::open(&d.join("users.json")).unwrap()));
    users.lock().unwrap().create_first_admin("ann", "annpass12345").unwrap();
    users.lock().unwrap().add_local("bob", "bobpass12345", Role::User).unwrap();
    let accounts: Arc<dyn iyakki_agent_api::AccountsApi> = Arc::new(users);
    // the core's own engine: no `with_webengine`, the default is the real one
    let roots = RpcRoots::new().with_audit(notes.clone()).with_accounts(accounts).with_file_scope(Arc::new(iyakki_agent::corehandle::LocalFileScope)).with_host(Arc::new(Host));
    let facets = Facets { rpc: Some(roots.factory()), ..Facets::default() };
    let cfg = UiSocketConfig { enabled: true, scopes: vec!["settings:read".into(), "flows:read".into()], account: "ui".into(), admin: false, rpc: true };
    let on = start_with(&core, &cfg, "iyakki-test", &d.join("on.sock"), &facets).unwrap();
    let (ann_rpc, ann) = person(on.path(), "ann", "annpass12345");
    let (bob_rpc, bob) = person(on.path(), "bob", "bobpass12345");

    // the data calls are the core's truth: the helper is there, so the engine is offered
    assert!(ann.webengine_offered_via_probe() && ann.host_probe().webengine_session_served());
    let theirs = Path::new("/the/programs/own/data");
    let spec = EngineSpec::new((320, 200), "a.example");
    let open = |api: &RemoteAgentApi, user: &str, spec: &EngineSpec| api.host_probe().webengine_open(theirs, user, spec, &Policy::resolve(Role::User, &Default::default()));

    let mut av = open(&ann, "ann", &spec).expect("the core starts the helper for ann");
    let mut bv = open(&bob, "bob", &spec).expect("and for bob");
    let mut site = open(&ann, "ann", &EngineSpec { site: Some("shop".into()), ..spec.clone() }).expect("a site app of ann's");
    let a = until(&mut *av, |e| e.contains(&Event::Frame) && logs(e).contains("got Hello"));
    let b = until(&mut *bv, |e| e.contains(&Event::Frame) && logs(e).contains("got Hello"));
    let s = until(&mut *site, |e| e.contains(&Event::Frame) && logs(e).contains("got Hello"));
    // the frame reached the program: size and exact pixels of the helper's picture
    assert_eq!(av.frame_size(), (320, 200));
    for (x, y) in [(100u32, 50u32), (310, 190), (200, 50), (100, 150)] {
        let o = ((y * 320 + x) * 4) as usize;
        assert_eq!(av.pixels()[o..o + 4], painted(x, y, 320, 200), "pixel {x},{y}");
    }
    assert_eq!(bv.frame_size(), (320, 200));

    // one profile folder per account, mode 0700, never shared: each helper was told its own and only its own
    let web = d.join("svc").join("web-profile");
    let (pa, pb) = (web.join("ann"), web.join("bob"));
    for p in [&pa, &pb] {
        assert!(p.is_dir(), "{}", p.display());
        assert_eq!(std::fs::metadata(p).unwrap().permissions().mode_bits() & 0o777, 0o700, "{}", p.display());
    }
    assert!(logs(&a).contains(&pa.to_string_lossy().to_string()) && !logs(&a).contains(&pb.to_string_lossy().to_string()), "{}", logs(&a));
    assert!(logs(&b).contains(&pb.to_string_lossy().to_string()) && !logs(&b).contains(&pa.to_string_lossy().to_string()), "{}", logs(&b));
    let site_profile = std::fs::read_dir(&web).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).find(|n| n.starts_with("site-shop-")).expect("the site app has a folder of its own");
    assert!(logs(&s).contains(&site_profile) && !logs(&s).contains(&pa.to_string_lossy().to_string()), "{}", logs(&s));
    assert!(logs(&a).contains("IYAKKI/"), "the user-agent suffix is the core's: {}", logs(&a));
    assert!(!theirs.exists(), "the program's own data folder was never used");

    // an address (judged by the core), a title coming back, a script's answer, and an engine that is killed by a script
    assert!(av.send(ToHelper::Navigate("https://x.example/p".into())));
    assert!(av.send(ToHelper::Script { id: 5, js: "JSON:42".into(), timeout_ms: 2000 }));
    let got = until(&mut *av, |e| e.iter().any(|x| matches!(x, Event::ScriptResult { id: 5, .. })) && e.iter().any(|x| matches!(x, Event::Title(_))));
    assert!(got.iter().any(|e| matches!(e, Event::ScriptResult { id: 5, ok: true, json } if json == "42")), "{got:?}");
    assert!(got.iter().any(|e| matches!(e, Event::Title(t) if t.contains("https://x.example/p"))), "{got:?}");
    assert!(av.send(ToHelper::Script { id: 6, js: "EXIT".into(), timeout_ms: 2000 }));
    let ended = until(&mut *av, |e| e.iter().any(|x| matches!(x, Event::Exited(_))));
    assert_eq!(ended.iter().filter(|e| matches!(e, Event::Exited(_))).count(), 1, "{ended:?}");

    // the pages end with the program's end of them: the core's count of pages comes back to nothing
    let engine = ann_rpc.call::<u64>("ServicesHandle", 0, "core_webengine", json!([])).unwrap();
    assert_eq!(ann_rpc.call::<usize>("CoreWebEngine", engine, "sessions", json!([])).unwrap(), 2);
    drop((av, site));
    assert_eq!(ann_rpc.call::<usize>("CoreWebEngine", engine, "sessions", json!([])).unwrap(), 0);
    let bengine = bob_rpc.call::<u64>("ServicesHandle", 0, "core_webengine", json!([])).unwrap();
    assert_eq!(bob_rpc.call::<usize>("CoreWebEngine", bengine, "sessions", json!([])).unwrap(), 1);
    drop(bv);
    let log = notes.0.lock().unwrap().join("\n");
    assert!(log.contains("webengine.open ann via the UI program: a page opened in the full engine: done") && log.contains("webengine.open bob via the UI program"), "{log}");
    assert!(!log.contains("x.example") && !log.contains("JSON:42"), "never an address or a script in the log: {log}");
    std::env::remove_var(iyakki_agent::webengine::HELPER_ENV); // flaky-ok: restored
    let _ = std::fs::remove_dir_all(&d);
}

/// `permissions().mode()` without importing the trait into every line.
trait ModeBits {
    fn mode_bits(&self) -> u32;
}
impl ModeBits for std::fs::Permissions {
    fn mode_bits(&self) -> u32 {
        std::os::unix::fs::PermissionsExt::mode(self)
    }
}

/// The offered answer through the facade's own call (the tile asks `webengine_offered`).
trait Offered {
    fn webengine_offered_via_probe(&self) -> bool;
}
impl Offered for RemoteAgentApi {
    fn webengine_offered_via_probe(&self) -> bool {
        iyakki_agent_api::AgentNetwork::webengine_offered(self)
    }
}
