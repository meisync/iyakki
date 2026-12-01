//! The wasm32 build: the exports of tile ABI 1 over HOST FILES, with the core's hostfiles domain and the dock behind the tile's one door (`call`). The host checks the
//! manifest's capabilities (`hostfiles`, `dock`) before any call is forwarded. The app decides its first screen at its first heartbeat, not while the module is made.
use crate::core_port::CoreHostFiles;
use crate::HostFilesApp;
use iyakki_sdk_tile::ports::{CoreDock, Shared};
use iyakki_sdk_tile::{kit, SdkTile};

fn make(src: kit::guest::HostSource) -> Box<dyn kit::App> {
    let door = Shared::new(src);
    Box::new(SdkTile::new(HostFilesApp::deferred(Box::new(CoreHostFiles::new(door.clone()))), Box::new(CoreDock::new(door))))
}

kit::export_tile!(make);
