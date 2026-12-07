//! The core's start-up step for fleets, over the production composition (F-FLEET-25).
//!
//! The lesson of the dictation lane: a test with another composition proves nothing. This one builds the real services the way the headless
//! core builds them (`ServiceEnv::headless_at`), uses the real hub of that data folder, and calls `iyakki_core::fleetboot::start`, the one
//! function `main.rs` calls at start-up. Only the clock is a fake one the test moves, and the channel listens on a loopback port.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use iyakki_agent::fleet_hub::Hub;

fn wait_until(what: &str, mut f: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !f() {
        assert!(Instant::now() < end, "gave up waiting for: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn the_core_start_up_resumes_the_channel_restores_the_work_master_and_its_timers_run_on_the_clock() {
    let dir = std::env::temp_dir().join(format!("iyakki-fleetboot-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // the services exactly as the headless core opens them
    let env = iyakki_core::svc::ServiceEnv::headless_at(&dir.join("users.json"), &dir.join("audit.log"), &dir.join("data"), Arc::new(iyakki_core::host::CoreHost::new())).expect("the services open");
    let services = env.services.clone();
    let hub = Hub::open(services.dir()).unwrap();
    hub.set_bind("127.0.0.1:0");
    let lines = Arc::new(Mutex::new(Vec::<String>::new()));
    let l = lines.clone();
    let audit: Arc<dyn Fn(&str, &str, &str) + Send + Sync> = Arc::new(move |who, what, detail| l.lock().unwrap().push(format!("{who} {what} {detail}")));
    let clock = Arc::new(AtomicU64::new(0));
    let c = clock.clone();
    hub.set_work_clock(Arc::new(move || c.load(Ordering::SeqCst)));

    // before: this computer is in no fleet; the start-up step does nothing and says so
    let os = || -> Arc<dyn iyakki_core_api::Os> { Arc::new(iyakki_core_local::LocalOs::system()) };
    assert_eq!(iyakki_core::fleetboot::start(&services, os(), audit.clone()), Ok(false), "no fleet: nothing starts");
    assert!(hub.listening().is_none());

    // the person made a fleet and chose this computer as the work master in an earlier session; the process then ended
    hub.create_fleet("lab", "alpha").unwrap();
    hub.work_role_master_on("lab").unwrap();
    hub.work_master_stop();
    assert!(hub.work_digest(None).is_err(), "the master is not running now");
    assert!(!hub.dev_trusted(), "the door installed the person's switch: off on this computer");

    // the person's "Trusted dev computer" switch, as the device keeps it, is what the hub reads (the door installed the reader)
    {
        use iyakki_agent::devmode::trusted::{TrustFor, TrustLevel};
        use iyakki_agent::devmode::DevMode;
        let dm = DevMode::open(services.dir());
        let admin = iyakki_sec::policy::Role::Admin.template();
        dm.enable(&admin, "root", 0).expect("developer mode on");
        std::fs::write(services.dir().join("devmode/keys.json"), format!(r#"[{{"name":"laptop","key":"{}","account":"root","added":1,"added_by":"root","scopes":["shell","power"]}}]"#, "ab".repeat(32))).unwrap();
        assert!(!hub.dev_trusted(), "developer mode on is not the trusted switch");
        dm.trusted_on(&admin, "root", "laptop", TrustLevel::Everything, TrustFor::Kept).expect("the switch on");
        assert!(hub.dev_trusted(), "the switch the person made is read when work arrives");
    }

    // the start-up step of the core
    assert_eq!(iyakki_core::fleetboot::start(&services, os(), audit.clone()), Ok(true), "the channel listens");
    assert!(hub.listening().is_some());
    assert!(hub.work_digest(None).is_ok(), "the saved master role was restored by the start");
    assert!(lines.lock().unwrap().iter().any(|l| l.contains("work.role.restored")) || hub.work_role_text().contains("master: running"), "{:?}", lines.lock().unwrap());

    // the channel's own timers tick the master once a second of the clock, with nobody calling anything
    let before = hub.work_ticks().0;
    wait_until("three master ticks on the fake clock", || {
        clock.fetch_add(1000, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(40));
        hub.work_ticks().0 >= before + 3
    });
    // a clock that stands still does not tick
    let still = hub.work_ticks().0;
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(hub.work_ticks().0, still, "the timers follow the clock they were given, not the wall");

    // F-FLEET-41: the start gave the hub the real pieces of this computer, and the update centre and the lead's tools reach the hub
    let w = hub.work_wiring();
    let facts = w.facts.expect("the machine's facts are wired");
    assert!(facts.cpus >= 1 && facts.mem_mb > 0, "processors and memory came through the core: {facts:?}");
    assert_eq!(facts.layers, iyakki_agent::fleet_machine::layer_words(std::path::Path::new("/"), services.dir()), "the layer versions are the layer record's");
    assert!(w.week_minute.is_some_and(|m| m < 7 * 1440), "the quiet-hours clock reads the local time: {:?}", w.week_minute);
    assert!(!w.job_runner, "this folder has no managed cluster: no job runner is installed and the host would not list the job-runner tool");
    assert!(iyakki_agent::devmode::centre::Centre::real(services.dir()).has_drain(), "the real update flow waits for fleet work");
    let sink = iyakki_agent::fleet_wire::plan_sink_for(services.dir()).expect("a hub: a plan sink");
    assert!(sink.active(), "this computer is the work master");
    {
        use iyakki_agent::agent::{ToolDef, Tools};
        struct Nop;
        impl Tools for Nop {
            fn defs(&self) -> Vec<ToolDef> {
                vec![]
            }
            fn call(&self, n: &str, _: &serde_json::Value) -> Result<String, String> {
                Err(format!("inner: {n}"))
            }
            fn describe(&self, n: &str, _: &serde_json::Value) -> String {
                n.into()
            }
        }
        let root = dir.join("project");
        std::fs::create_dir_all(&root).unwrap();
        let tasks = services.tasks_facet();
        let mgr = tasks.open(&root, &root.join("FEATURES.md")).expect("a task manager");
        let tools = tasks.wrap_task_tools(Arc::new(Nop), &mgr, "builtin", "");
        let said = tools.call("task_plan", &serde_json::json!({"steps": [{"title": "a", "goal": "do a", "files": ["a.rs"]}]})).expect("task_plan answers");
        assert!(said.contains("Offered the plan") && said.contains("work master"), "the lead's task_plan reached the master: {said}");
        assert!(mgr.list().is_empty(), "no local task was started");
    }

    // a second start (the screen program restarting) does not start a second master or break the first
    assert_eq!(iyakki_core::fleetboot::start(&services, os(), audit), Ok(true));
    assert!(hub.work_digest(None).is_ok());
    hub.stop_node();
    let _ = std::fs::remove_dir_all(&dir);
}

/// F-FLEET-32: the start-up step hands the fleet hub this computer's own screen, so the role `display-host` can be taken (and a kept role has
/// something to serve). Nothing is mirrored by it: with no screen program asking for work, an approved master is told there is no picture.
#[cfg(feature = "web")]
#[test]
fn the_core_start_up_gives_the_fleet_hub_this_computers_own_screen_so_the_display_host_role_can_be_taken() {
    let dir = std::env::temp_dir().join(format!("iyakki-fleetboot-screen-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let env = iyakki_core::svc::ServiceEnv::headless_at(&dir.join("users.json"), &dir.join("audit.log"), &dir.join("data"), Arc::new(iyakki_core::host::CoreHost::new())).expect("the services open");
    let services = env.services.clone();
    let hub = Hub::open(services.dir()).unwrap();
    let e = hub.display_host_set(true).unwrap_err();
    assert!(e.contains("no session screen"), "before the start-up step there is nothing to share: {e}");
    let audit: Arc<dyn Fn(&str, &str, &str) + Send + Sync> = Arc::new(|_, _, _| {});
    let os: Arc<dyn iyakki_core_api::Os> = Arc::new(iyakki_core_local::LocalOs::system());
    assert_eq!(iyakki_core::fleetboot::start(&services, os, audit), Ok(false), "no fleet: the channel does not start");
    hub.display_host_set(true).expect("the start-up step attached this computer's own screen: the role can be taken");
    assert!(hub.display_host_on());
    // a broker of the test's own (no screen program asks it for work): the screen is attached, and opens nothing by itself
    let frames = dir.join("frames");
    let broker = Arc::new(iyakki_websession::Broker::new(frames.clone()));
    let screen = iyakki_core::fleetboot::attach_host_screen(&services, broker.clone()).unwrap();
    assert!(screen.session().is_none() && broker.list().is_empty() && !frames.exists(), "attaching mirrors nothing and makes no file");
    hub.display_host_set(false).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}
