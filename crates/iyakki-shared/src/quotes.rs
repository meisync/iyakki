//! Desktop widgets and the stock bar (Q-HARI-WIDGETS; based on 1fbd65979 of the original widgets): what the CORE keeps and decides.
//!
//! Two switches per person, both OFF by default: the widget board (clock, calendar, today; nothing leaves the computer) and the stock bar
//! (quotes of a watch list fetched from Finnhub). The stock bar sends the SYMBOLS of the watch list to finnhub.io, so it needs three things
//! before anything is fetched: the switch, the person's own yes on a consent card (given on the Settings page only; no chat tool gives it) and the
//! person's own Finnhub key in THEIR vault under [`KEY_NAME`] (typed in Settings; the repository and the home folder never hold a key).
//!
//! This module is pure: the clock, the vault read and the network are handed in ([`Clock`], [`KeyStore`], [`QuoteSource`]) so every rule
//! is tested over fakes. A failure is said in words and backs off ([`BACKOFF_SECS`], doubling to [`BACKOFF_MAX_SECS`]); one failed request
//! ends the round (no storm of retries). To remove the feature: delete this file, its tools and the Settings page.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// The vault entry of the person's key (their own vault; the assistant never types it).
pub const KEY_NAME: &str = "finnhub-key";
/// The only host the stock bar talks to.
pub const HOST: &str = "finnhub.io";
/// The file in the data folder (switches, watch list, consent date per person; never a key).
pub const FILE: &str = "desktop-widgets.json";
pub const MAX_SYMBOLS: usize = 10;
pub const MAX_PEOPLE: usize = 500;
/// The shortest time between two rounds of requests (a round is one request per symbol).
pub const MIN_REFRESH_SECS: u64 = 60;
/// After a failed round the next one waits this long, doubling each time up to the maximum.
pub const BACKOFF_SECS: u64 = 300;
pub const BACKOFF_MAX_SECS: u64 = 1800;
/// Said when there is no key (the exact words the owner asked for).
pub const NEEDS_KEY: &str = "Add your Finnhub key in Settings to see quotes";
pub const NEEDS_CONSENT: &str = "Say yes in Settings -> Desktop widgets to let the watch list's symbols go to Finnhub";
pub const VAULT_LOCKED: &str = "Unlock your vault to see quotes (your Finnhub key is in it)";
pub const DEFAULT_SYMBOLS: [&str; 5] = ["AAPL", "MSFT", "NVDA", "GOOGL", "AMZN"];

/// What the consent card says (what leaves, to whom, and the terms in short).
pub fn consent_card() -> String {
    "The stock bar asks Finnhub (finnhub.io, a service outside this computer) for the price of each symbol on your watch list. Only the symbols and your own Finnhub key are sent; nothing else about you or this computer. Finnhub's terms apply to your key: its plans are for personal use. Quotes can be late or wrong; they are not advice. You can take this yes back at any time.".into()
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Person {
    pub widgets: bool,
    pub stock_bar: bool,
    pub symbols: Vec<String>,
    /// The day the person said yes to the card (None: no yes).
    pub consent: Option<String>,
}

impl Default for Person {
    fn default() -> Person {
        Person { widgets: false, stock_bar: false, symbols: DEFAULT_SYMBOLS.iter().map(|s| s.to_string()).collect(), consent: None }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub people: BTreeMap<String, Person>,
}

/// A symbol as typed, cleaned: upper case; letters, digits and `. - :` only; 1 to 15 long.
pub fn clean_symbol(t: &str) -> Option<String> {
    let s: String = t.trim().to_uppercase().chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':')).collect();
    (!s.is_empty() && s.len() <= 15).then_some(s)
}

static FILE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn load(dir: &Path) -> Config {
    let _g = FILE_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    load_unlocked(dir)
}
fn load_unlocked(dir: &Path) -> Config {
    std::fs::read(dir.join(FILE)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// The person's settings (the default, all off, for someone who never chose).
pub fn person(dir: &Path, user: &str) -> Person {
    load(dir).people.get(user).cloned().unwrap_or_default()
}

/// Change one person's settings under the lock and save.
pub fn update(dir: &Path, user: &str, f: impl FnOnce(&mut Person) -> Result<(), String>) -> Result<Person, String> {
    if user.is_empty() {
        return Err("nobody is signed in".into());
    }
    let _g = FILE_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut c = load_unlocked(dir);
    if !c.people.contains_key(user) && c.people.len() >= MAX_PEOPLE {
        return Err("too many people have settings on this computer".into());
    }
    let mut p = c.people.get(user).cloned().unwrap_or_default();
    f(&mut p)?;
    p.symbols.truncate(MAX_SYMBOLS);
    c.people.insert(user.to_string(), p.clone());
    let tmp = dir.join(format!("{FILE}.tmp"));
    std::fs::write(&tmp, serde_json::to_vec_pretty(&c).map_err(|e| e.to_string())?).map_err(|e| format!("cannot save the widget settings: {e}"))?;
    std::fs::rename(&tmp, dir.join(FILE)).map_err(|e| format!("cannot save the widget settings: {e}"))?;
    Ok(p)
}

pub fn set_widgets(dir: &Path, user: &str, on: bool) -> Result<Person, String> {
    update(dir, user, |p| {
        p.widgets = on;
        Ok(())
    })
}

/// Turn the stock bar on or off. On is refused until the person has said yes on the card.
pub fn set_stock_bar(dir: &Path, user: &str, on: bool) -> Result<Person, String> {
    update(dir, user, |p| {
        if on && p.consent.is_none() {
            return Err(NEEDS_CONSENT.into());
        }
        p.stock_bar = on;
        Ok(())
    })
}

/// The person's yes (Settings page only). `date` is the day.
pub fn grant(dir: &Path, user: &str, date: &str) -> Result<(), String> {
    update(dir, user, |p| {
        p.consent = Some(date.to_string());
        Ok(())
    })
    .map(|_| ())
}

/// The yes is taken back; the stock bar goes off with it.
pub fn revoke(dir: &Path, user: &str) -> Result<(), String> {
    update(dir, user, |p| {
        p.consent = None;
        p.stock_bar = false;
        Ok(())
    })
    .map(|_| ())
}

/// Replace the watch list (cleaned, no repeats, at most [`MAX_SYMBOLS`]); the words of a refusal when one is unusable.
pub fn set_symbols(dir: &Path, user: &str, typed: &[String]) -> Result<Person, String> {
    let mut out: Vec<String> = Vec::new();
    for t in typed {
        let s = clean_symbol(t).ok_or_else(|| format!("`{t}` is not a stock symbol (letters and digits, up to 15)"))?;
        if !out.contains(&s) {
            out.push(s);
        }
    }
    if out.is_empty() || out.len() > MAX_SYMBOLS {
        return Err(format!("give between 1 and {MAX_SYMBOLS} symbols"));
    }
    update(dir, user, |p| {
        p.symbols = out;
        Ok(())
    })
}

// ---- the fetch side, over fakes in the tests ----

pub trait Clock {
    fn now(&self) -> u64;
}

/// What the person's vault says about the key. The value is returned to the fetch only; nothing here prints it.
pub enum KeyRead {
    Key(zeroize::Zeroizing<String>),
    Missing,
    Locked,
}
pub trait KeyStore {
    fn read(&self, user: &str) -> KeyRead;
}

#[derive(Clone, Debug, PartialEq)]
pub struct Quote {
    pub price: f64,
    pub change: f64,
    pub pct: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum FetchError {
    RateLimited,
    Rejected(u16),
    Network(String),
    Unreadable,
}

impl FetchError {
    /// The sentence for the person; never the low-level text and never the key.
    pub fn words(&self) -> String {
        match self {
            FetchError::RateLimited => "Finnhub says too many requests; waiting a few minutes before asking again".into(),
            FetchError::Rejected(401) | FetchError::Rejected(403) => "Finnhub did not accept the key; check it in Settings -> Desktop widgets".into(),
            FetchError::Rejected(c) => format!("Finnhub answered {c}; waiting before asking again"),
            FetchError::Network(_) => "Cannot reach Finnhub right now; waiting before asking again".into(),
            FetchError::Unreadable => "Finnhub sent something unreadable; waiting before asking again".into(),
        }
    }
}

/// One request for one symbol. The real source puts the key in a header, never in a logged address.
pub trait QuoteSource {
    /// `Ok(None)`: Finnhub does not know the symbol (the row shows a dash; the round goes on).
    fn quote(&self, key: &str, symbol: &str) -> Result<Option<Quote>, FetchError>;
}

/// `None` for a symbol Finnhub does not know (it answers all zeros).
pub fn parse_quote(body: &[u8]) -> Result<Option<Quote>, FetchError> {
    let v: serde_json::Value = serde_json::from_slice(body).map_err(|_| FetchError::Unreadable)?;
    if !v.is_object() {
        return Err(FetchError::Unreadable);
    }
    let f = |k: &str| v[k].as_f64().unwrap_or(0.0);
    if f("c") == 0.0 && f("pc") == 0.0 {
        return Ok(None);
    }
    Ok(Some(Quote { price: f("c"), change: f("d"), pct: f("dp") }))
}

#[derive(Clone, Debug, PartialEq)]
pub enum BarState {
    Off,
    NeedsConsent,
    NeedsKey,
    VaultLocked,
    Waiting,
    Live,
    Error(String),
}

/// What the shell draws: a state, its sentence, and the rows.
#[derive(Clone, Debug, PartialEq)]
pub struct StockBarView {
    pub state: BarState,
    pub line: String,
    pub rows: Vec<(String, Option<Quote>)>,
    pub updated: Option<u64>,
}

/// The remembered rounds of one person.
#[derive(Default, Clone, Debug)]
pub struct Market {
    quotes: BTreeMap<String, Quote>,
    updated: Option<u64>,
    last_try: Option<u64>,
    fails: u32,
    error: Option<String>,
}

impl Market {
    /// The words and the rows now (no request).
    pub fn view(&self, p: &Person, keys: &dyn KeyStore, user: &str) -> StockBarView {
        let rows = |m: &Market| p.symbols.iter().map(|s| (s.clone(), m.quotes.get(s).cloned())).collect::<Vec<_>>();
        let say = |state: BarState, line: &str| StockBarView { state, line: line.into(), rows: Vec::new(), updated: None };
        if !p.stock_bar {
            return say(BarState::Off, "");
        }
        if p.consent.is_none() {
            return say(BarState::NeedsConsent, NEEDS_CONSENT);
        }
        match keys.read(user) {
            KeyRead::Missing => return say(BarState::NeedsKey, NEEDS_KEY),
            KeyRead::Locked => return say(BarState::VaultLocked, VAULT_LOCKED),
            KeyRead::Key(_) => {}
        }
        if let Some(e) = &self.error {
            return StockBarView { state: BarState::Error(e.clone()), line: e.clone(), rows: rows(self), updated: self.updated };
        }
        if self.quotes.is_empty() {
            return StockBarView { state: BarState::Waiting, line: "Getting prices".into(), rows: rows(self), updated: None };
        }
        StockBarView { state: BarState::Live, line: "Finnhub".into(), rows: rows(self), updated: self.updated }
    }

    /// Seconds until a round may start (0: now).
    pub fn wait(&self, now: u64) -> u64 {
        let gap = if self.fails == 0 { MIN_REFRESH_SECS } else { (BACKOFF_SECS << (self.fails - 1).min(8)).min(BACKOFF_MAX_SECS) };
        match self.last_try {
            None => 0,
            Some(t) => (t + gap).saturating_sub(now),
        }
    }

    /// One round if everything is in place and it is due. Returns whether requests were made. Stops at the first failed request.
    pub fn refresh(&mut self, p: &Person, user: &str, keys: &dyn KeyStore, src: &dyn QuoteSource, clock: &dyn Clock) -> bool {
        if !p.stock_bar || p.consent.is_none() || p.symbols.is_empty() {
            return false;
        }
        let key = match keys.read(user) {
            KeyRead::Key(k) => k,
            _ => return false,
        };
        let now = clock.now();
        if self.wait(now) > 0 {
            return false;
        }
        self.last_try = Some(now);
        let mut got = BTreeMap::new();
        for s in &p.symbols {
            match src.quote(&key, s) {
                Ok(Some(q)) => {
                    got.insert(s.clone(), q);
                }
                Ok(None) => {}
                Err(e) => {
                    self.fails += 1;
                    self.error = Some(e.words());
                    self.quotes.extend(got);
                    return true;
                }
            }
        }
        self.quotes = got;
        self.updated = Some(now);
        self.fails = 0;
        self.error = None;
        true
    }
}

#[cfg(test)]
#[path = "quotes_tests.rs"]
mod tests;
