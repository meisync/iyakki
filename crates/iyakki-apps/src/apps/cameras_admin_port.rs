//! CAMERAS management on the UI SDK, the shell's side (F-SDK-945): the app's `CamerasAdminPort` over the same `CameraSource` the older CAMERAS tile uses (the installation's
//! hub: saved cameras with their owners and access lists, the owner's vault for the passwords, the recorder, the motion watcher, the certificate pins). The source knows the
//! signed-in person (it is made with `who_for`), refuses in sentences and writes the audit lines, so this port only forwards: it adds no rule of its own and holds no password,
//! picture or key. A core that serves no cameras to this program (the UI over the core's socket) gives no source, and the app then has no "Manage cameras" button at all.

use std::sync::Arc;

use iyakki_tile_api::cameras::CameraSource;
use iyakki_ui_sdk::camadmin::{AuditRow, CamInfo, CamerasAdminPort, Listen, MotionChange, MotionInfo, MotionRow, NewCam, PlayFrame, RecChange, RecDay, RecInfo, RecLimits, RecSeek};

use super::AppCx;

pub struct CoreCamerasAdmin {
    src: Arc<dyn CameraSource>,
}

impl CoreCamerasAdmin {
    /// The port over this person's camera source; `None` when the core serves no cameras to this program.
    pub fn new(cx: &AppCx) -> Option<CoreCamerasAdmin> {
        super::cameras::source_of(cx).map(|src| CoreCamerasAdmin { src })
    }

    /// The port over a source made elsewhere (a test hands it a hub's source).
    pub fn over(src: Arc<dyn CameraSource>) -> CoreCamerasAdmin {
        CoreCamerasAdmin { src }
    }
}

impl CamerasAdminPort for CoreCamerasAdmin {
    fn cameras(&mut self) -> Vec<CamInfo> {
        self.src.cameras()
    }
    fn people(&mut self) -> Vec<String> {
        self.src.people()
    }
    fn save(&mut self, replacing: Option<&str>, cam: &NewCam, password: Option<&str>) -> Result<String, String> {
        self.src.save(replacing, cam, password)
    }
    fn remove(&mut self, id: &str) -> Result<(), String> {
        self.src.remove(id)
    }
    fn trust_waiting(&mut self, id: &str) -> Option<String> {
        self.src.trust_waiting(id)
    }
    fn trust_approve(&mut self, id: &str, shown: &str) -> Result<String, String> {
        self.src.trust_approve(id, shown)
    }
    fn listen(&mut self, id: &str, on: bool) -> Listen {
        self.src.listen(id, on)
    }
    fn rec_info(&mut self, id: &str) -> Option<RecInfo> {
        self.src.rec_info(id)
    }
    fn rec_set(&mut self, id: &str, change: &RecChange) -> Result<(), String> {
        self.src.rec_set(id, change)
    }
    fn rec_limits(&mut self) -> Option<RecLimits> {
        self.src.rec_limits()
    }
    fn rec_limits_set(&mut self, total_mb: Option<u64>, min_free_mb: Option<u64>) -> Result<(), String> {
        self.src.rec_limits_set(total_mb, min_free_mb)
    }
    fn rec_days(&mut self, id: &str) -> Result<Vec<RecDay>, String> {
        self.src.rec_days(id)
    }
    fn rec_play_start(&mut self, id: &str, at_ms: u64) -> Result<(), String> {
        self.src.rec_play_start(id, at_ms)
    }
    fn rec_frame(&mut self, id: &str, at_ms: u64, seek: RecSeek) -> Result<Option<PlayFrame>, String> {
        self.src.rec_frame(id, at_ms, seek)
    }
    /// F-SDK-9302: the camera's live still, from the source's own `view` (its consent and owner rules apply; the picture is read once and not kept). To remove: this method.
    fn live_still(&mut self, id: &str) -> Result<Option<PlayFrame>, String> {
        Ok(self.src.view(id, true).map(|f| PlayFrame { ts_ms: 0, label: "live".into(), width: f.width, height: f.height, rgba: f.rgba, prev_ms: None, next_ms: None }))
    }
    fn rec_export(&mut self, id: &str, from_ms: u64, to_ms: u64, confirmed: bool) -> Result<String, String> {
        self.src.rec_export(id, from_ms, to_ms, confirmed)
    }
    fn rec_audit(&mut self, id: &str) -> Result<Vec<AuditRow>, String> {
        self.src.rec_audit(id)
    }
    fn motion_info(&mut self, id: &str) -> Option<MotionInfo> {
        self.src.motion_info(id)
    }
    fn motion_set(&mut self, id: &str, change: &MotionChange) -> Result<(), String> {
        self.src.motion_set(id, change)
    }
    fn motion_shape_remove(&mut self, id: &str, mask: bool, name: &str) -> Result<(), String> {
        self.src.motion_shape_remove(id, mask, name)
    }
    /// F-SDK-7906: a zone or a mask drawn on the picture: the source's own `motion_shape_set` (its owner rule, its limits and its audit line apply). To remove: this method.
    fn motion_shape_add(&mut self, id: &str, mask: bool, name: &str, include: bool, points: &[(f32, f32)]) -> Result<(), String> {
        self.src.motion_shape_set(id, mask, &iyakki_ui_sdk::camadmin::ShapeInfo { name: name.to_string(), include: include && !mask, sensitivity: 5, points: points.to_vec() })
    }
    /// F-SDK-9301: new corners for a saved shape: its own include flag and sensitivity are kept and the source's `motion_shape_set` (it replaces a shape of the same name,
    /// with its owner rule, its limits and its audit line) does the change. A shape that is not saved is refused here. To remove: this method.
    fn motion_shape_replace(&mut self, id: &str, mask: bool, name: &str, points: &[(f32, f32)]) -> Result<(), String> {
        let info = self.src.motion_info(id).ok_or("That camera has no motion watching.")?;
        let old = (if mask { info.masks } else { info.zones }).into_iter().find(|s| s.name == name).ok_or("That shape is not there any more.")?;
        self.src.motion_shape_set(id, mask, &iyakki_ui_sdk::camadmin::ShapeInfo { name: old.name, include: old.include, sensitivity: old.sensitivity, points: points.to_vec() })
    }
    fn motion_events(&mut self, id: &str, from_ms: u64, to_ms: u64, limit: usize) -> Result<Vec<MotionRow>, String> {
        self.src.motion_events(id, from_ms, to_ms, limit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_agent::camsource::HubSource;
    use iyakki_ui_sdk::camadmin::RecMode;

    use crate::apps::tests::cx_with_admin_store;

    /// A source over the installation's hub of a test machine with no USB camera: what `CoreCamerasAdmin::new` makes for the signed-in person.
    fn source(tag: &str) -> (AppCx, HubSource) {
        let cx = cx_with_admin_store(tag);
        let hub = super::super::cameras::hub_for(&cx).downcast::<iyakki_agent::cameras::Hub>().expect("the agent's hub");
        let src = HubSource::new(hub, super::super::cameras::who_for(&cx));
        (cx, src)
    }

    #[test]
    fn the_port_is_the_camera_source_of_the_person_and_forwards_without_a_rule_of_its_own() {
        let (_cx, src) = source("cams-admin-port");
        let mut p = CoreCamerasAdmin::over(Arc::new(src));
        // a fresh machine: no cameras, nobody to give access to but the other accounts, nothing recorded or watched
        assert!(p.cameras().iter().all(|c| c.kind == iyakki_ui_sdk::camadmin::Kind::Usb));
        assert!(p.rec_limits().is_some());
        // a refusal is the source's sentence, not a panic: no camera by that id
        assert!(p.remove("nope").is_err() && p.rec_set("nope", &RecChange { mode: Some(RecMode::Continuous), ..RecChange::default() }).is_err());
        assert!(p.rec_info("nope").is_none() && p.motion_info("nope").is_none() && p.trust_waiting("nope").is_none());
        assert!(matches!(p.listen("nope", true), Listen::Unavailable(_) | Listen::Off));
        assert!(p.rec_export("nope", 0, 1, false).is_err(), "an export without the person's yes is refused by the source too");
    }

    // F-SDK-7906: a zone or a mask drawn in the app goes to the source's own `motion_shape_set` (its rules, its audit), not to the port's refusing default.
    #[test]
    fn a_shape_drawn_in_the_app_goes_to_the_camera_source_which_answers_for_it() {
        let (_cx, src) = source("cams-admin-shape");
        let mut p = CoreCamerasAdmin::over(Arc::new(src));
        let corners = [(0.1, 0.1), (0.6, 0.1), (0.6, 0.6), (0.1, 0.6)];
        let e = p.motion_shape_add("nope", false, "Zone 1", true, &corners).unwrap_err();
        assert!(!e.contains("not available here"), "the source answered, not the refusing default: {e}");
        // with a camera the source accepts the shape and the motion page lists it
        let cam = NewCam { name: "Hall".into(), address: "rtsp://127.0.0.1:1/x".into(), user: "admin".into(), allowed: vec![] };
        if p.save(None, &cam, Some("pw-12345-secret")).is_ok() {
            let id = p.cameras().iter().find(|c| c.name == "Hall").map(|c| c.id.clone()).expect("the camera is listed");
            if p.motion_shape_add(&id, false, "Zone 1", true, &corners).is_ok() {
                let zones = p.motion_info(&id).map(|m| m.zones).unwrap_or_default();
                assert!(zones.iter().any(|z| z.name == "Zone 1" && z.points.len() == 4), "{zones:?}");
            }
            p.remove(&id).unwrap();
        }
    }

    // F-SDK-9301 (strict, real hub and store, 2026-12-20): a camera is saved through the port into the person's real camera store, a free five-corner zone and a mask are added,
    // a corner of the saved zone is moved by `motion_shape_replace`, and each step is read back from the source with the points exactly as given. The older test above
    // hedges every step with `if ...is_ok()`; this one fails when a step is refused. No camera hardware: the address is a closed loopback port that is never opened.
    #[test]
    fn a_free_zone_and_a_mask_are_saved_moved_and_read_back_through_the_real_camera_store() {
        let (_cx, src) = source("cams-admin-poly");
        let mut p = CoreCamerasAdmin::over(Arc::new(src));
        let cam = NewCam { name: "Yard".into(), address: "rtsp://127.0.0.1:1/y".into(), user: String::new(), allowed: vec![] };
        p.save(None, &cam, None).expect("the camera is saved in the real store (no password: the test vault is locked)");
        let id = p.cameras().iter().find(|c| c.name == "Yard").map(|c| c.id.clone()).expect("the camera is listed");
        let zone = [(0.10, 0.10), (0.60, 0.05), (0.90, 0.40), (0.55, 0.90), (0.05, 0.60)];
        p.motion_shape_add(&id, false, "Zone 1", true, &zone).expect("a five-corner zone is accepted");
        p.motion_shape_add(&id, true, "Mask 1", false, &[(0.0, 0.0), (0.3, 0.0), (0.3, 0.3)]).expect("a three-corner mask is accepted");
        let m = p.motion_info(&id).expect("motion info of the saved camera");
        let z = m.zones.iter().find(|z| z.name == "Zone 1").expect("the zone is listed");
        assert_eq!(z.points.len(), 5, "{:?}", z.points);
        for (got, want) in z.points.iter().zip(zone.iter()) {
            assert!((got.0 - want.0).abs() < 1e-4 && (got.1 - want.1).abs() < 1e-4, "{:?} vs {:?}", z.points, zone);
        }
        assert!(m.masks.iter().any(|z| z.name == "Mask 1" && z.points.len() == 3) && m.zones.iter().all(|z| z.name != "Mask 1"), "{:?} {:?}", m.zones, m.masks);
        // move one corner of the saved zone: the same shape, the same name, one place changed
        let mut moved = zone;
        moved[2] = (0.80, 0.30);
        p.motion_shape_replace(&id, false, "Zone 1", &moved).expect("a corner is moved in place");
        let z = p.motion_info(&id).unwrap().zones.into_iter().find(|z| z.name == "Zone 1").unwrap();
        assert!((z.points[2].0 - 0.80).abs() < 1e-4 && (z.points[2].1 - 0.30).abs() < 1e-4 && z.points.len() == 5, "{:?}", z.points);
        assert!(p.motion_info(&id).unwrap().zones.iter().filter(|z| z.name == "Zone 1").count() == 1, "replaced, not doubled");
        // the real source's own rules answer: a shape outside the picture or with two corners is refused in words, a zone that is not there cannot be moved
        assert!(p.motion_shape_add(&id, false, "Bad", true, &[(0.1, 0.1), (0.2, 0.2)]).is_err());
        assert!(p.motion_shape_replace(&id, false, "Nowhere", &moved).is_err());
        p.motion_shape_remove(&id, false, "Zone 1").unwrap();
        assert!(p.motion_info(&id).unwrap().zones.iter().all(|z| z.name != "Zone 1"));
        p.remove(&id).unwrap();
    }

    // F-SDK-9302: the live still comes from the source's own `view`; a camera that is not there gives no picture (the page falls back to a recorded one).
    #[test]
    fn the_live_still_is_the_sources_view_and_an_unknown_camera_gives_none() {
        let (_cx, src) = source("cams-admin-live");
        let mut p = CoreCamerasAdmin::over(Arc::new(src));
        assert!(matches!(p.live_still("nope"), Ok(None)));
    }

    #[test]
    fn a_network_camera_is_saved_with_its_password_in_the_vault_and_the_list_never_gives_it_back() {
        let (cx, src) = source("cams-admin-save");
        let mut p = CoreCamerasAdmin::over(Arc::new(src));
        let cam = NewCam { name: "Hall".into(), address: "rtsp://127.0.0.1:1/x".into(), user: "admin".into(), allowed: vec![] };
        let said = p.save(None, &cam, Some("pw-12345-secret"));
        // the hub needs the owner's vault open; a locked or offline test vault refuses in words, an open one stores it: either way the password is not in anything read back
        let all = format!("{:?} {:?}", said, p.cameras());
        assert!(!all.contains("pw-12345-secret"), "{all}");
        if said.is_ok() {
            let id = p.cameras().iter().find(|c| c.name == "Hall").map(|c| c.id.clone()).expect("the camera is listed");
            let listed = p.cameras().into_iter().find(|c| c.id == id).unwrap();
            assert!(listed.has_password && listed.manage && listed.address == "rtsp://127.0.0.1:1/x", "{listed:?}");
            p.remove(&id).unwrap();
            assert!(p.cameras().iter().all(|c| c.name != "Hall"));
        }
        drop(cx);
    }
}
