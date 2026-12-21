//! The machine's cameras as the CORE serves them to the UI program (F-SDK-1442, KI-28303): the facet `CamerasFacet` over the installation's hub.
//!
//! The UI program never opens a camera and never holds the hub (the owner's rule: everything through the core). The hub is made through the services'
//! camera facet by the one shared module of the apps (`iyakki_chatrun::apps::cameras::core_hub`), over this computer's own cameras, and is the SAME hub
//! the core's sign-in resume started the recorder and the motion watcher on (one hub per data folder). Each call of the served object names no person:
//! the account and its policy are the connection's, read from the machine's accounts by `iyakki-ui-rpc` and handed here.

use std::sync::Arc;

use iyakki_agent_api::{AccountsApi, AuditApi, CamerasFacet, ServicesFacetB4, SharedCameraSource};
use iyakki_core_api::FileScope;
use iyakki_sec::policy::Policy;
use iyakki_shared::cameras::UsbProvider;

/// The core's cameras for the people of this machine.
pub struct CoreCameras {
    b4: Arc<dyn ServicesFacetB4>,
    usb: Arc<dyn UsbProvider>,
    accounts: Option<Arc<dyn AccountsApi>>,
    audit: Option<Arc<dyn AuditApi>>,
    scope: Arc<dyn FileScope>,
    data: std::path::PathBuf,
}

impl CoreCameras {
    /// Over this computer's own cameras (the real wiring).
    pub fn real(b4: Arc<dyn ServicesFacetB4>, accounts: Option<Arc<dyn AccountsApi>>, audit: Option<Arc<dyn AuditApi>>, scope: Arc<dyn FileScope>, data: &std::path::Path) -> CoreCameras {
        CoreCameras::over(b4, iyakki_chatrun::apps::cameras::system_usb(), accounts, audit, scope, data)
    }

    /// Over `usb` (a test hands it a made-up machine).
    pub fn over(b4: Arc<dyn ServicesFacetB4>, usb: Arc<dyn UsbProvider>, accounts: Option<Arc<dyn AccountsApi>>, audit: Option<Arc<dyn AuditApi>>, scope: Arc<dyn FileScope>, data: &std::path::Path) -> CoreCameras {
        CoreCameras { b4, usb, accounts, audit, scope, data: data.to_path_buf() }
    }
}

impl CamerasFacet for CoreCameras {
    fn source_for(&self, user: &str, policy: &Policy) -> Option<SharedCameraSource> {
        let accounts = self.accounts.clone();
        let people: Arc<dyn Fn() -> Vec<String> + Send + Sync> = Arc::new(move || accounts.as_ref().map(|a| a.list_public().into_iter().map(|u| u.name).collect()).unwrap_or_default());
        let audit = self.audit.clone();
        let sink: Arc<dyn Fn(&str, &str, &str) + Send + Sync> = Arc::new(move |u, e, d| {
            if let Some(a) = &audit {
                a.record(u, e, d);
            }
        });
        iyakki_chatrun::apps::cameras::core_source(&self.b4, self.usb.clone(), people, sink, &*self.scope, &self.data, user, policy)
    }
}
