//! The Assistant, Host access, Apps access and App events panels on their in-memory ports: what is drawn comes from the port, every change asks where the old page
//! asked and is audited under the old action name, a non-administrator is refused where the old page refused, a refusal of the port is shown and not audited as done,
//! and each page draws at five sizes.

use super::kit_tests::*;
use crate::appaccess::AppAccessPanel;
use crate::appevents::AppEventsPanel;
use crate::assistant::{secs_words, step_down, step_up, AssistantPanel};
use crate::hostaccess::HostAccessPanel;
use crate::ports::*;
use iyakki_settings_panel::SettingsPanel;
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::event::UiKey;
use iyakki_ui_sdk::host::Host;

fn yes<P: SettingsPanel>(h: &mut Host<PanelApp<P>>, danger: bool) {
    if danger {
        press(h, UiKey::Right);
    }
    press(h, UiKey::Enter);
}

fn down<P: SettingsPanel>(h: &mut Host<PanelApp<P>>, n: usize) {
    for _ in 0..n {
        press(h, UiKey::Down);
    }
}

// ---- Assistant ----------------------------------------------------------------------------------------------------------------------------

fn asst(admin: bool) -> (MemAssistant, Host<PanelApp<AssistantPanel>>) {
    let m = MemAssistant::new(admin);
    let h = host(AssistantPanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

fn asst_said(h: &Host<PanelApp<AssistantPanel>>) -> (bool, String) {
    h.app.p.status().cloned().expect("a status line")
}

#[test]
fn the_assistant_page_names_its_deep_links_and_its_chat_tools() {
    let p = AssistantPanel::new(Box::new(MemAssistant::new(true)));
    assert_eq!((p.id(), p.port(), p.title().as_str()), ("assistant", "AssistantPort", "Assistant"));
    let t: Vec<(String, bool)> = p.tool_specs().into_iter().map(|t| (t.name, t.ask)).collect();
    assert!(t.contains(&("assistant_memory_set".into(), true)) && t.contains(&("assistant_memory_forget".into(), true)) && t.contains(&("assistant_limits_set".into(), true)) && t.contains(&("assistant_memory_status".into(), false)));
    assert_eq!(p.summary().unwrap(), "History on, 2 workspace(s) remembered");
}

#[test]
fn the_history_the_workspaces_the_presets_the_limits_and_the_waiting_rows_are_drawn_from_the_port() {
    let (_m, mut h) = asst(true);
    let l = h.record();
    assert!(has_text(&l, "Remember the work of each workspace") && has_text(&l, "On: steps, results and summaries"));
    assert!(has_text(&l, "demo: 8 entries from 2 chats") && has_text(&l, "notes: 2 entries from 1 chat"));
    assert!(has_text(&l, "The assistant as it is") && has_text(&l, "careful: Checks twice"));
    assert!(has_text(&l, "All models: think default") && has_text(&l, "lemonade: think default \u{b7} silent default (follows all models)"));
    assert!(has_text(&l, "Continue by itself: on") && has_text(&l, "Stall limits: how long a model may think or stay silent"));
}

/// F-SDK-7498 (sweep, Assistant page): Waiting settings the core did not serve are said with a Retry (for everyone: it only reads), never left out of
/// the page as if there were none; once the core answers, Retry shows them.
#[test]
fn waiting_settings_the_core_did_not_serve_are_said_with_a_retry_and_never_left_out() {
    let (m, mut h) = asst(false);
    m.set_waiting_served(false);
    let l = h.record();
    assert!(has_text(&l, "Waiting: when the assistant says it will report back"), "the section stays: {:?}", names(&l));
    assert!(has_text(&l, "Cannot read the Waiting settings from the core") && has_text(&l, "This does not mean there are none"));
    assert!(!has_text(&l, "Continue by itself"));
    tap(&mut h, "Retry");
    assert_eq!(asst_said(&h), (false, "The core still did not answer: the Waiting settings cannot be read now.".to_string()));
    // once the core answers, the page draws the rows again and the Retry button goes away (it is only drawn while the core does not serve them)
    m.set_waiting_served(true);
    let l = h.record();
    assert!(!has_text(&l, "Retry"), "the Retry button is only for a core that did not answer: {:?}", names(&l));
    assert!(has_text(&l, "Continue by itself: on") && !has_text(&l, "Cannot read the Waiting settings"));
    assert!(m.audited().is_empty(), "reading again is not a change");
}

#[test]
fn the_history_switch_is_saved_and_audited_and_a_refusal_is_shown_and_not_audited() {
    let (m, mut h) = asst(true);
    key(&mut h, 'h');
    assert!(!m.remember() && asst_said(&h).1.contains("no longer keeps a history"));
    assert_eq!(m.audited(), vec![("settings.assistant.history".to_string(), "off".to_string())]);
    key(&mut h, 'h');
    assert!(m.remember() && asst_said(&h).1.contains("remembers the work of a workspace again"));
    m.refuse_next("The settings are busy; try again.");
    key(&mut h, 'h');
    assert_eq!(asst_said(&h), (false, "The settings are busy; try again.".into()));
    assert_eq!(m.audited().len(), 2);
}

#[test]
fn a_workspace_opens_to_its_chats_and_forgetting_asks_first_and_is_audited() {
    let (m, mut h) = asst(true);
    down(&mut h, 1);
    key(&mut h, 'o');
    assert!(has_text(&h.record(), "chat one: 3 entries") && has_text(&h.record(), "chat two: 5 entries"));
    key(&mut h, 'f');
    assert!(h.app.p.asking().unwrap().contains("all 8 entries of the workspace demo and cannot be undone"));
    press(&mut h, UiKey::Esc);
    assert_eq!(m.workspaces().len(), 2, "turned down: nothing is forgotten");
    down(&mut h, 1);
    key(&mut h, 'f');
    assert!(h.app.p.asking().unwrap().contains("the 3 entries of this chat in demo"));
    yes(&mut h, true);
    assert_eq!(asst_said(&h).1, "Forgot 3 entries of the chat one in demo.");
    assert_eq!(m.audited(), vec![("settings.assistant.forget".to_string(), "chat one in demo: 3 entries".to_string())]);
    up_to_top(&mut h);
    down(&mut h, 1);
    key(&mut h, 'f');
    yes(&mut h, true);
    assert_eq!(m.workspaces().iter().map(|w| w.name.clone()).collect::<Vec<_>>(), vec!["notes".to_string()]);
    assert!(m.audited().iter().any(|a| a.1 == "workspace demo: 5 entries"));
}

fn up_to_top(h: &mut Host<PanelApp<AssistantPanel>>) {
    press(h, UiKey::Home);
}

#[test]
fn forget_needs_a_workspace_or_a_chat_selected() {
    let (m, mut h) = asst(true);
    key(&mut h, 'f');
    assert_eq!(asst_said(&h), (false, "Select a workspace or one of its chats first.".into()));
    assert!(h.app.p.asking().is_none() && m.audited().is_empty());
}

#[test]
fn the_limits_step_through_the_old_steps_and_only_an_administrator_changes_them() {
    assert_eq!((step_up(0), step_up(900), step_down(30), step_down(0), secs_words(120), secs_words(45), secs_words(0)), (30, 900, 0, 0, "2 min".to_string(), "45 s".to_string(), "default".to_string()));
    let (m, mut h) = asst(true);
    down(&mut h, 5);
    key(&mut h, 't');
    key(&mut h, 'q');
    key(&mut h, 'q');
    assert_eq!(m.limits(None), (30, 60));
    assert_eq!(m.audited().last().unwrap(), &("settings.assistant.limits".to_string(), "all models: think 30 s silence 1 min".to_string()));
    key(&mut h, 'Q');
    key(&mut h, '0');
    assert_eq!(m.limits(None), (0, 0));
    down(&mut h, 1);
    key(&mut h, 'q');
    assert_eq!(m.limits(Some("lemonade")), (0, 30), "a provider has limits of its own");
    assert!(asst_said(&h).1.contains("lemonade may think for default and stay silent for 30 s"));
    let (m, mut h) = asst(false);
    down(&mut h, 5);
    key(&mut h, 't');
    assert_eq!(asst_said(&h), (false, "Only an administrator changes how long a model may think or stay silent.".into()));
    assert!(m.audited().is_empty() && m.limits(None) == (0, 0));
    assert!(has_text(&h.record(), "Stall limits (an administrator changes them)"));
}

#[test]
fn a_limit_key_off_a_limits_row_says_where_to_go() {
    let (_m, mut h) = asst(true);
    key(&mut h, 't');
    assert_eq!(asst_said(&h), (false, "Select a line under Stall limits first.".into()));
}

#[test]
fn a_preset_is_chosen_after_a_card_that_says_what_it_cannot_do_and_the_choice_is_audited() {
    let (m, mut h) = asst(true);
    down(&mut h, 4);
    press(&mut h, UiKey::Enter);
    let q = h.app.p.asking().unwrap();
    assert!(q.contains("use the assistant preset careful (Checks twice)") && q.contains("cannot give it a tool or a permission or skip an approval"), "{q}");
    assert!(m.chosen_preset().is_none(), "nothing before the yes");
    yes(&mut h, false);
    assert_eq!(m.chosen_preset().as_deref(), Some("careful"));
    assert_eq!(asst_said(&h).1, "The assistant now follows the preset careful in your chats.");
    assert!(has_text(&h.record(), "careful: In use. Checks twice"));
    up_to_top(&mut h);
    down(&mut h, 3);
    press(&mut h, UiKey::Enter);
    yes(&mut h, false);
    assert!(m.chosen_preset().is_none());
    assert_eq!(m.audited(), vec![("settings.assistant.preset".to_string(), "careful".to_string()), ("settings.assistant.preset".to_string(), "none".to_string())]);
}

#[test]
fn the_waiting_settings_switch_and_step_and_are_audited_with_their_key_and_value() {
    let (m, mut h) = asst(true);
    down(&mut h, 7);
    press(&mut h, UiKey::Enter);
    assert!(asst_said(&h).1 == "Saved: auto_continue off.");
    key(&mut h, '+');
    assert!(asst_said(&h).0, "stepping a switch is the same as switching");
    down(&mut h, 1);
    key(&mut h, '+');
    key(&mut h, '-');
    assert!(m.audited().iter().any(|a| a == &("pending.settings".to_string(), "max_wakes_per_day 25".to_string())));
    assert!(has_text(&h.record(), "Wakes per day: 20"));
    m.refuse_next("That is not allowed.");
    key(&mut h, '+');
    assert_eq!(asst_said(&h), (false, "That is not allowed.".into()));
}

#[test]
fn the_assistant_page_draws_at_five_sizes_with_many_workspaces() {
    for size in SIZES {
        let m = MemAssistant::new(true);
        let mut h = host(AssistantPanel::new(Box::new(m)), size);
        let l = h.record();
        assert!(big_enough(&l), "{size:?}");
        key(&mut h, 'f');
        assert!(big_enough(&h.record()), "{size:?}");
    }
}

// ---- Host access --------------------------------------------------------------------------------------------------------------------------

fn hosts(enabled: bool) -> (MemHost, Host<PanelApp<HostAccessPanel>>) {
    let m = MemHost::new(enabled);
    let h = host(HostAccessPanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

fn host_said(h: &Host<PanelApp<HostAccessPanel>>) -> (bool, String) {
    h.app.p.status().cloned().expect("a status line")
}

#[test]
fn where_host_files_do_not_exist_the_page_says_so_and_does_nothing() {
    let (m, mut h) = hosts(false);
    let l = h.record();
    assert!(has_text(&l, "Not available here") && has_text(&l, "only available in the desktop window"));
    for c in ['a', 'i', 'm', 'c', 'u', 'l'] {
        key(&mut h, c);
    }
    assert!(!h.app.p.trail_open() && m.audited().is_empty() && host_said_none(&h));
    assert_eq!(h.app.p.summary().unwrap(), "Not available in this window");
}

fn host_said_none(h: &Host<PanelApp<HostAccessPanel>>) -> bool {
    h.app.p.status().is_none()
}

#[test]
fn the_shared_folders_the_modes_and_the_unreachable_one_are_drawn_from_the_port() {
    let (_m, mut h) = hosts(true);
    let l = h.record();
    assert!(has_text(&l, "What you are allowing") && has_text(&l, "/home/person"));
    assert!(has_text(&l, "host:docs \u{b7} /home/person/Documents \u{b7} 12 files \u{b7} 3 MB [read-only, available]"));
    assert!(has_text(&l, "host:usb \u{b7} /home/person/usb \u{b7} folder not available [read-only, unplugged or moved]"));
}

#[test]
fn the_mode_is_switched_and_audited_with_the_old_words() {
    let (m, mut h) = hosts(true);
    key(&mut h, 'm');
    assert!(m.mounts_now()[0].write && host_said(&h).1 == "host:docs is now read-write: changes are made on the computer.");
    assert_eq!(m.audited(), vec![("host.mount.mode".to_string(), "host:docs read-write".to_string())]);
    key(&mut h, 'm');
    assert!(!m.mounts_now()[0].write && host_said(&h).1 == "host:docs is now read-only.");
    m.refuse_next("could not save");
    key(&mut h, 'm');
    assert_eq!(host_said(&h), (false, "could not save".into()));
    assert_eq!(m.audited().len(), 2);
}

#[test]
fn a_folder_is_shared_read_only_from_a_form_and_a_refused_path_stays_on_the_form() {
    let (m, mut h) = hosts(true);
    key(&mut h, 'a');
    fill(&mut h, &[F::T("/etc"), F::S]);
    assert!(has_text(&h.record(), "Only folders inside your home folder") && m.mounts_now().len() == 2, "the refusal is on the form");
    press(&mut h, UiKey::Tab);
    for _ in 0..4 {
        press(&mut h, UiKey::Backspace);
    }
    fill(&mut h, &[F::T("/home/person/Pictures"), F::T("pics")]);
    let ms = m.mounts_now();
    assert_eq!(ms.last().unwrap().name, "pics");
    assert!(!ms.last().unwrap().write, "shared read-only");
    assert_eq!(m.audited(), vec![("host.mount.add".to_string(), "host:pics /home/person/Pictures read-only".to_string())]);
    assert_eq!(host_said(&h).1, "host:pics is shared read-only.");
}

#[test]
fn unlinking_and_making_a_copy_ask_first_and_are_audited() {
    let (m, mut h) = hosts(true);
    key(&mut h, 'u');
    assert!(h.app.p.asking().unwrap().contains("Stop sharing host:docs? Access ends at once"));
    press(&mut h, UiKey::Esc);
    assert_eq!(m.mounts_now().len(), 2);
    key(&mut h, 'u');
    yes(&mut h, true);
    assert_eq!(m.mounts_now().len(), 1);
    assert_eq!(host_said(&h).1, "host:docs is no longer shared.");
    key(&mut h, 'c');
    assert!(h.app.p.asking().unwrap().contains("Copy everything in host:usb"));
    yes(&mut h, false);
    assert!(m.mounts_now().is_empty());
    assert_eq!(m.audited(), vec![("host.mount.remove".to_string(), "host:docs".to_string()), ("host.mount.remove".to_string(), "host:usb (converted to a copy)".to_string())]);
}

#[test]
fn files_are_imported_from_a_form_and_the_audit_trail_opens_and_closes() {
    let (m, mut h) = hosts(true);
    key(&mut h, 'i');
    fill(&mut h, &[F::T("/home/person/a.txt")]);
    assert_eq!(m.imports(), vec!["/home/person/a.txt".to_string()]);
    assert_eq!(host_said(&h).1, "Imported 1 file.");
    assert_eq!(m.audited(), vec![("host.import".to_string(), "1 files".to_string())]);
    key(&mut h, 'l');
    let l = h.record();
    assert!(h.app.p.trail_open() && has_text(&l, "Audit trail: host files") && has_text(&l, "host.mount.mode host:docs read-only"));
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay);
    assert!(!h.app.p.trail_open());
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
}

#[test]
fn the_host_access_page_draws_at_five_sizes_and_its_forms_too() {
    for size in SIZES {
        let (_m, mut h) = {
            let m = MemHost::new(true);
            (m.clone(), host(HostAccessPanel::new(Box::new(m)), size))
        };
        assert!(big_enough(&h.record()), "{size:?}");
        key(&mut h, 'a');
        assert!(big_enough(&h.record()), "{size:?}: the form");
    }
}

// ---- Apps access --------------------------------------------------------------------------------------------------------------------------

fn access(admin: bool) -> (MemAppAccess, Host<PanelApp<AppAccessPanel>>) {
    let m = MemAppAccess::new(admin);
    let h = host(AppAccessPanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

fn acc_said(h: &Host<PanelApp<AppAccessPanel>>) -> (bool, String) {
    h.app.p.status().cloned().expect("a status line")
}

#[test]
fn the_grants_and_the_access_log_are_drawn_from_the_port_for_administrators_only() {
    let p = AppAccessPanel::new(Box::new(MemAppAccess::new(true)));
    assert!(p.gate().admin_only && p.aliases() == ["permissions"]);
    assert_eq!(p.summary().unwrap(), "3 grant(s) held by installed apps");
    let (_m, mut h) = access(true);
    let l = h.record();
    assert!(has_text(&l, "scanner: camera.view \u{b7} version 1.0 \u{b7} approved by owner") && has_text(&l, "notes: camera.view"));
    assert!(has_text(&l, "27 Nov 10:00  owner \u{b7} scanner \u{b7} camera.view cam1 \u{b7} allowed") && has_text(&l, "refused (not allowed)"));
    assert!(has_text(&l, "Who used what (kept on this computer only"));
}

#[test]
fn taking_a_grant_away_is_audited_by_app_version_capability_and_approver() {
    let (m, mut h) = access(true);
    key(&mut h, 'r');
    assert_eq!(acc_said(&h), (true, "scanner can no longer use camera.view. It applies at its next try.".into()));
    assert!(m.grants_now()[0].revoked && !m.grants_now()[1].revoked);
    assert_eq!(m.audited(), vec![("access.revoke".to_string(), "scanner 1.0 camera.view (approved by owner)".to_string())]);
    assert!(has_text(&h.record(), "camera.view [taken away]"));
    key(&mut h, 'r');
    assert!(acc_said(&h).1.contains("was already taken away"));
    assert_eq!(m.audited().len(), 1, "nothing was done twice");
    m.refuse_next("the broker is busy");
    press(&mut h, UiKey::Down);
    key(&mut h, 'r');
    assert_eq!(acc_said(&h), (false, "the broker is busy".into()));
    assert_eq!(m.audited().len(), 1);
}

#[test]
fn a_time_limit_is_a_number_of_hours_or_nothing_and_is_audited() {
    let (m, mut h) = access(true);
    key(&mut h, 'e');
    fill(&mut h, &[F::T("0")]);
    assert!(h.app.p.status().is_some_and(|s| !s.0) && has_text(&h.record(), "a whole number from 1 to 8784"), "refused on the form");
    for _ in 0..1 {
        press(&mut h, UiKey::Backspace);
    }
    fill(&mut h, &[F::T("24")]);
    assert_eq!(m.limits(), vec![("tile/user/owner/scanner".to_string(), "camera.view".to_string(), Some(24))]);
    assert_eq!(m.audited(), vec![("access.limit".to_string(), "tile/user/owner/scanner camera.view 24 h".to_string())]);
    assert!(acc_said(&h).1.contains("24 more hour(s)"));
    key(&mut h, 'e');
    fill(&mut h, &[F::S]);
    assert!(acc_said(&h).1.contains("has no time limit now") && m.limits().last().unwrap().2.is_none());
    key(&mut h, 'r');
    key(&mut h, 'e');
    assert!(!acc_said(&h).0 && acc_said(&h).1.contains("nothing to limit"));
}

#[test]
fn a_non_administrator_is_refused_and_nothing_changes() {
    let (m, mut h) = access(false);
    for c in ['r', 'e', 'c'] {
        key(&mut h, c);
        assert_eq!(acc_said(&h), (false, "Only an administrator may change what apps may use.".into()), "{c}");
    }
    assert!(m.audited().is_empty() && m.log_len() == 2 && !m.grants_now()[0].revoked);
}

#[test]
fn the_log_is_cleared_and_audited() {
    let (m, mut h) = access(true);
    key(&mut h, 'c');
    assert_eq!(m.log_len(), 0);
    assert_eq!(m.audited(), vec![("access.log.clear".to_string(), "the access log was emptied".to_string())]);
    assert!(has_text(&h.record(), "Nothing has been used yet."));
}

#[test]
fn the_apps_access_page_draws_at_five_sizes() {
    for size in SIZES {
        let m = MemAppAccess::new(true);
        let mut h = host(AppAccessPanel::new(Box::new(m)), size);
        assert!(big_enough(&h.record()), "{size:?}");
        key(&mut h, 'e');
        assert!(big_enough(&h.record()), "{size:?}: the form");
    }
}

// ---- App events ---------------------------------------------------------------------------------------------------------------------------

fn events() -> (MemAppEvents, Host<PanelApp<AppEventsPanel>>) {
    let m = MemAppEvents::new();
    let h = host(AppEventsPanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

fn ev_said(h: &Host<PanelApp<AppEventsPanel>>) -> (bool, String) {
    h.app.p.status().cloned().expect("a status line")
}

#[test]
fn the_registrations_are_drawn_with_what_they_let_the_app_hear_and_how_many_wait() {
    let p = AppEventsPanel::new(Box::new(MemAppEvents::new()));
    assert!(!p.gate().admin_only && p.aliases() == ["events"]);
    assert_eq!(p.summary().unwrap(), "2 registration(s), 2 waiting");
    let (_m, mut h) = events();
    let l = h.record();
    assert!(has_text(&l, "clock: battery.low \u{b7} the battery level \u{b7} 2 waiting"));
    assert!(has_text(&l, "clock: network.up (wifi) \u{b7} when the network comes back \u{b7} 0 waiting"));
}

#[test]
fn an_event_is_switched_off_and_on_and_audited_by_names_and_a_refusal_is_not_audited() {
    let (m, mut h) = events();
    press(&mut h, UiKey::Enter);
    assert_eq!(ev_said(&h), (true, "clock no longer hears battery.low. Nothing waits for it.".into()));
    assert!(!m.rows_now()[0].enabled && m.rows_now()[0].pending == 0);
    assert_eq!(m.audited(), vec![("appevents.switch".to_string(), "clock battery.low off".to_string())]);
    assert!(has_text(&h.record(), "switched off"));
    tap(&mut h, "Turn on");
    assert_eq!(ev_said(&h).1, "clock hears battery.low again.");
    m.refuse_next("That registration is gone.");
    key(&mut h, 't');
    assert_eq!(ev_said(&h), (false, "That registration is gone.".into()));
    assert_eq!(m.audited().len(), 2);
}

#[test]
fn taking_the_permission_away_asks_first_ends_the_registrations_and_is_audited() {
    let (m, mut h) = events();
    key(&mut h, 'p');
    assert!(h.app.p.asking().unwrap().contains("Take the permission battery.low needs for clock away"));
    press(&mut h, UiKey::Esc);
    assert!(m.taken().is_empty() && m.audited().is_empty());
    key(&mut h, 'p');
    yes(&mut h, true);
    assert_eq!(m.taken(), vec![("clock".to_string(), "events.battery".to_string())]);
    assert_eq!(m.audited(), vec![("appevents.permission".to_string(), "clock events.battery taken away".to_string())]);
    assert!(ev_said(&h).1.contains("can no longer use events.battery") && m.rows_now().len() == 1);
}

#[test]
fn a_row_is_chosen_by_a_tap_and_nothing_chosen_is_said() {
    let (m, mut h) = events();
    tap_starting(&mut h, "clock: network.up");
    key(&mut h, 't');
    assert!(!m.rows_now()[1].enabled && m.rows_now()[0].enabled);
    m.empty();
    assert!(has_text(&h.record(), "No app listens to events yet"));
    key(&mut h, 't');
    assert_eq!(ev_said(&h), (false, "Nothing is chosen.".into()));
}

#[test]
fn the_app_events_page_draws_at_five_sizes() {
    for size in SIZES {
        let mut h = host(AppEventsPanel::new(Box::new(MemAppEvents::new())), size);
        assert!(big_enough(&h.record()), "{size:?}");
        key(&mut h, 'p');
        assert!(big_enough(&h.record()), "{size:?}: the question");
    }
}

// ---- F-SDK-8200: the Settings row that offers (or keeps back) the open apps' tools, written before the row

#[test]
fn the_open_apps_tools_row_is_drawn_switched_saved_and_audited_and_a_refusal_is_shown_and_not_audited() {
    let (m, mut h) = asst(true);
    let l = h.record();
    assert!(has_text(&l, "Offer the open apps' tools to the assistant") && has_text(&l, "On: the assistant may use the tools of the apps you have open"), "{:?}", l.texts());
    key(&mut h, 'a');
    assert!(!m.app_tools_offered() && asst_said(&h).1.contains("no longer offered"));
    assert_eq!(m.audited(), vec![("settings.assistant.app_tools".to_string(), "off".to_string())]);
    assert!(has_text(&h.record(), "Off: the assistant sees no tool of any open app."));
    key(&mut h, 'a');
    assert!(m.app_tools_offered() && asst_said(&h).1.contains("offered to the assistant again"));
    m.refuse_next("The settings are busy; try again.");
    key(&mut h, 'a');
    assert_eq!(asst_said(&h), (false, "The settings are busy; try again.".into()));
    assert_eq!(m.audited().len(), 2, "a refusal is not audited as done");
}
