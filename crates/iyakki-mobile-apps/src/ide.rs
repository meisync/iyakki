//! The AI IDE at phone size (EXPERIMENTAL, F-MOB-47): one pane, the agent inbox of the UI SDK (`AgentInboxView`): every run of every
//! workspace with what waits for the person first, the filter chips, the workspace switcher with each workspace's progress, and one
//! agent's conversation with reply, pause, resume, stop and the answer to an approval card in place. The port is handed in: on the phone it
//! is [`crate::remote::RemoteAgents`] (the computer answers), in a test the SDK's in-memory one.
//!
//! The app opens nothing itself: a workspace the person asks to open is handed back ([`IdePhoneApp::take_open`]), and whoever shows the
//! app says where that can be done (the Remote screen). Esc or Back that the inbox does not use leaves the app.

use iyakki_ui_sdk::agentinbox::AgentsPort;
use iyakki_ui_sdk::agentinboxview::AgentInboxView;
use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;

/// The app id.
pub const ID: &str = "ide-phone";
/// The inbox's actions start here.
const A_INBOX: u32 = 1_000;

pub struct IdePhoneApp {
    inbox: AgentInboxView,
}

impl IdePhoneApp {
    pub fn new(port: Box<dyn AgentsPort>) -> IdePhoneApp {
        IdePhoneApp { inbox: AgentInboxView::new(port, A_INBOX) }
    }

    pub fn inbox(&mut self) -> &mut AgentInboxView {
        &mut self.inbox
    }

    /// The folder of a workspace the person asked to open, once.
    pub fn take_open(&mut self) -> Option<String> {
        self.inbox.take_open()
    }

    /// How many runs wait for the person, as the tile's badge says it (empty: none).
    pub fn badge(&self) -> String {
        self.inbox.badge()
    }
}

impl UiApp for IdePhoneApp {
    fn id(&self) -> &'static str {
        ID
    }
    fn title(&self) -> String {
        "AI IDE".into()
    }
    fn wants_keyboard(&self) -> bool {
        self.inbox.wants_keyboard()
    }
    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        match ev {
            UiEvent::Tick => self.inbox.tick(),
            UiEvent::Wheel(d) => self.inbox.wheel(*d),
            UiEvent::Text(t) => self.inbox.text(t),
            // the inbox takes the keys it uses (the list, an open conversation, a question); an Esc it does not use leaves the app
            UiEvent::Key(k) if self.inbox.key(*k) => {}
            UiEvent::Key(UiKey::Esc) => return Flow::Back,
            UiEvent::Action(a) if self.inbox.owns(*a) => {
                self.inbox.action(*a);
            }
            _ => {}
        }
        Flow::Stay
    }
    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let (th, m) = (cx.colors(), cx.metrics());
        c.gradient(Rect::new(0.0, 0.0, w, h), th.bg_top, th.bg_bottom);
        let g = m.gutter();
        self.inbox.draw(c, th, &m, Rect::new(g, g, (w - g - g).max(0.0), (h - g - g).max(0.0)));
    }
}
