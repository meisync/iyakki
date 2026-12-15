//! CAMERAS as an SDK app (migration of the native tiles to the UI SDK, owner decision 2026-11-26): the cameras the person may watch, as `UiApp`
//! over the [`CameraPort`]. The picture area is the SDK's [`CameraView`] (F-SDK-163): the list of cameras to tick, the core's question before any
//! picture is pulled, a grid of up to four, a tap to enlarge, `F` for the whole pane, a snapshot (`S`) and moving a camera (arrows) that ask the core
//! first, the motion overlay and the red live sign while pictures are pulled. The app adds the frame around it: the title and key help, the leave
//! rule (Esc steps back one level and then leaves; leaving closes the view, so no camera is pulled from a pane that is not on screen) and the host's
//! clock for the view's own pace.
//!
//! The app opens no stream, device or file: the list, the pictures, the snapshot's folder, the card's wording, the audit lines and the limits are
//! the port's (the core's). With a management port ([`CamerasApp::with_admin`], F-SDK-945) a "Manage cameras" button opens the management side ([`admin`]): add, edit and
//! remove a saved network camera (the password in a masked field), who may watch, a waiting certificate, a camera's sound, the recordings page and the motion page, each
//! with its chat tool. Without one the app is the live view alone, as before.

pub mod admin;
#[cfg(feature = "tile")]
pub mod core_port;
#[cfg(all(target_arch = "wasm32", feature = "tile"))]
mod guest;

/// `tile.wasm`: the wasm32 build of this app (`cargo build --release --lib --target wasm32-unknown-unknown -p iyakki-app-cameras --features tile`, recorded in
/// `tile.wasm.sha256`), the module the browser host serves as the CAMERAS tile (F-SDK-949). `tests/wasm32_guest.rs` builds it again and checks it behaves.
#[cfg(not(target_arch = "wasm32"))]
pub const TILE_WASM: &[u8] = include_bytes!("../tile.wasm");

/// The capabilities the tile asks for (the same as `tile_caps` in `app.toml`): the browser tile host serves the `cameras` domain (`tilecameras.rs`: the core's camera
/// facet, a consent card in the person's page before any picture) and the dock.
pub const TILE_CAPS: [&str; 2] = ["cameras", "dock"];

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::camadmin::CamerasAdminPort;
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::cameras::{CameraPort, NoCameras};
use iyakki_ui_sdk::cameraview::{CameraView, Stage, ViewConfig};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::size::Metrics;
use iyakki_ui_sdk::tokens::Space;
use iyakki_ui_sdk::widgets;

/// The app id the launcher, the dock and the policy know it by.
pub const ID: &str = "cameras";

/// The action numbers of the camera view (it owns 100 of them from here).
const A_VIEW: u32 = 600;

/// The lines the help popup gets when the app has the management side.
pub const HELP_ADMIN: [&str; 4] = [
    "Manage cameras \u{b7} add, edit or remove a network camera; the password is typed in a masked field and never shown again",
    "Edit \u{b7} who may watch is a Yes or No for each person; only the owner (or an administrator) can change a camera",
    "Trust certificate \u{b7} an encrypted camera that showed a new certificate asks you; only your yes trusts it",
    "Recordings and Motion \u{b7} the owner's pages; an export of recorded pictures asks first",
];

/// One line of key help for the header.
pub const HINT: &str = "SDK version · Enter show ticked · 1-4 enlarge · F full pane · S snapshot · arrows move the camera · Y/N answer the question · Esc back";

/// Every key and tap, one per line (the help popup).
pub const HELP: [&str; 7] = [
    "Tap a camera in the list to tick it (up to four), then Show; the core asks before any picture is pulled",
    "Y or N (or the Allow and Deny buttons) · answer the question; nothing is shown before the answer",
    "1 to 4 or a tap on a picture · enlarge that camera; Esc goes back to the grid",
    "F · the picture fills the pane (Esc leaves it)",
    "S · save one picture into your Pictures folder (the core asks first, every time)",
    "Arrows · turn a camera that can move (the core asks first); in the list they scroll it, like the wheel",
    "Esc · back one step, then to the apps; the pictures stop when you leave",
];

pub struct CamerasApp {
    view: CameraView,
    /// The management side, when the host gave a management port; `managing` is whether it is on screen.
    admin: Option<admin::Admin>,
    managing: bool,
}

impl CamerasApp {
    /// The app over a port; it reads the list of cameras at the first heartbeat.
    pub fn new(port: Box<dyn CameraPort>) -> CamerasApp {
        CamerasApp { view: CameraView::new(port, ViewConfig { label: "Cameras".into(), ..ViewConfig::default() }, A_VIEW), admin: None, managing: false }
    }

    /// The same app with the management side (add, edit, remove, access, certificate, sound, recordings, motion) over this port.
    pub fn with_admin(mut self, port: Box<dyn CamerasAdminPort>) -> CamerasApp {
        self.admin = Some(admin::Admin::new(port));
        self
    }

    /// Whether the management side is on screen.
    pub fn managing(&self) -> bool {
        self.managing
    }

    /// The management side (for tests and the host), when there is one.
    pub fn admin(&self) -> Option<&admin::Admin> {
        self.admin.as_ref()
    }

    pub fn admin_mut(&mut self) -> Option<&mut admin::Admin> {
        self.admin.as_mut()
    }

    /// Show the management side (the live view is closed first, so no picture is pulled from a screen that is not on show).
    pub fn manage(&mut self) {
        if self.admin.is_some() {
            self.view.close();
            self.managing = true;
            if let Some(a) = self.admin.as_mut() {
                a.reload();
            }
        }
    }

    /// The management tools of the app (empty without a management port) next to nothing of the live view's: the view's card is the core's.
    pub fn tool_specs(&self) -> Vec<ToolSpec> {
        if self.admin.is_some() { admin::tool_specs() } else { Vec::new() }
    }

    /// Run one of the management tools.
    pub fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        let a = self.admin.as_mut().ok_or("Managing cameras is not available here.")?;
        let r = a.run_tool(tool, args_json);
        if r.is_ok() || a.in_form() || a.asking() {
            self.managing = true;
            self.view.close();
        }
        r
    }

    /// An app over a host that has no cameras: it says so in words.
    pub fn empty() -> CamerasApp {
        CamerasApp::new(Box::new(NoCameras))
    }

    /// The camera view (for tests and the host).
    pub fn view(&self) -> &CameraView {
        &self.view
    }
}

impl UiApp for CamerasApp {
    fn tool_specs(&self) -> Vec<iyakki_ui_sdk::assistant::ToolSpec> {
        CamerasApp::tool_specs(self)
    }
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        CamerasApp::run_tool(self, tool, args_json)
    }
    fn id(&self) -> &'static str {
        ID
    }

    fn title(&self) -> String {
        "Cameras".into()
    }

    fn hint(&self) -> String {
        if self.managing {
            return "a add \u{b7} e edit \u{b7} x remove \u{b7} t trust the certificate \u{b7} l listen \u{b7} r recordings \u{b7} m motion \u{b7} Esc back".into();
        }
        HINT.into()
    }

    fn help(&self) -> Vec<String> {
        let mut v: Vec<String> = HELP.iter().map(|s| s.to_string()).collect();
        if self.admin.is_some() {
            v.extend(HELP_ADMIN.iter().map(|s| s.to_string()));
        }
        v
    }

    fn wants_keyboard(&self) -> bool {
        self.admin.as_ref().is_some_and(|a| self.managing && a.in_form())
    }

    /// F-SDK-8906: the second screen that tells the shell its beat changed nothing: the list of cameras, a consent card that waits, a refusal or a closed view with no event
    /// since the last beat is drawn at the slow net of one second; live pictures, and the management side (which has its own timers), keep the quarter second. To remove:
    /// this method and `CameraView::changed_by_tick`.
    fn changed_by_tick(&self) -> bool {
        self.managing || self.view.changed_by_tick()
    }

    /// F-SDK-7906: the raw pointer over the picture while the person draws a zone or a mask on it (the management side's `DragShape`).
    fn wants_pointer(&self) -> bool {
        self.managing && self.admin.as_ref().is_some_and(|a| a.drawing().is_some())
    }

    /// The keyboard walk (F-SDK-284, F-SDK-7495): Tab and Shift+Tab move a focus ring over the buttons and tabs of CAMERAS, Enter or Space press the focused one.
    /// The screen uses no Tab key of its own, and the host does not offer the walk while a text field is in focus ([`UiApp::wants_keyboard`]), so its letter and
    /// Enter keys still work as before. Remove this method (and the test `the_keyboard_walk_reaches_every_button_and_tab`) to turn the walk off.
    fn wants_walk(&self) -> bool {
        true
    }

    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        if self.managing {
            if let Some(a) = self.admin.as_mut() {
                if matches!(ev, UiEvent::Tick) {
                    a.tick(cx.now_ms);
                    return Flow::Stay;
                }
                if a.event(ev) == admin::Leave::Back {
                    self.managing = false;
                }
                return Flow::Stay;
            }
        }
        if matches!(ev, UiEvent::Action(admin::A_MANAGE)) {
            self.manage();
            return Flow::Stay;
        }
        self.view.focused = true;
        match ev {
            UiEvent::Tick => self.view.tick(cx.now_ms),
            UiEvent::Key(k) => {
                if !self.view.key(*k) {
                    // the view takes Esc while it shows, asks or has a list ticked; from the list the app is left
                    if *k == UiKey::Esc {
                        self.view.close();
                        return Flow::Back;
                    }
                }
            }
            UiEvent::Wheel(n) => {
                self.view.wheel(*n);
            }
            UiEvent::Action(a) => {
                self.view.action(*a);
            }
            _ => {}
        }
        // the view is closed again from the picking list: Esc there leaves (see above); a view that was closed from Live comes back to the list
        if matches!(self.view.stage(), Stage::Closed) {
            self.view.close();
        }
        Flow::Stay
    }

    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let th = cx.colors();
        let m: Metrics = cx.metrics();
        c.gradient(Rect::new(0.0, 0.0, w, h), th.bg_top, th.bg_bottom);
        let g = m.gutter();
        let mut top = g;
        if self.managing {
            if let Some(a) = self.admin.as_mut() {
                a.set_clock(cx.now_ms);
                a.draw(c, &th, &m, Rect::new(g, g, (w - 2.0 * g).max(0.0), (h - 2.0 * g).max(0.0)));
                return;
            }
        }
        if self.admin.is_some() {
            // the way into the management side, above the pictures
            let bh = m.control_h();
            let bw = (c.measure(m.size(iyakki_ui_sdk::size::TypeRole::Label), "Manage cameras", iyakki_ui_sdk::canvas::TextStyle::Bold) + 2.0 * m.gap(Space::Xl)).min((w - 2.0 * g).max(0.0));
            widgets::button(c, &th, &m, Rect::new(g, top, bw, bh), "Manage cameras", admin::A_MANAGE, false);
            top += bh + m.gap(Space::Md);
        }
        self.view.draw(c, &th, &m, Rect::new(g, top, (w - 2.0 * g).max(0.0), (h - top - g).max(0.0)));
    }
}

#[cfg(test)]
mod tests;
#[cfg(all(test, feature = "tile"))]
mod core_port_tests;
