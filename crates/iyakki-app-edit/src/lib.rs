//! EDIT as an SDK app (F-SDK-34, batch 4): the folder list (`FilesView`), the editor (`EditorView`) and the assistant beside it (`ChatView`),
//! written only against `iyakki-ui-sdk`, so the same source runs in the shell, in a browser or client and as a WASM tile (`src/guest.rs`).
//!
//! * Files: choosing a file opens it in the editor. The app never sees where the home is; the core's files port reads and, after the person's
//!   yes, writes (Save asks through the files view, never by itself).
//! * The editor: the engine and the review of the assistant's changes are the view's (`EditorView`): a change is never applied by itself.
//! * The assistant: a conversation of its own named `edit`; it is given the document and the selection, and a reply with changes becomes a
//!   proposal in the editor.
//! * Text size: two buttons and the pinch. The pinch is delivered to a tile only when the tile declares tile ABI 3 (this one does, feature
//!   `tile`); the size is kept through the storage port when there is one.
//!
//! The old EDIT screen (`iyakki-apps` `edit*.rs`) stays until the apps move over (the owner's order: not before Impl is 100).

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::assistant::{AssistantPort, SessionConfig};
use iyakki_ui_sdk::jobsview::JobsView;
use iyakki_ui_sdk::runlog::RunLogPort;
use iyakki_ui_sdk::canvas::{Canvas, Hit, Role};
use iyakki_ui_sdk::chatview::{ChatView, Entry};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::desktop::DockStatus;
use iyakki_ui_sdk::editorview::{self, EditorView};
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::files::FilesPort;
use iyakki_ui_sdk::filesview::{self, FilesView};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::ports::{OpenRequestPort, StoragePort};
use iyakki_ui_sdk::scrollroute::ScrollRoute;
use iyakki_ui_sdk::size::{SizeClass, TypeRole};
use iyakki_ui_sdk::tokens::Space;
use iyakki_ui_sdk::widgets;
use iyakki_ui_sdk::zoom::ZoomChange;

#[cfg(all(target_arch = "wasm32", feature = "tile"))]
mod guest;

/// `tile.wasm`: the wasm32 build of this app (`cargo build --release --lib --target wasm32-unknown-unknown -p iyakki-app-edit --features tile`,
/// recorded in `tile.wasm.sha256`), the module the browser host serves as the EDIT tile. `tests/wasm32_guest.rs` builds it again and checks it behaves like this file.
#[cfg(not(target_arch = "wasm32"))]
pub const TILE_WASM: &[u8] = include_bytes!("../tile.wasm");

/// The capabilities the tile asks for, the same as `tile_caps` in `app.toml`: the browser host checks them before any call reaches the core.
pub const TILE_CAPS: [&str; 5] = ["home", "assistant", "storage", "dock", "app.take_open"];

/// The app id the launcher, the dock and the policy know it by.
pub const ID: &str = "edit";
/// The storage key of the text size.
pub const ZOOM_KEY: &str = "text-size";
/// The text size as a thousandth of the person's own size: the smallest, the largest, the start and one button press.
pub use iyakki_ui_sdk::zoom::TextZoom;
pub const ZOOM_MIN: u32 = TextZoom::MIN;
pub const ZOOM_MAX: u32 = TextZoom::MAX;
pub const ZOOM_START: u32 = TextZoom::START;
pub const ZOOM_STEP: u32 = TextZoom::STEP;

const A_FILES: u32 = 1;
const A_ASSIST: u32 = 2;
const A_SMALLER: u32 = 3;
const A_BIGGER: u32 = 4;
/// F-SDK-9303: the bar button that shows or hides the strip of detached jobs under the assistant.
const A_JOBS: u32 = 5;
const JOBS_BASE: u32 = 4_000;
/// The strip takes at most this share of the assistant column, and never more than this many rows of controls.
const JOBS_SHARE: f32 = 0.4;
const JOBS_ROWS: f32 = 8.0;
/// How many buttons the bar holds, with and without the assistant.
const BAR_WITH_ASSISTANT: f32 = 4.0;
const BAR_PLAIN: f32 = 3.0;
const FILES_BASE: u32 = 1_000;
const EDITOR_BASE: u32 = 2_000;
const CHAT_BASE: u32 = 3_000;
/// F-SDK-8304: the model chooser of the assistant (`iyakki_ui_sdk::modelpicker`, `ACTIONS` numbers).
const PICKER_BASE: u32 = 5_000;
/// The scroll regions of the editor pane (`ScrollRoute`).
const REGION_EDITOR: u8 = 1;
const REGION_CHAT: u8 = 2;
/// KI-45502: the action ranges of the panes (1_000 numbers each) must not overlap, or one pane takes the taps of another.
const _: () = {
    let b = [FILES_BASE, EDITOR_BASE, CHAT_BASE, JOBS_BASE, PICKER_BASE];
    let mut i = 0;
    while i < b.len() {
        let mut j = i + 1;
        while j < b.len() {
            let d = if b[i] > b[j] { b[i] - b[j] } else { b[j] - b[i] };
            assert!(d >= 1_000);
            j += 1;
        }
        i += 1;
    }
};
const _: () = assert!(filesview::ACTIONS < 1_000 && editorview::ACTIONS < 1_000 && iyakki_ui_sdk::chatview::ACTIONS < 1_000 && iyakki_ui_sdk::modelpicker::ACTIONS < 1_000);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pane {
    Files,
    Editor,
}

/// The item of another app's request to open a file in the editor: `open:PATH`, a path inside the person's home.
pub const OPEN_ITEM: &str = "open:";

/// How long a refused request from outside waits for the person to answer the files card (KI-34000).
const OPEN_WAIT_MS: u64 = 5 * 60_000;

/// A path the app takes from outside: not empty, no control character, no `..`, at most 300 characters (the core checks the rest).
pub fn check_open_path(path: &str) -> Result<(), String> {
    if path.trim().is_empty() || path.chars().any(char::is_control) || path.len() > 300 || path.split('/').any(|n| n == "..") {
        return Err("That is not a file the editor can open.".into());
    }
    Ok(())
}

pub struct EditApp {
    files: FilesView,
    editor: EditorView,
    chat: Option<ChatView>,
    chat_seen: usize,
    chat_shown: bool,
    chat_open_tried: bool,
    /// F-SDK-8304: the assistant's model chooser, the same tree as the Chat app's.
    picker: iyakki_ui_sdk::modelpicker::ModelPicker,
    pane: Pane,
    zoom: TextZoom,
    /// The Save question is on screen in the file list: when it is answered the editor goes on.
    awaiting_save: bool,
    note: String,
    storage: Option<Box<dyn StoragePort>>,
    /// The editor and the assistant side by side: the wheel goes to the one under the pointer (the one with the keys is not asked).
    route: ScrollRoute,
    /// F-SDK-9303: the strip of the person's detached jobs under the assistant (a host that gave a port), and whether it is shown. Not read while hidden.
    jobs: Option<JobsView>,
    jobs_on: bool,
    /// F-SDK-8300: the requests of other apps to open a file here (the host's port), asked on the host's clock.
    opener: Option<Box<dyn OpenRequestPort>>,
    /// KI-34000: a file asked for from outside that the files port refused (the person has not answered the files card of this newly opened app yet):
    /// the path, the clock of the first tick that saw it and of the last try. It is tried again about every second and dropped after `OPEN_WAIT_MS`.
    waiting_open: Option<(String, Option<u64>, u64)>,
}

impl EditApp {
    pub fn new(files: Box<dyn FilesPort>) -> EditApp {
        EditApp {
            files: FilesView::new(files, FILES_BASE),
            editor: EditorView::new(EDITOR_BASE),
            chat: None,
            chat_seen: 0,
            chat_shown: false,
            chat_open_tried: false,
            picker: {
                let mut p = iyakki_ui_sdk::modelpicker::ModelPicker::new(PICKER_BASE);
                p.set_caller("edit", "this_session");
                p
            },
            pane: Pane::Files,
            zoom: TextZoom::default(),
            awaiting_save: false,
            note: String::new(),
            storage: None,
            route: ScrollRoute::new(),
            jobs: None,
            jobs_on: false,
            opener: None,
            waiting_open: None,
        }
    }

    /// F-SDK-8300: the file another app asked this one to open (the CHAT tile's Edit chip, after the core said yes) is taken from the host on its clock and opened through the
    /// app's own files port, as `open_item` does for the shell. HOW TO REMOVE: delete this method, the `opener` field and the lines in the Tick arm.
    pub fn with_opener(mut self, port: Box<dyn OpenRequestPort>) -> EditApp {
        self.opener = Some(port);
        self
    }

    /// F-SDK-9303: give the app the Jobs strip: the host hands it the run-log port (the person's own detached jobs, asked of the core). The bar button `Jobs`
    /// shows or hides it under the assistant; while it shows the jobs are read on the host's clock, while hidden the core is not asked. HOW TO REMOVE: delete
    /// this method, the button, the strip in `view`, the Esc and action routing and the two `jobs` fields.
    pub fn with_jobs(mut self, port: Box<dyn RunLogPort>) -> EditApp {
        self.jobs = Some(JobsView::new(port, JOBS_BASE));
        self
    }

    /// The Jobs strip is shown.
    pub fn jobs_shown(&self) -> bool {
        self.jobs.is_some() && self.jobs_on
    }

    /// The job whose log is open in the strip, if any.
    pub fn jobs_open_log(&self) -> Option<&str> {
        self.jobs.as_ref().and_then(|j| j.open_log())
    }

    /// The assistant beside the editor: the host hands it a port for a conversation of its own.
    pub fn with_assistant(mut self, port: Box<dyn AssistantPort>) -> EditApp {
        let cfg = SessionConfig { conversation: "edit".into(), title: "Edit".into(), ..SessionConfig::default() };
        let mut chat = ChatView::new(port, cfg, CHAT_BASE);
        chat.set_context(self.editor.assistant_context());
        // F-SDK-7500: this chat always says idle, thinking, waiting for you or stopped (remove this line to take the status line away again)
        chat.status_line_shown = true;
        self.chat = Some(chat);
        self
    }

    /// The text size is read from, and kept in, this port (the core's, in a tile).
    pub fn with_storage(mut self, mut port: Box<dyn StoragePort>) -> EditApp {
        self.zoom = TextZoom::from_text(port.get(ZOOM_KEY).as_deref());
        self.storage = Some(port);
        self
    }

    pub fn pane(&self) -> Pane {
        self.pane
    }

    pub fn editor(&self) -> &EditorView {
        &self.editor
    }

    pub fn files(&self) -> &FilesView {
        &self.files
    }

    pub fn assistant(&self) -> Option<&ChatView> {
        self.chat.as_ref()
    }

    /// The text size as a thousandth of the person's own size.
    pub fn zoom(&self) -> u32 {
        self.zoom.milli()
    }

    /// What the app last said about itself in words (a refused file, a reply that could not be used).
    pub fn note(&self) -> &str {
        &self.note
    }

    /// Open a file in the editor (the text came from the files port): shows the editor, or says why not.
    pub fn open(&mut self, path: &str, text: &str) {
        match self.editor.load(path, text) {
            Ok(()) => {
                // the list keeps its place but not the preview: Esc there goes back to the editor
                self.files.close();
                self.pane = Pane::Editor;
                self.note.clear();
                self.sync_context();
            }
            Err(e) => self.note = e.chars().take(80).collect(),
        }
    }

    fn keep_zoom(&mut self) {
        if let Some(s) = self.storage.as_mut() {
            let _ = s.set(ZOOM_KEY, &self.zoom.keep_text());
        }
    }

    fn sync_context(&mut self) {
        if let Some(c) = self.chat.as_mut() {
            c.set_context(self.editor.assistant_context());
        }
    }

    /// A new answer of the assistant goes to the editor as a proposal; a reply that cannot be used is said in the note.
    fn assistant_reply(&mut self) {
        let Some(c) = self.chat.as_ref() else { return };
        let answers: Vec<&String> = c.entries.iter().filter_map(|e| if let Entry::Assistant(t) = e { Some(t) } else { None }).collect();
        if answers.len() <= self.chat_seen || c.busy() {
            return;
        }
        self.chat_seen = answers.len();
        let reply = answers.last().map(|s| s.to_string()).unwrap_or_default();
        if let Err(why) = self.editor.offer_reply(&reply) {
            self.note = format!("The assistant's change could not be used: {why}").chars().take(80).collect();
        }
    }

    /// What follows an editor event: a Save the person pressed goes to the files view (which asks first), and the answer to its question
    /// brings the editor back with the text marked saved.
    fn after_editor(&mut self) {
        if let Some((path, text)) = self.editor.take_save() {
            if self.files.save(&path, &text) {
                self.awaiting_save = true;
                self.pane = Pane::Files;
            } else {
                self.note = self.files.error().unwrap_or("The file could not be saved").chars().take(80).collect();
            }
        }
    }

    fn after_files(&mut self) {
        if self.awaiting_save && self.files.pending_question().is_none() {
            self.awaiting_save = false;
            if self.files.note().is_some_and(|n| n.starts_with("Saved")) {
                self.editor.mark_saved();
                self.note.clear();
            } else if let Some(e) = self.files.error() {
                self.note = e.chars().take(80).collect();
            }
            self.pane = Pane::Editor;
        }
        if let Some((path, text)) = self.files.take_opened() {
            self.open(&path, &text);
        }
    }
}

impl EditApp {
    /// The retry of a refused request from outside (KI-34000), once per second for at most `OPEN_WAIT_MS`.
    fn retry_open(&mut self, now_ms: u64) {
        let Some((path, since, last)) = self.waiting_open.as_mut() else { return };
        let since = *since.get_or_insert(now_ms);
        if now_ms.saturating_sub(since) > OPEN_WAIT_MS {
            self.waiting_open = None;
            return;
        }
        if now_ms.saturating_sub(*last) < 1000 {
            return;
        }
        *last = now_ms;
        let path = path.clone();
        self.files.open_path(&path);
        if self.files.error().is_none() {
            self.waiting_open = None;
            self.note.clear();
            self.after_files();
        }
    }
}

impl UiApp for EditApp {
    fn id(&self) -> &'static str {
        ID
    }

    fn title(&self) -> String {
        "Edit".into()
    }

    fn dock_status(&self) -> Option<DockStatus> {
        let dirty = self.editor.dirty();
        Some(DockStatus::new(dirty.then_some(1), if dirty { "unsaved changes" } else { "" }))
    }

    /// `open:PATH` (the SDK Chat's request, F-SDK-7417): the file of the person's home is read through the files port, which is the core's rules for the
    /// person (their own home only), and shown in the editor; a path the app does not accept, or a file the port refuses, is one sentence in the note.
    fn open_item(&mut self, item: &str) {
        let Some(path) = item.strip_prefix(OPEN_ITEM) else { return };
        if let Err(why) = check_open_path(path) {
            self.note = why.chars().take(80).collect();
            return;
        }
        self.waiting_open = None;
        self.files.open_path(path);
        if let Some(e) = self.files.error() {
            self.note = e.chars().take(80).collect();
            // the files card of a new app may still be open on the person's screen: keep the request and try again (KI-34000)
            self.waiting_open = Some((path.to_string(), None, 0));
            return;
        }
        self.after_files();
    }

    /// F-SDK-8903: the chords Ctrl+1 to Ctrl+5 of the model chooser, asked for only while it is open (every other app key stays as it was).
    fn wants_all_keys(&self) -> bool {
        self.picker.is_open()
    }

    /// F-SDK-7495: F6 and Ctrl+Tab walk the buttons (the plain Tab belongs to the field or the page here).
    fn wants_walk_keys(&self) -> bool {
        true
    }

    fn wants_keyboard(&self) -> bool {
        match self.pane {
            Pane::Files => self.files.wants_keyboard(),
            Pane::Editor => self.picker.is_open() || self.editor.wants_keyboard() || self.chat.as_ref().is_some_and(ChatView::wants_keyboard),
        }
    }

    /// The host tells the app where the pointer is, so the wheel scrolls the editor or the assistant under it.
    fn wants_hover(&self) -> bool {
        true
    }

    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        self.route.track(ev, cx.hover.at);
        match ev {
            UiEvent::Gesture(g) => {
                if self.zoom.gesture(g) == ZoomChange::Ended {
                    self.keep_zoom();
                }
                return Flow::Stay;
            }
            UiEvent::Tick => {
                // a request of another app to open a file (F-SDK-8300)
                if let Some(item) = self.opener.as_mut().and_then(|o| o.take()) {
                    self.open_item(&item);
                }
                self.retry_open(cx.now_ms);
                // the jobs are read on the host's clock only while the strip shows
                if self.jobs_on {
                    if let Some(v) = self.jobs.as_mut() {
                        v.tick(cx.now_ms);
                    }
                }
                self.files.tick();
                if let Some(c) = self.chat.as_mut() {
                    // KI-45502: the session opens with the pane, so the model word reads the models the core has instead of `none`
                    if self.pane == Pane::Editor && !self.chat_open_tried {
                        self.chat_open_tried = true;
                        c.open();
                    }
                    c.tick();
                }
                self.assistant_reply();
                return Flow::Stay;
            }
            UiEvent::Action(A_FILES) => {
                self.pane = Pane::Files;
                return Flow::Stay;
            }
            UiEvent::Action(A_ASSIST) if self.chat.is_some() => {
                self.chat_shown = !self.chat_shown;
                self.pane = Pane::Editor;
                return Flow::Stay;
            }
            UiEvent::Action(A_JOBS) if self.jobs.is_some() && self.chat.is_some() => {
                self.jobs_on = !self.jobs_on;
                return Flow::Stay;
            }
            UiEvent::Action(a) if self.jobs.is_some() && (JOBS_BASE..JOBS_BASE + 1000).contains(a) => {
                if let Some(v) = self.jobs.as_mut() {
                    v.action(*a);
                }
                return Flow::Stay;
            }
            // Esc closes an open log first, then the strip, and does not leave the editor
            UiEvent::Key(UiKey::Esc) if self.jobs_on && self.jobs.is_some() && self.pane == Pane::Editor => {
                if !self.jobs.as_mut().is_some_and(|v| v.key(UiKey::Esc)) {
                    self.jobs_on = false;
                }
                return Flow::Stay;
            }
            UiEvent::Action(A_SMALLER) => {
                self.zoom.smaller();
                self.keep_zoom();
                return Flow::Stay;
            }
            UiEvent::Action(A_BIGGER) => {
                self.zoom.bigger();
                self.keep_zoom();
                return Flow::Stay;
            }
            _ => {}
        }
        match self.pane {
            Pane::Files => {
                match ev {
                    UiEvent::Wheel(d) => self.files.wheel(*d),
                    UiEvent::Action(a) if self.files.owns(*a) => {
                        self.files.tick();
                        self.files.action(*a);
                    }
                    UiEvent::Text(t) => {
                        self.files.text(t);
                    }
                    UiEvent::Key(k) => {
                        if !self.files.key(*k) && *k == UiKey::Esc && self.files.pending_question().is_none() {
                            // Esc in the folder list: back to the editor when a file is open, otherwise out of the app
                            if self.editor.path.is_empty() {
                                return Flow::Back;
                            }
                            self.pane = Pane::Editor;
                        }
                    }
                    _ => {}
                }
                self.after_files();
            }
            Pane::Editor => {
                self.sync_context();
                if self.picker.is_open() {
                    // the chooser has the keys, the typing, the wheel and its own taps; anything else is left alone while it is open
                    match ev {
                        UiEvent::Key(k) => {
                            self.picker.key(*k);
                        }
                        UiEvent::KeyMod(k, m) => {
                            self.picker.key_mod(*k, *m);
                        }
                        UiEvent::Text(t) => self.picker.text(t),
                        UiEvent::Wheel(d) => self.picker.wheel(*d),
                        UiEvent::Action(a) => {
                            self.picker.action(*a);
                        }
                        _ => {}
                    }
                    self.take_model_pick();
                    return Flow::Stay;
                }
                if let Some(c) = self.chat.as_mut() {
                    match ev {
                        UiEvent::Action(a) if c.chooser_actions().0 == *a => {
                            // F-SDK-8304: the Model chip opens the tree chooser (the role chip still steps through its few roles)
                            let (choices, at) = c.choices(true);
                            if !self.picker.open(&choices, at) {
                                self.note = self.picker.note().to_string();
                            }
                            return Flow::Stay;
                        }
                        UiEvent::Key(k) if (c.focused || c.pending_approval().is_some()) && c.key(*k) => {
                            self.assistant_reply();
                            return Flow::Stay;
                        }
                        UiEvent::Text(t) if c.text(t) => return Flow::Stay,
                        UiEvent::Action(a) if c.owns(*a) => {
                            c.action(*a);
                            // lane K2: the first screen's "Try a free model" opens the chooser at that group (the button itself sends and stores nothing)
                            if c.take_try_free() {
                                let (choices, at) = c.choices(true);
                                if !self.picker.open_at_group(&choices, at, "Settings model", true, iyakki_ui_sdk::assistant::KEYLESS_GROUP) {
                                    self.note = self.picker.note().to_string();
                                }
                            }
                            self.assistant_reply();
                            return Flow::Stay;
                        }
                        UiEvent::Wheel(d) if self.route.wheel_target() == Some(REGION_CHAT) => {
                            c.wheel(*d);
                            return Flow::Stay;
                        }
                        _ => {}
                    }
                }
                match ev {
                    UiEvent::Wheel(d) => self.editor.wheel(*d),
                    UiEvent::Text(t) => {
                        self.editor.text_in(t);
                    }
                    UiEvent::Action(a) if self.editor.owns(*a) => {
                        self.editor.action(*a);
                    }
                    UiEvent::Key(k) => {
                        if !self.editor.key(*k) && *k == UiKey::Esc {
                            self.pane = Pane::Files;
                        }
                    }
                    _ => {}
                }
                self.after_editor();
            }
        }
        Flow::Stay
    }

    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        self.view_inner(c, cx)
    }
}

impl EditApp {
    /// F-SDK-9303: draw the strip of jobs in a band at the foot of the assistant column (at most 40 % of it and eight rows) and give back the room that is left
    /// above it. With no strip, or no room for one (under two rows), the whole column is given back.
    fn jobs_band(jobs: Option<&mut JobsView>, c: &mut dyn Canvas, th: &iyakki_ui_sdk::theme::Theme, m: &iyakki_ui_sdk::size::Metrics, area: Rect, gap: f32) -> Rect {
        let Some(v) = jobs else { return area };
        let t = m.min_target();
        let band = (area.h * JOBS_SHARE).min(JOBS_ROWS * t);
        if band < 2.0 * t {
            return area;
        }
        v.draw(c, th, m, Rect::new(area.x, area.bottom() - band, area.w, band));
        Rect::new(area.x, area.y, area.w, (area.h - band - gap).max(0.0))
    }

    /// F-SDK-8304: is the assistant's model chooser open? (tests and the host)
    pub fn model_picker_open(&self) -> bool {
        self.picker.is_open()
    }

    /// The line the chooser says (a model that needs a sign in is not chosen).
    pub fn model_picker_note(&self) -> &str {
        self.picker.note()
    }

    /// A pick of the chooser becomes the model of the next message; Settings, Models is said in words (this app cannot open it).
    fn take_model_pick(&mut self) {
        use iyakki_ui_sdk::modelpicker::Pick;
        match self.picker.take_pick() {
            Some(Pick::Choice(id) | Pick::Model(id)) => {
                if let Some(c) = self.chat.as_mut() {
                    c.choose(true, &id);
                }
            }
            Some(Pick::Settings) => self.note = "Open Settings, Models to add or change models.".into(),
            Some(_) | None => {}
        }
    }

    fn view_inner(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let th = cx.colors();
        let m = self.zoom.metrics(cx);
        let (sm, md) = (m.gap(Space::Sm), m.gap(Space::Md));
        c.gradient(Rect::new(0.0, 0.0, w, h), th.bg_top, th.bg_bottom);
        let area = Rect::new(0.0, 0.0, w, h).inset(md);
        // the bar: Files, Assistant, the two size buttons
        let t = m.min_target();
        let (bar, rest) = area.split_top(t);
        let with_jobs = self.chat.is_some() && self.jobs.is_some();
        let n = if self.chat.is_some() { BAR_WITH_ASSISTANT } else { BAR_PLAIN } + if with_jobs { 1.0 } else { 0.0 };
        let bw = ((bar.w - sm * (n - 1.0)) / n).clamp(0.0, m.em(8.0));
        let mut x = bar.x;
        let mut place = |c: &mut dyn Canvas, label: &str, action: u32, on: bool| {
            widgets::button(c, th, &m, Rect::new(x, bar.y, bw, t), label, action, on);
            x += bw + sm;
        };
        place(c, "Files", A_FILES, self.pane == Pane::Files);
        if self.chat.is_some() {
            place(c, "Assistant", A_ASSIST, self.chat_shown && self.pane == Pane::Editor);
        }
        if with_jobs {
            place(c, if self.jobs_on { "Jobs: shown" } else { "Jobs: hidden" }, A_JOBS, self.jobs_on);
        }
        place(c, "A-", A_SMALLER, false);
        place(c, "A+", A_BIGGER, false);
        c.hit(Rect::new(x, bar.y, (bar.right() - x).max(0.0), t), Hit::new(0, self.zoom.label(), Role::Text));
        let body = Rect::new(rest.x, rest.y + sm, rest.w, (rest.h - sm).max(0.0));
        self.route.begin_frame();
        match self.pane {
            Pane::Files => self.files.draw(c, th, &m, body),
            Pane::Editor => {
                let wide = m.class != SizeClass::Compact;
                match self.chat.as_mut() {
                    Some(_) if self.picker.is_open() => self.picker.draw(c, th, &m, body),
                    Some(ch) if wide => {
                        let (l, r) = body.split_left((body.w * 0.62).floor());
                        let chat_area = Rect::new(r.x + sm, r.y, (r.w - sm).max(0.0), r.h);
                        self.route.region(REGION_EDITOR, l);
                        self.route.region(REGION_CHAT, chat_area);
                        self.editor.draw(c, th, &m, l);
                        let chat_area = Self::jobs_band(self.jobs.as_mut().filter(|_| self.jobs_on), c, th, &m, chat_area, sm);
                        ch.draw(c, th, &m, chat_area);
                    }
                    Some(ch) if self.chat_shown => {
                        self.route.region(REGION_CHAT, body);
                        let body = Self::jobs_band(self.jobs.as_mut().filter(|_| self.jobs_on), c, th, &m, body, sm);
                        ch.draw(c, th, &m, body)
                    }
                    _ => {
                        self.route.region(REGION_EDITOR, body);
                        self.editor.draw(c, th, &m, body)
                    }
                }
            }
        }
        if !self.note.is_empty() {
            let s = m.size(TypeRole::Caption);
            c.text(area.x, (area.bottom() - m.leading(s)).max(0.0), s, th.err, &self.note, iyakki_ui_sdk::canvas::TextStyle::Regular);
        }
    }
}

#[cfg(test)]
mod tests;
