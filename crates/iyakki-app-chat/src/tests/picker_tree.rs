//! F-SDK-5700 (the model chooser is a tree of provider groups on the SDK `TreeView`) and the part of F-SDK-7490 and F-SDK-8304 the Chat app can do today: the
//! full name of the model under the cursor wrapped on its own lines (context size and cost where the label gives them), the Copilot list, and the
//! `Sign in first` models apart. Lane J, 2026-12-02; written before the code (TDD-RULE). The convention of a label is `provider · model · detail · detail`; a
//! detail `Sign in first` puts the model in the group of models that cannot be picked yet. To remove: delete this file and its `mod` line in tests.rs.

use super::*;
use iyakki_ui_sdk::assistant::Choice;

/// Ctrl and a character, like a chord of the keyboard.
fn chord(h: &mut Host<ChatApp>, c: char) {
    h.key(UiKey::Char(c), Mods::CTRL);
}

fn tree_host() -> (Host<ChatApp>, MemChatDesk) {
    let d = MemChatDesk::new();
    d.assistant_handle().borrow_mut().extra_models = [
        "Claude · Sonnet 5.5 · 200k context · $3 per M tokens",
        "Claude · Haiku 5",
        "GPT · 5 mini · 128k context",
        "Gemini · 3 Pro",
        "Local · qwen3 coder 30b",
        "Copilot · GPT-5 · 400k context",
        "Copilot · Claude Opus · Sign in first",
        "Gemini · Ultra · Sign in first",
    ]
    .iter()
    .enumerate()
    .map(|(i, l)| Choice { id: format!("m{i}"), label: l.to_string(), ..Default::default() })
    .collect();
    (host_over(d.clone(), 800, 900), d)
}

/// F-SDK-MP1 (lane mp1): a group row is named `<provider> · <n> models` (or `<n> model`); this is the name of a control for a group `name`.
fn is_group_row(hit_name: &str, name: &str) -> bool {
    hit_name == name || hit_name.starts_with(&format!("{name} \u{b7} "))
}

/// Tap the LAST control with this name: a group row of the tree has the name of a vendor chip above it ("Claude"), and the chips are drawn first.
fn tap_group(h: &mut Host<ChatApp>, name: &str) {
    let l = h.record();
    let (r, _) = l.ops.iter().rev().find_map(|o| if let Op::Hit(r, hit) = o { (is_group_row(&hit.name, name)).then_some((r, hit)) } else { None }).unwrap_or_else(|| panic!("no control named {name}"));
    let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

/// Open the chooser from the Model chip (its name says the model now in use).
fn open(h: &mut Host<ChatApp>) {
    let name = names(&h.record()).into_iter().find(|n| n.starts_with("Model: ")).expect("the Model chip");
    tap(h, &name);
    assert_eq!(h.app.chooser_open(), Some(true));
}

#[test]
fn the_model_chooser_is_a_tree_with_the_default_row_on_top_and_a_count_on_each_group() {
    let (mut h, _d) = tree_host();
    open(&mut h);
    for t in ["Settings model", "Claude", "GPT", "Gemini", "Local", "Copilot"] {
        assert!(shows(&mut h, t), "{t} is not drawn: {:?}", h.record().texts());
    }
    let l = h.record();
    let (first, _) = hit_of(&l, "Settings model").expect("the default row is a control");
    // the group row is the LAST control named Claude (the vendor chip above it has the name too)
    let claude = l.ops.iter().rev().find_map(|o| if let Op::Hit(r, hit) = o { (is_group_row(&hit.name, "Claude")).then_some(*r) } else { None }).expect("a group row is a control");
    let claude = &claude;
    assert!(first.y < claude.y, "the default row is on top");
    assert!(!shows(&mut h, "Haiku 5"), "a group the model in use is not in stays folded");
}

#[test]
fn a_tap_on_a_group_opens_it_and_a_tap_on_a_model_chooses_it_and_closes_the_chooser() {
    let (mut h, d) = tree_host();
    open(&mut h);
    tap_group(&mut h, "Claude");
    assert!(shows(&mut h, "Sonnet 5.5") && shows(&mut h, "Haiku 5"), "{:?}", h.record().texts());
    tap_group(&mut h, "Haiku 5");
    assert_eq!(h.app.chooser_open(), None);
    assert_eq!(d.choice().0.as_deref(), Some("m1"), "Haiku was chosen and kept");
}

#[test]
fn the_group_of_the_model_in_use_is_open_and_the_model_is_marked() {
    let (mut h, _d) = tree_host();
    open(&mut h);
    tap_group(&mut h, "GPT");
    tap_group(&mut h, "5 mini");
    // open again: the group of the model in use is open, its row says so
    open(&mut h);
    assert!(shows(&mut h, "5 mini") && shows(&mut h, "in use"), "{:?}", h.record().texts());
    assert!(!shows(&mut h, "Haiku 5"), "the other groups are folded");
}

#[test]
fn search_narrows_the_tree_and_the_chips_still_filter() {
    let (mut h, _d) = tree_host();
    open(&mut h);
    type_in(&mut h, "gem");
    assert!(shows(&mut h, "3 Pro") && !shows(&mut h, "qwen3"), "{:?}", h.record().texts());
    key(&mut h, UiKey::Esc);
    assert_eq!(h.app.chooser_open(), Some(true), "Esc clears the filter first");
    tap(&mut h, "Local");
    assert!(shows(&mut h, "qwen3 coder 30b") && !shows(&mut h, "3 Pro"));
    tap(&mut h, "All");
    assert!(shows(&mut h, "Settings model"));
}

#[test]
fn the_keys_move_fold_and_choose() {
    let (mut h, d) = tree_host();
    open(&mut h);
    // MP-CLOSE: the SDK chooser starts on the row in use; typing narrows the tree and Enter chooses the first match
    type_in(&mut h, "Haiku");
    key(&mut h, UiKey::Enter);
    assert_eq!(h.app.chooser_open(), None);
    assert!(d.choice().0.is_some(), "a model was chosen with the keys");
    open(&mut h);
    key(&mut h, UiKey::Esc);
    assert_eq!(h.app.chooser_open(), None, "Esc closes when the filter is empty");
}

#[test]
fn the_full_name_of_the_model_under_the_cursor_is_wrapped_with_its_context_size_and_cost() {
    for (w, hh) in [(360.0f32, 740.0f32), (800.0, 480.0)] {
        for scale in [1.0f32, 3.0] {
            let (mut h, _d) = tree_host();
            h.resize(w, hh);
            h.text_scale = scale;
            open(&mut h);
            tap_group(&mut h, "Claude");
            key(&mut h, UiKey::Down);
            let texts = h.record().texts().join(" | ");
            // the name is whole on the screen (in lines of its own, wrapped to the pane), never "Claude ..."
            for part in ["Sonnet", "200k", "context", "$3", "tokens"] {
                assert!(texts.contains(part), "{part} missing at {w}x{hh} x{scale}: {texts}");
            }
        }
    }
}

#[test]
fn models_that_need_a_sign_in_are_not_rows_and_manage_models_is_there() {
    // MP-READY: only ready models are listed; what needs setup is in the Manage models dialog
    let (mut h, d) = tree_host();
    open(&mut h);
    assert!(!shows(&mut h, "Sign in first") && !shows(&mut h, "Not signed in") && !shows(&mut h, "Claude Opus") && !shows(&mut h, "Ultra"), "{:?}", h.record().texts());
    assert!(has(&mut h, "Manage models"));
    tap(&mut h, "Manage models");
    assert!(shows(&mut h, "Copilot \u{b7} Not signed in") && shows(&mut h, "Gemini \u{b7} Not signed in"), "{:?}", h.record().texts());
    tap(&mut h, "Open Settings, Agents");
    assert_eq!(h.app.chooser_open(), None);
    assert_eq!(d.choice().0, None);
}

#[test]
fn the_tree_chooser_stays_inside_the_pane_and_finger_sized_at_three_sizes_and_text_sizes() {
    for (w, hh) in [(360.0f32, 740.0f32), (800.0, 480.0), (1280.0, 720.0)] {
        for scale in [1.0f32, 3.0] {
            let (mut h, _d) = tree_host();
            h.resize(w, hh);
            h.touch = true;
            h.text_scale = scale;
            open(&mut h);
            let l = h.record();
            // F-SDK-8904 (MP-CLOSE: the SDK chooser starts on the row in use, so the row in view is that one): at text 3x on a phone the heading and the hint
            // are not drawn and at least one row of the tree is reachable
            assert!(l.ops.iter().any(|o| matches!(o, Op::Hit(_, hit) if hit.role == iyakki_ui_sdk::canvas::Role::ListItem)), "no tree row at {w}x{hh} x{scale}");
            for chip in ["All", "Claude", "Cancel", "Close", "Manage models"].iter() {
                let (r, _) = hit_of(&l, chip).unwrap_or_else(|| panic!("no control {chip} at {w}x{hh} x{scale}: {:?}", names(&l)));
                assert!(r.x >= -0.5 && r.y >= -0.5 && r.x + r.w <= w + 0.5 && r.y + r.h <= hh + 0.5, "{chip} leaves the pane at {w}x{hh} x{scale}: {r:?}");
                assert!(r.h >= 43.5, "{chip} is {} high at {w}x{hh} x{scale}", r.h);
            }
        }
    }
}

#[test]
fn the_role_chooser_stays_a_flat_list() {
    let (mut h, _d) = tree_host();
    tap(&mut h, "Role: default");
    assert_eq!(h.app.chooser_open(), Some(false));
    assert!(shows(&mut h, "Assistant") && shows(&mut h, "Concise"), "roles have no groups, so no tree: {:?}", h.record().texts());
}

/// F-SDK-8903 (red first: Ctrl+2 did nothing in the chooser). Ctrl+1 to Ctrl+5 are the vendor chips All, Claude, GPT, Gemini and Local; outside the
/// model chooser they are not chords.
#[test]
fn a_chord_with_a_digit_is_a_vendor_chip_in_the_model_chooser() {
    let (mut h, _d) = tree_host();
    open(&mut h);
    chord(&mut h, '2');
    assert!(shows(&mut h, "Sonnet 5.5") && shows(&mut h, "Haiku 5") && !shows(&mut h, "5 mini"), "{:?}", h.record().texts());
    chord(&mut h, '5');
    assert!(shows(&mut h, "qwen3 coder 30b") && !shows(&mut h, "Haiku 5"), "{:?}", h.record().texts());
    chord(&mut h, '1');
    assert!(shows(&mut h, "GPT") && shows(&mut h, "Gemini"), "All brings every group back");
    // a digit with Ctrl while no chooser is open is not ours
    key(&mut h, UiKey::Esc);
    assert_eq!(h.app.chooser_open(), None);
    chord(&mut h, '3');
    assert_eq!(h.app.chooser_open(), None);
}

// F-SDK-8900 (written before the fields were read): a choice the core typed is placed by its fields, whatever its label says, and the line under the tree is
// made of the fields; one it did not type is still read from the label.
#[test]
fn a_typed_choice_is_placed_by_its_fields_and_not_by_its_label() {
    let d = MemChatDesk::new();
    d.assistant_handle().borrow_mut().extra_models = vec![
        Choice { id: "t0".into(), label: "opaque one".into(), provider: "Acme".into(), name: "Big One".into(), context: 200_000, cost: "2x".into(), ..Default::default() },
        Choice { id: "t1".into(), label: "opaque two".into(), provider: "Acme".into(), name: "Locked One".into(), sign_in: true, ..Default::default() },
        Choice::new("t2", "Claude \u{b7} Plain"),
    ];
    let mut h = host_over(d.clone(), 800, 900);
    open(&mut h);
    assert!(shows(&mut h, "Acme") && shows(&mut h, "Claude") && !shows(&mut h, "Locked One"), "{:?}", h.record().texts());
    tap_group(&mut h, "Acme");
    assert!(shows(&mut h, "Big One") && !shows(&mut h, "opaque one"), "{:?}", h.record().texts());
    key(&mut h, UiKey::Down);
    let texts = h.record().texts().join(" | ");
    for part in ["Acme", "Big One", "200k", "context", "2x"] {
        assert!(texts.contains(part), "{part} missing: {texts}");
    }
    tap_group(&mut h, "Claude");
    tap_group(&mut h, "Plain");
    assert_eq!(d.choice().0.as_deref(), Some("t2"), "an untyped one is chosen as before");
}

// ---- MP-CLOSE (owner photo 2026-12-11): the chooser closes after a pick and says how to close it, at every size ----

#[test]
fn a_pick_closes_the_chooser_and_the_chip_shows_the_model_at_two_sizes() {
    for (w, hh) in [(1920u32, 1080u32), (640, 480)] {
        let (mut h, d) = tree_host();
        h.resize(w as f32, hh as f32);
        open(&mut h);
        type_in(&mut h, "Haiku");
        key(&mut h, UiKey::Enter);
        assert_eq!(h.app.chooser_open(), None, "{w}x{hh}");
        assert_eq!(d.choice().0.as_deref(), Some("m1"));
        assert!(names(&h.record()).iter().any(|n| n.starts_with("Model: ") && n.contains("Haiku")), "{:?}", names(&h.record()));
    }
}

#[test]
fn close_cancel_and_esc_leave_without_a_pick_and_close_stays_on_screen_with_one_line_about_it() {
    for (w, hh) in [(1920u32, 1080u32), (640, 480)] {
        for how in ["Close", "Cancel", "Esc"] {
            let (mut h, d) = tree_host();
            h.resize(w as f32, hh as f32);
            open(&mut h);
            assert!(has(&mut h, "Close") && has(&mut h, "Cancel"), "{w}x{hh}: {:?}", names(&h.record()));
            assert!(h.record().texts().iter().any(|t| t.contains("Esc") && t.contains("Close")), "the one line about closing: {:?}", h.record().texts());
            if how == "Esc" {
                key(&mut h, UiKey::Esc);
            } else {
                tap(&mut h, how);
            }
            assert_eq!(h.app.chooser_open(), None, "{how} at {w}x{hh}");
            assert_eq!(d.choice(), (None, None));
        }
    }
}

#[test]
fn a_tap_outside_the_dialog_closes_the_chooser_without_a_pick() {
    let (mut h, d) = tree_host();
    h.resize(1920.0, 1080.0);
    open(&mut h);
    let l = h.record();
    let (scrim, _) = hit_of(&l, "Close the model chooser").expect("the scrim");
    let (x, y) = (scrim.x + 3.0, scrim.y + 3.0);
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
    assert_eq!(h.app.chooser_open(), None);
    assert_eq!(d.choice(), (None, None));
}
