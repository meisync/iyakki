//! 2026-12-04 (lane file-picker, owner photo of the Lenovo): the file chooser of a path field and the Save button of the form that opens it.
//! Test first: folders first with a `..` row and a clickable breadcrumb, a tap on a file chooses it, the type filter is soft (`Show all files`),
//! the chooser is a compact panel with its Choose and Cancel buttons in view, and the Save label and the field labels read in every shipped look.

use crate::canvas::{Canvas, Hit};
use crate::event::UiKey;
use crate::geom::Rect;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::look::Look;
use crate::modalform::ModalForm;
use crate::pathfield::*;
use crate::size::Metrics;
use crate::skin::Skin;
use crate::tokens::Tokens;
use crate::widgetcheck_tests::*;

const BASE: u32 = 800;

/// A Lenovo-like home: folders and one file at the top, a profile and a binary in Downloads.
fn home() -> MemFiles {
    let mut f = MemFiles::new();
    f.put("Documents/notes.txt", "n");
    f.put("Pictures/a.png", "p");
    f.put("Downloads/work.ovpn", "client");
    f.put("Downloads/office.conf", "[Interface]");
    f.put("Downloads/openvpn", "bin");
    f.put("Downloads/old/readme.txt", "r");
    f.put("todo.txt", "t");
    f
}

fn field() -> PathField {
    let mut p = PathField::new(BASE, "Profile file", PickMode::File);
    p.set_extensions(&["conf", "ovpn"]);
    p
}

fn draw(p: &mut PathField, w: f32, h: f32, scale: f32) -> DisplayList {
    record(w, h, false, scale, &mut |c, th, m, r| {
        p.draw(c, th, m, Rect::new(r.x + 4.0, r.y + 4.0, r.w - 8.0, r.h / 4.0));
        p.draw_overlay(c, th, m, r);
    })
}

fn tap(p: &mut PathField, port: &mut MemFiles, name: &str) -> PathEvent {
    let d = draw(p, 1280.0, 720.0, 1.0);
    p.action(action_named(&d, name), port)
}

fn rows(p: &PathField) -> Vec<String> {
    p.entries().into_iter().map(|(n, d)| if d { format!("{n}/") } else { n }).collect()
}

#[test]
fn folders_come_first_then_files_and_a_dot_dot_row_goes_up() {
    let mut port = home();
    let mut p = field();
    p.open(&mut port);
    assert_eq!(rows(&p), ["Documents/", "Downloads/", "Pictures/"], "the folders are listed; todo.txt is not a profile, so the soft filter hides it");
    p.set_show_all(true);
    assert_eq!(rows(&p), ["Documents/", "Downloads/", "Pictures/", "todo.txt"], "folders first, then the files");
}

#[test]
fn a_tap_on_a_folder_opens_it_and_a_dot_dot_row_and_the_breadcrumb_go_back() {
    let mut port = home();
    let mut p = field();
    p.open(&mut port);
    tap(&mut p, &mut port, "Downloads/");
    assert_eq!(p.dir(), "Downloads");
    let d = draw(&mut p, 1280.0, 720.0, 1.0);
    assert!(hits(&d).iter().any(|(_, h)| h.name == ".."), "a .. row is the first row inside a folder");
    tap(&mut p, &mut port, "old/");
    assert_eq!(p.dir(), "Downloads/old");
    // the breadcrumb: Home / Downloads / old, each part a button
    tap(&mut p, &mut port, "Downloads");
    assert_eq!(p.dir(), "Downloads", "a tap on a part of the path goes there");
    tap(&mut p, &mut port, "old/");
    tap(&mut p, &mut port, "..");
    assert_eq!(p.dir(), "Downloads", "the .. row goes up one folder");
    tap(&mut p, &mut port, "Home");
    assert_eq!(p.dir(), "", "Home in the breadcrumb goes to the home folder");
}

#[test]
fn a_tap_on_a_file_chooses_it_at_once_and_enter_on_the_row_does_too() {
    let mut port = home();
    let mut p = field();
    p.open(&mut port);
    tap(&mut p, &mut port, "Downloads/");
    assert_eq!(tap(&mut p, &mut port, "work.ovpn"), PathEvent::Changed("Downloads/work.ovpn".into()));
    assert!(!p.is_open());
    assert_eq!(p.value(), "Downloads/work.ovpn");
    // the keyboard: Down onto the row, Enter chooses
    p.open(&mut port);
    assert_eq!(p.dir(), "Downloads");
    p.key(UiKey::Down, &mut port);
    let mut got = PathEvent::None;
    for _ in 0..6 {
        let want = p.candidate();
        if want.is_some() {
            got = p.key(UiKey::Enter, &mut port);
            break;
        }
        p.key(UiKey::Down, &mut port);
    }
    assert!(matches!(got, PathEvent::Changed(ref s) if s.starts_with("Downloads/")), "{got:?}");
}

#[test]
fn the_type_filter_is_soft_show_all_files_lists_the_rest_and_an_empty_list_says_why() {
    let mut port = home();
    let mut p = field();
    p.open(&mut port);
    tap(&mut p, &mut port, "Downloads/");
    assert_eq!(rows(&p), ["old/", "office.conf", "work.ovpn"], "only profiles by default");
    assert!(!p.shows_all());
    tap(&mut p, &mut port, "Show all files");
    assert!(p.shows_all());
    assert_eq!(rows(&p), ["old/", "office.conf", "openvpn", "work.ovpn"]);
    // the switch is a named, pressable control with its state
    let d = draw(&mut p, 1280.0, 720.0, 1.0);
    assert!(hit_named(&d, "Show all files").1.state & Hit::CHECKED != 0);
    tap(&mut p, &mut port, "Show all files");
    assert!(!p.shows_all());
    // a folder with only files of other types: the person is told, and can turn the switch on
    p.open(&mut port);
    tap(&mut p, &mut port, "Documents/");
    assert!(rows(&p).is_empty());
    assert!(draw(&mut p, 1280.0, 720.0, 1.0).texts().iter().any(|t| t.contains("Turn on Show all files")), "the empty list says how to see the files");
}

#[test]
fn the_chooser_is_a_compact_panel_whose_choose_and_cancel_buttons_are_in_view_at_lenovo_sizes() {
    for (w, h, scale) in [(1920.0, 1080.0, 1.0), (1920.0, 1080.0, 2.0), (1366.0, 768.0, 1.5), (2560.0, 1440.0, 1.0)] {
        let mut port = home();
        let mut p = field();
        p.open(&mut port);
        let d = draw(&mut p, w, h, scale);
        let choose = hit_named(&d, "Choose").0;
        let cancel = hit_named(&d, "Cancel").0;
        for r in [choose, cancel] {
            assert!(r.x >= 0.0 && r.y >= 0.0 && r.right() <= w && r.bottom() <= h, "{r:?} inside {w}x{h}");
        }
        let panel_h = d.ops.iter().filter_map(|o| if let Op::RoundRect(r, _, _) = o { Some(r.h) } else { None }).fold(0.0f32, f32::max);
        assert!(panel_h < h * 0.9 || h < 900.0, "a big screen gets a panel, not a full-height sheet: {panel_h} of {h}");
    }
}

fn shipped_looks() -> Vec<(String, Look)> {
    let mut v = vec![("default".to_string(), Look::default())];
    for (k, a) in iyakki_uikit::skins::shipped() {
        if let Ok(a) = a {
            v.push((k, a.look));
        }
    }
    v
}

/// The colour a text sits on: the last filled shape under its start, mixed over the panel when the fill is see-through.
fn ground_under(d: &DisplayList, x: f32, y: f32, backdrop: [u8; 4]) -> [u8; 4] {
    let mut g = backdrop;
    for o in &d.ops {
        let (r, c) = match o {
            Op::Rect(r, c) | Op::RoundRect(r, _, c) => (*r, *c),
            _ => continue,
        };
        if x >= r.x && x <= r.right() && y >= r.y && y <= r.bottom() {
            let a = f32::from(c[3]) / 255.0;
            g = [0, 1, 2].map(|i| (f32::from(c[i]) * a + f32::from(g[i]) * (1.0 - a)) as u8).iter().copied().chain([255]).collect::<Vec<u8>>().try_into().unwrap();
        }
    }
    g
}

fn pointer_states() -> Vec<(&'static str, crate::size::PointerState)> {
    let on = |f: fn(&mut crate::size::PointerState)| {
        let mut p = crate::size::PointerState::default();
        f(&mut p);
        p
    };
    vec![("rest", crate::size::PointerState::default()), ("focus", on(|p| p.focus = Some(302))), ("hover", on(|p| p.hover = Some(302))), ("press", on(|p| { p.hover = Some(302); p.pressed = Some(302); }))]
}

fn form_list(look: &Look) -> DisplayList {
    form_list_with(look, crate::size::PointerState::default())
}

fn form_list_with(look: &Look, pointer: crate::size::PointerState) -> DisplayList {
    let f = ModalForm::new(300, "Import a VPN profile from a file").text("Name", "", "for example: Office").path("Profile file (.conf or .ovpn)", "", "the file your VPN provider gave you");
    let (w, h) = (1280.0, 800.0);
    let mut m = Metrics::new(w, h, 1.0, 1.0, false).with_tokens(Tokens::of(look)).with_skin(Skin::of(look));
    m.pointer = pointer;
    let mut c = ListCanvas::new(w, h);
    c.rect(Rect::new(0.0, 0.0, w, h), look.theme.bg_top);
    f.draw(&mut c, &look.theme, &m, Rect::new(0.0, 0.0, w, h));
    c.finish()
}

#[test]
fn the_save_label_and_the_field_labels_of_the_import_form_read_in_every_shipped_look() {
    let mut bad = Vec::new();
    for (k, look) in shipped_looks() {
      for (state, ptr) in pointer_states() {
       for (bn, backdrop) in [("page", look.theme.bg_top), ("light wallpaper", [215, 215, 215, 255]), ("dark wallpaper", [10, 10, 10, 255])] {
        let d = form_list_with(&look, ptr.clone());
        let mut found = false;
        for o in &d.ops {
            let Op::Text { x, y, size, color, text, .. } = o else { continue };
            if !matches!(text.as_str(), "Save" | "Cancel" | "Name" | "Profile file (.conf or .ovpn)" | "for example: Office") {
                continue;
            }
            found |= text == "Save";
            let g = ground_under(&d, *x + 1.0, *y + size / 2.0, backdrop);
            let r = iyakki_uikit::fx::contrast(*color, g);
            if r < 4.5 {
                bad.push(format!("{k} ({state}, over {bn}): {text:?} {r:.1}:1 ink {color:?} on {g:?}"));
            }
        }
        assert!(found, "{k}: the Save label is drawn");
       }
      }
    }
    assert!(bad.is_empty(), "labels below 4.5:1:\n{}", bad.join("\n"));
}

#[test]
fn the_save_and_browse_labels_read_for_any_accent_text_and_button_colour_a_theme_may_have() {
    let mut bad = Vec::new();
    let accents = [[255, 255, 255, 255], [240, 240, 255, 255], [120, 130, 140, 255], [0, 0, 0, 255], [60, 90, 200, 255], [200, 60, 60, 255]];
    let texts = [[255, 255, 255, 255], [20, 20, 20, 255], [170, 170, 170, 255]];
    let buttons = [[255, 255, 255, 255], [60, 60, 70, 255], [190, 190, 200, 255]];
    for (k, base) in shipped_looks().into_iter().take(4) {
        for a in accents {
            for t in texts {
                for b in buttons {
                    let mut look = base.clone();
                    look.theme.accent = a;
                    look.theme.text = t;
                    look.theme.button = b;
                    let d = form_list(&look);
                    for o in &d.ops {
                        let Op::Text { x, y, size, color, text, .. } = o else { continue };
                        if !matches!(text.as_str(), "Save" | "Browse") {
                            continue;
                        }
                        let g = ground_under(&d, *x + 1.0, *y + size / 2.0, look.theme.panel);
                        let r = iyakki_uikit::fx::contrast(*color, g);
                        if r < 4.5 {
                            bad.push(format!("{k}: {text:?} {r:.1}:1 ink {color:?} on {g:?} (accent {a:?} text {t:?} button {b:?})"));
                        }
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{} below 4.5:1, first:\n{}", bad.len(), bad.iter().take(12).cloned().collect::<Vec<_>>().join("\n"));
}
