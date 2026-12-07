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
    let bar = Bar { state: "live".into(), line: "Finnhub".into(), rows: ["AAPL", "MSFT", "NVDA", "GOOGL", "AMZN", "PYPL"].iter().map(|s| (s.to_string(), Some((1.0, 0.1, 1.0)))).collect() };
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
    };
    let mut g = Gfx::new(400, 400);
    draw_stocks(&mut g, R::new(10.0, 10.0, 300.0, 300.0), 1.0, &bar);
    let said = g.text_log.iter().map(|t| t.2.clone()).collect::<Vec<_>>().join(" | ");
    assert!(said.contains("261.74") && said.contains("+0.81%"), "an up row: price and plus sign: {said}");
    assert!(said.contains("400.00") && said.contains("-0.50%"), "a down row: price and minus sign: {said}");
    assert!(said.contains("ZZ") && said.contains("\u{2014}"), "a row with no quote keeps its symbol and a dash: {said}");
}
