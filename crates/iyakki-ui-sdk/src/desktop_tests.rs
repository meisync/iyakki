use super::*;
use iyakki_uikit::look::{DockPos, Look};
use iyakki_uikit::wallpaper;

fn screen(id: u32, x: i32, y: i32, w: u32, h: u32, primary: bool) -> Screen {
    Screen { id, name: format!("s{id}"), width: w, height: h, scale: 1.0, x, y, primary }
}

#[test]
fn a_screen_is_portrait_only_when_it_is_taller_than_wide() {
    assert_eq!(screen(1, 0, 0, 800, 600, true).orientation(), Orientation::Landscape);
    assert_eq!(screen(1, 0, 0, 600, 800, true).orientation(), Orientation::Portrait);
    assert_eq!(screen(1, 0, 0, 100, 100, true).orientation(), Orientation::Landscape);
}

#[test]
fn logical_size_divides_the_pixels_by_the_density() {
    let mut s = screen(1, 0, 0, 1920, 1080, true);
    s.scale = 2.0;
    assert_eq!(s.logical_size(), (960.0, 540.0));
}

#[test]
fn an_empty_arrangement_gets_one_primary_1280_by_720_screen() {
    let a = Arrangement::new(vec![]);
    assert_eq!(a.screens().len(), 1);
    let s = &a.screens()[0];
    assert_eq!((s.id, s.width, s.height, s.scale, s.primary), (0, 1280, 720, 1.0, true));
}

#[test]
fn only_the_first_primary_screen_stays_primary() {
    let a = Arrangement::new(vec![screen(1, 0, 0, 800, 600, true), screen(2, 800, 0, 800, 600, true)]);
    let flags: Vec<bool> = a.screens().iter().map(|s| s.primary).collect();
    assert_eq!(flags, vec![true, false]);
}

#[test]
fn when_no_screen_is_primary_the_first_one_becomes_primary() {
    let a = Arrangement::new(vec![screen(1, 0, 0, 800, 600, false), screen(2, 800, 0, 800, 600, false)]);
    assert_eq!(a.primary().id, 1);
    assert!(a.screens()[0].primary);
    assert!(!a.screens()[1].primary);
}

#[test]
fn a_bad_density_is_replaced_by_one() {
    for bad in [0.0f32, -2.0, f32::NAN, f32::INFINITY] {
        let mut s = screen(1, 0, 0, 800, 600, true);
        s.scale = bad;
        let a = Arrangement::new(vec![s]);
        assert_eq!(a.screens()[0].scale, 1.0, "input {bad}");
    }
}

#[test]
fn single_makes_one_primary_screen_of_the_given_size() {
    let a = Arrangement::single(1024, 768);
    assert_eq!(a.screens().len(), 1);
    assert_eq!((a.primary().width, a.primary().height), (1024, 768));
}

#[test]
fn resolve_answers_the_primary_screen_for_an_unknown_id() {
    let a = Arrangement::new(vec![screen(1, 0, 0, 800, 600, true), screen(2, 800, 0, 640, 480, false)]);
    assert_eq!(a.resolve(2).width, 640);
    assert_eq!(a.resolve(99).id, 1);
}

#[test]
fn screen_at_includes_the_top_left_and_excludes_the_right_and_bottom_edges() {
    let a = Arrangement::new(vec![screen(1, 0, 0, 800, 600, true), screen(2, 800, 0, 640, 480, false)]);
    assert_eq!(a.screen_at(0, 0).map(|s| s.id), Some(1));
    assert_eq!(a.screen_at(799, 599).map(|s| s.id), Some(1));
    assert_eq!(a.screen_at(800, 0).map(|s| s.id), Some(2));
    assert_eq!(a.screen_at(800, 480).map(|s| s.id), None);
    assert_eq!(a.screen_at(-1, 0).map(|s| s.id), None);
}

#[test]
fn the_last_screen_cannot_be_unplugged() {
    let mut a = Arrangement::single(800, 600);
    assert!(!a.unplug(0));
    assert_eq!(a.screens().len(), 1);
}

#[test]
fn unplugging_an_unknown_screen_changes_nothing() {
    let mut a = Arrangement::new(vec![screen(1, 0, 0, 800, 600, true), screen(2, 800, 0, 640, 480, false)]);
    assert!(!a.unplug(7));
    assert_eq!(a.screens().len(), 2);
}

#[test]
fn unplugging_the_primary_hands_primary_to_the_first_left() {
    let mut a = Arrangement::new(vec![screen(1, 0, 0, 800, 600, true), screen(2, 800, 0, 640, 480, false)]);
    assert!(a.unplug(1));
    assert_eq!(a.screens().len(), 1);
    assert_eq!(a.primary().id, 2);
    assert!(a.screens()[0].primary);
}

#[test]
fn unplugging_a_screen_forgets_its_wallpaper_choice() {
    let look = Look::default();
    let mut a = Arrangement::new(vec![screen(1, 0, 0, 800, 600, true), screen(2, 800, 0, 640, 480, false)]);
    a.set_wallpaper(2, wallpaper::Id::Dusk);
    assert_eq!(a.wallpaper_for(&look, 2), wallpaper::Id::Dusk);
    assert!(a.unplug(2));
    assert_eq!(a.wallpaper_for(&look, 2), look.wallpaper);
}

#[test]
fn a_secondary_screen_docks_off_by_default_and_the_primary_uses_the_look() {
    let look = Look::default();
    let a = Arrangement::new(vec![screen(1, 0, 0, 800, 600, true), screen(2, 800, 0, 640, 480, false)]);
    assert_eq!(a.dock_for(&look, 1), look.dock.position);
    assert!(matches!(a.dock_for(&look, 2), DockPos::Off));
}

#[test]
fn a_chosen_dock_position_is_kept_for_its_screen() {
    let look = Look::default();
    let mut a = Arrangement::new(vec![screen(1, 0, 0, 800, 600, true), screen(2, 800, 0, 640, 480, false)]);
    a.set_dock(1, DockPos::Off);
    assert!(matches!(a.dock_for(&look, 1), DockPos::Off));
}

#[test]
fn setting_the_dock_of_an_unknown_screen_sets_the_primary_one() {
    let look = Look::default();
    let mut a = Arrangement::new(vec![screen(1, 0, 0, 800, 600, true), screen(2, 800, 0, 640, 480, false)]);
    a.set_dock(99, DockPos::Off);
    assert!(matches!(a.dock_for(&look, 1), DockPos::Off));
}

#[test]
fn a_screen_without_a_choice_uses_the_looks_wallpaper() {
    let look = Look::default();
    let mut a = Arrangement::new(vec![screen(1, 0, 0, 800, 600, true), screen(2, 800, 0, 640, 480, false)]);
    assert_eq!(a.wallpaper_for(&look, 1), look.wallpaper);
    a.set_wallpaper(1, wallpaper::Id::Slate);
    assert_eq!(a.wallpaper_for(&look, 1), wallpaper::Id::Slate);
    assert_eq!(a.wallpaper_for(&look, 2), look.wallpaper);
}

#[test]
fn a_dock_status_keeps_at_most_forty_characters_and_no_control_characters() {
    let s = DockStatus::new(Some(3), "ok\u{7}line");
    assert_eq!((s.badge, s.line.as_str()), (Some(3), "okline"));
    assert_eq!(DockStatus::new(None, &"x".repeat(60)).line.chars().count(), STATUS_MAX);
    assert_eq!(DockStatus::new(None, &"\u{e9}".repeat(50)).line.chars().count(), 40);
    assert_eq!(STATUS_MAX, 40);
}

#[test]
fn a_dock_status_default_has_no_badge_and_no_line() {
    let d = DockStatus::default();
    assert_eq!(d.badge, None);
    assert_eq!(d.line, "");
}

#[test]
fn the_mem_dock_pins_only_apps_it_knows() {
    let mut d = MemDock::knowing(&["mail", "files"]);
    assert_eq!(d.pin("mail"), Ok(()));
    assert_eq!(d.pin("mail"), Ok(()));
    assert_eq!(d.pinned(), vec!["mail".to_string()]);
    assert_eq!(d.pin("zzz"), Err(DeskError::UnknownApp));
    assert_eq!(d.pinned().len(), 1);
}

#[test]
fn the_mem_dock_unpins_and_ignores_an_app_that_is_not_pinned() {
    let mut d = MemDock::knowing(&["mail"]);
    d.pin("mail").unwrap();
    assert_eq!(d.unpin("mail"), Ok(()));
    assert!(d.pinned().is_empty());
    assert_eq!(d.unpin("mail"), Ok(()));
}

#[test]
fn the_mem_dock_opens_only_known_apps_and_records_them() {
    let mut d = MemDock::knowing(&["mail"]);
    assert_eq!(d.open("mail"), Ok(()));
    assert_eq!(d.open("nope"), Err(DeskError::UnknownApp));
    assert_eq!(d.opened, vec!["mail".to_string()]);
}

#[test]
fn the_mem_dock_keeps_the_last_status_of_each_app() {
    let mut d = MemDock::knowing(&["mail"]);
    d.set_status("mail", DockStatus::new(Some(2), "two new"));
    d.set_status("mail", DockStatus::new(None, "quiet"));
    assert_eq!(d.status.get("mail"), Some(&DockStatus::new(None, "quiet")));
}

#[test]
fn the_mem_wallpaper_starts_on_the_theme_and_remembers_each_screen() {
    let mut w = MemWallpaper::default();
    assert_eq!(w.get(5), wallpaper::Id::Theme);
    assert_eq!(w.set(5, wallpaper::Id::Dusk), Ok(()));
    assert_eq!(w.get(5), wallpaper::Id::Dusk);
    assert_eq!(w.get(6), wallpaper::Id::Theme);
}

#[test]
fn text_over_a_wallpaper_is_the_looks_text_when_it_reads_else_black_or_white() {
    let look = Look::default();
    let own = look.theme.text;
    let daylight_bg = [235u8, 240, 248, 255];
    let dusk_bg = [24u8, 22, 48, 255];
    let r = text_over_wallpaper(&look, wallpaper::Id::Daylight);
    if iyakki_uikit::usertheme::contrast(own, daylight_bg) >= 4.5 {
        assert_eq!(r, own);
    } else {
        assert_eq!(r, [0, 0, 0, 255]);
    }
    let d = text_over_wallpaper(&look, wallpaper::Id::Dusk);
    if iyakki_uikit::usertheme::contrast(own, dusk_bg) >= 4.5 {
        assert_eq!(d, own);
    } else {
        assert_eq!(d, [255, 255, 255, 255]);
    }
}

#[test]
fn a_pane_and_view_info_hold_what_they_were_given() {
    let p = Pane { screen: 2, view: "main".into(), w: 320.0, h: 240.0 };
    assert_eq!((p.screen, p.view.as_str(), p.w, p.h), (2, "main", 320.0, 240.0));
    let v = ViewInfo { name: "work".into(), index: 1, count: 3 };
    assert_eq!((v.index, v.count), (1, 3));
}
