//! The wasm32 build: the exports of tile ABI 1 over CHAT, with the core's assistant, runs, home files and copy slot and the dock behind the tile's one door
//! (`call`). The host checks the manifest's capabilities before any call is forwarded. The conversation is opened at the first heartbeat, not while the
//! module is made.
use crate::core_port::CoreChatDesk;
use crate::ChatApp;
use iyakki_sdk_tile::ports::{CoreDock, Shared};
use iyakki_sdk_tile::{kit, SdkTile};

fn make(src: kit::guest::HostSource) -> Box<dyn kit::App> {
    let door = Shared::new(src);
    Box::new(SdkTile::new(ChatApp::deferred(Box::new(CoreChatDesk::new(door.clone()))), Box::new(CoreDock::new(door))))
}

kit::export_tile!(make);
