//! The app contract: three required calls. The same source builds native in the shell, as a WASM tile, and into the browser preview.

use crate::canvas::Canvas;
use crate::cx::UiCx;
use crate::desktop::DockStatus;
use crate::event::UiEvent;
use crate::refresh::Refresh;

/// What an app answers to an event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flow {
    Stay,
    /// Leave the app (back to the launcher).
    Back,
}

pub trait UiApp {
    /// The app id (the dock, the launcher and the policy know it by this).
    fn id(&self) -> &'static str;
    fn title(&self) -> String;
    /// A badge and a status line for this app's dock icon, asked after every event.
    fn dock_status(&self) -> Option<DockStatus> {
        None
    }
    /// True while the app has a text field in focus: the host shows the on-screen keyboard (a touch screen has no other way to type) and
    /// takes it away when this turns false. Asked after every event, like [`UiApp::dock_status`].
    fn wants_keyboard(&self) -> bool {
        false
    }
    /// The shell opened this app because another app asked for one thing in it (the K8S tile asks the Terminal for a shell in a pod): plain text,
    /// never a secret. The default does nothing.
    fn open_item(&mut self, _item: &str) {}
    /// One line of key help for the header (the shell shows it above the app). Empty: the host uses its own words for the app.
    fn hint(&self) -> String {
        String::new()
    }
    /// Every key and click the app understands, one per line, for the help popup. Empty: the host splits the hint into its parts.
    fn help(&self) -> Vec<String> {
        Vec::new()
    }
    /// The app wants the shell to open another app on one thing (RADIO asks for the Store's Setup page on the audio add-on): the id of the app
    /// and the item in it, plain text, taken once after an event. The default asks for nothing.
    fn take_request(&mut self) -> Option<(String, String)> {
        None
    }
    /// True when the app draws a hover (a row that lights, a tip) and so wants the pointer's moves. A shell sends the moves, and redraws when the
    /// pointer crosses the edge of a control, only to an app that says so: one that does not costs nothing and behaves as before.
    fn wants_hover(&self) -> bool {
        false
    }
    /// True when the app wants the raw pointer over its pictures (a remote screen: LINUX WINDOW): a press, a drag and a lift over a region of the
    /// role `Image` reach it as `UiEvent::Pointer` (id 0 for the primary button, `event::SECONDARY` for a right click, in the app's own units), and
    /// the moves without a button too. Any other app costs nothing and behaves as before.
    fn wants_pointer(&self) -> bool {
        false
    }
    /// Files are being dragged over the window (`true`) or left it (`false`) (window mode). An app that draws its own drop overlay (the `drop_overlay`
    /// widget, naming where a drop goes) takes the news and answers `true`; the default answers `false` and the shell draws its own.
    fn drop_hover(&mut self, _on: bool) -> bool {
        false
    }
    /// True when the app sends the Alt key on to something else (a remote program), so the shell leaves Alt chords to it.
    fn wants_alt(&self) -> bool {
        false
    }
    /// True when the app handles the finger's own gestures (drag, swipe, long press: a list that follows a finger, a pull to refresh, a menu
    /// from a long press). The desktop shell then tells the host every finger of a touch screen (`Host::finger`) and keeps back the wheel steps
    /// the same finger makes, so the list is not scrolled twice; a tap is still the shell's own click. Any other app costs nothing and behaves as before.
    fn wants_touch(&self) -> bool {
        false
    }
    /// True when the app reads the modifier keys and the keys it was never given: Ctrl and Alt with a key, Shift with Tab or an arrow, Home, End,
    /// Page Up, Page Down and F1 to F12 (`UiEvent::KeyMod`, `UiKey::Home`, ...). Every host (the shell, the browser, the tile) gives those keys only to
    /// an app that says so; any other app is given exactly the keys it always was.
    fn wants_all_keys(&self) -> bool {
        false
    }
    /// The keyboard walk over the named controls of the screen (F-SDK-284): Tab and Shift+Tab move a focus ring over the buttons, links and tabs of the last frame
    /// (a disabled one and a pane-wide backdrop are skipped), Enter or Space use the focused one as a tap does (the app is told the same `Action`), and Esc takes
    /// the ring away before it reaches the app. The host does it, so every target walks the same way; an app says yes when a control must not have a key of its
    /// own (RUNS: Stop, Approve and Deny are the person's own tap or press). Not offered while the app has a text field in focus ([`UiApp::wants_keyboard`]).
    fn wants_walk(&self) -> bool {
        false
    }
    /// The ports the app wants the host to tell it about, and how often (F-SDK-343): the host sends `UiEvent::Refresh(port)` when one is due (the
    /// first time at the first heartbeat, then every `every_ms`, never faster than `refresh::MIN_REFRESH_MS`), so the app does not count heartbeats
    /// itself. Asked at every heartbeat: an app changes the plan by changing its state. The default asks for nothing.
    fn refresh_plan(&self) -> Vec<Refresh> {
        Vec::new()
    }
    /// The chat tools this app offers to the person's assistant while it is open (F-SDK-2480, D-APPTOOLS-01). The shell tells the core the list; the core
    /// merges it into the assistant's with the app's id in front of each name, asks on its own card for a tool with `ask`, and sends a call back to
    /// [`UiApp::run_tool`]. The default offers none.
    fn tool_specs(&self) -> Vec<crate::assistant::ToolSpec> {
        Vec::new()
    }
    /// Run one of the tools listed by [`UiApp::tool_specs`] (`tool` is the app's own name, `args_json` the arguments as JSON text); the answer is a sentence.
    fn run_tool(&mut self, tool: &str, _args_json: &str) -> Result<String, String> {
        Err(format!("this app has no tool {tool}"))
    }
    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow;
    /// Draw the whole frame. Lay it out from `canvas.size()` and `cx.metrics()`.
    fn view(&mut self, canvas: &mut dyn Canvas, cx: &UiCx);
}
