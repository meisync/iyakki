//! F-SDK-9102 / F-SDK-9904: who calls `TileRunner::load_with_root`. WHAT: [`root_for_tile`] decides whether an installed WASM tile gets the read-only WASI door over its app root
//! (`<home>/.data/<app>/`): ONLY when the app's manifest asks for the capability `files.approot` AND the person's approval of this installation holds it now (not revoked, not ended).
//! WHY: a tile that never asked sees no file at all (as before), and a tile that asked but was not granted gets no door either, so a tile that imports a WASI call fails to load with a
//! sentence that says what to grant (stricter choice: the manifest ask alone never opens a folder). Nothing here reads or writes a file of the root. HOW to remove: delete this file, its
//! `mod` line, the `files.approot` catalogue line and the lines in `store::tilehub::open_wasm`; a tile is then loaded without a door as before.

use std::path::Path;
use std::sync::Arc;

use iyakki_core_api::appcaps::{Approval, CapabilityRequest};

/// The capability name an app asks for to read its own root through WASI.
pub const CAP: &str = "files.approot";

/// What the person is told when a tile asked for its folder and was not granted it.
pub const NOT_GRANTED: &str = "this app asks to read its own data folder (files.approot); allow it in Settings, Apps";

/// Whether the manifest asks for the app root.
pub fn asks(requests: &[CapabilityRequest]) -> bool {
    requests.iter().any(|r| r.name == CAP)
}

/// The door of an installed tile: `Ok(None)` when it did not ask or was not granted (the caller loads it without WASI), `Ok(Some(root))` when asked and held at `now`. The folder is made
/// with its standard folders on the first grant (`Roots::ensure`); a bad app id or a root that is a link is an error in words.
pub fn root_for_tile(home: &Path, app: &str, requests: &[CapabilityRequest], approval: Option<&Approval>, now: i64) -> Result<Option<Arc<dyn iyakki_wasm::RootRead>>, String> {
    if !asks(requests) || !approval.is_some_and(|a| a.holds_at(CAP, None, now)) {
        return Ok(None);
    }
    let root = iyakki_approot::Roots::new(home).ensure(app).map_err(|e| e.to_string())?;
    Ok(Some(Arc::new(root)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_core_api::appcaps::Grant;

    fn req(n: &str) -> CapabilityRequest {
        CapabilityRequest { name: n.into(), why: "its notes".into(), param: None, extra: Default::default() }
    }
    fn approval(grants: &[&str], revoked: &[&str]) -> Approval {
        let g = |n: &&str| Grant { name: n.to_string(), param: None };
        Approval { who: "amy".into(), app: "notes".into(), app_version: "1".into(), app_sha256: String::new(), at: 1, grants: grants.iter().map(g).collect(), revoked: revoked.iter().map(g).collect(), extra: Default::default() }
    }
    fn home(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("iyakki-approot-tile-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_tile_gets_its_root_only_when_it_asked_and_the_person_holds_the_grant_now() {
        let h = home("grant");
        let asked = [req(CAP)];
        // asked, not granted: no door
        assert!(root_for_tile(&h, "notes", &asked, None, 10).unwrap().is_none());
        assert!(root_for_tile(&h, "notes", &asked, Some(&approval(&[], &[])), 10).unwrap().is_none());
        // granted, never asked: no door (the grant of a capability the manifest does not list opens nothing)
        assert!(root_for_tile(&h, "notes", &[req("notify")], Some(&approval(&[CAP], &[])), 10).unwrap().is_none());
        // revoked later: no door
        assert!(root_for_tile(&h, "notes", &asked, Some(&approval(&[CAP], &[CAP])), 10).unwrap().is_none());
        assert!(!h.join(".data").exists(), "nothing was made while no door was opened");
        // asked and granted: the door over the real root, which reads the app's own file and nothing outside
        let a = approval(&[CAP], &[]);
        let door = root_for_tile(&h, "notes", &asked, Some(&a), 10).unwrap().expect("a door");
        iyakki_approot::Roots::new(&h).root_of("notes").unwrap().write("document/a.txt", b"hi").unwrap();
        assert_eq!(door.read("document/a.txt").unwrap(), b"hi");
        assert!(door.read("../mail/document/a.txt").is_err());
        // a bad app id is refused in words
        assert!(root_for_tile(&h, "../x", &asked, Some(&a), 10).is_err());
    }

    #[test]
    fn a_grant_that_has_ended_opens_no_door() {
        let h = home("ended");
        let mut a = approval(&[CAP], &[]);
        assert!(a.set_end(CAP, Some(100), 10));
        assert!(root_for_tile(&h, "notes", &[req(CAP)], Some(&a), 50).unwrap().is_some());
        assert!(root_for_tile(&h, "notes", &[req(CAP)], Some(&a), 100).unwrap().is_none());
    }
}
