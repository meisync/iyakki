//! F-SDK-801: the dialog of three regions (`Dialog::with_footer`): the footer presets and their ids, the one convention for order, Enter, Esc and
//! Tab, the body kinds, scrolling with a fixed header and footer, long titles, busy and error states, the sizes, the close button and the backdrop,
//! touch, screen-reader names; five sizes at text 1x and 3x.

use std::cell::Cell;
use std::rc::Rc;

use crate::app::UiApp;
use crate::canvas::Canvas;
use crate::dialogparts::{default_focus, escape_button, step_focus, Footer, FooterButton, FooterRole};
use crate::event::UiKey;
use crate::geom::Rect;
use crate::list::DisplayList;
use crate::modal::{Dialog, DialogEvent, DialogSize};
use crate::modalform::ModalForm;
use crate::widgetcheck_tests::*;

const B: u32 = 700;

fn draw(d: &Dialog, w: f32, h: f32, touch: bool, scale: f32) -> DisplayList {
    record(w, h, touch, scale, &mut |c, th, m, r| d.draw(c, th, m, r))
}

/// `check_hits` for a dialog: a field of a scrolled body that lies out of the window is out of the pane too (the scroll area cuts it), so only the
/// regions of the frame itself (footer, close, bar, backdrop) must lie inside the pane, and every region must have a name.
pub(crate) fn check_dialog_hits(dl: &DisplayList, area: Rect, m: &crate::size::Metrics, who: &str) -> usize {
    const FRAME: [&str; 10] = ["OK", "Yes", "No", "Save", "Cancel", "Confirm", "Close", "Scroll bar", "Behind the dialog", "Delete"];
    let mut kept = dl.clone();
    kept.ops.retain(|o| match o {
        crate::list::Op::Hit(r, h) => FRAME.contains(&h.name.as_str()) || (r.x >= area.x - 0.5 && r.y >= area.y - 0.5 && r.right() <= area.right() + 0.5 && r.bottom() <= area.bottom() + 0.5),
        _ => true,
    });
    // the ink of the frame; what the scroll area draws is inside its clip by construction
    let mut depth = 0;
    kept.ops.retain(|o| match o {
        crate::list::Op::PushClip(_) => {
            depth += 1;
            false
        }
        crate::list::Op::PopClip => {
            depth -= 1;
            false
        }
        _ => depth == 0,
    });
    check_ink_inside(&kept, area, who);
    check_hits(&kept, area, m, who)
}

fn ans(id: &str) -> DialogEvent {
    DialogEvent::Answer(id.into())
}

fn presets() -> Vec<(&'static str, Footer, Vec<&'static str>)> {
    vec![
        ("ok", Footer::Ok, vec!["ok"]),
        ("yes_no", Footer::YesNo, vec!["no", "yes"]),
        ("save_cancel", Footer::SaveCancel, vec!["cancel", "save"]),
        ("confirm_cancel", Footer::ConfirmCancel, vec!["cancel", "confirm"]),
        ("close", Footer::CloseOnly, vec!["close"]),
        ("custom", Footer::Custom(vec![FooterButton::new("Delete", "del", FooterRole::Danger), FooterButton::new("Keep", "keep", FooterRole::Primary), FooterButton::new("Later", "later", FooterRole::Secondary)]), vec!["later", "del", "keep"]),
    ]
}

#[test]
fn every_preset_has_its_ids_in_the_one_order_secondary_left_primary_right() {
    for (name, f, ids) in presets() {
        let d = Dialog::with_footer(B, "T", f.clone());
        assert_eq!(d.answer_ids(), ids, "{name}");
        let b = f.buttons();
        assert!(b.windows(2).all(|w| (w[0].role == FooterRole::Primary) <= (w[1].role == FooterRole::Primary)), "{name}: the primary is last");
    }
    assert_eq!(Footer::Custom(vec![]).buttons().len(), 1, "an empty custom footer gives an OK");
    let many: Vec<FooterButton> = (0..9).map(|i| FooterButton::new("x", &i.to_string(), FooterRole::Secondary)).collect();
    assert_eq!(Footer::Custom(many).buttons().len(), crate::modal::MAX_BUTTONS);
}

#[test]
fn enter_presses_the_primary_esc_answers_the_cancel_or_the_no_and_a_notice_answers_with_its_only_button() {
    for (name, f, _) in presets() {
        let mut d = Dialog::with_footer(B, "T", f.clone());
        let b = f.buttons();
        let primary_is_safe = b.iter().rposition(|x| x.role == FooterRole::Primary).map(|i| b[i].id.clone());
        assert_eq!(d.key(UiKey::Enter), ans(&primary_is_safe.unwrap()), "{name}");
        let esc = escape_button(&b).map(|i| ans(&b[i].id)).unwrap_or(DialogEvent::Cancel);
        assert_eq!(d.key(UiKey::Esc), esc, "{name}");
    }
    assert_eq!(Dialog::with_footer(B, "T", Footer::YesNo).key(UiKey::Esc), ans("no"));
    assert_eq!(Dialog::with_footer(B, "T", Footer::SaveCancel).key(UiKey::Esc), ans("cancel"));
    assert_eq!(Dialog::with_footer(B, "T", Footer::Ok).key(UiKey::Esc), ans("ok"));
    assert_eq!(Dialog::with_footer(B, "T", Footer::CloseOnly).key(UiKey::Esc), ans("close"));
    let lone = Footer::Custom(vec![FooterButton::new("A", "a", FooterRole::Primary), FooterButton::new("B", "b", FooterRole::Primary)]);
    assert_eq!(Dialog::with_footer(B, "T", lone).key(UiKey::Esc), DialogEvent::Cancel, "no cancel button: the dialog's own cancel");
}

#[test]
fn the_destructive_button_is_never_the_default_and_the_keyboard_starts_on_the_safe_one() {
    let f = Footer::Custom(vec![FooterButton::new("Cancel", "cancel", FooterRole::Secondary), FooterButton::new("Delete", "delete", FooterRole::Danger)]);
    let mut d = Dialog::with_footer(B, "Delete?", f);
    assert_eq!(d.focused(), 0);
    assert_eq!(d.key(UiKey::Enter), ans("cancel"), "a stray Enter does not destroy anything");
    d.key(UiKey::Tab);
    assert_eq!(d.key(UiKey::Enter), ans("delete"), "Tab then Enter does");
    let f2 = Footer::Custom(vec![FooterButton::new("Cancel", "cancel", FooterRole::Secondary), FooterButton::new("Delete", "delete", FooterRole::Danger), FooterButton::new("Archive", "archive", FooterRole::Primary)]);
    assert_eq!(default_focus(&f2.buttons()), 2, "with a safe primary the primary is the default");
}

#[test]
fn tab_walks_the_enabled_buttons_both_ways_and_skips_a_disabled_one() {
    let f = Footer::Custom(vec![
        FooterButton::new("A", "a", FooterRole::Secondary),
        FooterButton::new("B", "b", FooterRole::Secondary).disabled(),
        FooterButton::new("C", "c", FooterRole::Primary),
    ]);
    let mut d = Dialog::with_footer(B, "T", f);
    assert_eq!(d.focused(), 2);
    d.key(UiKey::Tab);
    assert_eq!(d.focused(), 0, "wraps, skipping the disabled one");
    d.key(UiKey::Tab);
    assert_eq!(d.focused(), 2);
    d.key_mod(UiKey::Tab, true);
    assert_eq!(d.focused(), 0);
    assert_eq!(step_focus(&Footer::Ok.buttons(), 0, 1), 0, "one button stays");
    d.set_enabled("c", false);
    assert_eq!(d.focused(), 0, "the keyboard leaves a button that was disabled");
    assert_eq!(d.key(UiKey::Enter), ans("a"));
    d.set_enabled("a", false);
    assert_eq!(d.key(UiKey::Enter), DialogEvent::None, "nothing can be pressed");
}

#[test]
fn a_tap_on_a_button_answers_with_its_id_and_a_disabled_button_does_not() {
    let mut d = Dialog::with_footer(B, "Save?", Footer::SaveCancel).text("Keep the changes?");
    let dl = draw(&d, 800.0, 480.0, false, 1.0);
    assert_eq!(d.action(action_named(&dl, "Save")), ans("save"));
    assert_eq!(d.action(action_named(&dl, "Cancel")), ans("cancel"));
    d.set_enabled("save", false);
    let dl = draw(&d, 800.0, 480.0, false, 1.0);
    let (_, hit) = hit_named(&dl, "Save");
    assert_ne!(hit.state & crate::canvas::Hit::DISABLED, 0, "the screen reader is told it is disabled");
    assert_eq!(d.action(hit.action), DialogEvent::None);
    assert_eq!(hit_named(&dl, "Cancel").1.value, "Esc", "the key hint is the value of the button");
}

#[test]
fn busy_disables_every_button_swallows_enter_esc_and_the_close_button_and_shows_what_is_going_on() {
    let mut d = Dialog::with_footer(B, "Saving", Footer::SaveCancel).closable().text("Writing the file.");
    d.set_busy(Some("Writing 3 of 9 files"));
    assert!(d.is_busy());
    let dl = draw(&d, 800.0, 480.0, false, 1.0);
    assert!(dl.texts().contains(&"Writing 3 of 9 files"));
    for n in ["Save", "Cancel"] {
        let (_, h) = hit_named(&dl, n);
        assert_ne!(h.state & crate::canvas::Hit::DISABLED, 0, "{n}");
        assert_eq!(d.action(h.action), DialogEvent::None);
    }
    assert_eq!(d.key(UiKey::Enter), DialogEvent::None);
    assert_eq!(d.key(UiKey::Esc), DialogEvent::None);
    assert_eq!(d.action(action_named(&dl, "Close")), DialogEvent::None);
    d.set_busy(None);
    assert_eq!(d.key(UiKey::Esc), ans("cancel"));
}

#[test]
fn an_error_line_shows_above_the_footer_in_the_error_colour() {
    let mut d = Dialog::with_footer(B, "Save", Footer::SaveCancel).text("Body");
    d.set_error(Some("The disk is full."));
    let dl = draw(&d, 800.0, 480.0, false, 1.0);
    let th = crate::look::Look::default().theme;
    let ys: Vec<(f32, [u8; 4])> = dl.ops.iter().filter_map(|o| if let crate::list::Op::Text { y, color, text, .. } = o { (text == "The disk is full.").then_some((*y, *color)) } else { None }).collect();
    assert_eq!(ys.len(), 1);
    assert_eq!(ys[0].1, th.err);
    let (btn, _) = hit_named(&dl, "Save");
    assert!(ys[0].0 < btn.y, "above the buttons");
    d.set_error(None);
    assert!(!draw(&d, 800.0, 480.0, false, 1.0).texts().contains(&"The disk is full."));
}

#[test]
fn the_close_button_answers_like_esc_and_the_backdrop_cancels_unless_the_dialog_is_strict() {
    let mut d = Dialog::with_footer(B, "Settings", Footer::SaveCancel).closable().text("x").modal_strict();
    let dl = draw(&d, 800.0, 480.0, true, 1.0);
    let (r, h) = hit_named(&dl, "Close");
    let t = metrics(800.0, 480.0, true, 1.0).min_target();
    assert!(r.h >= t - 0.5 && r.w >= t - 0.5, "a touch target");
    assert_eq!(d.action(h.action), ans("cancel"));
    let back = action_named(&dl, "Behind the dialog");
    assert_eq!(d.action(back), DialogEvent::None);
    let mut d2 = Dialog::with_footer(B, "Settings", Footer::YesNo);
    let dl2 = draw(&d2, 800.0, 480.0, false, 1.0);
    assert_eq!(d2.action(action_named(&dl2, "Behind the dialog")), ans("no"));
    assert!(!draw(&Dialog::with_footer(B, "T", Footer::Ok), 800.0, 480.0, false, 1.0).texts().contains(&"Close"), "no close button unless asked");
}

#[test]
fn the_title_subtitle_and_icon_are_drawn_and_a_long_title_is_cut_with_its_full_text_on_hover() {
    let long = "This is a very long title that goes on and on about what is about to happen to the files in the folder you chose earlier today";
    let d = Dialog::with_footer(B, long, Footer::Ok).subtitle("A short line of help").icon("info").text("Body");
    let dl = draw(&d, 360.0, 740.0, true, 1.0);
    assert!(dl.texts().contains(&"A short line of help"));
    assert!(dl.texts().iter().any(|t| t.ends_with('\u{2026}')), "the title was cut with an ellipsis");
    let (_, h) = hit_named(&dl, long);
    assert_eq!(h.name, long, "the full title is there for hover, long-press and the screen reader");
    let short = Dialog::with_footer(B, "Short", Footer::Ok);
    assert!(hits(&draw(&short, 360.0, 740.0, true, 1.0)).iter().all(|(_, h)| h.name != "Short"), "no extra region when nothing was cut");
}

#[test]
fn every_body_kind_is_drawn() {
    let seen = Rc::new(Cell::new(0u32));
    let s2 = seen.clone();
    let bodies: Vec<(&str, Dialog, &str)> = vec![
        ("text", Dialog::with_footer(B, "T", Footer::Ok).text("Plain words in the body"), "Plain words in the body"),
        ("rich", Dialog::with_footer(B, "T", Footer::Ok).rich("Some **bold** words"), "bold"),
        ("list", Dialog::with_footer(B, "T", Footer::Ok).list(&["First item", "Second item"]), "Second item"),
        ("form", Dialog::with_footer(B, "T", Footer::SaveCancel).form(ModalForm::new(0, "x").text("Name", "", "hint")), "Name"),
        (
            "custom",
            Dialog::with_footer(B, "T", Footer::Ok).custom(move |c, th, m, r| {
                s2.set(s2.get() + 1);
                c.text(r.x, r.y, m.size(crate::size::TypeRole::Body), th.text, "Drawn by the app", crate::canvas::TextStyle::Regular);
                20.0
            }),
            "Drawn by the app",
        ),
    ];
    for (n, d, want) in bodies {
        let dl = draw(&d, 800.0, 480.0, false, 1.0);
        assert!(dl.texts().iter().any(|t| t.contains(want)), "{n}: {:?}", dl.texts());
    }
    assert!(seen.get() >= 1, "the custom body was called");
}

#[test]
fn a_tall_body_scrolls_while_the_header_and_the_footer_stay_where_they_are() {
    let lines: Vec<String> = (0..60).map(|i| format!("Line number {i} of the long body")).collect();
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    let mut d = Dialog::with_footer(B, "Long list", Footer::SaveCancel).list(&refs);
    let before = draw(&d, 800.0, 480.0, false, 1.0);
    let after_draw = draw(&d, 800.0, 480.0, false, 1.0);
    assert!(d.body_scrolls(), "the body is taller than the room");
    let (save0, _) = hit_named(&before, "Save");
    let (cancel0, _) = hit_named(&after_draw, "Cancel");
    assert!(save0.bottom() <= 480.0 && cancel0.bottom() <= 480.0, "the footer is inside the pane");
    assert!(d.wheel(-3), "the wheel moves the body");
    let moved = draw(&d, 800.0, 480.0, false, 1.0);
    let y_of = |dl: &DisplayList, t: &str| dl.ops.iter().find_map(|o| if let crate::list::Op::Text { y, text, .. } = o { (text == t).then_some(*y) } else { None });
    let (y0, y1) = (y_of(&before, "Line number 0 of the long body").unwrap(), y_of(&moved, "Line number 0 of the long body").unwrap());
    assert!(y1 < y0, "the first line moved up out of the window: {y0} -> {y1}");
    assert!(moved.texts().contains(&"Long list"), "the title stayed");
    assert_eq!(hit_named(&moved, "Save").0, save0, "the footer did not move");
    assert!(hits(&moved).iter().any(|(_, h)| h.name == "Scroll bar"));
    check_hits(&moved, Rect::new(0.0, 0.0, 800.0, 480.0), &metrics(800.0, 480.0, false, 1.0), "scrolled");
}

#[test]
fn a_form_body_walks_fields_with_tab_enter_on_the_last_presses_save_and_a_bad_form_stays_open_with_its_error() {
    let f = ModalForm::new(0, "x").text("Name", "", "").required().number("Port", "", Some(1.0), Some(9.0), "");
    let mut d = Dialog::with_footer(B, "Add", Footer::SaveCancel).form(f);
    assert_eq!(d.actions(), crate::modal::ACTIONS + crate::modalform::ACTIONS);
    assert!(d.owns(B + crate::modal::ACTIONS + 8), "the form's numbers are the dialog's");
    d.text_in("abc");
    assert_eq!(d.key(UiKey::Enter), DialogEvent::None, "Enter on the first field walks to the next");
    d.text_in("12");
    assert_eq!(d.key(UiKey::Enter), DialogEvent::None, "12 is out of range: stays open");
    assert!(d.form_ref().unwrap().error().is_some());
    assert!(draw(&d, 800.0, 480.0, false, 1.0).texts().iter().any(|t| t.contains("Port")), "the error is shown");
    d.form_mut().unwrap().set_value(1, "5");
    assert_eq!(d.key(UiKey::Enter), ans("save"));
    assert_eq!(d.form_ref().unwrap().value(0), "abc");
    assert_eq!(d.key(UiKey::Esc), ans("cancel"));
    // a tap on Save checks the form too
    let mut d2 = Dialog::with_footer(B, "Add", Footer::SaveCancel).form(ModalForm::new(0, "x").text("Name", "", "").required());
    let dl = draw(&d2, 800.0, 480.0, false, 1.0);
    assert_eq!(d2.action(action_named(&dl, "Save")), DialogEvent::None, "the required field is empty");
}

#[test]
fn the_sizes_are_in_order_and_a_sheet_fills_a_compact_pane() {
    let panel_w = |s: DialogSize, w: f32, h: f32| {
        let d = Dialog::with_footer(B, "T", Footer::Ok).size(s).text("x");
        let dl = draw(&d, w, h, false, 1.0);
        let (btn, _) = hit_named(&dl, "OK");
        (btn.right(), dl)
    };
    // the width of a panel shows in how far its footer reaches to the right of the centre
    let (s, _) = panel_w(DialogSize::Small, 1600.0, 900.0);
    let (m, _) = panel_w(DialogSize::Medium, 1600.0, 900.0);
    let (l, _) = panel_w(DialogSize::Large, 1600.0, 900.0);
    assert!(s < m && m < l, "{s} {m} {l}");
    let d = Dialog::with_footer(B, "Sheet", Footer::SaveCancel).size(DialogSize::Sheet).text("x");
    let dl = draw(&d, 360.0, 740.0, true, 1.0);
    let (save, _) = hit_named(&dl, "Save");
    assert!(save.bottom() > 740.0 - 40.0, "the footer is at the bottom of the full-height sheet: {save:?}");
    let wide = draw(&d, 1280.0, 720.0, false, 1.0);
    assert!(hit_named(&wide, "Save").0.bottom() < 720.0 - 100.0, "on a wide pane a sheet is an ordinary dialog");
}

#[test]
fn every_state_at_five_sizes_and_text_1x_and_3x_stays_inside_the_pane_with_named_controls() {
    let long = "A long title that needs more than one line at a large text size, in a narrow pane";
    let lines: Vec<String> = (0..40).map(|i| format!("Row {i}")).collect();
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    let mut all: Vec<(String, Dialog)> = Vec::new();
    for (name, f, _) in presets() {
        for (sn, s) in [("small", DialogSize::Small), ("medium", DialogSize::Medium), ("large", DialogSize::Large), ("sheet", DialogSize::Sheet)] {
            all.push((format!("{name}/{sn}"), Dialog::with_footer(B, "Title", f.clone()).size(s).text("A message in the body of the dialog.")));
        }
    }
    all.push(("long".into(), Dialog::with_footer(B, long, Footer::SaveCancel).subtitle("The subtitle is long too, to use the room").icon("info").closable().text("Body")));
    let mut busy = Dialog::with_footer(B, "Busy", Footer::SaveCancel).closable().list(&refs);
    busy.set_busy(Some("Working on it for a long time now"));
    busy.set_error(Some("Something went wrong while talking to the other computer, twice, and then once more."));
    all.push(("busy+error".into(), busy));
    all.push(("tall".into(), Dialog::with_footer(B, "Tall", Footer::YesNo).list(&refs)));
    all.push(("form".into(), Dialog::with_footer(B, "Form", Footer::SaveCancel).form(ModalForm::new(0, "x").text("Name", "", "a hint").secret("Key", "kept").number("N", "1", None, None, "").choice("C", &["a", "b"], 0, ""))));
    for (name, d) in &all {
        for &(w, h, touch) in &SIZES {
            for scale in SCALES {
                let area = Rect::new(0.0, 0.0, w, h);
                let m = metrics(w, h, touch, scale);
                let _ = draw(d, w, h, touch, scale); // the first frame teaches the scroll area its height
                let dl = draw(d, w, h, touch, scale);
                check_dialog_hits(&dl, area, &m, name);
                let title_size = m.size(crate::size::TypeRole::Title);
                assert!(dl.ops.iter().any(|o| matches!(o, crate::list::Op::Text { size, .. } | crate::list::Op::TextEx { size, .. } if (*size - title_size).abs() < 0.01)), "{name} {w}x{h} text {scale}: a title is drawn");
            }
        }
    }
}

struct DlgApp(Dialog);

impl UiApp for DlgApp {
    fn id(&self) -> &'static str {
        "dialog-app"
    }
    fn title(&self) -> String {
        "Dialog".into()
    }
    fn event(&mut self, ev: &crate::event::UiEvent, _: &mut crate::cx::UiCx) -> crate::app::Flow {
        if let crate::event::UiEvent::Action(a) = ev {
            self.0.action(*a);
        }
        crate::app::Flow::Stay
    }
    fn view(&mut self, c: &mut dyn Canvas, cx: &crate::cx::UiCx) {
        let (w, h) = c.size();
        self.0.draw(c, cx.colors(), &cx.metrics(), Rect::new(0.0, 0.0, w, h));
    }
}

#[test]
fn every_region_of_the_dialog_can_be_tapped_by_a_finger_at_every_size() {
    let taps = crate::touchcheck::assert_touchable(&|| DlgApp(Dialog::with_footer(B, "Delete the backup?", Footer::ConfirmCancel).closable().subtitle("This cannot be undone").text("The backup and its index go away.")));
    assert!(taps > 0);
}

#[test]
fn the_old_constructors_still_work_and_answer_with_the_button_number() {
    let mut d = Dialog::confirm(B, "Remove", "Remove this key?", "Remove", true);
    assert_eq!(d.key(UiKey::Enter), DialogEvent::Button(0));
    assert_eq!(d.key(UiKey::Esc), DialogEvent::Cancel);
    assert_eq!(d.actions(), crate::modal::ACTIONS);
    // an old dialog is the same dialog now: the builders of the anatomy work on it too (F-SDK-811)
    d = d.subtitle("now shown on an old dialog").size(DialogSize::Large).closable();
    let dl = draw(&d, 800.0, 480.0, false, 1.0);
    assert!(dl.texts().contains(&"now shown on an old dialog"));
}
