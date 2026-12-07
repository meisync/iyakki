//! The real port of the Hands-off Settings page (F-IDE-105), written first: it lists the person's workspaces from the core (a fresh core has none), opens the
//! Hands-off port of a folder the core listed and of no other, and the panel is in the real registry under Developer, for administrators only.

use super::developer;
use super::tests::world;

#[test]
fn the_real_page_lists_what_the_core_lists_and_opens_no_folder_the_core_did_not_list() {
    let (env, _f) = world("hoff-port", true);
    let mut p = developer::handsoff_port(&env);
    assert_eq!(p.workspaces().unwrap(), vec![], "a core that has no workspace work lists none");
    let e = p.open("/etc").err().expect("a folder the core did not list is refused");
    assert!(e.contains("not in your list"), "{e}");
    let e = p.open("../../..").err().expect("a made-up path is refused");
    assert!(e.contains("not in your list"), "{e}");
}

#[test]
fn the_page_is_in_the_real_registry_for_administrators_and_the_audit_goes_through_the_environment() {
    let (env, _f) = world("hoff-reg", true);
    let reg = super::real_registry(&env);
    let panel = reg.panels().iter().find(|p| p.id() == "handsoff").expect("the Hands-off page has its real panel");
    assert!(panel.gate().admin_only);
    assert_eq!(developer::handsoff_port(&env).is_admin(), env.admin);
}
