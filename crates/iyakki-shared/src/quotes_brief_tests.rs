//! The morning brief over fakes (D-STOCK-BRIEF-1): analysts' counts to a majority word, once a day at the person's time, catch-up after the machine
//! was off, on demand with the schedule off, never without the stock bar's yes and key, one a minute.
use super::*;
use crate::quotes::{Clock, FetchError, Headline, KeyRead, KeyStore, NewsSource, Person};
use std::cell::{Cell, RefCell};

struct Clk(Cell<u64>);
impl Clock for Clk {
    fn now(&self) -> u64 {
        self.0.get()
    }
}
struct Keys(Option<&'static str>);
impl KeyStore for Keys {
    fn read(&self, _u: &str) -> KeyRead {
        match self.0 {
            Some(k) => KeyRead::Key(zeroize::Zeroizing::new(k.to_string())),
            None => KeyRead::Missing,
        }
    }
}
struct News(RefCell<u32>, bool);
impl NewsSource for News {
    fn news(&self, _k: &str, symbol: &str, _now: u64) -> Result<Vec<Headline>, FetchError> {
        *self.0.borrow_mut() += 1;
        if self.1 {
            return Err(FetchError::RateLimited);
        }
        Ok((0..5).map(|i| Headline { summary: String::new(), headline: format!("{symbol} story {i}"), source: "Wire".into(), time: 1000 - i, url: format!("https://x.example/{symbol}/{i}") }).collect())
    }
}
struct An {
    calls: RefCell<u32>,
    trend: Option<Trend>,
    target: Option<f64>,
}
impl AnalystSource for An {
    fn trends(&self, _k: &str, _s: &str) -> Result<Option<Trend>, FetchError> {
        *self.calls.borrow_mut() += 1;
        Ok(self.trend.clone())
    }
    fn target(&self, _k: &str, _s: &str) -> Option<f64> {
        self.target
    }
}
fn trend(sb: u32, b: u32, h: u32, s: u32, ss: u32) -> Trend {
    Trend { strong_buy: sb, buy: b, hold: h, sell: s, strong_sell: ss, period: "2026-12-01".into() }
}
fn p() -> Person {
    Person { widgets: true, stock_bar: true, symbols: vec!["AAA".into(), "BBB".into()], consent: Some("2026-12-03".into()), ..Default::default() }
}

#[test]
fn counts_become_the_analysts_majority_word_with_ties_mixed_and_no_data_none() {
    assert_eq!(consensus(&trend(4, 10, 4, 1, 1)).unwrap(), (Word::Buy, 14, 20));
    assert_eq!(consensus(&trend(0, 2, 12, 1, 0)).unwrap(), (Word::Hold, 12, 15));
    assert_eq!(consensus(&trend(0, 1, 2, 3, 6)).unwrap(), (Word::Sell, 9, 12));
    assert_eq!(consensus(&trend(0, 8, 4, 8, 0)).unwrap().0, Word::Mixed, "a tie between buy and sell");
    assert_eq!(consensus(&trend(0, 5, 5, 0, 0)).unwrap().0, Word::Mixed, "a tie at the top");
    assert!(consensus(&trend(0, 0, 0, 0, 0)).is_none(), "zero data says nothing");
    assert_eq!(analysts_line(&trend(4, 10, 4, 1, 1)), Some("Analysts: Buy \u{b7} 14 of 20".to_string()));
    assert_eq!(analysts_line(&trend(0, 8, 4, 8, 0)), Some("Analysts: Mixed \u{b7} 8 buy, 4 hold, 8 sell of 20".to_string()));
    assert_eq!(analysts_line(&trend(0, 0, 0, 0, 0)), None);
}

#[test]
fn the_trends_answer_gives_the_latest_month_and_nothing_for_an_empty_or_unreadable_one() {
    let body = br#"[{"period":"2026-10-01","strongBuy":1,"buy":1,"hold":1,"sell":1,"strongSell":1},
                    {"period":"2026-12-01","strongBuy":4,"buy":10,"hold":4,"sell":1,"strongSell":1},
                    {"period":"2026-11-01","strongBuy":2,"buy":2,"hold":2,"sell":2,"strongSell":2}]"#;
    let t = parse_trends(body).unwrap().unwrap();
    assert_eq!((t.period.as_str(), t.strong_buy, t.buy), ("2026-12-01", 4, 10));
    assert_eq!(parse_trends(b"[]").unwrap(), None);
    assert_eq!(parse_trends(b"nope"), Err(FetchError::Unreadable));
    assert_eq!(parse_trends(br#"{"a":1}"#), Err(FetchError::Unreadable));
    assert_eq!(parse_target(br#"{"targetMean":275.5}"#), Some(275.5));
    assert_eq!(parse_target(br#"{"error":"You don't have access"}"#), None, "a refused endpoint is simply left out");
    assert_eq!(parse_target(b"junk"), None);
    assert_eq!(parse_target(br#"{"targetMean":0}"#), None);
}

#[test]
fn the_brief_is_off_by_default_and_due_once_a_day_from_the_set_time_and_catches_up_after_sleep() {
    let mut pp = p();
    let book = BriefBook::default();
    assert!(!pp.brief, "off by default");
    assert_eq!(pp.brief_at, 450, "07:30");
    assert!(!book.due(&pp, "2026-12-08", 9 * 60), "switch off: never by itself");
    pp.brief = true;
    assert!(!book.due(&pp, "2026-12-08", 7 * 60 + 29), "before the time");
    assert!(book.due(&pp, "2026-12-08", 7 * 60 + 30), "at the time");
    assert!(book.due(&pp, "2026-12-08", 13 * 60), "the machine woke late: made now, once");
    pp.brief_day = Some("2026-12-08".into());
    assert!(!book.due(&pp, "2026-12-08", 13 * 60), "already made today");
    assert!(book.due(&pp, "2026-12-09", 7 * 60 + 31), "a new day");
    let mut off_bar = pp.clone();
    off_bar.brief_day = None;
    off_bar.stock_bar = false;
    assert!(!book.due(&off_bar, "2026-12-09", 9 * 60), "no bar, no brief");
}

#[test]
fn the_time_is_checked_and_kept() {
    assert_eq!(parse_time("07:30"), Ok(450));
    assert_eq!(parse_time("7:05"), Ok(425));
    assert_eq!(parse_time("23:59"), Ok(1439));
    assert!(parse_time("24:00").is_err() && parse_time("7").is_err() && parse_time("ab:cd").is_err() && parse_time("07:60").is_err());
    assert_eq!(time_text(450), "07:30");
    let d = std::env::temp_dir().join(format!("iyakki-brief-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    crate::quotes::grant(&d, "ada", "2026-12-07").unwrap();
    assert_eq!(set_brief(&d, "ada", true).unwrap_err(), BRIEF_NEEDS_BAR);
    crate::quotes::set_stock_bar(&d, "ada", true).unwrap();
    assert!(set_brief(&d, "ada", true).unwrap().brief);
    assert_eq!(set_brief_time(&d, "ada", "06:15").unwrap().brief_at, 375);
    assert!(set_brief_time(&d, "ada", "99:99").is_err());
    assert!(set_brief_aloud(&d, "ada", true).unwrap().brief_aloud);
    crate::quotes::revoke(&d, "ada").unwrap();
    let after = crate::quotes::person(&d, "ada");
    assert!(!after.brief && !after.brief_aloud && after.brief_at == 375, "taking the yes back switches the brief off, the time stays");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn nothing_is_fetched_without_the_bar_the_yes_and_the_key_even_on_demand() {
    let clk = Clk(Cell::new(5000));
    let (n, a) = (News(RefCell::new(0), false), An { calls: RefCell::new(0), trend: Some(trend(1, 1, 1, 1, 1)), target: None });
    let mut book = BriefBook::default();
    let mut pp = p();
    pp.stock_bar = false;
    assert!(book.make(&pp, "ada", &Keys(Some("k")), &n, &a, &clk, "2026-12-08", &Default::default()).is_err());
    let mut pp = p();
    pp.consent = None;
    assert!(book.make(&pp, "ada", &Keys(Some("k")), &n, &a, &clk, "2026-12-08", &Default::default()).is_err());
    let e = book.make(&p(), "ada", &Keys(None), &n, &a, &clk, "2026-12-08", &Default::default()).unwrap_err();
    assert!(e.contains("Finnhub key"), "{e}");
    assert_eq!((*n.0.borrow(), *a.calls.borrow()), (0, 0), "no request");
}

#[test]
fn on_demand_works_with_the_schedule_off_makes_the_text_and_is_limited_to_one_a_minute() {
    let clk = Clk(Cell::new(5000));
    let (n, a) = (News(RefCell::new(0), false), An { calls: RefCell::new(0), trend: Some(trend(4, 10, 4, 1, 1)), target: Some(275.5) });
    let mut book = BriefBook::default();
    let pp = p();
    assert!(!pp.brief, "schedule off");
    let b = book.make(&pp, "ada", &Keys(Some("k")), &n, &a, &clk, "2026-12-08", &Default::default()).unwrap();
    assert_eq!(b.items.len(), 2);
    assert_eq!(b.items[0].headlines.len(), 3, "top 3 headlines");
    assert_eq!(*n.0.borrow(), 2, "one news request per symbol when none is held");
    assert_eq!(*a.calls.borrow(), 2);
    let t = b.text();
    assert!(t.contains("AAA") && t.contains("Analysts: Buy \u{b7} 14 of 20") && t.contains("2026-12-01") && t.contains("Finnhub"), "{t}");
    assert!(t.contains("275.50"), "{t}");
    assert!(t.contains("Not advice"), "{t}");
    let low = t.to_lowercase();
    assert!(!low.contains("you should") && !low.contains("we predict") && !low.contains("i recommend"), "no advice of our own: {t}");
    assert_eq!(book.latest().map(|b| b.day.clone()), Some("2026-12-08".to_string()));
    clk.0.set(5059);
    let e = book.make(&pp, "ada", &Keys(Some("k")), &n, &a, &clk, "2026-12-08", &Default::default()).unwrap_err();
    assert!(e.contains("once a minute"), "{e}");
    clk.0.set(5060);
    assert!(book.make(&pp, "ada", &Keys(Some("k")), &n, &a, &clk, "2026-12-08", &Default::default()).is_ok());
}

#[test]
fn held_headlines_are_reused_a_missing_target_is_left_out_and_a_failure_is_said_in_words() {
    let clk = Clk(Cell::new(5000));
    let (n, a) = (News(RefCell::new(0), false), An { calls: RefCell::new(0), trend: None, target: None });
    let mut held = std::collections::BTreeMap::new();
    for s in ["AAA", "BBB"] {
        held.insert(s.to_string(), vec![Headline { summary: String::new(), headline: format!("{s} held"), source: "W".into(), time: 9, url: "https://h.example/".into() }]);
    }
    let mut book = BriefBook::default();
    let b = book.make(&p(), "ada", &Keys(Some("k")), &n, &a, &clk, "2026-12-08", &held).unwrap();
    assert_eq!(*n.0.borrow(), 0, "no news request when the news is already held");
    assert!(b.items[0].analysts.is_none() && b.items[0].target.is_none());
    let t = b.text();
    assert!(!t.contains("Analysts") && !t.contains("target"), "nothing scary, nothing invented: {t}");
    // a failure: said, no brief kept, and the next try is a minute later
    let clk = Clk(Cell::new(9000));
    let (n, a) = (News(RefCell::new(0), true), An { calls: RefCell::new(0), trend: None, target: None });
    let mut book = BriefBook::default();
    let e = book.make(&p(), "ada", &Keys(Some("k")), &n, &a, &clk, "2026-12-08", &Default::default()).unwrap_err();
    assert!(e.contains("too many requests"), "{e}");
    assert!(book.latest().is_none());
    assert_eq!(*n.0.borrow(), 1, "the round ends at the first failed request");
}
