//! The wasm32 build: the exports of the tile ABI over TALES, with the core's tales port and the dock behind the tile's one door (`call`). The host checks the
//! manifest's capabilities (`tales`, `dock`) before any call is forwarded. The app reads the library at its first heartbeat, not while the module is made.
use crate::TalesApp;
use iyakki_sdk_tile::ports::{CoreDock, Shared};
use iyakki_sdk_tile::tales::CoreTales;
use iyakki_sdk_tile::{kit, SdkTile};

fn make(src: kit::guest::HostSource) -> Box<dyn kit::App> {
    let door = Shared::new(src);
    Box::new(SdkTile::new(TalesApp::deferred(Box::new(CoreTales::new(door.clone()))), Box::new(CoreDock::new(door))))
}

kit::export_tile!(make);
