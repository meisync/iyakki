//! A canvas for the content of a scroll area that registers a control only where the window shows enough of it to press (F-SDK-980). A control mostly
//! scrolled out of the window is reached by scrolling or the keys, and a region partly outside the window is cut to it, so the accessibility tree never lists
//! a hit outside the pane. Everything else is drawn through unchanged.
//!
//! ```ignore
//! scroll.draw(c, th, m, area, &mut |cc, view| {
//!     let mut hc = HitClip::over(cc, view, m.min_target());
//!     draw_content(&mut hc, view)
//! });
//! ```

use crate::canvas::{Canvas, Hit, Image, TextStyle};
use crate::geom::{Color, Rect};
use crate::path::Seg;
use crate::scrollarea::View;

/// The rounding of a float rectangle's edges: a control wholly in the window is never dropped for being a hair short.
const SLACK: f32 = 0.01;

pub struct HitClip<'a> {
    inner: &'a mut dyn Canvas,
    /// The window in content coordinates.
    window: Rect,
    min: f32,
    /// F-SDK-2493: keep a control that is partly in the window whole (not cut to the window); only one wholly outside it is dropped.
    whole: bool,
}

impl<'a> HitClip<'a> {
    /// Over the canvas a scroll area gave its closure, for the `view` it gave with it; a control shows when `min` of its height is in the window (all of
    /// it when it is lower than that).
    /// F-SDK-2493: keep a control that shows at all whole, and drop only one with no part in the window (a form's fields: a field half under the
    /// footer is still the field the keyboard is on). To remove: delete this method, the field `whole` and its use in `hit`, `clipped` and `layer`.
    pub fn whole(mut self) -> HitClip<'a> {
        self.whole = true;
        self
    }

    pub fn over(inner: &'a mut dyn Canvas, view: View, min: f32) -> HitClip<'a> {
        HitClip { inner, window: Rect::new(0.0, view.top, view.w, view.h), min, whole: false }
    }
}

impl Canvas for HitClip<'_> {
    fn size(&self) -> (f32, f32) {
        self.inner.size()
    }
    fn rect(&mut self, r: Rect, c: Color) {
        self.inner.rect(r, c);
    }
    fn rrect(&mut self, r: Rect, radius: f32, c: Color) {
        self.inner.rrect(r, radius, c);
    }
    fn outline(&mut self, r: Rect, radius: f32, width: f32, c: Color) {
        self.inner.outline(r, radius, width, c);
    }
    fn line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, width: f32, c: Color) {
        self.inner.line(x0, y0, x1, y1, width, c);
    }
    fn gradient(&mut self, r: Rect, top: Color, bottom: Color) {
        self.inner.gradient(r, top, bottom);
    }
    fn shadow(&mut self, r: Rect, radius: f32, spread: f32, c: Color) {
        self.inner.shadow(r, radius, spread, c);
    }
    fn text(&mut self, x: f32, y: f32, size: f32, c: Color, s: &str, style: TextStyle) -> f32 {
        self.inner.text(x, y, size, c, s, style)
    }
    fn measure(&mut self, size: f32, s: &str, style: TextStyle) -> f32 {
        self.inner.measure(size, s, style)
    }
    fn clipped(&mut self, r: Rect, f: &mut dyn FnMut(&mut dyn Canvas)) {
        let (window, min, whole) = (self.window, self.min, self.whole);
        self.inner.clipped(r, &mut |cc| f(&mut HitClip { inner: cc, window, min, whole }));
    }
    fn image(&mut self, r: Rect, img: &Image) {
        self.inner.image(r, img);
    }
    fn set_type(&mut self, o: crate::typeface::TextOpts) {
        self.inner.set_type(o);
    }
    fn type_opts(&self) -> crate::typeface::TextOpts {
        self.inner.type_opts()
    }
    fn set_icon_weight(&mut self, weight: f32) {
        self.inner.set_icon_weight(weight);
    }
    fn icon_weight(&self) -> f32 {
        self.inner.icon_weight()
    }
    fn blur(&mut self, r: Rect, radius: f32) {
        self.inner.blur(r, radius);
    }
    fn note_revealed(&mut self, r: Rect, dots: usize, size: f32, style: TextStyle, c: Color) {
        self.inner.note_revealed(r, dots, size, style, c);
    }
    fn path(&mut self, fill: Option<Color>, stroke: Option<(Color, f32)>, segs: &[Seg]) {
        self.inner.path(fill, stroke, segs);
    }
    fn layer(&mut self, alpha: f32, f: &mut dyn FnMut(&mut dyn Canvas)) {
        let (window, min, whole) = (self.window, self.min, self.whole);
        self.inner.layer(alpha, &mut |cc| f(&mut HitClip { inner: cc, window, min, whole }));
    }
    fn text_clusters(&mut self, x: f32, y: f32, size: f32, c: Color, s: &str, style: TextStyle, advances: &[f32]) -> f32 {
        self.inner.text_clusters(x, y, size, c, s, style, advances)
    }
    fn defer(&mut self, f: Box<dyn FnOnce(&mut dyn Canvas)>) {
        self.inner.defer(f);
    }
    fn finish_frame(&mut self) {
        self.inner.finish_frame();
    }
    fn hit(&mut self, r: Rect, hit: Hit) {
        if self.whole {
            if r.bottom() > self.window.y && r.y < self.window.bottom() {
                self.inner.hit(r, hit);
            }
            return;
        }
        let (top, bottom) = (r.y.max(self.window.y), r.bottom().min(self.window.bottom()));
        if bottom - top >= self.min.min(r.h) - SLACK {
            self.inner.hit(Rect::new(r.x, top, r.w, bottom - top), hit);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::Role;
    use crate::list::ListCanvas;

    #[test]
    fn a_control_shows_where_the_window_shows_enough_of_it_and_is_cut_to_the_window() {
        let mut l = ListCanvas::new(100.0, 100.0);
        let view = View { w: 100.0, top: 50.0, h: 100.0 };
        let mut hc = HitClip::over(&mut l, view, 20.0);
        hc.hit(Rect::new(0.0, 0.0, 50.0, 40.0), Hit::new(1, "above", Role::Button));
        hc.hit(Rect::new(0.0, 40.0, 50.0, 40.0), Hit::new(2, "edge", Role::Button));
        hc.hit(Rect::new(0.0, 100.0, 50.0, 40.0), Hit::new(3, "inside", Role::Button));
        hc.hit(Rect::new(0.0, 140.0, 50.0, 40.0), Hit::new(4, "mostly below", Role::Button));
        hc.hit(Rect::new(0.0, 60.0, 50.0, 10.0), Hit::new(5, "small and whole", Role::Button));
        let names: Vec<String> = l.finish().a11y().into_iter().map(|n| n.name).collect();
        assert_eq!(names, vec!["edge", "inside", "small and whole"], "{names:?}");
    }
}
