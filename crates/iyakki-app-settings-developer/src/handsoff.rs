//! The Hands-off page as a `SettingsPanel` (deep link `tab:handsoff`; F-IDE-105): the person chooses a workspace from their list and sees the Hands-off
//! view of the AI IDE for it (F-IDE-41: tick secrets by name, the workspace's developer namespace, On or Off, Apply). EVERY change asks: Apply shows the core's
//! question as a card and nothing is written until the person answers Allow (the same hard ask as the chat tool `handsoff_set`); the rules (an
//! administrator only, a trusted dev computer only to switch on, secret NAMES only, a developer namespace only) are the core's and show here as words.
//!
//! The page lists and opens; it holds no setting of its own. The chat tools are the core's `handsoff_status` and `handsoff_set`.
//! Keys: Up and Down choose a workspace, Enter opens it, Esc goes back to the list (and leaves the page from the list).
//! HOW TO REMOVE: delete this file, `handsoff_tests.rs`, the `HandsOffPagePort` block in `ports.rs`, the page name in `lib.rs`, the group entry in the Settings registry.

use iyakki_settings_panel::{Gate, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::handsoffview::HandsOffView;
use iyakki_ui_sdk::size::TypeRole;

use crate::draw::{Ink, Tone};
use iyakki_settings_panel::cards::{self as cards, CardSpec, Ink as CInk, Tone as CTone};
use crate::ports::{HandsOffPagePort, WorkspaceChoice};
use crate::{AREA, GROUP};

/// The words the search finds the page by.
pub const KEYWORDS: &str = "hands-off hands off handsoff unattended agent without asking secrets namespace workspace cards answer automatically";

const A_BACK: u32 = 10;
const A_WS0: u32 = 20;
/// The most workspaces the list shows (the AI IDE's own picker holds as many).
const MAX_LISTED: usize = 64;
/// The Hands-off view's own actions start here (it uses `iyakki_ui_sdk::handsoffview::ACTIONS` numbers).
const A_VIEW: u32 = 1000;

pub struct HandsOffPanel {
    port: Box<dyn HandsOffPagePort>,
    spaces: Option<Result<Vec<WorkspaceChoice>, String>>,
    sel: usize,
    open: Option<(WorkspaceChoice, HandsOffView)>,
    error: Option<String>,
}

impl HandsOffPanel {
    pub fn new(port: Box<dyn HandsOffPagePort>) -> HandsOffPanel {
        HandsOffPanel { port, spaces: None, sel: 0, open: None, error: None }
    }

    /// The name of the workspace whose Hands-off is open (a test).
    pub fn open_name(&self) -> Option<&str> {
        self.open.as_ref().map(|(w, _)| w.name.as_str())
    }

    fn load(&mut self) {
        if self.spaces.is_none() {
            self.spaces = Some(self.port.workspaces());
        }
    }

    fn open_at(&mut self, i: usize) {
        let Some(Ok(list)) = &self.spaces else { return };
        let Some(w) = list.get(i).cloned() else { return };
        match self.port.open(&w.folder) {
            Ok(p) => {
                let mut v = HandsOffView::new(p, A_VIEW);
                v.tick();
                self.error = None;
                self.open = Some((w, v));
            }
            Err(e) => self.error = Some(e),
        }
    }

    fn close(&mut self) {
        self.open = None;
        self.error = None;
        // the list is read again: a workspace may have come or gone while the person was away
        self.spaces = None;
    }
}

impl SettingsPanel for HandsOffPanel {
    fn id(&self) -> &'static str {
        "handsoff"
    }
    fn title(&self) -> String {
        "Hands-off".into()
    }
    fn area(&self) -> &'static str {
        AREA
    }
    fn group(&self) -> &'static str {
        GROUP
    }
    fn keywords(&self) -> &'static str {
        KEYWORDS
    }
    fn gate(&self) -> Gate {
        // only an administrator may set Hands-off: the page is hidden from everyone else (the AI IDE's own entry says why in words)
        Gate::ADMIN
    }
    fn port(&self) -> &'static str {
        "HandsOffPagePort"
    }

    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        if matches!(ev, UiEvent::Tick) {
            self.load();
        }
        if let Some((_, v)) = self.open.as_mut() {
            match ev {
                UiEvent::Tick => v.tick(),
                UiEvent::Wheel(d) => v.wheel(*d),
                UiEvent::Text(t) => {
                    v.text(t);
                }
                // the view takes the keys it uses (typing a namespace, y and n on the card); an Esc it does not use goes back to the list
                UiEvent::Key(k) if v.key(*k) => {}
                UiEvent::Key(UiKey::Esc) => self.close(),
                UiEvent::Action(A_BACK) => self.close(),
                UiEvent::Action(a) if v.owns(*a) => {
                    v.action(*a);
                }
                _ => {}
            }
            return Flow::Stay;
        }
        let count = match &self.spaces {
            Some(Ok(l)) => l.len().min(MAX_LISTED),
            _ => 0,
        };
        match ev {
            UiEvent::Key(UiKey::Esc) => return Flow::Back,
            UiEvent::Key(UiKey::Down) if count > 0 => self.sel = (self.sel + 1).min(count - 1),
            UiEvent::Key(UiKey::Up) => self.sel = self.sel.saturating_sub(1),
            UiEvent::Key(UiKey::Enter) if count > 0 => self.open_at(self.sel),
            UiEvent::Action(a) if (A_WS0..A_WS0 + MAX_LISTED as u32).contains(a) => {
                self.sel = (*a - A_WS0) as usize;
                self.open_at(self.sel);
            }
            _ => {}
        }
        Flow::Stay
    }

    fn view(&mut self, canvas: &mut dyn Canvas, cx: &UiCx) {
        self.load();
        let (w, h) = canvas.size();
        let th = *cx.colors();
        let m = cx.metrics();
        let ink = Ink { th: &th, m: &m };
        let g = m.gutter();
        let (x, cw) = (g, (w - 2.0 * g).max(0.0));
        let mut y = ink.section(canvas, x, 0.0, cw, "Hands-off");
        y = ink.para(canvas, x, y, cw, "Hands-off lets the agent of a workspace use the secrets you name, and answer cards in its own developer namespace, without asking you. Every change asks you first.", TypeRole::Small, Tone::Muted, TextStyle::Regular);
        if let Some(e) = &self.error {
            y = ink.para(canvas, x, y, cw, e, TypeRole::Small, Tone::Bad, TextStyle::Regular);
        }
        if let Some((ws, v)) = self.open.as_mut() {
            y = ink.buttons(canvas, x, y, cw, &[("All workspaces".to_string(), A_BACK, false)]);
            y = ink.line(canvas, x, y, cw, &format!("Workspace: {}", ws.name), Tone::Text, TextStyle::Bold);
            v.draw(canvas, &th, &m, Rect::new(x, y, cw, (h - y).max(0.0)));
            return;
        }
        match &self.spaces {
            Some(Ok(list)) if list.is_empty() => {
                ink.para(canvas, x, y, cw, "No workspace of yours is listed yet. Open one in the AI IDE and it appears here.", TypeRole::Small, Tone::Muted, TextStyle::Regular);
            }
            Some(Ok(list)) => {
                for (i, w) in list.iter().take(MAX_LISTED).enumerate() {
                    let spec = CardSpec { name: w.name.clone(), badges: Vec::new(), state: w.folder.clone(), tone: CTone::Muted, switch: None, body: A_WS0 + i as u32, buttons: vec![("Open".into(), A_WS0 + i as u32, true)], menu: 0, menu_items: Vec::new(), menu_open: false, expanded: false, focused: i == self.sel, details: Vec::new(), progress: None };
                    y = cards::draw(CInk { th: &th, m: &m }, canvas, x, y, cw, &spec);
                }
            }
            Some(Err(e)) => {
                ink.para(canvas, x, y, cw, e, TypeRole::Small, Tone::Warn, TextStyle::Regular);
            }
            None => {}
        }
    }
}
