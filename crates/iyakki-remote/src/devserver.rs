//! The developer-mode listener (`iyakki dev ...` talks to it): HTTPS only, with the certificate of the web front end, on port 7979
//! (Settings → Developer mode can change it), open **only while developer mode is on**. [`watch`] starts it when an administrator
//! switches developer mode on and stops it when it goes off (by hand or by the automatic switch-off); every request checks again.
//!
//! Routes: `GET /v1/dev/hello` and `POST /v1/dev/pair` need no key (the pairing code is the proof); everything else must be signed
//! by a paired key (`iyakki_agent::devmode::auth`) and acts with the role of the account that key belongs to:
//! `GET whoami`, `POST install[?scope=shared]` (the package is the body), `POST uninstall?id=`, `GET list[?all=1]`,
//! `GET logs?id=&since=`, `POST open?id=`, `GET screenshot`. Each action goes to the developer-mode activity log and the audit log.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use iyakki_agent::devmode::{api, auth, debug, ops, DevMode};
use iyakki_agent::store::install::Actor;
use iyakki_agent::store::Store;
use iyakki_shellenv::ShellEnv;
use serde_json::json;

use crate::http::{Parse, Request, Response};
use crate::session::RateLimit;

const MAX_CONNECTIONS: usize = 16;
const FIRST_BYTES: Duration = Duration::from_secs(10);
const WHOLE_REQUEST: Duration = Duration::from_secs(120);
/// The user name the shell answers a developer screenshot for (not a valid account name, so it can never be a person's).
pub const SCREEN_USER: &str = iyakki_agent::devmode::SCREEN_ANY;

struct Shared {
    env: ShellEnv,
    dm: DevMode,
    fp: String,
    tls: Arc<rustls::ServerConfig>,
    nonces: auth::Nonces,
    /// Refused signatures per address (a stranger hammering the port is slowed down).
    fails: RateLimit,
    /// Pairing attempts per address.
    pairs: RateLimit,
    open: AtomicUsize,
    stop: AtomicBool,
    screenshot_wait: Duration,
    /// Where /proc, /sys and the logs are read from (a made-up machine in tests).
    paths: debug::Paths,
    /// A home folder to use for every account instead of the usual one (tests only).
    home: Option<PathBuf>,
    /// The firewall engine `config firewall` talks to (the process-wide one; tests give their own).
    cfg_opts: Mutex<crate::devconfig::Options>,
    /// The port this listener really has (a forward to it is refused).
    port: u16,
    update_opts: Mutex<UpdateOpts>,
    /// The typed core contract over this channel (off until an administrator switches it on): per-computer call limits, and the
    /// one-time hookup of its audit lines to the system audit log.
    core_gate: iyakki_agent::devmode::contract::Gate,
    core_wired: std::sync::Once,
}

/// What system updates talk to; the defaults are the real boot partition and `/etc/iyakki-release` (tests give their own).
#[derive(Clone, Default)]
pub struct UpdateOpts {
    pub boot: Option<Arc<dyn iyakki_agent::devmode::update::BootMount>>,
    pub release: Option<String>,
    pub data_free: Option<u64>,
}

/// A running listener; it stops when dropped.
pub struct DevServer {
    shared: Arc<Shared>,
    addr: SocketAddr,
}

impl DevServer {
    /// Listen on `addr` with the TLS identity `id` (its fingerprint is what computers pin).
    pub fn start(env: ShellEnv, addr: &str, id: &crate::tls::Identity) -> std::io::Result<DevServer> {
        Self::start_with_paths(env, addr, id, debug::Paths::real(), None)
    }

    /// [`DevServer::start`] reading `/proc`, `/sys` and the logs from `paths`, and using `home` as every account's home folder (tests).
    pub fn start_with_paths(env: ShellEnv, addr: &str, id: &crate::tls::Identity, paths: debug::Paths, home: Option<PathBuf>) -> std::io::Result<DevServer> {
        let listener = TcpListener::bind(addr)?;
        listener.set_nonblocking(true)?;
        let addr = listener.local_addr()?;
        let dm = DevMode::open(env.services.dir());
        let shared = Arc::new(Shared {
            env,
            dm,
            fp: id.fingerprint.clone(),
            tls: id.config.clone(),
            nonces: auth::Nonces::default(),
            fails: RateLimit::new(60),
            pairs: RateLimit::new(10),
            open: AtomicUsize::new(0),
            stop: AtomicBool::new(false),
            screenshot_wait: Duration::from_secs(10),
            paths,
            home,
            cfg_opts: Mutex::new(Default::default()),
            port: addr.port(),
            update_opts: Mutex::new(UpdateOpts::default()),
            core_gate: iyakki_agent::devmode::contract::Gate::standard(),
            core_wired: std::sync::Once::new(),
        });
        let s = shared.clone();
        std::thread::Builder::new().name("iyakki-dev-accept".into()).spawn(move || accept_loop(listener, s))?;
        let s = shared.clone();
        std::thread::Builder::new().name("iyakki-dev-relay".into()).spawn(move || relay_loop(s))?;
        Ok(DevServer { shared, addr })
    }

    /// Use another boot partition, release text and data-partition size for system updates (tests).
    pub fn use_update_options(&self, o: UpdateOpts) {
        *self.shared.update_opts.lock().unwrap_or_else(|e| e.into_inner()) = o;
    }

    /// Use another firewall engine and host name file (tests).
    pub fn use_config_options(&self, o: crate::devconfig::Options) {
        *self.shared.cfg_opts.lock().unwrap_or_else(|e| e.into_inner()) = o;
    }

    pub fn local_addr(&self) -> SocketAddr {
        self.addr
    }

    pub fn fingerprint(&self) -> &str {
        &self.shared.fp
    }

    pub fn stop(&self) {
        self.shared.stop.store(true, Ordering::Relaxed);
    }
}

impl Drop for DevServer {
    fn drop(&mut self) {
        self.stop();
    }
}

fn accept_loop(listener: TcpListener, sh: Arc<Shared>) {
    while !sh.stop.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((stream, peer)) => {
                if sh.open.load(Ordering::Relaxed) >= MAX_CONNECTIONS {
                    continue;
                }
                sh.open.fetch_add(1, Ordering::Relaxed);
                let s = sh.clone();
                let spawned = std::thread::Builder::new().name("iyakki-dev-conn".into()).stack_size(8 * 1024 * 1024).spawn(move || {
                    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| connection(stream, peer, &s))).is_err() {
                        log::error!("developer mode: a connection handler crashed");
                    }
                    s.open.fetch_sub(1, Ordering::Relaxed);
                });
                if spawned.is_err() {
                    sh.open.fetch_sub(1, Ordering::Relaxed);
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(20)),
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    }
}

/// The machine's outgoing connection to the relay (F-CORE-33). Idle unless an administrator switched the relay on AND gave its address; then it
/// fetches its own mailbox now and then and answers what `relay.rs` accepts. Nothing listens for the relay: the machine only connects out.
fn relay_loop(sh: Arc<Shared>) {
    use iyakki_agent::devmode::relay::{RelayCx, RelayMachine};
    use iyakki_agent::devmode::relay_link::{link_for, pump_once, HttpLink};
    let mut machine: Option<RelayMachine> = None;
    let mut link: Option<(String, HttpLink)> = None;
    let mut backoff = 0u32;
    while !sh.stop.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(500));
        if backoff > 0 {
            backoff -= 1;
            continue;
        }
        if !sh.dm.is_on() || !sh.dm.relay_enabled() {
            continue;
        }
        let url = sh.dm.relay_url();
        if url.is_empty() {
            continue;
        }
        // the link follows the address AND the certificate fingerprint; an https relay without one is never connected to
        let key = format!("{url}|{}", sh.dm.relay_pin());
        if link.as_ref().is_none_or(|(u, _)| *u != key) {
            let plain: Arc<dyn iyakki_proxy::Upstream> = Arc::new(iyakki_proxy::https::UreqUpstream::with_timeout(Duration::from_secs(10)));
            match link_for(&url, &sh.dm.relay_pin(), plain) {
                Ok(l) => link = Some((key, l)),
                Err(_) => {
                    link = None;
                    continue;
                }
            }
        }
        if machine.is_none() {
            machine = RelayMachine::open(&sh.dm).ok();
        }
        let (Some(m), Some((_, l))) = (machine.as_ref(), link.as_ref()) else { continue };
        let svc_arc = iyakki_agent::services::Services::from_handle(&sh.env.services);
        let svc = &svc_arc;
    // `iyakki dev work` reads the fleet's work from this computer's own fleet hub (set once; a computer that is not the master answers so in words)
    if sh.dm.work_reader().is_none() {
        sh.dm.set_work_reader(Arc::new(iyakki_agent::devmode::workread::HubWorkRead::new(svc.dir().to_path_buf())));
    }
    // and changes it under the `work` scope (F-DEV-21)
    if sh.dm.work_actor().is_none() {
        sh.dm.set_work_actor(Arc::new(iyakki_agent::devmode::workread::HubWorkAct::new(svc.dir().to_path_buf())));
    }
        let core = iyakki_agent::contract_local::core_for(svc);
        let audit = |a: &str, d: &str| sh.env.audit.record("relay", a, d);
        // the first-contact question waits on this machine's screen; no remote client can answer it
        let core2 = core.clone();
        let ask = move |who: &str| {
            let _ = core2.consents.ask_once(iyakki_agent::core_contract::ConsentKind::Other, who, "consent.relay_contact", &format!("A computer called {who} wants to connect through the relay. Approve it on this machine (relay_approve_computer) if you know it."));
        };
        let policy = iyakki_sec::policy::Role::User.template();
        let cx = RelayCx { dm: &sh.dm, policy: &policy, core: &core, gate: &sh.core_gate, hostname: &sh.env.hostname, audit: &audit, ask: &ask };
        let now_ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
        if pump_once(l, m, &cx, now_ms).is_err() {
            // the relay is not reachable: wait a while (about 10 s) before the next try
            backoff = 20;
        }
    }
}

fn connection(stream: TcpStream, peer: SocketAddr, sh: &Shared) {
    // a socket accepted from a non-blocking listener is non-blocking too on macOS and the BSDs (not on Linux): the TLS code below expects to block
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(FIRST_BYTES));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
    let Ok(c) = rustls::ServerConnection::new(sh.tls.clone()) else { return };
    let mut conn = rustls::StreamOwned::new(c, stream);
    let mut buf = Vec::new();
    let mut chunk = [0u8; 16 * 1024];
    let started = Instant::now();
    let resp = loop {
        match crate::http::parse_limited(&buf, ops::MAX_PACKAGE) {
            Parse::Done(r) => {
                // the handshake is done once the request is read: one names-only line of the negotiated group (F-PQ-04)
                iyakki_tlsprov::note_server(crate::tls::ENDPOINT, &conn.conn);
                if iyakki_agent::devmode::contract::is_events_route(&r.method, &r.path) {
                    // a stream: the connection stays open and the contract writes to it; a refusal before it starts is an ordinary answer
                    match stream_route(&r, peer, sh, &mut conn) {
                        Some(resp) => break resp,
                        None => {
                            conn.conn.send_close_notify();
                            let _ = conn.flush();
                            return;
                        }
                    }
                }
                break route(&r, peer, sh);
            }
            Parse::Bad(code, msg) => break Response::error(code, msg),
            Parse::Incomplete => {}
        }
        if started.elapsed() > WHOLE_REQUEST {
            return;
        }
        match conn.read(&mut chunk) {
            Ok(0) | Err(_) => return,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
        }
    };
    let _ = conn.write_all(&resp.to_bytes());
    let _ = conn.flush();
    conn.conn.send_close_notify();
    let _ = conn.flush();
}

/// A refused request, with the one-word reason first (`unknown-key`, `clock`, `bad-signature`, `replay`, `unsigned`) so the log can be searched.
fn refused_with(sh: &Shared, peer: SocketAddr, what: &str, word: &str, why: &str) {
    sh.dm.log("?", "", what, &format!("{word}: {why} (from {})", peer.ip()), false);
}

fn refused(sh: &Shared, peer: SocketAddr, what: &str, why: &str) {
    sh.dm.log("?", "", what, &format!("{why} (from {})", peer.ip()), false);
}

fn route(req: &Request, peer: SocketAddr, sh: &Shared) -> Response {
    // nothing at all while developer mode is off (the listener is also being stopped)
    if !sh.dm.is_on() {
        return Response::error(403, "developer mode is off on this device");
    }
    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/v1/dev/hello") => Response::json(200, &json!({ "name": sh.env.hostname, "label": iyakki_agent::devname::label(sh.env.services.dir()), "version": env!("CARGO_PKG_VERSION"), "fingerprint": sh.fp, "pairing": sh.dm.pairing().is_some() })),
        ("POST", "/v1/dev/pair") => pair(req, peer, sh),
        (_, p) if p.starts_with("/v1/dev/") => signed(req, peer, sh),
        _ => Response::error(404, "not found"),
    }
}

/// The pushed-events route (F-CORE-18): the same checks as any signed request, then the connection is handed to the contract, which writes
/// the answer in pieces for as long as the client listens. `None`: the answer was written (or the client went away) and nothing is left to send.
fn stream_route(req: &Request, peer: SocketAddr, sh: &Shared, out: &mut dyn Write) -> Option<Response> {
    if !sh.dm.is_on() {
        return Some(Response::error(403, "developer mode is off on this device"));
    }
    let (k, _actor, policy, _role) = match authenticate(req, peer, sh) {
        Ok(x) => x,
        Err(r) => return Some(r),
    };
    let svc_arc = iyakki_agent::services::Services::from_handle(&sh.env.services);
        let svc = &svc_arc;
    let audit = |action: &str, detail: &str| sh.env.audit.record(&k.account, action, &format!("{} (developer computer): {detail}", k.name));
    let core = iyakki_agent::contract_local::core_for(svc);
    sh.core_wired.call_once(|| {
        let log = sh.env.audit.clone();
        core.audit_to(Arc::new(move |line: &str| log.record("core", "core.contract", line)));
    });
    let audit_fn = |a: &str, d: &str| audit(a, d);
    let cx = iyakki_agent::devmode::contract::CoreCx { dm: &sh.dm, key: &k, policy: &policy, core: &core, gate: &sh.core_gate, hostname: &sh.env.hostname, audit: &audit_fn };
    match iyakki_agent::devmode::contract::stream_events(&cx, &req.body, out) {
        Ok(()) => None,
        Err(o) => Some(Response::new(o.status, o.ctype, o.body)),
    }
}

fn pair(req: &Request, peer: SocketAddr, sh: &Shared) -> Response {
    if !sh.pairs.allow(&peer.ip().to_string()) {
        refused(sh, peer, "devmode.pair", "too many pairing attempts");
        return Response::error(429, "too many pairing attempts, wait a minute");
    }
    let v = match crate::http::json_body("remote-devserver" , &req.body) { Ok(v) => v, Err(r) => return r };
    let (name, key, proof) = (v["name"].as_str().unwrap_or(""), v["key"].as_str().unwrap_or(""), v["proof"].as_str().unwrap_or(""));
    match sh.dm.complete_pairing(&sh.fp, name, key, proof) {
        Ok((k, answer)) => {
            sh.env.audit.record(&k.account, "devmode.pair", &format!("{} ({}) from {}", k.name, k.short(), peer.ip()));
            // the pairing is over (its one-time firewall rule goes with it); this computer's own address is what the firewall opens now
            sh.dm.note_key_addr(&k.key, &peer.ip().to_string());
            Response::json(200, &json!({ "ok": true, "device": sh.env.hostname, "account": k.account, "answer": answer }))
        }
        Err(e) => Response::error(403, &e),
    }
}

/// The account's actor (its role decides personal or shared installs, and whether it may use the STORE at all).
fn actor_of(sh: &Shared, account: &str) -> Result<(Actor, iyakki_sec::policy::Policy, String), String> {
    actor_in(&sh.env.store, account)
}

/// A panic in another thread that held the account lock must not lock every paired computer out (KI-121): the lock is taken even when poisoned.
fn actor_in(store: &iyakki_accounts::UsersRef, account: &str) -> Result<(Actor, iyakki_sec::policy::Policy, String), String> {
    let store = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let u = store.get(account).ok_or_else(|| format!("the account {account} that this computer acts as no longer exists on the device"))?;
    let policy = u.policy();
    let actor = Actor::from_policy(account, &policy);
    if !actor.allowed {
        return Err(format!("the account {account} may not use the STORE"));
    }
    Ok((actor, policy, u.role.name().to_string()))
}

/// Check the signature of a request and find the paired computer, the account it acts as and what that account may do. A refusal is a ready answer.
fn authenticate(req: &Request, peer: SocketAddr, sh: &Shared) -> Result<(iyakki_agent::devmode::DevKey, Actor, iyakki_sec::policy::Policy, String), Response> {
    let ip = peer.ip().to_string();
    let query: Vec<(String, String)> = req.query.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    let headers = |n: &str| req.header(n).map(str::to_string);
    let key = match auth::check(&headers, &req.method, &req.path, &query, &req.body, &sh.fp, sh.dm.now(), &sh.nonces, &|k: &str| sh.dm.find_key(k).is_some()) {
        Ok(k) => k,
        Err(e) => {
            if !sh.fails.allow(&ip) {
                return Err(Response::error(429, "too many refused requests, wait a minute"));
            }
            refused_with(sh, peer, "devmode.auth", iyakki_agent::devmode::auth::reason_word(&e), &format!("{} {}: {e}", req.method, req.path));
            return Err(Response::error(if e == auth::AuthError::UnknownKey { 403 } else { 401 }, &e.to_string()));
        }
    };
    let Some(k) = sh.dm.find_key(&key) else { return Err(Response::error(403, "not paired")) };
    sh.dm.touch_key(&key);
    sh.dm.note_key_addr(&key, &ip);
    let (actor, policy, role) = match actor_of(sh, &k.account) {
        Ok(x) => x,
        Err(e) => {
            sh.dm.log(&k.name, &k.account, "devmode.refused", &e, false);
            return Err(Response::error(403, &e));
        }
    };
    Ok((k, actor, policy, role))
}

fn signed(req: &Request, peer: SocketAddr, sh: &Shared) -> Response {
    let (k, actor, policy, role) = match authenticate(req, peer, sh) {
        Ok(x) => x,
        Err(r) => return r,
    };
    let who = ops::Who { computer: k.name.clone(), account: k.account.clone() };
    let svc_arc = iyakki_agent::services::Services::from_handle(&sh.env.services);
        let svc = &svc_arc;
    let store = Store::for_services(svc);
    let audit = |action: &str, detail: &str| sh.env.audit.record(&k.account, action, &format!("{} (developer computer): {detail}", k.name));
    let q = |n: &str| req.query.get(n).map(String::as_str).unwrap_or("");
    // the typed core contract (opt-in; its own scopes, granted per computer on the device): /v1/dev/core/...
    if iyakki_agent::devmode::contract::is_route(&req.method, &req.path) {
        let core = iyakki_agent::contract_local::core_for(svc);
        sh.core_wired.call_once(|| {
            let log = sh.env.audit.clone();
            core.audit_to(Arc::new(move |line: &str| log.record("core", "core.contract", line)));
        });
        let audit_fn = |a: &str, d: &str| audit(a, d);
        let cx = iyakki_agent::devmode::contract::CoreCx { dm: &sh.dm, key: &k, policy: &policy, core: &core, gate: &sh.core_gate, hostname: &sh.env.hostname, audit: &audit_fn };
        if let Some(o) = iyakki_agent::devmode::contract::handle(&cx, &req.method, &req.path, &req.body) {
            return Response::new(o.status, o.ctype, o.body);
        }
    }
    // the routes of the scopes beyond install (debug, files, input, config, shell, ...): the scope is checked first, in one place
    {
        let ext = crate::devconfig::ShellConfig::new(svc.dir().to_path_buf(), sh.env.hostname.clone(), sh.cfg_opts.lock().unwrap_or_else(|e| e.into_inner()).clone());
        let power = |reboot: bool| {
            let host = sh.env.host.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(1500));
                if reboot { host.reboot() } else { host.power_off() }
            });
        };
        let ub = sh.update_opts.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let boot: Option<Arc<dyn iyakki_agent::devmode::update::BootMount>> = Some(ub.boot.clone().unwrap_or_else(|| Arc::new(iyakki_agent::devmode::bootmount::SysBoot::real(svc.dir()))));
        let release = ub.release.clone().unwrap_or_else(|| std::fs::read_to_string(iyakki_agent::relinfo::RELEASE_FILE).unwrap_or_default());
        let audit_fn = |a: &str, d: &str| audit(a, d);
        let tail = |n: usize| { let mut v = sh.env.audit.recent(n); v.reverse(); v };
        let kube = iyakki_agent::devmode::kube::SvcKube(svc.as_ref());
        let kubew = iyakki_agent::devmode::kubereal::KubectlRunner { k: &kube, tmp: sh.dm.dir().join("kube-tmp") };
        let cx = api::Ctx { dm: &sh.dm, key: &k, policy: &policy, role: &role, hostname: &sh.env.hostname, paths: &sh.paths, audit_tail: &tail, audit: &audit_fn, firewall_file: svc.dir().join("firewall.json"), home: sh.home.clone(), svc: Some(svc.as_ref()), ext: Some(&ext), own_port: sh.port, power: &power, boot: boot.as_deref(), release: &release, volatile: sh.env.data_volatile, data_free: ub.data_free, kube: Some(&kube), kubew: Some(&kubew) };
        let qs = |n: &str| q(n).to_string();
        if let Some(o) = api::handle(&cx, &req.method, &req.path, &qs, &req.body) {
            return Response::new(o.status, o.ctype, o.body);
        }
    }
    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/v1/dev/whoami") => {
            sh.dm.log(&k.name, &k.account, "dev.whoami", "", true);
            Response::json(200, &json!({ "device": sh.env.hostname, "computer": k.name, "account": k.account, "role": role, "status": sh.dm.status_text(), "scopes": k.scopes }))
        }
        ("POST", "/v1/dev/install") => match ops::install_asked(&iyakki_agent::devmode::appcards::DevCards(&sh.dm), svc, &store, &sh.dm, &actor, &who, req.body.clone(), q("scope") == "shared") {
            Ok(r) => {
                audit("devmode.install", &format!("{}:{} {} ({})", r.kind, r.name, r.version, r.scope));
                Response::json(200, &serde_json::to_value(&r).unwrap_or_default())
            }
            Err(e) => {
                audit("devmode.install.refused", &e);
                Response::error(422, &e)
            }
        },
        ("POST", "/v1/dev/uninstall") => match ops::uninstall_asked(&iyakki_agent::devmode::appcards::DevCards(&sh.dm), svc, &store, &sh.dm, &actor, &who, q("id")) {
            Ok(r) => {
                audit("devmode.uninstall", &format!("{}:{} {}", r.kind, r.name, r.version));
                Response::json(200, &json!({ "kind": r.kind, "name": r.name, "version": r.version }))
            }
            Err(e) => Response::error(422, &e),
        },
        ("GET", "/v1/dev/list") => {
            let items: Vec<serde_json::Value> = ops::list(&store, &actor, q("all") == "1")
                .into_iter()
                .map(|r| {
                    let level = iyakki_agent::store::trust::Level::ALL.into_iter().find(|l| l.id() == r.level).map_or(r.level.clone(), |l| l.label().to_string());
                    json!({ "kind": r.kind, "name": r.name, "version": r.version, "trust": level, "scope": r.scope, "source": r.source, "disabled": r.disabled })
                })
                .collect();
            sh.dm.log(&k.name, &k.account, "dev.list", &format!("{} items", items.len()), true);
            Response::json(200, &json!({ "items": items }))
        }
        ("GET", "/v1/dev/logs") => {
            let id = q("id");
            // only the logs of what this account can see (installed, or once installed by developer mode)
            let visible = ops::list(&store, &actor, true).iter().any(|r| r.name == id) || sh.dm.activity(400).iter().any(|a| a.account == k.account && a.detail.contains(&format!(":{id} ")));
            if !visible {
                sh.dm.log(&k.name, &k.account, "dev.logs", &format!("refused {id}: not installed for this account"), false);
                return Response::error(404, &format!("{id} is not installed for {}", k.account));
            }
            let since: u64 = q("since").parse().unwrap_or(0);
            let (text, next) = sh.dm.read_app_log(id, since);
            if since == 0 {
                sh.dm.log(&k.name, &k.account, "dev.logs", id, true);
            }
            Response::json(200, &json!({ "text": text, "next": next, "more": text.len() >= 64 * 1024 }))
        }
        ("POST", "/v1/dev/open") => {
            let id = q("id");
            let tiles = iyakki_agent::store::tilehub::installed(svc, &policy, &k.account);
            if !tiles.iter().any(|t| t.name == id) {
                sh.dm.log(&k.name, &k.account, "dev.open", &format!("refused {id}: no such app for this account"), false);
                return Response::error(404, &format!("{id} is not an app installed for {} (only tile apps open on the screen)", k.account));
            }
            iyakki_agent::devmode::request_open(svc.dir(), id);
            sh.dm.log(&k.name, &k.account, "dev.open", id, true);
            audit("devmode.open", id);
            let msg = if svc.screen.present() { format!("Asked the device to open {id}: it opens on the screen of the person signed in (if they have it).") } else { format!("Queued {id}: no screen is drawing on the device right now; it opens when someone signs in.") };
            Response::json(200, &json!({ "queued": true, "message": msg }))
        }
        ("GET", "/v1/dev/screenshot") if !matches!(q("display"), "" | "0") => {
            sh.dm.log(&k.name, &k.account, "dev.screenshot", &format!("refused: display {}", q("display")), false);
            Response::error(422, "this device draws on one screen (display 0); other displays are not available yet")
        }
        // F-DEV-27 (KI-9564): `?scale=N` (1 to 8) and `?region=X,Y,W,H`: a smaller picture. The UI program is asked to make it small before it
        // crosses to the core (the wish goes through the input queue, the picture is asked under its own name); a UI program that does not know
        // the wish does not answer that name, and the whole picture is then cut and made smaller here.
        ("GET", "/v1/dev/screenshot") if !q("scale").is_empty() || !q("region").is_empty() => {
            let Some((scale, region)) = small_shot(q("scale"), q("region")) else {
                sh.dm.log(&k.name, &k.account, "dev.screenshot", "refused: bad scale or region", false);
                return Response::error(422, "scale: 1 to 8; region: X,Y,W,H in pixels of the screen");
            };
            let wish = iyakki_agent::devmode::input::InputEv::Shot(scale, region);
            let small = match iyakki_agent::devmode::input::push(svc.dir(), std::slice::from_ref(&wish)) {
                Ok(_) => svc.screen.request(iyakki_shared::devmode::SCREEN_SMALL, sh.screenshot_wait.min(SMALL_SHOT_WAIT)),
                Err(e) => Err(e),
            };
            let (made_by, got) = match small {
                Ok(f) => ("the UI program", Ok(f)),
                Err(_) => ("the core", svc.screen.request(SCREEN_USER, sh.screenshot_wait).map(|f| {
                    let (w, h, rgba) = iyakki_shared::devmode::shrink_rgba(f.w, f.h, &f.rgba, scale, region);
                    iyakki_agent::screencap::Frame { w, h, rgba }
                })),
            };
            match got {
                Ok(f) => {
                    let what = format!("{}x{} (1/{scale}, made small by {made_by})", f.w, f.h);
                    sh.dm.log(&k.name, &k.account, "dev.screenshot", &what, true);
                    audit("devmode.screenshot", &what);
                    Response::new(200, "image/png", iyakki_agent::browserjobs::png::encode_rgba(f.w, f.h, &f.rgba))
                }
                Err(e) => {
                    sh.dm.log(&k.name, &k.account, "dev.screenshot", &e, false);
                    Response::error(503, &e)
                }
            }
        }
        ("GET", "/v1/dev/screenshot") => match svc.screen.request(SCREEN_USER, sh.screenshot_wait) {
            Ok(f) => {
                sh.dm.log(&k.name, &k.account, "dev.screenshot", &format!("{}x{}", f.w, f.h), true);
                audit("devmode.screenshot", &format!("{}x{}", f.w, f.h));
                Response::new(200, "image/png", iyakki_agent::browserjobs::png::encode_rgba(f.w, f.h, &f.rgba))
            }
            Err(e) => {
                sh.dm.log(&k.name, &k.account, "dev.screenshot", &e, false);
                Response::error(503, &e)
            }
        },
        _ => Response::error(404, "not found"),
    }
}

/// F-DEV-27: how long the UI program is given to hand over a picture it made small itself, before the whole picture is asked for.
const SMALL_SHOT_WAIT: Duration = Duration::from_secs(3);

/// F-DEV-27: the scale (empty: 1) and the region (empty: the whole screen) of a smaller picture; `None` when either is not what it must be.
fn small_shot(scale: &str, region: &str) -> Option<(u8, [i32; 4])> {
    let scale = if scale.is_empty() { 1 } else { scale.parse::<u8>().ok().filter(|n| (1..=iyakki_agent::devmode::input::MAX_SHOT_SCALE).contains(n))? };
    let region = if region.is_empty() {
        [0; 4]
    } else {
        let v: Vec<i32> = region.split(',').map(|t| t.trim().parse::<i32>().ok().filter(|n| (0..=iyakki_agent::devmode::input::MAX_COORD).contains(n))).collect::<Option<Vec<_>>>()?;
        match v.as_slice() {
            [x, y, w, h] if *w > 0 && *h > 0 => [*x, *y, *w, *h],
            _ => return None,
        }
    };
    Some((scale, region))
}

// -------------------------------------------------------------------------------------------- on and off with developer mode

/// Keep the listener in step with developer mode: started (on its port, all addresses) while it is on, stopped when it goes off.
/// Checks every two seconds; the certificate is the web front end's (`<data>/tls`), made the first time.
pub fn watch(env: ShellEnv, tls_dir: PathBuf) -> std::io::Result<std::thread::JoinHandle<()>> {
    std::thread::Builder::new().name("iyakki-dev-watch".into()).spawn(move || {
        let dm = DevMode::open(env.services.dir());
        let mut running: Option<(DevServer, u16)> = None;
        let mut last_error = String::new();
        let mut last_fw_error = String::new();
        let mut last_fleet_fw_error = String::new();
        dm.fw_start_reset();
        dm.note_boot();
        let mut clock_mark = (std::time::Instant::now(), dm.now());
        // ssh for an OS DEV computer comes back after a restart while developer mode and the pairing exist (D-OSDEV-NO-CARDS-1211)
        dm.ssh_resume();
        let mut sweep = iyakki_agent::devmode::kubeappr::SweepTimer::default();
        loop {
            // a wall clock that moved against the monotonic one (suspend, a time server): every timer follows it, so say so
            let (mono, wall) = (clock_mark.0.elapsed().as_secs() as i64, dm.now() - clock_mark.1);
            dm.note_clock_step(wall - mono);
            clock_mark = (std::time::Instant::now(), dm.now());
            let on = dm.is_on();
            // a deletion of a developer namespace that the person approved on the device runs by itself (F-K8S-35); it is not tied to
            // developer mode being on, because the approval is the person's own
            // read-only shares of volume folders: they are looked at again while any runs (a writer pod, a deleted claim or namespace ends them)
            let vol = iyakki_agent::sharevol::existing(env.services.dir()).filter(|v| v.any_running());
            if dm.kube_sweep_due() > 0 || vol.is_some() {
                let svc_arc = iyakki_agent::services::Services::from_handle(&env.services);
                let kube = iyakki_agent::devmode::kube::SvcKube(&svc_arc);
                let runner = iyakki_agent::devmode::kubereal::KubectlRunner { k: &kube, tmp: dm.dir().join("kube-tmp") };
                let swept = dm.kube_sweep_tick(&mut sweep, &runner, &|a, d| env.audit.record("system", a, d));
                if let Some(v) = vol {
                    if swept {
                        v.recheck_now();
                    }
                    for line in v.tick(&dm, &runner) {
                        env.audit.record("system", "devmode.kube.share", &format!("switched off: {line}"));
                    }
                }
            }
            crate::devfw::tick(&dm, &iyakki_fw::service::Handle::Global, &|a, d| env.audit.record("system", a, d), &mut last_fw_error);
            // the fleet channel's port (KI-5991): open for the local network while this computer is in a fleet
            let fleet_hub = iyakki_agent::fleet_hub::Hub::open_if_present(env.services.dir());
            crate::fleetfw::tick(fleet_hub.as_deref(), &iyakki_fw::service::Handle::Global, &|a, d| env.audit.record("system", a, d), &mut last_fleet_fw_error);
            let port = dm.state().port();
            if running.as_ref().is_some_and(|(_, p)| !on || *p != port) {
                running = None;
                log::info!("developer mode: listener stopped");
                dm.note_listener(false, if !on { "developer mode is off (switched off by hand, by its timer, or not on yet)" } else { "the port was changed" });
            }
            if on && running.is_none() {
                match start_on(&env, &tls_dir, port) {
                    Ok(s) => {
                        log::info!("developer mode: listening on {} (certificate {})", s.local_addr(), s.fingerprint());
                        last_error.clear();
                        dm.note_listener(true, &format!("listening on port {port}: developer mode is on"));
                        running = Some((s, port));
                    }
                    Err(e) if e != last_error => {
                        log::error!("developer mode: {e}");
                        dm.log("system", "", "devmode.listen", &e, false);
                        last_error = e;
                    }
                    Err(_) => {}
                }
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    })
}

fn start_on(env: &ShellEnv, tls_dir: &Path, port: u16) -> Result<DevServer, String> {
    let host = std::fs::read_to_string("/etc/hostname").map(|s| s.trim().to_string()).unwrap_or_default();
    let names: Vec<String> = [host].into_iter().filter(|h| !h.is_empty()).collect();
    let id = crate::tls::identity(tls_dir, &names)?;
    DevServer::start(env.share(), &format!("0.0.0.0:{port}"), &id).map_err(|e| format!("cannot listen on port {port}: {e}"))
}

/// The fingerprint computers will see (for the pairing screen), making the certificate if there is none yet.
pub fn fingerprint(tls_dir: &Path) -> Result<String, String> {
    crate::tls::identity(tls_dir, &[]).map(|i| i.fingerprint)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ki121_a_poisoned_account_lock_does_not_refuse_a_paired_computer() {
        let d = std::env::temp_dir().join(format!("iyakki-ki121-actor-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let mut store = iyakki_accounts::UserStore::open(&d.join("users.json")).unwrap();
        store.create_first_admin("root", "rootpass12").unwrap();
        let store = std::sync::Arc::new(std::sync::Mutex::new(store));
        let s2 = store.clone();
        let _ = std::thread::spawn(move || {
            let _g = s2.lock().unwrap();
            panic!("a thread dies while it holds the account lock");
        })
        .join();
        assert!(store.is_poisoned());
        let users = iyakki_accounts::UsersRef::of_store(&store);
        let (_, _, role) = actor_in(&users, "root").expect("the lock is taken although it is poisoned");
        assert_eq!(role, "admin");
        assert!(actor_in(&users, "nobody").unwrap_err().contains("no longer exists"), "and the answer is the real one, not `busy`");
        let _ = std::fs::remove_dir_all(&d);
    }
}
