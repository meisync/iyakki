//! Lane K2: keyless ("Try without a key") models in the shared chooser and the chat view. A fake port plays the core: it lists the group with the cost words,
//! asks for the consent card on a pick that has no yes yet, and stores nothing until the card is allowed. No network anywhere.

use std::cell::RefCell;
use std::rc::Rc;

use crate::assistant::*;
use crate::chatview::*;
use crate::event::UiKey;
use crate::geom::Rect;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::look::Look;
use crate::modelpicker::*;
use crate::size::Metrics;

/// What the fake core saw and holds.
#[derive(Default)]
struct Core {
    agreed: bool,
    chosen: Option<String>,
    sent: Vec<String>,
    configured: bool,
    asked: Option<String>,
    queue: Vec<ChatEvent>,
}

struct Port(Rc<RefCell<Core>>);

fn group_choices(core: &Core) -> Vec<Choice> {
    let mut v = vec![Choice { id: "default".into(), label: "Settings model".into(), cost: if core.configured { String::new() } else { COST_NO_MODEL.into() }, ..Default::default() }];
    v.push(Choice { id: "claude/sonnet".into(), label: "Claude \u{b7} Sonnet".into(), provider: "Claude".into(), name: "Sonnet".into(), ..Default::default() });
    let cost = if core.agreed { "free, limited" } else { "needs your yes first" };
    v.push(Choice { id: "keyless/kilo".into(), label: format!("Try without a key \u{b7} Kilo AI Gateway \u{b7} {cost}"), provider: KEYLESS_GROUP.into(), name: "Kilo AI Gateway".into(), cost: cost.into(), ..Default::default() });
    v
}

impl AssistantPort for Port {
    fn models(&mut self) -> Vec<Choice> {
        group_choices(&self.0.borrow())
    }
    fn open(&mut self, _cfg: &SessionConfig) -> AssistResult<bool> {
        Ok(false)
    }
    fn choose(&mut self, model: Option<&str>, _role: Option<&str>) -> AssistResult<()> {
        let mut c = self.0.borrow_mut();
        if let Some(m) = model.filter(|m| m.starts_with(KEYLESS_PREFIX)) {
            if c.agreed {
                c.chosen = Some(m.into());
            } else {
                c.asked = Some(m.into());
                c.queue.push(ChatEvent::Approval { call: "keyless-1".into(), tool: KEYLESS_ENABLE_TOOL.into(), summary: "Try Kilo AI Gateway without a key? What you type will leave this computer.".into(), detail: "kilo".into() });
            }
        }
        Ok(())
    }
    fn decide(&mut self, call: &str, approve: bool) -> AssistResult<()> {
        let mut c = self.0.borrow_mut();
        c.queue.push(ChatEvent::Decision { call: call.into(), tool: KEYLESS_ENABLE_TOOL.into(), approved: approve, by: "you".into() });
        if approve {
            c.agreed = true;
            c.chosen = c.asked.take();
        } else {
            c.asked = None;
        }
        Ok(())
    }
    fn send(&mut self, text: &str) -> AssistResult<()> {
        self.0.borrow_mut().sent.push(text.into());
        Ok(())
    }
    fn poll(&mut self) -> Vec<ChatEvent> {
        std::mem::take(&mut self.0.borrow_mut().queue)
    }
}

fn view(configured: bool) -> (ChatView, Rc<RefCell<Core>>) {
    let core = Rc::new(RefCell::new(Core { configured, ..Default::default() }));
    let cfg = SessionConfig { conversation: "main".into(), title: "Chat".into(), ..Default::default() };
    (ChatView::new(Box::new(Port(core.clone())), cfg, 500), core)
}

fn draw(v: &mut ChatView) -> DisplayList {
    let th = Look::default().theme;
    let m = Metrics::new(800.0, 480.0, 1.0, 1.0, false);
    let mut c = ListCanvas::new(800.0, 480.0);
    v.draw(&mut c, &th, &m, Rect::new(0.0, 0.0, 800.0, 480.0));
    c.finish()
}

fn action_named(l: &DisplayList, name: &str) -> Option<u32> {
    l.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { (h.name == name).then_some(h.action) } else { None })
}

#[test]
fn the_group_try_without_a_key_is_in_the_chooser_flagged_and_opens_at_the_group() {
    let (mut v, core) = view(true);
    let (choices, at) = v.choices(true);
    let mut p = ModelPicker::new(7000);
    assert!(p.open_at_group(&choices, at, "Settings model", true, KEYLESS_GROUP), "the group is there");
    let th = Look::default().theme;
    let m = Metrics::new(800.0, 480.0, 1.0, 1.0, false);
    let mut c = ListCanvas::new(800.0, 480.0);
    p.draw(&mut c, &th, &m, Rect::new(0.0, 0.0, 800.0, 480.0));
    let l = c.finish();
    let text = l.texts().join(" | ");
    assert!(text.contains(KEYLESS_GROUP) && text.contains("Kilo AI Gateway"), "the group is open: {text}");
    assert!(text.contains("needs your yes first"), "the flag is said under the cursor: {text}");
    assert!(!text.contains("Sonnet"), "the other groups stay folded: {text}");
    // Enter picks the keyless row: that is a choice, not a store (the core decides what a pick needs)
    p.key(UiKey::Enter);
    assert_eq!(p.take_pick(), Some(Pick::Model("keyless/kilo".into())));
    assert!(core.borrow().chosen.is_none());
    // no such group in the list: it says so and stays shut
    assert!(!p.open_at_group(&[Choice::new("default", "Settings model")], 0, "Settings model", true, KEYLESS_GROUP));
    assert!(!p.is_open() && p.note().contains("free"));
}

#[test]
fn choosing_a_keyless_model_shows_the_card_and_a_no_puts_the_model_back() {
    let (mut v, core) = view(true);
    v.open();
    let before = v.choices(true).1;
    v.choose(true, "keyless/kilo");
    let a = v.pending_approval().expect("the consent card is on screen").clone();
    assert_eq!(a.tool, KEYLESS_ENABLE_TOOL);
    assert!(a.summary.contains("leave this computer"));
    assert!(core.borrow().chosen.is_none(), "nothing is stored before the yes");
    assert_eq!(v.choices(true).1, 2, "the pick is shown while the card waits");
    // Deny: nothing stored, the footer is as it was
    let l = draw(&mut v);
    let deny = action_named(&l, "Deny").expect("a Deny button");
    assert!(v.action(deny));
    assert!(core.borrow().chosen.is_none() && !core.borrow().agreed);
    assert_eq!(v.choices(true).1, before, "the model is back");
    assert!(v.pending_approval().is_none());
    assert!(core.borrow().sent.is_empty());
}

#[test]
fn a_yes_on_the_card_keeps_the_pick_and_refreshes_the_flags() {
    let (mut v, core) = view(true);
    v.open();
    v.choose(true, "keyless/kilo");
    let l = draw(&mut v);
    assert!(v.action(action_named(&l, "Allow").expect("an Allow button")));
    assert!(core.borrow().agreed && core.borrow().chosen.as_deref() == Some("keyless/kilo"));
    let (choices, at) = v.choices(true);
    assert_eq!(choices[at].id, "keyless/kilo");
    assert_eq!(choices[at].cost, "free, limited", "the list was read again after the yes");
}

#[test]
fn with_no_model_set_up_the_first_screen_offers_a_free_one_and_a_click_sends_nothing() {
    let (mut v, core) = view(false);
    v.open();
    let l = draw(&mut v);
    let text = l.texts().join(" | ");
    assert!(text.contains("No model is set up yet") && text.contains("without a key"), "{text}");
    let button = action_named(&l, "Try a free model").expect("the button");
    assert!(!v.take_try_free(), "nothing was asked yet");
    assert!(v.action(button));
    assert!(v.take_try_free() && !v.take_try_free(), "the app is told once");
    assert!(core.borrow().sent.is_empty() && core.borrow().chosen.is_none() && !core.borrow().agreed, "the click only asks the app to open the chooser");
    assert!(v.pending_approval().is_none(), "no card before the person picks a row");
}

#[test]
fn with_a_model_set_up_there_is_no_note_and_no_button() {
    let (mut v, _) = view(true);
    v.open();
    let l = draw(&mut v);
    assert!(action_named(&l, "Try a free model").is_none());
    assert!(!l.texts().join(" ").contains("No model is set up"));
}

/// Bug (coordinator, 2026-12-03, real Mac mini): the AI IDE chooser listed each keyless service twice under "Try without a key" (the group said 2).
/// Two services in, each one row out. Red first: this reproduces it with a list of one row per service.
#[test]
fn two_keyless_services_are_one_row_each_in_the_group() {
    let mut choices = group_choices(&Core { configured: true, ..Default::default() });
    choices.push(Choice { id: "keyless/ovh".into(), label: "Try without a key \u{b7} OVHcloud \u{b7} needs your yes first".into(), provider: KEYLESS_GROUP.into(), name: "OVHcloud".into(), cost: "needs your yes first".into(), ..Default::default() });
    let mut p = ModelPicker::new(7000);
    assert!(p.open_at_group(&choices, 0, "Settings model", true, KEYLESS_GROUP), "the group is there");
    let th = Look::default().theme;
    let m = Metrics::new(800.0, 900.0, 1.0, 1.0, false);
    let mut c = ListCanvas::new(800.0, 900.0);
    p.draw(&mut c, &th, &m, Rect::new(0.0, 0.0, 800.0, 900.0));
    let names: Vec<String> = c.finish().a11y().iter().map(|n| n.name.clone()).collect();
    let count = |w: &str| names.iter().filter(|x| x.as_str() == w).count();
    assert_eq!(count("Kilo AI Gateway"), 1, "{names:?}");
    assert_eq!(count("OVHcloud"), 1, "{names:?}");
    assert_eq!(count("Try without a key \u{b7} 2 models"), 1, "{names:?}");
}

/// Bug (found by the shell's text sweep `monkey_tests::overflow_every_tile_at_the_largest_text_size`, chat at 800x480, 2026-12-04): in a small pane
/// at a large text size the first screen's sentence and button were drawn down over the input row ("Ask the assistant" under "...you are asked
/// before anything is sent"). Red first (the sentence ran past the field), green after the first line gave way and what does not fit is left out.
#[test]
fn the_first_screen_in_a_small_pane_with_large_text_stays_above_the_input_row() {
    for (w, h, ts) in [(360.0f32, 240.0f32, 2.0f32), (400.0, 300.0, 2.0), (800.0, 220.0, 2.0)] {
        let (mut v, _) = view(false);
        v.open();
        let th = Look::default().theme;
        let m = Metrics::new(w, h, 1.0, ts, false);
        let mut c = ListCanvas::new(w, h);
        v.draw(&mut c, &th, &m, Rect::new(0.0, 0.0, w, h));
        let l = c.finish();
        let field_y = l.ops.iter().find_map(|o| if let Op::Text { y, text, .. } | Op::TextEx { y, text, .. } = o { text.starts_with("Ask the").then_some(*y) } else { None }).unwrap_or_else(|| panic!("{w}x{h} x{ts}: the input field's hint is drawn"));
        for o in &l.ops {
            if let Op::Text { y, size, text, .. } | Op::TextEx { y, size, text, .. } = o {
                let in_note = "No model is set up yet. You can try a free one without a key or an account; you are asked before anything is sent.".contains(text.as_str()) && text.len() > 3;
                let in_hint = "Ask something, or give the assistant a task in this app.".contains(text.as_str()) && text.len() > 3;
                if in_note || in_hint {
                    assert!(*y + *size <= field_y + 0.5, "{w}x{h} x{ts}: \"{text}\" at y {y} runs down to the input row at {field_y}");
                }
            }
        }
        if let Some(Op::Hit(r, _)) = l.ops.iter().find(|o| matches!(o, Op::Hit(_, h) if h.name == "Try a free model")) {
            assert!(r.bottom() <= field_y + 0.5, "{w}x{h}: the button ends at {} above the row at {field_y}", r.bottom());
        }
    }
}
