//! The Desktop widgets page over the in-memory port (Q-HARI-WIDGETS): everything off by default, the board needs no yes, the stock bar needs the person's
//! own yes and key, the key is typed once and never shown, and the page's chat tools tell what they can and cannot do.

use iyakki_ui_sdk::event::{UiEvent, UiKey};

use super::*;

fn page() -> (MemWidgets, iyakki_ui_sdk::host::Host<PanelApp>) {
    let m = MemWidgets::new();
    let h = host(Box::new(WidgetsPanel::new(Box::new(m.clone()))), 1280, 1600);
    (m, h)
}

#[test]
fn widgets_everything_is_off_by_default_and_the_page_says_so() {
    let (m, mut h) = page();
    let s = m.state();
    assert!(!s.widgets && !s.stock_bar && s.consent.is_none() && s.key == KeyState::Missing);
    act(&mut h, "Stock bar");
    assert!(says(&mut h, "Off by default"));
    assert!(says(&mut h, "Add your Finnhub key in Settings to see quotes"));
}

#[test]
fn widgets_the_board_switch_needs_no_yes_and_is_audited() {
    let (m, mut h) = page();
    act(&mut h, "Show the widget board on the home screen");
    assert!(m.state().widgets);
    assert!(audits(&m.0).iter().any(|a| a.0 == "settings.desktop_widgets" && a.1.contains("board on")));
    act(&mut h, "Show the widget board on the home screen");
    assert!(!m.state().widgets);
}

#[test]
fn widgets_the_stock_bar_stays_off_until_the_person_says_yes_and_the_refusal_is_said() {
    let (m, mut h) = page();
    act(&mut h, "Stock bar on/off");
    assert!(!m.state().stock_bar);
    assert!(says(&mut h, "Say yes on the consent card first."));
    // the consent card: the default answer is No
    act(&mut h, "Consent card (Stock bar)");
    assert!(says(&mut h, "Send my watch list to Finnhub?") && says(&mut h, "finnhub.io"));
    key(&mut h, UiKey::Enter);
    assert!(m.state().consent.is_none(), "the default answer is No");
    act(&mut h, "Consent card (Stock bar)");
    key(&mut h, UiKey::Right);
    key(&mut h, UiKey::Enter);
    assert!(m.state().consent.is_some());
    assert!(audits(&m.0).iter().any(|a| a.1 == "consent given for the watch list"));
    act(&mut h, "Stock bar on/off");
    assert!(m.state().stock_bar);
    // taking the yes back switches the bar off
    act(&mut h, "More (Stock bar)");
    act(&mut h, "Take my yes back (Stock bar)");
    assert!(m.state().consent.is_none() && !m.state().stock_bar);
}

#[test]
fn widgets_the_key_is_typed_once_checked_kept_and_never_drawn_or_audited() {
    let (m, mut h) = page();
    act(&mut h, "Finnhub key (Stock bar)");
    type_text(&mut h, "bad key!");
    key(&mut h, UiKey::Enter);
    assert!(says(&mut h, "letters and digits only"));
    assert_eq!(m.state().key, KeyState::Missing);
    for _ in 0..8 {
        key(&mut h, UiKey::Backspace);
    }
    type_text(&mut h, "abc123def456xyz");
    key(&mut h, UiKey::Enter);
    assert_eq!(m.state().key, KeyState::Stored);
    assert!(!says(&mut h, "abc123def456xyz"), "the key is never drawn");
    assert!(audits(&m.0).iter().all(|a| !a.0.contains("abc123") && !a.1.contains("abc123")));
    act(&mut h, "Stock bar");
    assert!(says(&mut h, "stored in your vault"));
    act(&mut h, "More (Stock bar)");
    act(&mut h, "Remove my key (Stock bar)");
    assert_eq!(m.state().key, KeyState::Missing);
}

#[test]
fn widgets_the_watch_list_is_cleaned_and_a_bad_one_is_refused_with_the_reason() {
    let (m, mut h) = page();
    act(&mut h, "Watch list (Stock bar)");
    for _ in 0..12 {
        key(&mut h, UiKey::Backspace);
    }
    type_text(&mut h, "tsla, nvda ,tsla");
    key(&mut h, UiKey::Enter);
    assert_eq!(m.state().symbols, vec!["TSLA".to_string(), "NVDA".to_string()]);
    act(&mut h, "Watch list (Stock bar)");
    for _ in 0..12 {
        key(&mut h, UiKey::Backspace);
    }
    type_text(&mut h, "!!!");
    key(&mut h, UiKey::Enter);
    assert!(says(&mut h, "is not a stock symbol"));
    assert_eq!(m.state().symbols.len(), 2, "the list is kept as it was");
}

#[test]
fn widgets_the_chat_tools_ask_when_they_change_and_none_gives_the_yes_or_the_key() {
    let (_m, h) = page();
    let _ = h;
    let specs = WidgetsPanel::specs();
    let names: Vec<&str> = specs.iter().map(|t| t.name.as_str()).collect();
    assert!(names.contains(&"desktop_widgets_status") && names.contains(&"desktop_widgets_set"));
    for t in &specs {
        assert_eq!(t.ask, t.name == "desktop_widgets_set");
        assert!(!t.schema.contains("key") && !t.schema.contains("consent"), "{}: {}", t.name, t.schema);
    }
}

#[test]
fn widgets_the_page_draws_at_five_sizes_inside_the_pane() {
    for (w, hgt) in SIZES {
        let m = MemWidgets::new();
        let mut host = host(Box::new(WidgetsPanel::new(Box::new(m))), w, hgt);
        let l = host.record();
        assert!(!l.texts().is_empty());
        for o in &l.ops {
            if let iyakki_ui_sdk::list::Op::Hit(r, hit) = o {
                assert!(!hit.name.is_empty());
                if hit.role != iyakki_ui_sdk::canvas::Role::Text {
                    assert!(r.x >= -0.5 && r.right() <= w as f32 + 0.5, "{} runs out of the pane at {w}x{hgt}", hit.name);
                }
            }
        }
        assert_eq!(host.event(&UiEvent::Key(UiKey::Esc)), iyakki_ui_sdk::app::Flow::Back);
    }
}
