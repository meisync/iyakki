//! The conformance harness, the real side in the shell (owner plan "test to beta", lever 2): the contract bodies of `iyakki_ui_sdk::conformance` (and the calendar's own in
//! `iyakki_app_calendar::conformance`), the very ones the in-memory ports pass, run here against the REAL ports over the test services: the app's kept text in the core's
//! app data (`AppStorage`), the person's tasks in the real inbox store (`CoreInboxPort`) and the calendar facet over the file-backed calendar store (`core_calendar_port`).
//! Everything lives in a temporary folder of its own; no machine file of a person is read. A red run here that is green on the fake is a difference between the fake and
//! the real thing: it is fixed on the side that is wrong or recorded as a known issue. To remove: delete this file and its `mod` line.

use std::sync::Arc;

use super::tests::{cx_with_admin_store, services_in, temp_dir, Offline};
use super::{AppCx, calendar_sdk::core_calendar_port, inbox_sdk::CoreInboxPort, sdk_apps::AppStorage};

/// A context over a fresh temporary folder, with the services logged in so the stores of the person exist (as the calendar tests do).
pub(super) fn cx(tag: &str) -> AppCx {
    let mut cx = cx_with_admin_store(tag);
    let d = temp_dir(&format!("{tag}-svc"));
    cx.services = services_in(&d, Arc::new(Offline));
    cx.services.on_login("root", "rootpass12", true);
    cx
}

/// The app's kept text, in the core's app data of the person, under the app's own id.
#[test]
fn the_storage_contract_holds_for_the_real_app_data() {
    let cx = cx("conform-storage");
    let mut p = AppStorage::new(cx.core.clone(), &cx.session.user, "conformance");
    iyakki_ui_sdk::conformance::storage_contract(&mut p);
}

/// The tasks of the person, in the real inbox store.
#[test]
fn the_inbox_tasks_contract_holds_for_the_real_inbox_store() {
    let cx = cx("conform-inbox");
    let mut p = CoreInboxPort::new(&cx);
    iyakki_ui_sdk::conformance::inbox_tasks_contract(&mut p);
}

/// Events and alarms, in the real calendar store through the core's calendar facet.
#[test]
fn the_calendar_contract_holds_for_the_real_calendar_store() {
    let cx = cx("conform-calendar");
    let mut p = core_calendar_port(cx.calendar(), cx.audit.clone(), &cx.session.user);
    iyakki_app_calendar::conformance::calendar_contract(&mut p);
}

/// The runs of the person, in the real run store (a record with its hash chain), and the real job engine's list.
#[test]
fn the_runlog_contract_holds_for_the_real_run_store() {
    use iyakki_shared::agent::RunEvent;
    use iyakki_shared::runs::RunLog as CoreLog;
    let cx = cx("conform-runlog");
    let user = cx.session.user.clone();
    let store = cx.runs();
    let mut p = super::runlog_sdk::CoreRunLogPort::new(&cx);
    iyakki_ui_sdk::conformance::runlog_contract(&mut p, &mut |_, id, started, prompt| {
        let log = CoreLog { id: id.into(), session: None, task_id: None, row: None, agent: None, origin: None, user: user.clone(), started, prompt: prompt.into(), status: "completed".into(), events: vec![RunEvent::Final { text: "done".into() }] };
        store.save(&log).unwrap();
    });
}

/// The notes, levels, approvals and secret requests of the person, in the real inbox store (notes are written to the store from outside the port, as a producer does).
#[test]
fn the_inbox_notes_contract_holds_for_the_real_inbox_store() {
    let cx = cx("conform-inbox-notes");
    let user = cx.session.user.clone();
    let store = cx.inbox();
    let mut p = CoreInboxPort::new(&cx);
    iyakki_ui_sdk::conformance::inbox_notes_contract(&mut p, &mut |_, kind, title, source, age| {
        store.add(&user, kind, title, "", source, None, iyakki_clock::now_unix() - age).unwrap();
    });
}

/// The earlier conversations of the person, in the real run store (with the folder and tags the store keeps next to a run), through the Chat desk.
#[test]
fn the_chat_desk_contract_holds_for_the_real_run_store() {
    use iyakki_shared::agent::RunEvent;
    use iyakki_shared::runs::RunLog as CoreLog;
    let cx = cx("conform-chat-desk");
    let user = cx.session.user.clone();
    let store = cx.runs();
    let mut p = super::chat_sdk::CoreChatDeskPort::new(&cx);
    iyakki_ui_sdk::conformance::chat_desk_contract(&mut p, &mut |_, id, started, prompt, answer| {
        let log = CoreLog { id: id.into(), session: None, task_id: None, row: None, agent: None, origin: None, user: user.clone(), started, prompt: prompt.into(), status: "completed".into(), events: vec![RunEvent::Final { text: answer.into() }] };
        store.save(&log).unwrap();
    });
}

/// The Desktop widgets page over the real port: the person's switches, yes and watch list in their `desktop-widgets.json` (in the temporary data folder) and their own vault.
/// The key steps run only when the person's vault is open; this run says which way it went.
#[test]
fn the_widgets_contract_holds_for_the_real_widgets_port() {
    let cx = cx("conform-widgets");
    let env = cx.settings_env();
    let mut p = super::settings_adapters::look::RealWidgets::new(&env);
    let key_steps_ran = iyakki_app_settings_look::conformance::widgets_contract(&mut p);
    eprintln!("widgets contract: the key steps (store, show, forget) ran = {key_steps_ran}");
    assert!(key_steps_ran, "the vault of the test person is open, so the key steps must run for the Test number to cover them");
}

/// The Time page over the real port: the person's time settings (zone, clock face, network time and server) kept by the shell over the temporary data folder. The sync with a
/// time server and the zone lookup need the network and are not part of the contract.
#[test]
fn the_time_contract_holds_for_the_real_time_port() {
    let cx = cx("conform-time");
    let env = cx.settings_env();
    let mut p = super::settings_adapters::system::ports(&env).0;
    iyakki_app_settings_system::conformance::time_contract(&mut *p);
}

/// The notification levels of the person (kept in the inbox store) and the camera-alert switch, over the real port.
#[test]
fn the_notifications_contract_holds_for_the_real_notifications_port() {
    let cx = cx("conform-notifs");
    let env = cx.settings_env();
    let mut p = super::settings_adapters::people::ports(&env).2;
    iyakki_app_settings_people::conformance::notifs_contract(&mut *p);
}

/// The person's own vault on the Vault page, over the real port and the shell's vault. The secret steps run only when the person's vault is open; this run says which way it went.
#[test]
fn the_vault_contract_holds_for_the_real_vault_port() {
    let cx = cx("conform-vault");
    let env = cx.settings_env();
    let mut p = super::settings_adapters::account::ports(&env).1;
    let ran = iyakki_app_settings_account::conformance::vault_contract(&mut *p);
    eprintln!("vault contract: the secret steps ran = {ran}");
    assert!(ran, "the vault of the test person is open, so the secret steps must run for the Test number to cover them");
}
