//! The pixel canvas: `Canvas` over the toolkit's `Gfx` (the device screen, the desktop window, the emulator's PNG). Logical units are
//! multiplied by `scale` on the way in, so an app lays out in logical units and the screen's size factor is only applied here.
//! A clickable region becomes a `Gfx` hit with `Event::Row(action)`: the adapter turns that event back into `UiEvent::Action`.

use iyakki_uikit::gfx::{Face, Gfx};
use iyakki_uikit::ui::{Event, R};

use crate::canvas::{Canvas, Hit, Image, ImageFormat, TextStyle};
use crate::geom::{Color, Rect};
use crate::list::tracking_extra;
use crate::path::Seg;
use crate::typeface::TextOpts;

pub struct RasterCanvas<'a> {
    g: &'a mut Gfx,
    /// Where the app's (0, 0) is on the screen, in pixels.
    ox: f32,
    oy: f32,
    w: f32,
    h: f32,
    scale: f32,
    opts: TextOpts,
    /// The skin's icon weight a plain `icon` draws with (set by the host; 1 is the usual stroke).
    icon_weight: f32,
    /// Every hit region is also a hover probe: the shell redraws when the pointer crosses its edge (for an app that draws a hover).
    probe: bool,
    /// A region with the role `Image` is a raw pointer surface: the shell gives its presses with their place (`Event::AreaAt`) to an app that wants the pointer.
    pointer_surface: bool,
    /// The scroll bar's region (named `Scroll bar`) reports where it was pressed, as an `Event::Area` (KI-26001): the shell's click is a bare row without a place, so a
    /// press below the thumb or on it could not be told apart; the host (`SdkAppTile`) turns the `AreaAt` into the pointer the scroll area reads.
    bar_surface: bool,
    /// The hit regions and clips of this frame, in the app's units, kept for the host (so it knows what is under the pointer); only when probing.
    rec: Option<std::rc::Rc<std::cell::RefCell<Vec<crate::list::Op>>>>,
    /// Drawn on the whole surface after the frame (see [`Canvas::defer`]); shared with the clipped canvases made from this one.
    deferred: Overlays,
    /// The canvas the app was given (not one made for a clip): it draws the overlays when it is finished or dropped.
    root: bool,
    /// An app draws with the finished colours of its Look (a flavour such as Material gold included): the toolkit's palette mapping, which turns colours
    /// written in the Dark palette into the theme's, must not run a second time on them (it painted a pale gold card in the deep ink of its hue).
    _raw: iyakki_uikit::theme::RawScope,
}

type Overlays = std::rc::Rc<std::cell::RefCell<Vec<Box<dyn FnOnce(&mut dyn Canvas)>>>>;

impl<'a> RasterCanvas<'a> {
    /// Draw the overlays (modal dialogs) that were asked for from inside a clip over the whole surface, outside every clip. The host does it when the
    /// frame is finished ([`Canvas::finish_frame`]); [`RasterCanvas::take_hits`] does it too.
    pub fn flush_overlays(&mut self) {
        if !self.root {
            return;
        }
        let list: Vec<_> = self.deferred.borrow_mut().drain(..).collect();
        for f in list {
            f(self);
        }
    }

    /// Draw into `area` (pixels) of `g` with `scale` pixels per logical unit.
    pub fn new(g: &'a mut Gfx, area: R, scale: f32) -> RasterCanvas<'a> {
        let scale = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
        RasterCanvas { g, ox: area.x, oy: area.y, w: area.w / scale, h: area.h / scale, scale, opts: TextOpts::default(), icon_weight: 1.0, probe: false, pointer_surface: false, bar_surface: false, rec: None, deferred: Default::default(), root: true, _raw: iyakki_uikit::theme::raw_scope() }
    }

    /// Regions with the role `Image` report where they were pressed (`UiApp::wants_pointer`): the press is an `Event::Area`, not a row.
    pub fn with_pointer_surface(mut self, on: bool) -> RasterCanvas<'a> {
        self.pointer_surface = on;
        self
    }

    /// Register every clickable region as a hover probe too, so the shell draws again when the pointer enters or leaves one (F-SDK-341).
    pub fn with_hover_probes(mut self, on: bool) -> RasterCanvas<'a> {
        self.probe = on;
        self.rec = on.then(Default::default);
        self
    }

    /// KI-9700: keep the hit regions of the frame for the host WITHOUT making them hover probes (no extra redraws when the pointer crosses an edge): the
    /// keyboard walk finds the controls to put its ring on from them, so an app that walks needs them even when it draws no hover.
    pub fn with_hit_record(mut self, on: bool) -> RasterCanvas<'a> {
        if on && self.rec.is_none() {
            self.rec = Some(Default::default());
        }
        self
    }

    /// The scroll bar's region reports where it was pressed (`Event::Area`, the shell makes `AreaAt` of it): for the host that turns the press into the pointer (KI-26001).
    pub fn with_bar_surface(mut self, on: bool) -> RasterCanvas<'a> {
        self.bar_surface = on;
        self
    }

    /// The hit regions of the frame drawn so far, as a list holding only them and their clips (what the host keeps to find what is under the pointer).
    /// Empty unless [`RasterCanvas::with_hover_probes`] or [`RasterCanvas::with_hit_record`] was asked for.
    pub fn take_hits(&mut self) -> crate::list::DisplayList {
        self.flush_overlays();
        let ops = self.rec.as_ref().map(|r| r.borrow_mut().drain(..).collect()).unwrap_or_default();
        crate::list::DisplayList { width: self.w, height: self.h, ops }
    }

    fn px(&self, r: Rect) -> (f32, f32, f32, f32) {
        (self.ox + r.x * self.scale, self.oy + r.y * self.scale, r.w * self.scale, r.h * self.scale)
    }

    fn face(s: TextStyle) -> Face {
        match s {
            TextStyle::Regular | TextStyle::Italic => Face::Sans,
            TextStyle::Bold => Face::Bold,
            TextStyle::Mono => Face::Mono,
        }
    }
}

impl Canvas for RasterCanvas<'_> {
    fn size(&self) -> (f32, f32) {
        (self.w, self.h)
    }
    fn rect(&mut self, r: Rect, c: Color) {
        let (x, y, w, h) = self.px(r);
        self.g.rect(x, y, w, h, c);
    }
    fn rrect(&mut self, r: Rect, radius: f32, c: Color) {
        let (x, y, w, h) = self.px(r);
        self.g.rrect(x, y, w, h, radius * self.scale, c);
    }
    fn outline(&mut self, r: Rect, radius: f32, width: f32, c: Color) {
        let (x, y, w, h) = self.px(r);
        self.g.rrect_outline(x, y, w, h, radius * self.scale, width * self.scale, c);
    }
    fn line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, width: f32, c: Color) {
        let s = self.scale;
        self.g.line(self.ox + x0 * s, self.oy + y0 * s, self.ox + x1 * s, self.oy + y1 * s, width * s, c);
    }
    fn gradient(&mut self, r: Rect, top: Color, bottom: Color) {
        let (x, y, w, h) = self.px(r);
        self.g.gradient_rect(x, y, w, h, (x, y), (x, y + h), &[(0.0, top), (1.0, bottom)]);
    }
    fn shadow(&mut self, r: Rect, radius: f32, spread: f32, c: Color) {
        let (x, y, w, h) = self.px(r);
        self.g.rrect_glow(x, y, w, h, radius * self.scale, spread * self.scale, c);
    }
    fn text(&mut self, x: f32, y: f32, size: f32, c: Color, s: &str, style: TextStyle) -> f32 {
        let k = self.scale;
        let face = Self::face(style);
        // no italic face in the fonts: the regular one, leaning (the advance is the upright one)
        let lean = style == TextStyle::Italic;
        if self.opts.tracking > 0.0 && !iyakki_uikit::shaping::needs_shaping(s) {
            // letter spacing: one letter at a time, each followed by the extra space (connected scripts are drawn whole)
            let mut pen = 0.0f32;
            let mut buf = [0u8; 4];
            for ch in s.chars() {
                let one = ch.encode_utf8(&mut buf);
                let (px, py) = (self.ox + x * k + pen, self.oy + y * k);
                pen += if lean { self.g.text_slanted(px, py, size * k, c, one, face) } else { self.g.text(px, py, size * k, c, one, face) } + self.opts.tracking * size * k;
            }
            return pen / k;
        }
        if lean {
            return self.g.text_slanted(self.ox + x * k, self.oy + y * k, size * k, c, s, face) / k;
        }
        self.g.text(self.ox + x * k, self.oy + y * k, size * k, c, s, face) / k
    }
    fn measure(&mut self, size: f32, s: &str, style: TextStyle) -> f32 {
        let extra = if iyakki_uikit::shaping::needs_shaping(s) { 0.0 } else { tracking_extra(self.opts.tracking, size, s) };
        self.g.text_width(size * self.scale, s, Self::face(style)) / self.scale + extra
    }
    fn set_type(&mut self, o: TextOpts) {
        self.opts = o.clamped();
    }
    fn type_opts(&self) -> TextOpts {
        self.opts
    }
    fn set_icon_weight(&mut self, weight: f32) {
        self.icon_weight = if weight.is_finite() { weight } else { 1.0 };
    }
    fn icon_weight(&self) -> f32 {
        self.icon_weight
    }
    fn note_revealed(&mut self, r: Rect, dots: usize, size: f32, style: TextStyle, c: Color) {
        let (x, y, w, h) = self.px(r);
        self.g.note_revealed(R::new(x, y, w, h), dots, size * self.scale, Self::face(style), c);
    }
    fn blur(&mut self, r: Rect, radius: f32) {
        // Blur the pixels inside `r` (a box blur, twice), so what a glass surface lies on is frosted.
        let (x, y, w, h) = self.px(r);
        let (pw, ph) = (self.g.width() as i32, self.g.height() as i32);
        let (x0, y0, x1, y1) = ((x.floor() as i32).clamp(0, pw), (y.floor() as i32).clamp(0, ph), ((x + w).ceil() as i32).clamp(0, pw), ((y + h).ceil() as i32).clamp(0, ph));
        let (bw, bh) = ((x1 - x0) as usize, (y1 - y0) as usize);
        let rad = (radius * self.scale / 2.0).round() as usize;
        if bw == 0 || bh == 0 || rad == 0 {
            return;
        }
        let mut region = vec![0u8; bw * bh * 4];
        let data = self.g.pm_mut().data_mut();
        for row in 0..bh {
            let src = ((y0 as usize + row) * pw as usize + x0 as usize) * 4;
            region[row * bw * 4..(row + 1) * bw * 4].copy_from_slice(&data[src..src + bw * 4]);
        }
        iyakki_uikit::blur::box_blur(&mut region, bw, bh, rad);
        iyakki_uikit::blur::box_blur(&mut region, bw, bh, rad);
        for row in 0..bh {
            let dst = ((y0 as usize + row) * pw as usize + x0 as usize) * 4;
            data[dst..dst + bw * 4].copy_from_slice(&region[row * bw * 4..(row + 1) * bw * 4]);
        }
    }
    fn clipped(&mut self, r: Rect, f: &mut dyn FnMut(&mut dyn Canvas)) {
        let (x, y, w, h) = self.px(r);
        let (ox, oy, cw, ch, scale, opts, probe) = (self.ox, self.oy, self.w, self.h, self.scale, self.opts, self.probe);
        let rec = self.rec.clone();
        if let Some(r0) = &rec {
            r0.borrow_mut().push(crate::list::Op::PushClip(r));
        }
        self.g.clipped(R { x, y, w, h }, |g| {
            let mut inner = RasterCanvas { g, ox, oy, w: cw, h: ch, scale, opts, icon_weight: self.icon_weight, probe, pointer_surface: self.pointer_surface, bar_surface: self.bar_surface, rec: rec.clone(), deferred: self.deferred.clone(), root: false, _raw: iyakki_uikit::theme::raw_scope() };
            f(&mut inner);
        });
        if let Some(r0) = &rec {
            r0.borrow_mut().push(crate::list::Op::PopClip);
        }
    }
    fn image(&mut self, r: Rect, img: &Image) {
        // pixels are drawn; a JPEG needs a decoder this canvas does not have, so the caller asks the core for RGBA when it draws on pixels
        if img.format == ImageFormat::Rgba && img.check().is_ok() {
            let (x, y, w, h) = self.px(r);
            self.g.rgba_picture(x, y, w, h, img.width, img.height, &img.data);
        }
    }
    fn layer(&mut self, alpha: f32, f: &mut dyn FnMut(&mut dyn Canvas)) {
        let mut inner = crate::canvas::AlphaCanvas { inner: self, alpha: alpha.clamp(0.0, 1.0) };
        f(&mut inner);
    }
    fn path(&mut self, fill: Option<Color>, stroke: Option<(Color, f32)>, segs: &[Seg]) {
        let (k, ox, oy) = (self.scale, self.ox, self.oy);
        let polys: Vec<(Vec<(f32, f32)>, bool)> =
            crate::path::flatten(segs, 0.25 / k).into_iter().map(|p| (p.pts.into_iter().map(|(x, y)| (ox + x * k, oy + y * k)).collect(), p.closed)).collect();
        // a fill and a stroke in the same call: the fill first, then the outline on top
        if fill.is_some() {
            self.g.polys(&polys, fill, None);
        }
        if let Some((c, w)) = stroke {
            self.g.polys(&polys, None, Some((w * k, c)));
        }
    }
    fn defer(&mut self, f: Box<dyn FnOnce(&mut dyn Canvas)>) {
        if self.root {
            f(self);
        } else {
            self.deferred.borrow_mut().push(f);
        }
    }
    fn finish_frame(&mut self) {
        self.flush_overlays();
    }
    fn hit(&mut self, r: Rect, hit: Hit) {
        let (x, y, w, h) = self.px(r);
        let ev = if (self.pointer_surface && hit.role == crate::canvas::Role::Image) || (self.bar_surface && (hit.name == crate::scrollarea::BAR_NAME || hit.role == crate::canvas::Role::Slider)) { Event::Area(hit.action as usize) } else { Event::Row(hit.action as usize) };
        // KI-10603: a switch answers at the release of a short press, so a swipe that starts on it scrolls the page (every switch row of every SDK app draws
        // through this one place)
        if hit.state & crate::canvas::Hit::PASSIVE != 0 {
            self.g.hit_passive(R { x, y, w, h }, ev, &hit.name);
        } else if hit.role == crate::canvas::Role::Switch || hit.state & crate::canvas::Hit::RELEASE != 0 {
            self.g.hit_on_release(R { x, y, w, h }, ev, &hit.name);
        } else {
            self.g.hit(R { x, y, w, h }, ev, &hit.name);
        }
        // F-DEV-26: `iyakki dev state` is told what the region is (kept only while a paired computer asks, see `Gfx::widget_cap`)
        if self.g.widget_cap.is_some() {
            self.g.note_widget(R { x, y, w, h }, &hit.name, hit.role.key(), hit.state, &hit.value);
        }
        if self.probe {
            self.g.hovered(R { x, y, w, h });
        }
        if let Some(rec) = &self.rec {
            rec.borrow_mut().push(crate::list::Op::Hit(r, hit));
        }
    }
}

/// Draw a recorded display list through the pixel canvas on a flat background and write it as a PNG (for pictures of a screen to be looked at by eye, drawn by the
/// same code the device uses). The text size factor was already applied when the list was recorded.
pub fn save_list_png(list: &crate::list::DisplayList, background: Color, path: &std::path::Path) -> Result<(), String> {
    let (w, h) = (list.width.max(1.0), list.height.max(1.0));
    let mut g = Gfx::new(w as u32, h as u32);
    g.clear(background);
    {
        let mut c = RasterCanvas::new(&mut g, R { x: 0.0, y: 0.0, w, h }, 1.0);
        list.replay(&mut c);
    }
    g.save_png(path)
}
