//! Vault tokens in the assistant's tools (F-VAULT-13, 14 and 16 of `docs/development/VAULT-TOKENS-PLAN.md`): `http_request` accepts `{{vault:NAME}}` in header
//! values, the query, the path and the body; the core binds each secret to hosts, puts the value in AFTER the approval, scrubs the result and writes one
//! audit line per secret used. The model never sees a value: it sees names (`vault_tokens`), where they may go, and where they were used (`vault_uses`).
//! WHAT: [`UserTools::http_request`] (token and plain paths), the four vault chat tools. WHY here: one place, over the shared `vaulttoken`, `vaultbind` and
//! `vaultaudit` modules. Not pinned: the name is resolved here and EVERY answer must pass the binding (a name that points at a private address is refused),
//! but the connection itself is made by the upstream, so a second DNS answer between check and send is a known gap (split row F-VAULT-19).
//! HOW TO REMOVE: delete this file, `vaulttools_tests.rs`, the arms in `agent.rs` and the fields `untrusted`, `resolver`, `bind_cards`.

use std::net::{IpAddr, ToSocketAddrs};
use std::sync::Arc;

use iyakki_shared::vaultaudit::{Source, UseLine, UseResult};
use iyakki_shared::vaultbind::{self, BindError, Decision, Host};
use iyakki_shared::vaulttoken::{self, Place, TokenError, TokenVault};
use serde_json::Value;
use zeroize::Zeroizing;

use crate::agent::UserTools;

/// How the real resolver finds a name's addresses (the tests give a stand-in).
pub type Resolver = Arc<dyn Fn(&str) -> Vec<IpAddr> + Send + Sync>;

pub fn system_resolver() -> Resolver {
    Arc::new(|host: &str| (host, 443u16).to_socket_addrs().map(|a| a.map(|s| s.ip()).collect()).unwrap_or_default())
}

/// The tool arguments' texts that can carry a token: the address, every header value and the body.
fn texts_of(args: &Value) -> Vec<String> {
    let mut v = vec![args.get("url").and_then(Value::as_str).unwrap_or("").to_string()];
    if let Some(h) = args.get("headers").and_then(Value::as_object) {
        v.extend(h.values().filter_map(Value::as_str).map(str::to_string));
    }
    v.push(args.get("body").and_then(Value::as_str).unwrap_or("").to_string());
    v
}

/// The entry names a call's arguments use as tokens (for the card text).
pub fn token_names(args: &Value) -> Vec<String> {
    let t = texts_of(args);
    vaulttoken::check_count(&t.iter().map(String::as_str).collect::<Vec<_>>()).unwrap_or_default()
}

/// Every entry may go to `target` (names: every address it resolves to must pass too). `Err` is (entry, plain reason).
pub fn check_binding(services: &crate::services::Services, user: &str, names: &[String], target: &vaultbind::Target, resolver: &Resolver) -> Result<(), (String, String)> {
    let host = match &target.host {
        Host::Name(n) => n.clone(),
        Host::Ip(ip) => ip.to_string(),
    };
    let book = services.vault_book(user);
    let addrs: Vec<IpAddr> = match &target.host {
        Host::Name(n) => resolver(n),
        Host::Ip(_) => vec![],
    };
    for n in names {
        let b = book.get(n);
        let decision = match &target.host {
            Host::Ip(_) => b.check(n, target, None),
            Host::Name(_) if addrs.is_empty() => Decision::Refused(format!("The secret `{n}` is not allowed to go to {host} (the name did not resolve to an address); nothing was sent.")),
            Host::Name(_) => addrs.iter().map(|ip| b.check(n, target, Some(*ip))).find(|d| matches!(d, Decision::Refused(_))).unwrap_or_else(|| b.check(n, target, Some(addrs[0]))),
        };
        if let Decision::Refused(why) = decision {
            return Err((n.clone(), why));
        }
    }
    Ok(())
}

/// The person's own vault and bindings as a [`TokenVault`] (the browser's form-fill uses it too).
pub struct SvcVault<'a> {
    pub svc: &'a crate::services::Services,
    pub user: &'a str,
}

impl TokenVault for SvcVault<'_> {
    fn names(&self) -> Vec<String> {
        self.svc.user_names(self.user).unwrap_or_default()
    }
    fn bound_hosts(&self, name: &str) -> Vec<String> {
        self.svc.vault_book(self.user).get(name).lines()
    }
    fn value(&self, name: &str) -> Result<Zeroizing<String>, TokenError> {
        if !self.svc.user_vault_unlocked(self.user) {
            return Err(TokenError::Locked);
        }
        self.svc.user_get(self.user, name).map_err(|_| TokenError::Unknown(name.to_string()))
    }
}

fn bind_err(e: BindError) -> String {
    e.to_string()
}

impl UserTools {
    fn record_use(&self, entry: &str, url: &str, result: UseResult) {
        self.services.record_vault_use(UseLine::new(crate::clock::now_unix(), &self.user, entry, url, "http_request", Source::Chat("run".into()), result));
    }

    /// `http_request`: the plain call as before, and the call with `{{vault:NAME}}` tokens (see the module text).
    pub(crate) fn http_request(&self, args: &Value) -> Result<String, String> {
        let url = Self::arg_str(args, "url")?;
        let host = iyakki_sec::url_host(url).ok_or("not an http(s) URL")?;
        if !self.policy.allows_host(&host) {
            return Err(format!("your account may not reach {host}"));
        }
        let method = Self::method(args);
        if !["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD"].contains(&method.as_str()) {
            return Err(format!("method {method} is not supported"));
        }
        let texts = texts_of(args);
        let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
        let names = vaulttoken::check_count(&refs).map_err(|e| e.to_string())?;
        let mut headers = Vec::new();
        if let Some(h) = args.get("headers").and_then(Value::as_object) {
            for (k, v) in h {
                let v = v.as_str().ok_or("header values must be text")?;
                let bad_name = k.is_empty() || k.contains(|c: char| c.is_control() || c == ':' || c.is_whitespace()) || k.contains("{{");
                if bad_name || v.contains(['\r', '\n']) {
                    return Err(format!("bad header `{}`", k.replace("{{", "{ {")));
                }
                if ["host", "content-length", "transfer-encoding", "connection"].contains(&k.to_ascii_lowercase().as_str()) {
                    continue;
                }
                headers.push((k.clone(), v.to_string()));
            }
        }
        let body = args.get("body").and_then(Value::as_str).unwrap_or("");
        if body.len() > 256 * 1024 {
            return Err("body is larger than 256 KiB".into());
        }
        if names.is_empty() {
            let r = self.upstream.request(&method, url, &headers, body.as_bytes())?;
            let text = String::from_utf8_lossy(&r.body).into_owned();
            let text = self.untrusted.lock().unwrap_or_else(std::sync::PoisonError::into_inner).ingest(&text);
            let shown: Vec<u8> = text.into_bytes().into_iter().take(64 * 1024).collect();
            return Ok(format!("HTTP {}\n{}", r.status, String::from_utf8_lossy(&iyakki_proxy::sanitize(&shown))));
        }
        self.http_with_tokens(&method, url, headers, body, &names, &refs)
    }

    #[allow(clippy::too_many_arguments)]
    fn http_with_tokens(&self, method: &str, url: &str, headers: Vec<(String, String)>, body: &str, names: &[String], texts: &[&str]) -> Result<String, String> {
        let refuse_all = |r: UseResult| {
            for n in names {
                self.record_use(n, url, r.clone());
            }
        };
        // the address: a token may sit in the path or the query, never in the scheme, host, port or user name
        let authority = url.split_once("://").map_or("", |(_, rest)| rest.split(['/', '?', '#']).next().unwrap_or(""));
        if authority.contains("{{") {
            return Err("a secret token may not be part of the host, port or user name of the address".into());
        }
        if let Err(e) = self.untrusted.lock().unwrap_or_else(std::sync::PoisonError::into_inner).check_call(texts) {
            refuse_all(UseResult::FromPage);
            return Err(e.to_string());
        }
        if !self.services.user_vault_unlocked(&self.user) {
            refuse_all(UseResult::Locked);
            return Err(TokenError::Locked.to_string());
        }
        let vault = SvcVault { svc: &self.services, user: &self.user };
        let have = vault.names();
        if let Some(n) = names.iter().find(|n| !have.contains(n)) {
            return Err(TokenError::Unknown(n.clone()).to_string());
        }
        // the binding: every secret only to a host the person bound it to; a name must also resolve ONLY to addresses that pass
        let target = vaultbind::parse_target(url).map_err(bind_err)?;
        if let Err((n, why)) = check_binding(&self.services, &self.user, names, &target, &self.resolver) {
            self.record_use(&n, url, UseResult::UnboundHost);
            let offer = self.bind_cards.lock().unwrap_or_else(std::sync::PoisonError::into_inner).offer(&self.user);
            return Err(if offer { format!("{why} If the person agrees, call vault_bind with the entry and the host; they will be asked.") } else { format!("{why} The person has been asked several times in this chat; do not ask again.") });
        }
        // substitute (the values live in this frame only), send, scrub
        let sub = |t: &str, place: Place| vaulttoken::substitute(t, place, &vault).map_err(|e| e.to_string());
        let (path_part, rest) = match url.find(['?', '#']) {
            Some(i) => url.split_at(i),
            None => (url, ""),
        };
        let url_sub = Zeroizing::new(format!("{}{}", &*sub(path_part, Place::Path)?, &*sub(rest, Place::Query)?));
        let ctype = headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("content-type")).map(|(_, v)| v.as_str());
        let body_place = vaulttoken::body_place(ctype);
        let mut hdr_sub: Vec<(String, Zeroizing<String>)> = Vec::new();
        for (k, v) in &headers {
            hdr_sub.push((k.clone(), sub(v, Place::Header)?));
        }
        let body_sub = sub(body, body_place)?;
        let mut used: Vec<(String, Zeroizing<String>)> = Vec::new();
        for n in names {
            used.push((n.clone(), vault.value(n).map_err(|e| e.to_string())?));
        }
        let wire: Vec<(String, String)> = hdr_sub.iter().map(|(k, v)| (k.clone(), v.to_string())).collect();
        let sent = self.upstream.request(method, &url_sub, &wire, body_sub.as_bytes());
        drop(wire);
        match sent {
            Err(e) => {
                for n in names {
                    self.record_use(n, url, UseResult::Failed);
                }
                Err(vaulttoken::scrub(&vaulttoken::defuse(&e), &used))
            }
            Ok(r) => {
                for n in names {
                    self.record_use(n, url, UseResult::Status(r.status));
                }
                // foreign tokens are broken first, then every form of every value is replaced by its token, then the size cut
                let text = String::from_utf8_lossy(&r.body).into_owned();
                let text = self.untrusted.lock().unwrap_or_else(std::sync::PoisonError::into_inner).ingest(&text);
                let text = vaulttoken::scrub(&text, &used);
                let shown: Vec<u8> = text.into_bytes().into_iter().take(64 * 1024).collect();
                Ok(format!("HTTP {}\n{}", r.status, String::from_utf8_lossy(&iyakki_proxy::sanitize(&shown))))
            }
        }
    }

    pub(crate) fn vault_tokens(&self) -> Result<String, String> {
        let names = match self.services.user_names(&self.user) {
            Ok(n) => n,
            Err(_) => return Ok("The vault is locked. Ask the person to unlock it at the screen; no secret can be used until then.".into()),
        };
        let ready = self.services.vault_book(&self.user).token_ready(&names);
        let mut out = String::from("To use a stored secret write {{vault:NAME}} where the value goes in an http_request (a header value, the query, the path or the body). You never see the value. A secret only goes to the hosts listed here.\n");
        if ready.is_empty() {
            out.push_str("No secret is ready for use: none is stored or none is bound to a host yet. The person stores one with vault_request and allows a host with vault_bind.");
        }
        for t in ready {
            out.push_str(&format!("- {}: {}\n", t.name, t.rules.join("; ")));
            if t.any_host {
                out.push_str("  (also: any website, https only)\n");
            }
        }
        Ok(out.trim_end().to_string())
    }

    fn entry_and_rule(&self, args: &Value) -> Result<(String, Option<vaultbind::BindRule>, bool), String> {
        let name = Self::arg_str(args, "name")?.to_string();
        let any = args.get("any_host").and_then(Value::as_bool) == Some(true);
        if !self.services.user_names(&self.user).map_err(|_| TokenError::Locked.to_string())?.contains(&name) {
            return Err(TokenError::Unknown(name).to_string());
        }
        if any {
            return Ok((name, None, true));
        }
        let ports: Vec<u16> = args.get("ports").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_u64).filter_map(|p| u16::try_from(p).ok()).collect()).unwrap_or_default();
        let lab = args.get("lab").and_then(Value::as_bool) == Some(true);
        let rule = vaultbind::parse_rule(Self::arg_str(args, "host")?, &ports, lab).map_err(bind_err)?;
        Ok((name, Some(rule), false))
    }

    /// The card text of `vault_bind` and `vault_unbind` (what the person is asked).
    pub(crate) fn bind_card_text(&self, name: &str, args: &Value, unbind: bool) -> String {
        let any = args.get("any_host").and_then(Value::as_bool) == Some(true);
        let host = args.get("host").and_then(Value::as_str).unwrap_or("?");
        if unbind {
            return if any { format!("stop sending `{name}` to any host (the named hosts stay)") } else { format!("stop sending `{name}` to {host}") };
        }
        if any {
            return vaultbind::any_host_card(name);
        }
        let ports: Vec<u16> = args.get("ports").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_u64).filter_map(|p| u16::try_from(p).ok()).collect()).unwrap_or_default();
        let lab = args.get("lab").and_then(Value::as_bool) == Some(true);
        match vaultbind::parse_rule(host, &ports, lab) {
            Ok(r) if lab => vaultbind::lab_card(name, &vaultbind::describe_rule(&r)),
            Ok(r) => {
                let warn = vaultbind::wide_warning(&r).map(|w| format!(" {w}")).unwrap_or_default();
                format!("{} ({}){warn}", vaultbind::bind_card(name, host), vaultbind::describe_rule(&r))
            }
            Err(e) => format!("(this would be refused: {e})"),
        }
    }

    pub(crate) fn vault_bind(&self, args: &Value) -> Result<String, String> {
        let (name, rule, any) = self.entry_and_rule(args)?;
        let u = self.user.clone();
        self.services.vault_book_update(&u, |b| match &rule {
            Some(r) => b.bind(&name, r.clone()),
            None => b.allow_any_host(&name),
        })?;
        let said = match (&rule, any) {
            (Some(r), _) => format!("`{name}` may now be sent to {}.", vaultbind::describe_rule(r)),
            (None, _) => format!("`{name}` may now be sent to any website (https only)."),
        };
        self.services.browser.audit(&u, "vault.binding.add", &format!("entry={name} {}", rule.as_ref().map_or("any host".to_string(), vaultbind::describe_rule)));
        Ok(said)
    }

    pub(crate) fn vault_unbind(&self, args: &Value) -> Result<String, String> {
        let name = Self::arg_str(args, "name")?.to_string();
        let u = self.user.clone();
        if args.get("any_host").and_then(Value::as_bool) == Some(true) {
            self.services.vault_book_update(&u, |b| b.clear_any_host(&name))?;
            self.services.browser.audit(&u, "vault.binding.remove", &format!("entry={name} any host"));
            return Ok(format!("`{name}` is no longer allowed to go to any host."));
        }
        let host = Self::arg_str(args, "host")?;
        let ports: Vec<u16> = args.get("ports").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_u64).filter_map(|p| u16::try_from(p).ok()).collect()).unwrap_or_default();
        let lab = args.get("lab").and_then(Value::as_bool) == Some(true);
        let line = vaultbind::parse_rule(host, &ports, lab).map(|r| vaultbind::describe_rule(&r)).unwrap_or_else(|_| host.to_string());
        let mut removed = false;
        self.services.vault_book_update(&u, |b| removed = b.unbind(&name, &line))?;
        if !removed {
            return Err(format!("`{name}` has no rule for {host}; vault_tokens lists what is bound."));
        }
        self.services.browser.audit(&u, "vault.binding.remove", &format!("entry={name} {line}"));
        Ok(format!("`{name}` is no longer sent to {host}."))
    }

    pub(crate) fn vault_uses(&self, args: &Value) -> Result<String, String> {
        let name = Self::arg_str(args, "name")?;
        let uses = self.services.vault_uses_for(&self.user, name, 100);
        if uses.is_empty() {
            return Ok(format!("`{name}` has not been used in this session."));
        }
        let mut out = format!("Where `{name}` was used (newest first, last {}):\n", uses.len());
        for l in &uses {
            out.push_str(&format!("- {}\n", l.page_line()));
        }
        Ok(out.trim_end().to_string())
    }
}

#[cfg(test)]
#[path = "vaulttools_tests.rs"]
mod tests;
