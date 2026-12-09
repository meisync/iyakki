//! The real core's side of the host door (F-SDK-9900): the engine of `iyakki_core_api::hostdoor_engine` with the core's audit log and the core's rules in front of it. WHAT: the account must be
//! known to the core, an administrator can switch the door off (the file `host-door-off` in the data folder), and every audit line (names and sizes, never contents) goes to the core's audit
//! log as `host_door`. The folder itself is offered by the connector (`AgentCore::hostdoor_offer`); the person's side is the real home folder through the real `Files` of the core.
//! HOW to remove: delete this file, the `host_door` field and method of `AgentCore`.

use std::sync::Arc;

use iyakki_core_api::hostdoor_engine::HostDoor;

use crate::corehandle::AgentCore;
use crate::services::Services;

/// The marker an administrator creates to switch the door off for the whole machine.
pub const OFF_MARKER: &str = "host-door-off";

pub(crate) fn new_door(services: &Arc<Services>) -> Arc<HostDoor> {
    let d = Arc::new(HostDoor::new());
    let s = services.clone();
    d.set_audit(Arc::new(move |user, line| s.browser.audit(user, "host_door", line)));
    d
}

impl AgentCore {
    /// F-SDK-9571: the account must be known to the core before its apps' folders are counted or walked.
    pub(crate) fn app_data_ready(&self, user: &str) -> Result<(), String> {
        if self.terminals_policy(user).is_none() {
            return Err(format!("the core does not know the account {user}"));
        }
        Ok(())
    }

    /// F-SDK-9977: one pump turn of the host door: every running copy moves one step with no Files window asking. Returns how many persons had a copy moved. An administrator's switch
    /// (`host-door-off`) stops it at once; the core's own timer calls this a few times a second while it is above 0.
    pub fn hostdoor_pump(&self) -> usize {
        if self.data_root().join(OFF_MARKER).exists() {
            return 0;
        }
        self.host_door.pump(self)
    }

    pub(crate) fn hostdoor_ready(&self, user: &str) -> Result<(), String> {
        if self.terminals_policy(user).is_none() {
            return Err(format!("the core does not know the account {user}"));
        }
        if self.data_root().join(OFF_MARKER).exists() {
            return Err("An administrator has switched off the folder of the window's computer on this machine.".into());
        }
        Ok(())
    }
}
