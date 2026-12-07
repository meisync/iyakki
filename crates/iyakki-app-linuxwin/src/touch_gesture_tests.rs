//! F-SDK-963: a long press and a pinch on a touch screen reach the program (a right click, and Control with the wheel).

use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Gesture, Phase, UiEvent};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::linuxwin::{MemLinuxWin, Sent};
use iyakki_ui_sdk::list::Op;
use iyakki_ui_sdk::look::Look;

use super::{LinuxWinApp, ID, KEYSYM_CTRL};

fn running(mem: &MemLinuxWin) -> Host<LinuxWinApp> {
    let mut h = Host::new(LinuxWinApp::new(Box::new(mem.clone())), Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    let l = h.record();
    let (x, y) = l
        .ops
        .iter()
        .find_map(|o| if let Op::Hit(r, hit) = o { (hit.name == "Start").then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None })
        .expect("a Start button");
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
    h.record();
    h.tick(100);
    mem.paint(0, 100, 60, [10, 20, 30]);
    h.record();
    h.tick(200);
    assert!(h.app.running());
    h
}

fn gesture(h: &mut Host<LinuxWinApp>, g: Gesture) {
    h.event(&UiEvent::Gesture(g));
}

#[test]
fn a_long_press_is_a_right_click_at_the_place_and_only_inside_the_picture() {
    let mem = MemLinuxWin::new();
    let mut h = running(&mem);
    let v = h.app.view_rect();
    let n = mem.sent(0).len();
    gesture(&mut h, Gesture::LongPress { x: v.x + 7.0, y: v.y + 9.0 });
    assert_eq!(&mem.sent(0)[n..], &[Sent::Pointer(7, 9, 0), Sent::Pointer(7, 9, 4), Sent::Pointer(7, 9, 0)]);
    let n = mem.sent(0).len();
    gesture(&mut h, Gesture::LongPress { x: v.x - 20.0, y: v.y + 9.0 });
    assert_eq!(mem.sent(0).len(), n, "a press outside the picture is not sent");
}

#[test]
fn a_pinch_is_control_and_the_wheel_one_notch_for_each_step_and_it_never_leaves_control_held() {
    let mem = MemLinuxWin::new();
    let mut h = running(&mem);
    let v = h.app.view_rect();
    let (x, y) = (v.x + 10.0, v.y + 12.0);
    let n = mem.sent(0).len();
    gesture(&mut h, Gesture::Pinch { scale: 1.1, x, y });
    assert_eq!(mem.sent(0).len(), n, "less than one step sends nothing");
    gesture(&mut h, Gesture::Pinch { scale: 1.45, x, y });
    let sent = mem.sent(0)[n..].to_vec();
    assert_eq!(sent.first(), Some(&Sent::Key(true, KEYSYM_CTRL)));
    assert_eq!(sent.last(), Some(&Sent::Key(false, KEYSYM_CTRL)), "control is let go");
    let ups = sent.iter().filter(|s| **s == Sent::Pointer(10, 12, 8)).count();
    assert_eq!(ups, 2, "from 1.0 to 1.45 is two steps of 0.2: {sent:?}");
    // the same scale again adds nothing; coming back down turns the wheel the other way
    let n = mem.sent(0).len();
    gesture(&mut h, Gesture::Pinch { scale: 1.45, x, y });
    assert_eq!(mem.sent(0).len(), n);
    gesture(&mut h, Gesture::Pinch { scale: 0.9, x, y });
    let down = mem.sent(0)[n..].iter().filter(|s| **s == Sent::Pointer(10, 12, 16)).count();
    assert!(down >= 2, "{:?}", &mem.sent(0)[n..]);
    gesture(&mut h, Gesture::PinchEnd { scale: 0.9 });
    // a new pinch starts from 1.0 again
    let n = mem.sent(0).len();
    gesture(&mut h, Gesture::Pinch { scale: 1.1, x, y });
    assert_eq!(mem.sent(0).len(), n);
}

#[test]
fn gestures_on_the_program_list_do_what_they_did_and_a_tap_or_swipe_is_not_forwarded() {
    let mem = MemLinuxWin::new();
    let mut h = running(&mem);
    let v = h.app.view_rect();
    let n = mem.sent(0).len();
    gesture(&mut h, Gesture::Tap { x: v.x + 3.0, y: v.y + 3.0 });
    gesture(&mut h, Gesture::Swipe(iyakki_ui_sdk::event::Dir::Left));
    gesture(&mut h, Gesture::Drag { dx: 4.0, dy: 4.0 });
    assert_eq!(mem.sent(0).len(), n, "the pointer events already carry a tap and a drag");
}
