//! STEREO as an SDK app (F-CAM-27, F-CAM-28): how far away things are, with marks, and the lines of a road or a track from above.
//!
//! Three pages. **Camera** is the SDK's `CameraView`: the person picks the stereo camera and answers the core's question; nothing is pulled before the
//! yes. **Stereo** is the SDK's `StereoView` (Depth, Map, Setup tabs) over the core's depth: tap two corners of a box for its distance, mark it,
//! find objects by distance, read the road map, calibrate. **Calibrate** is the SDK's `CalibWizard` (F-STEREO-12): print the board, ONE start,
//! ONE card, then the core takes the pictures of the board by itself, says what to change, and keeps the result for the camera. The app opens no camera, device or file; the arithmetic, the marks, the calibration,
//! the audit lines and every refusal sentence are the core's. Every number carries its error, and "estimate only" until the person calibrates.
//! The chat tools (`stereo_distance`, `stereo_lines`, `stereo_map`, `stereo_mark`, `stereo_calibrate`, `stereo_calibrate_guided`) are the core's and ask
//! where they change something.

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::cameras::{CameraPort, NoCameras};
use iyakki_ui_sdk::cameraview::{CameraView, ViewConfig};
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::size::Metrics;
use iyakki_ui_sdk::stereo::{CalPhase, NoStereo, StereoPort};
use iyakki_ui_sdk::stereocalib::CalibWizard;
use iyakki_ui_sdk::stereoview::StereoView;
use iyakki_ui_sdk::tokens::Space;
use iyakki_ui_sdk::widgets::{self, ButtonSpec};

/// The app id the launcher, the dock and the policy know it by.
pub const ID: &str = "stereo";

/// The camera view owns 600 .. 640 from here, the stereo view 700 .. 764, the page buttons 800 to 802, the calibration wizard 900 .. 920.
const A_CAM: u32 = 600;
const A_STEREO: u32 = 700;
const A_PAGE_CAMERA: u32 = 800;
const A_PAGE_STEREO: u32 = 801;
const A_PAGE_CALIBRATE: u32 = 802;
const A_CALIB: u32 = 900;

pub const HINT: &str = "Camera: pick the stereo camera and allow it \u{b7} Stereo: tap two corners of a box for its distance \u{b7} Calibrate: print the board, Start \u{b7} Esc back";

pub const HELP: [&str; 6] = [
    "Camera page \u{b7} tick the stereo camera and press Show; the core asks before any picture is pulled",
    "Stereo page, Depth \u{b7} tap two corners of a box (or Measure the centre) for its distance with its error; Mark it keeps it; Find objects marks things by distance",
    "Stereo page, Map \u{b7} the lines on the ground from above, the marked things, the lane width and where the camera is in it",
    "Stereo page, Setup \u{b7} the baseline and field of view, or calibrate with an object at a distance you measured; until then every distance is an estimate",
    "Calibrate page \u{b7} print the board at 100 percent, press Start calibration and allow the card once; hold the board still at new places and tilts until the counter is full",
    "Esc \u{b7} back one step, then to the apps",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Camera,
    Stereo,
    Calibrate,
}

pub struct StereoApp {
    cams: CameraView,
    depth: StereoView,
    calib: CalibWizard,
    page: Page,
    /// The run was done the last time it was asked (the depth then reads the new calibration once).
    calib_done: bool,
}

impl StereoApp {
    pub fn new(cameras: Box<dyn CameraPort>, stereo: Box<dyn StereoPort>) -> StereoApp {
        StereoApp { cams: CameraView::new(cameras, ViewConfig { label: "Stereo".into(), ..ViewConfig::default() }, A_CAM), depth: StereoView::new(stereo, A_STEREO), calib: CalibWizard::new(A_CALIB), page: Page::Camera, calib_done: false }
    }

    /// An app over a host that has no cameras and no stereo depth: it says so in words.
    pub fn empty() -> StereoApp {
        StereoApp::new(Box::new(NoCameras), Box::new(NoStereo))
    }

    pub fn page(&self) -> Page {
        self.page
    }

    pub fn depth(&self) -> &StereoView {
        &self.depth
    }

    pub fn cameras(&self) -> &CameraView {
        &self.cams
    }

    pub fn calibration(&self) -> &CalibWizard {
        &self.calib
    }
}

impl UiApp for StereoApp {
    fn id(&self) -> &'static str {
        ID
    }

    fn title(&self) -> String {
        "Stereo".into()
    }

    fn hint(&self) -> String {
        HINT.into()
    }

    fn help(&self) -> Vec<String> {
        HELP.iter().map(|s| s.to_string()).collect()
    }

    fn wants_walk(&self) -> bool {
        true
    }

    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        self.cams.focused = self.page == Page::Camera;
        match ev {
            // both views keep their own pace: the camera view keeps the person's yes alive, the stereo view reads the core's newest depth
            UiEvent::Tick => {
                self.cams.tick(cx.now_ms);
                self.depth.tick(cx.now_ms);
                if self.page == Page::Calibrate || self.calib.run().phase != CalPhase::Idle {
                    let pair = self.depth.pair_id();
                    self.calib.tick(self.depth.port_mut(), pair.as_deref(), cx.now_ms);
                    self.calib.show_preview(self.depth.last_frame());
                    let done = self.calib.run().phase == CalPhase::Done;
                    if done && !self.calib_done {
                        self.depth.forget_calibration();
                    }
                    self.calib_done = done;
                }
            }
            UiEvent::Action(A_PAGE_CAMERA) => self.page = Page::Camera,
            UiEvent::Action(A_PAGE_STEREO) => self.page = Page::Stereo,
            UiEvent::Action(A_PAGE_CALIBRATE) => self.page = Page::Calibrate,
            UiEvent::Action(a) if self.calib.owns(*a) => {
                let pair = self.depth.pair_id();
                self.calib.action(*a, self.depth.port_mut(), pair.as_deref());
            }
            UiEvent::Action(a) if self.depth.owns(*a) => {
                self.depth.action(*a);
            }
            UiEvent::Action(a) => {
                self.cams.action(*a);
            }
            UiEvent::Gesture(g) if self.page == Page::Stereo => {
                self.depth.gesture(g);
            }
            UiEvent::Wheel(n) => {
                if self.page == Page::Stereo {
                    self.depth.wheel(*n);
                } else {
                    self.cams.wheel(*n);
                }
            }
            UiEvent::Key(k) if self.page == Page::Camera => {
                if !self.cams.key(*k) && *k == UiKey::Esc {
                    self.cams.close();
                    return Flow::Back;
                }
            }
            UiEvent::Key(UiKey::Esc) => self.page = Page::Camera,
            _ => {}
        }
        Flow::Stay
    }

    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let th = cx.colors();
        let m: Metrics = cx.metrics();
        c.gradient(Rect::new(0.0, 0.0, w, h), th.bg_top, th.bg_bottom);
        let g = m.gutter();
        let specs = [ButtonSpec::new("Camera", A_PAGE_CAMERA, self.page == Page::Camera), ButtonSpec::new("Stereo", A_PAGE_STEREO, self.page == Page::Stereo), ButtonSpec::new("Calibrate", A_PAGE_CALIBRATE, self.page == Page::Calibrate)];
        let end = widgets::button_flow(c, &th, &m, Rect::new(g, g, (w - 2.0 * g).max(0.0), m.control_h() * 2.0), &specs);
        let top = end.bottom + m.gap(Space::Md);
        let body = Rect::new(g, top, (w - 2.0 * g).max(0.0), (h - top - g).max(0.0));
        match self.page {
            Page::Camera => self.cams.draw(c, &th, &m, body),
            Page::Stereo => self.depth.draw(c, &th, &m, body),
            Page::Calibrate => {
                let name = self.depth.pair_name();
                self.calib.draw(c, &th, &m, body, name.as_deref());
            }
        }
    }
}

#[cfg(test)]
mod tests;
