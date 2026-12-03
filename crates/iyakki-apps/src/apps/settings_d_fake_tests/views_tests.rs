//! The `views` tests of `settings_d_fake_tests.rs` (one file per page, wave 0 of docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md); the module path is unchanged.

use super::*;
use iyakki_shared::views::Views;

fn views_of(p: &FakeDevicePort) -> Views {
    Views::load(&p.data_dir(), "amy")
}

#[test]
fn a_new_person_has_the_first_view_and_the_page_lists_it_with_the_settings_rows() {
    let p = FakeDevicePort::new(false, "vw-rows");
    let rows = SettingsApp::vw_rows(&p);
    assert!(matches!(rows[0], super::super::views_page::VwRow::View { number: 1, .. }));
    assert_eq!(SettingsApp::vw_len(&p), rows.len());
    assert!(rows.len() >= 6, "a view and the five setting rows");
}

#[test]
fn making_renaming_locking_and_deleting_a_view_are_kept_in_this_persons_file_and_audited() {
    let p = FakeDevicePort::new(false, "vw-edit");
    let mut a = app_on(Tab::Views);
    let form = Form::new("New view").text("Name", "Docs", "");
    assert_eq!(a.vw_submit(&p, &None, &form), Ok("Made the view Docs.".to_string()));
    let v = views_of(&p);
    assert!(v.views.iter().any(|w| w.name == "Docs"));
    let id = v.views.iter().find(|w| w.name == "Docs").unwrap().id;
    assert_eq!(a.vw_submit(&p, &Some(id), &Form::new("Rename").text("Name", "Notes", "")), Ok("Renamed to Notes.".to_string()));
    // lock it: select its row and press l
    let at = SettingsApp::vw_rows(&p).iter().position(|r| matches!(r, super::super::views_page::VwRow::View { name, .. } if name == "Notes")).unwrap();
    a.sel[a.tab] = at;
    a.handle_views(&Key::Char('l'), &p);
    assert!(views_of(&p).views.iter().find(|w| w.id == id).unwrap().locked);
    a.vw_confirm(&p, id);
    assert!(!views_of(&p).views.iter().any(|w| w.id == id));
    let audit: Vec<String> = p.audited().into_iter().map(|l| l.0).collect();
    assert_eq!(audit, ["view.edit", "view.edit", "view.lock", "view.delete"]);
}

#[test]
fn a_name_that_is_refused_shows_the_reason_and_changes_nothing() {
    let p = FakeDevicePort::new(false, "vw-refuse");
    let mut a = app_on(Tab::Views);
    let before = views_of(&p).views.len();
    assert!(a.vw_submit(&p, &None, &Form::new("New view").text("Name", "   ", "")).is_err());
    assert_eq!(views_of(&p).views.len(), before);
    assert!(p.audited().is_empty());
    // the only view cannot be deleted
    let id = views_of(&p).views[0].id;
    a.vw_confirm(&p, id);
    assert!(a.status().is_some_and(|s| !s.1));
    assert_eq!(views_of(&p).views.len(), before);
}

#[test]
fn the_step_keys_the_lock_return_and_the_layout_switches_save_and_the_own_keys_form_validates() {
    let p = FakeDevicePort::new(false, "vw-switches");
    let mut a = app_on(Tab::Views);
    let k0 = views_of(&p).key_set;
    a.handle_views(&Key::Char('k'), &p);
    assert_ne!(views_of(&p).key_set, k0);
    let r0 = views_of(&p).reset_on_lock;
    a.handle_views(&Key::Char('o'), &p);
    assert_eq!(views_of(&p).reset_on_lock, !r0);
    let l0 = views_of(&p).remember_layout;
    a.handle_views(&Key::Char('y'), &p);
    assert_eq!(views_of(&p).remember_layout, !l0);
    a.handle_views(&Key::Char('i'), &p);
    assert!(views_of(&p).is_single("*"));
    a.handle_views(&Key::Char('i'), &p);
    assert!(!views_of(&p).is_single("*"));
    let ok = Form::new("keys").text("Previous", "J", "").text("Next", "K", "");
    assert!(a.vw_keys_submit(&p, &ok).unwrap().contains("Own step keys"));
    assert!(views_of(&p).custom_keys.is_some());
    let bad = Form::new("keys").text("Previous", "M", "").text("Next", "K", "");
    assert!(a.vw_keys_submit(&p, &bad).is_err(), "a key the shell uses is refused");
    let audit: Vec<String> = p.audited().into_iter().map(|l| l.0).collect();
    assert_eq!(audit, ["view.layout", "view.single", "view.single", "view.keys"]);
}

#[test]
fn a_template_makes_a_named_view_and_the_page_draws_at_several_sizes() {
    let p = FakeDevicePort::new(false, "vw-draw");
    let mut a = app_on(Tab::Views);
    let item = format!("{} ({})", iyakki_shared::views::TEMPLATES[0].name, iyakki_shared::views::TEMPLATES[0].tiles.iter().map(|t| t.to_uppercase()).collect::<Vec<_>>().join(", "));
    a.vw_pick(&p, &item);
    assert!(views_of(&p).views.iter().any(|w| w.name.starts_with(iyakki_shared::views::TEMPLATES[0].name)));
    for (w, h) in SIZES {
        let g = draw_at(&mut a, w, h, |a, g, r, s| a.render_views(g, r, s, &p));
        assert!(g.layout_log.texts.iter().any(|t| t.3.contains("Views (up to")), "{w}x{h}");
    }
}
