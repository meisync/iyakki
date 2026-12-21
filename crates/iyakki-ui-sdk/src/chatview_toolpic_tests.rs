//! Lane lvfix2 (2026-12-17, KI-32003, written before the code): a finished tool whose result holds `IMAGE: <path>` (`show_svg`, `show_image`, a generated or captured
//! picture) is drawn under its tool line: the view asks the core for the picture by that path through the port (never reads a file itself). On the Lenovo (pack 1216e) only the
//! text line was there. To remove: delete this file and its `mod` line in lib.rs; in chatview.rs the `tool_pictures` function and its use in `draw`.
use crate::assistant::*;
use crate::canvas::{Image, ImageFormat};
use crate::chatview::*;
use crate::geom::Rect;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::look::Look;
use crate::size::Metrics;

type Handle = std::rc::Rc<std::cell::RefCell<ScriptedAssistant>>;

const SVG_PATH: &str = "/var/lib/iyakki/work/admin/chat-1797507032-1/drawing-20261217-033121.svg";
const SVG_RESULT: &str = "Showing \"Mira and the Moonseed \u{2014} story illustrations\" in the chat (saved as /var/lib/iyakki/work/admin/chat-1797507032-1/drawing-20261217-033121.svg, 3 KB)\nIMAGE: /var/lib/iyakki/work/admin/chat-1797507032-1/drawing-20261217-033121.svg";

fn picture(w: u32, h: u32) -> Image {
    Image { format: ImageFormat::Rgba, width: w, height: h, seq: 1, data: std::sync::Arc::new(vec![200; (w * h * 4) as usize]) }
}

fn view_with(results: &[(&str, &str, ToolState)]) -> (ChatView, Handle) {
    let (port, h) = SharedAssistant::new(vec![]);
    let mut v = ChatView::new(Box::new(port), SessionConfig { conversation: "main".into(), title: "Chat".into(), ..Default::default() }, 500);
    v.entries.push(Entry::User("draw it".into()));
    for (i, (tool, text, state)) in results.iter().enumerate() {
        v.entries.push(Entry::Tool { call: format!("c{i}"), tool: (*tool).into(), state: *state, text: (*text).into() });
    }
    v.entries.push(Entry::Assistant("It is in the chat.".into()));
    (v, h)
}

fn draw(v: &mut ChatView) -> DisplayList {
    let th = Look::default().theme;
    let m = Metrics::new(800.0, 700.0, 1.0, 1.0, false);
    let mut c = ListCanvas::new(800.0, 700.0);
    v.draw(&mut c, &th, &m, Rect::new(0.0, 0.0, 800.0, 700.0));
    c.finish()
}

fn images(l: &DisplayList) -> Vec<Rect> {
    l.ops.iter().filter_map(|o| if let Op::Image(r, _) = o { Some(*r) } else { None }).collect()
}

#[test]
fn a_finished_tool_with_an_image_line_is_drawn_as_a_picture_under_its_tool_line_asked_of_the_core_by_its_path() {
    let (mut v, h) = view_with(&[("show_svg", SVG_RESULT, ToolState::Done)]);
    h.borrow_mut().pictures.push((SVG_PATH.into(), PictureAnswer::Pending));
    assert!(images(&draw(&mut v)).is_empty(), "nothing is drawn while the core prepares it");
    assert!(!h.borrow().picture_asks.is_empty() && h.borrow().picture_asks.iter().all(|u| u == SVG_PATH), "{:?}", h.borrow().picture_asks);
    h.borrow_mut().pictures[0].1 = PictureAnswer::Ready(picture(120, 60));
    let l = draw(&mut v);
    let r = images(&l);
    assert_eq!(r.len(), 1, "{r:?}");
    assert!((r[0].w - 120.0).abs() < 0.5 && (r[0].h - 60.0).abs() < 0.5, "{:?}", r[0]);
    // it sits under the tool line and above the closing answer
    let ty = l.ops.iter().find_map(|o| if let Op::Text { y, text, .. } = o { text.contains("Tool show_svg").then_some(*y) } else { None }).expect("the tool line");
    let ay = l.ops.iter().find_map(|o| if let Op::Text { y, text, .. } = o { text.contains("It is in the chat").then_some(*y) } else { None }).expect("the answer");
    assert!(r[0].y > ty && r[0].y + r[0].h <= ay + 1.0, "tool {ty}, picture {:?}, answer {ay}", r[0]);
    let asked = h.borrow().picture_asks.len();
    draw(&mut v);
    assert_eq!(h.borrow().picture_asks.len(), asked, "a picture that arrived is not asked for again");
    // the transcript, Copy and File keep the whole text of the tool
    assert!(v.transcript().iter().any(|t| t.contains("IMAGE: /var/lib/iyakki/work/admin/chat-1797507032-1/drawing-20261217-033121.svg")));
}

#[test]
fn a_path_with_spaces_and_brackets_is_asked_exactly_as_written_and_every_image_line_of_a_result_is_drawn() {
    let odd = "/var/lib/iyakki/work/admin/chat-1/my picture (1).png";
    let two = format!("Saved two.\nIMAGE: {odd}\nIMAGE: {SVG_PATH}");
    let (mut v, h) = view_with(&[("camera_photo", &two, ToolState::Done)]);
    h.borrow_mut().pictures.push((odd.into(), PictureAnswer::Ready(picture(40, 30))));
    h.borrow_mut().pictures.push((SVG_PATH.into(), PictureAnswer::Ready(picture(50, 20))));
    let r = images(&draw(&mut v));
    assert_eq!(r.len(), 2, "{r:?} asked {:?}", h.borrow().picture_asks);
    assert!(h.borrow().picture_asks.iter().any(|u| u == odd), "{:?}", h.borrow().picture_asks);
}

#[test]
fn a_picture_the_core_will_not_give_is_said_once_and_a_tool_without_an_image_line_or_one_that_failed_asks_nothing() {
    let (mut v, h) = view_with(&[("show_svg", SVG_RESULT, ToolState::Done)]);
    h.borrow_mut().pictures.push((SVG_PATH.into(), PictureAnswer::Failed("You may not read that folder.".into())));
    draw(&mut v);
    draw(&mut v);
    let t = v.toasts();
    assert_eq!(t.iter().filter(|x| x.contains("You may not read that folder.")).count(), 1, "{t:?}");
    assert!(images(&draw(&mut v)).is_empty());
    let (mut v, h) = view_with(&[("list_files", "a.txt\nb.txt", ToolState::Done), ("show_svg", SVG_RESULT, ToolState::Failed), ("show_svg", SVG_RESULT, ToolState::Asked)]);
    draw(&mut v);
    assert!(h.borrow().picture_asks.is_empty(), "{:?}", h.borrow().picture_asks);
}

#[test]
fn an_image_line_that_is_not_an_absolute_path_is_never_asked_for() {
    let (mut v, h) = view_with(&[("x", "no\nIMAGE: ../../etc/passwd\nIMAGE: relative.png\nIMAGE: https://example.org/a.png\nIMAGE: ", ToolState::Done)]);
    draw(&mut v);
    assert!(h.borrow().picture_asks.is_empty(), "{:?}", h.borrow().picture_asks);
}
