//! F-CORE-33 over real parts: the machine's own outgoing relay loop (`DevServer`, not a hand-driven `pump_once`) talks to a real
//! `iyakki-relay` server over real TLS on loopback with the real clock, and a paired computer reaches the machine only through it.
//! The relay address and its certificate fingerprint are set the way the chat tools set them (`DevMode::set_relay_*`).
#![cfg(all(target_os = "linux", feature = "inprocess-shell"))]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ed25519_dalek::SigningKey;
use iyakki_agent::devmode::relay::{RelayClient, RelayMachine};
use iyakki_agent::devmode::relay_link::{client_ask, client_open, link_for, HttpLink};
use iyakki_agent::devmode::DevMode;
use iyakki_agent::iyakki_proxy::{Upstream, UpstreamResponse};
use iyakki_agent::HostApi;
use iyakki_remote::devserver::DevServer;
use iyakki_sec::policy::{Policy, Role};
use iyakki_shell::accounts::{AuditLog, UserStore};
use iyakki_shell::shell::ShellEnv;
use serde_json::json;

const SEED: [u8; 32] = [9; 32];

struct Offline;
impl Upstream for Offline {
    fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<UpstreamResponse, String> {
        Err("offline".into())
    }
}

struct Host;
impl HostApi for Host {
    fn detect_env(&self) -> String {
        "test".into()
    }
    fn net_status(&self) -> String {
        "none".into()
    }
    fn run_wasm(&self, _: &str, _: &Policy, _: &[u8], _: &str) -> Result<String, String> {
        Ok(String::new())
    }
    fn power_off(&self) {}
    fn reboot(&self) {}
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64
}

fn hexs(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

struct Fx {
    dir: PathBuf,
    dm: DevMode,
    machine_public: String,
    server: DevServer,
    relay: Option<iyakki_relay::server::Running>,
    url: String,
    pin: String,
}

impl Drop for Fx {
    fn drop(&mut self) {
        self.server.stop();
        if let Some(r) = self.relay.take() {
            r.stop();
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn fx(tag: &str) -> Fx {
    // set once, before the first server thread of the process starts
    static HOME: std::sync::Once = std::sync::Once::new(); // flaky-ok: set once, before any thread
    HOME.call_once(|| std::env::set_var("HOME", std::env::temp_dir().join(format!("iyakki-relayreal-home-{}", std::process::id())))); // flaky-ok: set once, before any thread
    std::fs::create_dir_all(std::env::var("HOME").unwrap()).unwrap(); // home-ok: HOME was just set to a temp folder
    let d = std::env::temp_dir().join(format!("iyakki-relayreal-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    iyakki_compose::wire();
    let mut store = UserStore::open(&d.join("users.json")).unwrap();
    store.create_first_admin("root", "rootpass12").unwrap();
    let up: Arc<dyn Upstream> = Arc::new(Offline);
    let env = ShellEnv {
        store: iyakki_shell::accounts::UsersRef::of_store(&Arc::new(Mutex::new(store))),
        audit: Arc::new(AuditLog::new(&d.join("audit.log"))),
        host: Arc::new(Host),
        cfg: iyakki_agent::config::AiConfig::parse("").unwrap(),
        chat: Arc::new(iyakki_agent::chat::Unconfigured),
        mcp_servers: vec![],
        services: iyakki_agent::services::Services::open(&d.join("svc"), up.clone(), up).unwrap(),
        web: Arc::new(iyakki_web::fetch::NoNetwork),
        hostname: "iyakki-test".into(),
        data_volatile: false,
        hwcheck: false,
    };
    let dir = env.services.dir().to_path_buf();
    let dm = DevMode::open(&dir);
    let admin = Role::Admin.template();
    dm.enable(&admin, "root", 0).unwrap();
    // the paired computer's key, as `iyakki dev` keeps it on the machine
    let vk = SigningKey::from_bytes(&SEED).verifying_key();
    std::fs::create_dir_all(dir.join("devmode")).unwrap();
    let key = json!([{"name": "laptop", "key": hexs(vk.as_bytes()), "account": "root", "added": 1, "added_by": "root", "last_used": 0, "scopes": []}]);
    std::fs::write(dir.join("devmode/keys.json"), key.to_string()).unwrap();
    dm.set_core_enabled(&admin, "root", true).unwrap();
    dm.set_core_scope(&admin, "root", "laptop", iyakki_agent::devmode::contract::GRANTABLE[0], true).unwrap();
    // the machine's static key exists before its loop starts, so the computer can be told its public half
    let machine_public = RelayMachine::open(&dm).unwrap().public_hex();

    // the real relay server, real TLS, real clock
    let mut p = rcgen::CertificateParams::new(vec!["localhost".to_string()]).unwrap();
    p.distinguished_name.push(rcgen::DnType::CommonName, "relay.test");
    let rkey = rcgen::KeyPair::generate().unwrap();
    let cert = p.self_signed(&rkey).unwrap();
    let pin = iyakki_proxy::certinfo::fingerprint(cert.der());
    let cfg = iyakki_relay::tls::config_from_pem(&cert.pem(), &rkey.serialize_pem()).unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("https://localhost:{}", listener.local_addr().unwrap().port());
    let relay = Arc::new(iyakki_relay::http::Relay::new(iyakki_relay::store::Store::new(Default::default()), Box::new(iyakki_relay::SystemClock), Box::new(|_| {})));
    let running = iyakki_relay::server::start(listener, cfg, relay, 16).unwrap();

    let id = iyakki_remote::tls::identity(&iyakki_agent::devmode::tls_dir(&dir), &[]).unwrap();
    let server = DevServer::start(env.share(), "127.0.0.1:0", &id).unwrap();
    Fx { dir, dm, machine_public, server, relay: Some(running), url, pin }
}

fn link(f: &Fx) -> HttpLink {
    let plain: Arc<dyn Upstream> = Arc::new(Offline);
    link_for(&f.url, &f.pin, plain).unwrap()
}

#[test]
fn the_machines_own_loop_answers_a_computer_through_a_real_relay_only_after_the_switch_the_address_and_an_approval() {
    let f = fx("loop");
    let admin = Role::Admin.template();
    let l = link(&f);
    let ttl = 60_000;

    // the relay is off by default and no address is set: the machine connects nowhere, so nobody is answered
    let mut c = RelayClient::new(SEED, &f.machine_public, now_ms()).unwrap();
    assert!(client_open(&l, &mut c, now_ms(), ttl, Duration::from_secs(2)).is_err(), "answered while the relay was off");

    // switched on with an address and the certificate fingerprint: first contact still waits for an administrator on the machine
    f.dm.set_relay_url(&admin, "root", &f.url).unwrap();
    f.dm.set_relay_pin(&admin, "root", &f.pin).unwrap();
    f.dm.set_relay_enabled(&admin, "root", true).unwrap();
    let mut c = RelayClient::new(SEED, &f.machine_public, now_ms()).unwrap();
    assert!(client_open(&l, &mut c, now_ms(), ttl, Duration::from_secs(4)).is_err(), "first contact was answered without approval");
    assert!(!f.dm.relay_approved("laptop"));

    // approved on the machine: a session opens and a contract call is answered over the relay
    f.dm.approve_relay_computer(&admin, "root", "laptop", true).unwrap();
    let mut c = RelayClient::new(SEED, &f.machine_public, now_ms()).unwrap();
    client_open(&l, &mut c, now_ms(), ttl, Duration::from_secs(15)).expect("a session through the relay");
    let (st, v) = client_ask(&l, &mut c, "call", &json!({"domain": "settings", "call": "schema", "args": {}}), now_ms(), ttl, Duration::from_secs(15)).expect("an answer through the relay");
    assert_eq!((st, v["ok"].as_bool()), (200, Some(true)), "{v}");

    // a relay with another certificate is not trusted by the pin
    let other_pin = "ab".repeat(32);
    let wrong = link_for(&f.url, &other_pin, Arc::new(Offline)).unwrap();
    assert!(wrong.fetch_for_test().is_err());

    // switched off again: the loop stops answering
    f.dm.set_relay_enabled(&admin, "root", false).unwrap();
    iyakki_testkit::wait_until(iyakki_testkit::BUDGET, || {
        client_ask(&l, &mut c, "call", &json!({"domain": "settings", "call": "schema", "args": {}}), now_ms(), 5_000, Duration::from_secs(3)).is_err()
    });
    let r = client_ask(&l, &mut c, "call", &json!({"domain": "settings", "call": "schema", "args": {}}), now_ms(), 5_000, Duration::from_secs(3));
    assert!(r.is_err(), "answered after the relay was switched off: {r:?}");
}

trait FetchForTest {
    fn fetch_for_test(&self) -> Result<Vec<Vec<u8>>, String>;
}
impl FetchForTest for HttpLink {
    fn fetch_for_test(&self) -> Result<Vec<Vec<u8>>, String> {
        use iyakki_agent::devmode::relay_link::RelayLink;
        self.fetch("abc")
    }
}
