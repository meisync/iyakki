//! The real route of a background run to a paired computer (F-IDE-161): the run becomes an `agent_task` item of the fleet's work master, pinned to the
//! member that carries that computer's name; its state comes back through the master's own ledger. Names and numbers only: the goal goes to the
//! master's spec as the title and goal text the person already approved by starting the run, never into an audit line.

use std::sync::Arc;

use iyakki_work_model::{ItemState, WorkSpec};

use crate::bgruns::{RemoteRoute, Spec};
use crate::fleet_hub::Hub;

pub struct HubRoute {
    pub hub: Arc<Hub>,
    /// The fleet's name or id; empty is the computer's only fleet, looked up at every call, so a fleet made after the core started is found.
    pub fleet: String,
}

impl HubRoute {
    /// The route in the computer's only fleet (the one the composition root gives the background runs).
    pub fn in_default_fleet(hub: Arc<Hub>) -> HubRoute {
        HubRoute { hub, fleet: String::new() }
    }

    fn fleet_id(&self) -> Result<String, String> {
        self.hub.fleet_id(&self.fleet)
    }
}

/// The composition root's call (F-IDE-161): hand the background runs of this data folder the real route over the fleet hub, so a run assigned to a
/// paired computer goes through the work master instead of being refused for want of a link.
pub fn wire(hub: &Arc<Hub>, data: &std::path::Path) {
    crate::bgruns::BgRuns::open(data).set_route(Arc::new(HubRoute::in_default_fleet(hub.clone())));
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
        let fleet = self.fleet_id()?;
        let member = self.hub.work_member(&fleet, spec.host.trim()).map_err(|e| format!("{} is not a member of your fleet: {e}", spec.host.trim()))?;
        if !self.hub.work_member_speaks(&fleet, &member) {
            return Err(format!("{} does not take background work yet (it has not said hello to this computer's work master)", spec.host.trim()));
        }
        let mut s = WorkSpec::simple(&format!("bg-{run}"));
        s.title = spec.goal.chars().take(60).collect();
        s.goal = spec.goal.clone();
        s.check().map_err(|e| e.words)?;
        self.hub.work_assign_to(&fleet, s, Some(member))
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
    fn the_composition_root_hands_the_background_runs_the_hub_route_and_a_computer_in_no_fleet_is_told_so() {
        let dir = crate::testdir::outside_project("bgroute", "wire");
        let hub = Arc::new(Hub::load(&dir).unwrap());
        let bg = crate::bgruns::BgRuns::open(&dir);
        assert!(!bg.has_route(), "before the wiring a run for another computer has no link");
        wire(&hub, &dir);
        assert!(bg.has_route());
        let spec = Spec { user: "ann".into(), workspace: "w".into(), folder: dir.clone(), goal: "build it".into(), agent: "builtin".into(), host: "studio".into(), strategy: iyakki_shared::strategy::Strategy::Manual };
        let e = HubRoute::in_default_fleet(hub.clone()).assign(&spec, "r1").unwrap_err();
        assert!(e.contains("no fleet"), "a computer in no fleet says so: {e}");
        // once a fleet exists the same route finds it by itself and gets as far as the member
        hub.create_fleet("lab", "me").unwrap();
        let e = HubRoute::in_default_fleet(hub).assign(&spec, "r2").unwrap_err();
        assert!(e.contains("studio") && e.contains("not a member"), "{e}");
    }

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
