//! MACHINES as an SDK app (F-FLEET-33; docs/development/MULTI-MACHINE-SWITCH-PLAN.md): the Machines switcher of the pair group as a tile of its own. It is
//! the SDK's [`MachinesView`] (the list of computers with their state and small previews, "Show" asks first, the shown computer's picture, the card for a
//! master that asks to see this computer) in a pane of its own, over a [`MachinesPort`] the shell's core gives it. The SAMPLE app embeds the same view as a
//! tab; this app is what Control + Alt + S and the top bar's switch open.
//!
//! * While another computer is shown, every key, text, wheel and pointer event (a finger is the first mouse button) is that computer's, Esc included; the
//!   master's own chords (Control + Alt + Home back, Control + Alt + S the list) are decided by the port and never leave this computer.
//! * With no computer shown, Esc leaves the app.
//! * The app makes no call itself and holds no secret: what is typed on the shown computer goes to the port and is never drawn or logged here.
//!
//! HOW TO REMOVE: delete this crate, its line in the workspace and `crate-layers.txt`, and the tile in `iyakki-apps` (`sdk_apps::MachinesTile`); the switch then
//! opens the SAMPLE app on its Machines pane as before.

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{Mods, UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::machines::{MachinesPort, MemMachines};
use iyakki_ui_sdk::machinesview::MachinesView;
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::tokens::Space;

/// The app id the launcher, the dock and the policy know it by.
pub const ID: &str = "machines";

pub const HINT: &str = "Show a computer · Control + Alt + Home comes back · Control + Alt + S the list · Esc leaves";

/// Every key and click, one per line (the help popup).
pub const HELP: [&str; 4] = [
    "MACHINES shows another computer of your pair group on this one, with this keyboard and mouse (or a finger) driving it. The computer has to be up and has to share its screen.",
    "Show · asks first (y or Allow, n or Deny); the other computer's own person approves the view once",
    "While a computer is shown every key is its own, Esc too. Control + Alt + Home comes back; Control + Alt + S opens this list",
    "A master that asks to see this computer shows as a card here: Allow or Deny. Esc leaves the app when no computer is shown",
];

/// The first action number of the view (it uses `machinesview::ACTIONS` numbers from here).
const A_VIEW: u32 = 100;

pub struct MachinesApp {
    view: MachinesView,
}

impl MachinesApp {
    pub fn new(port: Box<dyn MachinesPort>) -> MachinesApp {
        MachinesApp { view: MachinesView::new(port, A_VIEW) }
    }

    /// The app before it has the core's port (an in-memory port with no computers).
    pub fn empty() -> MachinesApp {
        MachinesApp::new(Box::new(MemMachines::new(vec![])))
    }

    /// The view (for the shell and for tests).
    pub fn view(&self) -> &MachinesView {
        &self.view
    }
}

impl UiApp for MachinesApp {
    fn id(&self) -> &'static str {
        ID
    }

    fn title(&self) -> String {
        "Machines".to_string()
    }

    fn hint(&self) -> String {
        HINT.to_string()
    }

    fn help(&self) -> Vec<String> {
        HELP.iter().map(|s| s.to_string()).collect()
    }

    /// While another computer is shown the pointer is its (a finger is its first mouse button).
    fn wants_pointer(&self) -> bool {
        self.view.viewing()
    }

    /// While another computer is shown every key is its (the modifiers and Home, End, F-keys too).
    fn wants_all_keys(&self) -> bool {
        self.view.viewing()
    }

    fn wants_keyboard(&self) -> bool {
        self.view.viewing()
    }

    fn wants_hover(&self) -> bool {
        true
    }

    /// A finger is told to the host as a finger (`Host::finger`), so a touch on the shown picture is its mouse.
    fn wants_touch(&self) -> bool {
        true
    }

    fn wants_walk(&self) -> bool {
        !self.view.viewing()
    }

    /// The shell took Control + Alt + S while this app is in front: with a computer shown, the chord goes to the port as the keys of the chord (the port decides
    /// it is the master's own, opens the list over the picture and sends nothing to the shown computer); with no computer shown the list is already there.
    fn open_item(&mut self, item: &str) {
        if item == "chord:machines" && self.view.viewing() {
            self.view.event(&UiEvent::KeyMod(UiKey::Char('s'), Mods { shift: false, ctrl: true, alt: true }));
        }
        // the shell took Control + Alt + Home (KI-5995: its key type has no Alt with Home, so the app never saw the chord as keys)
        if item == "chord:back" {
            self.view.chord_back();
        }
    }

    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        match ev {
            // while another computer is shown, every key and pointer event is that computer's (the port keeps the master's chords)
            _ if self.view.event(ev) => {}
            UiEvent::Key(k) if self.view.key(*k) => {}
            UiEvent::Key(UiKey::Esc) => return Flow::Back,
            UiEvent::Action(a) if self.view.owns(*a) => {
                self.view.action(*a);
            }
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
        let body = Rect::new(g, g, (w - 2.0 * g).max(0.0), (h - 2.0 * g).max(0.0));
        let _ = (TypeRole::Body, Space::Md);
        self.view.tick();
        self.view.draw(c, th, &m, body);
    }
}

#[cfg(test)]
mod tests;
