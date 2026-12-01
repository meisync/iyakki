//! The sound probe over the UI socket (KI-1097): the Sound and Devices pages of the UI program read and send the Bluetooth sound route through it.
//! Before this file `sound_probe()` was the agent facade's quiet default: the Bluetooth row showed nothing and "send the sound to the headphones"
//! did nothing. The object is `CoreSoundProbe`, one per connection, served by the core.
//!
//! Served here (the four calls the pages use that cross as plain data): `audio_mixing`, `bluetooth_sound_view`, `bluetooth_sound_start`,
//! `bluetooth_sound_stop`. Every other `SoundProbeFacet` method is NOT served yet: it answers the trait default in the program (listed with its
//! reason in `iyakki-ui-rpc/tests/agent_facets_quiet.rs`, KI-1097).
//!
//! The rules, kept in this one file:
//! * Who: every call acts for the account signed in on the connection. Nobody signed in is refused.
//! * Administrators: starting or stopping the Bluetooth sound route changes the sound of the WHOLE computer, so it is for an administrator only.
//!   This is the core's own choice (the page shows no rule of its own for it); the decision is recorded in KI-1097 for the owner to confirm.
//! * What the screen names: an address of a paired device, as a word (at most 256 characters). The data folder is the core's own.
//! * Audit: `soundprobe.bluetooth-start` and `soundprobe.bluetooth-stop`, with the account and the outcome only (never the address).

use std::path::Path;
use std::sync::Arc;

use iyakki_agent_api::{BtSoundView, ServicesHandle, SoundProbeFacet};
use serde_json::{json, Value};

use crate::served::{Served, ServedParts};
use crate::served_quickinstall::{acting, administrator};
use crate::{de, ser, Obj, Registry, Rpc, ServicesRoot};

const IFACE: &str = "CoreSoundProbe";
/// The longest address a screen may send (a Bluetooth address is 17 characters; a name of a device is never sent here).
const MAX_ADDRESS: usize = 256;

/// The core's end: the real facet as the root object `CoreSoundProbe`.
pub(crate) fn serve_sound_probe_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "core_sound_probe" => ServedParts::need(&root.parts.sound_probe, "sound probe").and_then(|facet| {
            let svc = root.svc.clone();
            ser(&reg.add(Obj::Served(Arc::new(SoundProbeObj { facet, svc }))))
        }),
        _ => return None,
    })
}

struct SoundProbeObj {
    facet: Arc<dyn SoundProbeFacet>,
    svc: Arc<dyn ServicesHandle>,
}

fn audit(reg: &Registry<'_>, call: &str, me: &str, outcome: &str) {
    if let Some(f) = reg.side().audit {
        f(&format!("soundprobe.{call}"), &format!("{me} via the UI program: {outcome}"));
    }
}

impl Served for SoundProbeObj {
    fn iface(&self) -> &'static str {
        IFACE
    }

    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        match method {
            "audio_mixing" => {
                acting(reg)?;
                ser(&self.facet.audio_mixing())
            }
            "bluetooth_sound_view" => {
                acting(reg)?;
                ser(&self.facet.bluetooth_sound_view())
            }
            "bluetooth_sound_start" => {
                let me = acting(reg)?;
                administrator(reg, &me)?;
                let (address,): (String,) = de(a)?;
                if address.chars().count() > MAX_ADDRESS {
                    return Err("that address is too long".into());
                }
                let r = self.facet.bluetooth_sound_start(self.svc.dir(), &address);
                audit(reg, "bluetooth-start", &me, if r.is_ok() { "the sound goes to the paired speaker" } else { "the sound was not sent to the speaker" });
                ser(&r)
            }
            "bluetooth_sound_stop" => {
                let me = acting(reg)?;
                administrator(reg, &me)?;
                let r = self.facet.bluetooth_sound_stop(self.svc.dir());
                audit(reg, "bluetooth-stop", &me, if r.is_ok() { "the speakers play again" } else { "the sound route was not stopped" });
                ser(&r)
            }
            other => Err(format!("{IFACE} has no call {other}")),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------- the program's end

/// The sound probe as the program has it: asks the core for the four calls it serves; every other method keeps the trait's default.
pub struct RemoteSoundProbe {
    rpc: Rpc,
    obj: u64,
}

impl RemoteSoundProbe {
    /// Ask the core for its sound probe object; the error is the core's own sentence.
    pub fn connect(rpc: &Rpc) -> Result<Arc<RemoteSoundProbe>, String> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_sound_probe", json!([]))?;
        Ok(Arc::new(RemoteSoundProbe { rpc: rpc.clone(), obj }))
    }

    fn ask<T: serde::de::DeserializeOwned>(&self, method: &str, args: Value) -> Result<T, String> {
        self.rpc.call::<T>(IFACE, self.obj, method, args)
    }
}

impl SoundProbeFacet for RemoteSoundProbe {
    fn audio_mixing(&self) -> bool {
        match self.ask::<bool>("audio_mixing", json!([])) {
            Ok(v) => v,
            Err(why) => {
                eprintln!("iyakki-ui: sound mixer state: {why}");
                false
            }
        }
    }

    fn bluetooth_sound_view(&self) -> BtSoundView {
        match self.ask::<BtSoundView>("bluetooth_sound_view", json!([])) {
            Ok(v) => v,
            Err(why) => BtSoundView { line: why, ..BtSoundView::default() },
        }
    }

    fn bluetooth_sound_start(&self, _data: &Path, address: &str) -> Result<String, String> {
        self.ask::<Result<String, String>>("bluetooth_sound_start", json!([address]))?
    }

    fn bluetooth_sound_stop(&self, _data: &Path) -> Result<String, String> {
        self.ask::<Result<String, String>>("bluetooth_sound_stop", json!([]))?
    }
}
