//! The Hands-off port (F-IDE-41): what an SDK app is handed so that it can draw the screen where a person chooses a workspace's Hands-off
//! secrets and namespace (see [`crate::handsoffview::HandsOffView`]).
//!
//! WHAT: [`HandsOffState`] (what is set, whether the person may change it, the secret NAMES the vault offers), the [`HandsOffPort`] trait and
//! [`MemHandsOff`], the in-memory port for tests and previews that follows the same hard rules as the core
//! (`crates/iyakki-agent/src/devmode/handsoff.rs`): administrator only, trusted dev computer only to switch ON or change, secret NAMES only (never
//! values), a developer namespace only (`<name>-dev` or `dev-<computer>`, never a protected one), and Off takes nothing else.
//!
//! WHY a question first: setting Hands-off widens what an agent may do without a card, so [`HandsOffPort::propose`] changes nothing; it returns the
//! card the person must answer ([`HandsOffPort::decide`]), the same hard ask as the chat tool `handsoff_set`.
//!
//! HOW TO REMOVE: delete this file, `handsoffview.rs`, their tests and the `pub mod` lines in lib.rs.

/// The most secret names one workspace may set aside (the core's own limit).
pub const MAX_SECRETS: usize = 32;

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct HandsOffState {
    pub on: bool,
    /// The secret NAMES set aside (never values).
    pub secrets: Vec<String>,
    pub namespace: String,
    /// The namespace used when the person names none.
    pub default_namespace: String,
    /// This computer is a trusted dev computer in the whole sense (needed to switch ON or change).
    pub trusted: bool,
    /// The signed-in person is an administrator (needed for any change).
    pub admin: bool,
    /// The names of the vault's secrets the person may pick from.
    pub vault_names: Vec<String>,
}

/// The question the person must answer before anything changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HandsOffAsk {
    pub call: String,
    pub summary: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HandsOffError {
    Refused(String),
    Unavailable,
}

impl HandsOffError {
    pub fn sentence(&self) -> String {
        match self {
            HandsOffError::Refused(s) => s.clone(),
            HandsOffError::Unavailable => "Hands-off settings are not available here.".into(),
        }
    }
}

pub trait HandsOffPort {
    fn state(&mut self) -> Result<HandsOffState, HandsOffError>;
    /// Ask to switch on (with the secrets and a namespace, `None` for the default) or off. Nothing changes until [`HandsOffPort::decide`].
    fn propose(&mut self, on: bool, secrets: &[String], namespace: Option<&str>) -> Result<HandsOffAsk, HandsOffError>;
    fn decide(&mut self, call: &str, approve: bool) -> Result<String, HandsOffError>;
}

/// The namespace rule of the core, for the in-memory port: `<name>-dev` or `dev-<computer>`, a DNS label, not a protected one.
pub fn valid_namespace(ns: &str) -> Result<(), String> {
    let ok = !ns.is_empty() && ns.len() <= 63 && ns.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') && !ns.starts_with('-') && !ns.ends_with('-');
    if !ok {
        return Err(format!("{ns:?} is not a namespace name (lower case letters, digits and dashes, at most 63)"));
    }
    if ns == "default" || ns.starts_with("kube-") || ns.starts_with("iyakki") {
        return Err(format!("{ns} is a protected namespace: Hands-off never answers cards there"));
    }
    if !(ns.ends_with("-dev") || ns.starts_with("dev-")) {
        return Err(format!("{ns} is not a developer namespace: it must be <name>-dev or dev-<computer>"));
    }
    Ok(())
}

/// An in-memory Hands-off setting. `admin` and `trusted` say what the person and the computer are; `log` records what was applied.
pub struct MemHandsOff {
    pub state: HandsOffState,
    waiting: Option<(String, bool, Vec<String>, String)>,
    n: u32,
    off: bool,
    /// What was applied, as sentences.
    pub log: Vec<String>,
}

impl MemHandsOff {
    pub fn new(admin: bool, trusted: bool, vault_names: &[&str]) -> MemHandsOff {
        MemHandsOff { state: HandsOffState { default_namespace: "shop-dev".into(), namespace: "shop-dev".into(), admin, trusted, vault_names: vault_names.iter().map(|s| s.to_string()).collect(), ..Default::default() }, waiting: None, n: 0, off: false, log: Vec::new() }
    }

    pub fn unavailable() -> MemHandsOff {
        MemHandsOff { off: true, ..MemHandsOff::new(false, false, &[]) }
    }
}

impl HandsOffPort for MemHandsOff {
    fn state(&mut self) -> Result<HandsOffState, HandsOffError> {
        if self.off { Err(HandsOffError::Unavailable) } else { Ok(self.state.clone()) }
    }

    fn propose(&mut self, on: bool, secrets: &[String], namespace: Option<&str>) -> Result<HandsOffAsk, HandsOffError> {
        if self.off {
            return Err(HandsOffError::Unavailable);
        }
        let r = |s: &str| Err(HandsOffError::Refused(s.to_string()));
        if !self.state.admin {
            return r("Only an administrator may change what Hands-off answers for a workspace.");
        }
        let ns = if on {
            if !self.state.trusted {
                return r("Hands-off needs this computer to be a trusted dev computer (Settings, Developer mode); it is not.");
            }
            if secrets.len() > MAX_SECRETS {
                return Err(HandsOffError::Refused(format!("At most {MAX_SECRETS} secrets may be set aside for one workspace.")));
            }
            for s in secrets {
                if !self.state.vault_names.contains(s) {
                    return Err(HandsOffError::Refused(format!("{s} is not a secret in the vault: pick names from the list")));
                }
            }
            let ns = namespace.map(str::to_string).unwrap_or_else(|| self.state.default_namespace.clone());
            valid_namespace(&ns).map_err(HandsOffError::Refused)?;
            ns
        } else {
            if !secrets.is_empty() || namespace.is_some() {
                return r("Switching Hands-off off takes no secrets or namespace: say only that it is off.");
            }
            self.state.namespace.clone()
        };
        self.n += 1;
        let call = format!("h{}", self.n);
        let summary = if on { format!("Let the agent of this workspace use {} without asking, and answer cards in namespace {ns}", if secrets.is_empty() { "no secrets".to_string() } else { secrets.join(", ") }) } else { "Switch Hands-off off for this workspace".to_string() };
        self.waiting = Some((call.clone(), on, secrets.to_vec(), ns));
        Ok(HandsOffAsk { call, summary })
    }

    fn decide(&mut self, call: &str, approve: bool) -> Result<String, HandsOffError> {
        let Some((id, on, secrets, ns)) = self.waiting.take() else { return Err(HandsOffError::Refused("there is no such question waiting".into())) };
        if id != call {
            self.waiting = Some((id, on, secrets, ns));
            return Err(HandsOffError::Refused("there is no such question waiting".into()));
        }
        if !approve {
            return Ok("Not changed: you said no.".into());
        }
        self.state.on = on;
        self.state.secrets = secrets;
        self.state.namespace = ns;
        self.log.push(if on { format!("on: {} in {}", self.state.secrets.join(","), self.state.namespace) } else { "off".to_string() });
        Ok(if on { "Hands-off is on for this workspace.".into() } else { "Hands-off is off for this workspace.".into() })
    }
}
