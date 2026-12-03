//! The wasm32 build: the exports of tile ABI 1 over LEARN, with the core's learn domain and the dock behind the tile's one door (`call`). The host checks the manifest's
//! capabilities (`learn`, `dock`) before any call is forwarded. The app reads the store at its first heartbeat, not while the module is made.
use crate::core_port::CoreLearn;
use crate::LearnApp;
use iyakki_sdk_tile::lesson::CoreLessons;
use iyakki_sdk_tile::ports::{CoreDock, Shared};
use iyakki_sdk_tile::{kit, SdkTile};

fn make(src: kit::guest::HostSource) -> Box<dyn kit::App> {
    let door = Shared::new(src);
    Box::new(SdkTile::new(LearnApp::deferred(Box::new(CoreLearn::new(door.clone()))).with_lessons(Box::new(CoreLessons::new(door.clone()))), Box::new(CoreDock::new(door))))
}

kit::export_tile!(make);
