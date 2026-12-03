use crate::app::{Flow, UiApp};
use crate::canvas::{Canvas, Hit, Role, TextStyle};
use crate::cx::UiCx;
use crate::desktop::{Arrangement, MemDock, MemWallpaper};
use crate::event::{Gesture, Phase, Pointer, UiEvent, UiKey};
use crate::geom::Rect;
use crate::host::Host;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::look::Look;
use crate::scrollarea::*;
use crate::size::Metrics;

const ROWS: u32 = 40;

/// Forty rows, each one control tall, the first action 10: what a long page looks like to the area.
fn rows(c: &mut dyn Canvas, th: &iyakki_uikit::theme::Theme, m: &Metrics, v: View) -> f32 {
    let h = m.min_target();
    for i in 0..ROWS {
        let r = Rect::new(0.0, i as f32 * h, v.w, h);
        c.rect(r, th.card);
        c.text(r.x, r.y, m.font(14.0), th.text, &format!("Row {i}"), TextStyle::Regular);
        c.hit(r, Hit::new(10 + i, format!("Row {i}"), Role::ListItem));
    }
    ROWS as f32 * h
}

fn draw(s: &mut ScrollArea, w: f32, h: f32, touch: bool, scale: f32) -> DisplayList {
    let th = Look::default().theme;
    let m = Metrics::new(w, h, 1.0, scale, touch);
    let mut c = ListCanvas::new(w, h);
    s.draw(&mut c, &th, &m, Rect::new(0.0, 0.0, w, h), &mut |c, v| rows(c, &th, &m, v));
    c.finish()
}

/// An area that has been drawn twice, so it knows the content height and has made room for the bar.
fn ready(w: f32, h: f32) -> ScrollArea {
    let mut s = ScrollArea::new(900);
    draw(&mut s, w, h, false, 1.0);
    draw(&mut s, w, h, false, 1.0);
    s
}

fn hit_names(d: &DisplayList) -> Vec<String> {
    d.ops.iter().filter_map(|o| if let Op::Hit(_, h) = o { Some(h.name.clone()) } else { None }).collect()
}

fn ptr(phase: Phase, x: f32, y: f32) -> Pointer {
    Pointer { id: 0, x, y, phase, t_ms: 0 }
}

#[test]
fn the_content_is_moved_by_the_offset_and_cut_to_the_window() {
    let mut s = ready(400.0, 200.0);
    let first = draw(&mut s, 400.0, 200.0, false, 1.0);
    let y_of = |d: &DisplayList, name: &str| d.ops.iter().find_map(|o| if let Op::Text { y, text, .. } = o { (text == name).then_some(*y) } else { None }).unwrap();
    assert_eq!(y_of(&first, "Row 3"), 3.0 * 24.0);
    assert!(first.ops.iter().any(|o| matches!(o, Op::PushClip(r) if r.h == 200.0 && r.w < 400.0)), "the content is cut to the window, beside the bar");
    s.set_offset(120.0);
    let moved = draw(&mut s, 400.0, 200.0, false, 1.0);
    assert_eq!(y_of(&moved, "Row 3"), 3.0 * 24.0 - 120.0, "everything moved up by the offset");
}

#[test]
fn hit_regions_move_with_the_content_and_stop_at_the_window() {
    let mut s = ready(400.0, 200.0);
    s.set_offset(48.0); // two rows up
    let d = draw(&mut s, 400.0, 200.0, false, 1.0);
    assert_eq!(d.hit_test(10.0, 5.0).map(|h| h.action), Some(12), "row 2 is now at the top");
    assert_eq!(d.hit_test(10.0, 199.0).map(|h| h.action), Some(12 + 8), "the last row in the window");
    assert_eq!(d.hit_test(10.0, 200.5).map(|h| h.action), None, "nothing under the window answers");
}

#[test]
fn a_row_half_out_of_the_window_cannot_be_pressed_outside_it() {
    let mut s = ready(400.0, 100.0);
    s.set_offset(12.0);
    let d = draw(&mut s, 400.0, 100.0, false, 1.0);
    // the row that starts at 96 - 12 = 84 reaches to 108: the part below the window (y 100 and more) is not a control
    assert!(d.hit_test(10.0, 90.0).is_some());
    assert!(d.hit_test(10.0, 104.0).is_none());
}

#[test]
fn a_short_page_has_no_bar_and_uses_the_whole_width() {
    let mut s = ScrollArea::new(900);
    let th = Look::default().theme;
    let m = Metrics::new(400.0, 800.0, 1.0, 1.0, false);
    let mut width = 0.0;
    for _ in 0..2 {
        let mut c = ListCanvas::new(400.0, 800.0);
        s.draw(&mut c, &th, &m, Rect::new(0.0, 0.0, 400.0, 800.0), &mut |_, v| {
            width = v.w;
            100.0
        });
        assert!(!hit_names(&c.finish()).contains(&"Scroll bar".to_string()));
    }
    assert_eq!(width, 400.0);
    assert!(!s.overflows());
    assert!(!s.wheel(3), "nothing to scroll: a parent may take the wheel");
    assert!(!s.key(UiKey::Down));
}

#[test]
fn a_long_page_has_a_named_bar_that_says_where_it_is() {
    let mut s = ready(400.0, 200.0);
    let d = draw(&mut s, 400.0, 200.0, false, 1.0);
    let bar = d.ops.iter().find_map(|o| if let Op::Hit(r, h) = o { (h.name == "Scroll bar").then(|| (*r, h.clone())) } else { None }).expect("a bar");
    assert_eq!(bar.1.role, Role::Button);
    assert_eq!(bar.1.value, "0 percent");
    assert_eq!(bar.0.right(), 400.0, "at the right edge");
    s.to_end();
    let d = draw(&mut s, 400.0, 200.0, false, 1.0);
    let v = d.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { (h.name == "Scroll bar").then(|| h.value.clone()) } else { None }).unwrap();
    assert_eq!(v, "100 percent");
}

#[test]
fn the_wheel_scrolls_by_one_control_a_notch_and_stops_at_both_ends() {
    let mut s = ready(400.0, 200.0);
    assert!(!s.wheel(1), "already at the top: older content does not exist");
    assert!(s.wheel(-2));
    assert_eq!(s.offset(), 48.0, "two notches down = two controls");
    assert!(s.wheel(1));
    assert_eq!(s.offset(), 24.0);
    assert!(s.wheel(-1000));
    assert_eq!(s.offset(), s.max_offset());
    assert_eq!(s.max_offset(), ROWS as f32 * 24.0 - 200.0);
    assert!(!s.wheel(-1), "at the end the wheel is the parent's");
}

#[test]
fn up_and_down_move_a_line_and_are_the_apps_at_the_ends() {
    let mut s = ready(400.0, 200.0);
    assert!(!s.key(UiKey::Up));
    assert!(s.key(UiKey::Down));
    assert_eq!(s.offset(), 24.0);
    assert!(s.key(UiKey::Up));
    assert_eq!(s.offset(), 0.0);
    assert!(!s.key(UiKey::Enter), "other keys are not the area's");
    s.to_end();
    assert!(!s.key(UiKey::Down));
}

#[test]
fn dragging_the_thumb_moves_the_content_in_proportion() {
    let mut s = ready(400.0, 200.0);
    draw(&mut s, 400.0, 200.0, false, 1.0);
    // the thumb sits at the top of the bar; take it near its top edge
    assert!(s.pointer(&ptr(Phase::Down, 395.0, 5.0)));
    assert!(s.pointer(&ptr(Phase::Move, 395.0, 195.0)), "dragged to the bottom of the track");
    assert_eq!(s.offset(), s.max_offset());
    assert!(s.pointer(&ptr(Phase::Move, 395.0, 0.0)));
    assert_eq!(s.offset(), 0.0, "and back to the top");
    assert!(s.pointer(&ptr(Phase::Up, 395.0, 0.0)));
    assert!(!s.pointer(&ptr(Phase::Move, 395.0, 100.0)), "released: a move is nothing");
}

#[test]
fn pressing_the_track_away_from_the_thumb_pages_towards_the_press() {
    let mut s = ready(400.0, 200.0);
    assert!(s.pointer(&ptr(Phase::Down, 395.0, 190.0)));
    assert_eq!(s.offset(), 180.0, "nine tenths of the window");
    assert!(!s.pointer(&ptr(Phase::Up, 395.0, 190.0)), "a page press holds nothing");
    assert!(s.pointer(&ptr(Phase::Down, 395.0, 2.0)));
    assert_eq!(s.offset(), 0.0, "a press above the thumb pages back");
    assert!(!s.pointer(&ptr(Phase::Down, 100.0, 100.0)), "a press in the content is the content's");
}

#[test]
fn a_tap_that_follows_a_press_on_the_bar_is_named_and_used() {
    let mut s = ready(400.0, 200.0);
    assert!(s.owns(900));
    assert!(!s.owns(901));
    assert!(s.action(900));
    assert!(!s.action(12));
}

#[test]
fn follow_focus_shows_the_least_that_makes_a_row_visible() {
    let mut s = ready(400.0, 200.0);
    assert!(!s.ensure_visible(48.0, 24.0), "already in the window");
    assert_eq!(s.offset(), 0.0);
    assert!(s.ensure_visible(480.0, 24.0), "below the window");
    assert_eq!(s.offset(), 480.0 + 24.0 - 200.0, "the row's bottom is the window's bottom");
    assert!(s.ensure_visible(100.0, 24.0), "above the window");
    assert_eq!(s.offset(), 100.0, "the row's top is the window's top");
    assert!(s.ensure_visible(300.0, 900.0), "taller than the window");
    assert_eq!(s.offset(), 300.0, "its top is shown");
    assert!(s.ensure_visible(10_000.0, 24.0));
    assert_eq!(s.offset(), s.max_offset(), "never past the end");
}

#[test]
fn shorter_content_pulls_the_offset_back() {
    let mut s = ready(400.0, 200.0);
    s.to_end();
    s.set_content_height(300.0);
    assert_eq!(s.offset(), 100.0);
    s.set_content_height(50.0);
    assert_eq!(s.offset(), 0.0);
    assert!(!s.overflows());
    s.set_offset(f32::NAN);
    assert_eq!(s.offset(), 0.0, "never not-a-number");
}

#[test]
fn a_content_height_given_early_makes_room_for_the_bar_on_the_first_frame() {
    let mut s = ScrollArea::new(900);
    s.set_content_height(0.0);
    let th = Look::default().theme;
    let m = Metrics::new(400.0, 200.0, 1.0, 1.0, false);
    let mut c = ListCanvas::new(400.0, 200.0);
    let mut w = 0.0;
    // the page knows it is long: the area has been told after a first layout pass
    s.draw(&mut c, &th, &m, Rect::new(0.0, 0.0, 400.0, 200.0), &mut |c, v| {
        w = v.w;
        rows(c, &th, &m, v)
    });
    assert_eq!(w, 400.0, "first frame, no bar yet");
    let mut s2 = ScrollArea::new(900);
    s2.draw(&mut ListCanvas::new(400.0, 200.0), &th, &m, Rect::new(0.0, 0.0, 400.0, 200.0), &mut |_, _| 0.0);
    s2.set_content_height(960.0);
    let mut c = ListCanvas::new(400.0, 200.0);
    s2.draw(&mut c, &th, &m, Rect::new(0.0, 0.0, 400.0, 200.0), &mut |c, v| {
        w = v.w;
        rows(c, &th, &m, v)
    });
    assert_eq!(w, 400.0 - 24.0, "told early: the bar has room at once");
}

/// A small app: the area over forty rows, events handed to it first.
struct Page {
    area: ScrollArea,
    pressed: Vec<u32>,
    left: Flow,
}

impl UiApp for Page {
    fn id(&self) -> &'static str {
        "page"
    }
    fn title(&self) -> String {
        "Page".into()
    }
    fn event(&mut self, ev: &UiEvent, _: &mut UiCx) -> Flow {
        if self.area.event(ev) {
            return Flow::Stay;
        }
        if let UiEvent::Action(a) = ev {
            self.pressed.push(*a);
        }
        self.left
    }
    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let (th, m) = (cx.colors().clone(), cx.metrics());
        self.area.draw(c, &th, &m, Rect::new(0.0, 0.0, w, h), &mut |c, v| rows(c, &th, &m, v));
    }
}

fn page(w: u32, h: u32) -> Host<Page> {
    let mut host = Host::new(Page { area: ScrollArea::new(900), pressed: vec![], left: Flow::Stay }, Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[])), Box::new(MemWallpaper::default()));
    host.record();
    host.record();
    host
}

#[test]
fn through_the_host_a_tap_after_scrolling_presses_the_row_under_the_finger() {
    let mut host = page(400, 200);
    host.event(&UiEvent::Wheel(-3));
    host.record();
    assert_eq!(host.app.area.offset(), 72.0);
    host.mouse(10.0, 10.0, Phase::Down, 0);
    host.mouse(10.0, 10.0, Phase::Up, 50);
    assert_eq!(host.app.pressed, vec![10 + 3], "row 3 was at the top");
}

#[test]
fn a_finger_dragging_the_content_scrolls_it_and_makes_no_press() {
    let mut host = page(400, 200);
    host.touch = true;
    host.record();
    host.record();
    let max = host.app.area.max_offset();
    host.pointer(Pointer { id: 1, x: 100.0, y: 150.0, phase: Phase::Down, t_ms: 0 });
    host.pointer(Pointer { id: 1, x: 100.0, y: 100.0, phase: Phase::Move, t_ms: 20 });
    host.pointer(Pointer { id: 1, x: 100.0, y: 60.0, phase: Phase::Move, t_ms: 40 });
    assert_eq!(host.app.area.offset(), 90.0, "pulled up by 90: the later content shows");
    host.pointer(Pointer { id: 1, x: 100.0, y: 60.0, phase: Phase::Up, t_ms: 60 });
    assert_eq!(host.app.area.offset(), 90.0);
    assert!(host.app.pressed.is_empty(), "a drag is not a tap");
    // pulled far past the end: clamped
    host.pointer(Pointer { id: 1, x: 100.0, y: 190.0, phase: Phase::Down, t_ms: 100 });
    host.pointer(Pointer { id: 1, x: 100.0, y: 20.0, phase: Phase::Move, t_ms: 120 });
    host.pointer(Pointer { id: 1, x: 100.0, y: -2000.0, phase: Phase::Move, t_ms: 140 });
    assert!(host.app.area.offset() <= max);
}

#[test]
fn a_drag_that_starts_on_the_bar_does_not_also_pull_the_content() {
    let mut s = ready(400.0, 200.0);
    assert!(!s.gesture(&Gesture::DragStart { x: 395.0, y: 100.0 }));
    assert!(!s.gesture(&Gesture::Drag { dx: 0.0, dy: -50.0 }));
    assert_eq!(s.offset(), 0.0);
    let mut fixed = ScrollArea::new(900).without_drag();
    draw(&mut fixed, 400.0, 200.0, false, 1.0);
    draw(&mut fixed, 400.0, 200.0, false, 1.0);
    assert!(!fixed.gesture(&Gesture::DragStart { x: 50.0, y: 100.0 }), "an area that leaves drags to its content");
    assert!(fixed.wheel(-1), "but the wheel works");
}

#[test]
fn the_pointer_does_nothing_when_there_is_no_bar() {
    let mut s = ScrollArea::new(900);
    assert!(!s.pointer(&ptr(Phase::Down, 5.0, 5.0)));
    assert!(!s.event(&UiEvent::Tick));
}

#[test]
fn at_every_size_the_bar_is_named_big_enough_and_inside_the_window_and_nothing_leaves_it() {
    for (w, h, touch, scale) in [(360.0, 740.0, true, 1.0), (800.0, 480.0, false, 1.0), (1280.0, 720.0, false, 1.0), (360.0, 740.0, true, 3.0), (1280.0, 720.0, false, 3.0)] {
        let mut s = ScrollArea::new(900);
        let area = Rect::new(8.0, 16.0, w - 16.0, h - 32.0);
        let th = Look::default().theme;
        let m = Metrics::new(w, h, 1.0, scale, touch);
        let mut d = None;
        for _ in 0..2 {
            let mut c = ListCanvas::new(w, h);
            s.draw(&mut c, &th, &m, area, &mut |c, v| rows(c, &th, &m, v));
            d = Some(c.finish());
        }
        let d = d.unwrap();
        let mut bars = 0;
        let mut clips: Vec<Rect> = vec![];
        for o in &d.ops {
            match o {
                Op::PushClip(r) => clips.push(*r),
                Op::PopClip => {
                    clips.pop();
                }
                Op::Hit(r, hit) => {
                    assert!(!hit.name.is_empty(), "every control has a name at {w}x{h}");
                    let clip = clips.last().copied().unwrap_or(area);
                    assert!(clip.x >= area.x - 0.5 && clip.right() <= area.right() + 0.5 && clip.bottom() <= area.bottom() + 0.5, "the content window is inside the area at {w}x{h}");
                    if hit.name == "Scroll bar" {
                        bars += 1;
                        assert!(r.w >= m.min_target() - 0.5 && r.h >= m.min_target(), "bar {r:?} too small at {w}x{h}");
                        assert!(r.x >= area.x && r.right() <= area.right() + 0.5 && r.y >= area.y && r.bottom() <= area.bottom() + 0.5);
                        assert!(clips.is_empty(), "the bar is not cut by the content window");
                    }
                }
                _ => {}
            }
        }
        assert_eq!(bars, 1, "one bar at {w}x{h}");
        // no row can be pressed outside the area
        assert!(d.hit_test(area.x + 5.0, area.bottom() + 1.0).is_none());
        assert!(d.hit_test(area.x - 1.0, area.y + 5.0).is_none());
    }
}

#[test]
fn the_offset_canvas_moves_paths_lines_gradients_layers_and_nested_clips_too() {
    use crate::path::Seg;
    let mut list = ListCanvas::new(100.0, 100.0);
    {
        let mut oc = OffsetCanvas { inner: &mut list, dx: 10.0, dy: -20.0, w: 80.0, h: 60.0 };
        assert_eq!(oc.size(), (80.0, 60.0));
        oc.line(0.0, 0.0, 5.0, 5.0, 1.0, [1, 1, 1, 255]);
        oc.gradient(Rect::new(1.0, 2.0, 3.0, 4.0), [0, 0, 0, 255], [1, 1, 1, 255]);
        oc.path(Some([1, 2, 3, 255]), None, &[Seg::Move(0.0, 0.0), Seg::Line(4.0, 0.0), Seg::Close]);
        oc.layer(0.5, &mut |c| c.hit(Rect::new(0.0, 0.0, 2.0, 2.0), Hit::new(1, "In layer", Role::Button)));
        oc.clipped(Rect::new(0.0, 30.0, 10.0, 10.0), &mut |c| c.rect(Rect::new(0.0, 30.0, 4.0, 4.0), [9, 9, 9, 255]));
    }
    let d = list.finish();
    assert!(d.ops.contains(&Op::Line([10.0, -20.0, 15.0, -15.0], 1.0, [1, 1, 1, 255])));
    assert!(d.ops.contains(&Op::Gradient(Rect::new(11.0, -18.0, 3.0, 4.0), [0, 0, 0, 255], [1, 1, 1, 255])));
    assert!(d.ops.iter().any(|o| matches!(o, Op::Path { segs, .. } if segs[1] == Seg::Line(14.0, -20.0))));
    assert!(d.ops.iter().any(|o| matches!(o, Op::Hit(r, _) if *r == Rect::new(10.0, -20.0, 2.0, 2.0))));
    assert!(d.ops.contains(&Op::PushClip(Rect::new(10.0, 10.0, 10.0, 10.0))));
    assert!(d.ops.contains(&Op::Rect(Rect::new(10.0, 10.0, 4.0, 4.0), [9, 9, 9, 255])), "inside a nested clip the offset still applies");
}

#[test]
fn nothing_changes_for_content_drawn_without_the_area() {
    // the older widgets draw straight on the canvas: the same calls give the same ops with or without this module in the crate
    let mut plain = ListCanvas::new(50.0, 50.0);
    plain.rect(Rect::new(1.0, 2.0, 3.0, 4.0), [1, 2, 3, 255]);
    let mut through = ListCanvas::new(50.0, 50.0);
    OffsetCanvas { inner: &mut through, dx: 0.0, dy: 0.0, w: 50.0, h: 50.0 }.rect(Rect::new(1.0, 2.0, 3.0, 4.0), [1, 2, 3, 255]);
    assert_eq!(plain.finish().ops, through.finish().ops);
}

/// Pictures of the area at five sizes, written only when IYAKKI_PICS_DIR names a folder that exists (the review pictures); otherwise it only draws.
#[test]
fn the_area_draws_on_the_pixel_canvas_at_five_sizes_and_writes_pictures_when_asked() {
    use crate::raster::RasterCanvas;
    use iyakki_uikit::gfx::Gfx;
    use iyakki_uikit::ui::R;
    let dir = std::env::var("IYAKKI_PICS_DIR").ok();
    for (name, w, h, touch, scale) in [("phone", 360u32, 740u32, true, 1.0f32), ("small", 800, 480, false, 1.0), ("desktop", 1280, 720, false, 1.0), ("phone-text3x", 360, 740, true, 3.0), ("desktop-text3x", 1280, 720, false, 3.0)] {
        let th = Look::default().theme;
        let m = Metrics::new(w as f32, h as f32, 1.0, scale, touch);
        let mut s = ScrollArea::new(900);
        let area = Rect::new(m.gutter(), m.gutter(), w as f32 - 2.0 * m.gutter(), h as f32 - 2.0 * m.gutter());
        let mut g = Gfx::new(w, h);
        for frame in 0..3 {
            if frame == 2 {
                s.set_offset(m.min_target() * 7.0);
            }
            let mut c = RasterCanvas::new(&mut g, R { x: 0.0, y: 0.0, w: w as f32, h: h as f32 }, 1.0);
            c.rect(Rect::new(0.0, 0.0, w as f32, h as f32), th.bg_top);
            s.draw(&mut c, &th, &m, area, &mut |c, v| {
                let rh = m.min_target();
                for i in 0..ROWS {
                    crate::widgets::row(c, &th, &m, Rect::new(0.0, i as f32 * (rh + 2.0), v.w, rh), &format!("Row {i}"), i == 9, 10 + i);
                }
                ROWS as f32 * (rh + 2.0)
            });
        }
        assert!(s.overflows() && s.offset() > 0.0, "{name}");
        if let Some(d) = &dir {
            g.save_png(&std::path::Path::new(d).join(format!("scroll-area-{name}.png"))).unwrap();
        }
    }
}
