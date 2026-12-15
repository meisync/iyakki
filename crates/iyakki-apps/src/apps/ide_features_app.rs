//! The AI IDE's Features tab as an SDK app (F-IDE-90), with the workspace's Hands-off screen as its second pane (F-IDE-84).
//!
//! WHAT: [`IdeFeaturesApp`] holds a `FeaturesView` over a `FeaturesPort` (the person's feature ledger, asked of the core) and, when the host gave
//! a port, a `HandsOffView` over a `HandsOffPort` (this workspace's Hands-off, asked of the core), under one small tab strip. The IDE hosts it in its
//! own tab row as `MainTab::Features` through the same embedding the Board tab uses, so the IDE keeps its keys and focus rules.
//! The app only draws and routes: every change is asked of the person on the views' own questions and again by the core.
//!
//! The Agents pane (F-IDE-130..135) is the agent inbox: the runs of ALL the person's workspaces with a filter bar, answering in place, any agent's
//! conversation and the workspace switcher (`iyakki_ui_sdk::agentinboxview`); its tab carries the number of runs that wait for the person.
//!
//! HOW TO REMOVE: delete this file and its tests, the `mod` line, `IdeFeaturesTile` in sdk_apps.rs, `MainTab::Features` and its arms in ide.rs / ide_ui.rs.

use iyakki_ui_sdk::agentinbox::AgentsPort;
use iyakki_ui_sdk::agentinboxview::AgentInboxView;
use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::{fit, Canvas, Hit, Role, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::features::{FeaturesError, FeaturesPort};
use iyakki_ui_sdk::featuremapview::FeatureMapView;
use iyakki_ui_sdk::featuresview::FeaturesView;
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::handsoff::HandsOffPort;
use iyakki_ui_sdk::handsoffview::HandsOffView;
use iyakki_ui_sdk::size::TypeRole;
use iyakki_ui_sdk::tokens::{Radius, Space};
use iyakki_ui_sdk::widgets;
use iyakki_ui_sdk::work::WorkPort;
use iyakki_ui_sdk::workview::BackgroundView;

/// The app id of the tile (it has no launcher entry: only the AI IDE hosts it).
pub const ID: &str = "ide-features";
const A_TAB_FEATURES: u32 = 1;
/// The request kind the Features app makes when the person asks to open a workspace of the Background picker (the IDE takes it itself, F-IDE-101).
pub const OPEN_WORKSPACE: &str = "ide.workspace";
/// The action that shows the Hands-off pane (the tab's own; the IDE's workspace menu sends it, F-IDE-96).
pub const A_TAB_HANDSOFF: u32 = 2;
const A_TAB_MAP: u32 = 3;
/// The action that shows the Agents pane, the agent inbox (the tab's own; the IDE's Background chip sends it, F-IDE-130).
pub const A_TAB_AGENTS: u32 = 4;
/// The Work pane's tab (F-SDK-9995).
const A_TAB_WORK: u32 = 5;
const A_FEATURES: u32 = 1_000;
const A_HANDSOFF: u32 = A_FEATURES + iyakki_ui_sdk::featuresview::ACTIONS + 16;
/// The Background line (F-IDE-93) takes the numbers after the Hands-off view's.
const A_BACKGROUND: u32 = A_HANDSOFF + iyakki_ui_sdk::handsoffview::ACTIONS + 16;
const A_MAP: u32 = A_HANDSOFF + 2_000;
/// The agent inbox takes the numbers after the map's.
const A_AGENTS: u32 = A_MAP + 2_000;
/// The Work pane takes the numbers after the inbox's.
const A_WORK: u32 = A_AGENTS + 2_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pane {
    Features,
    HandsOff,
    /// The feature map (F-SDK-7411): the open rows of the workspace's FEATURES.md grouped by what they wait for.
    Map,
    /// The agent inbox (F-IDE-130): every run of every workspace, what waits for the person first.
    Agents,
    /// The Work pane (F-SDK-9995): the person's work items by state, the cards that wait, cancel, pause and retry.
    Work,
}

/// A port for a host that has no ledger: every call says so in a sentence.
struct NoFeatures;
impl FeaturesPort for NoFeatures {
    fn list(&mut self) -> Result<Vec<iyakki_ui_sdk::features::FeatureLine>, FeaturesError> {
        Err(FeaturesError::Unavailable)
    }
    fn detail(&mut self, _id: &str) -> Result<iyakki_ui_sdk::features::FeatureDetail, FeaturesError> {
        Err(FeaturesError::Unavailable)
    }
}

pub struct IdeFeaturesApp {
    features: FeaturesView,
    handsoff: Option<HandsOffView>,
    /// F-IDE-93: how the background work goes, and the Keep switch of this session (None: the host gave no ledger).
    background: Option<BackgroundView>,
    map: Option<FeatureMapView>,
    /// F-IDE-130: the agent inbox (None: the host gave no ledger).
    agents: Option<AgentInboxView>,
    /// F-SDK-9995: the Work pane (None: the host gave no ledger, no tab).
    work: Option<iyakki_ui_sdk::workpane::WorkView>,
    pane: Pane,
}

impl IdeFeaturesApp {
    pub fn new(features: Box<dyn FeaturesPort>, handsoff: Option<Box<dyn HandsOffPort>>) -> IdeFeaturesApp {
        IdeFeaturesApp { features: FeaturesView::new(features, A_FEATURES), handsoff: handsoff.map(|p| HandsOffView::new(p, A_HANDSOFF)), background: None, map: None, agents: None, work: None, pane: Pane::Features }
    }

    /// The app of a tile that has not seen a session yet: it shows the refusal sentence only.
    pub fn empty() -> IdeFeaturesApp {
        IdeFeaturesApp::new(Box::new(NoFeatures), None)
    }

    /// Give the app the core's work ledger for the open session (the workspace's name): the Background line appears when there is work.
    pub fn with_background(mut self, port: Box<dyn WorkPort>, session: &str) -> IdeFeaturesApp {
        self.background = Some(BackgroundView::new(port, A_BACKGROUND, session));
        self
    }

    pub fn background(&mut self) -> Option<&mut BackgroundView> {
        self.background.as_mut()
    }

    /// Add the feature map pane over a port (the core's, which reads the opened workspace's FEATURES.md).
    pub fn with_map(mut self, port: Box<dyn FeaturesPort>) -> IdeFeaturesApp {
        self.map = Some(FeatureMapView::new(port, A_MAP));
        self
    }

    /// Add the agent inbox over a port (the core's work facet for the signed-in person): the Agents tab appears.
    pub fn with_agents(mut self, port: Box<dyn AgentsPort>) -> IdeFeaturesApp {
        self.agents = Some(AgentInboxView::new(port, A_AGENTS));
        self
    }

    /// Add the Work pane over a port (the core's work facet for the signed-in person): the Work tab appears.
    pub fn with_work(mut self, port: Box<dyn WorkPort>) -> IdeFeaturesApp {
        self.work = Some(iyakki_ui_sdk::workpane::WorkView::new(port, A_WORK));
        self
    }

    pub fn work(&mut self) -> Option<&mut iyakki_ui_sdk::workpane::WorkView> {
        self.work.as_mut()
    }

    pub fn agents(&mut self) -> Option<&mut AgentInboxView> {
        self.agents.as_mut()
    }

    pub fn map(&mut self) -> Option<&mut FeatureMapView> {
        self.map.as_mut()
    }

    pub fn pane(&self) -> Pane {
        self.pane
    }

    pub fn features(&mut self) -> Option<&mut FeaturesView> {
        Some(&mut self.features)
    }

    pub fn handsoff(&mut self) -> Option<&mut HandsOffView> {
        self.handsoff.as_mut()
    }

    fn tabs(&self) -> Vec<(String, u32, Pane)> {
        let mut v = vec![("Features".to_string(), A_TAB_FEATURES, Pane::Features)];
        if self.handsoff.is_some() {
            v.push(("Hands-off".to_string(), A_TAB_HANDSOFF, Pane::HandsOff));
        }
        if self.map.is_some() {
            v.push(("Map".to_string(), A_TAB_MAP, Pane::Map));
        }
        if let Some(a) = &self.agents {
            // the badge: how many runs wait for the person (`Agents 2`)
            let b = a.badge();
            v.push((if b.is_empty() { "Agents".to_string() } else { format!("Agents {b}") }, A_TAB_AGENTS, Pane::Agents));
        }
        if self.work.is_some() {
            v.push(("Work".to_string(), A_TAB_WORK, Pane::Work));
        }
        v
    }

    fn draw_tabs(&self, c: &mut dyn Canvas, cx: &UiCx, area: Rect) {
        let th = cx.colors();
        let m = cx.metrics();
        let tabs = self.tabs();
        let gap = m.gap(Space::Sm);
        let w = ((area.w - gap * (tabs.len() as f32 - 1.0)) / tabs.len() as f32).min(m.em(9.0));
        for (i, (label, action, pane)) in tabs.into_iter().enumerate() {
            let r = Rect::new(area.x + i as f32 * (w + gap), area.y, w, m.min_target());
            let on = self.pane == pane;
            widgets::surface(c, th, &m, r, if on { th.accent } else { th.button }, Radius::Md, false);
            let size = m.size(TypeRole::Label);
            let ink = if on { iyakki_ui_sdk::skins::label_on(th, th.accent) } else { th.text };
            let shown = fit(c, size, &label, TextStyle::Bold, (r.w - m.gap(Space::Sm)).max(0.0));
            let tw = c.measure(size, &shown, TextStyle::Bold);
            c.text(r.x + ((r.w - tw) / 2.0).max(0.0), r.y + ((r.h - size) / 2.0).max(0.0), size, ink, &shown, TextStyle::Bold);
            c.hit(r, Hit { action, name: label, role: Role::Tab, ..Default::default() });
        }
    }
}

impl UiApp for IdeFeaturesApp {
    fn id(&self) -> &'static str {
        ID
    }

    fn title(&self) -> String {
        "FEATURES".into()
    }

    fn wants_keyboard(&self) -> bool {
        match self.pane {
            Pane::Features => self.features.wants_keyboard(),
            Pane::HandsOff => self.handsoff.as_ref().is_some_and(|h| h.wants_keyboard()),
            Pane::Map => false,
            Pane::Agents => self.agents.as_ref().is_some_and(|a| a.wants_keyboard()),
            Pane::Work => false,
        }
    }

    /// F-IDE-101: the folder of the workspace the person asked to open from the Background picker, for the IDE that hosts this app.
    fn take_request(&mut self) -> Option<(String, String)> {
        // F-IDE-132: the agent inbox's switcher asks the same of the IDE
        let from_inbox = self.agents.as_mut().and_then(|a| a.take_open());
        from_inbox.or_else(|| self.background.as_mut().and_then(|b| b.take_open())).map(|f| (OPEN_WORKSPACE.to_string(), f))
    }

    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        if let Some(b) = self.background.as_mut() {
            match ev {
                UiEvent::Tick => b.tick(),
                UiEvent::Action(a) if b.owns(*a) => {
                    b.action(*a);
                    return Flow::Stay;
                }
                _ => {}
            }
        }
        // F-IDE-130: the inbox reads the core on the tick whichever pane shows, so the tab's badge is right
        if let (Some(a), UiEvent::Tick) = (self.agents.as_mut(), ev) {
            if self.pane != Pane::Agents {
                a.tick();
            }
        }
        match ev {
            UiEvent::Action(A_TAB_AGENTS) if self.agents.is_some() => self.pane = Pane::Agents,
            UiEvent::Action(A_TAB_WORK) if self.work.is_some() => self.pane = Pane::Work,
            UiEvent::Action(A_TAB_FEATURES) => self.pane = Pane::Features,
            UiEvent::Action(A_TAB_HANDSOFF) if self.handsoff.is_some() => self.pane = Pane::HandsOff,
            UiEvent::Action(A_TAB_MAP) if self.map.is_some() => self.pane = Pane::Map,
            _ => match self.pane {
                Pane::Features => match ev {
                    UiEvent::Tick => self.features.tick(),
                    UiEvent::Wheel(d) => self.features.wheel(*d),
                    UiEvent::Text(t) => {
                        self.features.text(t);
                    }
                    UiEvent::Key(k) => {
                        self.features.key(*k);
                    }
                    UiEvent::Action(a) if self.features.owns(*a) => {
                        self.features.action(*a);
                    }
                    _ => {}
                },
                Pane::Agents => {
                    let Some(a) = self.agents.as_mut() else { return Flow::Stay };
                    match ev {
                        UiEvent::Tick => a.tick(),
                        UiEvent::Wheel(d) => a.wheel(*d),
                        UiEvent::Text(t) => a.text(t),
                        // the inbox takes the keys it uses; an Esc it does not use goes back to the list of features
                        UiEvent::Key(k) if a.key(*k) => {}
                        UiEvent::Key(UiKey::Esc) => self.pane = Pane::Features,
                        UiEvent::Action(n) if a.owns(*n) => {
                            a.action(*n);
                        }
                        _ => {}
                    }
                }
                Pane::Work => {
                    let Some(w) = self.work.as_mut() else { return Flow::Stay };
                    match ev {
                        UiEvent::Tick => w.tick(),
                        UiEvent::Key(k) if w.key(*k) => {}
                        UiEvent::Key(UiKey::Esc) => self.pane = Pane::Features,
                        UiEvent::Action(a) if w.owns(*a) => {
                            w.action(*a);
                        }
                        _ => {}
                    }
                }
                Pane::Map => {
                    let Some(m) = self.map.as_mut() else { return Flow::Stay };
                    match ev {
                        UiEvent::Tick => m.tick(),
                        UiEvent::Wheel(d) => m.wheel(*d),
                        UiEvent::Key(k) if m.key(*k) => {}
                        UiEvent::Key(UiKey::Esc) => self.pane = Pane::Features,
                        UiEvent::Action(a) if m.owns(*a) => {
                            m.action(*a);
                        }
                        _ => {}
                    }
                }
                Pane::HandsOff => {
                    let Some(h) = self.handsoff.as_mut() else { return Flow::Stay };
                    match ev {
                        UiEvent::Tick => h.tick(),
                        UiEvent::Wheel(d) => h.wheel(*d),
                        UiEvent::Text(t) => {
                            h.text(t);
                        }
                        // the view takes the keys it uses (typing a namespace); an Esc it does not use goes back to the list
                        UiEvent::Key(k) if h.key(*k) => {}
                        UiEvent::Key(UiKey::Esc) => self.pane = Pane::Features,
                        UiEvent::Action(a) if h.owns(*a) => {
                            h.action(*a);
                        }
                        _ => {}
                    }
                }
            },
        }
        Flow::Stay
    }

    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let th = cx.colors();
        let m = cx.metrics();
        c.gradient(Rect::new(0.0, 0.0, w, h), th.bg_top, th.bg_bottom);
        let g = m.gutter();
        let mut rest = Rect::new(g, g, (w - 2.0 * g).max(0.0), (h - 2.0 * g).max(0.0));
        // F-IDE-93: the Background line sits above the tabs and takes no room while there is no background work
        if let Some(b) = self.background.as_mut() {
            let bh = b.height(&m);
            if bh > 0.0 {
                let (strip, r) = rest.split_top(bh);
                b.draw(c, th, &m, strip);
                rest = r;
            }
        }
        if self.tabs().len() > 1 {
            let (tabs, r) = rest.split_top(m.min_target() + m.gap(Space::Sm));
            self.draw_tabs(c, cx, tabs);
            rest = r;
        }
        match self.pane {
            Pane::Features => {
                self.features.tick();
                self.features.draw(c, th, &m, rest);
            }
            Pane::HandsOff => {
                if let Some(h) = self.handsoff.as_mut() {
                    h.tick();
                    h.draw(c, th, &m, rest);
                }
            }
            Pane::Map => {
                if let Some(v) = self.map.as_mut() {
                    v.draw(c, th, &m, rest);
                }
            }
            Pane::Agents => {
                if let Some(a) = self.agents.as_mut() {
                    a.draw(c, th, &m, rest);
                }
            }
            Pane::Work => {
                if let Some(w) = self.work.as_mut() {
                    w.tick();
                    w.draw(c, th, &m, rest);
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "ide_features_app_tests.rs"]
mod tests;
