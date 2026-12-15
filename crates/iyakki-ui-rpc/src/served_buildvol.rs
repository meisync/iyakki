//! The compressed build volume over the UI socket (F-SDK-7413): the core's actions `build_volume_status` (free to a signed-in person),
//! `build_volume_make` and `build_volume_grow` (administrators only). The object is `CoreBuildVolume`, one per connection, served by the core; the chat tools of the agent
//! reach the same handle (`iyakki_buildvol::installed`, tools `build_volume_status` and `build_volume_make`).
//!
//! The rules, kept in this one file:
//! * Who: every call acts for the account signed in on the connection. Nobody signed in is refused.
//! * Administrators: making the volume is for an administrator only, read from the core's accounts; the screen's own check is not trusted.
//! * The one argument of `make` is the size in GiB, a whole number from 4 to 1024 (the bounds of `iyakki-buildvol`), or none for the default. The
//!   screen never names a path, a program, a device or a cluster object: every one is fixed in the core's own code.
//! * `grow` takes one whole number of GiB (required, same bounds): the volume is made larger only, the core refuses a size that is not larger.
//! * Audit: `buildvol.make` and `buildvol.grow` with the account, the size asked and done or refused; never a path or a cluster word.
//! * The words of the answer say what was done and what was NOT done; nothing is made up when the core has no volume handle (it refuses by name).

use std::sync::Arc;

use iyakki_buildvol::{BuildVolume, MAX_BYTES, MIN_BYTES};
use serde_json::{json, Value};

use crate::served::{Served, ServedParts};
use crate::served_quickinstall::acting;
use crate::{de, ser, Obj, Registry, Rpc, ServicesRoot};

const IFACE: &str = "CoreBuildVolume";
const GIB: u64 = 1 << 30;
const NOT_ADMIN: &str = "Only an administrator can make the build volume. Ask an administrator.";
const NOT_ADMIN_GROW: &str = "Only an administrator can make the build volume larger. Ask an administrator.";

/// The core's end: the installed handle as the root object `CoreBuildVolume`.
pub(crate) fn serve_build_volume_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "core_build_volume" => ServedParts::need(&root.parts.build_volume, "build volume").and_then(|vol| ser(&reg.add(Obj::Served(Arc::new(BuildVolumeObj { vol }))))),
        _ => return None,
    })
}

/// The size the screen may send, in GiB: whole, inside the bounds of the crate, or none.
fn check_gib(gib: Option<u64>) -> Result<Option<u64>, String> {
    match gib {
        Some(g) if !(MIN_BYTES / GIB..=MAX_BYTES / GIB).contains(&g) => Err(format!("the size is a whole number of GiB from {} to {}", MIN_BYTES / GIB, MAX_BYTES / GIB)),
        other => Ok(other),
    }
}

struct BuildVolumeObj {
    vol: Arc<dyn BuildVolume>,
}

impl Served for BuildVolumeObj {
    fn iface(&self) -> &'static str {
        IFACE
    }

    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        match method {
            "status" => {
                acting(reg)?;
                ser(&self.vol.status_text())
            }
            "make" => {
                let me = acting(reg)?;
                if !reg.admin_of(&me)? {
                    return Err(NOT_ADMIN.into());
                }
                let (gib,): (Option<u64>,) = de(a)?;
                let gib = check_gib(gib)?;
                let r = self.vol.make_text(gib);
                if let Some(f) = reg.side().audit {
                    let asked = gib.map(|g| format!("{g} GiB")).unwrap_or_else(|| "default size".into());
                    f("buildvol.make", &format!("{me} via the UI program: {asked}: {}", if r.is_ok() { "done" } else { "refused" }));
                }
                ser(&r)
            }
            "grow" => {
                let me = acting(reg)?;
                if !reg.admin_of(&me)? {
                    return Err(NOT_ADMIN_GROW.into());
                }
                let (gib,): (u64,) = de(a)?;
                let gib = check_gib(Some(gib))?.ok_or("the new size in GiB is needed")?;
                let r = self.vol.grow_text(gib);
                if let Some(f) = reg.side().audit {
                    f("buildvol.grow", &format!("{me} via the UI program: {gib} GiB: {}", if r.is_ok() { "done" } else { "refused" }));
                }
                ser(&r)
            }
            other => Err(format!("{IFACE} has no call {other}")),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------- the program's end

/// The build volume as the program has it: asks the core for everything; names only the size.
pub struct RemoteBuildVolume {
    rpc: Rpc,
    obj: u64,
}

impl RemoteBuildVolume {
    /// Ask the core for its build volume object; the error is the core's own sentence.
    pub fn connect(rpc: &Rpc) -> Result<Arc<RemoteBuildVolume>, String> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_build_volume", json!([]))?;
        Ok(Arc::new(RemoteBuildVolume { rpc: rpc.clone(), obj }))
    }
}

impl BuildVolume for RemoteBuildVolume {
    fn status_text(&self) -> String {
        self.rpc.call::<String>(IFACE, self.obj, "status", json!([])).unwrap_or_else(|why| why)
    }

    fn make_text(&self, gib: Option<u64>) -> Result<String, String> {
        self.rpc.call::<Result<String, String>>(IFACE, self.obj, "make", json!([gib]))?
    }

    fn grow_text(&self, gib: u64) -> Result<String, String> {
        self.rpc.call::<Result<String, String>>(IFACE, self.obj, "grow", json!([gib]))?
    }
}

/// What the program has when the core gives no build volume object: every call says the core's reason.
pub struct RefusingBuildVolume(pub String);

impl BuildVolume for RefusingBuildVolume {
    fn status_text(&self) -> String {
        self.0.clone()
    }
    fn make_text(&self, _gib: Option<u64>) -> Result<String, String> {
        Err(self.0.clone())
    }
    fn grow_text(&self, _gib: u64) -> Result<String, String> {
        Err(self.0.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_size_inside_the_bounds_or_none_is_taken() {
        assert_eq!(check_gib(None), Ok(None));
        assert_eq!(check_gib(Some(4)), Ok(Some(4)));
        assert_eq!(check_gib(Some(1024)), Ok(Some(1024)));
        for bad in [0, 3, 1025, u64::MAX] {
            assert!(check_gib(Some(bad)).unwrap_err().contains("from 4 to 1024"), "{bad}");
        }
    }

    #[test]
    fn a_core_without_a_volume_refuses_every_call_with_its_reason() {
        let r = RefusingBuildVolume("no volume here".into());
        assert_eq!(r.status_text(), "no volume here");
        assert_eq!(r.make_text(Some(10)).unwrap_err(), "no volume here");
        assert_eq!(r.grow_text(10).unwrap_err(), "no volume here");
    }
}
