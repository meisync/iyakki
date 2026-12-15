//! The core-backed NET SCAN port of the WASM tile (row F-SDK-2702): the app's [`ScanPort`] over the tile's one door, `call("scan", method, json)`. The host checks the
//! manifest's capability (`scan`) before a call reaches the core; the core owns the permission-checked scanner, the account's host policy (an address the policy refuses is never
//! touched), the new-device watch and the settings write that adds a found model server (administrators only), and writes the audit lines. A host that does not know the domain
//! refuses each call and the port says so in words (a scan then says why it cannot start).
//!
//! The wire, one JSON object each way (a refusal is `{"error": "..."}` and is the sentence shown). Addresses travel as text (`"192.168.1.20"`):
//!
//! * `subnets` → `{"subnets": [{"iface", "addr", "prefix"}]}`; `hosts_of` `{"subnet": {..}}` → `{"hosts": [".."]}`; `parse_targets` `{"text"}` → `{"targets": [".."]}`;
//! * `scan_start` `{"targets": [".."], "ports": null | [22, 80]}` → `{}`; `scan_poll` → `{"events": [Event]}` with an event being `{"started": {"hosts", "ports"}}`,
//!   `{"progress": {"done", "total"}}`, `{"host": Host}` or `{"finished": {"hosts", "services", "cancelled"}}`; `scan_stop`;
//! * a `Host` is `{"ip", "mac": null | "..", "name": null | "..", "services": [Service]}`, a `Service` is `{"port", "proto", "kind", "name", "detail", "confidence", "risk", "models", "url"}`
//!   (`kind` the label of the kind, `confidence` `low`, `medium` or `high`);
//! * `allows_host` `{"ip"}`, `admin`, `watching`, `trust` `{"mac"}`, `rename_device` `{"mac", "name"}`, `forget_device` `{"mac"}` → `{"yes": true}`; `audit` `{"action", "subject"}`;
//! * `add_model_server` `{"ip", "svc": Service, "id", "address", "model", "key"}` → `{"message"}` (the key goes to the vault and is in no log); `now` → `{"t"}`; `copy_text` `{"text"}`;
//! * `set_watching` `{"on"}`; `observe_scan` `{"seen": [{"ip", "mac", "iface"}], "now"}`; `devices` → `{"devices": [{"mac", "ip", "iface", "first_seen", "last_seen", "trusted", "name"}]}`;
//!   `untrusted_count` and `trust_all` → `{"n"}`.

use core::net::Ipv4Addr;
use iyakki_sdk_tile::kit::Source;
use iyakki_sdk_tile::ports::Shared;
use iyakki_ui_sdk::scan::{Confidence, Device, Event, HostInfo, Kind, Neighbor, ScanPort, Service, Subnet};
use serde_json::{json, Value};

/// The door refused or did not answer.
const UNAVAILABLE: &str = "The scanner is not available here.";

pub struct CoreScan<S: Source> {
    door: Shared<S>,
}

impl<S: Source> CoreScan<S> {
    pub fn new(door: Shared<S>) -> CoreScan<S> {
        CoreScan { door }
    }

    fn call(&mut self, method: &str, args: Value) -> Result<Value, String> {
        let v = self.door.call("scan", method, &args).map_err(|_| UNAVAILABLE.to_string())?;
        match v.get("error").and_then(Value::as_str) {
            Some(e) => Err(e.to_string()),
            None => Ok(v),
        }
    }

    fn done(&mut self, method: &str, args: Value) -> Result<(), String> {
        self.call(method, args).map(|_| ())
    }

    fn yes(&mut self, method: &str, args: Value) -> bool {
        matches!(self.call(method, args), Ok(v) if v.get("yes").and_then(Value::as_bool) == Some(true))
    }
}

const KINDS: [Kind; 12] = [Kind::Ollama, Kind::LlmServer, Kind::Camera, Kind::Media, Kind::Printer, Kind::SmartHome, Kind::Data, Kind::Device, Kind::Access, Kind::Platform, Kind::Web, Kind::Other];

fn text(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or_default().to_string()
}

fn num(v: &Value, k: &str) -> u64 {
    v.get(k).and_then(Value::as_u64).unwrap_or(0)
}

fn list(v: &Value, k: &str) -> Vec<Value> {
    v.get(k).and_then(Value::as_array).cloned().unwrap_or_default()
}

fn ip_of(v: &Value, k: &str) -> Option<Ipv4Addr> {
    v.get(k).and_then(Value::as_str).and_then(|s| s.parse().ok())
}

fn opt(v: &Value, k: &str) -> Option<String> {
    v.get(k).and_then(Value::as_str).map(str::to_string)
}

fn subnet_json(s: &Subnet) -> Value {
    json!({ "iface": s.iface, "addr": s.addr.to_string(), "prefix": s.prefix })
}

fn subnet_of(v: &Value) -> Option<Subnet> {
    Some(Subnet { iface: text(v, "iface"), addr: ip_of(v, "addr")?, prefix: num(v, "prefix").min(32) as u8 })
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
        name: text(v, "name"),
        detail: text(v, "detail"),
        confidence: match text(v, "confidence").as_str() {
            "high" => Confidence::High,
            "low" => Confidence::Low,
            _ => Confidence::Medium,
        },
        risk: opt(v, "risk"),
        models: list(v, "models").iter().filter_map(|m| m.as_str().map(str::to_string)).collect(),
        url: opt(v, "url"),
    }
}

fn host_of(v: &Value) -> Option<HostInfo> {
    Some(HostInfo { ip: ip_of(v, "ip")?, mac: opt(v, "mac"), name: opt(v, "name"), services: list(v, "services").iter().map(service_of).collect() })
}

fn event_of(v: &Value) -> Option<Event> {
    if let Some(s) = v.get("started") {
        return Some(Event::Started { hosts: num(s, "hosts") as usize, ports: num(s, "ports") as usize });
    }
    if let Some(p) = v.get("progress") {
        return Some(Event::Progress { done: num(p, "done") as usize, total: num(p, "total") as usize });
    }
    if let Some(h) = v.get("host") {
        return host_of(h).map(Event::Host);
    }
    let f = v.get("finished")?;
    Some(Event::Finished { hosts: num(f, "hosts") as usize, services: num(f, "services") as usize, cancelled: f.get("cancelled").and_then(Value::as_bool).unwrap_or(false) })
}

fn device_of(v: &Value) -> Device {
    Device { mac: text(v, "mac"), ip: text(v, "ip"), iface: text(v, "iface"), first_seen: v.get("first_seen").and_then(Value::as_i64).unwrap_or(0), last_seen: v.get("last_seen").and_then(Value::as_i64).unwrap_or(0), trusted: v.get("trusted").and_then(Value::as_bool).unwrap_or(false), name: text(v, "name") }
}

impl<S: Source> ScanPort for CoreScan<S> {
    fn subnets(&mut self) -> Vec<Subnet> {
        self.call("subnets", json!({})).map(|v| list(&v, "subnets").iter().filter_map(subnet_of).collect()).unwrap_or_default()
    }

    fn hosts_of(&mut self, s: &Subnet) -> Vec<Ipv4Addr> {
        self.call("hosts_of", json!({ "subnet": subnet_json(s) })).map(|v| list(&v, "hosts").iter().filter_map(|h| h.as_str().and_then(|x| x.parse().ok())).collect()).unwrap_or_default()
    }

    fn parse_targets(&mut self, text: &str) -> Result<Vec<Ipv4Addr>, String> {
        self.call("parse_targets", json!({ "text": text })).map(|v| list(&v, "targets").iter().filter_map(|h| h.as_str().and_then(|x| x.parse().ok())).collect())
    }

    fn scan_start(&mut self, targets: Vec<Ipv4Addr>, ports: Option<Vec<u16>>) -> Result<(), String> {
        let targets: Vec<String> = targets.iter().map(Ipv4Addr::to_string).collect();
        self.done("scan_start", json!({ "targets": targets, "ports": ports }))
    }

    fn scan_poll(&mut self) -> Vec<Event> {
        self.call("scan_poll", json!({})).map(|v| list(&v, "events").iter().filter_map(event_of).collect()).unwrap_or_default()
    }

    fn scan_stop(&mut self) {
        let _ = self.done("scan_stop", json!({}));
    }

    fn allows_host(&mut self, ip: &str) -> bool {
        self.yes("allows_host", json!({ "ip": ip }))
    }

    fn admin(&mut self) -> bool {
        self.yes("admin", json!({}))
    }

    fn audit(&mut self, action: &str, subject: &str) {
        let _ = self.done("audit", json!({ "action": action, "subject": subject }));
    }

    fn add_model_server(&mut self, ip: Ipv4Addr, svc: &Service, id: &str, address: &str, model: &str, key: &str) -> Result<String, String> {
        self.call("add_model_server", json!({ "ip": ip.to_string(), "svc": service_json(svc), "id": id, "address": address, "model": model, "key": key })).map(|v| text(&v, "message"))
    }

    fn now(&mut self) -> i64 {
        self.call("now", json!({})).ok().and_then(|v| v.get("t").and_then(Value::as_i64)).unwrap_or(0)
    }

    fn copy_text(&mut self, text: &str) {
        let _ = self.done("copy_text", json!({ "text": text }));
    }

    fn watching(&mut self) -> bool {
        self.yes("watching", json!({}))
    }

    fn set_watching(&mut self, on: bool) {
        let _ = self.done("set_watching", json!({ "on": on }));
    }

    fn observe_scan(&mut self, seen: &[Neighbor], now: i64) {
        let seen: Vec<Value> = seen.iter().map(|n| json!({ "ip": n.ip, "mac": n.mac, "iface": n.iface })).collect();
        let _ = self.done("observe_scan", json!({ "seen": seen, "now": now }));
    }

    fn devices(&mut self) -> Vec<Device> {
        self.call("devices", json!({})).map(|v| list(&v, "devices").iter().map(device_of).collect()).unwrap_or_default()
    }

    fn untrusted_count(&mut self) -> usize {
        self.call("untrusted_count", json!({})).map(|v| num(&v, "n") as usize).unwrap_or(0)
    }

    fn trust(&mut self, mac: &str) -> bool {
        self.yes("trust", json!({ "mac": mac }))
    }

    fn trust_all(&mut self) -> usize {
        self.call("trust_all", json!({})).map(|v| num(&v, "n") as usize).unwrap_or(0)
    }

    fn rename_device(&mut self, mac: &str, name: &str) -> bool {
        self.yes("rename_device", json!({ "mac": mac, "name": name }))
    }

    fn forget_device(&mut self, mac: &str) -> bool {
        self.yes("forget_device", json!({ "mac": mac }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    /// A door that answers from a script and keeps what it was asked.
    struct Script(Rc<RefCell<Vec<String>>>, fn(&str, &Value) -> Result<Value, String>);

    impl Source for Script {
        fn call(&mut self, domain: &str, method: &str, json: &str) -> Result<String, String> {
            self.0.borrow_mut().push(format!("{domain}.{method} {json}"));
            let a: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
            (self.1)(method, &a).map(|v| v.to_string())
        }
    }

    fn port(f: fn(&str, &Value) -> Result<Value, String>) -> (CoreScan<Script>, Rc<RefCell<Vec<String>>>) {
        let log = Rc::new(RefCell::new(Vec::new()));
        (CoreScan::new(Shared::new(Script(log.clone(), f))), log)
    }

    fn a_host() -> HostInfo {
        let mut s = Service::new(11434, Kind::Ollama, "Ollama");
        s.models = vec!["qwen3:8b".into(), "llama3".into()];
        s.risk = Some("open without a password".into());
        s.url = Some("http://192.168.1.20:11434".into());
        s.confidence = Confidence::High;
        let mut udp = Service::new(5353, Kind::Media, "Chromecast");
        udp.proto = "udp";
        HostInfo { ip: "192.168.1.20".parse().unwrap(), mac: Some("aa:bb:cc:dd:ee:ff".into()), name: Some("studio".into()), services: vec![s, udp] }
    }

    fn the_core(m: &str, a: &Value) -> Result<Value, String> {
        Ok(match m {
            "subnets" => json!({ "subnets": [subnet_json(&Subnet { iface: "eth0".into(), addr: "192.168.1.7".parse().unwrap(), prefix: 24 })] }),
            "hosts_of" => json!({ "hosts": ["192.168.1.1", "192.168.1.2"] }),
            "parse_targets" if a["text"] == "8.8.8.8" => json!({ "error": "That address is not on the local network." }),
            "parse_targets" => json!({ "targets": ["192.168.1.20"] }),
            "scan_start" if a["targets"].as_array().is_some_and(|t| t.is_empty()) => json!({ "error": "Nothing to scan." }),
            "scan_poll" => json!({ "events": [{ "started": { "hosts": 2, "ports": 40 } }, { "progress": { "done": 1, "total": 2 } }, { "host": {
                "ip": "192.168.1.20", "mac": "aa:bb:cc:dd:ee:ff", "name": "studio",
                "services": [service_json(&a_host().services[0]), service_json(&a_host().services[1])] } }, { "finished": { "hosts": 1, "services": 2, "cancelled": false } }] }),
            "allows_host" => json!({ "yes": a["ip"] == "192.168.1.20" }),
            "admin" | "watching" | "trust" => json!({ "yes": true }),
            "add_model_server" => json!({ "message": format!("Added {} to Settings.", a["id"].as_str().unwrap_or("")) }),
            "now" => json!({ "t": 1800000000 }),
            "devices" => json!({ "devices": [{ "mac": "aa:bb", "ip": "192.168.1.20", "iface": "eth0", "first_seen": 5, "last_seen": 9, "trusted": false, "name": "studio" }] }),
            "untrusted_count" | "trust_all" => json!({ "n": 3 }),
            _ => json!({}),
        })
    }

    #[test]
    fn the_networks_the_targets_and_a_whole_scan_arrive_as_the_app_waits_for_them() {
        let (mut p, _log) = port(the_core);
        let nets = p.subnets();
        assert_eq!((nets[0].iface.as_str(), nets[0].prefix, nets[0].cidr().as_str()), ("eth0", 24, "192.168.1.0/24"));
        assert_eq!(p.hosts_of(&nets[0]).len(), 2);
        assert_eq!(p.parse_targets("192.168.1.20").unwrap(), vec!["192.168.1.20".parse::<Ipv4Addr>().unwrap()]);
        assert_eq!(p.parse_targets("8.8.8.8").unwrap_err(), "That address is not on the local network.");
        assert_eq!(p.scan_start(vec![], None).unwrap_err(), "Nothing to scan.");
        assert!(p.scan_start(vec!["192.168.1.20".parse().unwrap()], Some(vec![22, 80])).is_ok());
        let ev = p.scan_poll();
        assert_eq!(ev.len(), 4);
        assert_eq!(ev[0], Event::Started { hosts: 2, ports: 40 });
        assert_eq!(ev[1], Event::Progress { done: 1, total: 2 });
        assert_eq!(ev[2], Event::Host(a_host()), "a machine with its services comes back exactly as it was sent");
        assert_eq!(ev[3], Event::Finished { hosts: 1, services: 2, cancelled: false });
    }

    #[test]
    fn changes_are_encoded_for_the_core_and_the_device_watch_answers_are_read() {
        let (mut p, log) = port(the_core);
        assert!(p.allows_host("192.168.1.20") && !p.allows_host("10.0.0.1"));
        assert!(p.admin() && p.watching() && p.trust("aa:bb"));
        assert_eq!(p.add_model_server("192.168.1.20".parse().unwrap(), &a_host().services[0], "ollama-192-168-1-20", "http://192.168.1.20:11434", "qwen3:8b", "sk-not-shown").unwrap(), "Added ollama-192-168-1-20 to Settings.");
        assert_eq!(p.now(), 1_800_000_000);
        assert_eq!((p.untrusted_count(), p.trust_all()), (3, 3));
        let d = p.devices();
        assert_eq!((d[0].mac.as_str(), d[0].first_seen, d[0].trusted), ("aa:bb", 5, false));
        p.set_watching(true);
        p.observe_scan(&[Neighbor { ip: "192.168.1.20".into(), mac: "aa:bb".into(), iface: "eth0".into() }], 77);
        p.audit("scan.start", "1 host");
        p.scan_stop();
        p.copy_text("http://192.168.1.20:11434");
        let l = log.borrow();
        assert!(l.iter().any(|x| x.starts_with("scan.observe_scan") && x.contains("\"now\":77") && x.contains("aa:bb")), "{l:?}");
        assert!(l.iter().any(|x| x.starts_with("scan.add_model_server") && x.contains("\"model\":\"qwen3:8b\"") && x.contains("\"kind\":\"Ollama\"")), "{l:?}");
        assert!(l.iter().any(|x| x.starts_with("scan.set_watching") && x.contains("\"on\":true")));
    }

    #[test]
    fn a_closed_door_finds_nothing_and_a_scan_says_why_it_cannot_start() {
        let (mut p, _) = port(|_, _| Err("unknown domain".into()));
        assert!(p.subnets().is_empty() && p.hosts_of(&Subnet { iface: "e".into(), addr: "10.0.0.1".parse().unwrap(), prefix: 24 }).is_empty());
        assert_eq!(p.parse_targets("192.168.1.20").unwrap_err(), UNAVAILABLE);
        assert_eq!(p.scan_start(vec!["192.168.1.20".parse().unwrap()], None).unwrap_err(), UNAVAILABLE);
        assert!(p.scan_poll().is_empty() && !p.allows_host("192.168.1.20") && !p.admin() && !p.watching() && p.devices().is_empty());
        assert_eq!(p.add_model_server("192.168.1.20".parse().unwrap(), &a_host().services[0], "id", "addr", "m", "").unwrap_err(), UNAVAILABLE);
        assert_eq!((p.untrusted_count(), p.trust_all(), p.now()), (0, 0, 0));
    }
}
