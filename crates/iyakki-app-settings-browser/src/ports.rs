//! The port of the `browser` Settings area (plan `docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md`, 2.2 and 2.4) and an in-memory fake. The Browser page is one
//! long page of sixteen sections (Pages, Graphics, Cameras and microphones marked "don't use", Search and short words, the assistant in the browser, Ads and
//! trackers, Speed and memory, Developer tools, Protect browser data, Certificate check, Known-bad sites, Proxy, Video and sound, What is kept of protected
//! data, Sites, the audio and video add-on) and a table of custom header rules. The panel is driven by the table of section descriptions in `desc.rs`; the port
//! only says what each row holds now ([`BrowserPort::read`]) and does one change at a time. A change answers with the words to show (or the reason it was refused);
//! the panel writes the audit line. Slow work (a list download, a certificate probe) is started with one call; its state and its result come back in the next
//! [`Snapshot`], so the panel polls by reading.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

/// What every page of the area asks: who the person is and the audit log.
pub trait AreaPort {
    fn is_admin(&self) -> bool;
    /// One line of the audit log (the action name and what was done; never a secret).
    fn audit(&self, action: &str, detail: &str);
}

/// A shared list of audit lines (the fake keeps them here).
pub type AuditLog = Arc<Mutex<Vec<(String, String)>>>;

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A typed secret (the value of a custom header): stars in `Debug`, overwritten when dropped.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(s: &str) -> Secret {
        Secret(s.to_string())
    }
    /// The words, for the one call that needs them.
    pub fn expose(&self) -> &str {
        &self.0
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(****)")
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        let mut b = std::mem::take(&mut self.0).into_bytes();
        for x in b.iter_mut() {
            *x = 0;
        }
    }
}

/// What one key of the page holds now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    Switch(bool),
    /// The words of the choices and the one that is chosen.
    Choice(Vec<String>, usize),
    /// A line of words (the help of a row, a state, a title).
    Text(String),
    /// Lines with an id each (a list of sites, devices or rules).
    Lines(Vec<(String, String)>),
}

/// Everything the page shows, by key (`section.row`; the keys are in `desc.rs`). A row whose key is absent is not drawn.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    items: BTreeMap<String, Item>,
}

impl Snapshot {
    pub fn put(&mut self, key: &str, item: Item) {
        self.items.insert(key.to_string(), item);
    }
    pub fn switch(&mut self, key: &str, on: bool) {
        self.put(key, Item::Switch(on));
    }
    pub fn choice(&mut self, key: &str, options: &[&str], at: usize) {
        self.put(key, Item::Choice(options.iter().map(|s| s.to_string()).collect(), at));
    }
    pub fn text(&mut self, key: &str, t: &str) {
        self.put(key, Item::Text(t.to_string()));
    }
    pub fn lines(&mut self, key: &str, l: Vec<(String, String)>) {
        self.put(key, Item::Lines(l));
    }
    pub fn get(&self, key: &str) -> Option<&Item> {
        self.items.get(key)
    }
    pub fn text_of(&self, key: &str) -> Option<&str> {
        match self.items.get(key) {
            Some(Item::Text(t)) => Some(t),
            _ => None,
        }
    }
    pub fn on(&self, key: &str) -> Option<bool> {
        match self.items.get(key) {
            Some(Item::Switch(b)) => Some(*b),
            _ => None,
        }
    }
    pub fn at(&self, key: &str) -> Option<usize> {
        match self.items.get(key) {
            Some(Item::Choice(_, i)) => Some(*i),
            _ => None,
        }
    }
    pub fn lines_of(&self, key: &str) -> Vec<(String, String)> {
        match self.items.get(key) {
            Some(Item::Lines(l)) => l.clone(),
            _ => Vec::new(),
        }
    }
}

/// One custom header rule (the value is in the vault and never read back).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HeaderRule {
    pub id: String,
    pub name: String,
    pub header: String,
    pub domains: String,
    pub prefix: String,
    pub path_regex: String,
    pub enabled: bool,
    pub ack: bool,
}

/// How a header value is shown.
pub const HEADER_MASK: &str = "********";

pub trait BrowserPort: AreaPort {
    /// What every row holds now.
    fn read(&self) -> Snapshot;
    /// Set a switch (0 or 1) or choose a choice (its index). The words to show, or the reason.
    fn set(&self, key: &str, value: usize) -> Result<String, String>;
    /// Do what a button does (a button id of the table; a line's button is `<id>:<line id>`).
    fn run(&self, id: &str) -> Result<String, String>;
    /// A form of the table was saved: its values, field by field.
    fn submit(&self, id: &str, answers: &[String]) -> Result<String, String>;
    fn headers(&self) -> Vec<HeaderRule>;
    /// Add a rule (`editing` none) or change one; an empty value keeps the saved one.
    fn header_save(&self, editing: Option<&str>, rule: &HeaderRule, value: &Secret) -> Result<HeaderRule, String>;
    fn header_enable(&self, id: &str, on: bool) -> Result<HeaderRule, String>;
    fn header_delete(&self, id: &str) -> Result<HeaderRule, String>;
}

struct Inner {
    admin: bool,
    refuse: Option<String>,
    on: BTreeMap<String, bool>,
    at: BTreeMap<String, usize>,
    short: BTreeMap<String, String>,
    bad: Vec<String>,
    proxy: String,
    js_sites: Vec<String>,
    media_sites: Vec<String>,
    devices: Vec<(String, String)>,
    lists: Vec<String>,
    never: Vec<String>,
    clear: Vec<String>,
    job: Option<String>,
    cert: Vec<String>,
    hold: bool,
    cache_cleared: usize,
    runs: Vec<String>,
    rules: Vec<HeaderRule>,
    next_rule: usize,
    values: Vec<(String, String)>,
}

#[derive(Clone)]
pub struct MemBrowser {
    inner: Arc<Mutex<Inner>>,
    pub audit: AuditLog,
}

const ENGINES: [&str; 3] = ["DuckDuckGo", "Brave", "Mojeek"];
const CACHE: [&str; 3] = ["Automatic", "Large", "Small"];
const CAPS: [&str; 5] = ["Automatic (no limit)", "up to 1080 pixels tall", "up to 720 pixels tall", "up to 480 pixels tall", "up to 360 pixels tall"];
const WRITEBACK: [&str; 5] = ["Off", "every 5 minutes", "every 10 minutes", "every 30 minutes", "every 60 minutes"];

impl MemBrowser {
    pub fn new(admin: bool) -> MemBrowser {
        let on: BTreeMap<String, bool> = [("js_all", true), ("images", true), ("styles", true), ("cookies", true), ("keep_signed_in", true), ("reopen_session", true), ("smooth", false), ("accel_me", true), ("accel_all", true), ("devtools", false), ("protect", false), ("bad", true), ("codecs", true), ("hwdecode", false), ("lock_seal", false), ("clear_cookies", false), ("block", true)].into_iter().map(|(k, v)| (k.to_string(), v)).collect();
        let inner = Inner {
            admin,
            refuse: None,
            on,
            at: BTreeMap::new(),
            short: BTreeMap::new(),
            bad: Vec::new(),
            proxy: String::new(),
            js_sites: vec!["maps.example.org".into()],
            media_sites: vec!["meet.example.org".into()],
            devices: vec![("cam0".into(), "Front camera".into())],
            lists: Vec::new(),
            never: Vec::new(),
            clear: Vec::new(),
            job: None,
            cert: Vec::new(),
            hold: false,
            cache_cleared: 0,
            runs: Vec::new(),
            rules: Vec::new(),
            next_rule: 1,
            values: Vec::new(),
        };
        MemBrowser { inner: Arc::new(Mutex::new(inner)), audit: Default::default() }
    }
    pub fn audited(&self) -> Vec<(String, String)> {
        lock(&self.audit).clone()
    }
    pub fn set_admin(&self, admin: bool) {
        lock(&self.inner).admin = admin;
    }
    /// The next change is refused with this reason, once.
    pub fn refuse_next(&self, why: &str) {
        lock(&self.inner).refuse = Some(why.to_string());
    }
    pub fn is_on(&self, key: &str) -> bool {
        lock(&self.inner).on.get(key).copied().unwrap_or(false)
    }
    pub fn chosen(&self, key: &str) -> usize {
        lock(&self.inner).at.get(key).copied().unwrap_or(0)
    }
    pub fn short_words(&self) -> BTreeMap<String, String> {
        lock(&self.inner).short.clone()
    }
    pub fn bad_sites(&self) -> Vec<String> {
        lock(&self.inner).bad.clone()
    }
    pub fn proxy(&self) -> String {
        lock(&self.inner).proxy.clone()
    }
    pub fn runs(&self) -> Vec<String> {
        lock(&self.inner).runs.clone()
    }
    pub fn cache_cleared(&self) -> usize {
        lock(&self.inner).cache_cleared
    }
    pub fn lists(&self) -> Vec<String> {
        lock(&self.inner).lists.clone()
    }
    pub fn devices(&self) -> Vec<(String, String)> {
        lock(&self.inner).devices.clone()
    }
    pub fn never_sites(&self) -> Vec<String> {
        lock(&self.inner).never.clone()
    }
    pub fn media_sites(&self) -> Vec<String> {
        lock(&self.inner).media_sites.clone()
    }
    pub fn js_sites(&self) -> Vec<String> {
        lock(&self.inner).js_sites.clone()
    }
    /// The value saved for a rule (the real port never reads it back; the fake lets a test check it went to the port whole).
    pub fn saved_values(&self) -> Vec<(String, String)> {
        lock(&self.inner).values.clone()
    }
    /// While held, a started job stays running; `release` finishes it.
    pub fn hold_jobs(&self, hold: bool) {
        lock(&self.inner).hold = hold;
    }
    pub fn release(&self) {
        let mut i = lock(&self.inner);
        if i.job.take().is_some() {
            i.cert = vec!["Issued to: example.org".into(), "Issued by: Example CA".into()];
        }
    }
}

impl AreaPort for MemBrowser {
    fn is_admin(&self) -> bool {
        lock(&self.inner).admin
    }
    fn audit(&self, a: &str, d: &str) {
        lock(&self.audit).push((a.into(), d.into()));
    }
}

fn host_ok(h: &str) -> bool {
    !h.is_empty() && h.len() <= 253 && h.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_'))
}

impl BrowserPort for MemBrowser {
    fn read(&self) -> Snapshot {
        let i = lock(&self.inner);
        let mut s = Snapshot::default();
        for (k, v) in &i.on {
            s.switch(k, *v);
        }
        s.choice("search", &ENGINES, i.at.get("search").copied().unwrap_or(0));
        s.choice("cache", &CACHE, i.at.get("cache").copied().unwrap_or(0));
        s.choice("video_cap", &CAPS, i.at.get("video_cap").copied().unwrap_or(0));
        s.choice("writeback", &WRITEBACK, i.at.get("writeback").copied().unwrap_or(0));
        s.text("gfx.title", "Automatic: hardware");
        s.text("gfx.help", "The graphics card draws the pages. It applies the next time the engine starts.");
        s.text("agent.title", "Read-only");
        s.text("agent.help", "The assistant can open pages in your browser, read them and take pictures, after you allow each site once.");
        s.text("short.help", &if i.short.is_empty() { "Short words of your own: none yet.".to_string() } else { format!("Your short words: {}.", i.short.keys().cloned().collect::<Vec<_>>().join(", ")) });
        s.text("block.help", &format!("{}. Lists are other people's work with their own licences, downloaded only when you press a button.", if i.lists.is_empty() { "On, but no list yet: nothing is blocked" } else { "On: 10 rules" }));
        s.lines("block.lists", i.lists.iter().map(|l| (l.clone(), format!("{l}: 10 rules"))).collect());
        s.text("cache.help", "The browser keeps pages so the next visit is faster.");
        s.lines("speed.numbers", vec![("mem".into(), "In memory: 2 MB".into())]);
        s.text("protect.help", "Encrypts cookies and site data with a key in your vault.");
        s.text("bad.help", &format!("{} site(s) on the list.", i.bad.len()));
        s.text("proxy.help", if i.proxy.is_empty() { "none (direct)" } else { &i.proxy });
        s.text("proxy.value", &i.proxy);
        s.text("choices.never.help", &if i.never.is_empty() { "none".to_string() } else { i.never.join(", ") });
        s.text("choices.clear.help", &if i.clear.is_empty() { "none".to_string() } else { i.clear.join(", ") });
        s.text("choices.never.value", &i.never.join(", "));
        s.text("choices.clear.value", &i.clear.join(", "));
        s.lines("js.sites", i.js_sites.iter().map(|h| (h.clone(), format!("{h}: scripts allowed"))).collect());
        s.lines("media.sites", i.media_sites.iter().map(|h| (h.clone(), format!("{h}: always allowed"))).collect());
        s.lines("dev.hidden", i.devices.iter().map(|(id, l)| (id.clone(), format!("{l}: camera, no page can see or use it"))).collect());
        s.text("addon.title", "Audio and video add-on: not installed");
        s.text("addon.help", "An administrator installs it from Settings, Updates.");
        if let Some(j) = &i.job {
            s.text("job.help", j);
        }
        s.lines("cert.result", i.cert.iter().enumerate().map(|(n, l)| (n.to_string(), l.clone())).collect());
        s.text("gfx.fallback", "");
        s
    }

    fn set(&self, key: &str, value: usize) -> Result<String, String> {
        let mut i = lock(&self.inner);
        if let Some(e) = i.refuse.take() {
            return Err(e);
        }
        let admin_only = matches!(key, "accel_all" | "hwdecode");
        if admin_only && !i.admin {
            return Err("Only an administrator changes this for the whole computer.".into());
        }
        if i.on.contains_key(key) {
            i.on.insert(key.into(), value != 0);
            Ok(format!("{key}: {}.", if value != 0 { "on" } else { "off" }))
        } else if matches!(key, "search" | "cache" | "video_cap" | "writeback") {
            i.at.insert(key.into(), value);
            Ok(format!("{key}: choice {value}."))
        } else {
            Err("There is no such setting.".into())
        }
    }

    fn run(&self, id: &str) -> Result<String, String> {
        let mut i = lock(&self.inner);
        if let Some(e) = i.refuse.take() {
            return Err(e);
        }
        i.runs.push(id.to_string());
        if matches!(id, "gfx_change" | "gfx_retry") && !i.admin {
            return Err("Only an administrator changes the browser's graphics mode.".into());
        }
        match id {
            "gfx_change" | "gfx_retry" => Ok("Browser graphics changed. It applies the next time the browser engine starts.".into()),
            "block_dl" | "block_ub" | "block_up" => {
                if i.job.is_some() {
                    return Err("A list job is already running.".into());
                }
                if i.hold {
                    i.job = Some("Downloading the lists".into());
                } else {
                    i.lists = vec!["EasyList".into(), "EasyPrivacy".into()];
                }
                Ok("Downloading the lists...".into())
            }
            "block_rm" => {
                let n = i.lists.len();
                i.lists.clear();
                Ok(format!("Removed {n} list{}.", if n == 1 { "" } else { "s" }))
            }
            "cache_clear" => {
                i.cache_cleared += 1;
                Ok("The page cache is empty.".into())
            }
            "clear_data" => Ok("Cleared: cookies and site data, open tabs, history.".into()),
            "reset_data" => {
                i.on.insert("protect".into(), false);
                Ok("Browser data deleted.".into())
            }
            "js_forget" => {
                i.js_sites.clear();
                Ok("Forgot the sites allowed to run scripts.".into())
            }
            other => match other.strip_prefix("dev_use:") {
                Some(d) => {
                    i.devices.retain(|x| x.0 != d);
                    Ok("Pages can use the camera again.".into())
                }
                None => Err(format!("There is no button {other}.")),
            },
        }
    }

    fn submit(&self, id: &str, a: &[String]) -> Result<String, String> {
        let mut i = lock(&self.inner);
        if let Some(e) = i.refuse.take() {
            return Err(e);
        }
        let f = |n: usize| a.get(n).map(|s| s.trim().to_string()).unwrap_or_default();
        match id {
            "short_add" => {
                let (w, t) = (f(0).to_ascii_lowercase(), f(1));
                if w.is_empty() || w.len() > 12 || !w.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()) {
                    return Err("A short word is one to twelve lowercase letters or digits.".into());
                }
                if !(t.starts_with("https://") || t.starts_with("http://")) || !t.contains("%s") {
                    return Err("The address must be https and hold %s where the search words go.".into());
                }
                i.short.insert(w.clone(), t);
                Ok(format!("Short word {w} saved."))
            }
            "short_remove" => {
                let w = f(0).to_ascii_lowercase();
                i.short.remove(&w).map(|_| format!("Short word {w} removed.")).ok_or_else(|| format!("You have no short word {w} (the built-in ones cannot be removed)."))
            }
            "block_url" => {
                if !f(0).starts_with("https://") && !f(0).starts_with("http://") {
                    return Err("The address must start with https://".into());
                }
                i.lists.push(f(0));
                Ok("Downloading the list...".into())
            }
            "block_file" => {
                if f(0).is_empty() {
                    return Err("Choose a file.".into());
                }
                i.lists.push(f(0));
                Ok("Reading the list file...".into())
            }
            "cert_check" => {
                let h = f(0).trim_start_matches("https://").trim_end_matches('/').to_ascii_lowercase();
                if !host_ok(&h) {
                    return Err("That is not a site name (write it like www.example.org)".into());
                }
                if i.hold {
                    i.job = Some("Reading the certificate".into());
                } else {
                    i.cert = vec![format!("Issued to: {h}"), "Issued by: Example CA".into()];
                }
                Ok("Asking the site for its certificate.".into())
            }
            "bad_add" => {
                if f(0).is_empty() {
                    return Err("Write the site's name.".into());
                }
                i.bad.push(f(0));
                Ok(format!("{} is on the list; it and the sites under it will not open.", f(0)))
            }
            "bad_remove" => {
                let s = f(0);
                if s.is_empty() {
                    return Err("Write the site's name, or all.".into());
                }
                if s.eq_ignore_ascii_case("all") {
                    let n = i.bad.len();
                    i.bad.clear();
                    return Ok(format!("The list is empty ({n} removed)."));
                }
                match i.bad.iter().position(|x| *x == s) {
                    Some(p) => {
                        i.bad.remove(p);
                        Ok(format!("{s} is off the list."))
                    }
                    None => Err(format!("{s} is not on the list.")),
                }
            }
            "proxy_set" => {
                let p = f(0);
                if !p.is_empty() && !p.contains(':') {
                    return Err("Write the proxy as host:port.".into());
                }
                i.proxy = p.clone();
                Ok(if p.is_empty() { "The browser connects to sites directly; it applies the next time the browser starts.".to_string() } else { format!("The browser will use the proxy {p} from the next time it starts.") })
            }
            "sites_never" | "sites_clear" => {
                let list: Vec<String> = f(0).split([',', ' ', ';']).map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect();
                if list.iter().any(|s| !host_ok(s)) {
                    return Err("A site is written like example.com.".into());
                }
                if id == "sites_never" { i.never = list.clone() } else { i.clear = list.clone() }
                Ok(if list.is_empty() { "The list is empty.".to_string() } else { format!("{} site(s) in the list.", list.len()) })
            }
            "forget_site" => {
                let h = f(0).to_ascii_lowercase();
                if !i.media_sites.contains(&h) {
                    return Err(format!("{h} is not in the list."));
                }
                i.media_sites.retain(|x| *x != h);
                Ok(format!("The browser will ask again before {h} uses the camera, the microphone or the screen."))
            }
            other => Err(format!("There is no form {other}.")),
        }
    }

    fn headers(&self) -> Vec<HeaderRule> {
        lock(&self.inner).rules.clone()
    }

    fn header_save(&self, editing: Option<&str>, rule: &HeaderRule, value: &Secret) -> Result<HeaderRule, String> {
        let mut i = lock(&self.inner);
        if let Some(e) = i.refuse.take() {
            return Err(e);
        }
        if rule.name.is_empty() || rule.header.is_empty() {
            return Err("A rule needs a name and a header name.".into());
        }
        match editing {
            Some(id) => {
                let r = i.rules.iter_mut().find(|r| r.id == id).ok_or("That rule is gone.")?;
                let keep = r.enabled;
                *r = HeaderRule { id: id.into(), enabled: keep, ..rule.clone() };
                let out = r.clone();
                if !value.is_empty() {
                    i.values.push((id.into(), value.expose().into()));
                }
                Ok(out)
            }
            None => {
                if value.is_empty() {
                    return Err("A new rule needs a value.".into());
                }
                let id = format!("r{}", i.next_rule);
                i.next_rule += 1;
                let r = HeaderRule { id: id.clone(), enabled: true, ..rule.clone() };
                i.rules.push(r.clone());
                i.values.push((id, value.expose().into()));
                Ok(r)
            }
        }
    }

    fn header_enable(&self, id: &str, on: bool) -> Result<HeaderRule, String> {
        let mut i = lock(&self.inner);
        if let Some(e) = i.refuse.take() {
            return Err(e);
        }
        let r = i.rules.iter_mut().find(|r| r.id == id).ok_or("No such rule.")?;
        r.enabled = on;
        Ok(r.clone())
    }

    fn header_delete(&self, id: &str) -> Result<HeaderRule, String> {
        let mut i = lock(&self.inner);
        if let Some(e) = i.refuse.take() {
            return Err(e);
        }
        let at = i.rules.iter().position(|r| r.id == id).ok_or("No such rule.")?;
        i.values.retain(|v| v.0 != id);
        Ok(i.rules.remove(at))
    }
}
