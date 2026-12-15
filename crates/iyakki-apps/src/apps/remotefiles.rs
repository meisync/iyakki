//! REMOTE FILES: the tile itself lives in the `iyakki-tile-remotefiles` crate (it does not depend on the agent). This file is the shell's
//! side: the person's `remotefiles::Manager` (sessions, host key pins, transfer queue; shared with the assistant's tools) behind the
//! tile's `RemoteSource`, the conversion between the agent's types and the facade's, the person's vault and file rules, and the adapter
//! that makes the tile crate's `App` an `App` of the shell.


use iyakki_tile_api::{App as TileApp, TileCx};
#[cfg(test)]
use std::path::PathBuf;
#[cfg(test)]
use std::sync::Arc;
#[cfg(test)]
use iyakki_agent_api::RemoteKit;

use super::{App, AppCx, Flow};
use crate::gfx::{Gfx, Icon};
use crate::ui::{Event, R};

pub const ACCENT: [u8; 4] = iyakki_tile_remotefiles::ACCENT;

pub use iyakki_chatrun::apps::remotefiles::manager_for;

/// The tile crate's app, as an app of the shell.
pub struct RemoteFilesApp(iyakki_tile_remotefiles::RemoteFilesApp);

impl RemoteFilesApp {
    pub fn new(_cx: &AppCx) -> RemoteFilesApp {
        RemoteFilesApp(iyakki_tile_remotefiles::RemoteFilesApp::new())
    }

    fn with<T>(cx: &AppCx, f: impl FnOnce(&TileCx) -> T) -> T {
        let src = manager_for(cx);
        f(&TileCx { user: cx.session.user.as_str(), manage_settings: cx.session.policy.manage_settings, usage: &super::usage::ShellUsage::of(cx), calendar: &iyakki_tile_api::calendar::NoCalendar, audit: &iyakki_tile_api::NoAudit, remote: &*src, cameras: &iyakki_tile_api::cameras::NoCameras, radio: &iyakki_tile_api::radio::NoRadio })
    }
}

impl App for RemoteFilesApp {
    fn title(&self) -> &'static str {
        self.0.title()
    }
    fn icon(&self) -> Icon {
        self.0.icon()
    }
    fn accent(&self) -> [u8; 4] {
        self.0.accent()
    }
    fn hint(&self) -> String {
        self.0.hint()
    }
    fn help(&self) -> Vec<String> {
        self.0.help()
    }
    fn handle(&mut self, ev: &Event, cx: &AppCx) -> Flow {
        match Self::with(cx, |t| self.0.handle(ev, t)) {
            iyakki_tile_api::Flow::Stay => Flow::Stay,
            iyakki_tile_api::Flow::Back => Flow::Back,
        }
    }
    fn render(&mut self, g: &mut Gfx, area: R, s: f32, cx: &AppCx, tick: u64) {
        Self::with(cx, |t| self.0.render(g, area, s, t, tick));
    }
}

#[cfg(test)]
#[path = "remotefiles_tests.rs"]
mod tests;
