//! The on-screen keyboard in the shell: it opens for a finger on a text field and not for a mouse, types into the sign-in form, hides
//! for a physical key, and its keys stay on the screen at the usual sizes.

use super::tests::*;
use super::*;

const SIZES: [(u32, u32); 5] = [(1280, 720), (1920, 1080), (1024, 600), (800, 480), (360, 740)];

fn value(sh: &Shell, i: usize) -> String {
    match &sh.screen {
        Screen::Login(f) | Screen::Setup(f) => f.fields[i].value.clone(),
        _ => panic!("not a form"),
    }
}

fn lift(sh: &mut Shell) {
    let (x, y) = sh.mouse;
    sh.handle(&Event::MouseUp(x, y));
}

fn type_on_screen(sh: &mut Shell, g: &mut Gfx, text: &str) {
    for c in text.chars() {
        let label = if c == ' ' { "key space".to_string() } else { format!("key {c}") };
        click(sh, g, &label);
        lift(sh);
    }
}

#[test]
fn a_mouse_click_on_a_field_opens_no_keyboard() {
    let (mut sh, _) = shell_with_users("osk-mouse");
    let mut g = Gfx::new(1280, 720);
    click_field(&mut sh, &mut g, 0);
    assert!(!has(&mut sh, &mut g, "key q"), "a click does not open it by itself");
    // F-SDK-2462: Automatic offers no button on a machine with no touch screen; the person's choice Always does
    assert!(!has(&mut sh, &mut g, "keyboard"), "Automatic: a mouse and keyboard machine gets no button");
    sh.env.settings().lock().unwrap().update(|s| s.keyboard.osk_button = "on".into()).unwrap();
    assert!(has(&mut sh, &mut g, "keyboard"), "but the button is there for a mouse user who chose Always");
    click(&mut sh, &mut g, "keyboard");
    assert!(has(&mut sh, &mut g, "key q"), "and it opens the keyboard, which a mouse can press too");
    click(&mut sh, &mut g, "key x");
    assert_eq!(value(&sh, 0), "x");
}

// F-SDK-2462: Never hides the button and F3 still opens the keyboard (the person can always ask).
#[test]
fn never_hides_the_button_and_f3_opens_the_keyboard_all_the_same() {
    let (mut sh, _) = shell_with_users("osk-never");
    let mut g = Gfx::new(1280, 720);
    sh.env.settings().lock().unwrap().update(|s| s.keyboard.osk_button = "off".into()).unwrap();
    click_field(&mut sh, &mut g, 0);
    assert!(!has(&mut sh, &mut g, "keyboard"), "Never: no button");
    assert!(!has(&mut sh, &mut g, "key q"));
    sh.handle(&Event::Key(Key::F(3)));
    assert!(has(&mut sh, &mut g, "key q"), "F3 opens the keyboard whatever the choice");
}

#[test]
fn a_finger_on_the_field_opens_it_and_the_sign_in_form_can_be_filled_with_it() {
    crate::ui::clipboard::clear();
    let (mut sh, _) = shell_with_users("osk-finger");
    let mut g = Gfx::new(1280, 720);
    sh.osk.touched(sh.tick);
    click_field(&mut sh, &mut g, 0);
    assert!(has(&mut sh, &mut g, "key q"), "the keyboard is up");
    type_on_screen(&mut sh, &mut g, "alice");
    assert_eq!(value(&sh, 0), "alice");
    // the next field: tap it, the keyboard stays
    click_field(&mut sh, &mut g, 1);
    assert!(has(&mut sh, &mut g, "key q"));
    click(&mut sh, &mut g, "key shift");
    lift(&mut sh);
    click(&mut sh, &mut g, "key A");
    lift(&mut sh);
    assert_eq!(value(&sh, 1), "A", "one capital");
    click(&mut sh, &mut g, "key backspace");
    lift(&mut sh);
    assert_eq!(value(&sh, 1), "", "a capital A, then backspace");
    click(&mut sh, &mut g, "key ?123");
    lift(&mut sh);
    type_on_screen(&mut sh, &mut g, "1");
    assert_eq!(value(&sh, 1), "1");
    click(&mut sh, &mut g, "key backspace");
    lift(&mut sh);
    click(&mut sh, &mut g, "key ABC");
    lift(&mut sh);
    type_on_screen(&mut sh, &mut g, "alicepass");
    click(&mut sh, &mut g, "key ?123");
    lift(&mut sh);
    type_on_screen(&mut sh, &mut g, "1");
    assert_eq!(value(&sh, 1), "alicepass1");
    click(&mut sh, &mut g, "key enter");
    lift(&mut sh);
    assert_ne!(sh.screen_name(), "login", "Enter on the screen signs in");
}

#[test]
fn a_physical_key_puts_the_keyboard_away_and_the_button_brings_it_back() {
    let (mut sh, _) = shell_with_users("osk-physical");
    let mut g = Gfx::new(1280, 720);
    sh.osk.touched(sh.tick);
    click_field(&mut sh, &mut g, 0);
    assert!(has(&mut sh, &mut g, "key q"));
    for _ in 0..60 {
        sh.handle(&Event::Tick);
    }
    sh.handle(&Event::Key(Key::Char('a')));
    assert_eq!(value(&sh, 0), "a", "the physical key typed");
    assert!(!has(&mut sh, &mut g, "key q"), "the person is on the keyboard now");
    // a finger again
    sh.osk.touched(sh.tick);
    sh.handle(&Event::Tick);
    assert!(has(&mut sh, &mut g, "key q"));
    // hide it with its own key, then the button opens it
    click(&mut sh, &mut g, "key hide");
    lift(&mut sh);
    assert!(!has(&mut sh, &mut g, "key q"));
    assert!(has(&mut sh, &mut g, "keyboard"));
    click(&mut sh, &mut g, "keyboard");
    assert!(has(&mut sh, &mut g, "key q"));
}

#[test]
fn a_press_on_the_keyboard_never_reaches_what_is_behind_it() {
    let (mut sh, _) = shell_with_users("osk-behind");
    let mut g = Gfx::new(1280, 720);
    sh.osk.touched(sh.tick);
    click_field(&mut sh, &mut g, 0);
    sh.render(&mut g);
    let area = crate::osk::Osk::area(1280.0, 720.0, scale_for(1280, 720));
    // the gap at the very top edge of the keyboard is still the keyboard's: the field keeps the focus
    sh.handle(&Event::MouseDown((area.x + 2.0) as i32, (area.y + 1.0) as i32));
    lift(&mut sh);
    sh.render(&mut g);
    assert!(has(&mut sh, &mut g, "key q"));
    assert_eq!(value(&sh, 0), "");
}

#[test]
fn the_keys_stay_on_the_screen_at_the_usual_sizes() {
    for (w, h) in SIZES {
        let (mut sh, _) = shell_with_users("osk-sizes");
        let mut g = Gfx::new(w, h);
        sh.osk.touched(sh.tick);
        click_field(&mut sh, &mut g, 0);
        sh.render(&mut g);
        let keys: Vec<R> = sh.hits().iter().filter(|x| x.label.starts_with("key ")).map(|x| x.rect).collect();
        assert!(keys.len() > 30, "{w}x{h}: {} keys", keys.len());
        for r in keys {
            assert!(r.x >= 0.0 && r.y >= 0.0 && r.x + r.w <= w as f32 + 0.5 && r.y + r.h <= h as f32 + 0.5, "{w}x{h}: a key is off the screen");
        }
    }
}


#[test]
#[ignore = "writes pictures for a person to look at: IYAKKI_OSK_PICS=dir cargo test -p iyakki-shell osk_pictures -- --ignored"]
fn osk_pictures() {
    let Ok(dir) = std::env::var("IYAKKI_OSK_PICS") else { return };
    for (name, w, h) in [("login-1280", 1280u32, 720u32), ("login-800", 800, 480), ("login-1920", 1920, 1080)] {
        let (mut sh, _) = shell_with_users("osk-pic");
        let mut g = Gfx::new(w, h);
        sh.osk.touched(sh.tick);
        click_field(&mut sh, &mut g, 1);
        sh.render(&mut g);
        g.pm_mut().save_png(format!("{dir}/{name}.png")).expect("png");
    }
}

#[test]
fn a_key_of_the_keyboard_asks_for_a_new_picture_at_once_and_the_field_shows_it() {
    let (mut sh, _) = shell_with_users("osk-stale");
    let mut g = Gfx::new(1280, 720);
    sh.osk.touched(sh.tick);
    click_field(&mut sh, &mut g, 0);
    sh.render(&mut g);
    sh.take_stale();
    let r = sh.hits().iter().rev().find(|h| h.label == "key a").unwrap().rect;
    let (x, y) = ((r.x + r.w / 2.0) as i32, (r.y + r.h / 2.0) as i32);
    sh.handle(&Event::MouseMove(x, y));
    sh.handle(&Event::MouseDown(x, y));
    assert_eq!(value(&sh, 0), "a");
    assert!(sh.take_stale(), "the press changed the text: the picture is stale");
    sh.handle(&Event::MouseUp(x, y));
    // the very next picture has the letter: draw it and compare with a picture of the same screen without it
    let mut with = Gfx::new(1280, 720);
    sh.render(&mut with);
    if let Screen::Login(f) = &mut sh.screen {
        f.fields[0].value.clear();
    }
    let mut without = Gfx::new(1280, 720);
    sh.render(&mut without);
    assert_ne!(with.rgba(), without.rgba(), "the field shows the typed letter in the first picture after the press");
}

// ---------------------------------------------------------------------------------------------------------- a page's text box

/// A tile standing in for the browser showing a page: a text box, a password box and a button. Like the browser's full engine it
/// tells the shell with `note_field` while one of the boxes has the focus, and it takes keys as a page does.
struct PageTile {
    /// 0 nothing, 1 the text box, 2 the password box
    focus: u8,
    typed: std::sync::Arc<std::sync::Mutex<String>>,
}

const PAGE_TEXT: usize = 1;
const PAGE_PASS: usize = 2;
const PAGE_BUTTON: usize = 3;

impl App for PageTile {
    fn title(&self) -> &'static str {
        "Page"
    }
    fn icon(&self) -> Icon {
        Icon::Chat
    }
    fn accent(&self) -> [u8; 4] {
        rgb(0, 255, 0)
    }
    fn hint(&self) -> String {
        String::new()
    }
    fn handle(&mut self, ev: &Event, _cx: &AppCx) -> Flow {
        match ev {
            Event::Tab(PAGE_TEXT) => self.focus = 1,
            Event::Tab(PAGE_PASS) => self.focus = 2,
            Event::Tab(PAGE_BUTTON) => self.focus = 0,
            Event::Key(Key::Char(c)) if self.focus != 0 => self.typed.lock().unwrap().push(*c),
            Event::Key(Key::Backspace) if self.focus != 0 => {
                self.typed.lock().unwrap().pop();
            }
            _ => {}
        }
        Flow::Stay
    }
    fn render(&mut self, g: &mut Gfx, a: R, _s: f32, _cx: &AppCx, _tick: u64) {
        let (text, pass, button) = (R::new(a.x + 20.0, a.y + 20.0, 300.0, 40.0), R::new(a.x + 20.0, a.y + 80.0, 300.0, 40.0), R::new(a.x + 20.0, a.y + 140.0, 120.0, 40.0));
        g.hit(text, Event::Tab(PAGE_TEXT), "page text box");
        g.hit(pass, Event::Tab(PAGE_PASS), "page password box");
        g.hit(button, Event::Tab(PAGE_BUTTON), "page button");
        if self.focus != 0 {
            crate::ctxmenu::note_field(crate::ctxmenu::FieldNote { rect: R::new(a.x, a.y, 0.0, 0.0), id: 9540, focused: true, has_selection: false, empty: false, secret: self.focus == 2 });
        }
    }
}

fn page_shell(tag: &str) -> (Shell, Gfx, std::sync::Arc<std::sync::Mutex<String>>) {
    let (mut sh, _) = shell_with_users(tag);
    login(&mut sh, "root", "rootpass12");
    let typed = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    sh.screen = Screen::App(Box::new(PageTile { focus: 0, typed: typed.clone() }), PApp::Chat);
    sh.take_stale();
    (sh, Gfx::new(1280, 720), typed)
}

fn tap(sh: &mut Shell, g: &mut Gfx, label: &str) {
    sh.osk.touched(sh.tick);
    click(sh, g, label);
    lift(sh);
}

#[test]
fn a_tap_on_a_text_box_in_a_page_opens_the_keyboard_and_its_keys_reach_the_box() {
    let (mut sh, mut g, typed) = page_shell("osk-page-text");
    assert!(!has(&mut sh, &mut g, "key q"));
    tap(&mut sh, &mut g, "page text box");
    assert!(has(&mut sh, &mut g, "key q"), "the keyboard is up for the page's box");
    type_on_screen(&mut sh, &mut g, "hi");
    click(&mut sh, &mut g, "key backspace");
    lift(&mut sh);
    type_on_screen(&mut sh, &mut g, "ey");
    assert_eq!(*typed.lock().unwrap(), "hey", "the keys arrive as a physical keyboard's do");
}

#[test]
fn a_tap_on_a_password_box_in_a_page_opens_it_too_and_the_box_is_a_secret_field() {
    let (mut sh, mut g, typed) = page_shell("osk-page-pass");
    tap(&mut sh, &mut g, "page password box");
    assert!(has(&mut sh, &mut g, "key q"));
    assert!(sh.fields.iter().any(|f| f.focused && f.secret), "the developer state sees a secret field, never its text");
    type_on_screen(&mut sh, &mut g, "pw");
    assert_eq!(*typed.lock().unwrap(), "pw");
}

#[test]
fn a_tap_on_a_button_of_the_page_opens_nothing_and_a_blur_closes_the_keyboard() {
    let (mut sh, mut g, _) = page_shell("osk-page-blur");
    tap(&mut sh, &mut g, "page button");
    assert!(!has(&mut sh, &mut g, "key q") && !has(&mut sh, &mut g, "keyboard"), "no box has the focus: no keyboard, no button");
    tap(&mut sh, &mut g, "page text box");
    assert!(has(&mut sh, &mut g, "key q"));
    // a tap elsewhere in the page (the box loses the focus)
    tap(&mut sh, &mut g, "page button");
    assert!(!has(&mut sh, &mut g, "key q"), "the focus left the box: the keyboard goes");
    assert!(!has(&mut sh, &mut g, "keyboard"));
}

#[test]
fn a_mouse_click_on_a_text_box_in_a_page_opens_no_keyboard_but_the_button_does() {
    let (mut sh, mut g, typed) = page_shell("osk-page-mouse");
    click(&mut sh, &mut g, "page text box");
    lift(&mut sh);
    assert!(!has(&mut sh, &mut g, "key q"), "a click does not open it");
    // F-SDK-2462: the button for a mouse user is the person's choice Always (Automatic offers none without a touch screen)
    sh.env.settings().lock().unwrap().update(|s| s.keyboard.osk_button = "on".into()).unwrap();
    assert!(has(&mut sh, &mut g, "keyboard"), "the button is offered");
    click(&mut sh, &mut g, "keyboard");
    assert!(has(&mut sh, &mut g, "key q"));
    click(&mut sh, &mut g, "key z");
    assert_eq!(*typed.lock().unwrap(), "z");
}

/// A tile that says its text field wants typing, as an SDK app does through `UiApp::wants_keyboard`.
struct Typing(bool);
impl crate::apps::App for Typing {
    fn title(&self) -> &'static str {
        "TYPING"
    }
    fn icon(&self) -> Icon {
        Icon::Clipboard
    }
    fn accent(&self) -> [u8; 4] {
        [1, 2, 3, 255]
    }
    fn hint(&self) -> String {
        String::new()
    }
    fn handle(&mut self, _ev: &Event, _cx: &crate::apps::AppCx) -> crate::apps::Flow {
        crate::apps::Flow::Stay
    }
    fn render(&mut self, _g: &mut Gfx, _area: R, _s: f32, _cx: &crate::apps::AppCx, _tick: u64) {}
    fn wants_keyboard(&self) -> bool {
        self.0
    }
}

#[test]
fn an_sdk_app_that_wants_keyboard_gets_the_keyboard_button_and_the_keyboard_after_a_touch() {
    let (mut sh, _) = shell_with_users("osk-sdk-app");
    login(&mut sh, "root", "rootpass12");
    let mut g = Gfx::new(1280, 720);
    // F-SDK-2462: the button for a mouse user is the person's choice Always
    sh.env.settings().lock().unwrap().update(|s| s.keyboard.osk_button = "on".into()).unwrap();
    sh.show_app_for_test(Box::new(Typing(false)), PApp::Sample);
    assert!(!has(&mut sh, &mut g, "keyboard"), "no field wants typing: no button");
    sh.show_app_for_test(Box::new(Typing(true)), PApp::Sample);
    assert!(has(&mut sh, &mut g, "keyboard"), "a field of the app wants typing: the button is there for a mouse user");
    click(&mut sh, &mut g, "keyboard");
    assert!(has(&mut sh, &mut g, "key q"), "and it opens the keyboard");
    sh.show_app_for_test(Box::new(Typing(false)), PApp::Sample);
    assert!(!has(&mut sh, &mut g, "key q"), "the field lost the focus: the keyboard goes");
}

#[test]
fn developer_state_reports_the_focus_of_an_sdk_app_that_wants_the_keyboard() {
    use iyakki_agent::devmode::state;
    // KI-5600: the Settings search box takes text but the dump said "focused: (nothing)"
    let (mut sh, _) = shell_with_users("osk-sdk-devstate");
    login(&mut sh, "root", "rootpass12");
    let mut g = Gfx::new(1280, 720);
    let dir = sh.env.data_dir().to_path_buf();
    sh.show_app_for_test(Box::new(Typing(false)), PApp::Sample);
    sh.render(&mut g); // the heartbeat: the shell is alive
    let _ = state::fetch(&dir, 0); // a computer asks
    sh.render(&mut g);
    let snap = state::fetch(&dir, 500).expect("a frame");
    assert!(snap.focused.is_empty(), "no field wants typing: nothing is focused, got {:?}", snap.focused);
    sh.show_app_for_test(Box::new(Typing(true)), PApp::Sample);
    sh.render(&mut g);
    let _ = state::fetch(&dir, 0);
    sh.render(&mut g);
    let snap = state::fetch(&dir, 500).expect("a frame");
    assert_eq!(snap.focused, "a text field", "the app says a field wants typing");
    assert!(!snap.focused_secret);
}
