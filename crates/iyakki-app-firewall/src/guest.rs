//! The wasm32 build: the exports of tile ABI 1 over FIREWALL, with the core's firewall domain and the dock behind the tile's one door (`call`). The host checks the
//! manifest's capabilities (`firewall`, `dock`) before any call is forwarded. The app asks for the facts at its first heartbeat, not while the module is made.
use crate::core_port::CoreFirewall;
use crate::FirewallApp;
use iyakki_sdk_tile::ports::{CoreDock, Shared};
use iyakki_sdk_tile::{kit, SdkTile};

fn make(src: kit::guest::HostSource) -> Box<dyn kit::App> {
    let door = Shared::new(src);
    Box::new(SdkTile::new(FirewallApp::deferred(Box::new(CoreFirewall::new(door.clone()))), Box::new(CoreDock::new(door))))
}

kit::export_tile!(make);
