//! F-SDK-624a: the assistant's answers that hold a link, a quote, a rule or a table are drawn with the SDK rich text widget inside the chat view
//! (the plain answers keep the chat's own lines). Written before the code: the first run failed (no link region, the table drawn as `|a|b|`).
use crate::assistant::*;
use crate::canvas::Role;
use crate::chatview::*;
use crate::geom::Rect;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::look::Look;
use crate::size::Metrics;

fn cfg() -> SessionConfig {
    SessionConfig { conversation: "main".into(), title: "Chat".into(), ..Default::default() }
}

fn view(answer: &str) -> ChatView {
    let (port, _) = SharedAssistant::new(vec![Turn::say(answer)]);
    let mut v = ChatView::new(Box::new(port), cfg(), 500);
    v.send("hi");
    v
}

fn draw(v: &mut ChatView, w: f32, h: f32) -> DisplayList {
    let th = Look::default().theme;
    let m = Metrics::new(w, h, 1.0, 1.0, false);
    let mut c = ListCanvas::new(w, h);
    v.draw(&mut c, &th, &m, Rect::new(0.0, 0.0, w, h));
    c.finish()
}

fn texts(l: &DisplayList) -> Vec<String> {
    l.ops.iter().filter_map(|o| if let Op::Text { text, .. } = o { Some(text.clone()) } else { None }).collect()
}

fn link_hit(l: &DisplayList) -> Option<(u32, String)> {
    l.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { (h.role == Role::Link).then(|| (h.action, h.value.clone())) } else { None })
}

#[test]
fn a_link_in_an_answer_is_a_named_region_and_a_tap_reports_the_address_without_opening_anything() {
    let mut v = view("Read [the guide](https://example.org/guide) first.");
    let l = draw(&mut v, 800.0, 480.0);
    let (a, url) = link_hit(&l).expect("a Link region");
    assert_eq!(url, "https://example.org/guide");
    assert!(v.owns(a), "the region belongs to the chat view");
    assert!(v.action(a));
    let got = v.take_link().expect("the app is told");
    assert_eq!((got.url.as_str(), got.text.as_str(), got.web), ("https://example.org/guide", "the guide", true));
    assert!(v.take_link().is_none(), "told once");
}

#[test]
fn a_link_is_not_dead_when_the_app_does_not_take_it_the_view_says_where_it_goes() {
    let mut v = view("See https://example.org/x now.");
    let l = draw(&mut v, 800.0, 480.0);
    let (a, _) = link_hit(&l).expect("a bare address is a link");
    v.action(a);
    assert!(v.toasts().iter().any(|t| t.contains("https://example.org/x")), "{:?}", v.toasts());
}

#[test]
fn a_table_in_an_answer_is_drawn_in_columns_not_as_bars_and_dashes() {
    let mut v = view("| name | size |\n|---|---|\n| apple | 3 |");
    let l = draw(&mut v, 800.0, 480.0);
    let t = texts(&l);
    assert!(t.iter().any(|s| s == "apple") && t.iter().any(|s| s == "size"), "{t:?}");
    assert!(!t.iter().any(|s| s.contains('|') || s.contains("---")), "{t:?}");
}

#[test]
fn a_quote_in_an_answer_has_a_bar_and_its_words_without_the_marker() {
    let mut v = view("> wise words\n\nand a plain line https://example.org");
    let th = Look::default().theme;
    let l = draw(&mut v, 800.0, 480.0);
    assert!(texts(&l).iter().any(|s| s.contains("wise")), "{:?}", texts(&l));
    assert!(!texts(&l).iter().any(|s| s.contains("> ")));
    assert!(l.ops.iter().any(|o| matches!(o, Op::Rect(r, c) if *c == th.accent && r.w < 8.0 && r.h > 8.0)), "a thin bar in the accent colour");
}

#[test]
fn a_plain_answer_is_still_drawn_by_the_chats_own_lines_with_no_regions_of_the_rich_text() {
    let mut v = view("Just **bold** words and a list:\n- one\n- two");
    let l = draw(&mut v, 800.0, 480.0);
    assert!(link_hit(&l).is_none());
    assert!(!l.ops.iter().any(|o| matches!(o, Op::Hit(_, h) if h.name == "Text")), "no rich text body region");
}

#[test]
fn the_code_copy_button_of_a_rich_answer_is_handed_to_an_app_that_copies_and_refused_in_words_by_one_that_does_not() {
    let mut v = view("See https://example.org\n```\nrun --now\n```");
    let l = draw(&mut v, 800.0, 480.0);
    let copy = l.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { (h.name == "Copy code").then_some(h.action) } else { None }).expect("a Copy button on the code");
    v.action(copy);
    assert!(v.take_copy().is_none(), "an app that does not copy gets nothing");
    assert!(v.toasts().iter().any(|t| t.contains("cannot copy")), "{:?}", v.toasts());
    v.copies_to_app = true;
    let l = draw(&mut v, 800.0, 480.0);
    let copy = l.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { (h.name == "Copy code").then_some(h.action) } else { None }).unwrap();
    v.action(copy);
    assert_eq!(v.take_copy().as_deref(), Some("run --now"));
}

#[test]
fn at_a_narrow_pane_the_rich_answer_stays_inside_the_pane() {
    let mut v = view("A long answer with a link [here](https://example.org/a/very/long/address/indeed) and more words to wrap around the narrow column again and again.");
    let l = draw(&mut v, 360.0, 740.0);
    for o in &l.ops {
        if let Op::Hit(r, h) = o {
            if h.role == Role::Link {
                assert!(r.x >= -0.5 && r.right() <= 360.5, "{r:?}");
            }
        }
    }
}

// ---- F-SDK-624d: the person's own message with a link, a quote or a table is drawn by the rich text too (its link is a region, its words can be selected)

fn view_saying(mine: &str) -> ChatView {
    let (port, _) = SharedAssistant::new(vec![Turn::say("Noted.")]);
    let mut v = ChatView::new(Box::new(port), cfg(), 500);
    v.send(mine);
    v
}

#[test]
fn a_link_in_the_persons_own_message_is_a_named_region_and_a_tap_reports_the_address() {
    let mut v = view_saying("Please read [the guide](https://example.org/guide) first.");
    let l = draw(&mut v, 800.0, 480.0);
    let (a, url) = link_hit(&l).expect("a Link region in the person's own bubble");
    assert_eq!(url, "https://example.org/guide");
    assert!(v.owns(a) && v.action(a));
    assert_eq!(v.take_link().expect("the app is told").url, "https://example.org/guide");
}

#[test]
fn the_persons_bubble_keeps_its_box_and_its_words_and_stays_inside_the_pane_at_a_narrow_width() {
    let mut v = view_saying("Look at https://example.org/a/very/long/address/indeed and tell me what is on it, in a few words please, for this narrow column.");
    let th = Look::default().theme;
    let l = draw(&mut v, 360.0, 740.0);
    assert!(l.ops.iter().any(|o| matches!(o, Op::RoundRect(_, _, c) if *c == th.card_sel)), "the person's box is still drawn");
    assert!(texts(&l).iter().any(|s| s.contains("tell") || s.contains("Look")), "{:?}", texts(&l));
    for o in &l.ops {
        if let Op::Hit(r, h) = o {
            if h.role == Role::Link {
                assert!(r.x >= -0.5 && r.right() <= 360.5, "{r:?}");
            }
        }
    }
    assert!(link_hit(&l).is_some());
}

#[test]
fn a_plain_message_of_the_person_is_still_drawn_by_the_chats_own_lines() {
    let mut v = view_saying("just words, nothing to open");
    let l = draw(&mut v, 800.0, 480.0);
    assert!(link_hit(&l).is_none());
    assert!(!l.ops.iter().any(|o| matches!(o, Op::Hit(_, h) if h.name == "Text")), "no rich text body region");
}
