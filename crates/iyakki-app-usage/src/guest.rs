//! The wasm32 build: the six exports of the tile ABI over USAGE, with the core's usage port and dock behind the tile's one door (`call`). The host
//! checks the manifest's capabilities (`usage`, `dock`) before any call is forwarded. The app keeps nothing, so there is no storage port.
use crate::UsageApp;
use iyakki_sdk_tile::ports::{CoreDock, CoreUsage, Shared};
use iyakki_sdk_tile::{kit, SdkTile};

fn make(src: kit::guest::HostSource) -> Box<dyn kit::App> {
    let door = Shared::new(src);
    Box::new(SdkTile::new(UsageApp::deferred(Box::new(CoreUsage::new(door.clone()))), Box::new(CoreDock::new(door))))
}

kit::export_tile!(make);
