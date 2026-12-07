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
    Person { widgets: true, stock_bar: true, symbols: vec!["AAA".into(), "BBB".into()], consent: Some("2026-12-03".into()) }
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
