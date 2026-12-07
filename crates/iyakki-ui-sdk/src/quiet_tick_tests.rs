//! F-SDK-8906: the host knows whether the last heartbeat changed anything on the screen. An app that says a tick changed nothing (`UiApp::changed_by_tick`)
//! lets the shell draw it only at the one-second net; any event, a gesture or a refresh of a port puts the faster net back until the next quiet heartbeat.

use std::cell::Cell;
use std::rc::Rc;

use crate::app::{Flow, UiApp};
use crate::canvas::Canvas;
use crate::cx::UiCx;
use crate::desktop::{Arrangement, MemDock, MemWallpaper};
use crate::event::{UiEvent, UiKey};
use crate::host::Host;
use crate::look::Look;
use crate::refresh::Refresh;

/// An app that says, on every heartbeat, whether it changed anything.
struct Says {
    changed: Rc<Cell<bool>>,
    plan: bool,
}

impl UiApp for Says {
    fn id(&self) -> &'static str {
        "says"
    }
    fn title(&self) -> String {
        "Says".into()
    }
    fn refresh_plan(&self) -> Vec<Refresh> {
        if self.plan { vec![Refresh::every("p", 1000)] } else { Vec::new() }
    }
    fn changed_by_tick(&self) -> bool {
        self.changed.get()
    }
    fn event(&mut self, _: &UiEvent, _: &mut UiCx) -> Flow {
        Flow::Stay
    }
    fn view(&mut self, _: &mut dyn Canvas, _: &UiCx) {}
}

fn host(plan: bool) -> (Host<Says>, Rc<Cell<bool>>) {
    let changed = Rc::new(Cell::new(true));
    (Host::new(Says { changed: changed.clone(), plan }, Look::default(), Arrangement::single(300, 300), Box::new(MemDock::knowing(&[])), Box::new(MemWallpaper::default())), changed)
}

#[test]
fn nothing_is_known_to_be_quiet_before_a_heartbeat_and_an_app_that_never_says_is_never_quiet() {
    let (mut h, changed) = host(false);
    assert!(!h.quiet(), "before any heartbeat nothing is known");
    // the default of the trait: a tick may have changed something
    changed.set(true);
    h.tick(33);
    assert!(!h.quiet(), "an app that says it changed something is not quiet");
}

#[test]
fn a_heartbeat_the_app_says_changed_nothing_makes_the_host_quiet_and_any_event_ends_it_until_the_next_quiet_one() {
    let (mut h, changed) = host(false);
    changed.set(false);
    h.tick(33);
    assert!(h.quiet());
    h.tick(66);
    assert!(h.quiet(), "still quiet");
    h.event(&UiEvent::Key(UiKey::Char('a')));
    assert!(!h.quiet(), "a key is a change the screen has not drawn yet");
    h.tick(99);
    assert!(h.quiet(), "the next quiet heartbeat makes it quiet again");
    h.mouse(10.0, 10.0, crate::event::Phase::Move, 100);
    assert!(!h.quiet(), "a pointer move too");
    changed.set(true);
    h.tick(132);
    assert!(!h.quiet(), "a heartbeat that changed something");
}

#[test]
fn a_port_refreshed_by_the_heartbeat_is_a_change_even_when_the_app_says_the_tick_itself_changed_nothing() {
    let (mut h, changed) = host(true);
    changed.set(false);
    h.tick(0);
    assert!(!h.quiet(), "the first heartbeat refreshes the port: the app may show new data");
    h.tick(33);
    assert!(h.quiet(), "nothing was due this time");
    h.tick(1100);
    assert!(!h.quiet(), "the port was due again");
}
