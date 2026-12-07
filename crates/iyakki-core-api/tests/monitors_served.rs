//! F-SDK-7498 (lane W4-W2, 2026-12-02, D-1202-9, test first): the monitors facet can say whether the core serves it. `NoMonitors` (a core that does not serve the
//! facet) says no, so a page can tell "the core did not serve this" from "no screen answers over DDC/CI"; an implementation that answers keeps the default
//! `true` (additive: no existing call changed). To remove: this file, `Monitors::served` and the override in `NoMonitors`.

use iyakki_core_api::{MonitorInfo, Monitors, NoMonitors};

struct Screens;

impl Monitors for Screens {
    fn list(&self) -> Vec<MonitorInfo> {
        Vec::new()
    }
    fn choose(&self, _id: Option<&str>) -> Result<(), String> {
        Ok(())
    }
    fn set_brightness(&self, percent: u8) -> Result<u8, String> {
        Ok(percent)
    }
}

#[test]
fn a_core_without_the_facet_says_it_does_not_serve_it_and_one_that_answers_does_even_with_no_screen() {
    assert!(!NoMonitors.served());
    assert!(Screens.served(), "a served facet with no screen is served and empty: that is the 'none answers' case");
    assert!(NoMonitors.list().is_empty() && Screens.list().is_empty(), "both lists are empty: only `served` tells them apart");
}
