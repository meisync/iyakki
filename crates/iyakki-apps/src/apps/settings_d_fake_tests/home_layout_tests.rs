//! The `home_layout` tests of `settings_d_fake_tests.rs` (one file per page, wave 0 of docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md); the module path is unchanged.

use super::*;
use super::super::homelayout_page::HlRow;
use iyakki_shared::layout::Layout;
use iyakki_shared::store_tilehub::{Caps, TileEntry};

fn store_tile(name: &str, group: &str) -> TileEntry {
    TileEntry {
        key: format!("tile/shared/{name}"),
        name: name.into(),
        title: name.to_uppercase(),
        icon: String::new(),
        icon_picture: None,
        group: group.into(),
        version: "1".into(),
        publisher: "test".into(),
        trust: "test".into(),
        dev: false,
        dir: None,
        scope: iyakki_shared::skills::Scope::Shared,
        caps: Caps::default(),
        wasm: false,
    }
}

fn layout_of(p: &FakeDevicePort) -> Layout {
    Layout::load(&p.data_dir(), "amy")
}

#[test]
fn the_rows_are_the_groups_the_tiles_of_the_shell_and_the_store_tiles_this_person_sees() {
    let p = FakeDevicePort::new(false, "hl-rows");
    *p.tiles.lock().unwrap() = vec![store_tile("calc", "tools")];
    let rows = SettingsApp::hl_rows(&p);
    let titles: Vec<String> = rows.iter().filter_map(|r| if let HlRow::Tile { title, .. } = r { Some(title.clone()) } else { None }).collect();
    assert!(titles.contains(&"CHAT".to_string()) && titles.contains(&"CALC".to_string()), "{titles:?}");
    assert!(!titles.contains(&"USERS".to_string()), "USERS is for people who manage users");
    p.manage_users.store(true, std::sync::atomic::Ordering::SeqCst);
    assert!(SettingsApp::hl_rows(&p).iter().any(|r| matches!(r, HlRow::Tile { title, .. } if title == "USERS")));
    assert_eq!(SettingsApp::hl_len(&p), SettingsApp::hl_rows(&p).len());
}

#[test]
fn a_group_is_made_a_tile_is_moved_and_put_back_in_this_persons_own_layout_file() {
    let p = FakeDevicePort::new(false, "hl-move");
    *p.tiles.lock().unwrap() = vec![store_tile("calc", "tools")];
    let mut a = app_on(Tab::HomeLayout);
    assert_eq!(a.hl_submit(&p, &None, &Form::new("New group").text("Name", "Games", "")), Ok("Made the group Games.".to_string()));
    assert_eq!(p.audited(), vec![("layout.group".to_string(), "Games".to_string())]);
    let key = iyakki_shared::layout::app_key("calc");
    a.hl_pick(&p, &key, "Games");
    assert!(a.status().is_some_and(|s| s.1 && s.0.contains("Moved to Games")));
    assert!(layout_of(&p).placed.contains_key(&key));
    let at = SettingsApp::hl_rows(&p).iter().position(|r| matches!(r, HlRow::Tile { key: k, .. } if *k == key)).unwrap();
    a.sel[a.tab] = at;
    a.handle_homelayout(&Key::Char('p'), &p);
    assert!(!layout_of(&p).placed.contains_key(&key));
    assert!(a.status().is_some_and(|s| s.0.contains("back in its own group")));
}

#[test]
fn a_group_name_that_is_refused_and_the_built_in_groups_are_not_changed() {
    let p = FakeDevicePort::new(false, "hl-refuse");
    let mut a = app_on(Tab::HomeLayout);
    assert!(a.hl_submit(&p, &None, &Form::new("New group").text("Name", "", "")).is_err());
    assert!(p.audited().is_empty());
    a.sel[a.tab] = 0; // the first row is a built-in group
    a.handle_homelayout(&Key::Char('x'), &p);
    assert!(a.status().is_some_and(|s| !s.1 && s.0.contains("cannot be deleted")));
    a.handle_homelayout(&Key::Char('r'), &p);
    assert!(a.status().is_some_and(|s| !s.1 && s.0.contains("keep their names")));
}

#[test]
fn only_an_administrator_sets_or_clears_the_default_layout_and_both_are_audited() {
    let deny = FakeDevicePort::new(false, "hl-deny");
    let mut a = app_on(Tab::HomeLayout);
    a.handle_homelayout(&Key::Char('d'), &deny);
    assert!(a.status().is_some_and(|s| !s.1 && s.0.contains("administrator")));
    a.hl_confirm(&deny, &ConfirmKind::HomeDefaultSet);
    assert!(!Layout::has_default(&deny.data_dir()), "a hand-made confirm does nothing for a person who is not an administrator");

    let p = FakeDevicePort::new(true, "hl-admin");
    a.handle_homelayout(&Key::Char('c'), &p);
    assert!(a.status().is_some_and(|s| !s.1 && s.0.contains("No default layout")));
    a.hl_confirm(&p, &ConfirmKind::HomeDefaultSet);
    assert!(Layout::has_default(&p.data_dir()));
    a.hl_confirm(&p, &ConfirmKind::HomeDefaultClear);
    assert!(!Layout::has_default(&p.data_dir()));
    assert_eq!(p.audited(), vec![("layout.default.set".to_string(), String::new()), ("layout.default.clear".to_string(), String::new())]);
}

#[test]
fn the_page_draws_at_several_sizes() {
    let p = FakeDevicePort::new(true, "hl-draw");
    *p.tiles.lock().unwrap() = vec![store_tile("calc", "tools")];
    let mut a = app_on(Tab::HomeLayout);
    for (w, h) in SIZES {
        let g = draw_at(&mut a, w, h, |a, g, r, s| a.render_homelayout(g, r, s, &p));
        assert!(g.hits.iter().any(|h| matches!(h.ev, Event::Row(_))), "{w}x{h}: rows to click");
    }
}
