use super::*;

/// The Apple SPI pad as the 14,1 reports it (ranges are typical, from the driver's defaults for this family).
const PAD: PadRange = PadRange { x_min: -5087, x_max: 8270, y_min: -182, y_max: 6749, major_max: 5000 };
const CFG: PadConfig = PadConfig { tap_to_click: true, speed_pct: 100, three_finger_drag: false, swipe_fingers: 0 };
const W: i32 = 1920;

/// Replays frames onto a touchpad with a clock.
struct Rig {
    pad: Touchpad,
    now: u64,
    cfg: PadConfig,
    out: Vec<PadOut>,
}

impl Rig {
    fn new() -> Rig {
        Rig { pad: Touchpad::new(), now: 1000, cfg: CFG, out: Vec::new() }
    }
    fn ev(&mut self, typ: u16, code: u16, value: i32) {
        let o = self.pad.feed(Raw { typ, code, value }, self.now, &PAD, &self.cfg, W);
        self.out.extend(o);
    }
    /// One frame: (slot, tracking id (-1 lifts), x, y, major) per finger present, then SYN_REPORT, `ms` later.
    fn frame(&mut self, ms: u64, fingers: &[(i32, i32, i32, i32, i32)]) {
        self.now += ms;
        for &(slot, id, x, y, major) in fingers {
            self.ev(EV_ABS, ABS_MT_SLOT, slot);
            self.ev(EV_ABS, ABS_MT_TRACKING_ID, id);
            if id >= 0 {
                self.ev(EV_ABS, ABS_MT_POSITION_X, x);
                self.ev(EV_ABS, ABS_MT_POSITION_Y, y);
                self.ev(EV_ABS, ABS_MT_TOUCH_MAJOR, major);
            }
        }
        self.ev(EV_SYN, SYN_REPORT, 0);
    }
    fn lift(&mut self, ms: u64, slots: &[i32]) {
        let f: Vec<_> = slots.iter().map(|s| (*s, -1, 0, 0, 0)).collect();
        self.frame(ms, &f);
    }
    fn take(&mut self) -> Vec<PadOut> {
        std::mem::take(&mut self.out)
    }
}

fn moves(o: &[PadOut]) -> (i32, i32) {
    o.iter().fold((0, 0), |a, p| if let PadOut::Move(x, y) = p { (a.0 + x, a.1 + y) } else { a })
}

#[test]
fn a_short_single_finger_touch_is_a_left_click() {
    let mut r = Rig::new();
    r.frame(0, &[(0, 1, 1000, 3000, 600)]);
    r.frame(60, &[(0, 1, 1010, 3002, 600)]);
    r.lift(40, &[0]); // 100 ms in total
    let o = r.take();
    assert!(o.ends_with(&[PadOut::LeftDown, PadOut::LeftUp]), "{o:?}");
    assert!(moves(&o).0.abs() <= 2, "the finger's wobble moves the pointer by a pixel at most");
}

#[test]
fn a_two_finger_tap_is_a_right_click_and_makes_no_scroll() {
    let mut r = Rig::new();
    r.frame(0, &[(0, 1, 1000, 3000, 600), (1, 2, 3000, 3000, 600)]);
    r.frame(70, &[(0, 1, 1002, 3001, 600), (1, 2, 3001, 3000, 600)]);
    r.lift(40, &[0, 1]);
    assert_eq!(r.take(), vec![PadOut::RightClick]);
}

#[test]
fn a_touch_under_40_ms_or_over_the_tap_time_or_with_tap_to_click_off_is_no_click() {
    let mut r = Rig::new();
    r.frame(0, &[(0, 1, 1000, 3000, 600)]);
    r.lift(25, &[0]);
    assert!(r.take().is_empty(), "a 25 ms brush of the pad is ignored");

    r.frame(100, &[(0, 2, 1000, 3000, 600)]);
    r.frame(300, &[(0, 2, 1000, 3000, 600)]);
    r.lift(10, &[0]);
    assert!(r.take().is_empty(), "a long press is not a tap");

    r.cfg.tap_to_click = false;
    r.frame(100, &[(0, 3, 1000, 3000, 600)]);
    r.frame(60, &[(0, 3, 1000, 3000, 600)]);
    r.lift(30, &[0]);
    assert!(r.take().is_empty(), "tap-to-click off");
}

#[test]
fn a_touch_that_moved_is_not_a_tap_and_moves_the_pointer_instead() {
    let mut r = Rig::new();
    r.frame(0, &[(0, 1, 0, 3000, 600)]);
    for i in 1..=10 {
        r.frame(16, &[(0, 1, i * 300, 3000, 600)]); // 3000 units = 22% of the pad width in 160 ms
    }
    r.lift(16, &[0]);
    let o = r.take();
    assert!(!o.contains(&PadOut::LeftDown), "no click after a swipe: {o:?}");
    let (dx, dy) = moves(&o);
    assert!(dx > 100 && dx < 1500, "moved right by {dx}");
    assert_eq!(dy, 0);
}

#[test]
fn movement_starts_after_40_ms_and_a_faster_swipe_goes_farther_than_a_slow_one() {
    let mut r = Rig::new();
    r.frame(0, &[(0, 1, 0, 3000, 600)]);
    r.frame(16, &[(0, 1, 500, 3000, 600)]);
    r.frame(16, &[(0, 1, 1000, 3000, 600)]);
    assert!(r.take().is_empty(), "the first 32 ms only settle");
    r.frame(16, &[(0, 1, 1500, 3000, 600)]);
    assert!(moves(&r.take()).0 > 0, "48 ms: moving");
    r.lift(16, &[0]);
    r.take();

    // the same distance fast and slow
    let travel = |step: i32, frames: i32| {
        let mut r = Rig::new();
        r.frame(0, &[(0, 1, -3000, 3000, 600)]);
        r.frame(50, &[(0, 1, -3000, 3000, 600)]);
        r.take();
        for i in 1..=frames {
            r.frame(10, &[(0, 1, -3000 + i * step, 3000, 600)]);
        }
        moves(&r.take()).0
    };
    let slow = travel(40, 100); // 4000 units over 1 s
    let fast = travel(400, 10); // 4000 units over 100 ms
    assert!(fast > slow * 12 / 10, "acceleration: fast {fast} vs slow {slow}");
}

#[test]
fn small_movements_are_not_lost_to_rounding() {
    let mut r = Rig::new();
    r.frame(0, &[(0, 1, 0, 3000, 600)]);
    r.frame(50, &[(0, 1, 0, 3000, 600)]);
    r.take();
    for i in 1..=100 {
        r.frame(10, &[(0, 1, i * 3, 3000, 600)]); // 3 units per frame: a fraction of a pixel
    }
    assert!(moves(&r.take()).0 >= 20, "300 units of slow travel still moves the pointer");
}

#[test]
fn two_fingers_dragging_give_raw_travel_in_pad_widths_and_the_lift_ends_the_scroll() {
    let drag = |dir: i32| {
        let mut r = Rig::new();
        r.frame(0, &[(0, 1, 1000, 3000, 600), (1, 2, 3000, 3000, 600)]);
        r.frame(50, &[(0, 1, 1000, 3000, 600), (1, 2, 3000, 3000, 600)]);
        let first = r.take();
        assert!(first.is_empty(), "settling: nothing yet");
        for i in 1..=10 {
            r.frame(16, &[(0, 1, 1000, 3000 + dir * i * 100, 600), (1, 2, 3000, 3000 + dir * i * 100, 600)]);
        }
        let o = r.take();
        assert_eq!(moves(&o), (0, 0), "two fingers never move the pointer");
        assert!(!o.contains(&PadOut::ScrollEnd), "still scrolling");
        r.lift(16, &[0, 1]);
        assert!(r.take().contains(&PadOut::ScrollEnd), "the lift ends the scroll");
        o.iter().map(|p| if let PadOut::Scroll(n) = p { *n } else { 0.0 }).sum::<f32>()
    };
    // 1000 units of travel = 7.5% of the pad's width; the direction and speed are the scroll engine's, so the sign is the fingers'
    assert!((drag(1) - 0.075).abs() < 0.002, "{}", drag(1));
    assert!((drag(-1) + 0.075).abs() < 0.002);
}

#[test]
fn lifting_one_of_two_scrolling_fingers_ends_the_scroll_too() {
    let mut r = Rig::new();
    r.frame(0, &[(0, 1, 1000, 3000, 600), (1, 2, 3000, 3000, 600)]);
    r.frame(50, &[(0, 1, 1000, 3000, 600), (1, 2, 3000, 3000, 600)]);
    r.frame(16, &[(0, 1, 1000, 3200, 600), (1, 2, 3000, 3200, 600)]);
    r.take();
    r.lift(16, &[1]);
    assert!(r.take().contains(&PadOut::ScrollEnd));
}

#[test]
fn a_palm_is_ignored_but_a_finger_beside_it_still_works() {
    let mut r = Rig::new();
    r.frame(0, &[(0, 1, 0, 3000, 4000)]); // major 4000 of 5000: palm
    r.frame(80, &[(0, 1, 2000, 3000, 4000)]);
    r.lift(30, &[0]);
    assert!(r.take().is_empty(), "no movement, no tap from a palm");

    // palm at slot 1 and a finger at slot 0: one active contact moves the pointer
    r.frame(0, &[(0, 5, 0, 1000, 500), (1, 6, 0, 6000, 4500)]);
    r.frame(50, &[(0, 5, 0, 1000, 500), (1, 6, 0, 6000, 4500)]);
    r.take();
    for i in 1..=5 {
        r.frame(16, &[(0, 5, i * 300, 1000, 500), (1, 6, i * 50, 6000, 4500)]);
    }
    assert!(moves(&r.take()).0 > 0, "the finger moves the pointer while the palm rests");
}

#[test]
fn the_physical_click_presses_and_releases_the_left_button_and_with_two_fingers_it_is_a_right_click() {
    let mut r = Rig::new();
    r.frame(0, &[(0, 1, 1000, 3000, 600)]);
    r.ev(EV_KEY, BTN_LEFT, 1);
    r.ev(EV_KEY, BTN_LEFT, 0);
    assert_eq!(r.take(), vec![PadOut::LeftDown, PadOut::LeftUp]);
    r.lift(100, &[0]);
    assert!(r.take().is_empty(), "the touch that clicked physically does not tap again");

    r.frame(100, &[(0, 2, 1000, 3000, 600), (1, 3, 3000, 3000, 600)]);
    r.ev(EV_KEY, BTN_LEFT, 1);
    r.ev(EV_KEY, BTN_LEFT, 0);
    assert_eq!(r.take(), vec![PadOut::RightClick], "two fingers + click = right click, and no stray left release");
}

#[test]
fn a_finger_added_or_lifted_during_a_swipe_does_not_make_the_pointer_jump() {
    let mut r = Rig::new();
    r.frame(0, &[(0, 1, 0, 3000, 600)]);
    r.frame(50, &[(0, 1, 100, 3000, 600)]);
    r.take();
    r.frame(16, &[(0, 1, 200, 3000, 600), (1, 2, 6000, 3000, 600)]); // second finger lands far away
    r.frame(16, &[(0, 1, 200, 3000, 600)]); // and lifts again
    let (dx, _) = moves(&r.take());
    assert!(dx.abs() < 200, "no jump toward the landing point of the second finger: {dx}");
}

#[test]
fn a_pad_without_contact_size_has_no_palm_detection() {
    let range = PadRange { major_max: 0, ..PAD };
    let mut p = Touchpad::new();
    let mut out = Vec::new();
    for (code, v) in [(ABS_MT_SLOT, 0), (ABS_MT_TRACKING_ID, 1), (ABS_MT_POSITION_X, 0), (ABS_MT_POSITION_Y, 100), (ABS_MT_TOUCH_MAJOR, 9999)] {
        out.extend(p.feed(Raw { typ: EV_ABS, code, value: v }, 10, &range, &CFG, W));
    }
    out.extend(p.feed(Raw { typ: EV_SYN, code: SYN_REPORT, value: 0 }, 10, &range, &CFG, W));
    assert_eq!(p.active(&range), vec![0]);
}

#[test]
fn the_apple_spi_touchpad_of_the_14_1_is_a_touchpad_and_a_touch_screen_or_mouse_is_not() {
    // /proc/bus/input/devices of the owner's MacBookPro14,1: PROP=5 EV=f KEY=e520 10000 0 0 0 0 REL=3 ABS=27f800000000003
    let key = bits_from_proc("e520 10000 0 0 0 0");
    let prop = bits_from_proc("5");
    let abs = bits_from_proc("27f800000000003");
    assert!(bit(&key, 0x110) && bit(&key, 0x14a) && bit(&key, 0x145) && bit(&key, 0x14d), "BTN_LEFT, BTN_TOUCH, TOOL_FINGER, TOOL_QUINTTAP");
    assert!(bit(&prop, 0) && !bit(&prop, 1) && bit(&prop, 2), "POINTER + BUTTONPAD, not DIRECT");
    assert!(bit(&abs, 0) && bit(&abs, 1) && bit(&abs, 0x2f) && bit(&abs, 0x35) && bit(&abs, 0x36) && bit(&abs, 0x39));
    assert!(is_touchpad(&key, &prop, &abs));
    // the same with INPUT_PROP_DIRECT is a touch screen: old handling
    assert!(!is_touchpad(&key, &bits_from_proc("2"), &abs));
    // a mouse: no finger tool
    assert!(!is_touchpad(&bits_from_proc("1f0000 0 0 0 0 0"), &[], &[]));
    // single-touch only pad (no multi-touch axes) is not handled by this code
    assert!(!is_touchpad(&key, &prop, &bits_from_proc("3")));
}

#[test]
fn a_physical_click_with_one_finger_in_the_bottom_right_corner_is_a_right_click() {
    let mut r = Rig::new();
    r.frame(0, &[(0, 1, 7500, 5800, 600)]); // right and low
    r.ev(EV_KEY, BTN_LEFT, 1);
    r.ev(EV_KEY, BTN_LEFT, 0);
    assert_eq!(r.take(), vec![PadOut::RightClick]);
    r.lift(50, &[0]);
    r.frame(100, &[(0, 2, 0, 1000, 600)]); // top left
    r.ev(EV_KEY, BTN_LEFT, 1);
    r.ev(EV_KEY, BTN_LEFT, 0);
    assert_eq!(r.take(), vec![PadOut::LeftDown, PadOut::LeftUp]);
}

fn three(r: &mut Rig, ms: u64, dx: i32) {
    r.frame(ms, &[(0, 1, 1000 + dx, 3000, 600), (1, 2, 2000 + dx, 3000, 600), (2, 3, 3000 + dx, 3000, 600)]);
}

#[test]
fn three_fingers_drag_when_the_choice_is_on_hold_the_button_and_drop_when_one_lifts() {
    let mut r = Rig::new();
    r.cfg.three_finger_drag = true;
    three(&mut r, 0, 0);
    three(&mut r, 20, 0);
    three(&mut r, 30, 100);
    three(&mut r, 20, 300);
    three(&mut r, 20, 600);
    let o = r.take();
    assert_eq!(o.iter().filter(|p| **p == PadOut::LeftDown).count(), 1, "the button goes down once: {o:?}");
    assert!(!o.contains(&PadOut::LeftUp), "and stays down while three fingers move");
    assert!(moves(&o).0 > 0, "the pointer follows the fingers to the right: {o:?}");
    r.frame(20, &[(2, -1, 0, 0, 0)]); // one finger lifts
    assert!(r.take().contains(&PadOut::LeftUp), "the drag drops");
    r.lift(20, &[0, 1]);
    let tail = r.take();
    assert!(!tail.contains(&PadOut::RightClick) && !tail.contains(&PadOut::LeftUp), "nothing more happens: {tail:?}");
}

#[test]
fn three_fingers_do_nothing_when_the_choice_is_off_and_turning_it_off_mid_drag_drops_it() {
    let mut r = Rig::new();
    three(&mut r, 0, 0);
    three(&mut r, 60, 400);
    three(&mut r, 20, 800);
    assert!(moves(&r.take()) == (0, 0), "off by default: three fingers move nothing");
    r.lift(20, &[0, 1, 2]);
    r.take();
    r.cfg.three_finger_drag = true;
    three(&mut r, 0, 0);
    three(&mut r, 60, 0);
    three(&mut r, 20, 300);
    assert!(r.take().contains(&PadOut::LeftDown));
    r.cfg.three_finger_drag = false;
    three(&mut r, 20, 600);
    assert!(r.take().contains(&PadOut::LeftUp), "the drag is dropped when the choice goes off");
}

// ---- the Home swipe: a sideways multi-finger swipe

fn swipes(o: &[PadOut]) -> Vec<bool> {
    o.iter().filter_map(|p| if let PadOut::Swipe { back } = p { Some(*back) } else { None }).collect()
}

/// `n` fingers side by side at `(dx, dy)` from where they landed.
fn fingers(r: &mut Rig, ms: u64, n: usize, dx: i32, dy: i32) {
    let f: Vec<_> = (0..n).map(|i| (i as i32, i as i32 + 1, 1000 + 900 * i as i32 + dx, 3000 + dy, 600)).collect();
    r.frame(ms, &f);
}

/// Land, settle, then move in `steps` equal frames to a total of `(dx, dy)`.
fn drag(r: &mut Rig, n: usize, dx: i32, dy: i32, steps: i32) {
    fingers(r, 0, n, 0, 0);
    fingers(r, 50, n, 0, 0);
    for i in 1..=steps {
        fingers(r, 16, n, dx * i / steps, dy * i / steps);
    }
}

fn swipe_cfg(n: u8) -> PadConfig {
    PadConfig { swipe_fingers: n, ..CFG }
}

#[test]
fn three_fingers_swiping_right_or_left_send_one_swipe_each_way_and_only_one_per_touch() {
    let mut r = Rig::new();
    r.cfg = swipe_cfg(3);
    drag(&mut r, 3, 4000, 100, 10);
    assert_eq!(swipes(&r.take()), vec![true], "fingers moving right: back, once");
    fingers(&mut r, 16, 3, 7000, 100); // carrying on does not send another
    assert!(swipes(&r.take()).is_empty());
    r.lift(16, &[0, 1, 2]);
    r.take();
    drag(&mut r, 3, -4000, -100, 10);
    assert_eq!(swipes(&r.take()), vec![false], "fingers moving left: forward");
}

#[test]
fn two_fingers_swipe_when_two_are_chosen_and_three_do_not_then() {
    let mut r = Rig::new();
    r.cfg = swipe_cfg(2);
    drag(&mut r, 2, -4000, 0, 10);
    assert_eq!(swipes(&r.take()), vec![false]);
    r.lift(16, &[0, 1]);
    r.take();
    drag(&mut r, 3, -4000, 0, 10);
    assert!(swipes(&r.take()).is_empty(), "three fingers are another gesture when two are chosen");
}

#[test]
fn a_swipe_needs_the_chosen_number_of_fingers_and_the_setting_on() {
    let mut r = Rig::new();
    r.cfg = swipe_cfg(3);
    drag(&mut r, 2, 5000, 0, 10);
    assert!(swipes(&r.take()).is_empty(), "two fingers do not make a three-finger swipe");
    r.lift(16, &[0, 1]);
    r.take();
    drag(&mut r, 1, 5000, 0, 10);
    assert!(swipes(&r.take()).is_empty(), "one finger moves the pointer");
    r.lift(16, &[0]);
    r.take();
    r.cfg = swipe_cfg(0);
    drag(&mut r, 3, 5000, 0, 10);
    assert!(swipes(&r.take()).is_empty(), "off: nothing is sent");
}

#[test]
fn a_vertical_dominant_or_diagonal_swipe_is_ignored() {
    let mut r = Rig::new();
    r.cfg = swipe_cfg(3);
    drag(&mut r, 3, 3000, 6000, 12);
    assert!(swipes(&r.take()).is_empty(), "mostly vertical");
    r.lift(16, &[0, 1, 2]);
    r.take();
    drag(&mut r, 3, 4000, 3000, 12);
    assert!(swipes(&r.take()).is_empty(), "a diagonal is not sideways enough");
    r.lift(16, &[0, 1, 2]);
    r.take();
    // up first, then sideways: the touch was a scroll and stays one
    drag(&mut r, 3, 0, 5000, 10);
    for i in 1..=10 {
        fingers(&mut r, 16, 3, 500 * i, 5000);
    }
    assert!(swipes(&r.take()).is_empty(), "a vertical start rules the touch out");
}

/// KI-4071: fingers settling (a drift of a few percent of the width) and a flickering extra contact must not rule the sweep out for the rest of
/// the touch; a real scroll (a long vertical travel) still does.
#[test]
fn a_settling_drift_does_not_rule_the_sweep_out_but_a_long_vertical_travel_does() {
    let mut r = Rig::new();
    r.cfg = swipe_cfg(3);
    fingers(&mut r, 0, 3, 0, 0);
    fingers(&mut r, 50, 3, 0, 0);
    for k in 1..=6 {
        fingers(&mut r, 16, 3, 0, 100 * k); // down 600 units = 4.5 % of the width
    }
    for i in 1..=12 {
        fingers(&mut r, 16, 3, -4000 * i / 12, 600);
    }
    assert_eq!(swipes(&r.take()), vec![false], "the sweep after a settling drift turns the page");
    r.lift(16, &[0, 1, 2]);
    r.take();
    fingers(&mut r, 0, 3, 0, 0);
    fingers(&mut r, 50, 3, 0, 0);
    for k in 1..=8 {
        fingers(&mut r, 16, 3, 0, 700 * k); // a real scroll: 5600 units = 42 %
    }
    for i in 1..=12 {
        fingers(&mut r, 16, 3, -4000 * i / 12, 5600);
    }
    assert!(swipes(&r.take()).is_empty(), "a long vertical travel is a scroll for good");
}

#[test]
fn a_flickering_extra_contact_does_not_rule_the_sweep_out() {
    let mut r = Rig::new();
    r.cfg = swipe_cfg(3);
    fingers(&mut r, 0, 3, 0, 0);
    fingers(&mut r, 50, 3, 0, 0);
    let mut four: Vec<_> = (0..3).map(|i| (i as i32, i as i32 + 1, 1000 + 900 * i as i32, 3000, 600)).collect();
    four.push((3, 4, 4000, 5000, 600));
    r.frame(16, &four);
    r.frame(16, &four);
    r.lift(16, &[3]);
    r.take();
    for i in 1..=12 {
        fingers(&mut r, 16, 3, -4000 * i / 12, 0);
    }
    assert_eq!(swipes(&r.take()), vec![false], "the extra contact was gone: the sweep turns the page");
    // a real four-finger gesture (the extra contact stays) is not a swipe
    r.lift(16, &[0, 1, 2]);
    r.take();
    drag(&mut r, 4, -4000, 0, 12);
    assert!(swipes(&r.take()).is_empty(), "four fingers are another gesture");
}

#[test]
fn two_finger_scrolling_up_and_down_never_swipes_and_still_scrolls() {
    let mut r = Rig::new();
    r.cfg = swipe_cfg(2);
    drag(&mut r, 2, 300, 5000, 12);
    let o = r.take();
    assert!(swipes(&o).is_empty());
    assert!(o.iter().any(|p| matches!(p, PadOut::Scroll(_))), "the scroll goes on as before: {o:?}");
}

#[test]
fn a_short_sideways_movement_is_not_a_swipe() {
    let mut r = Rig::new();
    r.cfg = swipe_cfg(3);
    drag(&mut r, 3, 1200, 0, 10);
    assert!(swipes(&r.take()).is_empty());
}

// ---- sideways two-finger scroll (F-KBD-9985): the same engine as the vertical one, the axis decided once per gesture

fn scroll_x_sum(o: &[PadOut]) -> f32 {
    o.iter().map(|p| if let PadOut::ScrollX(n) = p { *n } else { 0.0 }).sum()
}
fn scroll_y_sum(o: &[PadOut]) -> f32 {
    o.iter().map(|p| if let PadOut::Scroll(n) = p { *n } else { 0.0 }).sum()
}

#[test]
fn two_fingers_moving_sideways_give_a_sideways_scroll_in_pad_widths_and_the_lift_ends_it() {
    let one = |dir: i32| {
        let mut r = Rig::new();
        drag(&mut r, 2, dir * 1000, 0, 10);
        let o = r.take();
        assert_eq!(moves(&o), (0, 0), "two fingers never move the pointer");
        assert_eq!(scroll_y_sum(&o), 0.0, "a sideways gesture sends no vertical scroll: {o:?}");
        assert!(!o.contains(&PadOut::ScrollEnd), "still scrolling");
        r.lift(16, &[0, 1]);
        assert!(r.take().contains(&PadOut::ScrollEnd), "the lift ends the scroll");
        scroll_x_sum(&o)
    };
    // 1000 units = 7.5 % of the pad's width, positive = the fingers moved right (the engine applies direction and speed)
    assert!((one(1) - 0.075).abs() < 0.002, "{}", one(1));
    assert!((one(-1) + 0.075).abs() < 0.002);
}

#[test]
fn the_axis_is_decided_once_a_vertical_scroll_with_a_sideways_wobble_stays_vertical() {
    let mut r = Rig::new();
    // up and down first, then a long sideways drift: the gesture was vertical and stays so
    drag(&mut r, 2, 0, 3000, 8);
    for i in 1..=10 {
        fingers(&mut r, 16, 2, 400 * i, 3000);
    }
    let o = r.take();
    assert_eq!(scroll_x_sum(&o), 0.0, "no sideways scroll in a vertical gesture: {o:?}");
    assert!(scroll_y_sum(&o) > 0.0);
    r.lift(16, &[0, 1]);
    r.take();
    // and the other way round: sideways first, then a vertical drift stays sideways
    drag(&mut r, 2, 3000, 0, 8);
    for i in 1..=10 {
        fingers(&mut r, 16, 2, 3000, 400 * i);
    }
    let o = r.take();
    assert_eq!(scroll_y_sum(&o), 0.0, "no vertical scroll in a sideways gesture: {o:?}");
    assert!(scroll_x_sum(&o) > 0.0);
}

#[test]
fn a_slightly_diagonal_vertical_scroll_is_vertical_and_a_resting_pair_sends_nothing() {
    let mut r = Rig::new();
    drag(&mut r, 2, 300, 5000, 12);
    let o = r.take();
    assert_eq!(scroll_x_sum(&o), 0.0, "{o:?}");
    assert!(scroll_y_sum(&o) > 0.0);
    r.lift(16, &[0, 1]);
    r.take();
    drag(&mut r, 2, 20, 20, 4);
    assert!(r.take().is_empty(), "wobble under the slop is nothing");
}

#[test]
fn the_home_swipe_keeps_working_beside_the_sideways_scroll() {
    // three fingers: a swipe and no scroll at all, as before
    let mut r = Rig::new();
    r.cfg = swipe_cfg(3);
    drag(&mut r, 3, 4000, 100, 10);
    let o = r.take();
    assert_eq!(swipes(&o), vec![true]);
    assert_eq!(scroll_x_sum(&o), 0.0);
    r.lift(16, &[0, 1, 2]);
    r.take();
    // two fingers chosen: the swipe is sent once, and the apps' sideways scroll goes on beside it
    r.cfg = swipe_cfg(2);
    drag(&mut r, 2, -4000, 0, 10);
    let o = r.take();
    assert_eq!(swipes(&o), vec![false], "{o:?}");
    assert!(scroll_x_sum(&o) < 0.0, "{o:?}");
}

// ---- the pointer keeps still while two or more fingers are on the pad (owner 2026-12-04, Lenovo Legion Pro 5)

/// Two fingers sweep, then the lifts are uneven: the finger left on the pad must not drag the pointer.
#[test]
fn a_sweep_never_moves_the_pointer_even_when_the_fingers_lift_one_after_the_other() {
    for n in [2usize, 3] {
        let mut r = Rig::new();
        r.cfg = swipe_cfg(n as u8);
        drag(&mut r, n, 5000, 100, 12);
        // the fingers lift one at a time while the last ones are still travelling sideways
        for left in (1..n).rev() {
            let f: Vec<_> = (0..left).map(|i| (i as i32, i as i32 + 1, 1000 + 900 * i as i32 + 5000 + 400 * (n - left) as i32, 3100, 600)).collect();
            r.lift(16, &[left as i32]);
            r.frame(16, &f);
            r.frame(16, &f.iter().map(|&(s, id, x, y, m)| (s, id, x + 300, y, m)).collect::<Vec<_>>());
            r.frame(16, &f.iter().map(|&(s, id, x, y, m)| (s, id, x + 600, y, m)).collect::<Vec<_>>());
        }
        assert_eq!(moves(&r.take()), (0, 0), "{n}-finger sweep: the pointer stays where it was");
    }
}

#[test]
fn the_second_finger_landing_mid_motion_makes_no_jump_and_nothing_moves_afterwards() {
    let mut r = Rig::new();
    r.frame(0, &[(0, 1, 1000, 3000, 600)]);
    r.frame(50, &[(0, 1, 1000, 3000, 600)]);
    for i in 1..=4 {
        r.frame(16, &[(0, 1, 1000 + i * 300, 3000, 600)]);
    }
    let before = moves(&r.take());
    assert!(before.0 > 0, "one finger moves the pointer");
    // the second finger lands while the first is still moving
    r.frame(16, &[(0, 1, 2500, 3000, 600), (1, 2, 4000, 3000, 600)]);
    assert_eq!(moves(&r.take()), (0, 0), "no motion on the frame the second finger lands");
    for i in 1..=6 {
        r.frame(16, &[(0, 1, 2500 + i * 300, 3000, 600), (1, 2, 4000 + i * 300, 3000, 600)]);
    }
    // one of them lifts, the other carries on
    r.lift(16, &[1]);
    for i in 7..=12 {
        r.frame(16, &[(0, 1, 2500 + i * 300, 3000, 600)]);
    }
    assert_eq!(moves(&r.take()), (0, 0), "still frozen until every finger is up");
}

#[test]
fn the_pointer_moves_again_after_every_finger_is_up_and_a_short_quiet_period() {
    let mut r = Rig::new();
    drag(&mut r, 2, 3000, 0, 8);
    r.lift(16, &[0, 1]);
    r.take();
    // a single finger straight away (inside the quiet period) does not move the pointer
    r.frame(30, &[(0, 7, 1000, 3000, 600)]);
    r.frame(50, &[(0, 7, 1000, 3000, 600)]);
    for i in 1..=4 {
        r.frame(16, &[(0, 7, 1000 + i * 300, 3000, 600)]);
    }
    assert_eq!(moves(&r.take()), (0, 0), "inside the quiet period");
    r.lift(16, &[0]);
    r.take();
    r.now += POINTER_QUIET_MS + 50;
    r.frame(0, &[(0, 8, 1000, 3000, 600)]);
    r.frame(50, &[(0, 8, 1000, 3000, 600)]);
    for i in 1..=4 {
        r.frame(16, &[(0, 8, 1000 + i * 300, 3000, 600)]);
    }
    assert!(moves(&r.take()).0 > 0, "after the quiet period one finger moves the pointer as before");
}

/// Through the input state: the cursor does not change during a sweep and a tap after it clicks where the pointer was.
#[test]
fn a_tap_after_a_sweep_lands_where_the_pointer_was() {
    use crate::input::InputState;
    use crate::ui::Event;
    let _shared = iyakki_testkit::process_lock(iyakki_testkit::names::INPUT); // pad settings are process-wide
    let mut st = InputState::new(1920, 1080);
    let t = std::cell::Cell::new(1000u64);
    let mut ev: Vec<Event> = Vec::new();
    let mut send = |st: &mut InputState, ev: &mut Vec<Event>, ms: u64, f: &[(i32, i32, i32, i32)]| {
        t.set(t.get() + ms);
        for &(slot, id, x, y) in f {
            for (c, v) in [(ABS_MT_SLOT, slot), (ABS_MT_TRACKING_ID, id)] {
                ev.extend(st.feed_pad_at(Raw { typ: EV_ABS, code: c, value: v }, &PAD, t.get()));
            }
            if id >= 0 {
                for (c, v) in [(ABS_MT_POSITION_X, x), (ABS_MT_POSITION_Y, y), (ABS_MT_TOUCH_MAJOR, 600)] {
                    ev.extend(st.feed_pad_at(Raw { typ: EV_ABS, code: c, value: v }, &PAD, t.get()));
                }
            }
        }
        ev.extend(st.feed_pad_at(Raw { typ: EV_SYN, code: SYN_REPORT, value: 0 }, &PAD, t.get()));
    };
    let two = |dx: i32| [(0, 1, 1000 + dx, 3000), (1, 2, 3000 + dx, 3000)];
    send(&mut st, &mut ev, 0, &two(0));
    send(&mut st, &mut ev, 50, &two(0));
    let at = (st.x, st.y);
    for i in 1..=10 {
        send(&mut st, &mut ev, 16, &two(i * 500));
    }
    send(&mut st, &mut ev, 16, &[(1, -1, 0, 0)]);
    send(&mut st, &mut ev, 16, &[(0, 1, 7000, 3000)]);
    send(&mut st, &mut ev, 16, &[(0, -1, 0, 0)]);
    assert_eq!((st.x, st.y), at, "the cursor did not move during the sweep");
    assert!(!ev.iter().any(|e| matches!(e, Event::MouseMove(..))), "{ev:?}");
    // a tap after the quiet period
    t.set(t.get() + 600);
    ev.clear();
    send(&mut st, &mut ev, 0, &[(0, 5, 2000, 2000)]);
    send(&mut st, &mut ev, 60, &[(0, 5, 2000, 2000)]);
    send(&mut st, &mut ev, 40, &[(0, -1, 0, 0)]);
    // (the two fingers scrolled sideways: the new touch is announced first, as a scroll step of nothing; KI-4810)
    assert_eq!(ev, vec![Event::ScrollPxX(crate::input::SIDE_NEW_TOUCH), Event::MouseDown(at.0, at.1), Event::MouseUp(at.0, at.1)]);
}

// ---- back and forth without lifting, and again after a lift, with no click between (owner 2026-12-06: "for the next sweep I have to click on Home")

/// Fingers keep moving to `(dx, dy)` from where they landed, in `steps` equal frames starting at `from`.
fn glide(r: &mut Rig, n: usize, from: i32, to: i32, steps: i32) {
    for i in 1..=steps {
        fingers(r, 16, n, from + (to - from) * i / steps, 100);
    }
}

#[test]
fn sweeping_right_then_left_then_right_with_the_fingers_never_lifted_turns_the_page_each_time() {
    for n in [2usize, 3] {
        let mut r = Rig::new();
        r.cfg = swipe_cfg(n as u8);
        fingers(&mut r, 0, n, 0, 100);
        fingers(&mut r, 50, n, 0, 100);
        glide(&mut r, n, 0, 4000, 10);
        assert_eq!(swipes(&r.take()), vec![true], "{n} fingers: first sweep right");
        glide(&mut r, n, 4000, 5000, 3); // carrying on the same way: still the same page
        assert!(swipes(&r.take()).is_empty(), "{n} fingers: carrying on is not another page");
        glide(&mut r, n, 5000, 800, 12);
        assert_eq!(swipes(&r.take()), vec![false], "{n} fingers: back left without lifting");
        glide(&mut r, n, 800, 5000, 12);
        assert_eq!(swipes(&r.take()), vec![true], "{n} fingers: right again without lifting");
        assert_eq!(moves(&r.out), (0, 0), "the pointer stayed frozen the whole time");
        // lifted: the pointer moves again once the quiet time is over
        r.lift(16, &(0..n as i32).collect::<Vec<_>>());
        r.take();
        r.frame(300, &[(0, 20, 1000, 3000, 600)]);
        r.frame(60, &[(0, 20, 1000, 3000, 600)]);
        r.frame(16, &[(0, 20, 1600, 3000, 600)]);
        assert!(moves(&r.take()).0 > 0, "after lifting the pointer follows one finger again");
    }
}

#[test]
fn a_short_wobble_back_after_a_sweep_is_not_another_page() {
    let mut r = Rig::new();
    r.cfg = swipe_cfg(3);
    fingers(&mut r, 0, 3, 0, 100);
    fingers(&mut r, 50, 3, 0, 100);
    glide(&mut r, 3, 0, 4000, 10);
    r.take();
    glide(&mut r, 3, 4000, 3500, 4); // fingers relax a little: well under the swipe distance
    assert!(swipes(&r.take()).is_empty());
}

#[test]
fn sweeping_lifting_and_sweeping_again_needs_no_click_between_even_with_uneven_lifts() {
    for n in [2usize, 3] {
        let mut r = Rig::new();
        r.cfg = swipe_cfg(n as u8);
        let all: Vec<i32> = (0..n as i32).collect();
        for (round, (dx, back)) in [(4000, true), (-4000, false), (4000, true), (-4000, false)].into_iter().enumerate() {
            drag(&mut r, n, dx, 100, 10);
            assert_eq!(swipes(&r.take()), vec![back], "{n} fingers, sweep {round}");
            // the fingers lift one after the other; the last one lingers a moment
            for s in all.iter().skip(1) {
                r.lift(16, &[*s]);
            }
            r.frame(40, &[(0, 1, 1000 + dx, 3100, 600)]);
            r.lift(16, &[0]);
            assert_eq!(moves(&r.take()), (0, 0), "{n} fingers, sweep {round}: the pointer stays still");
            r.now += 20; // the next sweep follows almost at once
        }
    }
}

// ---- KI-4810: a new touch is a new gesture; the leftovers of a sweep do not scroll; the sweep trace

#[test]
fn a_new_touch_after_a_sideways_scroll_is_announced_once_and_a_touch_after_anything_else_is_not() {
    let mut r = Rig::new();
    // two fingers scroll sideways, lift
    drag(&mut r, 2, 2000, 0, 8);
    let o = r.take();
    assert!(scroll_x_sum(&o) > 0.0 && !o.contains(&PadOut::ScrollStart), "the first touch of all announces nothing: {o:?}");
    r.lift(16, &[0, 1]);
    assert!(r.take().contains(&PadOut::ScrollEnd));
    // the next touch, whatever it is (here one finger), begins with the announcement, in its very first frame
    r.frame(30, &[(0, 31, 1000, 3000, 600)]);
    assert_eq!(r.take(), vec![PadOut::ScrollStart]);
    r.frame(60, &[(0, 31, 1300, 3000, 600)]);
    r.lift(16, &[0]);
    assert!(!r.take().contains(&PadOut::ScrollStart), "once");
    // a touch after a pointer move or a vertical scroll announces nothing
    r.frame(30, &[(0, 32, 1000, 3000, 600)]);
    assert!(r.take().is_empty());
    r.lift(16, &[0]);
    drag(&mut r, 2, 0, 1500, 8);
    r.lift(16, &[0, 1]);
    r.take();
    r.frame(30, &[(0, 33, 1000, 3000, 600)]);
    assert!(r.take().is_empty(), "a vertical scroll before: nothing to end");
}

#[test]
fn a_third_finger_landing_on_a_scroll_ends_it_without_momentum_and_a_lift_ends_it_with() {
    let mut r = Rig::new();
    r.cfg = swipe_cfg(3);
    drag(&mut r, 2, 1500, 0, 6);
    assert!(scroll_x_sum(&r.take()) > 0.0);
    fingers(&mut r, 16, 3, 1500, 0);
    let o = r.take();
    assert!(o.contains(&PadOut::ScrollCancel) && !o.contains(&PadOut::ScrollEnd), "{o:?}");
}

#[test]
fn the_two_fingers_left_when_a_sweep_of_three_lifts_unevenly_do_not_scroll() {
    let mut r = Rig::new();
    r.cfg = swipe_cfg(3);
    drag(&mut r, 3, 4000, 0, 10);
    assert_eq!(swipes(&r.take()), vec![true]);
    // one finger lifts, the other two keep gliding for four frames, then they lift one by one
    r.lift(8, &[2]);
    for k in 1..=4 {
        r.frame(8, &[(0, 1, 1000 + 4000 + 300 * k, 3000, 600), (1, 2, 1900 + 4000 + 300 * k, 3000, 600)]);
    }
    r.lift(8, &[1]);
    r.lift(8, &[0]);
    let o = r.take();
    assert_eq!(scroll_x_sum(&o), 0.0, "{o:?}");
    assert!(!o.iter().any(|p| matches!(p, PadOut::ScrollX(_) | PadOut::Scroll(_) | PadOut::ScrollEnd | PadOut::ScrollStart | PadOut::Swipe { .. })), "{o:?}");
    // with two fingers chosen for the sweep, the apps' sideways scroll goes on beside it as before
    let mut r = Rig::new();
    r.cfg = swipe_cfg(2);
    drag(&mut r, 2, -4000, 0, 10);
    let o = r.take();
    assert_eq!(swipes(&o), vec![false]);
    assert!(scroll_x_sum(&o) < 0.0);
}

fn notes(r: &mut Rig) -> Vec<PadNote> {
    r.pad.take_notes()
}

#[test]
fn the_trace_says_a_sweep_was_sent_with_its_fingers_direction_travel_and_states() {
    let mut r = Rig::new();
    r.cfg = swipe_cfg(3);
    drag(&mut r, 3, 4000, 100, 10);
    let n = notes(&mut r);
    assert_eq!(n.len(), 1, "{n:?}");
    assert_eq!((n[0].fingers, n[0].right, n[0].ignored.clone()), (3, Some(true), None));
    assert!((18..=30).contains(&n[0].travel_pct), "the travel when the sweep was decided, in percent of the pad: {}", n[0].travel_pct);
    assert_eq!(n[0].states, vec!["idle", "settling", "swiping"]);
    // carrying on the same way without a lift is said once per sweep distance, with why
    glide(&mut r, 3, 4000, 7500, 10);
    let n = notes(&mut r);
    assert_eq!(n.len(), 1, "{n:?}");
    assert!(n[0].ignored.as_deref().unwrap().starts_with("the fingers have not all lifted since this touch turned the page the same way"), "{n:?}");
    r.lift(16, &[0, 1, 2]);
    assert!(notes(&mut r).is_empty(), "a touch that sent its sweep says nothing more when it ends");
}

#[test]
fn the_trace_says_why_a_touch_of_several_fingers_sent_no_sweep() {
    let why = |r: &mut Rig| notes(r).pop().and_then(|n| n.ignored).unwrap_or_default();
    // too short
    let mut r = Rig::new();
    r.cfg = swipe_cfg(3);
    drag(&mut r, 3, 1300, 0, 6);
    r.lift(16, &[0, 1, 2]);
    let w = why(&mut r);
    assert!(w.starts_with("too short: 10% of the pad with 3 fingers counted, a sweep needs 18%"), "{w}");
    // only two of the three fingers were counted
    let mut r = Rig::new();
    r.cfg = swipe_cfg(3);
    drag(&mut r, 2, 4000, 0, 10);
    r.lift(16, &[0, 1]);
    let n = notes(&mut r);
    assert_eq!((n[0].fingers, n[0].right, n[0].travel_pct), (2, Some(true), 30), "{n:?}");
    assert!(n[0].ignored.as_deref().unwrap().starts_with("the pad counted 2 finger(s) at most, never the 3 a sweep is set to (two fingers scroll"), "{n:?}");
    assert_eq!(n[0].states, vec!["idle", "settling", "resting", "scrolling", "idle"]);
    // a contact left out as a palm is said
    let mut r = Rig::new();
    r.cfg = swipe_cfg(3);
    for (ms, dx) in [(0, 0), (50, 0), (16, 1000), (16, 2000), (16, 3000)] {
        r.frame(ms, &[(0, 1, 1000 + dx, 3000, 600), (1, 2, 3000 + dx, 3000, 600), (2, 3, 5000 + dx, 3000, 4000)]);
    }
    r.lift(16, &[0, 1, 2]);
    let w = why(&mut r);
    assert!(w.contains("never the 3 a sweep is set to") && w.contains("1 more contact(s) were left out as a palm"), "{w}");
    // up and down: a scroll
    let mut r = Rig::new();
    r.cfg = swipe_cfg(3);
    drag(&mut r, 3, 200, 3000, 10);
    r.lift(16, &[0, 1, 2]);
    let w = why(&mut r);
    assert!(w.starts_with("it went up or down"), "{w}");
    // the sweep switched off
    let mut r = Rig::new();
    drag(&mut r, 3, 4000, 0, 10);
    r.lift(16, &[0, 1, 2]);
    let w = why(&mut r);
    assert!(w.starts_with("sweeping between groups is off for the pad"), "{w}");
    // an everyday vertical two-finger scroll is not written down, nor a single finger
    let mut r = Rig::new();
    r.cfg = swipe_cfg(3);
    drag(&mut r, 2, 0, 2500, 10);
    r.lift(16, &[0, 1]);
    drag(&mut r, 1, 3000, 0, 10);
    r.lift(16, &[0]);
    assert!(notes(&mut r).is_empty());
}
