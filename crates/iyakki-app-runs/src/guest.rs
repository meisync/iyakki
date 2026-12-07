//! The wasm32 build: the exports of tile ABI 1 over RUNS, with the core's runs domain and the dock behind the tile's one door (`call`). The host checks the
//! manifest's capabilities (`runs`, `dock`) before any call is forwarded. The app reads the list at its first heartbeat, not while the module is made.
use crate::core_port::CoreRuns;
use crate::RunsApp;
use iyakki_sdk_tile::ports::{CoreDock, Shared};
use iyakki_sdk_tile::{kit, SdkTile};

fn make(src: kit::guest::HostSource) -> Box<dyn kit::App> {
    let door = Shared::new(src);
    Box::new(SdkTile::new(RunsApp::deferred(Box::new(CoreRuns::new(door.clone()))), Box::new(CoreDock::new(door))))
}

kit::export_tile!(make);
