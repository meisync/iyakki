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
    /// F-SDK-9979: what this app holds that a restart of the screen program can give back through [`UiApp::open_item`] (the day a calendar shows, the
    /// station a radio plays): plain short text the app made itself, never a secret and never typed text (at most 512 bytes, no control characters; the
    /// core drops what is longer). The shell hands it to the core with the list of open apps, also for an app in the background, and the new program gives it
    /// back to the app through `open_item` when it opens the app again. The default holds nothing. An app that uses it starts its text with `state:` so
    /// `open_item` can tell its own text from another app's request.
    fn resume_item(&self) -> Option<String> {
        None
    }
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
    /// True while the app shows something that moves on its own (a spinner, a sliding bar): the shell asks for frames while this is true and needs
    /// none otherwise. Nothing in the app asks for a frame itself.
    fn wants_frames(&self) -> bool {
        false
    }
    /// F-SDK-8906: after the last heartbeat (`UiEvent::Tick`), did anything on the screen change? An app that knows its tick changed nothing answers `false`
    /// and the shell draws it at the slow one-second net instead of the quarter second (the host also counts every event and every refreshed port as a change,
    /// so a `false` can never hide one). The default is `true`: nothing is assumed. To remove: this method, `Host::quiet` and the one-second branch of the tile.
    fn changed_by_tick(&self) -> bool {
        true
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
    /// F-SDK-7908: True when the app wants a right click anywhere in its pane (not only over a picture, as `wants_pointer` does): the shell sends it as
    /// `UiEvent::Pointer` with id `event::SECONDARY`, a press and then a lift, in the app's own units. Nothing else changes for the app (no raw moves, no
    /// primary-button pointer). An app that does not say so costs nothing and behaves as before. To remove: delete this method and the shell's use of it.
    fn wants_secondary(&self) -> bool {
        false
    }
    /// Files are being dragged over the window (`true`) or left it (`false`) (window mode). An app that draws its own drop overlay (the `drop_overlay`
    /// widget, naming where a drop goes) takes the news and answers `true`; the default answers `false` and the shell draws its own.
    fn drop_hover(&mut self, _on: bool) -> bool {
        false
    }
    /// Files or folders were dropped on the window (window mode; F-SDK-2701, F-SDK-2471): the paths of the host computer, already resolved by the shell. `None` (the default): the app
    /// does not take drops and the shell offers its own import. `Some(note)`: the app took them; `note` says what it did or why not ("" when there is nothing more to say). The
    /// app does nothing with a path itself: it hands it to its port, which asks before it replaces anything.
    fn drop_paths(&mut self, _paths: &[String]) -> Option<String> {
        None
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
    /// F-SDK-740 (lane W6-1): true when a fast lift of a finger's up or down drag should go on for a while (a page, a list: the host keeps the drag
    /// going with a speed that dies away, see `Host::finger`). Only for an app whose finger drags scroll; an app that moves a box or a point with
    /// a drag must leave it off. Default false.
    fn wants_fling(&self) -> bool {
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
    /// F-SDK-7495: the second key of the keyboard walk. Ctrl+Tab and F6 (Shift with either goes back) start and move the focus ring over the buttons, links
    /// and tabs of the last frame, Enter then uses the focused one and Esc takes the ring away, **even while a text field has the keyboard** (the plain Tab
    /// belongs to the field or the screen there, so it cannot be the walk's). The host takes these keys before the app: the app is never told them. An app
    /// opts in with this (the default is no: a screen that uses F6 or Ctrl+Tab itself stays as it is). An app that also says [`UiApp::wants_walk`] keeps its
    /// Tab walk. Native shell: F6 only (the shell's key reader has no Ctrl+Tab); the tile ABI and the browser give both.
    fn wants_walk_keys(&self) -> bool {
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
    /// A media key of a keyboard or headset (play or pause, next, previous, stop) pressed while this app is open (F-SDK-233): true when the app used it,
    /// so the shell's own answer (pause, resume, stop the background player) is skipped. The shell maps its key to [`crate::radio::MediaKey`] and calls
    /// this; volume and brightness keys are not media keys and stay the shell's. The default uses none. To remove: delete this method, the Radio
    /// app's impl and the shell tile's forward.
    fn media_key(&mut self, _k: crate::radio::MediaKey) -> bool {
        false
    }
    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow;
    /// Draw the whole frame. Lay it out from `canvas.size()` and `cx.metrics()`.
    fn view(&mut self, canvas: &mut dyn Canvas, cx: &UiCx);
}
