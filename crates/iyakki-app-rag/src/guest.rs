//! The wasm32 build: the exports of tile ABI 1 over RAG, with the core's rag domain and the dock behind the tile's one door (`call`). The host checks the manifest's
//! capabilities (`rag`, `dock`) before any call is forwarded. The app reads the documents folders at its first heartbeat, not while the module is made.
use crate::core_port::CoreRag;
use crate::RagApp;
use iyakki_sdk_tile::ports::{CoreDock, Shared};
use iyakki_sdk_tile::{kit, SdkTile};

fn make(src: kit::guest::HostSource) -> Box<dyn kit::App> {
    let door = Shared::new(src);
    Box::new(SdkTile::new(RagApp::deferred(Box::new(CoreRag::new(door.clone()))), Box::new(CoreDock::new(door))))
}

kit::export_tile!(make);
