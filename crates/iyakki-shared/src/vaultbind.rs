//! Vault tokens, part (b) of `docs/development/VAULT-TOKENS-PLAN.md` (F-VAULT-13): a secret goes only where the person bound it. WHAT: the
//! normalised request [`Target`] ([`parse_target`]: userinfo tricks, trailing dots, punycode, IP spelling tricks and zone ids are settled before any
//! comparison), the [`BindRule`]s (domain with subdomains, exact host, single IP, CIDR range, ports, https by default, lab-network http), the
//! [`Binding::check`] that matches a target and the CONNECTED address (DNS rebinding), the plain-words lines and cards, the three-cards-per-chat
//! limit and the [`BindingBook`] that holds every entry's binding.
//! WHY here: the one place the rule lives; the agent's `http_request`, flows and the browser form-fill all ask it. The binding can only narrow what the
//! account may reach, never widen it. HOW TO REMOVE: delete this file, `vaultbind_tests.rs` and the `pub mod` line; token calls then refuse every host.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Scheme {
    Https,
    Http,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Host {
    Name(String),
    Ip(IpAddr),
}

/// Where a request goes, after normalising.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub scheme: Scheme,
    pub host: Host,
    pub port: u16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BindError {
    NoHost,
    BadHost(String),
    ZoneId,
    TooWide(String),
    PublicSuffix(String),
    Wildcard,
    HttpNeedsLab,
    BadRule(String),
}

impl std::fmt::Display for BindError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BindError::NoHost => write!(f, "That address has no clear host (a user name before an @, a backslash, spaces or a missing http(s):// is refused)."),
            BindError::BadHost(h) => write!(f, "`{h}` is not a host name or IP address that can be used."),
            BindError::ZoneId => write!(f, "An IPv6 address with a zone (%eth0) cannot be used."),
            BindError::TooWide(r) => write!(f, "`{r}` covers too many addresses (an IPv4 range may not be wider than /8, an IPv6 range not wider than /16)."),
            BindError::PublicSuffix(d) => write!(f, "`{d}` is a whole public domain ending, not one site; name the site (for example api.{d} or mysite.{d})."),
            BindError::Wildcard => write!(f, "No `*` is allowed. A domain such as example.com already covers its subdomains; use the 'any host' choice if that is really meant."),
            BindError::HttpNeedsLab => write!(f, "Plain http is only possible for an IP address or a range marked as a lab network; a domain is always https."),
            BindError::BadRule(r) => write!(f, "`{r}` is not a rule I can read (a domain, =exact.host, an IP address or a range such as 10.0.0.0/24)."),
        }
    }
}

impl std::error::Error for BindError {}

const SUFFIXES: &[&str] = &[
    "co.uk", "org.uk", "ac.uk", "gov.uk", "me.uk", "co.jp", "ne.jp", "or.jp", "com.au", "net.au", "org.au", "com.br", "co.in", "co.nz", "co.za", "com.cn", "com.mx", "com.tr", "com.sg", "github.io", "gitlab.io",
    "pages.dev", "vercel.app", "netlify.app", "herokuapp.com", "appspot.com", "blogspot.com", "azurewebsites.net", "cloudfront.net", "workers.dev",
];

fn is_public_suffix(d: &str) -> bool {
    !d.contains('.') || SUFFIXES.contains(&d)
}

fn punycode(label: &str) -> Option<String> {
    let input: Vec<u32> = label.chars().map(|c| c as u32).collect();
    let mut out: String = label.chars().filter(char::is_ascii).collect();
    let b = out.len() as u32;
    let mut h = b;
    if b > 0 {
        out.push('-');
    }
    let (base, tmin, tmax, skew, damp) = (36u32, 1u32, 26u32, 38u32, 700u32);
    let (mut n, mut delta, mut bias) = (128u32, 0u32, 72u32);
    let digit = |d: u32| -> char { if d < 26 { (b'a' + d as u8) as char } else { (b'0' + (d - 26) as u8) as char } };
    let adapt = |mut d: u32, np: u32, first: bool| -> u32 {
        d = if first { d / damp } else { d / 2 };
        d += d / np;
        let mut k = 0;
        while d > ((base - tmin) * tmax) / 2 {
            d /= base - tmin;
            k += base;
        }
        k + (((base - tmin + 1) * d) / (d + skew))
    };
    while (h as usize) < input.len() {
        let m = input.iter().copied().filter(|&c| c >= n).min()?;
        delta = delta.checked_add((m - n).checked_mul(h + 1)?)?;
        n = m;
        for &c in &input {
            if c < n {
                delta = delta.checked_add(1)?;
            }
            if c == n {
                let mut q = delta;
                let mut k = base;
                loop {
                    let t = if k <= bias { tmin } else if k >= bias + tmax { tmax } else { k - bias };
                    if q < t {
                        break;
                    }
                    out.push(digit(t + (q - t) % (base - t)));
                    q = (q - t) / (base - t);
                    k += base;
                }
                out.push(digit(q));
                bias = adapt(delta, h + 1, h == b);
                delta = 0;
                h += 1;
            }
        }
        delta += 1;
        n += 1;
    }
    Some(out)
}

/// A host name, lower-case, one trailing dot removed, IDN labels as `xn--` punycode; or `None` when it is not a valid name.
fn normalise_name(raw: &str) -> Option<String> {
    let lower = raw.to_lowercase();
    let name = lower.strip_suffix('.').unwrap_or(&lower);
    if name.is_empty() || name.len() > 253 {
        return None;
    }
    let mut labels = Vec::new();
    for l in name.split('.') {
        let l = if l.is_ascii() { l.to_string() } else { format!("xn--{}", punycode(l)?) };
        if l.is_empty() || l.len() > 63 || l.starts_with('-') || l.ends_with('-') || !l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            return None;
        }
        labels.push(l);
    }
    Some(labels.join("."))
}

/// The old `inet_aton` spellings (`0x7f.1`, `2130706433`, `0177.0.0.1`) read as the address they are.
fn legacy_ipv4(s: &str) -> Option<Ipv4Addr> {
    let parts: Vec<&str> = s.split('.').collect();
    if parts.is_empty() || parts.len() > 4 {
        return None;
    }
    let mut nums = Vec::new();
    for p in &parts {
        let v = if let Some(h) = p.strip_prefix("0x").or_else(|| p.strip_prefix("0X")) {
            u64::from_str_radix(h, 16).ok()?
        } else if p.len() > 1 && p.starts_with('0') {
            u64::from_str_radix(&p[1..], 8).ok()?
        } else if !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) {
            p.parse().ok()?
        } else {
            return None;
        };
        nums.push(v);
    }
    let last = nums.pop()?;
    if nums.iter().any(|&n| n > 255) || last >= 1u64 << (8 * (5 - parts.len())) {
        return None;
    }
    let mut v: u64 = 0;
    for (i, n) in nums.iter().enumerate() {
        v |= n << (24 - 8 * i);
    }
    v |= last;
    Some(Ipv4Addr::from(v as u32))
}

fn canonical(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => IpAddr::V4(v4),
            None => IpAddr::V6(v6),
        },
        v4 => v4,
    }
}

fn host_of(raw: &str, bracketed: bool) -> Result<Host, BindError> {
    if bracketed {
        if raw.contains('%') {
            return Err(BindError::ZoneId);
        }
        let ip: Ipv6Addr = raw.parse().map_err(|_| BindError::BadHost(raw.into()))?;
        return Ok(Host::Ip(canonical(IpAddr::V6(ip))));
    }
    let h = raw.strip_suffix('.').unwrap_or(raw);
    if let Ok(ip) = h.parse::<IpAddr>() {
        return Ok(Host::Ip(canonical(ip)));
    }
    let last = h.rsplit('.').next().unwrap_or("");
    if last.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        // it ends in a number: it is an address spelling or nothing, never a name
        return legacy_ipv4(h).map(|v4| Host::Ip(IpAddr::V4(v4))).ok_or_else(|| BindError::BadHost(raw.into()));
    }
    normalise_name(h).map(Host::Name).ok_or_else(|| BindError::BadHost(raw.into()))
}

/// Read a URL into a normalised target. A user-info part, a backslash, a `%` in the authority, whitespace, a zone id or any scheme but http(s) is refused.
pub fn parse_target(url: &str) -> Result<Target, BindError> {
    let lower = url.get(..8).unwrap_or("").to_ascii_lowercase();
    let (scheme, rest) = if lower.starts_with("https://") {
        (Scheme::Https, &url[8..])
    } else if lower.starts_with("http://") {
        (Scheme::Http, &url[7..])
    } else {
        return Err(BindError::NoHost);
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains(|c: char| c == '@' || c == '\\' || c.is_whitespace() || c.is_control()) {
        return Err(BindError::NoHost);
    }
    let (host_text, port_text, bracketed) = if let Some(v6) = authority.strip_prefix('[') {
        let (inside, after) = v6.split_once(']').ok_or(BindError::NoHost)?;
        (inside, after.strip_prefix(':').or(if after.is_empty() { Some("") } else { None }).ok_or(BindError::NoHost)?, true)
    } else {
        match authority.rsplit_once(':') {
            Some((h, p)) => (h, p, false),
            None => (authority, "", false),
        }
    };
    if !bracketed && host_text.contains('%') {
        return Err(BindError::BadHost(host_text.into()));
    }
    let port = if port_text.is_empty() {
        if scheme == Scheme::Https { 443 } else { 80 }
    } else {
        match port_text.parse::<u16>() {
            Ok(p) if p != 0 => p,
            _ => return Err(BindError::NoHost),
        }
    };
    Ok(Target { scheme, host: host_of(host_text, bracketed)?, port })
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RuleKind {
    /// The name and every subdomain of it.
    Domain(String),
    /// Exactly this name.
    Host(String),
    Ip(IpAddr),
    /// Network address (masked) and prefix length.
    Cidr(IpAddr, u8),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BindRule {
    pub kind: RuleKind,
    pub ports: Vec<u16>,
    pub scheme: Scheme,
    pub lab: bool,
}

fn mask(ip: IpAddr, prefix: u8) -> IpAddr {
    match ip {
        IpAddr::V4(a) => {
            let m = if prefix == 0 { 0 } else { u32::MAX << (32 - u32::from(prefix)) };
            IpAddr::V4(Ipv4Addr::from(u32::from(a) & m))
        }
        IpAddr::V6(a) => {
            let m = if prefix == 0 { 0 } else { u128::MAX << (128 - u32::from(prefix)) };
            IpAddr::V6(Ipv6Addr::from(u128::from(a) & m))
        }
    }
}

fn in_range(ip: IpAddr, net: IpAddr, prefix: u8) -> bool {
    match (canonical(ip), net) {
        (IpAddr::V4(_), IpAddr::V4(_)) | (IpAddr::V6(_), IpAddr::V6(_)) => mask(canonical(ip), prefix) == net,
        _ => false,
    }
}

/// Read one rule: `example.com` (and subdomains), `=api.example.com` (that host only), `10.0.0.5`, `10.0.0.0/24`, `fd00::/16`. `ports` empty means the
/// scheme's default; `lab` asks for plain http (an IP or range only).
pub fn parse_rule(text: &str, ports: &[u16], lab: bool) -> Result<BindRule, BindError> {
    let t = text.trim();
    if t.contains('*') {
        return Err(BindError::Wildcard);
    }
    if t.contains('%') && t.contains(':') {
        return Err(BindError::ZoneId);
    }
    if t.is_empty() || t.contains(char::is_whitespace) {
        return Err(BindError::BadRule(t.into()));
    }
    let kind = if let Some(exact) = t.strip_prefix('=') {
        match host_of(exact, false)? {
            Host::Name(n) => RuleKind::Host(n),
            Host::Ip(ip) => RuleKind::Ip(ip),
        }
    } else if let Some((addr, p)) = t.split_once('/') {
        let ip = match host_of(addr, false)? {
            Host::Ip(ip) => ip,
            Host::Name(_) => return Err(BindError::BadRule(t.into())),
        };
        let prefix: u8 = p.parse().map_err(|_| BindError::BadRule(t.into()))?;
        let (min, max) = if ip.is_ipv4() { (8, 32) } else { (16, 128) };
        if prefix > max {
            return Err(BindError::BadRule(t.into()));
        }
        if prefix < min {
            return Err(BindError::TooWide(t.into()));
        }
        RuleKind::Cidr(mask(ip, prefix), prefix)
    } else {
        match host_of(t, t.starts_with('['))? {
            Host::Ip(ip) => RuleKind::Ip(ip),
            Host::Name(n) => {
                if is_public_suffix(&n) {
                    return Err(BindError::PublicSuffix(n));
                }
                RuleKind::Domain(n)
            }
        }
    };
    let by_name = matches!(kind, RuleKind::Domain(_) | RuleKind::Host(_));
    if lab && by_name {
        return Err(BindError::HttpNeedsLab);
    }
    let scheme = if lab { Scheme::Http } else { Scheme::Https };
    let ports = if ports.is_empty() { vec![default_port(scheme)] } else { ports.to_vec() };
    if ports.contains(&0) {
        return Err(BindError::BadRule(t.into()));
    }
    Ok(BindRule { kind, ports, scheme, lab })
}

fn default_port(s: Scheme) -> u16 {
    if s == Scheme::Https { 443 } else { 80 }
}

fn rule_range_text(r: &BindRule) -> String {
    match &r.kind {
        RuleKind::Domain(d) => format!("{d} and its subdomains"),
        RuleKind::Host(h) => format!("only {h}"),
        RuleKind::Ip(ip) => format!("only {ip}"),
        RuleKind::Cidr(ip, p) => format!("the range {ip}/{p}"),
    }
}

/// The rule in plain words, as the Vault page and the cards show it.
pub fn describe_rule(r: &BindRule) -> String {
    let mut s = rule_range_text(r);
    if r.ports != [default_port(r.scheme)] {
        let list: Vec<String> = r.ports.iter().map(u16::to_string).collect();
        let joined = match list.len() {
            1 => format!("port {}", list[0]),
            _ => format!("ports {} and {}", list[..list.len() - 1].join(", "), list[list.len() - 1]),
        };
        s.push_str(&format!(", {joined}"));
    }
    if r.lab {
        s.push_str(", lab network, plain http (not encrypted)");
    } else {
        s.push_str(", https");
    }
    s
}

/// A plain warning for a range wider than /16 (IPv4): how many addresses it covers.
pub fn wide_warning(r: &BindRule) -> Option<String> {
    match &r.kind {
        RuleKind::Cidr(IpAddr::V4(_), p) if *p < 16 => Some(format!("This range covers {} addresses.", 1u64 << (32 - u32::from(*p)))),
        RuleKind::Cidr(IpAddr::V6(_), p) if *p < 32 => Some("This range covers a very large number of addresses.".to_string()),
        _ => None,
    }
}

fn special(ip: IpAddr) -> bool {
    match canonical(ip) {
        IpAddr::V4(a) => {
            let o = a.octets();
            a.is_loopback() || a.is_private() || a.is_link_local() || a.is_unspecified() || a.is_multicast() || a.is_broadcast() || (o[0] == 100 && (64..128).contains(&o[1])) || o[0] == 0
        }
        IpAddr::V6(a) => {
            let s = a.segments();
            a.is_loopback() || a.is_unspecified() || a.is_multicast() || (s[0] & 0xfe00) == 0xfc00 || (s[0] & 0xffc0) == 0xfe80
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    /// Allowed; the text names the rule that matched.
    Allowed(String),
    /// Refused; the text says why in plain words (never a value).
    Refused(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Binding {
    pub rules: Vec<BindRule>,
    pub any_host: bool,
}

fn scheme_port_ok(r: &BindRule, t: &Target) -> bool {
    r.scheme == t.scheme && r.ports.contains(&t.port)
}

fn host_text(t: &Target) -> String {
    match &t.host {
        Host::Name(n) => n.clone(),
        Host::Ip(ip) => ip.to_string(),
    }
}

impl Binding {
    fn ip_rule_for(&self, ip: IpAddr, t: &Target) -> Option<&BindRule> {
        self.rules.iter().find(|r| {
            scheme_port_ok(r, t)
                && match &r.kind {
                    RuleKind::Ip(a) => canonical(*a) == canonical(ip),
                    RuleKind::Cidr(net, p) => in_range(ip, *net, *p),
                    _ => false,
                }
        })
    }

    /// May the secret `entry` go to `t`? `connected` is the address the connection really reached (names need it; an IP target must equal it when given).
    pub fn check(&self, entry: &str, t: &Target, connected: Option<IpAddr>) -> Decision {
        let host = host_text(t);
        let no = |why: &str| Decision::Refused(format!("The secret `{entry}` is not allowed to go to {host}{why}; nothing was sent."));
        match &t.host {
            Host::Ip(ip) => {
                if let Some(c) = connected {
                    if canonical(c) != canonical(*ip) {
                        return no(" (the connection reached a different address than the one named)");
                    }
                }
                match self.ip_rule_for(*ip, t) {
                    Some(r) => Decision::Allowed(describe_rule(r)),
                    None => no(""),
                }
            }
            Host::Name(n) => {
                let name_rule = self.rules.iter().find(|r| {
                    scheme_port_ok(r, t)
                        && match &r.kind {
                            RuleKind::Domain(d) => n == d || n.strip_suffix(d.as_str()).is_some_and(|p| p.ends_with('.')),
                            RuleKind::Host(h) => n == h,
                            _ => false,
                        }
                });
                let any = self.any_host && t.scheme == Scheme::Https;
                if name_rule.is_none() && !any {
                    return no("");
                }
                let Some(c) = connected else {
                    return no(" (the address it points to was not checked)");
                };
                if special(c) && self.ip_rule_for(c, t).is_none() {
                    return no(" (the name points at a local or private address that is not bound for this secret)");
                }
                Decision::Allowed(name_rule.map_or_else(|| "any host".to_string(), describe_rule))
            }
        }
    }

    /// One plain line per rule (and the any-host warning) for the Vault page and `vault_tokens`.
    pub fn lines(&self) -> Vec<String> {
        let mut v: Vec<String> = self.rules.iter().map(describe_rule).collect();
        if self.any_host {
            v.push("any website (warning: a page that tricks the assistant could send this secret anywhere; https only)".to_string());
        }
        v
    }
}

/// The card asked when the assistant names a host the secret is not bound to.
pub fn bind_card(entry: &str, host: &str) -> String {
    format!("The assistant wants to send `{entry}` to {host}. Allow this host for this secret?")
}

/// The red card for the 'any host' choice.
pub fn any_host_card(entry: &str) -> String {
    format!("Allow `{entry}` to go to any host? This secret can then be sent to any website the assistant can reach, and a page that tricks the assistant could send it away. It is still https only.")
}

/// The hard card for plain http on a lab network.
pub fn lab_card(entry: &str, rule: &str) -> String {
    format!("Allow `{entry}` to go to {rule} over plain http? The value will cross the network unencrypted, so anyone on that network can read it.")
}

/// At most three bind cards per chat, so a tricked model cannot flood the person.
#[derive(Default)]
pub struct CardLimit {
    pub per_chat: BTreeMap<String, u8>,
}

impl CardLimit {
    pub const MAX: u8 = 3;
    pub fn offer(&mut self, chat: &str) -> bool {
        let n = self.per_chat.entry(chat.to_string()).or_insert(0);
        if *n >= Self::MAX {
            return false;
        }
        *n += 1;
        true
    }
}

/// What `vault_tokens` shows the model: a name and where it may go, never a value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TokenInfo {
    pub name: String,
    pub rules: Vec<String>,
    pub any_host: bool,
}

/// Every entry's binding (per person; the system vault has its own book).
#[derive(Default, Serialize, Deserialize)]
pub struct BindingBook {
    pub entries: BTreeMap<String, Binding>,
}

impl BindingBook {
    pub fn bind(&mut self, entry: &str, rule: BindRule) {
        let b = self.entries.entry(entry.to_string()).or_default();
        if !b.rules.contains(&rule) {
            b.rules.push(rule);
        }
    }
    /// Remove the rule whose plain-words line is `rule_text`.
    pub fn unbind(&mut self, entry: &str, rule_text: &str) -> bool {
        let Some(b) = self.entries.get_mut(entry) else { return false };
        let before = b.rules.len();
        b.rules.retain(|r| describe_rule(r) != rule_text);
        b.rules.len() != before
    }
    /// Only called after the person's own 'any host' card.
    pub fn allow_any_host(&mut self, entry: &str) {
        self.entries.entry(entry.to_string()).or_default().any_host = true;
    }
    pub fn clear_any_host(&mut self, entry: &str) {
        if let Some(b) = self.entries.get_mut(entry) {
            b.any_host = false;
        }
    }
    pub fn get(&self, entry: &str) -> Binding {
        self.entries.get(entry).cloned().unwrap_or_default()
    }
    /// The entries among `names` that have a binding; an unbound entry is not listed, so the model learns no more names than needed.
    pub fn token_ready(&self, names: &[String]) -> Vec<TokenInfo> {
        names.iter().filter_map(|n| self.entries.get(n).filter(|b| !b.rules.is_empty() || b.any_host).map(|b| TokenInfo { name: n.clone(), rules: b.rules.iter().map(describe_rule).collect(), any_host: b.any_host })).collect()
    }
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{}".into())
    }
    pub fn from_json(s: &str) -> Option<BindingBook> {
        serde_json::from_str(s).ok()
    }
}

#[cfg(test)]
#[path = "vaultbind_tests.rs"]
mod tests;
