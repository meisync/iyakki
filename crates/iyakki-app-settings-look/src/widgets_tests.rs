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
    assert!(names.contains(&"desktop_widgets_status") && names.contains(&"desktop_widgets_set") && names.contains(&"stock_news"));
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

// ---- Add symbol, remove per symbol, and the stock news switch (D-STOCK-NEWS-1) ----

fn ready(m: &MemWidgets) {
    let mut p = m.clone();
    p.give_consent().unwrap();
    p.set_stock_bar(true).unwrap();
}

#[test]
fn widgets_add_symbol_is_a_visible_button_that_uppercases_validates_and_audits() {
    let (m, mut h) = page();
    assert!(says(&mut h, "Add symbol"), "the button is on the page, not behind a menu");
    act(&mut h, "Add symbol");
    assert!(says(&mut h, "Symbol"));
    type_text(&mut h, "pypl");
    key(&mut h, UiKey::Enter);
    assert_eq!(m.state().symbols, vec!["AAPL".to_string(), "MSFT".to_string(), "PYPL".to_string()], "added at the end, upper case");
    assert!(audits(&m.0).iter().any(|a| a.0 == "settings.desktop_widgets" && a.1.contains("symbol added")));
    // a bad one: refused in words, the list is as it was, the card stays open for another try
    act(&mut h, "Add symbol");
    type_text(&mut h, "!!!");
    key(&mut h, UiKey::Enter);
    assert!(says(&mut h, "is not a stock symbol"));
    assert_eq!(m.state().symbols.len(), 3);
    key(&mut h, UiKey::Esc);
    // a repeat is said, not added twice
    act(&mut h, "Add symbol");
    type_text(&mut h, "AAPL");
    key(&mut h, UiKey::Enter);
    assert!(says(&mut h, "already on the list"));
    assert_eq!(m.state().symbols.len(), 3);
}

#[test]
fn widgets_a_full_list_says_so_and_a_symbol_is_removed_from_the_card_menu() {
    let (m, mut h) = page();
    let ten: Vec<String> = (0..MAX_WATCH).map(|i| format!("S{i}")).collect();
    m.0.borrow_mut().st.symbols = ten;
    act(&mut h, "Add symbol");
    type_text(&mut h, "PYPL");
    key(&mut h, UiKey::Enter);
    assert!(says(&mut h, "at most 10"));
    assert_eq!(m.state().symbols.len(), 10);
    key(&mut h, UiKey::Esc);
    act(&mut h, "More (Stock bar)");
    act(&mut h, "Remove S3 (Stock bar)");
    assert!(!m.state().symbols.contains(&"S3".to_string()) && m.state().symbols.len() == 9);
    assert!(audits(&m.0).iter().any(|a| a.1.contains("symbol removed")));
}

#[test]
fn widgets_the_last_symbol_cannot_be_removed() {
    let (m, mut h) = page();
    m.0.borrow_mut().st.symbols = vec!["AAPL".into()];
    act(&mut h, "More (Stock bar)");
    act(&mut h, "Remove AAPL (Stock bar)");
    assert_eq!(m.state().symbols, vec!["AAPL".to_string()]);
    assert!(says(&mut h, "at least one symbol"));
}

#[test]
fn widgets_stock_news_is_off_by_default_refused_while_the_bar_is_off_and_audited_when_changed() {
    let (m, mut h) = page();
    assert!(!m.state().news, "off by default");
    act(&mut h, "Show stock news on the home screen");
    assert!(!m.state().news);
    assert!(says(&mut h, "Switch the stock bar on first"));
    ready(&m);
    act(&mut h, "Show stock news on the home screen");
    assert!(m.state().news);
    assert!(audits(&m.0).iter().any(|a| a.0 == "settings.desktop_widgets" && a.1.contains("stock news on")));
    act(&mut h, "Show stock news on the home screen");
    assert!(!m.state().news);
    // the news goes off with the bar
    act(&mut h, "Show stock news on the home screen");
    assert!(m.state().news);
    act(&mut h, "Stock bar on/off");
    assert!(!m.state().stock_bar && !m.state().news, "no bar, no news");
}

// ---- the morning brief on the page (D-STOCK-BRIEF-1) ----

#[test]
fn widgets_the_morning_brief_is_off_by_default_needs_the_bar_and_its_time_is_checked() {
    let (m, mut h) = page();
    assert!(!m.state().brief && m.state().brief_at == "07:30");
    act(&mut h, "Make a morning brief");
    assert!(!m.state().brief);
    assert!(says(&mut h, "Switch the stock bar on first"));
    ready(&m);
    act(&mut h, "Make a morning brief");
    assert!(m.state().brief);
    assert!(audits(&m.0).iter().any(|a| a.0 == "settings.desktop_widgets" && a.1.contains("morning brief on")));
    act(&mut h, "Brief time");
    for _ in 0..8 {
        key(&mut h, UiKey::Backspace);
    }
    type_text(&mut h, "99:99");
    key(&mut h, UiKey::Enter);
    assert!(says(&mut h, "is not a time"));
    assert_eq!(m.state().brief_at, "07:30");
    for _ in 0..8 {
        key(&mut h, UiKey::Backspace);
    }
    type_text(&mut h, "06:15");
    key(&mut h, UiKey::Enter);
    assert_eq!(m.state().brief_at, "06:15");
}

#[test]
fn widgets_the_mood_line_switch_is_off_by_default_says_where_the_headlines_go_and_is_audited() {
    let (m, mut h) = page();
    assert!(!m.state().brief_mood);
    assert!(says(&mut h, "chat model"), "the row says the headlines go to the chat model");
    act(&mut h, "One line on the mood of the headlines");
    assert!(m.state().brief_mood);
    assert!(audits(&m.0).iter().any(|a| a.0 == "settings.desktop_widgets" && a.1.contains("mood line on")));
    act(&mut h, "One line on the mood of the headlines");
    assert!(!m.state().brief_mood);
}

#[test]
fn widgets_brief_now_works_with_the_schedule_off_and_says_why_when_it_cannot() {
    let (m, mut h) = page();
    assert!(says(&mut h, "Brief now"), "the button is on the page");
    act(&mut h, "Brief now");
    assert!(says(&mut h, "Say yes on the consent card first") || says(&mut h, "stock bar"), "refused in words without the yes");
    assert_eq!(m.0.borrow().briefs_asked, 0);
    ready(&m);
    act(&mut h, "Brief now");
    assert!(says(&mut h, "Add your Finnhub key"), "no key: said in words, nothing asked");
    assert_eq!(m.0.borrow().briefs_asked, 0);
    m.0.borrow_mut().st.key = KeyState::Stored;
    assert!(!m.state().brief, "the schedule is off");
    act(&mut h, "Brief now");
    assert_eq!(m.0.borrow().briefs_asked, 1, "one request reached the port");
    assert!(says(&mut h, "Making your brief"));
    assert!(audits(&m.0).iter().any(|a| a.1.contains("brief asked for")));
}

#[test]
fn widgets_quiet_hours_are_off_by_default_the_times_are_checked_in_words_and_every_change_is_audited() {
    let (m, mut h) = page();
    assert!(!m.state().quiet_on && m.state().quiet_from == "22:00" && m.state().quiet_to == "07:00");
    assert!(says(&mut h, "Quiet hours"), "the row is next to the aloud switch");
    act(&mut h, "Quiet hours");
    assert!(m.state().quiet_on);
    assert!(audits(&m.0).iter().any(|a| a.0 == "settings.brief_quiet_hours" && a.1.contains("22:00 to 07:00")));
    act(&mut h, "Quiet from");
    for _ in 0..8 {
        key(&mut h, UiKey::Backspace);
    }
    type_text(&mut h, "25:00");
    key(&mut h, UiKey::Enter);
    assert!(says(&mut h, "is not a time"), "a bad time is refused in words");
    assert_eq!(m.state().quiet_from, "22:00");
    for _ in 0..8 {
        key(&mut h, UiKey::Backspace);
    }
    type_text(&mut h, "23:15");
    key(&mut h, UiKey::Enter);
    assert_eq!(m.state().quiet_from, "23:15");
    assert!(audits(&m.0).iter().any(|a| a.0 == "settings.brief_quiet_hours" && a.1.contains("23:15")));
    act(&mut h, "Quiet hours");
    assert!(!m.state().quiet_on);
}

/// Lane stocksnews (owner 2026-12-16): the News card is gone, its headlines are behind the news icon of the Stocks widget. The words of the page and of
/// its chat tools say so, so a person asking for "the news widget" is pointed at the icon (and the switch still works).
#[test]
fn widgets_the_news_switch_and_the_chat_tools_say_the_news_is_the_icon_of_the_stocks_widget() {
    let m = MemWidgets::new();
    let mut p = WidgetsPanel::new(Box::new(m.clone()));
    let said = p.run_tool("stock_news", "{}").unwrap();
    assert!(said.contains("news icon") && said.contains("Stocks"), "{said}");
    assert!(!said.contains("home screen and needs") || said.contains("popup"), "{said}");
    let (_m2, mut h) = page();
    assert!(says(&mut h, "news icon"), "the switch's note names the icon");
    let status = p.run_tool("desktop_widgets_status", "{}").unwrap();
    assert!(status.contains("news"), "the status names the news: {status}");
}
