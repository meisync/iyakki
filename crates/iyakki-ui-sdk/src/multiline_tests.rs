//! F-SDK-601: the `MultiLine` input: drawn at the five sizes and text 1x and 3x, the caret and the selection, Enter and Shift+Enter, the clipboard
//! keys, a maximum length with its notice, a very long paste, text from an input method, the empty and the one-character box, and no panic on any key.

use crate::canvas::Role;
use crate::event::{Gesture, Mods, UiEvent, UiKey};
use crate::geom::Rect;
use crate::list::DisplayList;
use crate::multiline::*;
use crate::widgetcheck_tests::*;

const BASE: u32 = 710;

fn input() -> MultiLine {
    let mut t = MultiLine::new(BASE, "Message");
    t.set_focus(true);
    t
}

fn draw(t: &mut MultiLine, w: f32, h: f32, touch: bool, scale: f32) -> DisplayList {
    record(w, h, touch, scale, &mut |c, th, m, r| {
        let hh = t.height(c, m, r.w).min(r.h);
        t.draw(c, th, m, Rect::new(r.x, r.y, r.w, hh));
    })
}

fn type_in(t: &mut MultiLine, s: &str) {
    for c in s.chars() {
        t.key(UiKey::Char(c));
    }
}

const SHIFT: Mods = Mods::SHIFT;
const CTRL: Mods = Mods::CTRL;

#[test]
fn every_state_draws_a_named_field_inside_the_area_big_enough_at_every_size() {
    let long = "A line of words that is long enough to wrap at a narrow width. ".repeat(40);
    for (w, h, touch) in SIZES {
        for s in SCALES {
            for text in ["", "x", "two\nlines", long.as_str()] {
                let mut t = input();
                t.placeholder = "Say something".into();
                t.set(text);
                let d = draw(&mut t, w, h, touch, s);
                let m = metrics(w, h, touch, s);
                let area = Rect::new(0.0, 0.0, w, h);
                assert!(check_hits(&d, area, &m, "multiline") >= 1);
                check_ink_inside(&d, area, "multiline");
                let (r, hit) = hit_named(&d, "Message");
                assert_eq!(hit.role, Role::Field);
                assert!(r.h >= m.min_target() - 0.5);
                assert!(hit.value.starts_with(&text.chars().take(2000).collect::<String>()) && hit.value.chars().count() <= 2001);
            }
        }
    }
}

#[test]
fn the_box_grows_from_three_lines_to_ten_and_then_scrolls() {
    let m = metrics(800.0, 2000.0, false, 1.0);
    let mut heights = Vec::new();
    for n in [0usize, 1, 3, 4, 8, 10, 11, 40] {
        let mut t = input();
        t.set(&vec!["line"; n.max(1)].join("\n"));
        if n == 0 {
            t.set("");
        }
        let d = record(800.0, 2000.0, false, 1.0, &mut |c, th, mm, r| {
            let hh = t.height(c, mm, r.w);
            t.draw(c, th, mm, Rect::new(r.x, r.y, r.w, hh));
        });
        heights.push((n, hit_named(&d, "Message").0.h));
        if n == 40 {
            assert!(t.line_count() == 40 && t.top_line() > 0, "the caret is at the end, so the box shows the end: top {}", t.top_line());
        }
    }
    let h = |n: usize| heights.iter().find(|(k, _)| *k == n).unwrap().1;
    assert_eq!(h(0), h(1));
    assert_eq!(h(1), h(3), "three lines is the least");
    assert!(h(4) > h(3) && h(8) > h(4) && h(10) > h(8), "{heights:?}");
    assert_eq!(h(10), h(11));
    assert_eq!(h(11), h(40), "ten lines is the most");
    assert!(h(0) >= m.min_target());
}

#[test]
fn typing_moves_the_caret_and_backspace_delete_and_the_arrows_edit_in_place() {
    let mut t = input();
    type_in(&mut t, "hello");
    assert_eq!((t.text().as_str(), t.caret()), ("hello", 5));
    t.key(UiKey::Left);
    t.key(UiKey::Left);
    t.key(UiKey::Char('X'));
    assert_eq!(t.text(), "helXlo");
    t.key(UiKey::Backspace);
    t.key(UiKey::Delete);
    assert_eq!(t.text(), "helo");
    t.key(UiKey::Home);
    assert_eq!(t.caret(), 0);
    t.key(UiKey::Backspace);
    t.key(UiKey::Left);
    assert_eq!((t.text().as_str(), t.caret()), ("helo", 0), "at the start nothing moves and nothing is deleted");
    t.key(UiKey::End);
    t.key(UiKey::Delete);
    assert_eq!((t.text().as_str(), t.caret()), ("helo", 4));
    t.key_mod(UiKey::Backspace, CTRL);
    assert_eq!(t.text(), "");
}

#[test]
fn up_and_down_cross_lines_keep_the_column_and_stop_at_the_ends() {
    let mut t = input();
    t.set("abcdef\nab\nabcdef");
    t.key(UiKey::Up);
    assert_eq!(t.caret(), 9, "to the end of the short line");
    t.key(UiKey::Up);
    assert_eq!(t.caret(), 6, "the first line, the column it had in the long line, cut to the line");
    t.key(UiKey::Up);
    assert_eq!(t.caret(), 0, "at the first line it goes to the start");
    t.key(UiKey::Down);
    assert_eq!(t.caret(), 7);
    t.key(UiKey::PageDown);
    assert_eq!(t.caret(), t.len());
}

#[test]
fn wrapped_lines_are_lines_for_the_arrows_too() {
    let mut t = input();
    t.set(&"word ".repeat(60));
    draw(&mut t, 320.0, 480.0, true, 1.0);
    assert!(t.line_count() > 3, "{}", t.line_count());
    let end = t.caret();
    t.key(UiKey::Up);
    assert!(t.caret() < end - 5, "one line up is more than a few characters back");
    t.key(UiKey::Home);
    let home = t.caret();
    t.key(UiKey::End);
    assert!(t.caret() > home);
}

#[test]
fn shift_and_the_arrows_select_and_typing_replaces_the_selection() {
    let mut t = input();
    t.set("one two three");
    t.key_mod(UiKey::Left, CTRL);
    t.key_mod(UiKey::Left, Mods { shift: true, ctrl: true, alt: false });
    assert_eq!(t.selected_text().as_deref(), Some("two "));
    t.key(UiKey::Char('2'));
    assert_eq!(t.text(), "one 2three");
    assert_eq!(t.selection(), None);
    t.key_mod(UiKey::Home, SHIFT);
    assert_eq!(t.selected_text().as_deref(), Some("one 2"));
    // an arrow without shift drops the selection at its near end
    t.key(UiKey::Right);
    assert_eq!((t.selection(), t.caret()), (None, 5));
    // Text (an input method, a paste) replaces the selection too
    t.key_mod(UiKey::Home, SHIFT);
    assert_eq!(t.event(&UiEvent::Text("\u{65e5}\u{672c}\u{8a9e}".into())), Outcome::Edited);
    assert_eq!(t.text(), "\u{65e5}\u{672c}\u{8a9e}three");
}

#[test]
fn the_clipboard_keys_copy_cut_and_ask_for_a_paste() {
    let mut t = input();
    t.set("alpha beta");
    assert_eq!(t.key_mod(UiKey::Char('c'), CTRL), Outcome::Used, "nothing selected, nothing to copy");
    assert_eq!(t.key_mod(UiKey::Char('a'), CTRL), Outcome::Used);
    assert_eq!(t.selection(), Some((0, 10)));
    assert_eq!(t.key_mod(UiKey::Char('c'), CTRL), Outcome::Copy("alpha beta".into()));
    assert_eq!(t.text(), "alpha beta");
    t.key(UiKey::Home);
    t.key_mod(UiKey::Right, Mods { shift: true, ctrl: true, alt: false });
    assert_eq!(t.key_mod(UiKey::Char('x'), CTRL), Outcome::Cut("alpha".into()));
    assert_eq!(t.text(), " beta");
    assert_eq!(t.key_mod(UiKey::Char('v'), CTRL), Outcome::PasteWanted);
    assert_eq!(t.event(&UiEvent::Text("gamma".into())), Outcome::Edited);
    assert_eq!(t.text(), "gamma beta");
    assert_eq!(t.key_mod(UiKey::Char('q'), CTRL), Outcome::Ignored);  // Ctrl+Z is undo since 2026-12-02 (multiline_more_tests); Q stands for a key the box leaves alone
    assert_eq!(t.key_mod(UiKey::Char('a'), Mods::ALT), Outcome::Ignored);
}

#[test]
fn enter_sends_or_makes_a_line_as_the_app_chose_and_an_empty_box_sends_nothing() {
    let mut t = input();
    t.enter = EnterMode::Send;
    assert_eq!(t.key(UiKey::Enter), Outcome::Used, "an empty box has nothing to send");
    type_in(&mut t, "hi");
    assert_eq!(t.key_mod(UiKey::Enter, SHIFT), Outcome::Edited);
    type_in(&mut t, "there");
    assert_eq!(t.key(UiKey::Enter), Outcome::Submit("hi\nthere".into()));
    assert_eq!(t.text(), "hi\nthere", "the app clears it when the send worked");
    t.clear();
    assert!(t.is_empty() && t.caret() == 0);
    t.enter = EnterMode::Newline;
    type_in(&mut t, "a");
    assert_eq!(t.key(UiKey::Enter), Outcome::Edited);
    assert_eq!(t.text(), "a\n");
    assert_eq!(t.key_mod(UiKey::Enter, CTRL), Outcome::Submit("a\n".into()));
    assert_eq!(t.key_mod(UiKey::Enter, SHIFT), Outcome::Submit("a\n".into()));
    t.set("   \n ");
    assert_eq!(t.key_mod(UiKey::Enter, CTRL), Outcome::Used, "blank is nothing to send");
}

#[test]
fn the_maximum_cuts_typing_and_a_paste_and_the_notice_says_how_much() {
    let mut t = input();
    t.set_max(10);
    type_in(&mut t, "0123456789");
    assert_eq!(t.notice().as_deref(), Some("10 of 10 characters"), "full is told before anything is lost");
    assert_eq!(t.key(UiKey::Char('x')), Outcome::Used);
    assert_eq!(t.len(), 10);
    t.clear();
    t.event(&UiEvent::Text("abcdefghijklmnop".into()));
    assert_eq!((t.len(), t.text().as_str()), (10, "abcdefghij"));
    assert_eq!(t.notice().as_deref(), Some("10 of 16 characters fit: 6 left out"));
    let d = draw(&mut t, 800.0, 480.0, false, 1.0);
    assert!(d.a11y().iter().any(|n| n.name.contains("6 left out")), "the notice is for the screen reader too");
    t.set("short");
    assert_eq!(t.notice(), None);
    t.set("a prefill that is too long");
    assert_eq!(t.len(), 10);
    t.set_max(4);
    assert_eq!(t.text(), "a pr");
    assert!(t.notice().is_some());
    t.set_max(0);
    assert_eq!(t.max(), 1);
}

#[test]
fn a_very_long_paste_is_cut_at_the_limit_wraps_and_draws_at_every_size() {
    let big = "lorem ipsum dolor sit amet ".repeat(8000);
    let mut t = input();
    t.event(&UiEvent::Text(big.clone()));
    assert_eq!(t.len(), DEFAULT_MAX);
    assert!(t.notice().unwrap().contains("left out"));
    for (w, h, touch) in SIZES {
        for s in SCALES {
            let d = draw(&mut t, w, h, touch, s);
            let m = metrics(w, h, touch, s);
            check_hits(&d, Rect::new(0.0, 0.0, w, h), &m, "long paste");
        }
    }
    assert!(t.line_count() > 100);
    // one very long word with no space wraps by characters
    let mut t = input();
    t.event(&UiEvent::Text("x".repeat(50_000)));
    draw(&mut t, 320.0, 480.0, true, 3.0);
    assert!(t.line_count() > 100);
}

#[test]
fn text_from_an_input_method_keeps_what_is_text_and_drops_what_is_not() {
    let mut t = input();
    t.event(&UiEvent::Text("caf\u{e9} \u{1f600} \u{65e5}\u{672c}".into()));
    assert_eq!(t.text(), "caf\u{e9} \u{1f600} \u{65e5}\u{672c}");
    t.clear();
    t.event(&UiEvent::Text("a\r\nb\rc\td\u{7}e\u{0}".into()));
    assert_eq!(t.text(), "a\nb\nc    de");
    assert_eq!(t.event(&UiEvent::Text(String::new())), Outcome::Used);
    assert_eq!(t.event(&UiEvent::Text("\u{7}".into())), Outcome::Used);
    // a control character typed as a key is not text
    assert_eq!(t.key(UiKey::Char('\u{1b}')), Outcome::Ignored);
    draw(&mut t, 360.0, 740.0, true, 1.0);
}

#[test]
fn the_empty_box_and_the_one_character_box_survive_every_key() {
    let all = [
        UiKey::Char('a'),
        UiKey::Char('\n'),
        UiKey::Enter,
        UiKey::Backspace,
        UiKey::Delete,
        UiKey::Esc,
        UiKey::Tab,
        UiKey::Up,
        UiKey::Down,
        UiKey::Left,
        UiKey::Right,
        UiKey::Home,
        UiKey::End,
        UiKey::PageUp,
        UiKey::PageDown,
        UiKey::F(1),
    ];
    let mods = [Mods::NONE, SHIFT, CTRL, Mods::ALT, Mods { shift: true, ctrl: true, alt: false }, Mods { shift: true, ctrl: true, alt: true }];
    for start in ["", "x", "\n", "a\n\nb"] {
        for k in all {
            for m in mods {
                let mut t = input();
                t.set(start);
                let _ = t.key_mod(k, m);
                t.wheel(3);
                t.wheel(-9);
                assert!(t.caret() <= t.len());
                draw(&mut t, 320.0, 480.0, true, 3.0);
                if let Some((a, b)) = t.selection() {
                    assert!(a < b && b <= t.len());
                }
            }
        }
    }
}

#[test]
fn tab_and_esc_are_left_to_the_app() {
    let mut t = input();
    type_in(&mut t, "x");
    assert_eq!(t.key(UiKey::Tab), Outcome::Ignored);
    assert_eq!(t.key(UiKey::Esc), Outcome::Ignored);
    assert_eq!(t.key_mod(UiKey::Tab, SHIFT), Outcome::Ignored);
}

#[test]
fn only_a_focused_box_takes_keys_and_text_and_it_asks_for_the_keyboard() {
    let mut t = MultiLine::new(BASE, "Notes");
    assert!(!t.wants_keyboard());
    assert_eq!(t.event(&UiEvent::Key(UiKey::Char('a'))), Outcome::Ignored);
    assert_eq!(t.event(&UiEvent::Text("a".into())), Outcome::Ignored);
    assert!(t.is_empty());
    assert!(t.owns(BASE) && t.owns(BASE + ACTIONS - 1) && !t.owns(BASE - 1) && !t.owns(BASE + ACTIONS));
    assert_eq!(t.event(&UiEvent::Action(BASE)), Outcome::Used);
    assert!(t.wants_keyboard());
    assert_eq!(t.event(&UiEvent::Key(UiKey::Char('a'))), Outcome::Edited);
    assert_eq!(t.event(&UiEvent::KeyMod(UiKey::Char('a'), CTRL)), Outcome::Used);
    assert_eq!(t.event(&UiEvent::Resized), Outcome::Ignored);
    assert_eq!(t.event(&UiEvent::Action(5)), Outcome::Ignored);
    t.set_focus(false);
    assert!(!t.wants_keyboard());
}

#[test]
fn the_caret_blinks_with_the_heartbeat_and_a_key_makes_it_show_at_once() {
    let mut t = input();
    type_in(&mut t, "ab");
    let carets = |d: &DisplayList| d.ops.iter().filter(|o| matches!(o, crate::list::Op::Rect(r, _) if r.w < 4.0 && r.h > 8.0)).count();
    let on = carets(&draw(&mut t, 800.0, 480.0, false, 1.0));
    assert_eq!(on, 1);
    for _ in 0..15 {
        t.event(&UiEvent::Tick);
    }
    assert_eq!(carets(&draw(&mut t, 800.0, 480.0, false, 1.0)), 0, "the dark half of the blink");
    t.key(UiKey::Left);
    assert_eq!(carets(&draw(&mut t, 800.0, 480.0, false, 1.0)), 1);
}

#[test]
fn the_wheel_scrolls_the_lines_and_the_next_edit_brings_the_caret_back_into_view() {
    let mut t = input();
    t.set(&vec!["row"; 40].join("\n"));
    draw(&mut t, 800.0, 480.0, false, 1.0);
    let at_end = t.top_line();
    assert!(at_end > 0);
    t.event(&UiEvent::Wheel(1000));
    draw(&mut t, 800.0, 480.0, false, 1.0);
    assert_eq!(t.top_line(), 0);
    t.event(&UiEvent::Wheel(-3));
    draw(&mut t, 800.0, 480.0, false, 1.0);
    assert_eq!(t.top_line(), 3);
    t.key(UiKey::Char('z'));
    draw(&mut t, 800.0, 480.0, false, 1.0);
    assert_eq!(t.top_line(), at_end + 0, "typing at the end shows the end again");
}

#[test]
fn a_tap_places_the_caret_a_long_press_picks_a_word_and_a_tap_outside_is_not_ours() {
    let mut t = input();
    t.set("alpha beta gamma");
    let d = draw(&mut t, 800.0, 480.0, false, 1.0);
    let (r, _) = hit_named(&d, "Message");
    assert!(!t.gesture(&Gesture::Tap { x: r.x + 5.0, y: r.bottom() + 50.0 }));
    t.set_focus(false);
    assert!(t.gesture(&Gesture::Tap { x: r.x + 1.0, y: r.y + r.h / 2.0 }));
    assert!(t.focus());
    assert_eq!(t.caret(), 0, "a tap at the left edge is before the first character");
    assert!(t.gesture(&Gesture::Tap { x: r.right() - 2.0, y: r.y + 4.0 }));
    assert_eq!(t.caret(), t.len(), "a tap past the end of the line is at its end");
    // a long press on the middle of "beta"
    let w = |n: usize| {
        let mut probe = input();
        probe.set(&"alpha beta gamma"[..n]);
        let d = draw(&mut probe, 800.0, 480.0, false, 1.0);
        // the caret rectangle's left edge is where text of that length ends
        d.ops.iter().find_map(|o| if let crate::list::Op::Rect(c, _) = o { (c.w < 4.0 && c.h > 8.0).then_some(c.x) } else { None }).unwrap()
    };
    let mid = (w(8) + w(10)) / 2.0;
    assert!(t.gesture(&Gesture::LongPress { x: mid, y: r.y + r.h / 2.0 - 8.0 }));
    assert_eq!(t.selected_text().as_deref(), Some("beta"));
}

#[test]
fn the_screen_reader_gets_the_field_with_its_text_and_a_long_text_is_cut_for_it() {
    let mut t = input();
    t.set(&"a".repeat(5000));
    let d = draw(&mut t, 800.0, 480.0, false, 1.0);
    let (_, hit) = hit_named(&d, "Message");
    assert_eq!(hit.value.chars().count(), 2001);
    assert!(hit.value.ends_with('\u{2026}'));
    let mut u = MultiLine::new(BASE, "");
    let d = draw(&mut u, 800.0, 480.0, false, 1.0);
    hit_named(&d, "Text");
}

#[test]
fn a_lit_stretch_is_drawn_under_the_text_kept_in_view_and_put_out_with_none() {
    let mut t = MultiLine::new(BASE, "Text");
    t.min_rows = 3;
    t.max_rows = 3;
    let lines: Vec<String> = (0..30).map(|i| format!("Sentence number {i}.")).collect();
    t.set(&lines.join("\n"));
    let plain = draw(&mut t, 300.0, 400.0, false, 1.0);
    assert_eq!(t.mark(), None);
    // the 20th sentence is far below the first three lines: lighting it scrolls it into view
    let start: usize = lines[..20].iter().map(|l| l.chars().count() + 1).sum();
    let end = start + lines[20].chars().count();
    t.set_mark(Some((start, end)));
    let lit = draw(&mut t, 300.0, 400.0, false, 1.0);
    assert_eq!(t.mark(), Some((start, end)));
    assert!(lit.texts().iter().any(|x| x.contains("Sentence number 20.")), "{:?}", lit.texts());
    assert_ne!(lit.to_text(), plain.to_text());
    assert_eq!(lit.a11y().len(), plain.a11y().len(), "the light adds no control");
    // lighting nothing, an empty stretch or one past the end puts it out or clamps it
    t.set_mark(Some((5, 5)));
    assert_eq!(t.mark(), None);
    t.set_mark(Some((start, usize::MAX)));
    assert_eq!(t.mark().map(|m| m.0), Some(start));
    t.set_mark(None);
    let off = draw(&mut t, 300.0, 400.0, false, 1.0);
    assert_ne!(off.to_text(), lit.to_text());
}

// F-VOICE-04 (word highlight, test first): the word being said is drawn over the lit sentence, inside it, in a stronger colour, on wrapped lines too.
fn lit_rects(d: &DisplayList) -> Vec<(Rect, [u8; 4])> {
    d.ops.iter().filter_map(|o| if let crate::list::Op::Rect(r, c) = o { (r.h > 8.0 && r.w > 6.0).then_some((*r, *c)) } else { None }).collect()
}

#[test]
fn the_word_being_said_is_drawn_inside_the_lit_sentence_in_its_own_colour_and_goes_out_with_none() {
    let mut t = MultiLine::new(BASE, "Text");
    t.min_rows = 4;
    t.max_rows = 4;
    t.set("First one here. The brave little boat sailed on and on and on across the quiet moonlit water.");
    let sentence = (16, 16 + "The brave little boat sailed on and on and on across the quiet moonlit water.".chars().count());
    t.set_mark(Some(sentence));
    let sentence_only = draw(&mut t, 300.0, 400.0, false, 1.0);
    assert_eq!(t.word_mark(), None);
    let word = (20, 25);
    t.set_word_mark(Some(word));
    assert_eq!(t.word_mark(), Some(word));
    let with_word = draw(&mut t, 300.0, 400.0, false, 1.0);
    assert_ne!(with_word.to_text(), sentence_only.to_text());
    let (before, after) = (lit_rects(&sentence_only), lit_rects(&with_word));
    assert_eq!(after.len(), before.len() + 1, "one more rectangle: the word\n{before:?}\n{after:?}");
    let extra: Vec<_> = after.iter().filter(|a| !before.contains(a)).collect();
    assert_eq!(extra.len(), 1);
    let (wr, wc) = *extra[0];
    assert!(before.iter().any(|(r, _)| wr.x >= r.x - 0.5 && wr.right() <= r.right() + 0.5 && (wr.y - r.y).abs() < 1.0), "the word sits inside the sentence's own rectangle on its line: {wr:?}");
    assert!(before.iter().all(|(_, c)| *c != wc), "the word has a colour of its own");
    assert_eq!(with_word.a11y().len(), sentence_only.a11y().len(), "the light adds no control");
    t.set_word_mark(None);
    assert_eq!(draw(&mut t, 300.0, 400.0, false, 1.0).to_text(), sentence_only.to_text());
}

#[test]
fn a_word_that_wraps_over_two_lines_is_drawn_on_both_and_a_word_past_the_end_is_cut() {
    let mut t = MultiLine::new(BASE, "Text");
    t.min_rows = 4;
    t.max_rows = 4;
    t.set("aaaa bbbb cccc dddd eeee ffff gggg hhhh");
    t.set_mark(Some((0, 39)));
    let plain = draw(&mut t, 90.0, 400.0, false, 1.0);
    t.set_word_mark(Some((0, 39)));
    let d = draw(&mut t, 90.0, 400.0, false, 1.0);
    assert!(lit_rects(&d).len() >= lit_rects(&plain).len() + 2, "a word over several lines is lit on each: {} vs {}", lit_rects(&d).len(), lit_rects(&plain).len());
    t.set_word_mark(Some((30, usize::MAX)));
    assert_eq!(t.word_mark().map(|w| w.0), Some(30));
    assert!(t.word_mark().unwrap().1 <= 39);
    t.set_word_mark(Some((5, 5)));
    assert_eq!(t.word_mark(), None);
}

#[test]
fn a_placeholder_wider_than_the_box_is_cut_with_an_ellipsis_and_a_short_one_is_whole() {
    // F-SDK-7703: the overflow monkey found VOICE's "Paste or type the text to read aloud" clipped mid-letter at 360 wide
    let (w, h, touch) = SIZES[0];
    let mut t = input();
    t.placeholder = "Paste or type the text to read aloud and then a good deal more words so that no width can hold it".into();
    let d = draw(&mut t, w, h, touch, 1.0);
    assert!(d.texts().iter().any(|s| s.starts_with("Paste") && s.ends_with('\u{2026}')), "{:?}", d.texts());
    let mut short = input();
    short.placeholder = "Say".into();
    let d = draw(&mut short, w, h, touch, 1.0);
    assert!(d.texts().contains(&"Say"), "{:?}", d.texts());
}
