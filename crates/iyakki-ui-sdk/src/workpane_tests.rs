// Tests of the Work pane (F-SDK-9995), written before the view and the port calls (red first, 2026-12-09). The port is the in-memory one
// wrapping the real work model, so the rules are the master's own: a test says what a person sees and what the ledger holds after.
use crate::canvas::Hit;
use crate::event::UiKey;
use crate::geom::Rect;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::look::Look;
use crate::size::Metrics;
use crate::work::*;
use crate::workpane::*;
use iyakki_work_model::{Card, Config, EdgeKind, FromHost, HostCaps, HostId, HostMsg, ItemState, LeaseGrant, Limits, Master, MasterMsg, Plan, PlanId, WorkId, WorkSpec, PROTOCOL_VERSIONS};
use std::cell::RefCell;
use std::rc::Rc;

struct Shared(Rc<RefCell<MemWork>>);
impl WorkPort for Shared {
    fn background(&mut self) -> Result<WorkLine, WorkError> {
        self.0.borrow_mut().background()
    }
    fn items(&mut self) -> Result<Vec<WorkItemRow>, WorkError> {
        self.0.borrow_mut().items()
    }
    fn plans(&mut self) -> Result<Vec<WorkPlanRow>, WorkError> {
        self.0.borrow_mut().plans()
    }
    fn hosts(&mut self) -> Result<Vec<WorkHostRow>, WorkError> {
        self.0.borrow_mut().hosts()
    }
    fn cancel(&mut self, id: &str) -> Result<String, WorkError> {
        self.0.borrow_mut().cancel(id)
    }
    fn pause(&mut self, id: &str, on: bool) -> Result<String, WorkError> {
        self.0.borrow_mut().pause(id, on)
    }
    fn retry(&mut self, id: &str) -> Result<String, WorkError> {
        self.0.borrow_mut().retry(id)
    }
    fn plan_accept(&mut self, id: &str) -> Result<String, WorkError> {
        self.0.borrow_mut().plan_accept(id)
    }
    fn plan_reject(&mut self, id: &str) -> Result<String, WorkError> {
        self.0.borrow_mut().plan_reject(id)
    }
}

fn send(m: &mut Master, host: &str, msg: HostMsg) -> Vec<(HostId, MasterMsg)> {
    let term = m.state().term;
    m.handle(FromHost { term, host: HostId::new(host), msg }, 1)
}

fn caps(slots: u32) -> HostCaps {
    HostCaps { slots, cpus: 8, mem_mb: 16_000, ..Default::default() }
}

/// A master with: `run` running on host pc-b, `ask` waiting for a card, `queued` queued behind `run`'s slot, `child` blocked on `queued`.
fn busy_master() -> Master {
    let mut m = Master::new(Config::default(), Limits::default(), 1, 0);
    for id in ["run", "ask", "queued"] {
        m.assign(WorkSpec::simple(id), 0).unwrap();
    }
    m.assign(WorkSpec::simple("child").after("queued", EdgeKind::Required), 0).unwrap();
    send(&mut m, "pc-b", HostMsg::Hello { caps: caps(2), versions: PROTOCOL_VERSIONS });
    let outs = send(&mut m, "pc-b", HostMsg::WantWork { free_slots: 2, caps: caps(2) });
    let grants: Vec<LeaseGrant> = outs.iter().flat_map(|(_, o)| if let MasterMsg::Offer { leases, .. } = o { leases.clone() } else { vec![] }).collect();
    assert_eq!(grants.len(), 2, "two slots, two leases");
    for g in &grants {
        send(&mut m, "pc-b", HostMsg::Start { work: g.work.clone(), fence: g.fence });
    }
    let g = &grants[1];
    send(&mut m, "pc-b", HostMsg::NeedsApproval { work: g.work.clone(), fence: g.fence, card: Card { id: "c1".into(), summary: "push the branch".into() } });
    m
}

fn mem(m: Master) -> (Rc<RefCell<MemWork>>, WorkView) {
    let s = Rc::new(RefCell::new(MemWork::with_master(m)));
    let mut v = WorkView::new(Box::new(Shared(s.clone())), 700);
    v.tick();
    (s, v)
}

fn draw(v: &mut WorkView, w: f32, h: f32, touch: bool, scale: f32) -> DisplayList {
    let th = Look::default().theme;
    let m = Metrics::new(w, h, 1.0, scale, touch);
    let mut c = ListCanvas::new(w, h);
    v.draw(&mut c, &th, &m, Rect::new(0.0, 0.0, w, h));
    c.finish()
}

fn texts(l: &DisplayList) -> Vec<String> {
    l.ops.iter().filter_map(|o| if let Op::Text { text, .. } = o { Some(text.clone()) } else { None }).collect()
}

fn hit_named(l: &DisplayList, name: &str) -> Option<u32> {
    l.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { (h.name == name).then_some(h.action) } else { None })
}

fn press(v: &mut WorkView, name: &str) {
    let l = draw(v, 700.0, 600.0, false, 1.0);
    let a = hit_named(&l, name).unwrap_or_else(|| panic!("no control {name}: {:?}", texts(&l)));
    assert!(v.action(a));
}

fn state_of(s: &Rc<RefCell<MemWork>>, id: &str) -> ItemState {
    s.borrow_mut().master_mut().state().items[&WorkId::new(id)].state
}

#[test]
fn items_are_listed_by_state_with_the_cards_that_wait_for_the_person_first() {
    let (_s, mut v) = mem(busy_master());
    let ids: Vec<&str> = v.items().iter().map(|i| i.id.as_str()).collect();
    assert_eq!(ids, ["ask", "run", "queued", "child"], "waiting for you, running, queued, blocked");
    let l = draw(&mut v, 700.0, 600.0, false, 1.0);
    let t = texts(&l);
    for want in ["Waiting for you", "Running", "Queued", "Blocked"] {
        assert!(t.iter().any(|x| x == want), "{want} in {t:?}");
    }
    assert!(t.iter().any(|x| x.contains("push the branch")), "the card's one line: {t:?}");
    assert!(t.iter().any(|x| x.contains("pc-b")), "who runs it: {t:?}");
    assert!(t.iter().any(|x| x.contains("waits for items it needs")), "why it is blocked: {t:?}");
}

#[test]
fn the_card_is_answered_on_its_own_computer_so_the_pane_has_no_approve_button() {
    let (_s, mut v) = mem(busy_master());
    let l = draw(&mut v, 700.0, 600.0, false, 1.0);
    for n in ["Approve", "Allow", "Deny"] {
        assert!(hit_named(&l, n).is_none(), "{n}");
    }
    assert!(texts(&l).iter().any(|t| t.contains("answered on pc-b")), "{:?}", texts(&l));
}

#[test]
fn the_dag_is_drawn_as_layers_a_blocked_item_sits_under_what_it_needs() {
    let (_s, v) = mem(busy_master());
    let rows = v.dag();
    let depth = |id: &str| rows.iter().find(|r| r.0 == id).map(|r| r.1).unwrap();
    assert_eq!(depth("queued"), 0);
    assert_eq!(depth("child"), 1);
    let mut v = v;
    let t = texts(&draw(&mut v, 700.0, 600.0, false, 1.0));
    assert!(t.iter().any(|x| x.contains("needs queued")), "{t:?}");
}

#[test]
fn cancel_asks_first_nothing_changes_before_the_yes_and_no_leaves_it_running() {
    let (s, mut v) = mem(busy_master());
    v.select("run");
    press(&mut v, "Cancel");
    assert!(v.asking().unwrap().contains("Cancel run"), "{:?}", v.asking());
    assert_eq!(state_of(&s, "run"), ItemState::Running, "nothing before the yes");
    press(&mut v, "No");
    assert!(v.asking().is_none());
    assert_eq!(state_of(&s, "run"), ItemState::Running);
    press(&mut v, "Cancel");
    press(&mut v, "Yes");
    assert_eq!(state_of(&s, "run"), ItemState::Cancelled);
    assert!(s.borrow().log.iter().any(|l| l == "cancel run"), "{:?}", s.borrow().log);
    assert!(v.note().unwrap_or("").contains("run"), "{:?}", v.note());
}

#[test]
fn pause_and_resume_need_no_question_and_the_button_says_which() {
    let (s, mut v) = mem(busy_master());
    v.select("queued");
    press(&mut v, "Pause");
    assert!(s.borrow_mut().master_mut().state().items[&WorkId::new("queued")].paused);
    let l = draw(&mut v, 700.0, 600.0, false, 1.0);
    assert!(hit_named(&l, "Pause").is_none() && hit_named(&l, "Resume").is_some());
    press(&mut v, "Resume");
    assert!(!s.borrow_mut().master_mut().state().items[&WorkId::new("queued")].paused);
}

#[test]
fn retry_is_offered_only_for_a_failed_item_and_sends_it_round_again() {
    let (s, mut v) = mem(busy_master());
    v.select("run");
    assert!(hit_named(&draw(&mut v, 700.0, 600.0, false, 1.0), "Retry").is_none());
    // the host says the running item failed and no attempt is left
    let g_fence = s.borrow_mut().master_mut().state().items[&WorkId::new("run")].lease.as_ref().unwrap().fence;
    send(s.borrow_mut().master_mut(), "pc-b", HostMsg::Fail { work: WorkId::new("run"), fence: g_fence, words: "boom".into(), retryable: false });
    v.refresh();
    assert_eq!(state_of(&s, "run"), ItemState::Failed);
    v.select("run");
    press(&mut v, "Retry");
    assert_eq!(state_of(&s, "run"), ItemState::Queued);
}

#[test]
fn a_refusal_of_the_core_is_a_sentence_in_the_pane() {
    let (_s, mut v) = mem(busy_master());
    v.select("queued");
    // a queued item cannot be retried: the model says so; the view offers no button, so ask the port directly through the key
    assert!(v.key(UiKey::Char('r')));
    assert!(v.error().unwrap().contains("only a failed"), "{:?}", v.error());
}

#[test]
fn a_proposed_plan_waits_for_the_yes_and_nothing_runs_before_it() {
    let mut m = Master::new(Config::default(), Limits::default(), 1, 0);
    m.plan_propose(Plan { id: PlanId::new("p1"), title: "ship it".into(), items: vec![WorkSpec::simple("p-a"), WorkSpec::simple("p-b").after("p-a", EdgeKind::Required)] }, 0).unwrap();
    let (s, mut v) = mem(m);
    let t = texts(&draw(&mut v, 700.0, 600.0, false, 1.0));
    assert!(t.iter().any(|x| x.contains("ship it") && x.contains("2 items")), "{t:?}");
    assert!(v.items().is_empty(), "a proposed plan is not work yet");
    press(&mut v, "Accept plan");
    assert!(v.asking().unwrap().contains("ship it"));
    assert!(s.borrow_mut().master_mut().state().items.is_empty(), "nothing before the yes");
    press(&mut v, "Yes");
    assert_eq!(s.borrow_mut().master_mut().state().items.len(), 2);
    assert_eq!(v.items().len(), 2);
}

#[test]
fn a_plan_can_be_rejected_and_then_nothing_ever_runs() {
    let mut m = Master::new(Config::default(), Limits::default(), 1, 0);
    m.plan_propose(Plan { id: PlanId::new("p1"), title: "ship it".into(), items: vec![WorkSpec::simple("p-a")] }, 0).unwrap();
    let (s, mut v) = mem(m);
    press(&mut v, "Reject plan");
    press(&mut v, "Yes");
    assert!(s.borrow_mut().master_mut().state().items.is_empty());
    assert!(!texts(&draw(&mut v, 700.0, 600.0, false, 1.0)).iter().any(|x| x.contains("waits for you to accept")));
}

#[test]
fn the_computers_have_a_line_each_with_the_leases_held_of_their_slots() {
    let (_s, mut v) = mem(busy_master());
    assert_eq!(v.hosts()[0].line(), "pc-b · busy · 2 of 2 slots held");
    assert!(texts(&draw(&mut v, 700.0, 600.0, false, 1.0)).iter().any(|x| x == "pc-b · busy · 2 of 2 slots held"));
}

#[test]
fn the_summary_line_has_the_counts_and_the_cost() {
    let (_s, v) = mem(busy_master());
    assert_eq!(v.summary(), "1 running, 1 queued, 1 waiting for you, 1 blocked");
}

#[test]
fn a_core_without_a_ledger_says_so_in_one_sentence_and_draws_no_controls() {
    let s = Rc::new(RefCell::new(MemWork::unavailable()));
    let mut v = WorkView::new(Box::new(Shared(s)), 700);
    v.tick();
    let l = draw(&mut v, 700.0, 600.0, false, 1.0);
    assert!(texts(&l).iter().any(|t| t == "This core keeps no background work."), "{:?}", texts(&l));
    assert!(hit_named(&l, "Cancel").is_none());
}

#[test]
fn keys_move_the_selection_and_y_and_n_answer_the_question() {
    let (s, mut v) = mem(busy_master());
    assert_eq!(v.selected(), Some("ask"));
    assert!(v.key(UiKey::Down));
    assert_eq!(v.selected(), Some("run"));
    assert!(v.key(UiKey::Char('c')));
    assert!(v.asking().is_some());
    assert!(v.key(UiKey::Char('n')));
    assert_eq!(state_of(&s, "run"), ItemState::Running);
    assert!(v.key(UiKey::Char('c')));
    assert!(v.key(UiKey::Char('y')));
    assert_eq!(state_of(&s, "run"), ItemState::Cancelled);
}

#[test]
fn the_actions_are_one_block_and_the_view_owns_only_its_own() {
    let (_s, v) = mem(busy_master());
    assert!(v.owns(700) && v.owns(700 + WORK_ACTIONS - 1) && !v.owns(699) && !v.owns(700 + WORK_ACTIONS));
}

#[test]
fn it_stays_inside_the_pane_with_big_enough_targets_at_three_sizes_and_triple_text() {
    for (w, h, touch, scale) in [(1200.0, 700.0, false, 1.0), (700.0, 520.0, false, 1.0), (360.0, 640.0, true, 1.0), (700.0, 520.0, false, 3.0), (360.0, 640.0, true, 3.0)] {
        let (_s, mut v) = mem(busy_master());
        v.select("run");
        let l = draw(&mut v, w, h, touch, scale);
        let m = Metrics::new(w, h, 1.0, scale, touch);
        for o in &l.ops {
            if let Op::Hit(r, hit) = o {
                if hit.action == u32::MAX {
                    continue;
                }
                assert!(r.x >= -0.5 && r.y >= -0.5 && r.right() <= w + 0.5 && r.bottom() <= h + 0.5, "{} at {w}x{h} x{scale}: {r:?}", hit.name);
                assert!(r.h >= m.min_target() - 0.5, "{} is {} high at {w}x{h} x{scale}", hit.name, r.h);
            }
        }
        let _ = Hit::default();
    }
}

#[test]
fn mem_work_follows_the_models_rules_and_logs_what_the_person_asked() {
    let mut mw = MemWork::with_master(busy_master());
    assert!(mw.cancel("nothing").unwrap_err().words().contains("nothing"));
    assert!(mw.retry("queued").unwrap_err().words().contains("only a failed"));
    mw.cancel("queued").unwrap();
    assert_eq!(mw.items().unwrap().iter().find(|i| i.id == "queued").unwrap().state, "cancelled");
    assert_eq!(mw.items().unwrap().iter().find(|i| i.id == "child").unwrap().state, "cancelled", "what needed it is cancelled with it");
    assert_eq!(mw.log, ["cancel queued"]);
}
