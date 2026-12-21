use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::UiEvent;
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::stereo::StereoPort;
use iyakki_ui_sdk::stereoview::StereoView;

const STEREO: u32 = 700; // the view uses STEREO .. STEREO + stereoview::ACTIONS

pub struct DepthApp {
    depth: StereoView,
    now_ms: u64,
}

impl DepthApp {
    pub fn new(port: Box<dyn StereoPort>) -> DepthApp {
        // the pictures come from a camera view the person allowed (a CameraView beside this one); without it the view says so
        DepthApp { depth: StereoView::new(port, STEREO), now_ms: 0 }
    }
}

impl UiApp for DepthApp {
    fn id(&self) -> &'static str { "depth-demo" }
    fn title(&self) -> String { "Depth demo".into() }
    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        match ev {
            UiEvent::Tick => { self.now_ms += 33; self.depth.tick(self.now_ms); }
            UiEvent::Action(a) if self.depth.owns(*a) => { self.depth.action(*a); }
            UiEvent::Gesture(g) => { self.depth.gesture(g); }
            UiEvent::Wheel(n) => { self.depth.wheel(*n); }
            _ => {}
        }
        Flow::Stay
    }
    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let m = cx.metrics();
        let g = m.gutter();
        self.depth.draw(c, cx.colors(), &m, Rect::new(g, g, w - 2.0 * g, h - 2.0 * g));
    }
}
