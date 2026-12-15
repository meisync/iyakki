//! AG1 (2026-12-03, owner decision): the smart-agent rows of the one model picker. A tap or click on an agent row folds or unfolds it and picks
//! nothing (so a touch user reaches the agent's models); a `Use this agent` button under the tree picks the agent; a tap on a model row inside still
//! picks that model; Enter on an agent row keeps picking the agent (the keyboard's choose key); Right and Left fold and unfold the row.
//! Written test first: the first red run was the old behaviour (a tap picked the agent). HOW TO REMOVE: delete this file and its `mod` line in `lib.rs`;
//! the behaviour is in `modelpicker.rs` (`agent_row_id`, `action`, `draw`).

use crate::assistant::Choice;
use crate::event::UiKey;
use crate::geom::Rect;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::listview::ACTIONS as TREE_ACTIONS;
use crate::look::Look;
use crate::modelpicker::*;
use crate::modelpickercfg::*;
use crate::size::Metrics;

const BASE: u32 = 13000;

fn choices() -> Vec<Choice> {
    vec![
        Choice { id: "default".into(), label: "Settings model".into(), ..Default::default() },
        Choice { id: "gpt/mini".into(), label: "GPT \u{b7} Mini".into(), provider: "GPT".into(), name: "Mini".into(), ..Default::default() },
    ]
}

/// One agent (Claude Code) with one model folded under it; `disabled` makes the agent shown but not choosable.
fn agent_cfg(disabled: bool) -> ModelPickerConfig {
    let agent = SmartAgent::claude_code().with_models(vec![Choice::new("claude-opus", "Claude Opus")]);
    let agent = if disabled { agent.disabled("Log in first") } else { agent };
    ModelPickerConfig::default().with_kinds(&[Kind::Agents, Kind::Models]).add_agent(agent)
}

fn agent_picker(disabled: bool) -> ModelPicker {
    let mut p = ModelPicker::new(BASE);
    p.configure(agent_cfg(disabled));
    p
}

fn draw(p: &mut ModelPicker) -> DisplayList {
    let th = Look::default().theme;
    let m = Metrics::new(800.0, 900.0, 1.0, 1.0, false);
    let mut c = ListCanvas::new(800.0, 900.0);
    p.draw(&mut c, &th, &m, Rect::new(0.0, 0.0, 800.0, 900.0));
    c.finish()
}

fn names(l: &DisplayList) -> Vec<String> {
    l.a11y().iter().map(|n| n.name.clone()).collect()
}

fn has_control(l: &DisplayList, name: &str) -> bool {
    l.ops.iter().any(|o| matches!(o, Op::Hit(_, h) if h.name == name))
}

fn action_named(l: &DisplayList, name: &str) -> u32 {
    l.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { (h.name == name).then_some(h.action) } else { None }).unwrap_or_else(|| panic!("no control {name}"))
}

fn shows_model(p: &mut ModelPicker) -> bool {
    names(&draw(p)).iter().any(|x| x == "Claude Opus")
}

#[test]
fn a_tap_on_an_agent_row_folds_and_unfolds_it_and_picks_nothing() {
    let mut p = agent_picker(false);
    p.open(&choices(), 0);
    assert!(!shows_model(&mut p), "the agent's models are folded at the start");
    let row = action_named(&draw(&mut p), "Claude Code");
    assert!(p.action(row), "the picker owns the row");
    assert!(p.take_pick().is_none() && p.is_open(), "a tap on the agent row picks nothing and the chooser stays open");
    assert!(shows_model(&mut p), "the tap unfolds the row");
    let row = action_named(&draw(&mut p), "Claude Code");
    p.action(row);
    assert!(!shows_model(&mut p), "a second tap folds it again");
    assert!(p.take_pick().is_none() && p.is_open());
}

#[test]
fn the_use_this_agent_button_picks_the_agent_and_shows_for_the_focused_agent_row() {
    let mut p = agent_picker(false);
    p.open(&choices(), 0);
    assert!(!has_control(&draw(&mut p), "Use this agent"), "no button while the cursor is on the Settings model row");
    let row = action_named(&draw(&mut p), "Claude Code");
    p.action(row); // the tap folds the row and leaves the cursor on it
    let l = draw(&mut p);
    assert!(has_control(&l, "Use this agent"), "the button shows for the focused agent row");
    assert!(p.action(action_named(&l, "Use this agent")));
    assert_eq!(p.take_pick(), Some(Pick::Agent("claude-code".into())));
    assert!(!p.is_open(), "the pick closes the chooser");
}

#[test]
fn a_touch_tap_on_a_model_row_inside_an_agent_still_picks_that_model() {
    let mut p = agent_picker(false);
    p.open(&choices(), 0);
    let row = action_named(&draw(&mut p), "Claude Code");
    p.action(row); // unfolds
    assert!(p.take_pick().is_none(), "the first tap unfolds the row and picks nothing");
    let model = action_named(&draw(&mut p), "Claude Opus");
    p.action(model);
    assert_eq!(p.take_pick(), Some(Pick::Agent("claude-code/claude-opus".into())));
    assert!(!p.is_open());
}

/// Down until the cursor is on the agent row (the section heading and the Settings row come first; a search cannot reach a branch).
fn cursor_to_agent_row(p: &mut ModelPicker) {
    for _ in 0..10 {
        if p.cursor_row_id().as_deref() == Some("agent/claude-code") {
            return;
        }
        p.key(UiKey::Down);
    }
    panic!("the cursor never reached the agent row: {:?}", p.cursor_row_id());
}

#[test]
fn enter_on_an_agent_row_still_picks_the_agent_on_the_keyboard() {
    // Enter is the keyboard's choose key (the picker's own words say so); Right and Left are the fold keys, so Enter keeps its meaning
    let mut p = agent_picker(false);
    p.open(&choices(), 0);
    cursor_to_agent_row(&mut p);
    p.key(UiKey::Enter);
    assert_eq!(p.take_pick(), Some(Pick::Agent("claude-code".into())));
}

#[test]
fn right_and_left_fold_and_unfold_the_agent_row_on_the_keyboard() {
    let mut p = agent_picker(false);
    p.open(&choices(), 0);
    cursor_to_agent_row(&mut p);
    assert!(!shows_model(&mut p), "folded to start");
    p.key(UiKey::Right);
    assert!(shows_model(&mut p), "Right unfolds the focused agent row");
    p.key(UiKey::Left);
    assert!(!shows_model(&mut p), "Left folds it again");
    assert!(p.take_pick().is_none() && p.is_open(), "the fold keys pick nothing");
}

#[test]
fn a_disabled_agent_has_the_button_but_it_says_why_and_picks_nothing() {
    let mut p = agent_picker(true);
    p.open(&choices(), 0);
    let row = action_named(&draw(&mut p), "Claude Code");
    p.action(row);
    let l = draw(&mut p);
    assert!(p.action(action_named(&l, "Use this agent")));
    assert!(p.take_pick().is_none() && p.is_open(), "a disabled agent is not picked");
    assert_eq!(p.note(), "Log in first");
}

#[test]
fn in_a_several_choice_a_tap_on_an_agent_row_folds_it_and_the_use_button_ticks_it() {
    let mut p = ModelPicker::new(BASE);
    p.configure(agent_cfg(false).several(true));
    p.open(&choices(), 0);
    let row = action_named(&draw(&mut p), "Claude Code");
    p.action(row);
    assert!(shows_model(&mut p), "the tap folds or unfolds the row, it does not tick it");
    let use_agent = action_named(&draw(&mut p), "Use this agent");
    p.action(use_agent);
    let done = action_named(&draw(&mut p), "Done");
    p.action(done);
    assert_eq!(p.take_picks(), vec![Pick::Agent("claude-code".into())], "the button ticks the agent for Done");
}

#[test]
fn the_app_gives_the_use_button_its_own_words_through_the_config() {
    // the words are the app's: an app that says "Pick this agent" gets that button, and the default words are not drawn
    let mut p = ModelPicker::new(BASE);
    p.configure(agent_cfg(false).use_agent_words("Pick this agent"));
    p.open(&choices(), 0);
    let row = action_named(&draw(&mut p), "Claude Code");
    p.action(row);
    let l = draw(&mut p);
    assert!(has_control(&l, "Pick this agent"), "the app's words are drawn on the button");
    assert!(!has_control(&l, "Use this agent"), "the default words are replaced");
    assert!(p.action(action_named(&l, "Pick this agent")));
    assert_eq!(p.take_pick(), Some(Pick::Agent("claude-code".into())));
}

#[test]
fn the_action_range_grows_by_one_for_the_use_button() {
    // the picker's numbers: the tree's, the chips, Cancel, Close, Done, the zone chips, the login button and now the Use button
    // F-SDK-7490n added 160 numbers for the Manage models dialog's own rows after the fixed ones (no earlier number moved)
    assert_eq!(ACTIONS, TREE_ACTIONS + 21 + 160, "ACTIONS counts the new Use button after the login button");
}
