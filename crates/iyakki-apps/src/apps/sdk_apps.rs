//! USAGE (the pilot of moving the native tiles onto the SDK) is mounted here too, and unlike EDIT and CLI it has no switch: it is the one USAGE
//! screen, the older tile (`iyakki-tile-usage`, adapter `usage.rs`) stays in the tree until the parity list in
//! docs/development/SDK-MIGRATION-TEMPLATE.md is closed.
//!
//! EDIT and CLI written on the UI SDK, in the shell (F-SDK-34): the apps are the crates `iyakki-app-edit` and `iyakki-app-terminal`; this file
//! is the shell side they share, the same as SAMPLE's (`sample.rs`): shell events become SDK events (and the touch screen's pinch becomes the
//! SDK's pinch gesture, which changes the text size), the SDK's frame is drawn on the screen through the raster canvas, and the first time the
//! tile gets the session its ports become the core's (the person's own files, assistant and terminal, the dock, the wallpaper and the app's own
//! kept text size). The old EDIT and CLI screens stay; the person chooses the SDK version (`iyakki_shared::sdkapps`, Settings -> Appearance or
//! the chat tool `display_sdk_apps_set`) and the shell then opens this tile under the same app id, so the policy, the dock, the launcher and
//! the audit are the old app's own.

use iyakki_app_calendar::CalendarApp;
use iyakki_app_chat::ChatApp;
use iyakki_app_checkup::CheckupApp as CheckupSdkApp;
use iyakki_app_system::SystemApp as SystemSdkApp;
use iyakki_app_mesh::MeshApp as MeshSdkApp;
use iyakki_app_rag::RagApp as RagSdkApp;
use iyakki_app_inbox::InboxApp as InboxSdkApp;
use iyakki_app_git::GitApp as GitSdkApp;
use iyakki_app_dash::DashApp as DashSdkApp;
use iyakki_app_board::BoardApp as BoardSdkApp;
use iyakki_app_k8s::K8sApp as K8sSdkApp;
use iyakki_app_devtools::DevToolsApp;
use iyakki_app_disks::DisksApp as SdkDisksApp;
use iyakki_app_doctor::DoctorApp;
use iyakki_app_pdf::PdfApp as SdkPdfApp;
use iyakki_app_edit::EditApp;
use iyakki_app_learn::LearnApp as LearnSdkApp;
use iyakki_app_lab::LabApp as LabSdkApp;
use iyakki_app_voice::VoiceApp as VoiceSdkApp;
use iyakki_app_store::StoreApp as StoreSdkApp;
use iyakki_app_tales::TalesApp as TalesSdkApp;
use iyakki_app_firewall::FirewallApp;
use iyakki_app_files::FilesApp;
use iyakki_app_hostfiles::HostFilesApp;
use iyakki_app_cameras::CamerasApp;
use iyakki_app_linuxwin::LinuxWinApp;
use iyakki_app_radio::RadioApp;
use iyakki_app_remotefiles::RemoteFilesApp as SdkRemoteFilesApp;
use iyakki_app_scan::ScanApp as SdkScanApp;
use iyakki_app_runlog::RunLogApp;
use iyakki_app_runs::RunsApp;
use iyakki_app_flows::FlowsApp as FlowsSdkApp;
use iyakki_app_settings::SettingsHostApp;
use iyakki_app_terminal::CliApp;
use iyakki_app_usage::UsageApp;
use iyakki_app_widgets::WidgetsApp;
use iyakki_core_api::Core;
use iyakki_ui_sdk::app::{Flow as UiFlow, UiApp};
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper, Screen};
use iyakki_ui_sdk::event::{Gesture, Mods, UiEvent, UiKey};
use iyakki_ui_sdk::files::MemFiles;
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::ports::{check_key, PortError, StoragePort};
use iyakki_ui_sdk::raster::RasterCanvas;
use iyakki_ui_sdk::terminal::MemTerminal;
use iyakki_ui_sdk::usage::{Range, Scope, Series, UsageError, UsagePort};
use std::sync::Arc;

use super::sample::{look_now, type_now, CoreDock, CoreTerminalPort, CoreWallpaper, SampleTile};
use super::{App, AppCx, Flow};
use crate::gfx::{Gfx, Icon};
use crate::ui::{Event, Key, Nav, TouchPhase, R};

/// What the shell says about the app: the old app's own title, icon and colour, so the tile is the same app to the person.
struct Look {
    title: &'static str,
    icon: Icon,
    accent: [u8; 4],
    hint: &'static str,
}

/// The app's kept text (the text size) in the core's app data for this person, under the app's own id.
pub struct AppStorage {
    core: Arc<dyn Core>,
    user: String,
    app: &'static str,
}

impl AppStorage {
    pub fn new(core: Arc<dyn Core>, user: &str, app: &'static str) -> AppStorage {
        AppStorage { core, user: user.to_string(), app }
    }
}

impl StoragePort for AppStorage {
    fn get(&mut self, key: &str) -> Option<String> {
        self.core.app_data().get(&self.user, self.app, key)
    }
    fn set(&mut self, key: &str, value: &str) -> Result<(), PortError> {
        check_key(key)?;
        self.core.app_data().set(&self.user, self.app, key, value).map_err(|e| if e.contains("256") { PortError::TooBig } else { PortError::Denied })
    }
    fn remove(&mut self, key: &str) -> Result<(), PortError> {
        self.core.app_data().remove(&self.user, self.app, key).map_err(|_| PortError::Denied)
    }
    fn keys(&mut self) -> Vec<String> {
        self.core.app_data().keys(&self.user, self.app)
    }
}

/// A key of the shell as the SDK's key and the modifiers held, for an app that says `wants_all_keys` (F-SDK-342): Ctrl and Alt with a letter (the
/// letter in lower case, Shift as a modifier when the letter came as a capital), Shift with Tab (`BackTab`) and with the arrows, Home, End, Page Up,
/// Page Down and F1 to F12. A key the SDK has no name for is `None`.
pub(super) fn key_parts(k: &Key) -> Option<(UiKey, Mods)> {
    let lower = |c: char, m: Mods| (UiKey::Char(c.to_ascii_lowercase()), Mods { shift: c.is_ascii_uppercase(), ..m });
    Some(match k {
        Key::Char(c) => (UiKey::Char(*c), Mods::NONE),
        Key::Ctrl(c) => lower(*c, Mods::CTRL),
        Key::Alt(c) => lower(*c, Mods::ALT),
        Key::Enter => (UiKey::Enter, Mods::NONE),
        Key::Backspace => (UiKey::Backspace, Mods::NONE),
        Key::Delete => (UiKey::Delete, Mods::NONE),
        Key::Tab => (UiKey::Tab, Mods::NONE),
        Key::BackTab => (UiKey::Tab, Mods::SHIFT),
        Key::CtrlTab { back } => (UiKey::Tab, Mods { shift: *back, ctrl: true, alt: false }),
        Key::Esc => (UiKey::Esc, Mods::NONE),
        Key::Up => (UiKey::Up, Mods::NONE),
        Key::Down => (UiKey::Down, Mods::NONE),
        Key::Left => (UiKey::Left, Mods::NONE),
        Key::Right => (UiKey::Right, Mods::NONE),
        Key::Home => (UiKey::Home, Mods::NONE),
        Key::End => (UiKey::End, Mods::NONE),
        Key::PageUp => (UiKey::PageUp, Mods::NONE),
        Key::PageDown => (UiKey::PageDown, Mods::NONE),
        Key::F(n) if (1..=12).contains(n) => (UiKey::F(*n), Mods::NONE),
        Key::Nav { nav, shift, ctrl } => {
            let k = match nav {
                Nav::Left => UiKey::Left,
                Nav::Right => UiKey::Right,
                Nav::Up => UiKey::Up,
                Nav::Down => UiKey::Down,
                Nav::Home => UiKey::Home,
                Nav::End => UiKey::End,
                Nav::PageUp => UiKey::PageUp,
                Nav::PageDown => UiKey::PageDown,
            };
            (k, Mods { shift: *shift, ctrl: *ctrl, alt: false })
        }
        _ => return None,
    })
}

/// F-SDK-7488: how often (ms) the shell has to draw an SDK app whose screen is not moving: only a safety net, since a change asks for its own frame.
const IDLE_REDRAW_MS: u64 = 250;
/// F-SDK-8906: the net of an app that says its last tick changed nothing (`UiApp::changed_by_tick`) and that nothing moves: five seconds (KI-32201: it was one
/// second, 15 percent of a core at 4K on the Mac mini 2018; a change, the clock's minute included, asks for its own frame).
const QUIET_REDRAW_MS: u64 = 5000;

/// One SDK app as the shell's tile.
pub struct SdkAppTile<A: UiApp> {
    host: Host<A>,
    look: Look,
    /// Makes the app with the core's ports for this person (once, when the tile has seen the session).
    make: fn(&AppCx, &str) -> A,
    /// An app whose port must ask the shell to open another place with a detail (Settings -> Firewall) is made with the tile's request slot too.
    make_asked: Option<fn(&AppCx, &str, &Asked) -> A>,
    /// An app the AI IDE hosts for one workspace folder (Board, Features): made with that folder, which is the tile's own and never rides in the shared request slot
    /// (the shell's `take_jump` empties that slot every heartbeat, and a tile bound after it lost its folder and drew the first workspace: KI-45520, KI-48260).
    make_in: Option<fn(&AppCx, &str, &str) -> A>,
    folder: String,
    bound: bool,
    shape: (u32, u32, f32),
    /// Where the app was drawn last (the pinch is told in screen pixels; the app wants its own units).
    area: R,
    started: std::time::Instant,
    asked: Asked,
    /// The last place of the pointer told to the app (whole pixels), so a still pointer sends nothing: moves are rate limited by position.
    moved: Option<(i32, i32)>,
    /// A finger of the touch screen is down and was given to the host (`Event::Touch`): the wheel steps it makes are the drag's own, so they
    /// are kept back (the list is scrolled once).
    finger: bool,
    /// Where the pane was and how big when the finger came down: a pane that moved or changed size mid-drag cancels the finger.
    finger_pane: Option<(R, (u32, u32, f32))>,
    /// Where the app's picture (a region of the role `Image`) was drawn last, in the app's units: the place a press over it is measured from
    /// (only for an app that says `wants_pointer`).
    surface: Option<iyakki_ui_sdk::geom::Rect>,
    /// KI-26001: the scroll bars drawn last (the id of the region and its place in pixels): a press on one is told with its place, which the host's scroll area needs
    /// to tell a click below the thumb from a grab of the thumb.
    bars: Vec<(usize, R)>,
    /// F-SDK-443: the slider tracks drawn last (id and place in pixels): a finger that comes down on one drags the slider, not the page.
    sliders: Vec<(usize, R)>,
    /// The finger that is down is on a slider track: the host is told the pointer, not the finger.
    slider_finger: Option<usize>,
    /// A press on a scroll bar is held: the `AreaAt` the shell repeats while the pointer moves are the drag of the thumb, the lift ends it.
    bar_held: bool,
    /// KI-31000: the primary button is down over the text of an app that selects text (`UiApp::wants_text_select`); its lift is given to the app.
    text_held: bool,
    /// Lane lvfix2: the pointer moved while a text selection was held, so the highlight must be drawn at the next heartbeat (the shell draws a frame for a plain move only when it crosses a control).
    drag_dirty: bool,
}

/// What an app asked the shell to open: the app id, or the app id and a detail with a tab between them (Settings, `tab:firewall`).
pub(super) type Asked = Arc<std::sync::Mutex<Option<String>>>;

impl<A: UiApp> SdkAppTile<A> {
    fn with(app: A, look: Look, make: fn(&AppCx, &str) -> A) -> SdkAppTile<A> {
        let host = Host::new(app, look_now(), Arrangement::single(1280, 720), Box::new(MemDock::knowing(&[])), Box::new(MemWallpaper::default()));
        SdkAppTile { host, look, make, make_asked: None, make_in: None, folder: String::new(), bound: false, shape: (1280, 720, 1.0), area: R { x: 0.0, y: 0.0, w: 1280.0, h: 720.0 }, started: std::time::Instant::now(), asked: Default::default(), moved: None, finger: false, finger_pane: None, surface: None, bars: Vec::new(), sliders: Vec::new(), slider_finger: None, bar_held: false, text_held: false, drag_dirty: false }
    }

    fn bind(&mut self, cx: &AppCx) {
        if self.bound {
            return;
        }
        self.bound = true;
        let user = cx.session.user.clone();
        if user.is_empty() {
            return;
        }
        self.host.app = match (self.make_in, self.make_asked) {
            (Some(make), _) => make(cx, &user, &self.folder),
            (None, Some(make)) => make(cx, &user, &self.asked),
            (None, None) => (self.make)(cx, &user),
        };
        self.host.dock = Box::new(CoreDock { core: cx.core.clone(), cx: cx.clone(), asked: self.asked.clone() });
        self.host.wallpaper = Box::new(CoreWallpaper { core: cx.core.clone(), cx: cx.clone() });
    }

    /// The SDK event for a shell event: the usual ones (`SampleTile::map`), and the touch screen's pinch in the app's own units.
    fn map(&self, ev: &Event) -> Option<UiEvent> {
        match ev {
            Event::Pinch { scale_milli, x, y } => Some(UiEvent::Gesture(Gesture::Pinch { scale: *scale_milli as f32 / 1000.0, x: (*x as f32 - self.area.x) / self.shape.2, y: (*y as f32 - self.area.y) / self.shape.2 })),
            Event::PinchEnd { scale_milli } => Some(UiEvent::Gesture(Gesture::PinchEnd { scale: *scale_milli as f32 / 1000.0 })),
            other => SampleTile::map(other),
        }
    }

    /// The finger of a touch screen, in the app's own units. It goes to the host only when the app asked for fingers and the finger came down
    /// on this pane; a finger that began elsewhere (the top bar, another pane) is never given to the app, and a move or lift without a down
    /// of ours is dropped. The host makes no tap of it (the shell's click does).
    fn touch(&mut self, phase: TouchPhase, x: i32, y: i32) {
        use iyakki_ui_sdk::event::Phase;
        if !self.host.wants_touch() {
            return;
        }
        let t_ms = self.started.elapsed().as_millis() as u64;
        let (px, py) = ((x as f32 - self.area.x) / self.shape.2, (y as f32 - self.area.y) / self.shape.2);
        // F-SDK-443: a finger that comes down on a slider track is the slider's: the app is told the pointer (press, moves, lift) and the page is not dragged by it
        if self.slider_finger.is_some() {
            let ph = match phase {
                TouchPhase::Down | TouchPhase::Move => Phase::Move,
                TouchPhase::Up => Phase::Up,
                TouchPhase::Cancel => Phase::Cancel,
            };
            if matches!(phase, TouchPhase::Up | TouchPhase::Cancel) {
                self.slider_finger = None;
            }
            self.host.event(&UiEvent::Pointer(iyakki_ui_sdk::event::Pointer { id: 1, x: px, y: py, phase: ph, t_ms }));
            return;
        }
        if phase == TouchPhase::Down && !self.finger {
            if let Some((id, _)) = self.sliders.iter().find(|(_, r)| r.contains(x, y)).copied() {
                self.slider_finger = Some(id);
                self.host.event(&UiEvent::Pointer(iyakki_ui_sdk::event::Pointer { id: 1, x: px, y: py, phase: Phase::Down, t_ms }));
                return;
            }
        }
        match phase {
            TouchPhase::Down => {
                if self.finger {
                    self.host.finger(px, py, Phase::Cancel, t_ms);
                    self.finger = false;
                }
                if self.area.contains(x, y) {
                    self.host.take_long_press();
                    self.host.finger(px, py, Phase::Down, t_ms);
                    self.finger = true;
                    self.finger_pane = Some((self.area, self.shape));
                }
            }
            TouchPhase::Move if self.finger => {
                self.host.finger(px, py, Phase::Move, t_ms);
            }
            TouchPhase::Up if self.finger => {
                self.finger = false;
                self.host.finger(px, py, Phase::Up, t_ms);
            }
            TouchPhase::Cancel if self.finger => {
                self.finger = false;
                self.host.finger(px, py, Phase::Cancel, t_ms);
            }
            _ => {}
        }
    }

    /// The app, for a test.
    pub fn app(&self) -> &A {
        &self.host.app
    }
}

impl<A: UiApp> App for SdkAppTile<A> {
    fn title(&self) -> &'static str {
        self.look.title
    }
    fn icon(&self) -> Icon {
        self.look.icon
    }
    fn accent(&self) -> [u8; 4] {
        self.look.accent
    }
    /// KI-26600: the page the app says is on show (empty for an app without pages), for `iyakki dev state`.
    fn page(&self) -> String {
        self.host.app.page()
    }
    fn hint(&self) -> String {
        // the app's own words when it has them, else the shell's line for the tile
        let h = self.host.app.hint();
        if h.is_empty() { self.look.hint.into() } else { h }
    }
    fn help(&self) -> Vec<String> {
        let h = self.host.app.help();
        if h.is_empty() { self.hint().split(" · ").map(str::to_string).collect() } else { h }
    }
    fn wants_keyboard(&self) -> bool {
        self.host.wants_keyboard()
    }
    /// KI-31101: the shell's right-click menu is what a real mouse (and `dev input rightclick`) opens, and it never sends the right button to the tile; an app that
    /// selects words gets its Copy (while words are selected) and Select all in that menu, carried out as Ctrl+C and Ctrl+A. To remove: this method.
    fn context_items(&mut self, _x: i32, _y: i32) -> Vec<crate::ctxmenu::Item> {
        use crate::ctxmenu::{Item, COPY, SELECT_ALL};
        match self.host.text_selected() {
            Some(sel) => vec![Item::new(COPY, "Copy", "Ctrl+C").enabled(sel), Item::new(SELECT_ALL, "Select all", "Ctrl+A")],
            None => Vec::new(),
        }
    }
    /// F-SDK-7488: the shell draws this app at the frame rate (33 ms) only while the app says something on its screen moves (`UiApp::wants_frames`), and at the
    /// slow safety rate otherwise: an event, a tick that changed something or a pointer move still asks for its own frame. To remove: delete this method (the
    /// trait default is the shell's 100 ms net).
    fn idle_redraw_ms(&self) -> u64 {
        if self.host.wants_frames() {
            33
        } else if self.host.quiet() {
            QUIET_REDRAW_MS
        } else {
            IDLE_REDRAW_MS
        }
    }
    /// The app's chat tools once it has its ports (before that it is a placeholder with no person behind it and offers none).
    fn app_tools(&self) -> Vec<(&'static str, iyakki_ui_sdk::assistant::ToolSpec)> {
        if !self.bound {
            return Vec::new();
        }
        let id = self.host.app.id();
        self.host.app.tool_specs().into_iter().map(|t| (id, t)).collect()
    }
    fn run_app_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        if !self.bound {
            return Err("the app is not ready".into());
        }
        self.host.app.run_tool(tool, args_json)
    }
    /// F-SDK-233: a play, pause, next, previous or stop key reaches the open app through `UiApp::media_key`; true when the app used it, so the shell's
    /// own answer is skipped. The volume and brightness keys are not media keys: they stay the shell's.
    fn media_key(&mut self, k: crate::fnkeys::FnKey, _cx: &AppCx) -> bool {
        use crate::fnkeys::FnKey;
        use iyakki_ui_sdk::radio::MediaKey;
        if !self.bound {
            return false;
        }
        let key = match k {
            FnKey::PlayPause => MediaKey::PlayPause,
            FnKey::Next => MediaKey::Next,
            FnKey::Prev => MediaKey::Prev,
            FnKey::Stop => MediaKey::Stop,
            _ => return false,
        };
        self.host.app.media_key(key)
    }
    fn wants_touch(&self) -> bool {
        self.host.wants_touch()
    }
    /// KI-41400: a mouse drag is a finger's for an app that says so (the SDK graph). To remove: this method, `Host::wants_mouse_drag` and the shell's `mouse_drag_event`.
    fn wants_mouse_drag(&self) -> bool {
        self.host.wants_mouse_drag()
    }
    /// KI-35600: the right button over the picture of an app that wants the raw pointer (a remote program) is the app's: `Event::MouseRight` reaches it
    /// there and the shell opens none of its own menu. Elsewhere in the pane the shell's menu stays. To remove: this method and the shell's `app_owns_right_click`.
    fn owns_right_click(&self, x: i32, y: i32) -> bool {
        let (px, py) = ((x as f32 - self.area.x) / self.shape.2, (y as f32 - self.area.y) / self.shape.2);
        self.host.wants_pointer() && self.surface.is_some_and(|r| r.contains(px, py))
    }
    fn wants_alt(&self) -> bool {
        self.host.wants_alt()
    }
    fn wants_walk(&self) -> bool {
        self.host.wants_walk_keys()
    }
    fn take_long_press(&mut self) -> bool {
        self.host.take_long_press()
    }
    fn drag_hover(&mut self, on: bool) -> bool {
        self.host.app.drop_hover(on)
    }
    /// F-SDK-2701, F-SDK-2471: an app that takes drops (`UiApp::drop_paths`) gets the dropped paths and the shell opens no import dialog of its own; any other app keeps the default.
    fn on_drop(&mut self, paths: &[std::path::PathBuf], _cx: &AppCx) -> super::DropAction {
        let paths: Vec<String> = paths.iter().map(|p| p.to_string_lossy().into_owned()).collect();
        match self.host.app.drop_paths(&paths) {
            None => super::DropAction::Uploads,
            Some(note) if note.is_empty() => super::DropAction::Taken,
            Some(note) => super::DropAction::Ignore(note),
        }
    }
    fn advance_clock(&mut self, ms: u64) {
        let back = std::time::Duration::from_millis(ms);
        self.started = self.started.checked_sub(back).unwrap_or(self.started);
    }
    /// A finger drag already scrolls what is under it through the host's gestures: its wheel steps are taken here and dropped, so a list is not
    /// scrolled twice. Every other wheel step (a wheel, a touchpad, a finger of an app that did not ask) goes the usual way.
    fn scroll_px(&mut self, _px: i32, _cx: &AppCx) -> bool {
        self.finger
    }
    fn place(&mut self, w: f32, h: f32, view: &str, index: usize, count: usize) {
        let pane = iyakki_ui_sdk::desktop::Pane { screen: self.host.pane.screen, view: view.to_string(), w, h };
        self.host.place(pane, iyakki_ui_sdk::desktop::ViewInfo { name: view.to_string(), index, count });
    }
    fn open_item(&mut self, item: &str, cx: &AppCx) {
        self.bind(cx);
        self.host.app.open_item(item);
    }
    /// F-SDK-9979: what the app holds for a restart of the screen program (its own state text), asked for the resume ticket also while it is in the background.
    fn resume_item(&self) -> Option<String> {
        self.host.app.resume_item()
    }
    /// Lane lvfix2: a selection of words being dragged is drawn at the next heartbeat (once per change).
    fn wants_redraw(&mut self) -> bool {
        std::mem::take(&mut self.drag_dirty)
    }
    fn take_request(&mut self) -> Option<(String, String)> {
        self.host.app.take_request()
    }
    fn take_jump(&mut self) -> Option<(String, String)> {
        self.asked.lock().unwrap_or_else(|e| e.into_inner()).take().map(|a| match a.split_once('\t') {
            Some((app, item)) => (app.to_string(), item.to_string()),
            None => (a, String::new()),
        })
    }
    fn handle(&mut self, ev: &Event, cx: &AppCx) -> Flow {
        self.bind(cx);
        let flow = match ev {
            // KI-26001: a press on the scroll bar, with its place: the pointer the scroll area reads (the first is the press, those the shell repeats while the button is
            // held are the moves of the thumb), and the lift lets go of it
            Event::AreaAt(id, x, y) if self.bars.iter().any(|(b, _)| b == id) => self.bars.iter().find(|(b, _)| b == id).map(|(_, r)| {
                let (px, py) = ((r.x + *x - self.area.x) / self.shape.2, (r.y + *y - self.area.y) / self.shape.2);
                let phase = if self.bar_held { iyakki_ui_sdk::event::Phase::Move } else { iyakki_ui_sdk::event::Phase::Down };
                self.bar_held = true;
                let t_ms = self.started.elapsed().as_millis() as u64;
                self.host.event(&UiEvent::Pointer(iyakki_ui_sdk::event::Pointer { id: 0, x: px, y: py, phase, t_ms }))
            }),
            Event::MouseUp(x, y) if self.bar_held => {
                self.bar_held = false;
                let (px, py) = ((*x as f32 - self.area.x) / self.shape.2, (*y as f32 - self.area.y) / self.shape.2);
                let t_ms = self.started.elapsed().as_millis() as u64;
                self.host.event(&UiEvent::Pointer(iyakki_ui_sdk::event::Pointer { id: 0, x: px, y: py, phase: iyakki_ui_sdk::event::Phase::Up, t_ms }));
                None
            }
            // KI-31000: a press the shell gave to no control (the shell sends `MouseDown` only then), over the pane of an app that selects text, begins a
            // selection: the host reads it with the moves that follow and the lift, so a drag, a double click and a triple click reach the text
            Event::MouseDown(x, y) if self.host.wants_text_select() && self.area.contains(*x, *y) => {
                self.text_held = true;
                let (px, py) = ((*x as f32 - self.area.x) / self.shape.2, (*y as f32 - self.area.y) / self.shape.2);
                let t_ms = self.started.elapsed().as_millis() as u64;
                Some(self.host.mouse(px, py, iyakki_ui_sdk::event::Phase::Down, t_ms))
            }
            Event::MouseUp(x, y) if self.text_held => {
                self.text_held = false;
                self.drag_dirty = true;
                let (px, py) = ((*x as f32 - self.area.x) / self.shape.2, (*y as f32 - self.area.y) / self.shape.2);
                let t_ms = self.started.elapsed().as_millis() as u64;
                Some(self.host.mouse(px, py, iyakki_ui_sdk::event::Phase::Up, t_ms))
            }
            // hover (F-SDK-341): only an app that draws one is sent the pointer, in its own units; leaving the pane clears it
            Event::MouseMove(x, y) if self.host.wants_hover() || self.host.wants_pointer() => {
                if self.moved != Some((*x, *y)) {
                    self.moved = Some((*x, *y));
                    self.drag_dirty |= self.text_held;
                    let (px, py) = ((*x as f32 - self.area.x) / self.shape.2, (*y as f32 - self.area.y) / self.shape.2);
                    if self.area.contains(*x, *y) {
                        let t_ms = self.started.elapsed().as_millis() as u64;
                        self.host.mouse(px, py, iyakki_ui_sdk::event::Phase::Move, t_ms);
                    } else {
                        self.host.pointer_left();
                    }
                }
                None
            }
            // the raw pointer over the app's picture (a remote screen): the press with its place, the lift, and the right button
            Event::AreaAt(_, x, y) if self.host.wants_pointer() => self.surface.map(|r| {
                let (px, py) = (r.x + *x / self.shape.2, r.y + *y / self.shape.2);
                let t_ms = self.started.elapsed().as_millis() as u64;
                self.host.event(&UiEvent::Pointer(iyakki_ui_sdk::event::Pointer { id: 0, x: px, y: py, phase: iyakki_ui_sdk::event::Phase::Down, t_ms }))
            }),
            Event::MouseUp(x, y) if self.host.wants_pointer() => {
                let (px, py) = ((*x as f32 - self.area.x) / self.shape.2, (*y as f32 - self.area.y) / self.shape.2);
                let t_ms = self.started.elapsed().as_millis() as u64;
                Some(self.host.event(&UiEvent::Pointer(iyakki_ui_sdk::event::Pointer { id: 0, x: px, y: py, phase: iyakki_ui_sdk::event::Phase::Up, t_ms })))
            }
            Event::MouseRight(x, y) if self.host.wants_pointer() || self.host.wants_secondary() => {
                let (px, py) = ((*x as f32 - self.area.x) / self.shape.2, (*y as f32 - self.area.y) / self.shape.2);
                let t_ms = self.started.elapsed().as_millis() as u64;
                let p = |phase| UiEvent::Pointer(iyakki_ui_sdk::event::Pointer { id: iyakki_ui_sdk::event::SECONDARY, x: px, y: py, phase, t_ms });
                self.host.event(&p(iyakki_ui_sdk::event::Phase::Down));
                Some(self.host.event(&p(iyakki_ui_sdk::event::Phase::Up)))
            }
            // the keys beyond the plain ones go to an app that asked for them, through the host's one gate; any other app keeps the older map below
            Event::Key(k) if self.host.wants_all_keys() => key_parts(k).map(|(uk, m)| self.host.key(uk, m)),
            // F-SDK-7495: an app that opted in to the second walk key is given F6 (the shell's key reader has no Ctrl+Tab) and no other extended key
            Event::Key(Key::F(6)) if self.host.wants_walk_keys() => Some(self.host.key(UiKey::F(6), Mods::NONE)),
            // F-SDK-9947: and Ctrl+Tab, which the shell's key reader makes for such an app (`wants_walk`)
            Event::Key(Key::CtrlTab { back }) if self.host.wants_walk_keys() => Some(self.host.key(UiKey::Tab, Mods { shift: *back, ctrl: true, alt: false })),
            // KI-9700: Shift+Tab is the walk's way back; the older map has no key for it (an app that does not walk never hears it, as before)
            Event::Key(Key::BackTab) if self.host.wants_walk() => Some(self.host.event(&UiEvent::KeyMod(UiKey::Tab, Mods::SHIFT))),
            Event::Tick => Some(self.host.tick(self.started.elapsed().as_millis() as u64)),
            Event::Touch(phase, x, y) => {
                self.touch(*phase, *x, *y);
                None
            }
            // the wheel steps of a finger that is dragging (the shell turns them into notches when a menu is over the pane) are the drag's own
            Event::Scroll(_) if self.finger => None,
            _ => self.map(ev).map(|e| self.host.event(&e)),
        };
        match flow {
            Some(UiFlow::Back) => Flow::Back,
            _ => Flow::Stay,
        }
    }
    fn list_frame(&mut self, w: f32, h: f32, cx: &AppCx) -> Option<String> {
        self.bind(cx);
        self.host.look = look_now();
        self.host.type_style = type_now();
        self.host.resize(w, h);
        Some(self.host.record().to_text())
    }
    fn list_apply(&mut self, batch: &str, cx: &AppCx) -> Option<Result<(String, bool), String>> {
        self.bind(cx);
        self.host.look = look_now();
        self.host.type_style = type_now();
        Some(iyakki_ui_sdk::wire::apply_batch(&mut self.host, batch))
    }
    fn render(&mut self, g: &mut Gfx, area: R, s: f32, cx: &AppCx, _tick: u64) {
        self.bind(cx);
        let want = (area.w.round() as u32, area.h.round() as u32, s);
        if want != self.shape {
            self.shape = want;
            self.host.arrangement = Arrangement::new(vec![Screen { id: 0, name: "screen".into(), width: want.0, height: want.1, scale: want.2, x: 0, y: 0, primary: true }]);
        }
        // the pane moved or changed size under a finger: the units of the drag no longer match, so the finger is let go
        if self.finger && self.finger_pane.is_some_and(|(a, s)| a != area || s != self.shape) {
            self.finger = false;
            let t_ms = self.started.elapsed().as_millis() as u64;
            self.host.finger(0.0, 0.0, iyakki_ui_sdk::event::Phase::Cancel, t_ms);
        }
        self.area = area;
        // the on-screen keyboard's button floats at the bottom right while a line has the keys: the app keeps its controls out of that corner
        self.host.corner_reserve = if self.host.wants_keyboard() { crate::osk::Osk::corner_reserve(area.w, area.h, s) } else { 0.0 };
        self.host.look = look_now();
        self.host.type_style = type_now();
        // an app that draws a hover: every control is a probe (the shell draws again when the pointer crosses its edge), and the frame's hit
        // regions are kept so the host knows what is under the pointer
        let pointer = self.host.wants_pointer();
        let probe = self.host.wants_hover() || pointer;
        // KI-9700: an app that walks its controls with the keyboard needs the frame's controls too (the ring is found from them), hover or not
        let walk = self.host.wants_walk();
        let mut rc = RasterCanvas::new(g, area, s).with_hover_probes(probe).with_hit_record(walk).with_pointer_surface(pointer).with_bar_surface(true);
        self.host.draw(&mut rc);
        if probe || walk {
            let hits = rc.take_hits();
            if pointer {
                self.surface = hits.ops.iter().find_map(|o| if let iyakki_ui_sdk::list::Op::Hit(r, h) = o { (h.role == iyakki_ui_sdk::canvas::Role::Image).then_some(*r) } else { None });
            }
            self.host.set_last(hits);
        }
        // KI-26001: where the scroll bars of this app are (the regions inside its own pane, not another tile's drawn before it)
        let pane = area;
        // F-SDK-443: the same for the tracks of the sliders (the role `Slider`): the canvas makes them `Event::Area` too, so a mouse press, the moves the shell repeats and
        // the lift reach the app as the pointer that its slider drag reads. An app that wants the raw pointer over its pictures has `Area` regions of its own: only its bars.
        let in_pane = |r: R| r.x >= pane.x - 0.5 && r.y >= pane.y - 0.5 && r.x + r.w <= pane.x + pane.w + 0.5 && r.y + r.h <= pane.y + pane.h + 0.5;
        self.bars = g.hits.iter().filter(|h| in_pane(h.rect) && (h.label == iyakki_ui_sdk::scrollarea::BAR_NAME || !pointer)).filter_map(|h| if let Event::Area(i) = h.ev { Some((i, h.rect)) } else { None }).collect();
        self.sliders = g.hits.iter().filter(|h| in_pane(h.rect) && !pointer && h.label != iyakki_ui_sdk::scrollarea::BAR_NAME).filter_map(|h| if let Event::Area(i) = h.ev { Some((i, h.rect)) } else { None }).collect();
    }
}

/// EDIT on the UI SDK: the person's files, the assistant beside the editor and the kept text size, all through the core.
pub type EditTile = SdkAppTile<EditApp>;
/// CLI on the UI SDK: the core's terminal (lines and the whole session) and the kept text size.
pub type CliTile = SdkAppTile<CliApp>;
/// CALENDAR on the UI SDK (pilot of the migration of the native tiles): the person's events and alarms, the machine's zone and the audit log,
/// all through the calendar port (`calendar_sdk.rs`).
pub type CalendarTile = SdkAppTile<CalendarApp>;

/// RADIO on the UI SDK (migration of the native tiles): the player, the person's stations, the directory search and the speaker question, all through
/// the radio port (`radio_sdk.rs`); the person's choice like CALENDAR (`display_sdk_apps_set` with app `radio`).
pub type RadioTile = SdkAppTile<RadioApp>;

/// RUNS on the UI SDK (migration of the web tile `iyakki-tile-runs`): the person's runs, one run's lines, its waiting questions and Stop, through the
/// runs port (`runs_sdk.rs`); the person's choice like RADIO (`display_sdk_apps_set` with app `runs`). The fuller RUNS screen stays the default.
pub type RunsTile = SdkAppTile<RunsApp>;

/// FLOWS on the UI SDK, slice 1 (migration of the native tile `iyakki-tile-flows`): the flow list, the run list and one run's page (steps, output, input,
/// log, attempts, stop, retry, skip, run from here, approve, reject) through the flows port (`flows_sdk.rs`); the person's choice under the id `flows`
/// (`display_sdk_apps_set` with app `flows`). The native FLOWS screen (editor, graph, board, defaults, hooks, assistant) stays the default.
pub type FlowsSdkTile = SdkAppTile<FlowsSdkApp>;

/// The full RUNS screen on the UI SDK (migration of the native tile `iyakki-tile-runlog`): the run list and the record step by step with its integrity check,
/// delete (asks first), Copy transcript, the links to the task and the row, and the detached jobs with their log, Stop and Dismiss, through the run-log port
/// (`runlog_sdk.rs`); the person's choice under the id `runlog` (`display_sdk_apps_set` with app `runlog`). It opens in place of the usual RUNS screen.
pub type RunLogTile = SdkAppTile<RunLogApp>;

/// WIDGETS on the UI SDK: the component test bench (every shared widget and embedded view by hand, a checklist and a live event log per component, Report issue,
/// Reports and Summary), over the core's app data (`widgets_sdk.rs`); the person's choice under the id `widgets` (`display_sdk_apps_set` with app `widgets`).
/// It opens in place of SAMPLE, the first app written only against the SDK.
pub type WidgetsTile = SdkAppTile<WidgetsApp>;

/// DOCTOR on the UI SDK (migration of the native tile `iyakki-tile-doctor`): the findings with their fix buttons and the share-diagnostics dialog, through the
/// doctor port (`doctor_sdk.rs`); the person's choice under the id `doctor` (`display_sdk_apps_set` with app `doctor`). The usual screen stays the default
/// (and still has the Manual tests tab).
pub type DoctorTile = SdkAppTile<DoctorApp>;

/// MACHINES on the UI SDK (F-FLEET-33): the Machines switcher of the pair group as a tile of its own over the core's Machines port (`machines_port.rs`). It has no older
/// screen and no switch (the person's choice does not apply); it is opened by Control + Alt + S and the top bar's switch, and has no tile on the home grid.
pub type MachinesTile = SdkAppTile<iyakki_app_machines::MachinesApp>;

/// DEV TOOLS on the UI SDK (migration of the native tile `iyakki-tile-devtools`): the thirteen developer tools through the devtools port (`devtools_sdk.rs`);
/// the person's choice under the id `devtools` (`display_sdk_apps_set` with app `devtools`). The usual screen stays the default.
pub type DevToolsTile = SdkAppTile<DevToolsApp>;

/// CHECK-UP on the UI SDK (migration of the native tile `iyakki-tile-checkup`): the guided hardware self-test through the checkup port (`checkup_sdk.rs`); the
/// person's choice under the id `checkup` (`display_sdk_apps_set` with app `checkup`). The usual screen stays the default.
pub type CheckupTile = SdkAppTile<CheckupSdkApp>;

/// SYSTEM on the UI SDK (migration of the native tile `iyakki-tile-system`): what the machine is doing through the system port (`system_sdk.rs`); the person's
/// choice under the id `system` (`display_sdk_apps_set` with app `system`). The usual screen stays the default.
pub type SystemTile = SdkAppTile<SystemSdkApp>;

/// MESH on the UI SDK (migration of the native tile `iyakki-tile-mesh`): a Consul cluster's services, nodes and key/value store through the mesh port (`mesh_sdk.rs`);
/// the person's choice under the id `mesh` (`display_sdk_apps_set` with app `mesh`). The usual screen stays the default.
pub type MeshTile = SdkAppTile<MeshSdkApp>;

/// RAG on the UI SDK (migration of the native tile `iyakki-tile-rag`): search the person's documents, ask the model, the research loop, the documents list and the
/// evidence page through the rag port (`rag_sdk.rs`); the person's choice under the id `rag` (`display_sdk_apps_set` with app `rag`). The usual screen stays the default.
pub type RagTile = SdkAppTile<RagSdkApp>;

/// INBOX on the UI SDK (migration of the native tile `iyakki-tile-inbox`): notifications, tasks and the tool calls that wait for an answer through the inbox port
/// (`inbox_sdk.rs`); the person's choice under the id `inbox` (`display_sdk_apps_set` with app `inbox`). The usual screen stays the default.
pub type InboxTile = SdkAppTile<InboxSdkApp>;

/// GIT on the UI SDK (migration of the native tile `iyakki-tile-git`, first slice: the clones on this computer, their status, log and diffs, read only) through
/// the git port (`git_sdk.rs`); the person's choice under the id `git` (`display_sdk_apps_set` with app `git`). The usual screen stays the default.
pub type GitSdkTile = SdkAppTile<GitSdkApp>;

/// DASH on the UI SDK (migration of the native tile `iyakki-tile-dash`, read slice): the boards, a board's panels drawn by the SDK chart widget, one panel enlarged, the time range
/// and the data sources, through the dash port (`dash_sdk.rs`); the person's choice under the id `dash` (`display_sdk_apps_set` with app `dash`). The usual screen stays the
/// default (it has the editor, the query box, sharing and the assistant beside the board).
pub type DashSdkTile = SdkAppTile<DashSdkApp>;
/// BOARD on the UI SDK (migration of the native tile `iyakki-tile-board`, first slice: the rows by status, one row in full, a move with its comment, one step back)
/// through the board port (`board_sdk.rs`). BOARD is a tab of the AI IDE and has no app id of its own in the policy, so no person's choice opens this tile yet.
pub type BoardSdkTile = SdkAppTile<BoardSdkApp>;

/// The AI IDE's Features tab (F-IDE-90) with the workspace's Hands-off pane (F-IDE-84): the person's feature ledger and the workspace's Hands-off settings,
/// each asked of the core. It has no launcher entry and no app id in the policy: only the AI IDE hosts it, in its own tab row.
pub type IdeFeaturesTile = SdkAppTile<super::ide_features_app::IdeFeaturesApp>;

/// K8S on the UI SDK (migration of the native tile `iyakki-tile-k8s`, read-only slice): the clusters, namespaces and kinds, the table of objects and the Summary, YAML,
/// Events and Logs of one object through the cluster port (`k8s_sdk.rs`); the person's choice under the id `k8s` (`display_sdk_apps_set` with app `k8s`). The usual screen stays the default.
pub type K8sSdkTile = SdkAppTile<K8sSdkApp>;
/// LEARN on the UI SDK, the only LEARN since F-SDK-7703 (the older tile `iyakki-tile-learn` is deleted; no switch): the study plans, quizzes and written lessons through the learn port (`learn_sdk.rs`, `learn_lesson_sdk.rs`).
pub type LearnTile = SdkAppTile<LearnSdkApp>;
/// LAB on the UI SDK, the PICTURE and VISION slice (migration of the native tile `iyakki-tile-lab`): pictures from words and questions about a picture through the lab port
/// (`lab_sdk.rs`); the person's choice under the id `lab` (`display_sdk_apps_set` with app `lab`). The usual screen stays the default (it has compare, video and the clipboard).
pub type LabTile = SdkAppTile<LabSdkApp>;

/// VOICE on the UI SDK, the only VOICE since F-SDK-7703 (the older tile `iyakki-tile-voice` is deleted; no switch): read aloud, dictation, the recorder and My IYAKKI through the voice port (`voice_sdk.rs` and the adapters beside it).
pub type VoiceTile = SdkAppTile<VoiceSdkApp>;

/// STORE on the UI SDK, the DISCOVER slice (migration of the native tile `iyakki-tile-store`): browse the catalogs, the details, the install review and the install, and remove,
/// through the store port (`store_sdk.rs`); the SDK Store is the default since 2026-12-08 (F-SDK-9999l; `classic-store` goes back to the usual screen, which has
/// Installed, Publishers, Settings and Setup).
pub type StoreSdkTile = SdkAppTile<StoreSdkApp>;
/// TALES on the UI SDK, the WRITE AND LISTEN slice (the native tile is `iyakki-tile-tales`): describe a story, have it written, keep it in the library, read it aloud and
/// make a PDF, through the tales port (`tales_sdk.rs`); the person's choice under the id `tales` (`display_sdk_apps_set` with app `tales`). The usual screen stays the default (it
/// has the pictures, the chat that revises a story, saved sound and the external agents).
pub type TalesTile = SdkAppTile<TalesSdkApp>;

/// USAGE on the UI SDK: the usage log of this install, read through the core's facet, for the signed-in person.
pub type UsageTile = SdkAppTile<UsageApp>;

/// The colour of the USAGE tile (the older tile's own, so the tile is the same app to the person).
pub(super) const USAGE_ACCENT: [u8; 4] = iyakki_uikit::legacy_ink::INK_FF82AA;

/// The core's usage log behind the SDK app's port: this person's own numbers, and everyone's for a person whose policy may manage settings
/// (the same rule the older tile applied). The UI program over the core's socket is served the log by the core (KI-28000, `served_usage.rs`);
/// a program that is given none (a core without a usage log) answers `Unavailable`, so the screen says so in words instead of showing an empty chart.
pub struct CoreUsagePort {
    src: Option<Arc<dyn iyakki_tile_api::usage::UsageSource>>,
    user: String,
    may_see_all: bool,
}

impl CoreUsagePort {
    pub fn of(cx: &AppCx, user: &str) -> CoreUsagePort {
        CoreUsagePort { src: cx.b4().usage_source(), user: user.to_string(), may_see_all: cx.session.policy.manage_settings }
    }
}

impl UsagePort for CoreUsagePort {
    fn can_see_everyone(&mut self) -> bool {
        self.may_see_all
    }
    fn series(&mut self, range: Range, scope: Scope) -> Result<Series, UsageError> {
        let src = self.src.as_ref().ok_or(UsageError::Unavailable)?;
        let now = src.now_unix();
        match scope {
            Scope::Mine => Ok(src.series(range, now, Some(&self.user))),
            Scope::Everyone if self.may_see_all => Ok(src.series(range, now, None)),
            Scope::Everyone => Err(UsageError::Denied),
        }
    }
}

fn make_usage(cx: &AppCx, user: &str) -> UsageApp {
    UsageApp::new(Box::new(CoreUsagePort::of(cx, user)))
}

fn make_edit(cx: &AppCx, user: &str) -> EditApp {
    // F-SDK-9904: EDIT is a file app: its own folder, and the home after the person's one yes at its first use
    let files = super::app_files_port::scoped_files(cx, user, "edit");
    let assistant = super::assistant_port::CoreAssistantPort::new(cx.core.clone(), user, iyakki_app_edit::ID);
    EditApp::new(files).with_assistant(Box::new(assistant)).with_storage(Box::new(AppStorage::new(cx.core.clone(), user, iyakki_app_edit::ID))).with_jobs(Box::new(super::runlog_sdk::CoreRunLogPort::new(cx)))
}

fn make_cli(cx: &AppCx, user: &str) -> CliApp {
    CliApp::new(Box::new(CoreTerminalPort::for_app(cx.core.clone(), user.to_string(), iyakki_app_terminal::ID))).with_storage(Box::new(AppStorage::new(cx.core.clone(), user, iyakki_app_terminal::ID)))
}

fn make_calendar(cx: &AppCx, user: &str) -> CalendarApp {
    CalendarApp::new(Box::new(super::calendar_sdk::core_calendar_port(cx.calendar(), cx.audit.clone(), user)))
}

impl CalendarTile {
    pub fn new() -> CalendarTile {
        let waiting = iyakki_app_calendar::port::MemCalendar::at(iyakki_clock::now_unix());
        SdkAppTile::with(CalendarApp::new(Box::new(waiting)), Look { title: "Calendar", icon: Icon::Calendar, accent: iyakki_app_calendar::ACCENT, hint: "SDK version · ←→ day · ↑↓ week · T today · N new event · A alarms shown/hidden · D delete · Tab clock · Esc back" }, make_calendar)
    }
}

impl Default for CalendarTile {
    fn default() -> Self {
        CalendarTile::new()
    }
}

/// The name the chat's assistant sessions are opened under (the app id).
pub const CHAT_APP: &str = iyakki_app_chat::ID;

/// CHAT on the UI SDK (migration of the native tiles): the conversation through the core's assistant, the person's earlier runs and the shell's copy slot,
/// through the chat desk port (`chat_sdk.rs`); the person's choice like RADIO (`display_sdk_apps_set` with app `chat`).
pub type ChatTile = SdkAppTile<ChatApp>;

fn make_chat(cx: &AppCx, _user: &str) -> ChatApp {
    // F-SDK-9303: the Jobs strip over the core's run-log port (the person's own detached jobs); hidden until the chip is pressed, so the core is not asked
    // F-SDK-7490o: the chooser's Manage models dialog works over the person's real Settings ports: the Agents tab over the Agents port, the Models tab over the Models port
    let env = cx.settings_env();
    let manage = iyakki_ui_sdk::modelmanage::Joined::new(Box::new(iyakki_app_settings_agents::managedialog::AgentsManage::new(super::settings_adapters::agents::ports(&env).0)), Box::new(iyakki_app_settings_models::managedialog::ModelsManage::new(super::settings_adapters::models::ports(&env).models)));
    ChatApp::new(Box::new(super::chat_sdk::CoreChatDeskPort::new(cx))).with_manage_port(Box::new(manage)).with_jobs(Box::new(super::runlog_sdk::CoreRunLogPort::new(cx))).with_phone(Box::new(super::phone_port::CorePhonePort::new(cx.core.clone())))
}

impl ChatTile {
    pub fn new() -> ChatTile {
        SdkAppTile::with(ChatApp::empty(), Look { title: "Chat", icon: Icon::Chat, accent: iyakki_app_chat::ACCENT, hint: iyakki_app_chat::HINT }, make_chat)
    }
}

impl Default for ChatTile {
    fn default() -> Self {
        ChatTile::new()
    }
}

/// SETTINGS on the UI SDK, the thin host (`iyakki-app-settings`; plan `docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md`). It shows the real panels of
/// the areas that have real ports (`settings_adapters`: screen, look, sound and keys, developer, firewall and shared folders) and, for every other page, one
/// line that says it is not in this version yet and a button (Open this page) that opens the older screen on that page. The person's choice (`display_sdk_apps_set`
/// with app `settings`) opens it; the classic screen stays the default.
pub type SettingsHostTile = SdkAppTile<SettingsHostApp>;

thread_local! {
    /// The next opening of Settings is the classic screen (the host's "open in the classic Settings" button asked for it); read once by [`tile_for_in`].
    static CLASSIC_ONCE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// This machine runs in cloud mode (the shell says so before it opens a tile): the hardware pages stay hidden.
    static CLOUD_MODE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The request id of the host's "open in the classic Settings" button.
pub const CLASSIC_SETTINGS: &str = iyakki_app_settings::CLASSIC_APP;

/// The next opening of Settings is the classic screen, whatever the person chose (the shell calls this for the host's classic request).
pub fn open_classic_settings_once() {
    CLASSIC_ONCE.with(|c| c.set(true));
}

/// The Look page's real port, the one the Settings tile's Look panel changes the person's Look through (the same adapter, cut from the shell context).
/// Public so a shell test can take a Look the way the person does, without clicking through the panel.
pub fn look_appearance_port(cx: &AppCx) -> Box<dyn iyakki_app_settings_look::ports::AppearancePort> {
    super::settings_adapters::look::ports(&cx.settings_env()).appearance
}

fn make_settings_host(cx: &AppCx, _user: &str) -> SettingsHostApp {
    let env = cx.settings_env();
    let admin = env.admin;
    super::settings_adapters::offer_file_chooser(&env);
    let home = env.core.file_scope().home_root(&env.user, &env.dir);
    SettingsHostApp::with_registry(super::settings_adapters::real_registry(&env))
        .for_person(admin, CLOUD_MODE.with(|c| c.get()))
        .with_rail_pref(Box::new(super::settings_railpref::FileRailPref::new(home)))
}

impl SettingsHostTile {
    pub fn new() -> SettingsHostTile {
        SdkAppTile::with(SettingsHostApp::empty(), Look { title: "Settings", icon: Icon::Settings, accent: crate::ui::ACCENT_MAIN, hint: iyakki_app_settings::HINT }, make_settings_host)
    }
}

impl Default for SettingsHostTile {
    fn default() -> Self {
        SettingsHostTile::new()
    }
}

/// CAMERAS on the UI SDK (migration of the native tile `iyakki-tile-cameras`): the cameras the person may watch, the core's question before any picture,
/// enlarge, snapshot and moving a camera, through the core's camera facet (`cameras_port.rs`); the person's choice like RADIO (`display_sdk_apps_set` with
/// app `cameras`). Adding or removing a saved camera, certificates, sound, recordings and motion pages stay in the usual screen (see F-SDK-945).
pub type CamerasTile = SdkAppTile<CamerasApp>;

fn make_cameras(cx: &AppCx, user: &str) -> CamerasApp {
    let app = CamerasApp::new(Box::new(iyakki_ui_sdk::bgport::BgCameras::new(Box::new(super::cameras_port::CoreCameraPort::new(cx.core.clone(), user, iyakki_app_cameras::ID)))));
    // the management side (add, edit, remove, access, certificate, sound, recordings, motion) when the core serves cameras to this program
    match super::cameras_admin_port::CoreCamerasAdmin::new(cx) {
        Some(p) => app.with_admin(Box::new(p)),
        None => app,
    }
}

impl CamerasTile {
    pub fn new() -> CamerasTile {
        SdkAppTile::with(CamerasApp::empty(), Look { title: "Cameras", icon: Icon::Camera, accent: crate::apps::cameras::ACCENT, hint: iyakki_app_cameras::HINT }, make_cameras)
    }
}

impl Default for CamerasTile {
    fn default() -> Self {
        CamerasTile::new()
    }
}

fn make_radio(cx: &AppCx, _user: &str) -> RadioApp {
    RadioApp::new(Box::new(super::radio_sdk::CoreRadioPort::new(cx)))
}

/// LINUX WINDOW on the UI SDK: the sandbox's windows through the port in `linuxwin_sdk.rs`; the person's choice like RADIO (`display_sdk_apps_set`, app `linuxwin`).
pub type LinuxWinSdkTile = SdkAppTile<LinuxWinApp>;

fn make_linuxwin(cx: &AppCx, _user: &str) -> LinuxWinApp {
    LinuxWinApp::new(Box::new(super::linuxwin_sdk::CoreLinuxWinPort::new(cx)))
}

impl LinuxWinSdkTile {
    pub fn new() -> LinuxWinSdkTile {
        SdkAppTile::with(LinuxWinApp::empty(), Look { title: "LINUX WINDOW", icon: Icon::Cli, accent: iyakki_app_linuxwin::ACCENT, hint: iyakki_app_linuxwin::HINT }, make_linuxwin)
    }
}

impl Default for LinuxWinSdkTile {
    fn default() -> Self {
        LinuxWinSdkTile::new()
    }
}

impl RadioTile {
    pub fn new() -> RadioTile {
        SdkAppTile::with(RadioApp::empty(), Look { title: "Radio", icon: Icon::Radio, accent: iyakki_app_radio::ACCENT, hint: iyakki_app_radio::HINT }, make_radio)
    }
}

impl Default for RadioTile {
    fn default() -> Self {
        RadioTile::new()
    }
}

/// FILES on the UI SDK (F-SDK-5900): the one Files app. Its first place is the person's own files through the core (`CoreFilesPort`); the other places (host, remote, object
/// storage, drives) are connectors the person switches on, none of which is wired to a real service yet, so today the strip shows My files only.
pub type FilesTile = SdkAppTile<FilesApp>;

/// The header accent of FILES: its own, so no other app's header looks like it (`design_tests::each_apps_header_carries_its_own_accent`).
/// STEREO has its own colour: beside CAMERAS it shared one, and the header line of two apps must not look alike.
pub const STEREO_ACCENT: [u8; 4] = iyakki_ui_sdk::themecolours::STEREO;
pub const FILES_ACCENT: [u8; 4] = iyakki_ui_sdk::themecolours::FILES;
pub const MACHINES_ACCENT: [u8; 4] = iyakki_ui_sdk::themecolours::MACHINES;

pub(super) fn make_files(cx: &AppCx, user: &str) -> FilesApp {
    // F-SDK-9910: Google Drive is one more place when the owner's registration is in the vault (the core answers; nothing is added otherwise)
    let mut drives: Vec<Box<dyn iyakki_ui_sdk::places::PlaceConnector>> = super::files_gdrive_port::CoreGoogleDrive::probe(cx.core.clone(), user).into_iter().map(|d| Box::new(d) as Box<dyn iyakki_ui_sdk::places::PlaceConnector>).collect();
    // F-SDK-9910b: and one place for each Google service account (a switched-off one asks for Allow) of the vault
    drives.extend(super::files_gdrive_port::CoreGoogleDrive::probe_accounts(cx.core.clone(), user).into_iter().map(|d| Box::new(d) as Box<dyn iyakki_ui_sdk::places::PlaceConnector>));
    // F-SDK-9580: one place for each object storage (an S3-compatible bucket) saved in the vault; the core signs and sends, the place asks first
    drives.extend(super::files_object_port::object_places(&cx.core, user));
    // F-SDK-5903: the host computer's folders, read only, when host files work here and the person accepted what they allow
    drives.extend(super::files_hostplace_port::host_place(Box::new(super::hostfiles_sdk::CoreHostFilesPort::new(cx))));
    // F-SDK-5903: the servers saved in Remote files, browse only, one place each (the core's manager keeps the pins and the vault)
    drives.extend(super::files_remoteplace_port::remote_places(cx));
    let mut app = FilesApp::new(super::app_files_port::scoped_files(cx, user, iyakki_app_files::ID), drives);
    // F-SDK-9900: a window whose computer offers a folder (the connector) gets "This computer" as a place; its copies ask first and wait in the core's queue
    if let Some(door) = super::files_hostdoor_port::CoreHostDoor::probe(cx.core.clone(), user) {
        app = app.with_host_door(std::rc::Rc::new(door));
    } else {
        // F-SDK-9977: a folder offered after Files was opened joins the strip on the beats (a cheap look every few beats, none once the place is there)
        let (core, who) = (cx.core.clone(), user.to_string());
        app = app.with_host_door_watch(Box::new(move || super::files_hostdoor_port::CoreHostDoor::probe(core.clone(), &who).map(|d| std::rc::Rc::new(d) as std::rc::Rc<dyn iyakki_ui_sdk::hostdoor::HostDoorPort>)));
    }
    // F-SDK-9950e: while a folder of the window's computer is open, a big download can land in it (the core asks first and keeps the audit)
    if let Some(sink) = super::files_hostdoor_port::CoreLocalSink::probe(cx.core.clone(), user) {
        app = app.with_local_sink(Box::new(sink));
    }
    // F-SDK-9571: "Apps' files", the four views gathered across the apps' own folders, when the core serves the rows and some app keeps something
    if let Some(rows) = super::files_appdata_port::CoreAppData::probe(cx.core.clone(), user) {
        app = app.with_app_data(Box::new(rows));
    }
    app.with_open_address(Box::new(super::widgets_sdk::CoreOpenPort::new(cx.core.clone(), user)))
        .with_drives(Box::new(super::files_drives_port::CoreFilesDrives::new(cx)))
        // F-SDK-9966: the Share switch is the core's: its card, its one-folder SFTP server, its audit; the app opens no port
        .with_shares(Box::new(super::files_share_port::CoreShareServer::new(cx.core.clone(), user, iyakki_app_files::ID)))
}

impl FilesTile {
    pub fn new() -> FilesTile {
        SdkAppTile::with(FilesApp::empty(), Look { title: "Files", icon: Icon::Data, accent: FILES_ACCENT, hint: "1-9 choose a place · / search · Enter open · Backspace up · Esc back" }, make_files)
    }
}

impl Default for FilesTile {
    fn default() -> Self {
        FilesTile::new()
    }
}

/// HOST FILES on the UI SDK: the computer the window runs on, through the host files port (`hostfiles_sdk.rs`). It has no app id of its own in the policy yet (the
/// older dialog is opened by DATA, the chat and Settings), so `tile_for` does not route to it; a caller that wants it makes `HostFilesTile::new()`.
pub type HostFilesTile = SdkAppTile<HostFilesApp>;

/// F-SDK-2701: how a caller (DATA, the chat, Settings) wants HOST FILES to open: the entries the older dialog had (`HostDialog::save_bytes`, `mount_menu`, `import_paths`, the
/// share chooser), now on the SDK app. A tile made with an entry takes it ONCE when it first binds (`make_hostfiles`), so one slot holds it between the two; the slot is one-shot and
/// per process, which is enough while one such tile opens at a time (a second `HostFilesTile::save` before the first tile bound would replace the first: stricter and simpler
/// than a tile field the generic `SdkAppTile` has no place for). To remove: this enum, the slot, the four constructors and their test.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostEntry {
    /// Save these bytes out to the computer (the folder chooser, then the name).
    Save { name: String, bytes: Vec<u8> },
    /// The options of one shared folder.
    MountMenu(String),
    /// Choose a folder of the computer to share.
    Share,
    /// Put these files of the computer into the account.
    Import(Vec<String>),
}

static HOST_ENTRY: std::sync::Mutex<Option<HostEntry>> = std::sync::Mutex::new(None);

/// The app for an entry over this port (the pure choice, tested without a core).
pub(crate) fn hostfiles_for_entry(port: Box<dyn iyakki_ui_sdk::hostfiles::HostFilesPort>, entry: Option<HostEntry>) -> HostFilesApp {
    match entry {
        None => HostFilesApp::new(port),
        Some(HostEntry::Save { name, bytes }) => HostFilesApp::save_bytes(port, &name, &bytes),
        Some(HostEntry::MountMenu(name)) => HostFilesApp::mount_menu(port, &name),
        Some(HostEntry::Share) => HostFilesApp::share(port),
        Some(HostEntry::Import(paths)) => HostFilesApp::import_paths(port, paths),
    }
}

fn make_hostfiles(cx: &AppCx, _user: &str) -> HostFilesApp {
    let entry = HOST_ENTRY.lock().unwrap_or_else(|e| e.into_inner()).take();
    hostfiles_for_entry(Box::new(super::hostfiles_sdk::CoreHostFilesPort::new(cx)), entry)
}

/// F-SDK-2701: leave an entry for the HOST FILES tile the shell is about to open (`Shell::open(PApp::HostFiles)` builds the tile; it takes the entry when it binds).
pub fn set_host_entry(entry: HostEntry) {
    *HOST_ENTRY.lock().unwrap_or_else(|e| e.into_inner()) = Some(entry);
}

impl HostFilesTile {
    pub fn new() -> HostFilesTile {
        SdkAppTile::with(HostFilesApp::empty(), Look { title: "Host files", icon: Icon::Data, accent: crate::fx::AMBER, hint: iyakki_app_hostfiles::HINT }, make_hostfiles)
    }

    /// HOST FILES opened on an entry (see [`HostEntry`]): the tile takes it when it binds.
    pub fn with_entry(entry: HostEntry) -> HostFilesTile {
        *HOST_ENTRY.lock().unwrap_or_else(|e| e.into_inner()) = Some(entry);
        HostFilesTile::new()
    }

    /// Save bytes out to the computer (the old `HostDialog::save_bytes`).
    pub fn save(name: &str, bytes: &[u8]) -> HostFilesTile {
        HostFilesTile::with_entry(HostEntry::Save { name: name.to_string(), bytes: bytes.to_vec() })
    }

    /// The options of one shared folder (the old `HostDialog::mount_menu`).
    pub fn mount_menu(name: &str) -> HostFilesTile {
        HostFilesTile::with_entry(HostEntry::MountMenu(name.to_string()))
    }

    /// Choose a folder of the computer to share.
    pub fn share() -> HostFilesTile {
        HostFilesTile::with_entry(HostEntry::Share)
    }
}

#[cfg(test)]
mod hostfiles_entry_tests {
    use super::*;
    use iyakki_ui_sdk::hostfiles::MemHostFiles;

    #[test]
    fn each_entry_opens_the_app_where_the_older_dialog_opened_and_a_tile_takes_its_entry_once() {
        let mem = || Box::new(MemHostFiles::example()) as Box<dyn iyakki_ui_sdk::hostfiles::HostFilesPort>;
        let plain = hostfiles_for_entry(mem(), None).screen_title();
        let share = hostfiles_for_entry(mem(), Some(HostEntry::Share));
        assert_ne!(share.screen_title(), plain, "the share entry goes straight to the folder chooser, not the menu");
        let save = hostfiles_for_entry(mem(), Some(HostEntry::Save { name: "report.txt".into(), bytes: b"abc".to_vec() }));
        assert_ne!(save.screen_title(), plain, "the save entry stages the bytes and goes to the folder chooser");
        let mount = hostfiles_for_entry(mem(), Some(HostEntry::MountMenu("docs".into())));
        // a name that is not shared falls back to the menu (the options of a real shared folder are the app's own tests)
        assert_eq!(mount.items(), hostfiles_for_entry(mem(), None).items(), "an unknown shared name shows the menu");
        // the tile holds its entry until it binds, and takes it once
        let _t = HostFilesTile::save("a.txt", b"x");
        assert_eq!(HOST_ENTRY.lock().unwrap().clone(), Some(HostEntry::Save { name: "a.txt".into(), bytes: b"x".to_vec() }));
        let taken = HOST_ENTRY.lock().unwrap().take();
        assert!(taken.is_some() && HOST_ENTRY.lock().unwrap().is_none(), "taken once");
    }
}

impl Default for HostFilesTile {
    fn default() -> Self {
        HostFilesTile::new()
    }
}

/// REMOTE FILES (SFTP and FTPS) on the UI SDK, through the person's manager of sessions, pinned identities, vault and transfers (`remotefiles_sdk.rs`). The
/// person's choice under the id `remote` (the older screen stays the default).
pub type RemoteFilesTile = SdkAppTile<SdkRemoteFilesApp>;

fn make_remotefiles(cx: &AppCx, _user: &str) -> SdkRemoteFilesApp {
    SdkRemoteFilesApp::new(Box::new(super::remotefiles_sdk::CoreRemoteFilesPort::new(cx)))
}

impl RemoteFilesTile {
    pub fn new() -> RemoteFilesTile {
        SdkAppTile::with(SdkRemoteFilesApp::empty(), Look { title: "Remote files", icon: Icon::Data, accent: super::remotefiles::ACCENT, hint: iyakki_app_remotefiles::HINT }, make_remotefiles)
    }
}

impl Default for RemoteFilesTile {
    fn default() -> Self {
        RemoteFilesTile::new()
    }
}

/// NET SCAN on the UI SDK, through the core's permission-checked scanner, the account's host policy and the new-device watch (`scan_sdk.rs`). The person's
/// choice under the id `scan` (the older screen stays the default).
pub type NetScanTile = SdkAppTile<SdkScanApp>;

fn make_netscan(cx: &AppCx, _user: &str) -> SdkScanApp {
    SdkScanApp::new(Box::new(super::scan_sdk::CoreScanPort::new(cx)))
}

impl NetScanTile {
    pub fn new() -> NetScanTile {
        SdkAppTile::with(SdkScanApp::empty(), Look { title: "Net scan", icon: Icon::Scan, accent: super::scan::ACCENT, hint: iyakki_app_scan::HINT }, make_netscan)
    }
}

impl Default for NetScanTile {
    fn default() -> Self {
        NetScanTile::new()
    }
}

/// DISKS on the UI SDK, through the core's drive engine, the signed-in person and the audit log (`disks_sdk.rs`). The person's choice under the id `disks`
/// (the older screen stays the default).
pub type DisksSdkTile = SdkAppTile<SdkDisksApp>;

fn make_disks(cx: &AppCx, _user: &str) -> SdkDisksApp {
    SdkDisksApp::new(Box::new(super::disks_sdk::CoreDisksPort::new(cx)))
}

impl DisksSdkTile {
    pub fn new() -> DisksSdkTile {
        SdkAppTile::with(SdkDisksApp::empty(), Look { title: "Disks", icon: Icon::Disks, accent: super::disks_tile::ACCENT, hint: iyakki_app_disks::HINT }, make_disks)
    }
}

impl Default for DisksSdkTile {
    fn default() -> Self {
        DisksSdkTile::new()
    }
}

/// PDF on the UI SDK, through the person's file rules, Downloads folder and audit log and a reader worker (`pdf_sdk.rs`). The person's choice under the id
/// `pdf` (the older screen stays the default).
pub type PdfSdkTile = SdkAppTile<SdkPdfApp>;

fn make_pdf(cx: &AppCx, _user: &str) -> SdkPdfApp {
    SdkPdfApp::new(Box::new(super::pdf_sdk::CorePdfPort::new(cx)))
}

impl PdfSdkTile {
    pub fn new() -> PdfSdkTile {
        SdkAppTile::with(SdkPdfApp::empty(), Look { title: "PDF", icon: Icon::Data, accent: super::pdfview::ACCENT, hint: iyakki_app_pdf::HINT }, make_pdf)
    }
}

impl Default for PdfSdkTile {
    fn default() -> Self {
        PdfSdkTile::new()
    }
}

/// F-SDK-8400: FLOWS gets the core's assistant port for a conversation of its own named `flows` (the Assistant button, the offer to fix a failed run). To remove: drop
/// `.with_assistant(..)` here and in `make_dash`.
fn make_flows(cx: &AppCx, user: &str) -> FlowsSdkApp {
    let assistant = super::assistant_port::CoreAssistantPort::new(cx.core.clone(), user, iyakki_app_flows::ID);
    match super::flows_sdk::core_flows_port(cx) {
        Some(p) => FlowsSdkApp::new(Box::new(p)),
        None => FlowsSdkApp::empty(),
    }
    .with_assistant(Box::new(assistant))
}

impl FlowsSdkTile {
    pub fn new() -> FlowsSdkTile {
        SdkAppTile::with(FlowsSdkApp::empty(), Look { title: "FLOWS", icon: Icon::Flows, accent: iyakki_tile_flows::ACCENT, hint: iyakki_app_flows::HINT }, make_flows)
    }
}

impl Default for FlowsSdkTile {
    fn default() -> Self {
        FlowsSdkTile::new()
    }
}

fn make_runs(cx: &AppCx, _user: &str) -> RunsApp {
    RunsApp::new(Box::new(super::runs_sdk::CoreRunsPort::new(cx)))
}

impl RunsTile {
    pub fn new() -> RunsTile {
        SdkAppTile::with(RunsApp::empty(), Look { title: "Runs", icon: Icon::Runs, accent: crate::gfx::rgb(255, 196, 94), hint: iyakki_app_runs::HINT }, make_runs)
    }
}

impl Default for RunsTile {
    fn default() -> Self {
        RunsTile::new()
    }
}

fn make_widgets(cx: &AppCx, user: &str) -> WidgetsApp {
    WidgetsApp::new(Box::new(super::widgets_sdk::CoreReportPort::new(cx.core.clone(), user)))
}

impl WidgetsTile {
    pub fn new() -> WidgetsTile {
        SdkAppTile::with(WidgetsApp::empty(), Look { title: "Widgets", icon: Icon::Clipboard, accent: iyakki_app_widgets::ACCENT, hint: iyakki_app_widgets::HINT }, make_widgets)
    }
}

impl Default for WidgetsTile {
    fn default() -> Self {
        WidgetsTile::new()
    }
}

fn make_system(cx: &AppCx, _user: &str) -> SystemSdkApp {
    SystemSdkApp::new(Box::new(super::system_sdk::CoreSystemPort::new(cx)))
}

impl SystemTile {
    pub fn new() -> SystemTile {
        SdkAppTile::with(SystemSdkApp::empty(), Look { title: "System", icon: Icon::System, accent: iyakki_tile_system::SystemApp::with_roots(iyakki_core_api::sysinfo::SysRoots::real(), "/".into()).accent(), hint: iyakki_app_system::HINT }, make_system)
    }
}

impl Default for SystemTile {
    fn default() -> Self {
        SystemTile::new()
    }
}

fn make_mesh(cx: &AppCx, _user: &str) -> MeshSdkApp {
    MeshSdkApp::new(Box::new(super::mesh_sdk::CoreMeshPort::new(cx)))
}

impl MeshTile {
    pub fn new() -> MeshTile {
        SdkAppTile::with(MeshSdkApp::empty(), Look { title: "Mesh", icon: Icon::Mesh, accent: iyakki_tile_mesh::ACCENT, hint: iyakki_app_mesh::HINT }, make_mesh)
    }
}

impl Default for MeshTile {
    fn default() -> Self {
        MeshTile::new()
    }
}

fn make_rag(cx: &AppCx, _user: &str) -> RagSdkApp {
    RagSdkApp::new(Box::new(super::rag_sdk::CoreRagPort::new(cx)))
}

impl RagTile {
    pub fn new() -> RagTile {
        SdkAppTile::with(RagSdkApp::empty(), Look { title: "RAG", icon: Icon::Rag, accent: iyakki_tile_rag::ACCENT, hint: iyakki_app_rag::HINT }, make_rag)
    }
}

impl Default for RagTile {
    fn default() -> Self {
        RagTile::new()
    }
}

fn make_board(cx: &AppCx, _user: &str) -> BoardSdkApp {
    BoardSdkApp::new(Box::new(super::board_sdk::CoreBoardPort::new(cx)))
}

/// The board of the workspace folder the IDE gave the tile (its own `folder`, not the shell's request slot).
fn make_board_open(cx: &AppCx, _user: &str, root: &str) -> BoardSdkApp {
    if root.is_empty() {
        return BoardSdkApp::new(Box::new(super::board_sdk::CoreBoardPort::new(cx)));
    }
    BoardSdkApp::new(Box::new(super::board_sdk::CoreBoardPort::for_workspace(cx, std::path::Path::new(root))))
}

impl BoardSdkTile {
    pub fn new() -> BoardSdkTile {
        SdkAppTile::with(BoardSdkApp::empty(), Look { title: "BOARD", icon: Icon::Ide, accent: super::ide::ACCENT, hint: iyakki_app_board::HINT }, make_board)
    }
}

impl BoardSdkTile {
    /// The tile for the workspace folder `root` the AI IDE has open (KI-45520): its board reads that folder's features file, not the first workspace's.
    pub fn for_workspace(root: &std::path::Path) -> BoardSdkTile {
        let mut t = BoardSdkTile::new();
        t.make_in = Some(make_board_open);
        t.folder = root.to_string_lossy().into_owned();
        t
    }
}

impl Default for BoardSdkTile {
    fn default() -> Self {
        BoardSdkTile::new()
    }
}

/// The Features app of the AI IDE for one person. The workspace folder is the tile's own (`for_workspace`, the `folder` field), not in the
/// request slot the shell empties; the ports are the core's (`feature_ledger` and `handsoff` of the host probe).
fn make_ide_features(cx: &AppCx, user: &str, workspace: &str) -> super::ide_features_app::IdeFeaturesApp {
    let probe = crate::agent();
    let data = cx.data_dir();
    let features = super::features_port::CoreFeaturesPort::new(probe.host_probe().feature_ledger(data), user);
    // D-IDE-STRATEGY-1: Hands-off left the Features tab; it is chosen from the chat's Strategy picker (the pane's code stays reachable through `IdeFeaturesApp::new`)
    let handsoff: Option<Box<dyn iyakki_ui_sdk::handsoff::HandsOffPort>> = None;
    // the map pane asks the same ledger for the open rows of the FEATURES.md of the workspace the IDE opened (the core reads it; F-SDK-7411)
    let map = super::features_port::CoreFeaturesPort::new(probe.host_probe().feature_ledger(data), user);
    let app = super::ide_features_app::IdeFeaturesApp::new(Box::new(features), handsoff).with_map(Box::new(map));
    // F-IDE-93: the core's background work for this workspace's session (the folder's own name), shown as one line while there is any
    if workspace.is_empty() {
        return app;
    }
    let session = std::path::Path::new(workspace).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    // F-IDE-130: the agent inbox over the same facet, for the same person
    app.with_background(Box::new(super::work_port::CoreWorkPort::new(probe.host_probe().work(data), user)), &session).with_agents(Box::new(super::work_port::CoreAgentsPort::new(probe.host_probe().work(data), user))).with_work(Box::new(super::work_port::CoreWorkPort::new(probe.host_probe().work(data), user)))
}

fn make_ide_features_plain(cx: &AppCx, user: &str) -> super::ide_features_app::IdeFeaturesApp {
    make_ide_features(cx, user, "")
}

impl IdeFeaturesTile {
    /// The tile for the workspace folder `workspace` (its whole path; it is only for the Hands-off pane and goes to the core unchanged).
    pub fn for_workspace(workspace: &str) -> IdeFeaturesTile {
        let mut t = SdkAppTile::with(super::ide_features_app::IdeFeaturesApp::empty(), Look { title: "FEATURES", icon: Icon::Ide, accent: super::ide::ACCENT, hint: "Features: the ledger of what was built, and Hands-off" }, make_ide_features_plain);
        t.make_in = Some(make_ide_features);
        t.folder = workspace.to_string();
        t
    }
}

fn make_git(cx: &AppCx, _user: &str) -> GitSdkApp {
    GitSdkApp::new(Box::new(super::git_sdk::CoreGitPort::new(cx)))
}

impl GitSdkTile {
    pub fn new() -> GitSdkTile {
        SdkAppTile::with(GitSdkApp::empty(), Look { title: "GIT", icon: Icon::Git, accent: iyakki_tile_git::ACCENT, hint: iyakki_app_git::HINT }, make_git)
    }
}

impl Default for GitSdkTile {
    fn default() -> Self {
        GitSdkTile::new()
    }
}

/// F-SDK-8400: DASH gets the core's assistant port for a conversation of its own named `dash` (the Assistant button beside a board, explain a number).
fn make_dash(cx: &AppCx, user: &str) -> DashSdkApp {
    let assistant = super::assistant_port::CoreAssistantPort::new(cx.core.clone(), user, iyakki_app_dash::ID);
    DashSdkApp::new(Box::new(super::dash_sdk::CoreDashPort::new(cx))).with_assistant(Box::new(assistant))
}

impl DashSdkTile {
    pub fn new() -> DashSdkTile {
        SdkAppTile::with(DashSdkApp::empty(), Look { title: "DASH", icon: Icon::Dash, accent: iyakki_tile_dash::app::ACCENT, hint: iyakki_app_dash::HINT }, make_dash)
    }
}

impl Default for DashSdkTile {
    fn default() -> Self {
        DashSdkTile::new()
    }
}

fn make_k8s(cx: &AppCx, _user: &str) -> K8sSdkApp {
    K8sSdkApp::new(Box::new(super::k8s_sdk::CoreK8sPort::new(cx)))
}

impl K8sSdkTile {
    pub fn new() -> K8sSdkTile {
        SdkAppTile::with(K8sSdkApp::empty(), Look { title: "K8S", icon: Icon::K8s, accent: iyakki_tile_k8s::ACCENT, hint: iyakki_app_k8s::HINT }, make_k8s)
    }
}

impl Default for K8sSdkTile {
    fn default() -> Self {
        K8sSdkTile::new()
    }
}

fn make_inbox(cx: &AppCx, _user: &str) -> InboxSdkApp {
    InboxSdkApp::new(Box::new(super::inbox_sdk::CoreInboxPort::new(cx)))
}

impl InboxTile {
    pub fn new() -> InboxTile {
        SdkAppTile::with(InboxSdkApp::empty(), Look { title: "Inbox", icon: Icon::Bell, accent: iyakki_tile_inbox::app::ACCENT, hint: iyakki_app_inbox::HINT }, make_inbox)
    }
}

impl Default for InboxTile {
    fn default() -> Self {
        InboxTile::new()
    }
}

fn make_learn(cx: &AppCx, _user: &str) -> LearnSdkApp {
    LearnSdkApp::new(Box::new(super::learn_sdk::CoreLearnPort::new(cx))).with_lessons(Box::new(super::learn_lesson_sdk::CoreLessonPort::new(cx)))
}

impl LearnTile {
    pub fn new() -> LearnTile {
        SdkAppTile::with(LearnSdkApp::empty(), Look { title: "Learn", icon: Icon::Learn, accent: crate::gfx::rgb(255, 236, 70), hint: iyakki_app_learn::HINT }, make_learn)
    }
}

impl Default for LearnTile {
    fn default() -> Self {
        LearnTile::new()
    }
}

fn make_lab(cx: &AppCx, _user: &str) -> LabSdkApp {
    LabSdkApp::new(Box::new(super::lab_sdk::CoreLabPort::new(cx)))
}

impl LabTile {
    pub fn new() -> LabTile {
        SdkAppTile::with(LabSdkApp::empty(), Look { title: "Lab", icon: Icon::Lab, accent: iyakki_tile_lab::ACCENT, hint: iyakki_app_lab::HINT }, make_lab)
    }
}

impl Default for LabTile {
    fn default() -> Self {
        LabTile::new()
    }
}

fn make_store(cx: &AppCx, _user: &str) -> StoreSdkApp {
    StoreSdkApp::new(Box::new(super::store_sdk::CoreStorePort::new(cx)))
}

impl StoreSdkTile {
    pub fn new() -> StoreSdkTile {
        SdkAppTile::with(StoreSdkApp::empty(), Look { title: "Store", icon: Icon::Store, accent: iyakki_tile_store::store::ACCENT, hint: iyakki_app_store::HINT }, make_store)
    }
}

impl Default for StoreSdkTile {
    fn default() -> Self {
        StoreSdkTile::new()
    }
}

pub(super) fn make_voice(cx: &AppCx, _user: &str) -> VoiceSdkApp {
    let mut app = VoiceSdkApp::new(Box::new(super::voice_sdk::CoreVoicePort::new(cx)))
        .with_dictate(Box::new(super::voice_dictate_sdk::CoreDictatePort::new(cx)))
        .with_recorder(Box::new(super::voice_rec_sdk::CoreRecorderPort::new(cx)))
        .with_mine(Box::new(super::voice_mine_sdk::CoreMinePort::new(cx)));
    // EXPERIMENTAL wake phrase (F-SDK-7703, moved from the older tile's heartbeat): the phrase was heard and the shell opened this app for it, so show the My IYAKKI
    // page and tap Talk, the same as the person would, once; the request is taken either way so a later app never taps by itself.
    if crate::agent().wakelisten_take_session_request() && cx.voice_settings().my_on {
        let _ = UiApp::run_tool(&mut app, "voice_mine_open", "{}");
        let _ = UiApp::run_tool(&mut app, "voice_mine_talk", "{}");
    }
    // The top-bar microphone menu: Dictate opens the Dictate page and starts it, Read aloud puts the copied text in the box and reads it. Both go through the
    // page's own tools (the Voice right, the consent card for a recogniser on another machine, the audit line); a refusal is the page's own sentence.
    if let Some((action, text)) = crate::agent().wake_take_mic_request() {
        match action.as_str() {
            "dictate" => {
                let _ = UiApp::run_tool(&mut app, "voice_dictate_open", "{}");
                let _ = UiApp::run_tool(&mut app, "voice_dictate_start", "{}");
            }
            "read" => {
                let _ = UiApp::run_tool(&mut app, "voice_read_text_set", &serde_json::json!({"text": text}).to_string());
                let _ = UiApp::run_tool(&mut app, "voice_read_start", "{}");
            }
            _ => {}
        }
    }
    app
}

impl VoiceTile {
    pub fn new() -> VoiceTile {
        SdkAppTile::with(VoiceSdkApp::empty(), Look { title: "Voice", icon: Icon::Speaker, accent: super::voice_types::ACCENT, hint: iyakki_app_voice::HINT }, make_voice)
    }
}

fn make_tales(cx: &AppCx, _user: &str) -> TalesSdkApp {
    // owner 2026-12-20: Create story lends the port to a worker (iyakki_ui_sdk::jobs), so the press never waits for the core or the model
    TalesSdkApp::background(Box::new(super::tales_sdk::CoreTalesPort::new(cx)))
}

impl TalesTile {
    pub fn new() -> TalesTile {
        SdkAppTile::with(TalesSdkApp::empty(), Look { title: "Tales", icon: Icon::Tales, accent: iyakki_tile_tales::ACCENT, hint: iyakki_app_tales::HINT }, make_tales)
    }
}

impl Default for TalesTile {
    fn default() -> Self {
        TalesTile::new()
    }
}

impl Default for VoiceTile {
    fn default() -> Self {
        VoiceTile::new()
    }
}

fn make_checkup(cx: &AppCx, _user: &str) -> CheckupSdkApp {
    CheckupSdkApp::new(Box::new(super::checkup_sdk::CoreCheckupPort::new(cx)))
}

impl CheckupTile {
    pub fn new() -> CheckupTile {
        SdkAppTile::with(CheckupSdkApp::empty(), Look { title: "Check-up", icon: Icon::Checkup, accent: iyakki_tile_checkup::ACCENT, hint: iyakki_app_checkup::HINT }, make_checkup)
    }
}

impl Default for CheckupTile {
    fn default() -> Self {
        CheckupTile::new()
    }
}

fn make_devtools(cx: &AppCx, _user: &str) -> DevToolsApp {
    DevToolsApp::new(Box::new(super::devtools_sdk::CoreDevToolsPort::new(cx)))
}

impl DevToolsTile {
    pub fn new() -> DevToolsTile {
        SdkAppTile::with(DevToolsApp::empty(), Look { title: "Developer tools", icon: Icon::Edit, accent: super::devtools::ACCENT, hint: iyakki_app_devtools::HINT }, make_devtools)
    }
}

impl Default for DevToolsTile {
    fn default() -> Self {
        DevToolsTile::new()
    }
}

fn make_machines(cx: &AppCx, _user: &str) -> iyakki_app_machines::MachinesApp {
    iyakki_app_machines::MachinesApp::new(Box::new(super::machines_port::CoreMachinesPort::new(cx)))
}

impl MachinesTile {
    pub fn new() -> MachinesTile {
        SdkAppTile::with(iyakki_app_machines::MachinesApp::empty(), Look { title: "MACHINES", icon: Icon::Mesh, accent: MACHINES_ACCENT, hint: iyakki_app_machines::HINT }, make_machines)
    }
}

impl Default for MachinesTile {
    fn default() -> Self {
        MachinesTile::new()
    }
}

/// STEREO on the UI SDK (F-CAM-31): the stereo camera's live view, distances, marks and the guided calibration, through the core's cameras and
/// stereo facets (`stereo_port.rs`); the camera card is the core's, as for CAMERAS. No switch and no older screen.
pub type StereoTile = SdkAppTile<iyakki_app_stereo::StereoApp>;

fn make_stereo(cx: &AppCx, user: &str) -> iyakki_app_stereo::StereoApp {
    // pictures and the wizard's status come from worker threads: the thread that draws never waits for the core (iyakki_ui_sdk::bgport)
    iyakki_app_stereo::StereoApp::new(
        Box::new(iyakki_ui_sdk::bgport::BgCameras::new(Box::new(super::cameras_port::CoreCameraPort::new(cx.core.clone(), user, iyakki_app_stereo::ID)))),
        Box::new(iyakki_ui_sdk::bgport::BgStereo::new(Box::new(super::stereo_port::CoreStereoPort::new(cx.core.clone(), user, iyakki_app_stereo::ID)))),
    )
}

impl StereoTile {
    pub fn new() -> StereoTile {
        SdkAppTile::with(iyakki_app_stereo::StereoApp::empty(), Look { title: "STEREO", icon: Icon::Camera, accent: STEREO_ACCENT, hint: iyakki_app_stereo::HINT }, make_stereo)
    }
}

impl Default for StereoTile {
    fn default() -> Self {
        StereoTile::new()
    }
}

fn make_doctor(cx: &AppCx, _user: &str) -> DoctorApp {
    DoctorApp::new(Box::new(super::doctor_sdk::CoreDoctorPort::new(cx)))
}

impl DoctorTile {
    pub fn new() -> DoctorTile {
        SdkAppTile::with(DoctorApp::empty(), Look { title: "Doctor", icon: Icon::Doctor, accent: crate::ui::ERR, hint: iyakki_app_doctor::HINT }, make_doctor)
    }
}

impl Default for DoctorTile {
    fn default() -> Self {
        DoctorTile::new()
    }
}

fn make_runlog(cx: &AppCx, _user: &str) -> RunLogApp {
    RunLogApp::new(Box::new(super::runlog_sdk::CoreRunLogPort::new(cx)))
}

impl RunLogTile {
    pub fn new() -> RunLogTile {
        SdkAppTile::with(RunLogApp::empty(), Look { title: "Runs", icon: Icon::Runs, accent: iyakki_app_runlog::ACCENT, hint: iyakki_app_runlog::HINT }, make_runlog)
    }
}

impl Default for RunLogTile {
    fn default() -> Self {
        RunLogTile::new()
    }
}

impl EditTile {
    pub fn new() -> EditTile {
        SdkAppTile::with(EditApp::new(Box::new(MemFiles::new())), Look { title: "EDIT", icon: Icon::Edit, accent: super::edit::ACCENT, hint: "SDK version · pinch or the size buttons change the text size · Esc back" }, make_edit)
    }
}

impl Default for EditTile {
    fn default() -> Self {
        EditTile::new()
    }
}

impl CliTile {
    pub fn new() -> CliTile {
        SdkAppTile::with(CliApp::new(Box::new(MemTerminal::new())), Look { title: "CLI", icon: Icon::Cli, accent: super::cli::ACCENT, hint: "SDK version · type a line · a change asks first · pinch changes the text size · Esc back" }, make_cli)
    }
}

impl Default for CliTile {
    fn default() -> Self {
        CliTile::new()
    }
}

/// FIREWALL on the UI SDK: the state of the firewall engine read through the shell's port; the one button asks the shell to open Settings -> Firewall.
pub type FirewallTile = SdkAppTile<FirewallApp>;

fn make_firewall(cx: &AppCx, user: &str, asked: &Asked) -> FirewallApp {
    FirewallApp::new(Box::new(super::firewall_sdk::CoreFirewallPort::new(iyakki_fw::service::Handle::Global, iyakki_fw::service::block_log(), cx.audit.clone(), user, asked.clone())))
}

/// The plain maker is never the one used (the tile makes its app with the request slot); it exists because every tile has one.
fn make_firewall_plain(cx: &AppCx, user: &str) -> FirewallApp {
    make_firewall(cx, user, &Asked::default())
}

impl FirewallTile {
    pub fn new() -> FirewallTile {
        let mut t = SdkAppTile::with(FirewallApp::empty(), Look { title: "Firewall", icon: Icon::Lock, accent: iyakki_app_firewall::ACCENT, hint: iyakki_app_firewall::HINT }, make_firewall_plain);
        t.make_asked = Some(make_firewall);
        t
    }
}

impl Default for FirewallTile {
    fn default() -> Self {
        FirewallTile::new()
    }
}

impl UsageTile {
    pub fn new() -> UsageTile {
        SdkAppTile::with(UsageApp::empty(), Look { title: "Usage", icon: Icon::Usage, accent: USAGE_ACCENT, hint: iyakki_app_usage::HINT }, make_usage)
    }
}

impl Default for UsageTile {
    fn default() -> Self {
        UsageTile::new()
    }
}

/// Whether the person chose the SDK version of this app (`iyakki_shared::sdkapps`; the old screen is the default).
pub fn chosen(cx: &AppCx, app: &str) -> bool {
    if app == iyakki_shared::sdkapps::IDE_BOARD {
        return super::board_host::chosen(&*cx.core, &cx.session.user);
    }
    iyakki_shared::sdkapps::is_chosen(cx.core.app_data().get(&cx.session.user, iyakki_shared::sdkapps::APP, iyakki_shared::sdkapps::KEY).as_deref(), app)
}

/// Whether every app's SDK version is chosen (the master switch reads on only then).
pub fn all_chosen(cx: &AppCx) -> bool {
    iyakki_shared::sdkapps::all_chosen(cx.core.app_data().get(&cx.session.user, iyakki_shared::sdkapps::APP, iyakki_shared::sdkapps::KEY).as_deref())
}

/// The tile to open for `app` when the person chose the SDK version, else `None` (the old screen opens).
pub fn tile_for(cx: &AppCx, app: iyakki_sec::policy::App) -> Option<Box<dyn App>> {
    tile_for_in(cx, app, &iyakki_cloudmode::CloudMode::desktop())
}

/// The same, told whether the machine runs in cloud mode (its hardware pages are then hidden from the Settings host).
pub fn tile_for_in(cx: &AppCx, app: iyakki_sec::policy::App, cloud: &iyakki_cloudmode::CloudMode) -> Option<Box<dyn App>> {
    use iyakki_sec::policy::App as P;
    CLOUD_MODE.with(|c| c.set(cloud.hides_page("display")));
    // the host's "open in the classic Settings" button: this one opening is the classic screen
    if matches!(app, P::Settings) && CLASSIC_ONCE.with(|c| c.replace(false)) {
        return None;
    }
    // F-SDK-330: the full RUNS screen on the SDK is the only RUNS (no switch, no older screen); the small screen (`runs`) is the person's choice
    if matches!(app, P::Runs) && !chosen(cx, "runs") {
        return Some(Box::new(RunLogTile::new()));
    }
    // the test bench is its own choice (`widgets`); it opens in place of SAMPLE
    if matches!(app, P::Sample) && chosen(cx, "widgets") {
        return Some(Box::new(WidgetsTile::new()));
    }
    // F-FLEET-33: MACHINES has no older screen and no switch
    if matches!(app, P::Machines) {
        return Some(Box::new(MachinesTile::new()));
    }
    // F-CAM-31: STEREO has no older screen and no switch
    if matches!(app, P::Stereo) {
        return Some(Box::new(StereoTile::new()));
    }
    // F-SDK-8702: the SDK Radio is the only RADIO; there is no switch and no older screen
    if matches!(app, P::Radio) {
        return Some(Box::new(RadioTile::new()));
    }
    // F-SDK-7703: the SDK LEARN and the SDK VOICE are the only ones; there is no switch and no older screen
    if matches!(app, P::Learn) {
        return Some(Box::new(LearnTile::new()));
    }
    if matches!(app, P::Voice) {
        return Some(Box::new(VoiceTile::new()));
    }
    // the SDK USAGE is the only USAGE (no switch, no older screen; the shell opened it itself): named here too, so the closed app keeps offering its tools to the assistant
    if matches!(app, P::Usage) {
        return Some(Box::new(UsageTile::new()));
    }
    if !chosen(cx, app.id()) {
        return None;
    }
    match app {
        P::Edit => Some(Box::new(EditTile::new())),
        P::Cli => Some(Box::new(CliTile::new())),
        P::Calendar => Some(Box::new(CalendarTile::new())),
        P::Radio => Some(Box::new(RadioTile::new())),
        P::Cameras => Some(Box::new(CamerasTile::new())),
        P::LinuxWin => Some(Box::new(LinuxWinSdkTile::new())),
        P::Remote => Some(Box::new(RemoteFilesTile::new())),
        P::Scan => Some(Box::new(NetScanTile::new())),
        P::Disks => Some(Box::new(DisksSdkTile::new())),
        P::Pdf => Some(Box::new(PdfSdkTile::new())),
        P::Runs => Some(Box::new(RunsTile::new())),
        P::Flows => Some(Box::new(FlowsSdkTile::new())),
        P::Doctor => Some(Box::new(DoctorTile::new())),
        P::DevTools => Some(Box::new(DevToolsTile::new())),
        P::Checkup => Some(Box::new(CheckupTile::new())),
        P::System => Some(Box::new(SystemTile::new())),
        P::Mesh => Some(Box::new(MeshTile::new())),
        P::Rag => Some(Box::new(RagTile::new())),
        P::Inbox => Some(Box::new(InboxTile::new())),
        P::Git => Some(Box::new(GitSdkTile::new())),
        P::K8s => Some(Box::new(K8sSdkTile::new())),
        P::Dash => Some(Box::new(DashSdkTile::new())),
        P::Lab => Some(Box::new(LabTile::new())),
        P::Store => Some(Box::new(StoreSdkTile::new())),
        P::Tales => Some(Box::new(TalesTile::new())),
        P::Chat => Some(Box::new(ChatTile::new())),
        P::Settings if iyakki_app_settings::READY => Some(Box::new(SettingsHostTile::new())),
        _ => None,
    }
}

/// Keep the person's choice for `app` (the Settings page and the chat tool call this; the shell reads it when the app opens).
pub fn set_chosen(core: &dyn Core, user: &str, app: &str, on: bool) -> Result<String, String> {
    use iyakki_shared::sdkapps as s;
    let data = core.app_data();
    if app == s::IDE_BOARD {
        // the AI IDE's Board tab (KI-9545): the core keeps it, the same key the chat tool writes
        data.set(user, s::APP, s::IDE_BOARD_KEY, if on { "on" } else { "off" })?;
        return Ok(s::describe_ide_board(Some(if on { "on" } else { "off" })));
    }
    let now = data.get(user, s::APP, s::KEY);
    let next = s::with(now.as_deref(), app, on)?;
    data.set(user, s::APP, s::KEY, &next)?;
    Ok(s::describe(Some(&next)))
}

/// The master switch: every app's SDK version on (`on`) or every one off, over the same kept text as [`set_chosen`].
pub fn set_all_chosen(core: &dyn Core, user: &str, on: bool) -> Result<String, String> {
    use iyakki_shared::sdkapps as s;
    let data = core.app_data();
    let now = data.get(user, s::APP, s::KEY);
    let next = if on { s::set_all(now.as_deref()) } else { s::clear_all(now.as_deref()) };
    data.set(user, s::APP, s::KEY, &next)?;
    Ok(s::describe(Some(&next)))
}

#[cfg(test)]
#[path = "settings_scrim_tests.rs"]
mod settings_scrim_tests;

#[cfg(test)]
#[path = "hud_theme_frames_tests.rs"]
mod hud_theme_frames_tests;

#[cfg(test)]
#[path = "assistant_sdk_tests.rs"]
mod assistant_sdk_tests;

#[cfg(test)]
#[path = "store_scroll_tests.rs"]
mod store_scroll_tests;

#[cfg(test)]
#[path = "chat_lvfix2_tests.rs"]
mod chat_lvfix2_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::Key;
    use iyakki_ui_sdk::event::Phase;
    use iyakki_ui_sdk::list::Op;

    /// F-SDK-7490o (test first): the Chat tile's chooser dialog is the working one, over the real Settings ports of the person.
    #[test]
    fn the_chat_apps_manage_models_dialog_has_the_settings_ports() {
        let (cx, _core) = bound_cx("chat-manage-port");
        assert!(make_chat(&cx, "admin").has_manage_port());
    }

    fn bound_cx(tag: &str) -> (AppCx, Arc<iyakki_core_fake::FakeCore>) {
        let mut cx = crate::apps::tests::cx_with_admin_store(tag);
        let core = Arc::new(iyakki_core_fake::FakeCore::new());
        cx.core = core.clone();
        (cx, core)
    }

    fn draw<A: UiApp>(t: &mut SdkAppTile<A>, cx: &AppCx) {
        let mut g = Gfx::new(1280, 720);
        t.render(&mut g, R { x: 0.0, y: 0.0, w: 1280.0, h: 720.0 }, 1.0, cx, 0);
    }

    /// F-SDK-3601: a finger on the touch screen reaches the PDF app only when the tile asks for fingers (`wants_touch`); on the HP it did not, so a swipe over the page
    /// could never turn it (the dev client's swipe is a mouse drag and no verdict on this). A fast sideways finger turns the page, and a finger lifted far to the
    /// right turns it back.
    #[test]
    fn a_finger_swipe_over_the_pdf_page_reaches_the_app_and_turns_the_page() {
        use crate::ui::TouchPhase;
        let cx = crate::apps::tests::cx_with_admin_store("sdkapps-pdf-swipe");
        let dl = crate::apps::browser::BrowserApp::downloads_dir(&cx).unwrap();
        let path = dl.join("swipe.pdf");
        std::fs::write(&path, crate::apps::pdf_sdk_tests::plain_helvetica_bytes()).unwrap();
        let mut t = PdfSdkTile::new();
        draw(&mut t, &cx);
        assert!(t.wants_touch(), "the shell gives a finger only to a tile that asks for it");
        t.host.app.open_path(&path.display().to_string()).unwrap();
        let wall = std::time::Instant::now();
        while wall.elapsed() < std::time::Duration::from_secs(40) && !(t.app().pages() >= 2 && t.app().page_origin().is_some()) {
            t.handle(&Event::Tick, &cx);
            draw(&mut t, &cx);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(t.app().pages() >= 2 && t.app().page_origin().is_some(), "the file is open and drawn");
        assert_eq!(t.app().page_number(), 1);
        let swipe = |t: &mut PdfSdkTile, from: i32, to: i32| {
            t.handle(&Event::Touch(TouchPhase::Down, from, 500), &cx);
            for i in 1..=6 {
                t.handle(&Event::Touch(TouchPhase::Move, from + (to - from) * i / 6, 500), &cx);
            }
            t.handle(&Event::Touch(TouchPhase::Up, to, 500), &cx);
        };
        swipe(&mut t, 900, 300);
        assert_eq!(t.app().page_number(), 2, "a swipe to the left turns to the next page");
        swipe(&mut t, 300, 900);
        assert_eq!(t.app().page_number(), 1, "a swipe to the right turns back");
    }

    fn tap<A: UiApp>(t: &mut SdkAppTile<A>, name: &str) {
        let l = t.host.record();
        let (x, y) = l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).unwrap_or_else(|| panic!("no control named {name}"));
        t.host.mouse(x, y, Phase::Down, 0);
        t.host.mouse(x, y, Phase::Up, 60);
    }

    /// F-SDK-7488: a made-up app that says whether something on its screen moves.
    struct Mover(bool);
    impl UiApp for Mover {
        fn id(&self) -> &'static str {
            "mover"
        }
        fn title(&self) -> String {
            "Mover".into()
        }
        fn wants_frames(&self) -> bool {
            self.0
        }
        fn event(&mut self, _ev: &iyakki_ui_sdk::event::UiEvent, _cx: &mut iyakki_ui_sdk::cx::UiCx) -> iyakki_ui_sdk::app::Flow {
            iyakki_ui_sdk::app::Flow::Stay
        }
        fn view(&mut self, _c: &mut dyn iyakki_ui_sdk::canvas::Canvas, _cx: &iyakki_ui_sdk::cx::UiCx) {}
    }

    /// KI-26600: an SDK app that has pages names the one on show, and the shell's tile hands that name to `iyakki dev state`.
    struct Paged;
    impl UiApp for Paged {
        fn id(&self) -> &'static str {
            "paged"
        }
        fn title(&self) -> String {
            "Paged".into()
        }
        fn page(&self) -> String {
            "Network".into()
        }
        fn event(&mut self, _ev: &iyakki_ui_sdk::event::UiEvent, _cx: &mut iyakki_ui_sdk::cx::UiCx) -> iyakki_ui_sdk::app::Flow {
            iyakki_ui_sdk::app::Flow::Stay
        }
        fn view(&mut self, _c: &mut dyn iyakki_ui_sdk::canvas::Canvas, _cx: &iyakki_ui_sdk::cx::UiCx) {}
    }

    #[test]
    fn the_tile_of_an_sdk_app_reports_the_page_the_app_names() {
        let tile = SdkAppTile::with(Paged, Look { title: "Paged", icon: Icon::Chat, accent: [0, 0, 0, 255], hint: "" }, |_cx, _user| Paged);
        assert_eq!(App::page(&tile), "Network", "dev state's page is the app's page");
        let none = SdkAppTile::with(Mover(false), Look { title: "Mover", icon: Icon::Chat, accent: [0, 0, 0, 255], hint: "" }, |_cx, _user| Mover(false));
        assert_eq!(App::page(&none), "", "an app without pages says nothing");
    }

    /// F-SDK-7488: the shell draws an open SDK app at the frame rate only while the app says something moves, and at the slow safety rate otherwise.
    #[test]
    fn the_shell_redraws_an_sdk_app_fast_only_while_the_app_says_it_moves() {
        fn mover(on: bool) -> SdkAppTile<Mover> {
            SdkAppTile::with(Mover(on), Look { title: "Mover", icon: Icon::Chat, accent: [0, 0, 0, 255], hint: "" }, |_cx, _user| Mover(false))
        }
        let moving = mover(true);
        let still = mover(false);
        assert!(moving.idle_redraw_ms() <= 33, "moving: a frame every 33 ms, got {}", moving.idle_redraw_ms());
        assert!(still.idle_redraw_ms() >= 250, "still: the slow safety net, got {}", still.idle_redraw_ms());
    }

    /// F-SDK-8400: the shell's FLOWS tile shows the Assistant button only once the core has given its app the assistant port (before, the empty app has no
    /// person behind it); the DASH tile shows it on an open board only, and never on the list of boards.
    #[test]
    fn the_assistant_button_is_drawn_in_the_shell_only_once_the_core_has_given_the_app_its_assistant() {
        let has_assistant_button = |l: &iyakki_ui_sdk::list::DisplayList| l.a11y().iter().any(|n| n.name == "Assistant");
        let (cx, _core) = bound_cx("assistant-button-flows");
        let mut flows = FlowsSdkTile::new();
        draw(&mut flows, &cx);
        assert!(flows.app().has_assistant(), "the core is there: the app has its assistant");
        assert!(has_assistant_button(&flows.host.record()), "the Assistant button is drawn for a flows app with the port");
        let mut dash = DashSdkTile::new();
        draw(&mut dash, &cx);
        assert!(!has_assistant_button(&dash.host.record()), "the list of boards has no Assistant button");
        let board = dash.host.app.boards().first().map(|b| b.id.clone()).expect("the core gives the person at least one board");
        dash.host.app.open(&board);
        assert!(has_assistant_button(&dash.host.record()), "an open board has the Assistant button");
    }

    /// F-SDK-7488: the full RUNS screen (RunLogApp) draws its Jobs list fast while a job runs, at the slow net once the job has ended, and not at all for the
    /// Runs list (no job moves there).
    #[test]
    fn the_runs_screen_jobs_list_is_drawn_fast_only_while_a_job_runs() {
        use iyakki_ui_sdk::runlog::{Job, JobState, MemRunLog};
        let job = |state: JobState| Job { id: "j1".into(), label: "nap".into(), command: "sleep 30".into(), state, started_ms: 0, ended_ms: 0, progress: None, last_line: "started".into(), last_active_ms: 0 };
        let mem = MemRunLog::new();
        mem.set_jobs(vec![job(JobState::Running)]);
        let mut t = SdkAppTile::with(RunLogApp::new(Box::new(mem.clone())), Look { title: "Runs", icon: Icon::Runs, accent: [0, 0, 0, 255], hint: "" }, |_cx, _user| RunLogApp::new(Box::new(MemRunLog::new())));
        assert!(t.idle_redraw_ms() >= 250, "the Runs list moves nothing, got {}", t.idle_redraw_ms());
        t.host.app.open_item("jobs");
        t.host.tick(33);
        assert!(t.idle_redraw_ms() <= 33, "a job runs on the Jobs list: a frame every 33 ms, got {}", t.idle_redraw_ms());
        // the jobs are read again on the app's own heartbeat (about every second while a job runs), so the ticks are spaced past it
        mem.set_jobs(vec![Job { ended_ms: 40, ..job(JobState::Succeeded) }]);
        t.host.tick(2_000);
        assert!(t.idle_redraw_ms() >= 250, "the job ended: the slow net, got {}", t.idle_redraw_ms());
        mem.set_jobs(Vec::new());
        t.host.tick(9_000);
        assert!(t.idle_redraw_ms() >= 250, "no job at all: the slow net, got {}", t.idle_redraw_ms());
    }

    /// F-SDK-8906: a made-up app that says whether its last tick changed anything.
    struct Tells(std::rc::Rc<std::cell::Cell<bool>>, std::rc::Rc<std::cell::Cell<bool>>);
    impl UiApp for Tells {
        fn id(&self) -> &'static str {
            "tells"
        }
        fn title(&self) -> String {
            "Tells".into()
        }
        fn wants_frames(&self) -> bool {
            self.1.get()
        }
        fn changed_by_tick(&self) -> bool {
            self.0.get()
        }
        fn event(&mut self, _ev: &iyakki_ui_sdk::event::UiEvent, _cx: &mut iyakki_ui_sdk::cx::UiCx) -> iyakki_ui_sdk::app::Flow {
            iyakki_ui_sdk::app::Flow::Stay
        }
        fn view(&mut self, _c: &mut dyn iyakki_ui_sdk::canvas::Canvas, _cx: &iyakki_ui_sdk::cx::UiCx) {}
    }

    /// F-SDK-8906 (written before the flag): an SDK app that says its tick changed nothing is drawn at a net of one second; before any heartbeat, after any
    /// event and after a tick that changed something it is the quarter second; an app that moves is drawn at the frame rate whatever its tick says.
    #[test]
    fn an_sdk_app_that_says_a_tick_changed_nothing_is_drawn_at_a_net_of_one_second() {
        let (changed, moves) = (std::rc::Rc::new(std::cell::Cell::new(false)), std::rc::Rc::new(std::cell::Cell::new(false)));
        let mut t = SdkAppTile::with(Tells(changed.clone(), moves.clone()), Look { title: "Tells", icon: Icon::Chat, accent: [0, 0, 0, 255], hint: "" }, |_cx, _user| Tells(Default::default(), Default::default()));
        assert_eq!(t.idle_redraw_ms(), 250, "before any heartbeat nothing is known");
        t.host.tick(33);
        assert_eq!(t.idle_redraw_ms(), 5000, "the tick changed nothing");
        t.host.event(&iyakki_ui_sdk::event::UiEvent::Key(iyakki_ui_sdk::event::UiKey::Char('x')));
        assert_eq!(t.idle_redraw_ms(), 250, "a key is drawn soon");
        changed.set(true);
        t.host.tick(66);
        assert_eq!(t.idle_redraw_ms(), 250, "a tick that changed something");
        changed.set(false);
        moves.set(true);
        t.host.tick(99);
        assert_eq!(t.idle_redraw_ms(), 33, "something that moves is drawn at the frame rate");
    }

    fn type_line(t: &mut CliTile, cx: &AppCx, line: &str) {
        t.handle(&Event::Paste(line.into()), cx);
        t.handle(&Event::Key(Key::Enter), cx);
    }

    #[test]
    fn the_two_tiles_are_the_old_apps_in_name_icon_and_colour_and_say_what_they_are() {
        let (e, c) = (EditTile::new(), CliTile::new());
        assert_eq!((e.title(), c.title()), ("EDIT", "CLI"));
        assert_eq!((e.accent(), c.accent()), (super::super::edit::ACCENT, super::super::cli::ACCENT));
        assert!(e.hint().starts_with("SDK version") && c.hint().starts_with("SDK version"));
        assert!(!e.wants_keyboard(), "the file list has no field in front: no keyboard");
        assert!(c.wants_keyboard(), "the command line has the focus at the start: the shell shows the keyboard button");
    }

    #[test]
    fn an_edit_tile_lists_the_persons_files_through_the_core_keeps_the_text_size_and_takes_the_pinch() {
        let (cx, core) = bound_cx("sdkapps-edit");
        let user = cx.session.user.clone();
        core.file_tree_fake().put_file(&user, "todo.txt", "buy bread");
        let mut t = EditTile::new();
        draw(&mut t, &cx);
        assert!(t.bound, "bound to the core on the first draw");
        t.handle(&Event::Tick, &cx);
        // F-SDK-9904: EDIT starts in its own folder and asks once for the home; after the person's yes the home is listed
        assert!(!t.app().files().names().contains(&"todo.txt".to_string()), "no home before the yes: {:?}", t.app().files().names());
        assert!(t.app().files().pending_question().is_some_and(|a| a.summary.contains("ALL your files")));
        t.handle(&Event::Key(crate::ui::Key::Char('y')), &cx);
        assert!(t.app().files().names().contains(&"todo.txt".to_string()), "{:?}", t.app().files().names());
        let before = t.app().zoom();
        assert_eq!(before, iyakki_app_edit::ZOOM_START);
        // two fingers apart: the text grows from the size it began at, and the end keeps it for the person
        t.handle(&Event::Pinch { scale_milli: 1500, x: 600, y: 300 }, &cx);
        t.handle(&Event::PinchEnd { scale_milli: 1500 }, &cx);
        let after = t.app().zoom();
        assert!(after > before && after <= iyakki_app_edit::ZOOM_MAX, "{before} -> {after}");
        assert_eq!(core.app_data().get(&user, "edit", iyakki_app_edit::ZOOM_KEY), Some(after.to_string()), "kept in the core under the app's own id");
        // the pinch is told in the app's own units: the screen scale and the area's corner are taken off
        let mut other = EditTile::new();
        draw(&mut other, &cx);
        assert_eq!(other.app().zoom(), after, "the next tile gets the size back");
        // a pinch that goes the other way never goes past the smallest size
        other.handle(&Event::Pinch { scale_milli: 10, x: 0, y: 0 }, &cx);
        other.handle(&Event::PinchEnd { scale_milli: 10 }, &cx);
        assert!(other.app().zoom() >= iyakki_app_edit::ZOOM_MIN);
    }

    #[test]
    fn a_cli_tile_runs_a_reading_line_asks_before_a_change_and_a_no_runs_nothing() {
        let (cx, core) = bound_cx("sdkapps-cli");
        let user = cx.session.user.clone();
        let mut t = CliTile::new();
        draw(&mut t, &cx);
        t.handle(&Event::Tick, &cx);
        type_line(&mut t, &cx, "echo hello");
        assert!(t.app().terminal().transcript().contains(&"ran: echo hello".to_string()), "{:?}", t.app().terminal().transcript());
        type_line(&mut t, &cx, "mkdir notes");
        assert!(t.app().terminal().pending_question().is_some(), "the core asked");
        assert!(!core.terminal_fake().log().iter().any(|l| l.contains("mkdir")), "nothing ran before the answer");
        tap(&mut t, "Deny");
        assert!(!core.terminal_fake().log().iter().any(|l| l.contains("mkdir")), "a no runs nothing");
        type_line(&mut t, &cx, "mkdir notes");
        tap(&mut t, "Allow");
        assert_eq!(core.terminal_fake().log().last().map(String::as_str), Some(format!("{user}: mkdir notes").as_str()));
        // the core knows the session by the app's own id, not SAMPLE's
        assert_eq!(t.look.title, "CLI");
    }

    #[test]
    fn a_cli_tile_opens_the_whole_session_only_after_the_yes_and_leaves_it() {
        let (cx, _core) = bound_cx("sdkapps-cli-full");
        let mut t = CliTile::new();
        draw(&mut t, &cx);
        t.handle(&Event::Tick, &cx);
        tap(&mut t, "Full");
        assert!(t.app().terminal().in_screen() && t.app().terminal().screen_text().is_none(), "asked, not running");
        t.handle(&Event::Key(Key::Char('y')), &cx);
        t.handle(&Event::Tick, &cx);
        assert!(t.app().terminal().screen_text().unwrap_or_default().contains("fake$"), "the session shows its screen");
        t.handle(&Event::Key(Key::Char('l')), &cx);
        t.handle(&Event::Key(Key::Char('s')), &cx);
        t.handle(&Event::Key(Key::Enter), &cx);
        t.handle(&Event::Tick, &cx);
        assert!(t.app().terminal().screen_text().unwrap_or_default().contains("ran: ls"), "{:?}", t.app().terminal().screen_text());
        tap(&mut t, "Leave");
        assert!(!t.app().terminal().in_screen());
    }

    #[test]
    fn a_chat_tile_opens_as_the_persons_choice_and_uses_the_shells_copy_slot_and_the_core_for_the_rest() {
        use iyakki_sec::policy::App as P;
        let _clip = iyakki_testkit::process_lock(iyakki_testkit::names::CLIPBOARD); // the clipboard is one per process
        let (cx, core) = bound_cx("sdkapps-chat");
        let user = cx.session.user.clone();
        // F-SDK-3506: the SDK Chat is the default; `classic-chat` goes back to the usual screen, and choosing it again brings the SDK Chat back
        assert!(tile_for(&cx, P::Chat).is_some(), "the SDK Chat is the default");
        set_chosen(&*core, &user, "chat", false).unwrap();
        assert!(tile_for(&cx, P::Chat).is_none(), "the person went back to the usual screen");
        set_chosen(&*core, &user, "chat", true).unwrap();
        let tile = tile_for(&cx, P::Chat).expect("chosen");
        assert_eq!((tile.title(), tile.accent()), ("Chat", iyakki_app_chat::ACCENT));
        // the real tile, bound to the person: the shell's copy slot is the port's
        let mut t = ChatTile::new();
        draw(&mut t, &cx);
        crate::ui::clipboard::copy("hello from the slot");
        tap(&mut t, "Paste");
        assert_eq!(t.app().input(), "hello from the slot");
        // the earlier conversations are the person's own runs (none yet): the list says so
        tap(&mut t, "Earlier");
        assert!(t.app().earlier_open());
        draw(&mut t, &cx);
        assert!(t.host.record().texts().iter().any(|s| s.contains("No earlier conversations.")));
        tap(&mut t, "Close");
        assert!(!t.app().earlier_open());
    }

    #[test]
    fn the_choice_is_the_persons_own_and_only_the_apps_with_a_version_have_one() {
        use iyakki_sec::policy::App as P;
        let (cx, core) = bound_cx("sdkapps-choice");
        let user = cx.session.user.clone();
        // owner 2026-12-16: EDIT opens the new screens by default; CLI waits for the person (OPT_IN, KI-4040)
        assert!(!chosen(&cx, "cli") && tile_for(&cx, P::Cli).is_none() && tile_for(&cx, P::Edit).is_some(), "EDIT is the default, CLI is not");
        let said = set_chosen(&*core, &user, "cli", true).unwrap();
        assert_eq!(said, iyakki_shared::sdkapps::describe(Some("cli")), "the sentence says what the person has now: the new screens everywhere but the apps that wait, and CLI");
        assert!(chosen(&cx, "cli") && chosen(&cx, "edit"));
        assert_eq!(tile_for(&cx, P::Cli).map(|t| t.title()), Some("CLI"));
        set_chosen(&*core, &user, "edit", false).unwrap();
        assert!(tile_for(&cx, P::Edit).is_none(), "EDIT went back to the usual screen");
        set_chosen(&*core, &user, "edit", true).unwrap();
        assert_eq!(tile_for(&cx, P::Edit).map(|t| t.title()), Some("EDIT"));
        assert!(tile_for(&cx, P::Markdown).is_none(), "an app with no SDK version never gets one");
        assert!(set_chosen(&*core, &user, "markdown", true).unwrap_err().contains("edit, cli, calendar, runs, chat, settings, widgets, doctor, cameras, linuxwin, remote, scan, devtools, checkup, system, disks, pdf, mesh, rag, inbox, tales, k8s, lab, store, flows, git and dash"));
        // another person has nothing chosen
        assert_eq!(core.app_data().get("bob", iyakki_shared::sdkapps::APP, iyakki_shared::sdkapps::KEY), None);
        set_chosen(&*core, &user, "cli", false).unwrap();
        assert!(tile_for(&cx, P::Cli).is_none() && tile_for(&cx, P::Edit).is_some());
    }

    #[test]
    fn the_settings_host_opens_with_real_panels_when_chosen_and_the_classic_screen_once_on_request() {
        use iyakki_sec::policy::App as P;
        let (cx, core) = bound_cx("sdkapps-settings-host");
        let user = cx.session.user.clone();
        // F-SDK-7503: the SDK Settings is the default for everyone; the classic screen is one explicit step away
        assert!(chosen(&cx, "settings") && iyakki_app_settings::READY, "the SDK version is the default");
        assert_eq!(tile_for(&cx, P::Settings).expect("the SDK version opens with no choice made").title(), "Settings");
        let said = set_chosen(&*core, &user, "settings", true).unwrap();
        assert!(said.contains("SETTINGS: the SDK version"), "{said}");
        // the host's classic request: this one opening is the classic screen, the next is the SDK version again
        open_classic_settings_once();
        assert!(tile_for(&cx, P::Settings).is_none());
        assert!(tile_for(&cx, P::Settings).is_some());
        // the host over the real ports: areas with panels and areas the classic screen has
        let mut t = SettingsHostTile::new();
        draw(&mut t, &cx);
        let listed = t.app().listed();
        for group in ["Look and screen", "Sound and devices", "Developer", "Network and sharing", "Account and people"] {
            assert!(listed.iter().any(|l| l == group), "{group} is a group branch: {listed:?}");
        }
        t.open_item("tab:appearance", &cx);
        assert!(t.app().shown().is_some(), "Appearance has its panel over the real port");
        draw(&mut t, &cx);
        t.open_item("tab:wifi", &cx);
        assert!(t.app().shown().is_none());
        draw(&mut t, &cx);
        tap(&mut t, "Open this page");
        assert_eq!(t.take_request(), Some((iyakki_app_settings::CLASSIC_APP.to_string(), "tab:wifi".to_string())), "the shell is asked for the classic screen on that page");
        assert_eq!(CLASSIC_SETTINGS, "settings-classic");
        let said = set_chosen(&*core, &user, "settings", false).unwrap();
        assert!(!chosen(&cx, "settings") && said.contains("SETTINGS: the usual screen"), "going back to the usual screen is the person's own word: {said}");
        assert!(tile_for(&cx, P::Settings).is_none(), "the person who went back gets the classic screen");
        set_chosen(&*core, &user, "settings", true).unwrap();
        assert!(chosen(&cx, "settings"));
    }

    #[test]
    fn the_tiles_hand_a_dock_open_to_the_shell_once() {
        let (cx, _core) = bound_cx("sdkapps-dock");
        let mut t = CliTile::new();
        draw(&mut t, &cx);
        assert_eq!(t.take_jump(), None);
        t.host.dock.open("markdown").unwrap();
        assert_eq!(t.take_jump(), Some(("markdown".to_string(), String::new())));
        assert_eq!(t.take_jump(), None);
    }

    /// A context with a real usage log (the older tile's own five calls and one of alice's), the person root, administrator or not.
    fn usage_cx(tag: &str, admin: bool) -> AppCx {
        let mut cx = crate::apps::tests::cx_with_admin_store(tag);
        let d = crate::apps::tests::temp_dir(&format!("{tag}-svc"));
        cx.services = crate::apps::tests::services_in(&d, Arc::new(crate::apps::tests::Offline));
        cx.services.on_login("root", "rootpass12", true);
        cx.session.policy.manage_settings = admin;
        let now = iyakki_clock::now_unix();
        let log = cx.usage();
        for (ago_h, user, model, i, o) in [(1, "root", "qwen3:8b", 1200u64, 800u64), (3, "root", "qwen3:8b", 5000, 2500), (30, "root", "llama3.2", 900, 400), (24 * 5, "root", "big-model", 40_000, 20_000), (24 * 40, "root", "big-model", 90_000, 30_000), (2, "alice", "qwen3:8b", 100_000, 50_000)] {
            log.record_at(now - ago_h * 3600, user, "p", model, i, o);
        }
        drop(log);
        cx
    }

    #[test]
    fn the_firewall_tile_has_the_name_icon_colour_and_hint_and_asks_the_shell_for_the_rules_page_once() {
        let cx = crate::apps::tests::cx_with_admin_store("sdkapps-firewall");
        let mut t = FirewallTile::new();
        assert_eq!((App::title(&t), App::accent(&t), App::hint(&t)), ("Firewall", iyakki_app_firewall::ACCENT, iyakki_app_firewall::HINT.to_string()));
        assert_eq!(std::mem::discriminant(&App::icon(&t)), std::mem::discriminant(&Icon::Lock));
        // bound by hand to an engine of its own (the process-wide one would be the machine's)
        t.bound = true;
        t.host.app = FirewallApp::new(Box::new(super::super::firewall_sdk::CoreFirewallPort::new(super::super::firewall_sdk::tests::handle(), iyakki_fw::blocked::BlockLog::new(), cx.audit.clone(), &cx.session.user, t.asked.clone())));
        assert_eq!(t.take_jump(), None);
        assert!(matches!(t.handle(&Event::Key(Key::Char('r')), &cx), Flow::Stay));
        assert_eq!(t.take_jump(), None, "reading asks for no other page");
        assert!(matches!(t.handle(&Event::Key(Key::Char('s')), &cx), Flow::Stay));
        assert_eq!(t.take_jump(), Some(("settings".to_string(), "tab:firewall".to_string())), "the shell is asked once, with the page");
        assert_eq!(t.take_jump(), None);
        tap(&mut t, "Open the rules");
        assert_eq!(t.take_jump(), Some(("settings".to_string(), "tab:firewall".to_string())));
        assert!(matches!(t.handle(&Event::Key(Key::Esc), &cx), Flow::Back));
    }

    /// KI-9700 / KI-19301 / KI-19401 / KI-19501 (test first): the keyboard walk through the shell's real path. The tile is only RENDERED (never `host.record()`, which the
    /// older tests' `tap` uses and which hid the bug): the host keeps the controls of a frame only for an app that draws a hover, so for FIREWALL (no hover, default
    /// Look) Tab found no control to walk to, drew no ring, fell through to the app, and Enter then pressed the first button.
    fn pixels<A: UiApp>(t: &mut SdkAppTile<A>, cx: &AppCx) -> Vec<u8> {
        let mut g = Gfx::new(1280, 720);
        t.render(&mut g, R { x: 0.0, y: 0.0, w: 1280.0, h: 720.0 }, 1.0, cx, 0);
        g.rgba().to_vec()
    }

    #[test]
    fn tab_on_the_rendered_firewall_tile_draws_a_ring_walks_two_buttons_presses_the_focused_one_and_esc_takes_the_ring_first() {
        let cx = crate::apps::tests::cx_with_admin_store("sdkapps-firewall-walk");
        let mut t = FirewallTile::new();
        t.bound = true;
        t.host.app = FirewallApp::new(Box::new(super::super::firewall_sdk::CoreFirewallPort::new(super::super::firewall_sdk::tests::handle(), iyakki_fw::blocked::BlockLog::new(), cx.audit.clone(), &cx.session.user, t.asked.clone())));
        t.host.look = look_now();
        let p0 = pixels(&mut t, &cx);
        assert!(matches!(t.handle(&Event::Key(Key::Tab), &cx), Flow::Stay));
        let p1 = pixels(&mut t, &cx);
        assert_eq!(t.host.walk_name().as_deref(), Some("Open the rules"), "the first Tab is on the first button");
        assert!(p0 != p1, "a ring is drawn: the picture changed");
        t.handle(&Event::Key(Key::Tab), &cx);
        let p2 = pixels(&mut t, &cx);
        assert_eq!(t.host.walk_name().as_deref(), Some("Read again"), "the second Tab is on the second button");
        assert!(p1 != p2, "the ring moved");
        t.handle(&Event::Key(Key::BackTab), &cx);
        assert_eq!(t.host.walk_name().as_deref(), Some("Open the rules"), "Shift+Tab walks back");
        t.handle(&Event::Key(Key::Tab), &cx);
        pixels(&mut t, &cx);
        t.handle(&Event::Key(Key::Enter), &cx);
        assert_eq!(t.take_jump(), None, "Tab, Tab, Enter pressed Read again, not Open the rules");
        assert!(matches!(t.handle(&Event::Key(Key::Esc), &cx), Flow::Stay), "Esc with a ring takes the ring away first");
        assert_eq!(t.host.walk_name(), None);
        let p3 = pixels(&mut t, &cx);
        assert!(p3 == p0, "the ring is gone");
        assert!(matches!(t.handle(&Event::Key(Key::Esc), &cx), Flow::Back), "a second Esc leaves");
    }

    #[test]
    fn enter_on_the_firewall_tile_after_one_tab_presses_the_first_button() {
        let cx = crate::apps::tests::cx_with_admin_store("sdkapps-firewall-walk1");
        let mut t = FirewallTile::new();
        t.bound = true;
        t.host.app = FirewallApp::new(Box::new(super::super::firewall_sdk::CoreFirewallPort::new(super::super::firewall_sdk::tests::handle(), iyakki_fw::blocked::BlockLog::new(), cx.audit.clone(), &cx.session.user, t.asked.clone())));
        pixels(&mut t, &cx);
        t.handle(&Event::Key(Key::Tab), &cx);
        pixels(&mut t, &cx);
        t.handle(&Event::Key(Key::Enter), &cx);
        assert_eq!(t.take_jump(), Some(("settings".to_string(), "tab:firewall".to_string())));
    }

    #[test]
    fn tab_on_the_rendered_usage_tile_puts_the_ring_on_a_control() {
        let cx = usage_cx("sdkapps-usage-walk", true);
        let mut t = UsageTile::new();
        let p0 = pixels(&mut t, &cx);
        t.handle(&Event::Key(Key::Tab), &cx);
        let p1 = pixels(&mut t, &cx);
        assert!(t.host.walk_name().is_some(), "Tab is on a control");
        assert!(p0 != p1, "a ring is drawn");
    }

    #[test]
    fn the_usage_tile_is_the_older_tile_in_name_icon_colour_and_words() {
        use iyakki_tile_api::App as Old;
        let (t, old) = (UsageTile::new(), iyakki_tile_usage::UsageApp::new());
        assert_eq!((App::title(&t), App::accent(&t)), (Old::title(&old), Old::accent(&old)));
        assert_eq!(std::mem::discriminant(&App::icon(&t)), std::mem::discriminant(&Old::icon(&old)));
        assert_eq!(App::hint(&t), Old::hint(&old));
        let (new_help, old_help) = (App::help(&t), Old::help(&old));
        assert_eq!(new_help.len(), old_help.len());
        assert!(new_help.iter().zip(&old_help).enumerate().all(|(i, (a, b))| i == 2 || a == b), "all help lines but the pointer line are the older tile's: {new_help:?}");
        assert!(!App::wants_keyboard(&t));
    }

    #[test]
    fn a_usage_tile_shows_the_real_usage_logs_numbers_for_the_person_and_for_everyone_for_an_administrator() {
        let cx = usage_cx("sdkapps-usage-admin", true);
        let mut t = UsageTile::new();
        draw(&mut t, &cx);
        assert!(t.bound, "bound to the core on the first draw");
        assert_eq!((t.app().range(), t.app().series().calls), (Range::Week, 4), "root's own week");
        assert!(matches!(t.handle(&Event::Key(Key::Char('1')), &cx), Flow::Stay));
        assert_eq!((t.app().range(), t.app().series().calls), (Range::Day, 2));
        t.handle(&Event::Key(Key::Char('e')), &cx);
        assert!(t.app().everyone());
        assert_eq!(t.app().series().calls, 3, "alice's call joins for an administrator");
        draw(&mut t, &cx);
        tap(&mut t, "Everyone");
        assert!(!t.app().everyone(), "the button is a control too");
        assert!(matches!(t.handle(&Event::Key(Key::Esc), &cx), Flow::Back));
    }

    #[test]
    fn a_usage_tile_for_anyone_else_only_ever_shows_their_own_numbers_and_has_no_everyone_button() {
        let cx = usage_cx("sdkapps-usage-user", false);
        let mut t = UsageTile::new();
        draw(&mut t, &cx);
        t.handle(&Event::Key(Key::Char('e')), &cx);
        assert!(!t.app().everyone());
        assert_eq!(t.app().series().calls, 4);
        assert!(!t.host.record().a11y().iter().any(|n| n.name == "Everyone" || n.name == "Only me"));
    }

    #[test]
    fn the_usage_port_refuses_in_words_what_the_person_may_not_see_and_what_the_program_is_not_given() {
        let mut denied = CoreUsagePort { src: Some(Arc::new(iyakki_tile_api::usage::NoUsage)), user: "bob".into(), may_see_all: false };
        assert!(!denied.can_see_everyone());
        assert_eq!(denied.series(Range::Day, Scope::Everyone).unwrap_err(), UsageError::Denied);
        assert!(denied.series(Range::Day, Scope::Mine).is_ok());
        let mut none = CoreUsagePort { src: None, user: "bob".into(), may_see_all: true };
        assert_eq!(none.series(Range::Day, Scope::Mine).unwrap_err(), UsageError::Unavailable);
    }

    /// One button at (10, 10) 100 by 50, and what the app was told of the pointer (F-SDK-341).
    struct Hov {
        want: bool,
        moves: Vec<(f32, f32)>,
        under: Vec<Option<u32>>,
    }

    impl UiApp for Hov {
        fn id(&self) -> &'static str {
            "hov"
        }
        fn title(&self) -> String {
            "HOV".into()
        }
        fn wants_hover(&self) -> bool {
            self.want
        }
        fn event(&mut self, ev: &UiEvent, _: &mut iyakki_ui_sdk::cx::UiCx) -> UiFlow {
            if let UiEvent::Pointer(p) = ev {
                self.moves.push((p.x, p.y));
            }
            UiFlow::Stay
        }
        fn view(&mut self, c: &mut dyn iyakki_ui_sdk::canvas::Canvas, cx: &iyakki_ui_sdk::cx::UiCx) {
            c.hit(iyakki_ui_sdk::geom::Rect::new(10.0, 10.0, 100.0, 50.0), iyakki_ui_sdk::canvas::Hit::new(5, "Button", iyakki_ui_sdk::canvas::Role::Button));
            self.under.push(cx.hover.action);
        }
    }

    fn hov_tile(want: bool) -> SdkAppTile<Hov> {
        fn make(_: &AppCx, _: &str) -> Hov {
            Hov { want: false, moves: vec![], under: vec![] }
        }
        let mut t = SdkAppTile::with(Hov { want, moves: vec![], under: vec![] }, Look { title: "HOV", icon: Icon::Clipboard, accent: [1, 2, 3, 255], hint: "" }, make);
        t.bound = true;
        t
    }

    #[test]
    fn a_hover_app_is_sent_the_pointer_in_its_own_units_and_a_still_or_outside_pointer_is_not_a_move() {
        let (cx, _) = bound_cx("sdkapps-hover");
        let mut t = hov_tile(true);
        let area = R { x: 100.0, y: 50.0, w: 400.0, h: 300.0 };
        let mut g = Gfx::new(1280, 720);
        t.render(&mut g, area, 2.0, &cx, 0);
        assert!(!g.probes().is_empty(), "every control is a hover probe, so the shell draws when the pointer crosses its edge");
        // pixel (150, 80) is logical (25, 15) at scale 2 from the area's corner: over the button
        t.handle(&Event::MouseMove(150, 80), &cx);
        assert_eq!(t.app().moves, vec![(25.0, 15.0)]);
        assert_eq!(t.host.hover().action, Some(5));
        t.handle(&Event::MouseMove(150, 80), &cx);
        assert_eq!(t.app().moves.len(), 1, "a pointer that did not move is not told again");
        t.handle(&Event::MouseMove(10, 10), &cx);
        assert_eq!(t.app().moves.len(), 1, "outside the pane is not a move of this app");
        assert_eq!(t.host.hover().action, None, "and the hover is gone");
        t.render(&mut g, area, 2.0, &cx, 1);
        assert_eq!(t.app().under.last(), Some(&None));
        t.handle(&Event::MouseMove(150, 80), &cx);
        t.render(&mut g, area, 2.0, &cx, 2);
        assert_eq!(t.app().under.last(), Some(&Some(5)), "the frame drawn after the move knows the control under the pointer");
    }

    /// Records the pointer it is given as (phase, x, y); asks for the press, drag and lift of the mouse over its text when `want` (KI-31000).
    struct Sel {
        want: bool,
        hover: bool,
        seen: Vec<(iyakki_ui_sdk::event::Phase, f32, f32)>,
    }

    impl UiApp for Sel {
        fn id(&self) -> &'static str {
            "sel"
        }
        fn title(&self) -> String {
            "SEL".into()
        }
        fn wants_hover(&self) -> bool {
            self.hover
        }
        fn wants_text_select(&self) -> bool {
            self.want
        }
        fn event(&mut self, ev: &UiEvent, _: &mut iyakki_ui_sdk::cx::UiCx) -> UiFlow {
            if let UiEvent::Pointer(p) = ev {
                self.seen.push((p.phase, p.x, p.y));
            }
            UiFlow::Stay
        }
        fn view(&mut self, c: &mut dyn iyakki_ui_sdk::canvas::Canvas, _cx: &iyakki_ui_sdk::cx::UiCx) {
            c.hit(iyakki_ui_sdk::geom::Rect::new(10.0, 10.0, 100.0, 50.0), iyakki_ui_sdk::canvas::Hit::new(5, "Button", iyakki_ui_sdk::canvas::Role::Button));
        }
    }

    fn sel_tile(want: bool) -> SdkAppTile<Sel> {
        sel_tile_hover(want, true)
    }

    fn sel_tile_hover(want: bool, hover: bool) -> SdkAppTile<Sel> {
        fn make(_: &AppCx, _: &str) -> Sel {
            Sel { want: false, hover: false, seen: vec![] }
        }
        let mut t = SdkAppTile::with(Sel { want, hover, seen: vec![] }, Look { title: "SEL", icon: Icon::Clipboard, accent: [1, 2, 3, 255], hint: "" }, make);
        t.bound = true;
        t
    }

    #[test]
    fn a_press_drag_and_lift_of_the_mouse_over_the_text_of_an_app_that_selects_reach_it_as_the_pointer_in_its_own_units() {
        use iyakki_ui_sdk::event::Phase;
        let (cx, _) = bound_cx("sdkapps-textselect");
        let mut t = sel_tile(true);
        let area = R { x: 100.0, y: 50.0, w: 400.0, h: 300.0 };
        let mut g = Gfx::new(1280, 720);
        t.render(&mut g, area, 2.0, &cx, 0);
        // a press the shell did not give to a control reaches the tile as MouseDown: pixel (300, 150) is logical (100, 50) at scale 2
        t.handle(&Event::MouseDown(300, 150), &cx);
        t.handle(&Event::MouseMove(340, 170), &cx);
        t.handle(&Event::MouseMove(400, 190), &cx);
        t.handle(&Event::MouseUp(400, 190), &cx);
        let seen = &t.app().seen;
        assert_eq!(seen.first(), Some(&(Phase::Down, 100.0, 50.0)), "{seen:?}");
        assert!(seen.iter().any(|s| s.0 == Phase::Move && s.1 == 120.0), "the moves while held: {seen:?}");
        assert_eq!(seen.last(), Some(&(Phase::Up, 150.0, 70.0)), "the lift: {seen:?}");
    }

    #[test]
    fn a_drag_over_the_text_of_an_app_that_selects_but_draws_no_hover_still_gets_the_moves_while_held_ki_22201() {
        use iyakki_ui_sdk::event::Phase;
        let (cx, _) = bound_cx("sdkapps-textselect-nohover");
        let mut t = sel_tile_hover(true, false);
        let mut g = Gfx::new(1280, 720);
        t.render(&mut g, R { x: 100.0, y: 50.0, w: 400.0, h: 300.0 }, 2.0, &cx, 0);
        t.handle(&Event::MouseDown(300, 150), &cx);
        t.handle(&Event::MouseMove(340, 170), &cx);
        t.handle(&Event::MouseMove(400, 190), &cx);
        t.handle(&Event::MouseUp(400, 190), &cx);
        let seen = &t.app().seen;
        assert!(seen.iter().filter(|s| s.0 == Phase::Move).count() >= 2, "the moves of a held drag reach the app: {seen:?}");
        assert_eq!(seen.last(), Some(&(Phase::Up, 150.0, 70.0)), "{seen:?}");
    }

    /// KI-35600: draws one picture (role `Image`) like a remote screen and asks for the raw pointer; says whether it takes the mouse's drag as a finger's.
    struct Pic {
        drag: bool,
    }

    impl UiApp for Pic {
        fn id(&self) -> &'static str {
            "pic"
        }
        fn title(&self) -> String {
            "PIC".into()
        }
        fn wants_pointer(&self) -> bool {
            true
        }
        fn wants_mouse_drag(&self) -> bool {
            self.drag
        }
        fn event(&mut self, _: &UiEvent, _: &mut iyakki_ui_sdk::cx::UiCx) -> UiFlow {
            UiFlow::Stay
        }
        fn view(&mut self, c: &mut dyn iyakki_ui_sdk::canvas::Canvas, _cx: &iyakki_ui_sdk::cx::UiCx) {
            c.hit(iyakki_ui_sdk::geom::Rect::new(10.0, 10.0, 100.0, 50.0), iyakki_ui_sdk::canvas::Hit::new(9, "Remote screen", iyakki_ui_sdk::canvas::Role::Image));
        }
    }

    fn pic_tile(drag: bool) -> SdkAppTile<Pic> {
        fn make(_: &AppCx, _: &str) -> Pic {
            Pic { drag: false }
        }
        let mut t = SdkAppTile::with(Pic { drag }, Look { title: "PIC", icon: Icon::Clipboard, accent: [1, 2, 3, 255], hint: "" }, make);
        t.bound = true;
        t
    }

    /// KI-35600 (written first, seen red): the tile says it owns the right button over the app's picture (the remote program's own menu), and nowhere else.
    #[test]
    fn the_tile_owns_the_right_button_over_the_picture_of_an_app_that_wants_the_pointer_and_nowhere_else_ki_35600() {
        let (cx, _) = bound_cx("sdkapps-owns-right");
        let mut t = pic_tile(false);
        let mut g = Gfx::new(1280, 720);
        t.render(&mut g, R { x: 100.0, y: 50.0, w: 400.0, h: 300.0 }, 2.0, &cx, 0);
        // the picture is at pixels x 120..320, y 70..170
        assert!(t.owns_right_click(200, 100), "inside the picture");
        assert!(!t.owns_right_click(130, 300), "below the picture, the pane around it is the shell's");
        assert!(!t.owns_right_click(400, 100), "right of the picture");
        // an app that draws no picture, or that does not want the pointer, owns nothing
        let mut sel = sel_tile(true);
        sel.render(&mut g, R { x: 100.0, y: 50.0, w: 400.0, h: 300.0 }, 2.0, &cx, 0);
        assert!(!sel.owns_right_click(200, 100));
    }

    /// KI-41400: the tile says what its app says about the mouse's drag.
    #[test]
    fn the_tile_takes_the_mouse_drag_as_a_fingers_only_when_the_app_says_so_ki_41400() {
        assert!(pic_tile(true).wants_mouse_drag());
        assert!(!pic_tile(false).wants_mouse_drag());
        assert!(!sel_tile(true).wants_mouse_drag());
    }

    /// F-SDK-443, KI-40800, KI-42100: records the pointer and the gestures it is given; draws one slider track (role `Slider`, action 7) like a Settings row.
    struct Slide {
        seen: Vec<(iyakki_ui_sdk::event::Phase, f32, f32)>,
        gestures: usize,
    }

    impl UiApp for Slide {
        fn id(&self) -> &'static str {
            "slide"
        }
        fn title(&self) -> String {
            "SLIDE".into()
        }
        fn wants_touch(&self) -> bool {
            true
        }
        fn wants_hover(&self) -> bool {
            true
        }
        fn event(&mut self, ev: &UiEvent, _: &mut iyakki_ui_sdk::cx::UiCx) -> UiFlow {
            match ev {
                UiEvent::Pointer(p) => self.seen.push((p.phase, p.x, p.y)),
                UiEvent::Gesture(_) => self.gestures += 1,
                _ => {}
            }
            UiFlow::Stay
        }
        fn view(&mut self, c: &mut dyn iyakki_ui_sdk::canvas::Canvas, _cx: &iyakki_ui_sdk::cx::UiCx) {
            c.hit(iyakki_ui_sdk::geom::Rect::new(10.0, 10.0, 100.0, 20.0), iyakki_ui_sdk::canvas::Hit::new(7, "Volume", iyakki_ui_sdk::canvas::Role::Slider));
        }
    }

    fn slide_tile() -> SdkAppTile<Slide> {
        fn make(_: &AppCx, _: &str) -> Slide {
            Slide { seen: vec![], gestures: 0 }
        }
        let mut t = SdkAppTile::with(Slide { seen: vec![], gestures: 0 }, Look { title: "SLIDE", icon: Icon::Clipboard, accent: [1, 2, 3, 255], hint: "" }, make);
        t.bound = true;
        t
    }

    #[test]
    fn a_press_on_a_slider_track_and_the_moves_the_shell_repeats_and_the_lift_reach_the_app_as_the_pointer_f_sdk_443() {
        use iyakki_ui_sdk::event::Phase;
        let (cx, _) = bound_cx("sdkapps-slider-mouse");
        let mut t = slide_tile();
        let mut g = Gfx::new(1280, 720);
        t.render(&mut g, R { x: 100.0, y: 50.0, w: 400.0, h: 300.0 }, 2.0, &cx, 0);
        // the track is at pixels x 120..320, y 70..110; the shell tells a press on a region with its place in the region
        t.handle(&Event::AreaAt(7, 50.0, 20.0), &cx);
        t.handle(&Event::AreaAt(7, 100.0, 20.0), &cx);
        t.handle(&Event::MouseUp(220, 90), &cx);
        let seen = &t.app().seen;
        assert_eq!(seen.first(), Some(&(Phase::Down, 35.0, 20.0)), "{seen:?}");
        assert!(seen.iter().any(|s| s.0 == Phase::Move && s.1 == 60.0), "the move while held: {seen:?}");
        assert_eq!(seen.last().map(|s| s.0), Some(Phase::Up), "{seen:?}");
    }

    #[test]
    fn a_finger_that_lands_on_a_slider_track_drags_the_slider_and_the_page_gets_no_drag_of_it_f_sdk_443() {
        use iyakki_ui_sdk::event::Phase;
        let (cx, _) = bound_cx("sdkapps-slider-finger");
        let mut t = slide_tile();
        let mut g = Gfx::new(1280, 720);
        t.render(&mut g, R { x: 100.0, y: 50.0, w: 400.0, h: 300.0 }, 2.0, &cx, 0);
        t.handle(&Event::Touch(TouchPhase::Down, 170, 90), &cx);
        t.handle(&Event::Touch(TouchPhase::Move, 220, 92), &cx);
        t.handle(&Event::Touch(TouchPhase::Move, 270, 92), &cx);
        t.handle(&Event::Touch(TouchPhase::Up, 270, 92), &cx);
        let seen = &t.app().seen;
        assert_eq!(seen.first(), Some(&(Phase::Down, 35.0, 20.0)), "{seen:?}");
        assert!(seen.iter().any(|s| s.0 == Phase::Move && s.1 == 85.0), "the finger's moves: {seen:?}");
        assert_eq!(seen.last().map(|s| s.0), Some(Phase::Up), "{seen:?}");
        assert_eq!(t.app().gestures, 0, "the same finger does not also drag the page");
    }

    #[test]
    fn a_finger_that_lands_beside_the_track_is_the_pages_as_before_f_sdk_443() {
        let (cx, _) = bound_cx("sdkapps-slider-finger-off");
        let mut t = slide_tile();
        let mut g = Gfx::new(1280, 720);
        t.render(&mut g, R { x: 100.0, y: 50.0, w: 400.0, h: 300.0 }, 2.0, &cx, 0);
        t.handle(&Event::Touch(TouchPhase::Down, 170, 250), &cx);
        t.handle(&Event::Touch(TouchPhase::Move, 170, 200), &cx);
        t.handle(&Event::Touch(TouchPhase::Move, 170, 150), &cx);
        t.handle(&Event::Touch(TouchPhase::Up, 170, 150), &cx);
        assert!(t.app().seen.is_empty(), "{:?}", t.app().seen);
        assert!(t.app().gestures > 0, "a drag off the track still reaches the page");
    }

    /// F-SDK-443, KI-40800, KI-42100: the whole chain of the real Settings tile on the Keyboard page, as the shell drives it: the slider's track is told with its
    /// place (`AreaAt`, the press and the moves the shell repeats) and its lift reaches the page as the pointer, so the value follows the mouse; a finger that lands
    /// on the track does the same through `Event::Touch`.
    #[test]
    fn the_scroll_speed_slider_of_the_real_settings_tile_follows_a_mouse_drag_and_a_finger_on_its_track_f_sdk_443() {
        let (cx, _core) = bound_cx("sdkapps-settings-slider");
        let mut t = SettingsHostTile::new();
        let area = R { x: 0.0, y: 0.0, w: 1920.0, h: 1200.0 };
        let mut g = Gfx::new(1920, 1200);
        t.render(&mut g, area, 1.0, &cx, 0);
        t.open_item("tab:keyboard", &cx);
        let mut g = Gfx::new(1920, 1200);
        t.render(&mut g, area, 1.0, &cx, 1);
        let value = |t: &mut SdkAppTile<SettingsHostApp>| -> String {
            t.host.record().ops.iter().find_map(|o| if let Op::Hit(_, h) = o { (h.name == "Scroll speed" && h.role == iyakki_ui_sdk::canvas::Role::Slider).then(|| h.value.clone()) } else { None }).expect("the Scroll speed slider")
        };
        let track = |g: &Gfx| g.hits.iter().find(|h| h.label == "Scroll speed" && matches!(h.ev, Event::Area(_))).map(|h| (h.rect, h.ev.clone())).expect("the track is a region the shell tells the press of");
        let before = value(&mut t);
        let (r, ev) = track(&g);
        let Event::Area(id) = ev else { unreachable!() };
        // the mouse: press at three quarters of the track, move to a quarter, lift
        t.handle(&Event::AreaAt(id, r.w * 0.75, r.h / 2.0), &cx);
        t.render(&mut g, area, 1.0, &cx, 2);
        let pressed = value(&mut t);
        assert_ne!(pressed, before, "a press on the track sets the value under the pointer");
        t.handle(&Event::AreaAt(id, r.w * 0.25, r.h / 2.0), &cx);
        t.render(&mut g, area, 1.0, &cx, 3);
        let dragged = value(&mut t);
        assert_ne!(dragged, pressed, "the move while held carries the value on: {pressed} then {dragged}");
        t.handle(&Event::MouseUp((r.x + r.w * 0.25) as i32, (r.y + r.h / 2.0) as i32), &cx);
        // a finger: down at the right end, up at the left end
        let mut g = Gfx::new(1920, 1200);
        t.render(&mut g, area, 1.0, &cx, 4);
        let (r, _) = track(&g);
        let y = (r.y + r.h / 2.0) as i32;
        t.handle(&Event::Touch(TouchPhase::Down, (r.x + r.w - 2.0) as i32, y), &cx);
        t.render(&mut g, area, 1.0, &cx, 5);
        let right = value(&mut t);
        t.handle(&Event::Touch(TouchPhase::Move, (r.x + r.w * 0.5) as i32, y), &cx);
        t.handle(&Event::Touch(TouchPhase::Move, (r.x + 2.0) as i32, y), &cx);
        t.handle(&Event::Touch(TouchPhase::Up, (r.x + 2.0) as i32, y), &cx);
        t.render(&mut g, area, 1.0, &cx, 6);
        let left = value(&mut t);
        assert_ne!(right, left, "a finger dragged along the track moves the value: {right} then {left}");
    }

    /// KI-31101: an app that offers the shell's Copy / Select all menu (`UiApp::text_selected`).
    struct Words(Option<bool>);

    impl UiApp for Words {
        fn id(&self) -> &'static str {
            "words"
        }
        fn title(&self) -> String {
            "WORDS".into()
        }
        fn text_selected(&self) -> Option<bool> {
            self.0
        }
        fn event(&mut self, _: &UiEvent, _: &mut iyakki_ui_sdk::cx::UiCx) -> UiFlow {
            UiFlow::Stay
        }
        fn view(&mut self, _: &mut dyn iyakki_ui_sdk::canvas::Canvas, _: &iyakki_ui_sdk::cx::UiCx) {}
    }

    #[test]
    fn the_right_click_menu_of_the_shell_gets_copy_while_words_are_selected_and_select_all_from_an_app_that_selects_ki_31101() {
        fn make(_: &AppCx, _: &str) -> Words {
            Words(None)
        }
        let look = || Look { title: "WORDS", icon: Icon::Clipboard, accent: [1, 2, 3, 255], hint: "" };
        let items = |s: Option<bool>| SdkAppTile::with(Words(s), look(), make).context_items(5, 5).into_iter().map(|i| (i.id, i.enabled)).collect::<Vec<_>>();
        assert_eq!(items(Some(true)), vec![("copy".to_string(), true), ("selall".to_string(), true)]);
        assert_eq!(items(Some(false)), vec![("copy".to_string(), false), ("selall".to_string(), true)], "no selection: Copy is greyed");
        assert!(items(None).is_empty(), "an app that does not select adds nothing to the menu");
    }

    #[test]
    fn a_press_outside_the_pane_and_a_lift_that_was_not_ours_are_not_given_to_the_app() {
        let (cx, _) = bound_cx("sdkapps-textselect-out");
        let mut t = sel_tile(true);
        let mut g = Gfx::new(1280, 720);
        t.render(&mut g, R { x: 100.0, y: 50.0, w: 400.0, h: 300.0 }, 2.0, &cx, 0);
        t.handle(&Event::MouseDown(10, 10), &cx);
        t.handle(&Event::MouseUp(10, 10), &cx);
        t.handle(&Event::MouseUp(300, 150), &cx);
        assert!(t.app().seen.iter().all(|s| s.0 != iyakki_ui_sdk::event::Phase::Down && s.0 != iyakki_ui_sdk::event::Phase::Up), "{:?}", t.app().seen);
    }

    #[test]
    fn an_app_that_does_not_select_is_sent_no_press_or_lift_as_before() {
        let (cx, _) = bound_cx("sdkapps-textselect-off");
        let mut t = sel_tile(false);
        let mut g = Gfx::new(1280, 720);
        t.render(&mut g, R { x: 100.0, y: 50.0, w: 400.0, h: 300.0 }, 2.0, &cx, 0);
        t.handle(&Event::MouseDown(300, 150), &cx);
        t.handle(&Event::MouseUp(300, 150), &cx);
        assert!(t.app().seen.iter().all(|s| s.0 == iyakki_ui_sdk::event::Phase::Move), "{:?}", t.app().seen);
    }

    #[test]
    fn an_app_that_does_not_draw_a_hover_is_sent_nothing_and_has_no_probes_as_before() {
        let (cx, _) = bound_cx("sdkapps-nohover");
        let mut t = hov_tile(false);
        let mut g = Gfx::new(1280, 720);
        t.render(&mut g, R { x: 0.0, y: 0.0, w: 1280.0, h: 720.0 }, 1.0, &cx, 0);
        assert!(g.probes().is_empty(), "no probe, no extra redraw");
        t.handle(&Event::MouseMove(20, 20), &cx);
        assert!(t.app().moves.is_empty());
        assert_eq!(g.hits.len(), 1, "the control is still a hit region for a click");
    }

    /// Records every key event it is given (F-SDK-342).
    struct Typist {
        all: bool,
        walk: bool,
        keys: Vec<UiEvent>,
    }

    impl UiApp for Typist {
        fn id(&self) -> &'static str {
            "typist"
        }
        fn title(&self) -> String {
            "TYPIST".into()
        }
        fn wants_all_keys(&self) -> bool {
            self.all
        }
        fn wants_walk_keys(&self) -> bool {
            self.walk
        }
        fn event(&mut self, ev: &UiEvent, _: &mut iyakki_ui_sdk::cx::UiCx) -> UiFlow {
            if matches!(ev, UiEvent::Key(_) | UiEvent::KeyMod(..)) {
                self.keys.push(ev.clone());
            }
            UiFlow::Stay
        }
        fn view(&mut self, _: &mut dyn iyakki_ui_sdk::canvas::Canvas, _: &iyakki_ui_sdk::cx::UiCx) {}
    }

    fn typist(all: bool) -> SdkAppTile<Typist> {
        fn make(_: &AppCx, _: &str) -> Typist {
            Typist { all: false, walk: false, keys: vec![] }
        }
        let mut t = SdkAppTile::with(Typist { all, walk: false, keys: vec![] }, Look { title: "TYPIST", icon: Icon::Clipboard, accent: [1, 2, 3, 255], hint: "" }, make);
        t.bound = true;
        t
    }

    fn shell_keys() -> Vec<Key> {
        vec![
            Key::Char('a'),
            Key::Ctrl('c'),
            Key::Ctrl('V'),
            Key::Alt('x'),
            Key::BackTab,
            Key::Home,
            Key::End,
            Key::PageUp,
            Key::PageDown,
            Key::F(5),
            Key::F(13),
            Key::Nav { nav: Nav::Left, shift: true, ctrl: true },
            Key::Nav { nav: Nav::PageDown, shift: false, ctrl: false },
            Key::Up,
            Key::Enter,
        ]
    }

    #[test]
    fn an_app_that_asked_for_every_key_is_given_the_shells_modifier_and_extra_keys() {
        let (cx, _) = bound_cx("sdkapps-keys-all");
        let mut t = typist(true);
        for k in shell_keys() {
            t.handle(&Event::Key(k), &cx);
        }
        let ctrl_shift = Mods { shift: true, ctrl: true, alt: false };
        assert_eq!(
            t.app().keys,
            vec![
                UiEvent::Key(UiKey::Char('a')),
                UiEvent::KeyMod(UiKey::Char('c'), Mods::CTRL),
                UiEvent::KeyMod(UiKey::Char('v'), ctrl_shift),
                UiEvent::KeyMod(UiKey::Char('x'), Mods::ALT),
                UiEvent::KeyMod(UiKey::Tab, Mods::SHIFT),
                UiEvent::Key(UiKey::Home),
                UiEvent::Key(UiKey::End),
                UiEvent::Key(UiKey::PageUp),
                UiEvent::Key(UiKey::PageDown),
                UiEvent::Key(UiKey::F(5)),
                UiEvent::KeyMod(UiKey::Left, Mods { shift: true, ctrl: true, alt: false }),
                UiEvent::Key(UiKey::PageDown),
                UiEvent::Key(UiKey::Up),
                UiEvent::Key(UiKey::Enter),
            ],
            "F13 is no key of the SDK"
        );
    }

    /// F-SDK-7495: an app that opted in to the second walk key is given F6 by the shell's key path (the host takes it: the app is not told) and no other
    /// extended key; the plain keys are still the app's.
    #[test]
    fn the_shell_gives_f6_to_the_walk_of_an_app_that_opted_in_and_no_other_extended_key() {
        let (cx, _) = bound_cx("sdkapps-keys-walk");
        let mut t = typist(false);
        t.host.app.walk = true;
        for k in [Key::F(6), Key::F(5), Key::Home, Key::Ctrl('c'), Key::Char('a'), Key::Enter] {
            t.handle(&Event::Key(k), &cx);
        }
        assert_eq!(t.app().keys, vec![UiEvent::Key(UiKey::Char('a')), UiEvent::Key(UiKey::Enter)], "F6 was the walk's, F5 and Home are not given");
        // the app that did not opt in: F6 goes the older way (nothing)
        let mut u = typist(false);
        u.handle(&Event::Key(Key::F(6)), &cx);
        assert!(u.app().keys.is_empty());
    }

    /// F-SDK-9947 (test first): Ctrl+Tab and Ctrl+Shift+Tab, now a key of the shell's reader, are the walk key of an app that opted in (the host takes them: the app is
    /// not told) and nothing for one that did not; the tile says it wants them so the reader makes them.
    #[test]
    fn the_shell_gives_ctrl_tab_to_the_walk_of_an_app_that_opted_in_and_to_no_other() {
        let (cx, _) = bound_cx("sdkapps-keys-ctrl-tab");
        let mut t = typist(false);
        assert!(!t.wants_walk(), "an app that did not opt in does not ask the reader for Ctrl+Tab");
        t.host.app.walk = true;
        assert!(t.wants_walk(), "an app that opted in asks for it");
        for k in [Key::CtrlTab { back: false }, Key::CtrlTab { back: true }, Key::Char('a')] {
            t.handle(&Event::Key(k), &cx);
        }
        assert_eq!(t.app().keys, vec![UiEvent::Key(UiKey::Char('a'))], "both Ctrl+Tab keys were the walk's");
        let mut u = typist(false);
        u.handle(&Event::Key(Key::CtrlTab { back: false }), &cx);
        assert!(u.app().keys.is_empty(), "an app that did not opt in is given nothing");
        // an app that wants every key is given it with its modifiers, like any other key
        assert_eq!(key_parts(&Key::CtrlTab { back: true }), Some((UiKey::Tab, Mods { shift: true, ctrl: true, alt: false })));
        assert_eq!(key_parts(&Key::CtrlTab { back: false }), Some((UiKey::Tab, Mods::CTRL)));
    }

    #[test]
    fn an_app_that_did_not_ask_is_given_exactly_the_keys_the_shell_always_mapped() {
        let (cx, _) = bound_cx("sdkapps-keys-old");
        let mut t = typist(false);
        for k in shell_keys() {
            t.handle(&Event::Key(k), &cx);
        }
        assert_eq!(t.app().keys, vec![UiEvent::Key(UiKey::Char('a')), UiEvent::Key(UiKey::Up), UiEvent::Key(UiKey::Enter)]);
        // and the shared map of the older tiles is as it was
        assert_eq!(SampleTile::map(&Event::Key(Key::Home)), None);
        assert_eq!(SampleTile::map(&Event::Key(Key::Ctrl('c'))), None);
        assert_eq!(SampleTile::map(&Event::Key(Key::BackTab)), None);
    }

    #[test]
    fn the_key_map_names_every_shell_key_it_can_and_nothing_else() {
        assert_eq!(key_parts(&Key::Ctrl('C')), Some((UiKey::Char('c'), Mods { shift: true, ctrl: true, alt: false })));
        assert_eq!(key_parts(&Key::Alt('1')), Some((UiKey::Char('1'), Mods::ALT)));
        assert_eq!(key_parts(&Key::F(0)), None);
        assert_eq!(key_parts(&Key::F(12)), Some((UiKey::F(12), Mods::NONE)));
        assert_eq!(key_parts(&Key::Nav { nav: Nav::End, shift: false, ctrl: true }), Some((UiKey::End, Mods::CTRL)));
        assert_eq!(key_parts(&Key::Backspace), Some((UiKey::Backspace, Mods::NONE)));
    }
    /// F-CAM-31 (written first): STEREO is a tile of its own (the app `stereo` of the policy, no switch, no older screen) over the core's cameras and
    /// stereo facets: it opens on the camera page with its three pages and lists the person's stereo camera.
    #[test]
    fn the_stereo_tile_opens_with_no_switch_and_lists_the_persons_stereo_camera() {
        use iyakki_core_api::cameras::{ModeInfo, StereoInfo};
        use iyakki_core_fake::FakeCam;
        use iyakki_sec::policy::App as P;
        let (cx, core) = bound_cx("sdkapps-stereo");
        let user = cx.session.user.clone();
        let modes = vec![ModeInfo { width: 1600, height: 600, format: "MJPEG".into(), fps: vec![30.0] }];
        core.cameras_fake().add(FakeCam::new("usb:video0", "3D USB Camera", &user).with_modes(modes.clone()));
        core.cameras_fake().add(FakeCam::new("front", "Front door", &user));
        core.cameras_fake().add_pair(StereoInfo { id: "stereo:video0".into(), name: "3D USB Camera".into(), kind: "side_by_side".into(), left: "usb:video0".into(), right: "usb:video0".into(), basis: "a wide picture".into(), modes });
        assert_eq!(tile_for(&cx, P::Stereo).map(|t| t.title()), Some("STEREO"), "the STEREO tile opens without any choice");
        let mut t = StereoTile::new();
        assert_eq!(t.accent(), STEREO_ACCENT, "STEREO has its own header colour, not the CAMERAS one");
        draw(&mut t, &cx);
        assert!(t.bound);
        t.host.tick(0);
        let l = t.host.record();
        for page in ["Camera", "Stereo", "Calibrate"] {
            assert!(l.texts().iter().any(|x| *x == page), "{page}: {:?}", l.texts());
        }
        assert!(l.texts().iter().any(|x| x.contains("3D USB Camera")), "the person's stereo camera is listed: {:?}", l.texts());
    }

    #[test]
    fn a_cameras_tile_lists_the_persons_cameras_asks_before_any_picture_and_saves_a_snapshot_only_after_yes() {
        use iyakki_core_fake::FakeCam;
        use iyakki_sec::policy::App as P;
        let (cx, core) = bound_cx("sdkapps-cameras");
        let user = cx.session.user.clone();
        core.cameras_fake().add(FakeCam::new("front", "Front door", &user));
        // two cameras of the person: the list to tick is shown (with exactly one camera the view goes straight to the card, owner 2026-12-04)
        core.cameras_fake().add(FakeCam::new("garage", "Garage", &user));
        core.cameras_fake().add(FakeCam::new("yard", "Yard", "somebody-else"));
        core.cameras_fake().push_solid("front", 4, 2, [10, 20, 30]);
        assert!(tile_for(&cx, P::Cameras).is_none(), "the usual screen is the default");
        set_chosen(&*core, &user, "cameras", true).unwrap();
        assert_eq!(tile_for(&cx, P::Cameras).map(|t| t.title()), Some("Cameras"));
        let mut t = CamerasTile::new();
        assert_eq!(t.accent(), crate::apps::cameras::ACCENT, "the same colour as the usual screen");
        draw(&mut t, &cx);
        assert!(t.bound);
        t.host.tick(0);
        let l = t.host.record();
        assert!(l.texts().iter().any(|x| x.contains("[ ] Front door")), "{:?}", l.texts());
        assert!(!l.texts().iter().any(|x| x.contains("Yard")), "a camera of someone else is not listed");
        tap(&mut t, "[ ] Front door (Live)");
        tap(&mut t, "Show 1 camera");
        for ms in (100..1500).step_by(100) {
            t.host.tick(ms);
        }
        assert_eq!(core.cameras_fake().pulled("front"), 0, "nothing is pulled before the question is allowed");
        tap(&mut t, "Allow while this app is open");
        // the pictures come from a worker thread (BgCameras), so the first one arrives when the thread has run, not after a fixed number of beats (this
        // failed on the loaded gate machine of 2026-12-20): tick until the port has been asked
        let mut ms = 1500;
        iyakki_testkit::wait_until(iyakki_testkit::BUDGET, || {
            ms += 100;
            t.host.tick(ms);
            core.cameras_fake().pulled("front") > 0
        });
        t.host.event(&UiEvent::Key(UiKey::Char('s')));
        assert!(core.cameras_fake().snapshots().is_empty(), "a snapshot asks first");
        t.host.event(&UiEvent::Key(UiKey::Char('y')));
        iyakki_testkit::wait_until(iyakki_testkit::BUDGET, || {
            ms += 100;
            t.host.tick(ms);
            !core.cameras_fake().snapshots().is_empty()
        });
        assert_eq!(core.cameras_fake().snapshots(), vec![(user.clone(), "front".to_string())]);
    }
}
