//! F-SDK-3903, second slice (2026-12-02, lane C): a plain `Canvas::icon` call in an app has the skin's icon weight too. The host tells the canvas
//! the skin's weight once a frame (`Canvas::set_icon_weight`), `icon` draws with it, and the canvases that wrap another pass it on. Written before the
//! code (TDD-RULE). To remove: delete this file and its `mod` line in lib.rs; in canvas.rs the two trait methods and the line in `icon`; the overrides
//! in list.rs, raster.rs, hitclip.rs, scrollarea.rs and the AlphaCanvas impl; the two lines in `Host::draw`.

use crate::app::{Flow, UiApp};
use crate::canvas::Canvas;
use crate::cx::UiCx;
use crate::desktop::{Arrangement, MemDock, MemWallpaper};
use crate::event::UiEvent;
use crate::geom::Rect;
use crate::host::Host;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::look::{Chrome, Look};

const INK: [u8; 4] = [250, 250, 250, 255];

fn max_stroke(d: &DisplayList) -> f32 {
    d.ops.iter().filter_map(|o| if let Op::Path { stroke: Some(s), .. } = o { Some(s.1) } else { None }).fold(0.0f32, f32::max)
}

fn plain_icon(c: &mut dyn Canvas) {
    c.icon("chat", Rect::new(0.0, 0.0, 100.0, 100.0), INK);
}

#[test]
fn a_plain_icon_uses_the_weight_the_canvas_was_told_and_one_is_the_usual_stroke() {
    let mut c = ListCanvas::new(200.0, 200.0);
    plain_icon(&mut c);
    assert!((max_stroke(&c.finish()) - 7.5).abs() < 0.01, "no weight told: the usual stroke");
    let mut c = ListCanvas::new(200.0, 200.0);
    c.set_icon_weight(0.5);
    plain_icon(&mut c);
    assert!((max_stroke(&c.finish()) - 3.75).abs() < 0.01);
    let mut c = ListCanvas::new(200.0, 200.0);
    c.set_icon_weight(2.0);
    c.set_icon_weight(1.0);
    plain_icon(&mut c);
    assert!((max_stroke(&c.finish()) - 7.5).abs() < 0.01, "told one again");
}

#[test]
fn a_weight_is_passed_through_a_layer_and_a_clip() {
    let mut c = ListCanvas::new(200.0, 200.0);
    c.set_icon_weight(2.0);
    c.layer(0.5, &mut |inner| plain_icon(inner));
    c.clipped(Rect::new(0.0, 0.0, 200.0, 200.0), &mut |inner| plain_icon(inner));
    let d = c.finish();
    let strokes: Vec<f32> = d.ops.iter().filter_map(|o| if let Op::Path { stroke: Some(s), .. } = o { Some(s.1) } else { None }).collect();
    assert!(!strokes.is_empty() && strokes.iter().all(|s| (*s - 15.0).abs() < 0.01), "{strokes:?}");
}

struct Icons;
impl UiApp for Icons {
    fn id(&self) -> &'static str {
        "icons"
    }
    fn title(&self) -> String {
        "Icons".into()
    }
    fn event(&mut self, _: &UiEvent, _: &mut UiCx) -> Flow {
        Flow::Stay
    }
    fn view(&mut self, c: &mut dyn Canvas, _: &UiCx) {
        plain_icon(c);
    }
}

fn stroke_in(look: Look) -> f32 {
    let mut h = Host::new(Icons, look, Arrangement::single(400, 300), Box::new(MemDock::knowing(&[])), Box::new(MemWallpaper::default()));
    let d = h.record();
    max_stroke(&d)
}

#[test]
fn the_host_gives_every_plain_icon_of_an_app_the_weight_of_its_skin() {
    let classic = stroke_in(Look::default());
    let mut f = Look::default();
    f.surface = crate::skin::Skin::surface(Chrome::Futuristic, &Look::default().surface);
    let light = stroke_in(f);
    assert!(classic > 0.0);
    assert!((light - classic * 0.75).abs() < 0.01, "the futuristic skin's weight is 0.75: {light} against {classic}");
}

#[test]
fn the_weight_is_given_back_to_one_when_the_frame_is_drawn() {
    let mut f = Look::default();
    f.surface = crate::skin::Skin::surface(Chrome::Futuristic, &Look::default().surface);
    let mut h = Host::new(Icons, f, Arrangement::single(400, 300), Box::new(MemDock::knowing(&[])), Box::new(MemWallpaper::default()));
    let mut c = ListCanvas::new(400.0, 300.0);
    h.draw(&mut c);
    plain_icon(&mut c);
    let d = c.finish();
    let strokes: Vec<f32> = d.ops.iter().filter_map(|o| if let Op::Path { stroke: Some(s), .. } = o { Some(s.1) } else { None }).collect();
    assert!(strokes.len() >= 2 && (strokes[strokes.len() - 1] - 7.5).abs() < 0.5, "an icon drawn after the host's frame has the usual stroke: {strokes:?}");
}
