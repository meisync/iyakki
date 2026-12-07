//! The drawing of a dialog with the three regions (header, scrolling body, footer): see `modal::Dialog::with_footer`.

use super::*;

/// The narrowest and widest dialog in text sizes (the medium one is `PANEL_EM`).
const EM_SMALL: f32 = 20.0;
const EM_LARGE: f32 = 40.0;
/// The lines a title, a subtitle and an error line are cut to, richest plan first: `(title, subtitle, error, busy line)`. When the pane is too
/// short for a plan the next one is tried; the last keeps the title, the buttons and nothing else.
const LADDER: [(usize, usize, usize, bool); 5] = [(2, 2, 3, true), (2, 1, 2, true), (1, 1, 2, true), (1, 0, 1, true), (1, 0, 0, false)];
/// The share of the entry after which the content starts to show (it is fully there when the surface is).
const CONTENT_FROM: f32 = 0.5;
/// How many lines high a custom body is taken to be until it has been drawn once and has told its height.
const LINES_GUESS: f32 = 4.0;
/// How far the mark of the app bar's close button is from the edge of its target, as a share of the target.
const APP_BAR_CLOSE_INSET: f32 = 0.32;

impl Dialog {
    /// The whole dialog of three regions: the dim backdrop, the panel with the header, the scrolling body and the footer.
    pub(super) fn draw_anatomy(&self, a: &Anatomy, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        let tok = m.skin.dialog;
        let vis = self.visible(m);
        let content_pass = a.clock.content_pass.get();
        // growing or fading: the host keeps drawing frames until it is done (F-SDK-811)
        if !content_pass && a.clock.opened.get().is_some() && if a.clock.closing.get().is_some() { vis > 0.0 } else { vis < 1.0 } {
            super::MOVING.with(|f| f.set(true));
        }
        if !content_pass {
            scrim_alpha(c, th, area, self.base + A_BACKDROP, (f32::from(tok.scrim_alpha) * vis) as u8);
        }
        if vis <= 0.0 {
            return;
        }
        let ss = m.size(TypeRole::Small);
        let (margin, pad, sm) = (m.gap(Space::Md), m.gap(Space::Lg), m.gap(Space::Sm));
        let full = a.size == DialogSize::Full && area.w < tok.fullscreen_below;
        // F-SDK-811: a full-screen dialog on a phone with the Material skin has the top app bar (see `draw_app_bar`)
        let app_bar = full && m.class == SizeClass::Compact && m.skin.dialog_top_bar();
        let sheet = (a.size == DialogSize::Sheet && m.class == SizeClass::Compact) || full;
        let avail = if sheet { area.h } else { (area.h - 2.0 * margin).max(0.0) };
        let w = if sheet {
            area.w
        } else {
            let em = match a.size {
                DialogSize::Small => EM_SMALL,
                DialogSize::Medium => PANEL_EM,
                DialogSize::Large | DialogSize::Sheet | DialogSize::Full => EM_LARGE,
            };
            let k = m.font(m.density.max(1.0));
            let lo = DIALOG_MIN_DP * k;
            let hi = DIALOG_MAX_DP * k;
            let wide = if a.size == DialogSize::Large || a.size == DialogSize::Sheet || a.size == DialogSize::Full { hi } else { m.em(em) };
            wide.clamp(lo, hi).min(area.w - 2.0 * margin).max(0.0)
        };
        let iw = (w - 2.0 * pad).max(0.0);
        let row = ButtonRow::layout(c, m, iw, &a.footer);
        let err_text = a.error.clone().or_else(|| self.form_ref().and_then(|f| f.error().map(str::to_string)));
        let err_all = err_text.map(|e| wrap(c, ss, TextStyle::Regular, &e, iw)).unwrap_or_default();
        let busy_h = m.leading(ss).max(m.tokens.glyph()) + sm;
        let natural = self.body_height(a, c, m, iw);
        let body_gap = if natural > 0.0 { sm } else { 0.0 };
        // the richest plan that leaves the body at least its gap
        let mut plan = None;
        for (i, (tl, sl, el, busy_on)) in LADDER.iter().enumerate() {
            let hl = a.header.layout(c, m, iw, *tl, *sl);
            let mut err = err_all.clone();
            if err.len() > *el {
                err.truncate(*el);
                if let Some(l) = err.last_mut() {
                    l.push('\u{2026}');
                }
            }
            let busy = *busy_on && a.busy.is_some();
            let err_h = if err.is_empty() { 0.0 } else { err.len() as f32 * m.leading(ss) + sm };
            let fixed = hl.h + sm + err_h + if busy { busy_h } else { 0.0 } + row.h + body_gap;
            // the body keeps at least one target of height (so that its scroll bar can be pressed), else the next, leaner plan
            if fixed + natural.min(m.control_h()) + 2.0 * pad <= avail + 0.5 || i == LADDER.len() - 1 {
                plan = Some((hl, err, busy, fixed));
                break;
            }
        }
        let (hl, err, busy, fixed) = plan.expect("the ladder has a last rung");
        let room = (avail - 2.0 * pad - fixed).max(0.0);
        // on a pane too short even for the leanest plan the body is left out (a window smaller than a finger cannot be scrolled)
        let view_h = if natural <= 0.0 || room < natural.min(m.control_h()) - 0.5 {
            0.0
        } else if sheet {
            room
        } else {
            natural.min(room)
        };
        let h = if sheet { avail } else { (fixed + view_h + 2.0 * pad).min(avail) };
        let outer = Rect::new(area.x + (area.w - w) / 2.0, area.y + (area.h - h) / 2.0, w, h);
        if vis < 1.0 {
            // the entry and the exit: the surface alone grows from the token's size and fades; the content comes with the last frame
            let s = tok.scale_from + (1.0 - tok.scale_from) * vis;
            let (sw, sh) = (outer.w * s, outer.h * s);
            let o = Rect::new(outer.x + (outer.w - sw) / 2.0, outer.y + (outer.h - sh) / 2.0, sw, sh);
            c.layer(vis, &mut |cc| dialogparts::Panel { outer: o, inner: o }.paint(cc, th, m));
            // F-SDK-811 (lane sdk-text): the content fades in over the last half of the entry (and out over the first half of the exit), drawn whole at its
            // final place on a layer, with every control left out (only the scrim takes taps while it moves). To remove: this block, `Clock::content_pass`.
            if vis > CONTENT_FROM {
                let alpha = ((vis - CONTENT_FROM) / (1.0 - CONTENT_FROM)).clamp(0.0, 1.0);
                a.clock.content_pass.set(true);
                c.layer(alpha, &mut |cc| {
                    let mut quiet = crate::hitclip::HitClip::over(cc, crate::scrollarea::View { w: 0.0, top: -1.0e9, h: 0.0 }, 0.0);
                    self.draw_anatomy(a, &mut quiet, th, m, area);
                });
                a.clock.content_pass.set(false);
            }
            return;
        }
        if app_bar {
            // the bar is drawn on the whole pane, so it replaces the panel
            self.draw_app_bar(a, c, th, m, area);
            return;
        }
        if full {
            c.rect(outer, th.panel);
        } else {
            dialogparts::Panel { outer, inner: outer }.paint(c, th, m);
        }
        let corner = m.tokens.radius_for(Radius::Lg, outer.h.min(outer.w));
        let (x, mut y) = (outer.x + pad, outer.y + pad);

        // header
        a.header.draw(c, th, m, x, y, iw, &hl, self.base + A_CLOSE, self.base + A_NOTE);
        y += hl.h + sm;
        dialogparts::draw_bar(c, th, m, m.skin.header, outer, outer.y, y - sm / 2.0, true);

        // body, with a rule above and below it while it scrolls
        let scrolls = natural > view_h + 0.5 && view_h > 0.0;
        if scrolls && tok.scroll_divider {
            if m.skin.header == crate::skin::BarStyle::Plain {
                dialogparts::bar_rule(c, th, m, outer.x, outer.right(), y - sm / 2.0);
            }
            if m.skin.footer == crate::skin::BarStyle::Plain {
                dialogparts::bar_rule(c, th, m, outer.x, outer.right(), y + view_h + body_gap / 2.0);
            }
        }
        if natural > 0.0 && view_h > 0.0 {
            // F-SDK-8907: a body that scrolls is drawn a scroll bar narrower, so its lines wrap more; the height the scroll area clamps by is measured at that width
            let natural = if scrolls { self.body_height(a, c, m, (iw - m.min_target().min(iw)).max(0.0)).max(natural) } else { natural };
            self.draw_body(a, c, th, m, Rect::new(x, y, iw, view_h), natural);
        }
        y += view_h + body_gap;

        // the lines above the footer, then the footer
        for l in &err {
            c.text(x, y, ss, th.err, l, TextStyle::Regular);
            y += m.leading(ss);
        }
        if !err.is_empty() {
            y += sm;
        }
        if busy {
            let g = m.tokens.glyph().min(busy_h - sm);
            let ring = Rect::new(x, y + ((busy_h - sm - g) / 2.0).max(0.0), g, g);
            c.outline(ring, g / 2.0, m.line(Line::Thick), th.accent);
            let what = a.busy.clone().unwrap_or_default();
            let t = fit(c, ss, &what, TextStyle::Regular, (iw - g - sm).max(0.0));
            c.text(x + g + sm, y + ((busy_h - sm - ss) / 2.0).max(0.0), ss, th.muted, &t, TextStyle::Regular);
            c.hit(Rect::new(x, y, iw, busy_h - sm), Hit::new(self.base + A_NOTE, what, Role::Text));
            y += busy_h;
        }
        if m.skin.footer != crate::skin::BarStyle::Plain {
            dialogparts::bar_rule(c, th, m, outer.x + corner, outer.right() - corner, y - sm / 2.0);
        }
        row.draw(c, th, m, x, y, &a.footer, self.base + A_BTN0, if a.in_list || a.no_ring || a.link_focus.is_some() { None } else { Some(self.focus) }, a.busy.is_some());
    }

    /// F-SDK-811: the full-screen top app bar of a Material dialog on a phone. The bar holds the close button at the left (the same action as
    /// Esc), the title, and the main action at the right; the body fills the rest, and the other footer buttons sit at the bottom so that each
    /// one stays drawn and reachable. Errors and the busy line sit above the body. Nothing here starts a transition.
    pub(super) fn draw_app_bar(&self, a: &Anatomy, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        let (pad, sm) = (m.gap(Space::Lg), m.gap(Space::Sm));
        let (st, ss) = (m.size(TypeRole::Title), m.size(TypeRole::Small));
        let t = m.control_h().max(m.min_target());
        let bar_h = t + sm;
        c.rect(area, th.panel);

        // the close button, at the left: the same action as Esc
        let close = Rect::new(area.x + sm, area.y + sm / 2.0, t, t);
        let inset = t * APP_BAR_CLOSE_INSET;
        let wgt = m.line(Line::Thick) * m.skin.icon_weight;
        c.line(close.x + inset, close.y + inset, close.right() - inset, close.bottom() - inset, wgt, th.text);
        c.line(close.right() - inset, close.y + inset, close.x + inset, close.bottom() - inset, wgt, th.text);
        c.hit(close, Hit::new(self.base + A_CLOSE, "Close", Role::Button));

        // the main action, at the right: the first Primary or Danger button, else the last one
        let primary = a.footer.iter().position(|b| matches!(b.role, FooterRole::Primary | FooterRole::Danger)).or(a.footer.len().checked_sub(1));
        let mut right = area.right() - sm;
        if let Some(p) = primary {
            let one = std::slice::from_ref(&a.footer[p]);
            let row = ButtonRow::layout(c, m, area.w, one);
            let x = right - row.rects[0].w - row.rects[0].x;
            let y = area.y + (bar_h - row.h) / 2.0;
            let focus = if self.focus == p { Some(0) } else { None };
            row.draw(c, th, m, x, y, one, self.base + A_BTN0 + p as u32, focus, a.busy.is_some());
            // the button's left edge is `right - w` (the layout is right-aligned in the width it was given)
            right -= row.rects[0].w + sm;
        }

        // the title between them, cut with an ellipsis when it does not fit (the full text stays the name of its region)
        let tx = close.right() + sm;
        let room = (right - tx).max(0.0);
        let title = a.header.title.clone();
        let shown = fit(c, st, &title, TextStyle::Bold, room);
        if shown != title {
            c.hit(Rect::new(tx, area.y, room, bar_h), Hit::new(self.base + A_NOTE, title.clone(), Role::Text));
        }
        c.text(tx, area.y + ((bar_h - m.leading(st)) / 2.0).max(0.0), st, th.text, &shown, TextStyle::Bold);

        // the other buttons, at the bottom, right to left, each with its own action
        let iw = (area.w - 2.0 * pad).max(0.0);
        let bottom = area.bottom() - pad;
        let mut x = area.right() - pad;
        for (i, b) in a.footer.iter().enumerate() {
            if Some(i) == primary {
                continue;
            }
            let one = std::slice::from_ref(b);
            let row = ButtonRow::layout(c, m, iw, one);
            let w = row.rects[0].w;
            let bx = x - w - row.rects[0].x;
            let y = bottom - row.h;
            let focus = if self.focus == i { Some(0) } else { None };
            row.draw(c, th, m, bx, y, one, self.base + A_BTN0 + i as u32, focus, a.busy.is_some());
            x = bx - sm;
        }

        // the body, with the errors above it and the other buttons' row below it
        let x0 = area.x + pad;
        let mut y = area.y + bar_h + pad;
        let err_lines = {
            let err_text = a.error.clone().or_else(|| self.form_ref().and_then(|f| f.error().map(str::to_string)));
            err_text.map(|e| wrap(c, ss, TextStyle::Regular, &e, iw)).unwrap_or_default()
        };
        for l in &err_lines {
            c.text(x0, y, ss, th.err, l, TextStyle::Regular);
            y += m.leading(ss);
        }
        let body_top = y + if err_lines.is_empty() { 0.0 } else { sm };
        let sec_h = if a.footer.len() > 1 { ButtonRow::layout(c, m, iw, std::slice::from_ref(&a.footer[0])).h } else { 0.0 };
        let view_h = (bottom - sec_h - sm - body_top).max(0.0);
        let natural = self.body_height(a, c, m, iw);
        if natural > 0.0 && view_h > 0.0 {
            self.draw_body(a, c, th, m, Rect::new(x0, body_top, iw, view_h), natural);
        }
    }

    /// The height the body needs at width `iw` (0 when there is none).
    fn body_height(&self, a: &Anatomy, c: &mut dyn Canvas, m: &Metrics, iw: f32) -> f32 {
        let sb = m.size(TypeRole::Body);
        match &a.body {
            Body::None => 0.0,
            Body::Text(t) => wrap(c, sb, TextStyle::Regular, t, iw).len() as f32 * m.leading(sb),
            Body::Rich(t) => {
                let mut rt = RichText::new(self.base + ACTIONS);
                rt.set_text(t);
                rt.layout_height(c, m, iw)
            }
            Body::Form(f) => f.fields_height(c, m, iw),
            Body::List(l) => l.len() as f32 * (m.leading(sb) + m.gap(Space::Sm)),
            Body::Choice(l) => l.len() as f32 * m.control_h(),
            Body::Custom(_) => {
                let h = a.custom_h.get();
                if h > 0.0 {
                    h
                } else {
                    LINES_GUESS * m.leading(sb)
                }
            }
        }
    }

    /// The body in its window; it scrolls when it is taller.
    fn draw_body(&self, a: &Anatomy, c: &mut dyn Canvas, th: &Theme, m: &Metrics, win: Rect, natural: f32) {
        let (sb, sm) = (m.size(TypeRole::Body), m.gap(Space::Sm));
        let mut sc = a.scroll.0.borrow_mut();
        let form_span: std::cell::Cell<Option<(f32, f32)>> = std::cell::Cell::new(None);
        sc.set_content_height(natural);
        // F-SDK-801 (lane M1): the keyboard's field is brought into view BEFORE the body is drawn, from the measured place of the field at the width the body
        // will be drawn at, so it is a control in this frame and not one frame later. The same follow after the draw stays as the fallback (it does nothing
        // once `followed` says the field was seen). To remove: this block.
        if let Body::Form(f) = &a.body {
            if a.followed.get() != f.focus() && natural > win.h + 0.5 {
                let w = (win.w - m.min_target().min(win.w)).max(0.0);
                let (top, h) = f.field_span(c, m, w, f.focus());
                a.followed.set(f.focus());
                sc.place(win);
                sc.ensure_visible(top, h);
            }
        }
        sc.draw(c, th, m, win, &mut |cc, view| match &a.body {
            Body::None => 0.0,
            Body::Text(t) => {
                let mut y = 0.0;
                for l in wrap(cc, sb, TextStyle::Regular, t, view.w) {
                    cc.text(0.0, y, sb, th.muted, &l, TextStyle::Regular);
                    y += m.leading(sb);
                }
                y
            }
            Body::Rich(t) => {
                let mut rt = RichText::new(self.base + ACTIONS);
                rt.set_text(t);
                rt.set_focus_link(a.link_focus);
                let h = rt.layout_height(cc, m, view.w);
                rt.draw(cc, th, m, Rect::new(0.0, 0.0, view.w, h));
                // F-SDK-3904 (lane sdk-text): where each link is in the body, for the keyboard's walk to bring it into view (`Dialog::rich_key`)
                *a.link_places.borrow_mut() = (0..rt.links().len()).map(|i| rt.link_place(i).map(|r| (r.y, r.h))).collect();
                *a.links.borrow_mut() = rt.link_actions().into_iter().map(|(x, url, text, web, deceptive)| (x, DialogLink { url, text, web, deceptive })).collect();
                h
            }
            // F-SDK-2493 (KI-1300): a field scrolled out of the window is not a control; it is reached by Tab and by scrolling. To remove: draw on `cc` again.
            Body::Form(f) => {
                // F-SDK-8907: the field's place is measured at the width the body is drawn at (the window less the scroll bar), not the window's: a note
                // that wraps to more lines in the narrower width pushed the fields down and the follow missed them
                form_span.set(Some(f.field_span(cc, m, view.w, f.focus())));
                let mut hc = crate::hitclip::HitClip::over(cc, view, m.min_target()).whole();
                f.draw_body(&mut hc, th, m, 0.0, 0.0, view.w)
            }
            Body::List(items) => {
                let mut y = 0.0;
                for it in items {
                    let t = fit(cc, sb, it, TextStyle::Regular, view.w);
                    cc.text(0.0, y, sb, th.text, &t, TextStyle::Regular);
                    y += m.leading(sb) + sm;
                }
                y
            }
            Body::Choice(items) => {
                let (rh, rad) = (m.control_h(), m.tokens.radius(Radius::Sm));
                let mut y = 0.0;
                for (i, it) in items.iter().enumerate() {
                    let r = Rect::new(0.0, y, view.w, rh);
                    let on = i == a.cursor;
                    if on {
                        cc.rrect(r, rad.min(rh / 2.0), th.card_sel);
                        if a.in_list {
                            cc.outline(r, rad.min(rh / 2.0), m.tokens.focus_width(), th.accent);
                        }
                    }
                    let pad = m.gap(Space::Md);
                    let t = fit(cc, sb, it, TextStyle::Regular, (view.w - 2.0 * pad).max(0.0));
                    cc.text(pad, y + ((rh - sb) / 2.0).max(0.0), sb, th.text, &t, TextStyle::Regular);
                    if i < MAX_CHOICES {
                        let hit = Hit { action: self.base + ACTIONS + i as u32, name: it.clone(), role: Role::ListItem, state: if on { Hit::SELECTED } else { 0 }, value: String::new() };
                        cc.hit(r, hit);
                    }
                    y += rh;
                }
                y
            }
            Body::Custom(f) => {
                let used = f(cc, th, m, Rect::new(0.0, 0.0, view.w, view.h));
                a.custom_h.set(used);
                used
            }
        });
        // a body of the app's own asks for a span to be brought into view
        if let Some((key, top, h)) = a.reveal.take() {
            if a.followed.get() != key {
                a.followed.set(key);
                sc.ensure_visible(top, h);
            }
        }
        // follow the keyboard in a long form
        if let Body::Form(f) = &a.body {
            if a.followed.get() != f.focus() {
                a.followed.set(f.focus());
                let (top, h) = form_span.get().unwrap_or_else(|| f.field_span(c, m, win.w, f.focus()));
                sc.ensure_visible(top, h);
            }
        }
    }
}
