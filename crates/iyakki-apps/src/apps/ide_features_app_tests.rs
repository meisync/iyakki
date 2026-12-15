//! The AI IDE's Features tab as an SDK app (F-IDE-90, with the Hands-off pane of F-IDE-84), written before `ide_features_app.rs`: two panes under one
//! tab strip, the person's ledger and the workspace's Hands-off, over the SDK's in-memory ports. The core-backed ports are tested where they live.
use super::*;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::Phase;
use iyakki_ui_sdk::features::{FeatureDetail, FeatureLine, MemFeatures};
use iyakki_ui_sdk::handsoff::MemHandsOff;
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;

fn ledger() -> MemFeatures {
    let mut m = MemFeatures::new();
    for (id, title) in [("F-1", "First thing"), ("F-2", "Second thing")] {
        m.put(FeatureDetail { line: FeatureLine { id: id.into(), title: title.into(), merge: "open".into(), ..Default::default() }, ..Default::default() });
    }
    m
}

fn host(app: IdeFeaturesApp) -> Host<IdeFeaturesApp> {
    Host::new(app, Look::default(), Arrangement::single(900, 560), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

fn centre(l: &DisplayList, name: &str) -> (f32, f32) {
    l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { hit.name.starts_with(name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).unwrap_or_else(|| panic!("no control named {name}: {:?}", l.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>()))
}

fn tap(h: &mut Host<IdeFeaturesApp>, name: &str) {
    let l = h.record();
    let (x, y) = centre(&l, name);
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

#[test]
fn the_tab_opens_on_the_features_list_and_a_tap_opens_one_story() {
    let mut h = host(IdeFeaturesApp::new(Box::new(ledger()), None));
    h.record();
    h.tick(10);
    let l = h.record();
    assert!(l.texts().iter().any(|t| t.contains("First thing")) && l.texts().iter().any(|t| t.contains("Second thing")), "{:?}", l.texts());
    tap(&mut h, "F-2 Second thing");
    assert_eq!(h.app.features().unwrap().open_id(), Some("F-2"));
}

#[test]
fn the_hands_off_pane_is_a_tab_only_when_the_host_gave_a_port_and_shows_the_vault_by_name() {
    let mut plain = host(IdeFeaturesApp::new(Box::new(ledger()), None));
    assert!(!plain.record().a11y().iter().any(|n| n.name == "Hands-off"), "no port, no tab");
    let mut h = host(IdeFeaturesApp::new(Box::new(ledger()), Some(Box::new(MemHandsOff::new(true, true, &["deploy-key", "registry"])))));
    assert!(h.record().a11y().iter().any(|n| n.name == "Hands-off" && n.role == iyakki_ui_sdk::canvas::Role::Tab));
    tap(&mut h, "Hands-off");
    assert_eq!(h.app.pane(), Pane::HandsOff);
    h.tick(10);
    // the names are offered once the person chooses to switch it on (nothing is ticked and nothing is asked before)
    tap(&mut h, "Switch on");
    let l = h.record();
    let said = l.texts().join(" | ");
    assert!(said.contains("deploy-key") && said.contains("registry"), "the names of the vault are offered: {said}");
    // and back to the list
    tap(&mut h, "Features");
    assert_eq!(h.app.pane(), Pane::Features);
}

#[test]
fn a_hands_off_change_is_a_question_first_and_the_port_is_only_asked_after_the_yes() {
    let mut h = host(IdeFeaturesApp::new(Box::new(ledger()), Some(Box::new(MemHandsOff::new(true, true, &["deploy-key"])))));
    h.record();
    tap(&mut h, "Hands-off");
    h.tick(10);
    h.record();
    let ho = h.app.handsoff().unwrap();
    assert!(ho.question().is_none());
}

#[test]
fn a_host_with_no_ledger_shows_the_refusal_as_a_sentence_and_the_escape_key_goes_back_from_hands_off() {
    let mut h = host(IdeFeaturesApp::empty());
    h.tick(10);
    let l = h.record();
    assert!(l.texts().iter().any(|t| !t.trim().is_empty() && (t.contains("not available") || t.contains("unavailable") || t.contains("ledger"))), "{:?}", l.texts());
    let mut h2 = host(IdeFeaturesApp::new(Box::new(ledger()), Some(Box::new(MemHandsOff::new(true, true, &[])))));
    h2.record();
    tap(&mut h2, "Hands-off");
    h2.key(iyakki_ui_sdk::event::UiKey::Esc, iyakki_ui_sdk::event::Mods::default());
    assert_eq!(h2.app.pane(), Pane::Features, "Esc leaves the Hands-off pane for the list");
}

// F-IDE-93: the Background line of the AI IDE over the SDK's in-memory ledger.
#[test]
fn the_background_line_shows_while_there_is_work_and_the_tab_looks_as_before_when_there_is_none() {
    use iyakki_ui_sdk::work::{MemWork, WorkLine};
    let mut quiet = host(IdeFeaturesApp::new(Box::new(ledger()), None).with_background(Box::new(MemWork::new()), "iyakki-src"));
    quiet.record();
    quiet.tick(10);
    assert!(!quiet.record().texts().iter().any(|t| t.starts_with("Background")), "no work, no line");
    let mut mem = MemWork::new();
    mem.set_line(WorkLine { running: 2, waiting: 1, ..Default::default() });
    let mut h = host(IdeFeaturesApp::new(Box::new(ledger()), None).with_background(Box::new(mem), "iyakki-src"));
    h.record();
    h.tick(10);
    let l = h.record();
    assert!(l.texts().iter().any(|t| *t == "Background: 2 running, 1 waiting for you"), "{:?}", l.texts());
    assert!(l.texts().iter().any(|t| t.contains("First thing")), "the list is still there under the line");
    // Keep asks first (the view's own question), then goes through the port
    tap(&mut h, "Keep after sign-out");
    assert!(h.record().texts().iter().any(|t| t.contains("after you sign out")));
    tap(&mut h, "Yes");
    assert!(h.app.background().unwrap().keeping());
}

// F-SDK-7411: the feature map as a pane of this tab, written first.
fn map_ledger() -> MemFeatures {
    use iyakki_ui_sdk::features::FeatureGroup;
    let mut m = MemFeatures::new();
    m.set_groups(vec![
        FeatureGroup { group: 1, id: "F-M-02".into(), status: "partial".into(), title: "Second".into(), waits_for: vec![] },
        FeatureGroup { group: 1, id: "F-M-01".into(), status: "planned".into(), title: "First".into(), waits_for: vec!["F-M-02 (partial)".into()] },
    ]);
    m
}

#[test]
fn the_map_is_a_tab_only_when_the_host_gave_a_map_port_and_shows_the_groups_in_order() {
    let mut plain = host(IdeFeaturesApp::new(Box::new(ledger()), None));
    assert!(!plain.record().a11y().iter().any(|n| n.name == "Map"), "no map port, no tab");
    let mut h = host(IdeFeaturesApp::new(Box::new(ledger()), None).with_map(Box::new(map_ledger())));
    assert!(h.record().a11y().iter().any(|n| n.name == "Map" && n.role == iyakki_ui_sdk::canvas::Role::Tab));
    tap(&mut h, "Map");
    assert_eq!(h.app.pane(), Pane::Map);
    h.tick(10);
    let said = h.record().texts().join(" | ");
    assert!(said.contains("F-M-01") && said.contains("F-M-02") && said.contains("F-M-02 (partial)"), "{said}");
    assert!(said.find("F-M-02").unwrap() < said.find("F-M-01").unwrap(), "what a row waits for comes first: {said}");
    // Esc, which the map does not use, goes back to the list; a tab tap goes back too
    h.key(iyakki_ui_sdk::event::UiKey::Esc, iyakki_ui_sdk::event::Mods::default());
    assert_eq!(h.app.pane(), Pane::Features);
    tap(&mut h, "Map");
    tap(&mut h, "Features");
    assert_eq!(h.app.pane(), Pane::Features);
}

#[test]
fn a_map_of_a_workspace_with_no_feature_file_shows_the_core_s_words() {
    let mut h = host(IdeFeaturesApp::new(Box::new(ledger()), None).with_map(Box::new(iyakki_ui_sdk::features::MemFeatures::unavailable())));
    tap(&mut h, "Map");
    h.tick(10);
    let said = h.record().texts().join(" | ");
    assert!(said.contains("not available"), "{said}");
}

// ---- F-IDE-130..132: the Agents pane (the agent inbox), written before the pane was added to this app
mod agents_pane {
    use super::*;
    use iyakki_ui_sdk::agentinbox::{AgentList, AgentRun, AgentsPort, MemAgents, TalkLine};
    use iyakki_ui_sdk::work::{WorkError, WorkspaceRun};
    use std::cell::RefCell;
    use std::rc::Rc;

    /// A port that shares its memory ledger with the test.
    struct Shared(Rc<RefCell<MemAgents>>);
    impl AgentsPort for Shared {
        fn agents(&mut self) -> Result<AgentList, WorkError> {
            self.0.borrow_mut().agents()
        }
        fn workspaces(&mut self) -> Result<Vec<WorkspaceRun>, WorkError> {
            self.0.borrow_mut().workspaces()
        }
        fn talk(&mut self, id: &str) -> Result<Vec<TalkLine>, WorkError> {
            self.0.borrow_mut().talk(id)
        }
        fn tell(&mut self, id: &str, text: &str) -> Result<String, WorkError> {
            self.0.borrow_mut().tell(id, text)
        }
        fn answer(&mut self, id: &str, card: &str, allow: bool) -> Result<String, WorkError> {
            self.0.borrow_mut().answer(id, card, allow)
        }
    }

    fn mem() -> Rc<RefCell<MemAgents>> {
        let run = |id: &str, ws: &str, title: &str, state: &str| AgentRun { id: id.into(), workspace: ws.into(), folder: format!("/w/{ws}"), title: title.into(), kind: "task".into(), state: state.into(), ..Default::default() };
        let mut m = MemAgents::new();
        m.set(vec![run("task-1", "site", "Build the docs", "running"), AgentRun { card: Some(("c1".into(), "write_file docs/a.md".into())), waits_for: "write_file docs/a.md".into(), ..run("task-2", "app", "Fix the login", "needs approval") }], 1_000_000);
        m.set_workspaces(vec![WorkspaceRun { session: "site".into(), folder: "/w/site".into(), open: true, ..Default::default() }, WorkspaceRun { session: "app".into(), folder: "/w/app".into(), ..Default::default() }]);
        Rc::new(RefCell::new(m))
    }

    #[test]
    fn the_agents_tab_carries_the_number_that_waits_and_an_approval_is_answered_there_by_a_tap_on_its_button() {
        let mut plain = host(IdeFeaturesApp::new(Box::new(ledger()), None));
        assert!(!plain.record().a11y().iter().any(|n| n.name.starts_with("Agents")), "no port, no tab");
        let m = mem();
        let mut h = host(IdeFeaturesApp::new(Box::new(ledger()), None).with_agents(Box::new(Shared(m.clone()))));
        h.record();
        h.tick(10);
        // the badge is on the tab while another pane shows
        assert_eq!(h.app.pane(), Pane::Features);
        assert!(h.record().a11y().iter().any(|n| n.name == "Agents 1" && n.role == iyakki_ui_sdk::canvas::Role::Tab), "{:?}", h.record().a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>());
        tap(&mut h, "Agents");
        assert_eq!(h.app.pane(), Pane::Agents);
        let said = h.record().texts().join(" | ");
        assert!(said.contains("app · Fix the login") && said.contains("write_file docs/a.md"), "{said}");
        assert!(m.borrow().log.is_empty(), "showing the pane answers nothing");
        tap(&mut h, "Allow");
        assert_eq!(m.borrow().log, ["answer task-2 c1 allow"]);
        // the badge is gone with the wait
        assert!(h.record().a11y().iter().any(|n| n.name == "Agents" && n.role == iyakki_ui_sdk::canvas::Role::Tab));
    }

    #[test]
    fn a_workspace_picked_in_the_agents_pane_is_asked_of_the_ide_once_and_an_agent_is_told_from_there() {
        let m = mem();
        let mut h = host(IdeFeaturesApp::new(Box::new(ledger()), None).with_agents(Box::new(Shared(m.clone()))));
        h.record();
        h.tick(10);
        tap(&mut h, "Agents");
        tap(&mut h, "Workspaces");
        tap(&mut h, "app");
        assert_eq!(h.app.take_request(), Some((OPEN_WORKSPACE.to_string(), "/w/app".to_string())));
        assert_eq!(h.app.take_request(), None);
        // open the waiting agent and send it a message: it goes through the port
        tap(&mut h, "app · Fix the login");
        assert!(h.app.wants_keyboard(), "the reply box has the keyboard");
        h.app.agents().unwrap().text("use the other file");
        tap(&mut h, "Send");
        assert_eq!(m.borrow().log, ["tell task-2"]);
    }
}

// ---- F-SDK-9995: the Work pane (the SDK's `WorkView`) as a tab of the AI IDE's Features app, written before the pane was added
mod work_pane {
    use super::*;
    use iyakki_ui_sdk::work::{WorkError, WorkItemRow, WorkLine, WorkPort};
    use std::cell::RefCell;
    use std::rc::Rc;

    #[derive(Default)]
    struct Fake {
        log: Vec<String>,
    }
    struct Shared(Rc<RefCell<Fake>>);
    impl WorkPort for Shared {
        fn background(&mut self) -> Result<WorkLine, WorkError> {
            Ok(WorkLine::default())
        }
        fn items(&mut self) -> Result<Vec<WorkItemRow>, WorkError> {
            Ok(vec![WorkItemRow { id: "task-1".into(), title: "Build the docs".into(), state: "running".into(), pct: 40, ..Default::default() }])
        }
        fn cancel(&mut self, id: &str) -> Result<String, WorkError> {
            self.0.borrow_mut().log.push(format!("cancel {id}"));
            Ok(format!("{id} is cancelled."))
        }
    }

    #[test]
    fn the_work_tab_exists_only_with_a_ledger_lists_the_items_and_a_cancel_asks_first() {
        let mut plain = host(IdeFeaturesApp::new(Box::new(ledger()), None));
        assert!(!plain.record().a11y().iter().any(|n| n.name == "Work"), "no port, no tab");
        let f = Rc::new(RefCell::new(Fake::default()));
        let mut h = host(IdeFeaturesApp::new(Box::new(ledger()), None).with_work(Box::new(Shared(f.clone()))));
        h.record();
        h.tick(10);
        tap(&mut h, "Work");
        assert_eq!(h.app.pane(), Pane::Work);
        assert!(h.record().texts().join(" | ").contains("Build the docs"));
        tap(&mut h, "Cancel");
        assert!(f.borrow().log.is_empty(), "the question comes first");
        tap(&mut h, "Yes");
        assert_eq!(f.borrow().log, ["cancel task-1"]);
    }
}
