//! What the LAB tile asks of the rest of the system (the app standard, docs/development/APP-DEVELOPMENT-PROCEDURE.md section 10).
//!
//! The tile (the crate `iyakki-tile-lab`) names no `Services`, no session and no audit log: it asks a [`LabPort`] for the rig it
//! works with (the picture and vision backends the core serves, the frame source, the camera and the screen), the model catalogue, the
//! vision check, the files it may read and write, the Lemonade lists and the audit line. The real port ([`CxPort`]) is the only place that
//! reads the session and calls the services.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use iyakki_shared::camtools::CameraBackend;
use iyakki_shared::lab::{Catalogue, Sees};
use iyakki_ui_sdk::lab::CameraState;
use iyakki_tile_lab::pic::PictureCodec;

use super::lab::Rig;
use super::AppCx;

pub use iyakki_tile_lab::port::LabPort;

/// The shell's picture decoders for the tile (PNG, JPEG, GIF, WebP and SVG).
pub struct ShellCodec;

impl PictureCodec for ShellCodec {
    fn is_picture(&self, bytes: &[u8]) -> bool {
        iyakki_web::image::sniff(bytes) != iyakki_web::image::Kind::Unknown
    }
    fn decode(&self, bytes: &[u8]) -> Result<tiny_skia::Pixmap, String> {
        super::browser_images::to_pixmap(bytes)
    }
}

/// The camera the Lab uses: the one the core's camera service holds when it has one, else the machine's own camera code (the CAMERA app's: the same listing and the
/// same frame source). The UI program has no hub backend of its own (setting one is not served over its socket), which is why LAB said "no camera" on a computer
/// whose CAMERA app worked (KI-37903).
pub fn camera_backend_with(hub: Option<Arc<dyn CameraBackend>>, own: impl FnOnce() -> Arc<dyn CameraBackend>) -> Arc<dyn CameraBackend> {
    hub.unwrap_or_else(own)
}

/// Why the Lab can or cannot use a camera: none found is told first (a switch cannot help), then the account's permission.
pub fn camera_state_of(allowed: bool, cameras_found: bool) -> CameraState {
    if !cameras_found {
        CameraState::NoCamera
    } else if !allowed {
        CameraState::NotAllowed
    } else {
        CameraState::Ready
    }
}

/// The sentence for a failure of the still: the camera held by another part of the computer is said as such.
pub fn camera_words(e: &str) -> String {
    let l = e.to_lowercase();
    if l.contains("in use") || l.contains("busy") {
        "The camera is in use by Camera and has sent no picture yet. Close Camera or wait a moment, then try again.".into()
    } else {
        e.to_string()
    }
}

fn system_camera() -> Arc<dyn CameraBackend> {
    Arc::new(crate::camera::agentcam::AgentCamera::system())
}

/// The real port, over the shell's context.
pub struct CxPort<'a>(pub &'a AppCx);

impl CxPort<'_> {
    /// Why the Lab can or cannot use a camera now.
    pub fn camera_state(&self) -> CameraState {
        let allowed = self.0.session.policy.apps.contains(&iyakki_sec::policy::App::Camera);
        let found = !camera_backend_with(self.0.services.camera().backend(), system_camera).cameras().is_empty();
        camera_state_of(allowed, found)
    }
}

impl LabPort for CxPort<'_> {
    fn rig(&self) -> Rig {
        let cx = self.0;
        let (picture, vision) = cx.services.b5().lab_backends().expect("the core serves the lab backends");
        let (svc, user) = (cx.services.clone(), cx.session.user.clone());
        let (svc2, user2) = (cx.services.clone(), cx.session.user.clone());
        let svc3 = cx.services.clone();
        let allowed = cx.session.policy.apps.contains(&iyakki_sec::policy::App::Camera);
        Rig {
            codec: Arc::new(ShellCodec),
            picture,
            vision,
            frames: cx.services.b5().lab_frames_for(&cx.session.user),
            camera: Arc::new(move || {
                let cam = camera_backend_with(svc.camera().backend(), system_camera);
                // the red "camera in use" sign shows while this guard lives
                let _busy = iyakki_agent_api::CameraBusy::begin(svc.camera(), &user, "taking a picture in LAB");
                cam.photo_bytes().map_err(|e| camera_words(&e))
            }),
            has_camera: Arc::new(move || allowed && !camera_backend_with(svc3.camera().backend(), system_camera).cameras().is_empty()),
            screen: Arc::new(move || {
                let f = svc2.screen().request(&user2, std::time::Duration::from_secs(10))?;
                Ok((f.w, f.h, f.rgba))
            }),
            home: PathBuf::from(format!("/home/{}", cx.session.user)),
            picture_folder: iyakki_approot::default_folder_of(iyakki_approot::StandardUse::LabPicture).to_string(),
            video_folder: iyakki_approot::default_folder_of(iyakki_approot::StandardUse::LabVideo).to_string(),
            roots_home: None,
        }
    }
    fn catalogue(&self) -> Catalogue {
        self.0.services.b5().lab_catalogue()
    }
    fn check_vision(&self, cat: &Catalogue, provider: &str, model: &str) -> Result<Sees, String> {
        self.0.services.b5().lab_check_vision(cat, provider, model)
    }
    fn read_path(&self, home: Option<PathBuf>, input: &str) -> Result<PathBuf, String> {
        let cx = self.0;
        let roots = match home {
            Some(h) => cx.core.file_scope().roots_with_home(&cx.session.policy, &cx.session.user, cx.data_dir(), h),
            None => cx.core.file_scope().roots(&cx.session.policy, &cx.session.user, cx.data_dir()),
        };
        let real = roots.resolve(&roots.home, input.trim())?;
        cx.core.file_scope().check_read(&cx.session.policy, &cx.session.user, &real)?;
        Ok(real)
    }
    fn save_file(&self, dir: &Path, name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
        super::chatpic::save_file(&self.0.session.policy, &self.0.session.user, dir, name, bytes)
    }
    fn lemonade_ids(&self) -> Vec<String> {
        self.0.settings().lock().unwrap_or_else(|e| e.into_inner()).get().providers.iter().filter(|p| p.enabled && p.kind == iyakki_shared::providers::Kind::Lemonade).map(|p| p.id.clone()).collect()
    }
    fn refresh_lemonade(&self) -> Arc<dyn Fn(&str) + Send + Sync> {
        let svc = self.0.services.clone();
        Arc::new(move |id: &str| {
            let _ = svc.refresh_lemonade(id);
        })
    }
    fn audit(&self, action: &str, subject: &str) {
        self.0.audit.record(&self.0.session.user, action, subject);
    }
}

#[cfg(test)]
mod camera_tests {
    //! KI-37903 (lane labcam2): the HP case. The core's camera service has no backend of its own (the UI program), the machine's camera code lists the
    //! HP True Vision camera, and the CAMERA app holds it.
    use super::*;
    use iyakki_shared::camtools::{CountryInfo, PassportOut};
    use std::path::{Path, PathBuf};

    struct HpCamera {
        listed: Vec<String>,
        photo: Result<Vec<u8>, String>,
    }

    impl CameraBackend for HpCamera {
        fn cameras(&self) -> Vec<String> {
            self.listed.clone()
        }
        fn photo(&self, _: &Path) -> Result<PathBuf, String> {
            Err("no".into())
        }
        fn record_start(&self, _: &Path, _: u32) -> Result<PathBuf, String> {
            Err("no".into())
        }
        fn record_stop(&self) -> Result<(Vec<PathBuf>, u64), String> {
            Err("no".into())
        }
        fn recording(&self) -> Option<(PathBuf, f64)> {
            None
        }
        fn photo_bytes(&self) -> Result<Vec<u8>, String> {
            self.photo.clone()
        }
        fn passport(&self, _: &Path, _: &str, _: &str) -> Result<PassportOut, String> {
            Err("no".into())
        }
        fn countries(&self) -> Vec<CountryInfo> {
            vec![]
        }
    }

    fn hp() -> Arc<dyn CameraBackend> {
        Arc::new(HpCamera { listed: vec!["video0: HP True Vision HD Camera".into()], photo: Ok(vec![0xFF, 0xD8, 0xFF, 0xD9]) })
    }

    #[test]
    fn with_no_hub_backend_the_lab_uses_the_machines_own_camera_code_like_the_camera_app() {
        let cam = camera_backend_with(None, hp);
        assert_eq!(cam.cameras(), vec!["video0: HP True Vision HD Camera"]);
        assert_eq!(camera_state_of(true, !cam.cameras().is_empty()), CameraState::Ready);
        assert!(cam.photo_bytes().is_ok());
    }

    #[test]
    fn a_hub_backend_wins_and_is_not_replaced() {
        let hub: Arc<dyn CameraBackend> = Arc::new(HpCamera { listed: vec![], photo: Err("x".into()) });
        let cam = camera_backend_with(Some(hub), || panic!("the machine's own code must not be built when the hub has one"));
        assert!(cam.cameras().is_empty());
    }

    #[test]
    fn the_three_reasons_are_three_states() {
        assert_eq!(camera_state_of(true, true), CameraState::Ready);
        assert_eq!(camera_state_of(true, false), CameraState::NoCamera);
        assert_eq!(camera_state_of(false, true), CameraState::NotAllowed);
        assert_eq!(camera_state_of(false, false), CameraState::NoCamera, "nothing found: a switch cannot help");
    }

    #[test]
    fn a_camera_held_by_the_camera_app_is_said_in_words_not_as_a_raw_error() {
        let w = camera_words("the camera is in use (is the CAMERA app open? close it and try again)");
        assert!(w.contains("in use by Camera") && !w.contains("CAMERA app open"), "{w}");
        assert!(camera_words("Device or resource busy (os error 16)").contains("in use by Camera"));
        assert_eq!(camera_words("the camera sent no picture"), "the camera sent no picture");
    }
}
