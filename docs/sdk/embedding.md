# Embedding recipes

Seven components can sit inside your own layout. All have the same shape: a **port** the host hands you, a **view** you keep in your state, a **base action number**, and four things you do: `tick` in `Tick`, route `Action`, `Key`, `Text` and `Wheel` to the view, and `draw` in a rectangle. Every example below is a file in `recipes/`, compiled and run by `crates/iyakki-ui-sdk/tests/docs_recipes.rs`.

How the person's data stays safe: the port is the core's; the core limits what the view can reach (the files view sees the person's home folder only, no links, no hidden names), and it asks before any change.

## Chat (the assistant, with your own tools)

You give the view the tools your app offers. `ask = true` makes the person confirm each call on a card; the core logs it. Run the tool when `tick()` returns an invocation and `answer` it. Use `set_context` to tell the assistant what the person is looking at. Test with `SharedAssistant` (a scripted port with the core's approval rules).

<!-- snippet: embed_chat.rs -->
```rust
use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::assistant::{AssistantPort, ContextItem, ContextKind, SessionConfig, ToolSpec};
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::chatview::ChatView;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::toolargs::Args;

const CHAT: u32 = 200; // the view owns CHAT .. CHAT + chatview::ACTIONS

pub struct ChatApp {
    chat: ChatView,
    pub notes: Vec<String>,
}

impl ChatApp {
    pub fn new(port: Box<dyn AssistantPort>) -> ChatApp {
        let tools = vec![
            // true: the person must allow each call on a card (anything that changes data asks)
            ToolSpec::new("add_note", "Add one note.", r#"{"type":"object","properties":{"text":{"type":"string"}},"required":["text"]}"#, true),
            ToolSpec::new("list_notes", "List the notes.", r#"{"type":"object"}"#, false),
        ];
        let cfg = SessionConfig { conversation: "notes".into(), title: "Notes".into(), tools, ..SessionConfig::default() };
        ChatApp { chat: ChatView::new(port, cfg, CHAT), notes: Vec::new() }
    }
}

impl UiApp for ChatApp {
    fn id(&self) -> &'static str { "chat-demo" }
    fn title(&self) -> String { "Chat demo".into() }
    fn wants_keyboard(&self) -> bool { self.chat.wants_keyboard() }
    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        match ev {
            UiEvent::Tick => {
                for inv in self.chat.tick() {
                    let result = match inv.tool.as_str() {
                        "add_note" => Args::parse(&inv.args).ok().and_then(|a| a.str("text").map(String::from)).map(|t| { self.notes.push(t); "added".to_string() }).ok_or_else(|| "give a text".to_string()),
                        _ => Ok(self.notes.join("; ")),
                    };
                    self.chat.answer(&inv, result);
                }
                self.chat.set_context(vec![ContextItem::new(ContextKind::Document, "Notes", &self.notes.join("\n"))]);
            }
            UiEvent::Action(a) if self.chat.owns(*a) => { self.chat.action(*a); }
            UiEvent::Text(t) => { self.chat.text(t); }
            UiEvent::Key(k) => { if !self.chat.key(*k) && *k == UiKey::Esc { return Flow::Back; } }
            UiEvent::Wheel(n) => self.chat.wheel(*n),
            _ => {}
        }
        Flow::Stay
    }
    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let m = cx.metrics();
        let g = m.gutter();
        self.chat.draw(c, cx.colors(), &m, Rect::new(g, g, w - 2.0 * g, h - 2.0 * g));
    }
}
```
<!-- /snippet -->

## Browser

The core opens a session for the view and checks every address. The app draws its own chrome (address field, back, reload) around the page; the view draws the page. When the person has embedded views switched off, the view says so in words.

<!-- snippet: embed_browser.rs -->
```rust
use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::browser::{BrowserPort, BrowserView};
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;

const WEB: u32 = 10_000; // a BrowserView takes WEB .. WEB + browser::ACTION_SPAN

pub struct WebApp {
    web: BrowserView,
    started: bool,
    start_url: String,
}

impl WebApp {
    pub fn new(port: Box<dyn BrowserPort>, url: &str) -> WebApp {
        WebApp { web: BrowserView::new(port, WEB), started: false, start_url: url.to_string() }
    }
}

impl UiApp for WebApp {
    fn id(&self) -> &'static str { "web-demo" }
    fn title(&self) -> String { "Web demo".into() }
    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        if let UiEvent::Tick = ev {
            if !self.started {
                self.started = true;
                self.web.load_url(&self.start_url); // the core checks the address and the person's rules
            }
            self.web.refresh();
        }
        if !self.web.event(ev) {
            if let UiEvent::Key(UiKey::Esc) = ev { return Flow::Back; }
        }
        Flow::Stay
    }
    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let g = cx.metrics().gutter();
        self.web.draw(c, cx, Rect::new(g, g, w - 2.0 * g, h - 2.0 * g));
    }
}
```
<!-- /snippet -->

## Files

The person's home folder, listed and read as text. The view hands you the file the person chose once through `take_opened()`. Changing files (a new folder, rename, delete) goes through the core's approvals.

<!-- snippet: embed_files.rs -->
```rust
use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::files::FilesPort;
use iyakki_ui_sdk::filesview::{self, FilesView};
use iyakki_ui_sdk::geom::Rect;

const FILES: u32 = 100; // the view owns the numbers FILES .. FILES + filesview::ACTIONS

pub struct FilesApp {
    files: FilesView,
}

impl FilesApp {
    /// `port` is the core's file port on a device, `MemFiles` in a test or the preview.
    pub fn new(port: Box<dyn FilesPort>) -> FilesApp {
        FilesApp { files: FilesView::new(port, FILES) }
    }
}

impl FilesApp {
    /// Close the text the person opened (for example when an assistant tool asks for it).
    pub fn close_preview(&mut self) {
        self.files.close();
    }
}

impl UiApp for FilesApp {
    fn id(&self) -> &'static str { "files-demo" }
    fn title(&self) -> String { "Files demo".into() }
    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        match ev {
            UiEvent::Tick => self.files.tick(),
            UiEvent::Action(a) if self.files.owns(*a) => { self.files.action(*a); }
            UiEvent::Wheel(n) => self.files.wheel(*n),
            UiEvent::Key(k) => {
                if !self.files.key(*k) && *k == UiKey::Esc { return Flow::Back; }
            }
            _ => {}
        }
        Flow::Stay
    }
    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let m = cx.metrics();
        let g = m.gutter();
        self.files.draw(c, cx.colors(), &m, Rect::new(g, g, w - 2.0 * g, h - 2.0 * g));
        let _ = filesview::ACTIONS;
    }
}
```
<!-- /snippet -->

## Terminal

The IYAKKI command line, under the person's own policy. A command that changes something shows a question and waits for the person.

<!-- snippet: embed_terminal.rs -->
```rust
use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::terminal::TerminalPort;
use iyakki_ui_sdk::terminalview::TerminalView;

const TERM: u32 = 300; // TerminalView uses TERM .. TERM + terminalview::ACTIONS

pub struct TerminalApp {
    term: TerminalView,
}

impl TerminalApp {
    pub fn new(port: Box<dyn TerminalPort>) -> TerminalApp {
        TerminalApp { term: TerminalView::new(port, TERM) }
    }
}

impl UiApp for TerminalApp {
    fn id(&self) -> &'static str { "terminal-demo" }
    fn title(&self) -> String { "Terminal demo".into() }
    fn wants_keyboard(&self) -> bool { self.term.wants_keyboard() }
    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        match ev {
            UiEvent::Tick => self.term.tick(),
            UiEvent::Action(a) if self.term.owns(*a) => { self.term.action(*a); }
            UiEvent::Text(t) => { self.term.text(t); }
            UiEvent::Wheel(n) => self.term.wheel(*n),
            UiEvent::Key(k) => { if !self.term.key(*k) && *k == UiKey::Esc { return Flow::Back; } }
            _ => {}
        }
        Flow::Stay
    }
    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let m = cx.metrics();
        let g = m.gutter();
        self.term.draw(c, cx.colors(), &m, Rect::new(g, g, w - 2.0 * g, h - 2.0 * g));
    }
}
```
<!-- /snippet -->

## Editor

A text editor with undo, highlighting and a review of the assistant's edit proposals. It has no port: it edits text you give it. Saving is a request the app answers (`take_save`); where the text goes is the app's decision, through a port.

<!-- snippet: embed_editor.rs -->
```rust
use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::editorview::EditorView;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;

const EDIT: u32 = 400; // EditorView uses EDIT .. EDIT + editorview::ACTIONS

pub struct EditorApp {
    editor: EditorView,
    /// What the person saved (the app decides where it goes: through a port, never a file).
    pub saved: Option<(String, String)>,
}

impl EditorApp {
    pub fn new(path: &str, text: &str) -> EditorApp {
        let mut editor = EditorView::new(EDIT);
        let _ = editor.load(path, text); // Err: too big or binary, the view shows the sentence
        EditorApp { editor, saved: None }
    }
}

impl UiApp for EditorApp {
    fn id(&self) -> &'static str { "editor-demo" }
    fn title(&self) -> String { "Editor demo".into() }
    fn wants_keyboard(&self) -> bool { self.editor.wants_keyboard() }
    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        match ev {
            UiEvent::Action(a) if self.editor.owns(*a) => { self.editor.action(*a); }
            UiEvent::Text(t) => { self.editor.text_in(t); }
            UiEvent::Wheel(n) => self.editor.wheel(*n),
            UiEvent::Key(k) => { if !self.editor.key(*k) && *k == UiKey::Esc { return Flow::Back; } }
            _ => {}
        }
        if let Some(s) = self.editor.take_save() {
            self.saved = Some(s);
            self.editor.mark_saved();
        }
        Flow::Stay
    }
    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let m = cx.metrics();
        let g = m.gutter();
        self.editor.draw(c, cx.colors(), &m, Rect::new(g, g, w - 2.0 * g, h - 2.0 * g));
    }
}
```
<!-- /snippet -->

## Audio and media

Sound files of the person's home folder and stream addresses (the person is asked first). `MemMedia` is the fake: `put_file`, `advance(ms)` moves its clock, `calls()` lists what the view asked. Video is `MediaView` over the same port (see reference/media.md; frames reach the screen as images through the core).

<!-- snippet: embed_audio.rs -->
```rust
use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::audioview::AudioView;
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::media::{MediaPort, Source};

const AUDIO: u32 = 500; // AudioView uses AUDIO .. AUDIO + audioview::ACTIONS

pub struct PlayerApp {
    audio: AudioView,
}

impl PlayerApp {
    pub fn new(port: Box<dyn MediaPort>) -> PlayerApp {
        PlayerApp { audio: AudioView::new(port, AUDIO) }
    }
    /// Play a file of the person's home folder (the name the port listed). A stream address asks the person first.
    pub fn play(&mut self, name: &str) {
        self.audio.open(Source::Home(name.to_string()), name);
    }
}

impl UiApp for PlayerApp {
    fn id(&self) -> &'static str { "player-demo" }
    fn title(&self) -> String { "Player demo".into() }
    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        match ev {
            UiEvent::Tick => self.audio.tick(),
            UiEvent::Action(a) if self.audio.owns(*a) => { self.audio.action(*a); }
            UiEvent::Wheel(n) => self.audio.wheel(*n),
            UiEvent::Key(k) => { if !self.audio.key(*k) && *k == UiKey::Esc { return Flow::Back; } }
            _ => {}
        }
        Flow::Stay
    }
    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let m = cx.metrics();
        let g = m.gutter();
        self.audio.draw(c, cx.colors(), &m, Rect::new(g, g, w - 2.0 * g, h - 2.0 * g));
    }
}
```
<!-- /snippet -->

## Phone

Messages, calls and the person's allowed numbers over the phone they chose in Settings, Bluetooth (rows F-NET-32 to F-NET-39). Little text, one thing per screen. Nothing is sent, dialled, added or removed before the person answers a card; a number in the person's list is one tap ("Yes, send"), a number that is not says so and offers "Send once" and "Add to my list" (which sends nothing and opens the add screen). The text of a message is data from outside: it is drawn on one line and nothing in it can press a button. The port never keeps a text; the core writes the audit line with the length only. Test with `MemPhone` (`demo`, `sent`, `dialled`, `once`, `log`).

<!-- snippet: embed_phone.rs -->
```rust
use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::phone::PhonePort;
use iyakki_ui_sdk::phoneview::PhoneView;

const PHONE: u32 = 100; // the view owns the numbers PHONE .. PHONE + phoneview::ACTIONS

pub struct PhoneApp {
    phone: PhoneView,
}

impl PhoneApp {
    /// `port` is the core's phone port on a device (the person's chosen phone), `MemPhone` in a test or the preview.
    pub fn new(port: Box<dyn PhonePort>) -> PhoneApp {
        PhoneApp { phone: PhoneView::new(port, PHONE) }
    }
}

impl UiApp for PhoneApp {
    fn id(&self) -> &'static str { "phone-demo" }
    fn title(&self) -> String { "Phone demo".into() }
    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        match ev {
            // reads the phone when it is due; the view has no clock of its own
            UiEvent::Tick => self.phone.tick_at(cx.now_ms),
            UiEvent::Action(a) if self.phone.owns(*a) => { self.phone.action(*a); }
            UiEvent::Wheel(n) => self.phone.wheel(*n),
            UiEvent::Text(t) => { self.phone.text(t); }
            // the view uses Esc to answer No, leave a field and go up a screen; at the top it is the app's
            UiEvent::Key(k) => { if !self.phone.key(*k) && *k == UiKey::Esc { return Flow::Back; } }
            _ => {}
        }
        Flow::Stay
    }
    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let m = cx.metrics();
        let g = m.gutter();
        self.phone.draw(c, cx.colors(), &m, Rect::new(g, g, w - 2.0 * g, h - 2.0 * g));
    }
}
```
<!-- /snippet -->

## Stereo depth

The distance of things, marks with distances, and a top-down road map from a stereo camera. The view never opens a camera: the pictures come from a camera view the person already allowed (put a `CameraView` beside it); without one it draws the port's sentence. Every number is drawn with its error and, until the person calibrates, the words "estimate only". Test with `MemStereo` (`add_pair`, `set_frame`, `set_reading`, `set_map`, `set_open`, `calls`).

<!-- snippet: embed_stereo.rs -->
```rust
use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::UiEvent;
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::stereo::StereoPort;
use iyakki_ui_sdk::stereoview::StereoView;

const STEREO: u32 = 700; // the view uses STEREO .. STEREO + stereoview::ACTIONS

pub struct DepthApp {
    depth: StereoView,
    now_ms: u64,
}

impl DepthApp {
    pub fn new(port: Box<dyn StereoPort>) -> DepthApp {
        // the pictures come from a camera view the person allowed (a CameraView beside this one); without it the view says so
        DepthApp { depth: StereoView::new(port, STEREO), now_ms: 0 }
    }
}

impl UiApp for DepthApp {
    fn id(&self) -> &'static str { "depth-demo" }
    fn title(&self) -> String { "Depth demo".into() }
    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        match ev {
            UiEvent::Tick => { self.now_ms += 33; self.depth.tick(self.now_ms); }
            UiEvent::Action(a) if self.depth.owns(*a) => { self.depth.action(*a); }
            UiEvent::Gesture(g) => { self.depth.gesture(g); }
            UiEvent::Wheel(n) => { self.depth.wheel(*n); }
            _ => {}
        }
        Flow::Stay
    }
    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let m = cx.metrics();
        let g = m.gutter();
        self.depth.draw(c, cx.colors(), &m, Rect::new(g, g, w - 2.0 * g, h - 2.0 * g));
    }
}
```
<!-- /snippet -->

## Camera

Live pictures from the cameras the person may watch. Nothing is pulled before the person allows it on the consent card; a snapshot asks every time; the owner's motion zones are drawn read only. Pictures are never queued (the view asks for the newest). Test with `MemCameras` (`add`, `push_solid`, `pulled`, `snapshots`, `audit`).

<!-- snippet: embed_camera.rs -->
```rust
use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::cameras::CameraPort;
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::cameraview::{CameraView, ViewConfig};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;

const CAM: u32 = 600; // the view uses CAM .. CAM + cameraview::ACTIONS

pub struct DoorbellApp {
    cams: CameraView,
    now_ms: u64,
}

impl DoorbellApp {
    pub fn new(port: Box<dyn CameraPort>) -> DoorbellApp {
        // the person sees a consent card (Allow, Deny) before any picture is pulled
        let cfg = ViewConfig { label: "Doorbell panel".into(), ..ViewConfig::default() };
        DoorbellApp { cams: CameraView::new(port, cfg, CAM), now_ms: 0 }
    }
}

impl UiApp for DoorbellApp {
    fn id(&self) -> &'static str { "doorbell-demo" }
    fn title(&self) -> String { "Doorbell demo".into() }
    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        match ev {
            UiEvent::Tick => { self.now_ms += 33; self.cams.tick(self.now_ms); } // about 30 ticks a second
            UiEvent::Action(a) if self.cams.owns(*a) => { self.cams.action(*a); }
            UiEvent::Key(k) => { if !self.cams.key(*k) && *k == UiKey::Esc { self.cams.close(); return Flow::Back; } }
            _ => {}
        }
        Flow::Stay
    }
    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let m = cx.metrics();
        let g = m.gutter();
        self.cams.draw(c, cx.colors(), &m, Rect::new(g, g, w - 2.0 * g, h - 2.0 * g));
    }
}
```
<!-- /snippet -->

### What an app calls for camera consent (one behaviour in every app)

Nothing beyond the view: build a `CameraView` over a `CameraPort` (the shell gives `CoreCameraPort`, named with the app's id) and forward actions and keys as above. The card is the view's: Allow while this app is open (default, `y`), Allow for this session (`r`), Allow just this once (`o`), Always allow this app (`a`) and Deny (`n`). The same words, order and keys appear in the Camera app, the Stereo app, the Settings page and any SDK app, and an app has no code of its own for any of it; do not draw your own camera question. The core keeps the answers per app and camera ids (Always until revoked in Settings, Camera privacy; This session until sign-out or restart; While open until the app closes, which the port reports when it is dropped; Just this once not at all). `CameraView::grants()` and `remove_grant(app)` list and take back; the chat tools are `camera_consent_status`, `camera_consent_set` and `camera_consent_revoke`. In tests use `MemCameras` (`set_legacy`, `sign_out`, `app_closed`, `audit`). A snapshot, a recording and a move always ask on their own card.


## The shell side

On a device the ports are made by an adapter in `crates/iyakki-apps/src/apps/` (`CoreFilesPort`, `sdk_browser.rs`, `sdk_media.rs`): the SDK port over `cx.core.*()`, bound to the person and the app. Your app does not write that adapter unless you add a new component; see `.claude/skills/iyakki-sdk-component`.

## The model chooser, configured by the app

One widget, `ModelPicker`, is the chooser of every app that picks a model. The app hands it a `ModelPickerConfig` at run time: `chat_config()` below is the chat window (the Auto row, the smart agents with their models folded under them, the models); `settings_config()` is a settings page that lists only the models. A tap on a smart agent's row folds or unfolds it (it picks nothing, so a touch user reaches the agent's models); the `Use this agent` button under the tree picks the agent (its words come from `ModelPickerConfig::use_agent_words`); Enter on an agent row still picks it, and Right and Left fold and unfold it. `configure` may be called while the dialog is open: the list refreshes and the search text and the cursor stay. The file is `recipes/model_picker.rs`, compiled and run by `crates/iyakki-ui-sdk/tests/docs_recipes.rs`.

<!-- snippet: model_picker.rs -->
```rust
use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::assistant::Choice;
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::UiEvent;
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::modelpicker::{ModelPicker, Pick};
use iyakki_ui_sdk::modelpickercfg::{Kind, ModelPickerConfig, SmartAgent};

const PICKER: u32 = 300; // the picker owns PICKER .. PICKER + modelpicker::ACTIONS

/// A chat window's chooser: the Auto row (the router picks), the smart agents with their models folded under them, and the models.
pub fn chat_config() -> ModelPickerConfig {
    ModelPickerConfig::default()
        .with_title("Choose the model for the next message")
        .with_kinds(&[Kind::Auto, Kind::Agents, Kind::Models])
        .with_router(true, &["default"])
        .add_agent(SmartAgent::claude_code())
        .add_agent(SmartAgent::copilot().disabled("Sign in to GitHub Copilot in Settings first"))
}

/// A settings page's chooser: the models only, with no default row of its own and no row that opens Settings (it is already there).
pub fn settings_config() -> ModelPickerConfig {
    ModelPickerConfig::default().with_kinds(&[Kind::Models]).settings(false)
}

fn choices() -> Vec<Choice> {
    vec![
        Choice { id: "default".into(), label: "Settings model".into(), ..Default::default() },
        Choice { id: "claude/sonnet".into(), label: "Claude \u{b7} Sonnet 5.5".into(), provider: "Claude".into(), name: "Sonnet 5.5".into(), context: 200_000, cost: "$3 per million".into(), sign_in: false },
        Choice { id: "gpt/mini".into(), label: "GPT \u{b7} Mini".into(), provider: "GPT".into(), name: "Mini".into(), context: 128_000, ..Default::default() },
    ]
}

/// The app keeps the picker and the pick. The core's choices come from the app's own port in a real app; here they are fixed.
pub struct PickerApp {
    pub picker: ModelPicker,
    pub picked: Option<Pick>,
}

impl PickerApp {
    pub fn new(cfg: ModelPickerConfig) -> PickerApp {
        let mut picker = ModelPicker::new(PICKER);
        picker.configure(cfg);
        picker.open(&choices(), 1);
        PickerApp { picker, picked: None }
    }

    pub fn chat() -> PickerApp {
        PickerApp::new(chat_config())
    }

    pub fn settings() -> PickerApp {
        PickerApp::new(settings_config())
    }
}

impl UiApp for PickerApp {
    fn id(&self) -> &'static str {
        "model-picker-demo"
    }
    fn title(&self) -> String {
        "Model picker".into()
    }
    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        match ev {
            UiEvent::Action(a) => {
                self.picker.action(*a);
            }
            UiEvent::Key(k) => {
                self.picker.key(*k);
            }
            UiEvent::Text(t) => self.picker.text(t),
            UiEvent::Wheel(n) => self.picker.wheel(*n),
            _ => {}
        }
        // a pick comes back once; a several choice returns take_picks() instead
        if let Some(p) = self.picker.take_pick() {
            self.picked = Some(p);
        }
        Flow::Stay
    }
    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let (th, m) = (cx.colors(), cx.metrics());
        if self.picker.is_open() {
            self.picker.draw(c, th, &m, Rect::new(0.0, 0.0, w, h));
        }
    }
}
```
<!-- /snippet -->

## The Jobs strip

A pane can show the person's detached jobs (work that goes on after its window closes) with `JobsView`. Give it a run-log port: the view lists the jobs, opens a job's log on Enter or a tap, and stops a job through the port's `stop`, whose answer the view shows. Esc closes an open log first, then leaves the strip. The view reads the jobs on the host's clock only while the strip is shown, so a hidden strip asks the core for nothing.

The example below is a whole app with the strip. The recipe is compiled and driven at three sizes by the docs test.

<!-- snippet: jobs_strip.rs -->
```rust
use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::jobsview::JobsView;
use iyakki_ui_sdk::runlog::RunLogPort;

const JOBS: u32 = 300; // the strip owns JOBS and the action numbers above it

pub struct JobsApp {
    jobs: JobsView,
}

impl JobsApp {
    /// The host hands the app a run-log port: the person's own detached jobs, as the core lists them.
    pub fn new(port: Box<dyn RunLogPort>) -> JobsApp {
        JobsApp { jobs: JobsView::new(port, JOBS) }
    }
}

impl UiApp for JobsApp {
    fn id(&self) -> &'static str { "jobs-demo" }
    fn title(&self) -> String { "Jobs demo".into() }
    fn wants_keyboard(&self) -> bool { self.jobs.open_log().is_some() }
    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        match ev {
            // the clock is read here; the strip asks the core only while it is drawn
            UiEvent::Tick => self.jobs.tick(cx.now_ms),
            UiEvent::Action(a) => { self.jobs.action(*a); }
            UiEvent::Key(k) => {
                // Esc closes an open log first; the strip keeps the key when it used it
                if !self.jobs.key(*k) && *k == UiKey::Esc {
                    return Flow::Back;
                }
            }
            _ => {}
        }
        Flow::Stay
    }
    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let m = cx.metrics();
        let g = m.gutter();
        self.jobs.draw(c, cx.colors(), &m, Rect::new(g, g, w - 2.0 * g, h - 2.0 * g));
    }
}
```
<!-- /snippet -->
