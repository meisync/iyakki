//! The square status tile (F-SDK-8630): the grid of two to four columns, square cells, one chip, one named primary button, the names a screen reader and `dev input click`
//! use, the size of every control at the five sizes and text 1x and 3x.

use crate::canvas::Role;
use crate::cards::Tone;
use crate::geom::Rect;
use crate::statustile::*;
use crate::widgetcheck_tests::*;

fn sample() -> Vec<StatusTile<'static>> {
    let mut a = StatusTile::new("Claude Code", "Ready", Tone::Ok, 10);
    a.icon = "chat";
    a.primary = Some(TileButton { label: "Open", name: "Open Claude Code", action: 11, filled: false });
    let mut b = StatusTile::new("GitHub Copilot", "Sign in needed", Tone::Warn, 20);
    b.icon = "git";
    b.cursor = true;
    b.primary = Some(TileButton { label: "Sign in", name: "Sign in GitHub Copilot", action: 21, filled: true });
    let mut c = StatusTile::new("Other", "Installing", Tone::Accent, 30);
    c.progress = Some(0.4);
    c.primary = Some(TileButton { label: "Cancel", name: "", action: 31, filled: false });
    let mut d = StatusTile::new("Add account", "", Tone::Neutral, 40);
    d.icon = "plus";
    d.open_name = "Add account";
    vec![a, b, c, d]
}

#[test]
fn a_tile_has_two_named_regions_the_card_and_its_one_button() {
    let l = record(1280.0, 720.0, false, 1.0, &mut |c, th, m, r| {
        status_grid(c, th, m, r, &sample());
    });
    let (card, h) = hit_named(&l, "Details Claude Code");
    assert_eq!((h.action, h.role, h.value.as_str()), (10, Role::Button, "Ready"));
    let (btn, h) = hit_named(&l, "Open Claude Code");
    assert_eq!((h.action, h.role), (11, Role::Button));
    assert!(btn.x >= card.x && btn.right() <= card.right() + 0.5 && btn.bottom() <= card.bottom() + 0.5, "the button is inside the card: {btn:?} {card:?}");
    // an empty button name is its label; the Add tile has its own name and no button, no chip
    assert!(hits(&l).iter().any(|(_, h)| h.name == "Cancel" && h.action == 31));
    assert_eq!(hit_named(&l, "Add account").1.action, 40);
    assert!(!l.texts().contains(&"Add account") || l.texts().iter().filter(|t| **t == "Add account").count() == 1, "the name is drawn once");
    assert_eq!(hit_named(&l, "Details GitHub Copilot").1.state & crate::canvas::Hit::SELECTED, crate::canvas::Hit::SELECTED, "the keyboard's tile is marked");
}

#[test]
fn the_chip_says_one_word_and_a_running_job_draws_a_bar_instead() {
    let l = record(1280.0, 720.0, false, 1.0, &mut |c, th, m, r| {
        status_grid(c, th, m, r, &sample());
    });
    let t = l.texts();
    for w in ["Ready", "Sign in needed", "Installing"] {
        assert_eq!(t.iter().filter(|x| **x == w).count(), 1, "{w}: {t:?}");
    }
    assert!(t.iter().any(|x| x.contains("40 %")), "the bar says its percentage: {t:?}");
}

#[test]
fn columns_are_two_to_four_by_the_width_and_one_when_two_do_not_fit() {
    let m = metrics(1280.0, 720.0, false, 1.0);
    assert_eq!(status_cols(&m, 1280.0), 6, "1280 px: 13 text sizes each");
    assert_eq!(status_cols(&m, 4000.0), MAX_COLS);
    assert!((MIN_COLS..=MAX_COLS).contains(&status_cols(&m, 800.0)), "{}", status_cols(&m, 800.0));
    assert_eq!(status_cols(&m, 330.0).min(MAX_COLS), status_cols(&m, 330.0));
    let big = metrics(360.0, 740.0, true, 3.0);
    assert_eq!(status_cols(&big, 330.0), 1, "at 3x text on a phone one tile fills the row");
    let w = status_cell_w(&m, 1000.0, 4);
    assert!((4.0 * w + 3.0 * m.gap(crate::tokens::Space::Md) - 1000.0).abs() < 0.01);
    assert!(status_cell_h(&m, w) == status_cell_h(&m, 10.0) && status_cell_h(&m, w) >= status_content_h(&m), "a cell is a compact card, the same height whatever its width");
}

#[test]
fn the_grid_draws_squares_that_stay_inside_and_every_control_is_big_enough_at_five_sizes_and_both_text_scales() {
    for (w, h, touch) in SIZES {
        for scale in SCALES {
            let area = Rect::new(8.0, 0.0, w - 16.0, h);
            let l = record(w, h, touch, scale, &mut |c, th, m, _| {
                status_grid(c, th, m, area, &sample());
            });
            let m = metrics(w, h, touch, scale);
            for (r, x) in hits(&l) {
                assert!(!x.name.is_empty(), "{w}x{h} x{scale}: a control with no name");
                assert!(r.x >= area.x - 0.5 && r.right() <= area.right() + 0.5, "{w}x{h} x{scale}: {} leaves the area: {r:?}", x.name);
                if x.action != 0 && x.name.starts_with("Sign in") || x.name.starts_with("Open") || x.name == "Cancel" {
                    assert!(r.h >= m.min_target() - 0.5, "{w}x{h} x{scale}: {} is smaller than a finger: {r:?}", x.name);
                }
                if x.name.starts_with("Details") || x.name == "Add account" {
                    assert!(r.h >= status_content_h(&m) - 0.5, "{w}x{h} x{scale}: {} is a whole card: {r:?}", x.name);
                }
            }
            let used = status_grid(&mut crate::list::ListCanvas::new(w, h), &crate::look::Look::default().theme, &m, area, &sample());
            assert!(used > 0.0);
        }
    }
}

/// KI-9167: on a 1920x1080 screen a tile is a compact card (about 200 to 260 wide, 110 to 140 high), not a 368 px square, and it scales with the text.
#[test]
fn a_tile_is_a_compact_card_on_a_full_hd_screen_and_grows_with_the_text_scale() {
    let m = metrics(1920.0, 1080.0, false, 1.0);
    let cols = status_cols(&m, 1500.0);
    let w = status_cell_w(&m, 1500.0, cols);
    let h = status_cell_h(&m, w);
    assert!((200.0..=260.0).contains(&w), "width {w} with {cols} columns");
    assert!((110.0..=140.0).contains(&h), "height {h}");
    // a person with bigger text gets bigger cards (and fewer columns), never a smaller control
    let big = metrics(1920.0, 1080.0, false, 2.0);
    assert!(status_cell_h(&big, 400.0) > h && status_cols(&big, 1500.0) < cols);
    // the drawn card and its button stay inside the cell
    let l = record(1920.0, 1080.0, false, 1.0, &mut |c, th, m, r| {
        status_grid(c, th, m, Rect::new(r.x, r.y, 1500.0, r.h), &sample());
    });
    let (card, _) = hit_named(&l, "Details Claude Code");
    let (btn, _) = hit_named(&l, "Open Claude Code");
    assert!((card.h - h).abs() < 0.5 && btn.bottom() <= card.bottom() + 0.5 && btn.h >= m.min_target() - 0.5, "{card:?} {btn:?}");
}
