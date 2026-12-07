//! F-SDK-2900 (lane W9, test first): the Fleet page runs its tools through `SettingsPanel::run_tool` over the in-memory port. Reads answer at once; a
//! change goes through the same port call as the page's key and only an administrator makes it; a join code is never said to the assistant.

use super::kit_tests::*;
use crate::fleet::FleetPanel;
use crate::ports::*;
use iyakki_settings_panel::SettingsPanel;

#[test]
fn the_host_reads_the_fleet_and_changes_it_through_the_port_for_an_administrator() {
    let m = MemFleet::new();
    m.set_view(MemFleet::workshop());
    let mut h = host(FleetPanel::new(Box::new(m.clone())), TALL);
    let p = &mut h.app.p;
    assert!(p.runs_tools());
    let st = p.run_tool("fleet_status", "{}").unwrap();
    assert!(st.contains("workshop") && st.contains("ask me each time"), "{st}");
    let work = p.run_tool("fleet_work", "{}").unwrap();
    assert!(work.contains("Run the tests") && work.contains("Build the docs"), "{work}");
    p.run_tool("fleet_receive", r#"{"id":"i1","accept":true}"#).unwrap();
    assert!(matches!(m.acts().last(), Some(FleetAct::Decide(id, true)) if id == "i1"));
    p.run_tool("fleet_pair", r#"{"action":"refuse","id":"r1"}"#).unwrap();
    assert!(matches!(m.acts().last(), Some(FleetAct::Refuse(id)) if id == "r1"));
    p.run_tool("fleet_leave", r#"{"fleet":"f1"}"#).unwrap();
    assert!(matches!(m.acts().last(), Some(FleetAct::Leave(f)) if f == "f1"));
    assert!(p.run_tool("fleet_assign", r#"{"member":"m2","title":"x"}"#).is_err(), "work is sent from the page");
    assert!(p.run_tool("fleet_pair", r#"{"action":"dance"}"#).is_err());
    assert!(p.run_tool("nothing", "{}").is_err());
}

#[test]
fn a_person_who_is_not_an_administrator_reads_the_fleet_but_changes_nothing() {
    let m = MemFleet::new();
    m.set_view(MemFleet::workshop());
    m.set_admin(false);
    let mut h = host(FleetPanel::new(Box::new(m.clone())), TALL);
    let p = &mut h.app.p;
    assert!(p.run_tool("fleet_status", "{}").is_ok());
    let who = p.run_tool("fleet_leave", r#"{"fleet":"f1"}"#).unwrap_err();
    assert!(who.contains("administrator"), "{who}");
    assert!(m.acts().is_empty(), "nothing reaches the port");
}
