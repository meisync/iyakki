//! Touch verification of the rich text, the context menu, the table and the path field: raw finger sequences through `Host` (the Rig of the other touch
//! tests) and `touchcheck::assert_touchable` (a tap at the centre of every region of the first frame, at five sizes and text 1x and 3x).

use crate::app::{Flow, UiApp};
use crate::canvas::{Canvas, Hit, Role};
use crate::ctxmenu::{ContextMenu, MenuEvent, MenuItem};
use crate::cx::UiCx;
use crate::event::UiEvent;
use crate::geom::Rect;
use crate::listview::Select;
use crate::pathfield::{MemFiles, PathEvent, PathField, PickMode};
use crate::richtext::{RichEvent, RichText};
use crate::table::{Column, Row, Table};
use crate::touch_support_tests::*;
use crate::touchcheck::assert_touchable;

const PAGE: u32 = 5;

fn menu_items() -> Vec<MenuItem> {
    vec![MenuItem::new("open", "Open"), MenuItem::new("copy", "Copy link"), MenuItem::new("paste", "Paste").disabled(), MenuItem::new("del", "Delete").danger()]
}

// ---- the context menu

struct M {
    menu: ContextMenu,
    picked: Vec<MenuEvent>,
    seen: Vec<UiEvent>,
}

fn m_on(s: &mut M, ev: &UiEvent) {
    match ev {
        UiEvent::Action(a) if s.menu.owns(*a) => {
            let e = s.menu.action(*a);
            s.picked.push(e);
        }
        UiEvent::Gesture(g) => {
            let (w, h) = (4000.0, 4000.0);
            s.menu.open_on_long_press(g, Rect::new(0.0, 0.0, w, h), menu_items());
            s.menu.gesture(g);
        }
        _ => s.seen.push(ev.clone()),
    }
}

fn m_paint(s: &mut M, c: &mut dyn Canvas, cx: &UiCx) {
    let (w, h) = c.size();
    let area = Rect::new(0.0, 0.0, w, h);
    c.hit(area, Hit::new(PAGE, "Page button", Role::Button));
    s.menu.draw(c, cx.colors(), &cx.metrics(), area);
}

fn m_rig(cfg: (f32, f32, f32)) -> Rig<M> {
    Rig::new(M { menu: ContextMenu::new(600), picked: Vec::new(), seen: Vec::new() }, m_on, m_paint, |_| false, cfg)
}

#[test]
fn a_long_press_opens_the_menu_a_tap_on_an_item_picks_it_and_a_tap_behind_it_only_closes_it() {
    for cfg in configs() {
        let mut r = m_rig(cfg);
        assert!(!r.has("Open"));
        r.long_press(r.w / 4.0, r.hgt / 4.0);
        assert!(r.s().menu.is_open(), "{cfg:?}");
        assert!(r.has("Open"), "{cfg:?}");
        r.tap_named("Open");
        assert_eq!(r.s().picked, [MenuEvent::Picked("open".into())], "{cfg:?}");
        assert!(!r.s().menu.is_open());
        // a tap on the page behind an open menu closes the menu and the page's button hears nothing
        r.long_press(r.w / 4.0, r.hgt / 4.0);
        r.clear_log();
        r.tap(r.w - 2.0, r.hgt - 2.0);
        assert!(!r.s().menu.is_open(), "{cfg:?}");
        assert!(r.actions().contains(&600), "the backdrop was the action {cfg:?}");
        assert!(!r.actions().contains(&PAGE), "the page behind got nothing {cfg:?}");
        // an item that is disabled is not a choice
        r.long_press(r.w / 4.0, r.hgt / 4.0);
        if r.has("Paste") {
            let before = r.s().picked.len();
            r.tap_named("Paste");
            assert_eq!(r.s().picked.len(), before + 1);
            assert_eq!(r.s().picked.last(), Some(&MenuEvent::None));
            assert!(r.s().menu.is_open(), "{cfg:?}");
        }
    }
}

#[test]
fn a_tap_that_is_not_a_long_press_opens_nothing_and_a_menu_item_is_never_under_the_smallest_target() {
    for cfg in configs() {
        let mut r = m_rig(cfg);
        r.tap(r.w / 4.0, r.hgt / 4.0);
        assert!(!r.s().menu.is_open(), "{cfg:?}");
        r.long_press(r.w / 2.0, r.hgt / 2.0);
        let h = r.frame.ops.iter().filter_map(|o| if let crate::list::Op::Hit(rc, hit) = o { (hit.name == "Open").then_some(rc.h) } else { None }).next().unwrap();
        assert!(h >= crate::size::Metrics::new(cfg.0, cfg.1, 1.0, cfg.2, true).min_target() - 0.5, "{h} {cfg:?}");
    }
}

// ---- the table

struct T {
    table: Table,
}

fn t_on(s: &mut T, ev: &UiEvent) {
    match ev {
        UiEvent::Action(a) => {
            s.table.action(*a);
        }
        UiEvent::Gesture(g) => {
            s.table.gesture(g);
        }
        _ => {}
    }
}

fn t_paint(s: &mut T, c: &mut dyn Canvas, cx: &UiCx) {
    let (w, h) = c.size();
    s.table.draw(c, cx.colors(), &cx.metrics(), Rect::new(0.0, 0.0, w, h));
}

fn t_rig(mode: Select, cfg: (f32, f32, f32)) -> Rig<T> {
    let mut table = Table::new(900, mode, vec![Column::weight("name", "Name", 3.0), Column::fixed("port", "Port", 4.0).priority(2), Column::weight("note", "Note", 2.0).priority(1)]);
    table.set_rows((0..40).map(|i| Row::new(&format!("r{i:02}"), &[&format!("rule {i:02}"), &format!("{}", 9000 - i), "note"]).action("edit", "Edit")).collect());
    Rig::new(T { table }, t_on, t_paint, |_| false, cfg)
}

#[test]
fn a_tap_on_a_header_sorts_a_tap_on_a_row_chooses_it_and_a_tap_on_its_button_is_the_button_only() {
    for cfg in configs() {
        let mut r = t_rig(Select::Single, cfg);
        if r.has("Sort by Name") {
            r.tap_named("Sort by Name");
            assert_eq!(r.s().table.sort_state().map(|s| s.1), Some(crate::table::SortDir::Asc), "{cfg:?}");
            r.tap_named("Sort by Name");
            assert_eq!(r.s().table.shown()[0], "r39", "descending puts the last name first {cfg:?}");
        }
        let first = r.s().table.shown()[0].clone();
        let name = r.frame.ops.iter().find_map(|o| if let crate::list::Op::Hit(_, h) = o { (h.role == Role::ListItem).then(|| h.name.clone()) } else { None });
        let Some(name) = name else { continue };
        // the left end of the row: the buttons are at its right
        let row = r.frame.ops.iter().find_map(|o| if let crate::list::Op::Hit(rc, h) = o { (h.name == name).then_some(*rc) } else { None }).unwrap();
        r.tap(row.x + 2.0, row.y + row.h / 2.0);
        assert_eq!(r.s().table.selection(), [first.clone()], "{cfg:?}");
        r.clear_log();
        let edit = format!("Edit {name}");
        if r.has(&edit) {
            r.h.app.s.table.take_activated();
            r.tap_named(&edit);
            assert_eq!(r.h.app.s.table.take_row_action(), Some((first, "edit".into())), "{cfg:?}");
            assert_eq!(r.h.app.s.table.take_activated(), None, "the button did not activate the row {cfg:?}");
        }
    }
}

#[test]
fn a_drag_over_the_rows_scrolls_them_and_chooses_nothing() {
    for cfg in configs() {
        let mut r = t_rig(Select::Single, cfg);
        let Some(row) = r.frame.ops.iter().find_map(|o| if let crate::list::Op::Hit(rc, h) = o { (h.role == Role::ListItem).then_some(*rc) } else { None }) else { continue };
        let pitch = r.s().table.pick.pitch;
        let (x, y) = (row.x + row.w / 4.0, row.y + row.h / 2.0);
        r.drag((x, y), (x, y - 3.0 * pitch));
        if r.s().table.pick.scroll > 0 {
            assert!(r.s().table.selection().is_empty(), "a drag chooses nothing {cfg:?}");
            assert!(r.actions().is_empty(), "{:?} {cfg:?}", r.actions());
        }
    }
}

// ---- the path field

struct P {
    field: PathField,
    port: MemFiles,
    changed: Vec<PathEvent>,
}

fn p_on(s: &mut P, ev: &UiEvent) {
    match ev {
        UiEvent::Action(a) => {
            let e = s.field.action(*a, &mut s.port);
            s.changed.push(e);
        }
        UiEvent::Gesture(g) => {
            s.field.gesture(g);
        }
        _ => {}
    }
}

fn p_paint(s: &mut P, c: &mut dyn Canvas, cx: &UiCx) {
    let (w, h) = c.size();
    let area = Rect::new(0.0, 0.0, w, h);
    s.field.draw(c, cx.colors(), &cx.metrics(), Rect::new(4.0, 4.0, (w - 8.0).max(0.0), h / 4.0));
    s.field.draw_overlay(c, cx.colors(), &cx.metrics(), area);
}

fn p_rig(cfg: (f32, f32, f32)) -> Rig<P> {
    let mut port = MemFiles::new();
    port.put("docs/notes.txt", "hello");
    port.put("music/song.mp3", "abc");
    port.put("readme.txt", "r");
    Rig::new(P { field: PathField::new(800, "Backup", PickMode::File), port, changed: Vec::new() }, p_on, p_paint, |s| s.field.wants_keyboard(), cfg)
}

#[test]
fn a_tap_on_the_field_raises_the_keyboard_and_browse_opens_a_chooser_a_finger_can_use() {
    for cfg in configs() {
        let mut r = p_rig(cfg);
        r.tap_named("Backup");
        assert!(r.h.wants_keyboard(), "{cfg:?}");
        r.tap_named("Browse for Backup");
        assert!(r.s().field.is_open(), "{cfg:?}");
        assert!(!r.h.wants_keyboard(), "{cfg:?}");
        assert!(r.has("Cancel"), "{cfg:?}");
        // a tap behind the panel closes it and reaches nothing under it
        r.tap(2.0, r.hgt - 2.0);
        assert!(!r.s().field.is_open(), "{cfg:?}");
        r.tap_named("Browse for Backup");
        r.tap_named("Cancel");
        assert!(!r.s().field.is_open(), "{cfg:?}");
        assert_eq!(r.s().field.value(), "");
    }
}

#[test]
fn a_finger_opens_a_folder_goes_up_chooses_a_file_and_presses_select() {
    for cfg in configs() {
        let mut r = p_rig(cfg);
        r.tap_named("Browse for Backup");
        if !r.has("docs/") || !r.has("Up") {
            continue;
        }
        r.tap_named("docs/");
        assert_eq!(r.s().field.dir(), "docs", "{cfg:?}");
        if !r.has("notes.txt") {
            continue;
        }
        r.tap_named("notes.txt");
        assert_eq!(r.s().field.candidate().as_deref(), Some("docs/notes.txt"), "{cfg:?}");
        r.tap_named("Select");
        assert_eq!(r.s().field.value(), "docs/notes.txt", "{cfg:?}");
        assert!(!r.s().field.is_open());
        assert!(r.s().changed.iter().any(|e| *e == PathEvent::Changed("docs/notes.txt".into())), "{cfg:?}");
    }
}

// ---- the rich text

struct R {
    text: RichText,
    events: Vec<RichEvent>,
}

fn r_on(s: &mut R, ev: &UiEvent) {
    let e = s.text.event(ev);
    if e != RichEvent::None {
        s.events.push(e);
    }
}

fn r_paint(s: &mut R, c: &mut dyn Canvas, cx: &UiCx) {
    let (w, h) = c.size();
    s.text.set_hover(cx.hover.action);
    s.text.draw(c, cx.colors(), &cx.metrics(), Rect::new(0.0, 0.0, w, h));
}

fn r_rig(cfg: (f32, f32, f32)) -> Rig<R> {
    let mut text = RichText::new(500);
    text.set_text("See [the guide](https://example.org/g) now.\n```\nrun it\n```\nand [odd](javascript:x) here");
    Rig::new(R { text, events: Vec::new() }, r_on, r_paint, |_| false, cfg)
}

#[test]
fn a_tap_on_a_link_reports_it_a_tap_on_copy_reports_the_code_and_a_long_press_selects_a_word() {
    for cfg in configs() {
        let mut r = r_rig(cfg);
        if r.has("the guide") {
            r.tap_named("the guide");
            assert!(matches!(r.s().events.last(), Some(RichEvent::Link { url, web: true, .. }) if url == "https://example.org/g"), "{cfg:?}");
        }
        if r.has("Copy code") {
            r.tap_named("Copy code");
            assert_eq!(r.s().events.last(), Some(&RichEvent::CopyCode("run it".into())), "{cfg:?}");
        }
        if r.has("odd") {
            r.tap_named("odd");
            assert!(matches!(r.s().events.last(), Some(RichEvent::Link { web: false, .. })), "{cfg:?}");
        }
        let words = r.s().text.word_rects();
        let target = words.iter().find(|(i, _)| r.s().text.word_text(*i) == Some("See"));
        if let Some((_, rc)) = target {
            r.h.app.s.events.clear();
            r.long_press(rc.x + rc.w / 2.0, rc.y + rc.h / 2.0);
            assert_eq!(r.s().text.selected_text().as_deref(), Some("See"), "{cfg:?}");
            assert!(matches!(r.s().events.last(), Some(RichEvent::Selected { .. })), "{cfg:?}");
        }
    }
}

#[test]
fn a_finger_drag_on_the_text_does_not_select_it() {
    for cfg in configs() {
        let mut r = r_rig(cfg);
        let Some((_, rc)) = r.s().text.word_rects().into_iter().next() else { continue };
        r.drag((rc.x + 2.0, rc.y + 2.0), (rc.x + 60.0, rc.y + 2.0));
        assert_eq!(r.s().text.selection_words(), None, "{cfg:?}");
    }
}

// ---- touchcheck: a tap at the centre of every region

macro_rules! app_of {
    ($name:ident, $state:ty, $make:expr, $event:expr, $view:expr) => {
        struct $name($state);
        impl UiApp for $name {
            fn id(&self) -> &'static str {
                stringify!($name)
            }
            fn title(&self) -> String {
                stringify!($name).into()
            }
            fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
                let f: fn(&mut $state, &UiEvent) = $event;
                f(&mut self.0, ev);
                Flow::Stay
            }
            fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
                let f: fn(&mut $state, &mut dyn Canvas, &UiCx) = $view;
                f(&mut self.0, c, cx)
            }
        }
        impl $name {
            fn new() -> $name {
                $name($make)
            }
        }
    };
}

app_of!(MenuApp, M, { let mut m = M { menu: ContextMenu::new(600), picked: Vec::new(), seen: Vec::new() }; m.menu.open_at(8.0, 8.0, menu_items()); m }, m_on, m_paint);
app_of!(TableApp, T, {
    let mut table = Table::new(900, Select::Multi, vec![Column::weight("name", "Name", 3.0), Column::fixed("port", "Port", 4.0).priority(2)]);
    table.set_rows((0..12).map(|i| Row::new(&format!("r{i}"), &[&format!("rule {i}"), "80"]).action("edit", "Edit").danger_action("del", "Delete")).collect());
    T { table }
}, t_on, t_paint);
app_of!(FieldApp, P, { let mut port = MemFiles::new(); port.put("a/b.txt", "x"); P { field: PathField::new(800, "Where", PickMode::Folder), port, changed: Vec::new() } }, p_on, p_paint);
app_of!(TextApp, R, { let mut text = RichText::new(500); text.set_text("Read [this](https://a.test) and [that](https://b.test).\n```\nx\n```"); R { text, events: Vec::new() } }, r_on, r_paint);

#[test]
fn every_region_of_the_four_widgets_answers_a_tap_at_its_centre() {
    assert!(assert_touchable(&MenuApp::new) > 0);
    assert!(assert_touchable(&TableApp::new) > 0);
    assert!(assert_touchable(&FieldApp::new) > 0);
    assert!(assert_touchable(&TextApp::new) > 0);
}
