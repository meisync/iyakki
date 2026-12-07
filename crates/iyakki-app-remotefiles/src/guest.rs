//! The wasm32 build: the exports of tile ABI 1 over REMOTE FILES, with the core's remote domain, the person's own files (`home`) and the dock behind the tile's one door
//! (`call`). The host checks the manifest's capabilities (`remote`, `home`, `dock`) before any call is forwarded. The app reads the saved connections at its first
//! heartbeat, not while the module is made.
use crate::core_port::CoreRemote;
use crate::RemoteFilesApp;
use iyakki_sdk_tile::ports::{CoreDock, Shared};
use iyakki_sdk_tile::{kit, SdkTile};

fn make(src: kit::guest::HostSource) -> Box<dyn kit::App> {
    let door = Shared::new(src);
    Box::new(SdkTile::new(RemoteFilesApp::deferred(Box::new(CoreRemote::new(door.clone()))), Box::new(CoreDock::new(door))))
}

kit::export_tile!(make);
