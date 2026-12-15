use crate::canvas::Role;
use crate::cards::Tone;
use crate::geom::Rect;
use crate::list::Op;
use crate::look::Look;
use crate::setup::SetupTone;
use crate::storetile::*;
use crate::widgetcheck_tests::*;

fn th() -> crate::theme::Theme {
    Look::default().theme
}

#[test]
fn every_status_has_its_colour_and_its_words() {
    let want = [
        (TileStatus::Installed, Tone::Ok, "Installed"),
        (TileStatus::NotInstalled, Tone::Neutral, "Not installed"),
        (TileStatus::UpdateAvailable, Tone::Warn, "Update available"),
        (TileStatus::Installing, Tone::Accent, "Installing"),
        (TileStatus::NeedsFirmware, Tone::Err, "Firmware missing"),
        (TileStatus::Failed, Tone::Err, "Failed"),
    ];
    for (s, tone, words) in want {
        assert_eq!((s.tone(), s.words()), (tone, words), "{s:?}");
    }
}

#[test]
fn a_setup_card_maps_to_the_status_by_its_tone_its_words_and_a_newer_version() {
    assert_eq!(status_of_setup("Not installed", SetupTone::Plain, ""), TileStatus::NotInstalled);
    assert_eq!(status_of_setup("Running", SetupTone::Good, ""), TileStatus::Installed);
    assert_eq!(status_of_setup("Running", SetupTone::Good, "1.2"), TileStatus::UpdateAvailable);
    assert_eq!(status_of_setup("Installing 40 %", SetupTone::Busy, ""), TileStatus::Installing);
    assert_eq!(status_of_setup("Firmware missing", SetupTone::Bad, ""), TileStatus::NeedsFirmware);
    assert_eq!(status_of_setup("Failed", SetupTone::Bad, ""), TileStatus::Failed);
}

#[test]
fn a_driver_row_keeps_its_words_and_maps_to_the_status() {
    assert_eq!(status_of_driver("driver loaded", false), TileStatus::Installed);
    assert_eq!(status_of_driver("Installed", true), TileStatus::Installed);
    assert_eq!(status_of_driver("no driver", false), TileStatus::NotInstalled);
    assert_eq!(status_of_driver("firmware missing", false), TileStatus::NeedsFirmware);
    assert_eq!(status_of_driver("install failed", false), TileStatus::Failed);
}

#[test]
fn a_percentage_in_the_words_is_the_progress() {
    assert_eq!(progress_of("Installing 40 %"), Some(0.4));
    assert_eq!(progress_of("Installing 7%"), Some(0.07));
    assert_eq!(progress_of("Installing"), None);
    assert_eq!(progress_of("Installing 250 %"), Some(1.0));
}

#[test]
fn a_tile_has_one_primary_action_and_none_while_a_job_runs() {
    for s in [TileStatus::NotInstalled, TileStatus::Installed, TileStatus::UpdateAvailable, TileStatus::NeedsFirmware, TileStatus::Failed] {
        assert_eq!(primary_for(s, "Install"), Some("Install"), "{s:?}");
        assert_eq!(primary_for(s, ""), None, "{s:?}: nothing to press");
    }
    assert_eq!(primary_for(TileStatus::Installing, "Install"), None);
}

#[test]
fn an_icon_is_found_by_id_section_or_kind_and_is_always_a_drawable_name() {
    for (id, section, kind, want) in [("kokoro", "", "", "speaker"), ("gitea", "coding", "", "git"), ("duckdb", "data", "", "data"), ("k3s", "cluster", "", "k8s"), ("claude-code", "", "", "spark"), ("", "", "skill", "skills"), ("zzz", "", "", "apps")] {
        let got = tile_icon(id, section, kind);
        assert_eq!(got, want, "{id}/{section}/{kind}");
        assert!(crate::icons::shapes(got).is_some(), "{got} is a drawn icon");
    }
}

#[test]
fn the_grid_reflows_from_one_to_five_columns_with_the_width_and_the_text_size() {
    let cols = |w: f32, scale: f32| {
        let m = metrics(w, 800.0, false, scale);
        tile_cols(&m, w)
    };
    assert_eq!(cols(360.0, 1.0), 2, "a phone: two");
    assert_eq!(cols(800.0, 1.0), 4, "a tablet: four");
    assert!((4..=5).contains(&cols(1280.0, 1.0)), "a desktop: four or five");
    assert_eq!(cols(3000.0, 1.0), 5, "never more than five");
    assert_eq!(cols(360.0, 3.0), 1, "text three times as big: one");
    let m = metrics(800.0, 800.0, false, 1.0);
    let (cols, w) = (tile_cols(&m, 800.0), 800.0);
    assert!(tile_width(&m, w, cols) * cols as f32 + (cols - 1) as f32 * m.gap(crate::tokens::Space::Md) <= w + 0.01);
}

fn sample() -> Vec<StoreTile<'static>> {
    let mut a = StoreTile::new("Kokoro", TileStatus::NotInstalled, 10);
    a.icon = "speaker";
    a.about = "An English reading voice, run by Lemonade.";
    a.status = "Not installed";
    a.primary = Some(TilePrimary { label: "Install", name: "Install Kokoro", action: 110, enabled: true });
    let mut b = StoreTile::new("Gitea (versioning for your work)", TileStatus::Installed, 11);
    b.icon = "git";
    b.about = "Keeps your projects versioned.";
    b.status = "Running";
    b.primary = Some(TilePrimary { label: "Open", name: "Open Gitea (versioning for your work)", action: 111, enabled: true });
    let mut c = StoreTile::new("Ollama", TileStatus::Installing, 12);
    c.icon = "spark";
    c.status = "Installing 40 %";
    c.progress = Some(0.4);
    let mut d = StoreTile::new("Camera", TileStatus::NeedsFirmware, 13);
    d.icon = "camera";
    d.status = "firmware missing";
    d.primary = Some(TilePrimary { label: "Install from a folder", name: "Install from a folder Camera", action: 113, enabled: false });
    vec![a, b, c, d]
}

#[test]
fn a_tile_draws_its_icon_name_line_chip_and_one_button_in_the_status_colour() {
    let t = th();
    let tiles = sample();
    let d = record(360.0, 800.0, true, 1.0, &mut |c, th, m, r| {
        tile_grid(c, th, m, r, &tiles);
    });
    for want in ["Kokoro", "An English reading voice, run by Lemonade.", "Not installed", "Install", "Running", "Open"] {
        let head: String = want.chars().take(10).collect();
        assert!(d.texts().iter().any(|x| x.starts_with(&head)), "{want}: {:?}", d.texts());
    }
    // the chips: green for installed, red for firmware, neutral for not installed
    let pill = |c: [u8; 4]| d.ops.iter().any(|o| matches!(o, Op::RoundRect(_, _, k) if *k == c));
    assert!(pill(t.ok), "installed is green");
    assert!(pill(t.err), "firmware missing is red");
    assert!(pill(t.card_sel), "not installed is neutral");
    assert!(pill(t.accent), "installing fills the bar in the accent");
    // installing shows a progress readout instead of a button
    assert!(d.texts().contains(&"40 %"), "{:?}", d.texts());
}

#[test]
fn a_tile_is_reachable_by_the_names_the_old_list_used() {
    let tiles = sample();
    let d = record(800.0, 800.0, false, 1.0, &mut |c, th, m, r| {
        tile_grid(c, th, m, r, &tiles);
    });
    let names: Vec<String> = d.a11y().iter().map(|n| n.name.clone()).collect();
    for want in ["Details Kokoro", "Install Kokoro", "Details Gitea (versioning for your work)", "Open Gitea (versioning for your work)", "Details Ollama", "Install from a folder Camera"] {
        assert!(names.iter().any(|n| n == want), "{want}: {names:?}");
    }
    assert_eq!(action_named(&d, "Install Kokoro"), 110);
    assert_eq!(action_named(&d, "Details Kokoro"), 10);
    assert!(!names.iter().any(|n| n == "Install Ollama"), "no button while it installs");
    let (_, off) = hit_named(&d, "Install from a folder Camera");
    assert!(off.state & crate::canvas::Hit::DISABLED != 0, "a blocked button says so");
    // the button's region lies inside the tile and is on top of it (later in the list)
    let all = hits(&d);
    let card = all.iter().position(|(_, h)| h.name == "Details Kokoro").unwrap();
    let btn = all.iter().position(|(_, h)| h.name == "Install Kokoro").unwrap();
    assert!(btn > card);
    let (cr, br) = (all[card].0, all[btn].0);
    assert!(br.x >= cr.x && br.right() <= cr.right() + 0.01 && br.bottom() <= cr.bottom() + 0.01, "{br:?} in {cr:?}");
}

#[test]
fn the_tiles_stay_inside_the_pane_and_every_target_is_big_enough_at_three_widths_and_two_text_sizes() {
    let tiles = sample();
    for (w, touch) in [(360.0f32, true), (800.0, false), (1280.0, false)] {
        for scale in [1.0f32, 3.0] {
            let mut used = 0.0;
            let d = record(w, 2000.0, touch, scale, &mut |c, th, m, r| used = tile_grid(c, th, m, r, &tiles));
            let m = metrics(w, 2000.0, touch, scale);
            assert!(used > 0.0);
            for (r, h) in hits(&d) {
                assert!(r.x >= -0.01 && r.right() <= w + 0.01, "{w}x{scale}: {} leaves the pane: {r:?}", h.name);
                if h.role == Role::Button && (h.name.starts_with("Install") || h.name.starts_with("Open")) {
                    assert!(r.h >= m.min_target() - 0.01, "{w}x{scale}: {} is {} high", h.name, r.h);
                }
            }
            // the tiles of one row are as high as tile_height says and never overlap
            let card: Vec<Rect> = hits(&d).into_iter().filter(|(_, h)| h.name.starts_with("Details ")).map(|(r, _)| r).collect();
            for r in &card {
                assert!((r.h - tile_height(&m)).abs() < 0.01);
            }
            for (i, a) in card.iter().enumerate() {
                for b in card.iter().skip(i + 1) {
                    let apart = a.right() <= b.x + 0.01 || b.right() <= a.x + 0.01 || a.bottom() <= b.y + 0.01 || b.bottom() <= a.y + 0.01;
                    assert!(apart, "{w}x{scale}: tiles overlap: {a:?} {b:?}");
                }
            }
            assert!(used >= tile_height(&m) - 0.01);
        }
    }
}

#[test]
fn the_column_count_shows_in_the_drawn_rows() {
    let tiles = sample();
    let rows_at = |w: f32| {
        let d = record(w, 2000.0, false, 1.0, &mut |c, th, m, r| {
            tile_grid(c, th, m, r, &tiles);
        });
        let mut ys: Vec<i32> = hits(&d).into_iter().filter(|(_, h)| h.name.starts_with("Details ")).map(|(r, _)| r.y.round() as i32).collect();
        ys.dedup();
        ys.len()
    };
    assert_eq!(rows_at(360.0), 2, "four tiles, two columns: two rows");
    assert_eq!(rows_at(1280.0), 1, "four tiles fit one row at desktop width");
}

#[test]
fn a_role_check_the_card_and_the_button_are_buttons_and_the_chip_is_text() {
    let tiles = sample();
    let d = record(800.0, 800.0, false, 1.0, &mut |c, th, m, r| {
        tile_grid(c, th, m, r, &tiles);
    });
    assert_eq!(hit_named(&d, "Details Kokoro").1.role, Role::Button);
    assert_eq!(hit_named(&d, "Install Kokoro").1.role, Role::Button);
    assert_eq!(hit_named(&d, "Running").1.role, Role::Text);
    assert_eq!(hit_named(&d, "Details Kokoro").1.value, "Not installed");
}

// ---- the list of tiles (ListStyle::Tiles): Installed, Drivers and Discover of the Store

use crate::event::UiKey;
use crate::listview::{Item, ListStyle, ListView, Select};

fn tiles_list(n: usize) -> ListView {
    let mut l = ListView::new(500, Select::Single);
    l.style = ListStyle::Tiles;
    let mut items = vec![Item::new("head", "Featured").with_heading()];
    for i in 0..n {
        let mut it = Item::new(&format!("i{i}"), &format!("Thing {i}")).with_sub("a line").with_detail(if i % 2 == 0 { "Installed" } else { "Not installed" }).with_tile("apps", if i % 2 == 0 { TileStatus::Installed } else { TileStatus::NotInstalled });
        if i % 2 == 1 {
            it = it.with_buttons(&["Install"]);
        }
        items.push(it);
    }
    l.set_items(items);
    l
}

fn draw_list(l: &mut ListView, w: f32, h: f32, touch: bool) -> crate::list::DisplayList {
    record(w, h, touch, 1.0, &mut |c, th, m, r| l.draw(c, th, m, r))
}

#[test]
fn a_tile_list_puts_a_heading_on_a_line_of_its_own_and_the_tiles_under_it_in_columns() {
    let mut l = tiles_list(6);
    let d = draw_list(&mut l, 800.0, 900.0, false);
    let head = hit_named(&d, "Featured").0;
    let t0 = hit_named(&d, "Thing 0").0;
    let t1 = hit_named(&d, "Thing 1").0;
    assert!(t0.y > head.bottom() - 0.01, "the tiles are under the heading");
    assert!((t0.y - t1.y).abs() < 0.01 && t1.x > t0.right(), "the second tile is beside the first");
    assert!(head.w > t0.w * 2.0, "the heading runs the whole width");
    assert_eq!(hit_named(&d, "Thing 0").1.role, Role::ListItem);
    // the odd ones carry an Install button named with the tile's name; the even ones have none
    assert_eq!(hit_named(&d, "Install Thing 1").1.role, Role::Button);
    assert!(!d.a11y().iter().any(|n| n.name == "Install Thing 0"));
}

#[test]
fn a_tap_on_a_tile_activates_it_and_a_tap_on_its_button_sends_the_button_with_the_tile_as_the_cursor() {
    let mut l = tiles_list(6);
    let d = draw_list(&mut l, 800.0, 900.0, false);
    let open = action_named(&d, "Thing 2");
    assert!(l.owns(open));
    l.action(open);
    assert_eq!(l.take_activated().as_deref(), Some("i2"));
    let press = action_named(&d, "Install Thing 3");
    l.action(press);
    assert_eq!(l.take_button(), Some(("i3".to_string(), 0)));
    assert_eq!(l.cursor_id(), Some("i3"));
}

#[test]
fn the_arrow_keys_walk_a_tile_grid_by_line_and_by_tile_and_the_cursor_stays_in_view() {
    let mut l = tiles_list(12);
    let d = draw_list(&mut l, 800.0, 900.0, false);
    draw_list(&mut l, 800.0, 420.0, false);
    let cols = hits(&d).iter().filter(|(r, h)| h.name.starts_with("Thing ") && (r.y - hit_named(&d, "Thing 0").0.y).abs() < 0.01).count();
    assert!(cols >= 2, "a grid");
    // the cursor starts on the heading (row 0): Down goes to a tile of the next line, Right goes along it
    assert!(l.key(UiKey::Down));
    let first = l.cursor_id().map(str::to_string);
    assert_eq!(first.as_deref(), Some("i0"));
    assert!(l.key(UiKey::Right));
    assert_eq!(l.cursor_id(), Some("i1"));
    assert!(l.key(UiKey::Down));
    assert_eq!(l.cursor_id(), Some(format!("i{}", 1 + cols).as_str()), "the same column one line down");
    assert!(l.key(UiKey::Up));
    assert_eq!(l.cursor_id(), Some("i1"));
    assert!(l.key(UiKey::Left));
    assert_eq!(l.cursor_id(), Some("i0"));
    // walk to the end in a short pane: the cursor's tile is always drawn
    for _ in 0..12 {
        l.key(UiKey::Down);
        let d = draw_list(&mut l, 800.0, 420.0, false);
        let id = l.cursor_id().unwrap().to_string();
        let title = format!("Thing {}", &id[1..]);
        assert!(d.a11y().iter().any(|n| n.name == title), "{title} is in view: {:?}", d.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>());
    }
}

#[test]
fn the_wheel_scrolls_a_tile_grid_a_line_at_a_time_and_never_into_the_middle_of_a_line() {
    let mut l = tiles_list(24);
    let d = draw_list(&mut l, 800.0, 420.0, false);
    assert!(!d.a11y().iter().any(|n| n.name == "Thing 20"), "a short pane shows only the first lines");
    for _ in 0..30 {
        l.wheel(-1);
        let d = draw_list(&mut l, 800.0, 420.0, false);
        let ys: Vec<f32> = hits(&d).into_iter().filter(|(_, h)| h.name.starts_with("Thing ")).map(|(r, _)| r.y).collect();
        assert!(ys.windows(2).all(|w| w[1] >= w[0] - 0.01), "the lines run downwards");
    }
    let d = draw_list(&mut l, 800.0, 420.0, false);
    assert!(d.a11y().iter().any(|n| n.name == "Thing 23"), "the last tile is reachable by the wheel");
    l.wheel(30);
    let d = draw_list(&mut l, 800.0, 420.0, false);
    assert!(d.a11y().iter().any(|n| n.name == "Featured"), "and back to the top");
}

#[test]
fn a_tile_list_at_phone_width_is_two_columns_and_at_three_times_text_one() {
    let mut l = tiles_list(4);
    let d = draw_list(&mut l, 360.0, 900.0, true);
    let (a, b) = (hit_named(&d, "Thing 0").0, hit_named(&d, "Thing 1").0);
    assert!((a.y - b.y).abs() < 0.01, "two across on a phone");
    assert!(b.right() <= 360.0 + 0.01);
    let d = record(360.0, 900.0, true, 3.0, &mut |c, th, m, r| l.draw(c, th, m, r));
    let (a, b) = (hit_named(&d, "Thing 0").0, hit_named(&d, "Thing 1").0);
    assert!(b.y > a.bottom() - 0.01, "one column at three times the text");
}

// ---- F-SDK-8623 (test first): drag-to-reorder of tiles in the grid: a long press picks a tile up, the held finger carries it, a lift drops it on another tile

use crate::event::Gesture;

fn centre_of(d: &crate::list::DisplayList, name: &str) -> (f32, f32) {
    let r = hit_named(d, name).0;
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

fn reorder_list() -> ListView {
    let mut l = tiles_list(6);
    l.reorder = true;
    l
}

#[test]
fn a_long_press_on_a_tile_picks_it_up_and_a_lift_over_another_tile_drops_it_there() {
    for w in [800.0, 360.0] {
        let mut l = reorder_list();
        let d = draw_list(&mut l, w, 1400.0, false);
        let (x, y) = centre_of(&d, "Thing 1");
        let (tx, ty) = centre_of(&d, "Thing 4");
        assert!(l.gesture(&Gesture::LongPress { x, y }), "at width {w}");
        assert_eq!(l.carrying(), Some("i1"));
        assert!(l.gesture(&Gesture::HeldDrag { dx: tx - x, dy: ty - y }));
        assert_eq!(l.drop_target().as_deref(), Some("i4"), "at width {w}");
        assert!(l.gesture(&Gesture::HeldDragEnd { dx: tx - x, dy: ty - y }));
        assert_eq!(l.take_dropped(), Some(("i1".to_string(), "i4".to_string())));
        assert_eq!(l.take_dropped(), None, "given once");
        assert_eq!(l.carrying(), None);
    }
}

#[test]
fn a_tile_carried_over_a_heading_lands_in_that_group_and_over_itself_or_nothing_drops_nowhere() {
    let mut l = reorder_list();
    let d = draw_list(&mut l, 800.0, 1400.0, false);
    let (x, y) = centre_of(&d, "Thing 2");
    let (hx, hy) = centre_of(&d, "Featured");
    assert!(l.gesture(&Gesture::LongPress { x, y }));
    l.gesture(&Gesture::HeldDrag { dx: hx - x, dy: hy - y });
    assert_eq!(l.drop_target().as_deref(), Some("head"));
    l.gesture(&Gesture::HeldDragEnd { dx: hx - x, dy: hy - y });
    assert_eq!(l.take_dropped(), Some(("i2".to_string(), "head".to_string())));
    // over itself: no target
    assert!(l.gesture(&Gesture::LongPress { x, y }));
    l.gesture(&Gesture::HeldDragEnd { dx: 0.0, dy: 0.0 });
    assert_eq!(l.take_dropped(), None);
    // far outside every tile: no target
    assert!(l.gesture(&Gesture::LongPress { x, y }));
    l.gesture(&Gesture::HeldDragEnd { dx: 5000.0, dy: 5000.0 });
    assert_eq!(l.take_dropped(), None);
}

#[test]
fn a_long_press_on_a_heading_picks_nothing_up_and_a_list_not_set_to_reorder_ignores_it() {
    let mut l = reorder_list();
    let d = draw_list(&mut l, 800.0, 1400.0, false);
    let (hx, hy) = centre_of(&d, "Featured");
    assert!(!l.gesture(&Gesture::LongPress { x: hx, y: hy }));
    assert_eq!(l.carrying(), None);
    let mut off = tiles_list(6);
    let d = draw_list(&mut off, 800.0, 1400.0, false);
    let (x, y) = centre_of(&d, "Thing 1");
    assert!(!off.gesture(&Gesture::LongPress { x, y }));
    assert_eq!(off.carrying(), None);
}

#[test]
fn esc_puts_a_carried_tile_down_where_it_was_and_the_draw_marks_the_tile_and_its_target() {
    let mut l = reorder_list();
    let d = draw_list(&mut l, 800.0, 1400.0, false);
    let plain_lines = d.ops.iter().filter(|o| matches!(o, Op::Line { .. })).count();
    let (x, y) = centre_of(&d, "Thing 1");
    let (tx, ty) = centre_of(&d, "Thing 4");
    l.gesture(&Gesture::LongPress { x, y });
    l.gesture(&Gesture::HeldDrag { dx: tx - x, dy: ty - y });
    let d2 = draw_list(&mut l, 800.0, 1400.0, false);
    assert!(d2.ops.iter().filter(|o| matches!(o, Op::Line { .. })).count() > plain_lines, "a mark where it would land");
    assert!(l.key(UiKey::Esc));
    assert_eq!(l.carrying(), None);
    l.gesture(&Gesture::HeldDragEnd { dx: tx - x, dy: ty - y });
    assert_eq!(l.take_dropped(), None, "Esc cancelled the carry");
}

#[test]
fn a_quick_drag_over_the_tiles_still_scrolls_and_picks_nothing_up() {
    let mut l = reorder_list();
    draw_list(&mut l, 800.0, 420.0, false);
    let _ = l.gesture(&Gesture::DragStart { x: 100.0, y: 200.0 });
    assert_eq!(l.carrying(), None);
}
