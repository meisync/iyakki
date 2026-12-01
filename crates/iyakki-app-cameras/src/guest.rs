//! The wasm32 build: the exports of tile ABI 1 over CAMERAS, with the core's cameras and dock behind the tile's one door (`call`). The core's tile host has no
//! `cameras` domain yet (F-SDK-949): until it has, the tile shows the host's refusal in words.
use crate::core_port::CoreCameras;
use crate::CamerasApp;
use iyakki_sdk_tile::ports::{CoreDock, Shared};
use iyakki_sdk_tile::{kit, SdkTile};

fn make(src: kit::guest::HostSource) -> Box<dyn kit::App> {
    let door = Shared::new(src);
    let app = CamerasApp::new(Box::new(CoreCameras::new(door.clone())));
    Box::new(SdkTile::new(app, Box::new(CoreDock::new(door))))
}

kit::export_tile!(make);
