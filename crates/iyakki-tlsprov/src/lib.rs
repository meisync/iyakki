//! The one TLS crypto provider of every IYAKKI Rust endpoint (F-PQ-01), the per-endpoint switch for the post-quantum offer (F-PQ-03) and the names-only
//! record of the negotiated key exchange group (F-PQ-04). Plan: docs/development/POST-QUANTUM-PLAN.md, decisions D-PQ-1, D-PQ-2 and D-PQ-4.
//!
//! * [`provider`] is rustls on aws-lc-rs: its first key exchange group is the hybrid X25519MLKEM768 and the classical groups stay, so a peer without the
//!   hybrid still connects (the client offers, the server decides). [`provider_for`] does the same for a named endpoint and leaves the hybrid out when the
//!   person switched the offer off for that endpoint ([`set_hybrid`], default on).
//! * [`note_server`] and [`note_client`] read the negotiated group of a finished connection, count it per endpoint and hand one line of names to the
//!   audit sink. A line holds the endpoint name, the group name and yes/no only: never an address, a certificate, a key or a peer name. A server whose
//!   client offered the hybrid but ended on another group adds `downgrade=yes` ([`probed_resolver`] sees what the client offered).
//! * To remove: switch the crates back to `rustls::crypto::ring::default_provider()` and delete this crate.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, OnceLock};

use rustls::crypto::CryptoProvider;
use rustls::server::{ClientHello, ResolvesServerCert};
use rustls::sign::CertifiedKey;
use rustls::{ClientConnection, ConfigBuilder, NamedGroup, ServerConfig, ServerConnection, WantsVerifier};

/// The hybrid group name as a string (the one name the Settings line and the audit compare with).
pub const HYBRID: &str = "X25519MLKEM768";

/// The provider every endpoint uses: aws-lc-rs, hybrid first, classical groups kept as the fallback.
pub fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::aws_lc_rs::default_provider())
}

/// The same provider without any ML-KEM hybrid group (an endpoint the person switched off, and the tests' "peer without the hybrid").
pub fn classical_provider() -> Arc<CryptoProvider> {
    let mut p = rustls::crypto::aws_lc_rs::default_provider();
    p.kx_groups.retain(|g| !is_hybrid(g.name()));
    Arc::new(p)
}

fn is_hybrid(g: NamedGroup) -> bool {
    format!("{g:?}").contains("MLKEM")
}

/// The provider of a named endpoint: [`provider`] while its offer is on (the default), [`classical_provider`] after [`set_hybrid`]`(endpoint, false)`.
pub fn provider_for(endpoint: &str) -> Arc<CryptoProvider> {
    if hybrid_on(endpoint) {
        provider()
    } else {
        classical_provider()
    }
}

/// Make the shared provider the process default of rustls (once; later calls and a default set by someone else are left alone). For the code that does not
/// take a provider itself: the ureq agents of the proxy read the process default, and `ClientConfig::builder()` would otherwise stop with two providers
/// compiled in. The per-endpoint switch does not reach a process default (it is the provider with the hybrid).
pub fn install_default() {
    let _ = provider().as_ref().clone().install_default();
}

/// A server configuration builder on the provider of the endpoint, protocol versions already chosen (TLS 1.3 and 1.2).
pub fn server_config_builder(endpoint: &str) -> ConfigBuilder<ServerConfig, WantsVerifier> {
    ServerConfig::builder_with_provider(provider_for(endpoint)).with_safe_default_protocol_versions().expect("the safe default versions fit every provider")
}

// ------------------------------------------------------------------------------------------------------------------------------ the record

#[derive(Default, Clone)]
struct Ep {
    off: bool,
    accepted: u64,
    hybrid: u64,
    classical: u64,
    downgrades: u64,
    last_group: Option<String>,
}

/// What the status shows for one endpoint (names and counters only).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EndpointStat {
    pub endpoint: String,
    /// The endpoint offers the hybrid (the switch is on).
    pub hybrid_offer: bool,
    pub accepted: u64,
    pub hybrid: u64,
    pub classical: u64,
    /// Connections whose client offered the hybrid and that ended on another group.
    pub downgrades: u64,
    pub last_group: Option<String>,
}

type Sink = Box<dyn Fn(&str) + Send + Sync>;

fn table() -> &'static Mutex<BTreeMap<String, Ep>> {
    static T: OnceLock<Mutex<BTreeMap<String, Ep>>> = OnceLock::new();
    T.get_or_init(|| Mutex::new(BTreeMap::new()))
}

fn sink() -> &'static Mutex<Option<Sink>> {
    static S: OnceLock<Mutex<Option<Sink>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(None))
}

/// List an endpoint in the status before its first connection (name only; the offer stays on).
pub fn register_endpoint(endpoint: &str) {
    table().lock().unwrap().entry(endpoint.to_string()).or_default();
}

/// Turn the hybrid offer of one endpoint on or off. Takes effect for configurations built after the call.
pub fn set_hybrid(endpoint: &str, on: bool) {
    table().lock().unwrap().entry(endpoint.to_string()).or_default().off = !on;
}

/// Does the endpoint offer the hybrid? (An endpoint nobody switched is on.)
pub fn hybrid_on(endpoint: &str) -> bool {
    !table().lock().unwrap().get(endpoint).is_some_and(|e| e.off)
}

/// The status of one endpoint, if it is known.
pub fn stat(endpoint: &str) -> Option<EndpointStat> {
    table().lock().unwrap().get(endpoint).map(|e| to_stat(endpoint, e))
}

/// The status of every known endpoint, sorted by name.
pub fn stats() -> Vec<EndpointStat> {
    table().lock().unwrap().iter().map(|(n, e)| to_stat(n, e)).collect()
}

fn to_stat(name: &str, e: &Ep) -> EndpointStat {
    EndpointStat { endpoint: name.to_string(), hybrid_offer: !e.off, accepted: e.accepted, hybrid: e.hybrid, classical: e.classical, downgrades: e.downgrades, last_group: e.last_group.clone() }
}

/// Where each record line goes (the core sets one that writes an audit line). One sink; a new one replaces the old.
pub fn set_audit_sink(f: Sink) {
    *sink().lock().unwrap() = Some(f);
}

/// Remove the sink (tests).
pub fn clear_audit_sink() {
    *sink().lock().unwrap() = None;
}

fn record(endpoint: &str, group: Option<NamedGroup>, offered_hybrid: Option<bool>, audit: bool) -> String {
    let name = group.map(|g| format!("{g:?}")).unwrap_or_else(|| "none".to_string());
    let hybrid = group.is_some_and(is_hybrid);
    let down = offered_hybrid == Some(true) && !hybrid;
    {
        let mut t = table().lock().unwrap();
        let e = t.entry(endpoint.to_string()).or_default();
        e.accepted += 1;
        if hybrid {
            e.hybrid += 1;
        } else {
            e.classical += 1;
        }
        if down {
            e.downgrades += 1;
        }
        e.last_group = Some(name.clone());
    }
    let mut line = format!("tls.group endpoint={endpoint} group={name} hybrid={}", if hybrid { "yes" } else { "no" });
    if down {
        line.push_str(" downgrade=yes");
    }
    if audit {
        if let Some(f) = sink().lock().unwrap().as_ref() {
            f(&line);
        }
    }
    line
}

thread_local! {
    /// What the last ClientHello this thread resolved offered: Some(true) when the hybrid was among the groups. Read and cleared by [`note_server`].
    static OFFERED: Cell<Option<bool>> = const { Cell::new(None) };
}

/// A certificate resolver that remembers, per thread, whether the client's hello offered the hybrid, then asks the inner resolver. Wrap the
/// configuration's resolver with it where the endpoint calls [`note_server`] on the same thread that ran the handshake.
pub fn probed_resolver(inner: Arc<dyn ResolvesServerCert>) -> Arc<dyn ResolvesServerCert> {
    Arc::new(Probe(inner))
}

#[derive(Debug)]
struct Probe(Arc<dyn ResolvesServerCert>);

impl ResolvesServerCert for Probe {
    fn resolve(&self, hello: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        OFFERED.with(|c| c.set(hello.named_groups().map(|gs| gs.iter().any(|g| is_hybrid(*g)))));
        self.0.resolve(hello)
    }
    fn only_raw_public_keys(&self) -> bool {
        self.0.only_raw_public_keys()
    }
}

/// Record a finished server-side connection of `endpoint`; returns the line it wrote (also given to the sink).
pub fn note_server(endpoint: &str, conn: &ServerConnection) -> String {
    let offered = OFFERED.with(|c| c.take());
    record(endpoint, conn.negotiated_key_exchange_group().map(|g| g.name()), offered, true)
}

/// Record a finished client-side connection of `endpoint`: counted, never an audit line (a client polls often) and never a downgrade (it does not see what the server could have done).
pub fn note_client(endpoint: &str, conn: &ClientConnection) -> String {
    record(endpoint, conn.negotiated_key_exchange_group().map(|g| g.name()), None, false)
}

/// Helpers for the tests of every crate that moved to this provider: a whole TLS handshake in memory (no socket, no thread) and a client that trusts one
/// pinned certificate. Not used by a product path; costs a few hundred bytes.
pub mod testing {
    use super::*;
    use rustls::pki_types::{CertificateDer, ServerName};
    use rustls::{ClientConfig, RootCertStore};

    /// A client configuration on `provider` that trusts exactly the certificate `cert`.
    pub fn pinned_client(provider: Arc<CryptoProvider>, cert: CertificateDer<'static>) -> Arc<ClientConfig> {
        let mut roots = RootCertStore::empty();
        roots.add(cert).expect("a certificate the pin store accepts");
        Arc::new(ClientConfig::builder_with_provider(provider).with_safe_default_protocol_versions().expect("versions").with_root_certificates(roots).with_no_client_auth())
    }

    /// Run a whole handshake for the server name `name` in memory and return both ends (panics when it does not finish).
    pub fn handshake(server: Arc<ServerConfig>, client: Arc<ClientConfig>, name: &'static str) -> (ClientConnection, ServerConnection) {
        let mut c = ClientConnection::new(client, ServerName::try_from(name).expect("a server name")).expect("client connection");
        let mut s = ServerConnection::new(server).expect("server connection");
        for _ in 0..20 {
            let mut buf = Vec::new();
            while c.wants_write() {
                c.write_tls(&mut buf).expect("client writes");
            }
            if !buf.is_empty() {
                s.read_tls(&mut &buf[..]).expect("server reads");
                s.process_new_packets().expect("server handshake");
            }
            let mut buf = Vec::new();
            while s.wants_write() {
                s.write_tls(&mut buf).expect("server writes");
            }
            if !buf.is_empty() {
                c.read_tls(&mut &buf[..]).expect("client reads");
                c.process_new_packets().expect("client handshake");
            }
            if !c.is_handshaking() && !s.is_handshaking() {
                break;
            }
        }
        assert!(!c.is_handshaking() && !s.is_handshaking(), "the handshake did not finish");
        (c, s)
    }
}

#[cfg(test)]
mod tests;
