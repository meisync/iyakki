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
        cx.b4().camera_source(super::cameras::hub_for(cx), Box::new(super::cameras::who_for(cx))).map(|src| CoreCamerasAdmin { src })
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
