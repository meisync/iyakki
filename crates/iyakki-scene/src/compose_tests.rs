//! Placing a composition on the page: what a setting allows, how many things are kept, where they stand, and the pixel-art
//! step that turns a drawing into square blocks.

use super::*;
use super::super::art;
use iyakki_story_model::PictureStyle;

fn comp(setting: Setting, time: art::Time, objects: Vec<Obj>) -> Composition {
    Composition { setting, time, mood: Mood::Happy, objects }
}

fn tree_at(x: f32) -> Obj {
    Obj::new(Kind::Tree, x)
}

#[test]
fn the_same_composition_always_draws_the_same_picture() {
    let c = comp(Setting::Meadow, art::Time::Day, vec![tree_at(20.0), Obj::new(Kind::Cat, 70.0)]);
    let sheet = CharacterSheet::default();
    let (svg_a, placed_a) = compose(&c, PictureStyle::Watercolor, &sheet);
    let (svg_b, placed_b) = compose(&c, PictureStyle::Watercolor, &sheet);
    assert_eq!(svg_a, svg_b);
    assert_eq!(format!("{placed_a:?}"), format!("{placed_b:?}"));
}

#[test]
fn a_tree_at_the_middle_is_placed_at_the_middle_of_the_frame() {
    let c = comp(Setting::Meadow, art::Time::Day, vec![tree_at(50.0)]);
    let (_, placed) = compose(&c, PictureStyle::Comic, &CharacterSheet::default());
    assert_eq!(placed.len(), 1);
    assert_eq!(placed[0].kind, Kind::Tree);
    assert_eq!(placed[0].x, 200.0);
    assert!(placed[0].foot > 138.0 && placed[0].foot < H - 3.0, "foot {}", placed[0].foot);
}

#[test]
fn things_at_the_edges_are_pulled_inside_the_frame_with_a_margin() {
    for x in [0.0, 100.0] {
        let c = comp(Setting::Meadow, art::Time::Day, vec![tree_at(x)]);
        let (_, placed) = compose(&c, PictureStyle::Comic, &CharacterSheet::default());
        let p = &placed[0];
        assert!(p.x - p.half_width >= 4.0 - 0.001, "left edge of {x} at {}", p.x - p.half_width);
        assert!(p.x + p.half_width <= W - 4.0 + 0.001, "right edge of {x} at {}", p.x + p.half_width);
    }
}

#[test]
fn no_more_than_eight_things_are_drawn() {
    let objects: Vec<Obj> = (0..10).map(|i| tree_at(5.0 + i as f32 * 9.0)).collect();
    let c = comp(Setting::Meadow, art::Time::Day, objects);
    let (_, placed) = compose(&c, PictureStyle::Comic, &CharacterSheet::default());
    assert_eq!(placed.len(), super::super::MAX_OBJECTS);
}

#[test]
fn indoors_trees_are_dropped_and_animals_are_kept() {
    let c = comp(Setting::Room, art::Time::Day, vec![tree_at(30.0), Obj::new(Kind::Dog, 70.0)]);
    let (_, placed) = compose(&c, PictureStyle::Comic, &CharacterSheet::default());
    assert_eq!(placed.len(), 1);
    assert_eq!(placed[0].kind, Kind::Dog);
}

#[test]
fn the_story_hero_is_left_out_of_the_picture_when_the_sheet_has_no_human() {
    let c = comp(Setting::Meadow, art::Time::Day, vec![Obj::new(Kind::Hero, 50.0), tree_at(20.0)]);
    let sheet = CharacterSheet { human: false, ..CharacterSheet::default() };
    let (_, placed) = compose(&c, PictureStyle::Comic, &sheet);
    assert_eq!(placed.len(), 1);
    assert_eq!(placed[0].kind, Kind::Tree);
}

#[test]
fn what_each_setting_allows_is_decided_by_its_place() {
    assert!(!allowed(Kind::Sun, Setting::Cave));
    assert!(allowed(Kind::Sun, Setting::Meadow));
    assert!(!allowed(Kind::Stars, Setting::Room));
    assert!(allowed(Kind::Stars, Setting::Space));
    assert!(!allowed(Kind::Cave, Setting::Room));
    assert!(allowed(Kind::Cave, Setting::Meadow));
    assert!(!allowed(Kind::House, Setting::Classroom));
    assert!(allowed(Kind::Planet, Setting::Space));
    assert!(!allowed(Kind::Planet, Setting::Meadow));
    assert!(allowed(Kind::Dog, Setting::Room));
}

#[test]
fn a_night_setting_is_drawn_at_night_whatever_hour_was_asked_for() {
    let sheet = CharacterSheet::default();
    let day = compose_svg(&comp(Setting::Night, art::Time::Day, vec![]), PictureStyle::Comic, &sheet);
    let night = compose_svg(&comp(Setting::Night, art::Time::Night, vec![]), PictureStyle::Comic, &sheet);
    assert_eq!(day, night);
}

#[test]
fn a_cave_is_lit_from_inside_so_the_hour_outside_is_ignored() {
    let sheet = CharacterSheet::default();
    let day = compose_svg(&comp(Setting::Cave, art::Time::Day, vec![]), PictureStyle::Comic, &sheet);
    let night = compose_svg(&comp(Setting::Cave, art::Time::Night, vec![]), PictureStyle::Comic, &sheet);
    assert_eq!(day, night);
}

#[test]
fn the_night_sky_style_is_always_drawn_at_night() {
    let sheet = CharacterSheet::default();
    let c_day = comp(Setting::Meadow, art::Time::Day, vec![]);
    let c_night = comp(Setting::Meadow, art::Time::Night, vec![]);
    assert_eq!(compose_svg(&c_day, PictureStyle::NightSky, &sheet), compose_svg(&c_night, PictureStyle::NightSky, &sheet));
}

#[test]
fn a_day_sky_uses_the_colours_of_the_day_and_a_night_sky_does_not() {
    let sheet = CharacterSheet::default();
    let day = compose_svg(&comp(Setting::Meadow, art::Time::Day, vec![]), PictureStyle::Comic, &sheet);
    let night = compose_svg(&comp(Setting::Meadow, art::Time::Night, vec![]), PictureStyle::Comic, &sheet);
    assert!(day.contains("stop-color=\"#4a90d9\""));
    assert!(!night.contains("stop-color=\"#4a90d9\""));
}

#[test]
fn pixel_art_of_a_solid_red_frame_is_one_red_block_over_the_frame() {
    let red = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 400 240\"><rect width=\"400\" height=\"240\" fill=\"#ff0000\"/></svg>";
    assert_eq!(
        pixelate(red).unwrap(),
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 400 240\"><rect x=\"0\" y=\"0\" width=\"400\" height=\"240\" fill=\"#ff0000\"/><rect x=\"0\" y=\"0\" width=\"403\" height=\"243\" fill=\"#ff0000\"/></svg>"
    );
}
