//! F-SDK-2101: the tone of a table row (its text colour from the Look).

use crate::list::{DisplayList, Op};
use crate::listview::Select;
use crate::look::Look;
use crate::table::*;
use crate::widgetcheck_tests::*;

const BASE: u32 = 700;

fn cols() -> Vec<Column> {
    vec![
        Column::weight("name", "Name", 3.0).priority(0),
        Column::fixed("port", "Port", 5.0).right().priority(2),
        Column::weight("note", "Note", 2.0).priority(1),
        Column::weight("owner", "Owner", 1.0).priority(3).unsortable(),
    ]
}

fn draw(t: &mut Table, w: f32, h: f32) -> DisplayList {
    record(w, h, false, 1.0, &mut |c, th, m, r| t.draw(c, th, m, r))
}

fn text_colour(d: &DisplayList, text: &str) -> [u8; 4] {
    d.ops
        .iter()
        .find_map(|o| match o {
            Op::Text { color, text: t, .. } if t == text => Some(*color),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no text {text:?} in {:?}", d.texts()))
}

#[test]
fn a_rows_tone_colours_its_text_from_the_look_and_the_words_stay_the_same() {
    let th = Look::default().theme;
    let mut t = Table::new(BASE, Select::Single, cols());
    t.set_rows(vec![
        Row::new("a", &["plain", "1", "n", "o"]),
        Row::new("b", &["healthy", "2", "n", "o"]).tone(Tone::Good),
        Row::new("c", &["warned", "3", "n", "o"]).tone(Tone::Warn),
        Row::new("d", &["broken", "4", "n", "o"]).tone(Tone::Bad),
        Row::new("e", &["idle", "5", "n", "o"]).tone(Tone::Dim),
    ]);
    let d = draw(&mut t, 1280.0, 720.0);
    assert_eq!(text_colour(&d, "plain"), th.text);
    assert_eq!(text_colour(&d, "healthy"), th.ok);
    assert_eq!(text_colour(&d, "warned"), th.amber);
    assert_eq!(text_colour(&d, "broken"), th.err);
    assert_eq!(text_colour(&d, "idle"), th.muted);
    assert_eq!(text_colour(&d, "3"), th.amber, "every cell of the row has the tone");
    // the screen reader reads the same words whatever the colour
    let (_, hit) = hit_named(&d, "broken");
    assert!(hit.value.contains("broken") && hit.value.contains('4'));
    assert_eq!(Tone::Bad.name(), "bad");
    assert_eq!(Row::new("x", &["y"]).tone, Tone::Normal, "a row has no tone unless it is given one");
}

#[test]
fn the_tone_survives_sorting_and_every_tone_differs_from_the_others_in_the_looks() {
    let mut t = Table::new(BASE, Select::Single, cols());
    t.set_rows(vec![Row::new("b", &["bbb", "2", "n", "o"]).tone(Tone::Bad), Row::new("a", &["aaa", "1", "n", "o"]).tone(Tone::Good)]);
    assert!(t.sort_by("name", SortDir::Asc));
    let th = Look::default().theme;
    let d = draw(&mut t, 1280.0, 720.0);
    assert_eq!(text_colour(&d, "aaa"), th.ok);
    assert_eq!(text_colour(&d, "bbb"), th.err);
    let mut looks = vec![Look::default()];
    for (_, accepted) in crate::skins::shipped() {
        if let Ok(a) = accepted {
            looks.push(a.look);
        }
    }
    assert!(looks.len() > 1, "the shipped skins were read");
    for look in looks {
        let tones = [Tone::Normal, Tone::Good, Tone::Warn, Tone::Bad, Tone::Dim];
        for (i, a) in tones.iter().enumerate() {
            for b in &tones[i + 1..] {
                assert_ne!(a.colour(&look.theme), b.colour(&look.theme), "{a:?} and {b:?} must be told apart");
            }
        }
    }
}
