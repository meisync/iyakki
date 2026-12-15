//! Fakes of the phone facet (`iyakki-core-api::phone`): [`FakePhone`] is a phone in memory (an inbox, an outbox, calls, a phone book, paired phones),
//! [`FakeClock`] moves only when told, [`MemAudit`] keeps the audit lines, [`MemAllowedStore`] keeps the list and the flow approvals per person.
//! Nothing here touches Bluetooth. NOT a model of a real phone: a real one asks the person for its own permissions the first time.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use iyakki_core_api::phone::*;

fn lk<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Default)]
pub struct FakeClock(AtomicU64);

impl FakeClock {
    pub fn advance(&self, secs: u64) {
        self.0.fetch_add(secs, Ordering::SeqCst);
    }
}

impl PhoneClock for FakeClock {
    fn now_secs(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }
}

#[derive(Default)]
pub struct MemAudit(Mutex<Vec<String>>);

impl MemAudit {
    pub fn lines(&self) -> Vec<String> {
        lk(&self.0).clone()
    }
}

impl PhoneAudit for MemAudit {
    fn line(&self, text: &str) {
        lk(&self.0).push(text.to_string());
    }
}

#[derive(Default)]
pub struct MemAllowedStore {
    broken: AtomicBool,
    lists: Mutex<Vec<(String, Vec<AllowedNumber>)>>,
    flows: Mutex<Vec<(String, Vec<FlowPhoneApproval>)>>,
}

impl MemAllowedStore {
    /// Make every checked read fail the way a damaged file does (tests).
    pub fn break_reads(&self, on: bool) {
        self.broken.store(on, Ordering::SeqCst);
    }
}

impl AllowedStore for MemAllowedStore {
    fn load_checked(&self, user: &str) -> Result<Vec<AllowedNumber>, String> {
        if self.broken.load(Ordering::SeqCst) {
            return Err("your list of numbers cannot be read (the file is damaged)".into());
        }
        Ok(self.load(user))
    }
    fn load_flows_checked(&self, user: &str) -> Result<Vec<FlowPhoneApproval>, String> {
        if self.broken.load(Ordering::SeqCst) {
            return Err("your flow approvals cannot be read (the file is damaged)".into());
        }
        Ok(self.load_flows(user))
    }
    fn load(&self, user: &str) -> Vec<AllowedNumber> {
        lk(&self.lists).iter().find(|(u, _)| u == user).map(|(_, l)| l.clone()).unwrap_or_default()
    }
    fn save(&self, user: &str, list: &[AllowedNumber]) -> Result<(), String> {
        let mut g = lk(&self.lists);
        g.retain(|(u, _)| u != user);
        g.push((user.to_string(), list.to_vec()));
        Ok(())
    }
    fn load_flows(&self, user: &str) -> Vec<FlowPhoneApproval> {
        lk(&self.flows).iter().find(|(u, _)| u == user).map(|(_, l)| l.clone()).unwrap_or_default()
    }
    fn save_flows(&self, user: &str, list: &[FlowPhoneApproval]) -> Result<(), String> {
        let mut g = lk(&self.flows);
        g.retain(|(u, _)| u != user);
        g.push((user.to_string(), list.to_vec()));
        Ok(())
    }
}

pub struct FakePhone {
    paired: Mutex<Vec<String>>,
    chosen: Mutex<Option<String>>,
    connected: AtomicBool,
    messages_ok: AtomicBool,
    inbox: Mutex<Vec<Message>>,
    outbox: Mutex<Vec<(String, String)>>,
    dialled: Mutex<Vec<String>>,
    calls: Mutex<Vec<CallInfo>>,
    contacts: Mutex<Vec<PhoneContact>>,
}

impl Default for FakePhone {
    fn default() -> Self {
        FakePhone::new()
    }
}

impl FakePhone {
    /// No phone paired or chosen.
    pub fn new() -> FakePhone {
        FakePhone {
            paired: Mutex::new(Vec::new()),
            chosen: Mutex::new(None),
            connected: AtomicBool::new(true),
            messages_ok: AtomicBool::new(true),
            inbox: Mutex::new(Vec::new()),
            outbox: Mutex::new(Vec::new()),
            dialled: Mutex::new(Vec::new()),
            calls: Mutex::new(Vec::new()),
            contacts: Mutex::new(Vec::new()),
        }
    }
    /// One paired phone, chosen and connected.
    pub fn with_phone(name: &str) -> FakePhone {
        let p = FakePhone::new();
        p.pair(name);
        *lk(&p.chosen) = Some(name.to_string());
        p
    }
    /// An iPhone shares no messages with a computer.
    pub fn without_messages(self) -> FakePhone {
        self.messages_ok.store(false, Ordering::SeqCst);
        self
    }
    pub fn pair(&self, name: &str) {
        lk(&self.paired).push(name.to_string());
    }
    pub fn disconnect(&self) {
        self.connected.store(false, Ordering::SeqCst);
    }
    pub fn reconnect(&self) {
        self.connected.store(true, Ordering::SeqCst);
    }
    pub fn receive(&self, number: &str, text: &str, mms: bool) {
        let mut i = lk(&self.inbox);
        let id = format!("{:04x}", i.len() + 1);
        i.push(Message { id, number: number.into(), name: String::new(), text: text.into(), when: "20261209T100000".into(), incoming: true, mms, read: false });
    }
    pub fn ring(&self, number: &str) {
        lk(&self.calls).push(CallInfo { number: number.into(), name: String::new(), incoming: true, state: "incoming".into() });
    }
    pub fn add_contact(&self, name: &str, number: &str) {
        lk(&self.contacts).push(PhoneContact { name: name.into(), numbers: vec![number.into()] });
    }
    pub fn outbox(&self) -> Vec<(String, String)> {
        lk(&self.outbox).clone()
    }
    pub fn dialled(&self) -> Vec<String> {
        lk(&self.dialled).clone()
    }
}

impl PhoneLink for FakePhone {
    fn phones(&self) -> Vec<String> {
        lk(&self.paired).clone()
    }
    fn chosen(&self) -> Option<String> {
        lk(&self.chosen).clone()
    }
    fn choose(&self, name: &str) -> Result<String, String> {
        let found = lk(&self.paired).iter().find(|p| p.eq_ignore_ascii_case(name.trim())).cloned();
        let f = found.ok_or_else(|| format!("{} is not a paired phone", name.trim()))?;
        *lk(&self.chosen) = Some(f.clone());
        Ok(f)
    }
    fn connected(&self) -> bool {
        self.connected.load(Ordering::SeqCst)
    }
    fn messages_supported(&self) -> bool {
        self.messages_ok.load(Ordering::SeqCst)
    }
    fn messages(&self, max: usize) -> Result<Vec<Message>, String> {
        Ok(lk(&self.inbox).iter().rev().take(max).cloned().collect())
    }
    fn send_sms(&self, to: &str, text: &str) -> Result<(), String> {
        lk(&self.outbox).push((to.to_string(), text.to_string()));
        Ok(())
    }
    fn dial(&self, to: &str) -> Result<(), String> {
        lk(&self.dialled).push(to.to_string());
        lk(&self.calls).push(CallInfo { number: to.into(), name: String::new(), incoming: false, state: "dialling".into() });
        Ok(())
    }
    fn answer(&self) -> Result<(), String> {
        let mut c = lk(&self.calls);
        let call = c.iter_mut().find(|x| x.state == "incoming").ok_or("no call is ringing")?;
        call.state = "in a call".into();
        Ok(())
    }
    fn hangup(&self) -> Result<(), String> {
        lk(&self.calls).clear();
        Ok(())
    }
    fn calls(&self) -> Result<Vec<CallInfo>, String> {
        Ok(lk(&self.calls).clone())
    }
    fn contacts(&self) -> Result<Vec<PhoneContact>, String> {
        Ok(lk(&self.contacts).clone())
    }
}

/// What `FakeCore::phone()` serves: a guarded fake phone for the person `tester`, with its parts open to the test.
pub struct FakePhoneFacet {
    pub link: Arc<FakePhone>,
    pub clock: Arc<FakeClock>,
    pub audit: Arc<MemAudit>,
    pub store: Arc<MemAllowedStore>,
    pub guard: GuardedPhone<Arc<FakePhone>>,
}

impl Default for FakePhoneFacet {
    fn default() -> Self {
        let link = Arc::new(FakePhone::with_phone("Fake phone"));
        let clock = Arc::new(FakeClock::default());
        let audit = Arc::new(MemAudit::default());
        let store = Arc::new(MemAllowedStore::default());
        let guard = GuardedPhone::new("tester", link.clone(), store.clone(), clock.clone(), audit.clone());
        FakePhoneFacet { link, clock, audit, store, guard }
    }
}

#[cfg(test)]
#[path = "phone_tests.rs"]
mod tests;
