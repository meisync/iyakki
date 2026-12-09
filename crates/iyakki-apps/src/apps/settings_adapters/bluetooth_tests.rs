//! The Bluetooth adapter: the library's plain values and the hardware library's own agree (the library keeps small copies of three helper
//! functions and one sentence, so a test holds them to the originals), and the port drives the hardware `Control` the way the old page did.

use super::*;
use iyakki_core_api::device_types::devctl::btview::Controller as HwController;
use iyakki_core_api::device_types::devctl::Volume;

const KINDS: [btmgmt::Kind; 8] = [btmgmt::Kind::Keyboard, btmgmt::Kind::Mouse, btmgmt::Kind::Gamepad, btmgmt::Kind::Headphones, btmgmt::Kind::Speaker, btmgmt::Kind::Phone, btmgmt::Kind::Computer, btmgmt::Kind::Other];

#[test]
fn the_librarys_kind_helpers_answer_like_the_hardware_librarys_for_every_kind() {
    for k in KINDS {
        let l = kind_in(k);
        assert_eq!(kind_out(l), k);
        assert_eq!(lib::kind_label(l), bthid::kind_label(k), "{k:?}");
        assert_eq!(lib::is_hid_kind(l), bthid::is_hid_kind(k), "{k:?}");
        assert_eq!(lib::is_pairable_for_sound_or_input(l), bthid::is_pairable_for_sound_or_input(k), "{k:?}");
    }
    assert_eq!((lib::ADDR_BREDR, lib::ADDR_LE_PUBLIC, lib::ADDR_LE_RANDOM), (btmgmt::ADDR_BREDR, btmgmt::ADDR_LE_PUBLIC, btmgmt::ADDR_LE_RANDOM));
}

#[test]
fn the_typed_passkey_and_pin_checks_say_the_same_words_in_both() {
    for t in ["", "12345", "1234567", "12a456", " 123456 ", "123456"] {
        assert_eq!(lib::check_typed_passkey(t), bthid::check_typed_passkey(t), "{t:?}");
    }
    for t in ["", "0000", "12345678901234567", "a\u{7}b", "ok pin"] {
        assert_eq!(lib::check_typed_pin(t), bthid::check_typed_pin(t), "{t:?}");
    }
}

#[test]
fn a_found_device_makes_the_round_trip_unchanged() {
    for k in KINDS {
        let f = btmgmt::Found { address: "AA:BB:CC:DD:EE:01".into(), addr_type: 2, rssi: -61, name: "Thing".into(), class: Some(0x2540), appearance: Some(961), services: vec![0x1812, 0x110b], kind: k };
        assert_eq!(found_out(&found_in(f.clone())), f);
    }
}

#[test]
fn the_audio_card_line_is_the_same_sentence_for_every_state() {
    let dev = |state, codec: &str, error: Option<&str>| a2dp::AudioDeviceView { address: "AA:00:00:00:00:09".into(), name: "Pixel".into(), state, codec: codec.into(), error: error.map(|e| e.to_string()), packets: 3, lost: 1 };
    let views = [
        a2dp::AudioView::default(),
        a2dp::AudioView { ready: false, why_not: "no sockets".into(), ..Default::default() },
        a2dp::AudioView { ready: true, ..Default::default() },
        a2dp::AudioView { ready: true, pairing_open: true, aac_note: "AAC is available".into(), ..Default::default() },
        a2dp::AudioView { ready: true, device: Some(dev(a2dp::AudioState::Connected, "", None)), ..Default::default() },
        a2dp::AudioView { ready: true, device: Some(dev(a2dp::AudioState::Playing, "SBC 44.1 kHz", None)), ..Default::default() },
        a2dp::AudioView { ready: true, device: Some(dev(a2dp::AudioState::Playing, "SBC", Some("the speaker could not be opened"))), ..Default::default() },
    ];
    for v in views {
        assert_eq!(audio_in(v.clone()).line(), v.line());
    }
}

#[test]
fn every_pairing_state_and_tether_state_crosses_unchanged() {
    use bthid::PairState as H;
    use lib::PairState as L;
    let pairs = [
        (H::Idle, L::Idle),
        (H::Running("a".into()), L::Running("a".into())),
        (H::Confirm("a".into(), 7), L::Confirm("a".into(), 7)),
        (H::ConfirmNoNumber("a".into()), L::ConfirmNoNumber("a".into())),
        (H::ShowPasskey("a".into(), 8), L::ShowPasskey("a".into(), 8)),
        (H::ShowPin("a".into(), "0000".into()), L::ShowPin("a".into(), "0000".into())),
        (H::TypePasskey("a".into()), L::TypePasskey("a".into())),
        (H::TypePin("a".into(), true), L::TypePin("a".into(), true)),
        (H::Done(Ok("a".into())), L::Done(Ok("a".into()))),
        (H::Done(Err("no".into())), L::Done(Err("no".into()))),
    ];
    for (h, l) in pairs {
        assert_eq!(pair_in(h), l);
    }
    let t = |state| bt_pan::TetherView { address: "AA".into(), name: "P".into(), state };
    assert_eq!(tether_in(t(bt_pan::TetherState::Connecting)).state, lib::TetherState::Connecting);
    assert_eq!(tether_in(t(bt_pan::TetherState::Failed("x".into()))).state, lib::TetherState::Failed("x".into()));
}

/// A `Control` that answers one controller and remembers what it was asked.
struct Hw {
    calls: Mutex<Vec<String>>,
    audio_calls: Mutex<Vec<String>>,
}

impl dc::Control for Hw {
    fn set_link(&self, _: &str, _: bool) -> Result<(), String> {
        Ok(())
    }
    fn ipv4(&self) -> Vec<(String, String)> {
        vec![(dc::BT_PAN_IFACE.into(), "192.168.44.2".into())]
    }
    fn volume(&self, _: u32) -> Option<Volume> {
        None
    }
    fn change_volume(&self, _: u32, _: Option<i32>) -> Result<Volume, String> {
        Err("no".into())
    }
    fn set_volume(&self, _: u32, _: u32) -> Result<Volume, String> {
        Err("no".into())
    }
    fn dhcp(&self, _: &str) -> Result<(), String> {
        Ok(())
    }
    fn bt_controllers(&self) -> Result<Vec<HwController>, String> {
        Ok(vec![HwController { index: 0, configured: true, address: "11:22:33:44:55:66".into(), version: Some(6), manufacturer: 2, supported: 0x281, current: 1, name: "x".into() }])
    }
    fn bt_power(&self, i: u16, on: bool) -> Result<(), String> {
        self.calls.lock().unwrap().push(format!("power {i} {on}"));
        Err("could not switch the controller on: failed".into())
    }
    fn bt_audio_connect(&self, a: &str) -> Result<(), String> {
        self.audio_calls.lock().unwrap().push(format!("hw audio {a}"));
        Ok(())
    }
}

fn adapter() -> (BtAdapter, Arc<Hw>) {
    let hw = Arc::new(Hw { calls: Mutex::default(), audio_calls: Mutex::default() });
    let roots = dc::Roots { sys: "/nonexistent-iyakki-test/sys".into(), proc_: "/nonexistent-iyakki-test/proc".into() };
    (BtAdapter::new(hw.clone(), roots), hw)
}

#[test]
fn a_refused_power_request_is_worded_by_the_hardware_librarys_own_function() {
    let (a, hw) = adapter();
    let e = a.power_controller(0, true, (false, false)).unwrap_err();
    assert!(e.contains("gave no reason"), "{e}");
    assert_eq!(a.power_controller(0, true, (false, true)).unwrap_err(), btstate::power_failure("could not switch the controller on: failed", true, (false, true)));
    assert_eq!(hw.calls.lock().unwrap().len(), 2);
}

#[test]
fn the_tether_link_has_the_hardware_librarys_name_and_address() {
    let (a, _) = adapter();
    assert_eq!(a.tether_iface(), "iyakbt0");
    assert_eq!(a.tether_address().as_deref(), Some("192.168.44.2"));
}

struct Route(Mutex<Vec<String>>);

impl BtAudio for Route {
    fn apply(&self, action: &BtAudioAction) -> Result<String, String> {
        self.0.lock().unwrap().push(format!("{action:?}"));
        Ok("ok".into())
    }
}

#[test]
fn audio_goes_through_the_cores_route_once_it_is_attached_and_through_the_control_before() {
    let (a, hw) = adapter();
    a.audio_connect("AA:00:00:00:00:09").unwrap();
    assert_eq!(hw.audio_calls.lock().unwrap().clone(), vec!["hw audio AA:00:00:00:00:09"]);
    let route = Arc::new(Route(Mutex::default()));
    let handle: Arc<dyn BtAudio> = route.clone();
    a.attach(Box::new(handle));
    a.audio_connect("AA:00:00:00:00:09").unwrap();
    a.audio_pairing(true).unwrap();
    assert_eq!(hw.audio_calls.lock().unwrap().len(), 1, "the control is not asked once the route is there");
    assert_eq!(route.0.lock().unwrap().clone(), vec!["ConnectAt { address: \"AA:00:00:00:00:09\" }".to_string(), "Pairing { on: true }".to_string()]);
    // something that is not the route is ignored
    a.attach(Box::new(5u32));
    a.audio_disconnect().unwrap();
    assert_eq!(route.0.lock().unwrap().len(), 3);
}

#[test]
fn the_state_the_library_gets_names_the_controller_and_its_two_lines() {
    let (a, _) = adapter();
    // no adapter in the sysfs: the kernel's list is not asked, so there is no controller
    let s = a.state();
    assert!(s.controller.is_none() && s.headline.is_none() && s.detail.is_none());
    assert_eq!(s.adapters, 0);
}

#[test]
fn the_adapter_passes_on_what_the_device_control_says_when_it_did_not_answer() {
    struct Silent;
    impl iyakki_core_api::device_types::devctl::Control for Silent {
        fn set_link(&self, _: &str, _: bool) -> Result<(), String> {
            Ok(())
        }
        fn ipv4(&self) -> Vec<(String, String)> {
            vec![]
        }
        fn volume(&self, _: u32) -> Option<iyakki_core_api::device_types::devctl::Volume> {
            None
        }
        fn change_volume(&self, _: u32, _: Option<i32>) -> Result<iyakki_core_api::device_types::devctl::Volume, String> {
            Err("none".into())
        }
        fn set_volume(&self, _: u32, _: u32) -> Result<iyakki_core_api::device_types::devctl::Volume, String> {
            Err("none".into())
        }
        fn dhcp(&self, _: &str) -> Result<(), String> {
            Ok(())
        }
        fn bt_unserved(&self) -> Option<String> {
            Some("the device control".into())
        }
    }
    let roots = iyakki_core_api::device_types::devctl::Roots { sys: "/nonexistent".into(), proc_: "/nonexistent".into() };
    let a = BtAdapter::new(Arc::new(Silent), roots);
    assert_eq!(a.unserved().as_deref(), Some("the device control"));
    let (b, _hw) = adapter();
    assert_eq!(b.unserved(), None, "a control that answers has nothing to say");
}
