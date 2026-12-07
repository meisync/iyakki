//! F-SDK-811: the entry and exit transition in the dialogs an app keeps (`Dialog::run`) and in the forms it draws again each frame (`ModalForm::tick`,
//! `DialogMemory`): the clock is kept in the retained state, 0 is no clock (a host that never ticked draws whole, so every older frame is unchanged),
//! and the host asks for frames while a dialog moves without the app saying so.
use crate::app::{Flow, UiApp};
use crate::canvas::Canvas;
use crate::cx::UiCx;
use crate::desktop::{Arrangement, MemDock, MemWallpaper};
use crate::event::UiEvent;
use crate::geom::Rect;
use crate::host::Host;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::look::Look;
use crate::modal::{Dialog, DialogMemory};
use crate::modalform::ModalForm;
use crate::size::Metrics;
use crate::skin::Skin;
use crate::tokens::Tokens;
use crate::widgetcheck_tests::*;

const B: u32 = 900;

fn m() -> Metrics {
    let look = Look::default();
    Metrics::new(800.0, 480.0, 1.0, 1.0, false).with_tokens(Tokens::of(&look)).with_skin(Skin::of(&look))
}

fn draw_form(f: &ModalForm) -> DisplayList {
    record(800.0, 480.0, false, 1.0, &mut |c, th, m, r| f.draw(c, th, m, r))
}

fn has_layer(dl: &DisplayList) -> bool {
    dl.ops.iter().any(|o| matches!(o, Op::PushLayer(_)))
}

fn form() -> ModalForm {
    ModalForm::new(B, "Rename").text("Name", "Docs", "")
}

#[test]
fn a_form_drawn_again_each_frame_grows_in_from_the_hosts_clock_kept_in_its_memory() {
    let f = form();
    let whole = draw_form(&f);
    assert!(!has_layer(&whole), "never ticked: whole");
    f.tick(1000);
    let first = draw_form(&f);
    assert!(first.ops.iter().all(|o| !matches!(o, Op::Hit(_, h) if h.name == "Name")), "the first frame has no field to tap yet");
    f.tick(1100);
    let mid = draw_form(&f);
    assert!(has_layer(&mid), "the surface fades in over the second half");
    f.tick(1500);
    let done = draw_form(&f);
    assert!(!has_layer(&done), "the entry is over");
    assert_eq!(done, whole, "and the last frame is exactly the frame of a form that was never ticked");
}

#[test]
fn no_clock_means_no_transition_so_every_frame_drawn_before_stays_as_it_was() {
    let f = form();
    let before = draw_form(&f);
    for _ in 0..3 {
        f.tick(0);
        assert_eq!(draw_form(&f), before, "a host that has not ticked is drawn whole");
    }
    let d = Dialog::ask(B, "Save?", "Text", "Save", false);
    let plain = record(800.0, 480.0, false, 1.0, &mut |c, th, m, r| d.draw(c, th, m, r));
    d.run(0);
    assert_eq!(record(800.0, 480.0, false, 1.0, &mut |c, th, m, r| d.draw(c, th, m, r)), plain);
    assert_eq!(d.visible(&m()), 1.0);
}

#[test]
fn a_dialog_the_app_keeps_runs_its_clock_with_run_and_leaves_with_dismiss() {
    let d = Dialog::ask(B, "Save?", "Text", "Save", false);
    d.run(2000);
    assert_eq!(d.visible(&m()), 0.0);
    d.run(2100);
    let v = d.visible(&m());
    assert!(v > 0.0 && v < 1.0, "{v}");
    d.run(2600);
    assert_eq!(d.visible(&m()), 1.0);
    d.dismiss(3000);
    assert!(!d.is_closed(&m()));
    d.run(3500);
    assert!(d.is_closed(&m()));
}

#[test]
fn a_form_leaves_with_dismiss_and_one_that_never_saw_a_clock_is_gone_at_once() {
    let f = form();
    f.tick(1000);
    f.tick(1600);
    f.dismiss(2000);
    assert!(f.is_closing());
    assert!(!f.is_closed(&m()), "the exit takes a moment");
    f.tick(2050);
    assert!(!f.is_closed(&m()));
    f.tick(2600);
    assert!(f.is_closed(&m()));
    // never ticked, or ticked with no clock: nothing to fade
    let g = form();
    g.dismiss(0);
    assert!(g.is_closed(&m()));
    let h = form();
    h.tick(0);
    h.dismiss(500);
    assert!(h.is_closed(&m()));
}

#[test]
fn a_clone_of_a_form_shares_the_clock_so_a_copy_made_for_drawing_goes_on() {
    let f = form();
    let g = f.clone();
    f.tick(1000);
    f.tick(1100);
    assert!(has_layer(&draw_form(&g)), "the copy draws from the same clock");
}

/// An app with one form it draws each frame and does not tell anyone its dialog moves.
struct Shows {
    form: Option<ModalForm>,
    tick: bool,
}

impl UiApp for Shows {
    fn id(&self) -> &'static str {
        "shows"
    }
    fn title(&self) -> String {
        "Shows".into()
    }
    fn event(&mut self, _ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        Flow::Stay
    }
    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        if let Some(f) = &self.form {
            if self.tick {
                f.tick(cx.now_ms);
            }
            let (w, h) = c.size();
            f.draw(c, cx.colors(), &cx.metrics(), Rect::new(0.0, 0.0, w, h));
        }
    }
}

fn host(tick: bool, with_form: bool) -> Host<Shows> {
    let app = Shows { form: with_form.then(form), tick };
    Host::new(app, Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&["shows"])), Box::new(MemWallpaper::default()))
}

fn frame(h: &mut Host<Shows>) {
    let mut c = ListCanvas::new(800.0, 480.0);
    h.draw(&mut c);
    c.finish();
}

#[test]
fn the_host_asks_for_frames_while_a_dialog_moves_and_stops_when_it_is_whole() {
    let mut h = host(true, true);
    h.tick(1000);
    frame(&mut h);
    assert!(h.wants_frames(), "the first frame of the entry");
    h.tick(1100);
    frame(&mut h);
    assert!(h.wants_frames(), "still growing");
    h.tick(1600);
    frame(&mut h);
    assert!(!h.wants_frames(), "whole: the host may rest");
    // the app that draws no dialog, or a dialog nobody ticks, never asks
    let mut none = host(true, false);
    none.tick(1000);
    frame(&mut none);
    assert!(!none.wants_frames());
    let mut idle = host(false, true);
    idle.tick(1000);
    frame(&mut idle);
    assert!(!idle.wants_frames(), "a form nobody ticked is whole");
}

#[test]
fn a_memory_made_for_one_form_does_not_leak_its_clock_into_another() {
    let a = DialogMemory::new();
    let b = DialogMemory::new();
    a.tick(1000);
    a.tick(1100);
    assert!(!b.is_closing());
    let fb = form();
    assert!(!has_layer(&draw_form(&fb)));
}
