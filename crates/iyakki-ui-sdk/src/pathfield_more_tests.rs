//! F-SDK-623, second slice (2026-12-02, lane C): file-name filters by extension and a save-as mode with a typed new file name, the two parts the
//! first slice listed as not built. Written before the code (TDD-RULE). To remove: delete this file and its `mod` line in lib.rs; in pathfield.rs drop
//! `PickMode::Save`, `State::SaveName`, `set_extensions`, `A_SAVE` and their lines.

use crate::event::UiKey;
use crate::geom::Rect;
use crate::list::DisplayList;
use crate::pathfield::*;
use crate::widgetcheck_tests::*;

const BASE: u32 = 800;

fn files() -> MemFiles {
    let mut f = MemFiles::new();
    f.put("docs/notes.txt", "hello");
    f.put("docs/readme.md", "r");
    f.put("docs/Photo.JPG", "p");
    f.put("docs/sub/deep.txt", "x");
    f
}

fn draw(p: &mut PathField, w: f32, h: f32, touch: bool, scale: f32) -> DisplayList {
    record(w, h, touch, scale, &mut |c, th, m, r| {
        p.draw(c, th, m, Rect::new(r.x + 4.0, r.y + 4.0, r.w - 8.0, r.h / 4.0));
        p.draw_overlay(c, th, m, r);
    })
}

fn tap(p: &mut PathField, port: &mut MemFiles, name: &str) -> PathEvent {
    let d = draw(p, 1280.0, 720.0, false, 1.0);
    p.action(action_named(&d, name), port)
}

fn rows(p: &PathField) -> Vec<String> {
    p.entries().into_iter().map(|(n, d)| if d { format!("{n}/") } else { n }).collect()
}

fn open_docs(p: &mut PathField, port: &mut MemFiles) {
    p.set_value("docs/notes.txt");
    tap(p, port, "Browse for Where");
}

#[test]
fn an_extension_filter_hides_the_other_files_keeps_every_folder_and_ignores_case() {
    let mut port = files();
    let mut p = PathField::new(BASE, "Where", PickMode::File);
    p.set_extensions(&["txt", "jpg"]);
    open_docs(&mut p, &mut port);
    assert_eq!(rows(&p), vec!["sub/", "notes.txt", "Photo.JPG"], "folders first, only .txt and .jpg files, whatever the case");
}

#[test]
fn a_dot_in_the_filter_is_allowed_and_an_empty_filter_shows_everything() {
    let mut port = files();
    let mut p = PathField::new(BASE, "Where", PickMode::File);
    p.set_extensions(&[".md"]);
    open_docs(&mut p, &mut port);
    assert_eq!(rows(&p), vec!["sub/", "readme.md"]);
    p.close();
    p.set_extensions(&[]);
    open_docs(&mut p, &mut port);
    assert_eq!(rows(&p).len(), 4, "the folder and three files");
}

#[test]
fn the_filter_is_said_in_the_chooser_so_a_person_knows_why_a_file_is_missing() {
    let mut port = files();
    let mut p = PathField::new(BASE, "Where", PickMode::File);
    p.set_extensions(&["txt"]);
    open_docs(&mut p, &mut port);
    let d = draw(&mut p, 1280.0, 720.0, false, 1.0);
    assert!(d.texts().iter().any(|t| t.contains(".txt")), "{:?}", d.texts());
}

#[test]
fn save_as_asks_for_a_file_name_in_the_folder_shown_and_gives_the_whole_path() {
    let mut port = files();
    let mut p = PathField::new(BASE, "Where", PickMode::Save);
    open_docs(&mut p, &mut port);
    assert_eq!(p.dir(), "docs");
    assert_eq!(tap(&mut p, &mut port, "Save here"), PathEvent::None);
    assert!(p.wants_keyboard(), "a name is typed now");
    p.text("fresh/report.txt\n");
    let d = draw(&mut p, 1280.0, 720.0, false, 1.0);
    assert_eq!(hit_named(&d, "File name").1.value, "freshreport.txt", "a slash and a control are never part of a name");
    assert_eq!(tap(&mut p, &mut port, "Save"), PathEvent::Changed("docs/freshreport.txt".into()));
    assert_eq!(p.value(), "docs/freshreport.txt");
    assert!(!p.is_open());
}

#[test]
fn an_empty_name_and_a_dot_name_are_sentences_and_a_name_of_a_folder_is_refused() {
    let mut port = files();
    let mut p = PathField::new(BASE, "Where", PickMode::Save);
    open_docs(&mut p, &mut port);
    tap(&mut p, &mut port, "Save here");
    assert_eq!(tap(&mut p, &mut port, "Save"), PathEvent::None);
    assert!(p.status().contains("name"), "{}", p.status());
    p.text("..");
    assert_eq!(tap(&mut p, &mut port, "Save"), PathEvent::None);
    assert!(p.status().contains("not allowed"), "{}", p.status());
    for _ in 0..2 {
        p.key(UiKey::Backspace, &mut port);
    }
    p.text("sub");
    assert_eq!(tap(&mut p, &mut port, "Save"), PathEvent::None);
    assert!(p.status().contains("folder"), "{}", p.status());
    assert!(p.is_open());
}

#[test]
fn a_name_that_is_already_a_file_needs_a_second_press_to_replace_it() {
    let mut port = files();
    let mut p = PathField::new(BASE, "Where", PickMode::Save);
    open_docs(&mut p, &mut port);
    tap(&mut p, &mut port, "Save here");
    p.text("notes.txt");
    assert_eq!(tap(&mut p, &mut port, "Save"), PathEvent::None);
    assert!(p.status().contains("already"), "{}", p.status());
    assert_eq!(tap(&mut p, &mut port, "Save"), PathEvent::Changed("docs/notes.txt".into()));
}

#[test]
fn typing_again_takes_back_the_replace_answer_and_a_tap_on_a_file_fills_its_name() {
    let mut port = files();
    let mut p = PathField::new(BASE, "Where", PickMode::Save);
    open_docs(&mut p, &mut port);
    tap(&mut p, &mut port, "notes.txt");
    tap(&mut p, &mut port, "Save here");
    let d = draw(&mut p, 1280.0, 720.0, false, 1.0);
    assert_eq!(hit_named(&d, "File name").1.value, "notes.txt", "the tapped file's name is the start");
    tap(&mut p, &mut port, "Save");
    p.text("2");
    assert_eq!(tap(&mut p, &mut port, "Save"), PathEvent::Changed("docs/notes.txt2".into()), "a new name is not a replace");
}

#[test]
fn the_keyboard_saves_with_enter_and_goes_back_to_the_list_with_esc() {
    let mut port = files();
    let mut p = PathField::new(BASE, "Where", PickMode::Save);
    open_docs(&mut p, &mut port);
    tap(&mut p, &mut port, "Save here");
    p.key(UiKey::Esc, &mut port);
    assert!(p.is_open() && !p.wants_keyboard(), "Esc is back at the list");
    tap(&mut p, &mut port, "Save here");
    for c in "a.txt".chars() {
        p.key(UiKey::Char(c), &mut port);
    }
    assert_eq!(p.key(UiKey::Enter, &mut port), PathEvent::Changed("docs/a.txt".into()));
}

#[test]
fn the_save_as_chooser_is_named_inside_the_pane_and_big_enough_at_every_size() {
    for (w, h, touch) in SIZES {
        for s in SCALES {
            let mut port = files();
            let mut p = PathField::new(BASE, "Where", PickMode::Save);
            open_docs(&mut p, &mut port);
            let d = draw(&mut p, w, h, touch, s);
            let m = metrics(w, h, touch, s);
            check_hits(&d, Rect::new(0.0, 0.0, w, h), &m, "save as list");
            let (_, hit) = hit_named(&d, "Save here");
            p.action(hit.action, &mut port);
            p.text("a.txt");
            let d = draw(&mut p, w, h, touch, s);
            check_hits(&d, Rect::new(0.0, 0.0, w, h), &m, "save as name");
            assert!(d.texts().iter().any(|t| t.contains("Save as")), "the title says what it is");
        }
    }
}
