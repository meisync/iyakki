//! The wasm32 build: the exports of the tile ABI over LAB, with the core's lab port and the dock behind the tile's one door (`call`). The host checks the manifest's
//! capabilities (`lab`, `dock`) before any call is forwarded. The app reads the model lists at its first heartbeat, not while the module is made.
use crate::LabApp;
use iyakki_sdk_tile::lab::CoreLab;
use iyakki_sdk_tile::ports::{CoreDock, Shared};
use iyakki_sdk_tile::{kit, SdkTile};

fn make(src: kit::guest::HostSource) -> Box<dyn kit::App> {
    let door = Shared::new(src);
    Box::new(SdkTile::new(LabApp::deferred(Box::new(CoreLab::new(door.clone()))), Box::new(CoreDock::new(door))))
}

kit::export_tile!(make);
