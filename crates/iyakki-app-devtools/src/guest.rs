//! The wasm32 build: the exports of tile ABI 1 over DEV TOOLS, with the core's `devtools`, `clipboard` and `home` domains and the dock behind the tile's one door
//! (`call`). The host checks the manifest's capabilities (`devtools`, `clipboard.copy`, `clipboard.paste`, `home`, `dock`) before any call is forwarded. The thirteen tools
//! are plain functions of the pure engine and run inside the sandbox; what needs the machine (an `@/path` file, ping, the port checker, the time stamp of a saved picture)
//! is asked of the core through `CoreDevTools`, which says in words when the host does not serve it (F-SDK-2364).
use crate::core_port::CoreDevTools;
use crate::DevToolsApp;
use iyakki_sdk_tile::ports::{CoreDock, Shared};
use iyakki_sdk_tile::{kit, SdkTile};

fn make(src: kit::guest::HostSource) -> Box<dyn kit::App> {
    let door = Shared::new(src);
    Box::new(SdkTile::new(DevToolsApp::new(Box::new(CoreDevTools::new(door.clone()))), Box::new(CoreDock::new(door))))
}

kit::export_tile!(make);
