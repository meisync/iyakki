use super::*;

#[test]
fn severity_name_low() {
    assert_eq!(Severity::Low.name(), "low");
}

#[test]
fn severity_name_normal() {
    assert_eq!(Severity::Normal.name(), "normal");
}

#[test]
fn severity_name_high() {
    assert_eq!(Severity::High.name(), "high");
}

#[test]
fn severity_name_critical() {
    assert_eq!(Severity::Critical.name(), "critical");
}

#[test]
fn severity_parse_low() {
    assert_eq!(Severity::parse("low"), Some(Severity::Low));
}

#[test]
fn severity_parse_normal() {
    assert_eq!(Severity::parse("normal"), Some(Severity::Normal));
}

#[test]
fn severity_parse_high() {
    assert_eq!(Severity::parse("high"), Some(Severity::High));
}

#[test]
fn severity_parse_critical() {
    assert_eq!(Severity::parse("critical"), Some(Severity::Critical));
}

#[test]
fn severity_parse_unknown() {
    assert_eq!(Severity::parse("unknown"), None);
}

#[test]
fn severity_parse_case_insensitive() {
    assert_eq!(Severity::parse("LOW"), Some(Severity::Low));
}

#[test]
fn role_sel_approver_name() {
    let role = RoleSel::Approver("env1".to_string());
    match role {
        RoleSel::Approver(name) => assert_eq!(name, "env1"),
        _ => panic!("Expected Approver variant"),
    }
}

#[test]
fn role_sel_group_name() {
    let role = RoleSel::Group("group1".to_string());
    match role {
        RoleSel::Group(name) => assert_eq!(name, "group1"),
        _ => panic!("Expected Group variant"),
    }
}

#[test]
fn recipients_people() {
    let rec = Recipients::People(vec!["user1".to_string(), "user2".to_string()]);
    match rec {
        Recipients::People(users) => {
            assert_eq!(users.len(), 2);
            assert_eq!(users[0], "user1");
            assert_eq!(users[1], "user2");
        }
        _ => panic!("Expected People variant"),
    }
}

#[test]
fn recipients_roles() {
    let rec = Recipients::Roles(vec![RoleSel::TenantAdmin, RoleSel::TeamAdmin]);
    match rec {
        Recipients::Roles(roles) => {
            assert_eq!(roles.len(), 2);
            assert_eq!(roles[0], RoleSel::TenantAdmin);
            assert_eq!(roles[1], RoleSel::TeamAdmin);
        }
        _ => panic!("Expected Roles variant"),
    }
}
