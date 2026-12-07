//! The embedded views over their in-memory fakes: files, chat, browser, terminal, editor, audio and cameras.

use iyakki_ui_sdk::assistant::{ScriptedAssistant, SessionConfig, ToolSpec, Turn};
use iyakki_ui_sdk::audioview::AudioView;
use iyakki_ui_sdk::browser::{BrowserEvent, BrowserView, MemBrowser};
use iyakki_ui_sdk::canvas::{fit, Canvas, TextStyle};
use iyakki_ui_sdk::cameras::{CamInfo, CamStatus, MemCameras};
use iyakki_ui_sdk::cameraview::{CameraView, ViewConfig};
use iyakki_ui_sdk::chatview::ChatView;
use iyakki_ui_sdk::cx::{Hover, UiCx};
use iyakki_ui_sdk::editorview::EditorView;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::files::MemFiles;
use iyakki_ui_sdk::filesview::FilesView;
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::media::{MemMedia, Source};
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::terminal::MemTerminal;
use iyakki_ui_sdk::terminalview::TerminalView;
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::Space;
use iyakki_ui_sdk::widgets;

use super::{is_empty, is_error, is_long, Ctx, Demo, BASE, LONG_TEXT};

/// The narrowest the address field may get on the browser bar's one row, in text sizes; under it the bar wraps.
const ADDR_MIN_EM: f32 = 8.0;

pub fn make(id: &str, state: &str) -> Option<Box<dyn Demo>> {
    match id {
        "filesview" => Some(Box::new(FilesDemo::new(state))),
        "chatview" => Some(Box::new(ChatDemo::new(state))),
        "browserview" => Some(Box::new(BrowserDemo::new(state))),
        "terminalview" => Some(Box::new(TermDemo::new(state))),
        "editorview" => Some(Box::new(EditDemo::new(state))),
        "audioview" => Some(Box::new(AudioDemo::new(state))),
        "cameraview" => Some(Box::new(CamDemo::new(state))),
        _ => None,
    }
}

// ---- files ---------------------------------------------------------------------------------------------------------------------------------

struct FilesDemo {
    view: FilesView,
}

impl FilesDemo {
    fn new(state: &str) -> FilesDemo {
        let mut f = if is_error(state) { MemFiles::unavailable() } else { MemFiles::new() };
        if !is_error(state) && !is_empty(state) {
            f.put("Documents/Letters/Dear Sam.txt", "Dear Sam,\nthank you for the plant.\n");
            f.put("Documents/Budget.csv", "month,amount\njan,100\nfeb,120\n");
            f.put("Documents/Notes.md", "# Notes\n\n- one\n- two\n");
            f.put("Pictures/Beach.txt", "a picture in words");
            f.put("Readme.txt", "Welcome to the sample home folder.\n");
            // F-SDK-870 (lane S3): a longer folder, so the list scrolls in the bench like it does in a real home (the test drives it by wheel, trackpad and finger)
            for i in 1..=40 {
                f.put(&format!("Archive/Old letter {i:02}.txt"), "A letter kept for the sample.\n");
            }
        }
        FilesDemo { view: FilesView::new(Box::new(f), BASE) }
    }
}

impl Demo for FilesDemo {
    fn event(&mut self, ev: &UiEvent, cx: &mut Ctx) -> bool {
        let used = match ev {
            UiEvent::Tick => false,
            UiEvent::Wheel(n) => {
                self.view.wheel(*n);
                true
            }
            UiEvent::Gesture(g) => self.view.gesture(g),
            UiEvent::Action(a) if self.view.owns(*a) => {
                self.view.tick();
                self.view.action(*a)
            }
            UiEvent::Text(t) => self.view.text(t),
            UiEvent::Key(k) => self.view.key(*k),
            _ => false,
        };
        if let Some((p, _)) = self.view.take_opened() {
            cx.say(format!("opened {p}"));
        }
        used
    }

    fn tick(&mut self, _cx: &mut Ctx) {
        self.view.tick();
    }

    fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, _h: Hover, _cx: &UiCx) {
        self.view.draw(c, th, m, area);
    }

    fn wants_keyboard(&self) -> bool {
        self.view.wants_keyboard()
    }

    fn uses_esc(&self) -> bool {
        self.view.wants_keyboard() || self.view.pending_question().is_some() || self.view.preview().is_some()
    }

    fn note(&self) -> String {
        self.view.selected_path().map_or("no file chosen".into(), |p| format!("chosen {p}"))
    }
}

// ---- chat ----------------------------------------------------------------------------------------------------------------------------------

struct ChatDemo {
    view: ChatView,
}

impl ChatDemo {
    fn new(state: &str) -> ChatDemo {
        let mut model = ScriptedAssistant::new(vec![
            Turn::say("Hello! I am a scripted assistant: nothing here is a real model."),
            Turn::call("I need to look at the sample clock first.", "sample_clock", "{}"),
            Turn::say("The sample clock says 09:30."),
            Turn::say("Anything else? Ask again and I will say my next scripted line."),
            Turn::say(&format!("And a long one: {LONG_TEXT}")),
        ]);
        if is_error(state) {
            model.refuse = Some("The model is not reachable: check the network.".into());
        }
        let cfg = SessionConfig { conversation: "widgets".into(), title: "Widgets bench".into(), tools: vec![ToolSpec::new("sample_clock", "Read the sample clock (it asks first).", "{\"type\":\"object\",\"properties\":{}}", true)], ..SessionConfig::default() };
        let mut view = ChatView::new(Box::new(model), cfg, BASE);
        view.open();
        ChatDemo { view }
    }
}

impl Demo for ChatDemo {
    fn event(&mut self, ev: &UiEvent, _cx: &mut Ctx) -> bool {
        match ev {
            UiEvent::Action(a) if self.view.owns(*a) => self.view.action(*a),
            UiEvent::Key(k) => self.view.key(*k),
            UiEvent::Text(t) => self.view.text(t),
            UiEvent::Wheel(n) => {
                self.view.wheel(*n);
                true
            }
            UiEvent::Gesture(g) => self.view.gesture(g),
            _ => false,
        }
    }

    fn tick(&mut self, cx: &mut Ctx) {
        for inv in self.view.tick() {
            cx.say(format!("tool {} was allowed and runs", inv.tool));
            let r = if inv.tool == "sample_clock" { Ok("09:30".to_string()) } else { Err("no such tool".to_string()) };
            self.view.answer(&inv, r);
        }
    }

    fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, _h: Hover, _cx: &UiCx) {
        self.view.draw(c, th, m, area);
    }

    fn wants_keyboard(&self) -> bool {
        self.view.wants_keyboard()
    }

    fn uses_esc(&self) -> bool {
        self.view.wants_keyboard() || self.view.pending_approval().is_some()
    }

    fn note(&self) -> String {
        format!("{} lines in the transcript", self.view.transcript().len())
    }
}

// ---- browser -------------------------------------------------------------------------------------------------------------------------------

const B_BACK: u32 = BASE;
const B_FWD: u32 = BASE + 1;
const B_RELOAD: u32 = BASE + 2;
const B_GO: u32 = BASE + 3;
const B_ADDR: u32 = BASE + 4;
const B_FIND: u32 = BASE + 5;
const B_NEXT: u32 = BASE + 6;
const VIEW: u32 = BASE + 100;

#[derive(Clone, Copy, PartialEq)]
enum Focus {
    None,
    Addr,
    Find,
}

struct BrowserDemo {
    view: BrowserView,
    addr: String,
    find: String,
    focus: Focus,
    note: String,
}

impl BrowserDemo {
    fn new(state: &str) -> BrowserDemo {
        let port = MemBrowser::default()
            .with_page("https://example.org/", "Example home", &["Welcome to the sample site.", "Pick a page:"], &[("The guide", "https://example.org/guide"), ("About us", "https://example.org/about")])
            .with_page("https://example.org/guide", "The guide", &["Step one: read the guide.", "Step two: read it again, find the word needle here.", "Step three: needle again."], &[("Home", "https://example.org/")])
            .with_page("https://example.org/about", "About", &["A small sample page.", LONG_TEXT], &[("Home", "https://example.org/")]);
        let mut view = BrowserView::new(Box::new(port), VIEW);
        let mut d = BrowserDemo { view: BrowserView::new(Box::new(MemBrowser::default()), VIEW), addr: String::new(), find: String::new(), focus: Focus::None, note: String::new() };
        if is_error(state) {
            view.load_url("javascript:alert(1)");
            d.note = "Started with an address the browser refuses.".into();
        } else {
            view.load_url("https://example.org/");
        }
        d.view = view;
        d.addr = if is_error(state) { "javascript:alert(1)".into() } else { "https://example.org/".into() };
        d
    }

    fn go(&mut self) {
        let u = self.addr.trim().to_string();
        if !u.is_empty() {
            self.note.clear();
            self.view.load_url(&u);
        }
    }

    fn drain(&mut self) {
        for e in self.view.take_events() {
            match e {
                BrowserEvent::Url(u) if self.focus != Focus::Addr => self.addr = u,
                BrowserEvent::Failed(Some(w)) | BrowserEvent::Closed(w) => self.note = w,
                _ => {}
            }
        }
    }
}

impl Demo for BrowserDemo {
    fn event(&mut self, ev: &UiEvent, cx: &mut Ctx) -> bool {
        let used = match ev {
            UiEvent::Action(a) if self.view.owns_action(*a) => {
                self.view.set_focused(true);
                self.focus = Focus::None;
                self.view.event(ev)
            }
            UiEvent::Action(B_BACK) => {
                self.view.back();
                true
            }
            UiEvent::Action(B_FWD) => {
                self.view.forward();
                true
            }
            UiEvent::Action(B_RELOAD) => {
                if self.view.is_loading() {
                    self.view.stop();
                } else {
                    self.view.reload();
                }
                true
            }
            UiEvent::Action(B_GO) => {
                self.go();
                true
            }
            UiEvent::Action(B_ADDR) => {
                self.focus = Focus::Addr;
                true
            }
            UiEvent::Action(B_FIND) => {
                self.focus = Focus::Find;
                true
            }
            UiEvent::Action(B_NEXT) => {
                let q = self.find.clone();
                self.view.find(&q, true);
                true
            }
            UiEvent::Key(k) => match (self.focus, *k) {
                (Focus::Addr, UiKey::Char(c)) if !c.is_control() => {
                    self.addr.push(c);
                    true
                }
                (Focus::Addr, UiKey::Backspace) => {
                    self.addr.pop();
                    true
                }
                (Focus::Addr, UiKey::Enter) => {
                    self.go();
                    self.focus = Focus::None;
                    true
                }
                (Focus::Find, UiKey::Char(c)) if !c.is_control() => {
                    self.find.push(c);
                    let q = self.find.clone();
                    self.view.find(&q, true);
                    true
                }
                (Focus::Find, UiKey::Backspace) => {
                    self.find.pop();
                    let q = self.find.clone();
                    self.view.find(&q, true);
                    true
                }
                (Focus::Addr | Focus::Find, UiKey::Esc | UiKey::Tab) => {
                    self.focus = Focus::None;
                    true
                }
                _ => {
                    self.view.set_focused(true);
                    self.view.event(ev)
                }
            },
            UiEvent::Text(t) => match self.focus {
                Focus::Addr => {
                    self.addr.extend(t.chars().filter(|c| !c.is_control()));
                    true
                }
                Focus::Find => {
                    self.find.extend(t.chars().filter(|c| !c.is_control()));
                    let q = self.find.clone();
                    self.view.find(&q, true);
                    true
                }
                Focus::None => self.view.event(ev),
            },
            UiEvent::Wheel(_) => {
                self.view.set_focused(true);
                self.view.event(ev)
            }
            _ => false,
        };
        self.drain();
        if used && matches!(ev, UiEvent::Action(_)) {
            cx.say(format!("page {:?}, loading {}", self.view.title(), self.view.is_loading()));
        }
        used
    }

    fn tick(&mut self, _cx: &mut Ctx) {
        self.view.event(&UiEvent::Tick);
        self.drain();
    }

    fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, _h: Hover, cx: &UiCx) {
        widgets::panel(c, th, m, area);
        let inner = area.inset(m.gap(Space::Sm));
        let t = m.control_h();
        let sm = m.gap(Space::Sm);
        // Back, Forward, Reload or Stop and Go keep their label's width; the address field takes what is left on a wide pane, else it
        // gets a row of its own under a bar that wraps
        let reload = if self.view.is_loading() { "Stop" } else { "Reload" };
        let (bw, fw_, rw, go) = (widgets::button_width(c, m, "Back"), widgets::button_width(c, m, "Fwd"), widgets::button_width(c, m, reload), widgets::button_width(c, m, "Go"));
        let one_row = inner.w >= bw + fw_ + rw + go + 4.0 * sm + m.em(ADDR_MIN_EM);
        let y2;
        if one_row {
            let mut x = inner.x;
            widgets::button(c, th, m, Rect::new(x, inner.y, bw, t), "Back", B_BACK, self.view.can_back());
            x += bw + sm;
            widgets::button(c, th, m, Rect::new(x, inner.y, fw_, t), "Fwd", B_FWD, self.view.can_forward());
            x += fw_ + sm;
            widgets::button(c, th, m, Rect::new(x, inner.y, rw, t), reload, B_RELOAD, false);
            x += rw + sm;
            widgets::field(c, th, m, Rect::new(x, inner.y, (inner.right() - go - sm - x).max(0.0), t), "Address", &self.addr, self.focus == Focus::Addr, B_ADDR);
            widgets::button(c, th, m, Rect::new(inner.right() - go, inner.y, go, t), "Go", B_GO, true);
            y2 = inner.y + t + sm;
        } else {
            let end = widgets::button_flow(
                c,
                th,
                m,
                inner,
                &[
                    widgets::ButtonSpec::new("Back", B_BACK, self.view.can_back()),
                    widgets::ButtonSpec::new("Fwd", B_FWD, self.view.can_forward()),
                    widgets::ButtonSpec::new(reload, B_RELOAD, false),
                    widgets::ButtonSpec::new("Go", B_GO, true),
                ],
            );
            widgets::field(c, th, m, Rect::new(inner.x, end.bottom + sm, inner.w, t), "Address", &self.addr, self.focus == Focus::Addr, B_ADDR);
            y2 = end.bottom + sm + t + sm;
        }
        let nx = widgets::button_width(c, m, "Next");
        widgets::field(c, th, m, Rect::new(inner.x, y2, (inner.w - nx - sm).max(0.0), t), "Find in page", &self.find, self.focus == Focus::Find, B_FIND);
        widgets::button(c, th, m, Rect::new(inner.right() - nx, y2, nx, t), "Next", B_NEXT, false);
        let foot = m.size(TypeRole::Caption) + m.gap(Space::Xs);
        let top = y2 + t + sm;
        let page = Rect::new(inner.x, top, inner.w, (inner.bottom() - top - foot).max(0.0));
        let used = self.view.draw(c, cx, page);
        let f = self.view.find_state();
        let mut line = String::new();
        if self.view.is_loading() {
            line += "Loading... ";
        }
        if !f.query.is_empty() {
            line += &format!("{} of {} found. ", f.current, f.matches);
        }
        line += if self.note.is_empty() { self.view.title() } else { &self.note };
        let ss = m.size(TypeRole::Caption);
        let shown = fit(c, ss, &line, TextStyle::Regular, inner.w);
        c.text(inner.x, used.bottom().min(inner.bottom() - ss) + m.gap(Space::Xxs), ss, th.muted, &shown, TextStyle::Regular);
        self.drain();
    }

    fn wants_keyboard(&self) -> bool {
        self.focus != Focus::None
    }

    fn uses_esc(&self) -> bool {
        self.focus != Focus::None
    }

    fn note(&self) -> String {
        format!("page {:?}", self.view.title())
    }
}

// ---- terminal ------------------------------------------------------------------------------------------------------------------------------

struct TermDemo {
    view: TerminalView,
}

impl TermDemo {
    fn new(state: &str) -> TermDemo {
        let port = if is_error(state) { MemTerminal::unavailable() } else { MemTerminal::new() };
        TermDemo { view: TerminalView::new(Box::new(port), BASE) }
    }
}

impl Demo for TermDemo {
    fn event(&mut self, ev: &UiEvent, cx: &mut Ctx) -> bool {
        let used = match ev {
            UiEvent::Wheel(n) => {
                self.view.wheel(*n);
                true
            }
            UiEvent::Gesture(g) => self.view.gesture(g),
            UiEvent::Text(t) => self.view.text(t),
            UiEvent::Action(a) if self.view.owns(*a) => {
                self.view.tick();
                self.view.action(*a)
            }
            UiEvent::Key(k) => self.view.key(*k),
            _ => false,
        };
        if used && matches!(ev, UiEvent::Key(UiKey::Enter)) {
            cx.say(format!("{} lines of output", self.view.transcript().len()));
        }
        used
    }

    fn tick(&mut self, _cx: &mut Ctx) {
        self.view.tick();
    }

    fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, _h: Hover, _cx: &UiCx) {
        self.view.draw(c, th, m, area);
    }

    fn wants_keyboard(&self) -> bool {
        self.view.wants_keyboard()
    }

    fn uses_esc(&self) -> bool {
        self.view.pending_question().is_some() || self.view.wants_keyboard()
    }

    fn note(&self) -> String {
        format!("{} lines", self.view.transcript().len())
    }
}

// ---- editor --------------------------------------------------------------------------------------------------------------------------------

struct EditDemo {
    view: EditorView,
}

impl EditDemo {
    fn new(state: &str) -> EditDemo {
        let mut v = EditorView::new(BASE);
        let text = if is_empty(state) {
            String::new()
        } else if is_long(state) {
            (1..=200).map(|i| format!("line {i}: {}", if i % 7 == 0 { LONG_TEXT } else { "some sample text to edit" })).collect::<Vec<_>>().join("\n")
        } else {
            "fn main() {\n    println!(\"hello from the sample file\");\n}\n\n// edit me\n".to_string()
        };
        let _ = v.load("sample.rs", &text);
        EditDemo { view: v }
    }
}

impl Demo for EditDemo {
    fn event(&mut self, ev: &UiEvent, cx: &mut Ctx) -> bool {
        let used = match ev {
            UiEvent::Wheel(n) => {
                self.view.wheel(*n);
                true
            }
            UiEvent::Gesture(g) => self.view.gesture(g),
            UiEvent::Text(t) => self.view.text_in(t),
            UiEvent::Action(a) if self.view.owns(*a) => self.view.action(*a),
            UiEvent::Key(k) => self.view.key(*k),
            _ => false,
        };
        if let Some((p, t)) = self.view.take_save() {
            cx.say(format!("save asked for {p}: {} characters", t.chars().count()));
            self.view.mark_saved();
        }
        used
    }

    fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, _h: Hover, _cx: &UiCx) {
        self.view.draw(c, th, m, area);
    }

    fn wants_keyboard(&self) -> bool {
        self.view.wants_keyboard()
    }

    fn note(&self) -> String {
        format!("changed {}, caret {:?}", self.view.dirty(), self.view.cursor())
    }
}

// ---- audio ---------------------------------------------------------------------------------------------------------------------------------

struct AudioDemo {
    view: AudioView,
    media: MemMedia,
    ticks: u32,
}

impl AudioDemo {
    fn new(state: &str) -> AudioDemo {
        let media = MemMedia::new();
        media.put_file("Music/Morning.mp3", 90_000, false);
        media.put_file("Music/Evening.mp3", 60_000, false);
        // F-SDK-870 (lane S3): a longer folder of music, so the track list scrolls in the bench
        for i in 1..=40 {
            media.put_file(&format!("Music/Track {i:02}.mp3"), 45_000, false);
        }
        if is_error(state) {
            media.refuse_next("The speakers are in use by another program.");
        }
        let mut view = AudioView::new(Box::new(media.clone()), BASE);
        view.open(Source::Home("Music/Morning.mp3".into()), "Morning");
        AudioDemo { view, media, ticks: 0 }
    }
}

impl Demo for AudioDemo {
    fn event(&mut self, ev: &UiEvent, cx: &mut Ctx) -> bool {
        let used = match ev {
            UiEvent::Wheel(n) => {
                self.view.wheel(*n);
                true
            }
            UiEvent::Gesture(g) => self.view.gesture(g),
            UiEvent::Action(a) if self.view.owns(*a) => {
                self.view.tick();
                self.view.action(*a)
            }
            UiEvent::Key(k) => self.view.key(*k),
            _ => false,
        };
        if used && !matches!(ev, UiEvent::Wheel(_)) {
            cx.say(format!("player {:?} at {} ms", self.view.state(), self.view.position_ms()));
        }
        used
    }

    fn tick(&mut self, _cx: &mut Ctx) {
        // the fake player's clock runs with the heartbeat (a heartbeat is about 33 ms)
        self.ticks += 1;
        self.media.advance(33);
        self.view.tick();
    }

    fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, _h: Hover, _cx: &UiCx) {
        self.view.draw(c, th, m, area);
    }

    fn note(&self) -> String {
        format!("{:?} at {} ms", self.view.state(), self.view.position_ms())
    }
}

// ---- cameras -------------------------------------------------------------------------------------------------------------------------------

struct CamDemo {
    view: CameraView,
    cams: MemCameras,
    ticks: u32,
    names: usize,
}

impl CamDemo {
    fn new(state: &str) -> CamDemo {
        let cams = MemCameras::new("widgets");
        let names = if is_empty(state) { 0 } else { 3 };
        for (i, n) in ["Front door", "Yard", "Garage"].iter().take(names).enumerate() {
            cams.add(CamInfo::new(&format!("c{i}"), n));
            cams.push_solid(&format!("c{i}"), 16, 9, [30 + 50 * i as u8, 90, 150]);
        }
        if is_error(state) && names > 1 {
            cams.set_status("c1", CamStatus::Lost, "The camera did not answer.");
        }
        let view = CameraView::new(Box::new(cams.clone()), ViewConfig { label: "Widgets bench".into(), ..ViewConfig::default() }, BASE);
        CamDemo { view, cams, ticks: 0, names }
    }
}

impl Demo for CamDemo {
    fn event(&mut self, ev: &UiEvent, cx: &mut Ctx) -> bool {
        let used = match ev {
            UiEvent::Action(a) if self.view.owns(*a) => self.view.action(*a),
            UiEvent::Key(k) => self.view.key(*k),
            // F-SDK-870 (lane W6-1): the list of cameras scrolls by the wheel and a finger's drag
            UiEvent::Wheel(n) => self.view.wheel(*n),
            UiEvent::Gesture(g) => self.view.gesture(g),
            _ => false,
        };
        if used {
            cx.say(format!("stage {:?}", self.view.stage()));
        }
        used
    }

    fn tick(&mut self, cx: &mut Ctx) {
        self.ticks += 1;
        // a new picture about twice a second, so the picture changes
        if self.ticks % 15 == 0 {
            for i in 0..self.names {
                let id = format!("c{i}");
                if !(i == 1 && self.cams_lost(i)) {
                    self.cams.push_solid(&id, 16, 9, [((self.ticks / 15) * 20 % 200) as u8 + 30, 90 + 40 * i as u8, 150]);
                }
            }
        }
        self.view.tick(cx.now_ms);
    }

    fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, _h: Hover, _cx: &UiCx) {
        self.view.draw(c, th, m, area);
    }

    fn note(&self) -> String {
        format!("stage {:?}", self.view.stage())
    }
}

impl CamDemo {
    fn cams_lost(&self, i: usize) -> bool {
        self.view.shown().iter().any(|c| c.id == format!("c{i}") && c.status == CamStatus::Lost)
    }
}
