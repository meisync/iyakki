//! NET SCAN on the UI SDK, the shell's side: the Net scan app's `ScanPort` over the core's permission-checked scanner, the account's host policy, the
//! new-device watch, the settings writes that add a found model server, the copy slot and the audit log. The app is the crate `iyakki-app-scan`; the tile
//! that carries it is `sdk_apps::NetScanTile`, the person's choice under the id `scan` (like EDIT, CLI, CALENDAR and RADIO). The older screen (`scan.rs`
//! over `iyakki-tile-scan`) stays the default until the two are the same (docs/development/SDK-MIGRATION-REMOTEFILES-SCAN-NOTES.md).
//! Every call goes through the old adapter's own bridge (`scan_port::Bridge` over `CxPort`), so the two screens scan, check the host policy, feed the
//! device watch and add a model server the same way; what this file adds is the start and the answers of a scan as plain calls (`scan_start`,
//! `scan_poll`, `scan_stop`) in place of the channel the older port hands out.

use core::net::Ipv4Addr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use iyakki_tile_api::scan::{self as t, DevWatch, ScanFeed, ScanOpts, ScanPort as TilePort};
use iyakki_ui_sdk::scan::{Device, Event, Neighbor, ScanPort, Service, Subnet};

use super::scan_port::{Bridge, CxPort};
use super::AppCx;

/// The network of the signed-in person. The `AppCx` is a clone of the shell's: the port reads the session's person and policy from it on every call.
pub struct CoreScanPort {
    cx: AppCx,
    feed: Option<Box<dyn ScanFeed>>,
    cancel: Arc<AtomicBool>,
}

impl CoreScanPort {
    pub fn new(cx: &AppCx) -> CoreScanPort {
        CoreScanPort { cx: cx.clone(), feed: None, cancel: Arc::new(AtomicBool::new(false)) }
    }

    /// The old adapter's port for this person, for one call.
    fn with<T>(&self, f: impl FnOnce(&dyn TilePort) -> T) -> T {
        let p = CxPort(&self.cx);
        f(&Bridge(&p))
    }

    fn watch(&self) -> Arc<dyn DevWatch> {
        self.with(|b| b.devwatch())
    }
}

impl ScanPort for CoreScanPort {
    fn subnets(&mut self) -> Vec<Subnet> {
        self.with(|b| b.subnets())
    }
    fn hosts_of(&mut self, s: &Subnet) -> Vec<Ipv4Addr> {
        self.with(|b| b.hosts_of(s))
    }
    fn parse_targets(&mut self, text: &str) -> Result<Vec<Ipv4Addr>, String> {
        self.with(|b| b.parse_targets(text))
    }
    fn scan_start(&mut self, targets: Vec<Ipv4Addr>, ports: Option<Vec<u16>>) -> Result<(), String> {
        let cancel = Arc::new(AtomicBool::new(false));
        let feed = self.with(|b| b.start_scan(targets, ScanOpts { ports }, cancel.clone()))?;
        self.cancel = cancel;
        self.feed = Some(feed);
        Ok(())
    }
    fn scan_poll(&mut self) -> Vec<Event> {
        let mut out = Vec::new();
        if let Some(feed) = self.feed.as_mut() {
            while let Some(e) = feed.next() {
                let done = matches!(e, t::Event::Finished { .. });
                out.push(e);
                if done {
                    self.feed = None;
                    break;
                }
            }
        }
        out
    }
    fn scan_stop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
    fn allows_host(&mut self, ip: &str) -> bool {
        self.with(|b| b.allows_host(ip))
    }
    fn admin(&mut self) -> bool {
        self.with(|b| b.admin())
    }
    fn audit(&mut self, action: &str, subject: &str) {
        self.with(|b| b.audit(action, subject))
    }
    fn add_model_server(&mut self, ip: Ipv4Addr, svc: &Service, id: &str, address: &str, model: &str, key: &str) -> Result<String, String> {
        self.with(|b| b.add_model_server(ip, svc, id, address, model, key))
    }
    fn now(&mut self) -> i64 {
        self.with(|b| b.now())
    }
    fn copy_text(&mut self, text: &str) {
        crate::ui::clipboard::copy(text);
    }
    fn watching(&mut self) -> bool {
        self.watch().enabled()
    }
    fn set_watching(&mut self, on: bool) {
        self.watch().set_enabled(on)
    }
    fn observe_scan(&mut self, seen: &[Neighbor], now: i64) {
        self.watch().observe_scan(seen, now)
    }
    fn devices(&mut self) -> Vec<Device> {
        self.watch().list()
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
