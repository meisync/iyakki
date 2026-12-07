//! lane PK2 (2026-12-03): the picker's run-time items for the classic choosers' move: zone chips (Local, Network, Internet) that narrow the models and set
//! the group order, hiding the models the active key cannot use with a footer that says how many and why, the login button on an agent row (a tap returns
//! `Pick::Login`, the picker contacts nothing), and the hardware-fit hint and the `Model id:` line of the focused model. Written test first.
//! HOW TO REMOVE: delete this file and its `mod` line in `lib.rs`; the config items are in `modelpickercfg.rs`, the widget reads them in `modelpicker.rs`.

use crate::assistant::Choice;
use crate::geom::Rect;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::look::Look;
use crate::modelpicker::*;
use crate::modelpickercfg::*;
use crate::size::Metrics;

const BASE: u32 = 11000;

fn typed(id: &str, provider: &str, name: &str, context: u64, cost: &str, sign_in: bool) -> Choice {
    Choice { id: id.into(), label: format!("{provider} \u{b7} {name}"), provider: provider.into(), name: name.into(), context, cost: cost.into(), sign_in }
}

/// The default row, a Claude model in the Internet zone, a GPT model on this computer, an Ollama box on the network, and a sign-in model (no zone).
fn choices() -> Vec<Choice> {
    vec![
        Choice { id: "default".into(), label: "Settings model".into(), ..Default::default() },
        typed("claude/sonnet", "Claude", "Sonnet 5.5", 200_000, "$3 per million", false),
        typed("gpt/mini", "GPT", "Mini", 128_000, "", false),
        typed("ollama/lan", "Ollama", "Desk box", 0, "", false),
        typed("copilot/gpt", "GitHub Copilot", "GPT 6 Sol", 0, "", true),
    ]
}

fn zoned(cfg: ModelPickerConfig) -> ModelPickerConfig {
    cfg.zone_chips(true).zone_of("claude/sonnet", Zone::Internet).zone_of("gpt/mini", Zone::Local).zone_of("ollama/lan", Zone::Network)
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

fn action_named(l: &DisplayList, name: &str) -> u32 {
    l.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { (h.name == name).then_some(h.action) } else { None }).unwrap_or_else(|| panic!("no control {name}"))
}

fn has_control(l: &DisplayList, name: &str) -> bool {
    l.ops.iter().any(|o| matches!(o, Op::Hit(_, h) if h.name == name))
}

// ---- 1. zone chips ------------------------------------------------------------------------------------------------------------------------------------

#[test]
fn zone_chips_are_drawn_only_when_the_config_turns_them_on() {
    let mut p = ModelPicker::new(BASE);
    p.open(&choices(), 0);
    let l = draw(&mut p);
    assert!(!has_control(&l, "All zones") && !has_control(&l, "Network zone"), "no zone chips by default: {:?}", names(&l));
    p.configure(ModelPickerConfig::default().zone_chips(true));
    let l = draw(&mut p);
    for chip in ["All zones", "Local zone", "Network zone", "Internet zone"] {
        action_named(&l, chip);
    }
}

#[test]
fn choosing_a_zone_chip_keeps_only_the_models_of_that_zone_and_the_ones_with_no_zone() {
    // the groups start folded, so the test reads the group headings (each says how many models it holds)
    let mut p = ModelPicker::new(BASE);
    p.configure(zoned(ModelPickerConfig::default()));
    p.open(&choices(), 0);
    let l = draw(&mut p);
    p.action(action_named(&l, "Network zone"));
    assert_eq!(p.chosen_zone(), Some(Zone::Network), "the chip is the chosen zone");
    let n = names(&draw(&mut p));
    assert!(n.iter().any(|x| x == "Ollama \u{b7} 1 model"), "the Network group is kept: {n:?}");
    assert!(!n.iter().any(|x| x == "GPT \u{b7} 1 model" || x == "Claude \u{b7} 1 model"), "the other zones are hidden: {n:?}");
    assert!(n.iter().any(|x| x == "Settings model"), "the default row has no zone and stays: {n:?}");
    // the Local chip: the GPT group comes back, the Network one goes
    let l = draw(&mut p);
    p.action(action_named(&l, "Local zone"));
    let n = names(&draw(&mut p));
    assert!(n.iter().any(|x| x == "GPT \u{b7} 1 model") && !n.iter().any(|x| x == "Ollama \u{b7} 1 model"), "{n:?}");
    // All shows everything again
    let l = draw(&mut p);
    p.action(action_named(&l, "All zones"));
    assert_eq!(p.chosen_zone(), None);
    let n = names(&draw(&mut p));
    assert!(n.iter().any(|x| x == "Claude \u{b7} 1 model") && n.iter().any(|x| x == "Ollama \u{b7} 1 model"), "{n:?}");
}

#[test]
fn the_zone_chosen_in_the_config_is_the_one_the_dialog_opens_on() {
    let mut p = ModelPicker::new(BASE);
    p.configure(zoned(ModelPickerConfig::default()).choose_zone(Some(Zone::Internet)));
    p.open(&choices(), 0);
    assert_eq!(p.chosen_zone(), Some(Zone::Internet));
    let n = names(&draw(&mut p));
    assert!(n.iter().any(|x| x == "Claude \u{b7} 1 model") && !n.iter().any(|x| x == "Ollama \u{b7} 1 model"), "{n:?}");
}

#[test]
fn the_group_order_follows_the_chosen_zone() {
    // Claude has a model with no zone; GPT has a model on the network. With no zone the groups keep their order (Claude, then GPT); with Network
    // chosen the group with a network model comes first (the models with no zone stay, after it).
    let v = vec![
        Choice { id: "default".into(), label: "Settings model".into(), ..Default::default() },
        typed("claude/opus", "Claude", "Opus 5", 200_000, "", false),
        typed("gpt/box", "GPT", "Box", 0, "", false),
    ];
    let cfg = ModelPickerConfig::default().zone_chips(true).zone_of("gpt/box", Zone::Network);
    let mut p = ModelPicker::new(BASE);
    p.configure(cfg.clone());
    p.open(&v, 0);
    let n = names(&draw(&mut p));
    let at = |n: &[String], w: &str| n.iter().position(|x| x == w).unwrap_or_else(|| panic!("no {w}: {n:?}"));
    assert!(at(&n, "Claude \u{b7} 1 model") < at(&n, "GPT \u{b7} 1 model"), "no zone: Claude first: {n:?}");
    let l = draw(&mut p);
    p.action(action_named(&l, "Network zone"));
    let n = names(&draw(&mut p));
    assert!(at(&n, "GPT \u{b7} 1 model") < at(&n, "Claude \u{b7} 1 model"), "Network chosen: GPT first: {n:?}");
    // the same order from the config's own choice
    let mut q = ModelPicker::new(BASE);
    q.configure(cfg.choose_zone(Some(Zone::Network)));
    q.open(&v, 0);
    let n = names(&draw(&mut q));
    assert!(at(&n, "GPT \u{b7} 1 model") < at(&n, "Claude \u{b7} 1 model"), "{n:?}");
}

// ---- 2. models the active key cannot use ----------------------------------------------------------------------------------------------------------

#[test]
fn the_models_the_key_cannot_use_are_hidden_and_the_footer_says_how_many_and_why() {
    let mut p = ModelPicker::new(BASE);
    p.configure(ModelPickerConfig::default().hide_unusable(true, &["gpt/mini", "claude/sonnet"], "the active key cannot use them"));
    p.open(&choices(), 0);
    let l = draw(&mut p);
    let n = names(&l);
    assert!(!n.iter().any(|x| x == "GPT \u{b7} 1 model" || x == "Claude \u{b7} 1 model"), "the hidden groups are gone: {n:?}");
    assert!(n.iter().any(|x| x == "Ollama \u{b7} 1 model"), "a usable model stays: {n:?}");
    assert!(l.texts().iter().any(|t| *t == "2 models hidden: the active key cannot use them"), "footer: {:?}", l.texts());
}

#[test]
fn one_hidden_model_says_model_in_the_footer_and_no_hidden_models_draw_no_footer() {
    let mut p = ModelPicker::new(BASE);
    p.configure(ModelPickerConfig::default().hide_unusable(true, &["gpt/mini"], "the active key cannot use them"));
    p.open(&choices(), 0);
    assert!(draw(&mut p).texts().iter().any(|t| *t == "1 model hidden: the active key cannot use them"));
    let mut q = ModelPicker::new(BASE);
    q.configure(ModelPickerConfig::default().hide_unusable(true, &[], "the active key cannot use them"));
    q.open(&choices(), 0);
    assert!(!draw(&mut q).texts().iter().any(|t| t.contains("hidden")), "nothing hidden, no footer");
}

#[test]
fn with_hiding_off_the_unusable_models_are_still_listed_and_there_is_no_footer() {
    let mut p = ModelPicker::new(BASE);
    p.configure(ModelPickerConfig::default().hide_unusable(false, &["gpt/mini"], "the active key cannot use them"));
    p.open(&choices(), 0);
    let n = names(&draw(&mut p));
    assert!(n.iter().any(|x| x == "GPT \u{b7} 1 model"), "{n:?}");
    assert!(!draw(&mut p).texts().iter().any(|t| t.contains("hidden")));
}

// ---- 3. the login button on an agent row ----------------------------------------------------------------------------------------------------------

#[test]
fn a_login_button_on_an_agent_row_returns_its_action_as_a_login_pick_and_closes_the_chooser() {
    // the agents are a section the config must offer (the default offers models only)
    let cfg = ModelPickerConfig::default().with_kinds(&[Kind::Agents, Kind::Models]).add_agent(SmartAgent::claude_code().with_login("Log in to Claude", "login/claude-code").disabled("Log in first"));
    let mut p = ModelPicker::new(BASE);
    p.configure(cfg);
    p.open(&choices(), 0);
    assert!(!has_control(&draw(&mut p), "Log in to Claude"), "the button is shown for the focused agent row only");
    p.text("Claude Code"); // the cursor goes to the agent row
    let l = draw(&mut p);
    let a = action_named(&l, "Log in to Claude");
    assert!(p.action(a), "the picker owns the button's action");
    assert_eq!(p.take_pick(), Some(Pick::Login("login/claude-code".into())));
    assert!(!p.is_open(), "the login returns and the chooser closes");
}

#[test]
fn an_agent_without_a_login_has_no_button() {
    let cfg = ModelPickerConfig::default().with_kinds(&[Kind::Agents, Kind::Models]).add_agent(SmartAgent::copilot());
    let mut p = ModelPicker::new(BASE);
    p.configure(cfg);
    p.open(&choices(), 0);
    p.text("GitHub Copilot");
    assert!(!names(&draw(&mut p)).iter().any(|x| x.starts_with("Log in")));
}

// ---- 4. the hardware-fit hint and the Model id line ---------------------------------------------------------------------------------------------

fn fit_cfg() -> ModelPickerConfig {
    ModelPickerConfig::default()
        .hardware_fit(true)
        .model_id_line(true)
        .model_note(ModelNote::new("gpt/mini").with_fit("Fits this computer: needs 8 GB").with_model_id("gpt-mini-2026"))
}

#[test]
fn the_focused_model_shows_its_hardware_fit_hint_and_its_model_id_line() {
    let mut p = ModelPicker::new(BASE);
    p.configure(fit_cfg());
    p.open(&choices(), 0);
    p.text("Mini");
    let t = draw(&mut p).texts().iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert!(t.iter().any(|x| x == "Fits this computer: needs 8 GB"), "{t:?}");
    assert!(t.iter().any(|x| x == "Model id: gpt-mini-2026"), "{t:?}");
}

#[test]
fn the_lines_are_not_drawn_for_a_model_without_words_or_with_the_items_off() {
    let mut p = ModelPicker::new(BASE);
    p.configure(fit_cfg());
    p.open(&choices(), 0);
    p.text("Sonnet");
    let t = draw(&mut p).texts().iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert!(!t.iter().any(|x| x.starts_with("Model id:") || x.starts_with("Fits")), "{t:?}");
    let mut q = ModelPicker::new(BASE);
    q.configure(ModelPickerConfig::default().model_note(ModelNote::new("gpt/mini").with_fit("Fits").with_model_id("x")));
    q.open(&choices(), 0);
    q.text("Mini");
    let t = draw(&mut q).texts().iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert!(!t.iter().any(|x| x == "Fits" || x == "Model id: x"), "switched off: {t:?}");
}
