//! `log_keep_days`: how many days of the persistent system log are kept (F-SYS-04). Changed only through the core's settings.

use std::sync::{Arc, Mutex};

use iyakki_core_api::contract::*;

use super::settings::CoreSettings;
use crate::settings::SettingsStore;

fn core(tag: &str) -> (CoreSettings, Arc<Mutex<SettingsStore>>, std::path::PathBuf) {
    let d = crate::testdir::unique("iyakki-logdays", tag);
    let store = Arc::new(Mutex::new(SettingsStore::open(&d.join("settings.json")).unwrap()));
    (CoreSettings::new(store.clone()), store, d.join("settings.json"))
}

fn admin() -> CallContext {
    CallContext::local("tester", true)
}

#[test]
fn the_keep_days_key_is_seven_by_default_one_to_ninety_and_changed_through_the_core_only() {
    let (c, store, file) = core("key");
    let spec = c.schema(&admin()).unwrap().into_iter().find(|s| s.key == "log_keep_days").expect("the key is in the schema");
    assert!(matches!(spec.kind, SettingKind::Int { min: 1, max: 90 }), "{:?}", spec.kind);
    assert_eq!(spec.default, SettingValue::Int(7));
    assert_eq!(c.get(&admin(), "log_keep_days").unwrap(), SettingValue::Int(7), "not set: seven");
    c.set(&admin(), "log_keep_days", SettingValue::Int(30), None).unwrap();
    assert_eq!(c.get(&admin(), "log_keep_days").unwrap(), SettingValue::Int(30));
    assert_eq!(store.lock().unwrap().get().log_keep_days, 30);
    assert!(std::fs::read_to_string(&file).unwrap().contains("\"log_keep_days\": 30"), "the log writer reads this file");
    for bad in [0, 91, -5] {
        let e = c.set(&admin(), "log_keep_days", SettingValue::Int(bad), None).unwrap_err();
        assert_eq!(e.code, ErrorCode::InvalidInput, "{bad}");
    }
    assert_eq!(c.get(&admin(), "log_keep_days").unwrap(), SettingValue::Int(30), "refused changes change nothing");
    // a person who is not an administrator reads but does not change it
    let person = CallContext::local("amy", false);
    assert_eq!(c.get(&person, "log_keep_days").unwrap(), SettingValue::Int(30));
    assert_eq!(c.set(&person, "log_keep_days", SettingValue::Int(3), None).unwrap_err().code, ErrorCode::Denied);
    // a hand-edited file with a number out of range is refused when the store reads it
    let mut s = store.lock().unwrap();
    assert!(s.update(|x| x.log_keep_days = 500).is_err(), "the store's own rule");
}
