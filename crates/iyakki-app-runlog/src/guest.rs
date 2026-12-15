//! The wasm32 build: the exports of tile ABI 1 over the full RUNS screen, with the core's runlog domain, the person's copy slot (`clipboard`) and the dock behind the
//! tile's one door (`call`). The host checks the manifest's capabilities (`runlog`, `clipboard`, `dock`) before any call is forwarded. The app reads the runs at its
//! first heartbeat, not while the module is made.
use crate::core_port::CoreRunLog;
use crate::RunLogApp;
use iyakki_sdk_tile::ports::{CoreDock, Shared};
use iyakki_sdk_tile::{kit, SdkTile};

fn make(src: kit::guest::HostSource) -> Box<dyn kit::App> {
    let door = Shared::new(src);
    Box::new(SdkTile::new(RunLogApp::deferred(Box::new(CoreRunLog::new(door.clone()))), Box::new(CoreDock::new(door))))
}

kit::export_tile!(make);
