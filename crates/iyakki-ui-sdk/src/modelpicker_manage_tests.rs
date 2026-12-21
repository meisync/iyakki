//! F-SDK-7490n (test first): the Manage models dialog works through a `ManagePort` (here the in-memory `MemManage`): Agents (state chip, Install, Sign in,
//! Sign out, Test, default model) and Models (add a key from the vault, add a local model, order, remove). Run at 1920x1080 and 640x480.

use crate::assistant::Choice;
use crate::event::UiKey;
use crate::geom::Rect;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::look::Look;
use crate::modelmanage::{ManagePort, MemManage};
use crate::modelpicker::*;
use crate::size::Metrics;
use std::cell::RefCell;
use std::rc::Rc;

const BASE: u32 = 7000;

/// A port the test can look into after the picker took it.
struct Shared(Rc<RefCell<MemManage>>);

impl ManagePort for Shared {
    fn agents(&mut self) -> Vec<crate::modelmanage::ManageAgent> { self.0.borrow_mut().agents() }
    fn agent_action(&mut self, a: &str, w: crate::modelmanage::ManageAction) -> Result<String, String> { self.0.borrow_mut().agent_action(a, w) }
    fn set_default_model(&mut self, a: &str, m: &str) -> Result<(), String> { self.0.borrow_mut().set_default_model(a, m) }
    fn models(&mut self) -> Vec<crate::modelmanage::ManageModel> { self.0.borrow_mut().models() }
    fn vault_keys(&mut self) -> Vec<String> { self.0.borrow_mut().vault_keys() }
    fn add_key_model(&mut self, k: &str, m: &str) -> Result<(), String> { self.0.borrow_mut().add_key_model(k, m) }
    fn add_local_model(&mut self, n: &str) -> Result<(), String> { self.0.borrow_mut().add_local_model(n) }
    fn move_model(&mut self, id: &str, up: bool) -> Result<(), String> { self.0.borrow_mut().move_model(id, up) }
    fn remove_model(&mut self, id: &str) -> Result<(), String> { self.0.borrow_mut().remove_model(id) }
}

fn setup() -> (ModelPicker, Rc<RefCell<MemManage>>) {
    let mem = Rc::new(RefCell::new(MemManage::sample()));
    let mut p = ModelPicker::new(BASE);
    p.set_manage_port(Box::new(Shared(mem.clone())));
    p.open(&[Choice { id: "default".into(), label: "Settings model".into(), ..Default::default() }], 0);
    (p, mem)
}

fn draw(p: &mut ModelPicker, w: f32, h: f32) -> DisplayList {
    let th = Look::default().theme;
    let m = Metrics::new(w, h, 1.0, 1.0, w < 600.0);
    let mut c = ListCanvas::new(w, h);
    p.draw(&mut c, &th, &m, Rect::new(0.0, 0.0, w, h));
    c.finish()
}

fn names(l: &DisplayList) -> Vec<String> {
    l.ops.iter().filter_map(|o| if let Op::Hit(_, h) = o { Some(h.name.clone()) } else { None }).collect()
}

fn texts(l: &DisplayList) -> String {
    l.ops.iter().filter_map(|o| if let Op::Text { text, .. } = o { Some(text.clone()) } else { None }).collect::<Vec<_>>().join(" | ")
}

fn tap(p: &mut ModelPicker, w: f32, h: f32, name: &str) {
    let l = draw(p, w, h);
    let a = l.ops.iter().find_map(|o| if let Op::Hit(_, hit) = o { (hit.name == name).then_some(hit.action) } else { None }).unwrap_or_else(|| panic!("no control {name}: {:?}", names(&l)));
    assert!(p.action(a));
}

const SIZES: [(f32, f32); 2] = [(1920.0, 1080.0), (640.0, 480.0)];

#[test]
fn the_agents_tab_shows_each_agents_state_and_only_the_buttons_that_state_allows() {
    for (w, h) in SIZES {
        let (mut p, _m) = setup();
        tap(&mut p, w, h, "Manage models");
        let l = draw(&mut p, w, h);
        let n = names(&l);
        for want in ["Sign in Claude Code", "Install GitHub Copilot", "Test Gemini CLI", "Sign out Gemini CLI"] {
            assert!(n.iter().any(|x| x == want), "{want} at {w}: {n:?}");
        }
        for not in ["Install Claude Code", "Sign in GitHub Copilot", "Sign out Claude Code", "Test GitHub Copilot"] {
            assert!(!n.iter().any(|x| x == not), "{not} must not be offered: {n:?}");
        }
        let t = texts(&l);
        assert!(t.contains("Claude Code \u{b7} Sign in needed") && t.contains("GitHub Copilot \u{b7} Not installed") && t.contains("Gemini CLI \u{b7} Ready"), "{t}");
    }
}

#[test]
fn a_button_goes_through_the_port_and_the_row_follows_the_new_state_with_the_answer_in_words() {
    let (mut p, m) = setup();
    tap(&mut p, 1920.0, 1080.0, "Manage models");
    tap(&mut p, 1920.0, 1080.0, "Install GitHub Copilot");
    assert_eq!(m.borrow().calls, vec!["install copilot"]);
    let l = draw(&mut p, 1920.0, 1080.0);
    assert!(texts(&l).contains("GitHub Copilot \u{b7} Sign in needed") && texts(&l).contains("Installed. Sign in next."), "{}", texts(&l));
    assert!(names(&l).iter().any(|n| n == "Sign in GitHub Copilot") && !names(&l).iter().any(|n| n == "Install GitHub Copilot"));
    tap(&mut p, 1920.0, 1080.0, "Sign in GitHub Copilot");
    tap(&mut p, 1920.0, 1080.0, "Sign out Gemini CLI");
    tap(&mut p, 1920.0, 1080.0, "Test GitHub Copilot");
    assert_eq!(m.borrow().calls, vec!["install copilot", "signin copilot", "signout gemini", "test copilot"]);
}

#[test]
fn a_refused_action_shows_the_sentence_and_changes_nothing() {
    let (mut p, m) = setup();
    tap(&mut p, 1920.0, 1080.0, "Manage models");
    m.borrow_mut().fail_next = Some("No network: the install did not start.".into());
    tap(&mut p, 1920.0, 1080.0, "Install GitHub Copilot");
    let l = draw(&mut p, 1920.0, 1080.0);
    assert!(texts(&l).contains("No network: the install did not start."), "{}", texts(&l));
    assert!(texts(&l).contains("GitHub Copilot \u{b7} Not installed"));
}

#[test]
fn the_default_model_of_an_agent_is_chosen_from_its_own_models() {
    let (mut p, m) = setup();
    tap(&mut p, 1920.0, 1080.0, "Manage models");
    assert!(names(&draw(&mut p, 1920.0, 1080.0)).iter().any(|n| n == "Default model for Gemini CLI: Pro"));
    tap(&mut p, 1920.0, 1080.0, "Default model for Gemini CLI: Pro");
    assert_eq!(m.borrow().calls, vec!["default gemini Flash"]);
    assert!(names(&draw(&mut p, 1920.0, 1080.0)).iter().any(|n| n == "Default model for Gemini CLI: Flash"));
}

#[test]
fn the_models_tab_orders_and_removes_with_a_question_first() {
    for (w, h) in SIZES {
        let (mut p, m) = setup();
        tap(&mut p, w, h, "Manage models");
        tap(&mut p, w, h, "Models");
        let l = draw(&mut p, w, h);
        assert!(texts(&l).contains("llama-small") && texts(&l).contains("qwen-mid"), "{}", texts(&l));
        tap(&mut p, w, h, "Move qwen-mid up");
        assert_eq!(m.borrow().models.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), vec!["k1", "l2", "l1"]);
        tap(&mut p, w, h, "Remove llama-small");
        assert_eq!(m.borrow().models.len(), 3, "a question first, nothing removed");
        assert!(texts(&draw(&mut p, w, h)).contains("Remove llama-small?"));
        tap(&mut p, w, h, "Keep llama-small");
        assert_eq!(m.borrow().models.len(), 3);
        tap(&mut p, w, h, "Remove llama-small");
        tap(&mut p, w, h, "Yes, remove llama-small");
        assert_eq!(m.borrow().models.len(), 2);
        assert!(!texts(&draw(&mut p, w, h)).contains("llama-small"));
    }
}

#[test]
fn a_key_from_the_vault_and_a_typed_model_id_add_a_model_and_a_bad_id_is_refused_before_the_port() {
    let (mut p, m) = setup();
    tap(&mut p, 1920.0, 1080.0, "Manage models");
    tap(&mut p, 1920.0, 1080.0, "Models");
    tap(&mut p, 1920.0, 1080.0, "Add a key from the vault");
    let l = draw(&mut p, 1920.0, 1080.0);
    assert!(names(&l).iter().any(|n| n == "Use key home-key") && names(&l).iter().any(|n| n == "Use key work-key"));
    tap(&mut p, 1920.0, 1080.0, "Use key home-key");
    p.text("bad id!");
    p.key(UiKey::Enter);
    assert!(m.borrow().calls.is_empty(), "the port is not asked for a bad id");
    assert!(texts(&draw(&mut p, 1920.0, 1080.0)).contains("Use letters, digits"), "{}", texts(&draw(&mut p, 1920.0, 1080.0)));
    for _ in 0..7 {
        p.key(UiKey::Backspace);
    }
    p.text("gpt-5");
    p.key(UiKey::Enter);
    assert_eq!(m.borrow().calls, vec!["add key home-key gpt-5"]);
    assert!(texts(&draw(&mut p, 1920.0, 1080.0)).contains("home-key gpt-5"));
}

#[test]
fn a_local_model_is_added_by_name_and_esc_leaves_the_form_before_it_leaves_the_dialog() {
    let (mut p, m) = setup();
    tap(&mut p, 1920.0, 1080.0, "Manage models");
    tap(&mut p, 1920.0, 1080.0, "Models");
    tap(&mut p, 1920.0, 1080.0, "Add a local model");
    p.text("phi-mini");
    p.key(UiKey::Esc);
    assert_eq!(p.manage_tab(), Some(ManageTab::Models), "Esc closed only the form");
    assert!(m.borrow().calls.is_empty());
    tap(&mut p, 1920.0, 1080.0, "Add a local model");
    p.text("phi-mini");
    p.key(UiKey::Enter);
    assert_eq!(m.borrow().calls, vec!["add local phi-mini"]);
    p.key(UiKey::Esc);
    assert!(p.manage_tab().is_none() && p.is_open());
}

#[test]
fn back_returns_to_the_picker_and_asks_the_app_to_refresh_it_only_after_a_change() {
    let (mut p, _m) = setup();
    tap(&mut p, 1920.0, 1080.0, "Manage models");
    tap(&mut p, 1920.0, 1080.0, "Back to the models");
    assert!(!p.take_refresh(), "nothing changed, nothing to refresh");
    tap(&mut p, 1920.0, 1080.0, "Manage models");
    tap(&mut p, 1920.0, 1080.0, "Sign in Claude Code");
    tap(&mut p, 1920.0, 1080.0, "Back to the models");
    assert!(p.take_refresh() && !p.take_refresh(), "one refresh per change");
    assert!(p.is_open() && p.manage_tab().is_none());
}

#[test]
fn only_vault_names_are_shown_never_a_value() {
    let (mut p, m) = setup();
    m.borrow_mut().keys = vec!["work-key".into()];
    tap(&mut p, 1920.0, 1080.0, "Manage models");
    tap(&mut p, 1920.0, 1080.0, "Models");
    tap(&mut p, 1920.0, 1080.0, "Add a key from the vault");
    let t = texts(&draw(&mut p, 1920.0, 1080.0));
    assert!(t.contains("work-key") && !t.contains("sk-"), "{t}");
}

#[test]
fn without_a_port_the_dialog_is_the_read_only_one_with_its_link_to_settings() {
    let mut p = ModelPicker::new(BASE);
    p.open(&[Choice { id: "default".into(), label: "Settings model".into(), ..Default::default() }], 0);
    tap(&mut p, 1920.0, 1080.0, "Manage models");
    assert!(names(&draw(&mut p, 1920.0, 1080.0)).iter().any(|n| n == "Open Settings, Agents"));
}

// ---- F-SDK-7490o (test first): a port that cannot order or add a key hides those buttons; Joined takes the Agents tab from one port and the Models tab from another

use crate::modelmanage::{Joined, ManageAction};

struct NoOrder(MemManage);

impl ManagePort for NoOrder {
    fn agents(&mut self) -> Vec<crate::modelmanage::ManageAgent> { self.0.agents() }
    fn agent_action(&mut self, a: &str, w: ManageAction) -> Result<String, String> { self.0.agent_action(a, w) }
    fn set_default_model(&mut self, a: &str, m: &str) -> Result<(), String> { self.0.set_default_model(a, m) }
    fn models(&mut self) -> Vec<crate::modelmanage::ManageModel> { self.0.models() }
    fn vault_keys(&mut self) -> Vec<String> { self.0.vault_keys() }
    fn add_key_model(&mut self, k: &str, m: &str) -> Result<(), String> { self.0.add_key_model(k, m) }
    fn add_local_model(&mut self, n: &str) -> Result<(), String> { self.0.add_local_model(n) }
    fn move_model(&mut self, id: &str, up: bool) -> Result<(), String> { self.0.move_model(id, up) }
    fn remove_model(&mut self, id: &str) -> Result<(), String> { self.0.remove_model(id) }
    fn can_order(&self) -> bool { false }
    fn can_add_key(&self) -> bool { false }
}

#[test]
fn a_port_that_cannot_order_or_add_a_key_gets_no_such_buttons() {
    let mut p = ModelPicker::new(BASE);
    p.set_manage_port(Box::new(NoOrder(MemManage::sample())));
    p.open(&[Choice { id: "default".into(), label: "Settings model".into(), ..Default::default() }], 0);
    tap(&mut p, 1920.0, 1080.0, "Manage models");
    tap(&mut p, 1920.0, 1080.0, "Models");
    let n = names(&draw(&mut p, 1920.0, 1080.0));
    assert!(n.iter().any(|x| x == "Add a local model") && n.iter().any(|x| x == "Remove llama-small"), "{n:?}");
    assert!(!n.iter().any(|x| x.starts_with("Move ")) && !n.iter().any(|x| x == "Add a key from the vault"), "{n:?}");
}

#[test]
fn joined_takes_agents_from_the_first_port_and_models_from_the_second() {
    let a = Rc::new(RefCell::new(MemManage::sample()));
    let mut b = MemManage::sample();
    b.models.truncate(1);
    let b = Rc::new(RefCell::new(b));
    let mut p = ModelPicker::new(BASE);
    p.set_manage_port(Box::new(Joined::new(Box::new(Shared(a.clone())), Box::new(Shared(b.clone())))));
    p.open(&[Choice { id: "default".into(), label: "Settings model".into(), ..Default::default() }], 0);
    tap(&mut p, 1920.0, 1080.0, "Manage models");
    tap(&mut p, 1920.0, 1080.0, "Install GitHub Copilot");
    assert_eq!(a.borrow().calls, vec!["install copilot"]);
    assert!(b.borrow().calls.is_empty());
    tap(&mut p, 1920.0, 1080.0, "Models");
    let t = texts(&draw(&mut p, 1920.0, 1080.0));
    assert!(t.contains("work-key gpt-x") && !t.contains("llama-small"), "{t}");
    tap(&mut p, 1920.0, 1080.0, "Remove work-key gpt-x");
    tap(&mut p, 1920.0, 1080.0, "Yes, remove work-key gpt-x");
    assert_eq!(b.borrow().calls, vec!["remove k1"]);
    assert_eq!(a.borrow().models.len(), 3, "the agents port's models are untouched");
}

// ---- KI-25000: a running install shows a bar and live words, refreshes by itself, and ends in Ready or a failure with Retry ----

use crate::modelmanage::ManageJob;

fn running(percent: Option<u8>, line: &str, elapsed: u64) -> ManageJob {
    ManageJob { percent, line: line.into(), elapsed_secs: elapsed, tail: vec!["github-copilot: downloading (10 of 40 MB)".into()], failed: None }
}

fn set_job(m: &Rc<RefCell<MemManage>>, state: &str, job: Option<ManageJob>) {
    let mut m = m.borrow_mut();
    let a = m.agents.iter_mut().find(|a| a.id == "copilot").unwrap();
    a.state = state.into();
    a.job = job;
    a.actions = MemManage::allowed(state);
}

fn bars(l: &DisplayList) -> usize {
    l.ops.iter().filter(|o| matches!(o, Op::RoundRect(..))).count()
}

#[test]
fn a_running_install_shows_a_bar_the_percent_the_step_and_the_elapsed_time_with_a_cancel_button() {
    for (w, h) in SIZES {
        let (mut p, m) = setup();
        tap(&mut p, w, h, "Manage models");
        let before = bars(&draw(&mut p, w, h));
        set_job(&m, "Installing", Some(running(Some(25), "Downloading (10 of 40 MB)", 75)));
        let l = draw(&mut p, w, h);
        let t = texts(&l);
        assert!(t.contains("GitHub Copilot \u{b7} Installing") && t.contains("Downloading (10 of 40 MB)") && t.contains("25 %") && t.contains("1 min 15 s"), "{t}");
        assert!(t.contains("github-copilot: downloading (10 of 40 MB)"), "the last output line: {t}");
        assert!(bars(&l) > before, "a progress bar is drawn at {w}");
        assert!(names(&l).iter().any(|n| n == "Cancel the install of GitHub Copilot"), "{:?}", names(&l));
    }
}

#[test]
fn the_dialog_follows_the_job_by_itself_with_no_tap_and_ends_in_ready() {
    let (mut p, m) = setup();
    tap(&mut p, 1920.0, 1080.0, "Manage models");
    set_job(&m, "Installing", Some(running(Some(25), "Downloading (10 of 40 MB)", 5)));
    assert!(texts(&draw(&mut p, 1920.0, 1080.0)).contains("25 %"));
    set_job(&m, "Installing", Some(running(Some(80), "Unpacking", 30)));
    let t = texts(&draw(&mut p, 1920.0, 1080.0));
    assert!(t.contains("80 %") && t.contains("Unpacking") && !t.contains("25 %"), "{t}");
    set_job(&m, "Ready", None);
    let t = texts(&draw(&mut p, 1920.0, 1080.0));
    assert!(t.contains("GitHub Copilot \u{b7} Ready") && !t.contains("Installing"), "{t}");
}

#[test]
fn a_failed_install_says_why_shows_the_last_lines_and_offers_retry_which_goes_to_the_port() {
    let (mut p, m) = setup();
    tap(&mut p, 1920.0, 1080.0, "Manage models");
    let job = ManageJob { percent: None, line: "Failed".into(), elapsed_secs: 40, tail: vec!["npm ERR! first".into(), "npm ERR! last line".into()], failed: Some("the download stopped at 3 of 9 MB".into()) };
    set_job(&m, "Problem", Some(job));
    m.borrow_mut().agents.iter_mut().find(|a| a.id == "copilot").unwrap().actions = vec![crate::modelmanage::ManageAction::Retry];
    let l = draw(&mut p, 1920.0, 1080.0);
    let t = texts(&l);
    assert!(t.contains("the download stopped at 3 of 9 MB") && t.contains("npm ERR! last line"), "{t}");
    assert!(!names(&l).iter().any(|n| n == "Cancel the install of GitHub Copilot"));
    tap(&mut p, 1920.0, 1080.0, "Retry install of GitHub Copilot");
    assert_eq!(m.borrow().calls, vec!["retry copilot"]);
}

#[test]
fn cancel_goes_to_the_port() {
    let (mut p, m) = setup();
    tap(&mut p, 1920.0, 1080.0, "Manage models");
    set_job(&m, "Installing", Some(running(None, "Starting", 2)));
    m.borrow_mut().agents.iter_mut().find(|a| a.id == "copilot").unwrap().actions = vec![crate::modelmanage::ManageAction::Cancel];
    tap(&mut p, 1920.0, 1080.0, "Cancel the install of GitHub Copilot");
    assert_eq!(m.borrow().calls, vec!["cancel copilot"]);
}
