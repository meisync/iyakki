//! A look at a VPN profile the person imported on the phone (EXPERIMENTAL): a WireGuard `.conf` or an OpenVPN `.ovpn`. It answers what the
//! screen needs (which kind, where it connects, which addresses go through it, whether it carries a key, whether it wants to run
//! commands) and nothing else. **No secret is ever copied out of the profile**: the summary has no field that could hold one, so it
//! can be shown, logged and tested freely; the profile itself stays where the shell keeps it (the app's private storage).
//!
//! This is not the instance's sanitiser (`iyakki-vpn`, which decides what a profile may do on an IYAKKI computer): the phone app does
//! not run the tunnel. It keeps the profile and hands it to the phone's own VPN app; this module only tells the person what they hold.

/// The most bytes of a profile that is looked at.
pub const MAX_BYTES: usize = 64 * 1024;
/// The most entries kept of each list.
pub const MAX_ITEMS: usize = 8;
/// The longest entry kept (an address, a route), in bytes.
const MAX_ITEM: usize = 80;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    WireGuard,
    OpenVpn,
}

impl Kind {
    pub fn word(self) -> &'static str {
        match self {
            Kind::WireGuard => "wireguard",
            Kind::OpenVpn => "openvpn",
        }
    }
    /// The file ending the phone's VPN apps expect.
    pub fn ending(self) -> &'static str {
        match self {
            Kind::WireGuard => "conf",
            Kind::OpenVpn => "ovpn",
        }
    }
}

/// What a profile is, without anything secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summary {
    pub kind: Kind,
    /// Where it connects (`host:port`).
    pub endpoints: Vec<String>,
    /// The phone's own addresses inside the tunnel (WireGuard `Address`).
    pub addresses: Vec<String>,
    /// What goes through the tunnel (WireGuard `AllowedIPs`; `0.0.0.0/0` for an OpenVPN profile that takes all traffic).
    pub routes: Vec<String>,
    pub dns: Vec<String>,
    /// It carries a private key or other secret material (so it must be kept like a password).
    pub has_secret: bool,
    /// It asks for a user name and password when it connects (OpenVPN `auth-user-pass`).
    pub asks_password: bool,
    /// Lines that ask to run a command or load a program on the device that uses the profile (their names only).
    pub commands: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfError {
    Empty,
    TooBig(usize),
    /// Not UTF-8 text, or it holds a NUL.
    NotText,
    /// Neither a WireGuard nor an OpenVPN profile.
    Unknown,
    /// A WireGuard profile without a peer, or an OpenVPN profile without a `remote`.
    NoServer,
}

impl ConfError {
    /// The sentence a screen shows.
    pub fn sentence(&self) -> String {
        match self {
            ConfError::Empty => "There is nothing to import: the profile is empty.".into(),
            ConfError::TooBig(n) => format!("This file is too big to be a VPN profile ({n} bytes; the most is {MAX_BYTES})."),
            ConfError::NotText => "This file is not text, so it is not a VPN profile.".into(),
            ConfError::Unknown => "This is neither a WireGuard profile (.conf) nor an OpenVPN profile (.ovpn).".into(),
            ConfError::NoServer => "This profile names no server to connect to.".into(),
        }
    }
}

fn keep(list: &mut Vec<String>, item: &str) {
    let item = item.trim();
    if !item.is_empty() && item.len() <= MAX_ITEM && list.len() < MAX_ITEMS && !item.chars().any(|c| c.is_control()) && !list.iter().any(|x| x == item) {
        list.push(item.to_string());
    }
}

fn wireguard(text: &str) -> Result<Summary, ConfError> {
    let mut s = Summary { kind: Kind::WireGuard, endpoints: vec![], addresses: vec![], routes: vec![], dns: vec![], has_secret: false, asks_password: false, commands: vec![] };
    let mut section = "";
    let mut peers = 0;
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') {
            section = if line.eq_ignore_ascii_case("[interface]") {
                "interface"
            } else if line.eq_ignore_ascii_case("[peer]") {
                peers += 1;
                "peer"
            } else {
                ""
            };
            continue;
        }
        let Some((key, value)) = line.split_once('=') else { continue };
        let key = key.trim().to_ascii_lowercase();
        match (section, key.as_str()) {
            ("interface", "privatekey") | ("peer", "presharedkey") => s.has_secret = true,
            ("interface", "address") => value.split(',').for_each(|v| keep(&mut s.addresses, v)),
            ("interface", "dns") => value.split(',').for_each(|v| keep(&mut s.dns, v)),
            ("interface", "preup" | "postup" | "predown" | "postdown") => keep(&mut s.commands, key.as_str()),
            ("peer", "endpoint") => keep(&mut s.endpoints, value),
            ("peer", "allowedips") => value.split(',').for_each(|v| keep(&mut s.routes, v)),
            _ => {}
        }
    }
    if peers == 0 || s.endpoints.is_empty() {
        return Err(ConfError::NoServer);
    }
    Ok(s)
}

fn openvpn(text: &str) -> Result<Summary, ConfError> {
    let mut s = Summary { kind: Kind::OpenVpn, endpoints: vec![], addresses: vec![], routes: vec![], dns: vec![], has_secret: false, asks_password: false, commands: vec![] };
    let mut default_port = "1194".to_string();
    let mut remotes: Vec<(String, Option<String>)> = Vec::new();
    let mut inside: Option<String> = None;
    for line in text.lines() {
        let line = line.trim();
        if let Some(tag) = &inside {
            // the lines of an inline block (a key, a certificate) are never looked at
            if line.eq_ignore_ascii_case(&format!("</{tag}>")) {
                inside = None;
            }
            continue;
        }
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if let Some(tag) = line.strip_prefix('<').and_then(|l| l.strip_suffix('>')).filter(|t| !t.starts_with('/')) {
            let tag = tag.to_ascii_lowercase();
            if matches!(tag.as_str(), "key" | "tls-auth" | "tls-crypt" | "tls-crypt-v2" | "secret" | "pkcs12" | "auth-user-pass") {
                s.has_secret = true;
            }
            inside = Some(tag);
            continue;
        }
        let mut words = line.split_whitespace();
        let Some(word) = words.next() else { continue };
        let word = word.trim_start_matches("--").to_ascii_lowercase();
        match word.as_str() {
            "remote" => {
                if let Some(host) = words.next() {
                    remotes.push((host.to_string(), words.next().map(str::to_string)));
                }
            }
            "port" | "rport" => {
                if let Some(p) = words.next() {
                    default_port = p.to_string();
                }
            }
            "redirect-gateway" => keep(&mut s.routes, "0.0.0.0/0"),
            "route" => {
                if let Some(net) = words.next() {
                    keep(&mut s.routes, &match words.next() {
                        Some(mask) => format!("{net} {mask}"),
                        None => net.to_string(),
                    });
                }
            }
            "dhcp-option" => {
                if words.next().is_some_and(|w| w.eq_ignore_ascii_case("DNS")) {
                    if let Some(d) = words.next() {
                        keep(&mut s.dns, d);
                    }
                }
            }
            "auth-user-pass" => s.asks_password = true,
            "key" | "tls-auth" | "tls-crypt" | "secret" | "pkcs12" | "askpass" => s.has_secret = true,
            "up" | "down" | "route-up" | "route-pre-down" | "ipchange" | "tls-verify" | "auth-user-pass-verify" | "client-connect" | "client-disconnect" | "learn-address" | "plugin" | "script-security" | "management" => {
                keep(&mut s.commands, word.as_str())
            }
            _ => {}
        }
    }
    for (host, port) in remotes {
        keep(&mut s.endpoints, &format!("{host}:{}", port.unwrap_or_else(|| default_port.clone())));
    }
    if s.endpoints.is_empty() {
        return Err(ConfError::NoServer);
    }
    Ok(s)
}

/// Look at a profile. See the module text: nothing secret is in the answer.
pub fn inspect(profile: &[u8]) -> Result<Summary, ConfError> {
    if profile.iter().all(|b| b.is_ascii_whitespace()) {
        return Err(ConfError::Empty);
    }
    if profile.len() > MAX_BYTES {
        return Err(ConfError::TooBig(profile.len()));
    }
    let text = std::str::from_utf8(profile).ok().filter(|t| !t.contains('\0')).ok_or(ConfError::NotText)?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let has = |word: &str| text.lines().any(|l| l.trim().eq_ignore_ascii_case(word));
    if has("[Interface]") {
        return wireguard(text);
    }
    let first_word = |w: &str| text.lines().any(|l| l.trim().trim_start_matches("--").split_whitespace().next().is_some_and(|x| x.eq_ignore_ascii_case(w)));
    if first_word("remote") || has("client") {
        return openvpn(text);
    }
    Err(ConfError::Unknown)
}

impl Summary {
    /// The lines a screen shows about the profile.
    pub fn lines(&self) -> Vec<String> {
        let list = |l: &[String]| if l.is_empty() { "none named".to_string() } else { l.join(", ") };
        let mut out = vec![
            format!("{} profile", if self.kind == Kind::WireGuard { "WireGuard" } else { "OpenVPN" }),
            format!("Connects to: {}", list(&self.endpoints)),
            format!("Goes through the tunnel: {}", list(&self.routes)),
        ];
        if !self.addresses.is_empty() {
            out.push(format!("This phone's address inside: {}", list(&self.addresses)));
        }
        if !self.dns.is_empty() {
            out.push(format!("Name servers: {}", list(&self.dns)));
        }
        if self.has_secret {
            out.push("It holds a key: keep it like a password.".into());
        }
        if self.asks_password {
            out.push("It asks for a user name and password when it connects.".into());
        }
        if !self.commands.is_empty() {
            out.push(format!("It asks to run commands ({}). IYAKKI never runs them; your VPN app may ask you.", self.commands.join(", ")));
        }
        out
    }
}
