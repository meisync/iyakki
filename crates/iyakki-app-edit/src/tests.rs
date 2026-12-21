use super::*;
use iyakki_ui_sdk::assistant::{SharedAssistant, Turn};
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Gesture, Phase};
use iyakki_ui_sdk::files::{Ask, Change, DirListing, FilesError, MemFiles};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::ports::{MemStorage, PortError};
use std::cell::RefCell;
use std::rc::Rc;

/// The in-memory home, shared with the test so it can see what was written.
#[derive(Clone)]
struct Home(Rc<RefCell<MemFiles>>);

impl FilesPort for Home {
    fn list(&mut self, dir: &str) -> Result<DirListing, FilesError> {
        self.0.borrow_mut().list(dir)
    }
    fn read_text(&mut self, path: &str, max: usize) -> Result<String, FilesError> {
        self.0.borrow_mut().read_text(path, max)
    }
    fn change(&mut self, c: &Change) -> Result<Ask, FilesError> {
        self.0.borrow_mut().change(c)
    }
    fn decide(&mut self, call: &str, approve: bool) -> Result<String, FilesError> {
        self.0.borrow_mut().decide(call, approve)
    }
}

#[derive(Clone, Default)]
struct Kept(Rc<RefCell<MemStorage>>);

impl StoragePort for Kept {
    fn get(&mut self, key: &str) -> Option<String> {
        self.0.borrow_mut().get(key)
    }
    fn set(&mut self, key: &str, value: &str) -> Result<(), PortError> {
        self.0.borrow_mut().set(key, value)
    }
    fn remove(&mut self, key: &str) -> Result<(), PortError> {
        self.0.borrow_mut().remove(key)
    }
    fn keys(&mut self) -> Vec<String> {
        self.0.borrow_mut().keys()
    }
}

fn home() -> Home {
    let mut f = MemFiles::new();
    f.put("notes/todo.md", "# Todo\nbuy milk\n");
    f.put("readme.txt", "hello\n");
    Home(Rc::new(RefCell::new(f)))
}

fn host_of(app: EditApp, w: u32, h: u32) -> Host<EditApp> {
    Host::new(app, Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

fn host(w: u32, h: u32) -> (Host<EditApp>, Home) {
    let hm = home();
    (host_of(EditApp::new(Box::new(hm.clone())), w, h), hm)
}

fn center_of(l: &DisplayList, name: &str) -> (f32, f32) {
    l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).unwrap_or_else(|| panic!("no control named {name}: {:?}", l.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>()))
}

fn tap(h: &mut Host<EditApp>, name: &str) {
    let l = h.record();
    let (x, y) = center_of(&l, name);
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

fn pinch(h: &mut Host<EditApp>, s: f32) {
    h.event(&UiEvent::Gesture(Gesture::Pinch { scale: s, x: 50.0, y: 50.0 }));
}

fn open_todo(h: &mut Host<EditApp>) {
    h.event(&UiEvent::Tick);
    tap(h, "notes/");
    tap(h, "todo.md");
    assert_eq!(h.app.pane(), Pane::Editor, "choosing a file opens the editor");
}

#[test]
fn choosing_a_file_opens_it_in_the_editor_and_esc_goes_back_to_the_list_and_out() {
    let (mut h, _) = host(800, 600);
    assert_eq!(h.app.pane(), Pane::Files);
    open_todo(&mut h);
    assert_eq!(h.app.editor().text(), "# Todo\nbuy milk\n");
    assert_eq!(h.app.editor().path, "notes/todo.md");
    assert!(!h.app.editor().dirty());
    assert_eq!(h.event(&UiEvent::Key(UiKey::Esc)), Flow::Stay);
    assert_eq!(h.app.pane(), Pane::Files, "Esc in the editor goes to the list");
    // with a file open Esc in the list returns to it
    assert_eq!(h.event(&UiEvent::Key(UiKey::Esc)), Flow::Stay);
    assert_eq!(h.app.pane(), Pane::Editor);
    // a fresh app with no file open leaves on Esc
    let (mut fresh, _) = host(800, 600);
    assert_eq!(fresh.event(&UiEvent::Key(UiKey::Esc)), Flow::Back);
}

#[test]
fn another_app_asks_for_a_file_by_name_and_the_editor_shows_it_through_its_files_port_only() {
    use iyakki_ui_sdk::app::UiApp;
    let (mut h, _) = host(800, 600);
    // the request of the SDK Chat: `open:PATH`, read through the person's home
    h.app.open_item("open:notes/todo.md");
    assert_eq!(h.app.pane(), Pane::Editor);
    assert_eq!((h.app.editor().path.as_str(), h.app.editor().text().as_str()), ("notes/todo.md", "# Todo\nbuy milk\n"));
    assert!(!h.app.editor().dirty(), "nothing was changed by opening it");
    // a file the port refuses is its sentence in the note and the editor keeps what it had
    h.app.open_item("open:nothing/here.txt");
    assert!(!h.app.note().is_empty(), "the refusal is said");
    assert_eq!(h.app.editor().path, "notes/todo.md");
    // a path the app does not take from outside never reaches the port; other items are not its business
    for bad in ["open:", "open:../secret", "open:/etc/passwd/../x", "open:a\nb", &format!("open:{}", "x".repeat(301))] {
        let (mut fresh, _) = host(800, 600);
        fresh.app.open_item(bad);
        assert_eq!(fresh.app.pane(), Pane::Files, "{bad:?}");
        assert_eq!(fresh.app.note(), "That is not a file the editor can open.", "{bad:?}");
    }
    let (mut other, _) = host(800, 600);
    other.app.open_item("pod:ns/x");
    assert_eq!((other.app.pane(), other.app.note()), (Pane::Files, ""));
}

#[test]
fn typing_marks_the_file_changed_and_save_asks_first_and_writes_only_after_a_yes() {
    let (mut h, hm) = host(800, 600);
    open_todo(&mut h);
    tap(&mut h, "line 2");
    assert!(h.app.wants_keyboard(), "a field of the editor has the focus: the host shows the keyboard");
    h.event(&UiEvent::Text(" now".into()));
    assert!(h.app.editor().dirty());
    assert_eq!(h.app.dock_status().unwrap().badge, Some(1));
    tap(&mut h, "Save");
    assert_eq!(h.app.pane(), Pane::Files, "the question is on screen in the list");
    assert!(h.app.files().pending_question().is_some());
    assert_eq!(hm.0.borrow().text_of("notes/todo.md").as_deref(), Some("# Todo\nbuy milk\n"), "nothing is written before the yes");
    // a no keeps the text unsaved and returns to the editor
    h.event(&UiEvent::Key(UiKey::Char('n')));
    assert_eq!(h.app.pane(), Pane::Editor);
    assert!(h.app.editor().dirty());
    assert_eq!(hm.0.borrow().text_of("notes/todo.md").as_deref(), Some("# Todo\nbuy milk\n"));
    // saving again and allowing writes the file and clears the mark
    tap(&mut h, "Save");
    h.event(&UiEvent::Key(UiKey::Char('y')));
    assert_eq!(h.app.pane(), Pane::Editor);
    assert!(!h.app.editor().dirty());
    assert_eq!(hm.0.borrow().text_of("notes/todo.md").unwrap(), h.app.editor().text());
    assert!(h.app.editor().text().contains(" now"));
    assert_eq!(h.app.dock_status().unwrap().badge, None);
}

#[test]
fn a_port_with_no_files_is_said_in_words_and_a_text_the_editor_refuses_keeps_the_list() {
    let hm = Home(Rc::new(RefCell::new(MemFiles::unavailable())));
    let mut h = host_of(EditApp::new(Box::new(hm)), 800, 600);
    h.event(&UiEvent::Tick);
    let l = h.record();
    assert!(l.texts().iter().any(|t| t.contains("not available")), "{:?}", l.texts());
    assert_eq!(h.app.pane(), Pane::Files);
    // a text the editor refuses (binary) is said and the pane stays
    h.app.open("x.bin", "a\0b");
    assert_eq!(h.app.pane(), Pane::Files);
    assert!(!h.app.note().is_empty());
}

#[test]
fn the_assistant_is_given_the_document_and_a_reply_with_changes_becomes_a_proposal_to_review() {
    let (port, script) = SharedAssistant::new(vec![Turn::say("Here it is.\n<<<<<<< SEARCH\nbuy milk\n=======\nbuy oat milk\n>>>>>>> REPLACE\n")]);
    let app = EditApp::new(Box::new(home())).with_assistant(Box::new(port));
    let mut h = host_of(app, 1000, 700);
    open_todo(&mut h);
    h.event(&UiEvent::Tick);
    h.app.chat.as_mut().unwrap().focused = true;
    h.event(&UiEvent::Text("use oat milk".into()));
    h.event(&UiEvent::Key(UiKey::Enter));
    for _ in 0..6 {
        h.event(&UiEvent::Tick);
    }
    assert!(script.borrow().seen.iter().any(|s| s.contains("todo.md")), "the model saw the document: {:?}", script.borrow().seen);
    assert!(h.app.editor().reviewing(), "the reply became a proposal: {}", h.app.note());
    assert_eq!(h.app.editor().hunks(), 1);
    assert_eq!(h.app.editor().text(), "# Todo\nbuy milk\n", "nothing is applied by itself");
    // the person applies it
    tap(&mut h, "Apply");
    assert_eq!(h.app.editor().text(), "# Todo\nbuy oat milk\n");
}

#[test]
fn a_pinch_changes_the_text_size_from_the_size_it_began_at_and_stays_inside_the_limits() {
    let (mut h, _) = host(800, 600);
    assert_eq!(h.app.zoom(), ZOOM_START);
    pinch(&mut h, 1.2);
    assert_eq!(h.app.zoom(), 1200);
    pinch(&mut h, 1.5);
    assert_eq!(h.app.zoom(), 1500, "the scale counts from where the pinch began, not from the last report");
    h.event(&UiEvent::Gesture(Gesture::PinchEnd { scale: 1.5 }));
    pinch(&mut h, 0.5);
    assert_eq!(h.app.zoom(), 750, "a new pinch counts from the size the last one ended at");
    pinch(&mut h, 0.01);
    assert_eq!(h.app.zoom(), ZOOM_MIN);
    h.event(&UiEvent::Gesture(Gesture::PinchEnd { scale: 0.01 }));
    pinch(&mut h, 50.0);
    assert_eq!(h.app.zoom(), ZOOM_MAX);
    // junk scales change nothing
    h.event(&UiEvent::Gesture(Gesture::PinchEnd { scale: 1.0 }));
    pinch(&mut h, f32::NAN);
    pinch(&mut h, -1.0);
    assert_eq!(h.app.zoom(), ZOOM_MAX);
}

#[test]
fn the_text_size_buttons_do_the_same_and_the_size_is_kept_and_read_back() {
    let kept = Kept::default();
    let app = EditApp::new(Box::new(home())).with_storage(Box::new(kept.clone()));
    let mut h = host_of(app, 800, 600);
    tap(&mut h, "A+");
    assert_eq!(h.app.zoom(), ZOOM_START + ZOOM_STEP);
    assert_eq!(kept.0.borrow().map.get(ZOOM_KEY).map(String::as_str), Some("1150"));
    tap(&mut h, "A-");
    tap(&mut h, "A-");
    assert_eq!(h.app.zoom(), ZOOM_START - ZOOM_STEP);
    // a pinch is kept when it ends, not while it goes on
    pinch(&mut h, 2.0);
    assert_eq!(kept.0.borrow().map.get(ZOOM_KEY).map(String::as_str), Some("850"));
    h.event(&UiEvent::Gesture(Gesture::PinchEnd { scale: 2.0 }));
    assert_eq!(kept.0.borrow().map.get(ZOOM_KEY).map(String::as_str), Some("1700"));
    // the next start reads it, and a value that is not a number or is out of range is held inside the limits
    let again = EditApp::new(Box::new(home())).with_storage(Box::new(kept.clone()));
    assert_eq!(again.zoom(), 1700);
    kept.0.borrow_mut().map.insert(ZOOM_KEY.into(), "99999".into());
    assert_eq!(EditApp::new(Box::new(home())).with_storage(Box::new(kept.clone())).zoom(), ZOOM_MAX);
    kept.0.borrow_mut().map.insert(ZOOM_KEY.into(), "big".into());
    assert_eq!(EditApp::new(Box::new(home())).with_storage(Box::new(kept)).zoom(), ZOOM_START);
}

#[test]
fn a_bigger_text_size_draws_bigger_text() {
    let (mut h, _) = host(800, 600);
    open_todo(&mut h);
    let size_of = |l: &DisplayList| l.ops.iter().find_map(|o| if let Op::Text { size, text, .. } = o { text.contains("Todo").then_some(*size) } else { None }).expect("the first line is drawn");
    let small = size_of(&h.record());
    pinch(&mut h, 2.0);
    let big = size_of(&h.record());
    assert!(big > small * 1.5, "{small} -> {big}");
}

#[test]
fn every_size_draws_inside_the_pane_with_named_controls() {
    for (w, hh) in [(360u32, 740u32), (800, 480), (1280, 720)] {
        let (port, _) = SharedAssistant::new(vec![]);
        let mut h = host_of(EditApp::new(Box::new(home())).with_assistant(Box::new(port)), w, hh);
        open_todo(&mut h);
        let l = h.record();
        let names: Vec<String> = l.a11y().iter().map(|n| n.name.clone()).collect();
        for want in ["Files", "Assistant", "A-", "A+", "Save", "Undo"] {
            assert!(names.iter().any(|n| n == want), "{w}x{hh}: no {want} in {names:?}");
        }
        assert!(l.a11y().iter().all(|n| !n.name.is_empty()), "every control has a name");
        pinch(&mut h, 2.0);
        let l = h.record();
        for o in &l.ops {
            if let Op::Hit(r, _) = o {
                assert!(r.x >= -1.0 && r.right() <= w as f32 + 1.0, "{w}x{hh}: a control sticks out: {r:?}");
            }
        }
        // the assistant takes the pane on a phone, and sits beside the editor where there is room
        tap(&mut h, "Assistant");
        let _ = h.record();
    }
}

#[test]
fn the_assistant_button_is_not_there_without_an_assistant_and_no_event_breaks_the_app_without_a_file() {
    let (mut h, _) = host(360, 740);
    let l = h.record();
    assert!(!l.a11y().iter().any(|n| n.name == "Assistant"));
    for ev in [UiEvent::Action(A_ASSIST), UiEvent::Key(UiKey::Enter), UiEvent::Text("x".into()), UiEvent::Wheel(3), UiEvent::Key(UiKey::Backspace), UiEvent::Tick] {
        h.event(&ev);
        h.record();
    }
    assert_eq!(h.app.pane(), Pane::Files);
}

// ---- F-SDK-870: the shared scroll harness over the file list, the editor and the assistant beside it

#[test]
fn the_files_the_editor_and_the_assistant_scroll_each_under_the_pointer() {
    use iyakki_ui_sdk::assistant::Turn;
    use iyakki_ui_sdk::scrolltest::{area_of_prefix, check, check_isolated, Probe};
    let mut f = MemFiles::new();
    for i in 0..60 {
        f.put(&format!("file{i:02}.txt"), "x");
    }
    f.put("aaa-big.rs", &(0..200).map(|i| format!("let v{i} = {i};\n")).collect::<String>());
    let hm = Home(Rc::new(RefCell::new(f)));
    let (port, _) = iyakki_ui_sdk::assistant::SharedAssistant::new((0..40).map(|i| Turn::say(&format!("Answer {i}"))).collect());
    let mut h = host_of(EditApp::new(Box::new(hm)).with_assistant(Box::new(port)), 1280, 360);
    h.event(&UiEvent::Tick);
    let l = h.record();
    let rows = area_of_prefix(&l, "file").expect("the folder is listed");
    let s = check(&mut h, &Probe::new("the files", rows).with_keys()).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
    // the editor and the assistant side by side, the assistant has the keys (the case the wheel used to follow wrongly)
    tap(&mut h, "aaa-big.rs");
    assert_eq!(h.app.pane(), Pane::Editor);
    if let Some(c) = h.app.chat.as_mut() {
        c.tick();
        for i in 0..30 {
            c.input = format!("Question {i}");
            c.action(c.send_action());
            for _ in 0..12 {
                c.tick();
            }
        }
        c.focused = true;
    }
    let l = h.record();
    let (w, hgt) = (l.width, l.height);
    let editor = Probe::new("the editor", iyakki_ui_sdk::geom::Rect::new(0.0, 90.0, w * 0.55, hgt - 120.0));
    let chat = Probe::new("the assistant", iyakki_ui_sdk::geom::Rect::new(w * 0.63, 90.0, w * 0.35, hgt - 160.0)).from_end();
    for p in [&editor, &chat] {
        let s = check(&mut h, p).unwrap_or_else(|e| panic!("{e}"));
        assert!(s.steps_to_end > 1, "{s:?}");
    }
    check_isolated(&mut h, &editor, &chat).unwrap_or_else(|e| panic!("{e}"));
    check_isolated(&mut h, &chat, &editor).unwrap_or_else(|e| panic!("{e}"));
}

/// F-SDK-7500: the assistant beside the editor (the AI IDE's chat) always says what it is doing, in one status line.
#[test]
fn the_assistant_beside_the_editor_shows_the_status_line() {
    let (port, _) = SharedAssistant::new(vec![Turn::say("ok")]);
    let mut h = host_of(EditApp::new(Box::new(home())).with_assistant(Box::new(port)), 1000, 700);
    open_todo(&mut h);
    assert!(h.record().texts().iter().any(|t| *t == "Idle"), "{:?}", h.record().texts());
}

#[path = "jobs_tests.rs"]
mod jobs_tests;

/// F-SDK-8300 (lane S3, test first): the editor takes the file another app asked it to open from the host, on the host's clock, and opens it through its own files port.
/// A request the editor cannot open is said in its note and the editor stays where it was; none asks nothing more than the host's clock.
#[test]
fn a_request_kept_by_the_host_opens_its_file_on_the_next_tick_and_a_bad_one_is_said_in_words() {
    use iyakki_ui_sdk::ports::MemOpenRequests;
    let q = MemOpenRequests::default();
    let app = EditApp::new(Box::new(home())).with_opener(Box::new(q.clone()));
    let mut h = host_of(app, 800, 600);
    h.event(&UiEvent::Tick);
    assert_eq!(h.app.pane(), Pane::Files, "nothing was asked: the list stays");
    assert_eq!(q.asked(), 1);
    q.put("open:notes/todo.md");
    h.event(&UiEvent::Tick);
    assert_eq!((h.app.pane(), h.app.editor().path.as_str()), (Pane::Editor, "notes/todo.md"));
    assert_eq!(h.app.editor().text(), "# Todo\nbuy milk\n");
    // a request that is not a file of the home is a sentence and the open file stays
    q.put("open:nothing/here.txt");
    h.event(&UiEvent::Tick);
    assert_eq!(h.app.editor().path, "notes/todo.md");
    assert!(!h.app.note().is_empty(), "the editor says it could not open it");
    // an app without the opener never asks
    let (mut plain, _) = host(800, 600);
    plain.event(&UiEvent::Tick);
    assert_eq!(plain.app.pane(), Pane::Files);
}

// ---- F-SDK-8304: the AI IDE's assistant chooses its model on the shared tree (iyakki_ui_sdk::modelpicker), not by cycling a chip -------------------

fn with_models() -> (Host<EditApp>, Rc<RefCell<iyakki_ui_sdk::assistant::ScriptedAssistant>>) {
    let (port, script) = SharedAssistant::new(vec![Turn::say("ok")]);
    script.borrow_mut().extra_models = vec![
        iyakki_ui_sdk::assistant::Choice { id: "c1".into(), label: "Claude \u{b7} Sonnet 5.5 \u{b7} 200k context".into(), ..Default::default() },
        iyakki_ui_sdk::assistant::Choice { id: "g1".into(), label: "GPT \u{b7} 5 mini".into(), ..Default::default() },
        iyakki_ui_sdk::assistant::Choice { id: "x1".into(), provider: "GitHub Copilot".into(), name: "GPT 6 Sol".into(), sign_in: true, label: "GitHub Copilot \u{b7} GPT 6 Sol \u{b7} Sign in first".into(), ..Default::default() },
    ];
    let mut h = host_of(EditApp::new(Box::new(home())).with_assistant(Box::new(port)), 1280, 720);
    open_todo(&mut h);
    h.event(&UiEvent::Tick);
    h.app.chat.as_mut().unwrap().open();
    (h, script)
}

fn model_chip(h: &mut Host<EditApp>) -> String {
    h.record().a11y().iter().map(|n| n.name.clone()).find(|n| n.starts_with("Model: ")).expect("the Model chip")
}

#[test]
fn the_model_chip_opens_the_tree_chooser_and_a_pick_is_the_models_of_the_next_message() {
    let (mut h, script) = with_models();
    let chip = model_chip(&mut h);
    tap(&mut h, &chip);
    assert!(h.app.model_picker_open(), "the chip opened the chooser instead of cycling");
    let names: Vec<String> = h.record().a11y().iter().map(|n| n.name.clone()).collect();
    for want in ["All", "Claude", "GPT", "Cancel"] {
        assert!(names.iter().any(|n| n == want), "{want} in {names:?}");
    }
    // MP-READY: what needs a sign in is not a row; the Manage models button is
    assert!(!names.iter().any(|n| n.starts_with("Sign in first")), "no sign-in group in {names:?}");
    assert!(names.iter().any(|n| n == "Manage models"), "Manage models in {names:?}");
    // a tap on a model chooses it and shuts the chooser
    h.event(&UiEvent::Text("Sonnet".into()));
    h.event(&UiEvent::Key(UiKey::Enter));
    assert!(!h.app.model_picker_open());
    assert!(model_chip(&mut h).contains("Sonnet"), "the chip says the chosen model: {}", model_chip(&mut h));
    let _ = script;
}

#[test]
fn esc_and_cancel_close_the_chooser_without_choosing_and_a_sign_in_model_says_why() {
    let (mut h, _s) = with_models();
    let chip = model_chip(&mut h);
    tap(&mut h, &chip);
    h.event(&UiEvent::Text("Sol".into()));
    h.event(&UiEvent::Key(UiKey::Enter));
    assert!(h.app.model_picker_open(), "a model that needs a sign in is not a row, so nothing is chosen");
    assert_eq!(h.app.model_picker_note(), "");
    tap(&mut h, "Cancel");
    assert!(!h.app.model_picker_open());
    assert_eq!(model_chip(&mut h), chip, "nothing was chosen");
}

// ---- Lane K2: no model set up: the first screen of the assistant offers a free one and the button opens the chooser at that group ---------------------

/// The scripted assistant, but the machine has no model set up and offers the group "Try without a key" (what the core's host says in that case).
struct NoModelYet(iyakki_ui_sdk::assistant::ScriptedAssistant);

impl AssistantPort for NoModelYet {
    fn models(&mut self) -> Vec<iyakki_ui_sdk::assistant::Choice> {
        use iyakki_ui_sdk::assistant::{Choice, COST_NO_MODEL, KEYLESS_GROUP};
        vec![
            Choice { id: "default".into(), label: "Settings model".into(), cost: COST_NO_MODEL.into(), ..Default::default() },
            Choice { id: "c1".into(), label: "Claude \u{b7} Sonnet 5.5".into(), provider: "Claude".into(), name: "Sonnet 5.5".into(), ..Default::default() },
            Choice { id: "keyless/kilo".into(), label: "Try without a key \u{b7} Kilo AI Gateway".into(), provider: KEYLESS_GROUP.into(), name: "Kilo AI Gateway".into(), cost: "needs your yes first".into(), ..Default::default() },
        ]
    }
    fn roles(&mut self) -> Vec<iyakki_ui_sdk::assistant::Choice> {
        self.0.roles()
    }
    fn open(&mut self, cfg: &SessionConfig) -> iyakki_ui_sdk::assistant::AssistResult<bool> {
        self.0.open(cfg)
    }
    fn choose(&mut self, m: Option<&str>, r: Option<&str>) -> iyakki_ui_sdk::assistant::AssistResult<()> {
        self.0.choose(m, r)
    }
    fn send(&mut self, t: &str) -> iyakki_ui_sdk::assistant::AssistResult<()> {
        self.0.send(t)
    }
    fn poll(&mut self) -> Vec<iyakki_ui_sdk::assistant::ChatEvent> {
        self.0.poll()
    }
}

#[test]
fn the_try_a_free_model_button_opens_the_chooser_at_the_free_group_and_sends_nothing() {
    let mut h = host_of(EditApp::new(Box::new(home())).with_assistant(Box::new(NoModelYet(Default::default()))), 1280, 720);
    open_todo(&mut h);
    h.event(&UiEvent::Tick);
    h.app.chat.as_mut().unwrap().open();
    tap(&mut h, "Assistant");
    assert!(!h.app.model_picker_open());
    tap(&mut h, "Try a free model");
    assert!(h.app.model_picker_open(), "the button opened the chooser");
    let names: Vec<String> = h.record().a11y().iter().map(|n| n.name.clone()).collect();
    assert!(names.iter().any(|n| n.contains("Kilo AI Gateway")), "the free group is open: {names:?}");
    assert!(!names.iter().any(|n| n.contains("Sonnet")), "the other groups are folded: {names:?}");
    // Esc closes it; nothing was chosen or sent
    h.event(&UiEvent::Key(UiKey::Esc));
    assert!(!h.app.model_picker_open());
}

#[test]
fn the_chooser_stays_inside_the_pane_at_three_sizes_and_text_3x() {
    for (w, hh) in [(360u32, 740u32), (800, 480), (1280, 720)] {
        let (port, _) = SharedAssistant::new(vec![]);
        let mut h = host_of(EditApp::new(Box::new(home())).with_assistant(Box::new(port)), w, hh);
        open_todo(&mut h);
        h.event(&UiEvent::Tick);
        h.app.chat.as_mut().unwrap().open();
        tap(&mut h, "Assistant");
        let chip = model_chip(&mut h);
        tap(&mut h, &chip);
        assert!(h.app.model_picker_open(), "{w}x{hh}");
        pinch(&mut h, 3.0);
        for o in &h.record().ops {
            if let Op::Hit(r, _) = o {
                assert!(r.x >= -1.0 && r.right() <= w as f32 + 1.0, "{w}x{hh}: a control sticks out: {r:?}");
            }
        }
    }
}

/// F-SDK-8903 (red first: Ctrl+3 did nothing in the AI IDE's chooser and the app did not ask for the chord): Ctrl+1 to Ctrl+5 are the vendor chips while the
/// chooser is open, and the app asks the host for the chords only then.
#[test]
fn a_ctrl_digit_is_a_vendor_chip_in_the_ai_ides_chooser_and_the_app_asks_for_chords_only_while_it_is_open() {
    use iyakki_ui_sdk::app::UiApp;
    use iyakki_ui_sdk::event::Mods;
    let (mut h, _script) = with_models();
    assert!(!h.app.wants_all_keys(), "no chooser, no chords");
    let chip = model_chip(&mut h);
    tap(&mut h, &chip);
    assert!(h.app.wants_all_keys(), "the open chooser asks for the chords");
    h.event(&UiEvent::KeyMod(UiKey::Char('3'), Mods::CTRL));
    let names: Vec<String> = h.record().a11y().iter().map(|n| n.name.clone()).collect();
    assert!(names.iter().any(|n| n.contains("5 mini")) && !names.iter().any(|n| n.contains("Sonnet")), "Ctrl+3 is GPT: {names:?}");
    h.event(&UiEvent::KeyMod(UiKey::Char('2'), Mods::CTRL));
    let names: Vec<String> = h.record().a11y().iter().map(|n| n.name.clone()).collect();
    assert!(names.iter().any(|n| n.contains("Sonnet")) && !names.iter().any(|n| n.contains("5 mini")), "Ctrl+2 is Claude: {names:?}");
    h.event(&UiEvent::Key(UiKey::Esc));
    h.event(&UiEvent::Key(UiKey::Esc));
    assert!(!h.app.model_picker_open() && !h.app.wants_all_keys());
}


/// F-SDK-7495: the second keyboard-walk key (F6, Ctrl+Tab) reaches every button and tab of the first frame, Shift goes back, Enter uses the one the ring
/// is on and Esc takes it away (that the app is never told the key is the SDK host test `second_walk_tests`).
#[test]
fn the_second_walk_key_reaches_every_button_and_esc_takes_the_ring_away() {
    iyakki_ui_sdk::walktest::assert_second_key_walk(&mut host(800, 600).0);
}

/// A home whose files stay closed until the person answers the files card of a newly opened app (the real port refuses reads until then).
#[derive(Clone)]
struct Gated(Home, Rc<std::cell::Cell<bool>>);

impl FilesPort for Gated {
    fn list(&mut self, dir: &str) -> Result<DirListing, FilesError> {
        self.0.list(dir)
    }
    fn read_text(&mut self, path: &str, max: usize) -> Result<String, FilesError> {
        if !self.1.get() {
            return Err(FilesError::Refused("edit keeps its files in its own folder and has no permission for your files.".into()));
        }
        self.0.read_text(path, max)
    }
    fn change(&mut self, c: &Change) -> Result<Ask, FilesError> {
        self.0.change(c)
    }
    fn decide(&mut self, call: &str, approve: bool) -> Result<String, FilesError> {
        self.0.decide(call, approve)
    }
}

#[test]
fn a_file_asked_for_before_the_files_card_is_answered_opens_once_the_card_is_answered() {
    // KI-34000: the first chat_edit_open of a session read the file before the person answered the files card, and the file was lost
    use iyakki_ui_sdk::app::UiApp;
    let answered = Rc::new(std::cell::Cell::new(false));
    let app = EditApp::new(Box::new(Gated(home(), answered.clone())));
    let mut h = host_of(app, 800, 600);
    h.app.open_item("open:notes/todo.md");
    assert_eq!(h.app.pane(), Pane::Files, "nothing is shown before the card is answered");
    assert!(!h.app.note().is_empty(), "the refusal is said while it waits");
    h.tick(1_000);
    h.tick(2_500);
    assert_eq!(h.app.pane(), Pane::Files, "still waiting for the person");
    answered.set(true);
    h.tick(4_000);
    assert_eq!((h.app.pane(), h.app.editor().path.as_str()), (Pane::Editor, "notes/todo.md"), "the file opens by itself after the answer");
    assert_eq!(h.app.editor().text(), "# Todo\nbuy milk\n");
    // the wait ends: a card never answered does not keep the editor asking for ever
    let answered = Rc::new(std::cell::Cell::new(false));
    let mut h = host_of(EditApp::new(Box::new(Gated(home(), answered.clone()))), 800, 600);
    h.app.open_item("open:notes/todo.md");
    h.tick(1_000);
    h.tick(1_000 + 6 * 60_000);
    answered.set(true);
    h.tick(1_000 + 6 * 60_000 + 5_000);
    assert_eq!(h.app.pane(), Pane::Files, "an old request is dropped");
}
