//! D-IDE-STRATEGY-1: the Strategy picker in a workspace chat of the AI IDE, over a made-up core (`Fake`): the button replaces the Approvals chip, a
//! choice that only narrows applies at once, Auto and Hands-off ask on a card that names what is granted (the tests never press a card of the core: the
//! fake core records what was asked), Hands-off shows plainly with one tap to stop, the old toggle's values migrate, and the choice is per workspace.
use super::tests::agent_cx;
use super::*;
use iyakki_agent_api::{HandsOffFacet, HandsOffQuestion, StrategyBoxes, StrategyInfo};
use iyakki_sec::policy::Policy;
use iyakki_shared::strategy::Strategy;
use std::path::Path;
use std::sync::Mutex;

/// A core with one workspace's strategy: what it keeps, what was asked and what was granted.
#[derive(Default)]
struct Fake {
    kept: Mutex<String>,
    asked: Mutex<Vec<(String, StrategyBoxes)>>,
    granted: Mutex<Vec<(String, StrategyBoxes)>>,
    waiting: Mutex<Option<(String, String, StrategyBoxes)>>,
    refuse: Mutex<Option<String>>,
}

impl HandsOffFacet for Fake {
    fn strategy_state(&self, _: &Policy, _: &str, _: &str) -> Result<StrategyInfo, String> {
        let k = self.kept.lock().unwrap().clone();
        Ok(StrategyInfo { strategy: if k.is_empty() { "manual".into() } else { k }, hands_off_on: false, trusted: true, admin: true, machines: vec!["laptop".into()], remotes: vec!["origin".into()], vault_names: vec!["deploy-key".into()], namespace: "web-dev".into() })
    }
    fn strategy_propose(&self, _: &Policy, _: &str, _: &str, strategy: &str, boxes: &StrategyBoxes) -> Result<HandsOffQuestion, String> {
        if let Some(r) = self.refuse.lock().unwrap().clone() {
            return Err(r);
        }
        self.asked.lock().unwrap().push((strategy.to_string(), boxes.clone()));
        let call = format!("s{}", self.asked.lock().unwrap().len());
        *self.waiting.lock().unwrap() = Some((call.clone(), strategy.to_string(), boxes.clone()));
        Ok(HandsOffQuestion { call, summary: format!("Choose {strategy}: git push to {}", boxes.git_remotes.join(", ")) })
    }
    fn decide(&self, _: &Policy, _: &str, _: &str, call: &str, approve: bool) -> Result<String, String> {
        let w = self.waiting.lock().unwrap().take();
        match w {
            Some((id, s, b)) if id == call => {
                if approve {
                    *self.kept.lock().unwrap() = s.clone();
                    self.granted.lock().unwrap().push((s, b));
                    Ok("done".into())
                } else {
                    Ok("Not changed: you said no.".into())
                }
            }
            _ => Err("there is no such question waiting".into()),
        }
    }
}

fn chat(fake: Arc<Fake>, cx: &AppCx, home: &Path) -> ChatApp {
    let scope = ProjectScope { name: "Web".into(), root: home.to_path_buf(), key: "web".into(), features: home.join("FEATURES.md"), cluster: None };
    let mut app = ChatApp::new().with_project(scope).with_strategy_facet_for_test(fake);
    app.handle(&Event::Key(Key::Ctrl('g')), cx);
    app
}

fn at(app: &mut ChatApp, cx: &AppCx, w: u32, h: u32) -> Gfx {
    let s = crate::ui::scale_for(w, h);
    let mut g = Gfx::new(w, h);
    g.clear(rgb(0, 0, 0));
    let top = 46.0 * s;
    app.render(&mut g, R::new(0.0, top, w as f32, h as f32 - top), s, cx, 0);
    g
}

fn tap(app: &mut ChatApp, cx: &AppCx, w: u32, h: u32, label: &str) {
    let g = at(app, cx, w, h);
    let hit = g.hits.iter().rev().find(|x| x.label == label || x.label.starts_with(label)).unwrap_or_else(|| panic!("{w}x{h}: no {label:?} in {:?}", g.hits.iter().map(|x| &x.label).collect::<Vec<_>>()));
    app.handle(&hit.ev.clone(), cx);
}

const SIZES: [(u32, u32); 3] = [(1280, 720), (800, 480), (1920, 1080)];

#[test]
fn the_strategy_button_replaces_the_approvals_chip_and_shows_the_choice() {
    let (cx, home) = agent_cx("strat-btn", |_| vec![]);
    for (w, h) in SIZES {
        let mut app = chat(Arc::new(Fake::default()), &cx, &home);
        let g = at(&mut app, &cx, w, h);
        assert!(g.hits.iter().any(|x| x.label.contains("Manual ▾")), "{w}x{h}: {:?}", g.hits.iter().map(|x| &x.label).collect::<Vec<_>>());
        assert!(g.hits.iter().any(|x| x.label == "Model ▾"), "Model stays");
        assert!(!g.hits.iter().any(|x| x.label.starts_with("Approvals")), "{w}x{h}: the old toggle is gone");
    }
}

#[test]
fn the_picker_opens_from_the_button_chooses_plan_at_once_and_the_button_shows_it() {
    let (cx, home) = agent_cx("strat-plan", |_| vec![]);
    let fake = Arc::new(Fake::default());
    let mut app = chat(fake.clone(), &cx, &home);
    tap(&mut app, &cx, 1280, 720, "Strategy: Manual");
    assert!(app.strategy_open());
    for (w, h) in SIZES {
        let g = at(&mut app, &cx, w, h);
        for want in ["Manual: ", "Accept edits: ", "Plan: ", "Auto: ", "Hands-off: "] {
            assert!(g.hits.iter().any(|x| x.label.starts_with(want)), "{w}x{h}: {want}");
        }
    }
    app.handle(&Event::Key(Key::Char('p')), &cx);
    app.handle(&Event::Key(Key::Char('l')), &cx);
    app.handle(&Event::Key(Key::Enter), &cx);
    assert!(!app.strategy_open(), "it narrows, so no card");
    assert_eq!(app.strategy(), Strategy::Plan);
    assert_eq!(app.live_mode(), iyakki_shared::livemode::Mode::Plan);
    assert_eq!(fake.kept.lock().unwrap().as_str(), "plan");
    assert!(at(&mut app, &cx, 1280, 720).hits.iter().any(|x| x.label.contains("Plan ▾")));
    // Esc closes it without a change
    tap(&mut app, &cx, 1280, 720, "Strategy: Plan");
    app.handle(&Event::Key(Key::Esc), &cx);
    assert!(!app.strategy_open() && app.strategy() == Strategy::Plan);
}

#[test]
fn auto_asks_on_a_card_and_only_the_yes_changes_it() {
    let (cx, home) = agent_cx("strat-auto", |_| vec![]);
    let fake = Arc::new(Fake::default());
    let mut app = chat(fake.clone(), &cx, &home);
    app.open_strategy(&cx);
    app.handle(&Event::Row(3), &cx);
    assert!(app.strategy_pick().unwrap().question().is_some(), "Auto asks");
    assert_eq!(app.strategy(), Strategy::Manual, "nothing changed yet");
    assert!(fake.granted.lock().unwrap().is_empty());
    app.handle(&Event::Key(Key::Char('n')), &cx);
    assert!(!app.strategy_open() && app.strategy() == Strategy::Manual && fake.granted.lock().unwrap().is_empty(), "a no changes nothing");
    app.open_strategy(&cx);
    app.handle(&Event::Row(3), &cx);
    app.handle(&Event::Tab(crate::apps::chat_strategy::ALLOW_TAB), &cx);
    assert_eq!(app.strategy(), Strategy::Auto);
    assert_eq!(app.live_mode(), iyakki_shared::livemode::Mode::Auto);
}

#[test]
fn hands_off_opens_the_untouched_checklist_and_apply_asks_with_exactly_what_was_ticked() {
    let (cx, home) = agent_cx("strat-hands", |_| vec![]);
    let fake = Arc::new(Fake::default());
    let mut app = chat(fake.clone(), &cx, &home);
    app.open_strategy(&cx);
    app.handle(&Event::Row(4), &cx);
    assert_eq!(app.strategy_pick().unwrap().boxes(), StrategyBoxes::default(), "every box unticked");
    assert!(fake.asked.lock().unwrap().is_empty(), "opening the checklist asks nothing");
    // tick the git remote by its name, then Apply
    let g = at(&mut app, &cx, 1280, 720);
    let origin = g.hits.iter().find(|x| x.label == "unticked origin").expect("the remote box").ev.clone();
    app.handle(&origin, &cx);
    app.handle(&Event::Tab(crate::apps::chat_strategy::APPLY_TAB), &cx);
    let (s, b) = fake.asked.lock().unwrap().last().cloned().unwrap();
    assert_eq!((s.as_str(), b.git_remotes.as_slice(), b.ssh_hosts.len(), b.destructive), ("hands-off", ["origin".to_string()].as_slice(), 0, false));
    assert!(fake.granted.lock().unwrap().is_empty(), "Apply only asks");
    let q = app.strategy_pick().unwrap().question().unwrap().summary.clone();
    assert!(q.contains("git push to origin"), "{q}");
    assert_eq!(app.strategy(), Strategy::Manual);
    app.handle(&Event::Tab(crate::apps::chat_strategy::ALLOW_TAB), &cx);
    assert!(fake.granted.lock().unwrap().len() == 1);
}

#[test]
fn hands_off_is_on_plainly_and_one_tap_stops_it_and_clears_the_boxes() {
    let (cx, home) = agent_cx("strat-stop", |_| vec![]);
    let fake = Arc::new(Fake::default());
    let mut app = chat(fake.clone(), &cx, &home);
    app.with_trust_for_test_mut(true);
    app.open_strategy(&cx);
    app.handle(&Event::Row(4), &cx);
    app.handle(&Event::Tab(crate::apps::chat_strategy::APPLY_TAB), &cx);
    app.handle(&Event::Key(Key::Enter), &cx);
    assert_eq!(app.strategy(), Strategy::HandsOff);
    for (w, h) in SIZES {
        let g = at(&mut app, &cx, w, h);
        assert!(g.hits.iter().any(|x| x.label == "Hands-off is on"), "{w}x{h}: shown plainly");
        assert!(g.hits.iter().any(|x| x.label == "Stop hands-off"), "{w}x{h}: one tap to stop");
    }
    tap(&mut app, &cx, 1280, 720, "Stop hands-off");
    assert_eq!(app.strategy(), Strategy::Manual);
    let last = fake.granted.lock().unwrap().last().cloned().unwrap();
    assert_eq!((last.0.as_str(), last.1), ("manual", StrategyBoxes::default()), "the stop asked for Manual with every box empty");
    assert!(!at(&mut app, &cx, 1280, 720).hits.iter().any(|x| x.label == "Stop hands-off"));
}

#[test]
fn a_refusal_of_the_core_is_shown_in_words_and_changes_nothing() {
    let (cx, home) = agent_cx("strat-refuse", |_| vec![]);
    let fake = Arc::new(Fake::default());
    let mut app = chat(fake.clone(), &cx, &home);
    app.open_strategy(&cx);
    *fake.refuse.lock().unwrap() = Some("Only an administrator may choose the strategy of a workspace's agent.".into());
    app.handle(&Event::Row(2), &cx);
    assert!(app.strategy_open() && app.strategy_pick().unwrap().note.contains("administrator"));
    assert_eq!(app.strategy(), Strategy::Manual);
}

#[test]
fn the_old_toggle_migrates_ask_to_manual_and_a_kept_auto_to_auto_and_the_choice_is_per_workspace() {
    let (cx, home) = agent_cx("strat-migrate", |_| vec![]);
    // no kept strategy, nothing pinned: Manual (the old Ask first)
    let app = chat(Arc::new(Fake::default()), &cx, &home).resumed(&cx);
    assert_eq!(app.strategy(), Strategy::Manual);
    // the old toggle's kept Auto-approve for this workspace
    let key = "web".to_string();
    set_pin(&cx, &key, true);
    let app = chat(Arc::new(Fake::default()), &cx, &home).resumed(&cx);
    assert_eq!(app.strategy(), Strategy::Auto, "the old kept choice stays what it was");
    // a strategy the core keeps wins over the pin
    let kept = Arc::new(Fake::default());
    *kept.kept.lock().unwrap() = "plan".into();
    assert_eq!(chat(kept, &cx, &home).resumed(&cx).strategy(), Strategy::Plan);
    // the saved words of the old values
    assert_eq!(Approvals::from_saved("ask").map(Approvals::strategy), Some(Strategy::Manual));
    assert_eq!(Approvals::from_saved("auto-pinned").map(Approvals::strategy), Some(Strategy::Auto));
    // a chat that is not a workspace has no picker
    let mut plain = ChatApp::new();
    plain.open_strategy(&cx);
    assert!(!plain.strategy_open() && plain.error_text().is_some());
}

#[test]
fn a_change_made_by_the_chat_tool_is_taken_before_the_next_run() {
    let (cx, home) = agent_cx("strat-tool", |_| vec![]);
    let fake = Arc::new(Fake::default());
    let mut app = chat(fake.clone(), &cx, &home);
    *fake.kept.lock().unwrap() = "accept-edits".into();
    app.sync_strategy(&cx);
    assert_eq!(app.strategy(), Strategy::AcceptEdits);
    assert_eq!(app.live_mode(), iyakki_shared::livemode::Mode::AcceptEdits);
}
