//! VOICE as an SDK app, the READ ALOUD slice (migration of the native tile to the UI SDK, owner decision 2026-11-26): paste or type a text, choose a reading voice and
//! a speed, and have it read aloud, with the sentence being said shown, a progress bar, pause and stop. As `UiApp` over a [`VoicePort`]. Dictation, the voice recorder
//! and My IYAKKI (the older tile's other three areas) are not in this app yet: they are the row F-SDK-1051.
//!
//! * Nothing is read until the person presses Read: the port judges the Voice right and the sound output, and says when the text would go to a machine the person has
//!   not agreed to yet; then a Material dialog asks, and a yes is kept by the port.
//! * Typing or pasting while a text is read stops the reading (the text changed under it).
//! * The app opens no sound output, starts no speech engine and talks to no server: all of it is the port's.
//!
//! Keys: Ctrl+Enter or Ctrl+P read or pause and resume, Esc stops the reading, then leaves the box, then leaves the app; with no box focused, Space reads or pauses, s stops,
//! v chooses the voice, + and - change the speed, e edits. Every colour is the Look's, every size the skin's; the page scrolls by wheel, trackpad, a finger and keys.

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::cards::{self, Tone};
use iyakki_ui_sdk::tabs::TabStrip;
use iyakki_ui_sdk::toast::Tooltip;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{Canvas, Hit, Role, TextStyle};
use iyakki_ui_sdk::chatview::wrap;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::dictate::DictatePort;
use iyakki_ui_sdk::mine::MinePort;
use iyakki_ui_sdk::recorder::RecorderPort;
use iyakki_ui_sdk::event::{Mods, Phase, Pointer, UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::hitclip::HitClip;
use iyakki_ui_sdk::modal::{Dialog, DialogEvent};
use iyakki_ui_sdk::pickfile::{PickOut, PickerView};
use iyakki_ui_sdk::multiline::{EnterMode, MultiLine, Outcome};
use iyakki_ui_sdk::scrollarea::ScrollArea;
use iyakki_ui_sdk::scrollroute::ScrollRoute;
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::toolargs::Args;
use iyakki_ui_sdk::tokens::Space;
use iyakki_ui_sdk::voice::{LanguageNote, MemVoice, ReadState, Reading, VoiceChoice, VoicePort, MAX_TEXT, READ_SPEED_MAX as SPEED_MAX, READ_SPEED_MIN as SPEED_MIN, SPEED_PRESETS, SPEED_STEP};
use iyakki_ui_sdk::widgets::ButtonSpec;

#[cfg(all(target_arch = "wasm32", feature = "tile"))]
mod guest;
mod design;
mod dictatepage;
mod minepage;
mod recpage;
pub use dictatepage::{tool_specs as dictate_tool_specs, DictatePage};
pub use minepage::{tool_specs as mine_tool_specs, MinePage};
pub use recpage::{tool_specs as recorder_tool_specs, RecPage};

/// The app id the launcher, the dock and the policy know it by.
pub const ID: &str = "voice";

/// The capabilities the tile asks for (the same as `tile_caps` in `app.toml`): Read aloud (`voice`), Dictate (`dictation`, a card at every start and the red sign are the
/// host's), the copy slot for Dictate's Copy, and the dock (F-SDK-6006). The wire is `iyakki_sdk_tile::voice`; the browser tile host's arms are `webservice/tilevoice.rs`
/// and `webservice/tiledictation.rs`. `tile.wasm` is built on the PC (`cargo build --release --lib --target wasm32-unknown-unknown -p iyakki-app-voice --features tile`).
/// `tile.wasm`: the wasm32 build of this app (`cargo build --release --lib --target wasm32-unknown-unknown -p iyakki-app-voice --features tile`, recorded in
/// `tile.wasm.sha256`), the module the browser host serves as the VOICE Dictate tile (F-SDK-6006). `tests/wasm32_guest.rs` builds it again and checks it behaves.
#[cfg(not(target_arch = "wasm32"))]
pub const TILE_WASM: &[u8] = include_bytes!("../tile.wasm");

pub const TILE_CAPS: [&str; 4] = ["voice", "dictation", "clipboard.copy", "dock"];

/// The colour of the tile: the Look's cyan (the older tile's cyan), so no colour is written here.
pub fn accent(th: &Theme) -> [u8; 4] {
    th.cyan
}

pub const HINT: &str = "Ctrl+Enter read or pause · [ ] sentence · Esc stop or back · v voice · + - speed · o open a file · p paste";

/// Every key and click, one per line (the help popup).
pub const HELP: [&str; 5] = [
    "READ ALOUD: paste with Ctrl+V, the Paste button (p) or type, or Open file (o) to read a text file of yours; Ctrl+Enter, Ctrl+P or Space reads and pauses; Esc stops. Select some of the text and press Read selection to read only that.",
    "v chooses the voice, + and - change the speed (when the voice has one). Typing in the box while it reads stops the reading.",
    "Text goes to another machine only after you said yes to that machine; the card names it. Nothing is read until you press Read.",
    "The sentence being read is lit in the box and shown under it, with a progress bar; a tap on the bar jumps to a sentence. [ and ] (or the buttons Previous sentence and Next sentence) go to the sentence before or after. Under the box: the language the text looks like, and a warning when the chosen voice cannot read it.",
    "Dictate (the Dictate button, or d): Record listens to the microphone with a level meter and a five minute limit and writes what you say into a box you can edit; Keep listening goes on after each pause; Correct my wording tidies each chunk with your own model; Esc while recording keeps nothing. The Recorder and My IYAKKI buttons open the voice recorder and the assistant.",
];

// ---- action numbers (a hit region's action)
const A_PLAY: u32 = 1;
const A_SELECTION: u32 = 2;
const A_PAUSE: u32 = 3;
const A_STOP: u32 = 4;
const A_CLEAR: u32 = 5;
const A_VOICE: u32 = 6;
const A_SLOWER: u32 = 7;
const A_FASTER: u32 = 8;
/// The six speed presets take the actions 40 to 45.
const A_PRESET: u32 = 40;
const A_DISMISS: u32 = 9;
const A_PROGRESS: u32 = 10;
const A_PREV_S: u32 = 11;
const A_NEXT_S: u32 = 12;
const A_OPEN: u32 = 13;
const A_PASTE: u32 = 14;
/// The three tabs take 1000 to 1023 (one per label), the Dictate mode switch 1030 and 1031.
const A_TABS: u32 = 1000;
const A_MODES: u32 = 1030;
/// The first action number of the shell's file chooser (F-SDK-9965; it uses `pathfield::ACTIONS` numbers from here).
const A_FILE_PICK: u32 = 500;
const A_DIALOG: u32 = 140;
const A_TEXT: u32 = 160;
const A_SCROLL: u32 = 180;

/// The scrollable regions of the frame (the route's own numbers).
const REGION_TEXT: u8 = 1;
const REGION_PAGE: u8 = 2;

// ---- named proportions
const BOTH_SIDES: f32 = 2.0;
/// The rows the text box shows before it scrolls inside.
const BOX_ROWS: usize = 6;
/// The most lines of the sentence being said and of a message.
const SENTENCE_LINES: usize = 4;
/// A message (a provider's sentence can be long) wraps to the screen width over up to this many rows.
const MESSAGE_LINES: usize = 8;
/// How often the voices are looked at again, in the host's milliseconds.
const LOOK_MS: u64 = 2000;
/// A share as a percent.
const PERCENT: f32 = 100.0;

/// What the dialog asks.
enum Modal {
    /// Text would go to a machine the person has not agreed to yet; a yes goes on to read (all, or the selection).
    Consent { server: String, selection: bool },
    /// The voice to read with.
    Voices,
}

/// What is being read: the text (all of it, or the selection) as it was when the reading began.
struct Job {
    text: String,
    /// Where `text` starts in the box (the start of the selection when only that is read), so the lit sentence is found in the box.
    offset: usize,
}

pub struct VoiceApp {
    port: Box<dyn VoicePort>,
    text: MultiLine,
    voices: Vec<VoiceChoice>,
    voice_i: usize,
    speed: f32,
    speed_loaded: bool,
    job: Option<Job>,
    state: ReadState,
    msg: Option<(String, bool)>,
    modal: Option<Modal>,
    dlg: Option<Dialog>,
    scroll: ScrollArea,
    route: ScrollRoute,
    last_look: Option<u64>,
    /// F-SDK-6006: made by [`VoiceApp::deferred`]: the voices are not asked yet, the first heartbeat asks.
    deferred: bool,
    /// Where the progress bar was drawn last (the pane's coordinates), and whether a press began on it.
    bar: Option<Rect>,
    bar_down: bool,
    /// F-SDK-9965: the shell's file chooser that opens a file, while it is on screen. The app holds no files port: the view hands over the one file the person chooses, once.
    file: Option<PickerView>,
    /// The language the box's text looks like and the voice it was judged for, asked of the port when the text or the voice changes.
    note: Option<LanguageNote>,
    note_for: (String, String),
    /// The port of Dictate (a host that has none shows Read aloud only) and the Dictate page when it is open.
    dictate_port: Option<Box<dyn DictatePort>>,
    dictate: Option<DictatePage>,
    /// The voice recorder (F-SDK-3605) and My IYAKKI (F-SDK-3606): each is offered only when the host gave it a port.
    rec_port: Option<Box<dyn RecorderPort>>,
    rec: Option<RecPage>,
    mine_port: Option<Box<dyn MinePort>>,
    mine: Option<MinePage>,
    /// Where the progress bar and the text box were drawn inside their cards (the card's own corner), turned into the pane's coordinates after the card.
    bar_rel: Option<Rect>,
    text_rel: Option<Rect>,
    /// The hover hints of the picture-only buttons.
    tip: Tooltip,
}

/// The three tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Read,
    Dictate,
    Mine,
}

impl Tab {
    fn label(self) -> &'static str {
        match self {
            Tab::Read => "Read aloud",
            Tab::Dictate => "Dictate",
            Tab::Mine => "My IYAKKI",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Tab::Read => "speaker",
            Tab::Dictate => "mic",
            Tab::Mine => "chat",
        }
    }
}

/// The labels of the Dictate mode switch: speech into text, or the sound kept as a recording.
const MODES: [&str; 2] = ["Speech to text", "Record only"];

impl VoiceApp {
    /// The app over a port; the voices are looked at once now.
    pub fn new(mut port: Box<dyn VoicePort>) -> VoiceApp {
        let voices = port.voices();
        let mut a = VoiceApp::with_voices(port, voices);
        a.load_speed();
        a
    }

    /// The app over a port and the voices already known (empty: not asked yet). No call is made on the port.
    fn with_voices(port: Box<dyn VoicePort>, voices: Vec<VoiceChoice>) -> VoiceApp {
        let mut text = MultiLine::new(A_TEXT, "Text to read aloud");
        text.enter = EnterMode::Newline;
        text.min_rows = BOX_ROWS;
        text.max_rows = BOX_ROWS;
        text.set_max(MAX_TEXT);
        text.placeholder = "Paste or type the text to read aloud".into();
        text.set_focus(true);
        VoiceApp { port, text, voices, voice_i: 0, speed: 1.0, speed_loaded: false, job: None, state: ReadState::idle(), msg: None, modal: None, dlg: None, scroll: ScrollArea::new(A_SCROLL), route: ScrollRoute::new(), last_look: None, deferred: false, bar: None, bar_down: false, file: None, note: None, note_for: (String::new(), String::new()), dictate_port: None, dictate: None, rec_port: None, rec: None, mine_port: None, mine: None, bar_rel: None, text_rel: None, tip: VoiceApp::tooltip() }
    }

    /// The app over a port that is not asked yet: the first heartbeat looks at the voices. A WASM tile starts like this, because its door to the core opens with the first
    /// event, not while the module is being made (F-SDK-6006). To remove: this function, the `deferred` field and its line in `event`.
    pub fn deferred(port: Box<dyn VoicePort>) -> VoiceApp {
        let mut a = VoiceApp::with_voices(port, Vec::new());
        a.deferred = true;
        a
    }

    /// The same app with Dictate: the port that listens to the microphone and turns the speech into text.
    pub fn with_dictate(mut self, port: Box<dyn DictatePort>) -> VoiceApp {
        self.dictate_port = Some(port);
        self
    }

    /// The same app with the voice recorder over this port.
    pub fn with_recorder(mut self, port: Box<dyn RecorderPort>) -> VoiceApp {
        self.rec_port = Some(port);
        self
    }

    /// The same app with My IYAKKI (push to talk, approval cards, mute) over this port.
    pub fn with_mine(mut self, port: Box<dyn MinePort>) -> VoiceApp {
        self.mine_port = Some(port);
        self
    }

    pub fn recorder_page(&self) -> Option<&RecPage> {
        self.rec.as_ref()
    }

    pub fn mine_page(&self) -> Option<&MinePage> {
        self.mine.as_ref()
    }

    /// The hover hints of every picture-only button of the app (the pages' own are added by them).
    fn tooltip() -> Tooltip {
        let mut t = Tooltip::new();
        for (a, w) in [(A_OPEN, "Open a text file (o)"), (A_PASTE, "Paste from the clipboard (p)"), (A_CLEAR, "Clear the text"), (A_PREV_S, "Previous sentence ([)"), (A_NEXT_S, "Next sentence (])")] {
            t.tip(a, w);
        }
        for (a, w) in DictatePage::tips() {
            t.tip(a, w);
        }
        t
    }

    // ---- the tabs

    /// The tabs this host can show: Read aloud always; Dictate when it has dictation or a recorder; My IYAKKI when it has the assistant.
    fn tab_list(&self) -> Vec<Tab> {
        let mut v = vec![Tab::Read];
        if self.dictate_port.is_some() || self.rec_port.is_some() {
            v.push(Tab::Dictate);
        }
        if self.mine_port.is_some() {
            v.push(Tab::Mine);
        }
        v
    }

    fn current_tab(&self) -> Tab {
        if self.dictate.is_some() || self.rec.is_some() {
            Tab::Dictate
        } else if self.mine.is_some() {
            Tab::Mine
        } else {
            Tab::Read
        }
    }

    /// The tab strip as it is now (rebuilt every frame from the ports and the page that is open).
    fn strip(&self) -> TabStrip {
        let list = self.tab_list();
        let labels: Vec<&str> = list.iter().map(|t| t.label()).collect();
        let icons: Vec<&str> = list.iter().map(|t| t.icon()).collect();
        let mut t = TabStrip::tabs(A_TABS, &labels).with_icons(&icons);
        t.set_selected(list.iter().position(|x| *x == self.current_tab()).unwrap_or(0));
        t
    }

    /// The Dictate mode switch, only when both ways exist and the Dictate tab is open.
    fn mode_strip(&self) -> Option<TabStrip> {
        if self.current_tab() != Tab::Dictate || self.dictate_port.is_none() || self.rec_port.is_none() {
            return None;
        }
        let mut t = TabStrip::segmented(A_MODES, &MODES);
        t.set_selected(usize::from(self.rec.is_some()));
        Some(t)
    }

    /// The name of the tab that shows (the page `iyakki dev state` reports).
    pub fn tab_name(&self) -> &'static str {
        self.current_tab().label()
    }

    fn busy_recording(&self) -> bool {
        self.dictate.as_ref().is_some_and(|p| p.is_recording() || p.is_transcribing()) || self.rec.as_ref().is_some_and(RecPage::is_recording)
    }

    /// Leave every page that is open (a recording stops and keeps nothing).
    fn close_pages(&mut self) {
        if let (Some(p), Some(port)) = (self.dictate.as_mut(), self.dictate_port.as_mut()) {
            p.event(port.as_mut(), &DictatePage::back());
        }
        if let (Some(p), Some(port)) = (self.rec.as_mut(), self.rec_port.as_mut()) {
            p.event(port.as_mut(), &RecPage::back());
        }
        if let (Some(p), Some(port)) = (self.mine.as_mut(), self.mine_port.as_mut()) {
            p.event(port.as_mut(), &MinePage::back());
        }
        self.dictate = None;
        self.rec = None;
        self.mine = None;
    }

    /// Show a tab (`record_only` chooses the way of the Dictate tab; `None` keeps the one that is open, or the first one this host has).
    pub fn switch_tab(&mut self, t: Tab, record_only: Option<bool>) {
        if self.busy_recording() {
            self.say("Stop the recording first, then change the tab.", false);
            return;
        }
        let rec_way = match t {
            Tab::Dictate => record_only.unwrap_or(self.rec.is_some() || self.dictate_port.is_none()),
            _ => false,
        };
        let same = t == self.current_tab() && (t != Tab::Dictate || rec_way == self.rec.is_some());
        if same || (t != Tab::Read && !self.tab_list().contains(&t)) {
            return;
        }
        self.close_pages();
        self.msg = None;
        let r = match t {
            Tab::Read => Ok(()),
            Tab::Dictate if rec_way => self.open_recorder(),
            Tab::Dictate => self.open_dictate(),
            Tab::Mine => self.open_mine(),
        };
        if let Err(e) = r {
            self.say(e, false);
        }
    }

    /// A tap on a tab or on the mode switch, or an F key. Returns whether it was one.
    fn tab_event(&mut self, ev: &UiEvent) -> bool {
        if self.dlg.is_some() || self.file.is_some() || self.dictate.as_ref().is_some_and(DictatePage::in_dialog) {
            return false;
        }
        match ev {
            UiEvent::Action(A_DISMISS) if self.other_page_open() => {
                self.msg = None;
                true
            }
            UiEvent::Action(a) if (A_TABS..A_TABS + iyakki_ui_sdk::tabs::ACTIONS).contains(a) => {
                if let Some(t) = self.tab_list().get((*a - A_TABS) as usize).copied() {
                    self.switch_tab(t, None);
                }
                true
            }
            UiEvent::Action(a) if (A_MODES..A_MODES + MODES.len() as u32).contains(a) => {
                self.switch_tab(Tab::Dictate, Some(*a == A_MODES + 1));
                true
            }
            UiEvent::Key(UiKey::F(n @ 1..=4)) => {
                match n {
                    1 => self.switch_tab(Tab::Read, None),
                    2 => self.switch_tab(Tab::Dictate, Some(false)),
                    3 => self.switch_tab(Tab::Mine, None),
                    _ => self.switch_tab(Tab::Dictate, Some(true)),
                }
                true
            }
            _ => false,
        }
    }

    fn other_page_open(&self) -> bool {
        self.dictate.is_some() || self.rec.is_some() || self.mine.is_some()
    }

    /// Open the recorder page (nothing is recorded until Record is pressed); a reading stops first.
    pub fn open_recorder(&mut self) -> Result<(), String> {
        if self.rec_port.is_none() {
            return Err("This VOICE has no voice recorder.".into());
        }
        if self.rec.is_none() {
            if self.other_page_open() {
                return Err("Close the other page first.".into());
            }
            self.stop_reading();
            if let Some(p) = self.rec_port.as_mut() {
                self.rec = Some(RecPage::open(p.as_mut()));
            }
        }
        Ok(())
    }

    /// Open the My IYAKKI page (the microphone opens only when Talk is pressed); a reading stops first.
    pub fn open_mine(&mut self) -> Result<(), String> {
        if self.mine_port.is_none() {
            return Err("This VOICE has no My IYAKKI.".into());
        }
        if self.mine.is_none() {
            if self.other_page_open() {
                return Err("Close the other page first.".into());
            }
            self.stop_reading();
            if let Some(p) = self.mine_port.as_mut() {
                self.mine = Some(MinePage::open(p.as_mut()));
            }
        }
        Ok(())
    }

    fn rec_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        let args = Args::parse(args_json)?;
        if tool == "voice_rec_open" {
            self.open_recorder()?;
            return Ok("The recorder is open. It records nothing until Record is pressed.".into());
        }
        self.open_recorder()?;
        let (Some(page), Some(port)) = (self.rec.as_mut(), self.rec_port.as_mut()) else { return Err("This VOICE has no voice recorder.".into()) };
        page.tool(port.as_mut(), tool, &args)
    }

    fn mine_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        let args = Args::parse(args_json)?;
        if tool == "voice_mine_open" {
            self.open_mine()?;
            return Ok("My IYAKKI is open. The microphone opens only when Talk is pressed.".into());
        }
        self.open_mine()?;
        let (Some(page), Some(port)) = (self.mine.as_mut(), self.mine_port.as_mut()) else { return Err("This VOICE has no My IYAKKI.".into()) };
        page.tool(port.as_mut(), tool, &args)
    }

    /// Whether this app dictates (it was given a dictation port).
    pub fn has_dictate(&self) -> bool {
        self.dictate_port.is_some()
    }

    /// The Dictate page, when it is open.
    pub fn dictate_page(&self) -> Option<&DictatePage> {
        self.dictate.as_ref()
    }

    /// A test's pick in the model picker (the id; empty: back to the chat model).
    #[cfg(test)]
    pub(crate) fn pick_dictate_model_for_test(&mut self, id: &str) {
        if let (Some(page), Some(port)) = (self.dictate.as_mut(), self.dictate_port.as_mut()) {
            page.apply_model(port.as_mut(), id).unwrap();
            page.close_picker_for_test();
        }
    }

    /// Open the Dictate page (nothing is recorded until Record is pressed); a reading stops first.
    pub fn open_dictate(&mut self) -> Result<(), String> {
        if self.dictate_port.is_none() {
            return Err("This VOICE has no dictation.".into());
        }
        if self.dictate.is_none() {
            self.stop_reading();
            if let Some(port) = self.dictate_port.as_mut() {
                self.dictate = Some(DictatePage::open(port.as_mut()));
            }
        }
        Ok(())
    }

    fn dictate_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        let args = Args::parse(args_json)?;
        if tool == "voice_dictate_open" {
            self.open_dictate()?;
            return Ok("The Dictate page is open. It records nothing until Record is pressed.".into());
        }
        // the settings and the status may be read and set with the page closed: it is opened (it records nothing)
        self.open_dictate()?;
        let (Some(page), Some(port)) = (self.dictate.as_mut(), self.dictate_port.as_mut()) else { return Err("This VOICE has no dictation.".into()) };
        page.tool(port.as_mut(), tool, &args)
    }

    /// An app over the in-memory voices: what a host shows before it has the core.
    pub fn empty() -> VoiceApp {
        VoiceApp::new(Box::new(MemVoice::demo()))
    }

    // ---- what a test reads
    pub fn text(&self) -> String {
        self.text.text()
    }
    pub fn set_text(&mut self, t: &str) {
        self.text.set(t);
    }
    pub fn voice(&self) -> Option<&VoiceChoice> {
        self.voices.get(self.voice_i)
    }
    pub fn speed(&self) -> f32 {
        self.speed
    }
    pub fn is_reading(&self) -> bool {
        self.job.is_some()
    }
    pub fn message(&self) -> Option<&(String, bool)> {
        self.msg.as_ref()
    }
    pub fn asking(&self) -> bool {
        self.modal.is_some()
    }

    fn say(&mut self, m: impl Into<String>, ok: bool) {
        self.msg = Some((m.into(), ok));
    }

    /// Look at the voices again (the person may have set one up).
    /// The speed Settings > Voice holds, once.
    fn load_speed(&mut self) {
        if self.speed_loaded {
            return;
        }
        self.speed_loaded = true;
        if let Some(v) = self.port.saved_speed().filter(|v| v.is_finite()) {
            self.speed = ((v / SPEED_STEP).round() * SPEED_STEP).clamp(SPEED_MIN, SPEED_MAX);
        }
    }

    pub fn look(&mut self) {
        self.load_speed();
        let keep = self.voice().map(|v| v.id.clone());
        self.voices = self.port.voices();
        self.voice_i = keep.and_then(|id| self.voices.iter().position(|v| v.id == id)).unwrap_or(0);
    }

    // ---- reading

    /// What is read: the selection or all of the box.
    fn source(&self, selection: bool) -> String {
        if selection {
            return self.text.selected_text().unwrap_or_default();
        }
        self.text.text()
    }

    /// Read all of the text, or the selection.
    pub fn play(&mut self, selection: bool) {
        if self.state.active() {
            return;
        }
        if !self.port.allowed() {
            self.say("Voice is not enabled for your account.", false);
            return;
        }
        let text = self.source(selection);
        if text.trim().is_empty() {
            self.say(if selection { "Select some of the text first, then press Read selection." } else { "Nothing to read yet. Paste or type some text." }, false);
            return;
        }
        self.look();
        let Some(voice) = self.voice().cloned() else {
            self.say("No reading voice is set up yet.", false);
            return;
        };
        if self.port.sound_output().is_err() {
            self.say("No sound output: choose where sound plays in Settings -> Sound.", false);
            return;
        }
        if let Some(c) = self.port.consent(&voice.id) {
            self.dlg = Some(Dialog::ask(A_DIALOG, "Send this text to another machine?", &c.text, "Yes, read it", false));
            self.modal = Some(Modal::Consent { server: c.server, selection });
            return;
        }
        let offset = if selection { self.text.selection().map_or(0, |(a, _)| a) } else { 0 };
        self.begin(text, offset, &voice);
    }

    fn begin(&mut self, text: String, offset: usize, voice: &VoiceChoice) {
        match self.port.read_start(&text, &voice.id, self.speed, 0) {
            Ok(_) => {
                self.job = Some(Job { text, offset });
                self.msg = None;
                self.text.set_focus(false);
                self.state = self.port.read_state();
                self.sync_mark();
            }
            Err(e) => self.say(e, false),
        }
    }

    pub fn pause_toggle(&mut self) {
        self.state = self.port.read_state();
        match self.state.status {
            Reading::Playing | Reading::Buffering => self.port.read_pause(),
            Reading::Paused => self.port.read_resume(),
            _ => return,
        }
        self.state = self.port.read_state();
    }

    pub fn stop_reading(&mut self) {
        if self.job.take().is_some() || self.state.active() {
            self.port.read_stop();
        }
        self.state = ReadState::idle();
        self.sync_mark();
    }

    /// Light the sentence being said in the box (and put the light out when nothing is read).
    fn sync_mark(&mut self) {
        let lit = match (&self.job, self.state.active()) {
            (Some(j), true) => Some((j.offset + self.state.range.0, j.offset + self.state.range.1)),
            _ => None,
        };
        self.text.set_mark(lit);
        // the word being said, inside that sentence (no timing from the engine: the sentence only)
        let word = match (&self.job, self.state.active(), self.state.word) {
            (Some(j), true, Some((a, b))) => Some((j.offset + a, j.offset + b)),
            _ => None,
        };
        self.text.set_word_mark(word);
    }

    /// The voice or the speed changed while reading: carry on from this sentence with the new one.
    fn restart_here(&mut self) {
        self.state = self.port.read_state();
        let (Some(job), true) = (self.job.as_ref(), self.state.active()) else { return };
        let Some(voice) = self.voice().cloned() else { return };
        let (text, at, was_paused) = (job.text.clone(), self.state.chunk, self.state.status == Reading::Paused);
        match self.port.read_start(&text, &voice.id, self.speed, at) {
            Ok(_) => {
                if was_paused {
                    self.port.read_pause();
                }
                self.state = self.port.read_state();
                self.sync_mark();
            }
            Err(e) => {
                self.job = None;
                self.say(e, false);
            }
        }
    }

    /// Go `by` sentences on (or back, when negative) from the one being said, and carry on reading from there, paused if it was paused. The ends hold.
    pub fn jump_sentence(&mut self, by: i32) {
        self.state = self.port.read_state();
        let (Some(job), true) = (self.job.as_ref(), self.state.active()) else {
            self.say("Nothing is being read.", false);
            return;
        };
        let Some(voice) = self.voice().cloned() else { return };
        let last = self.state.chunks.saturating_sub(1);
        let to = (self.state.chunk as i64 + by as i64).clamp(0, last as i64) as usize;
        let (text, was_paused) = (job.text.clone(), self.state.status == Reading::Paused);
        match self.port.read_start(&text, &voice.id, self.speed, to) {
            Ok(_) => {
                if was_paused {
                    self.port.read_pause();
                }
                self.state = self.port.read_state();
                self.sync_mark();
            }
            Err(e) => {
                self.job = None;
                self.say(e, false);
            }
        }
    }

    /// Does the text box have the keyboard now?
    pub fn box_has_keyboard(&self) -> bool {
        self.text.focus()
    }

    fn is_preset(&self, p: f32) -> bool {
        (self.speed - p).abs() < 0.001
    }

    pub fn set_speed(&mut self, v: f32) {
        if !self.voice().is_none_or(|v| v.takes_speed) {
            self.say("This voice has no speed control.", false);
            return;
        }
        let v = ((v / SPEED_STEP).round() * SPEED_STEP).clamp(SPEED_MIN, SPEED_MAX);
        if (v - self.speed).abs() > 0.001 {
            self.speed = v;
            self.port.save_speed(v);
            self.restart_here();
        }
    }

    fn pick_voice(&mut self, i: usize) {
        if i < self.voices.len() {
            self.voice_i = i;
            self.restart_here();
            self.refresh_note();
        }
    }

    /// Ask the port what language the box's text looks like, for the voice chosen (when the text or the voice changed since the last time).
    fn refresh_note(&mut self) {
        let text = self.text.text();
        let voice = self.voice().map(|v| v.id.clone()).unwrap_or_default();
        if self.note_for.0 == text && self.note_for.1 == voice {
            return;
        }
        self.note = if text.trim().is_empty() || voice.is_empty() { None } else { self.port.language_note(&text, &voice) };
        self.note_for = (text, voice);
    }

    /// The language the text looks like, and the warning when the chosen voice cannot read it.
    pub fn language(&self) -> Option<(String, Option<String>)> {
        self.note.as_ref().map(|n| (n.name.clone(), n.warning.clone()))
    }

    /// The word being said, lit inside the sentence, as character offsets (`None`: nothing is read, or the engine gives no timing).
    pub fn word(&self) -> Option<(usize, usize)> {
        self.text.word_mark()
    }

    /// The sentence lit in the box, as character offsets.
    pub fn lit(&self) -> Option<(usize, usize)> {
        self.text.mark()
    }

    // ---- opening a file and pasting

    /// Is the file chooser on screen?
    pub fn file_form_open(&self) -> bool {
        self.file.as_ref().is_some_and(PickerView::is_open)
    }

    /// Show the shell's file chooser (F-SDK-9965). The person chooses a text file and confirms; the box then takes that one file. There is no path to type and none for the app to make up.
    pub fn open_file_form(&mut self) {
        let Some(door) = self.port.picker() else {
            self.say("Opening a file is not available here: paste or type the text.", false);
            return;
        };
        let mut view = PickerView::new(door, A_FILE_PICK, "a text file");
        view.open();
        self.file = Some(view);
    }

    /// Take the file the person chose in the chooser into the box. The core gives the file ONCE: a second call, or a call before any choice, says nothing was chosen. The reading stops; a file
    /// that is not text, too long or empty is said in a sentence and the box is left as it was.
    pub fn open_picked(&mut self) -> Result<usize, String> {
        let Some(mut view) = self.file.take() else { return Err("No file was chosen: choose one with Open file.".into()) };
        let got = view.take_text(MAX_TEXT * 4).map_err(|e| format!("That file cannot be opened: {e}"))?;
        let text = got.text;
        let n = text.chars().count();
        if n > MAX_TEXT {
            return Err(format!("That file has {n} characters and the box takes at most {MAX_TEXT}: open a shorter one."));
        }
        if text.trim().is_empty() {
            return Err("That file has no text in it.".into());
        }
        self.stop_reading();
        self.text.set(&text);
        self.refresh_note();
        self.say(format!("Opened {} ({n} characters).", got.name), true);
        Ok(n)
    }

    /// Put the clipboard's text in the box at the caret (what the Paste button does).
    pub fn paste(&mut self) -> Result<usize, String> {
        let Some(t) = self.port.clipboard_paste().filter(|t| !t.is_empty()) else { return Err("The clipboard is empty, or cannot be read here.".into()) };
        self.stop_reading();
        let n = t.chars().count();
        self.text.insert(&t);
        self.refresh_note();
        self.say(format!("Pasted {n} characters."), true);
        Ok(n)
    }

    fn file_event(&mut self, ev: &UiEvent) {
        let Some(v) = self.file.as_mut() else { return };
        // the chooser takes everything while it is open
        let out = match ev {
            UiEvent::Action(a) if v.owns(*a) => v.action(*a),
            UiEvent::Key(k) if v.wants_keys() => v.key(*k),
            UiEvent::Text(t) => {
                v.text(t);
                PickOut::None
            }
            UiEvent::Wheel(n) => {
                v.wheel(*n);
                PickOut::None
            }
            UiEvent::Gesture(g) => {
                v.gesture(g);
                PickOut::None
            }
            _ => PickOut::None,
        };
        match out {
            PickOut::Picked(_) => {
                if let Err(e) = self.open_picked() {
                    self.say(e, false);
                }
            }
            PickOut::Failed(why) => {
                self.file = None;
                self.say(format!("That file cannot be opened: {why}"), false);
            }
            PickOut::None => {
                // cancelled: the chooser closed with no choice
                if self.file.as_ref().is_some_and(|v| !v.is_open()) {
                    self.file = None;
                }
            }
        }
    }

    fn poll(&mut self) {
        if self.job.is_none() {
            return;
        }
        self.state = self.port.read_state();
        match self.state.status.clone() {
            Reading::Done => {
                self.job = None;
                self.say("Finished reading.", true);
            }
            Reading::Failed(e) => {
                self.job = None;
                self.say(e, false);
            }
            Reading::Idle => self.job = None,
            _ => {}
        }
        self.sync_mark();
    }

    fn consent_yes(&mut self) {
        self.dlg = None;
        let Some(Modal::Consent { server, selection }) = self.modal.take() else { return };
        if let Err(e) = self.port.allow_server(&server) {
            self.say(e, false);
            return;
        }
        self.play(selection);
    }

    fn close_modal(&mut self) {
        self.modal = None;
        self.dlg = None;
    }

    fn open_voices(&mut self) {
        self.look();
        if self.voices.is_empty() {
            self.say("No reading voice is set up yet.", false);
            return;
        }
        let labels: Vec<String> = self.voices.iter().map(|v| format!("{} · {}", v.label, v.source)).collect();
        let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
        self.dlg = Some(Dialog::choose(A_DIALOG, "Choose a voice", &refs));
        self.modal = Some(Modal::Voices);
    }

    // ---- events

    fn dialog_event(&mut self, ev: &UiEvent) -> Flow {
        let r = match (ev, self.dlg.as_mut()) {
            (UiEvent::Action(a), Some(d)) if d.owns(*a) => d.action(*a),
            (UiEvent::Key(k), Some(d)) => d.key(*k),
            (UiEvent::KeyMod(k, m), Some(d)) => d.key_mod(*k, m.shift),
            (UiEvent::Wheel(n), Some(d)) => {
                d.wheel(*n);
                DialogEvent::None
            }
            (UiEvent::Pointer(p), Some(d)) => {
                d.pointer(p);
                DialogEvent::None
            }
            (UiEvent::Gesture(g), Some(d)) => {
                d.gesture(g);
                DialogEvent::None
            }
            _ => DialogEvent::None,
        };
        let (consent, voices) = (matches!(self.modal, Some(Modal::Consent { .. })), matches!(self.modal, Some(Modal::Voices)));
        match r {
            DialogEvent::Answer(id) if consent && id == "confirm" => self.consent_yes(),
            DialogEvent::Answer(id) if voices => {
                let n = Dialog::choice_of(&id);
                self.close_modal();
                if let Some(n) = n {
                    self.pick_voice(n);
                }
            }
            DialogEvent::Answer(_) | DialogEvent::Cancel => self.close_modal(),
            _ => {}
        }
        Flow::Stay
    }

    /// What the box answered: typing stops a reading, the rest is the box's own.
    fn after_box(&mut self, o: Outcome) {
        if o == Outcome::Edited && self.state.active() {
            self.stop_reading();
        }
    }

    fn key(&mut self, k: UiKey, m: Mods) -> Flow {
        match (k, m.ctrl) {
            (UiKey::Enter | UiKey::Char('p' | 'P'), true) => {
                if self.state.active() {
                    self.pause_toggle();
                } else {
                    self.play(false);
                }
                return Flow::Stay;
            }
            (UiKey::Esc, _) => {
                if self.state.active() {
                    self.stop_reading();
                } else if self.text.focus() {
                    self.text.set_focus(false);
                } else {
                    return Flow::Back;
                }
                return Flow::Stay;
            }
            _ => {}
        }
        if self.text.focus() {
            let o = self.text.key_mod(k, m);
            self.after_box(o);
            return Flow::Stay;
        }
        match (k, m.ctrl) {
            (UiKey::Char(' '), false) => {
                if self.state.active() {
                    self.pause_toggle();
                } else {
                    self.play(false);
                }
            }
            (UiKey::Char('s'), false) => self.stop_reading(),
            (UiKey::Char('['), false) => self.jump_sentence(-1),
            (UiKey::Char(']'), false) => self.jump_sentence(1),
            (UiKey::Char('v'), false) => self.open_voices(),
            (UiKey::Char('d'), false) if self.dictate_port.is_some() => self.switch_tab(Tab::Dictate, Some(false)),
            (UiKey::Char('r'), false) if self.rec_port.is_some() => self.switch_tab(Tab::Dictate, Some(true)),
            (UiKey::Char('a'), false) if self.mine_port.is_some() => self.switch_tab(Tab::Mine, None),
            (UiKey::Char('o'), false) => self.open_file_form(),
            (UiKey::Char('p'), false) => {
                if let Err(e) = self.paste() {
                    self.say(e, false);
                }
            }
            (UiKey::Char('+' | '='), false) => self.set_speed(self.speed + SPEED_STEP),
            (UiKey::Char('-'), false) => self.set_speed(self.speed - SPEED_STEP),
            (UiKey::Char('e') | UiKey::Enter | UiKey::Tab, false) => self.text.set_focus(true),
            _ => {
                self.scroll.key(k);
            }
        }
        Flow::Stay
    }

    fn scroll_event(&mut self, ev: &UiEvent) {
        let over_box = self.route.wheel_target() == Some(REGION_TEXT);
        match ev {
            UiEvent::Wheel(n) => {
                if over_box {
                    self.text.wheel(*n);
                } else {
                    self.scroll.wheel(*n);
                }
            }
            UiEvent::Gesture(g) => {
                if self.route.gesture_target(g) == Some(REGION_TEXT) {
                    self.text.gesture(g);
                } else {
                    self.scroll.gesture(g);
                }
            }
            UiEvent::Pointer(p) => {
                self.bar_pointer(p);
                self.scroll.pointer(p);
            }
            _ => {}
        }
    }

    /// A press and a release on the progress bar jump to the sentence under the finger or the pointer (the bar is drawn only while it reads).
    fn bar_pointer(&mut self, p: &Pointer) {
        let inside = self.bar.is_some_and(|b| b.contains(p.x, p.y));
        match p.phase {
            Phase::Down => self.bar_down = inside,
            Phase::Up => {
                let down = std::mem::replace(&mut self.bar_down, false);
                if let (true, true, Some(b)) = (down, inside, self.bar) {
                    self.jump_to_fraction(((p.x - b.x) / b.w.max(1.0)).clamp(0.0, 1.0));
                }
            }
            Phase::Cancel => self.bar_down = false,
            Phase::Move => {}
        }
    }

    /// Carry the reading on from the sentence at this share of the text (0 is the first sentence, 1 the last).
    pub fn jump_to_fraction(&mut self, f: f32) {
        self.state = self.port.read_state();
        if !self.state.active() {
            self.say("Nothing is being read.", false);
            return;
        }
        let last = self.state.chunks.saturating_sub(1);
        let to = ((f.clamp(0.0, 1.0) * self.state.chunks as f32) as usize).min(last);
        self.jump_sentence(to as i32 - self.state.chunk as i32);
    }
}

// ---- drawing

/// Wrapped text drawn at `x, y` in `w`, at most `max` lines: the new `y`.
#[allow(clippy::too_many_arguments)]
fn para(c: &mut dyn Canvas, m: &Metrics, x: f32, y: f32, w: f32, role: TypeRole, col: [u8; 4], style: TextStyle, text: &str, max: usize) -> f32 {
    let size = m.size(role);
    let mut y = y;
    for l in wrap(c, size, style, text, w).iter().take(max) {
        c.text(x, y, size, col, l, style);
        y += m.leading(size);
    }
    y
}

/// The tools the app offers to the person's assistant: the reads are free; every change of what is read, how, or whether it is read asks.
pub fn tool_specs() -> Vec<ToolSpec> {
    let none = "{\"type\":\"object\",\"properties\":{}}";
    vec![
        ToolSpec::new("voice_read_status", "Say what Read aloud is doing: the voice, the speed, the sentence being said and how far it has come", none, false),
        ToolSpec::new("voice_read_voices", "List the reading voices that can be used now (id, name, where it comes from, whether it has a speed)", none, false),
        ToolSpec::new("voice_read_text_set", "Put a text in the box of Read aloud (replaces what is there; it stops a reading)", "{\"type\":\"object\",\"properties\":{\"text\":{\"type\":\"string\"}},\"required\":[\"text\"]}", true),
        ToolSpec::new("voice_read_start", "Read the text of the box aloud (or only the selection); a voice on another machine asks the person first", "{\"type\":\"object\",\"properties\":{\"selection\":{\"type\":\"boolean\"}}}", true),
        ToolSpec::new("voice_read_control", "Pause, resume, stop, or go to the next or previous sentence of a reading", "{\"type\":\"object\",\"properties\":{\"action\":{\"type\":\"string\",\"description\":\"pause, resume, stop, next or previous\"}},\"required\":[\"action\"]}", true),
        ToolSpec::new("voice_read_voice_set", "Choose the reading voice by its id (see voice_read_voices)", "{\"type\":\"object\",\"properties\":{\"id\":{\"type\":\"string\"}},\"required\":[\"id\"]}", true),
        ToolSpec::new("voice_read_file_open", "Show the file chooser so the PERSON picks a text file for the box of Read aloud (it takes no path: only the file the person chooses and confirms is opened; replaces what is there; it stops a reading)", "{\"type\":\"object\",\"properties\":{}}", true),
        ToolSpec::new("voice_read_paste", "Paste the person's clipboard text into the box of Read aloud at the caret (the Paste button; it stops a reading)", none, true),
        ToolSpec::new("voice_read_speed_set", "Set the reading speed from 0.5 to 2 (a voice with a fixed speed refuses)", "{\"type\":\"object\",\"properties\":{\"speed\":{\"type\":\"number\"}},\"required\":[\"speed\"]}", true),
    ]
}

impl VoiceApp {
    /// Run one of the app's tools (what the person's assistant asked); each calls the function the button or key calls.
    pub fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        let args = Args::parse(args_json)?;
        self.msg = None;
        match tool {
            "voice_read_status" => {
                self.poll();
                let v = self.voice().map_or("no voice".to_string(), |v| v.label.clone());
                let speed = if self.voice().is_none_or(|v| v.takes_speed) { format!("{:.2}x", self.speed) } else { "fixed".to_string() };
                let now = match self.state.status {
                    Reading::Playing | Reading::Buffering if self.job.is_some() => format!("reading sentence {} of {} ({} percent)", self.state.chunk + 1, self.state.chunks.max(1), (self.state.fraction * PERCENT).round()),
                    Reading::Paused => format!("paused at sentence {} of {}", self.state.chunk + 1, self.state.chunks.max(1)),
                    _ => "not reading".to_string(),
                };
                self.refresh_note();
                let lang = match &self.note {
                    Some(n) => format!(" The text looks like {}{}", n.name, n.warning.as_ref().map(|w| format!(": {w}")).unwrap_or_else(|| ".".into())),
                    None => String::new(),
                };
                Ok(format!("Voice: {v}; speed: {speed}; {now}; the box holds {} characters.{lang}", self.text.text().chars().count()))
            }
            "voice_read_voices" => {
                self.look();
                if self.voices.is_empty() {
                    return Ok("No reading voice is set up yet.".into());
                }
                Ok(self.voices.iter().map(|v| format!("{}: {} ({}{})", v.id, v.label, v.source, if v.takes_speed { "" } else { ", fixed speed" })).collect::<Vec<_>>().join("\n"))
            }
            "voice_read_text_set" => {
                let t = args.str("text").ok_or("the text is needed")?;
                if t.chars().count() > MAX_TEXT {
                    return Err(format!("The box takes at most {MAX_TEXT} characters."));
                }
                self.stop_reading();
                self.text.set(t);
                Ok(format!("The box holds {} characters.", self.text.text().chars().count()))
            }
            "voice_read_start" => {
                self.play(args.bool("selection").unwrap_or(false));
                if self.modal.is_some() {
                    return Ok("The person is asked first: the text would go to another machine they have not agreed to yet.".into());
                }
                match &self.msg {
                    Some((m, false)) => Err(m.clone()),
                    _ => Ok("Reading started.".into()),
                }
            }
            "voice_read_control" => {
                match args.str("action").unwrap_or("") {
                    "pause" if self.state.status == Reading::Paused => return Err("It is already paused.".into()),
                    "pause" | "resume" => {
                        self.state = self.port.read_state();
                        if !self.state.active() {
                            return Err("Nothing is being read.".into());
                        }
                        if (args.str("action") == Some("resume")) != (self.state.status == Reading::Paused) {
                            return Err(if self.state.status == Reading::Paused { "It is paused; use resume." } else { "It is not paused." }.into());
                        }
                        self.pause_toggle();
                    }
                    "stop" => self.stop_reading(),
                    "next" => self.jump_sentence(1),
                    "previous" => self.jump_sentence(-1),
                    _ => return Err("the action is pause, resume, stop, next or previous".into()),
                }
                match &self.msg {
                    Some((m, false)) => Err(m.clone()),
                    _ => Ok("Done.".into()),
                }
            }
            "voice_read_voice_set" => {
                self.look();
                let id = args.str("id").ok_or("the voice id is needed")?;
                let i = self.voices.iter().position(|v| v.id == id).ok_or("There is no reading voice with that id.")?;
                self.pick_voice(i);
                Ok(format!("The voice is {}.", self.voices[i].label))
            }
            "voice_read_file_open" => {
                // no path is read from the arguments: the person chooses in the chooser
                self.open_file_form();
                if !self.file_form_open() {
                    return Err("Opening a file is not available here: paste or type the text.".into());
                }
                Ok("The file chooser is open: the person chooses a text file and confirms; the box takes that file.".into())
            }
            "voice_read_paste" => {
                let n = self.paste()?;
                Ok(format!("Pasted {n} characters; the box holds {}.", self.text.text().chars().count()))
            }
            "voice_read_speed_set" => {
                let v = args.num("speed").filter(|v| v.is_finite()).ok_or("the speed is a number from 0.5 to 2")?;
                if !(f64::from(SPEED_MIN) - 0.001..=f64::from(SPEED_MAX) + 0.001).contains(&v) {
                    return Err("the speed is a number from 0.5 to 2".into());
                }
                self.set_speed(v as f32);
                match &self.msg {
                    Some((m, false)) => Err(m.clone()),
                    _ => Ok(format!("The speed is {:.2}x.", self.speed)),
                }
            }
            other => Err(format!("this app has no tool `{other}`")),
        }
    }

    /// The sentence being said, from the text that is read.
    fn sentence(&self) -> String {
        let Some(job) = &self.job else { return String::new() };
        let (a, b) = self.state.range;
        job.text.chars().skip(a).take(b.saturating_sub(a)).collect::<String>().trim().to_string()
    }

    /// The page of the Read aloud tab: the heading, then three cards (the text, the reading, the voice and speed). It is drawn inside the scroll area.
    fn draw_page(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, view_w: f32, origin: (f32, f32)) -> f32 {
        let between = design::between(m);
        let p = design::pad(m);
        let mut y = design::head(c, th, m, 0.0, 0.0, view_w, "Read aloud", "Paste, type or open a text, then hear it in the voice you choose.");
        let top = y;
        self.text_rel = None;
        y = design::card(self, c, th, m, 0.0, y, view_w, &|s, cc, iw| s.text_card(cc, th, m, iw)) + between;
        if let Some(r) = self.text_rel {
            self.route.region(REGION_TEXT, Rect::new(origin.0 + p + r.x, origin.1 + top + p + r.y, r.w, r.h));
        }
        let top = y;
        self.bar_rel = None;
        y = design::card(self, c, th, m, 0.0, y, view_w, &|s, cc, iw| s.play_card(cc, th, m, iw)) + between;
        if let Some(r) = self.bar_rel {
            self.bar = Some(Rect::new(origin.0 + p + r.x, origin.1 + top + p + r.y, r.w, r.h));
        }
        y = design::card(self, c, th, m, 0.0, y, view_w, &|s, cc, iw| s.voice_card(cc, th, m, iw)) + between;
        y
    }

    /// The text card: the count, the box, the picture buttons (open a file, paste, clear) and the language the text looks like.
    fn text_card(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, w: f32) -> f32 {
        let gap = m.gap(Space::Md);
        let small = m.size(TypeRole::Small);
        let count = if self.text.is_empty() { String::new() } else { design::counts(&self.text.text()) };
        let mut y = design::label_row(c, th, m, 0.0, 0.0, w, "Text", &count);
        let h = self.text.height(c, m, w);
        let r = self.text.draw(c, th, m, Rect::new(0.0, y, w, h));
        if self.text.line_count() > BOX_ROWS {
            self.text_rel = Some(r);
        }
        y += h + gap;
        let active = self.state.active();
        let specs = [
            ButtonSpec { key_hint: Some("o"), icon: Some("folder"), compact: true, enabled: !active, ..ButtonSpec::new("Open file", A_OPEN, false) },
            ButtonSpec { key_hint: Some("p"), icon: Some("clipboard"), compact: true, enabled: !active, ..ButtonSpec::new("Paste", A_PASTE, false) },
            ButtonSpec { icon: Some("trash"), compact: true, enabled: !self.text.is_empty(), ..ButtonSpec::new("Clear", A_CLEAR, false) },
        ];
        y = design::toolbar(c, th, m, 0.0, y, w, &specs);
        // the language the text looks like, and a warning when the chosen voice cannot read it
        if let (Some(n), false) = (self.note.clone(), self.text.is_empty()) {
            y += gap;
            let line = format!("Looks like {}", n.name);
            y = para(c, m, 0.0, y, w, TypeRole::Small, th.muted, TextStyle::Regular, &line, 1);
            if let Some(warn) = &n.warning {
                y = para(c, m, 0.0, y + m.gap(Space::Xs), w, TypeRole::Small, th.amber, TextStyle::Regular, warn, MESSAGE_LINES);
            }
        }
        let _ = small;
        y
    }

    /// The reading card: what is happening in words with an icon, the sentence and the progress bar while it reads, the big button and the controls around it.
    fn play_card(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, w: f32) -> f32 {
        let (small, gap) = (m.size(TypeRole::Small), m.gap(Space::Md));
        let active = self.state.active();
        let paused = self.state.status == Reading::Paused;
        let has_text = !self.text.is_empty();
        let sel = self.text.selection().is_some();
        let (icon, col, words) = if self.voices.is_empty() {
            ("speaker", th.amber, "No reading voice yet".to_string())
        } else if self.job.is_some() {
            let status = match self.state.status {
                Reading::Paused => "Paused",
                Reading::Buffering => "Getting the next sentence ready",
                _ => "Reading",
            };
            (if paused { "pause" } else { "speaker" }, if paused { th.muted } else { th.accent }, format!("{status} · sentence {} of {}", self.state.chunk + 1, self.state.chunks.max(1)))
        } else {
            ("speaker", th.muted, "Ready to read".to_string())
        };
        let mut y = design::state_line(c, th, m, 0.0, w, icon, col, &words);
        if self.voices.is_empty() {
            let hint = "Kokoro is a natural English voice that runs on this computer; Store, then Setup, sets it up. Voice settings are in Settings.";
            y = para(c, m, 0.0, y, w, TypeRole::Small, th.muted, TextStyle::Regular, hint, MESSAGE_LINES) + gap;
        }
        if self.job.is_some() {
            let s = self.sentence();
            if !s.is_empty() {
                y = para(c, m, 0.0, y, w, TypeRole::Body, th.accent, TextStyle::Bold, &s, SENTENCE_LINES) + m.gap(Space::Xs);
            }
            let bar = Rect::new(0.0, y + m.gap(Space::Xs), w, m.gap(Space::Md));
            c.rrect(bar, bar.h / 2.0, th.well);
            let f = self.state.fraction.clamp(0.0, 1.0);
            if f > 0.0 {
                c.rrect(Rect::new(bar.x, bar.y, (bar.w * f).max(bar.h), bar.h), bar.h / 2.0, th.accent);
            }
            let tap = Rect::new(bar.x, bar.y, bar.w, bar.h.max(small));
            self.bar_rel = Some(tap);
            c.hit(tap, Hit::new(A_PROGRESS, "Reading progress", Role::Text).with_value(format!("{} percent", (f * PERCENT).round())));
            y = bar.bottom() + gap;
        }
        let play = if active { if paused { "Resume" } else { "Pause" } } else { "Start reading" };
        let play_icon = if active && !paused { "pause" } else { "play" };
        let go = ButtonSpec { key_hint: Some("Ctrl+Enter"), icon: Some(play_icon), enabled: active || has_text, ..ButtonSpec::new(play, if active { A_PAUSE } else { A_PLAY }, true) };
        y = design::big_button(c, th, m, 0.0, y, w, &go) + gap;
        let specs = [
            ButtonSpec { key_hint: Some("Esc"), icon: Some("stop"), enabled: active, ..ButtonSpec::new("Stop", A_STOP, false) },
            ButtonSpec { icon: Some("speaker"), enabled: !active && sel, ..ButtonSpec::new("Read selection", A_SELECTION, false) },
            ButtonSpec { key_hint: Some("["), icon: Some("chevron-left"), compact: true, enabled: active && self.state.chunk > 0, ..ButtonSpec::new("Previous sentence", A_PREV_S, false) },
            ButtonSpec { key_hint: Some("]"), icon: Some("chevron-right"), compact: true, enabled: active && self.state.chunk + 1 < self.state.chunks, ..ButtonSpec::new("Next sentence", A_NEXT_S, false) },
        ];
        design::toolbar(c, th, m, 0.0, y, w, &specs)
    }

    /// The voice and speed card: the voice (and where it comes from) as a chip, and the speed.
    fn voice_card(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, w: f32) -> f32 {
        let gap = m.gap(Space::Md);
        let mut y = design::label_row(c, th, m, 0.0, 0.0, w, "Voice and speed", "");
        let label = self.voice().map_or("No voice".to_string(), |v| format!("Voice: {}", v.label));
        let chip = cards::chip(c, th, m, (0.0, y), w, &label, false, A_VOICE);
        y = chip.bottom();
        y = para(c, m, 0.0, y + m.gap(Space::Xs), w, TypeRole::Small, th.muted, TextStyle::Regular, "Press the voice to choose another. The default is set in Settings, Voice.", 2) + gap;
        self.speed_controls(c, th, m, y, w)
    }

    /// The speed: the number and the buttons that change it (a voice with a fixed speed says so). The six presets sit under the buttons.
    fn speed_controls(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, y: f32, w: f32) -> f32 {
        let takes = self.voice().is_none_or(|v| v.takes_speed);
        if !takes {
            return para(c, m, 0.0, y, w, TypeRole::Body, th.dim, TextStyle::Regular, "Speed: fixed for this voice", 1);
        }
        let words = format!("Speed {:.2}x", self.speed);
        let ny = para(c, m, 0.0, y, w, TypeRole::Body, th.text, TextStyle::Bold, &words, 1);
        let specs = [
            ButtonSpec { key_hint: Some("-"), icon: Some("minus"), enabled: self.speed > SPEED_MIN + 0.001, ..ButtonSpec::new("Slower", A_SLOWER, false) },
            ButtonSpec { key_hint: Some("+"), icon: Some("plus"), enabled: self.speed < SPEED_MAX - 0.001, ..ButtonSpec::new("Faster", A_FASTER, false) },
        ];
        let y = design::toolbar(c, th, m, 0.0, ny + m.gap(Space::Xs), w, &specs) + m.gap(Space::Xs);
        // the presets: the one that is the speed now is filled and named "(current)"
        let labels: Vec<String> = SPEED_PRESETS.iter().map(|p| format!("{p}x")).collect();
        let names: Vec<String> = SPEED_PRESETS.iter().zip(&labels).map(|(p, l)| if self.is_preset(*p) { format!("{l} (current)") } else { l.clone() }).collect();
        let presets: Vec<ButtonSpec> = SPEED_PRESETS
            .iter()
            .enumerate()
            .map(|(i, p)| ButtonSpec { name: Some(&names[i]), ..ButtonSpec::new(&labels[i], A_PRESET + i as u32, self.is_preset(*p)) })
            .collect();
        design::toolbar(c, th, m, 0.0, y, w, &presets)
    }
}

impl UiApp for VoiceApp {
    fn tool_specs(&self) -> Vec<iyakki_ui_sdk::assistant::ToolSpec> {
        let mut v = tool_specs();
        if self.dictate_port.is_some() {
            v.extend(dictate_tool_specs());
        }
        if self.rec_port.is_some() {
            v.extend(recorder_tool_specs());
        }
        if self.mine_port.is_some() {
            v.extend(mine_tool_specs());
        }
        v
    }
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        if tool.starts_with("voice_dictate_") {
            return self.dictate_tool(tool, args_json);
        }
        if tool.starts_with("voice_rec_") {
            return self.rec_tool(tool, args_json);
        }
        if tool.starts_with("voice_mine_") {
            return self.mine_tool(tool, args_json);
        }
        VoiceApp::run_tool(self, tool, args_json)
    }
    fn id(&self) -> &'static str {
        ID
    }

    fn title(&self) -> String {
        "Voice".into()
    }

    fn page(&self) -> String {
        self.tab_name().to_string()
    }

    fn hint(&self) -> String {
        HINT.into()
    }

    fn help(&self) -> Vec<String> {
        HELP.iter().map(|s| s.to_string()).collect()
    }

    /// The keyboard walk (F-SDK-284, F-SDK-7495, lane W4-W2 2026-12-02): Tab and Shift+Tab move a focus ring over the buttons and tabs, Enter or Space press the
    /// focused one. Key decision: Tab used to put the keyboard in the text box, the same as `e` and Enter, which stay. While the box has the keyboard (wants_keyboard) the walk is not offered. Remove this method (and the test `the_keyboard_walk_reaches_every_button_and_tab`) to turn the walk off.
    fn wants_walk(&self) -> bool {
        true
    }

    fn wants_keyboard(&self) -> bool {
        self.file.as_ref().is_some_and(PickerView::wants_keyboard) || (self.text.wants_keyboard() && self.dlg.is_none()) || self.mine.as_ref().is_some_and(MinePage::wants_keyboard)
    }

    fn wants_hover(&self) -> bool {
        true
    }

    fn wants_all_keys(&self) -> bool {
        true
    }

    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        self.tip.update(cx.hover.action, cx.hover.at);
        if matches!(ev, UiEvent::Tick) {
            self.tip.tick();
        }
        if self.tab_event(ev) {
            return Flow::Stay;
        }
        if let (Some(page), Some(port)) = (self.dictate.as_mut(), self.dictate_port.as_mut()) {
            match page.event(port.as_mut(), ev) {
                dictatepage::Out::Close => self.dictate = None,
                dictatepage::Out::ReadBack(t) => {
                    // Read back: the transcript goes to Read aloud, which reads it with the chosen voice (and asks first where it must)
                    self.dictate = None;
                    self.text.set(&t);
                    self.play(false);
                }
                dictatepage::Out::Stay => {}
            }
            return Flow::Stay;
        }
        if let (Some(page), Some(port)) = (self.rec.as_mut(), self.rec_port.as_mut()) {
            if page.event(port.as_mut(), ev) == recpage::RecOut::Close {
                self.rec = None;
            }
            return Flow::Stay;
        }
        if let (Some(page), Some(port)) = (self.mine.as_mut(), self.mine_port.as_mut()) {
            if page.event(port.as_mut(), ev) == minepage::MineOut::Close {
                self.mine = None;
            }
            return Flow::Stay;
        }
        self.route.track(ev, cx.hover.at);
        if matches!(ev, UiEvent::Tick) {
            self.poll();
            self.refresh_note();
            self.text.event(ev);
            if self.last_look.is_none_or(|t| cx.now_ms.saturating_sub(t) >= LOOK_MS) {
                // the first beat only starts the clock: the voices were looked at when the app was made (a deferred app looks now)
                if (self.last_look.is_some() || self.deferred) && !self.state.active() {
                    self.deferred = false;
                    self.look();
                }
                self.last_look = Some(cx.now_ms);
            }
            return Flow::Stay;
        }
        if self.dlg.is_some() {
            return self.dialog_event(ev);
        }
        if self.file.is_some() {
            self.file_event(ev);
            return Flow::Stay;
        }
        match ev {
            UiEvent::Key(k) => return self.key(*k, Mods::NONE),
            UiEvent::KeyMod(k, m) => return self.key(*k, *m),
            UiEvent::Text(t) => {
                self.text.set_focus(true);
                if self.text.insert(t) {
                    self.after_box(Outcome::Edited);
                }
            }
            UiEvent::Action(A_DISMISS) => self.msg = None,
            UiEvent::Action(A_PLAY) => self.play(false),
            UiEvent::Action(A_SELECTION) => self.play(true),
            UiEvent::Action(A_PAUSE) => self.pause_toggle(),
            UiEvent::Action(A_STOP) => self.stop_reading(),
            UiEvent::Action(A_PREV_S) => self.jump_sentence(-1),
            UiEvent::Action(A_NEXT_S) => self.jump_sentence(1),
            UiEvent::Action(A_OPEN) => self.open_file_form(),
            UiEvent::Action(A_PASTE) => {
                if let Err(e) = self.paste() {
                    self.say(e, false);
                }
            }
            UiEvent::Action(A_CLEAR) => {
                self.stop_reading();
                self.text.clear();
                self.msg = None;
            }
            UiEvent::Action(A_VOICE) => self.open_voices(),
            // a press of a speed control takes the keyboard out of the box (KI-found 2026-12-17): the Enter or space that came with the press on the Lenovo started a line
            UiEvent::Action(A_SLOWER) => {
                self.text.set_focus(false);
                self.set_speed(self.speed - SPEED_STEP);
            }
            UiEvent::Action(A_FASTER) => {
                self.text.set_focus(false);
                self.set_speed(self.speed + SPEED_STEP);
            }
            UiEvent::Action(a) if (A_PRESET..A_PRESET + SPEED_PRESETS.len() as u32).contains(a) => {
                self.text.set_focus(false);
                self.set_speed(SPEED_PRESETS[(*a - A_PRESET) as usize]);
            }
            UiEvent::Action(a) if self.text.owns(*a) => {
                let o = self.text.event(ev);
                self.after_box(o);
            }
            UiEvent::Action(a) if self.scroll.owns(*a) => {
                self.scroll.action(*a);
            }
            UiEvent::Wheel(_) | UiEvent::Gesture(_) | UiEvent::Pointer(_) => self.scroll_event(ev),
            _ => {}
        }
        Flow::Stay
    }

    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let th = cx.colors_with_accent(accent(cx.colors()));
        let m = cx.metrics();
        c.gradient(Rect::new(0.0, 0.0, w, h), th.bg_top, th.bg_bottom);
        // the file chooser takes the whole pane
        if let Some(f) = &mut self.file {
            f.draw_overlay(c, &th, &m, Rect::new(0.0, 0.0, w, h));
            return;
        }
        self.route.begin_frame();
        let g = m.gutter();
        let (x, width) = (g, (w - BOTH_SIDES * g).max(0.0));
        let gap = m.gap(Space::Md);
        let mut y = gap;

        // the tabs, and under the Dictate tab the way (speech into text, or the sound only)
        if self.tab_list().len() > 1 {
            y += self.strip().draw(c, &th, &m, Rect::new(x, y, width, 0.0)) + gap;
        }
        if let Some(modes) = self.mode_strip() {
            y += modes.draw(c, &th, &m, Rect::new(x, y, width, 0.0)) + gap;
        }
        let tab = self.current_tab();
        // the answer to the last action of the app itself (a refused tab change, a read error)
        if let Some((text, good)) = self.msg.clone() {
            let st = design::Status { icon: if good { "check" } else { "close" }, tone: if good { Tone::Ok } else { Tone::Err }, words: &text, hint: "", dismiss: Some(A_DISMISS) };
            y = design::status(c, &th, &m, x, y, width, &st) + gap;
        }
        let body = Rect::new(0.0, y, w, (h - y).max(0.0));
        match tab {
            Tab::Dictate => {
                if let Some(page) = self.dictate.as_mut() {
                    page.draw(c, &th, &m, body);
                } else if let Some(page) = self.rec.as_mut() {
                    page.now_ms = cx.now_ms;
                    page.draw(c, &th, &m, body);
                }
            }
            Tab::Mine => {
                if let Some(page) = self.mine.as_mut() {
                    page.draw(c, &th, &m, body);
                }
            }
            Tab::Read => {
                // the page
                let room = Rect::new(x, y, width, (h - y - g).max(0.0));
                self.route.region(REGION_PAGE, room);
                self.bar = None;
                let mut scroll = std::mem::replace(&mut self.scroll, ScrollArea::new(A_SCROLL));
                scroll.draw(c, &th, &m, room, &mut |cc0, view| {
                    let mut cc = HitClip::over(cc0, view, m.min_target());
                    self.draw_page(&mut cc, &th, &m, view.w, (room.x, room.y - view.top))
                });
                self.scroll = scroll;
                // only the part of the bar inside the page can be pressed
                self.bar = self.bar.and_then(|b| {
                    let (top, bottom) = (b.y.max(room.y), b.bottom().min(room.bottom()));
                    (bottom > top).then(|| Rect::new(b.x, top, b.w, bottom - top))
                });
            }
        }
        if let Some(d) = &self.dlg {
            d.run(cx.now_ms);
            d.draw(c, &th, &m, Rect::new(0.0, 0.0, w, h));
        }
        self.tip.draw(c, &th, &m, Rect::new(0.0, 0.0, w, h));
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod dictatetests;
#[cfg(test)]
mod extratests;
// the recorder gaps against the older tile's test list (F-SDK-3605); see the module note
#[cfg(test)]
mod rectests;
