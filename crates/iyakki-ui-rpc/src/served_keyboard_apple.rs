//! The Apple keyboard and Touch Bar function keys over the UI socket (KI-1097 `keyboard_apple`). The shell of the UI program asks the agent facade's
//! `keyboard_apple()` every ten seconds to write the saved keyboard settings to the kernel (the Apple Fn mode, the ISO and Option/Command swaps, the Touch Bar
//! mode) and, while it draws the Touch Bar strip, to hold the strip's mode. The quiet default wrote nothing, so the Fn row and the Touch Bar keys kept the
//! firmware's choice. Here the core serves it as one object, `CoreKeyboardApple`, made by the root call `core_keyboard_apple`.
//!
//! The rules, kept in this one file:
//! * The screen names NO folder and NO settings. The core writes to its own `/sys` and takes the settings from its own saved settings (the Settings page
//!   saves them in the core first), so a screen cannot make the core write a value the person did not choose. The three calls of the facet that take a
//!   system folder (`apple_state`, `apply_apple`, `restore_touchbar_mode`) are not served: no page uses them (the Settings page goes through the core's
//!   host calls) and the program's end answers them in words or with nothing.
//! * Who: these calls need no signed-in person. They are the same background sync the sign-in screen needs (the Fn row works before sign-in), they take no
//!   data from the screen but one mode number, and they only make the kernel match what the core's own settings say.
//! * What the screen names: the Touch Bar mode while the strip is drawing, as a list of zero or one number from 0 to 3 (none = leave the chosen mode).
//! * Audit: `keyboard.apple` with the names of what was written (for example `hid_apple fnmode = 2`), only when something was written; never a value
//!   the screen sent beyond the mode number.

use std::sync::Arc;

use iyakki_agent_api::KeyboardAppleFacet;
use iyakki_shared::keyboard::KeyboardSettings;
use serde_json::{json, Value};

use crate::served::{Served, ServedParts};
use crate::{de, ser, Obj, Registry, Rpc, ServicesRoot};

const IFACE: &str = "CoreKeyboardApple";
/// The highest Touch Bar mode the kernel driver knows (0 off, 1 special keys, 2 function keys, 3 both).
const MAX_MODE: u32 = 3;
const NOT_THE_SCREENS: &str = "the screen program does not name a system folder: the core writes the keyboard settings itself";

/// The core's end: the facet that follows the core's saved settings, as the root object `CoreKeyboardApple`, made by the root call `core_keyboard_apple`.
pub(crate) fn serve_keyboard_apple_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "core_keyboard_apple" => ServedParts::need(&root.parts.keyboard_apple, "the Apple keyboard keys").and_then(|facet| ser(&reg.add(Obj::Served(Arc::new(KeyboardObj { facet }))))),
        _ => return None,
    })
}

fn audit(reg: &Registry<'_>, what: &str) {
    if let Some(f) = reg.side().audit {
        f("keyboard.apple", &format!("the core, for the UI program: {what}"));
    }
}

/// The Touch Bar mode the screen names, as the wire has it: a list of zero or one (a bare `None` would arrive as null).
pub fn mode_from_wire(v: Vec<u32>) -> Result<Option<u32>, String> {
    match v.as_slice() {
        [] => Ok(None),
        [m] if *m <= MAX_MODE => Ok(Some(*m)),
        [_] => Err(format!("that Touch Bar mode is not one the keyboard has (0 to {MAX_MODE})")),
        _ => Err("name at most one Touch Bar mode".into()),
    }
}

/// The object the program holds: every call is the core's own facet, which takes its settings from the core.
struct KeyboardObj {
    facet: Arc<dyn KeyboardAppleFacet>,
}

impl Served for KeyboardObj {
    fn iface(&self) -> &'static str {
        IFACE
    }
    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        match method {
            "apply_saved" => {
                // the settings argument the facet has is ignored by the core's own facet: it reads its saved settings
                let r = self.facet.apply_saved(&KeyboardSettings::default());
                if let Ok(done) = &r {
                    if !done.is_empty() {
                        audit(reg, &done.join(", "));
                    }
                }
                ser(&r)
            }
            "restore_saved_touchbar_mode" => {
                let n = self.facet.restore_saved_touchbar_mode(&KeyboardSettings::default());
                if n > 0 {
                    audit(reg, &format!("Touch Bar mode written to {n} file(s)"));
                }
                ser(&n)
            }
            "set_touchbar_override" => {
                let (mode,): (Vec<u32>,) = de(a)?;
                let mode = mode_from_wire(mode)?;
                self.facet.set_touchbar_override(mode);
                ser(&true)
            }
            other => Err(format!("{IFACE} has no call {other}")),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------- the program's end

/// The facet as the UI program has it: the three background calls go to the core; the three that name a system folder are not served.
pub struct RemoteKeyboardApple {
    rpc: Rpc,
    obj: u64,
}

impl RemoteKeyboardApple {
    /// Ask the core for its keyboard object; the error is the core's own sentence.
    pub fn connect(rpc: &Rpc) -> Result<Arc<RemoteKeyboardApple>, String> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_keyboard_apple", json!([]))?;
        Ok(Arc::new(RemoteKeyboardApple { rpc: rpc.clone(), obj }))
    }
}

impl Drop for RemoteKeyboardApple {
    fn drop(&mut self) {
        self.rpc.release(self.obj);
    }
}

impl KeyboardAppleFacet for RemoteKeyboardApple {
    fn apply_apple(&self, _sys: &std::path::Path, _k: &KeyboardSettings) -> Result<Vec<String>, String> {
        Err(NOT_THE_SCREENS.into())
    }
    /// The settings the program passes are not sent: the core writes what its own saved settings say.
    fn apply_saved(&self, _k: &KeyboardSettings) -> Result<Vec<String>, String> {
        self.rpc.call::<Result<Vec<String>, String>>(IFACE, self.obj, "apply_saved", json!([])).unwrap_or_else(Err)
    }
    fn restore_saved_touchbar_mode(&self, _k: &KeyboardSettings) -> usize {
        self.rpc.call::<usize>(IFACE, self.obj, "restore_saved_touchbar_mode", json!([])).unwrap_or(0)
    }
    fn set_touchbar_override(&self, mode: Option<u32>) {
        let _ = self.rpc.call::<bool>(IFACE, self.obj, "set_touchbar_override", json!([mode.into_iter().collect::<Vec<u32>>()]));
    }
}

/// What the program has when the core serves no keyboard object: the write says why, in words.
pub struct RefusingKeyboardApple(pub String);

impl KeyboardAppleFacet for RefusingKeyboardApple {
    fn apply_apple(&self, _sys: &std::path::Path, _k: &KeyboardSettings) -> Result<Vec<String>, String> {
        Err(self.0.clone())
    }
    fn apply_saved(&self, _k: &KeyboardSettings) -> Result<Vec<String>, String> {
        Err(self.0.clone())
    }
}
