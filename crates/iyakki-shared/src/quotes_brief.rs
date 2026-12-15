//! The morning brief of the stock widget (D-STOCK-BRIEF-1): once a day at the time the person sets (OFF by default), or on demand, one summary of
//! the watched symbols: their top 3 headlines, the ANALYSTS' view from Finnhub (the strongBuy/buy/hold/sell/strongSell counts of the latest month,
//! shown as a majority word with its source and date) and the analysts' mean price target when the person's key may read it. The buy or sell word is
//! the analysts' consensus, quoted; the core never makes a prediction of its own and never says what to do. One fixed line says "Not advice".
//!
//! Same rules as the quotes: the stock bar's switch, the person's yes and their key in their vault come first (nothing is asked without all three,
//! also on demand); one brief a minute at most; a failure is said in words and no brief is kept. Pure: the clock, the vault and the sources are
//! handed in. To remove the feature: delete this file, its tests, the fields of `Person`, the tools and the card.

use std::collections::BTreeMap;
use std::path::Path;

use crate::quotes::{self as q, Clock, FetchError, Headline, KeyRead, KeyStore, NewsSource, Person};

/// The shortest time between two briefs.
pub const MIN_GAP_SECS: u64 = 60;
pub const BRIEF_NEEDS_BAR: &str = "Switch the stock bar on first (it needs your yes and your Finnhub key); the brief comes from the same service";
/// The one fixed line.
pub const NOT_ADVICE: &str = "Not advice";

/// The analysts' counts of one month (Finnhub `stock/recommendation`).
#[derive(Clone, Debug, PartialEq)]
pub struct Trend {
    pub strong_buy: u32,
    pub buy: u32,
    pub hold: u32,
    pub sell: u32,
    pub strong_sell: u32,
    /// The month the counts are for, as Finnhub gives it (`2026-12-01`).
    pub period: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Word {
    Buy,
    Hold,
    Sell,
    /// No majority (a tie at the top).
    Mixed,
}

impl Word {
    pub fn name(self) -> &'static str {
        match self {
            Word::Buy => "Buy",
            Word::Hold => "Hold",
            Word::Sell => "Sell",
            Word::Mixed => "Mixed",
        }
    }
}

/// The majority of the analysts: the word, how many of them hold it and how many there are. `None` with no analysts at all. A tie at the top is Mixed.
pub fn consensus(t: &Trend) -> Option<(Word, u32, u32)> {
    let (b, h, s) = (t.strong_buy + t.buy, t.hold, t.sell + t.strong_sell);
    let total = b + h + s;
    if total == 0 {
        return None;
    }
    let top = b.max(h).max(s);
    let n = [b, h, s].iter().filter(|x| **x == top).count();
    if n > 1 {
        return Some((Word::Mixed, top, total));
    }
    Some(if b == top { (Word::Buy, b, total) } else if h == top { (Word::Hold, h, total) } else { (Word::Sell, s, total) })
}

/// `Analysts: Buy · 14 of 20`; a tie lists the three counts.
pub fn analysts_line(t: &Trend) -> Option<String> {
    let (w, n, total) = consensus(t)?;
    Some(match w {
        Word::Mixed => format!("Analysts: Mixed \u{b7} {} buy, {} hold, {} sell of {total}", t.strong_buy + t.buy, t.hold, t.sell + t.strong_sell),
        _ => format!("Analysts: {} \u{b7} {n} of {total}", w.name()),
    })
}

/// The answer of `stock/recommendation`: the latest month. `None` when there is no month.
pub fn parse_trends(body: &[u8]) -> Result<Option<Trend>, FetchError> {
    let v: serde_json::Value = serde_json::from_slice(body).map_err(|_| FetchError::Unreadable)?;
    let a = v.as_array().ok_or(FetchError::Unreadable)?;
    let n = |x: &serde_json::Value, k: &str| x[k].as_u64().unwrap_or(0).min(10_000) as u32;
    Ok(a.iter().filter_map(|m| Some((m["period"].as_str()?.to_string(), m))).max_by(|x, y| x.0.cmp(&y.0)).map(|(period, m)| Trend { strong_buy: n(m, "strongBuy"), buy: n(m, "buy"), hold: n(m, "hold"), sell: n(m, "sell"), strong_sell: n(m, "strongSell"), period }))
}

/// The answer of `stock/price-target`: the mean target, or `None` (the key may not read it, the symbol has none, or the answer is unreadable: left out, never an error).
pub fn parse_target(body: &[u8]) -> Option<f64> {
    let v: serde_json::Value = serde_json::from_slice(body).ok()?;
    v["targetMean"].as_f64().filter(|t| *t > 0.0 && t.is_finite())
}

/// One request per symbol for the analysts' counts and the target.
pub trait AnalystSource {
    fn trends(&self, key: &str, symbol: &str) -> Result<Option<Trend>, FetchError>;
    /// `None` when the key may not read it or there is none: no error, no words.
    fn target(&self, key: &str, symbol: &str) -> Option<f64>;
}

#[derive(Clone, Debug, PartialEq)]
pub struct BriefItem {
    pub symbol: String,
    pub headlines: Vec<Headline>,
    pub analysts: Option<String>,
    pub period: Option<String>,
    pub target: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Brief {
    /// The local day it was made for.
    pub day: String,
    pub made_at: u64,
    pub items: Vec<BriefItem>,
}

impl Brief {
    /// The brief as plain text (the inbox body and the chat tool): per symbol the analysts' view with its source and month, the target when there is one, up
    /// to 3 headlines; then the one fixed line.
    pub fn text(&self) -> String {
        let mut out = format!("Stock brief for {}", self.day);
        for i in &self.items {
            out.push_str(&format!("\n{}", i.symbol));
            if let Some(a) = &i.analysts {
                out.push_str(&format!(" \u{b7} {a} (Finnhub, {})", i.period.as_deref().unwrap_or("latest month")));
            }
            if let Some(t) = i.target {
                out.push_str(&format!(" \u{b7} mean target {t:.2}"));
            }
            for h in &i.headlines {
                out.push_str(&format!("\n  - {} ({}) {}", h.headline, h.source, h.url));
            }
        }
        out.push_str(&format!("\n{NOT_ADVICE}"));
        out
    }
}

/// `HH:MM` to minutes after midnight.
pub fn parse_time(t: &str) -> Result<u32, String> {
    let bad = || format!("`{}` is not a time: write it like 07:30", t.trim());
    let (h, m) = t.trim().split_once(':').ok_or_else(bad)?;
    let (h, m): (u32, u32) = (h.parse().map_err(|_| bad())?, m.parse().map_err(|_| bad())?);
    if h > 23 || m > 59 || h.to_string().len() > 2 || m.to_string().len() > 2 {
        return Err(bad());
    }
    Ok(h * 60 + m)
}

pub fn time_text(mins: u32) -> String {
    format!("{:02}:{:02}", mins / 60 % 24, mins % 60)
}

/// Turn the scheduled brief on or off. On is refused unless the stock bar is on (which needs the yes).
pub fn set_brief(dir: &Path, user: &str, on: bool) -> Result<Person, String> {
    q::update(dir, user, |p| {
        if on && (!p.stock_bar || p.consent.is_none()) {
            return Err(BRIEF_NEEDS_BAR.into());
        }
        p.brief = on;
        if !on {
            p.brief_aloud = false;
        }
        Ok(())
    })
}

pub fn set_brief_time(dir: &Path, user: &str, text: &str) -> Result<Person, String> {
    let m = parse_time(text)?;
    q::update(dir, user, |p| {
        p.brief_at = m;
        Ok(())
    })
}

/// Read the brief aloud (needs the scheduled brief on).
pub fn set_brief_aloud(dir: &Path, user: &str, on: bool) -> Result<Person, String> {
    q::update(dir, user, |p| {
        p.brief_aloud = on;
        Ok(())
    })
}

/// Remember the brief of `day` was made (once a day).
pub fn mark_made(dir: &Path, user: &str, day: &str) -> Result<Person, String> {
    q::update(dir, user, |p| {
        p.brief_day = Some(day.to_string());
        Ok(())
    })
}

/// The latest brief and the time of the last try.
#[derive(Default, Clone, Debug)]
pub struct BriefBook {
    latest: Option<Brief>,
    last_try: Option<u64>,
}

impl BriefBook {
    pub fn latest(&self) -> Option<&Brief> {
        self.latest.as_ref()
    }

    /// Whether the scheduled brief is due: the switch is on with the bar, it was not made today, and the person's time has come (a machine that was off
    /// at that time makes it when it next runs, once).
    pub fn due(&self, p: &Person, today: &str, minute: u32) -> bool {
        p.brief && p.stock_bar && p.consent.is_some() && p.brief_day.as_deref() != Some(today) && minute >= p.brief_at
    }

    /// Make a brief now (on demand or because it is due). Needs the stock bar's switch, yes and key; one a minute. Uses the headlines already held, and asks for
    /// the news only of a symbol with none. A failure is returned in words and nothing is kept.
    #[allow(clippy::too_many_arguments)]
    pub fn make(&mut self, p: &Person, user: &str, keys: &dyn KeyStore, news: &dyn NewsSource, an: &dyn AnalystSource, clock: &dyn Clock, today: &str, held: &BTreeMap<String, Vec<Headline>>) -> Result<Brief, String> {
        if !p.stock_bar || p.consent.is_none() {
            return Err(format!("The brief needs the stock bar on first: {}", q::NEEDS_CONSENT));
        }
        let key = match keys.read(user) {
            KeyRead::Key(k) => k,
            KeyRead::Missing => return Err(q::NEEDS_KEY.into()),
            KeyRead::Locked => return Err(q::VAULT_LOCKED.into()),
        };
        let now = clock.now();
        if self.last_try.is_some_and(|t| now < t + MIN_GAP_SECS) {
            return Err("A brief is made once a minute at most: try again shortly".into());
        }
        self.last_try = Some(now);
        let mut items = Vec::new();
        for s in &p.symbols {
            let mut headlines = match held.get(s) {
                Some(h) if !h.is_empty() => h.clone(),
                _ => news.news(&key, s, now).map_err(|e| e.words())?,
            };
            headlines.sort_by(|a, b| b.time.cmp(&a.time));
            headlines.truncate(q::NEWS_PER_SYMBOL);
            let trend = an.trends(&key, s).map_err(|e| e.words())?;
            let target = if trend.is_some() { an.target(&key, s) } else { None };
            items.push(BriefItem { symbol: s.clone(), headlines, analysts: trend.as_ref().and_then(analysts_line), period: trend.map(|t| t.period), target });
        }
        let b = Brief { day: today.to_string(), made_at: now, items };
        self.latest = Some(b.clone());
        Ok(b)
    }
}

#[cfg(test)]
#[path = "quotes_brief_tests.rs"]
mod tests;
