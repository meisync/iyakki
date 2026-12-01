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
    let l = h.record();
    assert!(has_text(&l, "Installed: IYAKKI 0.1.0 (desktop)") && has_text(&l, "Kept before it: IYAKKI 0.0.9"));
    assert!(has_text(&l, "IYAKKI 0.2.0 (desktop, signed)") && has_text(&l, "Changes the kernel.") && has_text(&l, "Needs your yes: another variant."));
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
    assert!(has_text(&l, "WRONG signature") && has_text(&l, "Cannot be installed: it is for another computer"));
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

#[test]
fn a_person_who_is_not_an_administrator_changes_nothing() {
    let (m, mut h) = up(false);
    for c in ['i', 'r', 'f', 'b', 'd', 'c', 'm', 't', 'u', 'g', 'v'] {
        key(&mut h, c);
        assert!(!h.app.p.modal_open(), "{c}");
        assert!(h.app.p.status().unwrap().1.contains("Only an administrator"), "{c}");
    }
    assert!(m.jobs().is_empty() && m.audited().is_empty() && m.calls().is_empty());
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
    assert!(has_text(&l, "2 components change") && has_text(&l, "Nothing is downloaded until you say yes"));
    assert_eq!(m.jobs().len(), 1, "no apply before the yes");
    press(&mut h, UiKey::Enter);
    assert_eq!(m.jobs()[1], (UpdJob::ComponentsApply, None));
    assert_eq!(m.audited().last().unwrap().0, "system.components.apply");
}

#[test]
fn waiting_setup_steps_are_listed_and_the_button_sends_the_person_to_the_setup_page() {
    let (m, mut h) = up(true);
    assert!(!has_text(&h.record(), "Setup steps waiting"));
    m.set_wizards(&["notes - Set up notes (install)"]);
    let l = h.record();
    assert!(has_text(&l, "Setup steps waiting") && has_text(&l, "notes - Set up notes"));
    tap(&mut h, "Answer setup steps");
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
