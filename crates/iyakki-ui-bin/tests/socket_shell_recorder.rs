//! KI-3990 on the PRODUCTION path: the screen program built by `socket_shell::environment` (the code `iyakki-ui` runs) must hold the core's recorder, not the
//! `NoRecorders` stub ("this core cannot record" on the Lenovo and the HP, 2026-12-05). The core serves `CoreRecording` over the real socket with a made-up
//! microphone. Its own test binary: the recorder is a process-wide one-shot cell. Linux only.
#![cfg(all(target_os = "linux", feature = "socket-shell"))]

mod common;

use std::sync::Arc;

use common::Device;
use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiSocketConfig};
use iyakki_agent_api::HelpersB7;
use iyakki_shared::voice::{SpeakOpts, VoiceSettings};
use iyakki_shared::voicedesk::fakes::FakeRecorders;
use iyakki_shared::voicedesk::{Mic, Recorders};
use iyakki_ui_bin::socket_shell::environment;
use iyakki_ui_rpc::{AudioEnv, AudioOf};

struct Helpers(Arc<FakeRecorders>);
impl HelpersB7 for Helpers {
    fn system_recorders(&self) -> Option<Arc<dyn Recorders>> {
        Some(self.0.clone())
    }
}

struct Env;
impl AudioEnv for Env {
    fn voice_settings(&self) -> VoiceSettings {
        VoiceSettings::default()
    }
    fn reading_synth(&self, _: SpeakOpts) -> Arc<dyn iyakki_shared::story::Synth> {
        unreachable!("no reading in this test")
    }
    fn transcribe(&self, pcm: &[i16]) -> Result<String, String> {
        Ok(format!("heard {}", pcm.len()))
    }
}

#[test]
fn the_program_the_real_entry_builds_holds_the_cores_recorder_not_the_stub() {
    let dev = Device::new("recorder");
    let core = iyakki_agent::contract_local::core_for(&dev.svc);
    let rec = Arc::new(FakeRecorders { mics: vec![Mic { id: "plughw:1,0".into(), label: "ALC287 Analog".into(), usb: false }], audio: vec![1, 2, 3], ..Default::default() });
    let audio = AudioOf::new(Arc::new(Env), Arc::new(Helpers(rec)), Arc::new(iyakki_agent::facets_b1::RealB1));
    let roots = dev.roots().with_audio(audio);
    let facets = Facets { rpc: Some(roots.factory()), ..Facets::default() };
    let cfg = UiSocketConfig { enabled: true, scopes: vec!["settings:read".into()], account: "ui".into(), admin: false, rpc: true };
    let on = start_with(&core, &cfg, "iyakki-test", &dev.dir.join("rec.sock"), &facets).unwrap();
    let _env = environment(on.path(), false, 3, &std::thread::yield_now).unwrap();
    let recorders = iyakki_apps::recorders();
    assert!(!recorders.keeps_sound(), "the program's recorder is the core's (the sound stays in the core), not NoRecorders");
    let e = recorders.start("x", 5).err().expect("nobody is signed in on this connection");
    assert!(!e.contains("this core cannot record"), "{e}");
}
