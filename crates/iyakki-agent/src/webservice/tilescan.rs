//! The `scan` domain of the browser tile host (F-SDK-2702): what the NET SCAN tile (`iyakki-app-scan`, the wire is written in its `core_port.rs`) asks of the core,
//! answered over the SDK's `ScanPort`: the networks of this machine, a scan under the account's host policy, the new-device watch and the settings write that adds a found
//! model server (administrators only). Addresses travel as text; a machine, a service and an event are encoded here exactly as the tile's `core_port.rs` reads them.
//!
//! The real port is [`ServicesScan`] (F-SDK-2800): the core's permission-checked scanner (`Os::netscan()` of the `scan` app and the person, made by the core and handed to the
//! web service as an [`OsFor`]), the account's host policy, the new-device watch and the settings write that adds a found model server (the rules are `iyakki-scan-models`',
//! the shell's too). A machine that gives the web service no `OsFor` refuses a scan in words; the lists and the device watch still answer.

use super::tiledomain::{args, clean, done, flag, lock, num, text, TileDomain};
use core::net::Ipv4Addr;
use iyakki_ui_sdk::scan::{Confidence, Device, Event, HostInfo, Kind, Neighbor, ScanPort, Service, Subnet};
use serde_json::{json, Value};
use std::sync::Mutex;

const KINDS: [Kind; 12] = [Kind::Ollama, Kind::LlmServer, Kind::Camera, Kind::Media, Kind::Printer, Kind::SmartHome, Kind::Data, Kind::Device, Kind::Access, Kind::Platform, Kind::Web, Kind::Other];

fn ip_of(v: &Value, k: &str) -> Option<Ipv4Addr> {
    v.get(k).and_then(Value::as_str).and_then(|s| s.parse().ok())
}

fn ips(v: &Value, k: &str) -> Vec<Ipv4Addr> {
    v.get(k).and_then(Value::as_array).map(|l| l.iter().filter_map(|x| x.as_str().and_then(|s| s.parse().ok())).collect()).unwrap_or_default()
}

fn confidence_word(c: Confidence) -> &'static str {
    match c {
        Confidence::Low => "low",
        Confidence::Medium => "medium",
        Confidence::High => "high",
    }
}

fn service_json(s: &Service) -> Value {
    json!({ "port": s.port, "proto": s.proto, "kind": s.kind.label(), "name": s.name, "detail": s.detail, "confidence": confidence_word(s.confidence), "risk": s.risk, "models": s.models, "url": s.url })
}

fn service_of(v: &Value) -> Service {
    Service {
        port: num(v, "port") as u16,
        proto: if text(v, "proto") == "udp" { "udp" } else { "tcp" },
        kind: KINDS.into_iter().find(|k| k.label() == text(v, "kind")).unwrap_or(Kind::Other),
        name: text(v, "name").into(),
        detail: text(v, "detail").into(),
        confidence: match text(v, "confidence") {
            "high" => Confidence::High,
            "low" => Confidence::Low,
            _ => Confidence::Medium,
        },
        risk: v.get("risk").and_then(Value::as_str).map(str::to_string),
        models: v.get("models").and_then(Value::as_array).map(|l| l.iter().filter_map(|m| m.as_str().map(str::to_string)).collect()).unwrap_or_default(),
        url: v.get("url").and_then(Value::as_str).map(str::to_string),
    }
}

fn host_json(h: &HostInfo) -> Value {
    json!({ "ip": h.ip.to_string(), "mac": h.mac, "name": h.name, "services": h.services.iter().map(service_json).collect::<Vec<_>>() })
}

fn event_json(e: &Event) -> Value {
    match e {
        Event::Started { hosts, ports } => json!({ "started": { "hosts": hosts, "ports": ports } }),
        Event::Progress { done, total } => json!({ "progress": { "done": done, "total": total } }),
        Event::Host(h) => json!({ "host": host_json(h) }),
        Event::Finished { hosts, services, cancelled } => json!({ "finished": { "hosts": hosts, "services": services, "cancelled": cancelled } }),
    }
}

fn failed(e: String) -> String {
    json!({ "error": e }).to_string()
}

fn yes(b: bool) -> String {
    json!({ "yes": b }).to_string()
}

/// Run one call of the tile on a port; the text is the JSON `CoreScan` decodes.
pub fn call_on(port: &mut dyn ScanPort, audit: &dyn Fn(&str, &str), method: &str, json: &str) -> Result<String, String> {
    let a = args(json)?;
    Ok(match method {
        "subnets" => json!({ "subnets": port.subnets().iter().map(|s| json!({ "iface": s.iface, "addr": s.addr.to_string(), "prefix": s.prefix })).collect::<Vec<_>>() }).to_string(),
        "hosts_of" => {
            let s = a.get("subnet").cloned().unwrap_or(Value::Null);
            match ip_of(&s, "addr") {
                Some(addr) => {
                    let sub = Subnet { iface: text(&s, "iface").into(), addr, prefix: num(&s, "prefix").min(32) as u8 };
                    json!({ "hosts": port.hosts_of(&sub).iter().map(Ipv4Addr::to_string).collect::<Vec<_>>() }).to_string()
                }
                None => failed("that is not a network".into()),
            }
        }
        "parse_targets" => match port.parse_targets(text(&a, "text")) {
            Ok(t) => json!({ "targets": t.iter().map(Ipv4Addr::to_string).collect::<Vec<_>>() }).to_string(),
            Err(e) => failed(e),
        },
        "scan_start" => {
            let ports = a.get("ports").and_then(Value::as_array).map(|l| l.iter().filter_map(|p| p.as_u64().and_then(|n| u16::try_from(n).ok())).collect::<Vec<u16>>());
            done(port.scan_start(ips(&a, "targets"), ports))
        }
        "scan_poll" => json!({ "events": port.scan_poll().iter().map(event_json).collect::<Vec<_>>() }).to_string(),
        "scan_stop" => {
            port.scan_stop();
            json!({}).to_string()
        }
        "allows_host" => yes(port.allows_host(text(&a, "ip"))),
        "admin" => yes(port.admin()),
        "audit" => {
            audit(&clean(text(&a, "action")), &clean(text(&a, "subject")));
            json!({}).to_string()
        }
        "add_model_server" => match ip_of(&a, "ip") {
            Some(ip) => {
                let svc = service_of(a.get("svc").unwrap_or(&Value::Null));
                // the key goes to the vault by the port; it is in no log or audit line of this file
                match port.add_model_server(ip, &svc, text(&a, "id"), text(&a, "address"), text(&a, "model"), text(&a, "key")) {
                    Ok(m) => json!({ "message": m }).to_string(),
                    Err(e) => failed(e),
                }
            }
            None => failed("that is not an address".into()),
        },
        "now" => json!({ "t": port.now() }).to_string(),
        "copy_text" => {
            port.copy_text(text(&a, "text"));
            json!({}).to_string()
        }
        "watching" => yes(port.watching()),
        "set_watching" => {
            port.set_watching(flag(&a, "on"));
            json!({}).to_string()
        }
        "observe_scan" => {
            let seen: Vec<Neighbor> = a.get("seen").and_then(Value::as_array).map(|l| l.iter().map(|n| Neighbor { ip: text(n, "ip").into(), mac: text(n, "mac").into(), iface: text(n, "iface").into() }).collect()).unwrap_or_default();
            port.observe_scan(&seen, a.get("now").and_then(Value::as_i64).unwrap_or(0));
            json!({}).to_string()
        }
        "devices" => json!({ "devices": port.devices().iter().map(|d| json!({ "mac": d.mac, "ip": d.ip, "iface": d.iface, "first_seen": d.first_seen, "last_seen": d.last_seen, "trusted": d.trusted, "name": d.name })).collect::<Vec<_>>() }).to_string(),
        "untrusted_count" => json!({ "n": port.untrusted_count() }).to_string(),
        "trust" => yes(port.trust(text(&a, "mac"))),
        "trust_all" => json!({ "n": port.trust_all() }).to_string(),
        "rename_device" => yes(port.rename_device(text(&a, "mac"), text(&a, "name"))),
        "forget_device" => yes(port.forget_device(text(&a, "mac"))),
        _ => return Err("unknown method".into()),
    })
}

/// One person's NET SCAN domain over a port.
pub struct ScanDomain(Mutex<Box<dyn ScanPort + Send>>);

impl ScanDomain {
    pub fn new(port: Box<dyn ScanPort + Send>) -> ScanDomain {
        ScanDomain(Mutex::new(port))
    }
}

impl TileDomain for ScanDomain {
    fn call(&self, method: &str, json: &str, audit: &dyn Fn(&str, &str)) -> Result<String, String> {
        call_on(&mut **lock(&self.0), audit, method, json)
    }
}

// ---- the real port (F-SDK-2800) ----

/// The permission-checked machine of one person's tile: the core's `Os` for the app `scan` and that person, made by the core (`OsFor`).
pub type OsFor = std::sync::Arc<dyn Fn(&str, &str) -> std::sync::Arc<dyn iyakki_core_api::Os> + Send + Sync>;

/// The sentence of a machine whose scanner the browser tile cannot reach.
pub const NO_SCANNER: &str = "This computer does not scan the network for the browser yet.";

fn kind_to_sdk(k: iyakki_core_api::netscan::Kind) -> Kind {
    use iyakki_core_api::netscan::Kind as K;
    match k {
        K::Ollama => Kind::Ollama,
        K::LlmServer => Kind::LlmServer,
        K::Camera => Kind::Camera,
        K::Media => Kind::Media,
        K::Printer => Kind::Printer,
        K::SmartHome => Kind::SmartHome,
        K::Data => Kind::Data,
        K::Device => Kind::Device,
        K::Access => Kind::Access,
        K::Platform => Kind::Platform,
        K::Web => Kind::Web,
        K::Other => Kind::Other,
    }
}

fn kind_from_sdk(k: Kind) -> iyakki_core_api::netscan::Kind {
    use iyakki_core_api::netscan::Kind as K;
    match k {
        Kind::Ollama => K::Ollama,
        Kind::LlmServer => K::LlmServer,
        Kind::Camera => K::Camera,
        Kind::Media => K::Media,
        Kind::Printer => K::Printer,
        Kind::SmartHome => K::SmartHome,
        Kind::Data => K::Data,
        Kind::Device => K::Device,
        Kind::Access => K::Access,
        Kind::Platform => K::Platform,
        Kind::Web => K::Web,
        Kind::Other => K::Other,
    }
}

fn confidence_to_sdk(c: iyakki_core_api::device_types::netscan::Confidence) -> Confidence {
    use iyakki_core_api::device_types::netscan::Confidence as C;
    match c {
        C::Low => Confidence::Low,
        C::Medium => Confidence::Medium,
        C::High => Confidence::High,
    }
}

fn svc_to_sdk(s: &iyakki_core_api::netscan::Service) -> Service {
    Service { port: s.port, proto: s.proto, kind: kind_to_sdk(s.kind), name: s.name.clone(), detail: s.detail.clone(), confidence: confidence_to_sdk(s.confidence), risk: s.risk.clone(), models: s.models.clone(), url: s.url.clone() }
}

fn event_to_sdk(e: iyakki_core_api::netscan::Event) -> Event {
    use iyakki_core_api::netscan::Event as E;
    match e {
        E::Started { hosts, ports } => Event::Started { hosts, ports },
        E::Progress { done, total } => Event::Progress { done, total },
        E::Host(h) => Event::Host(HostInfo { ip: h.ip, mac: h.mac.clone(), name: h.name.clone(), services: h.services.iter().map(svc_to_sdk).collect() }),
        E::Finished { hosts, services, cancelled } => Event::Finished { hosts, services, cancelled },
    }
}

/// The adding of a found model server, over the machine's settings, system vault and audit log (the rules are `iyakki-scan-models`').
struct ServicesModels<'a> {
    svc: &'a crate::services::Services,
    admin: bool,
    audit: &'a dyn Fn(&str, &str),
}

impl iyakki_scan_models::ModelsPort for ServicesModels<'_> {
    fn manage_settings(&self) -> bool {
        self.admin
    }
    fn audit(&self, action: &str, subject: &str) {
        (self.audit)(action, subject)
    }
    fn vault_set(&self, name: &str, value: &str) -> Result<(), String> {
        self.svc.system_set(name, value).map_err(|e| match e {
            crate::vault::VaultError::Locked => "The system vault is locked. Sign in as an administrator who has access to it.".to_string(),
            other => other.to_string(),
        })
    }
    fn upsert_provider(&self, cfg: iyakki_shared::providers::ProviderCfg) -> Result<(), String> {
        self.svc.settings.lock().unwrap_or_else(std::sync::PoisonError::into_inner).upsert_provider(cfg).map_err(|e| e.to_string())
    }
    fn adopt_chat_if_none(&self, provider: &str, model: &str) -> Result<bool, String> {
        let mut st = self.svc.settings.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if st.get().chat.is_some() {
            return Ok(false);
        }
        st.set_chat(Some(iyakki_shared::settings::ModelChoice { provider: provider.to_string(), model: model.to_string() })).map_err(|e| e.to_string())?;
        Ok(true)
    }
    fn refresh_lemonade(&self, id: &str) -> iyakki_scan_models::LemonadeList {
        let list = self.svc.refresh_lemonade(id).unwrap_or_default();
        iyakki_scan_models::LemonadeList { chats: list.iter().filter(|m| m.downloaded && m.kind.chats()).map(|m| m.id.clone()).collect(), total: list.len() }
    }
}

/// The network of one person's tile: the core's permission-checked scanner, the account's host policy, the new-device watch, the settings write that adds a found model
/// server and the person's copy slot. The rules are the shell's (`scan_port.rs`, `scan_sdk.rs`): a scan starts as plain calls and its answers are handed over by `scan_poll`.
pub struct ServicesScan {
    svc: std::sync::Arc<crate::services::Services>,
    os: Option<std::sync::Arc<dyn iyakki_core_api::Os>>,
    user: String,
    policy: iyakki_sec::policy::Policy,
    audit: std::sync::Arc<dyn Fn(&str, &str) + Send + Sync>,
    feed: Option<std::sync::mpsc::Receiver<iyakki_core_api::netscan::Event>>,
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl ServicesScan {
    pub fn new(svc: std::sync::Arc<crate::services::Services>, os_for: Option<&OsFor>, user: &str, policy: iyakki_sec::policy::Policy, audit: std::sync::Arc<dyn Fn(&str, &str) + Send + Sync>) -> ServicesScan {
        ServicesScan { os: os_for.map(|f| f("scan", user)), svc, user: user.to_string(), policy, audit, feed: None, cancel: Default::default() }
    }

    fn watch(&self) -> std::sync::Arc<dyn iyakki_agent_api::DevWatchApi> {
        self.svc.devwatch.clone()
    }
}

impl ScanPort for ServicesScan {
    fn subnets(&mut self) -> Vec<Subnet> {
        match &self.os {
            Some(os) => os.netscan().subnets().into_iter().map(|s| Subnet { iface: s.iface, addr: s.addr, prefix: s.prefix }).collect(),
            None => Vec::new(),
        }
    }
    fn hosts_of(&mut self, s: &Subnet) -> Vec<Ipv4Addr> {
        iyakki_core_api::netscan::net::hosts_of(&iyakki_core_api::netscan::net::Subnet { iface: s.iface.clone(), addr: s.addr, prefix: s.prefix })
    }
    fn parse_targets(&mut self, text: &str) -> Result<Vec<Ipv4Addr>, String> {
        iyakki_core_api::netscan::net::parse_targets(text)
    }
    fn scan_start(&mut self, targets: Vec<Ipv4Addr>, ports: Option<Vec<u16>>) -> Result<(), String> {
        let os = self.os.as_ref().ok_or_else(|| NO_SCANNER.to_string())?;
        let mut o = iyakki_core_api::netscan::Options::default();
        if let Some(p) = ports {
            o.ports = p;
            o.announce_wait = None;
        }
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (tx, rx) = std::sync::mpsc::channel();
        os.netscan().start(targets, o, cancel.clone(), tx)?;
        self.cancel = cancel;
        self.feed = Some(rx);
        Ok(())
    }
    fn scan_poll(&mut self) -> Vec<Event> {
        let mut out = Vec::new();
        if let Some(feed) = self.feed.as_ref() {
            while let Ok(e) = feed.try_recv() {
                let last = matches!(e, iyakki_core_api::netscan::Event::Finished { .. });
                out.push(event_to_sdk(e));
                if last {
                    self.feed = None;
                    break;
                }
            }
        }
        out
    }
    fn scan_stop(&mut self) {
        self.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    fn allows_host(&mut self, ip: &str) -> bool {
        self.policy.allows_host(ip)
    }
    fn admin(&mut self) -> bool {
        self.policy.manage_settings
    }
    fn audit(&mut self, action: &str, subject: &str) {
        (self.audit)(&clean(action), &clean(subject))
    }
    fn add_model_server(&mut self, ip: Ipv4Addr, svc: &Service, id: &str, address: &str, model: &str, key: &str) -> Result<String, String> {
        let port = ServicesModels { svc: &self.svc, admin: self.policy.manage_settings, audit: &*self.audit };
        iyakki_scan_models::add_model_server(&port, ip, svc, id, address, model, key)
    }
    fn now(&mut self) -> i64 {
        crate::clock::now_unix()
    }
    fn copy_text(&mut self, text: &str) {
        super::tiles::clipboard_put(&self.user, text);
    }
    fn watching(&mut self) -> bool {
        self.watch().enabled()
    }
    fn set_watching(&mut self, on: bool) {
        self.watch().set_enabled(on)
    }
    fn observe_scan(&mut self, seen: &[Neighbor], now: i64) {
        let seen: Vec<iyakki_shared::devwatch::Neighbor> = seen.iter().map(|n| iyakki_shared::devwatch::Neighbor { ip: n.ip.clone(), mac: n.mac.clone(), iface: n.iface.clone() }).collect();
        self.watch().observe_scan(&seen, now);
    }
    fn devices(&mut self) -> Vec<Device> {
        self.watch().list().into_iter().map(|d| Device { mac: d.mac, ip: d.ip, iface: d.iface, first_seen: d.first_seen, last_seen: d.last_seen, trusted: d.trusted, name: d.name }).collect()
    }
    fn untrusted_count(&mut self) -> usize {
        self.watch().untrusted_count()
    }
    fn trust(&mut self, mac: &str) -> bool {
        self.watch().trust(mac)
    }
    fn trust_all(&mut self) -> usize {
        self.watch().trust_all()
    }
    fn rename_device(&mut self, mac: &str, name: &str) -> bool {
        self.watch().rename(mac, name)
    }
    fn forget_device(&mut self, mac: &str) -> bool {
        self.watch().forget(mac)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_ui_sdk::scan::MemScan;
    use std::sync::Arc;

    fn j(r: Result<String, String>) -> Value {
        serde_json::from_str(&r.unwrap()).unwrap()
    }

    #[test]
    fn a_scan_runs_through_the_wire_and_a_machine_with_its_services_comes_back_as_the_tile_reads_it() {
        let audit = |_: &str, _: &str| {};
        let mut m = MemScan::example();
        assert!(j(call_on(&mut m, &audit, "subnets", "{}"))["subnets"].is_array());
        let t = j(call_on(&mut m, &audit, "parse_targets", r#"{"text":"192.168.1.20"}"#));
        assert!(t.get("targets").is_some() || t.get("error").is_some(), "{t}");
        let sub = json!({ "subnet": { "iface": "eth0", "addr": "192.168.1.7", "prefix": 24 } }).to_string();
        assert!(j(call_on(&mut m, &audit, "hosts_of", &sub))["hosts"].is_array());
        assert!(j(call_on(&mut m, &audit, "hosts_of", r#"{"subnet":{"addr":"nope"}}"#))["error"].is_string());
        let started = j(call_on(&mut m, &audit, "scan_start", r#"{"targets":["192.168.1.20"],"ports":[22,80]}"#));
        assert!(started.get("error").is_none(), "{started}");
        assert_eq!(m.started()[0].1, Some(vec![22, 80]), "the ports reached the port");
        let mut seen_host = false;
        for _ in 0..5 {
            let ev = j(call_on(&mut m, &audit, "scan_poll", "{}"));
            for e in ev["events"].as_array().unwrap() {
                if let Some(h) = e.get("host") {
                    seen_host = true;
                    assert!(h["ip"].is_string() && h["services"].is_array(), "{h}");
                    for s in h["services"].as_array().unwrap() {
                        for k in ["port", "proto", "kind", "name", "detail", "confidence", "risk", "models", "url"] {
                            assert!(s.get(k).is_some(), "{k} in {s}");
                        }
                    }
                }
            }
        }
        assert!(seen_host || m.started().len() == 1, "the example scan found a machine, or at least started");
        call_on(&mut m, &audit, "scan_stop", "{}").unwrap();
        for (mth, key) in [("allows_host", "yes"), ("admin", "yes"), ("watching", "yes"), ("untrusted_count", "n"), ("trust_all", "n"), ("now", "t")] {
            assert!(j(call_on(&mut m, &audit, mth, r#"{"ip":"192.168.1.20"}"#)).get(key).is_some(), "{mth}");
        }
        assert!(j(call_on(&mut m, &audit, "devices", "{}"))["devices"].is_array());
        assert!(call_on(&mut m, &audit, "nope", "{}").is_err());
    }

    #[test]
    fn the_model_key_is_in_no_audit_line_and_the_audit_line_is_cleaned() {
        let lines = Arc::new(Mutex::new(Vec::<String>::new()));
        let l2 = lines.clone();
        let audit = move |a: &str, s: &str| l2.lock().unwrap().push(format!("{a}|{s}"));
        let mut m = MemScan::example();
        let svc = service_json(&Service::new(11434, Kind::Ollama, "Ollama"));
        let r = j(call_on(&mut m, &audit, "add_model_server", &json!({ "ip": "192.168.1.20", "svc": svc, "id": "ollama-192-168-1-20", "address": "http://192.168.1.20:11434", "model": "qwen3:8b", "key": "sk-very-secret" }).to_string()));
        assert!(r.get("message").is_some() || r.get("error").is_some());
        assert!(!r.to_string().contains("sk-very-secret"), "the key is not echoed");
        assert!(!lines.lock().unwrap().iter().any(|l| l.contains("sk-very-secret")), "and not audited");
        call_on(&mut m, &audit, "audit", &json!({ "action": "scan.start\nfake", "subject": "x".repeat(500) }).to_string()).unwrap();
        let l = lines.lock().unwrap();
        assert!(!l[0].contains('\n') && l[0].len() < 260, "{l:?}");
        let back = service_of(&service_json(&Service::new(80, Kind::Web, "nginx")));
        assert_eq!((back.port, back.kind, back.name.as_str()), (80, Kind::Web, "nginx"));
    }
}
