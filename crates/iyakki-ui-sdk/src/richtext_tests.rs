use crate::canvas::{Role, TextStyle};
use crate::event::{Gesture, Mods, UiEvent, UiKey};
use crate::geom::Rect;
use crate::list::{DisplayList, Op};
use crate::look::Look;
use crate::richtext::*;
use crate::scrollarea::ScrollArea;
use crate::widgetcheck_tests::*;

const BASE: u32 = 500;
const DOC: &str = "# Title\n## Sub\nSome **bold** and *italic* and `code` text with a [guide](https://example.org/guide) and https://example.com/x.\n- first item\n  - nested item\n1. one\n2) two\n\n```\nlet x = 1;\nrun --now\n```\nlast line";

fn text(s: &str) -> RichText {
    let mut t = RichText::new(BASE);
    t.set_text(s);
    t
}

fn draw(t: &mut RichText, w: f32, h: f32, touch: bool, scale: f32) -> DisplayList {
    record(w, h, touch, scale, &mut |c, th, m, r| {
        t.draw(c, th, m, r);
    })
}

/// Draw with room for every line.
fn draw_all(t: &mut RichText, w: f32, touch: bool, scale: f32) -> DisplayList {
    draw(t, w, 100_000.0, touch, scale)
}

fn plain_slice(t: &RichText, a: usize, b: usize) -> String {
    t.plain().chars().skip(a).take(b - a).collect()
}

/// Every word's characters are the plain text at the place it says.
fn words_match_the_plain_text(t: &RichText) {
    for i in 0..t.word_count() {
        let (a, b) = t.word_span(i).unwrap();
        assert_eq!(plain_slice(t, a, b), t.word_text(i).unwrap(), "word {i} of {:?}", t.text().chars().take(60).collect::<String>());
    }
}

fn text_ops(d: &DisplayList) -> Vec<(String, f32, [u8; 4], TextStyle)> {
    d.ops.iter().filter_map(|o| if let Op::Text { text, size, color, style, .. } = o { Some((text.clone(), *size, *color, *style)) } else { None }).collect()
}

#[test]
fn the_markup_is_read_into_plain_text_and_links() {
    let t = text(DOC);
    assert_eq!(
        t.plain(),
        "Title\nSub\nSome bold and italic and code text with a guide and https://example.com/x.\n\u{2022} first item\n\u{2022} nested item\n1. one\n2. two\n\nlet x = 1;\nrun --now\nlast line"
    );
    let links: Vec<(&str, &str)> = t.links().iter().map(|l| (l.text.as_str(), l.url.as_str())).collect();
    assert_eq!(links, [("guide", "https://example.org/guide"), ("https://example.com/x", "https://example.com/x")]);
    assert!(!t.truncated());
}

#[test]
fn bold_italic_code_headings_and_lists_are_drawn_in_their_own_faces_and_sizes() {
    let th = Look::default().theme;
    let mut t = text("# Big\nplain **b** *i* _j_ `c`\n- item\n3. third");
    let d = draw_all(&mut t, 800.0, false, 1.0);
    let ops = text_ops(&d);
    let find = |s: &str| ops.iter().find(|o| o.0 == s).unwrap_or_else(|| panic!("{s} not drawn: {ops:?}")).clone();
    assert_eq!(find("b").3, TextStyle::Bold);
    assert_eq!(find("c").3, TextStyle::Mono);
    assert_eq!(find("i").2, th.muted, "italic is the muted colour");
    assert_eq!(find("j").2, th.muted);
    assert_eq!(find("plain").3, TextStyle::Regular);
    assert!(find("Big").1 > find("plain").1, "a heading is larger");
    assert_eq!(find("Big").3, TextStyle::Bold);
    assert!(ops.iter().any(|o| o.0 == "\u{2022}"), "a bullet mark");
    assert!(ops.iter().any(|o| o.0 == "3."), "the number as written");
    assert_eq!(t.plain(), "Big\nplain b i j c\n\u{2022} item\n3. third");
}

#[test]
fn a_marker_that_is_never_closed_is_shown_as_it_was_written() {
    for src in ["**bold and `code and [link](x and *star and snake_case_name and 1 * 2", "a ** b", "[x]( )", "[text]", "[a](b c)", "`", "``", "2.x", "https://", "_ _"] {
        let mut t = text(src);
        assert_eq!(t.plain().trim(), src.trim(), "{src:?}");
        assert!(t.links().is_empty(), "{src:?}");
        draw_all(&mut t, 300.0, true, 3.0);
        words_match_the_plain_text(&t);
    }
}

#[test]
fn at_five_sizes_and_both_text_sizes_every_control_is_named_inside_the_area_and_big_enough() {
    for (w, h, touch) in SIZES {
        for scale in SCALES {
            let mut t = text(DOC);
            let d = draw(&mut t, w, h, touch, scale);
            let n = check_hits(&d, Rect::new(0.0, 0.0, w, h), &metrics(w, h, touch, scale), "richtext");
            assert!(n >= 1, "{w}x{h}");
            check_ink_inside(&d, Rect::new(0.0, 0.0, w, h), "richtext");
            assert!(t.height() > 0.0);
        }
    }
    // with room for everything, the links and the Copy button are there and named
    let mut t = text(DOC);
    let d = draw_all(&mut t, 800.0, true, 1.0);
    let (_, link) = hit_named(&d, "guide");
    assert_eq!((link.role, link.value.as_str()), (Role::Link, "https://example.org/guide"));
    assert_eq!(hit_named(&d, "Copy code").1.role, Role::Button);
    check_hits(&d, Rect::new(0.0, 0.0, 800.0, 100_000.0), &metrics(800.0, 100_000.0, true, 1.0), "richtext");
}

#[test]
fn text_wraps_at_any_width_and_every_word_is_where_the_plain_text_says() {
    let mut heights = Vec::new();
    for scale in SCALES {
        for w in [20.0f32, 40.0, 60.0, 90.0, 130.0, 200.0, 320.0, 600.0, 1000.0] {
            let mut t = text(DOC);
            let d = draw_all(&mut t, w, false, scale);
            assert!(t.height().is_finite() && t.height() > 0.0, "{w}");
            words_match_the_plain_text(&t);
            assert_eq!(t.word_rects().len(), t.word_count());
            let wide_enough = (scale == 1.0 && w >= 90.0) || w >= 320.0;
            if wide_enough {
                for (i, r) in t.word_rects() {
                    assert!(r.x >= -0.5 && r.right() <= w + 0.5, "word {i} {:?} {r:?} at width {w} text {scale}", t.word_text(i));
                }
            }
            if wide_enough {
                check_ink_inside(&d, Rect::new(0.0, 0.0, w, 100_000.0), "richtext");
            }
            let _ = &d;
            if scale == 1.0 {
                heights.push((w, t.height()));
            }
        }
    }
    assert!(heights[3].1 > heights[8].1, "a narrow pane needs more height: {heights:?}");
}

#[test]
fn a_very_long_line_with_and_without_spaces_is_cut_by_words_and_by_characters() {
    for (src, w) in [("x".repeat(20_000), 300.0f32), ("word ".repeat(4000), 300.0), ("*a ".repeat(6000), 200.0), (format!("```\n{}\n```", "y".repeat(20_000)), 400.0), ("日本語".repeat(5000), 250.0)] {
        let mut t = text(&src);
        draw_all(&mut t, w, true, 1.0);
        assert!(t.height().is_finite() && t.height() > 0.0);
        assert!(t.word_count() > 1, "{}", t.word_count());
        for (i, r) in t.word_rects() {
            assert!(r.right() <= w + 0.5, "word {i} overflows: {r:?}");
        }
        if src.len() < 30_000 {
            // every character is somewhere
            let covered: usize = (0..t.word_count()).map(|i| t.word_span(i).map(|(a, b)| b - a).unwrap()).sum();
            assert!(covered >= src.chars().filter(|c| !c.is_whitespace() && !"`*".contains(*c)).count().saturating_sub(8), "{covered}");
        }
    }
    let mut t = text(&"z".repeat(MAX_CHARS + 5000));
    assert!(t.truncated());
    draw_all(&mut t, 300.0, false, 1.0);
    assert!(t.plain().chars().count() <= MAX_CHARS);
}

#[test]
fn a_code_fence_that_is_never_closed_runs_to_the_end_and_still_copies() {
    let mut t = text("before\n```\nlet a = 1;\n    indented();\nnever closed");
    let d = draw_all(&mut t, 600.0, false, 1.0);
    let ops = text_ops(&d);
    assert!(ops.iter().any(|o| o.0 == "let" && o.3 == TextStyle::Mono), "{ops:?}");
    assert!(ops.iter().any(|o| o.0 == "closed"));
    let a = action_named(&d, "Copy code");
    assert_eq!(t.action(a), RichEvent::CopyCode("let a = 1;\n    indented();\nnever closed".into()));
    words_match_the_plain_text(&t);
    // an empty fence and a lone fence
    for src in ["```", "```\n```", "```\n\n\n```", "``` rust\nfn a() {}\n```\n```\nx"] {
        let mut t = text(src);
        let d = draw_all(&mut t, 200.0, true, 3.0);
        assert!(t.height() > 0.0, "{src:?}");
        check_hits(&d, Rect::new(0.0, 0.0, 200.0, 100_000.0), &metrics(200.0, 100_000.0, true, 3.0), "fence");
    }
}

#[test]
fn each_code_block_has_its_own_copy_button() {
    let mut t = text("```\nfirst\n```\ntext\n```\nsecond one\nlines\n```");
    let d = draw_all(&mut t, 500.0, true, 1.0);
    let copies: Vec<_> = hits(&d).into_iter().filter(|(_, h)| h.name == "Copy code").collect();
    assert_eq!(copies.len(), 2);
    assert_ne!(copies[0].1.action, copies[1].1.action);
    assert_eq!(t.action(copies[0].1.action), RichEvent::CopyCode("first".into()));
    assert_eq!(t.action(copies[1].1.action), RichEvent::CopyCode("second one\nlines".into()));
    assert!(copies.iter().all(|(r, _)| r.h >= metrics(500.0, 100.0, true, 1.0).min_target() - 0.5));
}

#[test]
fn a_link_is_only_reported_and_an_odd_scheme_is_the_apps_to_refuse() {
    let mut t = text("[a](javascript:alert(1)) [b](file:///etc/passwd) [c](data:text/html,x) [d]( ) [e](has space) [f](https://ok.example/p) [g](HTTP://UP.example)");
    assert_eq!(t.links().len(), 5, "{:?}", t.links());
    let d = draw_all(&mut t, 900.0, false, 1.0);
    let ev = |name: &str, t: &mut RichText| t.action(action_named(&d, name));
    assert_eq!(ev("a", &mut t), RichEvent::Link { url: "javascript:alert(1".into(), text: "a".into(), web: false, deceptive: false });
    assert_eq!(ev("b", &mut t), RichEvent::Link { url: "file:///etc/passwd".into(), text: "b".into(), web: false, deceptive: false });
    assert!(matches!(ev("c", &mut t), RichEvent::Link { web: false, .. }));
    assert!(matches!(ev("f", &mut t), RichEvent::Link { web: true, .. }));
    assert!(matches!(ev("g", &mut t), RichEvent::Link { web: true, .. }), "the scheme in capitals is still a web address");
    // the link regions say where they go, so a person using a screen reader hears it too
    assert_eq!(hit_named(&d, "a").1.value, "javascript:alert(1");
    // nothing else happened: no selection, nothing copied
    assert_eq!(t.selection_words(), None);
}

#[test]
fn words_that_look_like_one_address_over_another_are_flagged() {
    assert!(is_deceptive("example.org", "https://evil.test/x"));
    assert!(is_deceptive("https://bank.example/login", "https://evil.test/login"));
    assert!(!is_deceptive("example.org", "https://www.example.org/a"));
    assert!(!is_deceptive("click here", "https://evil.test"));
    assert!(!is_deceptive("", "https://x.test"));
    assert!(is_web("https://a.b") && is_web("HTTP://a.b") && !is_web("ftp://a.b") && !is_web("javascript:x"));
    let mut t = text("[example.org](https://evil.test/x)");
    let d = draw_all(&mut t, 600.0, false, 1.0);
    assert!(matches!(t.action(action_named(&d, "example.org")), RichEvent::Link { deceptive: true, web: true, .. }));
}

#[test]
fn a_link_that_wraps_has_a_region_on_every_line_each_big_enough_and_inside() {
    let mut t = text("see [one two three four five six seven eight nine ten](https://e.example/long) now");
    let (w, h) = (200.0, 400.0);
    let d = draw(&mut t, w, h, true, 1.0);
    let regions: Vec<_> = hits(&d).into_iter().filter(|(_, x)| x.role == Role::Link).collect();
    assert!(regions.len() >= 2, "{}", regions.len());
    assert!(regions.iter().all(|(_, x)| x.action == regions[0].1.action), "one link, one action");
    check_hits(&d, Rect::new(0.0, 0.0, w, h), &metrics(w, h, true, 1.0), "wrapped link");
    assert!(matches!(t.action(regions[0].1.action), RichEvent::Link { .. }));
}

#[test]
fn tab_walks_the_links_enter_reports_the_one_it_is_on_and_at_the_ends_the_key_is_the_apps() {
    let mut t = text("[a](https://a.test) and [b](https://b.test)");
    let d = draw_all(&mut t, 600.0, false, 1.0);
    assert_eq!(t.event(&UiEvent::Key(UiKey::Enter)), RichEvent::None, "no link focused");
    assert_eq!(t.event(&UiEvent::Key(UiKey::Tab)), RichEvent::Changed);
    assert!(matches!(t.event(&UiEvent::Key(UiKey::Enter)), RichEvent::Link { url, .. } if url == "https://a.test"));
    assert_eq!(t.event(&UiEvent::Key(UiKey::Tab)), RichEvent::Changed);
    assert!(matches!(t.event(&UiEvent::Key(UiKey::Enter)), RichEvent::Link { url, .. } if url == "https://b.test"));
    assert_eq!(t.event(&UiEvent::KeyMod(UiKey::Tab, Mods::SHIFT)), RichEvent::Changed);
    assert!(matches!(t.event(&UiEvent::Key(UiKey::Enter)), RichEvent::Link { url, .. } if url == "https://a.test"));
    assert_eq!(t.event(&UiEvent::KeyMod(UiKey::Tab, Mods::SHIFT)), RichEvent::None, "before the first link the key is the app's");
    t.event(&UiEvent::Key(UiKey::Tab));
    t.event(&UiEvent::Key(UiKey::Tab));
    assert_eq!(t.event(&UiEvent::Key(UiKey::Tab)), RichEvent::None, "after the last link too");
    // the ring is drawn on the focused link
    t.event(&UiEvent::Key(UiKey::Tab));
    let with = draw_all(&mut t, 600.0, false, 1.0);
    assert!(with.ops.len() > d.ops.len());
    assert_eq!(t.event(&UiEvent::Key(UiKey::Esc)), RichEvent::Changed);
    assert_eq!(t.event(&UiEvent::Key(UiKey::Esc)), RichEvent::None);
}

#[test]
fn the_pointer_over_a_link_says_where_it_goes() {
    let mut t = text("[a](https://a.test) and [b](https://b.test)");
    let d = draw_all(&mut t, 600.0, false, 1.0);
    assert_eq!(t.hovered_link(), None);
    t.set_hover(Some(action_named(&d, "b")));
    assert_eq!(t.hovered_link(), Some("https://b.test"));
    t.set_hover(Some(BASE));
    assert_eq!(t.hovered_link(), None);
    t.set_hover(None);
    assert_eq!(t.hovered_link(), None);
}

#[test]
fn a_mouse_drag_selects_whole_words_and_ctrl_c_reports_them_for_the_copy_slot() {
    let mut t = text("alpha beta gamma\ndelta epsilon");
    let d = draw_all(&mut t, 800.0, false, 1.0);
    let rects = t.word_rects();
    let centre = |i: usize| (rects[i].1.x + rects[i].1.w / 2.0, rects[i].1.y + rects[i].1.h / 2.0);
    let (x1, y1) = centre(1);
    let (x3, y3) = centre(3);
    assert_eq!(t.event(&UiEvent::KeyMod(UiKey::Char('c'), Mods::CTRL)), RichEvent::None, "nothing selected: nothing to copy");
    assert_eq!(t.gesture(&Gesture::DragStart { x: x1, y: y1 }), RichEvent::Changed);
    assert_eq!(t.gesture(&Gesture::Drag { dx: x3 - x1, dy: y3 - y1 }), RichEvent::Changed);
    assert_eq!(t.selection_words(), Some((1, 3)));
    assert_eq!(t.gesture(&Gesture::DragEnd { dx: x3 - x1, dy: y3 - y1 }), RichEvent::Changed);
    assert_eq!(t.selected_text().as_deref(), Some("beta gamma\ndelta"));
    assert_eq!(t.event(&UiEvent::KeyMod(UiKey::Char('c'), Mods::CTRL)), RichEvent::Copy("beta gamma\ndelta".into()));
    assert_eq!(t.event(&UiEvent::KeyMod(UiKey::Char('C'), Mods::CTRL)), RichEvent::Copy("beta gamma\ndelta".into()));
    assert_eq!(t.event(&UiEvent::KeyMod(UiKey::Char('c'), Mods::ALT)), RichEvent::None);
    // the selection is drawn
    let sel = draw_all(&mut t, 800.0, false, 1.0);
    let tinted = |d: &DisplayList| d.ops.iter().filter(|o| matches!(o, Op::Rect(_, c) if c[3] == 110)).count();
    assert_eq!((tinted(&d), tinted(&sel)), (0, 3));
    // dragging back past the start selects the other way
    t.gesture(&Gesture::DragStart { x: x3, y: y3 });
    t.gesture(&Gesture::Drag { dx: x1 - x3, dy: y1 - y3 });
    assert_eq!(t.selection_words(), Some((1, 3)));
    t.gesture(&Gesture::DragEnd { dx: x1 - x3, dy: y1 - y3 });
    // a tap on the text, or Esc, clears it
    assert_eq!(t.action(action_named(&sel, "Text")), RichEvent::Changed);
    assert_eq!(t.selection_words(), None);
    assert_eq!(t.action(action_named(&sel, "Text")), RichEvent::None);
    assert_eq!(t.event(&UiEvent::KeyMod(UiKey::Char('a'), Mods::CTRL)), RichEvent::Changed);
    assert_eq!(t.selected_text().as_deref(), Some("alpha beta gamma\ndelta epsilon"));
    assert_eq!(t.event(&UiEvent::Key(UiKey::Esc)), RichEvent::Changed);
    assert_eq!(t.selected_text(), None);
    // a drag that begins outside the text is not a selection
    assert_eq!(t.gesture(&Gesture::DragStart { x: -50.0, y: 5.0 }), RichEvent::None);
    assert_eq!(t.gesture(&Gesture::Drag { dx: 10.0, dy: 10.0 }), RichEvent::None);
}

#[test]
fn on_a_touch_screen_a_long_press_selects_the_word_and_says_where_and_a_drag_is_left_to_scrolling() {
    let mut t = text("alpha beta gamma");
    draw_all(&mut t, 800.0, true, 1.0);
    let r = t.word_rects()[1].1;
    let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    assert_eq!(t.gesture(&Gesture::DragStart { x, y }), RichEvent::None, "a finger's drag scrolls");
    assert_eq!(t.selection_words(), None);
    assert_eq!(t.gesture(&Gesture::LongPress { x, y }), RichEvent::Selected { x, y });
    assert_eq!(t.selected_text().as_deref(), Some("beta"));
    assert_eq!(t.gesture(&Gesture::LongPress { x: 5000.0, y: 5000.0 }), RichEvent::None);
    // KI-31100: the body takes no press, so a tap on the text is what clears the selection
    assert_eq!(t.gesture(&Gesture::Tap { x, y }), RichEvent::Changed);
    assert_eq!(t.selected_text(), None);
    assert_eq!(t.gesture(&Gesture::Tap { x, y }), RichEvent::None, "nothing selected: nothing to clear");
}

#[test]
fn lit_words_are_drawn_with_a_background_and_every_word_has_a_rectangle_to_point_at() {
    let th = Look::default().theme;
    let mut t = text("one two three four five\nsix seven");
    let plain = draw_all(&mut t, 600.0, false, 1.0);
    t.set_lit(Some((3, 1)));
    assert_eq!(t.lit(), Some((1, 3)));
    let lit = draw_all(&mut t, 600.0, false, 1.0);
    let n = |d: &DisplayList| d.ops.iter().filter(|o| matches!(o, Op::Rect(_, c) if c[..3] == th.amber[..3])).count();
    assert_eq!((n(&plain), n(&lit)), (0, 3));
    assert_eq!(t.word_count(), 7);
    assert_eq!((t.word_text(0), t.word_text(6), t.word_text(7)), (Some("one"), Some("seven"), None));
    for (i, r) in t.word_rects() {
        assert_eq!(t.word_at(r.x + r.w / 2.0, r.y + r.h / 2.0), Some(i));
        assert!(r.w > 0.0 && r.h > 0.0);
    }
    assert_eq!(t.word_at(-500.0, -500.0), Some(0), "above the text: the first word");
    assert_eq!(t.word_at(9999.0, 9999.0), Some(6), "below it: the last");
    t.set_lit(None);
    assert_eq!(t.lit(), None);
    let empty = text("");
    assert_eq!(empty.word_at(1.0, 1.0), None);
    assert!(empty.word_rects().is_empty());
}

#[test]
fn the_same_text_keeps_its_selection_and_new_text_drops_it() {
    let mut t = text("alpha beta");
    draw_all(&mut t, 400.0, false, 1.0);
    t.select_all();
    t.set_text("alpha beta");
    assert!(t.selection_words().is_some());
    t.set_text("alpha beta gamma");
    assert_eq!(t.selection_words(), None);
    t.set_lit(Some((0, 1)));
    t.set_text("other");
    assert_eq!(t.lit(), None);
    let a = draw_all(&mut t, 300.0, false, 1.0);
    let b = draw_all(&mut t, 300.0, false, 1.0);
    assert_eq!(a, b, "drawing twice gives the same picture");
}

#[test]
fn inside_a_scroll_area_only_the_part_in_view_is_drawn_and_its_links_are_reachable() {
    let body: String = (0..200).map(|i| format!("line {i} has [link {i}](https://x.test/{i}) in it\n")).collect();
    let mut t = text(&body);
    let mut sa = ScrollArea::new(900);
    let (w, h) = (360.0, 500.0);
    let area = Rect::new(0.0, 0.0, w, h);
    let m = metrics(w, h, true, 1.0);
    let frame = |t: &mut RichText, sa: &mut ScrollArea| {
        record(w, h, true, 1.0, &mut |c, th, mm, r| {
            sa.draw(c, th, mm, r, &mut |cc, v| t.draw_in_scroll(cc, th, mm, v, (area.x, area.y - v.top)));
        })
    };
    let d = frame(&mut t, &mut sa);
    assert!(hits(&d).iter().any(|(_, x)| x.name == "link 0"));
    assert!(!hits(&d).iter().any(|(_, x)| x.name == "link 199"));
    check_hits(&d, area, &m, "scrolled richtext");
    assert!(d.ops.len() < 400, "only the visible lines are drawn: {}", d.ops.len());
    sa.to_end();
    let d = frame(&mut t, &mut sa);
    assert!(hits(&d).iter().any(|(_, x)| x.name == "link 199"));
    assert!(!hits(&d).iter().any(|(_, x)| x.name == "link 0"));
    check_hits(&d, area, &m, "scrolled richtext");
    assert!(matches!(t.action(action_named(&d, "link 199")), RichEvent::Link { url, .. } if url == "https://x.test/199"));
    // a long press on a word in view selects that word although the content is scrolled
    let r = t.word_rects().into_iter().find(|(_, r)| r.y > 100.0 && r.y < 300.0).unwrap().1;
    assert!(matches!(t.gesture(&Gesture::LongPress { x: r.x + 1.0, y: r.y + 1.0 }), RichEvent::Selected { .. }));
    assert!(t.selected_text().is_some());
}

#[test]
fn empty_text_and_a_zero_size_area_draw_nothing_and_do_not_panic() {
    let mut t = text("");
    let d = draw(&mut t, 300.0, 300.0, false, 1.0);
    assert!(hits(&d).is_empty() && t.height() == 0.0);
    assert_eq!(t.event(&UiEvent::Tick), RichEvent::None);
    let mut t = text(DOC);
    for (w, h) in [(0.0, 0.0), (1.0, 1.0), (10.0, 5.0), (0.0, 400.0)] {
        draw(&mut t, w, h, true, 3.0);
        words_match_the_plain_text(&t);
    }
    assert!(!t.owns(BASE - 1) && t.owns(BASE) && !t.owns(BASE + ACTIONS));
    assert_eq!(t.action(BASE - 1), RichEvent::None);
}

/// A small deterministic generator, so the odd inputs are the same on every run.
struct Lcg(u64);
impl Lcg {
    fn next(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 33) as usize) % n
    }
}

#[test]
fn no_text_at_all_makes_it_panic_and_its_words_always_match_the_plain_text() {
    let pieces = [
        "*", "**", "_", "`", "```", "[", "]", "(", ")", "](", "#", "## ", "- ", "* ", "+ ", "1. ", "12) ", " ", "  ", "\n", "\n\n", "\t", "http://", "https://a.b/c", "a", "bc", "word", "é", "日本", "🙂", "\u{200f}", "\u{0}", "\r\n", "javascript:", "[x](y)", "**b**", "`c`",
    ];
    let mut g = Lcg(7);
    for case in 0..400 {
        let n = 1 + g.next(40);
        let src: String = (0..n).map(|_| pieces[g.next(pieces.len())]).collect();
        let mut t = text(&src);
        for (w, h, touch, scale) in [(320.0, 480.0, true, 3.0), (1280.0, 720.0, false, 1.0), (30.0, 100.0, true, 1.0)] {
            draw(&mut t, w, h, touch, scale);
            draw_all(&mut t, w, touch, scale);
            words_match_the_plain_text(&t);
            t.select_all();
            let _ = t.selected_text();
            t.set_lit(Some((0, 3)));
            for (_, r) in t.word_rects() {
                assert!(r.x.is_finite() && r.y.is_finite() && r.w.is_finite());
            }
            for a in BASE..BASE + ACTIONS {
                let _ = t.action(a);
            }
            let _ = t.word_at(10.0, 10.0);
        }
        assert!(case < 400);
    }
}

#[test]
fn the_source_has_no_styling_numbers_of_its_own() {
    assert!(crate::lint::style_literals(include_str!("richtext.rs")).is_empty());
}

#[test]
fn a_plain_text_is_shown_exactly_as_written_and_cannot_close_its_own_block() {
    let log = "level=error msg=\"*pull* failed [retry](https://example.org/x)\"\n_under_ ```not a fence``` end";
    let mut t = RichText::new(BASE);
    t.set_plain(log);
    assert!(t.links().is_empty(), "an address in a log is not a link");
    let d = draw_all(&mut t, 600.0, false, 1.0);
    let said = d.texts().join(" ");
    assert!(said.contains("*pull*") && said.contains("[retry](https://example.org/x)\"") && said.contains("_under_"), "{said}");
    assert!(t.plain().contains("'''not"), "three backticks become three apostrophes, the only change: {}", t.plain());
    t.select_all();
    assert_eq!(t.selected_text().as_deref().map(str::trim), Some(t.plain().trim()));
}

#[test]
fn the_body_region_is_read_by_a_screen_reader_but_takes_no_press_so_the_mouse_can_select_ki_31100() {
    let mut t = text("alpha beta\n\n- one\n- two");
    let l = draw_all(&mut t, 800.0, false, 1.0);
    let body = l.ops.iter().find_map(|o| if let crate::list::Op::Hit(r, h) = o { (h.name == "Text").then_some((*r, h.clone())) } else { None }).expect("the body region");
    assert!(body.1.state & crate::canvas::Hit::PASSIVE != 0, "passive");
    assert!(body.1.value.contains("alpha beta") && body.1.value.contains("\u{2022} one"), "{:?}", body.1.value);
    assert!(l.hit_test(body.0.x + 2.0, body.0.y + 2.0).is_none(), "a press looks past it");
}

#[test]
fn a_double_click_selects_a_word_and_a_triple_click_the_block_with_its_marker_ki_31100() {
    let mut t = text("alpha beta\n\n- one two\n- three four");
    draw_all(&mut t, 800.0, false, 1.0);
    let r = t.word_rects().into_iter().find(|(i, _)| t.word_text(*i) == Some("two")).unwrap().1;
    assert!(t.select_click(r.x + 1.0, r.y + 2.0, 2));
    assert_eq!(t.selected_text().as_deref(), Some("two"));
    assert!(t.select_click(r.x + 1.0, r.y + 2.0, 3));
    assert_eq!(t.selected_text().as_deref(), Some("one two"));
    assert!(!t.select_click(-50.0, -50.0, 2), "outside the text");
}
