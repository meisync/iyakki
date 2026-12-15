//! The real Bluetooth channel to a phone for the core's `phone` facet (row F-NET-37): [`LinkDialer`] is the [`Dialer`] of
//! [`crate::phoneprofile::ProfilePhone`] over [`iyakki_devctl::btlink::LinkManager`] (service lookup, RFCOMM channels for message access and
//! the phone book, one kept hands-free session with keep-alive and reconnect). One dialer is one person's phone link: a person has one chosen
//! phone, and choosing another drops the first.
//!
//! The paired phones come from a [`PairedPhones`] (the real one reads the pairing store of the Bluetooth hub). No policy here: approvals, the
//! hourly limit, the allowed numbers and the audit line of every send or call are in `GuardedPhone`; this layer only adds the link's own failure
//! lines (`phone link: ...`) to the audit it is given.
//!
//! To remove: delete this file, its line in `lib.rs`, and the tests.
// SPDX-License-Identifier: Apache-2.0

use std::sync::Arc;

use iyakki_devctl::btchan::BtTransport;
use iyakki_devctl::btlink::{Audit, Clock, HfpShared, LinkManager};

use crate::phoneprofile::{Chan, Dialer};

/// The phones this computer is paired with: (name, Bluetooth address).
pub trait PairedPhones: Send + Sync {
    fn list(&self) -> Vec<(String, String)>;
}

pub struct LinkDialer {
    paired: Arc<dyn PairedPhones>,
    mgr: LinkManager,
}

impl LinkDialer {
    pub fn new(paired: Arc<dyn PairedPhones>, transport: Arc<dyn BtTransport>, clock: Arc<dyn Clock>, audit: Audit) -> LinkDialer {
        LinkDialer { paired, mgr: LinkManager::new(transport, clock, audit) }
    }

    /// The link manager (the diagnostic and the timer use it).
    pub fn manager(&self) -> &LinkManager {
        &self.mgr
    }

    /// Keep-alive and reconnect; called by a timer.
    pub fn tick(&self) {
        self.mgr.tick();
    }

    /// Makes the named paired phone the one this link serves.
    fn use_phone(&self, phone: &str) -> Result<(), String> {
        let (name, addr) = self.paired.list().into_iter().find(|(n, _)| n.eq_ignore_ascii_case(phone.trim())).ok_or_else(|| format!("{} is not a paired phone", phone.trim()))?;
        self.mgr.select(&addr, &name);
        Ok(())
    }
}

impl Dialer for LinkDialer {
    fn paired(&self) -> Vec<String> {
        self.paired.list().into_iter().map(|(n, _)| n).collect()
    }
    fn connected(&self, phone: &str) -> bool {
        self.use_phone(phone).is_ok() && (self.mgr.connected() || self.mgr.hfp().is_ok())
    }
    fn messages_supported(&self, phone: &str) -> bool {
        self.use_phone(phone).is_err() || self.mgr.messages_supported()
    }
    fn map(&self, phone: &str) -> Result<Chan, String> {
        self.use_phone(phone)?;
        self.mgr.map_channel()
    }
    fn hfp(&self, _: &str) -> Result<Chan, String> {
        Err("the call channel is kept open by the link (use the session)".into())
    }
    fn pbap(&self, phone: &str) -> Result<Chan, String> {
        self.use_phone(phone)?;
        self.mgr.pbap_channel()
    }
    fn hfp_session(&self, phone: &str) -> Result<HfpShared, String> {
        self.use_phone(phone)?;
        self.mgr.hfp()
    }
}

pub use iyakki_devctl::btlink::Audit as LinkAudit;

/// Which paired phone a person means: empty names the only one; otherwise a name (case ignored) or an address. A phone that is not paired is
/// never connected to (the diagnostic opens no socket to a stranger).
pub fn resolve_phone(list: &[(String, String)], wanted: &str) -> Result<(String, String), String> {
    let w = wanted.trim();
    if w.is_empty() {
        return match list {
            [] => Err("no phone is paired with this computer (pair it in Settings -> Bluetooth first)".into()),
            [one] => Ok(one.clone()),
            many => Err(format!("name the phone with --phone (paired phones: {})", many.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>().join(", "))),
        };
    }
    list.iter()
        .find(|(n, a)| n.eq_ignore_ascii_case(w) || a.eq_ignore_ascii_case(w))
        .cloned()
        .ok_or_else(|| format!("{} is not a paired phone (pair it in Settings -> Bluetooth first)", w.chars().filter(|c| !c.is_control()).take(40).collect::<String>()))
}

/// The diagnostic of `iyakki dev phone probe`: a new link (not the chat's), the report lines, then the link is dropped.
#[cfg(target_os = "linux")]
pub fn probe_real(phone: &str, audit: Audit) -> Vec<String> {
    let (name, addr) = match resolve_phone(&HubPaired.list(), phone) {
        Ok(p) => p,
        Err(e) => return vec![e],
    };
    let m = LinkManager::new(Arc::new(iyakki_devctl::rfcomm_sys::RealTransport), Arc::new(iyakki_devctl::btlink::SysClock::new()), audit);
    let r = iyakki_devctl::btprobe::probe(&m, &name, &addr);
    m.forget();
    r.lines
}

#[cfg(not(target_os = "linux"))]
pub fn probe_real(_phone: &str, _audit: Audit) -> Vec<String> {
    vec!["the phone probe needs a Linux computer with Bluetooth".into()]
}

/// The phones of the Bluetooth hub's pairing store (kind "phone").
#[cfg(target_os = "linux")]
pub struct HubPaired;

#[cfg(target_os = "linux")]
impl PairedPhones for HubPaired {
    fn list(&self) -> Vec<(String, String)> {
        use iyakki_devctl::bthid::Devices;
        iyakki_devctl::bthid_sys::RealDevices.list().into_iter().filter(|d| d.kind == "phone").map(|d| (d.title(), d.address)).collect()
    }
}

/// How often the timer asks the link to keep itself up.
#[cfg(target_os = "linux")]
const TICK_SECS: u64 = 15;

/// The real link of one person: the hub's paired phones, real sockets, the real clock, and a timer thread that keeps the hands-free session up
/// (it ends by itself when the dialer is dropped). Not run in unit tests (they use [`LinkDialer::new`] with the fake channels).
#[cfg(target_os = "linux")]
pub fn real_dialer(audit: Audit) -> Arc<LinkDialer> {
    let d = Arc::new(LinkDialer::new(Arc::new(HubPaired), Arc::new(iyakki_devctl::rfcomm_sys::RealTransport), Arc::new(iyakki_devctl::btlink::SysClock::new()), audit));
    let weak = Arc::downgrade(&d);
    std::thread::Builder::new()
        .name("phone-link".into())
        .spawn(move || {
            while let Some(d) = weak.upgrade() {
                d.tick();
                drop(d);
                std::thread::sleep(std::time::Duration::from_secs(TICK_SECS));
            }
        })
        .ok();
    d
}

#[cfg(test)]
#[path = "phonelink_tests.rs"]
mod tests;
