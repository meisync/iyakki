//! The wasm32 build: the exports of tile ABI 1 over FIREWALL, with the core's firewall domain and the dock behind the tile's one door (`call`). The host checks the
//! manifest's capabilities (`firewall`, `dock`) before any call is forwarded. The app asks for the facts at its first heartbeat, not while the module is made.
use crate::core_port::CoreFirewall;
use crate::FirewallApp;
use iyakki_sdk_tile::ports::{CoreDock, Shared};
use iyakki_sdk_tile::{kit, OpenRequests, SdkTile};

fn make(src: kit::guest::HostSource) -> Box<dyn kit::App> {
    let door = Shared::new(src);
    // F-SDK-3800: "Open the rules" leaves the tile as a request to open Settings: the port queues it, the tile's next frame carries it
    let opens = OpenRequests::new();
    Box::new(SdkTile::new(FirewallApp::deferred(Box::new(CoreFirewall::new(door.clone()).with_open_requests(opens.clone()))), Box::new(CoreDock::new(door))).with_open_requests(opens))
}

kit::export_tile!(make);
