use super::*;


#[test]
fn the_empty_wizard_backend_has_nothing_installed_or_pending() {
    let b = NoWizardBackend;
    assert!(b.installed().is_empty());
    assert!(b.pending().is_empty());
    b.clear_pending("app", "wizard");
    b.audit("what", "detail");
}

#[test]
fn the_empty_wizard_backend_has_no_run_in_progress() {
    let b = NoWizardBackend;
    let run = b.run();
    assert!(run.lock().unwrap().is_none());
}

#[test]
fn the_empty_wizard_env_refuses_checks_and_migrations_with_the_b3_text() {
    let env = NoWizardBackend.env();
    assert_eq!(env.check("disk", "/home/pat").err(), Some(UNAVAILABLE_B3.to_string()));
    let answers = std::collections::BTreeMap::new();
    assert_eq!(env.migrate("ref", None, Some("2"), &answers).err(), Some(UNAVAILABLE_B3.to_string()));
}

#[test]
fn the_no_b3_core_cannot_switch_the_privileged_helper() {
    assert_eq!(VpnManager::set_helper(&NoB3, true).err(), Some(UNAVAILABLE_B3.to_string()));
    assert_eq!(VpnManager::set_helper(&NoB3, false).err(), Some(UNAVAILABLE_B3.to_string()));
}

#[test]
fn the_b3_unavailable_text_is_the_shared_sentence() {
    assert_eq!(UNAVAILABLE_B3, "unavailable: this core does not serve this call");
}
