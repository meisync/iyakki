//! The wasm32 build: the exports of tile ABI 1 over NET SCAN, with the core's scan domain and the dock behind the tile's one door (`call`). The host checks the manifest's
//! capabilities (`scan`, `dock`) before any call is forwarded. The app reads the networks at its first heartbeat, not while the module is made.
use crate::core_port::CoreScan;
use crate::ScanApp;
use iyakki_sdk_tile::ports::{CoreDock, Shared};
use iyakki_sdk_tile::{kit, SdkTile};

fn make(src: kit::guest::HostSource) -> Box<dyn kit::App> {
    let door = Shared::new(src);
    Box::new(SdkTile::new(ScanApp::deferred(Box::new(CoreScan::new(door.clone()))), Box::new(CoreDock::new(door))))
}

kit::export_tile!(make);
