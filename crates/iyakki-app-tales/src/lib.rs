//! TALES as an SDK app, the WRITE AND LISTEN slice (migration of the native tile to the UI SDK, owner decision 2026-11-26): describe a story, choose who it is for, the
//! kind, the length, the language and the tone, have the model write it while the page shows it, keep it in the library, open it again, read it aloud with the sentence
//! being said shown, make a PDF and mark favourites. As `UiApp` over a [`TalesPort`]. The pictures and picture models, the chat that revises a story with its versions,
//! the saved sound, the external coding agents, the model chooser and the hints read from the idea (the older tile's other areas) are the row F-SDK-1101.
//!
//! * Two tabs, Write and Library, then the story page. Nothing is written until Create story is pressed: the port says whether a writing model is set up, the options
//!   are checked by the model crate's own rule, and the model is given no tools.
//! * A story that was written is **not** in the library until it is saved (Save story); a saved story can be a favourite, made into a PDF and deleted (asked first in a
//!   Material dialog). Reading aloud goes through the port: it judges the account's right, the sound output, and says when the text would go to a machine the person
//!   has not agreed to yet; a dialog asks and the port keeps a yes.
//! * The app opens no file, calls no model, starts no speech engine and opens no sound output: all of it is the port's.
//!
//! Keys: Left / Right change tab (or the choice under the cursor of the options), Tab or e puts the idea box in your hands, Ctrl+Enter creates, l chooses the language; in the
//! library Up / Down choose, Enter opens, f favourite, x delete; on a story Space reads or pauses, s stops, w stops writing, v saves, p makes the PDF, f favourite, x
//! delete, Esc goes back. Every colour is the Look's, every size the skin's; every page scrolls by wheel, trackpad, a finger and keys.

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::{fit, Canvas, Hit, Role, TextStyle};
use iyakki_ui_sdk::chatview::wrap;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{Mods, UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::hitclip::HitClip;
use iyakki_ui_sdk::modal::{Dialog, DialogEvent};
use iyakki_ui_sdk::multiline::{EnterMode, MultiLine, Outcome};
use iyakki_ui_sdk::scrollarea::ScrollArea;
use iyakki_ui_sdk::scrollroute::ScrollRoute;
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::tabs::TabStrip;
use iyakki_ui_sdk::tales::{reading_text, Audience, Genre, Length, MemTales, PictureMode, ReadState, Reading, Story, StoryEntry, StoryOptions, TalesPort, Tone, Writing, LANGUAGES, MAX_TOPIC};
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::toolargs::Args;
use iyakki_ui_sdk::tokens::{Line, Radius, Space};
use iyakki_ui_sdk::modalform::{FormEvent, ModalForm};
use iyakki_ui_sdk::tales::{Hint, Model, PictureInfo, Prefs, Version};
use iyakki_ui_sdk::widgets::{self, ButtonSpec, ButtonVariant};

mod more;
mod player;
mod toolbar;
pub mod bg;
#[cfg(all(target_arch = "wasm32", feature = "tile"))]
mod guest;

/// `tile.wasm`: the wasm32 build of this app (`cargo build --release --lib --target wasm32-unknown-unknown -p iyakki-app-tales --features tile`, recorded in
/// `tile.wasm.sha256`), the module a browser tile host serves as the TALES tile (F-SDK-1103). `tests/wasm32_guest.rs` builds it again and checks it behaves.
#[cfg(not(target_arch = "wasm32"))]
pub const TILE_WASM: &[u8] = include_bytes!("../tile.wasm");

/// The capabilities the tile asks for (the same as `tile_caps` in `app.toml`): the `tales` domain (the wire is `iyakki_sdk_tile::tales`) and the dock.
pub const TILE_CAPS: [&str; 2] = ["tales", "dock"];

/// The app id the launcher, the dock and the policy know it by.
pub const ID: &str = "tales";

/// The colour of the tile: the Look's amber (the older tile's lamplight gold), so no colour is written here.
pub fn accent(th: &Theme) -> [u8; 4] {
    th.amber
}

pub const HINT: &str = "←→ tab · Ctrl+Enter create · Enter open · Space read · v save · Esc back";

/// Every key and click, one per line (the help popup).
pub const HELP: [&str; 5] = [
    "TALES writes a story from your idea: type it in the box, choose who it is for, the kind, the length, the language and the tone, and press Create story (Ctrl+Enter). The model writes it while the page shows it; it gets no tools and cannot touch your files.",
    "A new story is not kept until you press Save story (v). The Library tab lists the saved ones: Enter opens, f makes a favourite, x deletes (asked first).",
    "Read (Space) reads the story aloud with the voice you set in Settings, Voice, and shows the sentence being said; s stops; b and n go to the previous and next sentence, r replays. Text goes to another machine only after you said yes to that machine.",
    "p makes a PDF of a saved story, kept beside the story.",
    "Pictures, the chat that changes a story, saved sound and the model chooser are in the usual screen of Tales; this version does not have them yet.",
];

// ---- action numbers (a hit region's action)
const A_CREATE: u32 = 1;
const A_CLEAR: u32 = 2;
const A_LANG: u32 = 3;
const A_READ: u32 = 4;
const A_PAUSE: u32 = 5;
const A_STOP_READ: u32 = 6;
const A_STOP_WRITE: u32 = 7;
const A_SAVE: u32 = 8;
const A_FAV: u32 = 9;
const A_PDF: u32 = 10;
const A_DELETE: u32 = 11;
const A_BACK: u32 = 12;
const A_DISMISS: u32 = 13;
const A_PROGRESS: u32 = 14;
const A_PREV_SENTENCE: u32 = 15;
const A_NEXT_SENTENCE: u32 = 16;
const A_REPLAY: u32 = 17;
const A_SPEED: u32 = 18;
const A_VOICE: u32 = 19;
const A_LEVEL: u32 = 20;
/// Cancel on the progress row of a story that is being asked for (`bg.rs`).
const A_CANCEL_START: u32 = 21;
const A_TABS: u32 = 100;
const A_AUDIENCE: u32 = 140;
const A_GENRE: u32 = 170;
const A_LENGTH: u32 = 200;
const A_TONE: u32 = 230;
const A_DIALOG: u32 = 260;
const A_TEXT: u32 = 280;
const A_SCROLL: u32 = 300;
// the later additions (more.rs); every number is under A_ROW, which the library rows start at
const A_HINT: u32 = 400;
const A_MODEL: u32 = 420;
/// The action numbers of the model chooser (`iyakki_ui_sdk::modelpicker::ACTIONS` of them).
const PICKER_BASE: u32 = 2000;
const _: () = assert!(iyakki_ui_sdk::modelpicker::ACTIONS < 1_000);
const A_PREF: u32 = 421;
/// The button under the "no model" banner: open Settings on its Models page.
const A_SETTINGS: u32 = 425;
/// The app and the page the shell opens for [`A_SETTINGS`] and the picker's last row (the same as the Chat's).
const SETTINGS_APP: &str = "settings-classic";
const SETTINGS_MODELS: &str = "tab:models";
const A_REVISE: u32 = 430;
const A_VERSIONS: u32 = 431;
const A_PICS: u32 = 432;
const A_AUDIO: u32 = 433;
const A_REDRAW: u32 = 440;
#[allow(dead_code)] // the form is no longer opened by Change (chat route); kept for forms to come
const A_FORM: u32 = 500;
/// Row `i` of the library is `A_ROW + i`.
const A_ROW: u32 = 1000;

/// The scrollable regions of the frame (the route's own numbers).
const REGION_TEXT: u8 = 1;
const REGION_PAGE: u8 = 2;

// ---- named proportions
const BOTH_SIDES: f32 = 2.0;
/// The rows the idea box shows before it scrolls inside.
const BOX_ROWS: usize = 5;
/// The Write screen goes to two panes from this width (the IDE's side panel and main pane); the settings panel is this many text sizes wide, at most the share of the width.
const WIDE_MIN: f32 = 900.0;
const PANEL_EM: f32 = 26.0;
const PANEL_SHARE: f32 = 0.45;
/// The most lines of the sentence being said and of a message.
const SENTENCE_LINES: usize = 4;
/// F-SDK-3111: how strong the accent is behind the sentence being read (of 255); the sentence stays readable in every Look.
pub(crate) const LIT_ALPHA: u8 = 90;
/// How strong the accent is behind the word being said (of 255): stronger than the sentence's light.
pub(crate) const WORD_ALPHA: u8 = iyakki_ui_sdk::multiline::WORD_ALPHA;
const MESSAGE_LINES: usize = 3;
/// How often the library and the writing model are looked at again, in the host's milliseconds.
const LOOK_MS: u64 = 2000;
/// A share as a percent.
const PERCENT: f32 = 100.0;

/// The most characters of a story a tool hands back at once (the answer says how many there are).
pub const MAX_TOOL_TEXT: usize = 20_000;

/// The position of the choice a person's word names among `all`: the whole label, or its first word, in any case ("medium" for "Medium \u{b7} 5 min").
fn pick_label<T: Copy>(all: &[T], id: fn(T) -> &'static str, label: fn(T) -> &'static str, word: &str) -> Option<usize> {
    let w = word.trim().to_lowercase();
    if w.is_empty() {
        return None;
    }
    all.iter().position(|v| {
        let l = label(*v).to_lowercase();
        id(*v) == w || l == w || l.split([' ', '\u{b7}']).next().is_some_and(|f| f == w)
    })
}

pub use iyakki_ui_sdk::talestools::{declaration, tool_specs};

/// What the page shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum View {
    /// The two tabs: Write and Library.
    Home,
    /// A story, being written, just written or opened from the library.
    Story,
}

/// What the dialog asks.
enum Modal {
    /// Text would go to a machine the person has not agreed to yet; a yes goes on to read.
    Consent { server: String },
    /// The language of the story.
    Language,
    /// Delete the story with this id.
    Delete(String),
    /// Go back to an earlier text of the story.
    Versions,
}

/// The story on the story page.
struct Open {
    story: Story,
    /// Its library entry once it is saved (or when it was opened from the library).
    saved: Option<StoryEntry>,
    /// What it was asked with (kept for the entry when it is saved).
    opts: StoryOptions,
    /// The model is still writing it.
    writing: bool,
}

pub struct TalesApp {
    port: bg::PortSlot,
    view: View,
    tabs: TabStrip,
    idea: MultiLine,
    audience: TabStrip,
    genre: TabStrip,
    length: TabStrip,
    tone: TabStrip,
    lang: usize,
    library: Vec<StoryEntry>,
    sel: usize,
    open: Option<Open>,
    /// What is being read: the text as it was when the reading began.
    job: Option<String>,
    state: ReadState,
    ready: Result<(), String>,
    msg: Option<(String, bool)>,
    modal: Option<Modal>,
    /// F-SDK-7490, F-SDK-8900: the writing model is chosen in the SDK's tree chooser (the same widget as the Chat and the AI IDE), not in a plain list dialog.
    picker: iyakki_ui_sdk::modelpicker::ModelPicker,
    dlg: Option<Dialog>,
    scroll: ScrollArea,
    route: ScrollRoute,
    /// Lane talesui: the words of the toolbar buttons, shown after the pointer rests on one or the keyboard focus stays on one.
    tip: iyakki_ui_sdk::toast::Tooltip,
    /// Lane talesui: the other app this one asks the shell to open (the Chat on this story), taken once after an event.
    request: Option<(String, String)>,
    last_look: Option<u64>,
    /// Where each library row was drawn last frame (top, height), so a key can keep the chosen one in view.
    row_at: Vec<(f32, f32)>,
    /// What the idea suggests, and the words of the suggestions the person took away.
    hints: Vec<Hint>,
    dismissed: Vec<String>,
    /// The audience, kind, length, tone and language the person chose themselves (a suggestion never overrides them).
    explicit: [bool; 5],
    /// The writing models of the port (empty: the port has none and the later additions are not shown) and the one in use.
    models: Vec<Model>,
    model_id: String,
    prefs: Prefs,
    /// F-SDK-9970: the reading voices of the port, the one in use, its speed, the sound level and how many sentences were read while the story is still being written.
    voices: Vec<iyakki_ui_sdk::tales::VoiceChoice>,
    voice: String,
    speed: f32,
    level: f32,
    streamed: Option<usize>,
    /// F-SDK-3111: where the sentence being read sits on the page (top and height in page coordinates), set by the last frame, and the sentence the page last followed.
    lit_at: std::cell::Cell<Option<(f32, f32)>>,
    lit_followed: Option<usize>,
    versions: Vec<Version>,
    pics: Vec<PictureInfo>,
    /// The pixels of each picture of `pics` when the port can show them (F-SDK-3111).
    pic_images: Vec<Option<iyakki_ui_sdk::canvas::Image>>,
    /// What was done with the pictures of the saved story on the page, oldest first (F-SDK-3111; the port may keep none).
    pic_log: Vec<String>,
    /// The saved story the model is changing now.
    revising: Option<String>,
    form: Option<ModalForm>,
    /// The port has not been asked yet (a tile asks at its first heartbeat).
    pending: bool,
}

fn strip<T: Copy>(base: u32, all: &[T], label: fn(T) -> &'static str) -> TabStrip {
    let labels: Vec<&str> = all.iter().map(|v| label(*v)).collect();
    TabStrip::segmented(base, &labels)
}

impl TalesApp {
    /// The app over a port; the library and the writing model are looked at once now.
    pub fn new(port: Box<dyn TalesPort>) -> TalesApp {
        let mut app = TalesApp::deferred(port);
        app.load();
        app
    }

    /// The app over a port that is not asked yet: the first heartbeat asks. A WASM tile starts like this, because its door to the core opens with the first
    /// event, not while the module is being made (F-SDK-1103).
    pub fn deferred(port: Box<dyn TalesPort>) -> TalesApp {
        TalesApp::over(bg::PortSlot::plain(port))
    }

    /// The app over a port that may go to another thread: Create story lends it to a job, so the press never waits for the port (`bg.rs`).
    pub fn background(port: Box<dyn TalesPort + Send>) -> TalesApp {
        TalesApp::background_on(port, iyakki_ui_sdk::jobs::Job::new())
    }

    /// [`TalesApp::background`] with the job (its clock and its workers) given: what a test does.
    pub fn background_on(port: Box<dyn TalesPort + Send>, job: iyakki_ui_sdk::jobs::Job<bg::Started>) -> TalesApp {
        let mut app = TalesApp::over(bg::PortSlot::lendable(port, job));
        app.load();
        app
    }

    /// The port is with the job that asks the model for a story (or with one that was cancelled and has not come back yet).
    pub fn is_starting(&self) -> bool {
        self.port.is_away()
    }

    fn over(port: bg::PortSlot) -> TalesApp {
        let mut idea = MultiLine::new(A_TEXT, "Your story idea");
        idea.enter = EnterMode::Newline;
        idea.min_rows = BOX_ROWS;
        idea.max_rows = BOX_ROWS;
        idea.set_max(MAX_TOPIC);
        idea.placeholder = "Describe the story: who is in it, where it happens, what goes wrong".into();
        TalesApp {
            port,
            view: View::Home,
            tabs: TabStrip::tabs(A_TABS, &["Write", "Library"]),
            idea,
            audience: strip(A_AUDIENCE, Audience::ALL, Audience::label),
            genre: strip(A_GENRE, Genre::ALL, Genre::label),
            length: strip(A_LENGTH, Length::ALL, Length::label),
            tone: strip(A_TONE, Tone::ALL, Tone::label),
            lang: 0,
            library: Vec::new(),
            sel: 0,
            open: None,
            job: None,
            state: ReadState::idle(),
            ready: Ok(()),
            pending: true,
            msg: None,
            modal: None,
            picker: {
                let mut p = iyakki_ui_sdk::modelpicker::ModelPicker::new(PICKER_BASE);
                p.set_caller("tales", "this_session");
                p.configure(iyakki_ui_sdk::modelpickercfg::ModelPickerConfig::default().with_title("Choose the model that writes the stories"));
                p
            },
            dlg: None,
            scroll: ScrollArea::new(A_SCROLL),
            route: ScrollRoute::new(),
            tip: iyakki_ui_sdk::toast::Tooltip::new(),
            request: None,
            last_look: None,
            row_at: Vec::new(),
            hints: Vec::new(),
            dismissed: Vec::new(),
            explicit: [false; 5],
            models: Vec::new(),
            model_id: String::new(),
            prefs: Prefs::default(),
            voices: Vec::new(),
            voice: String::new(),
            speed: 1.0,
            level: 0.0,
            streamed: None,
            lit_at: std::cell::Cell::new(None),
            lit_followed: None,
            versions: Vec::new(),
            pics: Vec::new(),
            pic_images: Vec::new(),
            pic_log: Vec::new(),
            revising: None,
            form: None,
        }
    }

    /// Ask the port for the library, the writing model and the choices (once, at the start).
    fn load(&mut self) {
        self.pending = false;
        self.library = self.port.library();
        self.ready = self.port.write_ready();
        self.models = self.port.models();
        self.model_id = self.port.model();
        self.fall_back_from_unlisted_model();
        self.prefs = self.port.prefs();
        self.load_voices();
    }

    /// An app over the in-memory library: what a host shows before it has the core.
    pub fn empty() -> TalesApp {
        TalesApp::new(Box::new(MemTales::demo()))
    }

    // ---- what a test reads
    pub fn idea(&self) -> String {
        self.idea.text()
    }
    pub fn set_idea(&mut self, t: &str) {
        self.idea.set(t);
        self.refresh_hints();
    }
    pub fn view(&self) -> &View {
        &self.view
    }
    /// The tab chosen on the home page (0 Write, 1 Library).
    pub fn tab(&self) -> usize {
        self.tabs.selected()
    }
    pub fn language(&self) -> &'static str {
        LANGUAGES[self.lang]
    }
    pub fn options(&self) -> StoryOptions {
        let mut o = StoryOptions {
            topic: self.idea.text().trim().to_string(),
            audience: Audience::ALL[self.audience.selected()],
            genre: Genre::ALL[self.genre.selected()],
            length: Length::ALL[self.length.selected()],
            language: LANGUAGES[self.lang].to_string(),
            tone: Tone::ALL[self.tone.selected()],
            characters: String::new(),
            // this slice has no pictures
            pictures: PictureMode::Off,
            ..StoryOptions::default()
        };
        self.apply_hints(&mut o);
        o
    }
    pub fn story_title(&self) -> Option<String> {
        self.open.as_ref().map(|o| o.story.title.clone())
    }
    pub fn story_text(&self) -> Option<String> {
        self.open.as_ref().map(|o| reading_text(&o.story))
    }
    pub fn is_writing(&self) -> bool {
        self.open.as_ref().is_some_and(|o| o.writing)
    }
    pub fn is_reading(&self) -> bool {
        self.job.is_some()
    }
    pub fn saved_id(&self) -> Option<String> {
        self.open.as_ref().and_then(|o| o.saved.as_ref().map(|e| e.id.clone()))
    }
    pub fn message(&self) -> Option<&(String, bool)> {
        self.msg.as_ref()
    }
    pub fn asking(&self) -> bool {
        self.modal.is_some()
    }
    pub fn library_len(&self) -> usize {
        self.library.len()
    }

    fn say(&mut self, m: impl Into<String>, ok: bool) {
        self.msg = Some((m.into(), ok));
    }

    /// Look at the library and the writing model again (the chat or another screen may have changed them).
    pub fn look(&mut self) {
        self.library = self.port.library();
        self.sel = self.sel.min(self.library.len().saturating_sub(1));
        self.ready = self.port.write_ready();
    }

    /// Run one of the app's tools (what the person's assistant asked); each calls the function the button calls.
    pub fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        let args = Args::parse(args_json)?;
        if self.port.is_away() {
            return Err(bg::STARTING.into());
        }
        self.msg = None;
        let said = |me: &TalesApp, ok: &str| match &me.msg {
            Some((m, false)) => Err(m.clone()),
            Some((m, true)) => Ok(m.clone()),
            None => Ok(ok.to_string()),
        };
        match tool {
            "tales_library_list" => {
                self.look();
                if self.library.is_empty() {
                    return Ok("The library has no stories yet.".into());
                }
                Ok(self.library.iter().map(|e| format!("{}: {} ({}, {} words{})", e.id, e.title, e.genre, e.words, if e.favourite { ", favourite" } else { "" })).collect::<Vec<_>>().join("\n"))
            }
            "tales_story_status" => {
                self.poll();
                let Some(o) = self.open.as_ref() else { return Ok("No story is on the page.".into()) };
                let title = if o.story.title.is_empty() { "(no title yet)".to_string() } else { o.story.title.clone() };
                Ok(format!(
                    "\"{title}\": {}; {}; {}.",
                    if o.writing { "the model is still writing" } else { "written" },
                    match &o.saved {
                        Some(e) => format!("saved as {}{}", e.id, if e.favourite { " (favourite)" } else { "" }),
                        None => "not saved".to_string(),
                    },
                    if self.job.is_some() { format!("being read aloud (sentence {} of {})", self.state.chunk + 1, self.state.chunks.max(1)) } else { "not being read".to_string() }
                ))
            }
            "tales_story_text" => {
                self.poll();
                let t = self.story_text().filter(|t| !t.trim().is_empty()).ok_or("No story is on the page.")?;
                let n = t.chars().count();
                if n > MAX_TOOL_TEXT {
                    let head: String = t.chars().take(MAX_TOOL_TEXT).collect();
                    return Ok(format!("{head}\n(the first {MAX_TOOL_TEXT} of {n} characters)"));
                }
                Ok(t)
            }
            "tales_write" => {
                let idea = args.str("idea").map(str::trim).filter(|t| !t.is_empty()).ok_or("the idea of the story is needed")?;
                // every word is checked before anything is changed
                let mut chosen = [None::<usize>; 4];
                let words = [("audience", args.str("audience")), ("genre", args.str("genre")), ("length", args.str("length")), ("tone", args.str("tone"))];
                for (i, (name, w)) in words.iter().enumerate() {
                    if let Some(w) = w.filter(|w| !w.trim().is_empty()) {
                        let at = match i {
                            0 => pick_label(Audience::ALL, Audience::id, Audience::label, w),
                            1 => pick_label(Genre::ALL, Genre::id, Genre::label, w),
                            2 => pick_label(Length::ALL, Length::id, Length::label, w),
                            _ => pick_label(Tone::ALL, Tone::id, Tone::label, w),
                        };
                        chosen[i] = Some(at.ok_or_else(|| format!("There is no {name} called \"{w}\" on the Write tab."))?);
                    }
                }
                let lang = match args.str("language").map(str::trim).filter(|l| !l.is_empty()) {
                    Some(l) => Some(LANGUAGES.iter().position(|x| x.eq_ignore_ascii_case(l)).ok_or_else(|| format!("The languages are {}.", LANGUAGES.join(", ")))?),
                    None => None,
                };
                if self.is_writing() {
                    return Err("The model is already writing a story.".into());
                }
                self.idea.set(idea);
                if let Some(i) = chosen[0] {
                    self.audience.set_selected(i);
                }
                if let Some(i) = chosen[1] {
                    self.genre.set_selected(i);
                }
                if let Some(i) = chosen[2] {
                    self.length.set_selected(i);
                }
                if let Some(i) = chosen[3] {
                    self.tone.set_selected(i);
                }
                if let Some(i) = lang {
                    self.lang = i;
                }
                for (i, c) in chosen.iter().enumerate() {
                    if c.is_some() {
                        self.explicit[i] = true;
                    }
                }
                if lang.is_some() {
                    self.explicit[4] = true;
                }
                self.create();
                said(self, "The model is writing the story.").map(|m| if self.is_writing() { "The model is writing the story; it appears on the story page.".to_string() } else { m })
            }
            "tales_write_stop" => {
                if !self.is_writing() {
                    return Err("The model is not writing.".into());
                }
                self.stop_writing();
                Ok("Stopped; what came so far stays on the page.".into())
            }
            "tales_open" => {
                self.look();
                let id = args.str("id").ok_or("the story id is needed")?;
                let i = self.library.iter().position(|e| e.id == id).ok_or("There is no saved story with that id.")?;
                self.sel = i;
                self.open_entry(i);
                said(self, "The story is on the page.")
            }
            "tales_save" => {
                if self.open.is_none() {
                    return Err("No story is on the page.".into());
                }
                if self.is_writing() {
                    return Err("The model is still writing; save when it is done.".into());
                }
                self.save();
                said(self, "Saved.")
            }
            "tales_favourite" => {
                self.favourite();
                let on = self.open.as_ref().and_then(|o| o.saved.as_ref()).is_some_and(|e| e.favourite);
                said(self, if on { "The story is a favourite." } else { "The story is no longer a favourite." })
            }
            "tales_pdf" => {
                self.make_pdf();
                said(self, "The PDF is made.")
            }
            "tales_delete" => {
                self.look();
                let id = args.str("id").ok_or("the story id is needed")?.to_string();
                if !self.library.iter().any(|e| e.id == id) {
                    return Err("There is no saved story with that id.".into());
                }
                // the person has just been asked by the core's card, so the screen's own question is not asked twice
                self.do_delete(&id);
                said(self, "Deleted.")
            }
            "tales_read" => {
                self.play();
                if self.modal.is_some() {
                    return Ok("The person is asked first: the story would go to another machine they have not agreed to yet.".into());
                }
                match &self.msg {
                    Some((m, false)) => Err(m.clone()),
                    _ => Ok("Reading started.".into()),
                }
            }
            "tales_read_control" => {
                self.state = self.port.read_state();
                match args.str("action").unwrap_or("") {
                    "stop" => self.stop_reading(),
                    a @ ("pause" | "resume") => {
                        if !self.state.active() {
                            return Err("Nothing is being read.".into());
                        }
                        let paused = self.state.status == Reading::Paused;
                        if (a == "resume") != paused {
                            return Err(if paused { "It is paused; use resume." } else { "It is not paused." }.into());
                        }
                        self.pause_toggle();
                    }
                    "previous" => self.seek_sentence(Some(-1))?,
                    "next" => self.seek_sentence(Some(1))?,
                    "replay" => self.seek_sentence(None)?,
                    _ => return Err("the action is pause, resume, stop, previous, next or replay".into()),
                }
                Ok("Done.".into())
            }
            other => self.run_tool_more(other, &args),
        }
    }

    // ---- writing

    /// Check the options and ask the model for the story.
    pub fn create(&mut self) {
        if self.is_writing() || self.port.is_away() {
            return;
        }
        if self.port.lender().is_some() {
            return self.create_in_background();
        }
        if !self.port.allowed() {
            self.say("Tales is not enabled for your account.", false);
            return;
        }
        if let Err(e) = self.port.write_ready() {
            self.ready = Err(e.clone());
            self.say(e, false);
            return;
        }
        let opts = match self.options().validated() {
            Ok(o) => o,
            Err(e) => {
                self.say(e, false);
                return;
            }
        };
        self.stop_reading();
        if let Err(e) = self.port.write_start(&opts) {
            self.say(e, false);
            return;
        }
        self.msg = None;
        self.idea.set_focus(false);
        self.open = Some(Open { story: Story::default(), saved: None, opts, writing: true });
        self.view = View::Story;
        self.scroll.to_top();
    }

    /// Create story with a port that can be lent (`bg.rs`): the options are checked here, the port's three calls run on a worker, the page is shown now.
    fn create_in_background(&mut self) {
        let opts = match self.options().validated() {
            Ok(o) => o,
            Err(e) => {
                self.say(e, false);
                return;
            }
        };
        // what is being read stops with the start (the port is told on the worker)
        self.streamed = None;
        self.job = None;
        self.state = ReadState::idle();
        let asked = opts.clone();
        let lent = self.port.lender().is_some_and(|l| l.lend(bg::ASKING, move |p, ctl| Ok(bg::start_on(p, &asked, &|| ctl.cancelled()))));
        if !lent {
            return;
        }
        self.msg = None;
        self.idea.set_focus(false);
        self.open = Some(Open { story: Story::default(), saved: None, opts, writing: false });
        self.view = View::Story;
        self.scroll.to_top();
    }

    /// The person does not want the story that is being asked for: the Write tab is back now; the port is told to stop when it is home.
    fn cancel_start(&mut self) {
        let Some(l) = self.port.lender() else { return };
        if !l.job.is_running() {
            return;
        }
        l.job.cancel();
        self.open = None;
        self.view = View::Home;
        self.say("Stopped. No story was written.", true);
    }

    /// The heartbeat while the port is away: when it is home, the answer of the start is acted on.
    fn poll_start(&mut self) {
        let Some(over) = self.port.lender().and_then(bg::settled) else { return };
        match over {
            // cancelled: whatever the port began is stopped, and the lists are read again
            None => {
                self.port.write_stop();
                self.look();
            }
            Some(Ok(bg::Started::Writing)) => {
                if let Some(o) = self.open.as_mut() {
                    o.writing = true;
                }
            }
            Some(Ok(bg::Started::Stopped)) => self.start_failed(None),
            Some(Ok(bg::Started::Refused(e))) | Some(Err(e)) => self.start_failed(Some(e)),
            Some(Ok(bg::Started::NotReady(e))) => {
                self.ready = Err(e.clone());
                self.start_failed(Some(e));
            }
        }
    }

    fn start_failed(&mut self, why: Option<String>) {
        self.open = None;
        self.view = View::Home;
        if let Some(e) = why {
            self.say(e, false);
        }
    }

    /// What the page draws while the port is away: the status line with the seconds.
    fn start_view(&self) -> Option<iyakki_ui_sdk::jobs::JobView> {
        self.port.lender_ref().filter(|l| l.is_away()).and_then(|l| l.job.view())
    }

    pub fn stop_writing(&mut self) {
        if self.is_writing() {
            self.port.write_stop();
            self.poll();
            if let Some(o) = self.open.as_mut() {
                o.writing = false;
            }
        }
    }

    pub fn save(&mut self) {
        let Some(o) = self.open.as_mut() else { return };
        if o.saved.is_some() {
            self.say("This story is already in the library.", true);
            return;
        }
        match self.port.save(&o.story, &o.opts) {
            Ok(e) => {
                let msg = format!("Saved \"{}\" in the library.", e.title);
                o.saved = Some(e);
                self.library = self.port.library();
                self.refresh_story_extras();
                self.say(msg, true);
            }
            Err(e) => self.say(e, false),
        }
    }

    fn open_entry(&mut self, i: usize) {
        let Some(e) = self.library.get(i).cloned() else { return };
        match self.port.open(&e.id) {
            Ok((entry, story)) => {
                self.stop_reading();
                let opts = StoryOptions { topic: entry.topic.clone(), language: entry.language.clone(), ..StoryOptions::default() };
                self.open = Some(Open { story, saved: Some(entry), opts, writing: false });
                self.view = View::Story;
                self.msg = None;
                self.scroll.to_top();
                self.refresh_story_extras();
            }
            Err(e) => self.say(e, false),
        }
    }

    pub fn favourite(&mut self) {
        let Some(e) = self.open.as_ref().and_then(|o| o.saved.clone()) else {
            self.say("Save the story first.", false);
            return;
        };
        match self.port.set_favourite(&e.id, !e.favourite) {
            Ok(()) => {
                if let Some(s) = self.open.as_mut().and_then(|o| o.saved.as_mut()) {
                    s.favourite = !e.favourite;
                }
                self.library = self.port.library();
            }
            Err(m) => self.say(m, false),
        }
    }

    pub fn make_pdf(&mut self) {
        let Some(id) = self.saved_id() else {
            self.say("Save the story first, then make the PDF.", false);
            return;
        };
        match self.port.pdf(&id) {
            Ok(m) => self.say(m, true),
            Err(e) => self.say(e, false),
        }
    }

    fn ask_delete(&mut self, id: String, title: &str) {
        self.dlg = Some(Dialog::ask(A_DIALOG, "Delete this story?", &format!("\"{title}\" is deleted with its text. This cannot be undone."), "Delete story", true));
        self.modal = Some(Modal::Delete(id));
    }

    fn delete_chosen(&mut self) {
        match (&self.view, self.open.as_ref().and_then(|o| o.saved.clone()), self.library.get(self.sel).cloned()) {
            (View::Story, Some(e), _) => self.ask_delete(e.id.clone(), &e.title),
            (View::Home, _, Some(e)) if self.tabs.selected() == 1 => self.ask_delete(e.id.clone(), &e.title),
            (View::Story, None, _) => self.say("This story is not saved, so there is nothing to delete.", false),
            _ => {}
        }
    }

    fn do_delete(&mut self, id: &str) {
        match self.port.delete(id) {
            Ok(()) => {
                if self.saved_id().as_deref() == Some(id) {
                    self.stop_reading();
                    self.open = None;
                    self.view = View::Home;
                }
                self.library = self.port.library();
                self.sel = self.sel.min(self.library.len().saturating_sub(1));
                self.say("The story is deleted.", true);
            }
            Err(e) => self.say(e, false),
        }
    }

    // ---- reading

    /// Read the story on the page aloud.
    pub fn play(&mut self) {
        if self.state.active() {
            return;
        }
        let Some(text) = self.story_text().filter(|t| !t.trim().is_empty()) else {
            self.say("There is nothing to read yet.", false);
            return;
        };
        if !self.port.allowed() {
            self.say("Tales is not enabled for your account.", false);
            return;
        }
        if self.port.sound_output().is_err() {
            self.say("No sound output: choose where sound plays in Settings -> Sound.", false);
            return;
        }
        if let Some(c) = self.port.consent() {
            self.dlg = Some(Dialog::ask(A_DIALOG, "Send this story to another machine?", &c.text, "Yes, read it", false));
            self.modal = Some(Modal::Consent { server: c.server });
            return;
        }
        match self.port.read_start(&text, 0) {
            Ok(_) => {
                self.job = Some(text);
                self.msg = None;
                self.state = self.port.read_state();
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

    /// The player bar: go to the sentence `delta` away (negative: earlier) or, with `None`, back to the first, by starting the port's reading again from there.
    pub fn seek_sentence(&mut self, delta: Option<i32>) -> Result<(), String> {
        self.state = self.port.read_state();
        if !self.state.active() {
            return Err("Nothing is being read.".into());
        }
        let last = self.state.chunks.max(1) - 1;
        let to = match delta {
            None => 0,
            Some(d) => (self.state.chunk as i64 + i64::from(d)).clamp(0, last as i64) as usize,
        };
        let at_end = delta.is_some_and(|d| d > 0) && self.state.chunk >= last;
        let Some(text) = self.job.clone() else { return Err("Nothing is being read.".into()) };
        self.port.read_stop();
        let r = self.port.read_start(&text, to);
        self.state = self.port.read_state();
        match r {
            Ok(_) if at_end => self.say("That is the last sentence.", true),
            Ok(_) => {}
            Err(e) => {
                self.job = None;
                self.say(e, false);
            }
        }
        Ok(())
    }

    pub fn stop_reading(&mut self) {
        self.streamed = None;
        if self.job.take().is_some() || self.state.active() {
            self.port.read_stop();
        }
        self.state = ReadState::idle();
    }

    fn consent_yes(&mut self) {
        self.dlg = None;
        let Some(Modal::Consent { server }) = self.modal.take() else { return };
        if let Err(e) = self.port.allow_server(&server) {
            self.say(e, false);
            return;
        }
        self.play();
    }

    fn close_modal(&mut self) {
        self.modal = None;
        self.dlg = None;
    }

    fn open_languages(&mut self) {
        self.dlg = Some(Dialog::choose(A_DIALOG, "Language of the story", &LANGUAGES));
        self.modal = Some(Modal::Language);
    }

    /// Take what the model has written so far and what the reader says.
    fn poll(&mut self) {
        if self.open.as_ref().is_some_and(|o| o.writing) {
            match self.port.write_state() {
                Writing::Working(st) => {
                    if let Some(o) = self.open.as_mut() {
                        o.story = st;
                    }
                }
                Writing::Done(st) => {
                    if let Some(o) = self.open.as_mut() {
                        o.story = st;
                        o.writing = false;
                    }
                    if self.revising.is_some() {
                        self.after_revision();
                    } else {
                        self.say("The story is written. Press Save story to keep it in your library.", true);
                        self.after_written();
                    }
                }
                Writing::Failed(e) => {
                    if let Some(o) = self.open.as_mut() {
                        o.writing = false;
                    }
                    self.say(e, false);
                }
                Writing::Idle => {
                    if let Some(o) = self.open.as_mut() {
                        o.writing = false;
                    }
                }
            }
        }
        if self.job.is_some() {
            self.state = self.port.read_state();
            match self.state.status.clone() {
                Reading::Done => {
                    let text = self.job.take().unwrap_or_default();
                    if !self.stream_piece_done(&text) {
                        self.say("Finished reading.", true);
                    }
                }
                Reading::Failed(e) => {
                    self.job = None;
                    self.streamed = None;
                    self.say(e, false);
                }
                Reading::Idle => self.job = None,
                _ => {}
            }
            self.level = if self.state.status == Reading::Playing { self.port.read_level() } else { 0.0 };
        }
        // F-SDK-9970: the paragraphs that are finished are read while the model writes the next
        if self.is_writing() || self.streamed.is_some() {
            self.stream_reading();
        }
    }

    fn back(&mut self) -> Flow {
        if self.view == View::Story {
            self.stop_reading();
            if self.is_writing() {
                self.stop_writing();
            }
            self.view = View::Home;
            self.look();
            return Flow::Stay;
        }
        Flow::Back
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
        match r {
            DialogEvent::Answer(id) => match self.modal.take() {
                Some(Modal::Consent { server }) if id == "confirm" => {
                    self.modal = Some(Modal::Consent { server });
                    self.consent_yes();
                }
                Some(Modal::Language) => {
                    self.dlg = None;
                    if let Some(n) = Dialog::choice_of(&id).filter(|n| *n < LANGUAGES.len()) {
                        self.lang = n;
                        self.explicit[4] = true;
                    }
                }
                Some(Modal::Versions) => {
                    self.dlg = None;
                    if let Some(n) = Dialog::choice_of(&id) {
                        self.restore_version(n);
                    }
                }
                Some(Modal::Delete(story)) if id == "confirm" => {
                    self.dlg = None;
                    self.do_delete(&story);
                }
                _ => self.close_modal(),
            },
            DialogEvent::Cancel => self.close_modal(),
            _ => {}
        }
        Flow::Stay
    }

    fn after_box(&mut self, o: Outcome) {
        if o == Outcome::Edited {
            self.msg = None;
            self.refresh_hints();
        }
    }

    fn on_write_tab(&self) -> bool {
        self.view == View::Home && self.tabs.selected() == 0
    }

    fn key(&mut self, k: UiKey, m: Mods) -> Flow {
        if k == UiKey::Esc {
            if self.is_writing() || self.state.active() {
                if self.is_writing() {
                    self.stop_writing();
                } else {
                    self.stop_reading();
                }
                return Flow::Stay;
            }
            if self.idea.focus() {
                self.idea.set_focus(false);
                return Flow::Stay;
            }
            return self.back();
        }
        if self.on_write_tab() {
            if m.ctrl && matches!(k, UiKey::Enter) {
                self.create();
                return Flow::Stay;
            }
            if self.idea.focus() {
                let o = self.idea.key_mod(k, m);
                self.after_box(o);
                return Flow::Stay;
            }
        }
        match self.view {
            View::Home => self.key_home(k),
            View::Story => self.key_story(k),
        }
        Flow::Stay
    }

    fn key_home(&mut self, k: UiKey) {
        if self.tabs.key(k) {
            self.after_tab();
            return;
        }
        if self.tabs.selected() == 0 {
            match k {
                UiKey::Char('e') | UiKey::Tab | UiKey::Enter => self.idea.set_focus(true),
                UiKey::Char('l') => self.open_languages(),
                UiKey::Char('m') => self.open_models(),
                _ => {
                    if !self.strip_key(k) {
                        self.scroll.key(k);
                    }
                }
            }
            return;
        }
        match k {
            UiKey::Up if self.sel > 0 => {
                self.sel -= 1;
                self.keep_in_view();
            }
            UiKey::Down if self.sel + 1 < self.library.len() => {
                self.sel += 1;
                self.keep_in_view();
            }
            UiKey::Enter => self.open_entry(self.sel),
            UiKey::Char('x') => self.delete_chosen(),
            UiKey::Char('f') => {
                if let Some(e) = self.library.get(self.sel).cloned() {
                    match self.port.set_favourite(&e.id, !e.favourite) {
                        Ok(()) => self.library = self.port.library(),
                        Err(m) => self.say(m, false),
                    }
                }
            }
            _ => {
                self.scroll.key(k);
            }
        }
    }

    fn key_story(&mut self, k: UiKey) {
        match k {
            UiKey::Char(' ') => {
                if self.state.active() {
                    self.pause_toggle();
                } else {
                    self.play();
                }
            }
            UiKey::Char('s') => self.stop_reading(),
            UiKey::Char('b') => drop(self.seek_sentence(Some(-1))),
            UiKey::Char('n') => drop(self.seek_sentence(Some(1))),
            UiKey::Char('r') => drop(self.seek_sentence(None)),
            UiKey::Char('+') | UiKey::Char('=') => self.step_speed(true),
            UiKey::Char('-') | UiKey::Char('_') => self.step_speed(false),
            UiKey::Char('o') => self.next_voice(),
            UiKey::Char('w') => self.stop_writing(),
            UiKey::Char('v') => self.save(),
            UiKey::Char('p') => self.make_pdf(),
            UiKey::Char('f') => self.favourite(),
            UiKey::Char('x') => self.delete_chosen(),
            UiKey::Char('c') => self.open_revise(),
            UiKey::Char('u') => self.open_versions(),
            _ => {
                self.scroll.key(k);
            }
        }
    }

    fn after_tab(&mut self) {
        self.tabs.take_changed();
        self.msg = None;
        self.scroll.to_top();
        if self.tabs.selected() == 1 {
            self.idea.set_focus(false);
            self.look();
        }
    }

    fn keep_in_view(&mut self) {
        if let Some((top, h)) = self.row_at.get(self.sel).copied() {
            self.scroll.ensure_visible(top, h);
        }
    }

    fn scroll_event(&mut self, ev: &UiEvent) {
        let over_box = self.route.wheel_target() == Some(REGION_TEXT);
        match ev {
            UiEvent::Wheel(n) => {
                if over_box {
                    self.idea.wheel(*n);
                } else {
                    self.scroll.wheel(*n);
                }
            }
            UiEvent::Gesture(g) => {
                if self.route.gesture_target(g) == Some(REGION_TEXT) {
                    self.idea.gesture(g);
                } else {
                    self.scroll.gesture(g);
                }
            }
            UiEvent::Pointer(p) => {
                self.scroll.pointer(p);
            }
            _ => {}
        }
    }

    /// An option of the form changed by a tap.
    fn form_action(&mut self, a: u32) -> bool {
        let which = if self.audience.owns(a) {
            0
        } else if self.genre.owns(a) {
            1
        } else if self.length.owns(a) {
            2
        } else if self.tone.owns(a) {
            3
        } else {
            return false;
        };
        self.explicit[which] = true;
        self.audience.action(a) || self.genre.action(a) || self.length.action(a) || self.tone.action(a)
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

impl TalesApp {
    /// The sentence being said, from the text that is read.
    fn sentence(&self) -> String {
        let Some(text) = &self.job else { return String::new() };
        let (a, b) = self.state.range;
        text.chars().skip(a).take(b.saturating_sub(a)).collect::<String>().trim().to_string()
    }

    /// A small label above a group of options.
    fn group(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, x: f32, y: f32, w: f32, label: &str) -> f32 {
        para(c, m, x, y, w, TypeRole::Small, th.muted, TextStyle::Bold, label, 1) + m.gap(Space::Xs)
    }

    /// The option groups as compact chips: each chip as wide as its label, wrapped in a flow, the chosen one filled. The chips keep the strip's action ids
    /// and the Tab role, so the keyboard, the chat tools and the screen reader see the same controls as before.
    fn chip_rects(c: &mut dyn Canvas, m: &Metrics, labels: &[String], x: f32, y: f32, w: f32) -> (Vec<Rect>, f32) {
        let (h, gap) = (m.control_h(), m.gap(Space::Xs));
        let (mut cx, mut cy) = (x, y);
        let mut out = Vec::new();
        for l in labels {
            let bw = widgets::button_width(c, m, l).min(w);
            if cx > x && cx + bw > x + w + 0.5 {
                cx = x;
                cy += h + gap;
            }
            out.push(Rect::new(cx, cy, bw, h));
            cx += bw + gap;
        }
        (out, if labels.is_empty() { y } else { cy + h })
    }

    fn draw_chips(c: &mut dyn Canvas, th: &Theme, m: &Metrics, strip: &TabStrip, base: u32, x: f32, y: f32, w: f32) -> f32 {
        let (rects, bottom) = Self::chip_rects(c, m, strip.labels(), x, y, w);
        for (i, (r, l)) in rects.iter().zip(strip.labels()).enumerate() {
            let on = i == strip.selected();
            // the chosen chip is filled; the others sit on the button face with an outline, in every skin (a Material skin draws a plain button as a bare word)
            let spec = ButtonSpec { hit: false, variant: if on { None } else { Some(ButtonVariant::Tonal) }, ..ButtonSpec::new(l, base + i as u32, on) };
            widgets::button_with(c, th, m, *r, &spec);
            if !on {
                c.outline(*r, m.tokens.radius_for(Radius::Md, r.h).min(r.h / 2.0), m.line(Line::Normal), th.border);
            }
            c.hit(*r, Hit::new(base + i as u32, l.clone(), Role::Tab).with_state(if on { Hit::SELECTED } else { 0 }));
        }
        bottom
    }

    fn chips_height(&self, c: &mut dyn Canvas, m: &Metrics, w: f32) -> f32 {
        let gap = m.gap(Space::Md);
        let mut h = 0.0;
        for s in [&self.audience, &self.genre, &self.length, &self.tone] {
            h += m.leading(m.size(TypeRole::Small)) + m.gap(Space::Xs) + Self::chip_rects(c, m, s.labels(), 0.0, 0.0, w).1 + gap;
        }
        h
    }

    /// The four option groups, each a small label over its chips: the new `y`.
    fn draw_groups(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, x: f32, y: f32, w: f32) -> f32 {
        let gap = m.gap(Space::Md);
        let mut y = y;
        let groups = [("Who is it for", A_AUDIENCE), ("Kind of story", A_GENRE), ("Length", A_LENGTH), ("Tone", A_TONE)];
        for (label, base) in groups {
            let ny = para(c, m, x, y, w, TypeRole::Small, th.muted, TextStyle::Bold, label, 1) + m.gap(Space::Xs);
            let strip = match base {
                A_AUDIENCE => &self.audience,
                A_GENRE => &self.genre,
                A_LENGTH => &self.length,
                _ => &self.tone,
            };
            y = Self::draw_chips(c, th, m, strip, base, x, ny, w) + gap;
        }
        y
    }

    fn draw_buttons(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, x: f32, y: f32, w: f32, items: &[(String, u32, Option<&'static str>)], primary_first: bool) -> f32 {
        let labels: Vec<String> = items.iter().map(|i| i.0.clone()).collect();
        let (rects, bottom) = Self::chip_rects(c, m, &labels, x, y, w);
        for (i, (r, it)) in rects.iter().zip(items).enumerate() {
            let enabled = it.1 != A_CREATE || (!self.idea.is_empty() && self.ready.is_ok());
            let enabled = if it.1 == A_CLEAR { !self.idea.is_empty() } else { enabled };
            let spec = ButtonSpec { key_hint: it.2, enabled, ..ButtonSpec::new(&it.0, it.1, primary_first && i == 0) };
            widgets::button_with(c, th, m, *r, &spec);
        }
        bottom
    }

    fn action_items() -> Vec<(String, u32, Option<&'static str>)> {
        vec![("Create story".to_string(), A_CREATE, Some("Ctrl+Enter")), ("Clear".to_string(), A_CLEAR, None)]
    }

    fn draw_write(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, view_w: f32, view_h: f32, origin: (f32, f32)) -> f32 {
        let (body, gap, pad) = (m.size(TypeRole::Body), m.gap(Space::Md), m.gap(Space::Md));
        let mut y = 0.0;
        // a start that was cancelled is still with the port (`bg.rs`): say why a press does nothing for a moment
        if self.port.is_away() {
            y = para(c, m, 0.0, y, view_w, TypeRole::Small, th.muted, TextStyle::Regular, "Finishing the request that was stopped…", 1) + gap;
        }
        // a writing model has to exist before anything can be written
        if let Err(why) = self.ready.clone() {
            let lines = wrap(c, body, TextStyle::Regular, &why, view_w - BOTH_SIDES * pad);
            let h = BOTH_SIDES * pad + lines.len() as f32 * m.leading(body);
            widgets::surface(c, th, m, Rect::new(0.0, y, view_w, h), th.card, Radius::Md, false);
            let ny = para(c, m, pad, y + pad, view_w - BOTH_SIDES * pad, TypeRole::Body, th.amber, TextStyle::Regular, &why, lines.len());
            y = ny + pad + gap;
            // one sentence, and the way out: a button that opens Settings on the Models page
            y = self.draw_buttons(c, th, m, 0.0, y, view_w, &[("Open Settings > Models".to_string(), A_SETTINGS, None)], false) + gap;
        }
        if view_w >= WIDE_MIN {
            return self.draw_write_wide(c, th, m, y, view_w, view_h, origin);
        }
        y = self.group(c, th, m, 0.0, y, view_w, "Your idea");
        self.idea.min_rows = BOX_ROWS;
        self.idea.max_rows = BOX_ROWS;
        let h = self.idea.height(c, m, view_w);
        let r = self.idea.draw(c, th, m, Rect::new(0.0, y, view_w, h));
        if self.idea.line_count() > BOX_ROWS {
            self.route.region(REGION_TEXT, Rect::new(origin.0 + r.x, origin.1 + r.y, r.w, r.h));
        }
        y += h + gap;
        y = self.draw_groups(c, th, m, 0.0, y, view_w);
        let items = self.setting_labels();
        y = self.draw_buttons(c, th, m, 0.0, y, view_w, &items, false) + gap;
        y = self.draw_hints(c, th, m, 0.0, y, view_w);
        self.draw_buttons(c, th, m, 0.0, y, view_w, &Self::action_items(), true) + gap
    }

    /// The wide Write screen, like the IDE: a settings panel of a fixed readable width on the left (the option chips, the language and the model), and the main
    /// pane on the right (the idea box that fills the height, the hints, the buttons that make the story).
    #[allow(clippy::too_many_arguments)]
    fn draw_write_wide(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, top: f32, view_w: f32, view_h: f32, origin: (f32, f32)) -> f32 {
        let (gap, pad) = (m.gap(Space::Md), m.gap(Space::Md));
        let panel_w = m.em(PANEL_EM).min(view_w * PANEL_SHARE);
        let (main_x, main_w) = (panel_w + gap, view_w - panel_w - gap);
        let (inner_l, inner_r) = ((panel_w - BOTH_SIDES * pad).max(0.0), (main_w - BOTH_SIDES * pad).max(0.0));
        let head = m.leading(m.size(TypeRole::Small)) + m.gap(Space::Xs);

        // the left panel: its content height first, so the panel can be drawn behind it
        let items = self.setting_labels();
        let labels: Vec<String> = items.iter().map(|i| i.0.clone()).collect();
        let left_h = pad + head + self.chips_height(c, m, inner_l) + Self::chip_rects(c, m, &labels, 0.0, 0.0, inner_l).1 + pad;

        // the right pane: the idea box takes the height that the hints and the buttons leave
        let hint_labels: Vec<String> = self.hints.iter().map(|h| format!("{}: {} \u{b7} remove", h.kind, h.value)).collect();
        let hints_h = if hint_labels.is_empty() { 0.0 } else { head + Self::chip_rects(c, m, &hint_labels, 0.0, 0.0, inner_r).1 + gap };
        let btn_labels: Vec<String> = Self::action_items().into_iter().map(|i| i.0).collect();
        let buttons_h = Self::chip_rects(c, m, &btn_labels, 0.0, 0.0, inner_r).1;
        let fixed = pad + head + hints_h + gap + buttons_h + pad;
        self.idea.min_rows = BOX_ROWS;
        self.idea.max_rows = BOX_ROWS;
        let base_h = self.idea.height(c, m, inner_r);
        let room = (view_h - top - fixed).max(base_h);
        self.idea.max_rows = BOX_ROWS + 1;
        self.idea.min_rows = BOX_ROWS + 1;
        let row_h = (self.idea.height(c, m, inner_r) - base_h).max(1.0);
        let rows = BOX_ROWS + ((room - base_h) / row_h).floor().max(0.0) as usize;
        self.idea.min_rows = rows;
        self.idea.max_rows = rows;
        let idea_h = self.idea.height(c, m, inner_r);
        let right_h = fixed + idea_h + gap;

        let panel_h = left_h.max(right_h).max(view_h - top);
        let (lp, rp) = (Rect::new(0.0, top, panel_w, panel_h), Rect::new(main_x, top, main_w, panel_h));
        widgets::panel(c, th, m, lp);
        widgets::panel(c, th, m, rp);

        let mut ly = top + pad;
        ly = self.draw_groups(c, th, m, pad, ly, inner_l);
        ly = self.draw_buttons(c, th, m, pad, ly, inner_l, &items, false);
        let _ = ly;

        let mut ry = top + pad;
        ry = self.group(c, th, m, main_x + pad, ry, inner_r, "Your idea");
        let r = self.idea.draw(c, th, m, Rect::new(main_x + pad, ry, inner_r, idea_h));
        if self.idea.line_count() > rows {
            self.route.region(REGION_TEXT, Rect::new(origin.0 + r.x, origin.1 + r.y, r.w, r.h));
        }
        ry += idea_h + gap;
        ry = self.draw_hints(c, th, m, main_x + pad, ry, inner_r);
        self.draw_buttons(c, th, m, main_x + pad, ry, inner_r, &Self::action_items(), true);
        top + panel_h
    }

    /// The suggestions taken from the idea, as chips that remove themselves: the new `y` (unchanged when there are none).
    fn draw_hints(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, x: f32, y: f32, w: f32) -> f32 {
        if self.hints.is_empty() {
            return y;
        }
        let gap = m.gap(Space::Md);
        let ny = para(c, m, x, y, w, TypeRole::Small, th.muted, TextStyle::Bold, "Suggested from your idea", 1) + m.gap(Space::Xs);
        let labels: Vec<String> = self.hints.iter().map(|h| format!("{}: {} \u{b7} remove", h.kind, h.value)).collect();
        let items: Vec<(String, u32, Option<&'static str>)> = labels.into_iter().enumerate().map(|(i, l)| (l, A_HINT + i as u32, None)).collect();
        self.draw_buttons(c, th, m, x, ny, w, &items, false) + gap
    }

    fn draw_library(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, view_w: f32) -> f32 {
        let (gap, pad) = (m.gap(Space::Sm), m.gap(Space::Md));
        let mut y = 0.0;
        self.row_at.clear();
        if self.library.is_empty() {
            let words = "No stories yet. Write one on the Write tab, then press Save story to keep it here.";
            return para(c, m, 0.0, y, view_w, TypeRole::Body, th.muted, TextStyle::Regular, words, MESSAGE_LINES) + gap;
        }
        let (title_sz, small) = (m.size(TypeRole::Body), m.size(TypeRole::Small));
        for (i, e) in self.library.clone().iter().enumerate() {
            let on = i == self.sel;
            let meta = format!("{} · {} · {} · {} words{}", e.genre, e.audience, e.language, e.words, if e.favourite { " · favourite" } else { "" });
            let h = BOTH_SIDES * pad + m.leading(title_sz) + m.leading(small);
            let r = Rect::new(0.0, y, view_w, h);
            widgets::surface(c, th, m, r, th.card, Radius::Md, on);
            if on {
                c.rrect(Rect::new(r.x, r.y, m.gap(Space::Xs), r.h), m.gap(Space::Xs) / BOTH_SIDES, th.accent);
            }
            let title = fit(c, title_sz, &e.title, TextStyle::Bold, view_w - BOTH_SIDES * pad);
            c.text(pad, y + pad, title_sz, th.text, &title, TextStyle::Bold);
            let meta_fit = fit(c, small, &meta, TextStyle::Regular, view_w - BOTH_SIDES * pad);
            c.text(pad, y + pad + m.leading(title_sz), small, th.muted, &meta_fit, TextStyle::Regular);
            c.hit(r, Hit::new(A_ROW + i as u32, e.title.clone(), Role::ListItem).with_value(meta).with_state(if on { Hit::SELECTED } else { 0 }));
            self.row_at.push((y, h));
            y += h + gap;
        }
        y
    }

    fn draw_story(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, view_w: f32) -> f32 {
        let (gap, body) = (m.gap(Space::Md), m.size(TypeRole::Body));
        let mut y = 0.0;
        let writing = self.is_writing();
        // the model is being asked (`bg.rs`): the line with the seconds and Cancel; the toolbar comes with the story
        if let Some(v) = self.start_view() {
            let r = iyakki_ui_sdk::jobs::progress_row(c, th, m, Rect::new(0.0, y, view_w, 0.0), &v, Some(A_CANCEL_START));
            return r.bottom() + gap;
        }
        // the toolbar first, so it is in view (lane talesui: one row of icon buttons; its height does not change)
        y = self.draw_toolbar(c, th, m, y, view_w);

        // the sentence being said and the progress
        if self.job.is_some() {
            let s = self.sentence();
            if !s.is_empty() {
                y = para(c, m, 0.0, y, view_w, TypeRole::Body, th.accent, TextStyle::Bold, &s, SENTENCE_LINES) + m.gap(Space::Xs);
            }
            let status = match self.state.status {
                Reading::Paused => "Paused",
                Reading::Buffering => "Getting the next sentence ready",
                _ => "Reading",
            };
            let line = format!("{status} · sentence {} of {}", self.state.chunk + 1, self.state.chunks.max(1));
            y = para(c, m, 0.0, y, view_w, TypeRole::Small, th.muted, TextStyle::Regular, &line, 1);
            let bar = Rect::new(0.0, y + m.gap(Space::Xs), view_w, m.gap(Space::Md));
            c.rrect(bar, bar.h / BOTH_SIDES, th.well);
            let f = self.state.fraction.clamp(0.0, 1.0);
            if f > 0.0 {
                c.rrect(Rect::new(bar.x, bar.y, (bar.w * f).max(bar.h), bar.h), bar.h / BOTH_SIDES, th.accent);
            }
            c.hit(Rect::new(bar.x, bar.y, bar.w, bar.h.max(m.size(TypeRole::Small))), Hit::new(A_PROGRESS, "Reading progress", Role::Text).with_value(format!("{} percent", (f * PERCENT).round())));
            y = bar.bottom() + gap;
            y = self.draw_level(c, th, m, y, view_w);
        }

        // the story
        self.lit_at.set(None);
        let Some(o) = self.open.as_ref() else { return y };
        if writing {
            let words = o.story.words();
            let line = if words == 0 { "The model is writing…".to_string() } else { format!("The model is writing… {words} words so far") };
            y = para(c, m, 0.0, y, view_w, TypeRole::Small, th.muted, TextStyle::Regular, &line, 1) + m.gap(Space::Xs);
        }
        // F-SDK-3111: the first picture is the cover, above the title
        y = self.draw_cover(c, m, y, view_w);
        if !o.story.title.is_empty() {
            y = self.para_lit(c, th, m, y, view_w, TypeRole::Large, TextStyle::Bold, &o.story.title, 0) + gap;
        }
        let mut base = if o.story.title.is_empty() { 0 } else { o.story.title.chars().count() + 1 };
        for b in &o.story.blocks {
            let (role, style) = match b {
                iyakki_ui_sdk::tales::Block::Heading(_) => (TypeRole::Body, TextStyle::Bold),
                iyakki_ui_sdk::tales::Block::Para(_) => (TypeRole::Body, TextStyle::Regular),
            };
            y = self.para_lit(c, th, m, y, view_w, role, style, b.text(), base) + gap;
            base += b.text().chars().count() + 1;
        }
        if !o.story.partial.is_empty() {
            let lines = wrap(c, body, TextStyle::Regular, &o.story.partial, view_w).len();
            y = para(c, m, 0.0, y, view_w, TypeRole::Body, th.muted, TextStyle::Regular, &o.story.partial, lines.max(1)) + gap;
        }
        self.draw_pictures(c, th, m, y, view_w)
    }
}

impl UiApp for TalesApp {
    fn tool_specs(&self) -> Vec<iyakki_ui_sdk::assistant::ToolSpec> {
        tool_specs()
    }
    fn declaration(&self) -> iyakki_ui_sdk::declare::AppDecl {
        declaration()
    }
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        TalesApp::run_tool(self, tool, args_json)
    }
    /// KI-24300: `story:<id>` puts a saved story on the page (the core saved it a moment ago, so the library is read again first); anything else is not for Tales.
    fn open_item(&mut self, item: &str) {
        let Some(id) = item.strip_prefix("story:") else { return };
        if self.port.is_away() {
            return;
        }
        self.look();
        if let Some(i) = self.library.iter().position(|e| e.id == id) {
            self.sel = i;
            self.open_entry(i);
        }
    }
    fn take_request(&mut self) -> Option<(String, String)> {
        self.request.take()
    }

    fn id(&self) -> &'static str {
        ID
    }

    fn title(&self) -> String {
        "Tales".into()
    }

    fn hint(&self) -> String {
        HINT.into()
    }

    fn help(&self) -> Vec<String> {
        HELP.iter().map(|s| s.to_string()).collect()
    }

    /// The keyboard walk (F-SDK-284, F-SDK-7495, lane W4-W2 2026-12-02): Tab and Shift+Tab move a focus ring over the buttons and tabs, Enter or Space press the
    /// focused one. Key decision: Tab used to put the keyboard in the idea box, the same as `e` and Enter, which stay. While the box has the keyboard (wants_keyboard) the walk is not offered. Remove this method (and the test `the_keyboard_walk_reaches_every_button_and_tab`) to turn the walk off.
    fn wants_walk(&self) -> bool {
        true
    }

    fn wants_keyboard(&self) -> bool {
        (self.on_write_tab() && self.idea.wants_keyboard() && self.dlg.is_none() && !self.picker.is_open()) || self.form.is_some() || self.picker.is_open()
    }

    fn wants_hover(&self) -> bool {
        true
    }

    /// The bar of a story that is being asked for moves on its own (`bg.rs`).
    fn wants_frames(&self) -> bool {
        self.port.is_away()
    }

    fn wants_all_keys(&self) -> bool {
        true
    }

    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        self.route.track(ev, cx.hover.at);
        if self.port.is_away() {
            // the port is with a job (`bg.rs`): nothing here may ask it. The heartbeat looks for its return; Cancel, Back and Esc give the start up; the page scrolls.
            match ev {
                UiEvent::Tick => {
                    self.tip.update(cx.hover.action, cx.hover.at);
                    self.tip.tick();
                    self.poll_start();
                }
                UiEvent::Action(A_CANCEL_START) | UiEvent::Action(A_BACK) | UiEvent::Action(A_STOP_WRITE) | UiEvent::Key(UiKey::Esc) => self.cancel_start(),
                UiEvent::Action(A_DISMISS) => self.msg = None,
                UiEvent::Action(a) if self.scroll.owns(*a) => {
                    self.scroll.action(*a);
                }
                UiEvent::Wheel(_) | UiEvent::Gesture(_) | UiEvent::Pointer(_) => self.scroll_event(ev),
                _ => {}
            }
            return Flow::Stay;
        }
        if matches!(ev, UiEvent::Tick) {
            self.tip.update(cx.hover.action, cx.hover.at);
            self.tip.tick();
            if self.pending {
                self.load();
            }
            self.poll();
            self.idea.event(ev);
            if self.last_look.is_none_or(|t| cx.now_ms.saturating_sub(t) >= LOOK_MS) {
                // the first beat only starts the clock: the library was looked at when the app was made
                if self.last_look.is_some() && self.view == View::Home && !self.idea.focus() {
                    self.look();
                }
                self.last_look = Some(cx.now_ms);
            }
            return Flow::Stay;
        }
        if self.picker.is_open() {
            return self.picker_event(ev);
        }
        if self.form.is_some() {
            return self.form_event(ev);
        }
        if self.dlg.is_some() {
            return self.dialog_event(ev);
        }
        match ev {
            UiEvent::Action(a) if self.extras_action(*a) => {}
            UiEvent::Key(k) => return self.key(*k, Mods::NONE),
            UiEvent::KeyMod(k, m) => return self.key(*k, *m),
            UiEvent::Text(t) => {
                if self.on_write_tab() {
                    self.idea.set_focus(true);
                    if self.idea.insert(t) {
                        self.after_box(Outcome::Edited);
                    }
                }
            }
            UiEvent::Action(A_DISMISS) => self.msg = None,
            UiEvent::Action(A_CREATE) => self.create(),
            UiEvent::Action(A_CLEAR) => {
                self.idea.clear();
                self.refresh_hints();
                self.msg = None;
            }
            UiEvent::Action(A_LANG) => self.open_languages(),
            UiEvent::Action(A_READ) => self.play(),
            UiEvent::Action(A_PAUSE) => self.pause_toggle(),
            UiEvent::Action(A_STOP_READ) => self.stop_reading(),
            UiEvent::Action(A_PREV_SENTENCE) => drop(self.seek_sentence(Some(-1))),
            UiEvent::Action(A_NEXT_SENTENCE) => drop(self.seek_sentence(Some(1))),
            UiEvent::Action(A_REPLAY) => drop(self.seek_sentence(None)),
            UiEvent::Action(A_SPEED) => self.step_speed(true),
            UiEvent::Action(A_VOICE) => self.next_voice(),
            UiEvent::Action(A_STOP_WRITE) => self.stop_writing(),
            UiEvent::Action(A_SAVE) => self.save(),
            UiEvent::Action(A_FAV) => self.favourite(),
            UiEvent::Action(A_PDF) => self.make_pdf(),
            UiEvent::Action(A_DELETE) => self.delete_chosen(),
            UiEvent::Action(A_BACK) => return self.back(),
            UiEvent::Action(a) if self.view == View::Home && self.tabs.owns(*a) => {
                self.tabs.action(*a);
                self.after_tab();
            }
            UiEvent::Action(a) if self.view == View::Home && *a >= A_ROW => {
                let i = (*a - A_ROW) as usize;
                self.sel = i.min(self.library.len().saturating_sub(1));
                self.open_entry(i);
            }
            UiEvent::Action(a) if self.view == View::Home && self.form_action(*a) => {}
            UiEvent::Action(a) if self.idea.owns(*a) => {
                let o = self.idea.event(ev);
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

        let big = m.size(TypeRole::Large);
        let head = fit(c, big, "Tales", TextStyle::Bold, width);
        c.text(x, y, big, th.text, &head, TextStyle::Bold);
        c.hit(Rect::new(x, y, width, m.leading(big)), Hit::new(0, head, Role::Text));
        y += m.leading(big) + gap;

        if self.view == View::Home {
            y += self.tabs.draw(c, &th, &m, Rect::new(x, y, width, 0.0)) + gap;
        }

        // the answer to the last action
        // the sentence of the banner (no model set up) is said once: the line above the page does not repeat it
        if let Some((text, good)) = self.msg.clone().filter(|(t, _)| self.ready.as_ref().err() != Some(t) || self.view != View::Home) {
            let top = y;
            y = para(c, &m, x, y, width, TypeRole::Small, if good { th.ok } else { th.err }, TextStyle::Regular, &text, MESSAGE_LINES);
            c.hit(Rect::new(x, top, width, (y - top).max(m.min_target())), Hit::new(A_DISMISS, "Dismiss message", Role::Button).with_value(text));
            y += gap;
        }

        // the page
        let room = Rect::new(x, y, width, (h - y - g).max(0.0));
        self.route.region(REGION_PAGE, room);
        let mut scroll = std::mem::replace(&mut self.scroll, ScrollArea::new(A_SCROLL));
        let which = (self.view.clone(), self.tabs.selected());
        scroll.draw(c, &th, &m, room, &mut |cc0, view| {
            let mut cc = HitClip::over(cc0, view, m.min_target());
            match which {
                (View::Story, _) => self.draw_story(&mut cc, &th, &m, view.w),
                (View::Home, 0) => self.draw_write(&mut cc, &th, &m, view.w, view.h, (room.x, room.y - view.top)),
                _ => self.draw_library(&mut cc, &th, &m, view.w),
            }
        });
        self.scroll = scroll;
        self.follow_lit();
        if let Some(d) = &self.dlg {
            d.run(cx.now_ms);
            d.draw(c, &th, &m, Rect::new(0.0, 0.0, w, h));
        }
        if let Some(f) = &self.form {
            f.run(cx.now_ms);
            f.draw(c, &th, &m, Rect::new(0.0, 0.0, w, h));
        }
        if self.picker.is_open() {
            self.picker.draw(c, &th, &m, Rect::new(0.0, 0.0, w, h));
        }
        self.tip.draw(c, &th, &m, Rect::new(0.0, 0.0, w, h));
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod bg_tests;
