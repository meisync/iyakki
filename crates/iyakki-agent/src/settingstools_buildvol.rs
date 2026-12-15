//! Chat tools for the compressed build volume (F-SDK-7413, Settings -> This computer): `build_volume_status` (free) and `build_volume_make` and `build_volume_grow`
//! (ask, always, administrators only). They call the handle the core installs (`iyakki_buildvol::installed`), the same one the UI socket serves
//! (`served_buildvol.rs` of `iyakki-ui-rpc`). The only argument is the size in GiB, inside the bounds of the crate `iyakki-buildvol`; no path, no
//! program and no cluster name comes from the caller. The audit names the account and the outcome, never a path.

use std::sync::Arc;

use serde_json::{json, Value};

use crate::settingstools::{no_args, Entry, Env};
use iyakki_buildvol::{BuildVolume, MAX_BYTES, MIN_BYTES};
pub use iyakki_shared::settingstools_buildvol::PROMPT_RULE;

const TAB: &str = "Computer";

pub const TOOLS: [&str; 3] = ["build_volume_status", "build_volume_make", "build_volume_grow"];

const GIB: u64 = 1 << 30;

/// The handle the core installed, looked up at each call (the core installs it once at start; a machine without one answers in words).
struct Live;

impl BuildVolume for Live {
    fn status_text(&self) -> String {
        iyakki_buildvol::installed().status_text()
    }
    fn make_text(&self, gib: Option<u64>) -> Result<String, String> {
        iyakki_buildvol::installed().make_text(gib)
    }
    fn grow_text(&self, gib: u64) -> Result<String, String> {
        iyakki_buildvol::installed().grow_text(gib)
    }
}

/// The size the call names, in GiB: a whole number inside the bounds, or none. `Err` is the sentence for the person.
pub fn gib_arg(a: &Value) -> Result<Option<u64>, String> {
    let bounds = format!("`gib` is a whole number from {} to {}", MIN_BYTES / GIB, MAX_BYTES / GIB);
    match a.get("gib") {
        None | Some(Value::Null) => Ok(None),
        Some(v) => match v.as_u64() {
            Some(g) if (MIN_BYTES / GIB..=MAX_BYTES / GIB).contains(&g) => Ok(Some(g)),
            _ => Err(bounds),
        },
    }
}

/// The new size the grow call names: required, a whole number of GiB inside the bounds.
pub fn grow_gib_arg(a: &Value) -> Result<u64, String> {
    gib_arg(a)?.ok_or_else(|| format!("`gib` is needed: the new size in GiB, a whole number from {} to {}", MIN_BYTES / GIB, MAX_BYTES / GIB))
}

pub fn entries(env: &Env) -> Vec<Entry> {
    entries_for(env, Arc::new(Live))
}

pub fn entries_for(env: &Env, vol: Arc<dyn BuildVolume>) -> Vec<Entry> {
    let mut v = Vec::new();
    {
        let vol = vol.clone();
        v.push(Entry::read(TAB, "build_volume_status", "Show whether this computer has a compressed build volume for the dev cluster, its size, use and how much smaller the data is on disk.", no_args(), move |_| Ok(vol.status_text())));
    }
    {
        let (e, vol) = (env.clone(), vol.clone());
        let schema = json!({"type": "object", "properties": {
            "gib": {"type": "integer", "minimum": MIN_BYTES / GIB, "maximum": MAX_BYTES / GIB, "description": "The size of the build volume in GiB. Left out: a third of the room that is free (4 to 200 GiB). It must leave 20 GiB free for the person's own data."}}});
        v.push(
            Entry::change(
                TAB,
                "build_volume_make",
                "Make the compressed build volume (a sparse BTRFS image with zstd compression under the data folder), mount it and point the dev cluster's local-path storage at it, so builds take less disk. The only argument is `gib`, its size. The person approves a card first. The answer says what was done and what was not.",
                schema,
                |a| match a.get("gib").and_then(Value::as_u64) {
                    Some(g) => format!("Make a {g} GB compressed build volume and point the dev cluster's storage at it"),
                    None => "Make a compressed build volume and point the dev cluster's storage at it".into(),
                },
                move |a| {
                    let gib = gib_arg(a)?;
                    let r = vol.make_text(gib);
                    let named = gib.map(|g| format!("{g} GiB")).unwrap_or_else(|| "default size".into());
                    // names only: the account (the audit adds it), the size asked and whether it was done, never a path or a cluster word
                    e.audit("settings.build_volume_make", &format!("{named}: {}", if r.is_ok() { "done" } else { "refused" }));
                    r
                },
            )
            .admin()
            .with_preview(|a| {
                let size = gib_arg(a).ok().flatten().map(|g| format!("{g} GB")).unwrap_or_else(|| "a third of the free room".into());
                format!("Makes a sparse image file of {size} under the data folder (it takes disk only as data is written, compressed), formats nothing else, mounts it with compress=zstd:3, then points the dev cluster's local-path storage at it and restarts the provisioner (claims that exist do not move). Your own data is not touched; 20 GB stay free for it. Nothing is removed.")
            })
            .with_refusal(|a| gib_arg(a).err()),
        );
    }
    {
        let e = env.clone();
        let schema = json!({"type": "object", "required": ["gib"], "properties": {
            "gib": {"type": "integer", "minimum": MIN_BYTES / GIB, "maximum": MAX_BYTES / GIB, "description": "The NEW size of the build volume in GiB: larger than it is now, at most 1024, and 20 GiB must stay free for the person's own data."}}});
        v.push(
            Entry::change(
                TAB,
                "build_volume_grow",
                "Make the existing, mounted compressed build volume larger (it is never made smaller). The only argument is `gib`, the new size. The person approves a card first. The answer says what was done and what was not; the person's data and the dev cluster's setting are not touched.",
                schema,
                |a| match a.get("gib").and_then(Value::as_u64) {
                    Some(g) => format!("Make the compressed build volume larger: {g} GB"),
                    None => "Make the compressed build volume larger".into(),
                },
                move |a| {
                    let gib = grow_gib_arg(a)?;
                    let r = vol.grow_text(gib);
                    e.audit("settings.build_volume_grow", &format!("{gib} GiB: {}", if r.is_ok() { "done" } else { "refused" }));
                    r
                },
            )
            .admin()
            .with_preview(|a| {
                let size = grow_gib_arg(a).ok().map(|g| format!("{g} GB")).unwrap_or_else(|| "the new size".into());
                format!("Makes the build volume larger, to {size}: the sparse image file is extended (it takes disk only as data is written, compressed), the loop device and the BTRFS file system are grown to it. It is never made smaller; your own data is not touched, 20 GB stay free for it, and the dev cluster's setting does not change. If a step fails, the answer says what was done and what was not.")
            })
            .with_refusal(|a| grow_gib_arg(a).err()),
        );
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::{Risk, Tools};
    use crate::settingstools_tests::{assert_policy, rig, tools};
    use std::sync::Mutex;

    #[derive(Default)]
    struct Fake {
        asked: Mutex<Vec<Option<u64>>>,
        grown: Mutex<Vec<u64>>,
        fail: bool,
    }

    impl BuildVolume for Fake {
        fn status_text(&self) -> String {
            "fake status".into()
        }
        fn make_text(&self, gib: Option<u64>) -> Result<String, String> {
            self.asked.lock().unwrap().push(gib);
            if self.fail { Err("the volume could not be mounted: refused".into()) } else { Ok("Made the build volume: fake".into()) }
        }
        fn grow_text(&self, gib: u64) -> Result<String, String> {
            self.grown.lock().unwrap().push(gib);
            if self.fail { Err("the loop device did not take the new size: refused".into()) } else { Ok("Made the build volume larger: fake".into()) }
        }
    }

    #[test]
    fn status_is_free_and_make_is_an_administrators_card_that_never_rides_on_a_grant() {
        let r = rig("buildvol", true);
        let t = tools(&r, entries_for(&r.env, Arc::new(Fake::default())));
        assert_policy(&t, &["build_volume_status"], &["build_volume_make", "build_volume_grow"]);
        assert_eq!(t.call("build_volume_status", &json!({})).unwrap(), "fake status");
        let user = rig("buildvol-user", false);
        let ut = tools(&user, entries_for(&user.env, Arc::new(Fake::default())));
        assert!(!ut.defs().iter().any(|d| d.spec.name == "build_volume_make" || d.spec.name == "build_volume_grow"), "a person who is not an administrator has no make or grow tool");
        assert!(ut.defs().iter().any(|d| d.spec.name == "build_volume_status" && d.risk == Risk::Safe));
        let _ = std::fs::remove_dir_all(&r.dir);
        let _ = std::fs::remove_dir_all(&user.dir);
    }

    #[test]
    fn only_a_size_in_gib_inside_the_bounds_is_taken_and_a_bad_one_is_refused_before_the_card() {
        let r = rig("buildvol-size", true);
        let fake = Arc::new(Fake::default());
        let t = tools(&r, entries_for(&r.env, fake.clone()));
        for bad in [json!({"gib": 3}), json!({"gib": 1025}), json!({"gib": -5}), json!({"gib": 4.5}), json!({"gib": "60"})] {
            assert!(t.refusal("build_volume_make", &bad).is_some_and(|w| w.contains("from 4 to 1024")), "{bad}");
            assert!(t.call("build_volume_make", &bad).is_err(), "{bad}");
        }
        assert!(t.refusal("build_volume_make", &json!({"gib": 60})).is_none());
        assert!(t.refusal("build_volume_make", &json!({})).is_none(), "no size: the default");
        assert!(fake.asked.lock().unwrap().is_empty(), "a bad size reached the core");
        t.call("build_volume_make", &json!({"gib": 60})).unwrap();
        t.call("build_volume_make", &json!({})).unwrap();
        assert_eq!(*fake.asked.lock().unwrap(), vec![Some(60), None]);
        assert!(t.preview("build_volume_make", &json!({"gib": 60})).unwrap().contains("60 GB"));
        let _ = std::fs::remove_dir_all(&r.dir);
    }

    #[test]
    fn grow_needs_a_size_inside_the_bounds_and_a_bad_one_is_refused_before_the_card() {
        let r = rig("buildvol-grow", true);
        let fake = Arc::new(Fake::default());
        let t = tools(&r, entries_for(&r.env, fake.clone()));
        for bad in [json!({}), json!({"gib": null}), json!({"gib": 3}), json!({"gib": 1025}), json!({"gib": -5}), json!({"gib": 4.5}), json!({"gib": "60"})] {
            assert!(t.refusal("build_volume_grow", &bad).is_some_and(|w| w.contains("from 4 to 1024")), "{bad}");
            assert!(t.call("build_volume_grow", &bad).is_err(), "{bad}");
        }
        assert!(t.refusal("build_volume_grow", &json!({"gib": 120})).is_none());
        assert!(fake.grown.lock().unwrap().is_empty(), "a bad size reached the core");
        assert!(t.call("build_volume_grow", &json!({"gib": 120})).unwrap().contains("larger"));
        assert_eq!(*fake.grown.lock().unwrap(), vec![120]);
        assert!(t.preview("build_volume_grow", &json!({"gib": 120})).unwrap().contains("120 GB"));
        let _ = std::fs::remove_dir_all(&r.dir);
    }

    #[test]
    fn the_grow_audit_names_the_size_and_the_outcome_and_never_a_path() {
        let r = rig("buildvol-grow-audit", true);
        let ok = tools(&r, entries_for(&r.env, Arc::new(Fake::default())));
        ok.call("build_volume_grow", &json!({"gib": 120})).unwrap();
        let bad = tools(&r, entries_for(&r.env, Arc::new(Fake { fail: true, ..Fake::default() })));
        assert!(bad.call("build_volume_grow", &json!({"gib": 150})).unwrap_err().contains("did not take the new size"));
        let lines = r.audits.lock().unwrap().clone();
        assert!(lines.iter().any(|l| l == "settings.build_volume_grow 120 GiB: done"), "{lines:?}");
        assert!(lines.iter().any(|l| l == "settings.build_volume_grow 150 GiB: refused"), "{lines:?}");
        assert!(!lines.join("\n").contains('/'), "a path reached the audit: {lines:?}");
        let _ = std::fs::remove_dir_all(&r.dir);
    }

    #[test]
    fn the_audit_names_the_size_and_the_outcome_and_never_a_path() {
        let r = rig("buildvol-audit", true);
        let ok = tools(&r, entries_for(&r.env, Arc::new(Fake::default())));
        ok.call("build_volume_make", &json!({"gib": 60})).unwrap();
        let bad = tools(&r, entries_for(&r.env, Arc::new(Fake { fail: true, ..Fake::default() })));
        assert!(bad.call("build_volume_make", &json!({"gib": 80})).unwrap_err().contains("could not be mounted"));
        let lines = r.audits.lock().unwrap().clone();
        assert!(lines.iter().any(|l| l == "settings.build_volume_make 60 GiB: done"), "{lines:?}");
        assert!(lines.iter().any(|l| l == "settings.build_volume_make 80 GiB: refused"), "{lines:?}");
        assert!(!lines.join("\n").contains('/'), "a path reached the audit: {lines:?}");
        let _ = std::fs::remove_dir_all(&r.dir);
    }

    #[test]
    fn a_machine_without_a_build_volume_says_so_in_words() {
        // the live handle: whatever is installed (nothing in this test binary), the answer is a sentence, never a panic or a quiet success
        let r = rig("buildvol-live", true);
        let t = tools(&r, entries(&r.env));
        assert!(!t.call("build_volume_status", &json!({})).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&r.dir);
    }
}
