//! The wasm32 build: the exports of tile ABI 1 over K8S, with the core's `k8s` domain and the dock behind the tile's one door (`call`). The host checks the manifest's
//! capabilities (`k8s`, `dock`) before any call is forwarded. The app asks for the clusters, the kinds and the table at its first heartbeat, not while the module is made.
//! The tile reads and, since F-SDK-4800 (lane N3), changes through the core's `k8s` domain (the app asks the person on its own card first; the core checks the Allow changes
//! switch and the typed name and writes an audit line by kind). A port-forward, a shell in a pod and a secret's values are still the port's own refusal in words.
use crate::core_port::CoreK8s;
use crate::K8sApp;
use iyakki_sdk_tile::ports::{CoreDock, Shared};
use iyakki_sdk_tile::{kit, SdkTile};

fn make(src: kit::guest::HostSource) -> Box<dyn kit::App> {
    let door = Shared::new(src);
    Box::new(SdkTile::new(K8sApp::deferred(Box::new(CoreK8s::new(door.clone()))), Box::new(CoreDock::new(door))))
}

kit::export_tile!(make);
