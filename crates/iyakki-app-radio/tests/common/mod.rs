//! The older tile's port over the in-memory player the SDK app is given, so one fake feeds both tiles (shared by the parity and picture tests).
#![allow(dead_code)]

use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

use iyakki_tile_api::radio::{Language, RadioPort as OldPort, SearchAnswer, SoundGate};
use iyakki_ui_sdk::radio::{CertProblem, Holder, MemRadio, RadioPort, RadioState, Station, BANDS};

/// The older tile's port, over the same in-memory player the SDK app is given, so one fake feeds both.
pub struct OldOverMem {
    mem: MemRadio,
    langs: &'static [Language],
}

impl OldOverMem {
    pub fn new(mem: &MemRadio) -> OldOverMem {
        let mut m = mem.clone();
        let langs: Vec<Language> = m
            .languages()
            .into_iter()
            .map(|l| {
                let stations: Vec<(&'static str, &'static str)> = l.stations.iter().map(|(n, u)| (&*Box::leak(n.clone().into_boxed_str()), &*Box::leak(u.clone().into_boxed_str()))).collect();
                Language { name: Box::leak(l.name.into_boxed_str()), stations: Box::leak(stations.into_boxed_slice()) }
            })
            .collect();
        OldOverMem { mem: mem.clone(), langs: Box::leak(langs.into_boxed_slice()) }
    }
    fn m(&self) -> MemRadio {
        self.mem.clone()
    }
}

struct Gate(MemRadio);

impl SoundGate for Gate {
    fn conflict(&self) -> Option<Holder> {
        self.0.clone().holder()
    }
    fn stop(&self, holder: &Holder, wait_secs: u64) -> Receiver<Result<String, String>> {
        let mut m = self.0.clone();
        m.stop_holder(holder, wait_secs);
        let (tx, rx) = channel();
        let _ = tx.send(m.stop_answer().unwrap_or_else(|| Err("no answer".into())));
        rx
    }
}

impl OldPort for OldOverMem {
    fn state(&self) -> RadioState {
        self.m().state()
    }
    fn is_active(&self) -> bool {
        self.m().is_active()
    }
    fn is_paused(&self) -> bool {
        self.m().is_paused()
    }
    fn cert_problem(&self) -> Option<CertProblem> {
        self.m().cert_problem()
    }
    fn volume(&self) -> u8 {
        self.m().volume()
    }
    fn set_volume(&self, v: u8) {
        self.m().set_volume(v)
    }
    fn levels(&self) -> [f32; BANDS] {
        self.m().levels()
    }
    fn resume(&self) -> bool {
        self.m().resume()
    }
    fn pause(&self) -> bool {
        self.m().pause()
    }
    fn stop(&self) {
        self.m().stop()
    }
    fn play(&self, station: &Station) {
        self.m().play(station)
    }
    fn allows_host(&self, host: &str) -> bool {
        self.m().allows_host(host)
    }
    fn mine(&self) -> Vec<Station> {
        self.m().mine()
    }
    fn add(&self, name: &str, url: &str) -> Result<Station, String> {
        self.m().add(name, url)
    }
    fn remove(&self, name: &str) -> Result<(), String> {
        self.m().remove(name)
    }
    fn trust(&self, base: &Station, problem: &CertProblem) -> Result<Station, String> {
        self.m().trust(base, problem)
    }
    fn forget_trust(&self, name: &str) -> Result<Station, String> {
        self.m().forget_trust(name)
    }
    fn search(&self, _words: &str) -> Receiver<SearchAnswer> {
        let (_tx, rx) = channel();
        rx
    }
    fn addon_installed(&self) -> bool {
        self.m().addon_installed()
    }
    fn audit(&self, action: &str, subject: &str) {
        self.m().audit(action, subject)
    }
    fn sound(&self) -> Arc<dyn SoundGate> {
        Arc::new(Gate(self.mem.clone()))
    }
    fn languages(&self) -> &'static [Language] {
        self.langs
    }
    fn url_needs_addon(&self, url: &str) -> bool {
        self.m().url_needs_addon(url)
    }
    fn failure_needs_addon(&self, why: &str) -> bool {
        self.m().failure_needs_addon(why)
    }
}

