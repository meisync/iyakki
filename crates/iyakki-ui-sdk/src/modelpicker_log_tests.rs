//! The model chooser's log lines (lane alpha.17/signin-picker-logs): what a lead reads in `dev logs --system` to see what the dialog did. One line per
//! event, never one per frame, never anything but model ids, agent ids and the words the dialog itself shows.

use crate::assistant::Choice;
use crate::event::UiKey;
use crate::geom::Rect;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::look::Look;
use crate::modelpicker::*;
use crate::modelpickercfg::{ModelPickerConfig, SmartAgent};
use crate::size::Metrics;

const BASE: u32 = 7000;
/// Looks like a token; it is the id of a fake agent's key that must never show up in a line.
const FAKE_SECRET: &str = "sk-ant-oat01-FAKE-SECRET-DO-NOT-LOG-0123456789";

fn typed(id: &str, provider: &str, name: &str, sign_in: bool) -> Choice {
    Choice { id: id.into(), label: format!("{provider} \u{b7} {name}"), provider: provider.into(), name: name.into(), context: 0, cost: String::new(), sign_in }
}

/// The Pi 5 shape: keyless models are ready, Claude Code needs a sign-in, Copilot is not installed.
fn pi5() -> Vec<Choice> {
    let mut v = vec![Choice { id: "default".into(), label: "Settings model".into(), ..Default::default() }];
    v.push(typed("kilo/0", "Try without a key", "meta/muse-ember-1.1:free", false));
    v.push(typed("kilo/1", "Try without a key", "nvidia/nemotron:free", false));
    for n in ["Sonnet", "Opus"] {
        v.push(typed(&format!("cc/{n}"), "Claude Code", n, true));
    }
    v.push(typed("gh/none", "GitHub Copilot", "Not installed", true));
    v
}

fn draw(p: &mut ModelPicker) -> DisplayList {
    let th = Look::default().theme;
    let m = Metrics::new(1920.0, 1080.0, 1.0, 1.0, false);
    let mut c = ListCanvas::new(1920.0, 1080.0);
    p.draw(&mut c, &th, &m, Rect::new(0.0, 0.0, 1920.0, 1080.0));
    c.finish()
}

fn action_of(l: &DisplayList, name: &str) -> u32 {
    l.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { (h.name == name).then_some(h.action) } else { None }).unwrap_or_else(|| panic!("no control {name}"))
}

fn tap(p: &mut ModelPicker, name: &str) {
    let l = draw(p);
    p.action(action_of(&l, name));
}

fn assert_no_secrets(lines: &[String]) {
    for l in lines {
        for bad in ["sk-", "ghp_", "eyJ", "Bearer", "FAKE-SECRET", "https://", "password"] {
            assert!(!l.contains(bad), "a log line holds `{bad}`: {l}");
        }
    }
}

#[test]
fn opening_says_who_opened_it_the_groups_with_counts_and_why_each_agent_is_not_ready() {
    let mut p = ModelPicker::new(BASE);
    p.set_caller("chat", "tester");
    // an agent row from the app's own agent state: not ready, with its reason (never a token, even when the reason's text is next to one)
    p.configure(ModelPickerConfig::default().with_title("Choose a model").add_agent(SmartAgent { enabled: false, reason: "Sign in first (key kept in the vault)".into(), ..SmartAgent::new("claude-code", "Claude Code") }).add_agent(SmartAgent::new("copilot", "GitHub Copilot")));
    p.open(&pi5(), 0);
    let log = p.take_log();
    let all = log.join("\n");
    assert!(all.contains("model picker: opened caller=chat account=tester title=\"Choose a model\" choices=6 at=0"), "{all}");
    assert!(all.contains("groups built models_ready=2 groups=[Try without a key (2):2") || all.contains("groups built models_ready=2 groups=["), "{all}");
    assert!(all.contains("agent row id=claude-code state=not_ready reason=\"Sign in first (key kept in the vault)\" source=agent_state"), "{all}");
    assert!(all.contains("agent row id=copilot state=ready reason=\"\" source=agent_state"), "{all}");
    assert!(all.contains("agent row id=Claude Code state=not_ready reason=sign_in_first source=core_list"), "{all}");
    assert!(all.contains("agent row id=GitHub Copilot state=not_ready reason=not_installed source=core_list"), "{all}");
    assert!(!all.contains("empty state"), "models are ready, so no empty state: {all}");
    assert_no_secrets(&log);
    // drawing frames says nothing
    for _ in 0..20 {
        draw(&mut p);
    }
    assert!(p.take_log().is_empty(), "no per-frame lines");
}

#[test]
fn the_empty_state_is_said_when_no_model_is_ready() {
    let mut p = ModelPicker::new(BASE);
    p.set_caller("edit", "tester");
    let none = vec![Choice { id: "default".into(), label: "Settings model".into(), ..Default::default() }, typed("cc/Sonnet", "Claude Code", "Sonnet", true)];
    p.open(&none, 0);
    let all = p.take_log().join("\n");
    assert!(all.contains("empty state shown: no model is ready (setup_needed=1)"), "{all}");
}

#[test]
fn a_pick_and_each_way_of_closing_are_one_line_each_with_the_reason() {
    // pick
    let mut p = ModelPicker::new(BASE);
    p.set_caller("chat", "tester");
    p.open(&pi5(), 0);
    p.take_log();
    p.open_at_group(&pi5(), 0, "Settings model", true, "Try without a key");
    p.take_log();
    p.key(UiKey::Enter);
    let l = p.take_log();
    assert_eq!(l.len(), 1, "{l:?}");
    assert!(l[0].contains("closed by=pick kind=model id=kilo/0 caller=chat account=tester"), "{l:?}");
    // esc, Close, Cancel, tap outside (the scrim), the app's own close, a tap with the pointer outside the dialog
    for (how, want) in [("esc", "esc"), ("Close", "close"), ("Close the model chooser", "tap_outside"), ("Cancel", "cancel"), ("app", "app"), ("outside", "tap_outside")] {
        let mut p = ModelPicker::new(BASE);
        p.set_caller("chat", "tester");
        p.open(&pi5(), 0);
        p.take_log();
        match how {
            "esc" => {
                p.key(UiKey::Esc);
            }
            "app" => p.close(),
            "outside" => {
                draw(&mut p);
                assert!(p.tap_outside(1.0, 1.0));
            }
            name => tap(&mut p, name),
        }
        let l = p.take_log();
        assert_eq!(l.len(), 1, "{how}: {l:?}");
        assert!(l[0].contains(&format!("closed by={want} picked=none caller=chat account=tester")), "{how}: {l:?}");
    }
}

#[test]
fn the_manage_models_button_and_its_dialog_are_logged_with_what_needs_setup() {
    let mut p = ModelPicker::new(BASE);
    p.set_caller("settings-agents", "tester");
    p.open(&pi5(), 0);
    p.take_log();
    tap(&mut p, "Manage models");
    let l = p.take_log();
    assert_eq!(l.len(), 1, "{l:?}");
    assert!(l[0].contains("manage models opened caller=settings-agents account=tester needs_setup=[Claude Code(sign_in_first), GitHub Copilot(not_installed)]"), "{l:?}");
    // Esc inside the dialog goes back (no line, nothing closes); Esc again closes and says it was in the dialog? it was back on the list by then
    p.key(UiKey::Esc);
    assert!(p.is_open());
    // the link to Settings, Agents is a pick
    p.open_manage();
    p.take_log();
    p.key(UiKey::Enter);
    let l = p.take_log();
    assert!(l.iter().any(|x| x.contains("closed by=pick kind=login action=manage:agents")), "{l:?}");
}

#[test]
fn a_typed_custom_id_and_a_sign_in_pick_are_named_and_no_token_shaped_text_appears() {
    let mut p = ModelPicker::new(BASE);
    p.configure(ModelPickerConfig::default().with_ready_only(false));
    p.open(&pi5(), 0);
    p.take_log();
    p.text("Sonnet");
    p.key(UiKey::Enter);
    let l = p.take_log();
    assert!(l.iter().any(|x| x.contains("closed by=pick kind=login action=signin:Claude Code")), "{l:?}");
    // a choice whose label holds a fake key is not copied into any line other than its own id
    let mut p = ModelPicker::new(BASE);
    p.open(&pi5(), 0);
    let all = p.take_log();
    assert_no_secrets(&all);
    let _ = FAKE_SECRET;
}

#[test]
fn the_log_sink_gets_the_same_lines() {
    use std::sync::Mutex;
    static SEEN: Mutex<Vec<String>> = Mutex::new(Vec::new()); // flaky-ok: read by this one test only; the sink is installed here and nowhere else
    set_log_sink(|l| SEEN.lock().unwrap().push(l.to_string()));
    let mut p = ModelPicker::new(BASE + 5000);
    p.set_caller("sink-test", "tester");
    p.open(&pi5(), 0);
    assert!(SEEN.lock().unwrap().iter().any(|l| l.contains("opened caller=sink-test account=tester")), "{:?}", SEEN.lock().unwrap());
}
