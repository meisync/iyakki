//! 2026-12-04 (lane file-picker, owner): the chooser is the one SDK widget, drawn the same on a device and in the browser (it holds no file access, only a
//! `FilesPort`), and an app can limit it to a root folder: it shows only inside the root, Up stops there, the path starts there, and the port refuses
//! anything outside the root in words. Test first (red: no `set_root`, no `RootedFiles`).

use crate::canvas::Hit;
use crate::event::UiKey;
use crate::files::{Change, FilesError, FilesPort, RootedFiles};
use crate::geom::Rect;
use crate::list::DisplayList;
use crate::pathfield::*;
use crate::widgetcheck_tests::*;

const BASE: u32 = 800;

fn home() -> MemFiles {
    let mut f = MemFiles::new();
    f.put("Documents/a.txt", "a");
    f.put("Documents/Work/b.txt", "b");
    f.put("Pictures/p.png", "p");
    f.put("top.txt", "t");
    f
}

fn draw(p: &mut PathField, w: f32, h: f32) -> DisplayList {
    record(w, h, false, 1.0, &mut |c, th, m, r| {
        p.draw(c, th, m, Rect::new(r.x + 4.0, r.y + 4.0, r.w - 8.0, r.h / 4.0));
        p.draw_overlay(c, th, m, r);
    })
}

fn tap(p: &mut PathField, port: &mut MemFiles, name: &str) -> PathEvent {
    let d = draw(p, 1280.0, 720.0);
    p.action(action_named(&d, name), port)
}

fn rows(p: &PathField) -> Vec<String> {
    p.entries().into_iter().map(|(n, d)| if d { format!("{n}/") } else { n }).collect()
}

fn rooted(root: &str) -> PathField {
    let mut p = PathField::new(BASE, "Document", PickMode::File);
    p.set_root(root);
    p
}

#[test]
fn a_rooted_chooser_starts_in_the_root_shows_only_inside_it_and_up_stops_there() {
    let mut port = home();
    let mut p = rooted("Documents");
    p.set_value("Pictures/p.png");
    p.open(&mut port);
    assert_eq!(p.dir(), "Documents", "a value outside the root is ignored: it starts in the root");
    assert_eq!(rows(&p), ["Work/", "a.txt"]);
    let d = draw(&mut p, 1280.0, 720.0);
    assert_eq!(hit_named(&d, "Up").1.state & Hit::DISABLED, Hit::DISABLED, "Up is off at the root");
    assert!(!hits(&d).iter().any(|(_, h)| h.name == ".."), "no .. row at the root");
    p.key(UiKey::Backspace, &mut port);
    assert_eq!(p.dir(), "Documents", "Backspace stays at the root");
    // inside: the breadcrumb starts at the root, not at Home
    tap(&mut p, &mut port, "Work/");
    assert_eq!(p.dir(), "Documents/Work");
    let d = draw(&mut p, 1280.0, 720.0);
    assert!(hits(&d).iter().any(|(_, h)| h.name == "Documents") && !hits(&d).iter().any(|(_, h)| h.name == "Home"), "the path starts at the root");
    tap(&mut p, &mut port, "..");
    assert_eq!(p.dir(), "Documents");
    tap(&mut p, &mut port, "Work/");
    tap(&mut p, &mut port, "Documents");
    assert_eq!(p.dir(), "Documents", "the first part of the path is the root");
    // a file inside the root comes back as its whole path from the home
    assert_eq!(tap(&mut p, &mut port, "a.txt"), PathEvent::Changed("Documents/a.txt".into()));
}

#[test]
fn a_rooted_chooser_at_the_home_is_the_default_and_a_bad_root_lists_nothing_and_says_why() {
    let mut port = home();
    let mut p = PathField::new(BASE, "Document", PickMode::File);
    p.open(&mut port);
    assert_eq!(rows(&p), ["Documents/", "Pictures/", "top.txt"], "no root: the whole home, as before");
    let mut q = rooted("Documents/../Pictures");
    q.open(&mut port);
    assert!(rows(&q).is_empty() && q.status().contains("outside"), "{:?}", q.status());
}

#[test]
fn the_rooted_port_refuses_every_path_outside_the_root_in_words() {
    let mut r = RootedFiles::new(Box::new(home()), "Documents");
    assert!(r.list("Documents").is_ok() && r.list("Documents/Work").is_ok());
    assert_eq!(r.root_label(), "Documents");
    for bad in ["", "Pictures", "Documents/../Pictures", "../etc", "/etc", "Documents2", "Documents/./x", "Documents\\..\\x"] {
        match r.list(bad) {
            Err(FilesError::Refused(s)) => assert!(s.contains("outside"), "{bad:?}: {s}"),
            other => panic!("{bad:?}: {other:?}"),
        }
        assert!(r.read_text(&format!("{bad}/a.txt"), 10).is_err() || bad.is_empty(), "{bad:?} read");
    }
    assert_eq!(r.read_text("Documents/a.txt", 10).unwrap(), "a");
    assert!(r.read_text("Pictures/p.png", 10).is_err() && r.read_text("top.txt", 10).is_err());
    // a change outside the root is refused before the core is asked; inside it is asked
    assert!(matches!(r.change(&Change::MakeDir { dir: "Pictures".into(), name: "x".into() }), Err(FilesError::Refused(s)) if s.contains("outside")));
    assert!(matches!(r.change(&Change::Trash { path: "Documents/../top.txt".into() }), Err(FilesError::Refused(_))));
    assert!(r.change(&Change::MakeDir { dir: "Documents".into(), name: "new".into() }).is_ok());
}

#[test]
fn the_chooser_over_a_rooted_port_cannot_be_walked_out_of_the_root() {
    let mut port = RootedFiles::new(Box::new(home()), "Documents");
    let mut p = rooted("Documents");
    p.open(&mut port);
    assert_eq!(p.dir(), "Documents");
    let d = draw(&mut p, 1280.0, 720.0);
    p.action(action_named(&d, "Up"), &mut port);
    assert_eq!(p.dir(), "Documents");
    // an unrooted chooser over a rooted port is refused in words, not shown
    let mut q = PathField::new(BASE, "Document", PickMode::File);
    q.open(&mut port);
    assert!(q.entries().is_empty() && q.status().contains("outside"), "{:?}", q.status());
}

/// The browser draws the same display list as a device: the chooser as text on the wire and back is the same picture with the same controls.
#[test]
fn the_chooser_is_the_same_frame_in_the_browser_it_survives_the_wire_text_and_holds_no_file_access() {
    let mut port = home();
    let mut p = rooted("Documents");
    p.open(&mut port);
    let d = draw(&mut p, 1280.0, 720.0);
    let back = DisplayList::parse(&d.to_text()).expect("the wire text parses");
    assert_eq!(hits(&back).len(), hits(&d).len());
    for name in ["Choose", "Cancel", "Work/", "a.txt", "Up"] {
        assert_eq!(hit_named(&back, name).1.action, hit_named(&d, name).1.action, "{name}");
    }
    assert_eq!(back.texts(), d.texts());
    // no file or Linux call in the widget: the source names only the port
    let src = include_str!("pathfield.rs");
    assert!(!src.contains("std::fs") && !src.contains("std::process") && !src.contains("std::env"), "the widget reaches files only through the FilesPort");
}
