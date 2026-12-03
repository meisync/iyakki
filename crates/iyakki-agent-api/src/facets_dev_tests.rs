use super::*;
use iyakki_sec::policy::Role;

fn err_of<T>(r: Result<T, String>) -> String {
    match r {
        Err(e) => e,
        Ok(_) => panic!("expected the default to refuse"),
    }
}

#[test]
fn the_unavailable_answer_for_developer_mode_has_its_exact_words() {
    assert_eq!(UNAVAILABLE_DEV, "unavailable: this core does not serve this call");
}

#[test]
fn a_core_without_developer_mode_has_no_pairing_and_no_keys() {
    let d = NoDev;
    assert!(d.pairing().is_none());
    assert!(d.keys().is_empty());
    assert!(d.paired_computer("laptop").is_none());
    assert!(d.api_scopes("laptop").is_empty());
    assert!(d.core_scopes("laptop").is_empty());
    assert!(!d.core_enabled());
    assert!(!d.is_on());
    assert_eq!(d.now(), 0);
    assert_eq!(d.status_text(), "");
    assert!(d.activity(5).is_empty());
}

#[test]
fn a_core_without_developer_mode_refuses_every_change_to_pairing() {
    let d = NoDev;
    let admin = Role::Admin.template();
    assert_eq!(err_of(d.start_pairing(&admin, "amy")), UNAVAILABLE_DEV);
    assert_eq!(err_of(d.remove_pairing(&admin, "amy", "laptop")), UNAVAILABLE_DEV);
    assert_eq!(err_of(d.set_api_scope(&admin, "amy", "laptop", "files", true)), UNAVAILABLE_DEV);
    assert_eq!(err_of(d.set_core_scope(&admin, "amy", "laptop", "files", true)), UNAVAILABLE_DEV);
    assert_eq!(err_of(d.set_core_enabled(&admin, "amy", true)), UNAVAILABLE_DEV);
    assert_eq!(err_of(d.enable(&admin, "amy", 1)), UNAVAILABLE_DEV);
    assert_eq!(err_of(d.extend(&admin, "amy", 1)), UNAVAILABLE_DEV);
    assert_eq!(err_of(d.disable(&admin, "amy")), UNAVAILABLE_DEV);
    d.cancel_pairing();
}

#[test]
fn a_core_without_developer_mode_has_no_trust_shell_or_restart_grants() {
    let d = NoDev;
    let admin = Role::Admin.template();
    assert!(d.trusted_list().is_empty());
    assert!(d.shell_pending().is_empty());
    assert!(d.shell_auto_list().is_empty());
    assert!(d.restart_grant_list().is_empty());
    assert!(!d.restart_grant_active("laptop"));
    assert_eq!(err_of(d.shell_deny(&admin, "amy", "laptop")), UNAVAILABLE_DEV);
    assert_eq!(err_of(d.shell_end(&admin, "amy", "laptop")), UNAVAILABLE_DEV);
    assert_eq!(err_of(d.restart_grant_off(&admin, "amy", "laptop")), UNAVAILABLE_DEV);
}

#[test]
fn a_core_without_developer_mode_has_no_relay_and_no_sessions() {
    let d = NoDev;
    assert!(d.sessions().is_empty());
    assert_eq!(d.end_sessions_of("laptop"), 0);
    assert!(d.cert_fingerprint().is_none());
    assert!(!d.relay_enabled());
    assert_eq!(d.relay_url(), "");
    assert_eq!(d.relay_summary(), "");
    assert_eq!(d.relay_pin(), "");
    assert!(!d.network_wide());
    assert_eq!(d.fw_want(), FwWant::default());
}

#[test]
fn a_core_without_developer_mode_refuses_the_relay_and_firewall_changes() {
    let d = NoDev;
    let admin = Role::Admin.template();
    assert_eq!(err_of(d.set_relay_enabled(&admin, "amy", true)), UNAVAILABLE_DEV);
    assert_eq!(err_of(d.set_relay_pin(&admin, "amy", "")), UNAVAILABLE_DEV);
    assert_eq!(err_of(d.set_network_wide(&admin, "amy", true)), UNAVAILABLE_DEV);
    assert_eq!(err_of(d.allow_peer(&admin, "amy", "192.0.2.1")), UNAVAILABLE_DEV);
    assert_eq!(err_of(d.allow_pairing_through_firewall(&admin, "amy")), UNAVAILABLE_DEV);
}

#[test]
fn a_core_without_developer_mode_has_no_paired_devices_to_deploy_to() {
    assert!(NoDev.paired_devices("amy").is_empty());
}

#[test]
fn a_dev_device_serialises_to_its_exact_json() {
    let d = DevDevice { name: "laptop".into(), host: "192.0.2.1".into(), port: 22 };
    assert_eq!(serde_json::to_string(&d).unwrap(), r#"{"name":"laptop","host":"192.0.2.1","port":22}"#);
}

#[test]
fn a_dev_device_reads_back_equal_to_what_was_written() {
    let d = DevDevice { name: "laptop".into(), host: "192.0.2.1".into(), port: 8443 };
    let back: DevDevice = serde_json::from_str(&serde_json::to_string(&d).unwrap()).unwrap();
    assert_eq!(back, d);
}

#[test]
fn a_dev_device_port_past_sixteen_bits_is_refused() {
    assert!(serde_json::from_str::<DevDevice>(r#"{"name":"a","host":"192.0.2.1","port":70000}"#).is_err());
    let top: DevDevice = serde_json::from_str(r#"{"name":"a","host":"192.0.2.1","port":65535}"#).unwrap();
    assert_eq!(top.port, 65535);
}

#[test]
fn two_dev_devices_differ_when_any_field_differs() {
    let a = DevDevice { name: "laptop".into(), host: "192.0.2.1".into(), port: 22 };
    let mut b = a.clone();
    assert_eq!(a, b);
    b.port = 23;
    assert_ne!(a, b);
}
