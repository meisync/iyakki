//! The real route of a background run to a paired computer (F-IDE-161): the run becomes an `agent_task` item of the fleet's work master, pinned to the
//! member that carries that computer's name; its state comes back through the master's own ledger. Names and numbers only: the goal goes to the
//! master's spec as the title and goal text the person already approved by starting the run, never into an audit line.

use std::sync::Arc;

use iyakki_work_model::{ItemState, WorkSpec};

use crate::bgruns::{RemoteRoute, Spec};
use crate::fleet_hub::Hub;

pub struct HubRoute {
    pub hub: Arc<Hub>,
    pub fleet: String,
}

/// One master item state as a background run's state and a line in words.
pub fn run_state(state: ItemState, host: &str, last_text: &str, pct: u8) -> (String, String) {
    let on = if host.is_empty() { "the computer".to_string() } else { host.to_string() };
    let (st, line) = match state {
        ItemState::Queued | ItemState::Leased => ("running", format!("waiting to start on {on}")),
        ItemState::Running => ("running", format!("running on {on}, {pct}%")),
        ItemState::NeedsApproval => ("needs_approval", format!("waits for the person on {on}")),
        ItemState::Blocked => ("running", format!("blocked: {on} cannot take it now")),
        ItemState::Succeeded => ("done", format!("finished on {on}")),
        ItemState::Cancelled => ("stopped", format!("stopped on {on}")),
        _ => ("failed", format!("failed on {on}")),
    };
    let mut line = line;
    if !last_text.trim().is_empty() {
        line.push_str(": ");
        line.push_str(last_text.trim());
    }
    (st.to_string(), line)
}

impl RemoteRoute for HubRoute {
    fn assign(&self, spec: &Spec, run: &str) -> Result<String, String> {
        let member = self.hub.work_member(&self.fleet, spec.host.trim()).map_err(|e| format!("{} is not a member of your fleet: {e}", spec.host.trim()))?;
        if !self.hub.work_member_speaks(&self.fleet, &member) {
            return Err(format!("{} does not take background work yet (it has not said hello to this computer's work master)", spec.host.trim()));
        }
        let mut s = WorkSpec::simple(&format!("bg-{run}"));
        s.title = spec.goal.chars().take(60).collect();
        s.goal = spec.goal.clone();
        s.check().map_err(|e| e.words)?;
        self.hub.work_assign_to(&self.fleet, s, Some(member))
    }

    fn state(&self, work: &str) -> Result<(String, String), String> {
        let s = self.hub.work_status(work)?;
        let host = s.host.as_ref().map(|h| h.0.clone()).unwrap_or_default();
        Ok(run_state(s.state, &host, &s.last_text, s.pct))
    }

    fn cancel(&self, work: &str) -> Result<(), String> {
        self.hub.work_cancel(work)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_master_state_becomes_a_run_state_and_a_line_with_the_computer_named() {
        assert_eq!(run_state(ItemState::Running, "studio", "compiling", 40), ("running".into(), "running on studio, 40%: compiling".into()));
        assert_eq!(run_state(ItemState::NeedsApproval, "studio", "", 0).0, "needs_approval");
        assert_eq!(run_state(ItemState::Succeeded, "", "", 100), ("done".into(), "finished on the computer".into()));
        assert_eq!(run_state(ItemState::Cancelled, "studio", "", 0).0, "stopped");
        for s in [ItemState::Failed, ItemState::Expired, ItemState::Poisoned] {
            assert_eq!(run_state(s, "studio", "", 0).0, "failed");
        }
        assert_eq!(run_state(ItemState::Queued, "studio", "", 0).0, "running");
    }
}
