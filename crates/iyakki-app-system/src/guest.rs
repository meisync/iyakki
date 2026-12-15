//! The wasm32 build: the exports of tile ABI 1 over SYSTEM, with the core's system domain and the dock behind the tile's one door (`call`). The host checks the
//! manifest's capabilities (`system`, `dock`) before any call is forwarded. The app reads the machine at its first heartbeat, not while the module is made.
use crate::core_port::CoreSystem;
use crate::SystemApp;
use iyakki_sdk_tile::ports::{CoreDock, Shared};
use iyakki_sdk_tile::{kit, SdkTile};

fn make(src: kit::guest::HostSource) -> Box<dyn kit::App> {
    let door = Shared::new(src);
    Box::new(SdkTile::new(SystemApp::deferred(Box::new(CoreSystem::new(door.clone()))), Box::new(CoreDock::new(door))))
}

kit::export_tile!(make);
