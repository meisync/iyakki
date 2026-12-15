//! The step file run against a device (F-SDK-9999n): the same JSON file, a `StepDevice` instead of a `Host`. Written first (TDD-RULE), against a fake device.

use iyakki_ui_sdk::testkit::MemOut;
use iyakki_ui_sdk::testkit_device::{run_device_steps, DeviceScreen, StepDevice};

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
    let r = run_device_steps(&mut d, r#"{"name":"d","steps":[{"expect-control":"More"},{"tap":"More"},{"expect-text":"Settings"},{"expect-no-text":"Hello"},{"key":"esc"},{"type":"abc"},{"wait":200},{"screenshot":"a.png"},{"dump-tree":"t.json"}]}"#, &mut out);
    assert!(r.passed(), "{}", r.render());
    assert_eq!(r.results.len(), 9);
    assert!(d.log.contains(&"click More".to_string()) && d.log.contains(&"key esc".to_string()) && d.log.contains(&"text abc".to_string()) && d.log.contains(&"wait 200".to_string()));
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
