use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::phone::PhonePort;
use iyakki_ui_sdk::phoneview::PhoneView;

const PHONE: u32 = 100; // the view owns the numbers PHONE .. PHONE + phoneview::ACTIONS

pub struct PhoneApp {
    phone: PhoneView,
}

impl PhoneApp {
    /// `port` is the core's phone port on a device (the person's chosen phone), `MemPhone` in a test or the preview.
    pub fn new(port: Box<dyn PhonePort>) -> PhoneApp {
        PhoneApp { phone: PhoneView::new(port, PHONE) }
    }
}

impl UiApp for PhoneApp {
    fn id(&self) -> &'static str { "phone-demo" }
    fn title(&self) -> String { "Phone demo".into() }
    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        match ev {
            // reads the phone when it is due; the view has no clock of its own
            UiEvent::Tick => self.phone.tick_at(cx.now_ms),
            UiEvent::Action(a) if self.phone.owns(*a) => { self.phone.action(*a); }
            UiEvent::Wheel(n) => self.phone.wheel(*n),
            UiEvent::Text(t) => { self.phone.text(t); }
            // the view uses Esc to answer No, leave a field and go up a screen; at the top it is the app's
            UiEvent::Key(k) => { if !self.phone.key(*k) && *k == UiKey::Esc { return Flow::Back; } }
            _ => {}
        }
        Flow::Stay
    }
    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let m = cx.metrics();
        let g = m.gutter();
        self.phone.draw(c, cx.colors(), &m, Rect::new(g, g, w - 2.0 * g, h - 2.0 * g));
    }
}
