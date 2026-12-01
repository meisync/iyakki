//! What stayed in `iyakki-apps` of the Bluetooth model's tests: the pairing notice (it reads the hardware's own pairing state) and the
//! library model over the real port, made by `BtModel::new` from a `Control` and the hardware roots. The other 34 tests of the model moved into
//! the library (`iyakki-settings-devices`, `bt/model_tests.rs`) and run there over the in-memory fake.

use super::*;
use iyakki_core_api::device_types::devctl::bthid::{DeviceView as HwDevice, LinkState as HwLink, PairState as HwPair};
use iyakki_core_api::device_types::devctl::Volume;

struct Dev {
    devs: Vec<HwDevice>,
    pair: HwPair,
}

impl Control for Dev {
    fn set_link(&self, _: &str, _: bool) -> Result<(), String> {
        Ok(())
    }
    fn ipv4(&self) -> Vec<(String, String)> {
        Vec::new()
    }
    fn volume(&self, _: u32) -> Option<Volume> {
        None
    }
    fn change_volume(&self, _: u32, _: Option<i32>) -> Result<Volume, String> {
        Err("no volume in this test".into())
    }
    fn set_volume(&self, _: u32, _: u32) -> Result<Volume, String> {
        Err("no volume in this test".into())
    }
    fn dhcp(&self, _: &str) -> Result<(), String> {
        Ok(())
    }
    fn bt_devices(&self) -> Vec<HwDevice> {
        self.devs.clone()
    }
    fn bt_pair_state(&self) -> HwPair {
        self.pair.clone()
    }
}

fn model_with(devs: Vec<HwDevice>, pair: HwPair) -> BtModel {
    // a path that does not exist: the hardware reads find nothing
    let roots = Roots { sys: "/nonexistent-iyakki-test/sys".into(), proc_: "/nonexistent-iyakki-test/proc".into() };
    BtModel::new(Arc::new(Dev { devs, pair }), roots)
}

#[test]
fn the_pairing_notice_asks_for_the_answer_in_settings_for_each_kind_of_request() {
    let notice = |pair: HwPair| pairing_notice(&Dev { devs: vec![], pair });
    assert_eq!(notice(HwPair::Confirm("Test Phone".into(), 123456)).unwrap(), "Test Phone wants to pair. Open Settings, Bluetooth to answer.");
    assert_eq!(notice(HwPair::ConfirmNoNumber("Test Phone".into())).unwrap(), "Test Phone wants to pair. Open Settings, Bluetooth to answer.");
    assert_eq!(notice(HwPair::ShowPasskey("K380".into(), 1234)).unwrap(), "K380 is pairing: Settings, Bluetooth shows what to type.");
    assert_eq!(notice(HwPair::TypePasskey("K380".into())).unwrap(), "K380 is pairing: Settings, Bluetooth asks for the number it shows.");
    assert_eq!(notice(HwPair::Idle), None);
}

#[test]
fn the_model_made_over_a_control_reads_the_paired_devices_through_the_real_port() {
    let dev = |a: &str, k: &str, n: &str| HwDevice { address: a.into(), addr_type: 0, name: n.into(), kind: k.into(), state: HwLink::Disconnected };
    let mut m = model_with(vec![dev("AA:00:00:00:00:01", "keyboard", "K380"), dev("AA:00:00:00:00:02", "mouse", "")], HwPair::Idle);
    m.poll(0);
    assert_eq!(m.devices.len(), 2);
    assert_eq!(m.paired_name("aa:00:00:00:00:01").as_deref(), Some("K380"));
    assert_eq!(m.paired_name("AA:00:00:00:00:02").as_deref(), Some("AA:00:00:00:00:02"));
    // a path that does not exist: no adapter, and the first poll logs that once
    assert_eq!(m.view.switch, Switch::NoAdapter);
    assert_eq!(m.take_log(), vec!["bluetooth controller none address none powered off radio on firmware not needed".to_string()]);
}

#[test]
fn the_pairing_the_hardware_reports_arrives_in_the_library_model_as_the_same_state() {
    let mut m = model_with(vec![], HwPair::TypePin("Mouse".into(), true));
    m.poll(0);
    assert_eq!(m.pair, PairState::TypePin("Mouse".into(), true));
}
