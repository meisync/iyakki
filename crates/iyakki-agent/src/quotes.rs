//! The core's side of the stock bar (Q-HARI-WIDGETS): the real Finnhub source over the web tools, the person's key read from THEIR vault, one
//! market per person that refreshes in the background, and the view the UI program asks for. The rules (consent, rate limit, back-off, words)
//! are `iyakki_shared::quotes`; this file only connects them. The key travels in a request header, never in an address, and is never logged.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use iyakki_shared::quotes::{self as q, BarState, FetchError, KeyRead, Market, Quote, QuoteSource, StockBarView};
use iyakki_shared::vault::VaultError;

use crate::services::Services;
use crate::webtools::WebClient;

/// Finnhub, asked with the person's key through the web tools (host policy: `finnhub.io` and nothing else).
pub struct FinnhubSource {
    pub web: Arc<WebClient>,
}

fn only_finnhub() -> iyakki_sec::policy::Policy {
    let mut p = iyakki_sec::policy::Policy::resolve(iyakki_sec::policy::Role::Guest, &Default::default());
    p.net_hosts = vec![q::HOST.to_string()];
    p
}

impl QuoteSource for FinnhubSource {
    fn quote(&self, key: &str, symbol: &str) -> Result<Option<Quote>, FetchError> {
        let enc = symbol.replace('^', "%5E").replace(':', "%3A");
        let url = format!("https://{}/api/v1/quote?symbol={enc}", q::HOST);
        let (status, body) = self.web.get_with_header(&only_finnhub(), &url, "X-Finnhub-Token", key).map_err(|e| FetchError::Network(e))?;
        match status {
            429 => Err(FetchError::RateLimited),
            200..=299 => q::parse_quote(&body),
            c => Err(FetchError::Rejected(c)),
        }
    }
}

/// The person's key from their vault: missing, locked, or the key.
pub struct VaultKeys(pub Arc<Services>);

impl q::KeyStore for VaultKeys {
    fn read(&self, user: &str) -> KeyRead {
        match self.0.user_get(user, q::KEY_NAME) {
            Ok(k) if !k.trim().is_empty() => KeyRead::Key(k),
            Ok(_) | Err(VaultError::NotFound(_)) => KeyRead::Missing,
            Err(_) => KeyRead::Locked,
        }
    }
}

pub struct SystemClock;
impl q::Clock for SystemClock {
    fn now(&self) -> u64 {
        crate::clock::now_unix().max(0) as u64
    }
}

struct Slot {
    market: Market,
    busy: bool,
}

fn slots() -> &'static Mutex<HashMap<String, Slot>> {
    static S: std::sync::OnceLock<Mutex<HashMap<String, Slot>>> = std::sync::OnceLock::new();
    S.get_or_init(Default::default)
}

fn web() -> Arc<WebClient> {
    static W: std::sync::OnceLock<Arc<WebClient>> = std::sync::OnceLock::new();
    W.get_or_init(|| Arc::new(WebClient::new())).clone()
}

/// What the stock bar shows now, and a background round when one is due (never on the caller's thread: the answer is the last one kept).
/// Nothing is asked of the network unless the switch, the person's yes and the key are all in place (`Market::refresh`).
pub fn view(svc: &Arc<Services>, user: &str) -> StockBarView {
    let p = q::person(svc.dir(), user);
    let keys = VaultKeys(svc.clone());
    let start = {
        let mut g = slots().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let s = g.entry(user.to_string()).or_insert_with(|| Slot { market: Market::default(), busy: false });
        let due = p.stock_bar && p.consent.is_some() && !s.busy && s.market.wait(q::Clock::now(&SystemClock)) == 0;
        if due {
            s.busy = true;
        }
        due
    };
    if start {
        let (svc, user, p) = (svc.clone(), user.to_string(), p.clone());
        std::thread::spawn(move || {
            let mut m = {
                let g = slots().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                g.get(&user).map(|s| s.market.clone()).unwrap_or_default()
            };
            m.refresh(&p, &user, &VaultKeys(svc), &FinnhubSource { web: web() }, &SystemClock);
            let mut g = slots().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(s) = g.get_mut(&user) {
                s.market = m;
                s.busy = false;
            }
        });
    }
    let g = slots().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    g.get(user).map(|s| s.market.view(&p, &keys, user)).unwrap_or_else(|| Market::default().view(&p, &keys, user))
}

/// The view as the UI program receives it (one JSON text; the types stay in the core).
pub fn view_json(svc: &Arc<Services>, user: &str) -> String {
    wire(&view(svc, user))
}

pub fn wire(v: &StockBarView) -> String {
    let state = match &v.state {
        BarState::Off => "off",
        BarState::NeedsConsent => "needs_consent",
        BarState::NeedsKey => "needs_key",
        BarState::VaultLocked => "vault_locked",
        BarState::Waiting => "waiting",
        BarState::Live => "live",
        BarState::Error(_) => "error",
    };
    let rows: Vec<serde_json::Value> = v.rows.iter().map(|(s, qu)| serde_json::json!({"symbol": s, "price": qu.as_ref().map(|x| x.price), "change": qu.as_ref().map(|x| x.change), "pct": qu.as_ref().map(|x| x.pct)})).collect();
    serde_json::json!({"state": state, "line": v.line, "rows": rows, "updated": v.updated}).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_web::fetch::{Fetch, Request, Response};
    use std::sync::Mutex;

    /// A scripted transport: records every request (address and header NAMES) and answers a fixed status and body.
    struct Script {
        status: u16,
        body: &'static str,
        seen: Mutex<Vec<(String, Vec<String>, String)>>,
    }
    impl Fetch for Script {
        fn get(&self, url: &iyakki_web::Url) -> Result<Response, String> {
            self.send(&Request::get(url))
        }
        fn send(&self, req: &Request) -> Result<Response, String> {
            self.seen.lock().unwrap().push((req.url.to_string(), req.extra.0.iter().map(|(n, _)| n.clone()).collect(), req.extra.0.iter().map(|(_, v)| v.clone()).collect::<Vec<_>>().join(",")));
            Ok(Response { status: self.status, location: None, content_type: "application/json".into(), set_cookies: vec![], body: self.body.as_bytes().to_vec(), ..Default::default() })
        }
    }

    fn source(status: u16, body: &'static str) -> (FinnhubSource, Arc<Script>) {
        let s = Arc::new(Script { status, body, seen: Mutex::new(vec![]) });
        let w = WebClient::new();
        w.set_fetch(s.clone());
        w.set_resolver(Arc::new(|_| vec!["104.18.0.1".parse().unwrap()]));
        (FinnhubSource { web: Arc::new(w) }, s)
    }

    #[test]
    fn the_key_goes_in_a_header_never_in_the_address() {
        let (src, s) = source(200, r#"{"c":10.5,"d":0.5,"dp":5.0,"pc":10.0}"#);
        let got = src.quote("test-key-123", "AAPL").unwrap().unwrap();
        assert_eq!(got.price, 10.5);
        let seen = s.seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert!(seen[0].0.starts_with("https://finnhub.io/api/v1/quote?symbol=AAPL"), "{}", seen[0].0);
        assert!(!seen[0].0.contains("test-key-123") && !seen[0].0.contains("token"), "the address holds no key: {}", seen[0].0);
        assert_eq!(seen[0].1, vec!["X-Finnhub-Token".to_string()]);
        assert_eq!(seen[0].2, "test-key-123");
    }

    #[test]
    fn statuses_become_words_and_an_unknown_symbol_is_a_dash() {
        assert_eq!(source(429, "{}").0.quote("k", "A").unwrap_err(), FetchError::RateLimited);
        assert_eq!(source(401, "{}").0.quote("k", "A").unwrap_err(), FetchError::Rejected(401));
        assert_eq!(source(200, "nope").0.quote("k", "A").unwrap_err(), FetchError::Unreadable);
        assert_eq!(source(200, r#"{"c":0,"pc":0}"#).0.quote("k", "ZZZZ").unwrap(), None);
    }

    #[test]
    fn only_finnhub_is_reachable_by_this_source() {
        let (src, s) = source(200, "{}");
        let w = &src.web;
        let r = w.get_with_header(&only_finnhub(), "https://example.org/x", "X-A", "b");
        assert!(r.is_err(), "another host is refused by the policy");
        assert!(s.seen.lock().unwrap().is_empty(), "no request left for another host");
    }

    #[test]
    fn the_wire_text_names_the_state_and_carries_no_key() {
        let v = StockBarView { state: BarState::NeedsKey, line: q::NEEDS_KEY.into(), rows: vec![], updated: None };
        let t = wire(&v);
        assert!(t.contains("needs_key") && t.contains("Add your Finnhub key in Settings to see quotes"), "{t}");
        let v = StockBarView { state: BarState::Live, line: "Finnhub".into(), rows: vec![("AAPL".into(), Some(Quote { price: 1.0, change: 0.1, pct: 10.0 })), ("ZZ".into(), None)], updated: Some(5) };
        let j: serde_json::Value = serde_json::from_str(&wire(&v)).unwrap();
        assert_eq!(j["rows"][0]["symbol"], "AAPL");
        assert!(j["rows"][1]["price"].is_null());
    }
}
