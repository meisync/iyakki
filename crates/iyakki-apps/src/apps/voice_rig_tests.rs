//! The rig of a person's session (moved from the older VOICE tile's browser tests, F-SDK-7703): VOICE and CAMERA in a browser session use the browser's
//! microphone and camera; in a local session the machine's. (No real browser, microphone or camera: the page's side is played by `BrowserMedia::set`.)

use super::*;
use crate::apps::tests::cx_with_admin_store;
use iyakki_shared::browsermedia::{self, BrowserMedia, Policy};

/// A test context whose person has a name of its own: the browser sessions are kept by name in a table the whole process shares, so tests that all
/// ran as "admin" overwrote each other's fake browser when they ran in parallel.
fn cx_own_user(tag: &str) -> crate::apps::AppCx {
    let mut cx = cx_with_admin_store(tag);
    cx.session.user = format!("{tag}-person");
    cx
}

struct Registered(String);
impl Drop for Registered {
    fn drop(&mut self) {
        browsermedia::unregister(&self.0);
    }
}

fn browser(cx: &crate::apps::AppCx, p: Policy) -> Registered {
    let m = BrowserMedia::new(p, Arc::new(|_a, _d| {}), None);
    browsermedia::register(&cx.session.user, m);
    Registered(cx.session.user.clone())
}

#[test]
fn a_local_session_keeps_the_machines_microphone_and_camera() {
    let cx = cx_own_user("vb-local");
    browsermedia::unregister(&cx.session.user);
    let rig = rig_for_user(cx.core.clone(), &cx.session.user);
    assert_ne!(rig.recorders.product(), "web browser");
    assert!(!rig.recorders.mics().iter().any(|m| m.id == "browser"));
}

#[test]
fn a_browser_session_dictates_and_records_with_the_browsers_microphone() {
    let cx = cx_own_user("vb-voice");
    let _r = browser(&cx, Policy::allow_all());
    let rig = rig_for_user(cx.core.clone(), &cx.session.user);
    assert_eq!(rig.recorders.product(), "web browser");
    assert_eq!(rig.recorders.mics().len(), 1, "the browser's microphone is the only one listed");
}

#[test]
fn the_camera_tile_lists_only_the_browsers_camera_in_a_browser_session() {
    let cx = cx_own_user("vb-cam");
    let _r = browser(&cx, Policy::allow_all());
    let c = crate::apps::camera::CameraApp::new(&crate::apps::camera_port::CxPort(&cx));
    assert_eq!(c.camera_names(), vec!["Browser camera".to_string()]);
}
