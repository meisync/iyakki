//! The Home a client is shown (EXPERIMENTAL, F-MOB-24): the SDK app `iyakki-app-launcher` on a host of its own, in display-list mode
//! only. The shell hands it the signed-in person's own Home as data (`iyakki-shell::shell_listapp`), feeds it the client's input lines
//! and takes back the key of the tile the person tapped; this file is only the host around the app, like `markdown.rs` is for the
//! viewer. It is never a tile on the computer's own screen (the computer has its Home), so it is not an `App`.

use iyakki_app_launcher::LauncherApp;
pub use iyakki_app_launcher::{HomeData, HomeGroup, HomeTile};
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::host::Host;

use super::sample::{look_now, type_now};

pub struct ClientHome {
    host: Host<LauncherApp>,
}

impl ClientHome {
    /// The Home for a pane of `w` by `h` logical units. A client is touched more often than not, so the targets are the touch ones.
    pub fn new(data: HomeData, w: f32, h: f32) -> ClientHome {
        let mut host = Host::new(LauncherApp::new(data), look_now(), Arrangement::single(w as u32, h as u32), Box::new(MemDock::knowing(&[iyakki_app_launcher::ID])), Box::new(MemWallpaper::default()));
        host.touch = true;
        host.type_style = type_now();
        host.resize(w, h);
        ClientHome { host }
    }

    fn fresh_look(&mut self) {
        self.host.look = look_now();
        self.host.type_style = type_now();
    }

    /// The frame as display-list text.
    pub fn frame(&mut self) -> String {
        self.fresh_look();
        self.host.record().to_text()
    }

    /// Apply a batch of the client's input lines: the next frame and whether the person left Home.
    pub fn apply(&mut self, batch: &str) -> Result<(String, bool), String> {
        self.fresh_look();
        iyakki_ui_sdk::wire::apply_batch(&mut self.host, batch)
    }

    /// The key of the tile the person tapped, once.
    pub fn take_open(&mut self) -> Option<String> {
        self.host.app.take_open()
    }

    /// Show why an app did not open.
    pub fn say(&mut self, sentence: &str) {
        self.host.app.say(sentence);
    }

    /// A newer list (the person came back from an app: a badge may have changed).
    pub fn set_data(&mut self, data: HomeData) {
        self.host.app.set_data(data);
    }

    /// The pane's size, for the app that opens from here.
    pub fn size(&self) -> (f32, f32) {
        (self.host.pane.w, self.host.pane.h)
    }
}

/// The icon names the SDK draws (for the shell's check that the computer's tiles have one).
pub fn icon_names() -> &'static [&'static str] {
    &iyakki_ui_sdk::icons::NAMES
}
