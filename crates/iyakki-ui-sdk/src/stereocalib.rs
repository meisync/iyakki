//! `CalibWizard`: the guided calibration of a stereo camera as a component an SDK app places in its layout (rows F-STEREO-12, F-STEREO-11).
//!
//! One screen that follows the core's run: first the instructions with **Print board** (the core saves the board file in the person's
//! Documents) and ONE **Start calibration**; then the core's ONE card (**Allow** or **Deny**, the person's own press); then the live line
//! (`Picture 7 of 28 - hold still`), the counter, what to change and why the last picture was refused, with **Stop**; at the end the result in
//! words (baseline, focal length, error), kept by the core for that camera, and **Take more**. The board settings (inner corners, square size,
//! number of pairs, paper) are only in the **Advanced** fold; the defaults are the board the app prints (7 x 10 squares of 25 mm, 28 pairs).
//!
//! The wizard opens no camera and takes no picture: the core watches the camera view the person already allowed and decides every picture.
//!
//! ```text
//! event(Tick(t)):  wiz.tick(port, pair, t)          event(Action(a)): if wiz.owns(a) { wiz.action(a, port, pair) }
//! view:            wiz.draw(c, th, &metrics, rect, pair_name)
//! ```

use crate::canvas::{contain, fit, Canvas, Image, TextStyle};
use crate::chatview::wrap;
use crate::geom::Rect;
use crate::size::{Metrics, TypeRole};
use crate::stereo::*;
use crate::theme::Theme;
use crate::tokens::Space;
use crate::widgets::{button_flow, ButtonSpec};

/// How many action numbers the wizard uses, from the base the app gave it.
pub const ACTIONS: u32 = 20;
const A_PRINT: u32 = 0;
const A_START: u32 = 1;
const A_ALLOW: u32 = 2;
const A_DENY: u32 = 3;
const A_STOP: u32 = 4;
const A_MORE: u32 = 5;
const A_ADV: u32 = 6;
const A_PAPER: u32 = 7;
// 8 to 13 were the board size buttons (inner corners across and down, square size): the square is fixed at 25 mm and the grid is found by
// itself (owner 2026-12-20), so there is nothing to match; the numbers stay free so the other actions keep theirs
const A_PAIRS_DN: u32 = 14;
const A_PAIRS_UP: u32 = 15;
/// How often a live run is asked where it is.
const POLL_MS: u64 = 250;

pub struct CalibWizard {
    base: u32,
    board: CalBoard,
    letter: bool,
    advanced: bool,
    run: CalRun,
    said: Option<String>,
    error: Option<String>,
    polled_at: Option<u64>,
    asked_once: bool,
    /// The newest left and right pictures the app gave, shown small so a person sees what the camera sees.
    preview: Option<(Image, Image)>,
}

impl CalibWizard {
    pub fn new(action_base: u32) -> CalibWizard {
        CalibWizard { base: action_base, board: CalBoard::default(), letter: false, advanced: false, run: CalRun::default(), said: None, error: None, polled_at: None, asked_once: false, preview: None }
    }

    pub fn owns(&self, action: u32) -> bool {
        (self.base..self.base + ACTIONS).contains(&action)
    }

    /// Show what the camera sees now: the app hands over its stereo view's newest picture (both eyes), or None to show none.
    pub fn show_preview(&mut self, frame: Option<&Frame>) {
        self.preview = frame.map(|f| (f.left.clone(), f.right.clone()));
    }

    pub fn board(&self) -> &CalBoard {
        &self.board
    }

    pub fn run(&self) -> &CalRun {
        &self.run
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Ask the core where a live run is (about 4 times a second), and once at the start (a run started by chat shows here too).
    pub fn tick(&mut self, port: &mut dyn StereoPort, pair: Option<&str>, now_ms: u64) {
        let Some(pair) = pair else { return };
        let due = self.polled_at.is_none_or(|t| now_ms.saturating_sub(t) >= POLL_MS);
        if (!self.asked_once || self.run.live()) && due {
            self.asked_once = true;
            self.polled_at = Some(now_ms);
            match port.guided_status(pair) {
                Ok(r) => {
                    self.run = r;
                    self.error = None;
                }
                Err(e) => self.error = Some(e),
            }
        }
    }

    fn took(&mut self, r: StereoResult<CalRun>) {
        match r {
            Ok(r) => {
                self.run = r;
                self.error = None;
            }
            Err(e) => self.error = Some(e),
        }
    }

    /// A press on one of the wizard's controls; `pair` is the detected stereo camera (None: there is none).
    pub fn action(&mut self, a: u32, port: &mut dyn StereoPort, pair: Option<&str>) -> bool {
        if !self.owns(a) {
            return false;
        }
        let b = &mut self.board;
        match a - self.base {
            A_ADV => self.advanced = !self.advanced,
            A_PAPER => self.letter = !self.letter,
            A_PAIRS_DN => b.pairs = b.pairs.saturating_sub(1).max(5),
            A_PAIRS_UP => b.pairs = (b.pairs + 1).min(60),
            A_PRINT => match port.guided_print(&self.board.clone(), self.letter) {
                Ok(s) => {
                    self.said = Some(s);
                    self.error = None;
                }
                Err(e) => self.error = Some(e),
            },
            A_START | A_MORE => match pair {
                None => self.error = Some("No stereo camera found: plug in the stereo camera, then allow it on the Camera page.".into()),
                Some(p) => {
                    let r = port.guided_start(p, &self.board.clone());
                    self.took(r);
                }
            },
            A_ALLOW | A_DENY => {
                if let (Some(p), Some(call)) = (pair, self.run.call.clone()) {
                    let r = port.guided_decide(p, &call, a - self.base == A_ALLOW);
                    self.took(r);
                }
            }
            A_STOP => {
                if let Some(p) = pair {
                    let r = port.guided_stop(p);
                    self.took(r);
                }
            }
            _ => {}
        }
        true
    }

    fn instructions(&self, pair_name: Option<&str>) -> Vec<String> {
        let b = &self.board;
        let (a, d) = b.squares();
        let paper = if self.letter { "US Letter" } else { "A4" };
        vec![
            match pair_name {
                Some(n) => format!("Camera: {n}."),
                None => "No stereo camera found: plug in the stereo camera, then allow it on the Camera page.".into(),
            },
            format!("1. Press Print board: a board of {a} x {d} squares of 25 mm on {paper}. Print it at 100 percent (turn OFF fit to page) and measure one square: it must be 25 mm. A board you drew yourself works too: the squares are read by the camera, you do not need to match a size."),
            "2. Stick it flat on something rigid. Matt paper, even light, no glare.".into(),
            "3. Hold it so the whole board, with a white margin, is inside BOTH eyes and looks about a third to half as wide as one eye (in a 800 x 600 eye: 266 to 400 px). A small board far away is not found.".into(),
            format!("4. Press Start calibration and allow the card once. Hold the board still at a new place, distance or tilt each time: the app takes {} pictures by itself and says what to change.", b.pairs),
        ]
    }

    /// What the screen says now, in order, with the colour role (0 text, 1 muted, 2 error, 3 ok).
    fn lines(&self, pair_name: Option<&str>) -> Vec<(String, u8)> {
        let mut v: Vec<(String, u8)> = Vec::new();
        if let Some(e) = &self.error {
            v.push((e.clone(), 2));
        }
        match self.run.phase {
            CalPhase::Asking => {
                v.push((self.run.card.clone(), 0));
            }
            CalPhase::Running | CalPhase::Calibrating => {
                v.push((self.run.line.clone(), 0));
                v.push((format!("Taken: {} of {}", self.run.taken, self.run.target), 1));
                if let Some(w) = &self.run.waiting_reason {
                    v.push((w.clone(), 2));
                }
                if let Some(n) = self.run.since_good_s.filter(|_| self.run.phase == CalPhase::Running) {
                    v.push((format!("Last good picture: {n} s ago"), 1));
                }
                if let Some(h) = &self.run.waiting_hint {
                    v.push((h.clone(), 2));
                }
                if let Some(s) = &self.run.seen {
                    v.push((s.clone(), if s.ends_with(": good") { 3 } else { 2 }));
                }
                if let Some(md) = &self.run.mode {
                    v.push((format!("Camera: {md}"), 1));
                }
                for h in &self.run.hints {
                    v.push((format!("To do: {h}"), 0));
                }
                if let Some(r) = &self.run.refused {
                    v.push((format!("Last picture refused: {r}"), 2));
                }
            }
            CalPhase::Done | CalPhase::Failed => {
                v.push((self.run.line.clone(), if self.run.phase == CalPhase::Done { 3 } else { 2 }));
                if let Some(r) = &self.run.result {
                    v.push((r.clone(), 0));
                }
                if self.run.take_more {
                    v.push(("Taking more pictures at other tilts, distances and places gives a better result.".into(), 1));
                }
            }
            CalPhase::Stopped | CalPhase::Idle => {
                if !self.run.line.is_empty() && self.run.phase == CalPhase::Stopped || self.run.line.starts_with("No calibration:") {
                    v.push((self.run.line.clone(), 1));
                }
            }
        }
        if let Some(s) = &self.said {
            v.push((s.clone(), 3));
        }
        if !self.run.live() {
            for s in self.instructions(pair_name) {
                v.push((s, 0));
            }
        }
        v
    }

    fn buttons(&self) -> Vec<(String, u32, bool, Option<&'static str>)> {
        let a = |k: u32| self.base + k;
        let mut v = Vec::new();
        match self.run.phase {
            CalPhase::Asking => {
                v.push(("Allow".to_string(), a(A_ALLOW), true, None));
                v.push(("Deny".to_string(), a(A_DENY), false, None));
            }
            CalPhase::Running | CalPhase::Calibrating => v.push(("Stop".to_string(), a(A_STOP), true, None)),
            CalPhase::Done | CalPhase::Failed => {
                v.push(("Take more".to_string(), a(A_MORE), true, None));
                v.push(("Print board".to_string(), a(A_PRINT), false, None));
            }
            CalPhase::Idle | CalPhase::Stopped => {
                v.push(("Start calibration".to_string(), a(A_START), true, None));
                v.push(("Print board".to_string(), a(A_PRINT), false, None));
            }
        }
        if !self.run.live() {
            v.push((if self.advanced { "Advanced: hide".to_string() } else { "Advanced".to_string() }, a(A_ADV), self.advanced, None));
        }
        v
    }

    fn advanced_buttons(&self) -> Vec<(String, u32, bool, Option<&'static str>)> {
        let a = |k: u32| self.base + k;
        vec![
            ("Pairs -".into(), a(A_PAIRS_DN), false, Some("Pairs fewer")),
            ("Pairs +".into(), a(A_PAIRS_UP), false, Some("Pairs more")),
            (if self.letter { "Paper: US Letter".into() } else { "Paper: A4".into() }, a(A_PAPER), false, None),
        ]
    }

    fn flow(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, y: f32, list: &[(String, u32, bool, Option<&'static str>)]) -> f32 {
        let specs: Vec<ButtonSpec> = list
            .iter()
            .map(|(l, act, p, n)| {
                let mut s = ButtonSpec::new(l, *act, *p);
                s.name = *n;
                s
            })
            .collect();
        // the rows the buttons need, so that none is drawn below the rectangle
        let (h, gap) = (m.control_h(), m.gap(Space::Xs));
        let (mut x, mut rows) = (0.0f32, 1.0f32);
        for (l, _, _, _) in list {
            let bw = crate::widgets::button_width(c, m, l).min(r.w);
            if x > 0.0 && x + bw > r.w + 0.5 {
                x = 0.0;
                rows += 1.0;
            }
            x += bw + gap;
        }
        let need = rows * h + (rows - 1.0) * gap;
        if y + need > r.bottom() + 0.5 {
            return y;
        }
        let end = button_flow(c, th, m, Rect::new(r.x, y, r.w, need), &specs);
        end.bottom + m.gap(Space::Sm)
    }

    /// Draw the wizard into `r`. `pair_name` is the detected stereo camera's name (None: there is none).
    pub fn draw(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, pair_name: Option<&str>) {
        c.clipped(r, &mut |cc| {
            let title = m.size(TypeRole::Label);
            let t = fit(cc, title, "Calibrate the stereo camera", TextStyle::Bold, r.w);
            cc.text(r.x, r.y, title, th.text, &t, TextStyle::Bold);
            let mut y = r.y + title * 1.6;
            y = Self::flow(cc, th, m, r, y, &self.buttons());
            if self.advanced && !self.run.live() {
                let b = &self.board;
                let size = m.size(TypeRole::Small);
                let s = format!("Board: squares of 25 mm, the number of squares across and down is found by itself. {} pairs, {}.", b.pairs, if self.letter { "US Letter" } else { "A4" });
                for l in wrap(cc, size, TextStyle::Regular, &s, r.w) {
                    if y + size > r.bottom() {
                        break;
                    }
                    cc.text(r.x, y, size, th.muted, &l, TextStyle::Regular);
                    y += size * 1.3;
                }
                y = Self::flow(cc, th, m, r, y + m.gap(Space::Xs), &self.advanced_buttons());
            }
            let size = m.size(TypeRole::Small);
            if let Some((left, right)) = &self.preview {
                y = Self::draw_preview(cc, th, m, r, y, left, right);
            }
            'text: for (s, role) in self.lines(pair_name) {
                let col = match role {
                    1 => th.muted,
                    2 => th.err,
                    3 => th.ok,
                    _ => th.text,
                };
                for l in wrap(cc, size, TextStyle::Regular, &s, r.w) {
                    if y + size > r.bottom() + 0.5 {
                        break 'text;
                    }
                    cc.text(r.x, y, size, col, &l, TextStyle::Regular);
                    y += size * 1.3;
                }
                y += size * 0.4;
            }
        });
    }
}

impl CalibWizard {
    /// Both eyes side by side, at most a quarter of the page high, under a one-line label; returns the y below them.
    fn draw_preview(cc: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect, y: f32, left: &Image, right: &Image) -> f32 {
        let size = m.size(TypeRole::Small);
        if y + size * 4.0 > r.bottom() {
            return y;
        }
        cc.text(r.x, y, size, th.muted, "What the camera sees now (left and right eye):", TextStyle::Regular);
        let top = y + size * 1.4;
        let gap = m.gap(Space::Xs);
        let h = (r.h * 0.25).min(r.bottom() - top).max(0.0);
        let w = ((r.w - gap) / 2.0).max(0.0);
        let a = contain(Rect::new(r.x, top, w, h), left.width, left.height);
        let b = contain(Rect::new(r.x + w + gap, top, w, h), right.width, right.height);
        // the two pictures sit next to each other from the left edge
        let a = Rect::new(r.x, top, a.w, a.h);
        let b = Rect::new(r.x + a.w + gap, top, b.w, b.h);
        cc.image(a, left);
        cc.image(b, right);
        top + a.h.max(b.h) + gap
    }
}

#[cfg(test)]
#[path = "stereocalib_tests.rs"]
mod tests;
