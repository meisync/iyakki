//! The phone's one SDK app (EXPERIMENTAL, F-MOB-181, F-MOB-188): the AI IDE's inbox as before, and, when the view is opened with tiles, a menu
//! of three tiles (AI IDE, Workspaces, Features) in front of it. Without tiles it IS the AI IDE app, step for step (`PhoneView::new`). Back
//! inside a tile goes up one step, from the top of a tile to the menu, from the menu out of the view.

use crate::browse_app::BrowseApp;
use crate::features_app::FeaturesApp;
use crate::ide::{IdePhoneApp, ID};
use crate::remote::{RemoteAgents, Shared};
use crate::remote_browse::RemoteBrowse;
use iyakki_ui_sdk::agentinboxview::AgentInboxView;
use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::size::Metrics;
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::widgets::{self};

const A_MENU: u32 = 5_000;
const A_BROWSE: u32 = 6_000;
const A_FEATURES: u32 = 7_000;
const TILES: [(&str, u32); 3] = [("AI IDE", 0), ("Workspaces", 1), ("Features", 2)];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tab {
    Menu,
    Ide,
    Spaces,
    Features,
}

pub struct PhoneShell {
    ide: IdePhoneApp,
    browse: BrowseApp,
    features: FeaturesApp,
    tab: Tab,
    tiles: bool,
}

impl PhoneShell {
    pub fn new(link: Shared, tiles: bool) -> PhoneShell {
        PhoneShell {
            ide: IdePhoneApp::new(Box::new(RemoteAgents::new(link.clone()))),
            browse: BrowseApp::new(RemoteBrowse::new(link.clone()), A_BROWSE),
            features: FeaturesApp::new(RemoteBrowse::new(link), A_FEATURES),
            tab: if tiles { Tab::Menu } else { Tab::Ide },
            tiles,
        }
    }

    pub fn inbox(&mut self) -> &mut AgentInboxView {
        self.ide.inbox()
    }

    pub fn take_open(&mut self) -> Option<String> {
        self.ide.take_open()
    }

    /// Which tile is showing (`menu`, `ide`, `workspaces`, `features`).
    pub fn tab(&self) -> &'static str {
        match self.tab {
            Tab::Menu => "menu",
            Tab::Ide => "ide",
            Tab::Spaces => "workspaces",
            Tab::Features => "features",
        }
    }

    fn leave_tile(&mut self) -> Flow {
        if self.tiles {
            self.tab = Tab::Menu;
            Flow::Stay
        } else {
            Flow::Back
        }
    }
}

impl UiApp for PhoneShell {
    fn id(&self) -> &'static str {
        ID
    }
    fn title(&self) -> String {
        "AI IDE".into()
    }
    fn wants_keyboard(&self) -> bool {
        self.tab == Tab::Ide && self.ide.wants_keyboard()
    }
    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        match (self.tab, ev) {
            (Tab::Ide, _) => {
                // the AI IDE's own Back leaves the view; with tiles it returns to the menu
                match self.ide.event(ev, cx) {
                    Flow::Back => self.leave_tile(),
                    f => f,
                }
            }
            (Tab::Menu, UiEvent::Key(UiKey::Esc)) => Flow::Back,
            (Tab::Menu, UiEvent::Action(a)) if (A_MENU..A_MENU + 3).contains(a) => {
                self.tab = [Tab::Ide, Tab::Spaces, Tab::Features][(*a - A_MENU) as usize];
                Flow::Stay
            }
            (Tab::Spaces, UiEvent::Key(k)) => {
                if !self.browse.key(*k) && *k == UiKey::Esc {
                    return self.leave_tile();
                }
                Flow::Stay
            }
            (Tab::Spaces, UiEvent::Wheel(n)) => {
                self.browse.wheel(*n);
                Flow::Stay
            }
            (Tab::Spaces, UiEvent::Action(a)) if self.browse.owns(*a) => {
                self.browse.action(*a);
                Flow::Stay
            }
            (Tab::Features, UiEvent::Key(k)) => {
                if !self.features.key(*k) && *k == UiKey::Esc {
                    return self.leave_tile();
                }
                Flow::Stay
            }
            (Tab::Features, UiEvent::Wheel(n)) => {
                self.features.wheel(*n);
                Flow::Stay
            }
            (Tab::Features, UiEvent::Action(a)) if self.features.owns(*a) => {
                self.features.action(*a);
                Flow::Stay
            }
            _ => Flow::Stay,
        }
    }
    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        if self.tab == Tab::Ide {
            return self.ide.view(c, cx);
        }
        let (w, h) = c.size();
        let (th, m) = (cx.colors(), cx.metrics());
        c.gradient(Rect::new(0.0, 0.0, w, h), th.bg_top, th.bg_bottom);
        let g = m.gutter();
        let area = Rect::new(g, g, (w - g - g).max(0.0), (h - g - g).max(0.0));
        match self.tab {
            Tab::Menu => menu(c, th, &m, area),
            Tab::Spaces => self.browse.draw(c, th, &m, area),
            Tab::Features => self.features.draw(c, th, &m, area),
            Tab::Ide => {}
        }
    }
}

fn menu(c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
    let (h, gap) = (m.min_target() * 1.5, m.gap(iyakki_ui_sdk::tokens::Space::Sm));
    let mut y = area.y;
    for (label, i) in TILES {
        if y + h > area.bottom() {
            break;
        }
        widgets::row(c, th, m, Rect::new(area.x, y, area.w, h), label, false, A_MENU + i);
        y += h + gap;
    }
}
