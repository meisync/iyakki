//! The desktop widgets on the home screen (Q-HARI-WIDGETS): absent unless switched on, the column the icons make room for, the words when there is
//! no key, and the parts that draw. No network: the stock bar's answer is the core's JSON text, made up here.

use super::tests::*;
use super::widgets_impl::*;
use super::*;
use iyakki_shared::quotes as q;

fn home(tag: &str) -> (Shell, Gfx) {
    let (mut sh, _) = shell_with_users(&format!("wid-{tag}"));
    let mut g = Gfx::new(1280, 720);
    login(&mut sh, "alice", "alicepass1");
    sh.render(&mut g);
    (sh, g)
}

fn switch(sh: &Shell, widgets: bool, bar: bool) {
    let dir = sh.env.services.dir().to_path_buf();
    q::set_widgets(&dir, "alice", widgets).unwrap();
    if bar {
        q::grant(&dir, "alice", "2026-12-03").unwrap();
        q::set_stock_bar(&dir, "alice", true).unwrap();
    }
    sh.wid_forget();
}

#[test]
fn the_plan_shows_nothing_when_both_switches_are_off() {
    assert!(plan(2000.0, false, false).is_empty());
}

#[test]
fn the_plan_keeps_the_stock_bar_first_and_drops_what_does_not_fit() {
    let all = plan(900.0, true, true);
    assert_eq!(all.iter().map(|c| c.0).collect::<Vec<_>>(), vec![Card::Clock, Card::Today, Card::Calendar, Card::Stocks]);
    // a short screen: the bar and the clock stay, the calendar goes
    let short = plan(380.0, true, true);
    assert!(short.iter().any(|c| c.0 == Card::Stocks) && short.iter().any(|c| c.0 == Card::Clock) && !short.iter().any(|c| c.0 == Card::Calendar));
    // the board alone on a very short screen: what fits, in order
    let tiny = plan(180.0, true, false);
    assert_eq!(tiny.iter().map(|c| c.0).collect::<Vec<_>>(), vec![Card::Clock]);
    // the bar grows into the room left, to a limit
    let big = plan(2000.0, false, true);
    assert_eq!(big.len(), 1);
    assert!(big[0].1 > 200.0 && big[0].1 <= 340.0);
    // the cards never take more than the room
    for room in [100.0, 300.0, 500.0, 700.0, 1200.0] {
        let p = plan(room, true, true);
        let used: f32 = p.iter().map(|c| c.1).sum::<f32>() + 12.0 * (p.len().saturating_sub(1)) as f32;
        assert!(used <= room + 0.5 || p.is_empty(), "{room}: {used}");
    }
}

#[test]
fn the_cores_text_is_read_and_a_damaged_one_is_off() {
    let b = parse_bar(r#"{"state":"live","line":"Finnhub","rows":[{"symbol":"AAPL","price":261.74,"change":2.1,"pct":0.81},{"symbol":"ZZ","price":null,"change":null,"pct":null}],"updated":5}"#);
    assert_eq!(b.state, "live");
    assert_eq!(b.rows[0], ("AAPL".to_string(), Some((261.74, 2.1, 0.81))));
    assert_eq!(b.rows[1], ("ZZ".to_string(), None));
    assert_eq!(parse_bar("nope"), Bar::default());
    assert_eq!(fmt_price(1234.5), "1,234.50");
    assert_eq!(fmt_price(0.4), "0.40");
}

#[test]
fn with_both_switches_off_nothing_is_reserved_and_the_frame_is_the_same_as_before() {
    let (mut sh, mut g) = home("off");
    assert_eq!(sh.wid_reserved(), 0.0);
    let before = g.rgba().to_vec();
    // the person turning the board on and off again leaves the frame as it was
    switch(&sh, true, false);
    sh.render(&mut g);
    assert_ne!(g.rgba(), &before[..], "on: the frame has the column");
    switch(&sh, false, false);
    sh.render(&mut g);
    assert_eq!(g.rgba(), &before[..], "off again: the frame is the same as before");
}

#[test]
fn the_board_draws_the_clock_the_month_and_today_and_the_icons_make_room_for_the_column() {
    let (mut sh, mut g) = home("board");
    let isl_before = launcher::island_rect(1280, 720, scale_for(1280, 720), 12);
    switch(&sh, true, false);
    sh.render(&mut g);
    assert!(sh.wid_reserved() > 0.0);
    let said = g.text_log.iter().map(|t| t.2.clone()).collect::<Vec<_>>().join(" ");
    assert!(said.contains("12") && (said.contains("JANUARY") || said.to_uppercase().contains("DECEMBER") || said.chars().any(|c| c.is_ascii_uppercase())), "{said}");
    assert!(!said.contains("Stocks"), "the stock bar is a separate switch");
    let isl = launcher::island_rect(1280, 720, scale_for(1280, 720), 12);
    assert!(isl.x + isl.w < isl_before.x + isl_before.w, "the island is narrower: the icons do not lie under the column");
}

#[test]
fn the_stock_bar_with_no_key_says_so_in_words_and_asks_the_network_for_nothing() {
    let (mut sh, mut g) = home("nokey");
    switch(&sh, false, true);
    sh.render(&mut g);
    let said = g.text_log.iter().map(|t| t.2.clone()).collect::<Vec<_>>().join(" ");
    assert!(said.contains("Stocks"), "{said}");
    assert!(said.contains("Add your Finnhub key in Settings to see quotes") || said.contains("Getting prices") || said.contains("vault"), "the panel says what is missing: {said}");
}

#[test]
fn narrow_screens_and_a_signed_out_shell_show_no_widgets() {
    let (mut sh, _) = home("narrow");
    switch(&sh, true, true);
    assert!(sh.wid_cards(800, 600, scale_for(800, 600)).is_empty(), "under the minimum width");
    assert!(!sh.wid_cards(1280, 720, scale_for(1280, 720)).is_empty());
    sh.session = None;
    assert!(sh.wid_cards(1280, 720, scale_for(1280, 720)).is_empty(), "nobody signed in");
}

// ---- owner bug 2026-12-04: PYPL was added as the sixth symbol and the panel drew five rows and nothing else ----

#[test]
fn the_rows_that_do_not_fit_are_counted_not_dropped() {
    // five default symbols and a sixth: a panel of the least height (200) has room for four rows, so the last place says how many are left out
    let fit = stock_rows_fit(200.0, 1.0, 1);
    assert_eq!(fit, 4);
    assert_eq!(clip_rows(6, fit), (3, 3), "the last place of the four is the count: three rows and `+3 more`");
    assert_eq!(clip_rows(4, fit), (4, 0), "all fit: no count");
    assert_eq!(clip_rows(5, 9), (5, 0));
    assert_eq!(clip_rows(3, 0), (0, 3), "no room at all: still said");
    // the tallest panel (340) has room for nine rows: the ten symbols a list may hold lose one place to the count
    assert_eq!(stock_rows_fit(340.0, 1.0, 1), 9);
    assert_eq!(clip_rows(10, 9), (8, 2));
    // more sentence lines or a bigger scale leave fewer rows
    assert!(stock_rows_fit(340.0, 1.0, 3) < 9);
    assert_eq!(stock_rows_fit(30.0, 1.0, 1), 0);
}

#[test]
fn a_sixth_symbol_is_in_the_drawing_as_a_count_when_the_panel_is_short() {
    let bar = Bar { state: "live".into(), line: "Finnhub".into(), rows: ["AAPL", "MSFT", "NVDA", "GOOGL", "AMZN", "PYPL"].iter().map(|s| (s.to_string(), Some((1.0, 0.1, 1.0)))).collect(), ..Default::default() };
    let mut blank = Gfx::new(400, 400);
    let mut with = Gfx::new(400, 400);
    draw_stocks(&mut blank, R::new(10.0, 10.0, 300.0, 200.0), 1.0, &Bar { rows: bar.rows[..3].to_vec(), ..bar.clone() });
    draw_stocks(&mut with, R::new(10.0, 10.0, 300.0, 200.0), 1.0, &bar);
    assert_ne!(blank.rgba(), with.rgba(), "six rows in a short panel draw differently from three (the count is there)");
}

// ---- F-SDK-9918 (test first): the rest of the row's written rules, over the software frame ----

#[test]
fn high_contrast_draws_no_widget_column_and_reserves_no_room() {
    let (mut sh, _) = home("hc");
    switch(&sh, true, true);
    let before = crate::theme::current_id();
    crate::theme::set_current(crate::theme::ThemeId::HighContrast);
    assert!(sh.wid_cards(1280, 720, scale_for(1280, 720)).is_empty(), "high contrast: no column");
    assert_eq!(sh.wid_reserved(), 0.0, "and the icons keep the whole island");
    crate::theme::set_current(before);
    assert!(!sh.wid_cards(1280, 720, scale_for(1280, 720)).is_empty(), "back to the normal theme: the column returns");
}

#[test]
fn the_stock_rows_show_each_price_and_its_signed_percentage_and_a_row_with_no_quote_a_dash() {
    let bar = Bar {
        state: "live".into(),
        line: "Finnhub".into(),
        rows: vec![("AAPL".into(), Some((261.74, 2.1, 0.81))), ("MSFT".into(), Some((400.0, -2.0, -0.5))), ("ZZ".into(), None)],
        ..Default::default()
    };
    let mut g = Gfx::new(400, 400);
    draw_stocks(&mut g, R::new(10.0, 10.0, 300.0, 300.0), 1.0, &bar);
    let said = g.text_log.iter().map(|t| t.2.clone()).collect::<Vec<_>>().join(" | ");
    assert!(said.contains("261.74") && said.contains("+0.81%"), "an up row: price and plus sign: {said}");
    assert!(said.contains("400.00") && said.contains("-0.50%"), "a down row: price and minus sign: {said}");
    assert!(said.contains("ZZ") && said.contains("\u{2014}"), "a row with no quote keeps its symbol and a dash: {said}");
}

// ---- stock news (D-STOCK-NEWS-1): the News card, its rows, its tap ----

const WIRE: &str = r#"{"state":"live","line":"Finnhub","rows":[],"updated":5,"news":{"on":true,"line":"","items":[
  {"symbol":"AAPL","headline":"Apple unveils a new thing that is rather long to read in one line","source":"Wire","age":"2h","time":1,"url":"https://w.example/a"},
  {"symbol":"MSFT","headline":"Microsoft grows","source":"Daily","age":"5m","time":2,"url":"https://d.example/m"},
  {"symbol":"MSFT","headline":"Evil","source":"Bad","age":"1d","time":3,"url":"javascript:alert(1)"}]}}"#;

fn news_on(sh: &Shell) {
    let dir = sh.env.services.dir().to_path_buf();
    q::set_news(&dir, "alice", true).unwrap();
    sh.wid_forget();
}

#[test]
fn the_cores_text_carries_the_news_and_a_damaged_or_old_text_has_none() {
    let b = parse_bar(WIRE);
    assert!(b.news_on && b.news_line.is_empty());
    assert_eq!(b.news.len(), 3);
    assert_eq!((b.news[0].symbol.as_str(), b.news[0].source.as_str(), b.news[0].age.as_str(), b.news[0].url.as_str()), ("AAPL", "Wire", "2h", "https://w.example/a"));
    assert!(!parse_bar(r#"{"state":"live","line":"","rows":[]}"#).news_on, "a text without news is news off");
    assert!(parse_bar("nope").news.is_empty());
}

#[test]
fn the_news_card_is_planned_only_when_asked_after_the_stocks_and_never_with_the_bar_off() {
    assert!(!plan_with(2000.0, true, true, false).iter().any(|c| c.0 == Card::News), "off by default");
    let p = plan_with(2000.0, true, true, true);
    let order: Vec<Card> = p.iter().map(|c| c.0).collect();
    assert_eq!(order, vec![Card::Clock, Card::Today, Card::Calendar, Card::Stocks, Card::News]);
    assert!(plan_with(2000.0, false, false, true).is_empty(), "news without the bar is nothing");
    let short = plan_with(420.0, true, true, true);
    assert!(short.iter().any(|c| c.0 == Card::Stocks) && short.iter().any(|c| c.0 == Card::News), "the bar and its news are kept before the board: {short:?}");
    for room in [100.0, 300.0, 500.0, 700.0, 1200.0] {
        let p = plan_with(room, true, true, true);
        let used: f32 = p.iter().map(|c| c.1).sum::<f32>() + 12.0 * (p.len().saturating_sub(1)) as f32;
        assert!(used <= room + 0.5 || p.is_empty(), "{room}: {used}");
    }
}

#[test]
fn a_headline_is_one_short_row_symbol_headline_source_age_at_three_sizes() {
    let bar = parse_bar(WIRE);
    for (w, h, s) in [(240.0f32, 190.0f32, 0.8f32), (280.0, 190.0, 1.0), (360.0, 260.0, 1.4)] {
        let mut g = Gfx::new(500, 400);
        let hits = draw_news(&mut g, R::new(10.0, 10.0, w, h), s, &bar);
        let said: Vec<String> = g.text_log.iter().map(|t| t.2.clone()).collect();
        assert!(said.iter().any(|t| t.starts_with("AAPL") && t.contains("Wire") && t.contains("2h")), "{w}: {said:?}");
        assert!(said.iter().any(|t| t.starts_with("MSFT") && t.contains("Microsoft grows") && t.contains("Daily") && t.contains("5m")), "{w}: {said:?}");
        assert!(said.iter().any(|t| t == "News"), "{said:?}");
        assert!(!hits.is_empty() && hits.iter().all(|(r, _)| r.x >= 10.0 && r.x + r.w <= 10.0 + w + 0.5 && r.y + r.h <= 10.0 + h + 0.5), "rows lie inside the card at {w}: {hits:?}");
        let rows: Vec<String> = g.text_log.iter().filter(|t| t.2.contains(" \u{b7} ")).map(|t| t.2.clone()).collect();
        for t in rows {
            assert!(!t.contains('\n'), "a headline is one line");
            assert!(g.text_width(12.0 * s, &t, Face::Sans) <= w - 2.0 * 18.0 * s + 1.0, "fits the width at {w}: {t}");
        }
    }
}

#[test]
fn the_news_card_with_nothing_yet_says_why_in_words() {
    let bar = Bar { state: "live".into(), news_on: true, news_line: "Getting news".into(), ..Default::default() };
    let mut g = Gfx::new(400, 300);
    let hits = draw_news(&mut g, R::new(10.0, 10.0, 280.0, 190.0), 1.0, &bar);
    assert!(hits.is_empty());
    assert!(g.text_log.iter().any(|t| t.2.contains("Getting news")));
}

#[test]
fn the_home_screen_shows_the_news_card_only_with_the_news_switch_and_a_tap_reads_it_but_never_opens_a_page() {
    let (mut sh, mut g) = home("news");
    switch(&sh, false, true);
    sh.render(&mut g);
    assert!(!sh.wid_cards(1280, 720, scale_for(1280, 720)).iter().any(|c| c.0 == Card::News), "off by default");
    news_on(&sh);
    sh.wid_set_bar(parse_bar(WIRE));
    sh.render(&mut g);
    assert!(sh.wid_cards(1280, 720, scale_for(1280, 720)).iter().any(|c| c.0 == Card::News));
    let said = g.text_log.iter().map(|t| t.2.clone()).collect::<Vec<_>>().join(" | ");
    assert!(said.contains("AAPL \u{b7} Apple unveils") || said.contains("AAPL"), "{said}");
    let hits = sh.wid_news_hits();
    assert!(hits.len() >= 2, "{hits:?}");
    // the bad link is never opened
    let bad = hits.iter().find(|h| h.1.starts_with("javascript:")).cloned();
    if let Some((r, _)) = bad {
        sh.handle(&Event::MouseDown((r.x + r.w / 2.0) as i32, (r.y + r.h / 2.0) as i32));
        assert!(matches!(sh.screen, Screen::Launcher), "a javascript: address is not opened");
        sh.handle(&Event::Key(Key::Esc));
        assert!(sh.wid_reader().is_none());
    }
    let (r, url) = hits.iter().find(|h| h.1.starts_with("https://")).cloned().unwrap();
    assert_eq!(url, "https://w.example/a");
    sh.handle(&Event::MouseDown((r.x + r.w / 2.0) as i32, (r.y + r.h / 2.0) as i32));
    assert!(matches!(sh.screen, Screen::Launcher), "a tap on a headline reads it here: no page is opened by itself");
    assert_eq!(sh.wid_reader().map(|n| n.url), Some("https://w.example/a".to_string()));
}

// ---- the Brief card (D-STOCK-BRIEF-1) ----

const BRIEF_WIRE: &str = r#"{"state":"live","line":"Finnhub","rows":[],"updated":5,"news":{"on":false,"line":"","items":[]},
  "brief":{"on":true,"at":"07:30","aloud":false,"busy":false,"line":"","latest":{"day":"2026-12-08","lines":["AAPL \u00b7 Analysts: Buy \u00b7 14 of 20","MSFT \u00b7 Analysts: Hold \u00b7 9 of 18"]}}}"#;

#[test]
fn the_mood_line_says_the_time_it_was_made_when_the_core_serves_one() {
    let with = BRIEF_WIRE.replace(r#""line":"","latest""#, r#""mood":"Mood of the headlines (a summary by the model, not advice): Cautious.","mood_at":"14:05","line":"","latest""#);
    let m = parse_bar(&with).brief_mood;
    assert!(m.contains("Cautious.") && m.ends_with("As of 14:05."), "{m:?}");
    // an older core without a time: the line as it was
    let old = BRIEF_WIRE.replace(r#""line":"","latest""#, r#""mood":"Mood of the headlines (a summary by the model, not advice): Cautious.","line":"","latest""#);
    assert!(parse_bar(&old).brief_mood.ends_with("Cautious."), "{:?}", parse_bar(&old).brief_mood);
}

#[test]
fn the_brief_in_the_cores_text_is_read_and_an_old_text_has_none() {
    let b = parse_bar(BRIEF_WIRE);
    assert!(b.brief_on && b.brief_day == "2026-12-08" && b.brief_lines.len() == 2 && b.brief_at == "07:30");
    assert!(!parse_bar(r#"{"state":"live","line":"","rows":[]}"#).brief_on);
}

#[test]
fn the_brief_card_shows_the_labelled_mood_line_muted_when_the_core_serves_one_and_none_when_not() {
    let with = BRIEF_WIRE.replace(r#""line":"","latest""#, r#""mood":"Mood of the headlines (a summary by the model, not advice): Cautious.","line":"","latest""#);
    let bar = parse_bar(&with);
    assert!(bar.brief_mood.contains("Cautious."), "{:?}", bar.brief_mood);
    assert!(parse_bar(BRIEF_WIRE).brief_mood.is_empty());
    for (w, h, s) in [(280.0f32, 190.0f32, 1.0f32), (360.0, 260.0, 1.4)] {
        let mut g = Gfx::new(500, 400);
        draw_brief(&mut g, R::new(10.0, 10.0, w, h), s, &bar);
        let said: Vec<String> = g.text_log.iter().map(|t| t.2.clone()).collect();
        let all = said.join(" ");
        assert!(all.contains("Mood of the headlines") && all.contains("summary by the model") && all.contains("Cautious."), "{w}: {said:?}");
        assert!(said.iter().any(|t| t == "Not advice") && said.iter().any(|t| t == "Brief now"), "{w}: {said:?}");
    }
    let mut g = Gfx::new(500, 400);
    draw_brief(&mut g, R::new(10.0, 10.0, 280.0, 190.0), 1.0, &parse_bar(BRIEF_WIRE));
    assert!(!g.text_log.iter().any(|t| t.2.contains("Mood")), "no line, no label");
}

#[test]
fn the_brief_card_is_planned_only_with_the_bar_and_after_the_news() {
    assert!(!plan_all(2000.0, true, true, true, false).iter().any(|c| c.0 == Card::Brief));
    let order: Vec<Card> = plan_all(2000.0, true, true, true, true).iter().map(|c| c.0).collect();
    assert_eq!(order, vec![Card::Clock, Card::Today, Card::Calendar, Card::Stocks, Card::News, Card::Brief]);
    assert!(plan_all(2000.0, false, false, false, true).is_empty(), "no bar, no brief");
}

#[test]
fn the_brief_card_shows_the_analysts_line_the_not_advice_line_and_a_button_at_three_sizes() {
    let bar = parse_bar(BRIEF_WIRE);
    for (w, h, s) in [(240.0f32, 190.0f32, 0.8f32), (280.0, 190.0, 1.0), (360.0, 260.0, 1.4)] {
        let mut g = Gfx::new(500, 400);
        let btn = draw_brief(&mut g, R::new(10.0, 10.0, w, h), s, &bar);
        let said: Vec<String> = g.text_log.iter().map(|t| t.2.clone()).collect();
        assert!(said.iter().any(|t| t == "Brief"), "{said:?}");
        assert!(said.iter().any(|t| t.contains("Analysts: Buy")), "{w}: {said:?}");
        assert!(said.iter().any(|t| t == "Not advice"), "{w}: {said:?}");
        assert!(said.iter().any(|t| t == "Brief now"), "{w}: {said:?}");
        let b = btn.expect("the button has a place");
        assert!(b.x >= 10.0 && b.x + b.w <= 10.0 + w + 0.5 && b.y + b.h <= 10.0 + h + 0.5, "the button lies inside the card at {w}: {b:?}");
    }
    let mut g = Gfx::new(400, 300);
    draw_brief(&mut g, R::new(10.0, 10.0, 280.0, 190.0), 1.0, &Bar { brief_on: true, brief_at: "07:30".into(), ..Default::default() });
    assert!(g.text_log.iter().any(|t| t.2.contains("07:30")), "no brief yet: it says when one is made");
}

#[test]
fn a_press_on_brief_now_asks_the_core_and_says_why_when_it_cannot() {
    let (mut sh, mut g) = home("brief");
    switch(&sh, false, true);
    q::update(sh.env.services.dir(), "alice", |p| {
        p.brief = true;
        Ok(())
    })
    .unwrap();
    sh.wid_forget();
    sh.wid_set_bar(parse_bar(BRIEF_WIRE));
    sh.render(&mut g);
    assert!(sh.wid_cards(1280, 720, scale_for(1280, 720)).iter().any(|c| c.0 == Card::Brief));
    let r = sh.wid_brief_button().expect("the button was drawn");
    sh.handle(&Event::MouseDown((r.x + r.w / 2.0) as i32, (r.y + r.h / 2.0) as i32));
    let said = sh.toast.as_ref().map(|t| t.0.clone()).unwrap_or_default();
    assert!(said.contains("Finnhub key") || said.contains("vault"), "no key: the core's words are shown, not silence: {said:?}");
}

// ---- the refresh button, the time of the last good fetch and the reader (owner 2026-12-08) ----

const STAMPED: &str = r#"{"state":"live","line":"Finnhub","rows":[{"symbol":"AAPL","price":190.5,"change":1.0,"pct":0.5}],"updated":5,"updated_at":"14:05","busy":false,
  "news":{"on":true,"line":"","updated_at":"14:07","failed":false,"items":[
  {"symbol":"AAPL","headline":"Apple unveils a new thing that is rather long to read in one line","source":"Wire","age":"2h","time":1,"url":"https://news.example.org/path/a?x=1","summary":"First the plain facts of the story. Then a second sentence that needs wrapping over several lines because it is long enough to do so in a small reading card, and a third."},
  {"symbol":"MSFT","headline":"Microsoft grows","source":"Daily","age":"5m","time":2,"url":"javascript:alert(1)","summary":""}]}}"#;

fn said(g: &Gfx) -> String {
    g.text_log.iter().map(|t| t.2.clone()).collect::<Vec<_>>().join(" | ")
}

#[test]
fn the_cores_text_carries_the_times_busy_failed_and_the_summary() {
    let b = parse_bar(STAMPED);
    assert_eq!((b.updated_at.as_str(), b.news_updated_at.as_str(), b.busy, b.news_failed), ("14:05", "14:07", false, false));
    assert!(b.news[0].summary.starts_with("First the plain facts"));
    let none = parse_bar(WIRE);
    assert_eq!((none.updated_at.as_str(), none.news_updated_at.as_str()), ("", ""), "a text without a time has none");
}

#[test]
fn the_stamp_is_a_real_fetch_time_or_the_short_reason_or_busy_and_never_an_invented_time() {
    assert_eq!(stamp_line("14:05", false, "", false), "Updated 14:05");
    assert_eq!(stamp_line("", false, "", false), "", "no fetch yet: nothing is shown");
    assert_eq!(stamp_line("14:05", true, "The key was refused (401)", false), "Not updated: The key was refused (401)");
    assert_eq!(stamp_line("", true, "No network", false), "Not updated: No network");
    assert_eq!(stamp_line("14:05", false, "", true), "Refreshing\u{2026}");
}

#[test]
fn both_cards_show_updated_hh_mm_and_a_failed_fetch_says_not_updated_and_marks_the_old_numbers() {
    let bar = parse_bar(STAMPED);
    let mut g = Gfx::new(500, 400);
    draw_stocks(&mut g, R::new(10.0, 10.0, 280.0, 220.0), 1.0, &bar);
    assert!(said(&g).contains("Updated 14:05"), "{}", said(&g));
    let mut g = Gfx::new(500, 400);
    draw_news(&mut g, R::new(10.0, 10.0, 280.0, 190.0), 1.0, &bar);
    assert!(said(&g).contains("Updated 14:07"), "{}", said(&g));
    let stale = Bar { state: "error".into(), line: "Finnhub is busy: try again later".into(), news_failed: true, news_line: "Finnhub is busy: try again later".into(), ..bar.clone() };
    let mut g = Gfx::new(500, 400);
    draw_stocks(&mut g, R::new(10.0, 10.0, 280.0, 220.0), 1.0, &stale);
    let t = said(&g);
    assert!(t.contains("Not updated: Finnhub is busy") && t.contains("190.50") && !t.contains("Updated 14:05"), "old numbers kept, no time claimed as new: {t}");
    let mut g = Gfx::new(500, 400);
    draw_news(&mut g, R::new(10.0, 10.0, 280.0, 190.0), 1.0, &stale);
    assert!(said(&g).contains("Not updated: Finnhub is busy"), "{}", said(&g));
    let fresh = Bar { updated_at: String::new(), ..bar };
    let mut g = Gfx::new(500, 400);
    draw_stocks(&mut g, R::new(10.0, 10.0, 280.0, 220.0), 1.0, &fresh);
    assert!(!said(&g).contains("Updated"), "never a time that was not a real fetch: {}", said(&g));
}

#[test]
fn each_card_has_one_refresh_button_with_its_name_and_news_has_none_with_the_switch_off() {
    let (mut sh, mut g) = home("refbtn");
    switch(&sh, false, true);
    sh.wid_set_bar(parse_bar(STAMPED));
    sh.render(&mut g);
    let (st, nw) = sh.wid_refresh_buttons();
    assert!(st.is_some() && nw.is_none(), "news off: only the stocks button");
    assert!(sh.hits().iter().any(|h| h.label == "Refresh stocks") && !sh.hits().iter().any(|h| h.label == "Refresh news"));
    news_on(&sh);
    sh.wid_set_bar(parse_bar(STAMPED));
    sh.render(&mut g);
    let (st, nw) = sh.wid_refresh_buttons();
    let (st, nw) = (st.unwrap(), nw.unwrap());
    assert!(st.w >= 20.0 && st.h >= 20.0 && nw.w >= 20.0, "a button a finger can press");
    assert_eq!(sh.hits().iter().filter(|h| h.label == "Refresh news").count(), 1);
    // a press asks the core and the person is told in words (no key here: the core's own words, never silence)
    sh.handle(&Event::MouseDown((st.x + st.w / 2.0) as i32, (st.y + st.h / 2.0) as i32));
    let t = sh.toast.as_ref().map(|t| t.0.clone()).unwrap_or_default();
    assert!(!t.is_empty() && (t.contains("Finnhub key") || t.contains("vault") || t.contains("Refreshing")), "{t:?}");
    sh.toast = None;
    sh.handle(&Event::MouseDown((nw.x + nw.w / 2.0) as i32, (nw.y + nw.h / 2.0) as i32));
    assert!(sh.toast.is_some(), "the news button answers too");
}

#[test]
fn the_busy_state_replaces_the_time_while_the_core_fetches() {
    let bar = Bar { busy: true, ..parse_bar(STAMPED) };
    let mut g = Gfx::new(500, 400);
    draw_stocks(&mut g, R::new(10.0, 10.0, 280.0, 220.0), 1.0, &bar);
    assert!(said(&g).contains("Refreshing") && !said(&g).contains("Updated 14:05"), "{}", said(&g));
}

#[test]
fn a_tap_on_a_headline_opens_a_reader_with_the_whole_story_the_host_only_and_a_close_button() {
    let (mut sh, mut g) = home("reader");
    switch(&sh, false, true);
    news_on(&sh);
    sh.wid_set_bar(parse_bar(STAMPED));
    sh.render(&mut g);
    let hits = sh.wid_news_hits();
    let (r, _) = hits.iter().find(|h| h.1.starts_with("https://")).cloned().unwrap();
    sh.handle(&Event::MouseDown((r.x + r.w / 2.0) as i32, (r.y + r.h / 2.0) as i32));
    assert!(matches!(sh.screen, Screen::Launcher), "no page is opened by itself");
    assert!(sh.wid_reader().is_some());
    sh.render(&mut g);
    let t = said(&g);
    assert!(t.contains("Apple unveils a new thing that is rather long to read in one line") || g.text_log.iter().filter(|x| x.2.contains("Apple") || x.2.contains("rather long")).count() >= 1, "{t}");
    assert!(t.contains("Wire") && t.contains("2h") && t.contains("news.example.org"), "{t}");
    assert!(!t.contains("/path/a") && !t.contains("x=1"), "only the host of the link is shown: {t}");
    let body: String = g.text_log.iter().map(|x| x.2.clone()).collect::<Vec<_>>().join(" ");
    for w in ["plain facts", "second sentence", "third"] {
        assert!(body.contains(w), "the summary is whole: missing {w}: {body}");
    }
    assert!(sh.hits().iter().any(|h| h.label == "Close"), "a Close button");
    // the reader alone, at three sizes: no line of it is cut with an ellipsis
    for (w, h, sc) in [(640.0f32, 480.0f32, 1.0f32), (400.0, 600.0, 0.8), (900.0, 700.0, 1.4)] {
        let mut rg = Gfx::new(w as u32, h as u32);
        let n = parse_bar(STAMPED).news[0].clone();
        draw_reader(&mut rg, reader_rect(w, h, sc), sc, &n);
        let body: String = rg.text_log.iter().map(|x| x.2.clone()).collect::<Vec<_>>().join(" ");
        assert!(!body.contains('\u{2026}') && body.contains("third"), "whole at {w}: {body}");
    }
    // Esc closes it and does not sign the person out
    sh.handle(&Event::Key(Key::Esc));
    assert!(sh.wid_reader().is_none() && sh.session.is_some() && matches!(sh.screen, Screen::Launcher));
    // reopen and press Close
    sh.handle(&Event::MouseDown((r.x + r.w / 2.0) as i32, (r.y + r.h / 2.0) as i32));
    sh.render(&mut g);
    let c = sh.wid_reader_close().expect("the close button was drawn");
    sh.handle(&Event::MouseDown((c.x + c.w / 2.0) as i32, (c.y + c.h / 2.0) as i32));
    assert!(sh.wid_reader().is_none());
}

#[test]
fn a_story_without_a_summary_or_with_a_bad_link_says_so_and_shows_no_host() {
    let (mut sh, mut g) = home("reader2");
    switch(&sh, false, true);
    news_on(&sh);
    sh.wid_set_bar(parse_bar(STAMPED));
    sh.render(&mut g);
    let (r, _) = sh.wid_news_hits().into_iter().find(|h| h.1.starts_with("javascript:")).unwrap();
    sh.handle(&Event::MouseDown((r.x + r.w / 2.0) as i32, (r.y + r.h / 2.0) as i32));
    sh.render(&mut g);
    let t = said(&g);
    assert!(t.contains("Microsoft grows") && t.contains("No summary for this story"), "{t}");
    assert!(!t.contains("javascript") && matches!(sh.screen, Screen::Launcher), "{t}");
    assert_eq!(url_host("https://news.example.org/path/a?x=1"), Some("news.example.org".to_string()));
    assert_eq!(url_host("http://user:pw@host.example:8080/x"), Some("host.example".to_string()));
    assert_eq!(url_host("javascript:alert(1)"), None);
    assert_eq!(url_host("https:///nohost"), None);
}

// ---- the small `+` on the stock panel and its Add symbol prompt (F-SDK-9999i) ----

fn press(sh: &mut Shell, r: R) {
    sh.handle(&Event::MouseDown((r.x + r.w / 2.0) as i32, (r.y + r.h / 2.0) as i32));
}

fn type_in(sh: &mut Shell, text: &str) {
    for c in text.chars() {
        sh.handle(&Event::Key(Key::Char(c)));
    }
}

fn stocks_home(tag: &str) -> (Shell, Gfx) {
    let (mut sh, mut g) = home(tag);
    switch(&sh, false, true);
    sh.wid_set_bar(parse_bar(WIRE));
    sh.render(&mut g);
    (sh, g)
}

#[test]
fn the_stock_panel_has_a_small_plus_that_opens_the_add_symbol_prompt_and_esc_closes_it() {
    let (mut sh, mut g) = stocks_home("plus");
    let plus = sh.wid_add_button().expect("the + is drawn on the stock panel");
    assert!(plus.w >= 20.0 && plus.h >= 20.0 && plus.w <= 40.0, "small but a real hit area: {plus:?}");
    assert!(sh.wid_add_prompt().is_none());
    press(&mut sh, plus);
    assert!(sh.wid_add_prompt().is_some(), "a press on + opens the prompt");
    sh.render(&mut g);
    let said = said(&g);
    assert!(said.contains("Add symbol") && said.contains("Settings"), "{said}");
    // the prompt owns the keys: Esc on the home screen would sign the person out, here it only closes the prompt
    sh.handle(&Event::Key(Key::Esc));
    assert!(sh.wid_add_prompt().is_none() && sh.session.is_some() && matches!(sh.screen, Screen::Launcher));
}

#[test]
fn typing_a_symbol_and_enter_adds_it_through_the_core_in_capitals_and_a_bad_one_keeps_the_prompt_with_words() {
    let (mut sh, mut g) = stocks_home("plus-add");
    let before = q::person(sh.env.services.dir(), "alice").symbols;
    let plus = sh.wid_add_button().unwrap();
    press(&mut sh, plus);
    type_in(&mut sh, "!!");
    sh.handle(&Event::Key(Key::Enter));
    let (text, err) = sh.wid_add_prompt().expect("the prompt stays open on a refusal");
    assert!(err.contains("not a stock symbol"), "{err:?} / {text:?}");
    assert_eq!(q::person(sh.env.services.dir(), "alice").symbols, before, "nothing changed");
    for _ in 0..8 {
        sh.handle(&Event::Key(Key::Backspace));
    }
    type_in(&mut sh, "pypl");
    sh.render(&mut g);
    assert!(said(&g).contains("PYPL"), "what is typed is shown in capitals: {}", said(&g));
    sh.handle(&Event::Key(Key::Enter));
    assert!(sh.wid_add_prompt().is_none(), "added: the prompt closes");
    let after = q::person(sh.env.services.dir(), "alice").symbols;
    assert_eq!(after.last().map(String::as_str), Some("PYPL"), "{after:?}");
    assert!(sh.toast.as_ref().is_some_and(|t| t.0.contains("PYPL")), "the core's words are shown");
}

#[test]
fn the_prompt_has_a_way_into_settings_and_a_press_outside_closes_it() {
    let (mut sh, mut g) = stocks_home("plus-settings");
    let plus = sh.wid_add_button().unwrap();
    press(&mut sh, plus);
    sh.render(&mut g);
    let go = sh.wid_add_settings_button().expect("a Settings button in the prompt");
    press(&mut sh, go);
    assert!(matches!(sh.screen, Screen::App(_, PApp::Settings)), "the prompt leads into Settings");
    // F-SDK-9999i: not the Settings root but the page of the desktop widgets (the deep link `tab:widgets`)
    sh.render(&mut g);
    assert!(said(&g).contains("Widget board"), "the Desktop widgets page is shown, not the Settings root: {}", said(&g));
    assert!(sh.wid_add_prompt().is_none(), "the prompt is closed when Settings opens");
    let (mut sh, mut g) = stocks_home("plus-outside");
    let plus = sh.wid_add_button().unwrap();
    press(&mut sh, plus);
    sh.render(&mut g);
    sh.handle(&Event::MouseDown(3, 3));
    assert!(sh.wid_add_prompt().is_none() && matches!(sh.screen, Screen::Launcher));
}

#[test]
fn the_add_prompt_caps_what_is_typed_ignores_spaces_keeps_q_from_signing_out_and_says_why_a_repeat_or_a_full_list_is_refused() {
    let (mut sh, mut g) = stocks_home("plus-edges");
    let plus = sh.wid_add_button().unwrap();
    press(&mut sh, plus);
    // spaces are not typed, a letter that would sign the person out on the home screen is only a letter, 15 characters at most
    type_in(&mut sh, "q ab cdefghijklmnopqrst");
    let (text, _) = sh.wid_add_prompt().unwrap();
    assert_eq!(text, "QABCDEFGHIJKLMN", "capitals, no spaces, 15 at most");
    assert!(sh.session.is_some() && matches!(sh.screen, Screen::Launcher));
    // a refusal is said and the next key clears the words
    for _ in 0..15 {
        sh.handle(&Event::Key(Key::Backspace));
    }
    let first = q::person(sh.env.services.dir(), "alice").symbols[0].clone();
    type_in(&mut sh, &first.to_lowercase());
    sh.handle(&Event::Key(Key::Enter));
    let (_, err) = sh.wid_add_prompt().expect("the prompt stays on a repeat");
    assert!(err.contains("already on the list"), "{err:?}");
    sh.handle(&Event::Key(Key::Backspace));
    assert!(sh.wid_add_prompt().unwrap().1.is_empty(), "a key clears the old refusal");
    // a full list: said in words, nothing added
    let full: Vec<String> = (0..q::MAX_SYMBOLS).map(|i| format!("Z{i}")).collect();
    q::set_symbols(sh.env.services.dir(), "alice", &full).unwrap();
    for _ in 0..16 {
        sh.handle(&Event::Key(Key::Backspace));
    }
    type_in(&mut sh, "extra");
    sh.handle(&Event::Key(Key::Enter));
    let (_, err) = sh.wid_add_prompt().unwrap();
    assert!(err.contains("at most"), "{err:?}");
    assert_eq!(q::person(sh.env.services.dir(), "alice").symbols, full);
    sh.render(&mut g);
    assert!(said(&g).contains("at most"), "the refusal is drawn in the card: {}", said(&g));
}

#[test]
fn a_long_mood_line_is_drawn_in_at_most_two_muted_lines_and_never_over_the_not_advice_line() {
    let long = "Mood of the headlines (a summary by the model, not advice): ".to_string() + &"cautious and unsure about rates ".repeat(12);
    let wire = BRIEF_WIRE.replace(r#""line":"","latest""#, &format!(r#""mood":"{long}","line":"","latest""#));
    let bar = parse_bar(&wire);
    let mut g = Gfx::new(500, 400);
    draw_brief(&mut g, R::new(10.0, 10.0, 280.0, 190.0), 1.0, &bar);
    let said: Vec<String> = g.text_log.iter().map(|t| t.2.clone()).collect();
    let mood_rows = said.iter().filter(|t| t.contains("cautious") || t.contains("Mood of")).count();
    assert!((1..=2).contains(&mood_rows), "{mood_rows} mood rows: {said:?}");
    assert!(said.iter().any(|t| t == "Not advice"), "{said:?}");
}

/// Every letter and digit reaches the field of the Add symbol prompt (a ticker such as NVDA, MSFT or TSLA has letters the home screen uses as keys).
#[test]
fn every_letter_and_digit_typed_into_the_add_prompt_lands_in_the_field_and_no_home_screen_key_acts() {
    let (mut sh, _g) = stocks_home("plus-letters");
    let plus = sh.wid_add_button().unwrap();
    press(&mut sh, plus);
    let mut lost = String::new();
    for c in "abcdefghijklmnopqrstuvwxyz0123456789".chars() {
        let before = sh.wid_add_prompt().map(|p| p.0).unwrap_or_default();
        sh.handle(&Event::Key(Key::Char(c)));
        let after = sh.wid_add_prompt().map(|p| p.0).unwrap_or_default();
        if after != format!("{before}{}", c.to_uppercase()) {
            lost.push(c);
        }
        if after.chars().count() >= 15 {
            for _ in 0..15 {
                sh.handle(&Event::Key(Key::Backspace));
            }
        }
    }
    assert_eq!(lost, "", "these keys did not land in the field (something else took them)");
    assert!(sh.wid_add_prompt().is_some() && !sh.startup.open, "the prompt is still the one that owns the keys");
}
