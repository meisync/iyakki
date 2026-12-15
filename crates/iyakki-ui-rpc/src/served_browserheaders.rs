//! The Browser's custom request headers over the UI socket (KI-1097 `browser_headers`). Before this file the facade answered the quiet default: the
//! Settings > Browser > Custom headers page had no store and the screen's HTTP transport (`shellenv`, `HeaderFetch`) read the rules from one static of the
//! process (`browserheaders::ACTIVE`), so no header was ever added in the split. Now the core holds the rules, the vault and the sending.
//! The object is `CoreBrowserHeaders`, one per connection, made by the root call `core_browser_headers`.
//!
//! The rules, kept in this one file (the screen's own words are not trusted):
//! * Who: every call acts for the account signed in on the connection and for that account only; nobody signed in is refused. The rule file and the
//!   vault are the core's own for that account (`header_vault::rules_path_for`, the personal vault entry `webhdr.<id>`): the path and the values object
//!   the screen has are dropped.
//! * Values: a value reaches the core only when the person types it (`add`, `update`) and goes straight to the account's vault. No call answers a value:
//!   `list` is the rules without values (the type has none), `names_for` answers the NAMES of the rules that apply, and the call that would give the pairs
//!   (`headers_for`) is not served. A locked vault says so in words and no rule is half saved.
//! * Applying the rule set: the screen's transport does not build a header. For a request it asks `send`; the core reads the rules of the account again,
//!   and ONLY when an enabled rule of that account matches the address (the rule's own domain, prefix and path filters; plain http only to this computer
//!   or a private address) does it add the headers and send the request itself, over its own browser transport with the person's proxy setting.
//!   A request no rule matches is answered "not matched" and the screen sends it itself: the core is never an open fetch for the screen. At most GET,
//!   HEAD or POST, a body of at most 8 MiB, the address parsed again here.
//! * The process-wide active set (`browserheaders::ACTIVE`, read by the full engine's extension snapshot) belongs to no account. `activate` here only
//!   counts the enabled rules that could not be read (a locked vault, a bad rule) and sets nothing: the full engine does not get a person's header values
//!   through this object (a second signed-in account would otherwise send the first one's secrets).
//! * Audit: `browserheaders.add`, `.update`, `.enable`, `.delete` with the account and the HEADER NAME; `browserheaders.send` with the account and the rule
//!   names, once per set of rule names per five minutes. Never a value, an address or a body.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use iyakki_agent_api::header_vault::{rules_path_for, vault_values};
use iyakki_agent_api::{BrowserHeadersFacet, HeaderRuleStore, ServicesHandle};
use iyakki_shared::b64::{b64_decode, base64_encode};
use iyakki_shared::browserheaders::HeaderRule;
use iyakki_web::{Request, Response, Url};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::served::{Served, ServedParts};
use crate::served_quickinstall::acting;
use crate::{de, ser, Obj, Registry, Rpc, ServicesRoot};

const IFACE: &str = "CoreBrowserHeaders";
/// The largest body of a request the core sends for the screen.
pub const MAX_BODY: usize = 8 << 20;
/// How long the core is silent about the same set of rule names.
const AUDIT_EVERY: Duration = Duration::from_secs(300);
/// How long the program keeps "this account has an enabled rule" (it asks at every request).
const ANY_KEEP: Duration = Duration::from_secs(2);

/// The core's end: the real facet as the root object `CoreBrowserHeaders`.
pub(crate) fn serve_browser_headers_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "core_browser_headers" => ServedParts::need(&root.parts.browser_headers, "browser header store").and_then(|facet| {
            let obj = HeadersObj { facet, svc: root.svc.clone(), told: Mutex::new(HashMap::new()) };
            ser(&reg.add(Obj::Served(Arc::new(obj))))
        }),
        _ => return None,
    })
}

fn audit(reg: &Registry<'_>, call: &str, who: &str, what: &str) {
    if let Some(f) = reg.side().audit {
        f(&format!("browserheaders.{call}"), &format!("{who} via the UI program: {what}"));
    }
}

/// A request as plain data (the body in base64).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RequestWire {
    pub url: String,
    pub method: String,
    pub body: String,
    pub content_type: String,
    pub cookie: String,
    pub referer: String,
    pub priority: u8,
    pub if_none_match: String,
    pub if_modified_since: String,
    pub range: String,
}

impl RequestWire {
    pub fn of(r: &Request) -> RequestWire {
        RequestWire {
            url: r.url.to_string(),
            method: r.method.clone(),
            body: base64_encode(&r.body),
            content_type: r.content_type.clone(),
            cookie: r.cookie.clone(),
            referer: r.referer.clone(),
            priority: r.priority,
            if_none_match: r.if_none_match.clone(),
            if_modified_since: r.if_modified_since.clone(),
            range: r.range.clone(),
        }
    }

    /// The request the core may send: the address parsed again, a method of the list, a body that fits. The extra headers are NEVER taken from the wire.
    pub fn into_request(self) -> Result<Request, String> {
        let url = Url::parse(&self.url)?;
        let method = self.method.to_ascii_uppercase();
        if !matches!(method.as_str(), "GET" | "HEAD" | "POST") {
            return Err("only GET, HEAD and POST are sent".into());
        }
        if self.body.len() > MAX_BODY * 2 {
            return Err("that request body is too big".into());
        }
        let body = b64_decode(&self.body).ok_or("the body is not valid base64")?;
        if body.len() > MAX_BODY {
            return Err("that request body is too big".into());
        }
        Ok(Request { url, method, body, content_type: self.content_type, cookie: self.cookie, referer: self.referer, priority: self.priority, if_none_match: self.if_none_match, if_modified_since: self.if_modified_since, range: self.range, extra: Default::default() })
    }
}

/// A response as plain data (the body in base64).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ResponseWire {
    pub status: u16,
    pub location: Option<String>,
    pub content_type: String,
    pub set_cookies: Vec<String>,
    pub body: String,
    pub content_length: Option<u64>,
    pub max_age: Option<u64>,
    pub cache_control: String,
    pub etag: String,
    pub last_modified: String,
    pub vary: String,
    pub expires: String,
    pub age: u64,
    pub headers: Vec<(String, String)>,
}

impl ResponseWire {
    pub fn of(r: &Response) -> ResponseWire {
        ResponseWire {
            status: r.status,
            location: r.location.clone(),
            content_type: r.content_type.clone(),
            set_cookies: r.set_cookies.clone(),
            body: base64_encode(&r.body),
            content_length: r.content_length,
            max_age: r.max_age,
            cache_control: r.cache_control.clone(),
            etag: r.etag.clone(),
            last_modified: r.last_modified.clone(),
            vary: r.vary.clone(),
            expires: r.expires.clone(),
            age: r.age,
            headers: r.headers.clone(),
        }
    }

    pub fn into_response(self) -> Result<Response, String> {
        let body = b64_decode(&self.body).ok_or("the answer's body is not valid base64")?;
        Ok(Response { status: self.status, location: self.location, content_type: self.content_type, set_cookies: self.set_cookies, body, content_length: self.content_length, max_age: self.max_age, cache_control: self.cache_control, etag: self.etag, last_modified: self.last_modified, vary: self.vary, expires: self.expires, age: self.age, headers: self.headers })
    }
}

/// The answer of `send`: whether a rule matched, and then the core's error or the response.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SentWire {
    pub matched: bool,
    pub error: Option<String>,
    pub response: Option<ResponseWire>,
}

struct HeadersObj {
    facet: Arc<dyn BrowserHeadersFacet>,
    svc: Arc<dyn ServicesHandle>,
    /// The sets of rule names the audit already said, and when.
    told: Mutex<HashMap<String, Instant>>,
}

impl HeadersObj {
    fn data(&self) -> PathBuf {
        self.svc.dir().to_path_buf()
    }

    /// The store of the account: the core's own rule file and the account's own vault.
    fn store(&self, me: &str) -> Arc<dyn HeaderRuleStore> {
        self.facet.open(&rules_path_for(&self.data(), me), vault_values(self.svc.vault_facet(), me))
    }

    fn url(raw: &str) -> Result<Url, String> {
        Url::parse(raw)
    }

    fn say_once(&self, reg: &Registry<'_>, me: &str, names: &[String]) {
        let key = format!("{me}\n{}", names.join("\n"));
        let mut t = self.told.lock().unwrap_or_else(PoisonError::into_inner);
        if t.get(&key).is_some_and(|at| at.elapsed() < AUDIT_EVERY) {
            return;
        }
        t.retain(|_, at| at.elapsed() < AUDIT_EVERY);
        t.insert(key, Instant::now());
        drop(t);
        audit(reg, "send", me, &format!("sent with the headers of {} rule(s): {}", names.len(), names.join(", ")));
    }
}

impl Served for HeadersObj {
    fn iface(&self) -> &'static str {
        IFACE
    }
    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        match method {
            "list" => {
                let me = acting(reg)?;
                ser(&self.store(&me).list())
            }
            "any_enabled" => {
                let me = acting(reg)?;
                ser(&self.store(&me).list().iter().any(|r| r.enabled))
            }
            "add" => {
                let (rule, value): (HeaderRule, String) = de(a)?;
                let me = acting(reg)?;
                let r = self.store(&me).add(rule, &value);
                audit(reg, "add", &me, &match &r {
                    Ok(r) => format!("header {}: saved", r.header),
                    Err(_) => "refused".to_string(),
                });
                ser(&r)
            }
            "update" => {
                let (id, rule, value): (String, HeaderRule, Option<String>) = de(a)?;
                let me = acting(reg)?;
                let r = self.store(&me).update(&id, rule, value.as_deref());
                audit(reg, "update", &me, &match &r {
                    Ok(r) => format!("header {}: saved", r.header),
                    Err(_) => "refused".to_string(),
                });
                ser(&r)
            }
            "set_enabled" => {
                let (id, on): (String, bool) = de(a)?;
                let me = acting(reg)?;
                let r = self.store(&me).set_enabled(&id, on);
                audit(reg, "enable", &me, &match &r {
                    Ok(r) => format!("header {}: {}", r.header, if on { "on" } else { "off" }),
                    Err(_) => "refused".to_string(),
                });
                ser(&r)
            }
            "delete" => {
                let (id,): (String,) = de(a)?;
                let me = acting(reg)?;
                let r = self.store(&me).delete(&id);
                audit(reg, "delete", &me, &match &r {
                    Ok(r) => format!("header {}: deleted", r.header),
                    Err(_) => "refused".to_string(),
                });
                ser(&r)
            }
            // the core's own set is not touched (see the header): the answer is how many enabled rules could not be read
            "activate" => {
                let me = acting(reg)?;
                ser(&self.store(&me).skipped())
            }
            "names_for" => {
                let (url,): (String,) = de(a)?;
                let me = acting(reg)?;
                ser(&self.store(&me).names_for(&Self::url(&url)?.to_string()))
            }
            "send" => {
                let (wire,): (RequestWire,) = de(a)?;
                let me = acting(reg)?;
                let req = wire.into_request()?;
                let store = self.store(&me);
                let at = req.url.to_string();
                let headers = store.headers_for(&at);
                if headers.is_empty() {
                    return ser(&SentWire::default());
                }
                self.say_once(reg, &me, &store.names_for(&at));
                let sent = self.facet.send_with(&self.data(), headers, &req);
                ser(&match sent {
                    Ok(r) => SentWire { matched: true, error: None, response: Some(ResponseWire::of(&r)) },
                    Err(e) => SentWire { matched: true, error: Some(e), response: None },
                })
            }
            other => Err(format!("{IFACE} has no call {other}")),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------- the program's end

struct Inner {
    rpc: Rpc,
    obj: u64,
    any: Mutex<Option<(Instant, bool)>>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.rpc.release(self.obj);
    }
}

impl Inner {
    fn call<T: serde::de::DeserializeOwned>(&self, method: &str, args: Value) -> Result<T, String> {
        self.rpc.call::<T>(IFACE, self.obj, method, args)
    }

    fn forget(&self) {
        *self.any.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

/// The custom headers as the UI program has them: the rules, the values and the sending are the core's.
pub struct RemoteBrowserHeaders {
    inner: Arc<Inner>,
}

impl RemoteBrowserHeaders {
    /// Ask the core for its header object; the error is the core's own sentence.
    pub fn connect(rpc: &Rpc) -> Result<Arc<RemoteBrowserHeaders>, String> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_browser_headers", json!([]))?;
        Ok(Arc::new(RemoteBrowserHeaders { inner: Arc::new(Inner { rpc: rpc.clone(), obj, any: Mutex::new(None) }) }))
    }
}

impl BrowserHeadersFacet for RemoteBrowserHeaders {
    /// The path and the values object the page names are not used: the core takes its own.
    fn open(&self, _path: &std::path::Path, _values: Arc<dyn iyakki_agent_api::HeaderValues>) -> Arc<dyn HeaderRuleStore> {
        Arc::new(RemoteStore { inner: self.inner.clone() })
    }
    fn active_here(&self, url: &Url) -> Vec<String> {
        self.inner.call::<Vec<String>>("names_for", json!([url.to_string()])).unwrap_or_default()
    }
    /// The program holds no value: it gives no provider (the default is an empty one) and hands the request over with `send_headed`.
    fn send_headed(&self, req: &Request) -> Option<Result<Response, String>> {
        {
            let k = self.inner.any.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some((at, false)) = *k {
                if at.elapsed() < ANY_KEEP {
                    return None;
                }
            }
        }
        let any = self.inner.call::<bool>("any_enabled", json!([])).unwrap_or(false);
        *self.inner.any.lock().unwrap_or_else(PoisonError::into_inner) = Some((Instant::now(), any));
        if !any {
            return None;
        }
        let sent = match self.inner.call::<SentWire>("send", json!([RequestWire::of(req)])) {
            Ok(s) => s,
            // the core cannot be asked: the request is NOT sent without its headers, the page gets the reason
            Err(why) => return Some(Err(why)),
        };
        if !sent.matched {
            return None;
        }
        Some(match (sent.response, sent.error) {
            (Some(r), _) => r.into_response(),
            (None, Some(e)) => Err(e),
            (None, None) => Err("The core gave no answer.".into()),
        })
    }
}

struct RemoteStore {
    inner: Arc<Inner>,
}

impl HeaderRuleStore for RemoteStore {
    fn list(&self) -> Vec<HeaderRule> {
        self.inner.call::<Vec<HeaderRule>>("list", json!([])).unwrap_or_default()
    }
    fn add(&self, r: HeaderRule, value: &str) -> Result<HeaderRule, String> {
        self.inner.forget();
        self.inner.call::<Result<HeaderRule, String>>("add", json!([r, value])).unwrap_or_else(Err)
    }
    fn update(&self, id: &str, r: HeaderRule, value: Option<&str>) -> Result<HeaderRule, String> {
        self.inner.forget();
        self.inner.call::<Result<HeaderRule, String>>("update", json!([id, r, value])).unwrap_or_else(Err)
    }
    fn set_enabled(&self, id: &str, on: bool) -> Result<HeaderRule, String> {
        self.inner.forget();
        self.inner.call::<Result<HeaderRule, String>>("set_enabled", json!([id, on])).unwrap_or_else(Err)
    }
    fn delete(&self, id: &str) -> Result<HeaderRule, String> {
        self.inner.forget();
        self.inner.call::<Result<HeaderRule, String>>("delete", json!([id])).unwrap_or_else(Err)
    }
    fn activate(&self) -> usize {
        self.inner.forget();
        self.inner.call::<usize>("activate", json!([])).unwrap_or(0)
    }
    fn names_for(&self, url: &str) -> Vec<String> {
        self.inner.call::<Vec<String>>("names_for", json!([url])).unwrap_or_default()
    }
    fn skipped(&self) -> usize {
        self.inner.call::<usize>("activate", json!([])).unwrap_or(0)
    }
}

/// What the program has when the core serves no header store: no rules, every change refused in words, and a request is never sent without its headers
/// silently (there are none to add).
pub struct RefusingBrowserHeaders(pub String);

impl BrowserHeadersFacet for RefusingBrowserHeaders {
    fn open(&self, _path: &std::path::Path, _values: Arc<dyn iyakki_agent_api::HeaderValues>) -> Arc<dyn HeaderRuleStore> {
        Arc::new(RefusingStore(self.0.clone()))
    }
}

struct RefusingStore(String);

impl HeaderRuleStore for RefusingStore {
    fn add(&self, _r: HeaderRule, _value: &str) -> Result<HeaderRule, String> {
        Err(self.0.clone())
    }
    fn update(&self, _id: &str, _r: HeaderRule, _value: Option<&str>) -> Result<HeaderRule, String> {
        Err(self.0.clone())
    }
    fn set_enabled(&self, _id: &str, _on: bool) -> Result<HeaderRule, String> {
        Err(self.0.clone())
    }
    fn delete(&self, _id: &str) -> Result<HeaderRule, String> {
        Err(self.0.clone())
    }
}

#[cfg(test)]
#[path = "served_browserheaders_tests.rs"]
mod tests;
