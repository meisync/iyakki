//! The System update panel on the in-memory port: the installed and kept versions, the packs and what an install would change, the yes before an install or a
//! roll back, signed files and downloads, the check and its switches, the review of the components, the polled progress, the setup steps that wait, and a person
//! who is not an administrator.

use super::kit_tests::*;
use crate::ports::*;
use crate::updates::UpdatesPanel;
use iyakki_settings_panel::{Open, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::event::UiKey;

fn up(admin: bool) -> (MemUpdates, H<UpdatesPanel>) {
    let m = MemUpdates::new(admin);
    let h = host(UpdatesPanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

/// Answer the open yes/no question with its main button (Tab to it, Enter).
fn yes(h: &mut H<UpdatesPanel>) {
    press(h, UiKey::Tab);
    press(h, UiKey::Enter);
}

#[test]
fn the_panel_keeps_its_names_aliases_and_chat_tools() {
    let p = UpdatesPanel::new(Box::new(MemUpdates::new(true)));
    assert_eq!((p.id(), p.port(), p.title().as_str()), ("updates", "UpdatesPort", "System update"));
    assert!(p.aliases().contains(&"update") && !p.gate().admin_only);
    let t = p.tool_specs();
    for n in ["updates_status", "updates_check_now", "updates_bundle_open", "updates_bundle_fetch", "updates_settings_status", "updates_settings_set", "components_status", "components_apply", "components_channel_set"] {
        assert!(t.iter().any(|x| x.name == n), "{n}");
    }
    assert!(!t.iter().find(|x| x.name == "updates_status").unwrap().ask && t.iter().find(|x| x.name == "components_apply").unwrap().ask);
    assert_eq!(p.summary().unwrap(), "IYAKKI 0.1.0");
}

#[test]
fn the_versions_the_packs_and_the_preview_are_drawn() {
    let (_m, mut h) = up(true);
    tap(&mut h, "System update");
    let l = h.record();
    assert!(has_text(&l, "Installed: IYAKKI 0.1.0 (desktop)") && has_text(&l, "Kept before it: IYAKKI 0.0.9"));
    assert!(has_text(&l, "IYAKKI 0.2.0") && has_text(&l, "Signed") && has_text(&l, "Changes the kernel.") && has_text(&l, "Needs your yes: another variant."));
    assert!(has_text(&l, "Checking for updates: daily.") && has_text(&l, "Compatibility:"));
}

#[test]
fn a_running_version_that_differs_and_an_interrupted_update_are_said() {
    let (m, mut h) = up(true);
    m.set_versions(Some(Versions { on_disk: "0.2.0".into(), running: "0.1.0".into(), variant: "".into(), previous: None, interrupted: Some("An update was interrupted.".into()) }));
    let l = h.record();
    assert!(has_text(&l, "Restart to use 0.2.0") && has_text(&l, "An update was interrupted.") && has_text(&l, "No previous version is kept yet") && has_text(&l, "variant unknown"));
}

#[test]
fn an_install_asks_with_what_needs_a_yes_and_runs_only_after_it_and_is_audited() {
    let (m, mut h) = up(true);
    key(&mut h, 'i');
    assert!(m.jobs().is_empty(), "nothing before the yes");
    let l = h.record();
    assert!(has_text(&l, "Install IYAKKI 0.2.0 over 0.1.0?") && has_text(&l, "It needs your yes: another variant."));
    press(&mut h, UiKey::Esc);
    assert!(m.jobs().is_empty() && m.audited().is_empty());
    key(&mut h, 'i');
    yes(&mut h);
    assert_eq!(m.jobs(), vec![(UpdJob::Install, Some("p1".to_string()))]);
    assert_eq!(m.audited(), vec![("system.update.install".to_string(), "0.2.0 from /media/stick/update".to_string())]);
    h.record();
    assert!(has_text(&h.record(), "Do not remove the drive"));
}

#[test]
fn progress_is_read_on_each_beat_and_the_end_reloads_the_versions() {
    let (m, mut h) = up(true);
    key(&mut h, 'i');
    yes(&mut h);
    m.set_running("Writing the update", 40, 100);
    h.tick(5);
    assert!(has_text(&h.record(), "Writing the update. Do not remove the drive"));
    m.set_versions(Some(Versions { on_disk: "0.2.0".into(), running: "0.1.0".into(), variant: "desktop".into(), previous: Some("0.1.0".into()), interrupted: None }));
    m.finish(Ok("IYAKKI 0.2.0 is installed. Restart to use it.".into()));
    h.tick(10);
    let l = h.record();
    assert!(has_text(&l, "Installed: IYAKKI 0.2.0") && has_text(&l, "IYAKKI 0.2.0 is installed. Restart to use it."));
    assert!(!has_text(&l, "Writing the update. Do not remove"));
}

#[test]
fn a_busy_port_or_a_failed_install_is_shown() {
    let (m, mut h) = up(true);
    m.refuse(Some("An update is being written."));
    key(&mut h, 'i');
    yes(&mut h);
    assert!(h.app.p.status().unwrap().1.contains("being written") && !h.app.p.status().unwrap().0);
    assert!(m.audited().iter().any(|(a, _)| a == "system.update.install"), "the attempt is audited like the old page");
    m.refuse(None);
    key(&mut h, 'i');
    yes(&mut h);
    m.finish(Err("The signature does not match.".into()));
    h.tick(5);
    assert!(has_text(&h.record(), "The signature does not match."));
}

#[test]
fn a_pack_that_cannot_be_installed_says_why_and_a_bad_signature_is_marked() {
    let (m, mut h) = up(true);
    m.set_packs(vec![Pack { id: "p9".into(), version: "0.9.0".into(), variant: "lean".into(), trust: Trust::Bad, dir: "/media/x".into() }]);
    m.set_preview("p9", Err("it is for another computer".into()));
    key(&mut h, 's');
    let l = h.record();
    assert!(has_text(&l, "The signature is wrong") && has_text(&l, "Cannot be installed: it is for another computer"));
    key(&mut h, 'i');
    assert!(!h.app.p.modal_open());
    assert!(h.app.p.status().unwrap().1.contains("This update cannot be installed"));
}

#[test]
fn a_roll_back_asks_first_names_the_kept_version_and_needs_one_to_exist() {
    let (m, mut h) = up(true);
    key(&mut h, 'r');
    assert!(has_text(&h.record(), "Roll back to IYAKKI 0.0.9?"));
    yes(&mut h);
    assert_eq!(m.jobs(), vec![(UpdJob::Rollback, None)]);
    assert_eq!(m.audited()[0].0, "system.update.rollback");
    let (m, mut h) = up(true);
    m.set_versions(Some(Versions { on_disk: "0.1.0".into(), running: "0.1.0".into(), variant: "desktop".into(), previous: None, interrupted: None }));
    key(&mut h, 'r');
    assert!(!h.app.p.modal_open() && h.app.p.status().unwrap().1.contains("nothing to roll back to"));
}

/// F-SDK-7498 (KI-3922): when the core did not serve the versions (the port answers None), the page says it cannot read them from the
/// core and offers Retry; it never says "No previous version is kept", and Roll back does not claim there is nothing to roll back to.
#[test]
fn versions_the_core_did_not_serve_are_said_with_a_retry_and_never_as_no_previous_version() {
    let (m, mut h) = up(true);
    m.set_versions(None);
    key(&mut h, 's'); // look again: the page reads the port now
    let l = h.record();
    assert!(has_text(&l, "Cannot read the installed version from the core"), "the page says the core did not serve this");
    assert!(!has_text(&l, "No previous version is kept"), "'there is none' is never said when the core did not answer");
    assert!(names(&l).iter().any(|n| n.starts_with("Retry (")), "a Retry button (not only the word in the sentence)");
    // Roll back: not "nothing to roll back to", and no question is asked
    key(&mut h, 'r');
    let st = h.app.p.status().unwrap().clone();
    assert!(!h.app.p.modal_open() && !st.0, "{st:?}");
    assert!(st.1.contains("cannot read") && !st.1.contains("nothing to roll back to"), "{st:?}");
    // Retry while the core is still silent says so
    tap(&mut h, "Retry (System update)");
    assert!(h.app.p.status().unwrap().1.contains("still did not answer"));
    // the core answers again: Retry reads the versions and the warning goes
    m.set_versions(Some(Versions { on_disk: "0.1.0".into(), running: "0.1.0".into(), variant: "desktop".into(), previous: Some("0.0.9".into()), interrupted: None }));
    tap(&mut h, "Retry (System update)");
    let l = h.record();
    assert!(has_text(&l, "Installed: IYAKKI 0.1.0") && has_text(&l, "Kept before it: IYAKKI 0.0.9"));
    assert!(!has_text(&l, "Cannot read the installed version") && !names(&l).iter().any(|n| n.starts_with("Retry")), "the warning and its button go");
}

/// F-SDK-7498: while the core does not serve the update centre, an empty list of packs is not "No update found" either (the list
/// came from the same silent core); the page says it cannot read the packs. A served centre with no pack still says "No update found".
#[test]
fn no_pack_from_a_core_that_did_not_serve_is_not_said_as_no_update_found() {
    let (m, mut h) = up(true);
    m.set_versions(None);
    m.set_packs(vec![]);
    key(&mut h, 's');
    let l = h.record();
    assert!(!has_text(&l, "No update found"), "not served is not none");
    assert!(has_text(&l, "The update packs cannot be read from the core either"));
    m.set_versions(Some(Versions { on_disk: "0.1.0".into(), running: "0.1.0".into(), variant: "desktop".into(), previous: None, interrupted: None }));
    tap(&mut h, "Retry (System update)");
    let l = h.record();
    assert!(has_text(&l, "No update found") && !has_text(&l, "cannot be read from the core"));
}

/// F-SDK-7498: a person who is not an administrator may Retry too (it only reads).
#[test]
fn retry_is_offered_to_a_person_who_is_not_an_administrator() {
    let (m, mut h) = up(false);
    m.set_versions(None);
    key(&mut h, 's');
    assert!(names(&h.record()).iter().any(|n| n.starts_with("Retry (")));
    tap(&mut h, "Retry (System update)");
    assert!(!h.app.p.status().unwrap().1.contains("Only an administrator"));
}

#[test]
fn a_person_who_is_not_an_administrator_changes_nothing() {
    let (m, mut h) = up(false);
    for c in ['i', 'r', 'f', 'b', 'd', 'c', 'm', 't', 'u', 'g', 'v'] {
        key(&mut h, c);
        assert!(!h.app.p.modal_open(), "{c}");
        assert!(h.app.p.status().unwrap().1.contains("Only an administrator"), "{c}");
    }
    assert!(m.jobs().is_empty() && m.audited().is_empty() && m.calls().is_empty());
    tap(&mut h, "More (System update)");
    let l = h.record();
    assert!(!has_text(&l, "Choose folder") && !has_text(&l, "Check for updates") && has_text(&l, "Look again"), "they can only look");
}

#[test]
fn a_signed_file_is_opened_listed_and_audited_and_a_refusal_keeps_the_form() {
    let (m, mut h) = up(true);
    key(&mut h, 'b');
    fill(&mut h, &[Some("/media/stick/iyakki.tgz")]);
    assert_eq!(m.calls(), vec!["open /media/stick/iyakki.tgz".to_string()]);
    assert!(h.app.p.status().unwrap().1.contains("The signature is good"));
    assert_eq!(m.audited(), vec![("system.update.bundle".to_string(), "opened 0.2.0".to_string())]);
    m.refuse(Some("the signature file is missing"));
    key(&mut h, 'b');
    fill(&mut h, &[Some("/x.tgz")]);
    assert!(h.app.p.modal_open() && has_text(&h.record(), "the signature file is missing"));
}

#[test]
fn a_download_needs_an_https_address_and_audits_the_host_only() {
    let (m, mut h) = up(true);
    key(&mut h, 'd');
    fill(&mut h, &[Some("http://example.org/x.tgz")]);
    assert!(m.calls().is_empty() && has_text(&h.record(), "https address"));
    fill_again(&mut h, &[Some("https://example.org/path/x.tgz")]);
    assert_eq!(m.calls(), vec!["fetch https://example.org/path/x.tgz".to_string()]);
    assert_eq!(m.audited(), vec![("system.update.fetch".to_string(), "opened 0.2.0 from example.org".to_string())]);
}

#[test]
fn the_check_runs_as_a_job_and_the_switches_are_audited() {
    let (m, mut h) = up(true);
    key(&mut h, 'c');
    assert_eq!(m.jobs(), vec![(UpdJob::Check, None)]);
    assert_eq!(m.audited()[0], ("system.update.check".to_string(), "now".to_string()));
    m.finish(Ok("Everything is up to date.".into()));
    h.tick(5);
    assert!(has_text(&h.record(), "Everything is up to date."));
    key(&mut h, 'm');
    key(&mut h, 't');
    key(&mut h, 'g');
    assert_eq!(m.calls(), vec!["mode".to_string(), "store".to_string(), "channel".to_string()]);
    let a: Vec<String> = m.audited().into_iter().map(|x| x.0).collect();
    assert_eq!(a, vec!["system.update.check", "settings.update_check", "settings.update_check", "settings.components_channel"]);
}

#[test]
fn the_address_of_the_update_list_is_saved_through_a_form() {
    let (m, mut h) = up(true);
    key(&mut h, 'u');
    fill(&mut h, &[Some("https://example.org/system.json")]);
    assert_eq!(m.calls(), vec!["source https://example.org/system.json".to_string()]);
    assert!(h.app.p.status().unwrap().1.contains("Address saved"));
}

#[test]
fn the_component_review_is_read_then_asks_for_a_yes_before_anything_is_applied() {
    let (m, mut h) = up(true);
    key(&mut h, 'v');
    assert_eq!(m.jobs(), vec![(UpdJob::ComponentsReview, None)]);
    m.set_review(Some("2 components change. 12 MB to download. Restart needed."));
    m.finish(Ok("Review ready.".into()));
    h.tick(5);
    h.tick(6);
    let l = h.record();
    assert!(has_text(&l, "2 components change"));
    assert_eq!(m.jobs().len(), 1, "no apply before the yes");
    // F-UPD-39: the review card has its own buttons; nothing pops up by itself
    tap(&mut h, "Update (System update)");
    assert!(has_text(&h.record(), "Nothing is downloaded until you say yes"));
    assert_eq!(m.jobs().len(), 1, "no apply before the yes");
    press(&mut h, UiKey::Enter);
    assert_eq!(m.jobs()[1], (UpdJob::ComponentsApply, None));
    assert_eq!(m.audited().last().unwrap().0, "system.components.apply");
}

#[test]
fn waiting_setup_steps_are_listed_and_the_button_sends_the_person_to_the_setup_page() {
    let (m, mut h) = up(true);
    assert!(!has_text(&h.record(), "notes - Set up notes"));
    m.set_wizards(&["notes - Set up notes (install)"]);
    let l = h.record();
    assert!(has_text(&l, "notes - Set up notes"));
    tap(&mut h, "Answer setup steps (System update)");
    assert_eq!(h.app.p.take_open(), Some(Open::Tab("wizard".into())));
    assert_eq!(h.app.p.take_open(), None, "taken once");
    key(&mut h, 'w');
    assert_eq!(h.app.p.take_open(), Some(Open::Tab("wizard".into())));
}

#[test]
fn a_folder_is_looked_in_and_the_count_is_said() {
    let (m, mut h) = up(true);
    m.set_packs(vec![]);
    key(&mut h, 'f');
    fill(&mut h, &[Some("/media/stick")]);
    assert!(h.app.p.status().unwrap().1.contains("0 update(s) found"));
    assert!(has_text(&h.record(), "No update found"));
}

#[test]
fn escape_leaves_and_the_page_draws_at_five_sizes() {
    let (_m, mut h) = up(true);
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
    for size in SIZES {
        let (_m, mut h) = up(true);
        h.resize(size.0 as f32, size.1 as f32);
        let l = h.record();
        assert!(has_text(&l, "System update") || has_text(&l, "Installed: IYAKKI"), "{size:?}");
        assert!(big_enough(&l), "{size:?}");
        key(&mut h, 'i');
        assert!(big_enough(&h.record()), "{size:?}");
    }
}

// ---- F-SDK-2900 (lane W4-W2, 2026-12-02, test first): the page runs its readings; a setting that only cycles is left to the core's named tool ----

#[test]
fn the_update_tools_say_the_versions_the_packs_and_the_checking_and_refuse_to_cycle_a_setting_one_audited_step_at_a_time() {
    let m = MemUpdates::new(true);
    let mut p = UpdatesPanel::new(Box::new(m.clone()));
    assert!(p.runs_tools());
    let said = p.run_tool("updates_status", "{}").unwrap();
    assert!(said.contains("IYAKKI 0.1.0") && said.contains("desktop") && said.contains("0.0.9") && said.contains("0.2.0"), "{said}");
    m.set_versions(Some(Versions { on_disk: "0.1.0".into(), running: "0.1.0".into(), variant: "desktop".into(), previous: None, interrupted: None }));
    assert!(p.run_tool("updates_status", "{}").unwrap().contains("No previous version is kept"), "a kept-nothing answer is not the same as a core that did not answer");
    m.set_versions(None);
    assert!(p.run_tool("updates_status", "{}").unwrap_err().contains("Cannot read"), "the core did not serve the versions: said so, not 'nothing kept'");
    let said = p.run_tool("updates_settings_status", "{}").unwrap();
    assert!(said.contains("Checking for updates: daily.") && said.contains("Components: all up to date."), "{said}");
    // the check mode, the update list and the channel only cycle on the page: a tool would audit every step of a cycled value, so it says no in words
    for t in ["updates_settings_set", "components_channel_set"] {
        assert!(p.run_tool(t, r#"{"mode":"weekly","channel":"beta"}"#).unwrap_err().contains("core"), "{t}");
    }
    assert!(m.calls().is_empty() && m.audit.lock().unwrap().is_empty(), "nothing was cycled or audited");
    // the ones that ask the person (check now, open, download, install the components) are the core's own tools, with their card
    for t in ["updates_check_now", "updates_bundle_open", "updates_bundle_fetch", "components_apply"] {
        assert!(p.run_tool(t, "{}").unwrap_err().contains("core"), "{t}");
    }
}

// ---- F-UPD-39 (lane ghupdate2, test first): the GitHub switch and address, the review's two buttons, the restart through the power door ----

fn reviewed(m: &MemUpdates, h: &mut H<UpdatesPanel>, restart: bool) {
    m.set_review_restart(restart);
    key(h, 'v');
    m.set_review(Some("2 components change. 12 MB to download."));
    m.finish(Ok("Review ready.".into()));
    h.tick(5);
    h.tick(6);
}

#[test]
fn the_github_switch_and_address_are_asked_audited_and_say_where_they_look() {
    let (m, mut h) = up(true);
    assert!(has_text(&h.record(), "Look for IYAKKI updates on GitHub: off (meisync/iyakki)"));
    key(&mut h, 'h');
    assert!(has_text(&h.record(), "Look for IYAKKI updates on GitHub?"), "the switch asks first");
    assert!(m.calls().is_empty(), "nothing changed before the yes");
    press(&mut h, UiKey::Enter);
    assert_eq!(m.calls(), vec!["github Some(true) ".to_string()]);
    assert!(has_text(&h.record(), "Look for IYAKKI updates on GitHub: on (meisync/iyakki)"));
    assert_eq!(m.audited().last().unwrap().0, "settings.github_update");
    // the address: a form, refused when it is not owner/name, kept when it is
    key(&mut h, 'a');
    fill(&mut h, &[Some("nonsense")]);
    assert!(has_text(&h.record(), "must look like owner/name"));
    fill(&mut h, &[Some("lab/iyakki-fork")]);
    assert!(has_text(&h.record(), "from lab/iyakki-fork"));
    assert!(has_text(&h.record(), "Look for IYAKKI updates on GitHub: on (lab/iyakki-fork)"));
    // off again with a No: nothing changes
    let before = m.calls().len();
    key(&mut h, 'h');
    press(&mut h, UiKey::Esc);
    assert_eq!(m.calls().len(), before);
}

#[test]
fn the_github_controls_are_for_administrators_and_an_unserved_setting_is_said() {
    let (m, mut h) = up(false);
    key(&mut h, 'h');
    key(&mut h, 'a');
    assert!(m.calls().is_empty() && !h.app.p.modal_open());
    assert!(h.app.p.status().unwrap().1.contains("administrator"));
    let (m, mut h) = up(true);
    m.set_github(None);
    assert!(has_text(&h.record(), "GitHub updates: not read from the core"));
    key(&mut h, 'h');
    assert!(m.calls().is_empty(), "no switch on a setting the page cannot read");
}

#[test]
fn the_review_card_offers_update_and_restart_only_when_a_boot_part_changes() {
    let (m, mut h) = up(true);
    reviewed(&m, &mut h, false);
    let l = h.record();
    assert!(action_of(&l, "Update (System update)").is_some());
    assert!(action_of(&l, "Update and restart (System update)").is_none(), "no restart is offered for a core-only release");
    let (m, mut h) = up(true);
    reviewed(&m, &mut h, true);
    let l = h.record();
    assert!(action_of(&l, "Update (System update)").is_some() && action_of(&l, "Update and restart (System update)").is_some());
    assert!(big_enough(&l));
    // a person who is not an administrator sees neither
    let (m, mut h) = up(false);
    reviewed(&m, &mut h, true);
    assert!(action_of(&h.record(), "Update (System update)").is_none());
}

#[test]
fn update_installs_and_never_restarts() {
    let (m, mut h) = up(true);
    reviewed(&m, &mut h, true);
    tap(&mut h, "Update (System update)");
    let l = h.record();
    assert!(has_text(&l, "Your files and data are kept") && !has_text(&l, "restart this computer"), "the plain update says it does not restart");
    press(&mut h, UiKey::Enter);
    assert_eq!(m.jobs()[1], (UpdJob::ComponentsApply, None));
    m.finish(Ok("Installed.".into()));
    h.tick(7);
    h.tick(8);
    assert_eq!(m.restarts(), 0, "the computer never restarts by itself");
}

#[test]
fn update_and_restart_asks_once_installs_then_restarts_through_the_power_door_with_an_audit_line() {
    let (m, mut h) = up(true);
    reviewed(&m, &mut h, true);
    tap(&mut h, "Update and restart (System update)");
    assert!(has_text(&h.record(), "restart this computer"), "the question names the restart");
    // No: nothing is installed and nothing restarts
    press(&mut h, UiKey::Esc);
    assert_eq!(m.jobs().len(), 1);
    assert_eq!(m.restarts(), 0);
    tap(&mut h, "Update and restart (System update)");
    yes(&mut h);
    assert_eq!(m.jobs()[1], (UpdJob::ComponentsApply, None));
    assert_eq!(m.restarts(), 0, "the restart waits for the install to finish");
    m.finish(Ok("Installed.".into()));
    h.tick(7);
    h.tick(8);
    assert_eq!(m.restarts(), 1);
    let a = m.audited();
    let at = |n: &str| a.iter().position(|x| x.0 == n).unwrap_or_else(|| panic!("no audit line {n}: {a:?}"));
    assert!(at("system.components.apply") < at("power.reboot"), "{a:?}");
    assert!(a.iter().any(|x| x.0 == "power.reboot" && x.1.contains("system update")));
}

#[test]
fn a_failed_install_does_not_restart_and_an_account_that_may_not_restart_is_told_before_anything_is_installed() {
    let (m, mut h) = up(true);
    reviewed(&m, &mut h, true);
    tap(&mut h, "Update and restart (System update)");
    yes(&mut h);
    m.finish(Err("The download did not match; rolled back.".into()));
    h.tick(7);
    h.tick(8);
    assert_eq!(m.restarts(), 0, "a failed install is never followed by a restart");
    assert!(h.app.p.status().unwrap().1.contains("rolled back"), "the failure is said, not hidden");
    let (m, mut h) = up(true);
    m.set_power(false);
    reviewed(&m, &mut h, true);
    tap(&mut h, "Update and restart (System update)");
    assert!(!h.app.p.modal_open(), "no question for something that cannot be done");
    assert_eq!(m.jobs().len(), 1, "nothing was installed");
    assert!(h.app.p.status().unwrap().1.contains("may not restart"));
    // the restart itself refused by the core after a good install: said, not lost
    let (m, mut h) = up(true);
    reviewed(&m, &mut h, true);
    tap(&mut h, "Update and restart (System update)");
    yes(&mut h);
    m.refuse(Some("the power door is closed"));
    m.finish(Ok("Installed.".into()));
    h.tick(7);
    h.tick(8);
    assert_eq!(m.restarts(), 0);
    assert!(h.app.p.status().unwrap().1.contains("Installed") && h.app.p.status().unwrap().1.contains("could not restart"), "{:?}", h.app.p.status());
}

#[test]
fn the_github_tools_are_listed_status_reads_and_the_switch_is_the_cores_asking_tool() {
    let m = MemUpdates::new(true);
    let mut p = UpdatesPanel::new(Box::new(m.clone()));
    let t = p.tool_specs();
    assert!(!t.iter().find(|x| x.name == "github_update_status").unwrap().ask);
    assert!(t.iter().find(|x| x.name == "github_update_set").unwrap().ask);
    assert!(p.run_tool("github_update_status", "{}").unwrap().contains("off") && p.run_tool("github_update_status", "{}").unwrap().contains("meisync/iyakki"));
    assert!(p.run_tool("github_update_set", r#"{"enabled":true}"#).unwrap_err().contains("core"));
    assert!(m.calls().is_empty(), "the page's tool never switches by itself");
}

#[test]
fn the_page_draws_the_layers_the_patch_states_and_the_history_and_a_core_that_did_not_serve_them_is_said() {
    let (m, mut h) = up(true);
    m.set_layers(Some(vec!["core 0.1.0-alpha.15 1a2b3c4 release".into(), "MISMATCH: core is built from commit 1a2b3c4 with profile device".into(), "patch fix: not applied (lost: the device restarted after this patch was stored and a restart did not apply it)".into(), "patch next: pending (next start) (stored; it takes effect when the device restarts)".into(), "history: 2 min ago laptop applied fix to core".into()]));
    tap(&mut h, "System update");
    let l = h.record();
    assert!(has_text(&l, "Layers and patches") && has_text(&l, "core 0.1.0-alpha.15 1a2b3c4 release"));
    assert!(has_text(&l, "patch fix: not applied (lost") && has_text(&l, "patch next: pending (next start)"));
    assert!(has_text(&l, "history: 2 min ago laptop applied fix to core"));
    assert_eq!(m.layer_asks(), vec![true], "the page asks for the history too");
    m.set_layers(None);
    key(&mut h, 's');
    assert!(has_text(&h.record(), "The layer versions were not read from the core"));
}

#[test]
fn the_page_has_a_free_chat_tool_that_says_the_layers_and_the_patch_states() {
    let (m, mut h) = up(true);
    m.set_layers(Some(vec!["core 0.1.0-alpha.15 1a2b3c4 release".into(), "patch fix: applied".into()]));
    let t = h.app.p.tool_specs();
    let spec = t.iter().find(|x| x.name == "layer_versions").expect("layer_versions listed");
    assert!(!spec.ask, "reading changes nothing");
    let said = h.app.p.run_tool("layer_versions", "{}").unwrap();
    assert!(said.contains("patch fix: applied") && said.contains("core 0.1.0-alpha.15"));
    m.set_layers(None);
    assert!(h.app.p.run_tool("layer_versions", "{}").unwrap_err().contains("not read from the core"));
}
