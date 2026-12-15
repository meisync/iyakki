//! Lane U2 additions to the Settings adapters (rows F-SDK-460, 640, 641; 2026-12-02): the per-rule packet counts of the Firewall page, read from the engine by
//! the note it counts each rule under. Pure mapping tests: the kernel's own counters need a real firewall (not run here).

use iyakki_fw::ruleset::RuleCount;

use super::firewall_shares::counts_by_rule;

fn c(note: &str, packets: u64) -> RuleCount {
    RuleCount { note: note.into(), packets, bytes: packets * 60 }
}

#[test]
fn the_engines_counts_by_note_become_counts_by_rule_id_and_a_preset_is_not_a_rule() {
    let got = counts_by_rule(&[c("rule 3: office", 12), c("preset ssh", 99), c("rule 1", 0), c("rule 3: office", 5), c("rule x: bad", 7), c("", 2)]);
    assert_eq!(got, vec![(3, 17), (1, 0)], "the same rule under two notes adds up; a preset or an unreadable note is no rule; the order is first seen");
    assert!(counts_by_rule(&[]).is_empty());
}

#[test]
fn the_pairing_line_is_the_old_pages_with_the_address_the_account_and_the_time_left() {
    use super::developer::pairing_line;
    let said = pairing_line(Some("192.168.1.5:7700"), 7700, "admin", 299);
    assert_eq!(said, "On the computer: iyakki dev pair 192.168.1.5:7700 \u{2014} then type this code. The fingerprint above must match what it prints. The computer will act as admin (4:59 left).");
    assert!(pairing_line(None, 7700, "admin", 61).contains("<this device's address>:7700") && pairing_line(None, 7700, "admin", 61).ends_with("(1:01 left)."));
    assert!(pairing_line(None, 7700, "admin", -5).ends_with("(0:00 left)."), "a code that has run out says 0:00, never a minus");
}

#[test]
fn a_firewall_that_is_not_in_force_counts_nothing() {
    use iyakki_app_settings_firewall_shares::ports::FirewallSettingsPort;
    let (env, _f) = super::tests::world("u2-fwcount", true);
    let fw = super::firewall_shares::RealFirewall::new(&env, crate::apps::firewall_sdk::tests::handle(), iyakki_fw::blocked::BlockLog::new());
    assert!(fw.rule_counts().is_empty(), "the made-up backend counts no rule: the page shows no number, never a made-up one");
}
