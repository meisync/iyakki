//! The machine's cameras for a client of the pixel-stream mode, built in the CORE (F-SDK-1442).
//!
//! Decision (docs/development/ALPHA-8-DECISIONS.md, 2026-11-29, "Cameras: the hub lives in the core"): the core owns the machine's devices, so the
//! camera hub is made here, below the apps, over `iyakki-camio` (this computer's cameras found and opened by the crate that owns camera detection),
//! and the client endpoint's feed ([`iyakki_shared::clientmedia::CameraFeed`]) is the hub as frames. The program `iyakki-ui` never opens a camera
//! and never holds the hub: its camera tile asks the core's facets (served or quietly empty). Every call of the feed names a person and the hub
//! answers by that person's rights, so one account never sees what another account's rules allow.

use std::path::Path;
use std::sync::Arc;

use iyakki_agent::cameras::{Hub, Who};
use iyakki_agent::clientmedia::HubFeed;
use iyakki_core_api::FileScope;
use iyakki_sec::policy::{App, Policy, Role};
use iyakki_shared::cameras::UsbProvider;
use iyakki_shared::clientmedia::CameraFeed;
use iyakki_shellenv::ShellEnv;

/// What the hub needs to know about a person who is not at the screen (a client session): their home, whether they may change settings, whether
/// the CAMERA app is allowed them, and where they may write. A person who no longer exists (`policy` is `None`) gets a guest's rights and nothing else.
pub fn client_who(policy: Option<Policy>, person: &str, scope: &dyn FileScope, data: &Path) -> Who {
    let known = policy.is_some();
    let policy = policy.unwrap_or_else(|| Role::Guest.template());
    let home = scope.roots(&policy, person, data).home;
    let (p2, u2) = (policy.clone(), person.to_string());
    let may_write: Arc<dyn Fn(&Path) -> bool + Send + Sync> = Arc::new(move |dir: &Path| p2.allows_write(&u2, &dir.display().to_string()));
    Who { user: person.to_string(), manage: known && policy.manage_settings, usb_ok: known && policy.allows_app(App::Camera), home, may_write }
}

/// The hub as a feed, with the person's rights looked up by `policy_of` at every call (a person removed meanwhile loses the cameras at once).
pub fn feed_over(hub: Arc<Hub>, policy_of: Arc<dyn Fn(&str) -> Option<Policy> + Send + Sync>, scope: Arc<dyn FileScope>, data: &Path) -> Arc<dyn CameraFeed> {
    let data = data.to_path_buf();
    Arc::new(HubFeed { hub, who: Arc::new(move |person: &str| client_who(policy_of(person), person, &*scope, &data)) })
}

/// The core's camera feed over `usb` (the machine's cameras): the hub of the installation is made through the services' camera facet. A reason
/// is returned when no hub could be made, never an empty feed that says nothing.
/// `iyakki camera-modes [--measure] [--seconds N] [--size WxH]` (F-CAM-23, F-CAM-24; `dist/hwtest/camera-modes.sh`): the video nodes of this
/// computer with their modes and, on request, the rate that really arrives. The core binary calls it; the code is `iyakki_camio::cli`.
pub fn camera_modes_cli(args: &[String]) -> i32 {
    iyakki_camio::cli::cli_main(args)
}

pub fn core_feed(env: &ShellEnv, usb: Arc<dyn UsbProvider>) -> Result<Arc<dyn CameraFeed>, String> {
    let (audit, store) = (env.audit.clone(), env.store.clone());
    let names = store.clone();
    let hub = env
        .services
        .b4()
        .camera_hub(
            Box::new(usb),
            Arc::new(move || names.lock().map(|s| s.list().iter().map(|u| u.name.clone()).collect()).unwrap_or_default()),
            Arc::new(|w, h, d| iyakki_camio::jpeg::encode_rgba(w, h, d, 88)),
            Arc::new(|p| iyakki_camio::own::give_saved(p)),
            Arc::new(move |u, e, d| audit.record(u, e, d)),
            &iyakki_core_local::hostname::current("iyakki"),
        )
        .ok_or_else(|| "this core's services do not make a camera hub".to_string())?;
    let hub = hub.downcast::<Hub>().map_err(|_| "the camera hub of this core is not the agent's".to_string())?;
    let policy_of: Arc<dyn Fn(&str) -> Option<Policy> + Send + Sync> = Arc::new(move |p: &str| store.lock().ok().and_then(|s| s.get(p).map(|u| u.policy())));
    Ok(feed_over(hub, policy_of, Arc::new(iyakki_agent::corehandle::LocalFileScope), env.data_dir()))
}

/// The feed of the image's core, over this computer's own cameras, or `None` with the reason said in the log (a client then hears that the machine
/// has no camera, and the log says why).
pub fn machine_feed(env: &ShellEnv) -> Option<Arc<dyn CameraFeed>> {
    match core_feed(env, iyakki_camio::SystemUsb::shared()) {
        Ok(f) => Some(f),
        Err(e) => {
            log::error!("web: the machine's cameras are not offered to clients: {e}");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_agent::cameras::{CamSecrets, Env};
    use iyakki_shared::cameras::{Feed, FeedErr, Picture, UsbCam};
    use std::time::Duration;

    struct Solid;
    impl Feed for Solid {
        fn next(&mut self) -> Result<Picture, FeedErr> {
            std::thread::sleep(Duration::from_millis(10)); // flaky-ok: paces a fake camera feed (the frame rate of the stub), nothing waits for it
            Ok(Picture::Rgba { width: 8, height: 4, data: [90, 100, 50, 255].repeat(32) })
        }
    }
    struct OneCam;
    impl UsbProvider for OneCam {
        fn list(&self) -> Vec<UsbCam> {
            vec![UsbCam { id: "video0".into(), name: "HD Webcam".into(), builtin: false }]
        }
        fn open(&self, _: &str) -> Result<Box<dyn Feed>, FeedErr> {
            Ok(Box::new(Solid))
        }
    }
    struct NoSecrets;
    impl CamSecrets for NoSecrets {
        fn get(&self, _: &str, _: &str) -> Result<zeroize::Zeroizing<String>, String> {
            Err("none".into())
        }
        fn set(&self, _: &str, _: &str, _: &str) -> Result<(), String> {
            Ok(())
        }
        fn delete(&self, _: &str, _: &str) -> Result<(), String> {
            Ok(())
        }
        fn has(&self, _: &str, _: &str) -> bool {
            false
        }
    }

    fn hub(tag: &str) -> (Arc<Hub>, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("iyakki-uicam-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let env = Env {
            data: dir.clone(),
            secrets: Arc::new(NoSecrets),
            people: Arc::new(|| vec!["ann".into(), "guest".into()]),
            usb: Arc::new(OneCam),
            h264: Arc::new(iyakki_agent::cameras::NoH264),
            encode: Arc::new(|_, _, _| vec![0xFF, 0xD8, 1, 2, 0xFF, 0xD9]),
            after_save: Arc::new(|_| {}),
            audit: Arc::new(|_, _, _| {}),
            backoff_ms: 30,
            idle: Duration::from_millis(4000),
        };
        (Arc::new(Hub::new(env)), dir)
    }

    fn policies(p: &str) -> Option<Policy> {
        match p {
            "ann" => Some(Role::Admin.template()),
            "guest" => Some(Role::Guest.template()),
            _ => None,
        }
    }

    #[test]
    fn rights_come_from_the_account_and_a_person_who_is_gone_gets_a_guests_rights_and_no_camera() {
        let scope = iyakki_agent::corehandle::LocalFileScope;
        let data = std::env::temp_dir();
        let admin = client_who(policies("ann"), "ann", &scope, &data);
        assert!(admin.manage && admin.usb_ok, "an admin may use the machine's cameras and change settings");
        let gone = client_who(policies("nobody"), "nobody", &scope, &data);
        assert!(!gone.manage && !gone.usb_ok, "a person the core does not know has no camera");
        assert_eq!(gone.user, "nobody");
    }

    #[test]
    fn the_feed_lists_the_machines_camera_for_a_person_with_the_right_and_nothing_for_another_account() {
        let (hub, dir) = hub("rights");
        let feed = feed_over(hub, Arc::new(policies), Arc::new(iyakki_agent::corehandle::LocalFileScope), &dir);
        let seen = feed.list("ann");
        assert_eq!(seen.len(), 1, "{seen:?}");
        assert_eq!(seen[0].1, "HD Webcam");
        assert!(feed.list("nobody").is_empty(), "a person who is not an account sees no camera");
        // the same unit asked by a person without the right is missing, never another account's picture
        let unit = seen[0].0.clone();
        assert_eq!(feed.state("nobody", &unit), iyakki_shared::clientmedia::CamState::Missing);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_frame_reaches_the_client_only_for_a_person_who_may_see_it() {
        let (hub, dir) = hub("frames");
        let feed = feed_over(hub, Arc::new(policies), Arc::new(iyakki_agent::corehandle::LocalFileScope), &dir);
        let unit = feed.list("ann").remove(0).0;
        let (_, jpeg) = iyakki_testkit::wait_for_state(Duration::from_secs(10), || match feed.jpeg("ann", &unit, 0) {
            Ok(Some(f)) => Ok(f),
            other => Err(format!("no frame yet: {other:?}")),
        });
        assert_eq!(&jpeg[..2], &[0xFF, 0xD8]);
        assert!(feed.jpeg("nobody", &unit, 0).is_err() || feed.jpeg("nobody", &unit, 0).unwrap().is_none(), "no frame for a person who may not see the camera");
        let _ = std::fs::remove_dir_all(dir);
    }
}
