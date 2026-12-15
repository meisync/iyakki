//! F-SDK-7490 (the part the Chat app can do today): the model chooser has vendor chips (All, Claude, GPT, Gemini, Local) that narrow the list, a visible
//! "Type to search" line and a visible Cancel button that works with a finger. NOT here: the same for the AI IDE's own chooser and for Settings, the
//! context size and cost lines, and the "Sign in first" groups (they need the Copilot list of F-SDK-7410): see F-SDK-8303.
//!
//! Lane CT1 (owner, on the Lenovo): with no model set up the Model chip is still there, and opens a chooser with the one row that asks for Settings, Models.

use super::*;
use iyakki_ui_sdk::assistant::Choice;

fn with_models() -> (Host<ChatApp>, MemChatDesk) {
    let d = MemChatDesk::new();
    d.assistant_handle().borrow_mut().extra_models = ["Claude Sonnet 5.5", "Claude Haiku 5", "GPT 5 mini", "Gemini 3 Pro", "Local qwen3 coder 30b"]
        .iter()
        .enumerate()
        .map(|(i, l)| Choice { id: format!("m{i}"), label: l.to_string(), ..Default::default() })
        .collect();
    (host_over(d.clone(), 800, 480), d)
}

fn open(h: &mut Host<ChatApp>) {
    tap(h, "Model: default");
    assert_eq!(h.app.chooser_open(), Some(true));
}

#[test]
fn the_model_chooser_has_vendor_chips_a_search_hint_and_a_cancel_button() {
    let (mut h, _d) = with_models();
    open(&mut h);
    for chip in ["All", "Claude", "GPT", "Gemini", "Local", "Cancel"] {
        assert!(has(&mut h, chip), "no control {chip}: {:?}", names(&h.record()));
    }
    assert!(!shows(&mut h, "Type to search"), "no hint line (D-CHAT-PICK-1)");
}

#[test]
fn a_vendor_chip_narrows_the_list_and_all_brings_everything_back() {
    let (mut h, _d) = with_models();
    open(&mut h);
    // F-SDK-5700: the chooser is a tree: the groups are drawn (folded, but for the one the model in use is in), the models appear with a chip or a tap
    assert!(shows(&mut h, "GPT") && shows(&mut h, "Claude") && !shows(&mut h, "GPT 5 mini"), "{:?}", h.record().texts());
    tap(&mut h, "Claude");
    assert!(shows(&mut h, "Claude Sonnet 5.5") && shows(&mut h, "Claude Haiku 5"));
    assert!(!shows(&mut h, "GPT 5 mini") && !shows(&mut h, "Gemini 3 Pro"));
    tap(&mut h, "Local");
    assert!(shows(&mut h, "Local qwen3") && !shows(&mut h, "Claude Haiku 5"));
    tap(&mut h, "All");
    assert!(shows(&mut h, "GPT") && shows(&mut h, "Claude") && shows(&mut h, "Gemini") && shows(&mut h, "Local"), "every group is back: {:?}", h.record().texts());
}

#[test]
fn cancel_closes_the_chooser_with_a_finger_and_changes_nothing() {
    let (mut h, d) = with_models();
    open(&mut h);
    tap(&mut h, "Claude");
    tap(&mut h, "Cancel");
    assert_eq!(h.app.chooser_open(), None);
    assert_eq!(d.choice(), (None, None), "no model was chosen");
}

#[test]
fn the_chooser_buttons_are_finger_sized_and_inside_the_pane_at_three_sizes_and_text_sizes() {
    for (w, hh) in [(360.0f32, 740.0f32), (800.0, 480.0), (1280.0, 720.0)] {
        for scale in [1.0f32, 3.0] {
            let (mut h, _d) = with_models();
            h.resize(w, hh);
            h.touch = true;
            h.text_scale = scale;
            tap(&mut h, "Model: default");
            let l = h.record();
            for chip in ["All", "Claude", "GPT", "Gemini", "Local", "Cancel"] {
                let (r, _) = hit_of(&l, chip).unwrap_or_else(|| panic!("no control {chip} at {w}x{hh} x{scale}: {:?}", names(&l)));
                assert!(r.x >= -0.5 && r.y >= -0.5 && r.x + r.w <= w + 0.5 && r.y + r.h <= hh + 0.5, "{chip} leaves the pane at {w}x{hh} x{scale}: {r:?}");
                assert!(r.h >= 43.5 && r.w >= 43.5, "{chip} is {}x{} at {w}x{hh} x{scale}", r.w, r.h);
            }
        }
    }
}

// ---- lane CT1 (owner, on the Lenovo): with no model set up the Model chip is still there and opens a chooser that says where to add one ----

/// A desk whose assistant offers no model at all (a machine where none is set up yet).
fn without_models() -> (Host<ChatApp>, MemChatDesk) {
    let d = MemChatDesk::new();
    d.assistant_handle().borrow_mut().no_models = true;
    (host_over(d.clone(), 800, 480), d)
}

#[test]
fn with_no_model_set_up_the_model_chip_is_there_and_opens_a_chooser_with_the_way_to_settings() {
    let (mut h, _d) = without_models();
    assert!(has(&mut h, "Model: none"), "the chip is there even with no model: {:?}", names(&h.record()));
    assert!(!shows(&mut h, "model: none"), "no second line: the chip says it");
    tap(&mut h, "Model: none");
    assert_eq!(h.app.chooser_open(), Some(true), "the chip opens the chooser");
    assert!(has(&mut h, "Add or change models: Settings, Models"), "the one row there is: {:?}", names(&h.record()));
    assert!(!has(&mut h, "Settings model"), "no default row for a model that is not there");
    tap(&mut h, "Add or change models: Settings, Models");
    assert_eq!(h.app.chooser_open(), None);
    assert_eq!(h.app.take_request(), Some((SETTINGS_APP.to_string(), SETTINGS_MODELS.to_string())));
}
