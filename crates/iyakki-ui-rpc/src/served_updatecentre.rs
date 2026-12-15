//! The system update centre over the UI socket (F-SDK-7494, KI-3922). Settings > System update of the UI program read
//! `host_probe().update_centre(..)`, which answered the trait's quiet defaults: no versions, no previous version, "unavailable: this core does not serve
//! this call" to Install and Roll back, so the page said no earlier version was kept and the buttons did nothing. The real centre is the core's
//! (`devmode::centre::Centre`); here it is served as one object, `CoreUpdateCentre`, made by the root call `core_update_centre`.
//! WHAT: this whole file. WHY: KI-3922. HOW TO REMOVE: delete the file, its `mod`/`pub use` lines in lib.rs, the `update` field and the `update_centre`
//! method of `RemoteHostProbe` (agent_api.rs), the `update_centre` field of `ServedParts` and its line in `served_person.rs` and `iyakki-compose/src/rpc.rs`.
//!
//! The rules, kept in this one file (the screen's own checks are not trusted):
//! * Who: every call acts for the account signed in on the connection; nobody signed in is refused in words.
//! * Administrators (`manage_settings`, read from the core's accounts): `install`, `rollback`, `open_file`, `fetch_file`. Any signed-in person may read
//!   `versions`, `find_packs`, `preview`, `after_boot` and `data`.
//! * Who installs: the account of the connection; the name the screen would send is never used.
//! * Folders: the screen never names a program or a time. A folder to search (`find_packs`) or an update pack folder (`preview`, `install`) is taken only
//!   when it is one of the core's own places (the drives under /media, /mnt, /run/media and the staged bundles of the core's data folder) or one the
//!   account may READ by the core's file rules (a folder the person chose in the files chooser). The same rule holds for the file of `open_file`.
//!   A path with `..` or not absolute is refused. The real centre reads a pack again from its folder and checks its signature before it installs.
//! * The address of `fetch_file` is `https://`, at most 2048 characters, without a control character; the centre checks the signature.
//! * Audit: `update.install`, `update.rollback`, `update.open-file`, `update.fetch` with the account and the outcome in words; never a path, an address or a version.

use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use iyakki_agent_api::{UpdateCentre, UpdateFound, UpdatePreview, UpdateTrust, UpdateVersions};
use serde_json::{json, Value};

use crate::served::{Served, ServedParts};
use crate::served_quickinstall::acting;
use crate::{de, ser, Obj, Registry, Rpc, ServicesRoot};

const IFACE: &str = "CoreUpdateCentre";
const NOT_ADMIN: &str = "Only an administrator can change the system software.";
const MAX_URL: usize = 2048;
const MAX_PATH: usize = 4096;
/// Where drives appear (the same places the page looked in before the split).
const DRIVE_BASES: [&str; 3] = ["/media", "/mnt", "/run/media"];

/// The core's end: the real centre as the root object `CoreUpdateCentre`, made by the root call `core_update_centre`.
pub(crate) fn serve_update_centre_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "core_update_centre" => ServedParts::need(&root.parts.update_centre, "update centre").and_then(|facet| {
            let scope = root.parts.file_scope.clone();
            ser(&reg.add(Obj::Served(Arc::new(CentreObj { facet, scope }))))
        }),
        _ => return None,
    })
}

// ---------------------------------------------------------------------------------------------------------------- the pure checks

/// An administrator is needed: the answer of the account check is turned into the refusal in words.
fn need_admin(is_admin: Result<bool, String>) -> Result<(), String> {
    if is_admin? {
        Ok(())
    } else {
        Err(NOT_ADMIN.into())
    }
}

/// A full path without `..`, without NUL, of a sane length.
fn plain_path(text: &str) -> Result<PathBuf, String> {
    let p = Path::new(text);
    if text.is_empty() || text.len() > MAX_PATH || text.contains('\0') || !p.is_absolute() || p.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err("give a full path without `..`".into());
    }
    Ok(p.to_path_buf())
}

/// Is `p` one of the core's own places for update packs: a drive, or the staged bundles of the core's data folder?
fn in_core_places(data: &Path, p: &Path) -> bool {
    DRIVE_BASES.iter().any(|b| p.starts_with(b)) || p.starts_with(data.join("updates").join("bundles"))
}

fn check_url(url: &str) -> Result<(), String> {
    if !url.starts_with("https://") || url.len() > MAX_URL || url.chars().any(|c| c.is_control()) {
        return Err("give the https address of the update file (it ends in .tgz; its signature is the same address with .sig added)".into());
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------- the wire shapes

fn trust_enc(t: &UpdateTrust) -> String {
    match t {
        UpdateTrust::Signed => "signed".into(),
        UpdateTrust::Unsigned => "unsigned".into(),
        UpdateTrust::Bad(why) => format!("bad:{why}"),
    }
}

fn trust_dec(s: &str) -> UpdateTrust {
    match s {
        "signed" => UpdateTrust::Signed,
        "unsigned" => UpdateTrust::Unsigned,
        // anything that is not plainly signed or unsigned is shown as a bad signature, never as a good one
        other => UpdateTrust::Bad(other.strip_prefix("bad:").unwrap_or("the signature could not be read").to_string()),
    }
}

/// A pack as it crosses: (folder, version, variant, trust).
type FoundW = (String, String, String, String);

fn found_enc(f: &UpdateFound) -> FoundW {
    (f.dir.display().to_string(), f.version.clone(), f.variant.clone(), trust_enc(&f.trust))
}

fn found_dec(w: FoundW) -> UpdateFound {
    UpdateFound { dir: PathBuf::from(w.0), version: w.1, variant: w.2, trust: trust_dec(&w.3) }
}

/// The versions as they cross: (running, on disk, variant, previous, interrupted).
type VersionsW = (String, String, String, Option<String>, Option<String>);

/// The preview as it crosses: (from, to, variant, confirm, lines).
type PreviewW = (String, String, String, Vec<String>, Vec<String>);

// ---------------------------------------------------------------------------------------------------------------- the core's object

struct CentreObj {
    facet: Arc<dyn UpdateCentre>,
    scope: Option<Arc<dyn iyakki_core_api::FileScope>>,
}

impl CentreObj {
    /// A folder or file the screen names, taken when it is the core's own place or the account may read it.
    fn path(&self, reg: &Registry<'_>, me: &str, text: &str) -> Result<PathBuf, String> {
        let p = plain_path(text)?;
        if in_core_places(&self.facet.data(), &p) {
            return Ok(p);
        }
        let scope = ServedParts::need(&self.scope, "file rules")?;
        let policy = reg.policy_of(me)?;
        scope.check_read(&policy, me, &p)?;
        Ok(p)
    }

    fn pack(&self, reg: &Registry<'_>, me: &str, w: FoundW) -> Result<UpdateFound, String> {
        let mut f = found_dec(w);
        f.dir = self.path(reg, me, &f.dir.display().to_string())?;
        Ok(f)
    }

    fn audit(reg: &Registry<'_>, call: &str, who: &str, what: &str) {
        if let Some(f) = reg.side().audit {
            f(&format!("update.{call}"), &format!("{who} via the UI program: {what}"));
        }
    }
}

impl Served for CentreObj {
    fn iface(&self) -> &'static str {
        IFACE
    }

    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        match method {
            "data" => {
                acting(reg)?;
                ser(&self.facet.data().display().to_string())
            }
            "versions" => {
                acting(reg)?;
                let v = self.facet.versions();
                let w: VersionsW = (v.running, v.on_disk, v.variant, v.previous, v.interrupted);
                ser(&w)
            }
            "find_packs" => {
                let me = acting(reg)?;
                let (root,): (String,) = de(a)?;
                let root = self.path(reg, &me, &root)?;
                let found: Vec<FoundW> = self.facet.find_packs(&root).iter().map(found_enc).collect();
                ser(&found)
            }
            "preview" => {
                let me = acting(reg)?;
                let (pack,): (FoundW,) = de(a)?;
                let pack = self.pack(reg, &me, pack)?;
                let r: Result<PreviewW, String> = self.facet.preview(&pack).map(|p| (p.from, p.to, p.variant, p.confirm, p.lines));
                ser(&r)
            }
            "after_boot" => {
                acting(reg)?;
                let (running, boot_id): (String, String) = de(a)?;
                ser(&self.facet.after_boot(&running, &boot_id))
            }
            "install" => {
                let me = acting(reg)?;
                if let Err(why) = need_admin(reg.admin_of(&me)) {
                    Self::audit(reg, "install", &me, "refused: not an administrator");
                    return ser(&Err::<String, String>(why));
                }
                let (pack, confirmed): (FoundW, bool) = de(a)?;
                let pack = self.pack(reg, &me, pack)?;
                // the account of the connection installs; a name sent by the screen does not exist on the wire
                let r = self.facet.install(&pack, confirmed, &me);
                Self::audit(reg, "install", &me, if r.is_ok() { "done" } else { "failed" });
                ser(&r)
            }
            "rollback" => {
                let me = acting(reg)?;
                if let Err(why) = need_admin(reg.admin_of(&me)) {
                    Self::audit(reg, "rollback", &me, "refused: not an administrator");
                    return ser(&Err::<String, String>(why));
                }
                let r = self.facet.rollback(&me);
                Self::audit(reg, "rollback", &me, if r.is_ok() { "done" } else { "failed" });
                ser(&r)
            }
            "open_file" => {
                let me = acting(reg)?;
                if let Err(why) = need_admin(reg.admin_of(&me)) {
                    Self::audit(reg, "open-file", &me, "refused: not an administrator");
                    return ser(&Err::<FoundW, String>(why));
                }
                let (path,): (String,) = de(a)?;
                let path = self.path(reg, &me, &path)?;
                let r = self.facet.open_file(&path).map(|f| found_enc(&f));
                Self::audit(reg, "open-file", &me, if r.is_ok() { "opened" } else { "failed" });
                ser(&r)
            }
            "fetch_file" => {
                let me = acting(reg)?;
                if let Err(why) = need_admin(reg.admin_of(&me)) {
                    Self::audit(reg, "fetch", &me, "refused: not an administrator");
                    return ser(&Err::<FoundW, String>(why));
                }
                let (url,): (String,) = de(a)?;
                check_url(&url)?;
                let r = self.facet.fetch_file(&url).map(|f| found_enc(&f));
                Self::audit(reg, "fetch", &me, if r.is_ok() { "downloaded" } else { "failed" });
                ser(&r)
            }
            other => Err(format!("{IFACE} has no call {other}")),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------- the program's end

/// The update centre as the program has it: asks the core for everything; the screen sends no program, no time and no name of who installs.
pub struct RemoteUpdateCentre {
    rpc: Rpc,
    obj: u64,
}

impl RemoteUpdateCentre {
    /// Ask the core for its centre object; the error is the core's own sentence.
    pub fn connect(rpc: &Rpc) -> Result<Arc<RemoteUpdateCentre>, String> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_update_centre", json!([]))?;
        Ok(Arc::new(RemoteUpdateCentre { rpc: rpc.clone(), obj }))
    }

    fn ask<T: serde::de::DeserializeOwned>(&self, method: &str, args: Value) -> Result<T, String> {
        self.rpc.call::<T>(IFACE, self.obj, method, args)
    }
}

impl UpdateCentre for RemoteUpdateCentre {
    fn data(&self) -> PathBuf {
        self.ask::<String>("data", json!([])).map(PathBuf::from).unwrap_or_default()
    }
    fn versions(&self) -> UpdateVersions {
        match self.ask::<VersionsW>("versions", json!([])) {
            Ok((running, on_disk, variant, previous, interrupted)) => UpdateVersions { running, on_disk, variant, previous, interrupted },
            // the core did not answer: the page says so instead of "no previous version"
            Err(why) => UpdateVersions { running: String::new(), on_disk: String::new(), variant: String::new(), previous: None, interrupted: Some(why) },
        }
    }
    fn find_packs(&self, root: &Path) -> Vec<UpdateFound> {
        // a folder the core does not take gives an empty list (the other folders of the page are still looked at)
        self.ask::<Vec<FoundW>>("find_packs", json!([root.display().to_string()])).map(|v| v.into_iter().map(found_dec).collect()).unwrap_or_default()
    }
    fn open_file(&self, path: &Path) -> Result<UpdateFound, String> {
        self.ask::<Result<FoundW, String>>("open_file", json!([path.display().to_string()]))?.map(found_dec)
    }
    fn fetch_file(&self, url: &str) -> Result<UpdateFound, String> {
        self.ask::<Result<FoundW, String>>("fetch_file", json!([url]))?.map(found_dec)
    }
    fn preview(&self, pack: &UpdateFound) -> Result<UpdatePreview, String> {
        let (from, to, variant, confirm, lines) = self.ask::<Result<PreviewW, String>>("preview", json!([found_enc(pack)]))??;
        Ok(UpdatePreview { from, to, variant, confirm, lines })
    }
    fn install(&self, pack: &UpdateFound, confirmed: bool, _who: &str) -> Result<String, String> {
        self.ask::<Result<String, String>>("install", json!([found_enc(pack), confirmed]))?
    }
    fn rollback(&self, _who: &str) -> Result<String, String> {
        self.ask::<Result<String, String>>("rollback", json!([]))?
    }
    fn after_boot(&self, running: &str, boot_id: &str) -> Option<String> {
        self.ask::<Option<String>>("after_boot", json!([running, boot_id])).unwrap_or(None)
    }
}

/// What the program has when the core gives no centre: the page shows the core's reason and every change is refused with it.
pub struct RefusingUpdateCentre(pub String);

impl UpdateCentre for RefusingUpdateCentre {
    fn versions(&self) -> UpdateVersions {
        UpdateVersions { running: String::new(), on_disk: String::new(), variant: String::new(), previous: None, interrupted: Some(self.0.clone()) }
    }
    fn open_file(&self, _path: &Path) -> Result<UpdateFound, String> {
        Err(self.0.clone())
    }
    fn fetch_file(&self, _url: &str) -> Result<UpdateFound, String> {
        Err(self.0.clone())
    }
    fn preview(&self, _pack: &UpdateFound) -> Result<UpdatePreview, String> {
        Err(self.0.clone())
    }
    fn install(&self, _pack: &UpdateFound, _confirmed: bool, _who: &str) -> Result<String, String> {
        Err(self.0.clone())
    }
    fn rollback(&self, _who: &str) -> Result<String, String> {
        Err(self.0.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_administrator_may_change_the_system_software() {
        assert!(need_admin(Ok(true)).is_ok());
        assert_eq!(need_admin(Ok(false)).unwrap_err(), NOT_ADMIN);
        // an account the core cannot read is refused with the core's own sentence, never allowed
        assert_eq!(need_admin(Err("there is no account x".into())).unwrap_err(), "there is no account x");
    }

    #[test]
    fn a_path_is_full_without_parent_steps_and_a_drive_or_staged_folder_is_the_cores_own_place() {
        assert!(plain_path("/media/stick/update").is_ok());
        for bad in ["", "relative/path", "/media/../etc", "/a\0b"] {
            assert!(plain_path(bad).is_err(), "{bad:?}");
        }
        let data = Path::new("/var/lib/iyakki");
        assert!(in_core_places(data, Path::new("/media/stick")));
        assert!(in_core_places(data, Path::new("/run/media/ann/stick")));
        assert!(in_core_places(data, Path::new("/var/lib/iyakki/updates/bundles/1.2")));
        assert!(!in_core_places(data, Path::new("/var/lib/iyakki/vault")));
        assert!(!in_core_places(data, Path::new("/etc")));
        assert!(!in_core_places(data, Path::new("/mediafake")));
    }

    #[test]
    fn only_a_plain_https_address_is_fetched() {
        assert!(check_url("https://example.org/u.tgz").is_ok());
        for bad in ["http://example.org/u.tgz", "file:///etc/passwd", "", "https://a/\nb"] {
            assert!(check_url(bad).is_err(), "{bad:?}");
        }
        assert!(check_url(&format!("https://{}", "a".repeat(MAX_URL))).is_err());
    }

    #[test]
    fn a_pack_and_its_trust_cross_the_wire_whole_and_an_unknown_trust_is_never_good() {
        for t in [UpdateTrust::Signed, UpdateTrust::Unsigned, UpdateTrust::Bad("wrong key".into())] {
            let f = UpdateFound { dir: PathBuf::from("/media/s/u"), version: "1.2".into(), variant: "lean".into(), trust: t };
            assert_eq!(found_dec(found_enc(&f)), f);
        }
        assert!(matches!(trust_dec("trusted"), UpdateTrust::Bad(_)));
    }

    #[test]
    fn a_core_without_a_centre_refuses_every_change_with_its_reason() {
        let r = RefusingUpdateCentre("no centre here".into());
        assert_eq!(r.versions().interrupted.as_deref(), Some("no centre here"));
        assert_eq!(r.rollback("ann").unwrap_err(), "no centre here");
        assert_eq!(r.open_file(Path::new("/x")).unwrap_err(), "no centre here");
        assert_eq!(r.fetch_file("https://x").unwrap_err(), "no centre here");
        let f = UpdateFound { dir: PathBuf::new(), version: String::new(), variant: String::new(), trust: UpdateTrust::Signed };
        assert_eq!(r.install(&f, true, "ann").unwrap_err(), "no centre here");
        assert_eq!(r.preview(&f).unwrap_err(), "no centre here");
    }
}
