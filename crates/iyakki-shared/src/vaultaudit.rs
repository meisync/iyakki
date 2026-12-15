//! Vault tokens, part (e) of `docs/development/VAULT-TOKENS-PLAN.md` (F-VAULT-16): one audit line per substitution and the 'where was this secret used'
//! list. WHAT: [`UseLine`] (time, person, entry, host only, tool, chat or flow, result; never a value, a path or a query), its audit text, the Vault
//! page line, and [`UseLog`] with the last-100 list, per-chat and per-day counts and the burst flag (more than 30 uses of one entry in a minute).
//! WHY here: the agent's `http_request`, flows and the browser all record through this one type. The tamper-evident account log receives
//! [`UseLine::audit_detail`]; the in-memory [`UseLog`] backs the page and the `vault_uses` chat tool until the log is read back by entry.
//! HOW TO REMOVE: delete this file, `vaultaudit_tests.rs` and the `pub mod` line.

use std::sync::Mutex;

const KEEP: usize = 5000;
const BURST: usize = 30;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Chat(String),
    Flow(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UseResult {
    Status(u16),
    Failed,
    UnboundHost,
    Locked,
    FromPage,
    NotAllowed,
    /// A browser form field was filled with it.
    Typed,
}

impl UseResult {
    /// The result from its text (the saved record).
    pub fn from_text(t: &str) -> Option<UseResult> {
        Some(match t {
            "failed" => UseResult::Failed,
            "refused: unbound host" => UseResult::UnboundHost,
            "refused: vault locked" => UseResult::Locked,
            "refused: token from a page" => UseResult::FromPage,
            "refused: account may not reach this host" => UseResult::NotAllowed,
            "typed" => UseResult::Typed,
            n => UseResult::Status(n.parse().ok()?),
        })
    }

    pub fn text(&self) -> String {
        match self {
            UseResult::Status(s) => s.to_string(),
            UseResult::Failed => "failed".into(),
            UseResult::UnboundHost => "refused: unbound host".into(),
            UseResult::Locked => "refused: vault locked".into(),
            UseResult::FromPage => "refused: token from a page".into(),
            UseResult::NotAllowed => "refused: account may not reach this host".into(),
            UseResult::Typed => "typed".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UseLine {
    pub ts: i64,
    pub user: String,
    pub entry: String,
    /// The host only.
    pub host: String,
    pub tool: String,
    pub source: Source,
    pub result: UseResult,
}

impl UseLine {
    /// Build a line from the request address: only the host is kept (`?` when the address has no readable host).
    pub fn new(ts: i64, user: &str, entry: &str, url: &str, tool: &str, source: Source, result: UseResult) -> UseLine {
        let host = match crate::vaultbind::parse_target(url).map(|t| t.host) {
            Ok(crate::vaultbind::Host::Name(n)) => n,
            Ok(crate::vaultbind::Host::Ip(ip)) => ip.to_string(),
            Err(_) => "?".to_string(),
        };
        UseLine { ts, user: user.into(), entry: entry.into(), host, tool: tool.into(), source, result }
    }

    fn who(&self) -> String {
        match &self.source {
            Source::Chat(c) => format!("chat={c}"),
            Source::Flow(f) => format!("flow={f}"),
        }
    }

    /// The detail text for the account audit log.
    pub fn audit_detail(&self) -> String {
        format!("entry={} host={} tool={} {} result={}", self.entry, self.host, self.tool, self.who(), self.result.text())
    }

    /// One text record (tab separated, no line break) for the saved list; no value, path or query is in it.
    pub fn to_record(&self) -> String {
        let c = |s: &str| s.chars().map(|c| if c.is_control() { '_' } else { c }).collect::<String>();
        let who = match &self.source {
            Source::Chat(id) => format!("chat:{}", c(id)),
            Source::Flow(id) => format!("flow:{}", c(id)),
        };
        format!("{}\t{}\t{}\t{}\t{}\t{who}\t{}", self.ts, c(&self.user), c(&self.entry), c(&self.host), c(&self.tool), self.result.text())
    }

    /// Read a record back; `None` for anything that is not one.
    pub fn from_record(r: &str) -> Option<UseLine> {
        let f: Vec<&str> = r.split('\t').collect();
        if f.len() != 7 {
            return None;
        }
        let source = match f[5].split_once(':')? {
            ("chat", id) => Source::Chat(id.to_string()),
            ("flow", id) => Source::Flow(id.to_string()),
            _ => return None,
        };
        Some(UseLine { ts: f[0].parse().ok()?, user: f[1].into(), entry: f[2].into(), host: f[3].into(), tool: f[4].into(), source, result: UseResult::from_text(f[6])? })
    }

    /// One line of the Vault page's 'Where this secret was used' list.
    pub fn page_line(&self) -> String {
        let who = match &self.source {
            Source::Chat(c) => format!("chat {c}"),
            Source::Flow(f) => format!("flow {f}"),
        };
        format!("{}, {}, {}, {}", self.host, self.tool, who, self.result.text())
    }
}

#[derive(Default)]
pub struct UseLog {
    pub lines: Mutex<Vec<UseLine>>,
}

impl UseLog {
    /// Keep a line. Returns true when this use is the one that pushes the entry over 30 uses inside one minute (the caller raises one notification).
    pub fn record(&self, l: UseLine) -> bool {
        let mut v = self.lines.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let ts = l.ts;
        let (user, entry) = (l.user.clone(), l.entry.clone());
        v.push(l);
        if v.len() > KEEP {
            let cut = v.len() - KEEP;
            v.drain(..cut);
        }
        v.iter().filter(|x| x.user == user && x.entry == entry && x.ts > ts - 60 && x.ts <= ts).count() == BURST + 1
    }

    /// The last `limit` uses of one entry by one person, newest first.
    pub fn uses(&self, user: &str, entry: &str, limit: usize) -> Vec<UseLine> {
        let v = self.lines.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut out: Vec<UseLine> = v.iter().rev().filter(|l| l.user == user && l.entry == entry).take(limit).cloned().collect();
        out.sort_by_key(|l| std::cmp::Reverse(l.ts));
        out
    }

    pub fn count_in_chat(&self, user: &str, entry: &str, chat: &str) -> usize {
        let v = self.lines.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        v.iter().filter(|l| l.user == user && l.entry == entry && l.source == Source::Chat(chat.to_string())).count()
    }

    pub fn count_on_day(&self, user: &str, entry: &str, day_start: i64) -> usize {
        let v = self.lines.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        v.iter().filter(|l| l.user == user && l.entry == entry && l.ts >= day_start && l.ts < day_start + 86_400).count()
    }
}

#[cfg(test)]
#[path = "vaultaudit_tests.rs"]
mod tests;
