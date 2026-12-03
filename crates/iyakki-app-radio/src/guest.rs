//! The wasm32 build: the exports of tile ABI 1 over RADIO, with the core's radio domain and the dock behind the tile's one door (`call`). The host checks the
//! manifest's capabilities (`radio`, `dock`) before any call is forwarded. The app asks for the person's stations and the player at its first heartbeat, not while the
//! module is made.
use crate::core_port::CoreRadio;
use crate::RadioApp;
use iyakki_sdk_tile::ports::{CoreDock, Shared};
use iyakki_sdk_tile::{kit, SdkTile};

fn make(src: kit::guest::HostSource) -> Box<dyn kit::App> {
    let door = Shared::new(src);
    Box::new(SdkTile::new(RadioApp::deferred(Box::new(CoreRadio::new(door.clone()))), Box::new(CoreDock::new(door))))
}

kit::export_tile!(make);
