//! What the frame (mode 1) asks of this machine: the administrator's list of allowed private hosts, the audit log, the clock and the resolver.

use std::net::{IpAddr, ToSocketAddrs};
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use iyakki_remoteframe::{AllowedHosts, FrameEnv};

pub struct CoreFrameEnv {
    hosts: AllowedHosts,
    audit: Arc<dyn iyakki_agent_api::AuditApi>,
    start: Instant,
}

impl CoreFrameEnv {
    pub fn new(dir: &Path, audit: Arc<dyn iyakki_agent_api::AuditApi>) -> CoreFrameEnv {
        CoreFrameEnv { hosts: AllowedHosts::new(dir), audit, start: Instant::now() }
    }
}

impl FrameEnv for CoreFrameEnv {
    fn host_allowed(&self, host: &str) -> bool {
        self.hosts.contains(host)
    }

    fn resolve(&self, host: &str) -> Vec<IpAddr> {
        (host, 0u16).to_socket_addrs().map(|a| a.map(|s| s.ip()).collect()).unwrap_or_default()
    }

    fn audit(&self, who: &str, action: &str, detail: &str) {
        self.audit.record(who, action, detail);
    }

    fn now_ms(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }
}
