//! The wasm32 build: the exports of tile ABI 1 over MESH, with the core's mesh domain and the dock behind the tile's one door (`call`). The host checks the manifest's
//! capabilities (`mesh`, `dock`) before any call is forwarded. The app asks for its address at the first heartbeat, not while the module is made.
use crate::core_port::CoreMesh;
use crate::MeshApp;
use iyakki_sdk_tile::ports::{CoreDock, Shared};
use iyakki_sdk_tile::{kit, SdkTile};

fn make(src: kit::guest::HostSource) -> Box<dyn kit::App> {
    let door = Shared::new(src);
    Box::new(SdkTile::new(MeshApp::deferred(Box::new(CoreMesh::new(door.clone()))), Box::new(CoreDock::new(door))))
}

kit::export_tile!(make);
