//! The Strategy picker's part of the chat (D-IDE-STRATEGY-1): kept out of chat.rs so the migrated-tile count of the shell context does not grow.

use super::*;

impl ChatApp {
    /// The core the strategy calls go to (a test's own, else the host's).
    pub(super) fn strategy_facet(&self, cx: &AppCx) -> Arc<dyn iyakki_agent_api::HandsOffFacet> {
        self.strat_facet.clone().unwrap_or_else(|| crate::agent().host_probe().handsoff(CxChat(cx).data_dir()))
    }

    /// Open the Strategy picker (or close it when it is open). Only a workspace chat has one: the strategy is kept per workspace.
    pub fn open_strategy(&mut self, cx: &AppCx) {
        if self.strat_pick.take().is_some() {
            return;
        }
        let Some(ws) = self.strategy_ws() else {
            self.error = Some("The strategy is chosen per workspace: open a workspace in the AI IDE.".into());
            return;
        };
        self.sync_strategy(cx);
        let info = match self.strategy_facet(cx).strategy_state(CxChat(cx).policy(), CxChat(cx).user(), &ws) {
            Ok(i) => i,
            Err(e) => {
                self.error = Some(e);
                return;
            }
        };
        self.error = None;
        let mut pick = crate::apps::chat_strategy::StrategyPick::new(info.clone(), self.approvals.strategy());
        if !info.admin {
            pick.note = "Only an administrator may change the strategy of a workspace.".into();
        }
        self.strat_pick = Some(pick);
    }

    /// Take the strategy the core keeps for this workspace (a chat tool may have changed it): at the start of the chat, before a run and when the picker opens.
    pub fn sync_strategy(&mut self, cx: &AppCx) {
        use iyakki_shared::strategy::Strategy;
        let Some(ws) = self.strategy_ws() else { return };
        let Ok(info) = self.strategy_facet(cx).strategy_state(CxChat(cx).policy(), CxChat(cx).user(), &ws) else { return };
        let Some(kept) = Strategy::from_saved(&info.strategy) else { return };
        // no kept choice reads as Manual: a workspace whose old Auto-approve was kept stays on it
        let want = if kept == Strategy::Manual && self.approvals == Approvals::Pinned { Approvals::Pinned } else { Approvals::from_strategy(kept) };
        if want != self.approvals && !(self.approvals.strategy() == kept) {
            self.approvals = want;
            self.sync_live(cx);
        }
    }

    /// The strategy was chosen and the core wrote it: the chat runs with it from now on (live during a run), the old kept pin is retired, and it is audited.
    pub(super) fn adopt_strategy(&mut self, cx: &AppCx, s: iyakki_shared::strategy::Strategy) {
        let key = self.skey(cx);
        if self.autopilot {
            self.autopilot = false;
            iyakki_dash::share::set_unattended(false);
            self.ap_after_run = false;
        }
        self.approvals = Approvals::from_strategy(s);
        set_pin(cx, &key, false);
        CxChat(cx).audit("agent.approvals", &format!("{}:{}", s.name(), key));
        self.sync_live(cx);
    }

    pub(super) fn strategy_key(&mut self, ev: &Event, cx: &AppCx) {
        use crate::apps::chat_strategy::{Out, Question};
        use iyakki_agent_api::StrategyBoxes;
        let Some(ws) = self.strategy_ws() else {
            self.strat_pick = None;
            return;
        };
        let Some(pick) = self.strat_pick.as_mut() else { return };
        let out = pick.key(ev);
        let facet = self.strategy_facet(cx);
        let (policy, user) = (CxChat(cx).policy().clone(), CxChat(cx).user().to_string());
        match out {
            Out::Stay => {}
            Out::Close => self.strat_pick = None,
            Out::Choose(s) => {
                let r = facet.strategy_propose(&policy, &user, &ws, s.name(), &StrategyBoxes::default());
                match r {
                    Err(e) => {
                        if let Some(p) = self.strat_pick.as_mut() {
                            p.refused(&e);
                        }
                    }
                    // Manual, Accept edits and Plan only narrow what runs: the person's own click is the yes. Auto asks on the card.
                    Ok(q) if !s.switch_asks() => match facet.decide(&policy, &user, &ws, &q.call, true) {
                        Ok(_) => {
                            self.strat_pick = None;
                            self.adopt_strategy(cx, s);
                        }
                        Err(e) => {
                            if let Some(p) = self.strat_pick.as_mut() {
                                p.refused(&e);
                            }
                        }
                    },
                    Ok(q) => {
                        if let Some(p) = self.strat_pick.as_mut() {
                            p.ask(Question { call: q.call, summary: q.summary, strategy: s });
                        }
                    }
                }
            }
            Out::Apply(boxes) => match facet.strategy_propose(&policy, &user, &ws, "hands-off", &boxes) {
                Ok(q) => {
                    if let Some(p) = self.strat_pick.as_mut() {
                        p.ask(Question { call: q.call, summary: q.summary, strategy: iyakki_shared::strategy::Strategy::HandsOff });
                    }
                }
                Err(e) => {
                    if let Some(p) = self.strat_pick.as_mut() {
                        p.refused(&e);
                    }
                }
            },
            Out::Answer(yes) => {
                let Some(q) = self.strat_pick.as_ref().and_then(|p| p.question().cloned()) else { return };
                match facet.decide(&policy, &user, &ws, &q.call, yes) {
                    Ok(msg) if yes => {
                        self.strat_pick = None;
                        self.adopt_strategy(cx, q.strategy);
                        self.push_note(format!("Strategy: {msg}"));
                    }
                    Ok(_) => self.strat_pick = None,
                    Err(e) => {
                        if let Some(p) = self.strat_pick.as_mut() {
                            p.refused(&e);
                        }
                    }
                }
            }
        }
    }

    /// One tap: Hands-off off and every box cleared (Manual). Taking authority away never asks.
    pub fn stop_hands_off(&mut self, cx: &AppCx) {
        let Some(ws) = self.strategy_ws() else { return };
        let facet = self.strategy_facet(cx);
        let (policy, user) = (CxChat(cx).policy().clone(), CxChat(cx).user().to_string());
        let r = facet.strategy_propose(&policy, &user, &ws, "manual", &iyakki_agent_api::StrategyBoxes::default()).and_then(|q| facet.decide(&policy, &user, &ws, &q.call, true));
        match r {
            Ok(_) => {
                self.adopt_strategy(cx, iyakki_shared::strategy::Strategy::Manual);
                self.push_note("Hands-off is off. Strategy: Manual.".to_string());
            }
            Err(e) => self.error = Some(e),
        }
    }
}
