//! The three-tab layout of VOICE (owner feedback 2026-12-17, written before the layout): Read aloud, Dictate (with the Record only mode) and My IYAKKI as a tab bar,
//! each page a designed screen. The tests read the display list the way the SDK apps' tests do: the tab names, that each primary control exists, the order the keyboard walk
//! visits, nothing outside the pane or overlapping at three sizes and text 1x and 3x, and that no behaviour of the old Recorder page was lost.

use iyakki_ui_sdk::dictate::MemDictate;
use iyakki_ui_sdk::mine::MemMine;
use iyakki_ui_sdk::recorder::MemRecorder;

use super::*;

fn full(mem: &MemVoice, w: u32, hh: u32) -> Host<VoiceApp> {
    let app = VoiceApp::new(Box::new(mem.clone())).with_dictate(Box::new(MemDictate::new())).with_recorder(Box::new(MemRecorder::new())).with_mine(Box::new(MemMine::new()));
    Host::new(app, Look::default(), Arrangement::single(w, hh), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

fn role_names(l: &DisplayList, role: Role) -> Vec<String> {
    l.a11y().into_iter().filter(|n| n.role == role).map(|n| n.name).collect()
}

fn index_of(l: &DisplayList, name: &str) -> usize {
    names(l).iter().position(|n| n == name).unwrap_or_else(|| panic!("no control named {name}: {:?}", names(l)))
}

#[test]
fn the_pane_has_three_tabs_named_read_aloud_dictate_and_my_iyakki_and_no_recorder_tab() {
    let mem = MemVoice::demo();
    let mut h = full(&mem, 800, 700);
    let l = h.record();
    assert_eq!(role_names(&l, Role::Tab), ["Read aloud", "Dictate", "My IYAKKI"]);
    assert!(!has_control(&l, "Recorder") && !has_control(&l, "Back"), "{:?}", names(&l));
    assert_eq!(h.app.tab_name(), "Read aloud");
}

#[test]
fn a_host_with_only_read_aloud_shows_no_tab_bar() {
    let mem = MemVoice::demo();
    let mut h = host(&mem, 800, 700);
    assert!(role_names(&h.record(), Role::Tab).is_empty());
}

#[test]
fn the_read_aloud_tab_has_its_big_button_its_icon_toolbar_and_the_voice_chip() {
    let mem = MemVoice::demo();
    let mut h = full(&mem, 800, 900);
    let l = h.record();
    for n in ["Start reading", "Open file", "Paste", "Clear", "Stop", "Read selection", "Voice: Kokoro (this computer)", "Slower", "Faster"] {
        assert!(has_control(&l, n), "{n} in {:?}", names(&l));
    }
    assert!(has_text(&l, "Read aloud") && has_text(&l, "Ready to read"), "{:?}", l.texts());
    type_text(&mut h, TEXT);
    assert!(has_text(&h.record(), "13 words"), "{:?}", h.record().texts());
}

#[test]
fn the_dictate_tab_has_the_big_record_button_the_meter_the_transcript_toolbar_and_the_mode_switch() {
    let mem = MemVoice::demo();
    let mut h = full(&mem, 800, 900);
    tap(&mut h, "Dictate");
    assert_eq!(h.app.tab_name(), "Dictate");
    let l = h.record();
    assert_eq!(role_names(&l, Role::Tab), ["Read aloud", "Dictate", "My IYAKKI", "Speech to text", "Record only"]);
    for n in ["Start recording", "Cancel recording", "Microphone", "Copy", "Copy and clear", "Clear", "Microphone level"] {
        assert!(has_control(&l, n), "{n} in {:?}", names(&l));
    }
    assert!(has_text(&l, "Not recording") && has_text(&l, "Transcript"));
}

#[test]
fn record_only_is_a_mode_of_the_dictate_tab_and_keeps_every_recorder_control() {
    let mem = MemVoice::demo();
    let mut h = full(&mem, 800, 900);
    tap(&mut h, "Dictate");
    tap(&mut h, "Record only");
    assert_eq!(h.app.tab_name(), "Dictate");
    assert!(h.app.recorder_page().is_some() && h.app.dictate_page().is_none());
    let l = h.record();
    for n in ["Start recording", "Play", "Rename", "Delete", "Microphone level"] {
        assert!(has_control(&l, n), "{n} in {:?}", names(&l));
    }
    tap(&mut h, "Speech to text");
    assert!(h.app.dictate_page().is_some() && h.app.recorder_page().is_none());
}

#[test]
fn the_my_iyakki_tab_has_the_state_ring_the_always_visible_microphone_sign_and_what_it_can_do() {
    let mem = MemVoice::demo();
    let mut h = full(&mem, 800, 900);
    tap(&mut h, "My IYAKKI");
    assert_eq!(h.app.tab_name(), "My IYAKKI");
    let l = h.record();
    for n in ["Talk", "Stop", "Mute", "Turn off"] {
        assert!(has_control(&l, n), "{n} in {:?}", names(&l));
    }
    assert!(has_text(&l, "Microphone is off") && has_text(&l, "What it can do"), "{:?}", l.texts());
    tap(&mut h, "Talk");
    assert!(has_text(&h.record(), "Microphone is on"), "{:?}", h.record().texts());
}

#[test]
fn the_f_keys_choose_the_tabs_f1_read_f2_dictate_f3_my_iyakki_f4_record_only_and_esc_goes_back_to_read_aloud() {
    let mem = MemVoice::demo();
    let mut h = full(&mem, 800, 900);
    press(&mut h, UiKey::F(2));
    assert!(h.app.dictate_page().is_some());
    press(&mut h, UiKey::F(4));
    assert!(h.app.recorder_page().is_some() && h.app.dictate_page().is_none());
    press(&mut h, UiKey::F(3));
    assert!(h.app.mine_page().is_some() && h.app.recorder_page().is_none());
    press(&mut h, UiKey::F(1));
    assert_eq!(h.app.tab_name(), "Read aloud");
    press(&mut h, UiKey::F(2));
    press(&mut h, UiKey::Esc);
    assert_eq!(h.app.tab_name(), "Read aloud");
}

#[test]
fn the_tab_is_not_changed_while_the_microphone_records_and_the_screen_says_why() {
    let mem = MemVoice::demo();
    let mut h = full(&mem, 800, 900);
    tap(&mut h, "Dictate");
    tap(&mut h, "Start recording");
    assert!(h.app.dictate_page().is_some_and(DictatePage::is_recording));
    tap(&mut h, "My IYAKKI");
    assert_eq!(h.app.tab_name(), "Dictate");
    assert!(has_text(&h.record(), "Stop the recording first"), "{:?}", h.record().texts());
    tap(&mut h, "Dismiss message");
    assert!(!has_text(&h.record(), "Stop the recording first"));
    tap(&mut h, "Cancel recording");
    tap(&mut h, "My IYAKKI");
    assert_eq!(h.app.tab_name(), "My IYAKKI");
}

#[test]
fn the_keyboard_walk_visits_the_tabs_first_then_the_page_top_to_bottom_with_the_big_button_after_the_text_tools() {
    let mem = MemVoice::demo();
    let mut h = full(&mem, 800, 1200);
    let l = h.record();
    let order = ["Read aloud", "Dictate", "My IYAKKI", "Open file", "Paste", "Clear", "Start reading", "Stop", "Voice: Kokoro (this computer)", "Slower"];
    let at: Vec<usize> = order.iter().map(|n| index_of(&l, n)).collect();
    assert!(at.windows(2).all(|w| w[0] < w[1]), "{order:?} at {at:?}");
}

#[test]
fn every_tab_stays_inside_the_pane_with_named_targets_of_44_on_touch_and_nothing_overlaps_at_three_sizes_and_text_1x_and_3x() {
    for (_, w, hh) in SIZES {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                for tab in ["Read aloud", "Dictate", "Record only", "My IYAKKI", "typed", "reading"] {
                    let mem = MemVoice::demo();
                    let mut h = full(&mem, w, hh);
                    h.touch = touch;
                    h.text_scale = scale;
                    match tab {
                        "Dictate" => h.event(&UiEvent::Key(UiKey::F(2))),
                        "Record only" => h.event(&UiEvent::Key(UiKey::F(4))),
                        "My IYAKKI" => h.event(&UiEvent::Key(UiKey::F(3))),
                        "typed" | "reading" => {
                            type_text(&mut h, TEXT);
                            if tab == "reading" {
                                ctrl(&mut h, UiKey::Enter);
                            }
                            Flow::Stay
                        }
                        _ => Flow::Stay,
                    };
                    let l = h.record();
                    let nodes = l.a11y();
                    for n in &nodes {
                        assert!(!n.name.is_empty(), "a control has no name on {tab} {w}x{hh} x{scale}");
                        assert!(n.rect.x >= -0.5 && n.rect.y >= -0.5 && n.rect.x + n.rect.w <= w as f32 + 0.5 && n.rect.y + n.rect.h <= hh as f32 + 0.5, "`{}` leaves the pane on {tab} {w}x{hh} x{scale}: {:?}", n.name, n.rect);
                        if touch && matches!(n.role, Role::Button | Role::Tab) {
                            assert!(n.rect.h >= 44.0 - 0.5, "`{}` is {} high on touch on {tab} {w}x{hh} x{scale}", n.name, n.rect.h);
                        }
                    }
                    // nothing that is pressed lies over another pressed thing
                    let pressed: Vec<_> = nodes.iter().filter(|n| matches!(n.role, Role::Button | Role::Tab)).collect();
                    for (i, a) in pressed.iter().enumerate() {
                        for b in &pressed[i + 1..] {
                            let ox = (a.rect.x + a.rect.w).min(b.rect.x + b.rect.w) - a.rect.x.max(b.rect.x);
                            let oy = (a.rect.y + a.rect.h).min(b.rect.y + b.rect.h) - a.rect.y.max(b.rect.y);
                            assert!(ox <= 1.0 || oy <= 1.0, "`{}` and `{}` overlap on {tab} {w}x{hh} x{scale}: {:?} {:?}", a.name, b.name, a.rect, b.rect);
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn a_picture_only_button_has_a_name_and_a_hover_hint_after_the_pointer_rests() {
    let mem = MemVoice::demo();
    let mut h = full(&mem, 800, 900);
    let l = h.record();
    let (x, y) = centers(&l, "Paste")[0];
    h.mouse(x, y, Phase::Move, 0);
    for k in 1..=20 {
        h.tick(k * 100);
        h.record();
    }
    assert!(has_text(&h.record(), "Paste from the clipboard (p)"), "{:?}", h.record().texts());
}
