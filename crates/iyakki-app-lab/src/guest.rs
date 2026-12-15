//! The wasm32 build: the exports of the tile ABI over LAB, with the core's lab port, the person's files (to list folders for Browse) and the dock behind the tile's one door (`call`). The host checks the manifest's
//! capabilities (`lab`, `home`, `dock`) before any call is forwarded. The app reads the model lists at its first heartbeat, not while the module is made.
use crate::LabApp;
use iyakki_sdk_tile::lab::CoreLab;
use iyakki_sdk_tile::ports::{CoreDock, CoreFiles, Shared};
use iyakki_sdk_tile::{kit, SdkTile};

fn make(src: kit::guest::HostSource) -> Box<dyn kit::App> {
    let door = Shared::new(src);
    Box::new(SdkTile::new(LabApp::deferred(Box::new(CoreLab::new(door.clone()).with_files(Box::new(CoreFiles::new(door.clone()))))), Box::new(CoreDock::new(door))))
}

kit::export_tile!(make);
