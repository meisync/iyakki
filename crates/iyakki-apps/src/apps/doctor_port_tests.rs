//! Tests of the DOCTOR port's conversions from the shared findings to the tile's own types.

use super::*;
use iyakki_shared::doctor::{Action, Finding, Fix, Severity};
use iyakki_tile_api::doctor as api;

fn finding(severity: Severity, fix: Option<Fix>) -> Finding {
    Finding { id: "rule-test", severity, text: "The firewall is off.".into(), detail: "port 22".into(), fix }
}

#[test]
fn each_severity_maps_to_the_same_level_in_the_tile() {
    assert!(matches!(to_severity(Severity::Problem), api::Severity::Problem));
    assert!(matches!(to_severity(Severity::Warning), api::Severity::Warning));
    assert!(matches!(to_severity(Severity::Note), api::Severity::Note));
}

#[test]
fn a_finding_without_a_fix_keeps_its_id_words_and_has_no_fix() {
    let out = to_finding(&finding(Severity::Warning, None));
    assert_eq!(out.id, "rule-test");
    assert_eq!(out.text, "The firewall is off.");
    assert_eq!(out.detail, "port 22");
    assert!(matches!(out.severity, api::Severity::Warning));
    assert!(out.fix.is_none());
}

#[test]
fn a_settings_fix_keeps_its_button_words_and_the_settings_item() {
    let fix = Fix { label: "Open firewall", action: Action::Settings("tab:firewall") };
    let out = to_finding(&finding(Severity::Problem, Some(fix)));
    let f = out.fix.expect("the fix is kept");
    assert_eq!(f.label, "Open firewall");
    assert!(matches!(f.action, api::FixAction::Settings("tab:firewall")));
}

#[test]
fn the_developer_mode_fix_maps_to_its_own_action() {
    let fix = Fix { label: "Extend developer mode", action: Action::ExtendDeveloperMode };
    let out = to_finding(&finding(Severity::Note, Some(fix)));
    let f = out.fix.expect("the fix is kept");
    assert_eq!(f.label, "Extend developer mode");
    assert!(matches!(f.action, api::FixAction::ExtendDeveloperMode));
}
