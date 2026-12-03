//! Tests of the permission request payload (the id the popup and the INBOX send back) in `permission.rs`.

use super::*;

fn need(flow: &str, run: &str, node: &str, perm: &str) -> PermissionNeed {
    PermissionNeed {
        flow_id: flow.into(),
        flow_name: "Door".into(),
        run_id: run.into(),
        node_id: node.into(),
        node_title: "Snap".into(),
        permission: perm.into(),
        message: "m".into(),
        blocked: false,
    }
}

#[test]
fn payload_joins_run_node_permission_and_flow() {
    assert_eq!(payload(&need("f1", "r9", "n3", "camera")), "r9|n3|camera|f1");
}

#[test]
fn payload_for_unattended_camera() {
    assert_eq!(payload(&need("f1", "r9", "n3", "camera_unattended")), "r9|n3|camera_unattended|f1");
}

#[test]
fn payload_ignores_flow_name_and_title() {
    let mut n = need("f1", "r9", "n3", "camera");
    n.flow_name = "Other".into();
    n.node_title = "Other".into();
    assert_eq!(payload(&n), "r9|n3|camera|f1");
}

#[test]
fn payload_ignores_blocked_flag() {
    let mut n = need("f1", "r9", "n3", "camera");
    n.blocked = true;
    assert_eq!(payload(&n), "r9|n3|camera|f1");
}

#[test]
fn payload_of_empty_fields_is_three_separators() {
    assert_eq!(payload(&need("", "", "", "")), "|||");
}

#[test]
fn parts_reads_the_four_fields_back() {
    assert_eq!(parts("r9|n3|camera|f1"), Some(("r9".to_string(), "n3".to_string(), "camera".to_string(), "f1".to_string())));
}

#[test]
fn parts_of_three_fields_is_none() {
    assert_eq!(parts("a|b|c"), None);
}

#[test]
fn parts_of_one_field_is_none() {
    assert_eq!(parts("r9"), None);
}

#[test]
fn parts_of_empty_text_is_none() {
    assert_eq!(parts(""), None);
}

#[test]
fn parts_keeps_extra_separators_in_the_last_field() {
    assert_eq!(parts("a|b|c|d|e"), Some(("a".to_string(), "b".to_string(), "c".to_string(), "d|e".to_string())));
}

#[test]
fn parts_allows_empty_middle_fields() {
    assert_eq!(parts("a||c|d"), Some(("a".to_string(), "".to_string(), "c".to_string(), "d".to_string())));
}

#[test]
fn parts_of_all_separators_gives_four_empty_fields() {
    assert_eq!(parts("|||"), Some(("".to_string(), "".to_string(), "".to_string(), "".to_string())));
}

#[test]
fn payload_then_parts_gives_back_run_node_permission_and_flow() {
    let p = payload(&need("f1", "r9", "n3", "camera"));
    assert_eq!(parts(&p), Some(("r9".to_string(), "n3".to_string(), "camera".to_string(), "f1".to_string())));
}

#[test]
fn flow_id_with_a_separator_is_kept_whole_on_read_back() {
    let p = payload(&need("f|1", "r9", "n3", "camera"));
    assert_eq!(parts(&p), Some(("r9".to_string(), "n3".to_string(), "camera".to_string(), "f|1".to_string())));
}
