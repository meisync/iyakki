//! KI-3960: Settings, Clusters, Set up a local cluster, Save asked the core for the latest k3s release with the UI's own transport and folder,
//! which cannot cross the socket, so the page said `unavailable: this core does not serve this call`. Over a real loopback socket the UI's
//! `k3s_lookup` now reaches the core's `k3s_lookup_here` (the core's transport, the core's folder) and the plan comes back.

use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_agent_api::ServicesFacetB5;
use iyakki_core_api::contract::RateLimit;
use iyakki_shared::k3sdev::{Backend, Instance, Layout, Plan};
use iyakki_ui_client::client::Connection;
use iyakki_ui_client::server::{serve, settings_hello, Served};
use iyakki_ui_client::{CallContext, Scope, Transport};
use iyakki_ui_rpc::{Host, Obj, RemoteAny, Rpc};

struct NoNet;
impl iyakki_proxy::Streamer for NoNet {
    fn open(&self, _url: &str, _headers: &[(String, String)]) -> Result<iyakki_proxy::StreamHead, String> {
        Err("the UI's own transport must never be used".into())
    }
}

fn plan(b: Backend, registry: &str) -> Plan {
    let mut i = Instance::primary();
    i.primary = true;
    Plan {
        backend: b,
        version: "v1.31.4+k3s1".into(),
        url: "https://example.invalid/k3s".into(),
        checksum_url: "https://example.invalid/sha256sum-amd64.txt".into(),
        expected_sha: "ab".repeat(32),
        file: "k3s".into(),
        size: Some(70_000_000),
        install_path: "/data/k3s-dev/bin/k3s".into(),
        data_dir: "/data/k3s-dev".into(),
        kubeconfig: "/data/k3s-dev/kubeconfig".into(),
        log: "/data/k3s-dev/k3s.log".into(),
        registry: registry.into(),
        server: vec!["k3s".into(), "server".into()],
        pull: vec![],
        create: vec![],
        image: String::new(),
        notes: vec![],
        instance: i,
    }
}

/// The core's side: answers only the call that uses ITS transport and folder, and notes what it was asked.
#[derive(Default)]
struct Core {
    asked: Mutex<Vec<String>>,
}
impl ServicesFacetB5 for Core {
    fn k3s_lookup_here(&self, backend: Backend, registry: &str, inst: Option<&Instance>) -> Result<Plan, String> {
        self.asked.lock().unwrap().push(format!("{backend:?} {registry} {}", inst.map_or("primary", |i| i.id.as_str())));
        Ok(plan(backend, registry))
    }
}

#[test]
fn the_setup_lookup_of_the_split_ui_reaches_the_core_and_brings_the_plan_back() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap().to_string();
    let stop = Arc::new(AtomicBool::new(false));
    let core = Arc::new(Core::default());
    let host = Host::new().with_root(Obj::ServicesFacetB5(core.clone()));
    let served = Served {
        hello: settings_hello("rpc", RateLimit { calls: 100_000, per_ms: 1000 }),
        settings: None,
        vault: None,
        flows: None,
        assistant: None,
        cameras: None,
            stereo: None,
        rpc: Some(Arc::new(host)),
        appevents: None,
        ctx: CallContext::remote("ui", Transport::LocalSocket, &[Scope::SETTINGS_READ]),
    };
    let s2 = stop.clone();
    let t = std::thread::spawn(move || serve(l, Arc::new(served), s2).unwrap());
    let rpc = Rpc::new(Connection::tcp(addr.as_str(), Duration::from_secs(10)).unwrap());
    let Some(RemoteAny::ServicesFacetB5(b5)) = rpc.root("ServicesFacetB5") else { panic!("the trait is generated") };
    // the UI's own transport and layout are arguments of the old call: the core ignores them and uses its own
    let got = b5.k3s_lookup(&NoNet, &Layout::new(std::path::Path::new("/ui/own/folder")), Backend::Native, "in-cluster", None).expect("the plan comes back");
    assert_eq!(got.version, "v1.31.4+k3s1");
    assert_eq!(got.expected_sha.len(), 64);
    assert_eq!(got.install_path, std::path::PathBuf::from("/data/k3s-dev/bin/k3s"), "the folder is the core's, not the one the UI named");
    assert_eq!(core.asked.lock().unwrap().as_slice(), ["Native in-cluster primary"]);
    // the other backend and a named cluster of the fleet
    let other = Instance::extra("lab", 1);
    b5.k3s_lookup(&NoNet, &Layout::for_instance(std::path::Path::new("/x"), &other), Backend::Podman, "none", Some(&other)).unwrap();
    assert_eq!(core.asked.lock().unwrap()[1], "Podman none lab");
    stop.store(true, Ordering::Relaxed);
    let _ = t.join();
}
