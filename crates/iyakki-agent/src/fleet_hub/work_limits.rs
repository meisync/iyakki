//! Fleet work, slices 4 and 6 on the hub: plans (a drawing of items that nothing runs until a person accepts it), the limits (quiet hours,
//! the fleet cap), the kill switch, and the drain a host does before an update.
//!
//! The kill switch is deliberately free: it never asks anybody and is always available on the master, because its only effect is to
//! stop work. Everything that starts work again (accepting a plan, switching it off) is the person's call and is asked at the tool.
//!
//! **The update hook.** The update flow calls [`Hub::work_drain_for_update`] before it replaces anything, waits until the returned
//! [`DrainState::ready`] (it may ask [`Hub::work_drain_state`] again; a host that is not a work host is ready at once), and calls
//! [`Hub::work_drain_release`] when the new version runs. Nothing here knows about the update centre.

use iyakki_work_model::*;

use super::*;

fn words(e: &WorkError) -> String {
    e.words.clone()
}

impl Hub {
    // ------------------------------------------------------------------------------------------------ plans (F-FLEET-27)

    /// Draw a plan from a planner's steps. Nothing runs and no item exists until a person accepts it.
    pub fn work_plan_propose(&self, id: &str, title: &str, steps: &[PlanStep]) -> Result<String, String> {
        let (_, svc) = self.master_svc()?;
        let plan = Plan::from_steps(id, title, steps).map_err(|e| words(&e))?;
        svc.run(|m, now| m.plan_propose(plan, now))?.map_err(|e| words(&e))?;
        self.audit("work.plan.propose", &format!("id={id} items={}", steps.len()));
        let st = svc.run(|m, _| m.plan_status(&PlanId::new(id)))?.map_err(|e| words(&e))?;
        Ok(st.words())
    }

    /// One plan in words, or (no id) every plan with its state.
    pub fn work_plan_show(&self, id: &str) -> Result<String, String> {
        let (_, svc) = self.master_svc()?;
        if id.is_empty() {
            let d = svc.digest(None);
            if d.plans.is_empty() {
                return Ok("No plan yet.".into());
            }
            return Ok(d.plans.iter().map(|p| format!("{} \"{}\": {:?}, {} item(s), {} done, {} failed, {} blocked", p.id, p.title, p.state, p.items, p.done, p.failed, p.blocked)).collect::<Vec<_>>().join("\n"));
        }
        let st = svc.run(|m, _| m.plan_status(&PlanId::new(id)))?.map_err(|e| words(&e))?;
        Ok(st.words())
    }

    /// Accept a proposed plan: all its items arrive together and the ready ones are offered at once.
    pub fn work_plan_accept(&self, id: &str) -> Result<String, String> {
        let (fid, svc) = self.master_svc()?;
        let ids = svc.run(|m, now| m.plan_accept(&PlanId::new(id), now))?.map_err(|e| words(&e))?;
        self.audit("work.plan.accept", &format!("id={id} items={}", ids.len()));
        let outs = svc.tick()?;
        self.work_push(&fid, outs);
        Ok(format!("Plan {id} accepted: {} item(s) are in the queue; the ones that wait for nothing are offered now.", ids.len()))
    }

    pub fn work_plan_reject(&self, id: &str) -> Result<String, String> {
        let (_, svc) = self.master_svc()?;
        svc.run(|m, now| m.plan_reject(&PlanId::new(id), now))?.map_err(|e| words(&e))?;
        self.audit("work.plan.reject", &format!("id={id}"));
        Ok(format!("Plan {id} rejected; nothing of it ran."))
    }

    /// One item in words: its state and why, where it runs, what it used of its budget, what waits for it.
    pub fn work_explain(&self, work: &str) -> Result<String, String> {
        let (_, svc) = self.master_svc()?;
        svc.run(|m, _| m.explain(&WorkId::new(work)))?.map_err(|e| words(&e))
    }

    // ------------------------------------------------------------------------------------------------ limits and the kill switch (F-FLEET-29)

    /// The kill switch. On: every lease ends now (no blame on the items), every host is told to stop, and nothing is handed out until it is
    /// switched off. It asks nothing and is audited. Off: handing out begins again (the tool asks the person for that).
    pub fn work_kill(&self, on: bool) -> Result<String, String> {
        let (fid, svc) = self.master_svc()?;
        let was = svc.digest(None);
        if was.killed == on {
            return Ok(format!("The kill switch is already {}.", if on { "ON" } else { "off" }));
        }
        let held: u32 = was.hosts.iter().map(|h| h.2).sum();
        let outs = svc.run(|m, now| m.set_kill(on, now))?;
        if on {
            self.audit("work.kill", &format!("on=true leases={held}"));
        } else {
            self.audit("work.kill", "on=false");
        }
        self.work_push(&fid, outs);
        Ok(if on {
            format!("Kill switch ON: {held} lease(s) ended, the computers running them were told to stop, and nothing is handed out until a person switches it off. No item was marked as failed.")
        } else {
            "Kill switch off: work is handed out again.".to_string()
        })
    }

    /// Quiet hours on with a rule for what runs (`Some(rule)`), and/or the fleet's cost cap (`Some(Some(cents))` set, `Some(None)` cleared).
    /// Returns every limit in words.
    pub fn work_limits_set(&self, quiet: Option<QuietRule>, cap: Option<Option<u64>>) -> Result<String, String> {
        let (_, svc) = self.master_svc()?;
        if let Some(rule) = quiet {
            svc.run(|m, now| m.set_quiet_with(true, rule, now))?;
            self.audit("work.limits", &format!("quiet=on rule={}", match rule { QuietRule::Finish => "finish", QuietRule::PauseRunning => "pause_running" }));
        }
        if let Some(c) = cap {
            svc.run(|m, now| m.set_fleet_cap(c, now))?.map_err(|e| words(&e))?;
            self.audit("work.limits", &match c { Some(n) => format!("fleet_cap={n}"), None => "fleet_cap=none".to_string() });
        }
        self.work_limits_text()
    }

    pub fn work_quiet_off(&self) -> Result<String, String> {
        let (_, svc) = self.master_svc()?;
        svc.run(|m, now| m.set_quiet_with(false, QuietRule::Finish, now))?;
        self.audit("work.limits", "quiet=off");
        self.work_limits_text()
    }

    /// Every limit that holds now, in words (a free read).
    pub fn work_limits_text(&self) -> Result<String, String> {
        let (_, svc) = self.master_svc()?;
        Ok(svc.digest(None).limits.join(" "))
    }

    // ------------------------------------------------------------------------------------------------ drain before an update

    /// The update flow's first call: this computer stops taking new items and finishes what it holds. Returns where that stands; call
    /// [`Hub::work_drain_state`] until it is ready. A computer that takes no work is ready at once.
    pub fn work_drain_for_update(&self) -> Result<DrainState, String> {
        let Ok(svc) = self.host_svc() else { return Ok(DrainState { draining: true, holding: 0 }) };
        let msgs = svc.set_drain(true)?;
        let st = svc.drain_state();
        self.audit("work.drain", &format!("on=true reason=update holding={}", st.holding));
        self.work_flush(msgs)?;
        Ok(st)
    }

    pub fn work_drain_state(&self) -> Result<DrainState, String> {
        Ok(self.host_svc().map(|s| s.drain_state()).unwrap_or(DrainState { draining: true, holding: 0 }))
    }

    /// After the update: take work again.
    pub fn work_drain_release(&self) -> Result<(), String> {
        let Ok(svc) = self.host_svc() else { return Ok(()) };
        let msgs = svc.set_drain(false)?;
        self.audit("work.drain", "on=false reason=update");
        self.work_flush(msgs)
    }
}

/// The update centre's hook on a fleet hub (F-FLEET-36): the existing drain calls, nothing else.
impl crate::devmode::centre::UpdateDrain for Hub {
    fn begin(&self) -> Result<(bool, String), String> {
        let st = self.work_drain_for_update()?;
        Ok((st.ready(), st.words()))
    }

    fn release(&self) {
        if let Err(e) = self.work_drain_release() {
            self.audit("work.drain.release_failed", &clean(&e, 200));
        }
    }
}
