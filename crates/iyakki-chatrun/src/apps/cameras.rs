//! The installation's camera hub for the assistant's tools and the CAMERAS tile (the tile adapter and the red sign stay in the apps; moved with F-SDK-1483).

use std::sync::Arc;

use iyakki_shared::cameras as agent;

use super::RunCx;
use crate::camera;

/// The cameras plugged into this computer (the provider moved below the apps, F-SDK-1442; the old name stays).
pub use iyakki_camio::SystemUsb as ShellUsb;

/// The one provider of this process.
pub fn system_usb() -> Arc<ShellUsb> {
    ShellUsb::shared()
}

// ------------------------------------------------------------------------------------------------ the hub and the person

/// The installation's hub, made with `usb` the first time (the real wiring uses [`hub_for`]).
pub fn hub_with(cx: &RunCx, usb: Arc<dyn agent::UsbProvider>) -> Arc<dyn std::any::Any + Send + Sync> {
    hub_from(&cx.b4(), &cx.audit, &cx.store, usb)
}

pub fn hub_from(b4: &Arc<dyn iyakki_agent_api::ServicesFacetB4>, audit: &Arc<dyn iyakki_agent_api::AuditApi>, store: &crate::accounts::UsersRef, usb: Arc<dyn agent::UsbProvider>) -> Arc<dyn std::any::Any + Send + Sync> {
    let (audit, store) = (audit.clone(), store.clone());
    core_hub(b4, usb, Arc::new(move || store.lock().map(|s| s.list().iter().map(|u| u.name.clone()).collect()).unwrap_or_default()), Arc::new(move |u, e, d| audit.record(u, e, d)))
        // a core that does not serve the cameras to this program (the UI over the socket, D-SPLIT-03-QUIET) has no hub to give: the placeholder
        // stands for "no cameras" and every consumer of it is the core's own, which answers the quiet value
        .unwrap_or_else(|| Arc::new(NoHub))
}

/// The installation's hub made through the services' camera facet (the first call makes it, later calls give the same one): `people` lists the machine's
/// accounts, `audit` is the access log's sink. `None` when these services make no hub (the program that talks to the core over the socket). The ONE place the
/// hub's encoder, saved-picture hook and computer name are named, for the shell, the core's sign-in resume and the core's served cameras.
pub fn core_hub(b4: &Arc<dyn iyakki_agent_api::ServicesFacetB4>, usb: Arc<dyn agent::UsbProvider>, people: Arc<dyn Fn() -> Vec<String> + Send + Sync>, audit: Arc<dyn Fn(&str, &str, &str) + Send + Sync>) -> Option<Arc<dyn std::any::Any + Send + Sync>> {
    b4.camera_hub(Box::new(usb), people, Arc::new(|w, h, d| camera::jpeg::encode_rgba(w, h, d, 88)), Arc::new(|p| camera::own::give_saved(p)), audit, &crate::hostname::current("iyakki"))
}

/// The person as the hub sees them, from what the core knows of the account: their home and file rules decide where a snapshot may go.
pub fn who_in(user: &str, policy: &iyakki_sec::policy::Policy, scope: &dyn iyakki_core_api::FileScope, data: &std::path::Path) -> agent::Who {
    let home = scope.roots(policy, user, data).home;
    let (p2, u2) = (policy.clone(), user.to_string());
    let may_write: Arc<dyn Fn(&std::path::Path) -> bool + Send + Sync> = Arc::new(move |dir: &std::path::Path| p2.allows_write(&u2, &dir.display().to_string()));
    agent::Who { user: user.to_string(), manage: policy.manage_settings, usb_ok: policy.allows_app(iyakki_sec::policy::App::Camera), home, may_write }
}

/// The CORE's camera source for `user` over this computer's cameras (F-SDK-1442, KI-28303): what the program that talks to the core over the socket is served
/// as `CoreCameras`. `None` when these services make no hub.
#[allow(clippy::too_many_arguments)]
pub fn core_source(b4: &Arc<dyn iyakki_agent_api::ServicesFacetB4>, usb: Arc<dyn agent::UsbProvider>, people: Arc<dyn Fn() -> Vec<String> + Send + Sync>, audit: Arc<dyn Fn(&str, &str, &str) + Send + Sync>, scope: &dyn iyakki_core_api::FileScope, data: &std::path::Path, user: &str, policy: &iyakki_sec::policy::Policy) -> Option<iyakki_agent_api::SharedCameraSource> {
    let hub = core_hub(b4, usb, people, audit)?;
    b4.camera_source(hub, Box::new(who_in(user, policy, scope, data)))
}

/// The hub of a core that serves no cameras to this program.
pub struct NoHub;

/// The CORE's start of recordings and motion watches for a person who just signed in (F-SDK-2310): the hub of the installation is made over this
/// computer's cameras, the people are the machine's accounts, and the services' `camera_resume` starts the recorder and the motion watcher. In the image
/// where the shell runs in the program the program's own call is quiet (no hub there), so the core's sign-in hook calls this. False when the services
/// make no hub (nothing was started).
pub fn resume_in_core(b4: &Arc<dyn iyakki_agent_api::ServicesFacetB4>, audit: Arc<dyn Fn(&str, &str, &str) + Send + Sync>, people: Arc<dyn Fn() -> Vec<String> + Send + Sync>) -> bool {
    let usb: Arc<dyn agent::UsbProvider> = system_usb();
    let Some(hub) = core_hub(b4, usb, people, audit) else { return false };
    b4.camera_resume(hub);
    true
}

pub fn hub_for(cx: &RunCx) -> Arc<dyn std::any::Any + Send + Sync> {
    hub_with(cx, system_usb())
}

/// The signed-in person as the hub sees them: their home and file rules decide where a snapshot may go.
pub fn who_for(cx: &RunCx) -> agent::Who {
    who_in(&cx.session.user, &cx.session.policy, cx.core.file_scope(), cx.data_dir())
}

/// The assistant's camera tools around `inner`: the installation's recorder (F-CAM-03, whose recording the owner's sign-in resumes, see
/// [`resume_recording`]) and motion watcher (F-CAM-04, with the inbox as the place its notices go) belong to them.
pub fn tools_for(cx: &RunCx, inner: Arc<dyn iyakki_shared::agent::Tools>) -> Arc<dyn iyakki_shared::agent::Tools> {
    cx.b4().camera_tools(inner, hub_for(cx), Box::new(who_for(cx)))
}

