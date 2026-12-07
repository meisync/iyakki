//! The wasm32 build: the exports of tile ABI 1 over DASH, with the core's `dash` domain and the dock behind the tile's one door (`call`). The host checks the manifest's
//! capabilities (`dash`, `dock`) before any call is forwarded. The app reads the person's boards at its first heartbeat, not while the module is made.
use crate::core_port::CoreDash;
use crate::DashApp;
use iyakki_sdk_tile::ports::{CoreAssistant, CoreDock, Shared};
use iyakki_sdk_tile::{kit, SdkTile};

fn make(src: kit::guest::HostSource) -> Box<dyn kit::App> {
    let door = Shared::new(src);
    // F-SDK-9600: the assistant beside an open board goes through the core's `assistant` domain (the manifest names the `assistant` capability)
    let app = DashApp::deferred(Box::new(CoreDash::new(door.clone()))).with_assistant(Box::new(CoreAssistant::new(door.clone())));
    Box::new(SdkTile::new(app, Box::new(CoreDock::new(door))))
}

kit::export_tile!(make);
