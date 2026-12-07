//! F-SDK-3022, F-SDK-3023, F-SDK-3024, F-SDK-3025 (added 2026-12-02, lane A2): the account settings page, a webhook made or renewed with its secret shown once, the
//! step updates page, the failure card of a run with the offer to fix it, and the pictures and QA report pages, all over the in-memory port. To remove a feature:
//! delete its tests here, its `Kind` in manage.rs and the code marked with its row number. Written first and seen to fail before the code existed (TDD-RULE.md).

use std::sync::Arc;

use iyakki_ui_sdk::assistant::{SharedAssistant, Turn};
use iyakki_ui_sdk::canvas::{Image, ImageFormat};
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::flows::{FixCard, MemFlows, NodeUpdate, SettingKind, SettingRow, StepPicture};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::look::Look;

use super::slice_tests::{calls_of, has_control, has_text, host, key, press, tap, tap_last};
use super::{FlowsApp, ID};

/// Nothing the app draws or names holds this text.
fn nowhere(h: &mut Host<FlowsApp>, secret: &str) {
    let l = h.record();
    assert!(!l.texts().iter().any(|t| t.contains(secret)), "drawn: {:?}", l.texts());
    assert!(!l.a11y().iter().any(|n| format!("{n:?}").contains(secret)), "named");
}

/// The text of the whole screen in one line: a dialog's sentence wraps over several drawn lines, so a phrase is looked for in the joined text.
fn about(l: &iyakki_ui_sdk::list::DisplayList, part: &str) -> bool {
    l.texts().join(" ").contains(part)
}

fn rows() -> Vec<SettingRow> {
    let r = |id: &str, group: &str, label: &str, value: &str, kind| SettingRow { id: id.into(), group: group.into(), label: label.into(), value: value.into(), hint: format!("hint of {id}"), kind };
    vec![
        r("assist_on", "Assist", "Assist for every flow", "on", SettingKind::Toggle),
        r("assist_cap", "Assist", "Automatic publishes per day", "3 a day", SettingKind::Step),
        r("quiet_on", "Messages", "Quiet hours for outside messages", "off", SettingKind::Toggle),
    ]
}

// ---------------------------------------------------------------- F-SDK-3022

#[test]
fn the_settings_page_lists_the_account_settings_and_a_switch_or_a_step_changes_one_at_once_with_the_port_audited() {
    let mem = MemFlows::demo();
    mem.set_settings(rows());
    let mut h = host(&mem, 1280, 720);
    assert!(has_control(&h.record(), "Settings"));
    tap(&mut h, "Settings");
    assert_eq!(h.app.page_kind(), Some("settings"));
    let l = h.record();
    for t in ["Assist for every flow · on", "Automatic publishes per day · 3 a day", "Quiet hours for outside messages · off", "hint of assist_on"] {
        assert!(has_text(&l, t), "{t}: {:?}", l.texts());
    }
    // the first row is a switch: one tap on its button turns it off
    tap(&mut h, "Switch off");
    assert_eq!(calls_of(&mem, "change_setting"), vec!["assist_on down".to_string()]);
    assert!(has_text(&h.record(), "Assist for every flow · off"), "{:?}", h.record().texts());
    // a step row: Right raises, Left lowers
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Right);
    assert!(has_text(&h.record(), "Automatic publishes per day · 4 a day"), "{:?}", h.record().texts());
    press(&mut h, UiKey::Left);
    press(&mut h, UiKey::Left);
    assert!(has_text(&h.record(), "Automatic publishes per day · 2 a day"));
    assert_eq!(calls_of(&mem, "change_setting").last().unwrap(), "assist_cap down");
    assert!(mem.audit().iter().any(|a| a.0 == "flows.tile.setting" && a.1 == "assist_on down"), "{:?}", mem.audit());
    // a refusal is a sentence on the page
    mem.fail_next("The setting could not be saved.");
    press(&mut h, UiKey::Right);
    assert_eq!(h.app.page_error(), "The setting could not be saved.");
    press(&mut h, UiKey::Esc);
    assert!(h.app.page_kind().is_none());
}

#[test]
fn a_port_with_no_settings_says_so_on_the_page() {
    let mem = MemFlows::demo();
    let mut h = host(&mem, 1280, 720);
    tap(&mut h, "Settings");
    assert!(has_text(&h.record(), "There are no settings here."), "{:?}", h.record().texts());
}

#[test]
fn a_new_webhook_asks_first_then_shows_its_secret_once_and_never_again_anywhere() {
    let mem = MemFlows::demo();
    let mut h = host(&mem, 1280, 720);
    tap(&mut h, "Webhooks");
    assert!(has_control(&h.record(), "New webhook"));
    tap(&mut h, "New webhook");
    assert!(h.app.asking() && has_text(&h.record(), "Morning report"), "{:?}", h.record().texts());
    assert!(calls_of(&mem, "create_hook").is_empty(), "nothing is made before the yes");
    tap_last(&mut h, "Make the webhook");
    assert_eq!(calls_of(&mem, "create_hook"), vec!["f1".to_string()]);
    let secret = mem.last_secret();
    assert!(!secret.is_empty());
    let l = h.record();
    assert!(has_text(&l, &secret) && has_text(&l, "shown once"), "{:?}", l.texts());
    // the secret is drawn, but it is no control's name and no line of the audit or the call record
    assert!(!l.a11y().iter().any(|n| format!("{n:?}").contains(&secret)));
    for (a, b) in mem.audit().into_iter().chain(mem.calls()) {
        assert!(!a.contains(&secret) && !b.contains(&secret), "{a} {b}");
    }
    tap(&mut h, "I have kept it");
    nowhere(&mut h, &secret);
    assert!(has_text(&h.record(), "Morning report · "), "the new hook is in the list: {:?}", h.record().texts());
    // leaving with the secret on screen drops it too
    tap(&mut h, "New webhook");
    tap_last(&mut h, "Make the webhook");
    let second = mem.last_secret();
    assert_ne!(second, secret);
    assert!(has_text(&h.record(), &second));
    press(&mut h, UiKey::Esc);
    tap(&mut h, "Webhooks");
    nowhere(&mut h, &second);
}

#[test]
fn a_new_secret_for_a_webhook_asks_and_says_the_old_address_stops_working() {
    let mem = MemFlows::demo();
    let mut h = host(&mem, 1280, 720);
    tap(&mut h, "Webhooks");
    tap(&mut h, "New secret");
    assert!(h.app.asking() && about(&h.record(), "old address stops working"), "{:?}", h.record().texts());
    tap_last(&mut h, "Make a new secret");
    assert_eq!(calls_of(&mem, "regenerate_hook"), vec!["h1".to_string()]);
    let secret = mem.last_secret();
    assert!(has_text(&h.record(), &secret));
    tap(&mut h, "I have kept it");
    nowhere(&mut h, &secret);
    // a refusal is a sentence and no secret is shown
    mem.fail_next("The hook service is down.");
    tap(&mut h, "New secret");
    tap_last(&mut h, "Make a new secret");
    assert_eq!(h.app.page_error(), "The hook service is down.");
}

#[test]
fn a_webhook_opens_to_its_lines_without_the_secret_part_of_its_address() {
    let mem = MemFlows::demo();
    let mut h = host(&mem, 1280, 720);
    tap(&mut h, "Webhooks");
    tap(&mut h, "Details");
    assert_eq!(calls_of(&mem, "hook_open"), vec!["h1".to_string()]);
    let l = h.record();
    assert!(has_text(&l, "Address: /hooks/h1/") && has_text(&l, "secret part is not shown"), "{:?}", l.texts());
    assert!(!l.texts().iter().any(|t| t.contains("whsec")), "{:?}", l.texts());
}

// ---------------------------------------------------------------- F-SDK-3023

fn updates() -> Vec<NodeUpdate> {
    vec![
        NodeUpdate { step: "a".into(), title: "Read the calendar".into(), kind: "http".into(), to_version: 2, waiting: 2, going: 1, compatible: true },
        NodeUpdate { step: "c".into(), title: "Send the mail".into(), kind: "notify".into(), to_version: 3, waiting: 0, going: 0, compatible: false },
    ]
}

#[test]
fn the_step_updates_page_lists_each_update_says_what_changes_and_applies_one_after_asking() {
    let mem = MemFlows::demo();
    mem.set_node_updates("f1", updates());
    let mut h = host(&mem, 1280, 720);
    tap(&mut h, "Step updates");
    assert_eq!(h.app.page_kind(), Some("updates"));
    let l = h.record();
    assert!(has_text(&l, "Read the calendar · http to version 2") && has_text(&l, "2 waiting, 1 going"), "{:?}", l.texts());
    assert!(has_text(&l, "Send the mail · notify to version 3") && has_text(&l, "needs your look"), "{:?}", l.texts());
    tap(&mut h, "Apply to this step");
    assert!(h.app.asking() && about(&h.record(), "2 runs that wait and 1 that is going"), "{:?}", h.record().texts());
    assert!(calls_of(&mem, "apply_node_update").is_empty());
    tap_last(&mut h, "Apply the update");
    assert_eq!(calls_of(&mem, "apply_node_update"), vec!["f1 a".to_string()]);
    assert!(h.app.page_notice().contains("Updated Read the calendar"), "{}", h.app.page_notice());
    assert!(!has_text(&h.record(), "Read the calendar · http"), "the applied update leaves the list");
}

#[test]
fn apply_to_all_names_how_many_and_skips_the_update_that_needs_a_look() {
    let mem = MemFlows::demo();
    mem.set_node_updates("f1", updates());
    let mut h = host(&mem, 1280, 720);
    tap(&mut h, "Step updates");
    tap(&mut h, "Apply to all");
    assert!(h.app.asking() && about(&h.record(), "The update of 1 step is applied. 1 step needs your look and is left."), "{:?}", h.record().texts());
    tap_last(&mut h, "Apply the update");
    assert_eq!(calls_of(&mem, "apply_node_update"), vec!["f1 all".to_string()]);
    assert!(has_text(&h.record(), "Send the mail · notify to version 3"), "the one that needs a look stays");
    // the one that needs a look is not applied from here at all
    tap(&mut h, "Apply to this step");
    assert!(h.app.page_error().contains("needs your look"), "{}", h.app.page_error());
    // no updates: say so
    mem.set_node_updates("f1", vec![]);
    press(&mut h, UiKey::Esc);
    tap(&mut h, "Step updates");
    assert!(has_text(&h.record(), "Every step is up to date."));
}

// ---------------------------------------------------------------- F-SDK-3024

fn open_failed_run(h: &mut Host<FlowsApp>) {
    tap(h, "Runs");
    tap(h, "run2 · Morning report");
}

/// The demo account with an assistant beside it (a scripted one, kept by the test).
fn host_with_assistant(mem: &MemFlows, turns: Vec<Turn>) -> (Host<FlowsApp>, std::rc::Rc<std::cell::RefCell<iyakki_ui_sdk::assistant::ScriptedAssistant>>) {
    let (port, script) = SharedAssistant::new(turns);
    let app = FlowsApp::new(Box::new(mem.clone())).with_assistant(Box::new(port));
    (Host::new(app, Look::default(), Arrangement::single(1280, 720), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default())), script)
}

#[test]
fn a_failed_run_shows_a_failure_card_and_the_offer_to_fix_it_asks_first_then_gives_the_assistant_the_failure() {
    let mem = MemFlows::demo();
    let (mut h, script) = host_with_assistant(&mem, vec![Turn::say("The mail server is slow; raise its timeout.")]);
    open_failed_run(&mut h);
    let l = h.record();
    assert!(has_text(&l, "Failed at Ask before sending") && has_text(&l, "the mail server did not answer"), "{:?}", l.texts());
    assert!(has_control(&l, "Ask the assistant to fix it"));
    tap(&mut h, "Ask the assistant to fix it");
    assert!(h.app.asking() && about(&h.record(), "never the values you typed"), "{:?}", h.record().texts());
    assert!(calls_of(&mem, "ask_fix").is_empty());
    tap_last(&mut h, "Ask the assistant");
    assert_eq!(calls_of(&mem, "ask_fix"), vec!["run2".to_string()]);
    assert_eq!(h.app.page_kind(), Some("assistant"), "the assistant page opens on the run's flow");
    for _ in 0..6 {
        h.event(&UiEvent::Tick);
    }
    let told: String = iyakki_ui_sdk::assistant::AssistantPort::history(&mut *script.borrow_mut()).iter().map(|l| l.text.clone()).collect::<Vec<_>>().join("\n");
    assert!(told.contains("the mail server did not answer") && told.contains("Change nothing without asking"), "the failure was the first thing it was told: {told}");
    assert!(has_text(&h.record(), "The mail server is slow; raise its timeout."), "{:?}", h.record().texts());
    // without an assistant the button is not offered, and a run that did not fail has no card
    let mut plain = host(&mem, 1280, 720);
    open_failed_run(&mut plain);
    assert!(!has_control(&plain.record(), "Ask the assistant to fix it"));
    press(&mut plain, UiKey::Esc);
    tap(&mut plain, "run3 · Backup the notes");
    assert!(!has_control(&plain.record(), "Ask the assistant to fix it"));
}

#[test]
fn a_proposed_fix_is_shown_and_approving_changes_the_flow_only_after_asking_while_rejecting_does_not_ask() {
    let mem = MemFlows::demo();
    mem.set_fix_cards("run2", vec![FixCard { id: "c1".into(), step: "b".into(), diagnosis: "the mail server is slow".into(), proposal: "raise the timeout of Ask before sending to 60 s".into() }]);
    let mut h = host(&mem, 1280, 720);
    open_failed_run(&mut h);
    let l = h.record();
    assert!(has_text(&l, "the mail server is slow") && has_text(&l, "raise the timeout of Ask before sending to 60 s"), "{:?}", l.texts());
    tap(&mut h, "Approve the fix");
    assert!(h.app.asking() && about(&h.record(), "changes the flow"), "{:?}", h.record().texts());
    assert!(calls_of(&mem, "decide_fix").is_empty());
    tap_last(&mut h, "Approve the fix");
    assert_eq!(calls_of(&mem, "decide_fix"), vec!["run2 c1 approve".to_string()]);
    assert!(!has_control(&h.record(), "Approve the fix"), "the card is answered and goes");
    mem.set_fix_cards("run2", vec![FixCard { id: "c2".into(), step: "b".into(), diagnosis: "d".into(), proposal: "p".into() }]);
    press(&mut h, UiKey::Char('x')); // an unbound key changes nothing
    tap(&mut h, "Refresh");
    tap(&mut h, "Reject the fix");
    assert_eq!(calls_of(&mem, "decide_fix").last().unwrap(), "run2 c2 reject");
}

#[test]
fn the_assistant_page_beside_the_flow_is_given_the_flows_steps_and_a_reply_shows() {
    let mem = MemFlows::demo();
    let (port, script) = SharedAssistant::new(vec![Turn::say("Add a retry to the mail step.")]);
    let app = FlowsApp::new(Box::new(mem.clone())).with_assistant(Box::new(port));
    let mut h = Host::new(app, Look::default(), Arrangement::single(1280, 720), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    assert!(has_control(&h.record(), "Assistant"));
    tap(&mut h, "Assistant");
    assert_eq!(h.app.page_kind(), Some("assistant"));
    h.event(&UiEvent::Tick);
    h.app.assistant_focus();
    h.event(&UiEvent::Text("make it safer".into()));
    h.event(&UiEvent::Key(UiKey::Enter));
    for _ in 0..6 {
        h.event(&UiEvent::Tick);
    }
    assert!(script.borrow().seen.iter().any(|s| s.contains("Morning report") && s.contains("Read the calendar")), "the model saw the flow: {:?}", script.borrow().seen);
    assert!(has_text(&h.record(), "Add a retry to the mail step."), "{:?}", h.record().texts());
    press(&mut h, UiKey::Esc); // the first Esc takes the input's keys back
    press(&mut h, UiKey::Esc);
    assert!(h.app.page_kind().is_none());
}

#[test]
fn without_an_assistant_port_the_assistant_button_is_not_offered() {
    let mem = MemFlows::demo();
    let mut h = host(&mem, 1280, 720);
    assert!(!has_control(&h.record(), "Assistant"));
}

// ---------------------------------------------------------------- F-SDK-3025

fn picture(label: &str) -> StepPicture {
    StepPicture { label: label.into(), image: Image { format: ImageFormat::Rgba, width: 2, height: 2, seq: 1, data: Arc::new(vec![200; 16]) } }
}

#[test]
fn the_pictures_page_draws_each_picture_of_the_chosen_step_with_its_label_and_says_when_there_are_none() {
    let mem = MemFlows::demo();
    mem.set_pictures("run2", "b", vec![picture("Screenshot of the login page"), picture("Compared with the baseline")]);
    let mut h = host(&mem, 1280, 720);
    open_failed_run(&mut h);
    tap(&mut h, "Ask before sending");
    tap(&mut h, "Pictures");
    assert_eq!(h.app.page_kind(), Some("pictures"));
    assert_eq!(calls_of(&mem, "pictures"), vec!["run2 b".to_string()]);
    let l = h.record();
    assert!(has_text(&l, "Screenshot of the login page") && has_text(&l, "Compared with the baseline"), "{:?}", l.texts());
    let images = l.ops.iter().filter(|o| matches!(o, iyakki_ui_sdk::list::Op::Image(..))).count();
    assert_eq!(images, 2, "each picture is drawn");
    press(&mut h, UiKey::Esc);
    mem.set_pictures("run2", "b", vec![]);
    tap(&mut h, "Pictures");
    assert!(has_text(&h.record(), "This step made no pictures."), "{:?}", h.record().texts());
}

#[test]
fn the_qa_report_page_shows_the_report_lines_and_a_run_without_one_says_why() {
    let mem = MemFlows::demo();
    mem.set_qa_report("run2", vec!["QA report: FAILED · run run2".into(), "[failed] Ask before sending (browser)".into()]);
    let mut h = host(&mem, 1280, 720);
    open_failed_run(&mut h);
    tap(&mut h, "QA report");
    assert_eq!(h.app.page_kind(), Some("report"));
    let l = h.record();
    assert!(has_text(&l, "QA report: FAILED") && has_text(&l, "[failed] Ask before sending (browser)"), "{:?}", l.texts());
    press(&mut h, UiKey::Esc);
    press(&mut h, UiKey::Esc);
    tap(&mut h, "run3 · Backup the notes");
    tap(&mut h, "QA report");
    assert_eq!(h.app.error(), "This run has no QA report.");
}
