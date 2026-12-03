//! The permission layer of the shell (moved below the shell with F-SDK-1360, so the core can build the chat run starter without it) (docs/development/CORE-ACCESS-MODEL.md 6c; F-ARCH-05/06, F-CORE-12/13): the shell holds the one raw
//! machine handle and the broker, and hands every app a [`GuardedOs`] for that app's identity, never the raw one.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use iyakki_core_api::broker::{Broker, Caller, CallerKind};
use iyakki_core_api::guarded::{GestureCard, GuardedOs};
use iyakki_core_api::Os;

/// How long a ticket (the press handed to a job thread) stays good.
const TICKET_WINDOW: Duration = Duration::from_secs(1);

pub struct OsGuard {
    raw: Arc<dyn Os>,
    broker: Arc<Broker>,
    gesture: Arc<GestureCard>,
}

impl OsGuard {
    /// The machine itself, the approvals and the access log kept in `data`.
    pub fn new(data: &Path) -> OsGuard {
        OsGuard::over(Arc::new(crate::LocalOs::system()), data)
    }

    pub fn over(raw: Arc<dyn Os>, data: &Path) -> OsGuard {
        let gesture = Arc::new(GestureCard::new(TICKET_WINDOW));
        let (broker, _log) = iyakki_shared::accessbroker::local(data, Some(gesture.clone()));
        OsGuard { raw, broker, gesture }
    }

    pub fn card(&self) -> Arc<GestureCard> {
        self.gesture.clone()
    }

    /// The `Os` one app gets: `app` is its id (`PApp::id()`), `person` the signed-in user.
    pub fn os_for(&self, app: &str, person: &str) -> Arc<dyn Os> {
        let caller = Caller { app: app.into(), kind: CallerKind::Builtin, person: person.into(), device: "this".into() };
        Arc::new(GuardedOs::new(self.raw.clone(), self.broker.clone(), caller))
    }
}
