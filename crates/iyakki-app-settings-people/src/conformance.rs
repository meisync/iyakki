//! The conformance contract of the NOTIFICATIONS page port (owner plan "test to beta", lever 2): ONE body of test that states what a person sees when they choose how loud each
//! source of notes is, run against `MemNotifs` here and against `RealNotifs` (the person's levels in the inbox store, the sources the shell knows) in `iyakki-apps`. The harness
//! and its rules are in `iyakki_ui_sdk::conformance`.
//! Promises: each source the page lists has a name and a label; every source is shown unless the person chose otherwise; a level is kept for that source only, as Quiet, Off
//! and back to Show; a source that is not one is refused in words and changes nothing; the switch that lets the chat model describe camera alerts is off to start with and is kept;
//! the "where to reach me" line is words and says what is set up.
//! HOW to remove: delete this file, its `mod` line, the `conformance` feature and the dev-dependency.

use crate::ports::{Level, NotifsPort};
use iyakki_ui_sdk::conformance::assert_sentence;

pub fn notifs_contract(p: &mut dyn NotifsPort) {
    let rows = p.rows();
    assert!(rows.len() >= 2, "the page lists more than one source: {rows:?}");
    assert!(rows.iter().all(|r| !r.source.is_empty() && !r.label.trim().is_empty()), "each source has a name and a label: {rows:?}");
    assert!(rows.iter().all(|r| r.level == Level::Show), "every source is shown until the person chooses otherwise: {rows:?}");
    let level = |p: &dyn NotifsPort, s: &str| p.rows().into_iter().find(|r| r.source == s).map(|r| r.level).unwrap_or_else(|| panic!("the source {s} is listed"));
    let (a, b) = (rows[0].source.clone(), rows[1].source.clone());

    p.set_level(&a, Level::Quiet).expect("make a source quiet");
    assert_eq!((level(p, &a), level(p, &b)), (Level::Quiet, Level::Show), "a level is kept for that source only");
    p.set_level(&a, Level::Off).expect("switch a source off");
    assert_eq!(level(p, &a), Level::Off, "a source can be switched off");
    p.set_level(&a, Level::Show).expect("show it again");
    assert_eq!(level(p, &a), Level::Show, "a source can be shown again");
    assert_eq!(p.rows().len(), rows.len(), "choosing a level adds no source and drops none");
    assert_sentence("a level for a source that is not one", &p.set_level("no-such-source", Level::Off).expect_err("unknown source"));
    assert!(p.rows().iter().all(|r| r.source != "no-such-source") && p.rows().len() == rows.len(), "a refused level changes nothing");

    assert!(!p.camvision(), "camera alerts are not described by the chat model until the person says so");
    p.set_camvision(true).expect("switch it on");
    assert!(p.camvision(), "the switch is kept");
    p.set_camvision(false).expect("switch it off");
    assert!(!p.camvision(), "and kept off");

    let line = p.reach_line();
    assert!(line.starts_with("Where to reach me:") && line.len() > 30, "the reach line says where the person can be reached: {line:?}");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::MemNotifs;

    /// The contract against the in-memory port (the real run is in `iyakki-apps`: `conformance_real`).
    #[test]
    fn the_notifications_contract_holds_for_the_in_memory_port() {
        notifs_contract(&mut MemNotifs::new(true));
    }
}
