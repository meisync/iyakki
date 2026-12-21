//! A web tool's result that says "the site blocks automated readers", classified in ONE place (KI-50800).
//!
//! `web_search`, `web_fetch`, `web_research` and `web_feed` turn an HTTP status, a bot-check page, a transport error or a search service's
//! refusal into a [`Blocked`] here; the tool result then carries [`Blocked::hint`], which tells the model to offer the person the visible
//! session (`browser_handoff_login`, then `browser_handoff_done`, then `browser_snapshot`) instead of giving up. The assistant never solves a
//! captcha and never types a password. The text names the host and the address only, never a cookie, a header or a page body.

/// Why a site did not let the tool read it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockReason {
    /// HTTP 401 or 403: the site refuses automated readers or wants a sign-in.
    SignInOrRefused,
    /// HTTP 429.
    RateLimited,
    /// HTTP 402 or a paywall.
    Paywall,
    /// A page that is a robot check ("just a moment", captcha).
    BotCheck,
    /// The page needs scripts, a consent form or a cookie choice that only a real browser can pass.
    NeedsScripts,
    /// The site or the search service did not answer in time.
    TimedOut,
}

impl BlockReason {
    pub fn word(self) -> &'static str {
        match self {
            BlockReason::SignInOrRefused => "refused",
            BlockReason::RateLimited => "rate-limited",
            BlockReason::Paywall => "paywall",
            BlockReason::BotCheck => "bot-check",
            BlockReason::NeedsScripts => "needs-a-real-browser",
            BlockReason::TimedOut => "timed-out",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Blocked {
    pub host: String,
    pub reason: BlockReason,
    /// The address to open for the person (the page asked for, or the site's front page).
    pub url: String,
}

fn front(host: &str) -> String {
    format!("https://{host}/")
}

/// An error status of a page.
pub fn classify_status(host: &str, status: u16, url: &str) -> Option<Blocked> {
    let reason = match status {
        401 | 403 => BlockReason::SignInOrRefused,
        429 => BlockReason::RateLimited,
        402 => BlockReason::Paywall,
        _ => return None,
    };
    Some(Blocked { host: host.to_string(), reason, url: if url.starts_with("http") { url.to_string() } else { front(host) } })
}

/// A page that arrived but says nothing: a robot check or a request for scripts. Only pages with little text (a long story that mentions a
/// captcha is a story).
pub fn classify_wall(host: &str, title: &str, text: &str, chars: usize) -> Option<Blocked> {
    if chars > 600 {
        return None;
    }
    let l = format!("{title} {text}").to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| l.contains(w));
    let reason = if has(&["captcha", "verify you are human", "verify that you are human", "are you a robot", "unusual traffic", "access denied", "request blocked", "just a moment", "attention required", "checking your browser", "automated access", "bot detection", "pardon our interruption"]) {
        BlockReason::BotCheck
    } else if has(&["enable javascript", "enable js", "javascript is disabled", "javascript is required", "turn on javascript", "requires javascript", "you need to enable javascript", "please enable cookies"]) {
        BlockReason::NeedsScripts
    } else {
        return None;
    };
    Some(Blocked { host: host.to_string(), reason, url: front(host) })
}

/// A transport error: only a timeout is a block (a missing host or a refused connection is not something a sign-in helps).
pub fn classify_net(host: &str, err: &str) -> Option<Blocked> {
    let e = err.to_lowercase();
    (e.contains("timed out") || e.contains("timeout")).then(|| Blocked { host: host.to_string(), reason: BlockReason::TimedOut, url: front(host) })
}

/// The error of a web search (the engines were refused, rate-limited or did not answer). The host is the search page of the engines.
pub fn classify_search_error(err: &str) -> Option<Blocked> {
    let e = err.to_lowercase();
    let reason = if e.contains("429") || e.contains("too many requests") || e.contains("rate limit") || e.contains("rate-limit") {
        BlockReason::RateLimited
    } else if e.contains("401") || e.contains("403") || e.contains("forbidden") || e.contains("captcha") || e.contains("blocked") || e.contains("unusual traffic") {
        BlockReason::SignInOrRefused
    } else if e.contains("timed out") || e.contains("timeout") {
        BlockReason::TimedOut
    } else {
        return None;
    };
    Some(Blocked { host: "the search engines".to_string(), reason, url: "https://duckduckgo.com/".to_string() })
}

impl Blocked {
    /// The sentence appended to the tool result so the model offers the visible session.
    pub fn hint(&self) -> String {
        format!(
            "BLOCKED host={} reason={}. Do not give up and do not only ask what to do: ask the person first, in one sentence, whether they want to open it in their own browser to sign in or pass the check. If yes, call browser_handoff_login with url {} (the page opens in your shared Browser tab, they sign in or pass the check there and press Done), then browser_handoff_done, then read it with browser_snapshot. Never solve a captcha and never type a password or code yourself. If the browser tools are not offered, ask them to open the page themselves.",
            self.host,
            self.reason.word(),
            self.url
        )
    }
}

/// `message` with the hint, once.
pub fn with_hint(message: &str, b: &Blocked) -> String {
    if message.contains("BLOCKED host=") {
        message.to_string()
    } else {
        format!("{message}. {}", b.hint())
    }
}

#[cfg(test)]
#[path = "webblocked_tests.rs"]
mod tests;
