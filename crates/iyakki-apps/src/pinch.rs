//! A pinch of two fingers (touch screen or touchpad) turned into what apps hear (F-KBD-24): the same tracker serves both devices.
//!
//! * [`Event::Pinch`] with the scale since the fingers landed, again each time it changed by [`PINCH_REPORT`], so a tile that asked for
//!   pinches (the Editor, the Terminal, SDK apps) follows the fingers smoothly;
//! * `Control+plus` / `Control+minus` each time the fingers are [`KEY_STEP`] further apart or closer than at the last key, for the
//!   apps that zoom by keys (the Browser, the PDF viewer);
//! * [`Event::PinchEnd`] once, when the gesture is over.
//!
//! Nothing is sent until the fingers have moved [`START_RATIO`] apart or together since they landed: two resting fingers wobble.

use crate::ui::{Event, Key};

/// The fingers must be this much further apart (or closer together) than when they landed before a pinch begins.
pub const START_RATIO: f64 = 1.1;
/// Once begun, a new [`Event::Pinch`] is sent when the scale changed by this much (a share of the last one sent).
pub const PINCH_REPORT: f64 = 0.03;
/// A zoom key is sent each time the fingers are this much further apart (or closer) than at the last key.
pub const KEY_STEP: f64 = 1.2;

#[derive(Clone, Copy, Debug)]
pub struct PinchTracker {
    d0: f64,
    key_d: f64,
    sent: f64,
    total: f64,
    started: bool,
    /// The last spread taken as true, and a far-off value seen once that waits for a second like it (a finger mis-read for a frame).
    last_d: f64,
    doubt: Option<f64>,
}

impl PinchTracker {
    /// The fingers landed `d0` apart (any unit; only the ratio counts).
    pub fn new(d0: f64) -> PinchTracker {
        let d0 = d0.max(1e-6);
        PinchTracker { d0, key_d: d0, sent: 1.0, total: 1.0, started: false, last_d: d0, doubt: None }
    }

    /// Whether a pinch has begun (so the gesture is a pinch and no swipe or scroll).
    pub fn started(&self) -> bool {
        self.started
    }

    /// The scale since the fingers landed, as the last update left it.
    pub fn total(&self) -> f64 {
        self.total
    }

    /// The fingers are now `d` apart, their middle at `mid`.
    pub fn update(&mut self, d: f64, mid: (i32, i32), out: &mut Vec<Event>) {
        let mut d = d.max(1e-6);
        // a spread that jumps to more than three and a half times or under a third of the last one in a single frame is a mis-read until a second frame says the
        // same (the HP touch screen swung the scale 0.4x to 5.1x); a real quick spread is told one frame later
        let jump = d / self.last_d;
        if !(0.3..=3.5).contains(&jump) {
            match self.doubt.take() {
                Some(w) if (d / w - 1.0).abs() <= 0.25 => {}
                _ => {
                    self.doubt = Some(d);
                    return;
                }
            }
        } else {
            self.doubt = None;
        }
        self.last_d = d;
        d = d.max(1e-6);
        self.total = (d / self.d0).clamp(0.001, 100.0);
        if !self.started {
            if self.total < START_RATIO && self.total > 1.0 / START_RATIO {
                return;
            }
            self.started = true;
        }
        let key = d / self.key_d;
        let mut changed = false;
        if key >= KEY_STEP || key <= 1.0 / KEY_STEP {
            out.push(Event::Key(Key::Ctrl(if key > 1.0 { '+' } else { '-' })));
            self.key_d = d;
            changed = true;
        }
        if changed || self.sent == 1.0 && self.total != 1.0 || (self.total / self.sent - 1.0).abs() >= PINCH_REPORT {
            self.sent = self.total;
            out.push(Event::Pinch { scale_milli: (self.total * 1000.0).round() as u32, x: mid.0, y: mid.1 });
        }
    }

    /// The gesture is over: the end is told once, and only when a pinch began.
    pub fn end(&mut self, out: &mut Vec<Event>) {
        if std::mem::take(&mut self.started) {
            out.push(Event::PinchEnd { scale_milli: (self.total * 1000.0).round() as u32 });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pinches(v: &[Event]) -> Vec<u32> {
        v.iter().filter_map(|e| if let Event::Pinch { scale_milli, .. } = e { Some(*scale_milli) } else { None }).collect()
    }

    #[test]
    fn a_wobble_sends_nothing_and_a_slow_spread_sends_smooth_scales_and_a_key_every_step() {
        let mut t = PinchTracker::new(100.0);
        let mut out = Vec::new();
        for d in [101.0, 99.0, 104.0, 95.0] {
            t.update(d, (0, 0), &mut out);
        }
        assert!(out.is_empty(), "{out:?}");
        let mut all = Vec::new();
        for i in 0..=50 {
            t.update(100.0 + 4.0 * i as f64, (5, 6), &mut all); // up to 3.0 times
        }
        let p = pinches(&all);
        assert!(p.len() >= 15, "smooth: many reports, not one big step: {p:?}");
        assert!(p.windows(2).all(|w| w[1] > w[0]), "{p:?}");
        assert!(*p.last().unwrap() >= 2900, "{p:?}");
        let keys = all.iter().filter(|e| matches!(e, Event::Key(Key::Ctrl('+')))).count();
        assert!((5..=7).contains(&keys), "one key per 1.2 times: {keys}");
        t.end(&mut all);
        assert!(matches!(all.last(), Some(Event::PinchEnd { scale_milli: 3000 })));
        let mut more = Vec::new();
        t.end(&mut more);
        assert!(more.is_empty(), "the end is told once");
    }

    /// Owner 2026-12-17 (HP): the scale swung from 0.4x to 5.1x within seconds: single frames where one finger was mis-read (or lifting)
    /// must not move the zoom.
    #[test]
    fn single_frame_spikes_of_the_spread_do_not_swing_the_scale() {
        let mut t = PinchTracker::new(100.0);
        let mut out = Vec::new();
        // a real spread to 1.5 times with spikes (a finger mis-read for one frame: 4 times, then a collapse) in between
        for d in [110.0, 120.0, 500.0, 130.0, 140.0, 20.0, 150.0, 150.0, 600.0, 150.0] {
            t.update(d, (0, 0), &mut out);
        }
        let p = pinches(&out);
        assert!(!p.is_empty(), "the real spread is still followed: {out:?}");
        assert!(p.iter().all(|s| (1000..=1600).contains(s)), "no spike reaches the scale: {p:?}");
        assert!(t.total() > 1.3 && t.total() < 1.6, "{}", t.total());
    }

    #[test]
    fn closing_the_fingers_zooms_out_and_a_gesture_that_never_began_has_no_end() {
        let mut t = PinchTracker::new(200.0);
        let mut out = Vec::new();
        t.update(100.0, (0, 0), &mut out);
        assert!(out.contains(&Event::Key(Key::Ctrl('-'))), "{out:?}");
        assert_eq!(pinches(&out), vec![500]);
        let mut quiet = PinchTracker::new(200.0);
        let mut o = Vec::new();
        quiet.update(205.0, (0, 0), &mut o);
        quiet.end(&mut o);
        assert!(o.is_empty());
    }
}
