//! A phone that connects over Bluetooth before any screen or Devices pane exists must find a speaker: the core registers it when it starts
//! (it used to be registered only when the Devices pane was created, so the page said "no speaker set up for Bluetooth audio").
//! The registration is process-wide, so this file holds one test.
#![cfg(target_os = "linux")]

use std::sync::Arc;

struct Dead;
impl iyakki_proxy::Upstream for Dead {
    fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
        Err("offline".into())
    }
}

#[test]
fn the_speaker_is_registered_at_core_start_without_any_pane() {
    let d = std::env::temp_dir().join(format!("iyakki-btspk-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let svc = iyakki_agent::services::Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
    assert!(!iyakki_core_local::devctl::a2dp_sys::output_factory_set(), "nothing has registered a speaker yet");
    // what the core does at start, before any UI program connects
    iyakki_compose::rpc::install_bluetooth_speaker(&svc);
    assert!(iyakki_core_local::devctl::a2dp_sys::output_factory_set(), "a phone that connects now finds a speaker");
    let _ = std::fs::remove_dir_all(&d);
}
