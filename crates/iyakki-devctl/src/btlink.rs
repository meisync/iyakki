//! The link to the one phone of a person (row F-NET-37): looks up the phone's services once and keeps the answer, opens the MAP and PBAP
//! channels when a message or a name is wanted, keeps the HFP service-level connection open, asks it a harmless question every 30 seconds, and
//! connects again after a loss, waiting 2, 4, 8 ... up to 60 seconds between tries. One phone at a time: choosing another drops the first.
//!
//! No clock of its own: time comes from a [`Clock`] (a counter in tests), and nothing sleeps; [`LinkManager::tick`] is called by whoever owns a
//! timer. Every failure is one plain sentence returned to the caller and one line to the audit function (`phone link: ...`). No policy here: the
//! approvals, limits and the allowed numbers are the core facet's.
//!
//! To remove: delete this file, its line in `lib.rs` and the tests.
// SPDX-License-Identifier: Apache-2.0

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};
use std::time::Duration;

use crate::btchan::{check_addr, AtChannel, BtTransport, ObexChannel};
use crate::btsdp::{self, Offer};
use crate::phonewire::{self, HfpClient};

/// How long a service lookup is trusted.
pub const OFFER_TTL_MS: u64 = 600_000;
/// An idle HFP session is asked something after this long.
pub const KEEPALIVE_MS: u64 = 30_000;
pub const RETRY_FIRST_MS: u64 = 2_000;
pub const RETRY_MAX_MS: u64 = 60_000;
/// How long one read waits (real channels).
pub const SDP_WAIT: Duration = Duration::from_secs(8);
pub const OBEX_WAIT: Duration = Duration::from_secs(15);
pub const AT_WAIT: Duration = Duration::from_secs(8);

pub type HfpShared = Arc<Mutex<HfpClient<Box<dyn phonewire::Channel + Send>>>>;
/// Where an audit line goes.
pub type Audit = Arc<dyn Fn(&str) + Send + Sync>;

pub trait Clock: Send + Sync {
    fn now_ms(&self) -> u64;
}

/// Time that moves only when told.
#[derive(Default)]
pub struct ManualClock(AtomicU64);

impl ManualClock {
    pub fn new() -> ManualClock {
        ManualClock::default()
    }
    pub fn set(&self, ms: u64) {
        self.0.store(ms, Ordering::SeqCst);
    }
    pub fn advance(&self, ms: u64) {
        self.0.fetch_add(ms, Ordering::SeqCst);
    }
}

impl Clock for ManualClock {
    fn now_ms(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }
}

/// The real clock: milliseconds since the first call (only differences matter here).
pub struct SysClock(std::time::Instant);

impl SysClock {
    pub fn new() -> SysClock {
        SysClock(std::time::Instant::now())
    }
}

impl Default for SysClock {
    fn default() -> Self {
        SysClock::new()
    }
}

impl Clock for SysClock {
    fn now_ms(&self) -> u64 {
        self.0.elapsed().as_millis() as u64
    }
}

/// The wait before try number `fails` (0 is the first): 2 s, doubling, at most 60 s.
pub fn retry_wait(fails: u32) -> u64 {
    (RETRY_FIRST_MS << fails.min(10)).min(RETRY_MAX_MS)
}

struct Sess {
    client: HfpShared,
    last_ok: u64,
}

#[derive(Default)]
struct State {
    phone: Option<(String, String)>,
    offer: Option<(Offer, u64)>,
    hfp: Option<Sess>,
    /// The HFP link was up once for this phone: keep it up.
    wanted: bool,
    fails: u32,
    next_try: u64,
}

pub struct LinkManager {
    transport: Arc<dyn BtTransport>,
    clock: Arc<dyn Clock>,
    audit: Audit,
    st: Mutex<State>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Is the shared client usable? A client that is busy with a command counts as alive.
fn client_alive(c: &HfpShared) -> bool {
    match c.try_lock() {
        Ok(mut g) => g.alive(),
        Err(TryLockError::WouldBlock) => true,
        Err(TryLockError::Poisoned(p)) => p.into_inner().alive(),
    }
}

impl LinkManager {
    pub fn new(transport: Arc<dyn BtTransport>, clock: Arc<dyn Clock>, audit: Audit) -> LinkManager {
        LinkManager { transport, clock, audit, st: Mutex::new(State::default()) }
    }

    /// A line to the audit function as it is (the diagnostic writes its own).
    pub fn note(&self, line: &str) {
        (self.audit)(line);
    }

    fn say(&self, line: &str) {
        (self.audit)(&format!("phone link: {line}"));
    }

    /// The phone of this person. The same address keeps its session; another one drops everything of the first.
    pub fn select(&self, addr: &str, name: &str) {
        let mut st = lock(&self.st);
        if let Some((a, n)) = st.phone.as_mut() {
            if a.eq_ignore_ascii_case(addr) {
                *n = name.to_string();
                return;
            }
        }
        *st = State { phone: Some((addr.to_string(), name.to_string())), ..State::default() };
    }

    pub fn forget(&self) {
        *lock(&self.st) = State::default();
    }

    pub fn selected(&self) -> Option<String> {
        lock(&self.st).phone.as_ref().map(|(a, _)| a.clone())
    }

    pub fn selected_name(&self) -> Option<String> {
        lock(&self.st).phone.as_ref().map(|(_, n)| n.clone())
    }

    pub fn connected(&self) -> bool {
        let c = lock(&self.st).hfp.as_ref().map(|s| s.client.clone());
        c.is_some_and(|c| client_alive(&c))
    }

    /// False once a lookup showed that the phone offers no message service (an iPhone); true while unknown.
    pub fn messages_supported(&self) -> bool {
        lock(&self.st).offer.as_ref().is_none_or(|(o, _)| o.map_service().is_some())
    }

    fn phone_of(st: &State) -> Result<String, String> {
        st.phone.as_ref().map(|(a, _)| a.clone()).ok_or_else(|| "no phone is chosen".to_string())
    }

    /// What the phone offers, from the kept lookup or a new one.
    fn offer_in(&self, st: &mut State, addr: &str) -> Result<Offer, String> {
        let now = self.clock.now_ms();
        if let Some((o, at)) = &st.offer {
            if now.saturating_sub(*at) < OFFER_TTL_MS {
                return Ok(o.clone());
            }
        }
        check_addr(addr)?;
        let r = self.transport.open_sdp(addr).and_then(|mut c| btsdp::browse(&mut *c, SDP_WAIT));
        match r {
            Ok(o) => {
                st.offer = Some((o.clone(), now));
                Ok(o)
            }
            Err(e) => {
                self.say(&format!("service lookup failed: {e}"));
                Err(e)
            }
        }
    }

    pub fn offer(&self) -> Result<Offer, String> {
        let mut st = lock(&self.st);
        let addr = Self::phone_of(&st)?;
        self.offer_in(&mut st, &addr)
    }

    fn obex(&self, class: &str, pick: impl Fn(&Offer) -> Option<u8>, missing: &str) -> Result<Box<dyn phonewire::Channel + Send>, String> {
        let mut st = lock(&self.st);
        let addr = Self::phone_of(&st)?;
        let offer = self.offer_in(&mut st, &addr)?;
        let Some(ch) = pick(&offer) else {
            self.say(missing);
            return Err(missing.to_string());
        };
        match self.transport.open_rfcomm(&addr, ch) {
            Ok(c) => Ok(Box::new(ObexChannel::new(c, OBEX_WAIT))),
            Err(e) => {
                self.say(&format!("{class} channel failed: {e}"));
                Err(e)
            }
        }
    }

    /// An OBEX channel to the phone's message service, ready for `MapClient::connect`.
    pub fn map_channel(&self) -> Result<Box<dyn phonewire::Channel + Send>, String> {
        self.obex("message access", |o| o.map_service().and_then(|s| s.rfcomm), "this phone does not offer message access (an iPhone does not share messages with a computer)")
    }

    /// An OBEX channel to the phone's phone book, ready for `PbapClient::connect`.
    pub fn pbap_channel(&self) -> Result<Box<dyn phonewire::Channel + Send>, String> {
        self.obex("phone book", |o| o.pbap_service().and_then(|s| s.rfcomm), "this phone does not offer its phone book")
    }

    fn backoff(st: &mut State, now: u64) {
        st.next_try = now + retry_wait(st.fails);
        st.fails = st.fails.saturating_add(1);
    }

    fn connect_hfp(&self, st: &mut State, addr: &str) -> Result<HfpShared, String> {
        let now = self.clock.now_ms();
        // a failed lookup is already in the audit; the later steps say their own
        let offer = match self.offer_in(st, addr) {
            Ok(o) => o,
            Err(e) => {
                Self::backoff(st, now);
                return Err(e);
            }
        };
        let r = (|| {
            let ch = offer.hfp_service().and_then(|s| s.rfcomm).ok_or_else(|| "this phone does not offer hands-free calling".to_string())?;
            let c = self.transport.open_rfcomm(addr, ch)?;
            let mut h = HfpClient::new(Box::new(AtChannel::new(c, AT_WAIT)) as Box<dyn phonewire::Channel + Send>);
            h.handshake()?;
            Ok::<HfpShared, String>(Arc::new(Mutex::new(h)))
        })();
        match r {
            Ok(c) => {
                st.hfp = Some(Sess { client: c.clone(), last_ok: now });
                st.wanted = true;
                st.fails = 0;
                Ok(c)
            }
            Err(e) => {
                self.say(&format!("calls channel failed: {e}"));
                Self::backoff(st, now);
                Err(e)
            }
        }
    }

    /// The open HFP session (made on demand). A session found dead is replaced at once; a failed try is not repeated before its wait is over.
    pub fn hfp(&self) -> Result<HfpShared, String> {
        let mut st = lock(&self.st);
        let addr = Self::phone_of(&st)?;
        let now = self.clock.now_ms();
        if let Some(s) = &mut st.hfp {
            if client_alive(&s.client) {
                s.last_ok = now;
                return Ok(s.client.clone());
            }
            self.say("the link to the phone was lost, connecting again");
            st.hfp = None;
            st.fails = 0;
            st.next_try = now;
        }
        if now < st.next_try {
            let secs = (st.next_try - now).div_ceil(1000);
            return Err(format!("the phone link is down, trying again in {secs} s"));
        }
        self.connect_hfp(&mut st, &addr)
    }

    /// Keep-alive and reconnect: called now and then by whoever has a timer (and before an action). Never blocks longer than one connect.
    pub fn tick(&self) {
        let mut st = lock(&self.st);
        let Ok(addr) = Self::phone_of(&st) else { return };
        let now = self.clock.now_ms();
        let mut lost = false;
        if let Some(s) = &st.hfp {
            if !client_alive(&s.client) {
                lost = true;
            } else if now.saturating_sub(s.last_ok) >= KEEPALIVE_MS {
                let ping = match s.client.try_lock() {
                    Ok(mut g) => Some(g.calls().is_ok()),
                    Err(_) => None,
                };
                match ping {
                    Some(true) => {
                        if let Some(s) = &mut st.hfp {
                            s.last_ok = now;
                        }
                    }
                    Some(false) => lost = true,
                    None => {}
                }
            }
        }
        if lost {
            self.say("the link to the phone was lost");
            st.hfp = None;
            st.fails = 1;
            st.next_try = now + retry_wait(0);
        }
        if st.hfp.is_none() && st.wanted && now >= st.next_try {
            let _ = self.connect_hfp(&mut st, &addr);
        }
    }
}

#[cfg(test)]
#[path = "btlink_tests.rs"]
mod tests;
