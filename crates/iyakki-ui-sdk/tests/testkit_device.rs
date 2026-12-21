//! The step file run against a device (F-SDK-9999n): the same JSON file, a `StepDevice` instead of a `Host`. Written first (TDD-RULE), against a fake device.

use iyakki_ui_sdk::testkit::MemOut;
use iyakki_ui_sdk::testkit_device::{run_device_steps, DeviceControl, DeviceDetail, DeviceFocus, DeviceScreen, StepDevice};

/// A device with two screens: Home (buttons More, Quit; text "Hello") and More (button Back; text "Settings page").
#[derive(Default)]
struct Fake {
    page: &'static str,
    log: Vec<String>,
    refuse_click: bool,
}

impl StepDevice for Fake {
    fn screen(&mut self) -> Result<DeviceScreen, String> {
        self.log.push("screen".into());
        Ok(if self.page == "more" {
            DeviceScreen { app: "demo".into(), texts: vec!["Settings page".into()], buttons: vec!["Back".into()], text_hidden: false, json: "{\"page\":\"more\"}".into() }
        } else {
            DeviceScreen { app: "demo".into(), texts: vec!["Hello".into()], buttons: vec!["More".into(), "Quit".into()], text_hidden: false, json: "{\"page\":\"home\"}".into() }
        })
    }
    fn click(&mut self, label: &str) -> Result<(), String> {
        self.log.push(format!("click {label}"));
        if self.refuse_click {
            return Err("refused: a button over a secret field".into());
        }
        match (self.page, label) {
            ("", "More") => self.page = "more",
            ("more", "Back") => self.page = "",
            _ => return Err(format!("no button {label}")),
        }
        Ok(())
    }
    fn text(&mut self, t: &str) -> Result<(), String> {
        self.log.push(format!("text {t}"));
        Ok(())
    }
    fn key(&mut self, k: &str) -> Result<(), String> {
        self.log.push(format!("key {k}"));
        Ok(())
    }
    fn wait(&mut self, ms: u64) {
        self.log.push(format!("wait {ms}"));
    }
    fn screenshot(&mut self) -> Result<Vec<u8>, String> {
        Ok(vec![0x89, b'P', b'N', b'G'])
    }
}

#[test]
fn the_same_steps_tap_expect_and_save_files_on_a_device() {
    let mut d = Fake::default();
    let mut out = MemOut::default();
    let r = run_device_steps(&mut d, r#"{"name":"d","steps":[{"expect-control":"More"},{"tap":"More"},{"expect-text":"Settings"},{"expect-no-text":"Hello"},{"key":"esc"},{"wait":200},{"screenshot":"a.png"},{"dump-tree":"t.json"}]}"#, &mut out);
    assert!(r.passed(), "{}", r.render());
    assert_eq!(r.results.len(), 8);
    assert!(d.log.contains(&"click More".to_string()) && d.log.contains(&"key esc".to_string()) && d.log.contains(&"wait 200".to_string()));
    assert_eq!(out.files["a.png"], vec![0x89, b'P', b'N', b'G']);
    assert_eq!(out.files["t.json"], b"{\"page\":\"more\"}".to_vec());
}

#[test]
fn a_failed_expectation_names_what_the_device_showed_and_the_run_is_not_passed() {
    let mut d = Fake::default();
    let r = run_device_steps(&mut d, r#"[{"expect-text":"Nope"},{"expect-control":"Missing"},{"expect-no-text":"Hello"}]"#, &mut MemOut::default());
    assert!(!r.passed());
    let t = r.render();
    assert!(t.contains("1. FAIL expect-text Nope") && t.contains("`Hello`"), "{t}");
    assert!(t.contains("2. FAIL expect-control Missing") && t.contains("More, Quit"), "{t}");
    assert!(t.contains("3. FAIL expect-no-text Hello"), "{t}");
}

#[test]
fn the_devices_refusal_is_the_failure_and_the_run_goes_on() {
    let mut d = Fake { refuse_click: true, ..Default::default() };
    let r = run_device_steps(&mut d, r#"[{"tap":"More"},{"expect-text":"Hello"}]"#, &mut MemOut::default());
    assert!(!r.results[0].ok && r.results[0].note.contains("secret field"), "{}", r.render());
    assert!(r.results[1].ok);
}

#[test]
fn a_step_that_only_a_host_can_do_fails_by_name_and_text_the_device_hides_is_said() {
    let mut d = Fake::default();
    let r = run_device_steps(&mut d, r#"[{"resize":[100,100]},{"text-scale":2},{"golden":"x"},{"bogus":1}]"#, &mut MemOut::default());
    for (i, r) in r.results.iter().enumerate() {
        assert!(!r.ok, "{i}");
    }
    assert!(r.results[0].note.contains("headless"), "{}", r.results[0].note);
    struct Hidden;
    impl StepDevice for Hidden {
        fn screen(&mut self) -> Result<DeviceScreen, String> {
            Ok(DeviceScreen { app: "chat".into(), texts: vec![], buttons: vec!["Send".into()], text_hidden: true, json: "{}".into() })
        }
        fn click(&mut self, _: &str) -> Result<(), String> { Ok(()) }
        fn text(&mut self, _: &str) -> Result<(), String> { Ok(()) }
        fn key(&mut self, _: &str) -> Result<(), String> { Ok(()) }
        fn wait(&mut self, _: u64) {}
        fn screenshot(&mut self) -> Result<Vec<u8>, String> { Err("no screen".into()) }
    }
    let r = run_device_steps(&mut Hidden, r#"[{"expect-text":"hi"},{"expect-control":"Send"},{"screenshot":"a.png"}]"#, &mut MemOut::default());
    assert!(!r.results[0].ok && r.results[0].note.contains("does not give the text"), "{}", r.render());
    assert!(r.results[1].ok);
    assert!(!r.results[2].ok && r.results[2].note.contains("no screen"));
}

#[test]
fn a_bad_file_and_unsafe_names_are_refused() {
    let mut d = Fake::default();
    let r = run_device_steps(&mut d, "not json", &mut MemOut::default());
    assert!(!r.passed());
    let r = run_device_steps(&mut d, r#"[{"screenshot":"../x.png"},{"dump-tree":"/etc/x.json"}]"#, &mut MemOut::default());
    assert!(!r.results[0].ok && !r.results[1].ok);
}

// ---------------------------------------------------------------------------------------------------------------------------------------
// The step words that were Python-only or missing (lane steptype, 2026-12-16; KI-27501, KI-27003, KI-28001): type, clear, scroll, tap-nth,
// expect-switch, expect-focus, focus-next, focus-prev. Written first against a fake that knows its controls.

fn ctl(role: &str, name: &str, value: &str, flags: &[&str], x: i32, y: i32) -> DeviceControl {
    DeviceControl { role: role.into(), name: name.into(), value: value.into(), flags: flags.iter().map(|f| f.to_string()).collect(), x, y, w: 100, h: 40, secret: false }
}

/// A device with controls, a focus and a log of what was sent; `detail` is what `dev state --json` carries.
struct Rich {
    d: DeviceDetail,
    log: Vec<String>,
    field: String,
}

impl Rich {
    fn new(app: &str, focus: Option<(&str, &str, &str, bool)>, controls: Vec<DeviceControl>) -> Rich {
        let focus = focus.map(|(role, name, value, secret)| DeviceFocus { role: role.into(), name: name.into(), value: value.into(), secret });
        let field = focus.as_ref().map(|f| f.value.clone()).unwrap_or_default();
        Rich { d: DeviceDetail { app: app.into(), card_open: false, focus, controls, screen: (1280, 800) }, log: Vec::new(), field }
    }
}

impl StepDevice for Rich {
    fn screen(&mut self) -> Result<DeviceScreen, String> {
        Ok(DeviceScreen { app: self.d.app.clone(), texts: vec!["Page".into()], buttons: self.d.controls.iter().map(|c| c.name.clone()).collect(), text_hidden: false, json: "{}".into() })
    }
    fn click(&mut self, label: &str) -> Result<(), String> {
        self.log.push(format!("click {label}"));
        Ok(())
    }
    fn text(&mut self, t: &str) -> Result<(), String> {
        self.log.push(format!("text {t}"));
        self.field.push_str(t);
        if let Some(f) = self.d.focus.as_mut() {
            f.value = self.field.clone();
        }
        Ok(())
    }
    fn key(&mut self, k: &str) -> Result<(), String> {
        self.log.push(format!("key {k}"));
        if k == "Backspace" {
            self.field.pop();
            if let Some(f) = self.d.focus.as_mut() {
                f.value = self.field.clone();
            }
        }
        Ok(())
    }
    fn wait(&mut self, _: u64) {}
    fn screenshot(&mut self) -> Result<Vec<u8>, String> {
        Ok(vec![])
    }
    fn detail(&mut self) -> Result<DeviceDetail, String> {
        Ok(self.d.clone())
    }
    fn tap_at(&mut self, x: i32, y: i32) -> Result<(), String> {
        self.log.push(format!("tap {x},{y}"));
        Ok(())
    }
    fn wheel(&mut self, x: i32, y: i32, dy: i32, dx: i32) -> Result<(), String> {
        self.log.push(format!("wheel {x},{y} dy={dy} dx={dx}"));
        Ok(())
    }
}

fn run(d: &mut Rich, steps: &str) -> iyakki_ui_sdk::testkit::Report {
    run_device_steps(d, steps, &mut MemOut::default())
}

#[test]
fn type_goes_into_a_focused_plain_field_only() {
    let mut d = Rich::new("notes", Some(("field", "Title", "", false)), vec![]);
    let r = run(&mut d, r#"[{"type":"hello"}]"#);
    assert!(r.passed(), "{}", r.render());
    assert_eq!(d.log, vec!["text hello"]);
}

#[test]
fn type_is_refused_on_home_with_a_card_open_without_a_focus_and_in_every_secret_field_and_the_text_is_not_printed() {
    // Home: the text would be a string of one-key shortcuts
    let mut d = Rich::new("Home", Some(("field", "Search", "", false)), vec![]);
    let r = run(&mut d, r#"[{"type":"hunter2"}]"#);
    assert!(!r.passed() && d.log.is_empty(), "{}", r.render());
    // a card is open
    let mut d = Rich::new("notes", Some(("field", "Title", "", false)), vec![]);
    d.d.card_open = true;
    assert!(!run(&mut d, r#"[{"type":"x"}]"#).passed() && d.log.is_empty());
    // no focus
    let mut d = Rich::new("notes", None, vec![]);
    let r = run(&mut d, r#"[{"type":"x"}]"#);
    assert!(!r.passed() && r.render().contains("no text field"), "{}", r.render());
    // the focus is not a field (a button)
    let mut d = Rich::new("notes", Some(("button", "Save", "", false)), vec![]);
    assert!(!run(&mut d, r#"[{"type":"x"}]"#).passed() && d.log.is_empty());
    // secret by flag, and by name: password, vault, key, token, secret
    for (role, name, secret) in [("password field", "", true), ("field", "Vault passphrase", false), ("field", "API key", false), ("field", "Access token", false), ("field", "Client secret", false), ("field", "Password", false)] {
        let mut d = Rich::new("settings", Some((role, name, "", secret)), vec![]);
        let r = run(&mut d, r#"[{"type":"hunter2"}]"#);
        let t = r.render();
        assert!(!r.passed() && d.log.is_empty(), "{name}: {t}");
        assert!(!t.contains("hunter2"), "the text must never be printed for a secret field: {t}");
    }
}

#[test]
fn clear_empties_the_focused_field_by_its_length_and_checks_it_and_is_refused_where_type_is() {
    let mut d = Rich::new("notes", Some(("field", "Title", "abc", false)), vec![]);
    let r = run(&mut d, r#"[{"clear":"field"}]"#);
    assert!(r.passed(), "{}", r.render());
    assert_eq!(d.log, vec!["key End", "key Backspace", "key Backspace", "key Backspace"]);
    // a field that stays full (a device that ignores the keys) fails
    struct Stuck(Rich);
    impl StepDevice for Stuck {
        fn screen(&mut self) -> Result<DeviceScreen, String> { self.0.screen() }
        fn click(&mut self, l: &str) -> Result<(), String> { self.0.click(l) }
        fn text(&mut self, t: &str) -> Result<(), String> { self.0.text(t) }
        fn key(&mut self, _: &str) -> Result<(), String> { Ok(()) }
        fn wait(&mut self, _: u64) {}
        fn screenshot(&mut self) -> Result<Vec<u8>, String> { Ok(vec![]) }
        fn detail(&mut self) -> Result<DeviceDetail, String> { self.0.detail() }
    }
    let mut s = Stuck(Rich::new("notes", Some(("field", "Title", "abc", false)), vec![]));
    let r = run_device_steps(&mut s, r#"[{"clear":"field"}]"#, &mut MemOut::default());
    assert!(!r.passed() && r.render().contains("still holds"), "{}", r.render());
    let mut d = Rich::new("settings", Some(("field", "Token", "abc", false)), vec![]);
    assert!(!run(&mut d, r#"[{"clear":"field"}]"#).passed() && d.log.is_empty());
    let mut d = Rich::new("Home", None, vec![]);
    assert!(!run(&mut d, r#"[{"clear":"field"}]"#).passed() && d.log.is_empty());
}

#[test]
fn scroll_turns_the_wheel_at_a_place_over_a_control_or_the_screen_middle() {
    let mut d = Rich::new("settings", None, vec![ctl("button", "Overview", "", &[], 200, 300)]);
    let r = run(&mut d, r#"[{"scroll":"down 5 over Overview"},{"scroll":"up"},{"scroll":"right 2 at 10,20"},{"scroll":"left 99"},{"scroll":"down 3 over Missing"},{"scroll":"sideways"}]"#);
    let t = r.render();
    assert_eq!(d.log, vec!["wheel 250,320 dy=-5 dx=0", "wheel 640,400 dy=3 dx=0", "wheel 10,20 dy=0 dx=-2"], "{t}");
    assert!(r.results[0].ok && r.results[1].ok && r.results[2].ok);
    assert!(!r.results[3].ok && t.contains("1 to 50"), "{t}");
    assert!(!r.results[4].ok && t.contains("no control named `Missing`"), "{t}");
    assert!(!r.results[5].ok);
}

#[test]
fn tap_nth_taps_the_nth_control_of_the_same_name_top_to_bottom_then_left_to_right() {
    let cs = vec![ctl("button", "Details", "", &[], 300, 400), ctl("button", "Details", "", &[], 100, 50), ctl("button", "Details", "", &[], 500, 50), ctl("button", "Other", "", &[], 0, 0)];
    let mut d = Rich::new("widgets", None, cs);
    let r = run(&mut d, r#"[{"tap-nth":"Details#1"},{"tap-nth":"Details#2"},{"tap-nth":"Details#3"},{"tap-nth":"Details#4"},{"tap-nth":"Details#0"},{"tap-nth":"Details"}]"#);
    assert_eq!(d.log, vec!["tap 150,70", "tap 550,70", "tap 350,420"], "{}", r.render());
    assert!(r.results[..3].iter().all(|x| x.ok));
    assert!(!r.results[3].ok && r.render().contains("3 control(s) named `Details`"), "{}", r.render());
    assert!(!r.results[4].ok && !r.results[5].ok);
}

#[test]
fn tap_nth_refuses_a_secret_control_and_the_power_sign_out_install_words() {
    let mut s = ctl("button", "Code", "", &[], 10, 10);
    s.secret = true;
    let mut d = Rich::new("settings", None, vec![s, ctl("button", "Power", "", &[], 10, 100), ctl("button", "Sign out", "", &[], 10, 200), ctl("button", "Install", "", &[], 10, 300), ctl("button", "Restart", "", &[], 10, 400)]);
    let r = run(&mut d, r#"[{"tap-nth":"Code#1"},{"tap-nth":"Power#1"},{"tap-nth":"Sign out#1"},{"tap-nth":"Install#1"},{"tap-nth":"Restart#1"}]"#);
    assert!(d.log.is_empty(), "{:?}", d.log);
    assert!(r.results.iter().all(|x| !x.ok), "{}", r.render());
    assert!(r.results[0].note.contains("secret"), "{}", r.render());
}

#[test]
fn expect_switch_reads_the_real_state_and_a_contradiction_fails() {
    let cs = vec![
        ctl("switch", "Tabular figures", "off", &[], 10, 10),
        ctl("switch", "Dark", "on", &["checked"], 10, 60),
        ctl("checkbox", "Remember", "", &["checked"], 10, 110),
        ctl("switch", "Odd", "off", &["checked"], 10, 160),
        ctl("button", "Save", "", &[], 10, 210),
    ];
    let mut d = Rich::new("settings", None, cs);
    let r = run(&mut d, r#"[{"expect-switch":"Tabular figures=off"},{"expect-switch":"Dark=on"},{"expect-switch":"Remember=on"},{"expect-switch":"Dark=off"},{"expect-switch":"Odd=on"},{"expect-switch":"Save=on"},{"expect-switch":"Dark=maybe"}]"#);
    let t = r.render();
    assert!(r.results[0].ok && r.results[1].ok && r.results[2].ok, "{t}");
    assert!(!r.results[3].ok && t.contains("shows `on`"), "{t}");
    assert!(!r.results[4].ok && t.contains("disagree"), "{t}");
    assert!(!r.results[5].ok && t.contains("no switch named `Save`") && t.contains("`Dark`"), "{t}");
    assert!(!r.results[6].ok);
}

#[test]
fn expect_focus_and_the_focus_walk_keys() {
    let mut d = Rich::new("widgets", Some(("button", "Details", "", false)), vec![]);
    let r = run(&mut d, r#"[{"expect-focus":"Details"},{"focus-next":""},{"focus-prev":""},{"expect-focus":"Overview"}]"#);
    assert_eq!(d.log, vec!["key Tab", "key BackTab"]);
    assert!(r.results[0].ok && r.results[1].ok && r.results[2].ok);
    assert!(!r.results[3].ok && r.render().contains("the focus is on `Details`"), "{}", r.render());
    let mut d = Rich::new("widgets", None, vec![]);
    assert!(!run(&mut d, r#"[{"expect-focus":"Details"}]"#).passed());
    // a secret field's name is never said back
    let mut d = Rich::new("settings", Some(("password field", "Vault passphrase", "[hidden]", true)), vec![]);
    let r = run(&mut d, r#"[{"expect-focus":"x"}]"#);
    assert!(!r.passed() && !r.render().contains("Vault"), "{}", r.render());
}

#[test]
fn a_key_on_home_must_be_a_movement_key_when_the_device_can_say_where_it_is() {
    for k in ["esc", "Escape", "q", "p", "o", "ctrl+tab"] {
        let mut d = Rich::new("Home", None, vec![]);
        let r = run(&mut d, &format!(r#"[{{"key":"{k}"}}]"#));
        let want_ok = k == "ctrl+tab";
        assert_eq!(r.passed(), want_ok, "{k}: {}", r.render());
        assert_eq!(d.log.is_empty(), !want_ok, "{k}");
    }
    let mut d = Rich::new("Home", None, vec![]);
    assert!(run(&mut d, r#"[{"key":"tab"},{"key":"s"},{"key":"Down"}]"#).passed());
    // the chords of the second walk key reach the device as typed (KI-28001)
    let mut d = Rich::new("widgets", None, vec![]);
    assert!(run(&mut d, r#"[{"key":"Ctrl+Tab"},{"key":"Ctrl+Shift+Tab"},{"key":"F6"}]"#).passed());
    assert_eq!(d.log, vec!["key Ctrl+Tab", "key Ctrl+Shift+Tab", "key F6"]);
}

#[test]
fn a_device_that_cannot_say_its_controls_refuses_the_words_that_need_them() {
    let mut d = Fake::default();
    let r = run_device_steps(&mut d, r#"[{"type":"abc"},{"clear":"x"},{"scroll":"down"},{"tap-nth":"More#1"},{"expect-switch":"A=on"},{"expect-focus":"A"}]"#, &mut MemOut::default());
    assert!(r.results.iter().all(|x| !x.ok && x.note.contains("cannot")), "{}", r.render());
    assert!(!d.log.iter().any(|l| l.starts_with("text")), "{:?}", d.log);
}

/// Found on a QEMU guest (2026-12-16): the state shows the last Backspace one look late, so `clear` looks again before it says the field is full.
#[test]
fn clear_looks_again_when_the_screen_shows_the_last_key_a_moment_late() {
    struct Late {
        inner: Rich,
        looks: u32,
    }
    impl StepDevice for Late {
        fn screen(&mut self) -> Result<DeviceScreen, String> { self.inner.screen() }
        fn click(&mut self, l: &str) -> Result<(), String> { self.inner.click(l) }
        fn text(&mut self, t: &str) -> Result<(), String> { self.inner.text(t) }
        fn key(&mut self, k: &str) -> Result<(), String> { self.inner.key(k) }
        fn wait(&mut self, _: u64) {}
        fn screenshot(&mut self) -> Result<Vec<u8>, String> { Ok(vec![]) }
        fn detail(&mut self) -> Result<DeviceDetail, String> {
            let mut d = self.inner.detail()?;
            self.looks += 1;
            // the first look after the keys still shows one character
            if self.looks == 2 {
                if let Some(f) = d.focus.as_mut() {
                    f.value = "a".into();
                }
            }
            Ok(d)
        }
    }
    let mut d = Late { inner: Rich::new("notes", Some(("field", "Title", "abc", false)), vec![]), looks: 0 };
    let r = run_device_steps(&mut d, r#"[{"clear":"field"}]"#, &mut MemOut::default());
    assert!(r.passed(), "{}", r.render());
}
