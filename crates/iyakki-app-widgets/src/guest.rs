//! The wasm32 build: the exports of tile ABI 1 over the WIDGETS bench, with the core's `storage` namespace and the dock behind the tile's one door (`call`). The host
//! checks the manifest's capabilities (`storage`, `dock`) before any call is forwarded. The bench keeps its checklist marks, its saved reports and its summary as small
//! texts in the tile's own per-person store (the same store the other SDK tiles use), so a session's marks are read back in the next one.
//!
//! Honest limits of this host: the tile has no clock (a report is named `undated`), no copy slot of the shell (Copy keeps the text on this tile's own slot only),
//! and the store holds 64 KB per value.
use crate::{ReportPort, WidgetsApp};
use iyakki_sdk_tile::ports::{CoreDock, CoreStorage, Shared};
use iyakki_sdk_tile::{kit, SdkTile};
use iyakki_ui_sdk::ports::{PortError, StoragePort};

/// The bench's report port over the tile's storage.
struct StoredReports<S: StoragePort> {
    store: S,
    slot: Option<String>,
}

fn refusal(e: PortError) -> String {
    match e {
        PortError::BadKey => "That name or text is too long for the browser tile's store.".into(),
        PortError::TooBig => "The browser tile's store is full: remove an older report first.".into(),
        PortError::Denied => "The core did not allow the browser tile's store to keep that.".into(),
    }
}

impl<S: StoragePort> ReportPort for StoredReports<S> {
    fn host(&mut self) -> String {
        "browser tile".into()
    }
    fn today(&mut self) -> String {
        // the sandbox has no clock; a report says so in its name instead of inventing a date
        "undated".into()
    }
    fn list(&mut self) -> Result<Vec<String>, String> {
        let mut v = self.store.keys();
        v.sort();
        Ok(v)
    }
    fn read(&mut self, name: &str) -> Result<Option<String>, String> {
        Ok(self.store.get(name))
    }
    fn write(&mut self, name: &str, text: &str) -> Result<(), String> {
        self.store.set(name, text).map_err(refusal)
    }
    fn remove(&mut self, name: &str) -> Result<(), String> {
        self.store.remove(name).map_err(refusal)
    }
    fn copy(&mut self, text: &str) {
        self.slot = Some(text.to_string());
    }
}

fn make(src: kit::guest::HostSource) -> Box<dyn kit::App> {
    let door = Shared::new(src);
    let reports = StoredReports { store: CoreStorage::new(door.clone()), slot: None };
    Box::new(SdkTile::new(WidgetsApp::new(Box::new(reports)), Box::new(CoreDock::new(door))))
}

kit::export_tile!(make);
