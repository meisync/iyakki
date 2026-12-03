//! The wasm32 build: the six exports of the tile ABI over FLOWS, with the core's flows port and the dock behind the tile's one door (`call`). The host
//! checks the manifest's capabilities (`flows`, `assistant`, `dock`) before any call is forwarded. The app keeps nothing, so there is no storage port.
use crate::FlowsApp;
use iyakki_sdk_tile::flows::CoreFlows;
use iyakki_sdk_tile::ports::{CoreAssistant, CoreDock, Shared};
use iyakki_sdk_tile::{kit, SdkTile};

fn make(src: kit::guest::HostSource) -> Box<dyn kit::App> {
    let door = Shared::new(src);
    // F-SDK-9600: the assistant beside a flow goes through the core's `assistant` domain (the manifest names the `assistant` capability)
    let app = FlowsApp::deferred(Box::new(CoreFlows::new(door.clone()))).with_assistant(Box::new(CoreAssistant::new(door.clone())));
    Box::new(SdkTile::new(app, Box::new(CoreDock::new(door))))
}

kit::export_tile!(make);
