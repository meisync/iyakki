//! KI-26001: on the shell's Store tile the Setup page must scroll by the keys the row F-SETUP-06 names (Page Down, Page Up, Home, End) and by its scroll bar
//! (a click on the track below the thumb pages, a drag of the thumb follows the pointer). The shell hands a plain click to an app as the hit region's own event
//! (a row), a region that carries its place as an `Area` (the shell makes `AreaAt` of it with the place inside the region), and repeats the `AreaAt` while the button
//! is held and moves; `shell_event` below does the same with the regions the tile drew.

use super::*;
use crate::ui::{Event, Key};
use iyakki_ui_sdk::list::Op;

const PANE: R = R { x: 0.0, y: 0.0, w: 800.0, h: 300.0 };

fn frame(t: &mut StoreSdkTile, cx: &AppCx) -> Gfx {
    let mut g = Gfx::new(800, 300);
    t.render(&mut g, PANE, 1.0, cx, 0);
    g
}

/// What the shell would deliver for a press at (`fx`, `fy`) (shares of the region's width and height) of the last region with this label.
fn shell_event(g: &Gfx, label: &str, fx: f32, fy: f32) -> Event {
    let h = g.hits.iter().rev().find(|h| h.label == label).unwrap_or_else(|| panic!("no region named {label}: {:?}", g.hits.iter().map(|h| h.label.clone()).collect::<Vec<_>>()));
    match h.ev {
        Event::Area(i) => Event::AreaAt(i, h.rect.w * fx, h.rect.h * fy),
        ref other => other.clone(),
    }
}

fn bar_percent(t: &mut StoreSdkTile) -> Option<u32> {
    t.host.record().ops.iter().find_map(|o| match o {
        Op::Hit(_, hit) if hit.name == "Scroll bar" => hit.value.split_whitespace().next().and_then(|n| n.parse().ok()),
        _ => None,
    })
}

fn setup_open() -> (StoreSdkTile, AppCx) {
    let cx = crate::apps::tests::cx_with_admin_store("store-setup-scroll");
    let mut t = StoreSdkTile::new();
    let g = frame(&mut t, &cx);
    t.handle(&shell_event(&g, "Setup", 0.5, 0.5), &cx);
    frame(&mut t, &cx);
    assert_eq!(bar_percent(&mut t), Some(0), "the Setup list is longer than the pane and starts at the top");
    (t, cx)
}

#[test]
fn the_setup_list_of_the_shell_tile_scrolls_with_the_page_keys_home_and_end() {
    let (mut t, cx) = setup_open();
    t.handle(&Event::Key(Key::PageDown), &cx);
    frame(&mut t, &cx);
    let page = bar_percent(&mut t).unwrap();
    assert!(page > 0 && page < 100, "Page Down moves a page: {page}");
    t.handle(&Event::Key(Key::End), &cx);
    frame(&mut t, &cx);
    assert_eq!(bar_percent(&mut t), Some(100), "End goes to the end");
    t.handle(&Event::Key(Key::PageUp), &cx);
    frame(&mut t, &cx);
    assert!(bar_percent(&mut t).unwrap() < 100, "Page Up goes back");
    t.handle(&Event::Key(Key::Home), &cx);
    frame(&mut t, &cx);
    assert_eq!(bar_percent(&mut t), Some(0), "Home goes to the top");
}

#[test]
fn a_click_below_the_thumb_pages_and_the_thumb_drags_the_setup_list() {
    let (mut t, cx) = setup_open();
    // a press low on the track, below the thumb
    let g = frame(&mut t, &cx);
    t.handle(&shell_event(&g, "Scroll bar", 0.5, 0.9), &cx);
    t.handle(&Event::MouseUp(0, 0), &cx);
    frame(&mut t, &cx);
    let paged = bar_percent(&mut t).unwrap();
    assert!(paged > 0, "a click below the thumb moves the list: {paged}");
    // back to the top, take the thumb at its top and drag it to the bottom of the track: the shell repeats the press while the button is held and moves
    t.handle(&Event::Key(Key::Home), &cx);
    let g = frame(&mut t, &cx);
    assert_eq!(bar_percent(&mut t), Some(0));
    t.handle(&shell_event(&g, "Scroll bar", 0.5, 0.02), &cx);
    t.handle(&shell_event(&g, "Scroll bar", 0.5, 0.99), &cx);
    t.handle(&Event::MouseUp(0, 0), &cx);
    frame(&mut t, &cx);
    assert!(bar_percent(&mut t).unwrap() > 80, "the thumb dragged to the bottom: {:?}", bar_percent(&mut t));
}
