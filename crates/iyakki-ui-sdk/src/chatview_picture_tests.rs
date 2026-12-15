//! F-SDK-624d (2026-12-08, lane sdkE, written before the code): a picture in an answer (`![words](address)`) is asked of the core through the chat port, never fetched by the
//! view; it is drawn in the answer once the core hands it over, stays the named box while it waits, and a refusal is said once in the core's words.
use crate::assistant::*;
use crate::canvas::{Image, ImageFormat};
use crate::chatview::*;
use crate::geom::Rect;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::look::Look;
use crate::size::Metrics;

fn cfg() -> SessionConfig {
    SessionConfig { conversation: "main".into(), title: "Chat".into(), ..Default::default() }
}

fn picture(w: u32, h: u32) -> Image {
    Image { format: ImageFormat::Rgba, width: w, height: h, seq: 1, data: std::sync::Arc::new(vec![200; (w * h * 4) as usize]) }
}

type Handle = std::rc::Rc<std::cell::RefCell<ScriptedAssistant>>;

fn view(answers: &[&str]) -> (ChatView, Handle) {
    let (port, h) = SharedAssistant::new(answers.iter().map(|a| Turn::say(a)).collect());
    let mut v = ChatView::new(Box::new(port), cfg(), 500);
    v.send("hi");
    (v, h)
}

fn draw(v: &mut ChatView) -> DisplayList {
    let th = Look::default().theme;
    let m = Metrics::new(800.0, 480.0, 1.0, 1.0, false);
    let mut c = ListCanvas::new(800.0, 480.0);
    v.draw(&mut c, &th, &m, Rect::new(0.0, 0.0, 800.0, 480.0));
    c.finish()
}

fn images(l: &DisplayList) -> Vec<Rect> {
    l.ops.iter().filter_map(|o| if let Op::Image(r, _) = o { Some(*r) } else { None }).collect()
}

const ANSWER: &str = "Here it is:\n![the chart](https://example.org/chart.png)\nDone.";

#[test]
fn a_picture_in_an_answer_is_asked_of_the_core_waits_as_its_named_box_and_is_drawn_when_the_core_hands_it_over() {
    let (mut v, h) = view(&[ANSWER]);
    h.borrow_mut().pictures.push(("https://example.org/chart.png".into(), PictureAnswer::Pending));
    assert!(images(&draw(&mut v)).is_empty(), "nothing drawn while the core fetches");
    assert!(h.borrow().picture_asks.iter().all(|u| u == "https://example.org/chart.png") && !h.borrow().picture_asks.is_empty(), "{:?}", h.borrow().picture_asks);
    assert!(draw(&mut v).a11y().iter().any(|n| n.name.contains("the chart")), "the picture keeps its name while it waits");
    h.borrow_mut().pictures[0].1 = PictureAnswer::Ready(picture(120, 60));
    let l = draw(&mut v);
    let r = images(&l);
    assert_eq!(r.len(), 1, "{r:?}");
    assert!((r[0].w - 120.0).abs() < 0.5 && (r[0].h - 60.0).abs() < 0.5, "{:?}", r[0]);
    let asked = h.borrow().picture_asks.len();
    draw(&mut v);
    draw(&mut v);
    assert_eq!(h.borrow().picture_asks.len(), asked, "a picture that arrived is not asked for again");
}

#[test]
fn a_picture_the_core_refuses_is_said_once_in_its_words_and_never_asked_again_and_a_port_that_offers_none_says_nothing() {
    let (mut v, h) = view(&[ANSWER]);
    h.borrow_mut().pictures.push(("https://example.org/chart.png".into(), PictureAnswer::Failed("Pictures of answers are not fetched until you allow it.".into())));
    draw(&mut v);
    draw(&mut v);
    let t = v.toasts();
    assert_eq!(t.iter().filter(|x| x.contains("not fetched until you allow it")).count(), 1, "{t:?}");
    assert!(t.iter().any(|x| x.contains("the chart")), "the toast names the picture: {t:?}");
    assert_eq!(h.borrow().picture_asks.len(), 1, "a refusal is final for that address");
    assert!(images(&draw(&mut v)).is_empty());
    let (mut v, h) = view(&[ANSWER]);
    draw(&mut v);
    draw(&mut v);
    assert!(v.toasts().is_empty(), "a port with no pictures is not an error: the named box is the picture: {:?}", v.toasts());
    assert_eq!(h.borrow().picture_asks.len(), 1, "asked once");
}

#[test]
fn a_malformed_or_oversized_picture_is_refused_in_words_and_at_most_a_few_pictures_are_asked_of_the_core() {
    let (mut v, h) = view(&[ANSWER]);
    let bad = Image { format: ImageFormat::Rgba, width: 10, height: 10, seq: 1, data: std::sync::Arc::new(vec![0; 7]) };
    h.borrow_mut().pictures.push(("https://example.org/chart.png".into(), PictureAnswer::Ready(bad)));
    draw(&mut v);
    assert!(images(&draw(&mut v)).is_empty(), "a picture whose bytes do not fit its size is never drawn");
    assert!(v.toasts().iter().any(|x| x.contains("chart") && x.contains("could not be shown")), "{:?}", v.toasts());
    let many: String = (0..9).map(|i| format!("![p{i}](https://example.org/{i}.png)\n")).collect();
    let (mut v, h) = view(&[many.as_str()]);
    draw(&mut v);
    draw(&mut v);
    let asked = h.borrow().picture_asks.iter().collect::<std::collections::BTreeSet<_>>().len();
    assert_eq!(asked, 4, "at most four pictures of the conversation are asked: {:?}", h.borrow().picture_asks);
}

#[test]
fn a_picture_stays_drawn_when_a_newer_answer_moves_the_older_one_to_another_slot() {
    let (mut v, h) = view(&[ANSWER, "Newer: [a link](https://example.org/x)"]);
    h.borrow_mut().pictures.push(("https://example.org/chart.png".into(), PictureAnswer::Ready(picture(120, 60))));
    draw(&mut v);
    assert_eq!(images(&draw(&mut v)).len(), 1);
    v.send("and now?");
    draw(&mut v);
    assert_eq!(images(&draw(&mut v)).len(), 1, "the first answer's picture is still there beside the newer answer");
}
