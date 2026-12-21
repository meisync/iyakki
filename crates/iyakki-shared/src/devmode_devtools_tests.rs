//! F-DEV-26 and F-DEV-30: the whole-text and widget parts of `iyakki dev state` and the key chords of `iyakki dev input key`, as pure rules
//! (no screen, no device). To remove: this file and its `#[path]` line at the end of `devmode_state.rs`.

use super::*;
use crate::devmode::input::{canonical_key, parse_chord, valid_key, PointerStep};

fn letters(x0: f32, y: f32, step: f32, word: &str) -> Vec<(f32, f32, String)> {
    // every letter at its own place, a space is a wider step and is not drawn
    let mut x = x0;
    let mut out = Vec::new();
    for c in word.chars() {
        if c == ' ' {
            x += step * 0.6;
            continue;
        }
        out.push((x, y, c.to_string()));
        x += step * letter_em(c) / 0.55;
    }
    out
}

#[test]
fn a_heading_drawn_one_letter_at_a_time_is_one_text_with_its_spaces() {
    let got = coalesce(&letters(40.0, 100.0, 11.0, "Developer mode"));
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!(got[0].2, "Developer mode");
    assert_eq!((got[0].0, got[0].1), (40.0, 100.0), "the text keeps the place of its first letter");
    // twice is the same as once
    assert_eq!(coalesce(&got), got);
}

#[test]
fn whole_texts_short_pairs_and_far_apart_letters_stay_as_they_were() {
    let whole = vec![(10.0, 10.0, "Status".to_string()), (80.0, 10.0, "On".to_string()), (10.0, 40.0, "Port 7443".to_string())];
    assert_eq!(coalesce(&whole), whole);
    // two short pieces are not a heading
    let two = vec![(10.0, 10.0, "A".to_string()), (20.0, 10.0, "B".to_string())];
    assert_eq!(coalesce(&two), two);
    // a row of day numbers: wide steps, never one number
    let days: Vec<(f32, f32, String)> = (1..=7).map(|d| (100.0 + 64.0 * d as f32, 300.0, d.to_string())).collect();
    assert_eq!(coalesce(&days), days);
    // letters of another row are another text
    let mut rows = letters(40.0, 100.0, 11.0, "Sound");
    rows.extend(letters(40.0, 140.0, 11.0, "Light"));
    let got: Vec<String> = coalesce(&rows).into_iter().map(|t| t.2).collect();
    assert_eq!(got, vec!["Sound", "Light"]);
}

fn raw_with(texts: Vec<(f32, f32, String)>) -> Raw {
    Raw { app: "SAMPLE".into(), page: "Buttons".into(), size: (1280, 720), texts, ..Default::default() }
}

#[test]
fn the_state_gives_the_letters_as_one_line_and_the_dump_has_it_whole() {
    let mut texts = letters(40.0, 100.0, 11.0, "Remote files");
    texts.push((40.0, 200.0, "Add a connection".to_string()));
    let s = build(&raw_with(texts));
    let lines: Vec<&str> = s.lines.iter().map(|l| l.text.as_str()).collect();
    assert_eq!(lines, vec!["Remote files", "Add a connection"]);
    assert_eq!(s.text_dump(), vec!["Remote files".to_string(), "Add a connection".to_string()]);
    assert_eq!(s.json()["dump"][0], "Remote files");
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, w, h }
}

#[test]
fn a_widget_has_its_role_value_state_and_whole_text_and_the_focused_field_is_named() {
    let mut raw = raw_with(vec![(110.0, 104.0, "Wi-Fi".to_string()), (110.0, 124.0, "Connected to home".to_string()), (112.0, 204.0, "office".to_string())]);
    raw.hits = vec![("Wi-Fi".to_string(), rect(100.0, 100.0, 400.0, 48.0)), ("Host name".to_string(), rect(100.0, 200.0, 400.0, 32.0)), ("Save".to_string(), rect(100.0, 260.0, 80.0, 32.0))];
    raw.widgets = vec![
        RawWidget { rect: rect(100.0, 100.0, 400.0, 48.0), name: "Wi-Fi".into(), role: "switch".into(), state: W_CHECKED, value: "on".into() },
        RawWidget { rect: rect(100.0, 200.0, 400.0, 32.0), name: "Host name".into(), role: "field".into(), state: W_FOCUSED, value: "office".into() },
    ];
    let s = build(&raw);
    assert_eq!(s.widgets.len(), 3);
    let w = &s.widgets[0];
    assert_eq!((w.role.as_str(), w.name.as_str(), w.value.as_str()), ("switch", "Wi-Fi", "on"));
    assert_eq!(w.text, "Wi-Fi Connected to home", "every text drawn inside the control, joined");
    assert_eq!(w.flags, vec!["checked"]);
    assert_eq!(s.widgets[2].role, "button", "a region nobody described is a button");
    assert_eq!(s.focus, Some(Focus { role: "field".into(), name: "Host name".into(), value: "office".into() }));
    let j = s.json();
    assert_eq!(j["focus"]["value"], "office");
    assert_eq!(j["widgets"][0]["role"], "switch");
    assert!(s.text().contains("switch \"Wi-Fi\" = \"on\" [checked]") && s.text().contains("focus: field \"Host name\" = \"office\""), "{}", s.text());
    // the old parts of the state are as they were
    assert_eq!(s.buttons.len(), 3);
    assert_eq!(s.focused, "", "the old focus line is about classic fields only");
}

// KI-29100 (written first, seen red): a dialog's text field (the GIT Clone form, the Calendar event form, the FLOWS New flow dialog) is a field of the shell's own
// list that holds the focus, while its region is described by the app as `field 'Address'` without the focused bit; the focus said `field` with an empty name, so
// `expect-focus Address` failed. The focus now carries the name of the described field region it lies in, or else the label drawn beside it.
#[test]
fn the_focus_of_a_field_the_app_describes_without_the_focused_bit_carries_that_fields_name_ki_29100() {
    let mut raw = raw_with(vec![(112.0, 204.0, "https://example.org/a.git".to_string())]);
    raw.hits = vec![("Address".to_string(), rect(100.0, 200.0, 400.0, 32.0)), ("Branch".to_string(), rect(100.0, 250.0, 400.0, 32.0))];
    raw.widgets = vec![
        RawWidget { rect: rect(100.0, 200.0, 400.0, 32.0), name: "Address".into(), role: "field".into(), state: 0, value: "https://example.org/a.git".into() },
        RawWidget { rect: rect(100.0, 250.0, 400.0, 32.0), name: "Branch".into(), role: "field".into(), state: 0, value: String::new() },
    ];
    raw.fields = vec![RawField { rect: rect(100.0, 200.0, 400.0, 32.0), focused: true, secret: false }];
    let s = build(&raw);
    assert_eq!(s.focus, Some(Focus { role: "field".into(), name: "Address".into(), value: "https://example.org/a.git".into() }));
    // the second field has the focus: its own name, not the first's
    raw.fields = vec![RawField { rect: rect(100.0, 250.0, 400.0, 32.0), focused: true, secret: false }];
    assert_eq!(build(&raw).focus.map(|f| f.name), Some("Branch".to_string()));
    // a classic field no widget describes takes the label drawn on its row to the left
    let mut raw = raw_with(vec![(20.0, 14.0, "Title".to_string()), (112.0, 14.0, "Standup".to_string())]);
    raw.fields = vec![RawField { rect: rect(100.0, 10.0, 300.0, 30.0), focused: true, secret: false }];
    assert_eq!(build(&raw).focus.map(|f| (f.name, f.value)), Some(("Title".to_string(), "Standup".to_string())));
    // a password field still gives nothing away, name included
    let mut raw = raw_with(vec![(20.0, 14.0, "Password".to_string())]);
    raw.fields = vec![RawField { rect: rect(100.0, 10.0, 300.0, 30.0), focused: true, secret: true }];
    assert_eq!(build(&raw).focus, Some(Focus { role: "password field".into(), name: String::new(), value: "[hidden]".into() }));
}

#[test]
fn a_secret_control_has_no_value_and_a_private_app_gives_names_only() {
    let mut raw = raw_with(vec![]);
    raw.hits = vec![("Password".to_string(), rect(100.0, 200.0, 400.0, 32.0))];
    raw.widgets = vec![RawWidget { rect: rect(100.0, 200.0, 400.0, 32.0), name: "Password".into(), role: "field".into(), state: W_SECRET | W_FOCUSED, value: "hunter2".into() }];
    let s = build(&raw);
    assert_eq!(s.widgets[0].value, "[hidden]");
    assert_eq!(s.widgets[0].text, "");
    assert_eq!(s.focus.as_ref().map(|f| f.value.as_str()), Some("[hidden]"));
    assert!(!s.json().to_string().contains("hunter2"), "the widget list adds no secret");
    // a classic secret field: the focus says so and gives nothing
    let mut raw = raw_with(vec![]);
    raw.fields = vec![RawField { rect: rect(10.0, 10.0, 200.0, 30.0), focused: true, secret: true }];
    assert_eq!(build(&raw).focus, Some(Focus { role: "password field".into(), name: String::new(), value: "[hidden]".into() }));
    // a classic field: the value is the text drawn in it
    let mut raw = raw_with(vec![(14.0, 14.0, "iyakki-lab".to_string())]);
    raw.fields = vec![RawField { rect: rect(10.0, 10.0, 200.0, 30.0), focused: true, secret: false }];
    assert_eq!(build(&raw).focus.map(|f| f.value), Some("iyakki-lab".to_string()));
    // a private app: role and name, never a value or a text
    let mut raw = raw_with(vec![(112.0, 204.0, "dear diary".to_string())]);
    raw.app = "Chat".into();
    raw.hits = vec![("Message".to_string(), rect(100.0, 200.0, 400.0, 32.0))];
    raw.widgets = vec![RawWidget { rect: rect(100.0, 200.0, 400.0, 32.0), name: "Message".into(), role: "field".into(), state: W_FOCUSED, value: "dear diary".into() }];
    let s = build(&raw);
    assert_eq!((s.widgets[0].role.as_str(), s.widgets[0].value.as_str(), s.widgets[0].text.as_str()), ("field", "", ""));
    assert!(!s.json().to_string().contains("dear diary"));
    // a value that looks like a credential is hidden
    let mut raw = raw_with(vec![]);
    raw.hits = vec![("Token".to_string(), rect(0.0, 0.0, 10.0, 10.0))];
    raw.widgets = vec![RawWidget { rect: rect(0.0, 0.0, 10.0, 10.0), name: "Token".into(), role: "field".into(), state: 0, value: "ghp_0123456789abcdefghijklmnopqrstuvwxyz".into() }];
    assert!(build(&raw).widgets[0].value.starts_with("[hidden"), "{:?}", build(&raw).widgets[0].value);
}

#[test]
fn key_chords_have_one_spelling_and_what_no_keyboard_makes_here_is_refused() {
    for (typed, want) in [
        ("ctrl+2", "Ctrl+2"),
        ("CTRL+SHIFT+L", "Ctrl+Shift+l"),
        ("ctrl+shift+l", "Ctrl+Shift+l"),
        ("alt+2", "Alt+2"),
        ("Alt+Shift+f", "Alt+Shift+f"),
        ("ctrl+tab", "Ctrl+Tab"),
        ("ctrl+shift+tab", "Ctrl+Shift+Tab"),
        ("shift+tab", "BackTab"),
        ("shift+a", "A"),
        ("shift+left", "Shift+Left"),
        // KI-48206: a new line in a chat box that sends on Enter
        ("shift+enter", "Shift+Enter"),
        ("SHIFT+RETURN", "Shift+Enter"),
        ("ctrl+shift+end", "Ctrl+Shift+End"),
        ("ctrl+alt+3", "Ctrl+Alt+3"),
        ("ctrl+alt+left", "Ctrl+Alt+Left"),
        ("ctrl+alt+shift+right", "Ctrl+Alt+Shift+Right"),
        ("control+alt+tab", "Ctrl+Alt+Tab"),
        ("ctrl++", "Ctrl++"),
        ("fn+volumeup", "Fn+VolumeUp"),
        ("f11", "F11"),
        // the old names are what they were
        ("ctrl+a", "Ctrl+a"),
        ("Ctrl+C", "Ctrl+c"),
        ("escape", "Esc"),
        ("+", "+"),
    ] {
        assert_eq!(canonical_key(typed).as_deref(), Some(want), "{typed}");
        assert_eq!(canonical_key(want).as_deref(), Some(want), "the one spelling reads as itself: {want}");
    }
    for bad in ["shift+f5", "ctrl+enter", "ctrl+ctrl+a", "alt+", "ctrl+alt+x", "fn+power", "fn+sleep", "fn+lock", "fn+signout", "ctrl+fn+volumeup", "alt+left", "ctrl+shift+2", "shift+", "ctrl+ab"] {
        assert!(!valid_key(bad), "{bad} must not be a key");
    }
    let c = parse_chord("Ctrl+Shift+l").unwrap();
    assert!(c.ctrl && c.shift && !c.alt && !c.fnk && c.base == "l");
    assert_eq!(PointerStep::parse("press"), Some(PointerStep::Press));
    assert_eq!(PointerStep::parse("click"), None);
}
