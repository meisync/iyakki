//! Tests of the stock bar's rules over fakes: a fake clock, a fake vault, a fake quotes source. No network, no real key.
use super::*;
use std::cell::{Cell, RefCell};

struct Clk(Cell<u64>);
impl Clock for Clk {
    fn now(&self) -> u64 {
        self.0.get()
    }
}

/// A fake vault: the key is made up for the test.
struct Keys(RefCell<Option<Option<&'static str>>>);
impl Keys {
    fn with(k: &'static str) -> Keys {
        Keys(RefCell::new(Some(Some(k))))
    }
    fn missing() -> Keys {
        Keys(RefCell::new(Some(None)))
    }
    fn locked() -> Keys {
        Keys(RefCell::new(None))
    }
}
impl KeyStore for Keys {
    fn read(&self, _user: &str) -> KeyRead {
        match *self.0.borrow() {
            Some(Some(k)) => KeyRead::Key(zeroize::Zeroizing::new(k.to_string())),
            Some(None) => KeyRead::Missing,
            None => KeyRead::Locked,
        }
    }
}

/// A fake source: counts requests, answers a script.
struct Src {
    calls: RefCell<Vec<(String, String)>>,
    fail_at: Option<(usize, FetchError)>,
}
impl Src {
    fn ok() -> Src {
        Src { calls: RefCell::new(vec![]), fail_at: None }
    }
    fn failing(at: usize, e: FetchError) -> Src {
        Src { calls: RefCell::new(vec![]), fail_at: Some((at, e)) }
    }
    fn count(&self) -> usize {
        self.calls.borrow().len()
    }
}
impl QuoteSource for Src {
    fn quote(&self, key: &str, symbol: &str) -> Result<Option<Quote>, FetchError> {
        let n = self.calls.borrow().len();
        self.calls.borrow_mut().push((key.into(), symbol.into()));
        if let Some((i, e)) = &self.fail_at {
            if n >= *i {
                return Err(e.clone());
            }
        }
        Ok(Some(Quote { price: 100.0 + n as f64, change: 1.0, pct: 1.0 }))
    }
}

fn on() -> Person {
    Person { widgets: true, stock_bar: true, symbols: vec!["AAA".into(), "BBB".into()], consent: Some("2026-12-03".into()), ..Default::default() }
}

fn on_news() -> Person {
    Person { news: true, ..on() }
}

fn tmp(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("iyakki-quotes-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn everything_is_off_by_default() {
    let d = tmp("default");
    let p = person(&d, "ada");
    assert!(!p.widgets && !p.stock_bar && p.consent.is_none());
    assert_eq!(Market::default().view(&p, &Keys::with("k"), "ada").state, BarState::Off);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_stock_bar_cannot_be_turned_on_without_the_persons_yes() {
    let d = tmp("consent");
    assert_eq!(set_stock_bar(&d, "ada", true).unwrap_err(), NEEDS_CONSENT);
    grant(&d, "ada", "2026-12-03").unwrap();
    assert!(set_stock_bar(&d, "ada", true).unwrap().stock_bar);
    // taking the yes back switches the bar off with it
    revoke(&d, "ada").unwrap();
    let p = person(&d, "ada");
    assert!(!p.stock_bar && p.consent.is_none());
    // another person is unaffected
    assert!(person(&d, "bob").consent.is_none());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn nothing_is_fetched_without_switch_yes_or_key() {
    let clk = Clk(Cell::new(1000));
    let src = Src::ok();
    let mut m = Market::default();
    let mut p = on();
    p.stock_bar = false;
    assert!(!m.refresh(&p, "ada", &Keys::with("k"), &src, &clk));
    let mut p = on();
    p.consent = None;
    assert!(!m.refresh(&p, "ada", &Keys::with("k"), &src, &clk));
    assert!(!m.refresh(&on(), "ada", &Keys::missing(), &src, &clk));
    assert!(!m.refresh(&on(), "ada", &Keys::locked(), &src, &clk));
    assert_eq!(src.count(), 0, "no request without all three");
}

#[test]
fn with_no_key_the_bar_says_so_in_the_owners_words() {
    let v = Market::default().view(&on(), &Keys::missing(), "ada");
    assert_eq!(v.state, BarState::NeedsKey);
    assert_eq!(v.line, "Add your Finnhub key in Settings to see quotes");
    assert!(v.rows.is_empty());
    assert_eq!(Market::default().view(&on(), &Keys::locked(), "ada").state, BarState::VaultLocked);
    let mut p = on();
    p.consent = None;
    assert_eq!(Market::default().view(&p, &Keys::with("k"), "ada").state, BarState::NeedsConsent);
}

#[test]
fn a_round_fetches_one_request_per_symbol_and_is_rate_limited() {
    let clk = Clk(Cell::new(1000));
    let src = Src::ok();
    let mut m = Market::default();
    assert!(m.refresh(&on(), "ada", &Keys::with("k1"), &src, &clk));
    assert_eq!(src.count(), 2);
    assert_eq!(src.calls.borrow()[0], ("k1".to_string(), "AAA".to_string()));
    let v = m.view(&on(), &Keys::with("k1"), "ada");
    assert_eq!(v.state, BarState::Live);
    assert_eq!(v.rows.len(), 2);
    assert!(v.rows.iter().all(|(_, q)| q.is_some()));
    // too soon: nothing
    clk.0.set(1000 + MIN_REFRESH_SECS - 1);
    assert!(!m.refresh(&on(), "ada", &Keys::with("k1"), &src, &clk));
    clk.0.set(1000 + MIN_REFRESH_SECS);
    assert!(m.refresh(&on(), "ada", &Keys::with("k1"), &src, &clk));
    assert_eq!(src.count(), 4);
}

#[test]
fn a_rate_limit_answer_ends_the_round_and_backs_off_without_a_retry_storm() {
    let clk = Clk(Cell::new(1000));
    let src = Src::failing(0, FetchError::RateLimited);
    let mut m = Market::default();
    assert!(m.refresh(&on(), "ada", &Keys::with("k"), &src, &clk));
    assert_eq!(src.count(), 1, "the second symbol is not asked after a failure");
    let v = m.view(&on(), &Keys::with("k"), "ada");
    assert!(matches!(v.state, BarState::Error(_)));
    assert!(v.line.contains("too many requests"), "{}", v.line);
    // a minute later, still waiting; after the back-off, one more round
    clk.0.set(1000 + MIN_REFRESH_SECS * 2);
    assert!(!m.refresh(&on(), "ada", &Keys::with("k"), &src, &clk));
    clk.0.set(1000 + BACKOFF_SECS);
    assert!(m.refresh(&on(), "ada", &Keys::with("k"), &src, &clk));
    assert_eq!(src.count(), 2);
    // the second failure waits twice as long
    assert_eq!(m.wait(1000 + BACKOFF_SECS), BACKOFF_SECS * 2);
    // the wait never passes the maximum
    for _ in 0..20 {
        clk.0.set(clk.0.get() + BACKOFF_MAX_SECS);
        m.refresh(&on(), "ada", &Keys::with("k"), &src, &clk);
    }
    assert!(m.wait(clk.0.get()) <= BACKOFF_MAX_SECS);
}

#[test]
fn a_network_error_and_a_bad_key_are_said_in_words_and_a_good_round_clears_them() {
    let clk = Clk(Cell::new(0));
    let mut m = Market::default();
    m.refresh(&on(), "ada", &Keys::with("k"), &Src::failing(1, FetchError::Network("dns".into())), &clk);
    assert!(m.view(&on(), &Keys::with("k"), "ada").line.contains("Cannot reach Finnhub"));
    // the words never carry the key or the low-level error text
    assert!(!m.view(&on(), &Keys::with("k"), "ada").line.contains("dns"));
    assert!(FetchError::Rejected(401).words().contains("did not accept the key"));
    clk.0.set(BACKOFF_SECS);
    assert!(m.refresh(&on(), "ada", &Keys::with("k"), &Src::ok(), &clk));
    assert_eq!(m.view(&on(), &Keys::with("k"), "ada").state, BarState::Live);
}

#[test]
fn symbols_are_cleaned_limited_and_never_repeat() {
    let d = tmp("symbols");
    let p = set_symbols(&d, "ada", &["aapl".into(), " msft ".into(), "AAPL".into()]).unwrap();
    assert_eq!(p.symbols, vec!["AAPL".to_string(), "MSFT".to_string()]);
    assert!(set_symbols(&d, "ada", &["a b/c;".into()]).is_ok(), "junk characters are dropped, not kept");
    assert!(set_symbols(&d, "ada", &["???".into()]).is_err());
    assert!(set_symbols(&d, "ada", &[]).is_err());
    let many: Vec<String> = (0..MAX_SYMBOLS + 1).map(|i| format!("S{i}")).collect();
    assert!(set_symbols(&d, "ada", &many).is_err());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_settings_file_holds_no_key_and_a_damaged_file_means_off() {
    let d = tmp("file");
    grant(&d, "ada", "2026-12-03").unwrap();
    set_stock_bar(&d, "ada", true).unwrap();
    let text = std::fs::read_to_string(d.join(FILE)).unwrap();
    assert!(!text.to_lowercase().contains("key") && !text.contains("token"), "{text}");
    std::fs::write(d.join(FILE), "{not json").unwrap();
    assert!(!person(&d, "ada").stock_bar);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_quote_answer_is_read_and_an_unknown_symbol_is_none() {
    let q = parse_quote(br#"{"c":261.74,"d":2.1,"dp":0.81,"h":1,"l":1,"o":1,"pc":259.6,"t":1}"#).unwrap().unwrap();
    assert_eq!(q, Quote { price: 261.74, change: 2.1, pct: 0.81 });
    assert_eq!(parse_quote(br#"{"c":0,"d":null,"dp":null,"pc":0}"#).unwrap(), None);
    assert_eq!(parse_quote(b"nope"), Err(FetchError::Unreadable));
    assert_eq!(parse_quote(b"[1]"), Err(FetchError::Unreadable));
}

// Mutation-check kills (2026-12-03, dist/autotest/mutate.py): each test below makes survived mutants of quotes.rs fail.

/// The published limits and the default symbols are pinned: a changed number is a changed promise to the person (five symbols, ten at most, a minute, five minutes, thirty minutes).
#[test]
fn the_published_limits_and_default_symbols_are_pinned() {
    assert_eq!((MAX_SYMBOLS, MIN_REFRESH_SECS, BACKOFF_SECS, BACKOFF_MAX_SECS), (10, 60, 300, 1800));
    assert_eq!(DEFAULT_SYMBOLS, ["AAPL", "MSFT", "NVDA", "GOOGL", "AMZN"]);
}

/// The words the person reads are exact: the symbol and rate-limit messages, the save failure, and the time of the last good round.
#[test]
fn the_messages_and_the_time_of_a_good_round_are_exact() {
    let d = tmp("messages");
    assert_eq!(set_symbols(&d, "ada", &[]).err().expect("no symbols is an error"), "give between 1 and 10 symbols");
    assert_eq!(FetchError::RateLimited.words(), "Finnhub says too many requests; waiting a few minutes before asking again");
    // a save into a folder that does not exist says so in words, and the switch is not changed
    let gone = Path::new("/nonexistent-iyakki-widget-dir");
    assert!(set_widgets(gone, "ada", true).err().expect("a failed save is an error").starts_with("cannot save the widget settings"));
    let _ = std::fs::remove_dir_all(&d);
    let clk = Clk(Cell::new(1000));
    let mut m = Market::default();
    assert!(m.refresh(&on(), "ada", &Keys::with("k"), &Src::ok(), &clk));
    assert_eq!(m.view(&on(), &Keys::with("k"), "ada").updated, Some(1000));
}

/// The widget switch is written and read back, on and off.
#[test]
fn the_widget_switch_is_written_on_and_off() {
    let d = tmp("switch");
    assert!(set_widgets(&d, "ada", true).unwrap().widgets);
    assert!(!set_widgets(&d, "ada", false).unwrap().widgets);
    let _ = std::fs::remove_dir_all(&d);
}

// ---- stock news (D-STOCK-NEWS-1): headlines per watched symbol, over a fake news source ----

struct News {
    calls: RefCell<Vec<(String, String)>>,
    fail: Option<FetchError>,
}
impl News {
    fn ok() -> News {
        News { calls: RefCell::new(vec![]), fail: None }
    }
    fn failing(e: FetchError) -> News {
        News { calls: RefCell::new(vec![]), fail: Some(e) }
    }
}
impl NewsSource for News {
    fn news(&self, key: &str, symbol: &str, _now: u64) -> Result<Vec<Headline>, FetchError> {
        self.calls.borrow_mut().push((key.into(), symbol.into()));
        if let Some(e) = &self.fail {
            return Err(e.clone());
        }
        Ok((0..5).map(|i| Headline { summary: String::new(), headline: format!("{symbol} story {i}"), source: "Wire".into(), time: 10_000 - i * 60, url: format!("https://example.org/{symbol}/{i}") }).collect())
    }
}

#[test]
fn news_is_off_by_default_and_needs_the_bar_the_yes_and_then_a_switch() {
    let d = tmp("newsoff");
    assert!(!person(&d, "ada").news, "off by default");
    assert_eq!(set_news(&d, "ada", true).unwrap_err(), NEWS_NEEDS_BAR, "not before the stock bar is on");
    grant(&d, "ada", "2026-12-07").unwrap();
    assert_eq!(set_news(&d, "ada", true).unwrap_err(), NEWS_NEEDS_BAR, "the yes alone is not the bar");
    set_stock_bar(&d, "ada", true).unwrap();
    assert!(set_news(&d, "ada", true).unwrap().news);
    // taking the yes back switches the bar and the news off
    revoke(&d, "ada").unwrap();
    assert!(!person(&d, "ada").news);
    assert!(!person(&d, "ada").stock_bar);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn nothing_of_news_is_fetched_without_the_news_switch_the_bar_the_yes_or_the_key() {
    let clk = Clk(Cell::new(1000));
    let src = News::ok();
    let mut m = Market::default();
    assert!(!m.refresh_news(&on(), "ada", &Keys::with("k"), &src, &clk), "news switch off");
    let mut p = on_news();
    p.stock_bar = false;
    assert!(!m.refresh_news(&p, "ada", &Keys::with("k"), &src, &clk));
    let mut p = on_news();
    p.consent = None;
    assert!(!m.refresh_news(&p, "ada", &Keys::with("k"), &src, &clk));
    assert!(!m.refresh_news(&on_news(), "ada", &Keys::missing(), &src, &clk));
    assert!(!m.refresh_news(&on_news(), "ada", &Keys::locked(), &src, &clk));
    assert!(src.calls.borrow().is_empty(), "no request without all of them");
    assert!(m.news_rows(&on(), &Keys::with("k"), "ada").is_empty());
}

#[test]
fn a_news_round_is_one_request_per_symbol_keeps_three_newest_first_and_waits_fifteen_minutes() {
    let clk = Clk(Cell::new(1000));
    let src = News::ok();
    let mut m = Market::default();
    assert!(m.refresh_news(&on_news(), "ada", &Keys::with("k9"), &src, &clk));
    assert_eq!(src.calls.borrow().len(), 2, "one request per symbol");
    assert_eq!(src.calls.borrow()[0], ("k9".to_string(), "AAA".to_string()));
    let rows = m.news_rows(&on_news(), &Keys::with("k9"), "ada");
    assert_eq!(rows.len(), 2 * NEWS_PER_SYMBOL, "three kept per symbol");
    assert_eq!(rows[0].0, "AAA");
    assert_eq!(rows[0].1.headline, "AAA story 0", "newest first");
    assert!(rows[0].1.time > rows[1].1.time && rows[1].1.time > rows[2].1.time);
    assert_eq!(rows[3].0, "BBB");
    clk.0.set(1000 + NEWS_REFRESH_SECS - 1);
    assert!(!m.refresh_news(&on_news(), "ada", &Keys::with("k9"), &src, &clk), "too soon");
    clk.0.set(1000 + NEWS_REFRESH_SECS);
    assert!(m.refresh_news(&on_news(), "ada", &Keys::with("k9"), &src, &clk));
    assert_eq!(src.calls.borrow().len(), 4);
}

#[test]
fn a_news_failure_is_said_in_words_ends_the_round_and_backs_off_longer_each_time() {
    let clk = Clk(Cell::new(1000));
    let src = News::failing(FetchError::RateLimited);
    let mut m = Market::default();
    assert!(m.refresh_news(&on_news(), "ada", &Keys::with("k"), &src, &clk));
    assert_eq!(src.calls.borrow().len(), 1, "the second symbol is not asked after a failure");
    assert!(m.news_line(&on_news(), &Keys::with("k"), "ada").contains("too many requests"));
    clk.0.set(1000 + NEWS_REFRESH_SECS - 1);
    assert!(!m.refresh_news(&on_news(), "ada", &Keys::with("k"), &src, &clk));
    let first = m.news_wait(1000);
    clk.0.set(1000 + first);
    assert!(m.refresh_news(&on_news(), "ada", &Keys::with("k"), &src, &clk));
    assert!(m.news_wait(1000 + first) > first, "the second failure waits longer");
    for _ in 0..20 {
        clk.0.set(clk.0.get() + NEWS_BACKOFF_MAX_SECS);
        m.refresh_news(&on_news(), "ada", &Keys::with("k"), &src, &clk);
    }
    assert!(m.news_wait(clk.0.get()) <= NEWS_BACKOFF_MAX_SECS);
    // a good round clears the words
    let mut m2 = Market::default();
    m2.refresh_news(&on_news(), "ada", &Keys::with("k"), &News::failing(FetchError::Network("dns".into())), &clk);
    assert!(!m2.news_line(&on_news(), &Keys::with("k"), "ada").contains("dns"));
}

#[test]
fn news_for_a_symbol_taken_off_the_list_is_dropped() {
    let clk = Clk(Cell::new(1000));
    let mut m = Market::default();
    m.refresh_news(&on_news(), "ada", &Keys::with("k"), &News::ok(), &clk);
    let mut p = on_news();
    p.symbols = vec!["BBB".into()];
    clk.0.set(1000 + NEWS_REFRESH_SECS);
    m.refresh_news(&p, "ada", &Keys::with("k"), &News::ok(), &clk);
    assert!(m.news_rows(&p, &Keys::with("k"), "ada").iter().all(|r| r.0 == "BBB"));
}

#[test]
fn a_company_news_answer_is_read_newest_first_three_kept_and_bad_links_are_dropped() {
    let body = br#"[
      {"headline":"old","source":"A","datetime":100,"url":"https://a.example/1"},
      {"headline":"newest","source":"B","datetime":500,"url":"https://b.example/2"},
      {"headline":"mid","source":"C","datetime":300,"url":"https://c.example/3"},
      {"headline":"js link","source":"D","datetime":900,"url":"javascript:alert(1)"},
      {"headline":"","source":"E","datetime":800,"url":"https://e.example/5"},
      {"headline":"second","source":"F","datetime":400,"url":"http://f.example/6"}]"#;
    let h = parse_news(body).unwrap();
    assert_eq!(h.iter().map(|x| x.headline.as_str()).collect::<Vec<_>>(), vec!["newest", "second", "mid"]);
    assert_eq!(h[0], Headline { summary: String::new(), headline: "newest".into(), source: "B".into(), time: 500, url: "https://b.example/2".into() });
    assert_eq!(parse_news(b"[]").unwrap(), vec![]);
    assert_eq!(parse_news(b"nope"), Err(FetchError::Unreadable));
    assert_eq!(parse_news(br#"{"a":1}"#), Err(FetchError::Unreadable));
    let long = format!(r#"[{{"headline":"{}","source":"S","datetime":1,"url":"https://x.example/"}}]"#, "x".repeat(500));
    assert!(parse_news(long.as_bytes()).unwrap()[0].headline.chars().count() <= 200);
}

#[test]
fn the_age_of_a_headline_is_short_words() {
    assert_eq!(age(1000, 990), "now");
    assert_eq!(age(1000, 1000 - 5 * 60), "5m");
    assert_eq!(age(10_000, 10_000 - 2 * 3600 - 5), "2h");
    assert_eq!(age(1_000_000, 1_000_000 - 3 * 86_400), "3d");
    assert_eq!(age(10, 50), "now", "a time in the future is now");
    assert_eq!(ymd(0), "1970-01-01");
    assert_eq!(ymd(1_765_065_600), "2025-12-07");
}

// ---- the refresh button and the time of the last good fetch (owner 2026-12-08) ----

#[test]
fn the_time_of_a_good_round_is_kept_and_a_failed_round_never_moves_it() {
    let clk = Clk(Cell::new(5000));
    let mut m = Market::default();
    assert_eq!((m.updated(), m.news_updated()), (None, None), "no fetch yet: no time to show");
    m.refresh(&on_news(), "ada", &Keys::with("k"), &Src::ok(), &clk);
    m.refresh_news(&on_news(), "ada", &Keys::with("k"), &News::ok(), &clk);
    assert_eq!((m.updated(), m.news_updated()), (Some(5000), Some(5000)));
    clk.0.set(9000);
    m.refresh(&on_news(), "ada", &Keys::with("k"), &Src::failing(0, FetchError::RateLimited), &clk);
    m.refresh_news(&on_news(), "ada", &Keys::with("k"), &News::failing(FetchError::RateLimited), &clk);
    assert_eq!((m.updated(), m.news_updated()), (Some(5000), Some(5000)), "the failed round is not a fetch time");
    assert!(m.news_failed());
}

#[test]
fn a_press_fetches_now_but_not_twice_within_ten_seconds_and_the_words_say_why() {
    let clk = Clk(Cell::new(1000));
    let (src, news) = (Src::ok(), News::ok());
    let mut m = Market::default();
    let k = Keys::with("k");
    assert_eq!(m.refresh_manual(&on_news(), "ada", &k, &src, &news, &clk, Refresh::Stocks).unwrap(), "Stocks updated");
    assert_eq!(src.count(), 2);
    clk.0.set(1000 + MANUAL_MIN_SECS - 1);
    assert_eq!(m.refresh_manual(&on_news(), "ada", &k, &src, &news, &clk, Refresh::Stocks).unwrap_err(), TOO_SOON);
    assert_eq!(src.count(), 2, "ignored: nothing was asked of the network");
    // ten seconds later it fetches although the periodic gap of a minute has not passed
    clk.0.set(1000 + MANUAL_MIN_SECS);
    assert!(MANUAL_MIN_SECS < MIN_REFRESH_SECS);
    assert!(m.refresh_manual(&on_news(), "ada", &k, &src, &news, &clk, Refresh::Stocks).is_ok());
    assert_eq!(src.count(), 4);
    assert_eq!(m.updated(), Some(1000 + MANUAL_MIN_SECS));
}

#[test]
fn stocks_refresh_with_news_off_and_news_refresh_only_when_news_is_on() {
    let clk = Clk(Cell::new(1000));
    let (src, news) = (Src::ok(), News::ok());
    let k = Keys::with("k");
    let mut m = Market::default();
    assert!(m.refresh_manual(&on(), "ada", &k, &src, &news, &clk, Refresh::Stocks).is_ok(), "news off: stocks still refresh");
    let e = m.refresh_manual(&on(), "ada", &k, &src, &news, &clk, Refresh::News).unwrap_err();
    assert!(e.contains("news is off"), "{e}");
    assert!(news.calls.borrow().is_empty());
    // both with news off is the stocks only
    clk.0.set(2000);
    assert_eq!(m.refresh_manual(&on(), "ada", &k, &src, &news, &clk, Refresh::Both).unwrap(), "Stocks updated");
    assert!(news.calls.borrow().is_empty());
    clk.0.set(3000);
    assert_eq!(m.refresh_manual(&on_news(), "ada", &k, &src, &news, &clk, Refresh::Both).unwrap(), "Stocks updated. News updated");
    assert_eq!(m.news_updated(), Some(3000));
}

#[test]
fn a_press_with_no_yes_no_key_or_a_locked_vault_says_so_and_a_failed_fetch_keeps_the_old_numbers() {
    let clk = Clk(Cell::new(1000));
    let (src, news) = (Src::ok(), News::ok());
    let mut m = Market::default();
    assert_eq!(m.refresh_manual(&Person::default(), "ada", &Keys::with("k"), &src, &news, &clk, Refresh::Stocks).unwrap_err(), "Switch the stock bar on first in Settings -> Desktop widgets");
    let no_yes = Person { consent: None, ..on() };
    assert_eq!(m.refresh_manual(&no_yes, "ada", &Keys::with("k"), &src, &news, &clk, Refresh::Stocks).unwrap_err(), NEEDS_CONSENT);
    assert_eq!(m.refresh_manual(&on(), "ada", &Keys::missing(), &src, &news, &clk, Refresh::Stocks).unwrap_err(), NEEDS_KEY);
    assert_eq!(m.refresh_manual(&on(), "ada", &Keys::locked(), &src, &news, &clk, Refresh::Stocks).unwrap_err(), VAULT_LOCKED);
    assert_eq!(src.count(), 0);
    m.refresh_manual(&on(), "ada", &Keys::with("k"), &src, &news, &clk, Refresh::Stocks).unwrap();
    clk.0.set(1100);
    let bad = Src::failing(0, FetchError::RateLimited);
    let e = m.refresh_manual(&on(), "ada", &Keys::with("k"), &bad, &news, &clk, Refresh::Stocks).unwrap_err();
    assert!(e.starts_with("Not updated: "), "{e}");
    let v = m.view(&on(), &Keys::with("k"), "ada");
    assert!(matches!(v.state, BarState::Error(_)) && v.rows.iter().all(|(_, q)| q.is_some()), "the old numbers stay");
    assert_eq!(v.updated, Some(1000), "and the time is still the last good fetch");
}

#[test]
fn a_headline_carries_its_summary_capped_at_600_characters_with_the_spaces_tidied() {
    let long = "word ".repeat(300);
    let body = format!(r#"[{{"headline":"H","source":"S","datetime":1,"url":"https://x.example/a","summary":"  First   line\n second {long}"}},{{"headline":"No summary","source":"S","datetime":0,"url":"https://x.example/b"}}]"#);
    let h = parse_news(body.as_bytes()).unwrap();
    assert!(h[0].summary.starts_with("First line second word"), "{}", h[0].summary);
    assert!(h[0].summary.chars().count() <= SUMMARY_MAX && SUMMARY_MAX == 600, "{}", h[0].summary.chars().count());
    assert_eq!(h[1].summary, "", "no summary: empty, never invented");
}

#[test]
fn one_symbol_is_added_cleaned_once_and_refused_in_words_when_it_cannot() {
    let d = tmp("add-one");
    set_symbols(&d, "ada", &["AAPL".into()]).unwrap();
    assert_eq!(add_symbol(&d, "ada", " pypl ").unwrap(), "PYPL is on the watch list.");
    assert_eq!(person(&d, "ada").symbols, vec!["AAPL".to_string(), "PYPL".to_string()]);
    assert!(add_symbol(&d, "ada", "aapl").unwrap_err().contains("already on the list"));
    assert!(add_symbol(&d, "ada", "???").unwrap_err().contains("not a stock symbol"));
    let full: Vec<String> = (0..MAX_SYMBOLS).map(|i| format!("S{i}")).collect();
    set_symbols(&d, "ada", &full).unwrap();
    assert!(add_symbol(&d, "ada", "one").unwrap_err().contains("at most"));
    assert_eq!(person(&d, "ada").symbols, full, "a refusal leaves the list as it was");
}

#[test]
fn a_symbol_of_fifteen_characters_is_added_a_sixteenth_is_refused_and_the_tenth_symbol_fits() {
    let d = tmp("add-edges");
    set_symbols(&d, "ada", &["AAPL".into()]).unwrap();
    let fifteen = "ABCDEFGHIJKLMNO";
    assert_eq!(add_symbol(&d, "ada", fifteen).unwrap(), format!("{fifteen} is on the watch list."));
    let sixteen = "ABCDEFGHIJKLMNOP";
    let e = add_symbol(&d, "ada", sixteen).unwrap_err();
    assert!(e.contains("not a stock symbol") && e.contains(sixteen), "{e}");
    assert_eq!(person(&d, "ada").symbols, vec!["AAPL".to_string(), fifteen.to_string()], "a refusal leaves the list as it was");
    // the tenth symbol still fits, the eleventh does not
    let nine: Vec<String> = (0..MAX_SYMBOLS - 1).map(|i| format!("S{i}")).collect();
    set_symbols(&d, "ada", &nine).unwrap();
    assert!(add_symbol(&d, "ada", "last").is_ok());
    assert_eq!(person(&d, "ada").symbols.len(), MAX_SYMBOLS);
    assert!(add_symbol(&d, "ada", "more").unwrap_err().contains("at most"));
    // one person's list is not another's
    assert!(!person(&d, "bob").symbols.contains(&"LAST".to_string()));
}
