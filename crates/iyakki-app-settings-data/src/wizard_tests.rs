//! The Setup steps panel on the in-memory port: a waiting setup is opened, each question step is a form with masked secrets, a refused field reopens the form with
//! the reasons, a step that checks or moves data waits for a yes and runs as a polled job, the summary waits for a yes, Esc cancels, and no secret is in the frame,
//! the audit lines or the Debug text of what was sent.

use super::kit_tests::*;
use crate::ports::*;
use crate::wizard::WizardPanel;
use iyakki_settings_panel::{Open, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::event::UiKey;

const TOKEN: &str = "tok-9f8e7d6c5b4a-secret";

fn field(id: &str, label: &str, kind: &str, required: bool) -> WizField {
    WizField { id: id.into(), label: label.into(), kind: kind.into(), help: "".into(), required, choices: if kind == "choice" { vec![("a".into(), "Plan A".into()), ("b".into(), "Plan B".into())] } else { vec![] }, value: "".into() }
}

fn steps() -> Vec<WizStep> {
    vec![
        WizStep::Form { app: "notes".into(), title: "Account".into(), fields: vec![field("name", "Name", "text", true), field("token", "Access token", "secret", true), field("plan", "Plan", "choice", false), field("sync", "Sync", "toggle", false)] },
        WizStep::Working { app: "notes".into(), steps: vec!["Check the token".into(), "Copy old notes".into()] },
        WizStep::Summary { app: "notes".into(), title: "Ready".into(), text: "Notes is set up.".into() },
    ]
}

fn wz() -> (MemWizard, H<WizardPanel>) {
    let m = MemWizard::new();
    m.wait_with(steps());
    let h = host(WizardPanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

#[test]
fn the_panel_keeps_the_wizard_tools_and_lists_what_waits() {
    let (_m, mut h) = wz();
    let p = WizardPanel::new(Box::new(MemWizard::new()));
    assert_eq!((p.id(), p.port(), p.title().as_str()), ("wizard", "WizardPort", "Setup steps"));
    let names: Vec<String> = p.tool_specs().iter().map(|t| t.name.clone()).collect();
    assert_eq!(names, ["wizard_pending", "wizard_start", "wizard_answer", "wizard_continue", "wizard_cancel"]);
    assert!(!p.tool_specs()[0].ask && p.tool_specs()[1].ask);
    let l = h.record();
    assert!(has_text(&l, "notes - Set up notes (install)") && has_text(&l, "Answer the setup steps"));
    assert!(h.app.p.summary().unwrap().contains("1 setup step"));
}

#[test]
fn with_nothing_waiting_the_page_says_so_and_w_says_the_same() {
    let m = MemWizard::new();
    let mut h = host(WizardPanel::new(Box::new(m)), TALL);
    assert!(has_text(&h.record(), "No setup is waiting."));
    key(&mut h, 'w');
    assert!(h.app.p.status().unwrap().1.contains("No setup is waiting"));
    assert!(!h.app.p.modal_open());
}

#[test]
fn the_question_step_is_a_form_and_the_answers_go_to_the_port_with_the_secret_masked_everywhere() {
    let (m, mut h) = wz();
    key(&mut h, 'w');
    assert!(has_text(&h.record(), "Setup of notes: Account"));
    h.event(&iyakki_ui_sdk::event::UiEvent::Text("Ada".into()));
    h.event(&iyakki_ui_sdk::event::UiEvent::Key(UiKey::Enter));
    h.event(&iyakki_ui_sdk::event::UiEvent::Text(TOKEN.into()));
    assert!(!everything(&h.record()).contains(TOKEN), "the field shows dots while it is typed");
    h.event(&iyakki_ui_sdk::event::UiEvent::Key(UiKey::Enter));
    h.event(&iyakki_ui_sdk::event::UiEvent::Key(UiKey::Enter));
    h.event(&iyakki_ui_sdk::event::UiEvent::Key(UiKey::Enter));
    let a = m.answers();
    assert_eq!(a.len(), 1);
    assert_eq!(a[0][0], ("name".to_string(), WizValue::Text("Ada".into())));
    assert_eq!(a[0][1], ("token".to_string(), WizValue::Secret(Secret::new(TOKEN))));
    assert_eq!(a[0][2], ("plan".to_string(), WizValue::Text("a".into())));
    assert_eq!(a[0][3], ("sync".to_string(), WizValue::Bool(false)));
    assert!(!format!("{a:?}").contains(TOKEN), "the Debug text of the answers hides the secret");
    for (x, d) in m.audit.lock().unwrap().iter() {
        assert!(!x.contains(TOKEN) && !d.contains(TOKEN));
    }
    assert!(!everything(&h.record()).contains(TOKEN));
}

#[test]
fn a_refused_field_reopens_the_form_with_the_reason_and_nothing_moves_on() {
    let (m, mut h) = wz();
    m.refuse_field("token", "The token is too short.");
    key(&mut h, 'w');
    fill(&mut h, &[Some("Ada"), Some(TOKEN), None, None]);
    assert!(h.app.p.modal_open());
    assert!(has_text(&h.record(), "Access token: The token is too short."));
    assert!(!everything(&h.record()).contains(TOKEN));
}

#[test]
fn a_step_that_runs_checks_shows_what_it_will_do_and_runs_only_after_the_yes_as_a_polled_job() {
    let (m, mut h) = wz();
    key(&mut h, 'w');
    fill(&mut h, &[Some("Ada"), Some(TOKEN), None, None]);
    let l = h.record();
    assert!(has_text(&l, "The setup of notes will now run") && has_text(&l, "- Check the token") && has_text(&l, "- Copy old notes"));
    press(&mut h, UiKey::Enter);
    h.record();
    assert!(has_text(&h.record(), "Running the setup steps"));
    h.tick(5);
    assert!(h.app.p.modal_open() == false, "still running: no next modal yet");
    m.finish_run(Ok(()));
    h.tick(10);
    assert!(has_text(&h.record(), "Notes is set up."), "the summary is shown when the job ends");
}

#[test]
fn a_failed_run_is_said_and_the_setup_stays_waiting() {
    let (m, mut h) = wz();
    key(&mut h, 'w');
    fill(&mut h, &[Some("Ada"), Some(TOKEN), None, None]);
    press(&mut h, UiKey::Enter);
    m.finish_run(Err("The token was refused by the server.".into()));
    h.tick(5);
    assert!(h.app.p.status().unwrap().1.contains("token was refused") && !h.app.p.status().unwrap().0);
    assert!(has_text(&h.record(), "notes - Set up notes"), "still waiting");
}

#[test]
fn the_summary_waits_for_a_yes_and_the_end_is_said() {
    let (m, mut h) = wz();
    key(&mut h, 'w');
    fill(&mut h, &[Some("Ada"), Some(TOKEN), None, None]);
    press(&mut h, UiKey::Enter);
    m.finish_run(Ok(()));
    h.tick(5);
    assert_eq!(m.finished(), 0);
    press(&mut h, UiKey::Enter);
    assert_eq!(m.finished(), 1);
    assert!(h.app.p.status().unwrap().1.contains("The setup of notes is finished."));
}

#[test]
fn escape_on_a_question_cancels_the_run_and_it_stays_waiting() {
    let (m, mut h) = wz();
    key(&mut h, 'w');
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay);
    assert_eq!(m.cancelled(), 1);
    assert!(h.app.p.status().unwrap().1.contains("cancelled"));
    assert!(m.answers().is_empty());
}

#[test]
fn a_second_run_cannot_start_while_the_steps_run_and_the_back_button_goes_to_the_update_page() {
    let (m, mut h) = wz();
    key(&mut h, 'w');
    fill(&mut h, &[Some("Ada"), Some(TOKEN), None, None]);
    press(&mut h, UiKey::Enter);
    key(&mut h, 'w');
    assert!(h.app.p.status().unwrap().1.contains("still running"));
    m.finish_run(Ok(()));
    tap(&mut h, "More (Setup steps)");
    tap(&mut h, "Back to System update (Setup steps)");
    assert_eq!(h.app.p.take_open(), Some(Open::Tab("updates".into())));
}

#[test]
fn the_page_and_its_forms_draw_at_five_sizes() {
    for size in SIZES {
        let (_m, mut h) = wz();
        h.resize(size.0 as f32, size.1 as f32);
        assert!(big_enough(&h.record()), "{size:?}");
        key(&mut h, 'w');
        let l = h.record();
        assert!(has_text(&l, "Setup of notes") && big_enough(&l), "{size:?}");
    }
}

/// F-SDK-2900 (test first): the setup steps as chat tools, through the port's own calls. A question with a secret field is answered on the screen only: the
/// chat never carries the secret and the port never sees it from chat. Cancel is a change, so it asks.
#[test]
fn the_setup_steps_list_open_and_answer_through_the_port_and_a_secret_is_never_taken_in_chat() {
    let m = MemWizard::new();
    m.wait_with(steps());
    let mut p = WizardPanel::new(Box::new(m.clone()));
    assert!(p.runs_tools());
    assert!(p.run_tool("wizard_pending", "{}").unwrap().contains("Set up notes (install)"));
    p.run_tool("wizard_start", "{}").unwrap();
    let said = p.run_tool("wizard_pending", "{}").unwrap();
    assert!(said.contains("Access token (secret, required, typed on the screen)"), "the question is listed with its kinds: {said}");
    let refused = p.run_tool("wizard_answer", r#"{"values":{"name":"Ann","token":"abc"}}"#).unwrap_err();
    assert!(refused.contains("type it on the screen") && !refused.contains("abc"), "{refused}");
    assert!(m.answers().is_empty(), "a secret never reaches the port from chat");
    assert!(p.run_tool("wizard_continue", "{}").unwrap_err().contains("question"), "the question is answered first");
    p.run_tool("wizard_cancel", "{}").unwrap();
    assert_eq!(m.cancelled(), 1);
    let names: Vec<(String, bool)> = p.tool_specs().iter().map(|t| (t.name.clone(), t.ask)).collect();
    assert_eq!(names, [("wizard_pending".to_string(), false), ("wizard_start".to_string(), true), ("wizard_answer".to_string(), true), ("wizard_continue".to_string(), true), ("wizard_cancel".to_string(), true)]);
}

/// F-SDK-2900 (test first): a question without secrets is answered in chat (a missing required field is named), the steps that check or move data run after
/// the yes, and the summary finishes the setup; each step is read back in words.
#[test]
fn a_question_without_secrets_is_answered_in_chat_and_the_steps_run_then_finish() {
    let m = MemWizard::new();
    m.wait_with(vec![
        WizStep::Form { app: "notes".into(), title: "Account".into(), fields: vec![field("name", "Name", "text", true), field("plan", "Plan", "choice", false), field("sync", "Sync", "toggle", false)] },
        WizStep::Working { app: "notes".into(), steps: vec!["Check the name".into()] },
        WizStep::Summary { app: "notes".into(), title: "Ready".into(), text: "Notes is set up.".into() },
    ]);
    let mut p = WizardPanel::new(Box::new(m.clone()));
    p.run_tool("wizard_start", "{}").unwrap();
    assert!(p.run_tool("wizard_answer", r#"{"values":{"plan":"b"}}"#).unwrap_err().contains("Name"), "a required field is named");
    assert!(m.answers().is_empty());
    p.run_tool("wizard_answer", r#"{"values":{"name":"Ann","plan":"b","sync":"true"}}"#).unwrap();
    let answers = m.answers();
    assert_eq!(answers.len(), 1);
    assert!(answers[0].contains(&("name".to_string(), WizValue::Text("Ann".into()))) && answers[0].contains(&("sync".to_string(), WizValue::Bool(true))), "{answers:?}");
    let said = p.run_tool("wizard_continue", "{}").unwrap();
    assert!(said.contains("Check the name"), "the steps are said before they run: {said}");
    m.finish_run(Ok(()));
    let said = p.run_tool("wizard_pending", "{}").unwrap();
    assert!(said.contains("Notes is set up."), "the reading picks up the answer of the run: {said}");
    p.run_tool("wizard_continue", "{}").unwrap();
    assert_eq!(m.finished(), 1);
}
