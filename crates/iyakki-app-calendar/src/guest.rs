//! The wasm32 build: the exports of tile ABI 1 over Calendar, with the core's calendar and dock behind the tile's one door (`call`).
use crate::core_port::CoreCalendar;
use crate::CalendarApp;
use iyakki_sdk_tile::ports::{CoreDock, Shared};
use iyakki_sdk_tile::{kit, SdkTile};

fn make(src: kit::guest::HostSource) -> Box<dyn kit::App> {
    let door = Shared::new(src);
    let app = CalendarApp::deferred(Box::new(CoreCalendar::new(door.clone())));
    Box::new(SdkTile::new(app, Box::new(CoreDock::new(door))))
}

kit::export_tile!(make);
