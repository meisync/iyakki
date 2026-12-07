//! The people of a scene: the story's hero from the character sheet, the other people from their role and seed, and the
//! same figure drawn the same way every time.

use super::*;
use super::super::Kind;

#[test]
fn the_hero_of_the_default_sheet_has_the_default_look() {
    let p = Person::hero(&CharacterSheet::default(), Pose::Walk, Expr::Happy, Some(Prop::Book));
    assert_eq!(p.age, Age::Child);
    assert_eq!(p.skin, [0xdc, 0xa5, 0x78]);
    assert_eq!(p.hair, [0x20, 0x1a, 0x20]);
    assert_eq!(p.hair_style, "short");
    assert_eq!(p.top, [0xf5, 0xd0, 0x3a]);
    assert_eq!(p.bottom, [0x3d, 0x78, 0xd0]);
    assert_eq!(p.shoes, [0x8a, 0x5a, 0x36]);
    assert_eq!((p.skirt, p.shorts, p.hat, p.glasses), (false, true, None, false));
    assert_eq!((p.pose, p.expr, p.holds, p.gaze), (Pose::Walk, Expr::Happy, Some(Prop::Book), 1.0));
}

#[test]
fn a_teen_hero_is_drawn_as_a_child_and_an_adult_as_an_adult() {
    let teen = with_age("teen");
    let adult = with_age("adult");
    assert_eq!(Person::hero(&teen, Pose::Stand, Expr::Neutral, None).age, Age::Child);
    assert_eq!(Person::hero(&adult, Pose::Stand, Expr::Neutral, None).age, Age::Adult);
}

fn with_age(age: &str) -> CharacterSheet {
    CharacterSheet { age: age.into(), ..CharacterSheet::default() }
}

#[test]
fn a_hero_sheet_with_a_skirt_and_a_hat_gives_both() {
    let sheet = CharacterSheet { bottom_style: "skirt".into(), hat: "red".into(), ..CharacterSheet::default() };
    let p = Person::hero(&sheet, Pose::Stand, Expr::Happy, None);
    assert_eq!((p.skirt, p.shorts), (true, false));
    assert_eq!(p.hat, Some([0xd8, 0x43, 0x3b]));
}

#[test]
fn a_hero_sheet_gives_the_hair_colour_and_style_it_names() {
    let sheet = CharacterSheet { hair: "blond".into(), hair_style: "curly".into(), ..CharacterSheet::default() };
    let p = Person::hero(&sheet, Pose::Stand, Expr::Happy, None);
    assert_eq!((p.hair, p.hair_style.as_str()), ([0xe4, 0xbc, 0x62], "curly"));
}

#[test]
fn a_man_drawn_from_a_seed_has_the_adult_look_of_his_seed() {
    let p = Person::other(Kind::Man, 0, None, Pose::Stand, Expr::Neutral, None);
    assert_eq!(p.age, Age::Adult);
    assert_eq!(p.skin, [0xf0, 0xc6, 0xa0]);
    assert_eq!(p.top, [70, 130, 200]);
    assert_eq!(p.bottom, [70, 80, 110]);
    assert_eq!(p.shoes, [90, 64, 48]);
    assert_eq!(p.hair, [0x30, 0x24, 0x1c]);
    assert_eq!((p.hair_style.as_str(), p.skirt, p.shorts, p.glasses), ("short", false, false, false));
}

#[test]
fn an_odd_seed_woman_has_a_bun_a_skirt_and_the_fourth_skin() {
    let p = Person::other(Kind::Woman, 3, None, Pose::Stand, Expr::Neutral, None);
    assert_eq!(p.hair_style, "bun");
    assert!(p.skirt);
    assert_eq!(p.bottom, [150, 70, 90]);
    assert_eq!(p.skin, [0x84, 0x52, 0x36]);
    assert_eq!(p.top, [200, 90, 80]);
}
