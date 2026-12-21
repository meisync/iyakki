//! Lane M7 (owner, 2026-12-03): the footer of the chat view must not lose its controls to a long model name or a model error.
//!
//! What is pinned here: the Model chip is at most half the row and its words are cut with an ellipsis inside it; the full words are its
//! tooltip (hover and keyboard focus); a model error is shown IN the Model chip as "error", its full sentence is the tooltip, and it is raised
//! once as a toast per distinct error; and the Model chip, the Role chip and Send stay on screen at the three golden sizes whatever the length.

use crate::assistant::*;
use crate::chatview::*;
use crate::geom::Rect;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::look::Look;
use crate::size::Metrics;
use crate::toast::TIP_DELAY;

/// The three golden sizes (phone, small laptop, desktop), as (width, height).
const SIZES: [(f32, f32); 3] = [(360.0, 740.0), (800.0, 480.0), (1280.0, 720.0)];

/// The length of the long sentence: well over the width of any chip at 360 wide.
const LONG: usize = 300;

fn cfg() -> SessionConfig {
    SessionConfig { conversation: "main".into(), title: "Notes".into(), ..Default::default() }
}

/// A chat view over the scripted fake; the handle lets a test add a model to the list.
fn view() -> (ChatView, std::rc::Rc<std::cell::RefCell<ScriptedAssistant>>) {
    let (port, handle) = SharedAssistant::new(vec![Turn::say("hi")]);
    (ChatView::new(Box::new(port), cfg(), 500), handle)
}

/// The scripted fake, except that the core refuses every model choice with `why` (the model error of the tests).
struct RefusesModel {
    inner: SharedAssistant,
    why: String,
}

impl AssistantPort for RefusesModel {
    fn models(&mut self) -> Vec<Choice> {
        self.inner.models()
    }
    fn roles(&mut self) -> Vec<Choice> {
        self.inner.roles()
    }
    fn open(&mut self, cfg: &SessionConfig) -> AssistResult<bool> {
        self.inner.open(cfg)
    }
    fn send(&mut self, text: &str) -> AssistResult<()> {
        self.inner.send(text)
    }
    fn poll(&mut self) -> Vec<ChatEvent> {
        self.inner.poll()
    }
    fn choose(&mut self, model: Option<&str>, role: Option<&str>) -> AssistResult<()> {
        if model.is_some() {
            return Err(AssistError::Refused(self.why.clone()));
        }
        self.inner.choose(model, role)
    }
}

/// A chat view, opened, whose core refuses the model choice with `why`.
fn refusing(why: &str) -> ChatView {
    let (port, _) = SharedAssistant::new(vec![Turn::say("hi")]);
    let mut v = ChatView::new(Box::new(RefusesModel { inner: port, why: why.to_string() }), cfg(), 500);
    v.open();
    v
}

fn draw_at(v: &mut ChatView, w: f32, h: f32) -> DisplayList {
    let th = Look::default().theme;
    let m = Metrics::new(w, h, 1.0, 1.0, false);
    let mut c = ListCanvas::new(w, h);
    v.draw(&mut c, &th, &m, Rect::new(0.0, 0.0, w, h));
    c.finish()
}

/// A model refusal of `LONG` characters (the core's sentence is free text, so this is the worst case).
fn long_error() -> String {
    format!("The model {} is not one of the choices.", "abcdefghij".repeat(LONG / 10))
}

/// The rectangle and the action of the control with this name (the first one drawn).
fn control(l: &DisplayList, name: &str) -> Option<(Rect, u32)> {
    l.ops.iter().find_map(|o| if let Op::Hit(r, h) = o { (h.name == name).then_some((*r, h.action)) } else { None })
}

fn names(l: &DisplayList) -> Vec<String> {
    l.a11y().iter().map(|n| n.name.clone()).collect()
}

/// A control is on the screen when it is drawn inside the pane's rectangle with some width and height.
fn on_screen(r: Rect, w: f32, h: f32) -> bool {
    r.w > 0.0 && r.h > 0.0 && r.x >= 0.0 && r.y >= 0.0 && r.right() <= w + 0.5 && r.bottom() <= h + 0.5
}

#[test]
fn a_long_model_name_is_cut_inside_a_chip_of_at_most_half_the_row_and_its_words_say_the_rest() {
    let (mut v, h) = view();
    let long_name = "n".repeat(LONG);
    h.borrow_mut().extra_models.push(Choice::new("long", &long_name));
    v.choose(true, "long");
    for (w, ht) in SIZES {
        let l = draw_at(&mut v, w, ht);
        let (r, _) = control(&l, &format!("Model: {long_name}")).unwrap_or_else(|| panic!("the Model chip at {w}x{ht}: {:?}", names(&l)));
        // at most half the row, or the fixed room of a chip (20 text sizes) when that is wider on a narrow pane
        let limit = (w * 0.5).max(Metrics::new(w, ht, 1.0, 1.0, false).em(20.0));
        assert!(r.w <= limit + 0.5, "the Model chip is {} wide at {w}x{ht}, more than its limit {limit}", r.w);
        assert!(l.ops.iter().any(|o| matches!(o, Op::Text { text, .. } if text.ends_with('\u{2026}'))), "the words are cut with an ellipsis at {w}x{ht}");
    }
}

#[test]
fn a_model_error_is_shown_as_error_in_the_model_chip_with_the_full_sentence_as_its_tooltip() {
    let mut v = refusing(&long_error());
    v.choose(true, "second");
    for (w, ht) in SIZES {
        let l = draw_at(&mut v, w, ht);
        assert!(control(&l, "Model: error").is_some(), "the Model chip says error at {w}x{ht}: {:?}", names(&l));
    }
    // the words of the tooltip are the whole sentence
    let (_, action) = control(&draw_at(&mut v, 800.0, 480.0), "Model: error").unwrap();
    v.hover(Some(action), Some((10.0, 10.0)));
    for _ in 0..=TIP_DELAY {
        v.tick();
    }
    let tip = v.tip_shown().expect("the tooltip shows after the pointer rests on the chip");
    assert!(tip.contains(&long_error()), "the tooltip has the full sentence: {tip}");
}

#[test]
fn the_tooltip_also_shows_for_keyboard_focus_on_the_model_chip() {
    let mut v = refusing(&long_error());
    v.choose(true, "second");
    let (_, action) = control(&draw_at(&mut v, 800.0, 480.0), "Model: error").unwrap();
    v.focus_tip(Some(action));
    for _ in 0..=TIP_DELAY {
        v.tick();
    }
    let tip = v.tip_shown().expect("the focus on the chip shows its tooltip");
    assert!(tip.contains(&long_error()), "{tip}");
}

#[test]
fn a_model_error_is_raised_once_as_a_toast_however_often_the_view_is_drawn_or_fails_again() {
    let mut v = refusing(&long_error());
    v.choose(true, "second");
    for _ in 0..3 {
        draw_at(&mut v, 800.0, 480.0);
        v.choose(true, "second");
    }
    let raised: Vec<String> = v.toasts().into_iter().filter(|t| t.contains(&long_error())).collect();
    assert_eq!(raised.len(), 1, "one toast for the one distinct error: {:?}", v.toasts());
    // a different error is one more toast
    v.choose(true, "gone");
    assert_eq!(v.toasts().len(), 2, "a second distinct error is a second toast: {:?}", v.toasts());
}

#[test]
fn the_row_keeps_the_model_chip_the_role_chip_and_send_on_screen_at_every_golden_size_whatever_the_error_is() {
    let mut v = refusing(&long_error());
    v.choose(true, "second");
    for (w, ht) in SIZES {
        let l = draw_at(&mut v, w, ht);
        let model = control(&l, "Model: error").unwrap_or_else(|| panic!("the Model chip at {w}x{ht}: {:?}", names(&l)));
        let role = control(&l, "Role: default").unwrap_or_else(|| panic!("the Role chip at {w}x{ht}: {:?}", names(&l)));
        let send = control(&l, "Send").unwrap_or_else(|| panic!("Send at {w}x{ht}: {:?}", names(&l)));
        for (what, r) in [("the Model chip", model.0), ("the Role chip", role.0), ("Send", send.0)] {
            assert!(on_screen(r, w, ht), "{what} is on the screen at {w}x{ht}: {r:?}");
        }
    }
}

#[test]
fn the_model_name_goes_back_once_the_error_is_gone() {
    let mut v = refusing(&long_error());
    v.choose(true, "second");
    v.send("hello again");
    let l = draw_at(&mut v, 800.0, 480.0);
    assert!(control(&l, "Model: default").is_some(), "{:?}", names(&l));
}

// ---- KI-26000 (lane fix26000, 2026-12-16): a refused send is not a model failure ----------------------------------------------------------------------

/// The scripted fake, except that the core refuses every send with `why` (the keyless consent gate of the Kilo AI Gateway).
struct RefusesSend {
    inner: SharedAssistant,
    why: String,
}

impl AssistantPort for RefusesSend {
    fn models(&mut self) -> Vec<Choice> {
        self.inner.models()
    }
    fn roles(&mut self) -> Vec<Choice> {
        self.inner.roles()
    }
    fn open(&mut self, cfg: &SessionConfig) -> AssistResult<bool> {
        self.inner.open(cfg)
    }
    fn send(&mut self, _text: &str) -> AssistResult<()> {
        Err(AssistError::Refused(self.why.clone()))
    }
    fn poll(&mut self) -> Vec<ChatEvent> {
        self.inner.poll()
    }
    fn choose(&mut self, model: Option<&str>, role: Option<&str>) -> AssistResult<()> {
        self.inner.choose(model, role)
    }
}

const CONSENT_REFUSAL: &str = "You have not agreed to send anything to Kilo AI Gateway yet (Settings, Models, Try without a key). Nothing was sent.";

#[test]
fn a_send_refused_by_the_consent_gate_keeps_the_chosen_model_name_on_the_chip() {
    let (port, _) = SharedAssistant::new(vec![Turn::say("hi")]);
    let mut v = ChatView::new(Box::new(RefusesSend { inner: port, why: CONSENT_REFUSAL.to_string() }), cfg(), 500);
    v.open();
    v.choose(true, "second");
    let before = v.model_word();
    assert_ne!(before, "error", "the choice itself is fine");
    assert!(!v.send("hello"), "the send is refused");
    assert_eq!(v.model_word(), before, "the Model chip still names the chosen model");
    assert_ne!(v.model_word(), "error");
    let l = draw_at(&mut v, 800.0, 480.0);
    assert!(control(&l, &format!("Model: {before}")).is_some(), "the chip names the model: {:?}", names(&l));
    assert!(control(&l, "Model: error").is_none(), "no Model: error chip: {:?}", names(&l));
    assert_eq!(v.error(), Some(CONSENT_REFUSAL), "the refusal line shows the sentence");
    assert!(l.texts().iter().any(|t| t.contains("Nothing was sent")), "the sentence is drawn: {:?}", l.texts());
}

#[test]
fn model_is_matched_as_a_whole_word_in_an_error_sentence() {
    let mut v = refusing("The model abc is not one of the choices.");
    v.choose(true, "second");
    assert_eq!(v.model_word(), "error", "a sentence naming the model is still a model failure");
}

// ---- D-CHAT-PICK-1 (lane chatpick, 2026-12-07): one short label on the chip, the long words once in a toast ------------------------------------------

fn long_choice() -> Choice {
    Choice { id: "long/kilo".into(), label: "Try without a key \u{b7} Kilo AI Gateway \u{b7} free, limited, 200 of 200 requests left this hour".into(), provider: KEYLESS_GROUP.into(), name: "Kilo AI Gateway".into(), ..Default::default() }
}

#[test]
fn the_short_label_is_provider_and_model_never_the_limits() {
    assert_eq!(ChatView::short_model(&long_choice()), "Kilo AI Gateway", "the keyless service is named by its own name");
    let c = Choice { id: "a".into(), label: "Claude \u{b7} Sonnet \u{b7} 200k \u{b7} $3".into(), provider: "Claude".into(), name: "Sonnet".into(), ..Default::default() };
    assert_eq!(ChatView::short_model(&c), "Claude \u{b7} Sonnet");
    let plain = Choice { id: "b".into(), label: "A \u{b7} B \u{b7} C \u{b7} D".into(), ..Default::default() };
    assert_eq!(ChatView::short_model(&plain), "A \u{b7} B", "an untyped label gives its first two parts");
    let one = Choice { id: "c".into(), label: "Scripted model".into(), ..Default::default() };
    assert_eq!(ChatView::short_model(&one), "Scripted model");
}

#[test]
fn a_model_that_changes_by_itself_is_one_toast_and_the_first_sight_says_nothing() {
    let (mut v, handle) = view();
    handle.borrow_mut().extra_models.push(long_choice());
    v.open();
    for _ in 0..3 {
        v.tick();
    }
    assert!(v.toasts().is_empty(), "opening says nothing: {:?}", v.toasts());
    v.choose(true, "long/kilo");
    v.tick();
    let said: Vec<String> = v.toasts().into_iter().filter(|t| t.contains("requests left")).collect();
    assert_eq!(said.len(), 1, "{:?}", v.toasts());
    // the toast is drawn on the first screen too (the transcript is empty), over the view, inside it
    let l = draw_at(&mut v, 360.0, 740.0);
    assert!(l.texts().iter().any(|t| t.contains("requests left")), "{:?}", l.texts());
    for _ in 0..20 {
        draw_at(&mut v, 360.0, 740.0);
        v.tick();
    }
    assert!(v.toasts().iter().filter(|t| t.contains("requests left")).count() <= 1, "not once per frame");
}
