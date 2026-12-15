//! Settings -> Security (F-PQ-03, D-PQ-4): one line `Post-quantum key exchange: on` per endpoint, a switch per endpoint for administrators, and the chat tools
//! `security_pq_status` (read only) and `security_pq_set` (asks). On the in-memory fake: nothing here ran on a real peer.

use super::kit_tests::*;
use crate::ports::*;
use crate::security::SecurityPanel;
use iyakki_settings_panel::SettingsPanel;
use iyakki_ui_sdk::canvas::Role;
use iyakki_ui_sdk::list::{DisplayList, Op};

fn hit(l: &DisplayList, name: &str) -> Option<Role> {
    l.ops.iter().find_map(|o| if let Op::Hit(_, x) = o { (x.name == name && x.action != 0).then_some(x.role) } else { None })
}

#[test]
fn every_endpoint_has_a_line_and_a_switch_that_reads_on_by_default() {
    let m = MemSecurity::new(true);
    let mut h = host(SecurityPanel::new(Box::new(m.clone())), TALL);
    let l = h.record();
    for label in ["Relay", "Remote access", "Connector"] {
        assert_eq!(hit(&l, label), Some(Role::Switch), "{label}: {:?}", names(&l));
    }
    assert!(has_text(&l, "Post-quantum key exchange: on"), "{:?}", l.texts());
    assert!(!has_text(&l, "Post-quantum key exchange: off"));
}

#[test]
fn an_administrator_turns_one_endpoint_off_and_the_line_and_the_audit_say_so() {
    let m = MemSecurity::new(true);
    let mut h = host(SecurityPanel::new(Box::new(m.clone())), TALL);
    tap(&mut h, "Remote access");
    let l = h.record();
    assert!(has_text(&l, "Post-quantum key exchange: off"), "{:?}", l.texts());
    assert!(!m.rows().unwrap().iter().find(|r| r.endpoint == "remote").unwrap().on);
    assert!(m.rows().unwrap().iter().filter(|r| r.endpoint != "remote").all(|r| r.on), "only the tapped endpoint changed");
    assert_eq!(m.audited(), [("settings.security".to_string(), "remote off".to_string())], "names only");
    tap(&mut h, "Remote access");
    assert!(m.rows().unwrap().iter().all(|r| r.on));
}

#[test]
fn a_person_who_is_not_an_administrator_reads_but_cannot_switch() {
    let m = MemSecurity::new(false);
    let mut h = host(SecurityPanel::new(Box::new(m.clone())), TALL);
    tap(&mut h, "Relay");
    let l = h.record();
    assert!(has_text(&l, "Only administrators can change this."), "{:?}", l.texts());
    assert!(m.rows().unwrap().iter().all(|r| r.on));
    assert_eq!(m.audited(), [("settings.denied".to_string(), "Security".to_string())]);
}

#[test]
fn a_fallback_is_named_in_words_without_an_address() {
    let m = MemSecurity::new(true);
    m.set_counts("link", 5, 3, 2, 2, "X25519");
    let mut h = host(SecurityPanel::new(Box::new(m)), TALL);
    let l = h.record();
    assert!(has_text(&l, "the other side did not offer it on 2 connections"), "{:?}", l.texts());
    assert!(has_text(&l, "last connection X25519"), "{:?}", l.texts());
    for t in l.texts() {
        assert!(!t.contains("127.") && !t.contains("BEGIN"), "{t}");
    }
}

#[test]
fn the_status_tool_reads_and_changes_nothing_and_the_set_tool_asks_and_obeys() {
    let m = MemSecurity::new(true);
    let mut p = SecurityPanel::new(Box::new(m.clone()));
    let specs = p.tool_specs();
    let status = specs.iter().find(|s| s.name == "security_pq_status").expect("status tool");
    let set = specs.iter().find(|s| s.name == "security_pq_set").expect("set tool");
    assert!(!status.ask && set.ask, "reading is free, switching asks");
    let said = p.run_tool("security_pq_status", "{}").unwrap();
    assert!(said.contains("Relay: Post-quantum key exchange: on") && said.contains("Remote access: Post-quantum key exchange: on"), "{said}");
    assert!(m.audited().is_empty());
    assert!(p.run_tool("security_pq_set", r#"{"endpoint":"relay","on":false}"#).is_ok());
    assert!(!m.rows().unwrap().iter().find(|r| r.endpoint == "relay").unwrap().on);
    assert!(p.run_tool("security_pq_status", "{}").unwrap().contains("Relay: Post-quantum key exchange: off"));
    assert!(p.run_tool("security_pq_set", r#"{"endpoint":"nothing","on":true}"#).unwrap_err().contains("no endpoint"));
    assert!(p.run_tool("security_pq_set", r#"{"on":true}"#).is_err(), "an endpoint is needed");
    assert!(p.run_tool("security_pq_nothing", "{}").is_err());
}

#[test]
fn the_set_tool_is_refused_for_a_person_who_is_not_an_administrator() {
    let m = MemSecurity::new(false);
    let mut p = SecurityPanel::new(Box::new(m.clone()));
    assert!(p.run_tool("security_pq_set", r#"{"endpoint":"relay","on":false}"#).unwrap_err().contains("administrators"));
    assert!(m.rows().unwrap().iter().all(|r| r.on));
}

#[test]
fn the_page_is_listed_with_its_words_and_a_summary() {
    assert!(crate::PAGES.contains(&"security"));
    assert!(crate::TITLES.contains(&("security", "Security")));
    assert!(crate::KEYWORDS.iter().any(|(p, w)| *p == "security" && w.contains("post-quantum")));
    let p = SecurityPanel::new(Box::new(MemSecurity::new(true)));
    assert_eq!(p.id(), "security");
    assert_eq!(p.summary().as_deref(), Some("Post-quantum key exchange on for 3 of 3 endpoints"));
    assert!(crate::panels().iter().any(|p| p.id() == "security"));
}

#[test]
fn the_page_fits_at_every_size_and_at_three_times_the_text() {
    draw_at_all_sizes(&|| SecurityPanel::new(Box::new(MemSecurity::new(true))));
    for size in [(360, 740), (800, 480), (1280, 720)] {
        for scale in [1.0, 3.0] {
            let mut h = scaled(SecurityPanel::new(Box::new(MemSecurity::new(true))), size, scale);
            let l = h.record();
            for o in &l.ops {
                if let Op::Hit(r, x) = o {
                    if x.action != 0 {
                        assert!(r.x >= -0.5 && r.x + r.w <= size.0 as f32 + 0.5, "{size:?} {scale}x: {} runs off the side", x.name);
                    }
                }
            }
        }
    }
}
