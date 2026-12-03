use crate::event::UiKey;
use crate::geom::Rect;
use crate::list::DisplayList;
use crate::pathfield::*;
use crate::widgetcheck_tests::*;

const BASE: u32 = 800;
const LABEL: &str = "Backup folder";
const BROWSE: &str = "Browse for Backup folder";

fn files() -> MemFiles {
    let mut f = MemFiles::new();
    f.put("docs/notes.txt", "hello");
    f.put("docs/sub/deep.txt", "x");
    f.put("music/song.mp3", "abc");
    f.put("readme.txt", "r");
    f
}

fn field(mode: PickMode) -> PathField {
    PathField::new(BASE, LABEL, mode)
}

fn draw(p: &mut PathField, w: f32, h: f32, touch: bool, scale: f32) -> DisplayList {
    record(w, h, touch, scale, &mut |c, th, m, r| {
        p.draw(c, th, m, Rect::new(r.x + 4.0, r.y + 4.0, r.w - 8.0, r.h / 4.0));
        p.draw_overlay(c, th, m, r);
    })
}

fn view(p: &mut PathField) -> DisplayList {
    draw(p, 1280.0, 720.0, false, 1.0)
}

fn tap(p: &mut PathField, port: &mut MemFiles, name: &str) -> PathEvent {
    let d = view(p);
    p.action(action_named(&d, name), port)
}

fn rows(p: &PathField) -> Vec<String> {
    p.entries().into_iter().map(|(n, d)| if d { format!("{n}/") } else { n }).collect()
}

#[test]
fn a_closed_field_has_a_named_field_and_browse_button_at_five_sizes_and_draws_no_chooser() {
    for (w, h, touch) in SIZES {
        for scale in SCALES {
            let mut p = field(PickMode::Folder);
            let d = draw(&mut p, w, h, touch, scale);
            let n = check_hits(&d, Rect::new(0.0, 0.0, w, h), &metrics(w, h, touch, scale), "pathfield");
            assert_eq!(n, 2, "the field and Browse at {w}x{h} text {scale}");
            assert_eq!(hit_named(&d, LABEL).1.role, crate::canvas::Role::Field);
            assert_eq!(hit_named(&d, BROWSE).1.role, crate::canvas::Role::Button);
            assert!(!hits(&d).iter().any(|(_, x)| x.name == "Cancel"));
        }
    }
}

#[test]
fn the_browse_button_goes_under_the_field_when_the_pane_is_narrow() {
    let mut p = field(PickMode::File);
    let wide = draw(&mut p, 1280.0, 720.0, false, 1.0);
    let narrow = draw(&mut p, 320.0, 480.0, true, 3.0);
    let (f, b) = (hit_named(&wide, LABEL).0, hit_named(&wide, BROWSE).0);
    assert!(b.x >= f.right() && (b.y - f.y).abs() < 0.5, "beside: {f:?} {b:?}");
    let (f, b) = (hit_named(&narrow, LABEL).0, hit_named(&narrow, BROWSE).0);
    assert!(b.y >= f.bottom() - 0.5, "under: {f:?} {b:?}");
    let q = field(PickMode::File);
    let used = record(1280.0, 720.0, false, 1.0, &mut |c, th, m, r| {
        assert!(q.draw(c, th, m, r) > 0.0);
    });
    assert!(!used.ops.is_empty());
}

#[test]
fn every_state_of_the_chooser_is_named_inside_the_pane_and_big_enough_at_five_sizes() {
    for mode in [PickMode::File, PickMode::Folder] {
        for step in 0..3 {
            for (w, h, touch) in SIZES {
                for scale in SCALES {
                    let mut port = files();
                    let mut p = field(mode);
                    p.open(&mut port);
                    if step >= 1 {
                        tap(&mut p, &mut port, "New folder");
                        p.text("Photos");
                    }
                    if step == 2 {
                        tap(&mut p, &mut port, "Make folder");
                    }
                    let d = draw(&mut p, w, h, touch, scale);
                    check_hits(&d, Rect::new(0.0, 0.0, w, h), &metrics(w, h, touch, scale), "chooser");
                    check_ink_inside(&d, Rect::new(0.0, 0.0, w, h), "chooser");
                    assert!(hits(&d).iter().any(|(_, x)| x.name == "Behind the dialog"), "the backdrop at {w}x{h}");
                    assert!(hits(&d).iter().any(|(_, x)| matches!(x.name.as_str(), "Cancel" | "No")), "a way out at {w}x{h} text {scale} step {step}");
                    // nothing behind the panel can be pressed
                    assert_eq!(d.hit_test(1.0, h - 1.0).map(|x| x.name.as_str()), Some("Behind the dialog"));
                }
            }
        }
    }
}

#[test]
fn the_chooser_lists_folders_first_opens_a_folder_goes_up_and_chooses_a_file() {
    let mut port = files();
    let mut p = field(PickMode::File);
    assert_eq!(tap(&mut p, &mut port, BROWSE), PathEvent::None);
    assert!(p.is_open());
    assert_eq!(rows(&p), ["docs/", "music/", "readme.txt"]);
    assert_eq!(p.dir(), "");
    assert!(view(&mut p).texts().iter().any(|t| t.contains("Home folder")));
    tap(&mut p, &mut port, "docs/");
    assert_eq!(p.dir(), "docs");
    assert_eq!(rows(&p), ["sub/", "notes.txt"]);
    assert!(p.candidate().is_none(), "no file chosen yet: Select is not available");
    let d = view(&mut p);
    assert_eq!(hit_named(&d, "Select").1.state & crate::canvas::Hit::DISABLED, crate::canvas::Hit::DISABLED);
    assert_eq!(tap(&mut p, &mut port, "Select"), PathEvent::None, "a disabled Select does nothing");
    assert!(p.is_open());
    tap(&mut p, &mut port, "Up");
    assert_eq!(p.dir(), "");
    tap(&mut p, &mut port, "docs/");
    tap(&mut p, &mut port, "sub/");
    assert_eq!(p.dir(), "docs/sub");
    tap(&mut p, &mut port, "Up");
    tap(&mut p, &mut port, "notes.txt");
    assert_eq!(p.candidate().as_deref(), Some("docs/notes.txt"));
    assert_eq!(tap(&mut p, &mut port, "Select"), PathEvent::Changed("docs/notes.txt".into()));
    assert!(!p.is_open());
    assert_eq!(p.value(), "docs/notes.txt");
    assert_eq!(p.take_changed().as_deref(), Some("docs/notes.txt"));
    assert_eq!(p.take_changed(), None);
}

#[test]
fn a_second_tap_on_the_chosen_file_confirms_it_and_the_cancel_button_changes_nothing() {
    let mut port = files();
    let mut p = field(PickMode::File);
    tap(&mut p, &mut port, BROWSE);
    tap(&mut p, &mut port, "readme.txt");
    assert!(p.is_open());
    assert_eq!(tap(&mut p, &mut port, "readme.txt"), PathEvent::Changed("readme.txt".into()));
    let mut q = field(PickMode::File);
    q.set_value("kept.txt");
    tap(&mut q, &mut port, BROWSE);
    tap(&mut q, &mut port, "readme.txt");
    assert_eq!(tap(&mut q, &mut port, "Cancel"), PathEvent::None);
    assert!(!q.is_open());
    assert_eq!(q.value(), "kept.txt");
    assert_eq!(q.take_changed(), None);
}

#[test]
fn in_folder_mode_only_folders_are_listed_and_select_gives_the_folder_shown() {
    let mut port = files();
    let mut p = field(PickMode::Folder);
    p.set_value("docs");
    tap(&mut p, &mut port, BROWSE);
    assert_eq!(p.dir(), "docs", "it starts in the folder the field names");
    assert_eq!(rows(&p), ["sub/"]);
    tap(&mut p, &mut port, "sub/");
    assert_eq!(tap(&mut p, &mut port, "Select"), PathEvent::Changed("docs/sub".into()));
    let mut q = field(PickMode::Folder);
    tap(&mut q, &mut port, BROWSE);
    assert_eq!(rows(&q), ["docs/", "music/"]);
    assert_eq!(tap(&mut q, &mut port, "Select"), PathEvent::Changed(String::new()), "the home folder itself");
}

#[test]
fn it_starts_above_a_file_the_field_names_and_in_the_home_when_that_is_not_there() {
    let mut port = files();
    let mut p = field(PickMode::File);
    p.set_value("docs/notes.txt");
    p.open(&mut port);
    assert_eq!(p.dir(), "docs");
    let mut q = field(PickMode::Folder);
    q.set_value("gone/away");
    q.open(&mut port);
    assert_eq!(q.dir(), "");
}

#[test]
fn the_keyboard_walks_the_rows_opens_goes_up_chooses_and_closes() {
    let mut port = files();
    let mut p = field(PickMode::File);
    p.open(&mut port);
    p.key(UiKey::Enter, &mut port);
    assert_eq!(p.dir(), "docs", "Enter on a folder opens it");
    p.key(UiKey::Backspace, &mut port);
    assert_eq!(p.dir(), "", "Backspace with an empty search goes up");
    p.key(UiKey::Down, &mut port);
    p.key(UiKey::Down, &mut port);
    view(&mut p);
    assert_eq!(p.key(UiKey::Enter, &mut port), PathEvent::None, "the first Enter chooses the file");
    assert_eq!(p.candidate().as_deref(), Some("readme.txt"));
    assert_eq!(p.key(UiKey::Enter, &mut port), PathEvent::Changed("readme.txt".into()));
    p.open(&mut port);
    p.text("mus");
    assert_eq!(p.key(UiKey::Esc, &mut port), PathEvent::None);
    assert!(p.is_open(), "the first Esc clears the search");
    p.key(UiKey::Esc, &mut port);
    assert!(!p.is_open(), "the second closes");
    p.open(&mut port);
    p.text("mus");
    view(&mut p);
    assert_eq!(p.key(UiKey::Enter, &mut port), PathEvent::None);
    assert_eq!(p.dir(), "music", "the search narrowed the rows to the one folder and Enter opened it");
}

#[test]
fn a_tap_behind_the_chooser_closes_it_and_reaches_nothing_under_it() {
    let mut port = files();
    let mut p = field(PickMode::File);
    tap(&mut p, &mut port, BROWSE);
    let d = view(&mut p);
    let a = d.hit_test(2.0, 700.0).unwrap().action;
    assert_eq!(d.hit_test(2.0, 700.0).unwrap().name, "Behind the dialog");
    p.action(a, &mut port);
    assert!(!p.is_open());
    assert_eq!(p.value(), "");
}

#[test]
fn a_new_folder_is_asked_for_by_name_the_ports_question_is_shown_and_only_yes_makes_it() {
    let mut port = files();
    let mut p = field(PickMode::Folder);
    tap(&mut p, &mut port, BROWSE);
    tap(&mut p, &mut port, "New folder");
    assert!(p.wants_keyboard());
    p.text("Pho/tos\n");
    let d = view(&mut p);
    assert_eq!(hit_named(&d, "Folder name").1.value, "Photos", "a slash and a control are never part of a name");
    tap(&mut p, &mut port, "Make folder");
    let d = view(&mut p);
    assert!(d.texts().iter().any(|t| t.contains("Make the folder")), "{:?}", d.texts());
    assert!(!rows(&p).contains(&"Photos/".to_string()), "nothing made yet");
    tap(&mut p, &mut port, "Yes");
    assert!(rows(&p).contains(&"Photos/".to_string()));
    assert!(p.status().contains("Made the folder"), "{}", p.status());
    assert!(!p.wants_keyboard());
    // No leaves everything as it was
    tap(&mut p, &mut port, "New folder");
    p.text("Other");
    tap(&mut p, &mut port, "Make folder");
    tap(&mut p, &mut port, "No");
    assert!(!rows(&p).contains(&"Other/".to_string()));
    assert!(p.status().contains("Not changed"), "{}", p.status());
    // an empty name and a name the port refuses are sentences, not silence
    tap(&mut p, &mut port, "New folder");
    tap(&mut p, &mut port, "Make folder");
    assert!(p.status().contains("name"), "{}", p.status());
    p.text(".hidden");
    tap(&mut p, &mut port, "Make folder");
    assert!(p.status().contains("not allowed"), "{}", p.status());
    assert!(p.is_open());
}

#[test]
fn a_port_that_is_not_there_is_said_in_a_sentence_and_the_chooser_can_still_be_left() {
    let mut port = MemFiles::unavailable();
    let mut p = field(PickMode::File);
    tap(&mut p, &mut port, BROWSE);
    assert!(p.is_open());
    assert!(p.status().contains("not available"), "{}", p.status());
    assert!(p.entries().is_empty());
    let d = view(&mut p);
    assert!(d.texts().iter().any(|t| t.contains("not available")));
    for (w, h, touch) in SIZES {
        let d = draw(&mut p, w, h, touch, 1.0);
        check_hits(&d, Rect::new(0.0, 0.0, w, h), &metrics(w, h, touch, 1.0), "unavailable");
    }
    tap(&mut p, &mut port, "New folder");
    p.text("x");
    tap(&mut p, &mut port, "Make folder");
    assert!(p.status().contains("not available"), "{}", p.status());
    p.key(UiKey::Esc, &mut port);
    p.key(UiKey::Esc, &mut port);
    assert!(!p.is_open());
}

#[test]
fn typing_in_the_field_raises_the_keyboard_and_enter_tells_the_app_the_value() {
    let mut port = files();
    let mut p = field(PickMode::File);
    assert!(!p.wants_keyboard() && !p.wants_keys());
    assert_eq!(p.key(UiKey::Char('x'), &mut port), PathEvent::None);
    assert_eq!(p.value(), "", "not focused: the key is the app's");
    tap(&mut p, &mut port, LABEL);
    assert!(p.wants_keyboard() && p.wants_keys());
    p.text("abc\n");
    p.key(UiKey::Char('d'), &mut port);
    p.key(UiKey::Backspace, &mut port);
    assert_eq!(p.value(), "abc");
    assert_eq!(p.key(UiKey::Enter, &mut port), PathEvent::Changed("abc".into()));
    assert!(!p.wants_keyboard());
    assert_eq!(p.take_changed().as_deref(), Some("abc"));
    tap(&mut p, &mut port, LABEL);
    p.text(&"x".repeat(5000));
    assert_eq!(p.value().chars().count(), MAX_PATH);
    p.key(UiKey::Esc, &mut port);
    assert!(!p.wants_keys());
    p.set_value("a\u{0}b");
    assert_eq!(p.value(), "ab");
}

#[test]
fn a_very_long_value_and_deep_folder_name_still_draw_inside_the_pane() {
    let mut port = MemFiles::new();
    let deep = (0..40).map(|i| format!("folder-number-{i}")).collect::<Vec<_>>().join("/");
    port.put(&format!("{deep}/file.txt"), "x");
    let mut p = field(PickMode::File);
    p.set_value(&format!("{deep}/file.txt"));
    p.open(&mut port);
    assert!(p.dir().len() > 400);
    for (w, h, touch) in SIZES {
        for scale in SCALES {
            let d = draw(&mut p, w, h, touch, scale);
            check_hits(&d, Rect::new(0.0, 0.0, w, h), &metrics(w, h, touch, scale), "deep");
        }
    }
}

#[test]
fn the_screen_reader_hears_the_value_of_the_field_and_the_folder_rows_of_the_chooser() {
    let mut port = files();
    let mut p = field(PickMode::File);
    p.set_value("docs/notes.txt");
    let d = view(&mut p);
    assert_eq!(hit_named(&d, LABEL).1.value, "docs/notes.txt");
    p.open(&mut port);
    let d = view(&mut p);
    let (_, row) = hit_named(&d, "notes.txt");
    assert_eq!(row.role, crate::canvas::Role::ListItem);
    assert_eq!(row.value, "5 B");
    assert_eq!(hit_named(&d, "sub/").1.value, "Folder");
}

#[test]
fn the_source_has_no_styling_numbers_of_its_own() {
    assert!(crate::lint::style_literals(include_str!("pathfield.rs")).is_empty());
}
