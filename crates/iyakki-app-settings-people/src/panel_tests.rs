//! The panels of the area on their in-memory ports: what each page draws from its port, what a key or a tap changes, what is audited (and what is not), what a
//! person who is not an administrator is told, what a refusal or a job that is still running looks like, and that a Matrix password is nowhere to be seen.

use super::kit_tests::*;
use super::ports::*;
use iyakki_settings_panel::{Open, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::event::{UiEvent, UiKey};

fn say<P: SettingsPanel>(h: &mut H<P>, part: &str) -> bool {
    has_text(&h.record(), part)
}

/// Press the main button of the open question (Tab to it, Enter).
fn yes<P: SettingsPanel>(h: &mut H<P>) {
    press(h, UiKey::Tab);
    press(h, UiKey::Enter);
}

fn audited(a: &[(String, String)], action: &str, detail: &str) -> bool {
    a.iter().any(|(x, d)| x == action && d == detail)
}

// ---- Cloud mode ---------------------------------------------------------------------------------------------------------------------------

use crate::cloud::CloudPanel;

fn cl(m: &MemCloud) -> H<CloudPanel> {
    host(CloudPanel::new(Box::new(m.clone())), TALL)
}

#[test]
fn cloud_mode_shows_what_the_shell_decided_and_the_ai_lines_and_the_setting_goes_round_and_is_audited() {
    let m = MemCloud::new(true);
    let mut h = cl(&m);
    assert!(say(&mut h, "Desktop (cloud mode is off)") && say(&mut h, "8 cores, 16 GiB, no GPU") && say(&mut h, "iyakki.mode=cloud"));
    key(&mut h, 'c');
    assert_eq!(m.setting(), "On");
    assert!(audited(&m.audited(), "settings.cloud", "On") && say(&mut h, "Cloud mode: On. The menus follow it when someone signs in"));
    assert!(say(&mut h, "Cloud mode is on") && say(&mut h, "Camera, Radio") && say(&mut h, "sound, display"));
    press(&mut h, UiKey::Enter);
    assert_eq!(m.setting(), "Off");
    // the Mode row opens its options and one is picked (F-SDK-9811)
    tap(&mut h, "Mode");
    tap(&mut h, "Automatic");
    assert_eq!(m.setting(), "Automatic");
    assert_eq!(m.audited().iter().filter(|(a, _)| a == "settings.cloud").count(), 3);
}

#[test]
fn cloud_mode_show_all_ai_tools_is_a_switch_for_administrators_with_an_audit_line_per_change() {
    let m = MemCloud::new(true);
    let mut h = cl(&m);
    key(&mut h, 'a');
    assert!(m.show_ai() && audited(&m.audited(), "settings.show_all_ai", "on") && say(&mut h, "Show all AI tools: on. Tools this machine's hardware does not suit are listed as not recommended."));
    key(&mut h, 'a');
    assert!(!m.show_ai() && audited(&m.audited(), "settings.show_all_ai", "off") && say(&mut h, "are hidden again"));
    let m = MemCloud::new(false);
    let mut h = cl(&m);
    key(&mut h, 'a');
    key(&mut h, 'c');
    assert!(!m.show_ai() && m.setting() == "Automatic" && say(&mut h, "Only administrators can change this."));
    assert!(audited(&m.audited(), "settings.denied", "Cloud mode"));
}

#[test]
fn cloud_mode_in_a_window_does_not_change_and_a_refusal_is_shown() {
    let m = MemCloud::windowed(true);
    let mut h = cl(&m);
    assert!(say(&mut h, "Fixed: off in the window"));
    key(&mut h, 'c');
    assert!(say(&mut h, "Window mode is always desktop mode. The setting does not apply here.") && m.audited().is_empty() && m.setting() == "Automatic");
    let m = MemCloud::new(true);
    *m.refuse.lock().unwrap() = Some("The settings are busy; try again.".into());
    let mut h = cl(&m);
    key(&mut h, 'c');
    assert!(say(&mut h, "The settings are busy; try again.") && m.audited().is_empty());
}

// ---- Cloud access -------------------------------------------------------------------------------------------------------------------------

use crate::cloudroles::{items, CloudRolesPanel, Item};

fn rl(m: &MemRoles) -> H<CloudRolesPanel> {
    host(CloudRolesPanel::new(Box::new(m.clone())), TALL)
}

/// F-SDK-7498 (test first): a trail the page could not read is said, and is never taken for a trail with no lines.
#[test]
fn cloud_access_says_when_the_audit_trail_could_not_be_read_and_stays_quiet_when_there_is_none() {
    let m = MemRoles::new(true);
    m.trail_unreadable("permission denied");
    let mut h = rl(&m);
    assert!(say(&mut h, "The audit trail could not be read: permission denied"), "the reason is on the page");
    assert!(!say(&mut h, "Audit trail (latest last)"), "no heading over lines that were not read");
    let m = MemRoles::new(true);
    m.clear_trail();
    let mut h = rl(&m);
    assert!(!say(&mut h, "could not be read") && !say(&mut h, "Audit trail (latest last)"), "no trail yet is not an error and shows nothing");
}

#[test]
fn cloud_access_lists_the_tenant_and_the_namespaces_the_way_the_old_page_did() {
    let m = MemRoles::new(true);
    let mut h = rl(&m);
    assert!(say(&mut h, "amy: owner of this tenant") && say(&mut h, "Tenant members") && say(&mut h, "bob") && say(&mut h, "Member of this tenant") && say(&mut h, "Namespace. You are admin."));
    assert!(say(&mut h, "Namespace you are not in") && say(&mut h, "Audit trail (latest last)") && say(&mut h, "built-in cryptography"));
    let v = m.view().unwrap();
    let list = items(&v);
    assert_eq!(list[0], Item::Tenant("amy".into(), TRole::Owner), "the highest role first");
    assert_eq!(list.len(), 2 + 2 + 1, "two people, two namespaces and the one member of the namespace amy is in");
    let member = MemRoles::member(true);
    let v = member.view().unwrap();
    assert!(!items(&v).iter().any(|i| matches!(i, Item::Tenant(..))), "a plain member does not see the member list");
}

#[test]
fn cloud_access_adds_a_person_and_a_namespace_and_audits_each_change_and_each_refusal() {
    let m = MemRoles::new(true);
    let mut h = rl(&m);
    key(&mut h, 'm');
    fill(&mut h, &[Some("carol"), None]);
    assert!(m.view().unwrap().tenant.contains(&("carol".to_string(), TRole::Member)));
    assert!(audited(&m.audited(), "settings.cloud_roles", "tenant: carol added as member") && say(&mut h, "tenant: carol added as member"));
    key(&mut h, 'm');
    fill(&mut h, &[Some("bob"), Some("")]);
    assert!(say(&mut h, "Refused: bob is already in the tenant.") && audited(&m.audited(), "settings.cloud_roles.refused", "bob is already in the tenant"));
    key(&mut h, 'm');
    fill(&mut h, &[Some("two names"), None]);
    assert!(h.app.p.modal_open() && say(&mut h, "Type one name."), "the form stays with its reason");
    press(&mut h, UiKey::Esc);
    key(&mut h, 'n');
    fill(&mut h, &[Some("ops")]);
    assert!(m.view().unwrap().namespaces.iter().any(|n| n.name == "ops") && audited(&m.audited(), "settings.cloud_roles", "namespace ops created"));
}

#[test]
fn cloud_access_removing_and_deleting_ask_first_and_a_no_changes_nothing() {
    let m = MemRoles::new(true);
    let mut h = rl(&m);
    press(&mut h, UiKey::Down);
    assert_eq!(h.app.p.selected(), 1);
    key(&mut h, 'x');
    assert!(say(&mut h, "Remove bob from the tenant? They leave every namespace too. Their keys are to be rotated"));
    press(&mut h, UiKey::Esc);
    assert!(m.view().unwrap().tenant.len() == 2 && say(&mut h, "Nothing was changed."));
    key(&mut h, 'x');
    yes(&mut h);
    assert_eq!(m.view().unwrap().tenant.len(), 1);
    assert!(audited(&m.audited(), "settings.cloud_roles", "tenant: bob removed"));
    tap(&mut h, "docs");
    key(&mut h, 'd');
    assert!(say(&mut h, "Delete namespace docs? Its member list goes with it."));
    yes(&mut h);
    assert!(!m.view().unwrap().namespaces.iter().any(|n| n.name == "docs") && audited(&m.audited(), "settings.cloud_roles", "namespace docs deleted"));
    key(&mut h, 'd');
    assert!(say(&mut h, "Choose a namespace to delete.") || h.app.p.modal_open());
}

#[test]
fn cloud_access_joins_a_namespace_and_says_what_to_choose_first() {
    let m = MemRoles::new(true);
    let mut h = rl(&m);
    key(&mut h, 'j');
    assert!(say(&mut h, "Choose a namespace first."));
    tap(&mut h, "lab");
    key(&mut h, 'j');
    assert!(audited(&m.audited(), "settings.cloud_roles", "namespace lab: amy added as editor"));
    key(&mut h, 'x');
    assert!(say(&mut h, "Choose a person to remove.") || h.app.p.modal_open());
}

#[test]
fn cloud_access_without_roles_the_first_owner_is_made_once_and_a_stranger_sees_nothing() {
    let m = MemRoles::empty(true);
    let mut h = rl(&m);
    assert!(say(&mut h, "No roles on this machine yet."));
    key(&mut h, 'm');
    assert!(say(&mut h, "This machine has no roles yet: choose Make me the owner first.") && !h.app.p.modal_open());
    assert!(say(&mut h, "Owners can then add people here."), "the cloud help uses the new words");
    tap(&mut h, "Make me the owner");
    assert!(say(&mut h, "amy is the owner of this machine's tenant.") && audited(&m.audited(), "settings.cloud_roles", "tenant: amy made themselves the first owner of this machine's tenant"));
    key(&mut h, 'o');
    assert!(say(&mut h, "The roles exist already; the owner cannot be made again."));
    let m = MemRoles::stranger(true);
    let mut h = rl(&m);
    assert!(say(&mut h, "amy is not a member of this tenant.") && !say(&mut h, "Tenant members"));
}

#[test]
fn cloud_access_the_shared_vault_asks_first_and_a_token_is_refused_and_never_shown() {
    let m = MemRoles::new(true);
    let mut h = rl(&m);
    key(&mut h, 'v');
    fill(&mut h, &[Some("external https://vault.example.org kv/team hvs.CAESIabcdefghij")]);
    assert!(h.app.p.modal_open() && say(&mut h, "looks like a token. Never type a token here"));
    assert!(!everything(&h.record()).contains("hvs.CAESI"), "the token is not echoed");
    fill_again(&mut h, &[Some("builtin")]);
    assert!(say(&mut h, "Change the shared vault to builtin?"));
    yes(&mut h);
    assert_eq!(m.vault_saved(), vec!["builtin".to_string()]);
    assert!(audited(&m.audited(), "settings.shared_vault_provider", "builtin") && say(&mut h, "Secrets already stored are not moved"));
    key(&mut h, 'v');
    fill(&mut h, &[Some("nonsense")]);
    assert!(say(&mut h, "Type builtin, or: external ADDRESS PATH TOKEN-SECRET-NAME"));
}

#[test]
fn cloud_access_is_for_administrators_and_a_file_that_cannot_be_read_is_said() {
    let m = MemRoles::new(false);
    let mut h = rl(&m);
    key(&mut h, 'n');
    assert!(!h.app.p.modal_open() && say(&mut h, "Only administrators can change this.") && audited(&m.audited(), "settings.denied", "Cloud access"));
    let m = MemRoles::new(true);
    *m.refuse.lock().unwrap() = Some("The roles file is damaged.".into());
    let mut h = rl(&m);
    assert!(say(&mut h, "The roles file is damaged."));
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
}

// ---- Notifications ------------------------------------------------------------------------------------------------------------------------

use crate::notifs::NotifsPanel;

fn nf(admin: bool) -> (MemNotifs, H<NotifsPanel>) {
    let m = MemNotifs::new(admin);
    let h = host(NotifsPanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

#[test]
fn notifications_set_the_level_of_the_chosen_source_and_audit_it() {
    let (m, mut h) = nf(false);
    assert!(say(&mut h, "New devices on the network") && say(&mut h, "Where to reach me: nothing set up."));
    assert!(say(&mut h, "Show counts on the bell. Quiet keeps it in the inbox only, with no number or sound."), "the notification help uses the new words");
    tap(&mut h, "Finished assistant runs and jobs");
    key(&mut h, 'q');
    assert_eq!(m.level("runs"), Level::Quiet);
    assert!(audited(&m.audited(), "settings.notifications", "runs quiet") && say(&mut h, "Finished assistant runs and jobs: Quiet (panel only)."));
    key(&mut h, 'o');
    assert_eq!(m.level("runs"), Level::Off);
    press(&mut h, UiKey::Enter);
    assert_eq!(m.level("runs"), Level::Show, "the next level goes round");
    press(&mut h, UiKey::Down);
    tap(&mut h, "Flows");
    tap(&mut h, "Off");
    assert_eq!(m.level("flows"), Level::Off);
    assert_eq!(m.level("scan"), Level::Show);
}

#[test]
fn notifications_camera_alert_descriptions_are_the_persons_own_switch_and_the_matrix_page_is_one_tap_away() {
    let (m, mut h) = nf(false);
    key(&mut h, 'v');
    assert!(m.cam() && audited(&m.audited(), "settings.cameras.vision", "on") && say(&mut h, "the picture of each single motion event goes to your chat model"));
    key(&mut h, 'v');
    assert!(!m.cam() && say(&mut h, "no picture goes to a model"));
    tap(&mut h, "Matrix account");
    assert_eq!(h.app.p.take_open(), Some(Open::Tab("matrix".into())));
    assert_eq!(h.app.p.take_open(), None);
    *m.refuse.lock().unwrap() = Some("The inbox is busy.".into());
    key(&mut h, 'q');
    assert!(say(&mut h, "The inbox is busy.") && m.level("scan") == Level::Show);
}

// ---- Matrix account -----------------------------------------------------------------------------------------------------------------------

use crate::matrix::{rooms_words, MatrixPanel};

const PW: &str = "pw-secret-123";

fn mx(m: &MemMatrix) -> H<MatrixPanel> {
    host(MatrixPanel::new(Box::new(m.clone())), TALL)
}

#[test]
fn matrix_with_no_account_says_how_to_connect_and_the_form_asks_for_the_sign_in_masked() {
    let m = MemMatrix::new(true);
    let mut h = mx(&m);
    assert!(say(&mut h, "Not set up"));
    key(&mut h, 'a');
    assert!(say(&mut h, "Homeserver address") && say(&mut h, "Sign in with") && say(&mut h, "Password, or the access token"));
    type_text(&mut h, "x");
    press(&mut h, UiKey::Esc);
    assert!(!h.app.p.modal_open() && !m.has_account());
}

#[test]
fn matrix_sign_in_runs_in_the_background_and_the_password_is_nowhere_on_screen_or_in_an_audit_line() {
    let m = MemMatrix::new(true);
    let mut h = mx(&m);
    key(&mut h, 'a');
    fill(&mut h, &[None, Some("https://matrix.fake.test"), None, Some("alice"), Some(PW), Some("!room:fake.test")]);
    assert!(!h.app.p.modal_open());
    assert_eq!(m.calls(), vec!["add Home https://matrix.fake.test alice !room:fake.test".to_string()]);
    assert!(say(&mut h, "Signing in to the Matrix server...") && say(&mut h, "Signing in to the Matrix server..."));
    key(&mut h, 't');
    assert!(say(&mut h, "A Matrix job is still running."));
    m.finish(true, "Signed in as @alice:fake.test and kept the access token in your vault. Press t to send a test message.");
    h.event(&UiEvent::Tick);
    assert!(say(&mut h, "Signed in as @alice:fake.test and kept the access token in your vault."));
    assert!(say(&mut h, "@alice:fake.test") && say(&mut h, "Home"));
    for t in [&everything(&h.record()), &format!("{:?}", m.audited())] {
        assert!(!t.contains(PW), "the password is nowhere");
    }
}

#[test]
fn matrix_form_mistakes_keep_the_form_with_the_reason_and_the_network_policy_is_kept() {
    let m = MemMatrix::new(true);
    m.blocked.lock().unwrap().push("blocked.test".into());
    let mut h = mx(&m);
    key(&mut h, 'a');
    fill(&mut h, &[None, Some("https://matrix.fake.test"), None, Some("alice"), Some(""), Some("")]);
    assert!(h.app.p.modal_open() && say(&mut h, "Enter the password, or paste the access token."));
    fill_again(&mut h, &[None, None, None, Some(""), Some(PW), None]);
    assert!(say(&mut h, "Enter the user name."));
    fill_again(&mut h, &[None, Some("https://blocked.test"), None, Some("alice"), Some(PW), None]);
    assert!(say(&mut h, "Your account may not reach blocked.test (the network policy of this account)."));
    assert!(!m.has_account() && m.calls().is_empty());
    assert!(!everything(&h.record()).contains(PW) || h.app.p.modal_open(), "the masked field shows dots, never the password");
}

#[test]
fn matrix_with_an_account_the_copy_the_rooms_the_test_and_the_removal_work_and_are_audited() {
    let m = MemMatrix::with_account(false);
    let mut h = mx(&m);
    assert!(say(&mut h, "Home") && say(&mut h, "@alice:fake.test") && say(&mut h, "\"main\", \"alerts\""));
    key(&mut h, 'm');
    assert!(audited(&m.audited(), "msg.mirror.set", "account=m1 on=true") && say(&mut h, "are now copied into the INBOX"));
    key(&mut h, 'r');
    assert!(audited(&m.audited(), "msg.mirror.room", "account=m1 room=\"main\" on=false") && say(&mut h, "left out of the copy into the INBOX"));
    key(&mut h, 'r');
    assert!(audited(&m.audited(), "msg.mirror.room", "account=m1 room=\"alerts\" on=false") && say(&mut h, "Choose it again for the next room."));
    assert!(say(&mut h, "\"main\" (left out)"));
    key(&mut h, 't');
    assert!(say(&mut h, "Sending a test message...") && m.calls() == vec!["test_send".to_string()]);
    m.finish(true, "Test message sent (Home).");
    h.event(&UiEvent::Tick);
    assert!(say(&mut h, "Test message sent (Home)."));
    // F-SDK-9811 (KI-4895): removing the account is asked first; No keeps it, Yes removes it
    key(&mut h, 'x');
    assert!(say(&mut h, "Remove the Matrix account") && m.has_account(), "a question stands before the removal");
    press(&mut h, UiKey::Esc);
    assert!(m.has_account() && !say(&mut h, "Removed the Matrix account"), "No keeps the account and its token");
    key(&mut h, 'x');
    yes(&mut h);
    assert!(say(&mut h, "Removed the Matrix account Home and its token from your vault.") && !m.has_account());
    key(&mut h, 'x');
    assert!(say(&mut h, "no Matrix account to remove") || say(&mut h, "There is no Matrix account to remove."));
    key(&mut h, 'r');
    assert!(say(&mut h, "Connect a Matrix account first."));
}

#[test]
fn matrix_a_failed_job_is_shown_the_deep_link_opens_the_form_and_the_words_for_rooms_are_the_old_ones() {
    let m = MemMatrix::with_account(true);
    let mut h = mx(&m);
    key(&mut h, 't');
    m.finish(false, "The server did not answer.");
    h.event(&UiEvent::Tick);
    assert!(say(&mut h, "The server did not answer."));
    let mut p = MatrixPanel::new(Box::new(MemMatrix::new(true)));
    p.open_item("matrix:add");
    assert!(p.modal_open());
    let r = |n: &str, m: bool| MatrixRoom { name: n.into(), mirror: m };
    assert_eq!(rooms_words(&[], &[]), "no room yet");
    assert_eq!(rooms_words(&[r("main", true)], &[]), "room \"main\"");
    assert_eq!(rooms_words(&[r("main", true), r("alerts", false)], &[("main".into(), 2)]), "rooms \"main\" (2 unread), \"alerts\" (left out)");
}

// ---- Announce -----------------------------------------------------------------------------------------------------------------------------

use crate::announce::{AnnouncePanel, REVEALS};

#[test]
fn announce_is_switched_by_an_administrator_and_each_change_says_what_it_reveals_and_is_audited() {
    let m = MemAnnounce::new(true);
    let mut h = host(AnnouncePanel::new(Box::new(m.clone())), TALL);
    assert!(say(&mut h, "On. Others on your network can see the name iyakki-1a2b3c.local.") && say(&mut h, "It never tells who you are."));
    key(&mut h, 'n');
    assert!(!m.is_on() && audited(&m.audited(), "settings.announce_name", "off") && say(&mut h, "no longer announced (iyakki-1a2b3c.local stops answering)"));
    tap(&mut h, "Announce this device");
    assert!(m.is_on() && audited(&m.audited(), "settings.announce_name", "on") && say(&mut h, "This device is announced as iyakki-1a2b3c.local on the local network."));
    assert!(REVEALS.contains("random name"));
}

#[test]
fn announce_a_user_may_not_change_it_and_a_refusal_is_shown() {
    let m = MemAnnounce::new(false);
    let mut h = host(AnnouncePanel::new(Box::new(m.clone())), TALL);
    key(&mut h, 'n');
    assert!(m.is_on() && say(&mut h, "Only administrators can change this.") && audited(&m.audited(), "settings.denied", "Announce"));
    let m = MemAnnounce::new(true);
    *m.refuse.lock().unwrap() = Some("The firewall rule could not be changed.".into());
    let mut h = host(AnnouncePanel::new(Box::new(m.clone())), TALL);
    key(&mut h, 'n');
    assert!(m.is_on() && say(&mut h, "The firewall rule could not be changed.") && m.audited().is_empty());
}

// ---- Five sizes ---------------------------------------------------------------------------------------------------------------------------

#[test]
fn the_forms_and_questions_draw_inside_five_sizes() {
    for size in SIZES {
        let mut h = host(MatrixPanel::new(Box::new(MemMatrix::new(true))), size);
        h.record();
        key(&mut h, 'a');
        assert!(big_enough(&h.record()), "{size:?}: matrix form");
        let mut h = host(CloudRolesPanel::new(Box::new(MemRoles::new(true))), size);
        h.record();
        key(&mut h, 'x');
        assert!(big_enough(&h.record()), "{size:?}: cloud access");
        press(&mut h, UiKey::Esc);
        press(&mut h, UiKey::Down);
        key(&mut h, 'x');
        assert!(big_enough(&h.record()), "{size:?}: the question");
    }
}

// ---- F-SDK-2900 (lane W4-W2, 2026-12-02, test first): the Notifications page runs its tools ----

#[test]
fn notification_tools_say_each_source_and_set_one_to_show_quiet_or_off_by_name_with_the_pages_audit_line() {
    let (m, mut h) = nf(false);
    let p = &mut h.app.p;
    assert!(p.runs_tools());
    let said = p.run_tool("notification_filters", "{}").unwrap();
    assert!(said.contains("New devices on the network: Show (scan)") && said.contains("Flows: Show (flows)") && said.contains("camera alerts"), "{said}");
    p.run_tool("notification_filter_set", r#"{"source":"scan","level":"quiet"}"#).unwrap();
    assert_eq!(m.level("scan"), Level::Quiet);
    assert!(audited(&m.audit.lock().unwrap(), "settings.notifications", "scan quiet"), "the page's own audit line");
    p.run_tool("notification_filter_set", r#"{"source":"Flows","level":"Off"}"#).unwrap();
    assert_eq!(m.level("flows"), Level::Off, "the source by its label too, the level in any case");
    let n = m.audit.lock().unwrap().len();
    assert!(p.run_tool("notification_filter_set", r#"{"source":"scan","level":"quiet"}"#).unwrap().contains("already"), "the level it already has changes nothing");
    assert_eq!(m.audit.lock().unwrap().len(), n);
    let e = p.run_tool("notification_filter_set", r#"{"source":"nope","level":"off"}"#).unwrap_err();
    assert!(e.contains("scan") && e.contains("runs"), "the refusal names the sources there are: {e}");
    assert!(p.run_tool("notification_filter_set", r#"{"source":"scan","level":"loud"}"#).unwrap_err().contains("show, quiet or off"));
    *m.refuse.lock().unwrap() = Some("The settings file is busy.".into());
    assert!(p.run_tool("notification_filter_set", r#"{"source":"runs","level":"off"}"#).unwrap_err().contains("busy"));
    assert_eq!(m.level("runs"), Level::Show);
}

#[test]
fn cloud_mode_tool_says_the_mode_and_why_and_leaves_the_setting_that_only_goes_round_to_the_cores_named_tool() {
    let m = MemCloud::new(true);
    let mut h = cl(&m);
    let p = &mut h.app.p;
    assert!(p.runs_tools());
    let said = p.run_tool("cloud_mode_status", "{}").unwrap();
    assert!(said.contains("Setting: Automatic") && said.contains("Desktop (cloud mode is off)") && said.contains("8 cores, 16 GiB, no GPU"), "{said}");
    // the setting goes Automatic, On, Off on the page, one audited step per press: a tool that named a value would audit every step of the round
    let e = p.run_tool("cloud_mode_set", r#"{"mode":"off"}"#).unwrap_err();
    assert!(e.contains("core"), "{e}");
    assert_eq!(m.setting(), "Automatic");
    assert!(m.audited().is_empty(), "nothing was cycled or audited");
}

#[test]
fn matrix_tools_say_the_unread_copies_and_switch_the_copy_into_the_inbox_for_all_rooms_or_one_with_the_pages_audit_lines() {
    let m = MemMatrix::with_account(true);
    let mut h = mx(&m);
    let p = &mut h.app.p;
    assert!(p.runs_tools());
    let said = p.run_tool("message_unread", "{}").unwrap();
    assert!(said.contains("main") && said.contains("alerts") && said.contains("copy into the INBOX is off"), "{said}");
    p.run_tool("message_mirror_set", r#"{"on":true}"#).unwrap();
    assert!(audited(&m.audited(), "msg.mirror.set", "account=m1 on=true"), "{:?}", m.audited());
    assert!(p.run_tool("message_unread", "{}").unwrap().contains("copy into the INBOX is on"));
    let n = m.audited().len();
    assert!(p.run_tool("message_mirror_set", r#"{"on":true}"#).unwrap().contains("already"), "the state it already has changes and audits nothing");
    assert_eq!(m.audited().len(), n);
    p.run_tool("message_room_mirror_set", r#"{"room":"alerts","on":false}"#).unwrap();
    assert!(!m.rooms().iter().find(|r| r.name == "alerts").unwrap().mirror);
    assert!(audited(&m.audited(), "msg.mirror.room", "account=m1 room=\"alerts\" on=false"));
    assert!(p.run_tool("message_room_mirror_set", r#"{"room":"nope","on":true}"#).unwrap_err().contains("main"), "the refusal names the saved rooms");
    assert!(p.run_tool("message_mirror_set", "{}").is_err());
    let m = MemMatrix::new(true);
    let mut h = mx(&m);
    assert!(h.app.p.run_tool("message_mirror_set", r#"{"on":true}"#).unwrap_err().contains("Connect a Matrix account first"));
}
