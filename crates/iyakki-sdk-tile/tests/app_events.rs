//! An app event whose name is a port of the app's refresh plan is handed to the host as that port being ready (F-SDK-3802): the screen reads
//! again at once, and an event the plan does not name is not handed to the app at all.
use iyakki_sdk_tile::SdkTile;
use iyakki_tile_abi::Event;
use iyakki_tile_kit::App;
use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::desktop::MemDock;
use iyakki_ui_sdk::event::UiEvent;
use iyakki_ui_sdk::refresh::Refresh;

/// An app whose plan names only the engine's port, which no timer asks for.
struct Engine {
    refreshed: u32,
}

impl UiApp for Engine {
    fn id(&self) -> &'static str {
        "engine"
    }
    fn title(&self) -> String {
        "Engine".into()
    }
    fn refresh_plan(&self) -> Vec<Refresh> {
        vec![Refresh::every("firewall.changed", u32::MAX)]
    }
    fn event(&mut self, ev: &UiEvent, _: &mut UiCx) -> Flow {
        if let UiEvent::Refresh("firewall.changed") = ev {
            self.refreshed += 1;
        }
        Flow::Stay
    }
    fn view(&mut self, _: &mut dyn Canvas, _: &UiCx) {}
}

fn app_event(name: &str) -> Event {
    Event::App { seq: 1, late: false, replayed: false, name: name.into(), payload: "{}".into() }
}

fn tile() -> SdkTile<Engine> {
    let mut t = SdkTile::new(Engine { refreshed: 0 }, Box::new(MemDock::knowing(&[])));
    // the first heartbeat: the plan's first refresh is due then, and nothing else
    t.event(&Event::Tick { dt_ms: 33 });
    t
}

#[test]
fn an_app_event_named_like_a_port_of_the_plan_refreshes_that_port_at_once() {
    let mut t = tile();
    let before = t.with_app(|a| a.refreshed);
    assert!(t.event(&app_event("firewall.changed")), "the event is taken by the app");
    assert_eq!(t.with_app(|a| a.refreshed), before + 1);
}

#[test]
fn an_app_event_the_plan_does_not_name_is_not_handed_to_the_app() {
    let mut t = tile();
    let before = t.with_app(|a| a.refreshed);
    assert!(!t.event(&app_event("connectivity.changed")));
    assert_eq!(t.with_app(|a| a.refreshed), before);
}
