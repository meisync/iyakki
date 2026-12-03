//! F-SDK-814, second slice (2026-12-02, lane C): the hover veil eases in over the host clock (it used to appear at once). The host remembers when the
//! pointer came over the control it is over (`Hover::since_ms`) and tells the widgets (`PointerState::hover_ms`); `widgets::state_layer` grows the
//! hover veil over the skin's fast motion time. Written before the code (TDD-RULE). To remove: delete this file and its `mod` line in lib.rs, the two
//! fields `hover_ms` and `since_ms` and the easing lines in `state_layer`.

use crate::canvas::{Canvas, Hit, Role};
use crate::desktop::{Arrangement, MemDock, MemWallpaper};
use crate::event::Phase;
use crate::geom::Rect;
use crate::host::Host;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::look::Look;
use crate::size::{Metrics, PointerState};
use crate::skin::Skin;
use crate::skins::{self, MATERIAL_FLAVOURS};
use crate::tokens::Tokens;
use crate::widgets;
use iyakki_uikit::look::Motion;

fn flavour(key: &str) -> Look {
    skins::shipped().into_iter().find(|(k, _)| k == key).unwrap_or_else(|| panic!("{key} is shipped")).1.unwrap_or_else(|p| panic!("{key}: {p:?}")).look
}

/// The veil of a layer drawn over a 50 by 30 control with the action 7, at the pointer state given.
fn veil_alpha(look: &Look, p: PointerState) -> Option<u8> {
    let m = Metrics::new(420.0, 300.0, 1.0, 1.0, false).with_tokens(Tokens::of(look)).with_skin(Skin::of(look)).with_pointer(p);
    let mut c = ListCanvas::new(420.0, 300.0);
    widgets::state_layer(&mut c, &look.theme, &m, Rect::new(0.0, 0.0, 50.0, 30.0), 6.0, 7, look.theme.text, false);
    let d: DisplayList = c.finish();
    d.ops.iter().find_map(|o| if let Op::RoundRect(_, _, col) = o { Some(col[3]) } else { None })
}

fn over(since: Option<u64>, now: u64) -> PointerState {
    PointerState { hover: Some(7), hover_ms: since, now_ms: now, ..PointerState::default() }
}

#[test]
fn the_hover_veil_grows_from_nothing_to_the_skin_strength_over_the_fast_motion_time() {
    for k in MATERIAL_FLAVOURS {
        let look = flavour(k);
        let dur = u64::from(crate::tokens::Tokens::of(&look).duration_ms(crate::tokens::Speed::Fast));
        assert!(dur >= 2, "{k}: the skin has a fast motion time");
        assert_eq!(veil_alpha(&look, over(Some(1000), 1000)), None, "{k}: nothing at the first instant");
        let mid = veil_alpha(&look, over(Some(1000), 1000 + dur / 2)).unwrap_or(0);
        assert!(mid > 0 && mid < 20, "{k}: part way, {mid}");
        assert_eq!(veil_alpha(&look, over(Some(1000), 1000 + dur)), Some(20), "{k}: 8 percent of 255 when the time is up");
        assert_eq!(veil_alpha(&look, over(Some(1000), 9000)), Some(20), "{k}: and it stays");
    }
}

#[test]
fn a_host_that_does_not_say_when_the_hover_began_keeps_the_veil_at_once_as_before() {
    let look = flavour("material-light");
    assert_eq!(veil_alpha(&look, over(None, 5)), Some(20));
}

#[test]
fn reduced_motion_shows_the_whole_veil_at_once() {
    let mut look = flavour("material-light");
    look.motion = Motion::Reduced;
    assert_eq!(veil_alpha(&look, over(Some(1000), 1000)), Some(20));
}

#[test]
fn the_classic_skin_still_draws_no_veil() {
    assert_eq!(veil_alpha(&Look::default(), over(Some(1000), 1500)), None);
}

struct Pad;
impl crate::app::UiApp for Pad {
    fn id(&self) -> &'static str {
        "pad"
    }
    fn title(&self) -> String {
        "Pad".into()
    }
    fn event(&mut self, _: &crate::event::UiEvent, _: &mut crate::cx::UiCx) -> crate::app::Flow {
        crate::app::Flow::Stay
    }
    fn view(&mut self, c: &mut dyn Canvas, _: &crate::cx::UiCx) {
        c.hit(Rect::new(10.0, 10.0, 100.0, 40.0), Hit::new(2, "First", Role::Button));
        c.hit(Rect::new(10.0, 60.0, 100.0, 40.0), Hit::new(3, "Second", Role::Button));
    }
}

#[test]
fn the_host_stamps_the_clock_when_the_pointer_comes_over_a_control_and_keeps_it_while_it_stays() {
    let mut h = Host::new(Pad, flavour("material-light"), Arrangement::single(400, 200), Box::new(MemDock::knowing(&[])), Box::new(MemWallpaper::default()));
    h.record();
    h.tick(500);
    h.mouse(20.0, 20.0, Phase::Move, 500);
    assert_eq!((h.hover().action, h.hover().since_ms), (Some(2), 500));
    h.tick(700);
    h.mouse(40.0, 30.0, Phase::Move, 700);
    assert_eq!(h.hover().since_ms, 500, "moving inside the same control does not start it again");
    h.tick(900);
    h.mouse(20.0, 70.0, Phase::Move, 900);
    assert_eq!((h.hover().action, h.hover().since_ms), (Some(3), 900), "another control starts again");
}

// ---- F-SDK-814, third slice (2026-12-02, lane M1): the veil fades out when the pointer leaves, and a control the keyboard walk is on has the focus veil.
// Written before the code (TDD-RULE). To remove: this block, the fields `left`, `left_ms`, `focus` of `Hover` and `PointerState` and their lines in
// `state_layer`, `Host::set_hover_action` and `Host::draw`.

fn left(since: u64, now: u64) -> PointerState {
    PointerState { hover: None, left: Some(7), left_ms: since, now_ms: now, ..PointerState::default() }
}

#[test]
fn the_hover_veil_fades_out_over_the_fast_motion_time_after_the_pointer_left() {
    for k in MATERIAL_FLAVOURS {
        let look = flavour(k);
        let dur = u64::from(crate::tokens::Tokens::of(&look).duration_ms(crate::tokens::Speed::Fast));
        assert_eq!(veil_alpha(&look, left(1000, 1000)), Some(20), "{k}: whole at the first instant after leaving");
        let mid = veil_alpha(&look, left(1000, 1000 + dur / 2)).unwrap_or(0);
        assert!(mid > 0 && mid < 20, "{k}: part way, {mid}");
        assert_eq!(veil_alpha(&look, left(1000, 1000 + dur)), None, "{k}: gone when the time is up");
        assert_eq!(veil_alpha(&look, left(1000, 9000)), None, "{k}: and it stays gone");
    }
}

#[test]
fn a_control_that_was_left_is_the_only_one_that_fades_and_no_motion_means_no_fade() {
    let look = flavour("material-light");
    let other = PointerState { hover: None, left: Some(8), left_ms: 1000, now_ms: 1000, ..PointerState::default() };
    assert_eq!(veil_alpha(&look, other), None, "another control was left");
    let mut reduced = flavour("material-light");
    reduced.motion = Motion::Reduced;
    assert_eq!(veil_alpha(&reduced, left(1000, 1000)), None, "reduced motion: gone at once");
    assert_eq!(veil_alpha(&Look::default(), left(1000, 1000)), None, "the classic skin has no layers");
}

#[test]
fn the_control_the_keyboard_walk_is_on_has_the_focus_veil_without_the_caller_saying_so() {
    let look = flavour("material-light");
    let focused = PointerState { focus: Some(7), ..PointerState::default() };
    let a = veil_alpha(&look, focused);
    assert!(a.is_some_and(|a| a > 0), "{a:?}");
    let elsewhere = PointerState { focus: Some(9), ..PointerState::default() };
    assert_eq!(veil_alpha(&look, elsewhere), None);
}

/// An app that says its tick changes nothing (the shell then draws it at the slow net): the veil of a control the pointer came over or left must still be
/// drawn frame by frame while it eases, so the host is not quiet for the motion time after the pointer crossed a control's edge.
struct StillPad;
impl crate::app::UiApp for StillPad {
    fn id(&self) -> &'static str {
        "still"
    }
    fn title(&self) -> String {
        "Still".into()
    }
    fn event(&mut self, _: &crate::event::UiEvent, _: &mut crate::cx::UiCx) -> crate::app::Flow {
        crate::app::Flow::Stay
    }
    fn view(&mut self, c: &mut dyn Canvas, _: &crate::cx::UiCx) {
        c.hit(Rect::new(10.0, 10.0, 100.0, 40.0), Hit::new(2, "First", Role::Button));
    }
    fn changed_by_tick(&self) -> bool {
        false
    }
}

#[test]
fn the_host_is_not_quiet_while_a_veil_eases_after_the_pointer_crossed_a_controls_edge() {
    let mut h = Host::new(StillPad, flavour("material-light"), Arrangement::single(400, 200), Box::new(MemDock::knowing(&[])), Box::new(MemWallpaper::default()));
    h.record();
    h.tick(100);
    assert!(h.quiet(), "nothing moves: quiet");
    h.tick(500);
    h.mouse(20.0, 20.0, Phase::Move, 500);
    h.tick(550);
    assert!(!h.quiet(), "the pointer came over the control a moment ago: the veil grows, frames are wanted");
    h.tick(2000);
    assert!(h.quiet(), "long after: quiet again");
    h.tick(2100);
    h.mouse(20.0, 120.0, Phase::Move, 2100);
    h.tick(2150);
    assert!(!h.quiet(), "the pointer left: the veil fades, frames are wanted");
    h.tick(4000);
    assert!(h.quiet());
}

#[test]
fn the_host_remembers_the_control_the_pointer_left_and_when() {
    let mut h = Host::new(Pad, flavour("material-light"), Arrangement::single(400, 200), Box::new(MemDock::knowing(&[])), Box::new(MemWallpaper::default()));
    h.record();
    h.tick(500);
    h.mouse(20.0, 20.0, Phase::Move, 500);
    h.tick(700);
    h.mouse(20.0, 120.0, Phase::Move, 700);
    assert_eq!((h.hover().action, h.hover().left, h.hover().left_ms), (None, Some(2), 700));
    h.tick(900);
    h.mouse(20.0, 70.0, Phase::Move, 900);
    assert_eq!((h.hover().action, h.hover().left), (Some(3), Some(2)), "coming over another control keeps the one that was left until it has faded");
}
