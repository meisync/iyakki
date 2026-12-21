//! `open_site` (KI-48266): the assistant, in a chat or in a voice session, puts the Browser app in front on a web page ("open the browser and play YouTube Tamil").
//! Before this the assistant could open the Browser app (`app_open`) but not say which page: `browser_open` drives the assistant's own hidden tab, not the one the person
//! looks at. The tool is the core's own and goes through the screen program like `app_open`: an https/http address only (or a search phrase for a known site), a card the
//! person answers first (a tap, or a spoken yes when they switched spoken approvals on), one audit line naming the site, never the phrase. Playing is up to the page.

use std::sync::Arc;

use super::chat_settings::Env;
use iyakki_shared::settingstools::Entry;
use serde_json::{json, Value};

pub const TOOLS: [&str; 1] = ["open_site"];

/// What `open_site` declares about itself: always loaded, with the words a person uses.
pub fn declaration() -> iyakki_toolreg::AppDecl {
    use iyakki_toolreg::{Approval, AppDecl, ToolDecl};
    AppDecl::new("sites").tool(
        ToolDecl::new("open_site", "Use when the person asks to open a web page or search a site (YouTube, Google, Wikipedia) in the Browser app on the screen")
            .words(&["open youtube", "play a video on youtube", "search youtube for", "open a website in the browser", "go to a web page", "search google for", "play music on youtube"])
            .approval(Approval::Asks)
            .always()
            .core(),
    )
}

pub const PROMPT_RULE: &str = "\nOPEN A SITE: when the person asks to open a web page or to play or search something on a site (\"open the browser and play YouTube Tamil songs\"), call open_site with `site` (youtube, google, wikipedia, duckduckgo) and `search` (the words to look for), or with a full https `url`; it asks first and puts the Browser app in front on that page. Never say a page is open unless open_site answered that it is.";

/// The search pages of the sites a person names by word.
const SITES: [(&str, &str); 4] = [("youtube", "https://www.youtube.com/results?search_query="), ("google", "https://www.google.com/search?q="), ("wikipedia", "https://en.wikipedia.org/w/index.php?search="), ("duckduckgo", "https://duckduckgo.com/?q=")];

/// The longest address or search phrase taken.
const MAX_LEN: usize = 2000;

/// Percent-encodes a search phrase (letters, digits and `-_.~` stay, a space is `+`, the rest is escaped byte by byte).
pub fn encode_query(s: &str) -> String {
    let mut o = String::new();
    for b in s.trim().bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => o.push(b as char),
            b' ' => o.push('+'),
            _ => o.push_str(&format!("%{b:02X}")),
        }
    }
    o
}

/// `url` when it is an http or https address with a host and no control characters or spaces (nothing else is ever opened).
pub fn checked_url(url: &str) -> Result<String, String> {
    let u = url.trim();
    let rest = u.strip_prefix("https://").or_else(|| u.strip_prefix("http://")).ok_or("only an https or http address can be opened")?;
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    if u.len() > MAX_LEN || host.is_empty() || host.contains('@') || u.chars().any(|c| c.is_control() || c == ' ') || !host.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == ':') {
        return Err("that is not an address the Browser can be sent to".into());
    }
    Ok(u.to_string())
}

/// The address a call means: its `url`, or the search page of `site` for the `search` words.
pub fn address(a: &Value) -> Result<String, String> {
    let s = |k: &str| a.get(k).and_then(Value::as_str).map(str::trim).filter(|x| !x.is_empty());
    if let Some(u) = s("url") {
        return checked_url(u);
    }
    let (Some(site), Some(q)) = (s("site"), s("search")) else { return Err("give a full https `url`, or a `site` (youtube, google, wikipedia, duckduckgo) with the words to `search`".into()) };
    if q.len() > 300 {
        return Err("the search words are too long".into());
    }
    let site = site.to_lowercase();
    let site = site.trim_end_matches(".com");
    SITES.iter().find(|(n, _)| *n == site).map(|(_, base)| format!("{base}{}", encode_query(q))).ok_or_else(|| format!("no search page is known for `{site}`; give a full https `url`"))
}

/// The host of an address, for the card and the audit line.
pub fn host_of(url: &str) -> String {
    url.split("://").nth(1).unwrap_or(url).split(['/', '?', '#']).next().unwrap_or("").to_string()
}

/// What the tool needs: whether this person may use the Browser, and the way to ask the screen to put it in front on an address.
#[derive(Clone)]
pub struct Desk {
    pub browser_allowed: bool,
    pub open: Arc<dyn Fn(&str) -> Result<String, String> + Send + Sync>,
}

pub fn entries_with(env: &Env, desk: Desk) -> Vec<Entry> {
    let schema = json!({"type": "object", "properties": {"site": {"type": "string", "description": "youtube, google, wikipedia or duckduckgo"}, "search": {"type": "string", "description": "the words to look for on that site"}, "url": {"type": "string", "description": "a full https address (instead of site and search)"}}});
    let (e, d1, d2) = (env.clone(), desk.clone(), desk);
    vec![Entry::change(
        "Apps",
        "open_site",
        "Open a web page in the Browser app on the person's screen and bring it to the front: give `site` (youtube, google, wikipedia, duckduckgo) with `search` words, or a full https `url`. Use it when the person says \"open the browser and play YouTube Tamil songs\". The person approves a card first; playing starts only if the page does it.",
        schema,
        move |a| match address(a) {
            Ok(u) => format!("Open {} in the Browser?", host_of(&u)),
            Err(_) => "Open a web page?".to_string(),
        },
        move |a| {
            if !d1.browser_allowed {
                return Err("the Browser is not allowed for this account".into());
            }
            let url = address(a)?;
            let said = (d1.open)(&url)?;
            e.audit("site.open", &host_of(&url));
            Ok(said)
        },
    )
    .with_refusal(move |a| if !d2.browser_allowed { Some("the Browser is not allowed for this account".to_string()) } else { address(a).err() })
    .session_grantable()]
}

/// The real tool: the screen program asked through the app-tool broker.
pub fn entries(cx: &super::RunCx, env: &Env) -> Vec<Entry> {
    let user = cx.session.user.clone();
    let desk = Desk {
        browser_allowed: cx.session.policy.allows_app(iyakki_sec::policy::App::Browser),
        open: Arc::new(move |url| match super::app_tools::host() {
            Some(h) => h.call(&user, "shell", "shell__open_site", &json!({"url": url})),
            None => Err("no screen program is connected".into()),
        }),
    };
    entries_with(env, desk)
}
