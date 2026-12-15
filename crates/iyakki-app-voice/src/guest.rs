//! The wasm32 build: the exports of the tile ABI over VOICE (Read aloud and Dictate), with the core's `voice` and `dictation` doors and the dock behind the tile's one door
//! (`call`). The host checks the manifest's capabilities (`voice`, `dictation`, `clipboard.copy`, `dock`) before any call is forwarded. The app asks the core at its first
//! heartbeat, not while the module is made, and the microphone is touched only when the person presses Record (the host then asks them on a card, at every start).
use crate::VoiceApp;
use iyakki_sdk_tile::ports::{CoreDock, Shared};
use iyakki_sdk_tile::voice::{CoreDictate, CoreVoice};
use iyakki_sdk_tile::{kit, SdkTile};

fn make(src: kit::guest::HostSource) -> Box<dyn kit::App> {
    let door = Shared::new(src);
    let app = VoiceApp::deferred(Box::new(CoreVoice::new(door.clone()))).with_dictate(Box::new(CoreDictate::new(door.clone())));
    Box::new(SdkTile::new(app, Box::new(CoreDock::new(door))))
}

kit::export_tile!(make);
