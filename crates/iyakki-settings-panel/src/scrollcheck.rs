//! The shared scroll check of the Settings areas (F-SDK-870): every area crate's test hands its panels to [`audit`], which shows each one the way the Settings
//! host does (a pane that asks for fingers and for the pointer's place) in a pane too short for it, and drives the page with the SDK's scroll harness
//! (`iyakki_ui_sdk::scrolltest`): the wheel, a trackpad's steps, a finger's drag and the arrow keys. A page that fits the pane has nothing to scroll and is
//! reported as fitting; a page that has a scroll bar must scroll every way.

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::UiEvent;
use iyakki_ui_sdk::scrolltest::{check, host_for, page_probe, Summary};

use crate::SettingsPanel;

/// A panel as the Settings host shows it: fingers and the pointer's place wanted.
pub struct ShownPanel(pub Box<dyn SettingsPanel>);

impl UiApp for ShownPanel {
    fn id(&self) -> &'static str {
        "settings"
    }
    fn title(&self) -> String {
        self.0.title()
    }
    fn wants_touch(&self) -> bool {
        true
    }
    fn wants_hover(&self) -> bool {
        true
    }
    /// The Settings host reads Home, End, Page Up and Page Down for the pages.
    fn wants_all_keys(&self) -> bool {
        true
    }
    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        self.0.event(ev, cx)
    }
    fn view(&mut self, canvas: &mut dyn Canvas, cx: &UiCx) {
        self.0.view(canvas, cx)
    }
}

/// A host around one panel, shown the way the Settings host shows it (for an area test that drives a list of its own page).
pub fn host_of(p: Box<dyn SettingsPanel>, w: u32, h: u32) -> iyakki_ui_sdk::host::Host<ShownPanel> {
    host_for(ShownPanel(p), w, h)
}

/// What one page did.
#[derive(Debug)]
pub struct PageReport {
    pub id: &'static str,
    /// The page has more than the pane shows (a scroll bar was drawn).
    pub overflows: bool,
    /// What the wheel, the trackpad, the finger and the keys found, or the first thing that is wrong.
    pub result: Result<Summary, String>,
}

impl PageReport {
    /// The keys are what failed (the wheel, the trackpad and the finger were all right).
    pub fn keys_failed(&self) -> bool {
        self.result.as_ref().err().is_some_and(|e| e.contains("arrow key"))
    }
}

/// Drive every panel in a pane of `w` by `h`.
pub fn audit(panels: Vec<Box<dyn SettingsPanel>>, w: u32, h: u32) -> Vec<PageReport> {
    panels
        .into_iter()
        .map(|p| {
            let id = p.id();
            let mut host = host_of(p, w, h);
            host.record();
            let l = host.record();
            match page_probe(&l, id) {
                Some(probe) => PageReport { id, overflows: true, result: check(&mut host, &probe) },
                None => PageReport { id, overflows: false, result: Err("fits the pane".into()) },
            }
        })
        .collect()
}

/// The sentences of everything that is wrong in a report (empty: nothing), for an area test's `assert!`.
pub fn problems(reports: &[PageReport]) -> String {
    reports.iter().filter(|r| r.overflows).filter_map(|r| r.result.as_ref().err().map(|e| format!("{}: {e}", r.id))).collect::<Vec<_>>().join("\n")
}

/// How many pages overflowed the pane and scrolled every way (a test asserts a floor, so a pane that stopped overflowing cannot make it vacuous).
pub fn scrolled(reports: &[PageReport]) -> usize {
    reports.iter().filter(|r| r.overflows && r.result.is_ok()).count()
}
