//! LAB as an SDK app (migration of the native tile `iyakki-tile-lab` to the UI SDK, owner decision 2026-11-26): pictures and vision against the models the person has,
//! as a `UiApp` over a [`LabPort`]. This is a slice of the older tile (see FEATURES.md F-SDK-916 and the rows F-SDK-1060 to F-SDK-1064 for what is not here yet).
//!
//! * **Picture**: type what the picture should show, add a look from the five style phrases, choose a model (a Material list), Generate. Size, steps and seed are in
//!   Options. The picture is drawn under the buttons with its model, size, seed and time; Older and Newer walk through the pictures of this session; Save puts the shown
//!   one in Pictures. A model on another computer is asked about once per session first (a Material dialog) and the port records the yes.
//! * **Vision**: choose where the picture comes from (a file the person may read, the camera, the screen: the camera and the screen are asked about every time),
//!   type a question or take one of four, choose a vision model (or any chat model, with a warning), Ask. The answer is shown whole with what was sent and the tokens.
//! * One job runs at a time and can be stopped. The log of the session's calls is at the bottom of both tabs.
//! * The app reads no file, reaches no camera or screen and calls no provider itself: all of it is the port's.
//!
//! Keys: Left / Right change tab (when no box has the keyboard), Enter or e puts the keyboard in the main box, Esc leaves the box (or the app), Enter in a box and
//! Ctrl+Enter go (Shift+Enter is a new line), g go, m model, o options, s save, r read the model lists again, [ and ] older and newer picture. Every colour is the Look's,
//! every size the skin's; the page and the boxes scroll by wheel, trackpad, a finger and keys.

use std::collections::HashSet;

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::toolargs::Args;
use iyakki_ui_sdk::canvas::{contain, Canvas, Hit, Role, TextStyle};
use iyakki_ui_sdk::chatview::wrap;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{Mods, UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::hitclip::HitClip;
use iyakki_ui_sdk::lab::{bound_side, bound_steps, clean_text, fresh_seed, parse_seed, Catalogue, Job, LabModel, LabPort, MemLab, PictureOut, PictureRequest, Poll, Sees, Source, VisionJob, VisionOut, MAX_SIDE, MAX_STEPS, MIN_SIDE, MIN_STEPS};
use iyakki_ui_sdk::modal::{Dialog, DialogEvent};
use iyakki_ui_sdk::pathfield::{PathEvent, PathField, PickMode};
use iyakki_ui_sdk::modalform::{FormEvent, ModalForm};
use iyakki_ui_sdk::multiline::{EnterMode, MultiLine, Outcome};
use iyakki_ui_sdk::scrollarea::{OffsetCanvas, ScrollArea};
use iyakki_ui_sdk::splitview::split_view;
use iyakki_ui_sdk::scrollroute::ScrollRoute;
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::tabs::TabStrip;
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::Space;
use iyakki_ui_sdk::lab::{VideoJob, VideoOut};
use iyakki_ui_sdk::widgets::{self, ButtonSpec};

mod labicons;
mod more;
#[cfg(all(target_arch = "wasm32", feature = "tile"))]
mod guest;

/// `tile.wasm`: the wasm32 build of this app (`cargo build --release --lib --target wasm32-unknown-unknown -p iyakki-app-lab --features tile`, recorded in
/// `tile.wasm.sha256`), the module a browser tile host serves as the LAB tile (F-SDK-1064). `tests/wasm32_guest.rs` builds it again and checks it behaves.
#[cfg(not(target_arch = "wasm32"))]
pub const TILE_WASM: &[u8] = include_bytes!("../tile.wasm");

/// The capabilities the tile asks for (the same as `tile_caps` in `app.toml`): the `lab` domain (the wire is `iyakki_sdk_tile::lab`), the person's files (`home`, only to list folders for the Browse chooser) and the dock.
pub const TILE_CAPS: [&str; 3] = ["lab", "home", "dock"];

/// The app id the launcher, the dock and the policy know it by.
pub const ID: &str = "lab";

/// The colour of the tile: the Look's magenta (the older tile's violet), so no colour is written here.
pub fn accent(th: &Theme) -> [u8; 4] {
    th.magenta
}

pub const HINT: &str = "←→ tab · Enter write · g go · m model · o options · s save · Esc back";

/// Every key and click, one per line (the help popup).
pub const HELP: [&str; 6] = [
    "LAB tries the models you have. PICTURE makes a picture from words; VISION asks a model about a picture. Nothing is sent anywhere until you press Generate or Ask, and nothing is saved until you press Save.",
    "Picture: type what it should show, press Generate (or Enter in the box). Look adds a style phrase to the words. Model chooses which model draws; Options sets the size, the steps and the seed (leave the seed empty for a new one each time).",
    "Vision: choose where the picture comes from: a file you may read (Browse lists your folders), the camera or a picture of the clipboard (the camera and the clipboard are asked about every time), type a question or take one of the four, then Ask.",
    "A model on another computer is asked about once for this session before anything goes to it. A chat model that is not marked as a vision model may not see pictures; the server's answer decides.",
    "Stop ends the job on screen; a call already sent is not recalled and its answer is dropped. Older and Newer (or [ and ]) look through the pictures of this session; Save puts the shown one in Pictures.",
    "Compare with chooses a second model: the next Generate or Ask runs both, one after the other, and shows the two side by side. Video takes frames from a video file and puts the question to each. Reuse seed keeps the seed of the picture on show; the small pictures under it show the session's others. Copy puts the words, the answer or the log on the clipboard.",
];

// ---- action numbers (a hit region's action)
const A_GO: u32 = 1;
const A_STOP: u32 = 2;
const A_MODEL: u32 = 3;
const A_OPTIONS: u32 = 4;
const A_SAVE: u32 = 5;
const A_REFRESH: u32 = 6;
const A_OLDER: u32 = 7;
const A_NEWER: u32 = 8;
const A_SRC_FILE: u32 = 9;
const A_SRC_CAMERA: u32 = 10;
const A_SRC_SCREEN: u32 = 11;
const A_ANY_CHAT: u32 = 12;
const A_DISMISS: u32 = 13;
const A_SRC_CLIPBOARD: u32 = 14;
const A_TABS: u32 = 100;
const A_SCROLL: u32 = 120;
const A_DIALOG: u32 = 140;
const A_PROMPT: u32 = 200;
const A_NEGATIVE: u32 = 210;
const A_QUESTION: u32 = 220;
const A_STYLE: u32 = 300;
const A_QUICK: u32 = 320;
const A_FORM: u32 = 400;
/// The Browse chooser over the file form (a `PathField` uses `ACTIONS` numbers from here).
const A_PICK: u32 = 2000;

// ---- named proportions
const BOTH_SIDES: f32 = 2.0;
/// The words when the person says no to the camera, and when the computer has none (lane labcam).
const CAMERA_NOT_ALLOWED: &str = "The camera was not allowed, so no picture will be taken.";
const NO_CAMERA: &str = "This computer has no camera the Lab can use.";
const CAMERA_OFF: &str = "The camera permission is off. Turn it on in Settings, then choose Camera again.";

/// Lane labfix (owner 2026-12-17: "the screen option can be removed, it still uses local lemonade and hangs"): the Screen source is PARKED, not removed. The button is
/// hidden and the chat tools refuse it in words; the code and its tests stay behind this flag (`LabApp::set_screen_source(true)` turns it on in a test).
pub const SCREEN_SOURCE_PARKED: bool = true;
/// What the person (and the assistant) is told when the screen is asked for while the source is parked.
pub const SCREEN_PARKED_WORDS: &str = "The screen is not a picture source in the Lab for now (it is parked). Choose a file, the camera or the clipboard.";

/// The most lines of a message under the tabs, of the log and of the answer's meta lines.
const MESSAGE_LINES: usize = 3;
const LOG_LINES: usize = 6;
/// The rows of a text box before it scrolls.
const BOX_ROWS: usize = 3;
/// The picture's height in text sizes of the Large role.
const PICTURE_ROWS: f32 = 12.0;
/// The lines of caption under a picture, and the gaps around its caption and buttons, that the picture leaves room for when it takes the height of the window.
const CAPTION_LINES: f32 = 3.0;
const CHROME_GAPS: f32 = 3.0;
/// The regions the wheel can go to besides the page.
const REGION_PAGE: u8 = 1;
const REGION_PROMPT: u8 = 2;
const REGION_NEGATIVE: u8 = 3;
const REGION_QUESTION: u8 = 4;
const REGION_LOG: u8 = 5;

/// The looks the Picture tab can add to the words (the same wording as the older tile and TALES).
pub const STYLES: [(&str, &str); 5] = [
    ("watercolor", "a soft watercolor painting"),
    ("photo", "a realistic photo, 50mm lens, natural light"),
    ("cinematic", "a cinematic film still, 35mm lens, soft light"),
    ("anime", "an anime illustration, clean line art, cel shading"),
    ("pencil", "a detailed pencil sketch, graphite shading"),
];

/// Questions to start from on the Vision tab.
pub const QUICK: [(&str, &str); 4] = [
    ("Describe this picture", "Describe this picture."),
    ("Read the text", "Read all the text in this picture, exactly as written."),
    ("What is wrong with this screenshot?", "What is wrong with this screenshot? Look for errors, broken layout, missing text or anything odd."),
    ("List the objects", "List the objects you can see in this picture."),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Picture,
    Vision,
    Video,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Focus {
    None,
    Prompt,
    Negative,
    Question,
}

/// What the open dialog or form is for.
enum Modal {
    /// Pictures or questions would go to a provider on another computer the person has not agreed to yet in this session.
    Consent(Vec<(String, &'static str)>, Job),
    /// The camera or the screen is private: asked before every use.
    Private(Source),
    Models,
    Options(ModalForm),
    File(ModalForm),
    /// The second model of a comparison.
    Compare,
    /// Which of several cameras takes the still (the names the port listed).
    PickCamera(Vec<String>),
    /// Which picture of the clipboard history (the rows the port's list gave) the question is about.
    PickClipboard(Vec<String>),
    /// Frames of a video would go to a provider on another computer the person has not agreed to yet.
    VideoConsent(Vec<(String, &'static str)>, VideoJob),
}

pub struct LabApp {
    port: Box<dyn LabPort>,
    cat: Catalogue,
    has_camera: bool,
    camera_state: iyakki_ui_sdk::lab::CameraState,
    tabs: TabStrip,
    prompt: MultiLine,
    negative: MultiLine,
    question: MultiLine,
    focus: Focus,
    /// The chosen picture model and vision model (by provider and name, so a new list keeps the choice).
    pic_model: Option<(String, String)>,
    vis_model: Option<(String, String)>,
    any_chat: bool,
    width: String,
    height: String,
    steps: String,
    seed: String,
    source: Option<Source>,
    history: Vec<PictureOut>,
    shown: Option<usize>,
    answer: Option<VisionOut>,
    approved: HashSet<String>,
    busy: Option<String>,
    log: Vec<String>,
    /// The port has not been asked yet (a tile asks at its first heartbeat).
    pending: bool,
    msg: Option<(String, bool)>,
    modal: Option<Modal>,
    dlg: Option<Dialog>,
    scroll: ScrollArea,
    route: ScrollRoute,
    /// The host's clock at the last event (the seed of a picture that asked for none).
    now_ms: u64,
    /// The Screen source is on (off while it is parked: [`SCREEN_SOURCE_PARKED`]).
    screen_on: bool,
    /// The clipboard picture the assistant asked for by number (0 is the newest), used once the person has allowed the clipboard.
    clip_want: Option<usize>,
    /// The row of the clipboard picture the person picked (shown after `Picture:`).
    clip_label: Option<String>,
    /// The second model of a comparison, the job waiting for the first to end, how many jobs the pair has and its results.
    compare: Option<(String, String)>,
    queue: Vec<Job>,
    pair_total: usize,
    pair_pics: Vec<usize>,
    pair_answers: Vec<VisionOut>,
    /// The Video tab: the file, how frames are chosen (an index into the choices), the last answers, and whether a video job runs.
    video_path: String,
    every_at: usize,
    video_out: Option<VideoOut>,
    video_running: bool,
    /// How many log lines are scrolled out of sight at the end (0: the newest lines show).
    log_at: usize,
    /// The words of the running answer that have arrived so far.
    partial: Option<String>,
    /// The file form that is open is for the video, not for a picture.
    file_for_video: bool,
    /// The chooser of the Browse button of the file forms (the person's files through the port).
    pick: PathField,
}

fn boxed(base: u32, label: &str, hint: &str) -> MultiLine {
    let mut b = MultiLine::new(base, label);
    b.enter = EnterMode::Send;
    b.min_rows = BOX_ROWS;
    b.max_rows = BOX_ROWS;
    b.set_max(iyakki_ui_sdk::lab::MAX_TEXT);
    b.placeholder = hint.into();
    b
}

impl LabApp {
    /// The app over a port; the model lists are read once now.
    pub fn new(port: Box<dyn LabPort>) -> LabApp {
        let mut app = LabApp::deferred(port);
        app.load();
        app
    }

    /// The app over a port that is not asked yet: the first heartbeat asks. A WASM tile starts like this, because its door to the core opens with the first
    /// event, not while the module is being made (F-SDK-1064).
    pub fn deferred(port: Box<dyn LabPort>) -> LabApp {
        LabApp {
            port,
            cat: Catalogue::default(),
            has_camera: false,
            camera_state: iyakki_ui_sdk::lab::CameraState::NoCamera,
            tabs: TabStrip::tabs(A_TABS, &["Picture", "Vision", "Video"]).with_icons(&labicons::TAB_ICONS),
            prompt: boxed(A_PROMPT, "What the picture should show", "Describe the picture"),
            negative: boxed(A_NEGATIVE, "What it should not show", "Optional: what to leave out"),
            question: boxed(A_QUESTION, "Question about the picture", "Ask about the picture"),
            focus: Focus::None,
            pic_model: None,
            vis_model: None,
            any_chat: false,
            width: String::new(),
            height: String::new(),
            steps: String::new(),
            seed: String::new(),
            source: None,
            history: Vec::new(),
            shown: None,
            answer: None,
            approved: HashSet::new(),
            busy: None,
            log: Vec::new(),
            pending: true,
            msg: None,
            modal: None,
            dlg: None,
            scroll: ScrollArea::new(A_SCROLL),
            route: ScrollRoute::new(),
            now_ms: 0,
            compare: None,
            queue: Vec::new(),
            pair_total: 0,
            pair_pics: Vec::new(),
            pair_answers: Vec::new(),
            video_path: String::new(),
            every_at: 0,
            video_out: None,
            video_running: false,
            log_at: 0,
            partial: None,
            file_for_video: false,
            screen_on: !SCREEN_SOURCE_PARKED,
            clip_want: None,
            clip_label: None,
            pick: PathField::new(A_PICK, "Path", PickMode::File),
        }
    }

    /// Ask the port for the models, the camera and the log (once, at the start).
    fn load(&mut self) {
        self.pending = false;
        self.cat = self.port.catalogue();
        self.has_camera = self.port.has_camera();
        self.camera_state = self.port.camera_state();
        self.has_camera = self.has_camera && self.camera_state == iyakki_ui_sdk::lab::CameraState::Ready;
        self.log = self.port.log();
        self.pic_model = self.cat.pictures.first().map(|m| (m.provider.clone(), m.model.clone()));
        self.vis_model = self.default_vision(&self.cat.vision_choices(false));
        self.fill_defaults();
    }

    /// An app over an in-memory port with no models: what a host shows before it has the core.
    pub fn empty() -> LabApp {
        LabApp::new(Box::new(MemLab::empty()))
    }

    // ---- what a test reads
    pub fn tab(&self) -> Tab {
        match self.tabs.selected() {
            0 => Tab::Picture,
            1 => Tab::Vision,
            _ => Tab::Video,
        }
    }
    pub fn message(&self) -> Option<&(String, bool)> {
        self.msg.as_ref()
    }
    pub fn is_busy(&self) -> bool {
        self.busy.is_some()
    }
    pub fn pictures(&self) -> &[PictureOut] {
        &self.history
    }
    pub fn shown(&self) -> Option<usize> {
        self.shown
    }
    pub fn answer(&self) -> Option<&VisionOut> {
        self.answer.as_ref()
    }
    pub fn prompt_text(&self) -> String {
        self.prompt.text()
    }
    pub fn question_text(&self) -> String {
        self.question.text()
    }
    pub fn size_text(&self) -> String {
        format!("{}x{}", self.width, self.height)
    }
    pub fn source(&self) -> Option<&Source> {
        self.source.as_ref()
    }
    pub fn picture_model(&self) -> Option<&LabModel> {
        let (p, m) = self.pic_model.as_ref()?;
        self.cat.find_picture(p, m)
    }
    pub fn vision_model(&self) -> Option<LabModel> {
        let (p, m) = self.vis_model.as_ref()?;
        self.cat.vision_choices(true).into_iter().find(|x| &x.provider == p && &x.model == m)
    }
    pub fn asking(&self) -> bool {
        self.modal.is_some()
    }
    pub fn set_prompt(&mut self, t: &str) {
        self.prompt.set(t);
    }
    pub fn set_question(&mut self, t: &str) {
        self.question.set(t);
    }

    fn say(&mut self, m: impl Into<String>, ok: bool) {
        self.msg = Some((m.into(), ok));
    }

    /// The size and steps of the chosen picture model, when it has its own.
    fn fill_defaults(&mut self) {
        let d = self.picture_model().and_then(|m| m.defaults);
        self.width = d.and_then(|d| d.width).unwrap_or(512).to_string();
        self.height = d.and_then(|d| d.height).unwrap_or(512).to_string();
        self.steps = d.and_then(|d| d.steps).map(|s| s.to_string()).unwrap_or_default();
    }

    /// The vision model the Lab starts with: the one Settings points at (`model.vision`, else a chat model that sees) when it is in `list`, else the first of the
    /// list (servers on the network first). A pick in the Lab only changes this app's choice; it never writes a Settings model (KI-37900).
    fn default_vision(&self, list: &[LabModel]) -> Option<(String, String)> {
        let named = self.cat.vision_default.as_ref().filter(|(p, m)| list.iter().any(|x| &x.provider == p && &x.model == m)).cloned();
        named.or_else(|| list.first().map(|m| (m.provider.clone(), m.model.clone())))
    }

    fn reload_models(&mut self) {
        self.cat = self.port.catalogue();
        let keep = |list: &[LabModel], cur: &Option<(String, String)>| cur.as_ref().filter(|(p, m)| list.iter().any(|x| &x.provider == p && &x.model == m)).cloned();
        self.pic_model = keep(&self.cat.pictures, &self.pic_model).or_else(|| self.cat.pictures.first().map(|m| (m.provider.clone(), m.model.clone())));
        let vis = self.cat.vision_choices(self.any_chat);
        self.vis_model = keep(&vis, &self.vis_model).or_else(|| self.default_vision(&vis));
        self.fill_defaults();
    }

    fn set_focus(&mut self, f: Focus) {
        self.focus = f;
        self.prompt.set_focus(f == Focus::Prompt);
        self.negative.set_focus(f == Focus::Negative);
        self.question.set_focus(f == Focus::Question);
    }

    fn main_focus(&self) -> Focus {
        if self.tab() == Tab::Picture {
            Focus::Prompt
        } else {
            Focus::Question
        }
    }

    fn set_tab(&mut self, i: usize) {
        self.tabs.set_selected(i);
        self.set_focus(Focus::None);
        self.scroll.to_top();
    }

    // ---- going

    /// The providers on other computers that the person has not agreed to yet.
    fn unapproved(&self, m: &LabModel) -> Vec<(String, &'static str)> {
        if m.remote && !self.approved.contains(&m.provider) {
            vec![(m.provider.clone(), m.place)]
        } else {
            Vec::new()
        }
    }

    pub fn go(&mut self) {
        if self.busy.is_some() {
            return;
        }
        match self.tab() {
            Tab::Picture => self.go_picture(),
            Tab::Vision => self.go_vision(),
            Tab::Video => self.go_video(),
        }
    }

    fn go_picture(&mut self) {
        let prompt = clean_text(&self.prompt.text());
        if prompt.is_empty() {
            self.say("Type what the picture should show first.", false);
            self.set_focus(Focus::Prompt);
            return;
        }
        let Some(m) = self.picture_model().cloned() else {
            self.say("No picture model is available. Models are installed in Settings \u{2192} Models (Lemonade: SD-Turbo, SDXL; or a provider that draws).", false);
            return;
        };
        let w = bound_side(&self.width, 512);
        let h = bound_side(&self.height, 512);
        self.width = w.to_string();
        self.height = h.to_string();
        let seed = parse_seed(&self.seed).unwrap_or_else(|| fresh_seed(self.now_ms.max(self.history.len() as u64 + 1)));
        let neg = clean_text(&self.negative.text());
        let steps = bound_steps(&self.steps);
        let req = PictureRequest { provider: m.provider.clone(), model: m.model.clone(), prompt, negative: (m.takes_negative() && !neg.is_empty()).then_some(neg), width: w, height: h, steps: steps.filter(|_| m.takes_steps()), seed };
        self.begin_maybe_pair(Job::Picture(req), m);
    }

    fn go_vision(&mut self) {
        let question = clean_text(&self.question.text());
        let Some(source) = self.source.clone() else {
            self.say("Choose where the picture comes from first: a file, the camera or the clipboard.", false);
            return;
        };
        if question.is_empty() {
            self.say("Type a question first, or take one of the four.", false);
            self.set_focus(Focus::Question);
            return;
        }
        let Some(m) = self.vision_model() else {
            self.say("No chat model is available that can see pictures. Models are installed in Settings \u{2192} Models.", false);
            return;
        };
        match self.port.check_vision(&m.provider, &m.model) {
            Err(e) => {
                self.say(e, false);
                return;
            }
            Ok(Sees::Unknown) => self.say(format!("{} may not see pictures; the server's answer decides.", m.model), true),
            Ok(Sees::Yes) => {}
        }
        let job = Job::Vision(VisionJob { provider: m.provider.clone(), model: m.model.clone(), question, source });
        self.begin_maybe_pair(job, m);
    }

    /// Ask about a provider on another computer, or start.
    fn begin(&mut self, job: Job, m: &LabModel) {
        let need = self.unapproved(m);
        if need.is_empty() {
            self.start(job);
            return;
        }
        let names: Vec<String> = need.iter().map(|(p, place)| format!("{p} ({place})")).collect();
        let what = if matches!(job, Job::Picture(_)) { "The words you typed" } else { "The picture and your question" };
        self.dlg = Some(Dialog::ask(A_DIALOG, "Send this to another computer?", &format!("{what} will be sent to {}. Nothing is sent until you say yes; the yes is kept for this session only.", names.join(", ")), "Send", false));
        self.modal = Some(Modal::Consent(need, job));
    }

    fn start(&mut self, job: Job) {
        match self.port.start(job) {
            Ok(()) => self.busy = Some("Starting\u{2026}".into()),
            Err(e) => self.say(e, false),
        }
    }

    pub fn stop(&mut self) {
        self.queue.clear();
        self.pair_total = 0;
        self.partial = None;
        if self.busy.take().is_some() {
            self.video_running = false;
            self.port.cancel();
            self.say("Stopped. A call already sent is not recalled; its answer is dropped.", true);
        }
    }

    fn poll(&mut self) {
        if self.busy.is_none() {
            return;
        }
        if self.video_running {
            self.poll_video();
            return;
        }
        let mut failed = false;
        match self.port.poll() {
            Poll::Idle => {
                self.busy = None;
                self.partial = None;
            }
            Poll::Running(t) => {
                self.busy = Some(t);
                self.partial = self.port.partial_answer();
            }
            Poll::PictureDone(r) => {
                self.busy = None;
                self.log = self.port.log();
                match r {
                    Ok(p) => {
                        let label = format!("{} on {}", p.model, p.provider);
                        self.history.push(p);
                        let over = self.history.len().saturating_sub(iyakki_ui_sdk::lab::HISTORY_MAX_ITEMS);
                        self.history.drain(..over);
                        for i in self.pair_pics.iter_mut() {
                            *i = i.saturating_sub(over);
                        }
                        self.shown = Some(self.history.len() - 1);
                        if self.pair_total > 0 {
                            self.pair_pics.push(self.history.len() - 1);
                        }
                        self.say(format!("Done: {label}."), true);
                    }
                    Err(e) => {
                        failed = true;
                        self.say(e, false);
                    }
                }
            }
            Poll::VisionDone(r) => {
                self.busy = None;
                self.partial = None;
                self.log = self.port.log();
                match r {
                    Ok(a) => {
                        self.say(format!("Answered: {} on {}.", a.model, a.provider), true);
                        if self.pair_total > 0 {
                            self.pair_answers.push(a.clone());
                        }
                        self.answer = Some(a);
                    }
                    Err(e) => {
                        failed = true;
                        self.say(e, false);
                    }
                }
            }
        }
        self.after_poll(failed);
    }

    fn save(&mut self) {
        let Some(p) = self.shown.and_then(|i| self.history.get(i)) else {
            self.say("There is no picture to save yet.", false);
            return;
        };
        match self.port.save_picture(p.id) {
            Ok(m) => self.say(m, true),
            Err(e) => self.say(e, false),
        }
    }

    fn refresh(&mut self) {
        match self.port.refresh_models() {
            Ok(m) => {
                self.reload_models();
                self.say(m, true);
            }
            Err(e) => self.say(e, false),
        }
    }

    fn walk(&mut self, older: bool) {
        let Some(i) = self.shown else { return };
        let n = if older { i.saturating_sub(1) } else { (i + 1).min(self.history.len().saturating_sub(1)) };
        self.shown = Some(n);
    }

    // ---- choosing

    fn model_list(&self) -> Vec<LabModel> {
        if self.tab() == Tab::Picture {
            self.cat.pictures.clone()
        } else {
            self.cat.vision_choices(self.any_chat)
        }
    }

    fn open_models(&mut self) {
        let list = self.model_list();
        if list.is_empty() {
            self.say("No model to choose from. Models are installed in Settings \u{2192} Models.", false);
            return;
        }
        let labels: Vec<String> = list.iter().map(LabModel::list_label).collect();
        let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
        self.dlg = Some(Dialog::choose(A_DIALOG, if self.tab() == Tab::Picture { "Choose a picture model" } else { "Choose a vision model" }, &refs));
        self.modal = Some(Modal::Models);
    }

    fn pick_model(&mut self, n: usize) {
        let Some(m) = self.model_list().get(n).cloned() else { return };
        let one = Some((m.provider, m.model));
        if self.tab() == Tab::Picture {
            self.pic_model = one;
            self.fill_defaults();
        } else {
            self.vis_model = one;
        }
    }

    fn open_options(&mut self) {
        let m = self.picture_model().cloned();
        let f = ModalForm::new(A_FORM, "Picture options")
            .with_submit("Apply")
            .with_note("The size and the steps are asked for only when the model takes them. An empty seed makes a new one each time.")
            .number("Width", &self.width, Some(MIN_SIDE as f64), Some(MAX_SIDE as f64), "pixels")
            .number("Height", &self.height, Some(MIN_SIDE as f64), Some(MAX_SIDE as f64), "pixels")
            .text("Steps", &self.steps, &format!("{MIN_STEPS} to {MAX_STEPS}{}", if m.is_some_and(|m| m.takes_steps()) { "" } else { " (this model chooses its own)" }))
            .text("Seed", &self.seed, "a number, or empty for a new one");
        self.modal = Some(Modal::Options(f));
    }

    fn open_file(&mut self) {
        self.file_for_video = false;
        let current = match &self.source {
            Some(Source::File(p)) => p.clone(),
            _ => String::new(),
        };
        let f = ModalForm::new(A_FORM, "Picture file").with_submit("Use").with_note("A picture (PNG, JPEG, GIF, WebP or SVG) in a folder you may read, for example Pictures/photo.jpg.").path("Path", &current, "Pictures/photo.jpg").required();
        self.modal = Some(Modal::File(f));
    }

    /// The sentence for a camera that cannot be used: the permission is off, or none was found.
    fn no_camera_words(&self) -> &'static str {
        if self.camera_state == iyakki_ui_sdk::lab::CameraState::NotAllowed { CAMERA_OFF } else { NO_CAMERA }
    }

    fn choose_source(&mut self, s: Source) {
        if s == Source::Screen && !self.screen_on {
            self.say(SCREEN_PARKED_WORDS, false);
            return;
        }
        if s == Source::Clipboard {
            self.clip_label = None;
        }
        if s == Source::Camera && !self.has_camera {
            self.say(self.no_camera_words(), false);
            return;
        }
        match s {
            Source::File(_) => self.open_file(),
            Source::Camera | Source::Screen | Source::Clipboard => {
                let (what, text) = if s == Source::Clipboard {
                    ("Use the clipboard picture?", "A picture you pick from the clipboard will be sent to the model you chose when you press Ask. It is kept in memory only.")
                } else if s == Source::Camera {
                    ("Use the camera?", "One picture from the camera will be taken now and sent to the model you chose when you press Ask. It is kept in memory only.")
                } else {
                    ("Use the screen?", "A picture of the screen, as it is now, will be taken and sent to the model you chose when you press Ask. It is kept in memory only.")
                };
                self.dlg = Some(Dialog::ask(A_DIALOG, what, text, "Allow", false));
                self.modal = Some(Modal::Private(s));
            }
        }
    }

    /// The person allowed the clipboard: a port that lists its pictures shows the list (or says what to do when there is none); one that cannot list takes the newest.
    fn allow_clipboard(&mut self) {
        let Some(list) = self.port.clipboard_pictures() else {
            self.source = Some(Source::Clipboard);
            return;
        };
        if list.is_empty() {
            self.clip_want = None;
            self.say(iyakki_ui_sdk::lab::CLIPBOARD_EMPTY, false);
            return;
        }
        let rows: Vec<String> = list.iter().enumerate().map(|(i, p)| p.row(i)).collect();
        if let Some(i) = self.clip_want.take() {
            match rows.get(i) {
                Some(row) => self.use_clipboard_row(i, row.clone()),
                None => self.say(format!("The clipboard holds {} picture{}; there is no number {}.", rows.len(), if rows.len() == 1 { "" } else { "s" }, i + 1), false),
            }
            return;
        }
        let refs: Vec<&str> = rows.iter().map(String::as_str).collect();
        self.dlg = Some(Dialog::choose(A_DIALOG, "Which picture?", &refs));
        self.modal = Some(Modal::PickClipboard(rows));
    }

    fn use_clipboard_row(&mut self, i: usize, row: String) {
        self.port.use_clipboard(i);
        self.source = Some(Source::Clipboard);
        self.say(format!("{row} will be sent when you press Ask."), true);
        self.clip_label = Some(row);
    }

    /// The person allowed the camera: one camera takes the still at once; several are asked about (the names the core lists).
    fn allow_camera(&mut self) {
        let cams = self.port.cameras();
        if cams.len() > 1 {
            let refs: Vec<&str> = cams.iter().map(String::as_str).collect();
            self.dlg = Some(Dialog::choose(A_DIALOG, "Which camera?", &refs));
            self.modal = Some(Modal::PickCamera(cams));
        } else {
            self.port.use_camera("");
            self.source = Some(Source::Camera);
        }
    }

    fn add_style(&mut self, i: usize) {
        let Some((_, phrase)) = STYLES.get(i) else { return };
        let now = self.prompt.text();
        let base = now.trim_end().trim_end_matches(',').to_string();
        self.prompt.set(&if base.is_empty() { phrase.to_string() } else { format!("{base}, {phrase}") });
    }

    // ---- dialogs and forms

    fn close_modal(&mut self) {
        if matches!(self.modal, Some(Modal::Consent(..) | Modal::VideoConsent(..))) {
            self.queue.clear();
            self.pair_total = 0;
        }
        self.modal = None;
        self.dlg = None;
    }

    fn consent_yes(&mut self) {
        let Some(Modal::Consent(providers, job)) = self.modal.take() else { return };
        self.dlg = None;
        for (p, _) in providers {
            self.port.consent(&p);
            self.approved.insert(p);
        }
        self.start(job);
    }

    fn dialog_event(&mut self, ev: &UiEvent) -> Flow {
        if let UiEvent::Key(UiKey::Char('y')) = ev {
            if matches!(self.modal, Some(Modal::Consent(..))) {
                self.consent_yes();
                return Flow::Stay;
            }
            if matches!(self.modal, Some(Modal::VideoConsent(..))) {
                self.consent_video_yes();
                return Flow::Stay;
            }
        }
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
        match (r, &self.modal) {
            (DialogEvent::Answer(id), Some(Modal::Consent(..))) if id == "confirm" => self.consent_yes(),
            (DialogEvent::Answer(id), Some(Modal::VideoConsent(..))) if id == "confirm" => self.consent_video_yes(),
            (DialogEvent::Answer(id), Some(Modal::Compare)) => {
                let n = Dialog::choice_of(&id);
                self.close_modal();
                if let Some(n) = n {
                    self.pick_compare(n);
                }
            }
            (DialogEvent::Answer(id), Some(Modal::Private(_))) if id == "confirm" => {
                self.dlg = None;
                if let Some(Modal::Private(s)) = self.modal.take() {
                    if s == Source::Camera {
                        self.allow_camera();
                    } else if s == Source::Clipboard {
                        self.allow_clipboard();
                    } else {
                        self.source = Some(s);
                    }
                }
            }
            (DialogEvent::Answer(id), Some(Modal::PickCamera(_))) => {
                let n = Dialog::choice_of(&id);
                if let Some(Modal::PickCamera(list)) = self.modal.take() {
                    self.dlg = None;
                    match n.and_then(|n| list.get(n)) {
                        Some(name) => {
                            self.port.use_camera(name);
                            self.source = Some(Source::Camera);
                            self.say(format!("The still will be taken with {name} when you press Ask."), true);
                        }
                        None => self.say(CAMERA_NOT_ALLOWED, false),
                    }
                }
            }
            (DialogEvent::Answer(id), Some(Modal::PickClipboard(_))) => {
                let n = Dialog::choice_of(&id);
                if let Some(Modal::PickClipboard(rows)) = self.modal.take() {
                    self.dlg = None;
                    if let Some((i, row)) = n.and_then(|n| rows.get(n).map(|r| (n, r.clone()))) {
                        self.use_clipboard_row(i, row);
                    }
                }
            }
            (DialogEvent::Answer(_) | DialogEvent::Cancel, Some(Modal::Private(Source::Camera) | Modal::PickCamera(_))) => {
                self.close_modal();
                self.say(CAMERA_NOT_ALLOWED, false);
            }
            (DialogEvent::Answer(id), Some(Modal::Models)) => {
                let n = Dialog::choice_of(&id);
                self.close_modal();
                if let Some(n) = n {
                    self.pick_model(n);
                }
            }
            (DialogEvent::Answer(_) | DialogEvent::Cancel, _) => self.close_modal(),
            _ => {}
        }
        Flow::Stay
    }

    /// Turn the parked Screen source on or off (a test of the kept code; the shell never calls it).
    pub fn set_screen_source(&mut self, on: bool) {
        self.screen_on = on;
    }

    /// Is the file chooser (Browse) open over a file form?
    pub fn chooser_open(&self) -> bool {
        self.pick.is_open()
    }

    /// Browse was pressed in a file form: open the chooser over the person's files, starting where the path in the form is. A host without a file browser says so
    /// in words under the field and the path stays typed.
    fn browse(&mut self) {
        let Some(Modal::File(f)) = self.modal.as_mut() else { return };
        let now = f.value(0);
        if self.port.files().is_none() {
            f.set_error(Some("Browsing files is not available here: type the path."));
            return;
        }
        f.set_error(None);
        self.pick.set_value(&now);
        if let Some(files) = self.port.files() {
            self.pick.open(files);
        }
    }

    /// Everything goes to the chooser while it is open; a path it chooses goes into the form's field.
    fn pick_event(&mut self, ev: &UiEvent) {
        let Some(files) = self.port.files() else { return };
        let r = match ev {
            UiEvent::Action(a) if self.pick.owns(*a) => self.pick.action(*a, files),
            UiEvent::Key(k) if self.pick.wants_keys() => self.pick.key(*k, files),
            UiEvent::Text(t) => {
                self.pick.text(t);
                PathEvent::None
            }
            UiEvent::Wheel(n) => {
                self.pick.wheel(*n);
                PathEvent::None
            }
            UiEvent::Gesture(g) => {
                self.pick.gesture(g);
                PathEvent::None
            }
            _ => PathEvent::None,
        };
        if let (PathEvent::Changed(v), Some(Modal::File(f))) = (r, self.modal.as_mut()) {
            f.set_value(0, &v);
        }
    }

    fn form_event(&mut self, ev: &UiEvent) {
        if self.pick.is_open() {
            self.pick_event(ev);
            return;
        }
        let r = match self.modal.as_mut() {
            Some(Modal::Options(f) | Modal::File(f)) => match ev {
                UiEvent::Action(a) if f.owns(*a) => f.action(*a),
                UiEvent::Key(k) => f.key(*k),
                UiEvent::KeyMod(k, m) => f.key_mod(*k, m.shift),
                UiEvent::Text(t) => f.text_in(t),
                UiEvent::Wheel(n) => {
                    f.wheel(*n);
                    FormEvent::None
                }
                _ => FormEvent::None,
            },
            _ => return,
        };
        match r {
            FormEvent::Cancel => self.modal = None,
            FormEvent::Browse(_) => self.browse(),
            FormEvent::Submit => match self.modal.take() {
                Some(Modal::Options(f)) => self.apply_options(&f),
                Some(Modal::File(f)) => {
                    let p = f.value(0);
                    if std::mem::take(&mut self.file_for_video) {
                        self.video_path = p.trim().to_string();
                    } else {
                        self.source = Some(Source::File(p.trim().to_string()));
                    }
                }
                other => self.modal = other,
            },
            _ => {}
        }
    }

    fn apply_options(&mut self, f: &ModalForm) {
        self.width = bound_side(&f.value(0), 512).to_string();
        self.height = bound_side(&f.value(1), 512).to_string();
        let steps = f.value(2);
        self.steps = if steps.trim().is_empty() { String::new() } else { bound_steps(&steps).map(|s| s.to_string()).unwrap_or_default() };
        self.seed = parse_seed(&f.value(3)).map(|s| s.to_string()).unwrap_or_default();
    }

    // ---- events

    fn box_for(&mut self, a: u32) -> Option<(&mut MultiLine, Focus)> {
        if self.prompt.owns(a) {
            Some((&mut self.prompt, Focus::Prompt))
        } else if self.negative.owns(a) {
            Some((&mut self.negative, Focus::Negative))
        } else if self.question.owns(a) {
            Some((&mut self.question, Focus::Question))
        } else {
            None
        }
    }

    fn focused_box(&mut self) -> Option<&mut MultiLine> {
        match self.focus {
            Focus::Prompt => Some(&mut self.prompt),
            Focus::Negative => Some(&mut self.negative),
            Focus::Question => Some(&mut self.question),
            Focus::None => None,
        }
    }

    fn after_box(&mut self, o: Outcome) {
        if let Outcome::Submit(_) = o {
            self.go();
        }
    }

    fn key(&mut self, k: UiKey, m: Mods) -> Flow {
        if let UiKey::Esc = k {
            if self.busy.is_some() {
                self.stop();
            } else if self.focus != Focus::None {
                self.set_focus(Focus::None);
            } else {
                return Flow::Back;
            }
            return Flow::Stay;
        }
        if m.ctrl && matches!(k, UiKey::Enter) {
            self.go();
            return Flow::Stay;
        }
        if let UiKey::Tab = k {
            let next = match (self.tab(), self.focus) {
                (Tab::Picture, Focus::Prompt) if self.picture_model().is_some_and(|m| m.takes_negative()) => Focus::Negative,
                (Tab::Picture, Focus::Prompt | Focus::Negative) => Focus::None,
                (Tab::Picture, _) => Focus::Prompt,
                (Tab::Vision | Tab::Video, Focus::Question) => Focus::None,
                (Tab::Vision | Tab::Video, _) => Focus::Question,
            };
            self.set_focus(next);
            return Flow::Stay;
        }
        if self.focus != Focus::None {
            let o = self.focused_box().map_or(Outcome::Ignored, |b| b.key_mod(k, m));
            self.after_box(o);
            return Flow::Stay;
        }
        match k {
            UiKey::Left | UiKey::Right => {
                self.tabs.key(k);
                if let Some(i) = self.tabs.take_changed() {
                    self.set_tab(i);
                }
            }
            UiKey::Enter | UiKey::Char('e') => self.set_focus(self.main_focus()),
            UiKey::Char('g') => self.go(),
            UiKey::Char('m') => self.open_models(),
            UiKey::Char('o') if self.tab() == Tab::Picture => self.open_options(),
            UiKey::Char('s') if self.tab() == Tab::Picture => self.save(),
            UiKey::Char('r') => self.refresh(),
            UiKey::Char('[') => self.walk(true),
            UiKey::Char(']') => self.walk(false),
            _ => {
                self.scroll.key(k);
            }
        }
        Flow::Stay
    }

    fn scroll_event(&mut self, ev: &UiEvent) {
        let target = |s: &mut LabApp, t: Option<u8>, f: &mut dyn FnMut(&mut MultiLine) -> bool| -> bool {
            match t {
                Some(REGION_PROMPT) => f(&mut s.prompt),
                Some(REGION_NEGATIVE) => f(&mut s.negative),
                Some(REGION_QUESTION) => f(&mut s.question),
                _ => false,
            }
        };
        match ev {
            UiEvent::Wheel(n) if self.route.wheel_target() == Some(REGION_LOG) => {
                // positive is towards the start: earlier lines
                self.log_at = (self.log_at as i64 + *n as i64).clamp(0, self.log.len() as i64) as usize;
            }
            UiEvent::Wheel(n) => {
                let t = self.route.wheel_target();
                let n = *n;
                if !target(self, t, &mut |b| b.wheel(n)) {
                    self.scroll.wheel(n);
                }
            }
            UiEvent::Gesture(g) => {
                let t = self.route.gesture_target(g);
                if !target(self, t, &mut |b| b.gesture(g)) {
                    self.scroll.gesture(g);
                }
            }
            UiEvent::Pointer(p) => {
                self.scroll.pointer(p);
            }
            _ => {}
        }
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

impl LabApp {
    fn model_line(&self, label: &str, m: Option<&LabModel>) -> String {
        match m {
            Some(m) => m.runs_on(),
            None => format!("{label}: none available"),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_box(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, y: f32, w: f32, which: Focus, origin: (f32, f32)) -> f32 {
        let (b, region) = match which {
            Focus::Prompt => (&mut self.prompt, REGION_PROMPT),
            Focus::Negative => (&mut self.negative, REGION_NEGATIVE),
            _ => (&mut self.question, REGION_QUESTION),
        };
        let h = b.height(c, m, w);
        let r = b.draw(c, th, m, Rect::new(0.0, y, w, h));
        if b.line_count() > BOX_ROWS {
            self.route.region(region, Rect::new(origin.0 + r.x, origin.1 + r.y, r.w, r.h));
        }
        y + h + m.gap(Space::Md)
    }

    /// The log in a box of `LOG_LINES` lines: the wheel and the two buttons move it, the newest lines show first.
    fn draw_log(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, y: f32, w: f32, origin: (f32, f32)) -> f32 {
        let mut y = y;
        let cap = m.size(TypeRole::Label);
        let n = self.log.len();
        self.log_at = self.log_at.min(n.saturating_sub(LOG_LINES));
        let end = n - self.log_at;
        let start = end.saturating_sub(LOG_LINES);
        let title = if n > LOG_LINES { format!("Log, lines {}-{} of {n}", start + 1, end) } else { "Log".to_string() };
        c.text(0.0, y, cap, th.muted, &title, TextStyle::Bold);
        c.hit(Rect::new(0.0, y, w, m.leading(cap)), Hit::new(0, "Log", Role::Text));
        y += m.leading(cap) + m.gap(Space::Xs);
        if self.log.is_empty() {
            return para(c, m, 0.0, y, w, TypeRole::Small, th.dim, TextStyle::Regular, "No call has been made yet. Every picture and question is written here with its time and what came of it.", MESSAGE_LINES);
        }
        let top = y;
        for l in &self.log[start..end] {
            y = para(c, m, 0.0, y, w, TypeRole::Small, th.muted, TextStyle::Regular, l, MESSAGE_LINES);
        }
        if n > LOG_LINES {
            self.route.region(REGION_LOG, Rect::new(origin.0, origin.1 + top, w, (y - top).max(1.0)));
        }
        self.log_buttons(c, th, m, y, w)
    }

    /// One tab as a split view: the controls in the left 30%, the result in the right 70% (stacked, controls first, on a narrow window).
    fn draw_split(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, tab: Tab, view: &iyakki_ui_sdk::scrollarea::View, origin: (f32, f32)) -> f32 {
        let gap = m.gap(Space::Md);
        let layout = split_view(Rect::new(0.0, 0.0, view.w, view.h), gap, 0.0);
        let cw = if layout.stacked { view.w } else { layout.controls.w };
        let controls_h = match tab {
            Tab::Picture => self.draw_picture_controls(c, th, m, cw, origin),
            Tab::Vision => self.draw_vision_controls(c, th, m, cw, origin),
            Tab::Video => self.draw_video_controls(c, th, m, cw, origin),
        };
        let (dx, dy, mw, room) = if layout.stacked { (0.0, controls_h, view.w, None) } else { (layout.media.x, 0.0, layout.media.w, Some(view.h)) };
        let mut oc = OffsetCanvas { inner: c, dx, dy, w: mw, h: view.h };
        let media_h = match tab {
            Tab::Picture => self.draw_picture_media(&mut oc, th, m, mw, room),
            Tab::Vision => self.draw_vision_media(&mut oc, th, m, mw),
            Tab::Video => self.draw_video_media(&mut oc, th, m, mw),
        };
        // the log belongs to the controls: under them side by side, at the very end when stacked
        if layout.stacked {
            self.draw_log(c, th, m, controls_h + media_h, view.w, origin)
        } else {
            self.draw_log(c, th, m, controls_h, cw, origin).max(media_h)
        }
    }

    fn draw_picture_controls(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, w: f32, origin: (f32, f32)) -> f32 {
        let gap = m.gap(Space::Md);
        let mut y = 0.0;
        let model = self.picture_model().cloned();
        let name = model.as_ref().map_or("No model".to_string(), |x| x.short_name());
        y = para(c, m, 0.0, y, w, TypeRole::Small, th.muted, TextStyle::Regular, &self.model_line("Model", model.as_ref()), 2) + m.gap(Space::Xs);
        y = self.draw_box(c, th, m, y, w, Focus::Prompt, origin);
        if model.as_ref().is_some_and(|x| x.takes_negative()) {
            y = self.draw_box(c, th, m, y, w, Focus::Negative, origin);
        }
        // the looks
        let looks: Vec<ButtonSpec> = STYLES.iter().enumerate().map(|(i, (n, _))| ButtonSpec::new(n, A_STYLE + i as u32, false)).collect();
        y = widgets::button_flow(c, th, m, Rect::new(0.0, y, w, 0.0), &looks).bottom + gap;
        // the actions
        let busy = self.busy.is_some();
        let has = self.shown.is_some();
        let opt = format!("Options: {}x{}", self.width, self.height);
        let model_label = format!("Model: {name}");
        let specs = [
            ButtonSpec { key_hint: Some("g"), enabled: !busy && model.is_some(), ..ButtonSpec::new("Generate", A_GO, true) },
            ButtonSpec { key_hint: Some("Esc"), enabled: busy, ..ButtonSpec::new("Stop", A_STOP, false) },
            ButtonSpec { key_hint: Some("m"), enabled: model.is_some(), ..ButtonSpec::new(&model_label, A_MODEL, false) },
            ButtonSpec { key_hint: Some("o"), ..ButtonSpec::new(&opt, A_OPTIONS, false) },
            ButtonSpec { key_hint: Some("s"), enabled: has, ..ButtonSpec::new("Save picture", A_SAVE, false) },
            ButtonSpec { key_hint: Some("r"), ..ButtonSpec::new("Read model lists", A_REFRESH, false) },
        ];
        y = widgets::button_flow(c, th, m, Rect::new(0.0, y, w, 0.0), &specs.map(labicons::wear)).bottom + gap;
        if let Some(t) = &self.busy {
            y = para(c, m, 0.0, y, w, TypeRole::Body, th.accent, TextStyle::Bold, t, MESSAGE_LINES) + gap;
        }
        if model.is_none() {
            y = para(c, m, 0.0, y, w, TypeRole::Body, th.muted, TextStyle::Regular, "No picture model is available. Models are installed in Settings \u{2192} Models (Lemonade: SD-Turbo, SDXL; or a provider that draws).", MESSAGE_LINES + 1) + gap;
        }
        self.draw_picture_compare(c, th, m, y, w)
    }

    /// The result side of the Picture tab: the picture at its own proportions, what made it, Older and Newer, the two side by side and the strip of the session.
    /// With `room` (the height of the window, side by side) the picture takes what the window leaves; without it (stacked) a fixed number of rows.
    fn draw_picture_media(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, w: f32, room: Option<f32>) -> f32 {
        let gap = m.gap(Space::Md);
        let mut y = 0.0;
        let rows_h = m.leading(m.size(TypeRole::Large)) * PICTURE_ROWS;
        let chrome = m.control_h() + m.leading(m.size(TypeRole::Small)) * CAPTION_LINES + gap * CHROME_GAPS;
        let pic_h = room.map_or(rows_h, |r| (r - chrome).max(rows_h));
        // the picture
        if let Some(i) = self.shown {
            if let Some(p) = self.history.get(i) {
                // side by side the box is as big as the window allows but no taller than the picture needs; stacked it is a fixed number of rows
                let h = if room.is_some() { pic_h.min(w * p.view.height as f32 / p.view.width.max(1) as f32) } else { pic_h };
                let r = contain(Rect::new(0.0, y, w, h), p.view.width, p.view.height);
                c.image(r, &p.view);
                c.hit(r, Hit::new(0, format!("Picture {} of {}: {}", i + 1, self.history.len(), p.prompt), Role::Image));
                y += h + m.gap(Space::Xs);
                let line = format!("{} on {} · {}x{} · seed {} · {}", p.model, p.provider, p.size.0, p.size.1, p.seed, iyakki_ui_sdk::lab::ms_text(p.ms));
                y = para(c, m, 0.0, y, w, TypeRole::Small, th.muted, TextStyle::Regular, &line, 2);
                if p.remote {
                    y = para(c, m, 0.0, y, w, TypeRole::Small, th.muted, TextStyle::Regular, "Made on another computer.", 1);
                }
                let walk = [
                    ButtonSpec { key_hint: Some("["), enabled: i > 0, ..ButtonSpec::new("Older", A_OLDER, false) },
                    ButtonSpec { key_hint: Some("]"), enabled: i + 1 < self.history.len(), ..ButtonSpec::new("Newer", A_NEWER, false) },
                ];
                y = widgets::button_flow(c, th, m, Rect::new(0.0, y + m.gap(Space::Xs), w, 0.0), &walk.map(labicons::wear)).bottom + gap;
            }
        } else if self.busy.is_none() {
            y = para(c, m, 0.0, y, w, TypeRole::Body, th.muted, TextStyle::Regular, "The picture will be here. Describe it above and press Generate.", MESSAGE_LINES) + gap;
        }
        self.draw_picture_gallery(c, th, m, y, w)
    }

    fn draw_vision_controls(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, w: f32, origin: (f32, f32)) -> f32 {
        let gap = m.gap(Space::Md);
        let mut y = 0.0;
        let model = self.vision_model();
        let name = model.as_ref().map_or("No model".to_string(), |x| x.short_name());
        // the picture to ask about
        let from = match (&self.source, &self.clip_label) {
            (Some(Source::Clipboard), Some(row)) => format!("the clipboard, {row}"),
            (Some(s), _) => s.label(),
            (None, _) => "none yet".to_string(),
        };
        y = para(c, m, 0.0, y, w, TypeRole::Body, th.text, TextStyle::Regular, &format!("Picture: {from}"), 2) + m.gap(Space::Xs);
        let mut srcs = vec![ButtonSpec::new("From a file", A_SRC_FILE, false), ButtonSpec::new("Camera", A_SRC_CAMERA, false)];
        if self.screen_on {
            srcs.push(ButtonSpec::new("Screen", A_SRC_SCREEN, false));
        }
        srcs.push(ButtonSpec::new("Clipboard", A_SRC_CLIPBOARD, false));
        y = widgets::button_flow(c, th, m, Rect::new(0.0, y, w, 0.0), &srcs.into_iter().map(labicons::wear).collect::<Vec<_>>()).bottom + gap;
        y = self.draw_box(c, th, m, y, w, Focus::Question, origin);
        let quick: Vec<ButtonSpec> = QUICK.iter().enumerate().map(|(i, (n, _))| ButtonSpec::new(n, A_QUICK + i as u32, false)).collect();
        y = widgets::button_flow(c, th, m, Rect::new(0.0, y, w, 0.0), &quick).bottom + gap;
        let busy = self.busy.is_some();
        let model_label = format!("Model: {name}");
        let specs = [
            ButtonSpec { key_hint: Some("g"), enabled: !busy && model.is_some(), ..ButtonSpec::new("Ask", A_GO, true) },
            ButtonSpec { key_hint: Some("Esc"), enabled: busy, ..ButtonSpec::new("Stop", A_STOP, false) },
            ButtonSpec { key_hint: Some("m"), enabled: model.is_some(), ..ButtonSpec::new(&model_label, A_MODEL, false) },
            ButtonSpec::new(if self.any_chat { "Any chat model: on" } else { "Any chat model: off" }, A_ANY_CHAT, false),
            ButtonSpec { key_hint: Some("r"), ..ButtonSpec::new("Read model lists", A_REFRESH, false) },
        ];
        y = widgets::button_flow(c, th, m, Rect::new(0.0, y, w, 0.0), &specs.map(labicons::wear)).bottom + gap;
        y = para(c, m, 0.0, y, w, TypeRole::Small, th.muted, TextStyle::Regular, &self.model_line("Model", model.as_ref()), 2) + m.gap(Space::Xs);
        if let Some(t) = &self.busy {
            y = para(c, m, 0.0, y, w, TypeRole::Body, th.accent, TextStyle::Bold, t, MESSAGE_LINES) + gap;
        }
        if model.is_none() {
            y = para(c, m, 0.0, y, w, TypeRole::Body, th.muted, TextStyle::Regular, "No chat model is available that can see pictures. Models are installed in Settings \u{2192} Models.", MESSAGE_LINES) + gap;
        }
        self.draw_vision_compare(c, th, m, y, w)
    }

    /// The result side of the Vision tab: the answer as it streams or when it is done, and the two answers side by side.
    fn draw_vision_media(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, w: f32) -> f32 {
        let gap = m.gap(Space::Md);
        let mut y = 0.0;
        if let (Some(t), true) = (&self.partial, self.busy.is_some()) {
            let head = m.size(TypeRole::Label);
            c.text(0.0, y, head, th.muted, "Answer so far", TextStyle::Bold);
            c.hit(Rect::new(0.0, y, w, m.leading(head)), Hit::new(0, "Answer so far", Role::Text));
            y = para(c, m, 0.0, y + m.leading(head) + m.gap(Space::Xs), w, TypeRole::Body, th.text, TextStyle::Regular, t, 12) + gap;
        } else if let Some(a) = &self.answer {
            let head = m.size(TypeRole::Label);
            c.text(0.0, y, head, th.muted, "Answer", TextStyle::Bold);
            c.hit(Rect::new(0.0, y, w, m.leading(head)), Hit::new(0, "Answer", Role::Text));
            y += m.leading(head) + m.gap(Space::Xs);
            let body = m.size(TypeRole::Body);
            let top = y;
            for l in wrap(c, body, TextStyle::Regular, &a.text, w) {
                c.text(0.0, y, body, th.text, &l, TextStyle::Regular);
                y += m.leading(body);
            }
            c.hit(Rect::new(0.0, top, w, (y - top).max(m.min_target())), Hit::new(0, "Answer text", Role::Text).with_value(a.text.clone()));
            let tokens = a.tokens.map_or(String::new(), |(i, o)| format!(" · {i} tokens in, {o} out"));
            y = para(c, m, 0.0, y + m.gap(Space::Xs), w, TypeRole::Small, th.muted, TextStyle::Regular, &format!("{} on {} · {}{tokens}", a.model, a.provider, iyakki_ui_sdk::lab::ms_text(a.ms)), 2);
            y = para(c, m, 0.0, y, w, TypeRole::Small, th.muted, TextStyle::Regular, &a.sent, 2) + gap;
        } else if self.busy.is_none() {
            y = para(c, m, 0.0, y, w, TypeRole::Body, th.muted, TextStyle::Regular, "The answer will be here. Choose a picture, type a question and press Ask.", MESSAGE_LINES) + gap;
        }
        self.draw_vision_pair(c, th, m, y, w)
    }
}

/// The most characters of an answer a status call repeats.
const STATUS_ANSWER_CHARS: usize = 600;

/// The tools of the app for the person's assistant: the status, the model lists and the session log are free; making a picture, asking about one, choosing a
/// model, the options, saving, stopping and reading the model lists again ask every time. Each one calls the function the screen calls, so the person is still
/// asked first about a provider on another computer and about the camera and the screen (those two are never granted through a tool).
pub fn tool_specs() -> Vec<ToolSpec> {
    let none = r#"{"type":"object","properties":{}}"#;
    let mut v = vec![
        ToolSpec::new("lab_status", "Say what the Lab shows: the tab, the models chosen, the words, the size, the source of the picture, the job, the last message and the last answer", none, false),
        ToolSpec::new("lab_models", "List the picture models and the models that can see pictures, as the choosing lists show them", none, false),
        ToolSpec::new("lab_log", "Show the session's log of calls the Lab made", none, false),
        ToolSpec::new(
            "lab_picture_make",
            "Make a picture from words with the chosen picture model (a model on another computer asks the person first)",
            r#"{"type":"object","properties":{"prompt":{"type":"string"},"negative":{"type":"string","description":"what to leave out, optional"}},"required":["prompt"]}"#,
            true,
        ),
        ToolSpec::new(
            "lab_picture_ask",
            "Ask the chosen vision model about a picture: a file path the person may read, or `camera` or `clipboard` (`clipboard:2` is the second picture of the clipboard list; the person is asked to allow those every time)",
            r#"{"type":"object","properties":{"question":{"type":"string"},"source":{"type":"string","description":"a file path, camera or clipboard (clipboard:N picks the Nth picture of the list, 1 is the newest)"}},"required":["question","source"]}"#,
            true,
        ),
        ToolSpec::new(
            "lab_model_set",
            "Choose the model for pictures or for vision by a part of its name; for vision, `any_chat` also offers chat models that may not see pictures",
            r#"{"type":"object","properties":{"kind":{"type":"string","description":"picture or vision"},"model":{"type":"string"},"any_chat":{"type":"boolean"}},"required":["kind","model"]}"#,
            true,
        ),
        ToolSpec::new(
            "lab_options_set",
            "Set the picture options: width and height in pixels, steps, and a seed (an empty seed makes a new one each time)",
            r#"{"type":"object","properties":{"width":{"type":"integer"},"height":{"type":"integer"},"steps":{"type":"integer"},"seed":{"type":"string"}}}"#,
            true,
        ),
        ToolSpec::new("lab_save", "Save the picture on show in the person's Pictures folder", none, true),
        ToolSpec::new("lab_stop", "Stop the job that runs now", none, true),
        ToolSpec::new("lab_models_refresh", "Ask the providers for their model lists again", none, true),
    ];
    v.extend(more::tools_more());
    v
}

impl LabApp {
    /// What a job start left: the person is being asked, the job runs, or the reason it did not.
    fn started_answer(&mut self, what: &str) -> Result<String, String> {
        if self.modal.is_some() {
            return Ok(format!("{what}: the person is asked first (a yes is needed on the screen); nothing is sent before it."));
        }
        if self.busy.is_some() {
            return Ok(format!("{what}: started. lab_status shows how it goes."));
        }
        match &self.msg {
            Some((e, false)) => Err(e.clone()),
            _ => Err(format!("{what}: nothing was started.")),
        }
    }

    /// Run one of the app's tools (what the person's assistant asked); the answer is a sentence.
    pub fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        let args = Args::parse(args_json)?;
        match tool {
            "lab_status" => {
                let pic = self.picture_model().map_or("none".to_string(), LabModel::label);
                let vis = self.vision_model().map_or("none".to_string(), |m| m.label());
                let source = self.source.as_ref().map_or("none".to_string(), Source::label);
                let job = self.busy.clone().unwrap_or_else(|| "none".into());
                let msg = self.msg.as_ref().map_or("none".to_string(), |(t, _)| t.clone());
                let answer = self.answer.as_ref().map_or("none".to_string(), |a| a.text.chars().take(STATUS_ANSWER_CHARS).collect());
                let shown = self.shown.map_or("none".to_string(), |i| format!("{} of {}", i + 1, self.history.len()));
                Ok(format!(
                    "Tab {}. Picture model: {pic}. Vision model: {vis}. Words: \"{}\". Question: \"{}\". Size {}x{}, steps {}, seed {}. Source: {source}. Job: {job}. Picture on show: {shown}. Last message: {msg}. Last answer: {answer}.",
                    if self.tab() == Tab::Picture { "Picture" } else { "Vision" },
                    self.prompt.text(),
                    self.question.text(),
                    self.width,
                    self.height,
                    if self.steps.is_empty() { "the model's own" } else { &self.steps },
                    if self.seed.is_empty() { "new each time" } else { &self.seed },
                ))
            }
            "lab_models" => {
                let line = |l: Vec<LabModel>| if l.is_empty() { "none".to_string() } else { l.iter().map(LabModel::label).collect::<Vec<_>>().join("; ") };
                Ok(format!("Picture models: {}. Vision models: {}.", line(self.cat.pictures.clone()), line(self.cat.vision_choices(self.any_chat))))
            }
            "lab_log" => {
                self.log = self.port.log();
                if self.log.is_empty() {
                    Ok("The session's log is empty.".into())
                } else {
                    Ok(self.log.join("\n"))
                }
            }
            "lab_picture_make" => {
                if self.busy.is_some() {
                    return Err("A job runs now; wait for it or stop it.".into());
                }
                let prompt = args.str("prompt").ok_or("the words of the picture are needed")?.to_string();
                self.set_tab(0);
                self.prompt.set(&prompt);
                self.negative.set(args.str("negative").unwrap_or(""));
                self.msg = None;
                self.go();
                self.started_answer("Picture")
            }
            "lab_picture_ask" => {
                if self.busy.is_some() {
                    return Err("A job runs now; wait for it or stop it.".into());
                }
                let question = args.str("question").ok_or("a question is needed")?.to_string();
                let src = args.str("source").map(str::trim).filter(|s| !s.is_empty()).ok_or("a source is needed: a file path, camera or clipboard")?.to_string();
                self.set_tab(1);
                self.question.set(&question);
                self.msg = None;
                let clip = more::clip_arg(&src)?;
                let kind = if clip.is_some() { "clipboard".to_string() } else { src.to_lowercase() };
                match kind.as_str() {
                    "camera" | "screen" | "clipboard" => {
                        let s = match kind.as_str() {
                            "camera" => Source::Camera,
                            "screen" => Source::Screen,
                            _ => Source::Clipboard,
                        };
                        if s == Source::Screen && !self.screen_on {
                            return Err(SCREEN_PARKED_WORDS.into());
                        }
                        if let Some(Some(i)) = clip {
                            self.clip_want = Some(i);
                        }
                        if self.source.as_ref() != Some(&s) || matches!(clip, Some(Some(_))) {
                            if s == Source::Camera && !self.has_camera {
                                return Err(self.no_camera_words().into());
                            }
                            self.choose_source(s);
                            return Ok("The person is asked to allow it on the screen; then ask again.".into());
                        }
                    }
                    _ => self.source = Some(Source::File(src)),
                }
                self.go();
                self.started_answer("Question")
            }
            "lab_model_set" => {
                let kind = args.str("kind").map(|k| k.trim().to_lowercase()).unwrap_or_default();
                let want = args.str("model").map(|m| m.trim().to_lowercase()).filter(|m| !m.is_empty()).ok_or("a model name is needed")?;
                let picture = match kind.as_str() {
                    "picture" => true,
                    "vision" => false,
                    _ => return Err("the kind is picture or vision".into()),
                };
                if !picture {
                    if let Some(on) = args.bool("any_chat") {
                        self.any_chat = on;
                    }
                }
                let list = if picture { self.cat.pictures.clone() } else { self.cat.vision_choices(self.any_chat) };
                let m = list.iter().find(|m| m.model.to_lowercase() == want).or_else(|| list.iter().find(|m| m.label().to_lowercase().contains(&want))).cloned();
                let Some(m) = m else {
                    let names: Vec<String> = list.iter().map(LabModel::label).collect();
                    return Err(format!("no {kind} model matches `{want}`; the list: {}", if names.is_empty() { "empty".to_string() } else { names.join("; ") }));
                };
                let label = m.label();
                if picture {
                    self.pic_model = Some((m.provider, m.model));
                    self.fill_defaults();
                } else {
                    self.vis_model = Some((m.provider, m.model));
                }
                Ok(format!("The {kind} model is {label}."))
            }
            "lab_options_set" => {
                let mut f = (self.width.clone(), self.height.clone(), self.steps.clone(), self.seed.clone());
                if let Some(w) = args.uint("width") {
                    f.0 = w.to_string();
                }
                if let Some(h) = args.uint("height") {
                    f.1 = h.to_string();
                }
                if let Some(s) = args.uint("steps") {
                    f.2 = s.to_string();
                }
                if let Some(s) = args.str("seed") {
                    f.3 = s.to_string();
                }
                let form = ModalForm::new(A_FORM, "Picture options").number("Width", &f.0, None, None, "").number("Height", &f.1, None, None, "").text("Steps", &f.2, "").text("Seed", &f.3, "");
                self.apply_options(&form);
                Ok(format!("The picture is {}x{}, steps {}, seed {}.", self.width, self.height, if self.steps.is_empty() { "the model's own" } else { &self.steps }, if self.seed.is_empty() { "new each time" } else { &self.seed }))
            }
            "lab_save" => {
                self.msg = None;
                self.save();
                match &self.msg {
                    Some((t, true)) => Ok(t.clone()),
                    Some((e, false)) => Err(e.clone()),
                    None => Err("Nothing was saved.".into()),
                }
            }
            "lab_stop" => {
                if self.busy.is_none() {
                    return Err("No job runs now.".into());
                }
                self.stop();
                Ok("The job was stopped.".into())
            }
            "lab_models_refresh" => {
                self.msg = None;
                self.refresh();
                match &self.msg {
                    Some((t, true)) => Ok(t.clone()),
                    Some((e, false)) => Err(e.clone()),
                    None => Err("Nothing was read.".into()),
                }
            }
            other => self.run_tool_more(other, &args),
        }
    }
}

impl UiApp for LabApp {
    fn tool_specs(&self) -> Vec<iyakki_ui_sdk::assistant::ToolSpec> {
        tool_specs()
    }
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        LabApp::run_tool(self, tool, args_json)
    }
    fn id(&self) -> &'static str {
        ID
    }

    fn title(&self) -> String {
        "Lab".into()
    }

    fn hint(&self) -> String {
        HINT.into()
    }

    fn help(&self) -> Vec<String> {
        HELP.iter().map(|s| s.to_string()).collect()
    }

    /// F-SDK-7495: F6 and Ctrl+Tab walk the buttons (the plain Tab belongs to the field or the page here).
    fn wants_walk_keys(&self) -> bool {
        true
    }

    fn wants_keyboard(&self) -> bool {
        (self.focus != Focus::None && self.dlg.is_none()) || matches!(self.modal, Some(Modal::Options(_) | Modal::File(_)))
    }

    fn wants_all_keys(&self) -> bool {
        true
    }

    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        self.route.track(ev, cx.hover.at);
        self.now_ms = cx.now_ms;
        if matches!(ev, UiEvent::Tick) {
            if self.pending {
                self.load();
            }
            self.poll();
            if let Some(b) = self.focused_box() {
                b.event(ev);
            }
            return Flow::Stay;
        }
        if self.dlg.is_some() {
            return self.dialog_event(ev);
        }
        if matches!(self.modal, Some(Modal::Options(_) | Modal::File(_))) {
            self.form_event(ev);
            return Flow::Stay;
        }
        match ev {
            UiEvent::Key(k) => return self.key(*k, Mods::NONE),
            UiEvent::KeyMod(k, m) => return self.key(*k, *m),
            UiEvent::Text(t) => {
                if self.focus == Focus::None {
                    self.set_focus(self.main_focus());
                }
                if let Some(b) = self.focused_box() {
                    b.insert(t);
                }
            }
            UiEvent::Action(a) if self.extras_action(*a) => {}
            UiEvent::Action(A_DISMISS) => self.msg = None,
            UiEvent::Action(A_GO) => self.go(),
            UiEvent::Action(A_STOP) => self.stop(),
            UiEvent::Action(A_MODEL) => self.open_models(),
            UiEvent::Action(A_OPTIONS) => self.open_options(),
            UiEvent::Action(A_SAVE) => self.save(),
            UiEvent::Action(A_REFRESH) => self.refresh(),
            UiEvent::Action(A_OLDER) => self.walk(true),
            UiEvent::Action(A_NEWER) => self.walk(false),
            UiEvent::Action(A_SRC_FILE) => self.choose_source(Source::File(String::new())),
            UiEvent::Action(A_SRC_CAMERA) => self.choose_source(Source::Camera),
            UiEvent::Action(A_SRC_SCREEN) => self.choose_source(Source::Screen),
            UiEvent::Action(A_SRC_CLIPBOARD) => self.choose_source(Source::Clipboard),
            UiEvent::Action(A_ANY_CHAT) => {
                self.any_chat = !self.any_chat;
                self.reload_models();
            }
            UiEvent::Action(a) if self.tabs.owns(*a) => {
                self.tabs.action(*a);
                if let Some(i) = self.tabs.take_changed() {
                    self.set_tab(i);
                }
            }
            UiEvent::Action(a) if (A_STYLE..A_STYLE + STYLES.len() as u32).contains(a) => self.add_style((*a - A_STYLE) as usize),
            UiEvent::Action(a) if (A_QUICK..A_QUICK + QUICK.len() as u32).contains(a) => {
                self.question.set(QUICK[(*a - A_QUICK) as usize].1);
            }
            UiEvent::Action(a) if self.box_for(*a).is_some() => {
                let f = self.box_for(*a).map(|(_, f)| f).unwrap_or(Focus::None);
                self.set_focus(f);
                let o = self.focused_box().map_or(Outcome::Ignored, |b| b.event(ev));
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
        self.route.begin_frame();
        let g = m.gutter();
        let (x, width) = (g, (w - BOTH_SIDES * g).max(0.0));
        let gap = m.gap(Space::Md);
        let mut y = gap;

        y += self.tabs.draw(c, &th, &m, Rect::new(x, y, width, h)) + gap;

        // the answer to the last action
        if let Some((text, good)) = self.msg.clone() {
            let top = y;
            y = para(c, &m, x, y, width, TypeRole::Small, if good { th.ok } else { th.err }, TextStyle::Regular, &text, MESSAGE_LINES);
            c.hit(Rect::new(x, top, width, (y - top).max(m.min_target())), Hit::new(A_DISMISS, "Dismiss message", Role::Button).with_value(text));
            y += gap;
        }

        // the page
        let room = Rect::new(x, y, width, (h - y - g).max(0.0));
        self.route.region(REGION_PAGE, room);
        let mut scroll = std::mem::replace(&mut self.scroll, ScrollArea::new(A_SCROLL));
        let tab = self.tab();
        scroll.draw(c, &th, &m, room, &mut |cc0, view| {
            let mut cc = HitClip::over(cc0, view, m.min_target());
            let origin = (room.x, room.y - view.top);
            self.draw_split(&mut cc, &th, &m, tab, &view, origin)
        });
        self.scroll = scroll;
        if let Some(Modal::Options(f) | Modal::File(f)) = &self.modal {
            f.run(cx.now_ms);
            f.draw(c, &th, &m, Rect::new(0.0, 0.0, w, h));
            self.pick.draw_overlay(c, &th, &m, Rect::new(0.0, 0.0, w, h));
        }
        if let Some(d) = &self.dlg {
            d.run(cx.now_ms);
            d.draw(c, &th, &m, Rect::new(0.0, 0.0, w, h));
        }
    }
}

#[cfg(test)]
mod tests;
