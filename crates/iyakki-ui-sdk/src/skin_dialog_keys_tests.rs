//! F-SDK-811 (2026-12-02, lane M1): the numbers of the dialog (`DialogTokens`) are keys of the skin text, in the `key = value` text and in the CSS-like
//! sheet, so a person's skin file can change the scrim, the full-screen width, the entry scale and the scroll rules. Written before the keys (TDD-RULE).
//! To remove: this file, its `mod` line in lib.rs, the four keys in `Skin::set` and `Skin::to_text`.

use crate::skin::Skin;
use crate::stylesheet;

#[test]
fn the_four_dialog_numbers_are_read_from_the_skin_text() {
    let s = Skin::from_text("base = material\nscrim_alpha = 200\nfullscreen_below = 600\nscale_from = 0.8\nscroll_divider = off\n").unwrap();
    assert_eq!(s.dialog.scrim_alpha, 200);
    assert_eq!(s.dialog.fullscreen_below, 600.0);
    assert_eq!(s.dialog.scale_from, 0.8);
    assert!(!s.dialog.scroll_divider);
}

#[test]
fn a_skin_that_says_nothing_keeps_the_defaults_and_writes_no_dialog_key() {
    let t = Skin::classic().to_text();
    for k in ["scrim_alpha", "fullscreen_below", "scale_from", "scroll_divider"] {
        assert!(!t.contains(k), "{k} is written only when it differs from the default:\n{t}");
    }
}

#[test]
fn what_differs_is_written_and_read_back_in_both_texts() {
    let mut s = Skin::material();
    s.dialog.scrim_alpha = 210;
    s.dialog.scroll_divider = false;
    let again = Skin::from_text(&s.to_text()).unwrap();
    assert_eq!(again.dialog, s.dialog);
    let css = stylesheet::to_css(&s);
    assert!(css.contains("scrim-alpha: 210;") && css.contains("scroll-divider: off;"), "{css}");
    let back = stylesheet::parse(&css).unwrap().skin;
    assert_eq!(back.dialog, s.dialog, "the sheet round-trips the dialog numbers");
}

#[test]
fn a_scrim_that_cannot_be_seen_a_scale_that_is_absurd_and_a_bad_word_are_refused_in_words() {
    for (k, v) in [("scrim_alpha", "10"), ("scrim_alpha", "300"), ("scale_from", "0.2"), ("scale_from", "1.5"), ("fullscreen_below", "-5"), ("fullscreen_below", "5000"), ("scroll_divider", "maybe")] {
        let e = Skin::from_text(&format!("{k} = {v}\n")).unwrap_err();
        assert!(e[0].contains("line 1") && e[0].contains(k), "{k} = {v}: {e:?}");
    }
}
