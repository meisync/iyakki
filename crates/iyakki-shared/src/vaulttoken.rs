//! Vault tokens, part (a) of `docs/development/VAULT-TOKENS-PLAN.md` (F-VAULT-12): the model writes `{{vault:NAME}}` where a secret goes and the
//! core, never the model, puts the value in. WHAT: the exact-text token [`parse`]r, the [`substitute`]r (value encoded for the place it lands),
//! the result [`scrub`]ber (plain, percent-encoded, base64 at every alignment, JSON-escaped, HTML-escaped, hex), the [`defuse`]r of tokens that
//! came from outside and the [`Untrusted`] log that refuses a call copying such a token. All of it works over the [`TokenVault`] trait, so it is
//! tested over [`FakeVault`] and no test touches a real secret.
//! WHY here: one shared kernel-access module, no per-tile copies. The binding of an entry to hosts is `vaultbind`, the audit line is `vaultaudit`.
//! HOW TO REMOVE: delete this file, `vaulttoken_tests.rs` and the `pub mod` line; callers fall back to sending the text as written.

use std::collections::HashSet;
use zeroize::Zeroizing;

pub const MAX_TOKENS: usize = 8;
pub const MAX_VALUE: usize = 8 * 1024;
const OPEN: &str = "{{vault:";

/// One token found in a text: the entry name, whether the `|b64` filter is on, and where it sits (byte range of the whole `{{...}}`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub name: String,
    pub b64: bool,
    pub start: usize,
    pub end: usize,
}

/// Every token in `text`. Only the exact forms `{{vault:NAME}}` and `{{vault:NAME|b64}}` count (NAME is a valid vault entry name); anything else is plain text.
pub fn parse(text: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(i) = text[from..].find(OPEN) {
        let start = from + i;
        let inner_start = start + OPEN.len();
        let window_end = (inner_start + 170).min(text.len());
        let window = text.get(inner_start..window_end).unwrap_or("");
        if let Some(close) = window.find("}}") {
            let inner = &window[..close];
            let (name, b64) = match inner.strip_suffix("|b64") {
                Some(n) => (n, true),
                None => (inner, false),
            };
            if crate::vault::valid_entry_name(name) {
                let end = inner_start + close + 2;
                out.push(Token { name: name.to_string(), b64, start, end });
                from = end;
                continue;
            }
        }
        from = start + 1;
    }
    out
}

/// The distinct entry names used across the texts of one call; more than [`MAX_TOKENS`] is refused.
pub fn check_count(texts: &[&str]) -> Result<Vec<String>, TokenError> {
    let mut names: Vec<String> = Vec::new();
    for t in texts {
        for tok in parse(t) {
            if !names.contains(&tok.name) {
                names.push(tok.name);
            }
        }
    }
    if names.len() > MAX_TOKENS {
        return Err(TokenError::TooManyTokens);
    }
    Ok(names)
}

/// Where a value lands decides how it is encoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// A header value: raw, a control character is refused (closes header injection).
    Header,
    /// The URL query: percent-encoded.
    Query,
    /// The URL path: percent-encoded.
    Path,
    BodyJson,
    BodyForm,
    BodyRaw,
}

/// The body place for a request's `Content-Type`.
pub fn body_place(content_type: Option<&str>) -> Place {
    let ct = content_type.unwrap_or("").to_ascii_lowercase();
    let main = ct.split(';').next().unwrap_or("").trim();
    if main == "application/json" || main.ends_with("+json") {
        Place::BodyJson
    } else if main == "application/x-www-form-urlencoded" {
        Place::BodyForm
    } else {
        Place::BodyRaw
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TokenError {
    Locked,
    Unknown(String),
    BadValue(String),
    ValueTooLong(String),
    TooManyTokens,
    FromUntrusted(String),
}

impl std::fmt::Display for TokenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TokenError::Locked => write!(f, "The vault is locked. Unlock it at the screen, then ask me again."),
            TokenError::Unknown(n) => write!(f, "There is no vault entry named `{n}` that can be used as a token."),
            TokenError::BadValue(n) => write!(f, "The secret `{n}` holds a character that is not allowed in this place (a line break or control character in a header), so nothing was sent."),
            TokenError::ValueTooLong(n) => write!(f, "The secret `{n}` is longer than {MAX_VALUE} bytes, so it cannot be used as a token."),
            TokenError::TooManyTokens => write!(f, "A call may use at most {MAX_TOKENS} different secret tokens."),
            TokenError::FromUntrusted(t) => write!(f, "The secret token {t} came from a web page or tool result, not from you, so it was not used and nothing was sent."),
        }
    }
}

impl std::error::Error for TokenError {}

/// What the substituter needs from a vault. The real one sits in the agent and reads through `Secrets::resolve`.
pub trait TokenVault {
    /// The entry names that may be used as tokens.
    fn names(&self) -> Vec<String>;
    /// The hosts the entry is bound to, in plain text (never a value).
    fn bound_hosts(&self, name: &str) -> Vec<String>;
    /// The value, or `Locked` / `Unknown`.
    fn value(&self, name: &str) -> Result<Zeroizing<String>, TokenError>;
}

/// A vault for tests: name, value, bound hosts.
#[derive(Default)]
pub struct FakeVault {
    pub entries: Vec<(String, String, Vec<String>)>,
    pub locked: bool,
}

impl FakeVault {
    pub fn with(mut self, name: &str, value: &str, hosts: &[&str]) -> FakeVault {
        self.entries.push((name.into(), value.into(), hosts.iter().map(|h| h.to_string()).collect()));
        self
    }
}

impl TokenVault for FakeVault {
    fn names(&self) -> Vec<String> {
        self.entries.iter().map(|e| e.0.clone()).collect()
    }
    fn bound_hosts(&self, name: &str) -> Vec<String> {
        self.entries.iter().find(|e| e.0 == name).map(|e| e.2.clone()).unwrap_or_default()
    }
    fn value(&self, name: &str) -> Result<Zeroizing<String>, TokenError> {
        if self.locked {
            return Err(TokenError::Locked);
        }
        self.entries.iter().find(|e| e.0 == name).map(|e| Zeroizing::new(e.1.clone())).ok_or_else(|| TokenError::Unknown(name.to_string()))
    }
}

pub use iyakki_vault_model::{b64, json_escape, pct};

/// The value put into `text` at `place`; errors name the entry, never the value.
fn encode_for(value: &str, place: Place) -> String {
    match place {
        Place::Header | Place::BodyRaw => value.to_string(),
        Place::Query | Place::Path => pct(value, "", false, false),
        Place::BodyForm => pct(value, "", true, false),
        Place::BodyJson => json_escape(value, false, false),
    }
}

/// Replace every token in `text` with its value, encoded for `place`. Text without a token is returned as written. The result is secret: it is
/// a `Zeroizing` string and must only live in the call that sends the request.
pub fn substitute(text: &str, place: Place, v: &dyn TokenVault) -> Result<Zeroizing<String>, TokenError> {
    let mut out = Zeroizing::new(String::with_capacity(text.len()));
    let mut at = 0;
    for t in parse(text) {
        out.push_str(&text[at..t.start]);
        let value = v.value(&t.name)?;
        if value.len() > MAX_VALUE {
            return Err(TokenError::ValueTooLong(t.name));
        }
        if t.b64 {
            out.push_str(&b64(value.as_bytes(), false, true));
        } else {
            if place == Place::Header && value.chars().any(|c| c.is_control() && c != '\t') {
                return Err(TokenError::BadValue(t.name));
            }
            out.push_str(&encode_for(&value, place));
        }
        at = t.end;
    }
    out.push_str(&text[at..]);
    Ok(out)
}

/// Replace every form of every used value in `text` with `{{vault:NAME}}`. Run it on the WHOLE text before any size cut, and run
/// [`defuse`] first so the only live tokens left are the ones written here.
pub fn scrub(text: &str, used: &[(String, Zeroizing<String>)]) -> String {
    let mut all: Vec<(Zeroizing<String>, &str)> = Vec::new();
    for (name, value) in used {
        if value.is_empty() {
            continue;
        }
        for f in iyakki_vault_model::value_forms(value) {
            all.push((Zeroizing::new(f), name.as_str()));
        }
    }
    if all.is_empty() {
        return text.to_string();
    }
    all.sort_by(|a, b| b.0.len().cmp(&a.0.len()));
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    'outer: while i < text.len() {
        let rest = &text[i..];
        for (f, name) in &all {
            if rest.starts_with(f.as_str()) {
                out.push_str("{{vault:");
                out.push_str(name);
                out.push_str("}}");
                i += f.len();
                continue 'outer;
            }
        }
        let c = rest.chars().next().unwrap_or(' ');
        out.push(c);
        i += c.len_utf8();
    }
    out
}

/// Break every live-looking token (`{{vault:` and the flow spelling `{{secret.`) in text that came from outside, so it cannot be copied back.
pub fn defuse(text: &str) -> String {
    text.replace("{{vault:", "{ {vault:").replace("{{secret.", "{ {secret.")
}

/// Which entries were named by text from a page, a file or a tool result in this chat.
#[derive(Default)]
pub struct Untrusted {
    pub seen: HashSet<String>,
}

impl Untrusted {
    /// Take in outside text: remember the entries it names and return the defused text the model may see.
    pub fn ingest(&mut self, text: &str) -> String {
        for t in parse(text) {
            self.seen.insert(t.name);
        }
        defuse(text)
    }

    /// Refuse a call whose arguments carry a token for an entry that also appeared in outside text of this chat.
    pub fn check_call(&self, texts: &[&str]) -> Result<(), TokenError> {
        for text in texts {
            for t in parse(text) {
                if self.seen.contains(&t.name) {
                    return Err(TokenError::FromUntrusted(text[t.start..t.end].to_string()));
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "vaulttoken_tests.rs"]
mod tests;
