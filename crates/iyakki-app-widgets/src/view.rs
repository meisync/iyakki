//! Drawing of the bench: the list, the page with its buttons, tabs, sample, steps, log strip, the Summary and Reports pages and the overlays.

use iyakki_ui_sdk::canvas::{fit, Canvas, Hit, Role, TextStyle};
use iyakki_ui_sdk::cards;
use iyakki_ui_sdk::chatview::wrap;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::look::Chrome;
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::skin::{self, Skin};
use iyakki_ui_sdk::skins;
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::{Line, Radius, Space, Tokens};
use iyakki_ui_sdk::widgets;

use crate::model::{self, Mark, COMPONENTS};
use crate::{
    Overlay, WidgetsApp, A_BACK, A_CLEAR_LOG, A_CLEAR_MARKS, A_COPY_ALL, A_COPY_LOG, A_COPY_SUMMARY, A_DELETE, A_OPTIONS, A_RELOAD, A_REPORT, A_SAVE_SUMMARY, ACCENT, MARK0, REPORTS, SUMMARY, SUM_ROW0,
};

/// The width from which the list and the page sit side by side, the room (in smallest targets) that gives a strip of two lines and of one, the least a sample is drawn at (units),
/// the three mark buttons of a step and the paddings round a summary row's numbers.
const WIDE_MIN_W: f32 = 640.0;
const STRIP2_TARGETS: f32 = 14.0;
const STRIP1_TARGETS: f32 = 8.0;
const MIN_SAMPLE: f32 = 8.0;
const MARKS: f32 = 3.0;
const PADS: f32 = 3.0;
/// The rows of the event strip under a sample, and the lines of the status.
const STRIP_LINES: usize = 2;
const STATUS_LINES: usize = 2;
/// The least body, in smallest targets, a page is drawn in; the title is dropped before the body gets less.
const MIN_BODY: f32 = 6.0;

/// Buttons laid left to right, wrapping to the next line; the primary one is filled. Returns the height used.
pub(crate) fn buttons(c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, items: &[(&str, u32, bool)]) -> f32 {
    let size = m.size(TypeRole::Label);
    let gap = m.gap(Space::Sm);
    let h = m.control_h().max(size * 1.9);
    let (mut x, mut y) = (area.x, area.y);
    for (label, action, primary) in items {
        let w = (c.measure(size, label, TextStyle::Bold) + 2.0 * m.gap(Space::Lg) + 2.0 * m.gap(Space::Xxs)).max(m.control_h()).min(area.w);
        if x > area.x && x + w > area.right() + 0.5 {
            x = area.x;
            y += h + gap;
        }
        widgets::button(c, th, m, Rect::new(x, y, w, h), label, *action, *primary);
        x += w + gap;
    }
    if items.is_empty() {
        0.0
    } else {
        y + h - area.y
    }
}

fn text_line(c: &mut dyn Canvas, x: f32, y: f32, w: f32, size: f32, ink: [u8; 4], s: &str, style: TextStyle) {
    let t = fit(c, size, s, style, w.max(0.0));
    c.text(x, y, size, ink, &t, style);
}

impl WidgetsApp {
    pub(crate) fn draw_all(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let th = cx.colors_with_accent(ACCENT);
        let m = cx.metrics();
        c.gradient(Rect::new(0.0, 0.0, w, h), th.bg_top, th.bg_bottom);
        let g = m.gutter();
        let area = Rect::new(g, g, (w - 2.0 * g).max(0.0), (h - 2.0 * g).max(0.0));
        self.wide = w >= WIDE_MIN_W && w >= m.em(36.0);
        let (tree_r, page_r) = if self.wide {
            let tw = (area.w * 0.34).clamp(m.em(14.0), m.em(22.0)).min(area.w / 2.0);
            let (l, r) = area.split_left(tw);
            (l, Rect::new(r.x + g, r.y, (r.w - g).max(0.0), r.h))
        } else if self.narrow_page {
            (Rect::default(), area)
        } else {
            // the list screen of a narrow pane has Report issue too: it is on every screen
            let used = buttons(c, &th, &m, area, &[("Report issue", A_REPORT, true)]) + m.gap(Space::Sm);
            (Rect::new(area.x, area.y + used, area.w, (area.h - used).max(0.0)), Rect::default())
        };
        self.tree_rect = tree_r;
        if tree_r.w > 0.0 {
            self.tree.pick.filter_ring = self.searching;
            self.tree.draw(c, &th, &m, tree_r);
        }
        if page_r.w > 0.0 {
            self.draw_page(c, &th, &m, page_r, cx);
        }
        let full = Rect::new(0.0, 0.0, w, h);
        match &self.overlay {
            Some(Overlay::Options(f) | Overlay::Report(f)) => { f.run(cx.now_ms); f.draw(c, &th, &m, full); },
            Some(Overlay::Delete(d, _)) => { d.run(cx.now_ms); d.draw(c, &th, &m, full); },
            Some(Overlay::Open(o)) => {
                if let Some(d) = o.dialog_ref() {
                    d.run(cx.now_ms);
                    d.draw(c, &th, &m, full);
                }
            }
            None => {}
        }
    }

    fn draw_page(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, cx: &UiCx) {
        let gap = m.gap(Space::Sm);
        let mut y = r.y;
        let is_component = self.component().is_some();
        let mut btns: Vec<(&str, u32, bool)> = Vec::new();
        if !self.wide {
            btns.push(("List", A_BACK, false));
        }
        btns.push(("Report issue", A_REPORT, true));
        if is_component {
            btns.push(("Options", A_OPTIONS, false));
        }
        y += buttons(c, th, m, Rect::new(r.x, y, r.w, (r.bottom() - y).max(0.0)), &btns) + gap;
        let mt = m.control_h();
        // what the rest of the chrome needs: the title and the line of switches, the tabs, the status
        let large = m.size(TypeRole::Large);
        let cap = m.size(TypeRole::Caption);
        let title_h = m.leading(large) + if is_component { m.leading(cap) + gap } else { 0.0 };
        let tabs_h = if is_component { mt.max(m.size(TypeRole::Label) + 2.0 * m.gap(Space::Sm)) + gap } else { 0.0 };
        let left = (r.bottom() - y - tabs_h).max(0.0);
        // a pane that is short for its text size drops the title and the line of switches (they are in the report and the options form)
        let compact = left - title_h < MIN_BODY * mt;
        if !compact {
            text_line(c, r.x, y, r.w, large, th.text, &self.title_of_page(), TextStyle::Bold);
            y += m.leading(large);
            if is_component {
                let words = format!("{}  ·  {}", self.state_name(), self.switches.words(self.state_name()).split_once(',').map_or("", |(_, rest)| rest.trim()));
                text_line(c, r.x, y, r.w, cap, th.dim, &words, TextStyle::Regular);
                y += m.leading(cap) + gap;
            }
        }
        if is_component {
            y += self.tab.draw(c, th, m, Rect::new(r.x, y, r.w, (r.bottom() - y).max(0.0))) + gap;
        }
        if let Some((text, good)) = self.status.clone() {
            if !compact {
                for l in wrap(c, cap, TextStyle::Regular, &text, r.w).into_iter().take(STATUS_LINES) {
                    text_line(c, r.x, y, r.w, cap, if good { th.ok } else { th.err }, &l, TextStyle::Regular);
                    y += m.leading(cap);
                }
                y += gap / 2.0;
            }
        }
        let body = Rect::new(r.x, y, r.w, (r.bottom() - y).max(0.0));
        if body.h < MIN_BODY * mt * 0.6 {
            // no room to use anything at this text size: say so instead of drawing controls too small to press
            let size = m.size(TypeRole::Small);
            for (i, l) in wrap(c, size, TextStyle::Regular, "Too little room at this text size. Make the window taller or the text smaller.", body.w).into_iter().enumerate() {
                if (i + 1) as f32 * m.leading(size) > body.h {
                    break;
                }
                c.text(body.x, body.y + i as f32 * m.leading(size), size, th.dim, &l, TextStyle::Regular);
            }
            self.sample_rect = Rect::default();
            return;
        }
        match self.page.as_str() {
            SUMMARY => self.draw_summary(c, th, m, body),
            REPORTS => self.draw_reports(c, th, m, body),
            _ => match self.tab.selected() {
                0 => self.draw_sample(c, th, m, body, cx),
                1 => self.draw_steps(c, th, m, body),
                _ => self.draw_log(c, th, m, body),
            },
        }
    }

    fn draw_sample(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, body: Rect, cx: &UiCx) {
        let cap = m.size(TypeRole::Caption);
        let lh = m.leading(cap);
        let gap = m.gap(Space::Sm);
        let strip_lines = if body.h >= STRIP2_TARGETS * m.control_h() { STRIP_LINES } else if body.h >= STRIP1_TARGETS * m.control_h() { 1 } else { 0 };
        let strip_h = if strip_lines > 0 { (strip_lines + 1) as f32 * lh + gap } else { 0.0 };
        let avail = Rect::new(body.x, body.y, body.w, (body.h - strip_h).max(0.0));
        let width = self.switches.width().map_or(avail.w, |w| w.min(avail.w));
        let sample = Rect::new(avail.x, avail.y, width, avail.h);
        self.sample_rect = sample;
        let th_s = match self.switches.theme() {
            Some(id) => {
                let t = *id.theme();
                Theme { accent: skins::fit_accent(&t, ACCENT).colour, ..t }
            }
            // the sample theme is plain data, read and checked like any custom theme; a refusal keeps the host's colours
            None if self.switches.custom_theme() => skin::parse_theme(skin::SAMPLE_THEME).unwrap_or(*th),
            None => *th,
        };
        let scale = self.switches.text_scale().unwrap_or(cx.text_scale);
        // theme and skin are independent: the skin of the sample (or the host's own) with the colours chosen above
        // a Material flavour is a shipped Look: it brings its own colours with its chrome
        let flavour = self.skin.checked_sub(crate::FIRST_FLAVOUR).and_then(|i| skins::MATERIAL_FLAVOURS.get(i)).and_then(|k| skins::shipped().into_iter().find(|(n, _)| n == k)).and_then(|(_, r)| r.ok()).map(|a| a.look);
        let th_s = flavour.as_ref().map_or(th_s, |l| l.theme);
        let (tokens, chrome_skin) = match [None, Some(Chrome::Classic), Some(Chrome::Compact), Some(Chrome::Futuristic)].get(self.skin).copied().flatten() {
            Some(ch) => {
                let l = skin::compose(cx.look(), &th_s, ch);
                (Tokens::of(&l), Skin::of(&l))
            }
            None => match &flavour {
                Some(l) => (Tokens::of(l), Skin::of(l)),
                None => (cx.tokens(), Skin::of(cx.look())),
            },
        };
        let m_s = Metrics::new(sample.w, sample.h, cx.screen().scale, scale, cx.touch).with_tokens(tokens).with_type(cx.fonts()).with_skin(chrome_skin);
        let hover = cx.hover;
        if sample.w > MIN_SAMPLE && sample.h > MIN_SAMPLE {
            c.gradient(sample, th_s.bg_top, th_s.bg_bottom);
            if let Some(d) = self.demo.as_mut() {
                c.clipped(sample, &mut |cc| d.draw(cc, &th_s, &m_s, sample, hover, cx));
            }
            c.outline(sample, m.radius(Radius::Sm), m.line(Line::Hair), th.border);
        }
        if strip_lines > 0 {
            let y = avail.bottom() + gap;
            let head = format!("Event log: {} events given to the bench", self.log.total);
            text_line(c, body.x, y, body.w, cap, th.muted, &head, TextStyle::Bold);
            let last = self.log.last(strip_lines);
            for (i, l) in last.iter().enumerate() {
                text_line(c, body.x, y + (i + 1) as f32 * lh, body.w, cap, th.dim, l, TextStyle::Mono);
            }
            let strip = Rect::new(body.x, y, body.w, strip_h - gap);
            c.hit(strip, Hit::new(0, "Event log strip", Role::Text).with_value(last.last().cloned().unwrap_or_default()));
        }
    }

    fn draw_steps(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, body: Rect) {
        let Some(comp) = self.component() else { return };
        let marks = self.marks.clone();
        let counts = marks.counts(comp);
        let head = format!("What to try: works {} · Broken {} · Skip {} · not tried {}", counts.works, counts.broken, counts.skip, counts.untested());
        let cap = m.size(TypeRole::Caption);
        text_line(c, body.x, body.y, body.w, cap, th.muted, &head, TextStyle::Bold);
        let top = m.leading(cap) + m.gap(Space::Xs);
        let win = Rect::new(body.x, body.y + top, body.w, (body.h - top).max(0.0));
        self.steps.draw(c, th, m, win, &mut |cv, view| {
            let size = m.size(TypeRole::Body);
            let lh = m.leading(size);
            let (gap, bh) = (m.gap(Space::Sm), m.control_h());
            let mut y = 0.0;
            for (i, step) in comp.steps.iter().enumerate() {
                let lines = wrap(cv, size, TextStyle::Regular, &format!("{}. {}", i + 1, step), view.w);
                let block_h = lines.len() as f32 * lh + gap + bh;
                if y + block_h >= view.top && y <= view.top + view.h {
                    for (k, l) in lines.iter().enumerate() {
                        cv.text(0.0, y + k as f32 * lh, size, th.text, l, TextStyle::Regular);
                    }
                    cv.hit(Rect::new(0.0, y, view.w, lines.len() as f32 * lh), Hit::new(0, format!("Step {}", i + 1), Role::Text).with_value(step.to_string()));
                    let by = y + lines.len() as f32 * lh + gap / 2.0;
                    let bw = (view.w - 2.0 * gap) / MARKS;
                    for (k, mk) in [Mark::Works, Mark::Broken, Mark::Skip].into_iter().enumerate() {
                        let r = Rect::new(k as f32 * (bw + gap), by, bw, bh);
                        mark_button(cv, th, m, r, mk, i, marks.get(comp.id, i) == Some(mk));
                    }
                }
                y += block_h + m.gap(Space::Md);
            }
            y
        });
    }

    fn draw_log(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, body: Rect) {
        let used = buttons(c, th, m, body, &[("Copy log", A_COPY_LOG, false), ("Clear log", A_CLEAR_LOG, false)]) + m.gap(Space::Sm);
        let win = Rect::new(body.x, body.y + used, body.w, (body.h - used).max(0.0));
        widgets::panel(c, th, m, win);
        let inner = win.inset(m.gap(Space::Sm));
        let lines: Vec<String> = self.log.lines().to_vec();
        let size = m.size(TypeRole::Small);
        let lh = m.leading(size);
        if lines.is_empty() {
            text_line(c, inner.x, inner.y, inner.w, size, th.dim, "No events yet: use the component on the first tab.", TextStyle::Regular);
            return;
        }
        self.log_view.draw(c, th, m, inner, &mut |cv, view| {
            for (i, l) in lines.iter().enumerate() {
                let y = i as f32 * lh;
                if y + lh < view.top || y > view.top + view.h {
                    continue;
                }
                text_line(cv, 0.0, y, view.w, size, th.text, l, TextStyle::Mono);
            }
            lines.len() as f32 * lh
        });
    }

    fn draw_summary(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, body: Rect) {
        let t = self.marks.totals();
        let head = format!("Overall: {} of {} steps work ({}% of those judged), {} broken, {} skipped, {} not tried.", t.works, t.steps, model::score(&t), t.broken, t.skip, t.untested());
        let mut y = body.y;
        let size = m.size(TypeRole::Body);
        for l in wrap(c, size, TextStyle::Regular, &head, body.w).into_iter().take(3) {
            c.text(body.x, y, size, th.text, &l, TextStyle::Regular);
            y += m.leading(size);
        }
        y += m.gap(Space::Xs);
        y += buttons(c, th, m, Rect::new(body.x, y, body.w, (body.bottom() - y).max(0.0)), &[("Copy summary", A_COPY_SUMMARY, false), ("Save summary", A_SAVE_SUMMARY, false), ("Clear all marks", A_CLEAR_MARKS, false)]) + m.gap(Space::Sm);
        let win = Rect::new(body.x, y, body.w, (body.bottom() - y).max(0.0));
        let marks = self.marks.clone();
        self.sum_view.draw(c, th, m, win, &mut |cv, view| {
            let row_h = m.control_h();
            let step = row_h + m.gap(Space::Xs);
            let small = m.size(TypeRole::Small);
            for (i, comp) in COMPONENTS.iter().enumerate() {
                let y = i as f32 * step;
                if y + row_h < view.top || y > view.top + view.h {
                    continue;
                }
                let n = marks.counts(comp);
                let r = Rect::new(0.0, y, view.w, row_h);
                widgets::surface(cv, th, m, r, th.card, Radius::Sm, false);
                let nums = format!("{} · {} · {} · {}", n.works, n.broken, n.skip, n.untested());
                let nw = cv.measure(small, &nums, TextStyle::Mono).min(view.w * 0.5);
                let pad = m.gap(Space::Md);
                text_line(cv, pad, y + (row_h - small) / 2.0, view.w - nw - PADS * pad, small, th.text, comp.title, TextStyle::Regular);
                text_line(cv, view.w - nw - pad, y + (row_h - small) / 2.0, nw, small, if n.broken > 0 { th.err } else { th.muted }, &nums, TextStyle::Mono);
                cv.hit(r, Hit::new(SUM_ROW0 + i as u32, format!("Open {}", comp.title), Role::ListItem).with_value(format!("works {}, broken {}, skip {}, not tried {}", n.works, n.broken, n.skip, n.untested())));
            }
            let legend = "Works · Broken · Skip · Not tried";
            let y = COMPONENTS.len() as f32 * step + m.gap(Space::Xs);
            text_line(cv, 0.0, y, view.w, m.size(TypeRole::Caption), th.dim, legend, TextStyle::Regular);
            y + m.leading(m.size(TypeRole::Caption))
        });
    }

    fn draw_reports(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, body: Rect) {
        let used = buttons(c, th, m, body, &[("Copy all as Markdown", A_COPY_ALL, false), ("Delete", A_DELETE, false), ("Reload", A_RELOAD, false)]) + m.gap(Space::Sm);
        let area = Rect::new(body.x, body.y + used, body.w, (body.h - used).max(0.0));
        if self.reports.is_empty() {
            cards::empty_state(c, th, m, area, "No reports yet", "Press Report issue on any page to write the first one. Reports are kept in this app's own data folder; nothing is sent anywhere.", None);
            return;
        }
        let side = self.wide && area.w >= m.em(30.0);
        let gap = m.gap(Space::Sm);
        let (l, r) = if side {
            let (l, r) = area.split_left((area.w * 0.4).max(m.em(10.0)).min(area.w / 2.0));
            (l, Rect::new(r.x + gap, r.y, (r.w - gap).max(0.0), r.h))
        } else {
            let (t, b) = area.split_top(area.h * 0.45);
            (t, Rect::new(b.x, b.y + gap, b.w, (b.h - gap).max(0.0)))
        };
        self.list_rect = l;
        self.rlist.draw(c, th, m, l);
        widgets::panel(c, th, m, r);
        let inner = r.inset(m.gap(Space::Sm));
        let size = m.size(TypeRole::Small);
        let lh = m.leading(size);
        let text = self.rep_text.clone();
        self.rep_view.draw(c, th, m, inner, &mut |cv, view| {
            let mut y = 0.0;
            for para in text.split('\n') {
                for l in wrap(cv, size, TextStyle::Regular, para, view.w) {
                    if y + lh >= view.top && y <= view.top + view.h {
                        cv.text(0.0, y, size, th.text, &l, TextStyle::Regular);
                    }
                    y += lh;
                }
            }
            y
        });
    }
}

/// One of the three buttons of a step: the label shows the mark, the name says which step.
fn mark_button(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, mk: Mark, step: usize, on: bool) {
    let tone = match mk {
        Mark::Works => th.ok,
        Mark::Broken => th.err,
        Mark::Skip => th.muted,
    };
    let rad = m.tokens.radius_for(Radius::Md, r.h);
    c.rrect(r, rad, if on { tone } else { th.button });
    c.outline(r, rad, m.line(Line::Normal), if on { tone } else { th.border });
    let size = m.size(TypeRole::Label);
    let t = fit(c, size, mk.label(), TextStyle::Bold, (r.w - 2.0 * m.gap(Space::Xxs)).max(0.0));
    let tw = c.measure(size, &t, TextStyle::Bold);
    let ink = if on { skins::label_on(th, tone) } else { th.text };
    c.text(r.x + ((r.w - tw) / 2.0).max(0.0), r.y + ((r.h - size) / 2.0).max(0.0), size, ink, &t, TextStyle::Bold);
    let k = match mk {
        Mark::Works => 0,
        Mark::Broken => 1,
        Mark::Skip => 2,
    };
    c.hit(r, Hit::new(MARK0 + step as u32 * 4 + k, format!("{}, step {}", mk.label(), step + 1), Role::Button).with_state(if on { Hit::SELECTED } else { 0 }));
}
